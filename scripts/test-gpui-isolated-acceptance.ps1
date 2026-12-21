#!/usr/bin/env pwsh
#requires -Version 5.1
<#
.SYNOPSIS
Self-cleaning fixture tests for run-gpui-isolated-acceptance.ps1.

.DESCRIPTION
Never starts Tools3000.exe and never reads real user configuration. Exercises
path policy, dry-run behavior, command/environment/config construction, pure
window/module/log filters, and the cleanup identity boundary with mock objects.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$runnerPath = Join-Path $PSScriptRoot "run-gpui-isolated-acceptance.ps1"
. $runnerPath

$script:FixtureAssertions = 0
$script:FixtureFailures = 0

function Assert-Fixture {
    param([Parameter(Mandatory)][bool]$Condition, [Parameter(Mandatory)][string]$Message)
    $script:FixtureAssertions++
    if (-not $Condition) {
        $script:FixtureFailures++
        Write-Host "[FAIL] $Message" -ForegroundColor Red
    }
}

function Assert-FixtureThrows {
    param([Parameter(Mandatory)][scriptblock]$Action, [Parameter(Mandatory)][string]$Message)
    $threw = $false
    try { & $Action | Out-Null } catch { $threw = $true }
    Assert-Fixture $threw $Message
}

$fixtureRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("tools3000_gpui_acceptance_fixture_" + $PID + "_" + [guid]::NewGuid().ToString("N"))
try {
    $null = New-Item -ItemType Directory -Path $fixtureRoot
    $allowedExe = Join-Path $fixtureRoot "build\gpui-test\Tools3000.exe"
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $allowedExe)
    [System.IO.File]::WriteAllBytes($allowedExe, [byte[]]@(0x4D, 0x5A))

    # Path policy: deploy_dist, arbitrary production copies/config, and links to
    # forbidden paths must all be rejected before any process API is involved.
    $deployExe = Join-Path $fixtureRoot "deploy_dist\Tools3000.exe"
    $productionExe = Join-Path $fixtureRoot "installed\Tools3000.exe"
    $realConfig = Join-Path $fixtureRoot "config.json"
    Assert-FixtureThrows { Assert-AllowedTestExecutable $deployExe } "deploy_dist path was not rejected"
    Assert-FixtureThrows { Assert-AllowedTestExecutable $productionExe } "arbitrary production executable path was not rejected"
    Assert-FixtureThrows { Assert-AllowedTestExecutable $realConfig } "real configuration path was not rejected"
    Assert-Fixture ((Assert-AllowedTestExecutable $allowedExe) -ieq $allowedExe) "explicit gpui-test executable was rejected"

    $linkExe = Join-Path $fixtureRoot "build\gpui-test-link\Tools3000.exe"
    $null = New-Item -ItemType Directory -Path (Join-Path $fixtureRoot "deploy_dist")
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $linkExe)
    $null = New-Item -ItemType Junction -Path (Split-Path -Parent $linkExe) -Target (Join-Path $fixtureRoot "deploy_dist")
    Assert-FixtureThrows { Assert-AllowedTestExecutable $linkExe } "junction resolving into deploy_dist was not rejected"

    # Dry-run is also exercised as a real child invocation: no sandbox output may
    # appear, and the missing default executable is only reported, never started.
    $before = @(Get-ChildItem -LiteralPath $fixtureRoot -Recurse -Force | ForEach-Object FullName)
    $dryRun = Invoke-GpuiAcceptanceMain -ExePath (Join-Path $fixtureRoot "build\gpui-test-dry-run\Tools3000.exe") -Mode auto -Silent
    Assert-Fixture ($dryRun.ExitCode -eq 0) "dry-run returned non-zero"
    Assert-Fixture (-not (Test-Path -LiteralPath $dryRun.Plan.SandboxRoot)) "dry-run created its planned sandbox"
    $showLauncherDryRun = Invoke-GpuiAcceptanceMain -ExePath $allowedExe -Mode gpui -ShowLauncher
    Assert-Fixture (($showLauncherDryRun.Arguments -join ' ') -ceq "--lifecycle-test-instance --no-elevate --gpui=gpui") "ShowLauncher dry-run changed the default arguments"
    Assert-FixtureThrows { Invoke-GpuiAcceptanceMain -ExePath $allowedExe -Silent -ShowLauncher } "Silent and ShowLauncher were not rejected together"
    $childOutput = & (Get-Process -Id $PID).Path -NoProfile -File $runnerPath -ExePath $allowedExe -Mode win32 -Silent 2>&1
    $childExit = $LASTEXITCODE
    Assert-Fixture ($childExit -eq 0) "CLI dry-run failed: $($childOutput -join ' ')"
    Assert-Fixture (($childOutput -join "`n") -match "no sandbox written and no process started") "CLI dry-run did not report its no-write guarantee"
    $after = @(Get-ChildItem -LiteralPath $fixtureRoot -Recurse -Force | ForEach-Object FullName)
    Assert-Fixture (($before -join "`n") -ceq ($after -join "`n")) "dry-run changed fixture files"

    $arguments = @(Get-GpuiCommandArguments -Mode gpui -Silent)
    Assert-Fixture (($arguments -join ' ') -ceq "--lifecycle-test-instance --no-elevate --gpui=gpui --silent") "command arguments are incorrect"
    $defaultArguments = @(Get-GpuiCommandArguments -Mode gpui)
    Assert-Fixture (($defaultArguments -join ' ') -ceq "--lifecycle-test-instance --no-elevate --gpui=gpui") "default command arguments changed"
    $showLauncherArguments = @(Get-GpuiCommandArguments -Mode gpui -ShowLauncher)
    Assert-Fixture (($showLauncherArguments -join ' ') -ceq "--lifecycle-test-instance --no-elevate --gpui=gpui --show-search") "ShowLauncher arguments are incorrect"
    $win32Arguments = @(Get-GpuiCommandArguments -Mode win32)
    Assert-Fixture (($win32Arguments -join ' ') -ceq "--lifecycle-test-instance --no-elevate --gpui=win32") "win32 arguments are incorrect"

    $sandboxPlan = New-GpuiSandboxPlan -ExePath $allowedExe
    $environment = Get-GpuiSandboxEnvironment $sandboxPlan
    Assert-Fixture ($environment.TOOLS3000_DATA_ROOT -ceq $sandboxPlan.DataRoot) "TOOLS3000_DATA_ROOT is not isolated"
    Assert-Fixture ($environment.LOCALAPPDATA -ceq $sandboxPlan.LocalAppData) "LOCALAPPDATA is not isolated"
    Assert-Fixture ($environment.APPDATA -ceq $sandboxPlan.RoamingAppData) "APPDATA is not isolated"
    Assert-Fixture (Test-IsOwnedSandboxPath $sandboxPlan.SandboxRoot) "generated sandbox failed ownership-prefix check"
    Assert-Fixture (-not (Test-IsOwnedSandboxPath $fixtureRoot)) "sandbox ownership check accepted an arbitrary path"
    Initialize-GpuiSandbox $sandboxPlan
    try {
        $config = Get-Content -LiteralPath $sandboxPlan.ConfigPath -Raw | ConvertFrom-Json
        Assert-Fixture ($config.general.autoStart -eq $false) "sandbox autoStart is not disabled"
        Assert-Fixture ($config.general.runAsAdmin -eq $false) "sandbox runAsAdmin is not disabled"
        Assert-Fixture ($config.general.checkUpdates -eq $false) "sandbox update checks are not disabled"
        Assert-Fixture ($config.general.autoDownloadUpdates -eq $false) "sandbox automatic update downloads are not disabled"
        Assert-Fixture (@($config.PSObject.Properties.Name).Count -eq 1) "minimal sandbox config copied unexpected top-level keys"
        Assert-Fixture ((Get-Content -LiteralPath $sandboxPlan.ConfigPath -Raw) -notmatch 'pipeToken|token|password') "sandbox config contains a secret-like key"
    } finally { Remove-GpuiSandbox $sandboxPlan }
    Assert-Fixture (-not (Test-Path -LiteralPath $sandboxPlan.SandboxRoot)) "owned sandbox was not removed"

    # Pure window fixtures: only visible, non-minimized GPUI/Tools3000 windows
    # count as daily windows; invisible message windows do not satisfy an
    # expected visible class, and foreign-PID rows are excluded by native enum.
    $windows = @(
        [pscustomobject]@{ ProcessId = 123; Handle = [IntPtr]1; ClassName = "Zed::Window"; Title = "Tools3000"; Visible = $true; Minimized = $false },
        [pscustomobject]@{ ProcessId = 123; Handle = [IntPtr]2; ClassName = "Tools3000_MessageWindow"; Title = ""; Visible = $false; Minimized = $false },
        [pscustomobject]@{ ProcessId = 123; Handle = [IntPtr]3; ClassName = "Zed::Window"; Title = "Tools3000 Clipboard"; Visible = $true; Minimized = $true },
        [pscustomobject]@{ ProcessId = 123; Handle = [IntPtr]4; ClassName = "Unrelated"; Title = "picker"; Visible = $true; Minimized = $false },
        [pscustomobject]@{ ProcessId = 999; Handle = [IntPtr]5; ClassName = "Zed::Window"; Title = "Tools3000"; Visible = $true; Minimized = $false }
    )
    $daily = @(Get-GpuiDailyWindowCandidates -Windows $windows -ProcessId 123)
    Assert-Fixture ($daily.Count -eq 1 -and $daily[0].Handle -eq [IntPtr]1) "daily-window filtering is incorrect"
    $expected = @(Find-GpuiExpectedWindows -Windows $windows -ProcessId 123 -ExpectedClasses @("zed::window"))
    Assert-Fixture ($expected.Count -eq 1) "expected class matching did not exclude hidden/minimized windows"
    $titleExpected = @(Find-GpuiExpectedWindows -Windows $windows -ProcessId 123 -ExpectedTitle "*Clipboard*")
    Assert-Fixture ($titleExpected.Count -eq 0) "minimized window satisfied a visible title assertion"

    $forbidden = @(Get-ForbiddenGpuiModules @("Tools3000.exe", "WebView2Loader.dll", "msedgewebview2.exe", "EmbeddedBrowser.dll"))
    Assert-Fixture ($forbidden.Count -eq 3) "forbidden module filtering is incorrect"
    Assert-Fixture (@(Get-ForbiddenGpuiModules @("Tools3000Core.dll", "gpui.dll")).Count -eq 0) "safe modules were marked forbidden"

    $logPath = Join-Path $fixtureRoot "critical.log"
    [System.IO.File]::WriteAllText($logPath, "[INFO] ready`n[FATAL] fixture failure`n")
    Assert-Fixture (@(Find-SevereGpuiLogLines $logPath).Count -eq 1) "FATAL log was not detected"
    [System.IO.File]::WriteAllText($logPath, "[ERROR] GPUI did not stop within 5000 ms`n")
    $stopTimeoutLines = @(Find-SevereGpuiLogLines $logPath)
    Assert-Fixture ($stopTimeoutLines.Count -eq 1 -and $stopTimeoutLines[0] -match 'GPUI did not stop within') "host stop timeout log was not detected as severe"
    $logPlan = [pscustomobject]@{ LogsPath = $fixtureRoot }
    $logProcess = [pscustomobject]@{
        Id = 424244
        HasExited = $false
        MainModule = [pscustomobject]@{ FileName = $allowedExe }
        Modules = @()
    }
    Add-Member -InputObject $logProcess -MemberType ScriptMethod -Name Refresh -Value { }
    Assert-FixtureThrows { Assert-GpuiRuntimeArtifacts -Process $logProcess -Plan $logPlan -ExpectedPath $allowedExe } "host stop timeout log did not fail runtime artifact validation"
    [System.IO.File]::WriteAllText($logPath, "[INFO] cache path initialized`n[WARN] nonfatal`n")
    Assert-Fixture (@(Find-SevereGpuiLogLines $logPath).Count -eq 0) "ordinary log text triggered a severity failure"

    # Cleanup boundary: mock Process objects prove path mismatch and protected
    # PID refusal happen before the injected tree-killer is invoked.
    $killed = 0
    $killTree = { param($OwnedProcess) $script:killed++ }
    $foreignProcess = [pscustomobject]@{ Id = 424242; HasExited = $false; MainModule = [pscustomobject]@{ FileName = $productionExe } }
    Assert-FixtureThrows { Stop-GpuiOwnedProcessTree -Process $foreignProcess -ExpectedPath $allowedExe -KillTree $killTree } "cleanup accepted a path-mismatched process"
    Assert-Fixture ($script:killed -eq 0) "tree-killer ran after path mismatch"
    $protectedProcess = [pscustomobject]@{ Id = 25528; HasExited = $false; MainModule = [pscustomobject]@{ FileName = $allowedExe } }
    Assert-FixtureThrows { Stop-GpuiOwnedProcessTree -Process $protectedProcess -ExpectedPath $allowedExe -KillTree $killTree } "cleanup accepted protected PID 25528"
    Assert-Fixture ($script:killed -eq 0) "tree-killer ran for protected PID 25528"
    Assert-FixtureThrows { Assert-GpuiProcessIdentity -Process $foreignProcess -ExpectedPath $productionExe } "cleanup identity accepted a process outside the explicit test-build policy"
    $ownedProcess = [pscustomobject]@{
        Id = 424243
        HasExited = $false
        MainModule = [pscustomobject]@{ FileName = $allowedExe }
    }
    Add-Member -InputObject $ownedProcess -MemberType ScriptMethod -Name WaitForExit -Value {
        param($Milliseconds) return $true
    }
    Assert-Fixture (Stop-GpuiOwnedProcessTree -Process $ownedProcess -ExpectedPath $allowedExe -KillTree $killTree) "cleanup rejected a correctly identified owned process"
    Assert-Fixture ($script:killed -eq 1) "tree-killer did not run exactly once for a correctly identified owned process"
} catch {
    $script:FixtureFailures++
    Write-Host "[FAIL] Fixture exception: $($_.Exception.Message)" -ForegroundColor Red
} finally {
    # fixtureRoot is our own literal child of Temp, not a user-selected path.
    $resolvedFixture = [System.IO.Path]::GetFullPath($fixtureRoot)
    $tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath()).TrimEnd('\', '/')
    if ($resolvedFixture.StartsWith("$tempRoot\tools3000_gpui_acceptance_fixture_", [System.StringComparison]::OrdinalIgnoreCase) -and
        (Test-Path -LiteralPath $resolvedFixture)) {
        # Remove the fixture junction itself first; never recurse through a link.
        $fixtureJunction = Join-Path $resolvedFixture "build\gpui-test-link"
        if (Test-Path -LiteralPath $fixtureJunction) {
            Remove-Item -LiteralPath $fixtureJunction -Force
        }
        Remove-Item -LiteralPath $resolvedFixture -Recurse -Force
    }
}

Write-Host ("[INFO] Fixture assertions: {0}; failures: {1}" -f $script:FixtureAssertions, $script:FixtureFailures)
if ($script:FixtureFailures -gt 0) { exit 1 }
Write-Host "[PASS] GPUI isolated-acceptance fixture tests passed; no Tools3000 process was started." -ForegroundColor Green
exit 0
