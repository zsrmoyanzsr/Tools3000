#!/usr/bin/env pwsh
<#
.SYNOPSIS
Read-only GPUI deployment baseline verification.
.DESCRIPTION
Never writes files, changes configuration/tasks, or starts/stops a process.
-SkipHostChecks is only for isolated fixture tests; a real baseline must omit it.
#>
param(
    [ValidateRange(1, [int]::MaxValue)]
    [int]$ExpectedPid = 25528,

    [ValidatePattern('^[0-9A-Fa-f]{64}$')]
    [string]$ExpectedConfigSha256 = "D61EA9B0EEE85DFB45F0EF0111624A95BEC970F6A6907EB6F27935EA25556FB9",

    [string]$DeployDir = "",

    [string]$ConfigPath = (Join-Path $env:LOCALAPPDATA "Tools3000\config\config.json"),

    [string]$ExpectedStartTime = "",

    [switch]$Json,

    [switch]$SkipHostChecks
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "gpui-deploy-policy.ps1")

if ([string]::IsNullOrWhiteSpace($DeployDir)) {
    $DeployDir = Join-Path (Get-GpuiProjectRoot) "deploy_dist"
}

$checks = [Collections.Generic.List[object]]::new()
$warnings = [Collections.Generic.List[object]]::new()
$failed = $false

function Add-BaselineCheck {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][ValidateSet("PASS", "FAIL", "WARN", "SKIPPED")][string]$Status,
        [Parameter(Mandatory)][string]$Message,
        [hashtable]$Details = @{}
    )
    $script:failed = $script:failed -or ($Status -eq "FAIL")
    $script:checks.Add([pscustomobject]@{
        name = $Name
        status = $Status
        message = $Message
        details = $Details
    })
}

function Add-BaselineWarning {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Reason)
    $script:warnings.Add([pscustomobject]@{ path = $Path; reason = $Reason })
}

function Get-SamePath([string]$Left, [string]$Right) {
    return [string]::Equals(
        [IO.Path]::GetFullPath($Left).TrimEnd([char[]]@('\', '/')),
        [IO.Path]::GetFullPath($Right).TrimEnd([char[]]@('\', '/')),
        [StringComparison]::OrdinalIgnoreCase
    )
}

$DeployDir = [IO.Path]::GetFullPath($DeployDir).TrimEnd([char[]]@('\', '/'))
$ConfigPath = [IO.Path]::GetFullPath($ConfigPath)
$ExpectedExe = Join-Path $DeployDir "Tools3000.exe"
$capturedAt = [DateTimeOffset]::Now.ToString("o")

if ($SkipHostChecks) {
    Add-BaselineCheck -Name "process" -Status "SKIPPED" -Message "fixture mode: PID/command line/module checks skipped"
    Add-BaselineCheck -Name "scheduledTask" -Status "SKIPPED" -Message "fixture mode: scheduled task query skipped"
} else {
    try {
        $process = Get-Process -Id $ExpectedPid -ErrorAction Stop
        try {
            $processPath = $process.Path
        } catch {
            $processPath = $null
        }
        $cimProcess = Get-CimInstance -ClassName Win32_Process -Filter "ProcessId = $ExpectedPid" -ErrorAction Stop
        $commandLine = if ($null -ne $cimProcess) { [string]$cimProcess.CommandLine } else { "" }
        $startTime = try { $process.StartTime.ToString("o") } catch { "UNAVAILABLE" }
        $startTimeProvided = -not [string]::IsNullOrWhiteSpace($ExpectedStartTime)
        $startTimeMatches = Test-GpuiStartTimeMatch -ActualStartTime $startTime -ExpectedStartTime $ExpectedStartTime
        $pathMatches = -not [string]::IsNullOrWhiteSpace($processPath) -and (Get-SamePath $processPath $ExpectedExe)
        $silentMatches = [regex]::IsMatch($commandLine, '(?:^|\s)--silent(?:\s|$)')
        $processPass = $pathMatches -and $silentMatches -and $startTime -ne "UNAVAILABLE" -and $startTimeMatches
        Add-BaselineCheck -Name "process" -Status $(if ($processPass) { "PASS" } else { "FAIL" }) `
            -Message $(if ($processPass) {
                if ($startTimeProvided) { "PID、可执行路径、--silent 与启动时间均符合基线" }
                else { "PID、可执行路径、--silent 与启动时间可读；未提供 ExpectedStartTime，未比较启动时间" }
            } else {
                "PID 存在，但路径、命令行、启动时间可读性或 ExpectedStartTime 比较失败"
            }) -Details @{
                expectedPid = $ExpectedPid
                executablePath = $processPath
                expectedExecutablePath = $ExpectedExe
                commandLine = $commandLine
                startTime = $startTime
                expectedStartTime = $ExpectedStartTime
                startTimeCompared = $startTimeProvided
            }

        try {
            $modules = @($process.Modules)
            $moduleBaseline = Get-GpuiModuleBaseline -Modules $modules -DeployDir $DeployDir
            $banned = @($moduleBaseline.bannedModules)
            Add-BaselineCheck -Name "loadedModules" -Status $(if ($banned.Count -eq 0) { "PASS" } else { "FAIL" }) `
                -Message $(if ($banned.Count -eq 0) { "已加载模块中未发现 WebView2 或 GPUI 舍去模块/程序" } else {
                    "已加载模块中发现禁用模块: $($banned -join ', ')"
                }) -Details @{
                    moduleCount = $moduleBaseline.moduleCount
                    bannedModules = $banned
                }
            $pluginWarnings = [int]$moduleBaseline.retainedPluginWarningCount
            Add-BaselineCheck -Name "retainedPluginModules" -Status $(if ($pluginWarnings -eq 0) { "PASS" } else { "WARN" }) `
                -Message $(if ($pluginWarnings -eq 0) { "Capture/Search/DialogEnhancer 均从预期 plugins 目录加载" } else {
                    "有 $pluginWarnings 个保留插件未加载或未从预期目录加载；详见 JSON"
                }) -Details @{ plugins = $moduleBaseline.retainedPluginChecks }
        } catch {
            Add-BaselineCheck -Name "loadedModules" -Status "FAIL" `
                -Message "模块枚举失败，不能把无结果当作未加载" -Details @{ error = $_.Exception.Message }
            Add-BaselineCheck -Name "retainedPluginModules" -Status "SKIPPED" `
                -Message "模块枚举失败，保留插件加载路径未验证" -Details @{ error = $_.Exception.Message }
        }
    } catch {
        Add-BaselineCheck -Name "process" -Status "FAIL" -Message "无法读取预期 PID 或命令行" `
            -Details @{ expectedPid = $ExpectedPid; error = $_.Exception.Message }
    }

    try {
        $tasks = @(Get-ScheduledTask -TaskPath "\Tools3000\" -ErrorAction Stop | Where-Object TaskName -eq "Autorun for Admin")
        if ($tasks.Count -eq 0) {
            Add-BaselineCheck -Name "scheduledTask" -Status "FAIL" -Message "计划任务不存在: \Tools3000\Autorun for Admin"
        } else {
            $taskDetails = @($tasks | ForEach-Object {
                $actions = @($_.Actions | ForEach-Object {
                    [pscustomobject]@{
                        execute = $_.Execute
                        arguments = $_.Arguments
                        workingDirectory = $_.WorkingDirectory
                    }
                })
                [pscustomobject]@{
                    taskName = $_.TaskName
                    taskPath = $_.TaskPath
                    state = [string]$_.State
                    actions = $actions
                }
            })
            $allMatch = $true
            foreach ($task in $tasks) {
                if ([string]$task.State -ne "Ready" -or @($task.Actions).Count -eq 0) {
                    $allMatch = $false
                }
                foreach ($action in $task.Actions) {
                    if (-not (Test-GpuiScheduledTaskAction -Action $action -ExpectedExecutable $ExpectedExe -ExpectedWorkingDirectory $DeployDir)) {
                        $allMatch = $false
                    }
                }
            }
            Add-BaselineCheck -Name "scheduledTask" -Status $(if ($allMatch) { "PASS" } else { "FAIL" }) `
                -Message $(if ($allMatch) { "计划任务 Ready，目标、--silent 参数与工作目录正确" } else {
                    "计划任务状态、目标、参数或工作目录不符合基线"
                }) -Details @{ tasks = $taskDetails }
        }
    } catch {
        Add-BaselineCheck -Name "scheduledTask" -Status "FAIL" -Message "计划任务查询失败" -Details @{ error = $_.Exception.Message }
    }
}

try {
    if (-not (Test-Path -LiteralPath $ConfigPath -PathType Leaf)) {
        Add-BaselineCheck -Name "configSha256" -Status "FAIL" -Message "配置文件不存在" -Details @{
            path = $ConfigPath; status = "MISSING"
        }
    } else {
        $configFile = Get-Item -LiteralPath $ConfigPath -ErrorAction Stop
        $actualHash = (Get-FileHash -LiteralPath $ConfigPath -Algorithm SHA256 -ErrorAction Stop).Hash
        $hashMatches = [string]::Equals($actualHash, $ExpectedConfigSha256, [StringComparison]::OrdinalIgnoreCase)
        Add-BaselineCheck -Name "configSha256" -Status $(if ($hashMatches) { "PASS" } else { "FAIL" }) `
            -Message $(if ($hashMatches) { "配置 SHA256 MATCH（未写入配置）" } else {
                "配置 SHA256 DRIFT（仅报告，未写入配置）"
            }) -Details @{
                path = $ConfigPath
                status = if ($hashMatches) { "MATCH" } else { "DRIFT" }
                expectedSha256 = $ExpectedConfigSha256
                actualSha256 = $actualHash
                lengthBytes = $configFile.Length
                lastWriteTime = $configFile.LastWriteTime.ToString("o")
            }
    }
} catch {
    Add-BaselineCheck -Name "configSha256" -Status "FAIL" -Message "配置哈希读取失败（未写入配置）" `
        -Details @{ path = $ConfigPath; error = $_.Exception.Message }
}

try {
    $exe = Get-Item -LiteralPath $ExpectedExe -ErrorAction Stop
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo($ExpectedExe)
    Add-BaselineCheck -Name "deployExecutable" -Status "PASS" -Message "deploy_dist\Tools3000.exe 存在" -Details @{
        path = $ExpectedExe
        lengthBytes = $exe.Length
        lastWriteTime = $exe.LastWriteTime.ToString("o")
        fileVersion = $version.FileVersion
        productVersion = $version.ProductVersion
    }
} catch {
    Add-BaselineCheck -Name "deployExecutable" -Status "FAIL" -Message "deploy_dist\Tools3000.exe 不存在或无法读取" `
        -Details @{ path = $ExpectedExe; error = $_.Exception.Message }
}

try {
    $dropped = @(Get-GpuiDroppedArtifacts -DeployDir $DeployDir)
    foreach ($item in $dropped) {
        Add-BaselineWarning -Path $item.RelativePath -Reason "GPUI 舍去产物或旧 WebView 残留；仅警告，未删除"
    }
    Add-BaselineCheck -Name "droppedArtifacts" -Status $(if ($dropped.Count -eq 0) { "PASS" } else { "WARN" }) `
        -Message $(if ($dropped.Count -eq 0) { "未发现舍去产物" } else {
            "发现 $($dropped.Count) 个待隔离/清理的舍去产物；未修改部署目录"
        }) -Details @{ artifacts = $dropped }
} catch {
    Add-BaselineCheck -Name "droppedArtifacts" -Status "FAIL" -Message "部署目录残留扫描失败" `
        -Details @{ deployDir = $DeployDir; error = $_.Exception.Message }
}

$result = [ordered]@{
    schemaVersion = 1
    capturedAt = $capturedAt
    mode = if ($SkipHostChecks) { "fixture" } else { "read-only-host-baseline" }
    overallStatus = if ($failed) { "FAIL" } else { "PASS" }
    exitCode = if ($failed) { 1 } else { 0 }
    expectedPid = $ExpectedPid
    deployDir = $DeployDir
    configPath = $ConfigPath
    checks = @($checks)
    warnings = @($warnings)
}

if ($Json) {
    $result | ConvertTo-Json -Depth 10
} else {
    Write-Host "GPUI 只读基线核对（$capturedAt）"
    foreach ($check in $checks) {
        Write-Host ("[{0}] {1}: {2}" -f $check.status, $check.name, $check.message)
    }
    if ($warnings.Count -gt 0) {
        Write-Host "舍去产物 WARN 清单（未删除）:"
        foreach ($warning in $warnings) {
            Write-Host (" - {0}: {1}" -f $warning.path, $warning.reason)
        }
    }
    Write-Host ("总结: {0}（exit {1}）" -f $result.overallStatus, $result.exitCode)
}
exit [int]$result.exitCode
