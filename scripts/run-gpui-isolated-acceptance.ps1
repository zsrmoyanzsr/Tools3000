#!/usr/bin/env pwsh
#requires -Version 5.1
<#
.SYNOPSIS
Runs Tools3000 GPUI host acceptance against one explicit, isolated test build.

.DESCRIPTION
Dry-run is the default. Only -Execute creates a temporary sandbox and starts a
process. The executable must be a Tools3000.exe below an explicit test-build
directory; deploy_dist, production paths, and links resolving to them are refused.
No real configuration is read or copied. Cleanup only acts on the Process object
returned by this script, after revalidating its PID and executable path.

.PARAMETER ShowLauncher
Appends --show-search only when -Execute is also supplied. It cannot be combined
with -Silent; dry-runs always retain the default command arguments.

Exit codes: 0 = PASS/dry-run, 1 = acceptance or cleanup failure,
2 = invalid arguments, unsafe path, or environment/prerequisite failure.
#>
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [ValidateSet("gpui", "auto", "win32")]
    [string]$Mode = "gpui",
    [switch]$Silent,
    [switch]$ShowLauncher,
    [string[]]$ExpectWindowClass = @(),
    [string]$ExpectWindowTitle = "",
    [switch]$ExpectNoVisibleDailyWindow,
    [ValidateRange(0, 60000)]
    [int]$WarmupMs = 3000,
    [ValidateRange(1, 300)]
    [int]$TimeoutSec = 30,
    [switch]$Execute
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$script:GpuiProjectRoot = Split-Path -Parent $PSScriptRoot
$script:ProtectedProductionPid = 25528
$script:SandboxPrefix = "tools3000_gpui_sandbox_"

function Get-NormalizedFullPath {
    param([Parameter(Mandatory)][string]$Path)
    $fullPath = [System.IO.Path]::GetFullPath($Path)
    $root = [System.IO.Path]::GetPathRoot($fullPath)
    if ($fullPath.Length -gt $root.Length) {
        $fullPath = $fullPath.TrimEnd([char[]]@('\', '/'))
    }
    return $fullPath
}

function Resolve-ReparsePointPath {
    param([Parameter(Mandatory)][string]$Path)

    $current = Get-NormalizedFullPath $Path
    for ($hop = 0; $hop -lt 32; $hop++) {
        $root = [System.IO.Path]::GetPathRoot($current)
        $remainder = $current.Substring($root.Length)
        $cursor = $root
        $foundLink = $false
        foreach ($part in ($remainder -split '[\\/]' | Where-Object { $_ })) {
            $cursor = Join-Path $cursor $part
            if (-not (Test-Path -LiteralPath $cursor)) { continue }
            $item = Get-Item -LiteralPath $cursor -Force
            if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -eq 0) { continue }

            $targets = @($item.Target)
            if ($targets.Count -eq 0 -or [string]::IsNullOrWhiteSpace($targets[0])) {
                throw "Cannot resolve reparse-point target: $cursor"
            }
            $target = $targets[0]
            if (-not [System.IO.Path]::IsPathRooted($target)) {
                $target = Join-Path (Split-Path -Parent $cursor) $target
            }
            $relativeSuffix = $current.Substring($cursor.Length).TrimStart('\', '/')
            $current = Get-NormalizedFullPath (Join-Path $target $relativeSuffix)
            $foundLink = $true
            break
        }
        if (-not $foundLink) { return $current }
    }
    throw "Too many reparse-point hops while resolving: $Path"
}

function Test-IsExplicitTestBuildPath {
    param([Parameter(Mandatory)][string]$Path)

    $normalized = (Get-NormalizedFullPath $Path) -replace '/', '\'
    if ($normalized -match '(?i)(^|\\)deploy_dist(?:[^\\]*)?(\\|$)') { return $false }
    if ([System.IO.Path]::GetFileName($normalized) -ine "Tools3000.exe") { return $false }
    # Deliberately narrow: arbitrary installed/copied Tools3000.exe files do not
    # qualify. build/gpui-test is the documented host acceptance staging area.
    return $normalized -match '(?i)(^|\\)build\\gpui-test(?:-[^\\]+)?\\Tools3000\.exe$'
}

function Assert-AllowedTestExecutable {
    param([Parameter(Mandatory)][string]$Path)

    $fullPath = Get-NormalizedFullPath $Path
    $resolvedPath = Resolve-ReparsePointPath $fullPath
    if (-not (Test-IsExplicitTestBuildPath $fullPath) -or
        -not (Test-IsExplicitTestBuildPath $resolvedPath)) {
        throw "Refusing -ExePath '$fullPath': use an explicit build/gpui-test*/Tools3000.exe test build; deploy_dist and production executables are forbidden."
    }
    return $resolvedPath
}

function Get-GpuiCommandArguments {
    param(
        [Parameter(Mandatory)][string]$Mode,
        [switch]$Silent,
        [switch]$ShowLauncher
    )

    $arguments = @("--lifecycle-test-instance", "--no-elevate", "--gpui=$Mode")
    if ($Silent) { $arguments += "--silent" }
    if ($ShowLauncher) { $arguments += "--show-search" }
    return $arguments
}

function New-GpuiSandboxPlan {
    param(
        [Parameter(Mandatory)][string]$ExePath,
        [string]$SandboxRoot = ""
    )

    if ([string]::IsNullOrWhiteSpace($SandboxRoot)) {
        $SandboxRoot = Join-Path ([System.IO.Path]::GetTempPath()) ($script:SandboxPrefix + $PID + "_" + [guid]::NewGuid().ToString("N"))
    }
    $sandboxRoot = Get-NormalizedFullPath $SandboxRoot
    $dataRoot = Join-Path $sandboxRoot "Tools3000Data"
    return [pscustomobject]@{
        ExePath = $ExePath
        SandboxRoot = $sandboxRoot
        LocalAppData = Join-Path $sandboxRoot "LocalAppData"
        RoamingAppData = Join-Path $sandboxRoot "RoamingAppData"
        DataRoot = $dataRoot
        ConfigPath = Join-Path $dataRoot "config\config.json"
        LogsPath = Join-Path $dataRoot "logs"
        WorkingDirectory = Split-Path -Parent $ExePath
    }
}

function Get-GpuiSandboxEnvironment {
    param([Parameter(Mandatory)][object]$Plan)
    return @{
        TOOLS3000_DATA_ROOT = $Plan.DataRoot
        LOCALAPPDATA = $Plan.LocalAppData
        APPDATA = $Plan.RoamingAppData
        TOOLS3000_TEST_MODE = "1"
    }
}

function New-GpuiSandboxConfig {
    return [pscustomobject]@{
        general = [pscustomobject]@{
            runAsAdmin = $false
            autoStart = $false
            checkUpdates = $false
            autoDownloadUpdates = $false
        }
    }
}

function Test-IsOwnedSandboxPath {
    param([Parameter(Mandatory)][string]$Path)

    $fullPath = Get-NormalizedFullPath $Path
    $tempRoot = (Get-NormalizedFullPath ([System.IO.Path]::GetTempPath())).TrimEnd('\')
    $prefix = "$tempRoot\$script:SandboxPrefix"
    if (-not $fullPath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) { return $false }
    $remainder = $fullPath.Substring($prefix.Length)
    return $remainder.Length -gt 0 -and $remainder.IndexOf('\') -lt 0 -and $remainder.IndexOf('/') -lt 0
}

function Initialize-GpuiSandbox {
    param([Parameter(Mandatory)][object]$Plan)

    if (-not (Test-IsOwnedSandboxPath $Plan.SandboxRoot)) {
        throw "Refusing to create an unowned sandbox path: $($Plan.SandboxRoot)"
    }
    if (Test-Path -LiteralPath $Plan.SandboxRoot) {
        throw "Sandbox path already exists; refusing to overwrite it: $($Plan.SandboxRoot)"
    }
    $null = New-Item -ItemType Directory -Path $Plan.LocalAppData, $Plan.RoamingAppData,
        $Plan.DataRoot, (Split-Path -Parent $Plan.ConfigPath), $Plan.LogsPath -Force
    $json = New-GpuiSandboxConfig | ConvertTo-Json -Depth 4
    [System.IO.File]::WriteAllText($Plan.ConfigPath, $json, [System.Text.UTF8Encoding]::new($false))
}

function Remove-GpuiSandbox {
    param([Parameter(Mandatory)][object]$Plan)

    if (-not (Test-IsOwnedSandboxPath $Plan.SandboxRoot)) {
        throw "Refusing to remove an unowned sandbox path: $($Plan.SandboxRoot)"
    }
    if (Test-Path -LiteralPath $Plan.SandboxRoot) {
        Remove-Item -LiteralPath $Plan.SandboxRoot -Recurse -Force
    }
}

function Initialize-GpuiNativeApi {
    if (-not ("GpuiIsolatedAcceptanceNative" -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class GpuiIsolatedAcceptanceNative {
    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr data);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")]
    private static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int maxCount);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hWnd, StringBuilder className, int maxCount);
    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint message, IntPtr wParam, IntPtr lParam);

    public sealed class WindowInfo {
        public IntPtr Handle;
        public uint ProcessId;
        public string Title;
        public string ClassName;
        public bool Visible;
        public bool Minimized;
    }

    public static List<WindowInfo> GetWindows(uint processId) {
        var windows = new List<WindowInfo>();
        EnumWindows(delegate(IntPtr hWnd, IntPtr data) {
            uint ownerPid;
            GetWindowThreadProcessId(hWnd, out ownerPid);
            if (ownerPid != processId) return true;
            var title = new StringBuilder(1024);
            var className = new StringBuilder(256);
            GetWindowText(hWnd, title, title.Capacity);
            GetClassName(hWnd, className, className.Capacity);
            windows.Add(new WindowInfo {
                Handle = hWnd,
                ProcessId = ownerPid,
                Title = title.ToString(),
                ClassName = className.ToString(),
                Visible = IsWindowVisible(hWnd),
                Minimized = IsIconic(hWnd)
            });
            return true;
        }, IntPtr.Zero);
        return windows;
    }
}
'@
    }
}

function Get-GpuiTopLevelWindows {
    param([Parameter(Mandatory)][int]$ProcessId)
    Initialize-GpuiNativeApi
    return @([GpuiIsolatedAcceptanceNative]::GetWindows([uint32]$ProcessId))
}

function Get-GpuiDailyWindowCandidates {
    param(
        [Parameter(Mandatory)][object[]]$Windows,
        [Parameter(Mandatory)][int]$ProcessId
    )

    return @($Windows | Where-Object {
        $_.ProcessId -eq $ProcessId -and $_.Visible -and -not $_.Minimized -and
        (($_.ClassName + " " + $_.Title) -match '(?i)gpui|zed::window|tools3000')
    })
}

function Find-GpuiExpectedWindows {
    param(
        [Parameter(Mandatory)][object[]]$Windows,
        [Parameter(Mandatory)][int]$ProcessId,
        [string[]]$ExpectedClasses = @(),
        [string]$ExpectedTitle = ""
    )

    return @($Windows | Where-Object {
        $window = $_
        $window.ProcessId -eq $ProcessId -and $window.Visible -and -not $window.Minimized -and
        ($ExpectedClasses.Count -eq 0 -or @($ExpectedClasses | Where-Object {
            $window.ClassName -ieq $_
        }).Count -gt 0) -and
        ([string]::IsNullOrWhiteSpace($ExpectedTitle) -or
            $window.Title -like $ExpectedTitle)
    })
}

function Get-ForbiddenGpuiModules {
    param([Parameter(Mandatory)][string[]]$ModuleNames)
    return @($ModuleNames | Where-Object { $_ -match '(?i)webview|msedge|embeddedbrowser' })
}

function Find-SevereGpuiLogLines {
    param([Parameter(Mandatory)][string]$LogPath)

    $stream = [System.IO.FileStream]::new($LogPath, [System.IO.FileMode]::Open,
        [System.IO.FileAccess]::Read, [System.IO.FileShare]::ReadWrite)
    try {
        $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::UTF8)
        try { return @($reader.ReadToEnd() -split '\r?\n' | Where-Object { $_ -match '(?i)\b(CRITICAL|FATAL)\b|panicked at|GPUI did not stop within' }) }
        finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Assert-GpuiRuntimeArtifacts {
    param(
        [Parameter(Mandatory)][object]$Process,
        [Parameter(Mandatory)][object]$Plan,
        [Parameter(Mandatory)][string]$ExpectedPath
    )

    $null = Assert-GpuiProcessIdentity -Process $Process -ExpectedPath $ExpectedPath
    $Process.Refresh()
    $forbiddenModules = @(Get-ForbiddenGpuiModules @($Process.Modules | ForEach-Object { $_.ModuleName }))
    if ($forbiddenModules.Count -gt 0) {
        throw "Forbidden WebView/browser modules loaded: $($forbiddenModules -join ', ')"
    }
    $logFiles = @(Get-ChildItem -LiteralPath $Plan.LogsPath -Filter "*.log" -File -Recurse)
    foreach ($logFile in $logFiles) {
        $severeLines = @(Find-SevereGpuiLogLines -LogPath $logFile.FullName)
        if ($severeLines.Count -gt 0) {
            throw "Severe GPUI log detected (CRITICAL/FATAL/panic/host stop timeout) in $($logFile.FullName): $($severeLines -join ' | ')"
        }
    }
}

function Assert-GpuiProcessIdentity {
    param(
        [Parameter(Mandatory)][object]$Process,
        [Parameter(Mandatory)][string]$ExpectedPath
    )

    if ($Process.Id -le 0 -or $Process.Id -eq $PID -or $Process.Id -eq $script:ProtectedProductionPid) {
        throw "Refusing to act on protected or invalid PID $($Process.Id)."
    }
    if ($Process.HasExited) { return $false }
    if (-not (Test-IsExplicitTestBuildPath $ExpectedPath)) {
        throw "Refusing cleanup against a non-test-build expected path: $ExpectedPath"
    }
    try { $observedPath = $Process.MainModule.FileName }
    catch { throw "Cannot verify executable path for owned PID $($Process.Id): $($_.Exception.Message)" }
    $expectedFull = Get-NormalizedFullPath $ExpectedPath
    $observedFull = Get-NormalizedFullPath $observedPath
    if ($observedFull -ine $expectedFull) {
        throw "Owned PID $($Process.Id) path changed ('$observedFull' != '$expectedFull'); refusing cleanup."
    }
    return $true
}

function Stop-GpuiOwnedProcessTree {
    param(
        [Parameter(Mandatory)][object]$Process,
        [Parameter(Mandatory)][string]$ExpectedPath,
        [scriptblock]$KillTree
    )

    if ($Process.HasExited) { return $true }
    $null = Assert-GpuiProcessIdentity -Process $Process -ExpectedPath $ExpectedPath
    if (-not $KillTree) {
        $KillTree = {
            param($OwnedProcess)
            $taskkill = Join-Path $env:SystemRoot "System32\taskkill.exe"
            & $taskkill /PID $OwnedProcess.Id /T /F 2>&1 | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "taskkill failed for owned PID $($OwnedProcess.Id) (exit $LASTEXITCODE)." }
        }
    }
    & $KillTree $Process
    return $Process.WaitForExit(5000)
}

function Close-GpuiOwnedProcess {
    param(
        [Parameter(Mandatory)][object]$Process,
        [Parameter(Mandatory)][string]$ExpectedPath,
        [int]$GracefulTimeoutMs = 5000
    )

    if ($Process.HasExited) { return $true }
    $null = Assert-GpuiProcessIdentity -Process $Process -ExpectedPath $ExpectedPath
    if ($Process.CloseMainWindow()) {
        if ($Process.WaitForExit($GracefulTimeoutMs)) { return $true }
    }
    if (-not $Process.HasExited) {
        $null = Assert-GpuiProcessIdentity -Process $Process -ExpectedPath $ExpectedPath
        foreach ($window in (Get-GpuiTopLevelWindows -ProcessId $Process.Id)) {
            [void][GpuiIsolatedAcceptanceNative]::PostMessage($window.Handle, 0x0010,
                [IntPtr]::Zero, [IntPtr]::Zero)
        }
        if ($Process.WaitForExit($GracefulTimeoutMs)) { return $true }
    }
    return $false
}

function Invoke-GpuiAcceptanceMain {
    [CmdletBinding()]
    param(
        [string]$ExePath = "",
        [ValidateSet("gpui", "auto", "win32")]
        [string]$Mode = "gpui",
        [switch]$Silent,
        [switch]$ShowLauncher,
        [string[]]$ExpectWindowClass = @(),
        [string]$ExpectWindowTitle = "",
        [switch]$ExpectNoVisibleDailyWindow,
        [ValidateRange(0, 60000)][int]$WarmupMs = 3000,
        [ValidateRange(1, 300)][int]$TimeoutSec = 30,
        [switch]$Execute
    )

    if ($Silent -and $ShowLauncher) {
        throw "-Silent and -ShowLauncher cannot be combined."
    }
    if ([string]::IsNullOrWhiteSpace($ExePath)) {
        $ExePath = Join-Path $script:GpuiProjectRoot "build\gpui-test\Tools3000.exe"
    }
    $exePath = Assert-AllowedTestExecutable $ExePath
    $arguments = @(Get-GpuiCommandArguments -Mode $Mode -Silent:$Silent -ShowLauncher:($Execute -and $ShowLauncher))
    $plan = New-GpuiSandboxPlan -ExePath $exePath

    Write-Host "[INFO] Test executable: $exePath"
    Write-Host "[INFO] Arguments: $($arguments -join ' ')"
    Write-Host "[INFO] Planned sandbox (not created in dry-run): $($plan.SandboxRoot)"
    if (-not $Execute) {
        Write-Host "[PASS] Dry-run complete; no sandbox written and no process started." -ForegroundColor Green
        return [pscustomobject]@{ ExitCode = 0; Plan = $plan; Arguments = $arguments }
    }
    if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        throw "Test executable not found: $exePath"
    }
    if (-not [Environment]::Is64BitProcess -or $env:OS -ne "Windows_NT") {
        throw "GPUI acceptance requires 64-bit Windows."
    }

    $process = $null
    $exitCode = 1
    try {
        Initialize-GpuiSandbox $plan
        $psi = [System.Diagnostics.ProcessStartInfo]::new()
        $psi.FileName = $exePath
        $psi.Arguments = $arguments -join " "
        $psi.WorkingDirectory = $plan.WorkingDirectory
        $psi.UseShellExecute = $false
        foreach ($entry in (Get-GpuiSandboxEnvironment $plan).GetEnumerator()) {
            $psi.EnvironmentVariables[$entry.Key] = $entry.Value
        }

        Write-Host "[INFO] Starting isolated acceptance PID from: $exePath" -ForegroundColor Cyan
        $process = [System.Diagnostics.Process]::Start($psi)
        if (-not $process -or $process.Id -eq $script:ProtectedProductionPid) {
            throw "Unsafe or missing process handle returned by Process.Start."
        }
        Write-Host "[INFO] Owned PID: $($process.Id)"
        $null = Assert-GpuiProcessIdentity -Process $process -ExpectedPath $exePath

        $deadline = [DateTime]::UtcNow.AddMilliseconds($WarmupMs)
        while ([DateTime]::UtcNow -lt $deadline) {
            if ($process.HasExited) { throw "Test process exited during warmup (exit $($process.ExitCode))." }
            Start-Sleep -Milliseconds 100
        }
        if ($process.HasExited) { throw "Test process exited during warmup (exit $($process.ExitCode))." }
        Assert-GpuiRuntimeArtifacts -Process $process -Plan $plan -ExpectedPath $exePath

        $windowDeadline = [DateTime]::UtcNow.AddSeconds($TimeoutSec)
        $windows = @()
        do {
            $windows = @(Get-GpuiTopLevelWindows -ProcessId $process.Id)
            $expected = @(Find-GpuiExpectedWindows -Windows $windows -ProcessId $process.Id -ExpectedClasses $ExpectWindowClass -ExpectedTitle $ExpectWindowTitle)
            if ($expected.Count -gt 0 -or $process.HasExited) { break }
            Start-Sleep -Milliseconds 100
        } while ([DateTime]::UtcNow -lt $windowDeadline)

        if ($process.HasExited) { throw "Test process exited before window acceptance (exit $($process.ExitCode))." }
        if ($ExpectWindowClass.Count -gt 0 -or -not [string]::IsNullOrWhiteSpace($ExpectWindowTitle)) {
            if ($expected.Count -eq 0) {
                throw "Expected visible window was not found (classes: $($ExpectWindowClass -join ', '); title: '$ExpectWindowTitle')."
            }
        }
        if ($Silent -or $ExpectNoVisibleDailyWindow) {
            $daily = @(Get-GpuiDailyWindowCandidates -Windows $windows -ProcessId $process.Id)
            if ($daily.Count -gt 0) {
                throw "Silent/no-daily-window assertion failed: $($daily.Count) visible daily window(s)."
            }
        }
        # Window creation can load additional DLLs or emit late startup errors.
        Assert-GpuiRuntimeArtifacts -Process $process -Plan $plan -ExpectedPath $exePath

        Write-Host "[INFO] Owned top-level windows:"
        foreach ($window in $windows) {
            Write-Host ("  HWND=0x{0:X} visible={1} minimized={2} class='{3}' title='{4}'" -f
                $window.Handle.ToInt64(), $window.Visible, $window.Minimized, $window.ClassName, $window.Title)
        }
        Write-Host "[PASS] Process, logs, modules, and window acceptance checks passed." -ForegroundColor Green

        if (-not (Close-GpuiOwnedProcess -Process $process -ExpectedPath $exePath)) {
            throw "Graceful close timed out for owned PID $($process.Id)."
        }
        Write-Host "[PASS] Owned process closed gracefully." -ForegroundColor Green
        $exitCode = 0
    } catch {
        Write-Host "[FAIL] $($_.Exception.Message)" -ForegroundColor Red
        $exitCode = 1
    } finally {
        if ($null -ne $process) {
            try {
                if (-not $process.HasExited) {
                    Write-Host "[WARN] Force-closing only owned PID $($process.Id) and its descendants." -ForegroundColor Yellow
                    if (-not (Stop-GpuiOwnedProcessTree -Process $process -ExpectedPath $exePath)) {
                        throw "Owned process tree did not exit after taskkill."
                    }
                }
            } catch {
                Write-Host "[FAIL] Cleanup refused or failed for owned PID $($process.Id): $($_.Exception.Message)" -ForegroundColor Red
                $exitCode = 1
            } finally { $process.Dispose() }
        }
        try { Remove-GpuiSandbox $plan } catch {
            Write-Host "[FAIL] Sandbox cleanup failed: $($_.Exception.Message)" -ForegroundColor Red
            $exitCode = 1
        }
    }
    return [pscustomobject]@{ ExitCode = $exitCode }
}

# Dot-sourcing exposes pure helpers to test-gpui-isolated-acceptance.ps1 without
# executing the acceptance entry point.
if ($MyInvocation.InvocationName -ne '.') {
    try {
        $result = Invoke-GpuiAcceptanceMain @PSBoundParameters
        exit $result.ExitCode
    } catch {
        Write-Host "[FAIL] Preflight/environment error: $($_.Exception.Message)" -ForegroundColor Red
        exit 2
    }
}
