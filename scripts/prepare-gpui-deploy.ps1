#!/usr/bin/env pwsh
<#
.SYNOPSIS
Fail-closed GPUI deployment preparation; dry-run unless -Apply is explicit.
.DESCRIPTION
Apply creates and verifies a temporary full backup, atomically renames it to
BackupDir, then moves explicitly listed dropped artifacts into quarantine.
Failed isolation is rolled back when possible. The script never deletes source
artifacts, stops/starts a process, copies new binaries, or changes config/tasks.
-SkipProcessCheck is fixture-only and is always rejected for production paths.
-FixtureProductionDeployDir is fixture-only and cannot point outside test roots.
#>
param(
    [string]$DeployDir = "",

    [string]$BackupDir = "",

    [string]$ConfigPath = (Join-Path $env:LOCALAPPDATA "Tools3000\config\config.json"),

    [switch]$Apply,

    [switch]$Force,

    [switch]$SkipProcessCheck,

    [string]$FixtureProductionDeployDir = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "gpui-deploy-policy.ps1")

$ProjectRoot = Get-GpuiProjectRoot
$WorktreeRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot)).TrimEnd([char[]]@('\', '/'))
if ([string]::IsNullOrWhiteSpace($DeployDir)) {
    $DeployDir = Join-Path $ProjectRoot "deploy_dist"
}
if ([string]::IsNullOrWhiteSpace($BackupDir)) {
    $runId = [DateTime]::Now.ToString("yyyyMMdd-HHmmss")
    $BackupDir = Join-Path $WorktreeRoot ".tools3000-test-cache\deploy-backups\$runId"
}
$ConfigPath = [IO.Path]::GetFullPath($ConfigPath)
$DeployDir = [IO.Path]::GetFullPath($DeployDir).TrimEnd([char[]]@('\', '/'))
$BackupDir = [IO.Path]::GetFullPath($BackupDir).TrimEnd([char[]]@('\', '/'))
$ExpectedDeployDir = Join-Path $ProjectRoot "deploy_dist"
$TestCacheRoot = Join-Path $ProjectRoot ".tools3000-test-cache"
$LocalTestCacheRoot = Join-Path $WorktreeRoot ".tools3000-test-cache"
$AllowedTestCacheRoots = @($TestCacheRoot, $LocalTestCacheRoot) | Select-Object -Unique
$IsolatedTestRoot = Join-Path $ProjectRoot "build\gpui-test"

$tempBackup = ""
$backupCommitted = $false
$failurePhase = "validation"
$movedItems = [Collections.Generic.List[object]]::new()

function Test-PathUnderRoot {
    param([string]$Path, [string]$Root)
    $fullRoot = [IO.Path]::GetFullPath($Root).TrimEnd([char[]]@('\', '/'))
    $candidate = [IO.Path]::GetFullPath($Path).TrimEnd([char[]]@('\', '/'))
    return [string]::Equals($candidate, $fullRoot, [StringComparison]::OrdinalIgnoreCase) -or
        $candidate.StartsWith($fullRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)
}

function Test-SamePath {
    param([string]$Left, [string]$Right)
    return [string]::Equals(
        [IO.Path]::GetFullPath($Left).TrimEnd([char[]]@('\', '/')),
        [IO.Path]::GetFullPath($Right).TrimEnd([char[]]@('\', '/')),
        [StringComparison]::OrdinalIgnoreCase
    )
}

function Test-PathUnderAnyTestRoot {
    param([string]$Path)
    if (Test-PathUnderRoot -Path $Path -Root $IsolatedTestRoot) { return $true }
    foreach ($cacheRoot in $AllowedTestCacheRoots) {
        if (Test-PathUnderRoot -Path $Path -Root $cacheRoot) { return $true }
    }
    return $false
}

function Assert-NoReparsePoint {
    param([System.IO.FileSystemInfo]$Item, [string]$Description)
    if (($Item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
        throw "$Description 包含重解析点，拒绝继续: $($Item.FullName)"
    }
}

function Assert-SafeDeployPath {
    param([string]$Path)
    $fullPath = [IO.Path]::GetFullPath($Path).TrimEnd([char[]]@('\', '/'))
    $root = [IO.Path]::GetPathRoot($fullPath).TrimEnd([char[]]@('\', '/'))
    if ([string]::Equals($fullPath, $root, [StringComparison]::OrdinalIgnoreCase)) {
        throw "PATH_ROOT_REJECTED: 拒绝根目录作为 DeployDir: $fullPath"
    }
    $systemRoots = @(
        $env:WINDIR,
        $env:ProgramFiles,
        ${env:ProgramFiles(x86)},
        $env:ProgramData,
        (Join-Path $env:USERPROFILE "AppData")
    ) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
    foreach ($systemRoot in $systemRoots) {
        $fullSystemRoot = [IO.Path]::GetFullPath($systemRoot).TrimEnd([char[]]@('\', '/'))
        if ([string]::Equals($fullPath, $fullSystemRoot, [StringComparison]::OrdinalIgnoreCase) -or
            $fullPath.StartsWith($fullSystemRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
            throw "拒绝系统/用户数据目录作为 DeployDir: $fullPath"
        }
    }
    $isProduction = Test-SamePath $fullPath $ExpectedDeployDir
    if (-not $isProduction -and -not (Test-PathUnderAnyTestRoot -Path $fullPath)) {
        throw "DeployDir 必须是主仓库 deploy_dist、.tools3000-test-cache 或 build\gpui-test 下的显式测试目录: $fullPath"
    }
    if (-not (Test-Path -LiteralPath $fullPath -PathType Container)) {
        throw "DeployDir 不存在: $fullPath"
    }

    $current = $fullPath
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            Assert-NoReparsePoint -Item (Get-Item -LiteralPath $current -Force -ErrorAction Stop) -Description "DeployDir 祖先路径"
        }
        $parent = Split-Path -Parent $current
        if ([string]::Equals($parent, $current, [StringComparison]::OrdinalIgnoreCase)) { break }
        $current = $parent
    }
    foreach ($item in Get-ChildItem -LiteralPath $fullPath -Recurse -Force -ErrorAction Stop) {
        Assert-NoReparsePoint -Item $item -Description "DeployDir 内容"
    }
}

function Assert-SafeBackupPath {
    param([string]$Path, [string]$Source)
    $fullPath = [IO.Path]::GetFullPath($Path).TrimEnd([char[]]@('\', '/'))
    if (Test-SamePath $fullPath $Source) {
        throw "BackupDir 不能与 DeployDir 相同"
    }
    if (Test-PathUnderRoot -Path $fullPath -Root $Source) {
        throw "BACKUP_INSIDE_DEPLOY: BackupDir 不能位于 DeployDir 内"
    }
    if (Test-PathUnderRoot -Path $Source -Root $fullPath) {
        throw "DEPLOY_INSIDE_BACKUP: DeployDir 不能位于 BackupDir 内"
    }
    if (Test-SamePath $fullPath ([IO.Path]::GetPathRoot($fullPath).TrimEnd([char[]]@('\', '/')))) {
        throw "BackupDir 不能是根目录"
    }
    if (-not (Test-PathUnderAnyTestRoot -Path $fullPath)) {
        throw "BackupDir 不在允许的测试缓存根目录内: $fullPath"
    }
    if (Test-Path -LiteralPath $fullPath) {
        throw "BackupDir 已存在，拒绝覆盖；请使用新的备份目录: $fullPath"
    }

    # Check every existing ancestor, not only the nearest existing parent.
    $current = $fullPath
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            Assert-NoReparsePoint -Item (Get-Item -LiteralPath $current -Force -ErrorAction Stop) -Description "BackupDir 祖先路径"
        }
        $parent = Split-Path -Parent $current
        if ([string]::Equals($parent, $current, [StringComparison]::OrdinalIgnoreCase)) { break }
        $current = $parent
    }
}

function Get-Tools3000Processes {
    return @(Get-CimInstance -ClassName Win32_Process -Filter "Name = 'Tools3000.exe'" -ErrorAction Stop)
}

function Remove-TempBackupSafe {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path) -or -not (Test-Path -LiteralPath $Path)) { return }
    $fullPath = [IO.Path]::GetFullPath($Path).TrimEnd([char[]]@('\', '/'))
    if (-not (Test-PathUnderAnyTestRoot -Path $fullPath)) {
        throw "拒绝清理测试缓存根之外的临时备份: $fullPath"
    }
    Remove-Item -LiteralPath $fullPath -Recurse -Force -ErrorAction Stop
}

try {
    if (-not [string]::IsNullOrWhiteSpace($FixtureProductionDeployDir)) {
        $fixtureProduction = [IO.Path]::GetFullPath($FixtureProductionDeployDir).TrimEnd([char[]]@('\', '/'))
        if (-not (Test-PathUnderAnyTestRoot -Path $fixtureProduction)) {
            throw "FixtureProductionDeployDir 只能指向显式测试目录: $fixtureProduction"
        }
        $ExpectedDeployDir = $fixtureProduction
    }
    if ($SkipProcessCheck -and (Test-SamePath $DeployDir $ExpectedDeployDir)) {
        throw "SKIP_PROCESS_CHECK_FORBIDDEN: 生产 DeployDir 一律禁止 -SkipProcessCheck"
    }

    Assert-SafeDeployPath -Path $DeployDir
    Assert-SafeBackupPath -Path $BackupDir -Source $DeployDir

    $required = @(Get-GpuiRetainedRequiredArtifacts)
    $allowedPlugins = @(Get-GpuiRetainedPluginFiles)
    $missing = @($required | Where-Object { -not (Test-Path -LiteralPath (Join-Path $DeployDir $_) -PathType Leaf) })
    if ($missing.Count -gt 0) {
        throw "retained allowlist 不完整，缺少: $($missing -join ', ')"
    }

    $pluginsDir = Join-Path $DeployDir "plugins"
    $manifestIds = @{
        "Plugin_Capture.plugin.json" = "capture"
        "Plugin_Search.plugin.json" = "search"
        "Plugin_DialogEnhancer.plugin.json" = "dialogenhancer"
    }
    foreach ($manifestName in $manifestIds.Keys) {
        $manifestPath = Join-Path $pluginsDir $manifestName
        $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
        if ($manifest.id -ne $manifestIds[$manifestName]) {
            throw "插件 manifest id 不匹配: $manifestName（期望 $($manifestIds[$manifestName])）"
        }
    }

    $allFiles = @(Get-ChildItem -LiteralPath $DeployDir -Recurse -File -Force -ErrorAction Stop)
    $unknown = @($allFiles | Where-Object {
        $relative = Get-GpuiRelativePath -Path $_.FullName -Root $DeployDir
        Test-GpuiUnknownArtifactRelativePath -RelativePath $relative -RequiredArtifacts $required -AllowedPluginFiles $allowedPlugins
    } | ForEach-Object { Get-GpuiRelativePath -Path $_.FullName -Root $DeployDir })
    if ($unknown.Count -gt 0) {
        throw "UNKNOWN_ARTIFACT: 发现未列入 retained/dropped allowlist 的程序或插件: $($unknown -join ', ')"
    }

    $processes = @()
    if ($SkipProcessCheck) {
        Write-Host "[INFO] fixture mode: skipped live Tools3000 process query."
    } else {
        $processes = @(Get-Tools3000Processes)
    }
    $applyBlocked = $processes.Count -gt 0 -and (-not $Force -or (Test-SamePath $DeployDir $ExpectedDeployDir))
    if ($processes.Count -gt 0) {
        Write-Host "[WARN] 检测到运行中的 Tools3000（检查所有实例，PID: $(($processes | ForEach-Object ProcessId) -join ', ')）。" -ForegroundColor Yellow
        if ($applyBlocked) {
            Write-Host "[BLOCKED] Apply 已阻止：请先通过正常托盘退出；脚本绝不会停止进程。生产 deploy_dist 即使使用 -Force 也拒绝 Apply。" -ForegroundColor Red
        } else {
            Write-Host "[WARN] -Force 仅允许显式测试目录 Apply；仍不会停止这些进程。" -ForegroundColor Yellow
        }
    } else {
        Write-Host "[OK] 未发现运行中的 Tools3000 进程（检查所有实例）。"
    }

    $dropped = @(Get-GpuiDroppedArtifacts -DeployDir $DeployDir)
    $retainedOther = @($allFiles | Where-Object {
        $relative = Get-GpuiRelativePath -Path $_.FullName -Root $DeployDir
        $required -notcontains $relative -and -not (Test-GpuiDroppedRelativePath -RelativePath $relative)
    } | ForEach-Object { Get-GpuiRelativePath -Path $_.FullName -Root $DeployDir })

    Write-Host ""
    Write-Host ("模式: {0}" -f $(if ($Apply) { "APPLY（临时备份验证后提交，隔离失败补偿回滚）" } else { "DRY-RUN（不写文件）" }))
    Write-Host "DeployDir: $DeployDir"
    Write-Host "BackupDir: $BackupDir"
    Write-Host "ConfigPath: $ConfigPath（只记录路径，不读取内容、不修改）"
    Write-Host "备份计划: 先写同父目录临时备份，逐文件 SHA256 校验后重命名提交；失败清理临时备份。"
    Write-Host "保留 allowlist: Capture / Search / DialogEnhancer；Clipboard 为宿主/Rust 能力，不单独部署插件。"
    Write-Host "保留必需文件:"
    foreach ($relative in $required) { Write-Host " - $relative" }
    if ($retainedOther.Count -gt 0) {
        Write-Host "其他保留运行库/资源（不自动替换，共 $($retainedOther.Count) 个）:"
        foreach ($relative in $retainedOther) { Write-Host " - $relative" }
    }
    Write-Host "待备份并隔离到 quarantine 的明确舍去产物（共 $($dropped.Count) 个，不删除）:"
    foreach ($item in $dropped) { Write-Host " - $($item.RelativePath) [$($item.Kind)]" }

    if (-not $Apply) {
        if ($applyBlocked) {
            Write-Host "[OK] Dry-run 计划完成；当前运行进程会阻止后续 Apply。未写入任何文件。"
            exit 0
        }
        Write-Host "[OK] Dry-run 计划完成。未写入任何文件。"
        exit 0
    }
    if ($applyBlocked) {
        throw "Apply fail-closed：仍有运行中的 Tools3000（检查所有实例），请先正常退出"
    }

    $failurePhase = "backup"
    $backupParent = Split-Path -Parent $BackupDir
    New-Item -ItemType Directory -Path $backupParent -Force -ErrorAction Stop | Out-Null
    if (Test-Path -LiteralPath $BackupDir) {
        throw "BackupDir 在 Apply 开始前已存在，拒绝覆盖: $BackupDir"
    }
    $tempBackup = $BackupDir + ".tmp-" + [Guid]::NewGuid().ToString("N")
    if (Test-Path -LiteralPath $tempBackup) {
        throw "临时备份目录已存在，拒绝覆盖: $tempBackup"
    }
    Copy-Item -LiteralPath $DeployDir -Destination $tempBackup -Recurse -ErrorAction Stop
    if (-not (Test-Path -LiteralPath $tempBackup -PathType Container)) {
        throw "备份复制失败：临时备份目录不存在"
    }

    $backupFiles = @(Get-ChildItem -LiteralPath $tempBackup -Recurse -File -Force -ErrorAction Stop)
    if ($backupFiles.Count -ne $allFiles.Count) {
        throw "备份文件数量不匹配：source=$($allFiles.Count), backup=$($backupFiles.Count)"
    }
    foreach ($file in $allFiles) {
        $relative = Get-GpuiRelativePath -Path $file.FullName -Root $DeployDir
        $backupFile = Join-Path $tempBackup $relative
        if (-not (Test-Path -LiteralPath $backupFile -PathType Leaf)) {
            throw "备份校验失败，缺少文件: $relative"
        }
        $sourceHash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256 -ErrorAction Stop).Hash
        $backupHash = (Get-FileHash -LiteralPath $backupFile -Algorithm SHA256 -ErrorAction Stop).Hash
        if ($sourceHash -ne $backupHash) {
            throw "备份 SHA256 不匹配，未开始隔离: $relative"
        }
    }

    if (-not $SkipProcessCheck) {
        $latestProcesses = @(Get-Tools3000Processes)
        $latestBlocked = $latestProcesses.Count -gt 0 -and (-not $Force -or (Test-SamePath $DeployDir $ExpectedDeployDir))
        if ($latestBlocked) {
            throw "Apply fail-closed：备份期间检测到运行中的 Tools3000（检查所有实例）；未提交备份、未开始隔离"
        }
    }
    if (Test-Path -LiteralPath $BackupDir) {
        throw "BackupDir 在备份提交前已出现，拒绝覆盖: $BackupDir"
    }
    Move-Item -LiteralPath $tempBackup -Destination $BackupDir -ErrorAction Stop
    $backupCommitted = $true
    $tempBackup = ""
    Write-Host "[OK] 完整备份已通过逐文件 SHA256 校验并提交: $BackupDir"

    $failurePhase = "isolation"
    $quarantineRoot = Join-Path $BackupDir "quarantine"
    foreach ($item in $dropped) {
        $destination = Join-Path $quarantineRoot $item.RelativePath
        $destinationParent = Split-Path -Parent $destination
        New-Item -ItemType Directory -Path $destinationParent -Force -ErrorAction Stop | Out-Null
        if (Test-Path -LiteralPath $destination) {
            throw "quarantine 目标已存在，拒绝覆盖: $destination"
        }
        Move-Item -LiteralPath $item.FullPath -Destination $destination -ErrorAction Stop
        $movedItems.Add([pscustomobject]@{ Source = $item.FullPath; Destination = $destination })
        Write-Host "[OK] 已隔离: $($item.RelativePath) -> $destination"
    }

    Write-Host "[OK] 仅完成备份与可恢复隔离；未复制新 exe、未停止/启动进程、未修改配置或计划任务。" -ForegroundColor Green
    Write-Host "后续人工步骤:"
    Write-Host " 1. 在批准的部署窗口正常退出 Tools3000，并再次核对进程。"
    Write-Host " 2. 运行项目正式构建/签名/部署流程，确保整批 DLL 与 exe 同批次。"
    Write-Host " 3. 在隔离实例完成 GPUI 冒烟与宿主验收；通过后再以 --silent 启动部署目录。"
    Write-Host " 4. 如需回退，从完整备份 $BackupDir 恢复 deploy_dist（quarantine 仅作辅助）。"
    exit 0
} catch {
    $errorMessage = $_.Exception.Message
    Write-Host "[FAIL] $errorMessage" -ForegroundColor Red

    if ($failurePhase -eq "isolation") {
        $rollbackErrors = [Collections.Generic.List[string]]::new()
        for ($index = $movedItems.Count - 1; $index -ge 0; $index--) {
            $item = $movedItems[$index]
            try {
                $sourceParent = Split-Path -Parent $item.Source
                New-Item -ItemType Directory -Path $sourceParent -Force -ErrorAction Stop | Out-Null
                if (Test-Path -LiteralPath $item.Source) {
                    throw "回滚目标已存在: $($item.Source)"
                }
                Move-Item -LiteralPath $item.Destination -Destination $item.Source -ErrorAction Stop
                Write-Host "[OK] 已补偿回滚: $($item.Destination) -> $($item.Source)"
            } catch {
                $rollbackErrors.Add($_.Exception.Message)
                Write-Host "[FAIL] 回滚失败: $($_.Exception.Message)" -ForegroundColor Red
            }
        }
        if ($rollbackErrors.Count -eq 0) {
            Write-Host "[FAIL] 隔离失败，已回滚全部已移动项；DeployDir 已恢复。完整备份保留: $BackupDir" -ForegroundColor Red
        } else {
            Write-Host "[FAIL] 隔离失败且回滚不完整；DeployDir 可能已修改。完整备份保留: $BackupDir" -ForegroundColor Red
        }
    } elseif ($failurePhase -eq "backup") {
        Write-Host "[FAIL] 备份阶段失败；尚未提交最终 BackupDir，也未开始隔离 DeployDir。" -ForegroundColor Red
    } else {
        Write-Host "[FAIL] 校验阶段失败；未开始备份或隔离。" -ForegroundColor Red
    }

    if (-not $backupCommitted -and -not [string]::IsNullOrWhiteSpace($tempBackup) -and (Test-Path -LiteralPath $tempBackup)) {
        try {
            Remove-TempBackupSafe -Path $tempBackup
            Write-Host "[OK] 已清理未提交临时备份: $tempBackup"
        } catch {
            Write-Host "[FAIL] 临时备份清理失败，请人工处理: $tempBackup；原因: $($_.Exception.Message)" -ForegroundColor Red
        }
    }
    if ($backupCommitted) {
        Write-Host "[INFO] 完整备份位置: $BackupDir"
    }
    Write-Host "[INFO] 未自动停止进程、未复制新 exe、未修改配置或计划任务。"
    exit 1
}
