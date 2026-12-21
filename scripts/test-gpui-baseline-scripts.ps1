#!/usr/bin/env pwsh

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Policy = Join-Path $PSScriptRoot "gpui-deploy-policy.ps1"
. $Policy
$WorktreeRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot)).TrimEnd([char[]]@('\', '/'))
$CacheRoot = Join-Path $WorktreeRoot ".tools3000-test-cache"
$FixtureRoot = Join-Path $CacheRoot ("gpui-baseline-test-" + [Guid]::NewGuid().ToString("N"))
$DeployDir = Join-Path $FixtureRoot "deploy_dist"
$BackupDir = Join-Path $FixtureRoot "backup"
$ConfigPath = Join-Path $FixtureRoot "config.json"
$Verifier = Join-Path $PSScriptRoot "verify-gpui-baseline.ps1"
$Prepare = Join-Path $PSScriptRoot "prepare-gpui-deploy.ps1"
$HostExe = (Get-Process -Id $PID).Path
$createdLinks = [Collections.Generic.List[string]]::new()

$script:passed = 0

function Invoke-CapturedPowerShell {
    param([string]$Script, [hashtable]$Arguments)
    $argumentList = @("-NoProfile", "-File", $Script)
    foreach ($key in $Arguments.Keys) {
        if ($Arguments[$key] -is [bool]) {
            if ($Arguments[$key]) { $argumentList += "-$key" }
        } else {
            $argumentList += "-$key"
            $argumentList += [string]$Arguments[$key]
        }
    }
    $lines = @(& $HostExe @argumentList 2>&1 | ForEach-Object { $_.ToString() })
    return [pscustomobject]@{ ExitCode = $LASTEXITCODE; Text = ($lines -join "`n") }
}

function Assert-Test {
    param([Parameter(Mandatory)][bool]$Condition, [Parameter(Mandatory)][string]$Message)
    if (-not $Condition) { throw $Message }
    $script:passed++
    Write-Host "[OK] $Message"
}

function New-FixtureFile {
    param([string]$RelativePath, [string]$Content = "fixture")
    $path = Join-Path $DeployDir $RelativePath
    $parent = Split-Path -Parent $path
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    [IO.File]::WriteAllText($path, $Content, [Text.UTF8Encoding]::new($false))
}

function New-TestLink {
    param([string]$Target, [string]$Link, [ValidateSet("SymbolicLink", "Junction")][string]$Type)
    New-Item -ItemType $Type -Path $Link -Target $Target -ErrorAction Stop | Out-Null
    $createdLinks.Add($Link)
}

function Remove-TestLink {
    param([string]$Link)
    if (-not (Test-Path -LiteralPath $Link)) { return }
    $item = Get-Item -LiteralPath $Link -Force -ErrorAction Stop
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) {
        throw "Refusing to remove a non-reparse test path: $Link"
    }
    if ($item.PSIsContainer) {
        [IO.Directory]::Delete($Link, $false)
    } else {
        [IO.File]::Delete($Link)
    }
}

try {
    New-Item -ItemType Directory -Path $FixtureRoot -Force | Out-Null

    foreach ($script in @($Policy, $Verifier, $Prepare, (Join-Path $PSScriptRoot "test-gpui-baseline-scripts.ps1"))) {
        $tokens = $null
        $errors = $null
        [void][Management.Automation.Language.Parser]::ParseFile($script, [ref]$tokens, [ref]$errors)
        Assert-Test -Condition ($errors.Count -eq 0) -Message "PowerShell AST: $(Split-Path -Leaf $script)"
    }

    foreach ($droppedModule in @(
        "WebView2Loader.dll", "Plugin_Keycast.dll", "Plugin_Gesture.dll", "Plugin_HotCorner.dll",
        "Plugin_QuickLook.dll", "Plugin_TextExpander.dll", "Plugin_KeyboardRemapper.dll",
        "Plugin_WindowManager.dll", "Plugin_FileLocksmith.dll", "Plugin_PicasaViewer.dll",
        "Plugin_RemoteBoost.dll", "Tools3000_WindowKit.exe", "Tools3000_Update.exe"
    )) {
        Assert-Test -Condition (Test-GpuiDroppedModuleName -Name $droppedModule) -Message "dropped module classified: $droppedModule"
    }
    Assert-Test -Condition (-not (Test-GpuiDroppedModuleName -Name "Plugin_Capture.dll")) -Message "retained module is not classified as dropped"

    $expectedCapture = Join-Path (Join-Path $DeployDir "plugins") "Plugin_Capture.dll"
    $fakeModules = @(
        [pscustomobject]@{ ModuleName = "Plugin_Keycast.dll"; FileName = "C:\fixture\Plugin_Keycast.dll" },
        [pscustomobject]@{ ModuleName = "Plugin_Capture.dll"; FileName = $expectedCapture }
    )
    $moduleBaseline = Get-GpuiModuleBaseline -Modules $fakeModules -DeployDir $DeployDir
    Assert-Test -Condition ($moduleBaseline.bannedModules -contains "Plugin_Keycast.dll") -Message "loaded dropped plugin is banned"
    $captureModule = @($moduleBaseline.retainedPluginChecks | Where-Object module -eq "Plugin_Capture.dll")[0]
    Assert-Test -Condition ($captureModule.status -eq "PASS") -Message "retained plugin accepts expected directory"
    Assert-Test -Condition ($moduleBaseline.retainedPluginWarningCount -eq 2) -Message "missing retained plugins produce warnings"

    $taskAction = [pscustomobject]@{
        Execute = Join-Path $DeployDir "Tools3000.exe"
        Arguments = "--silent"
        WorkingDirectory = $DeployDir
    }
    Assert-Test -Condition (Test-GpuiScheduledTaskAction -Action $taskAction -ExpectedExecutable $taskAction.Execute -ExpectedWorkingDirectory $DeployDir) -Message "scheduled task action accepts expected working directory"
    $badTaskAction = [pscustomobject]@{
        Execute = $taskAction.Execute
        Arguments = "--silent"
        WorkingDirectory = $FixtureRoot
    }
    Assert-Test -Condition (-not (Test-GpuiScheduledTaskAction -Action $badTaskAction -ExpectedExecutable $taskAction.Execute -ExpectedWorkingDirectory $DeployDir)) -Message "scheduled task action rejects wrong working directory"
    Assert-Test -Condition (Test-GpuiStartTimeMatch -ActualStartTime "2026-12-21T20:22:46.1711203+08:00" -ExpectedStartTime "2026-12-21T20:22:46.1711203+08:00") -Message "start time comparison accepts baseline"
    Assert-Test -Condition (-not (Test-GpuiStartTimeMatch -ActualStartTime "2026-12-21T20:22:46.1711203+08:00" -ExpectedStartTime "2026-12-21T20:22:48.1711203+08:00")) -Message "start time comparison rejects drift"

    foreach ($required in @(Get-GpuiRetainedRequiredArtifacts)) {
        New-FixtureFile -RelativePath $required
    }
    New-FixtureFile -RelativePath "resources\keep.txt"
    New-FixtureFile -RelativePath "third_party_runtime.dll"
    New-FixtureFile -RelativePath "Tools3000_WindowKit.exe"
    New-FixtureFile -RelativePath "plugins\Plugin_Keycast.dll"
    New-FixtureFile -RelativePath "plugins\Plugin_Keycast.plugin.json" '{"id":"keycast"}'
    New-FixtureFile -RelativePath "plugins\Plugin_Gesture.dll"
    New-FixtureFile -RelativePath "ui\index.html" "<html></html>"
    New-FixtureFile -RelativePath "WebView2Loader.dll"
    foreach ($droppedName in @(
        "Tools3000_HotCorner.exe", "Tools3000_WindowManager.exe", "Tools3000_Remote.exe",
        "Tools3000_PicasaViewer.exe", "Tools3000_Feedback.exe", "Tools3000_Update.exe",
        "Plugin_RemoteBoost.dll", "Plugin_Feedback.dll", "Plugin_Picasa_Viewer.dll"
    )) {
        New-FixtureFile -RelativePath $droppedName
    }
    New-FixtureFile -RelativePath "update.json" '{"version":"fixture"}'
    New-FixtureFile -RelativePath "updates\manifest.json" '{"version":"fixture"}'

    $manifests = @{
        "Plugin_Capture.plugin.json" = "capture"
        "Plugin_Search.plugin.json" = "search"
        "Plugin_DialogEnhancer.plugin.json" = "dialogenhancer"
    }
    foreach ($name in $manifests.Keys) {
        New-FixtureFile -RelativePath (Join-Path "plugins" $name) ('{"id":"' + $manifests[$name] + '"}')
    }
    $configText = '{"fixture":true}'
    [IO.File]::WriteAllText($ConfigPath, $configText, [Text.UTF8Encoding]::new($false))
    $configHash = (Get-FileHash -LiteralPath $ConfigPath -Algorithm SHA256).Hash

    $match = Invoke-CapturedPowerShell -Script $Verifier -Arguments @{
        DeployDir = $DeployDir
        ConfigPath = $ConfigPath
        ExpectedConfigSha256 = $configHash
        Json = $true
        SkipHostChecks = $true
    }
    Assert-Test -Condition ($match.ExitCode -eq 0) -Message "fixture baseline MATCH exits 0"
    $matchJson = $match.Text | ConvertFrom-Json
    Assert-Test -Condition ($matchJson.overallStatus -eq "PASS") -Message "fixture baseline overall PASS"
    $configCheck = @($matchJson.checks | Where-Object name -eq "configSha256")[0]
    Assert-Test -Condition ($configCheck.details.status -eq "MATCH") -Message "configuration reports MATCH"
    $droppedPaths = @($matchJson.warnings | ForEach-Object path)
    foreach ($expected in @(
        "Tools3000_WindowKit.exe", "plugins\Plugin_Keycast.dll", "plugins\Plugin_Gesture.dll", "ui", "WebView2Loader.dll",
        "Tools3000_HotCorner.exe", "Tools3000_WindowManager.exe", "Tools3000_Remote.exe", "Tools3000_PicasaViewer.exe",
        "Tools3000_Feedback.exe", "Tools3000_Update.exe", "Plugin_RemoteBoost.dll", "Plugin_Feedback.dll", "Plugin_Picasa_Viewer.dll"
    )) {
        Assert-Test -Condition ($droppedPaths -contains $expected) -Message "dropped artifact listed: $expected"
    }
    Assert-Test -Condition ($droppedPaths -notcontains "update.json" -and $droppedPaths -notcontains "updates\manifest.json") -Message "local update manifests are not dropped"

    $drift = Invoke-CapturedPowerShell -Script $Verifier -Arguments @{
        DeployDir = $DeployDir
        ConfigPath = $ConfigPath
        ExpectedConfigSha256 = ("0" * 64)
        Json = $true
        SkipHostChecks = $true
    }
    Assert-Test -Condition ($drift.ExitCode -eq 1) -Message "fixture baseline DRIFT exits 1"
    $driftJson = $drift.Text | ConvertFrom-Json
    $driftCheck = @($driftJson.checks | Where-Object name -eq "configSha256")[0]
    Assert-Test -Condition ($driftCheck.details.status -eq "DRIFT") -Message "configuration reports DRIFT"

    $missingConfig = Invoke-CapturedPowerShell -Script $Verifier -Arguments @{
        DeployDir = $DeployDir
        ConfigPath = (Join-Path $FixtureRoot "missing-config.json")
        ExpectedConfigSha256 = $configHash
        Json = $true
        SkipHostChecks = $true
    }
    Assert-Test -Condition ($missingConfig.ExitCode -eq 1) -Message "missing configuration exits 1"
    $missingJson = $missingConfig.Text | ConvertFrom-Json
    $missingCheck = @($missingJson.checks | Where-Object name -eq "configSha256")[0]
    Assert-Test -Condition ($missingCheck.details.status -eq "MISSING") -Message "missing configuration reports MISSING"

    $dryRun = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir
        BackupDir = $BackupDir
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
    }
    Assert-Test -Condition ($dryRun.ExitCode -eq 0) -Message "dry-run exits 0"
    Assert-Test -Condition ($dryRun.Text.Contains("DRY-RUN（不写文件）")) -Message "dry-run is the default mode"
    Assert-Test -Condition ($dryRun.Text.Contains("备份计划:") -and $dryRun.Text.Contains("quarantine")) -Message "dry-run reports backup and quarantine plan"
    Assert-Test -Condition ($dryRun.Text.Contains("Tools3000_WindowKit.exe") -and $dryRun.Text.Contains("Plugin_Keycast.dll")) -Message "dry-run lists dropped artifacts"
    Assert-Test -Condition (-not (Test-Path -LiteralPath $BackupDir)) -Message "dry-run creates no backup"
    Assert-Test -Condition ((Get-FileHash -LiteralPath $ConfigPath -Algorithm SHA256).Hash -eq $configHash) -Message "dry-run leaves configuration hash unchanged"
    Assert-Test -Condition (Test-Path -LiteralPath (Join-Path $DeployDir "Tools3000_WindowKit.exe")) -Message "dry-run leaves dropped files in place"

    $productionSkip = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir
        FixtureProductionDeployDir = $DeployDir
        BackupDir = $BackupDir
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
        Apply = $true
    }
    Assert-Test -Condition ($productionSkip.ExitCode -eq 1) -Message "production path rejects SkipProcessCheck"
    Assert-Test -Condition ($productionSkip.Text.Contains("SKIP_PROCESS_CHECK_FORBIDDEN")) -Message "production SkipProcessCheck rejection is readable"

    $rootReject = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = "C:/"
        BackupDir = $BackupDir
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
    }
    Assert-Test -Condition ($rootReject.ExitCode -eq 1) -Message "root DeployDir is rejected"
    Assert-Test -Condition ($rootReject.Text.Contains("PATH_ROOT_REJECTED")) -Message "root rejection is readable"

    $nestedBackup = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir
        BackupDir = (Join-Path $DeployDir "nested-backup")
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
    }
    Assert-Test -Condition ($nestedBackup.ExitCode -eq 1) -Message "BackupDir inside DeployDir is rejected"
    Assert-Test -Condition ($nestedBackup.Text.Contains("BACKUP_INSIDE_DEPLOY")) -Message "nested backup rejection is readable"

    $parentBackup = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir
        BackupDir = $FixtureRoot
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
    }
    Assert-Test -Condition ($parentBackup.ExitCode -eq 1) -Message "DeployDir inside BackupDir is rejected"
    Assert-Test -Condition ($parentBackup.Text.Contains("DEPLOY_INSIDE_BACKUP")) -Message "parent backup rejection is readable"

    New-FixtureFile -RelativePath "Tools3000_Unknown.exe"
    $unknownExe = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $BackupDir; ConfigPath = $ConfigPath; SkipProcessCheck = $true
    }
    Assert-Test -Condition ($unknownExe.ExitCode -eq 1) -Message "unknown root executable fails closed"
    Assert-Test -Condition ($unknownExe.Text.Contains("UNKNOWN_ARTIFACT") -and $unknownExe.Text.Contains("Tools3000_Unknown.exe")) -Message "unknown root executable is named"
    Remove-Item -LiteralPath (Join-Path $DeployDir "Tools3000_Unknown.exe") -Force

    New-FixtureFile -RelativePath "Plugin_Unknown.dll"
    $unknownRootPlugin = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $BackupDir; ConfigPath = $ConfigPath; SkipProcessCheck = $true
    }
    Assert-Test -Condition ($unknownRootPlugin.ExitCode -eq 1) -Message "unknown root plugin fails closed"
    Assert-Test -Condition ($unknownRootPlugin.Text.Contains("UNKNOWN_ARTIFACT") -and $unknownRootPlugin.Text.Contains("Plugin_Unknown.dll")) -Message "unknown root plugin is named"
    Remove-Item -LiteralPath (Join-Path $DeployDir "Plugin_Unknown.dll") -Force

    $missingRetainedPath = Join-Path $DeployDir "plugins\Plugin_Search.dll"
    Remove-Item -LiteralPath $missingRetainedPath -Force
    $missingRetained = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $BackupDir; ConfigPath = $ConfigPath; SkipProcessCheck = $true
    }
    Assert-Test -Condition ($missingRetained.ExitCode -eq 1) -Message "missing retained artifact fails closed"
    Assert-Test -Condition ($missingRetained.Text.Contains("Plugin_Search.dll")) -Message "missing retained artifact is named"
    New-FixtureFile -RelativePath "plugins\Plugin_Search.dll"

    New-FixtureFile -RelativePath "plugins\Plugin_Unknown.dll"
    $unknownPlugin = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $BackupDir; ConfigPath = $ConfigPath; SkipProcessCheck = $true
    }
    Assert-Test -Condition ($unknownPlugin.ExitCode -eq 1) -Message "unknown plugin fails retained allowlist"
    Assert-Test -Condition ($unknownPlugin.Text.Contains("Plugin_Unknown.dll")) -Message "unknown plugin is named"
    Remove-Item -LiteralPath (Join-Path $DeployDir "plugins\Plugin_Unknown.dll") -Force

    $outsideFile = Join-Path $FixtureRoot "outside.txt"
    [IO.File]::WriteAllText($outsideFile, "outside", [Text.UTF8Encoding]::new($false))
    $fileLink = Join-Path $DeployDir "linked-file.txt"
    New-TestLink -Target $outsideFile -Link $fileLink -Type SymbolicLink
    $fileLinkReject = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $BackupDir; ConfigPath = $ConfigPath; SkipProcessCheck = $true
    }
    Assert-Test -Condition ($fileLinkReject.ExitCode -eq 1) -Message "file-level symlink in DeployDir is rejected"
    Assert-Test -Condition ($fileLinkReject.Text.Contains("重解析点")) -Message "file symlink rejection is readable"
    Remove-TestLink -Link $fileLink

    $realCache = Join-Path $FixtureRoot "real-cache"
    New-Item -ItemType Directory -Path $realCache -Force | Out-Null
    $linkedCache = Join-Path $CacheRoot ("gpui-cache-link-" + [Guid]::NewGuid().ToString("N"))
    New-TestLink -Target $realCache -Link $linkedCache -Type Junction
    $cacheLinkReject = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir
        BackupDir = (Join-Path $linkedCache "nested-backup")
        ConfigPath = $ConfigPath
        SkipProcessCheck = $true
    }
    Assert-Test -Condition ($cacheLinkReject.ExitCode -eq 1) -Message "reparse point in BackupDir ancestors is rejected"
    Assert-Test -Condition ($cacheLinkReject.Text.Contains("重解析点")) -Message "backup ancestor reparse rejection is readable"
    Remove-TestLink -Link $linkedCache

    # Force Copy-Item to fail after the temporary backup directory is created.
    $failedBackup = Join-Path $FixtureRoot "failed-backup"
    $corePath = Join-Path $DeployDir "Tools3000Core.dll"
    $lock = [IO.File]::Open($corePath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::None)
    try {
        $backupFailure = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
            DeployDir = $DeployDir; BackupDir = $failedBackup; ConfigPath = $ConfigPath; SkipProcessCheck = $true; Apply = $true
        }
    } finally {
        $lock.Dispose()
    }
    Assert-Test -Condition ($backupFailure.ExitCode -eq 1) -Message "fixture Apply backup failure exits 1"
    Assert-Test -Condition ($backupFailure.Text.Contains("备份阶段失败")) -Message "backup failure phase is reported"
    Assert-Test -Condition (-not (Test-Path -LiteralPath $failedBackup)) -Message "failed backup is not committed"
    Assert-Test -Condition (@(Get-ChildItem -LiteralPath $FixtureRoot -Directory -Filter "failed-backup.tmp-*").Count -eq 0) -Message "failed temporary backup is cleaned"
    Assert-Test -Condition (Test-Path -LiteralPath $corePath) -Message "backup failure leaves source intact"

    # Allow backup reads but deny rename/delete on the second dropped item.
    # Gesture sorts first and must be compensated back when Keycast cannot move.
    $rollbackBackup = Join-Path $FixtureRoot "rollback-backup"
    $keycastPath = Join-Path $DeployDir "plugins\Plugin_Keycast.dll"
    $lock = [IO.File]::Open($keycastPath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try {
        $rollbackFailure = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
            DeployDir = $DeployDir; BackupDir = $rollbackBackup; ConfigPath = $ConfigPath; SkipProcessCheck = $true; Apply = $true
        }
    } finally {
        $lock.Dispose()
    }
    Assert-Test -Condition ($rollbackFailure.ExitCode -eq 1) -Message "fixture Apply isolation failure exits 1"
    Assert-Test -Condition ($rollbackFailure.Text.Contains("已回滚全部已移动项")) -Message "isolation failure reports successful rollback"
    Assert-Test -Condition (Test-Path -LiteralPath (Join-Path $DeployDir "plugins\Plugin_Gesture.dll")) -Message "rollback restores first moved artifact"
    Assert-Test -Condition (Test-Path -LiteralPath $keycastPath) -Message "locked second artifact remains in DeployDir"
    Assert-Test -Condition (Test-Path -LiteralPath $rollbackBackup) -Message "rollback preserves committed full backup"
    Assert-Test -Condition (@(Get-ChildItem -LiteralPath $FixtureRoot -Directory -Filter "rollback-backup.tmp-*").Count -eq 0) -Message "rollback leaves no temporary backup"

    $successBackup = Join-Path $FixtureRoot "success-backup"
    $applySuccess = Invoke-CapturedPowerShell -Script $Prepare -Arguments @{
        DeployDir = $DeployDir; BackupDir = $successBackup; ConfigPath = $ConfigPath; SkipProcessCheck = $true; Apply = $true
    }
    Assert-Test -Condition ($applySuccess.ExitCode -eq 0) -Message "fixture Apply succeeds"
    Assert-Test -Condition (Test-Path -LiteralPath $successBackup) -Message "successful backup is committed"
    Assert-Test -Condition (@(Get-ChildItem -LiteralPath $FixtureRoot -Directory -Filter "success-backup.tmp-*").Count -eq 0) -Message "successful Apply leaves no temporary backup"
    Assert-Test -Condition (-not (Test-Path -LiteralPath (Join-Path $DeployDir "Tools3000_WindowKit.exe"))) -Message "successful Apply isolates dropped executable"
    Assert-Test -Condition (Test-Path -LiteralPath (Join-Path $successBackup "quarantine\plugins\Plugin_Keycast.dll")) -Message "successful Apply quarantines dropped plugin"
    Assert-Test -Condition (Test-Path -LiteralPath (Join-Path $successBackup "Tools3000_WindowKit.exe")) -Message "full backup retains pre-isolation artifact"
    Assert-Test -Condition (Test-Path -LiteralPath (Join-Path $DeployDir "Tools3000.exe")) -Message "successful Apply retains main executable"
    Assert-Test -Condition ((Get-FileHash -LiteralPath $ConfigPath -Algorithm SHA256).Hash -eq $configHash) -Message "fixture Apply leaves configuration unchanged"

    Write-Host "[OK] All $script:passed GPUI baseline/preparation fixture assertions passed."
} finally {
    foreach ($link in $createdLinks) {
        try { Remove-TestLink -Link $link } catch { Write-Host "[WARN] Link cleanup failed: $link; $($_.Exception.Message)" }
    }
    $resolvedFixture = [IO.Path]::GetFullPath($FixtureRoot)
    $resolvedCache = [IO.Path]::GetFullPath($CacheRoot).TrimEnd([char[]]@('\', '/'))
    if ($resolvedFixture.StartsWith($resolvedCache + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -and
        (Test-Path -LiteralPath $resolvedFixture)) {
        Remove-Item -LiteralPath $resolvedFixture -Recurse -Force
        Write-Host "[OK] Temporary fixture cleaned: $resolvedFixture"
    }
}
