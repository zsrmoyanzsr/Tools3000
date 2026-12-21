#requires -Version 5.1
<#
.SYNOPSIS
Verifies the isolated GPUI host-smoke executable and its three real windows.

.DESCRIPTION
Starts only tools3000_gpui_host_smoke.exe. Enumerates top-level windows by the
new PID, requires Zed::Window class and DIP geometry for each selected window,
checks the C-ABI event stream and exit code, and rejects WebView2/browser
modules or child window classes. Cleanup only ever targets the PID returned by
Process.Start. It never enumerates processes by name or touches PID 25528.

Exit codes: 0 = PASS, 1 = assertion/cleanup failure, 2 = environment/setup error.
#>
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [ValidateSet("all", "settings", "launcher", "clipboard")]
    [string[]]$Windows = @("all"),
    [ValidateRange(500, 60000)]
    [int]$HoldMs = 1500,
    [ValidateRange(15, 300)]
    [int]$TimeoutSeconds = 90,
    [string]$ScreenshotDirectory = "",
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$ProjectRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($ExePath)) {
    $ExePath = Join-Path $ProjectRoot "src\ui_gpui\target\release\tools3000_gpui_host_smoke.exe"
}
try {
    $ExePath = [System.IO.Path]::GetFullPath($ExePath)
} catch {
    Write-Host "[FAIL] Invalid -ExePath: $ExePath" -ForegroundColor Red
    exit 2
}
if ([string]::Equals([System.IO.Path]::GetFileName($ExePath), "Tools3000.exe", [System.StringComparison]::OrdinalIgnoreCase)) {
    Write-Host "[FAIL] Refusing to launch production Tools3000.exe." -ForegroundColor Red
    exit 2
}
if (-not [string]::IsNullOrWhiteSpace($ScreenshotDirectory)) {
    try {
        $ScreenshotDirectory = [System.IO.Path]::GetFullPath($ScreenshotDirectory)
    } catch {
        Write-Host "[FAIL] Invalid -ScreenshotDirectory: $ScreenshotDirectory" -ForegroundColor Red
        exit 2
    }
}

$selected = @(@("settings", "launcher", "clipboard") | Where-Object {
    $Windows -contains "all" -or $Windows -contains $_
})
if ($selected.Count -eq 0) {
    Write-Host "[FAIL] No windows selected." -ForegroundColor Red
    exit 2
}
Write-Host "[INFO] Executable: $ExePath"
Write-Host "[INFO] Selected windows: $($selected -join ', '); hold: $HoldMs ms; timeout: $TimeoutSeconds s"
if ($DryRun) {
    $exists = Test-Path -LiteralPath $ExePath -PathType Leaf
    Write-Host "[INFO] Executable exists: $exists"
    Write-Host "[INFO] Screenshot directory: $ScreenshotDirectory"
    Write-Host "[PASS] DryRun completed; no process started." -ForegroundColor Green
    exit 0
}
if (-not [Environment]::Is64BitProcess -or $env:OS -ne "Windows_NT") {
    Write-Host "[FAIL] This verifier requires 64-bit Windows." -ForegroundColor Red
    exit 2
}
if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    Write-Host "[FAIL] Host-smoke executable not found: $ExePath" -ForegroundColor Red
    exit 2
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class GpuiHostSmokeNative {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    public sealed class WindowInfo {
        public IntPtr Handle;
        public string Title;
        public string ClassName;
        public Rect WindowRect;
        public Rect ClientRect;
        public uint Dpi;
    }

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr data);

    [DllImport("user32.dll")]
    private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsProc callback, IntPtr data);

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
    private static extern bool GetWindowRect(IntPtr hWnd, out Rect rect);

    [DllImport("user32.dll")]
    private static extern bool GetClientRect(IntPtr hWnd, out Rect rect);

    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdc, uint flags);

    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint message, IntPtr wParam, IntPtr lParam);

    private static WindowInfo Describe(IntPtr hWnd) {
        var title = new StringBuilder(1024);
        var className = new StringBuilder(256);
        GetWindowText(hWnd, title, title.Capacity);
        GetClassName(hWnd, className, className.Capacity);
        Rect windowRect;
        Rect clientRect;
        GetWindowRect(hWnd, out windowRect);
        GetClientRect(hWnd, out clientRect);
        return new WindowInfo {
            Handle = hWnd,
            Title = title.ToString(),
            ClassName = className.ToString(),
            WindowRect = windowRect,
            ClientRect = clientRect,
            Dpi = GetDpiForWindow(hWnd)
        };
    }

    public static List<WindowInfo> GetOwnedWindows(uint processId, bool visibleOnly) {
        var windows = new List<WindowInfo>();
        EnumWindows(delegate(IntPtr hWnd, IntPtr data) {
            uint ownerPid;
            GetWindowThreadProcessId(hWnd, out ownerPid);
            if (ownerPid != processId || (visibleOnly && (!IsWindowVisible(hWnd) || IsIconic(hWnd)))) {
                return true;
            }
            windows.Add(Describe(hWnd));
            return true;
        }, IntPtr.Zero);
        return windows;
    }

    public static List<WindowInfo> GetOwnedBrowserChildren(uint processId) {
        var matches = new List<WindowInfo>();
        foreach (var root in GetOwnedWindows(processId, false)) {
            EnumChildWindows(root.Handle, delegate(IntPtr hWnd, IntPtr data) {
                var info = Describe(hWnd);
                if (IsBrowserClass(info.ClassName)) {
                    matches.Add(info);
                }
                return true;
            }, IntPtr.Zero);
        }
        return matches;
    }

    public static bool IsBrowserClass(string className) {
        return className.IndexOf("WebView2", StringComparison.OrdinalIgnoreCase) >= 0 ||
            className.IndexOf("EmbeddedBrowser", StringComparison.OrdinalIgnoreCase) >= 0 ||
            className.IndexOf("Chrome_WidgetWin", StringComparison.OrdinalIgnoreCase) >= 0 ||
            className.IndexOf("Chrome_RenderWidgetHost", StringComparison.OrdinalIgnoreCase) >= 0 ||
            className.IndexOf("MozillaWindowClass", StringComparison.OrdinalIgnoreCase) >= 0;
    }
}
'@

$script:Failures = [System.Collections.Generic.List[string]]::new()
function Assert-Check {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) {
        $script:Failures.Add($Message)
        Write-Host "[FAIL] $Message" -ForegroundColor Red
    }
}

function Get-ExpectedSpec {
    param([string]$Name)
    switch ($Name) {
        "settings" { return @{ Width = 860; Height = 640; WidthOnly = $false } }
        "clipboard" { return @{ Width = 440; Height = 560; WidthOnly = $false } }
        "launcher" { return @{ Width = 640; Height = 0; WidthOnly = $true } }
    }
    throw "Unknown window $Name"
}

function Test-WindowGeometry {
    param($Window, [string]$Name)

    if ($Window.Dpi -eq 0) {
        Assert-Check $false "$Name HWND $($Window.Handle) has DPI 0; cannot validate DIP size."
        return
    }
    $widthPx = $Window.ClientRect.Right - $Window.ClientRect.Left
    $heightPx = $Window.ClientRect.Bottom - $Window.ClientRect.Top
    $outerWidthPx = $Window.WindowRect.Right - $Window.WindowRect.Left
    $outerHeightPx = $Window.WindowRect.Bottom - $Window.WindowRect.Top
    $spec = Get-ExpectedSpec $Name
    # Launcher's 640 DIP contract is its GPUI/window bound. This borderless
    # popup has a 624 DIP client area inside a 640 DIP outer window at 96 DPI.
    $measuredWidthPx = if ($spec.WidthOnly) { $outerWidthPx } else { $widthPx }
    $widthDip = $measuredWidthPx * 96.0 / $Window.Dpi
    $heightDip = $heightPx * 96.0 / $Window.Dpi
    $clientWidthDip = $widthPx * 96.0 / $Window.Dpi
    $widthTolerance = [Math]::Max(3.0, $spec.Width * 0.01)
    $heightTolerance = [Math]::Max(3.0, $spec.Height * 0.01)
    Write-Host ("[INFO] {0}: HWND={1}; class={2}; client={3}x{4}px ({5:F2}x{6:F2} dip); outer={7}x{8}px; DPI={9}; title='{10}'" -f `
        $Name, $Window.Handle, $Window.ClassName, $widthPx, $heightPx, $clientWidthDip, $heightDip,
        $outerWidthPx, $outerHeightPx, $Window.Dpi, $Window.Title)
    Assert-Check ($Window.ClassName -eq "Zed::Window") "$Name class is '$($Window.ClassName)', expected 'Zed::Window'."
    Assert-Check ([Math]::Abs($widthDip - $spec.Width) -le $widthTolerance) `
        "$Name measured width $widthDip dip differs from $($spec.Width) dip beyond $widthTolerance dip."
    if (-not $spec.WidthOnly) {
        Assert-Check ([Math]::Abs($heightDip - $spec.Height) -le $heightTolerance) `
            "$Name client height $heightDip dip differs from $($spec.Height) dip beyond $heightTolerance dip."
    }
}

function Save-WindowScreenshot {
    param($Window, [string]$Name)
    if ([string]::IsNullOrWhiteSpace($ScreenshotDirectory)) {
        return
    }
    try {
        if (-not [Environment]::UserInteractive) {
            throw "No interactive desktop is available."
        }
        Add-Type -AssemblyName System.Drawing
        [void][System.IO.Directory]::CreateDirectory($ScreenshotDirectory)
        $width = $Window.ClientRect.Right - $Window.ClientRect.Left
        $height = $Window.ClientRect.Bottom - $Window.ClientRect.Top
        $bitmap = [System.Drawing.Bitmap]::new($width, $height)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $hdc = [IntPtr]::Zero
        try {
            $hdc = $graphics.GetHdc()
            if (-not [GpuiHostSmokeNative]::PrintWindow($Window.Handle, $hdc, 2)) {
                throw "PrintWindow failed."
            }
            $path = Join-Path $ScreenshotDirectory ("gpui-host-{0}-{1}.png" -f $Name, [DateTime]::Now.ToString("yyyyMMdd-HHmmss"))
            $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
            Write-Host "[INFO] Screenshot: $path"
        } finally {
            if ($hdc -ne [IntPtr]::Zero) {
                $graphics.ReleaseHdc($hdc)
            }
            $graphics.Dispose()
            $bitmap.Dispose()
        }
    } catch {
        Write-Host "[WARN] Optional $Name screenshot was not written: $($_.Exception.Message)" -ForegroundColor Yellow
    }
}

$script:BrowserEvidence = [System.Collections.Generic.List[string]]::new()
function Assert-NoBrowserArtifacts {
    param([System.Diagnostics.Process]$Process)
    try {
        foreach ($window in [GpuiHostSmokeNative]::GetOwnedWindows([uint32]$Process.Id, $false)) {
            if ([GpuiHostSmokeNative]::IsBrowserClass($window.ClassName)) {
                $script:BrowserEvidence.Add("top-level class $($window.ClassName), HWND $($window.Handle)")
            }
        }
        foreach ($window in [GpuiHostSmokeNative]::GetOwnedBrowserChildren([uint32]$Process.Id)) {
            $script:BrowserEvidence.Add("child class $($window.ClassName), HWND $($window.Handle)")
        }
        foreach ($module in $Process.Modules) {
            if ($module.ModuleName -match "(?i)msedge|webview2") {
                $script:BrowserEvidence.Add("loaded module $($module.ModuleName)")
            }
        }
    } catch [System.ComponentModel.Win32Exception] {
        # A process that has just exited legitimately loses its module table.
        if (-not $Process.HasExited) {
            throw
        }
    }
}

function Close-OwnedSmokeProcess {
    param([System.Diagnostics.Process]$Process)
    if ($Process.Id -eq 25528) {
        throw "Refusing cleanup of protected PID 25528."
    }
    if ($Process.HasExited) {
        return
    }
    try {
        if ($Process.CloseMainWindow()) {
            if ($Process.WaitForExit(3000)) {
                return
            }
        }
        foreach ($window in [GpuiHostSmokeNative]::GetOwnedWindows([uint32]$Process.Id, $false)) {
            if ($window.ClassName -eq "Zed::Window") {
                [void][GpuiHostSmokeNative]::PostMessage($window.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
            }
        }
        if ($Process.WaitForExit(3000)) {
            return
        }
        Write-Host "[WARN] Graceful close timed out; force-closing only owned smoke PID $($Process.Id)." -ForegroundColor Yellow
        $Process.Kill()
        [void]$Process.WaitForExit(5000)
    } finally {
        $Process.Dispose()
    }
}

$process = $null
$ownedPid = 0
$stdoutTask = $null
$stderrTask = $null
try {
    $startInfo = [System.Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $ExePath
    $startInfo.WorkingDirectory = Split-Path -Parent $ExePath
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $arguments = @("--windows", ($selected -join ","), "--hold-ms", "$HoldMs")
    foreach ($argument in $arguments) {
        # Values are validated fixed tokens or comma-separated window names.
        $startInfo.Arguments += " $argument"
    }
    $startInfo.Arguments = $startInfo.Arguments.Trim()
    $process = [System.Diagnostics.Process]::Start($startInfo)
    if ($null -eq $process) {
        throw "Process.Start returned no process."
    }
    if ($process.Id -eq 25528) {
        throw "Process.Start unexpectedly returned protected PID 25528; refusing to interact with it."
    }
    $ownedPid = $process.Id
    Write-Host "[INFO] Started owned host-smoke PID $($process.Id); SHA256 $((Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash)" -ForegroundColor Cyan
    # ReadToEndAsync drains both pipes without relying on PowerShell's adapted
    # DataReceived event surface. Tasks are joined after owned-process cleanup.
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()

    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    foreach ($name in $selected) {
        $window = $null
        while ([DateTime]::UtcNow -lt $deadline) {
            if ($process.HasExited) {
                break
            }
            $candidates = @([GpuiHostSmokeNative]::GetOwnedWindows([uint32]$process.Id, $true) | Where-Object { $_.ClassName -eq "Zed::Window" })
            $spec = Get-ExpectedSpec $name
            $window = $candidates | Where-Object {
                $_.Dpi -ne 0 -and
                [Math]::Abs((($(if ($spec.WidthOnly) { $_.WindowRect.Right - $_.WindowRect.Left } else { $_.ClientRect.Right - $_.ClientRect.Left })) * 96.0 / $_.Dpi) - $spec.Width) -le [Math]::Max(3.0, $spec.Width * 0.01) -and
                ($spec.WidthOnly -or [Math]::Abs((($_.ClientRect.Bottom - $_.ClientRect.Top) * 96.0 / $_.Dpi) - $spec.Height) -le [Math]::Max(3.0, $spec.Height * 0.01))
            } | Select-Object -First 1
            if ($null -ne $window) {
                break
            }
            Start-Sleep -Milliseconds 50
        }
        Assert-Check ($null -ne $window) "$name did not appear with expected Zed::Window geometry before timeout."
        if ($null -eq $window) {
            continue
        }
        # Let the first frame and asynchronous canned query settle before
        # measuring/capturing; launcher starts at its empty-state height.
        Start-Sleep -Milliseconds 250
        $settled = @([GpuiHostSmokeNative]::GetOwnedWindows([uint32]$process.Id, $true) | Where-Object {
            $_.Handle -eq $window.Handle -and $_.ClassName -eq "Zed::Window"
        }) | Select-Object -First 1
        if ($null -ne $settled) {
            $window = $settled
        }
        Test-WindowGeometry $window $name
        Save-WindowScreenshot $window $name
        Assert-NoBrowserArtifacts $process
        $hidden = $false
        while ([DateTime]::UtcNow -lt $deadline) {
            if ($process.HasExited) {
                # Process exit is also a terminal hidden state. In particular,
                # clipboard emits its hide event immediately before stop, so
                # the queued ShowWindowAsync may never run before exit.
                $hidden = $true
                break
            }
            $visible = @([GpuiHostSmokeNative]::GetOwnedWindows([uint32]$process.Id, $true) | Where-Object { $_.Handle -eq $window.Handle })
            if ($visible.Count -eq 0) {
                $hidden = $true
                break
            }
            Start-Sleep -Milliseconds 50
        }
        Assert-Check $hidden "$name was not hidden before timeout."
    }

    Assert-NoBrowserArtifacts $process
    $remainingMs = [Math]::Max(0, [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds)
    if (-not $process.WaitForExit($remainingMs)) {
        Assert-Check $false "Host-smoke PID $($process.Id) did not exit within $TimeoutSeconds seconds."
    } else {
        Assert-Check ($process.ExitCode -eq 0) "Host-smoke exit code was $($process.ExitCode), expected 0."
    }
} catch {
    $script:Failures.Add("Verifier exception: $($_.Exception.Message)")
    Write-Host "[FAIL] Verifier exception: $($_.Exception.Message)" -ForegroundColor Red
} finally {
    if ($null -ne $process) {
        try {
            Close-OwnedSmokeProcess $process
        } catch {
            $script:Failures.Add("Cleanup failed: $($_.Exception.Message)")
            Write-Host "[FAIL] Cleanup failed: $($_.Exception.Message)" -ForegroundColor Red
        }
    }
}

$stdoutText = ""
if ($null -ne $stdoutTask) {
    try { $stdoutText = $stdoutTask.GetAwaiter().GetResult() } catch { }
}
$stderrText = ""
if ($null -ne $stderrTask) {
    try { $stderrText = $stderrTask.GetAwaiter().GetResult() } catch { }
}
$lines = [System.Collections.Generic.List[string]]::new()
foreach ($line in ($stdoutText -split "\r?\n")) {
    if ([string]::IsNullOrEmpty($line)) {
        continue
    }
    $lines.Add($line)
    if ($line.StartsWith("[HOST_SMOKE]")) {
        Write-Host $line
    }
}
foreach ($line in ($stderrText -split "\r?\n")) {
    if (-not [string]::IsNullOrEmpty($line)) {
        Write-Host "[stderr] $line" -ForegroundColor Yellow
    }
}

if ($ownedPid -ne 0 -and $ownedPid -ne 25528) {
    try {
        Assert-Check ($script:BrowserEvidence.Count -eq 0) ("Unexpected WebView2/browser artifacts: " + ($script:BrowserEvidence -join "; "))
        $events = @($lines | Where-Object { $_.StartsWith("[HOST_SMOKE] {") } | ForEach-Object {
            try { $_.Substring("[HOST_SMOKE] ".Length) | ConvertFrom-Json } catch { $null }
        } | Where-Object { $null -ne $_ })
        $ready = @($events | Where-Object { $_.event -eq "ready" })
        $stopped = @($events | Where-Object { $_.event -eq "stopped" })
        Assert-Check ($ready.Count -eq 1 -and $ready[0].fields.capabilities -eq 7) "Expected one app.ready callback with capabilities=7."
        Assert-Check ($stopped.Count -eq 1 -and $stopped[0].fields.exitCode -eq 0) "Expected one app.stopped callback with exitCode=0."
        $summary = $events | Where-Object { $_.event -eq "summary" } | Select-Object -Last 1
        if ($null -ne $summary) {
            $methods = @($summary.fields.methods)
            foreach ($required in @("app.ready", "app.stopped")) {
                Assert-Check ($methods -contains $required) "Missing fire-and-forget host event $required."
            }
            if ($selected -contains "settings") {
                Assert-Check ($methods -contains "settings.get") "Settings window did not request settings.get."
            }
            if ($selected -contains "launcher") {
                foreach ($required in @("search.getSettings", "launcher.query")) {
                    Assert-Check ($methods -contains $required) "Launcher window did not request $required."
                }
            }
            if ($selected -contains "clipboard") {
                foreach ($required in @("clipboard.getSettings", "clipboard.query")) {
                    Assert-Check ($methods -contains $required) "Clipboard window did not request $required."
                }
            }
            Assert-Check (@($summary.fields.responseFailures).Count -eq 0) "One or more asynchronous host responses failed."
        } else {
            Assert-Check $false "Missing structured host-smoke summary."
        }

    } catch {
        $script:Failures.Add("Could not validate structured events: $($_.Exception.Message)")
    }
}

if ($script:Failures.Count -eq 0) {
    Write-Host "[PASS] GPUI host-smoke verification passed; only the owned PID was cleaned up." -ForegroundColor Green
    exit 0
}
Write-Host ("[FAIL] GPUI host-smoke verification failed ({0} assertion(s))." -f $script:Failures.Count) -ForegroundColor Red
exit 1
