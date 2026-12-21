#requires -Version 5.1
<#
.SYNOPSIS
Verifies the standalone Tools3000 GPUI smoke window on an interactive Windows desktop.

.DESCRIPTION
Starts only the GPUI smoke executable, finds a visible top-level window owned by
that new process, checks its title and client size in DIPs, optionally captures
the client area, and closes the process by default. Exit codes: 0 = PASS,
1 = assertion/cleanup failure, 2 = environment, prerequisite, or SKIP.

.PARAMETER DryRun
Validates parameters and reports paths and availability without starting a GUI.
#>
[CmdletBinding()]
param(
    [string]$ExePath = "",
    [ValidateRange(1, 600)]
    [int]$TimeoutSeconds = 30,
    [string]$ScreenshotPath = "",
    [ValidateRange(1, 16384)]
    [int]$ExpectedWidthDip = 440,
    [ValidateRange(1, 16384)]
    [int]$ExpectedHeightDip = 240,
    [switch]$KeepOpen,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$ProjectRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($ExePath)) {
    $ExePath = Join-Path $ProjectRoot "src\ui_gpui\target\release\tools3000_gpui_smoke.exe"
}
try {
    $ExePath = [System.IO.Path]::GetFullPath($ExePath)
} catch {
    Write-Host "[FAIL] Invalid -ExePath: $ExePath" -ForegroundColor Red
    exit 2
}
if ([string]::Equals([System.IO.Path]::GetFileName($ExePath), "Tools3000.exe", [System.StringComparison]::OrdinalIgnoreCase)) {
    Write-Host "[FAIL] Refusing to launch the production Tools3000.exe; use the GPUI smoke executable." -ForegroundColor Red
    exit 2
}
if (-not [string]::IsNullOrWhiteSpace($ScreenshotPath)) {
    try {
        $ScreenshotPath = [System.IO.Path]::GetFullPath($ScreenshotPath)
    } catch {
        Write-Host "[FAIL] Invalid -ScreenshotPath: $ScreenshotPath" -ForegroundColor Red
        exit 2
    }
}

Write-Host "[INFO] Executable: $ExePath"
Write-Host ("[INFO] Expected client size: {0} x {1} dip; tolerance: 2 dip" -f $ExpectedWidthDip, $ExpectedHeightDip)
Write-Host "[INFO] Window timeout: $TimeoutSeconds s; KeepOpen: $KeepOpen"
if ($DryRun) {
    $exeExists = Test-Path -LiteralPath $ExePath -PathType Leaf
    Write-Host ("[INFO] Executable exists: {0}" -f $exeExists)
    if (-not [string]::IsNullOrWhiteSpace($ScreenshotPath)) {
        Write-Host "[INFO] Screenshot target: $ScreenshotPath"
    }
    Write-Host "[PASS] DryRun completed; no process started and no screenshot written." -ForegroundColor Green
    exit 0
}
if (-not [Environment]::Is64BitProcess -or $env:OS -ne "Windows_NT") {
    Write-Host "[FAIL] This verifier requires 64-bit Windows." -ForegroundColor Red
    exit 2
}
if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
    Write-Host "[FAIL] GPUI smoke executable not found: $ExePath" -ForegroundColor Red
    Write-Host "[INFO] Build it in src/ui_gpui or pass -ExePath; missing executable is not PASS." -ForegroundColor Yellow
    exit 2
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class GpuiSmokeNative {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct Point {
        public int X;
        public int Y;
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
    public static extern bool ClientToScreen(IntPtr hWnd, ref Point point);

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool PostMessage(IntPtr hWnd, uint message, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll")]
    public static extern bool ShowWindow(IntPtr hWnd, int command);

    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr insertAfter, int x, int y, int width, int height, uint flags);

    [DllImport("user32.dll")]
    public static extern bool BringWindowToTop(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    public static extern IntPtr GetAncestor(IntPtr hWnd, uint flags);

    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdc, uint flags);

    public static List<WindowInfo> GetVisibleWindows(uint processId) {
        var windows = new List<WindowInfo>();
        EnumWindows(delegate(IntPtr hWnd, IntPtr data) {
            uint ownerPid;
            GetWindowThreadProcessId(hWnd, out ownerPid);
            if (ownerPid != processId || !IsWindowVisible(hWnd) || IsIconic(hWnd)) {
                return true;
            }
            var title = new StringBuilder(1024);
            var className = new StringBuilder(256);
            GetWindowText(hWnd, title, title.Capacity);
            GetClassName(hWnd, className, className.Capacity);
            Rect windowRect;
            Rect clientRect;
            GetWindowRect(hWnd, out windowRect);
            GetClientRect(hWnd, out clientRect);
            windows.Add(new WindowInfo {
                Handle = hWnd,
                Title = title.ToString(),
                ClassName = className.ToString(),
                WindowRect = windowRect,
                ClientRect = clientRect,
                Dpi = GetDpiForWindow(hWnd)
            });
            return true;
        }, IntPtr.Zero);
        return windows;
    }
}
'@

function Get-SmokeWindow {
    param([System.Diagnostics.Process]$Process)

    $windows = [GpuiSmokeNative]::GetVisibleWindows([uint32]$Process.Id)
    if ($windows.Count -eq 0) {
        return $null
    }
    $preferred = @($windows | Where-Object { $_.Title.IndexOf("Tools3000 GPUI", [System.StringComparison]::OrdinalIgnoreCase) -ge 0 })
    if ($preferred.Count -gt 0) {
        return $preferred[0]
    }
    if ($windows.Count -gt 1 -or -not [string]::IsNullOrWhiteSpace($windows[0].Title)) {
        Write-Host "[WARN] No title matched 'Tools3000 GPUI'; inspecting the visible window owned by PID $($Process.Id)." -ForegroundColor Yellow
    }
    return $windows | Sort-Object @{ Expression = {
        ($_.ClientRect.Right - $_.ClientRect.Left) * ($_.ClientRect.Bottom - $_.ClientRect.Top)
    } } -Descending | Select-Object -First 1
}

function Close-SmokeProcess {
    param([System.Diagnostics.Process]$Process)

    if ($Process.HasExited) {
        return $true
    }
    try {
        if ($Process.CloseMainWindow()) {
            if ($Process.WaitForExit(5000)) {
                return $true
            }
        }
        $hwnd = $Process.MainWindowHandle
        if ($hwnd -ne [IntPtr]::Zero) {
            [void][GpuiSmokeNative]::PostMessage($hwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
        }
        if ($Process.WaitForExit(5000)) {
            return $true
        }
        Write-Host "[WARN] Graceful close timed out; force-closing only smoke PID $($Process.Id)." -ForegroundColor Yellow
        $Process.Kill()
        return $Process.WaitForExit(5000)
    } catch {
        Write-Host "[FAIL] Could not close smoke PID $($Process.Id): $($_.Exception.Message)" -ForegroundColor Red
        return $false
    }
}

function Test-SmokeForeground {
    param([IntPtr]$Handle)

    $targetRoot = [GpuiSmokeNative]::GetAncestor($Handle, 0)
    $foreground = [GpuiSmokeNative]::GetForegroundWindow()
    $foregroundRoot = [GpuiSmokeNative]::GetAncestor($foreground, 0)
    return ($targetRoot -ne [IntPtr]::Zero -and
        ($foreground -eq $Handle -or $foregroundRoot -eq $targetRoot))
}

function Test-GpuiBackdrop {
    param([System.Drawing.Bitmap]$Bitmap)

    $width = $Bitmap.Width
    $height = $Bitmap.Height
    if ($width -lt 16 -or $height -lt 16) {
        return $false
    }
    $points = @(
        [System.Drawing.Point]::new(12, $height - 13),
        [System.Drawing.Point]::new($width - 3, $height - 3),
        [System.Drawing.Point]::new([int]($width / 4), [int]($height / 2)),
        [System.Drawing.Point]::new([int]($width * 3 / 4), [int]($height / 2)),
        [System.Drawing.Point]::new([int]($width / 2), [int]($height / 4)),
        [System.Drawing.Point]::new([int]($width / 2), [int]($height * 3 / 4)),
        [System.Drawing.Point]::new([int]($width / 2), [int]($height / 2))
    )
    $matching = 0
    foreach ($point in $points) {
        $color = $Bitmap.GetPixel($point.X, $point.Y)
        if ([Math]::Abs([int]$color.R - 36) -le 4 -and
            [Math]::Abs([int]$color.G - 36) -le 4 -and
            [Math]::Abs([int]$color.B - 40) -le 4) {
            $matching++
        }
    }
    Write-Host ("[INFO] Screenshot backdrop samples matching #242428: {0}/{1}" -f $matching, $points.Count)
    return ($matching -ge 6)
}

function New-PrintWindowBitmap {
    param(
        [IntPtr]$Handle,
        [int]$Width,
        [int]$Height
    )

    $bitmap = [System.Drawing.Bitmap]::new($Width, $Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $hdc = [IntPtr]::Zero
    try {
        $hdc = $graphics.GetHdc()
        if (-not [GpuiSmokeNative]::PrintWindow($Handle, $hdc, 2)) {
            $bitmap.Dispose()
            return [pscustomobject]@{ Bitmap = $null; Rendered = $false }
        }
        return [pscustomobject]@{ Bitmap = $bitmap; Rendered = $true }
    } catch {
        $bitmap.Dispose()
        throw
    } finally {
        if ($hdc -ne [IntPtr]::Zero) {
            $graphics.ReleaseHdc($hdc)
        }
        $graphics.Dispose()
    }
}

$process = $null
$exitCode = 1
$screenshotSkipped = $false
$keepOpenRequested = $KeepOpen.IsPresent
try {
    $hash = (Get-FileHash -LiteralPath $ExePath -Algorithm SHA256).Hash
    Write-Host "[INFO] SHA256: $hash"
    $startInfo = [System.Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $ExePath
    $startInfo.WorkingDirectory = Split-Path -Parent $ExePath
    $startInfo.UseShellExecute = $false
    $process = [System.Diagnostics.Process]::Start($startInfo)
    if ($null -eq $process) {
        throw "Process.Start returned no process."
    }
    Write-Host "[INFO] Started GPUI smoke PID $($process.Id)." -ForegroundColor Cyan

    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    $window = $null
    while ([DateTime]::UtcNow -lt $deadline) {
        if ($process.HasExited) {
            throw "Smoke process exited before its window appeared (exit code $($process.ExitCode))."
        }
        $window = Get-SmokeWindow -Process $process
        if ($null -ne $window) {
            break
        }
        Start-Sleep -Milliseconds 150
    }
    if ($null -eq $window) {
        throw "No visible top-level window for smoke PID $($process.Id) within $TimeoutSeconds seconds."
    }

    $windowWidthPx = $window.WindowRect.Right - $window.WindowRect.Left
    $windowHeightPx = $window.WindowRect.Bottom - $window.WindowRect.Top
    $clientWidthPx = $window.ClientRect.Right - $window.ClientRect.Left
    $clientHeightPx = $window.ClientRect.Bottom - $window.ClientRect.Top
    Write-Host "[INFO] HWND: $($window.Handle); class: $($window.ClassName)"
    Write-Host "[INFO] Title: '$($window.Title)'"
    Write-Host ("[INFO] Outer window: {0} x {1} px at ({2}, {3})" -f $windowWidthPx, $windowHeightPx, $window.WindowRect.Left, $window.WindowRect.Top)
    Write-Host ("[INFO] Client area: {0} x {1} px; DPI: {2}" -f $clientWidthPx, $clientHeightPx, $window.Dpi)
    if ($window.Dpi -eq 0) {
        throw "GetDpiForWindow returned 0 for HWND $($window.Handle); cannot validate DIP geometry."
    }
    $clientWidthDip = $clientWidthPx * 96.0 / $window.Dpi
    $clientHeightDip = $clientHeightPx * 96.0 / $window.Dpi
    $windowWidthDip = $windowWidthPx * 96.0 / $window.Dpi
    $windowHeightDip = $windowHeightPx * 96.0 / $window.Dpi
    Write-Host ("[INFO] DIP size: client {0:F2} x {1:F2}; outer {2:F2} x {3:F2}" -f $clientWidthDip, $clientHeightDip, $windowWidthDip, $windowHeightDip)

    $assertionsFailed = $false
    if ($window.Title.IndexOf("Tools3000 GPUI", [System.StringComparison]::OrdinalIgnoreCase) -lt 0) {
        Write-Host "[FAIL] Window title does not contain 'Tools3000 GPUI'." -ForegroundColor Red
        $assertionsFailed = $true
    }
    if ([Math]::Abs($clientWidthDip - $ExpectedWidthDip) -gt 2.0 -or [Math]::Abs($clientHeightDip - $ExpectedHeightDip) -gt 2.0) {
        Write-Host ("[FAIL] Client size {0:F2} x {1:F2} dip differs from {2} x {3} dip by more than 2 dip." -f $clientWidthDip, $clientHeightDip, $ExpectedWidthDip, $ExpectedHeightDip) -ForegroundColor Red
        $assertionsFailed = $true
    }

    if (-not [string]::IsNullOrWhiteSpace($ScreenshotPath)) {
        try {
            if (-not [Environment]::UserInteractive) {
                throw "No interactive user session is available for screen capture."
            }
            Add-Type -AssemblyName System.Drawing
            Add-Type -AssemblyName System.Windows.Forms
            [void][GpuiSmokeNative]::ShowWindow($window.Handle, 9)
            [void][GpuiSmokeNative]::SetWindowPos($window.Handle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x0043)
            [void][GpuiSmokeNative]::BringWindowToTop($window.Handle)
            [void][GpuiSmokeNative]::SetForegroundWindow($window.Handle)
            Start-Sleep -Milliseconds 300
            $foregroundReady = Test-SmokeForeground -Handle $window.Handle
            if (-not $foregroundReady) {
                Write-Host "[WARN] Smoke HWND is not foreground; refusing CopyFromScreen and trying PrintWindow only." -ForegroundColor Yellow
            } else {
                Write-Host "[PASS] Smoke HWND is the foreground root before capture." -ForegroundColor Green
            }
            $virtualScreen = [System.Windows.Forms.SystemInformation]::VirtualScreen
            $clientOrigin = [GpuiSmokeNative+Point]::new()
            $clientOrigin.X = 0
            $clientOrigin.Y = 0
            if (-not [GpuiSmokeNative]::ClientToScreen($window.Handle, [ref]$clientOrigin)) {
                throw "ClientToScreen failed for HWND $($window.Handle)."
            }
            $clientLeft = $clientOrigin.X
            $clientTop = $clientOrigin.Y
            $clientRight = $clientLeft + $clientWidthPx
            $clientBottom = $clientTop + $clientHeightPx
            if ($clientWidthPx -le 0 -or $clientHeightPx -le 0 -or
                $clientLeft -lt $virtualScreen.Left -or $clientTop -lt $virtualScreen.Top -or
                $clientRight -gt $virtualScreen.Right -or $clientBottom -gt $virtualScreen.Bottom) {
                throw "Client area is empty or not fully inside the virtual screen; capture would be misleading."
            }
            $screenshotParent = Split-Path -Parent $ScreenshotPath
            if (-not [string]::IsNullOrWhiteSpace($screenshotParent)) {
                [void][System.IO.Directory]::CreateDirectory($screenshotParent)
            }
            $bitmap = $null
            $captureMethod = ""
            $screenError = ""
            if ($foregroundReady) {
                $candidate = [System.Drawing.Bitmap]::new($clientWidthPx, $clientHeightPx)
                try {
                    $graphics = [System.Drawing.Graphics]::FromImage($candidate)
                    try {
                        $graphics.CopyFromScreen($clientLeft, $clientTop, 0, 0, $candidate.Size)
                    } finally {
                        $graphics.Dispose()
                    }
                    if (Test-GpuiBackdrop -Bitmap $candidate) {
                        $bitmap = $candidate
                        $captureMethod = "CopyFromScreen"
                    } else {
                        $screenError = "captured pixels do not match the GPUI #242428 backdrop"
                    }
                } catch {
                    $screenError = $_.Exception.Message
                } finally {
                    if ($null -eq $bitmap) {
                        $candidate.Dispose()
                    }
                }
            } else {
                $screenError = "CopyFromScreen refused because smoke HWND was not foreground"
            }
            if ($null -eq $bitmap) {
                try {
                    $printed = New-PrintWindowBitmap -Handle $window.Handle -Width $clientWidthPx -Height $clientHeightPx
                    try {
                        if ($printed.Rendered -and $null -ne $printed.Bitmap -and (Test-GpuiBackdrop -Bitmap $printed.Bitmap)) {
                            $bitmap = $printed.Bitmap
                            $captureMethod = "PrintWindow(PW_RENDERFULLCONTENT)"
                        }
                    } finally {
                        if ($null -eq $bitmap -and $null -ne $printed.Bitmap) {
                            $printed.Bitmap.Dispose()
                        }
                    }
                } catch {
                    Write-Host "[WARN] PrintWindow fallback failed: $($_.Exception.Message)" -ForegroundColor Yellow
                }
            }
            if ($null -eq $bitmap) {
                throw "Neither capture method produced the GPUI backdrop (CopyFromScreen: $screenError)."
            }
            try {
                if ($captureMethod -eq "CopyFromScreen" -and -not (Test-SmokeForeground -Handle $window.Handle)) {
                    throw "Smoke HWND lost foreground ownership before the image was saved."
                }
                $bitmap.Save($ScreenshotPath, [System.Drawing.Imaging.ImageFormat]::Png)
            } finally {
                $bitmap.Dispose()
            }
            if (-not (Test-Path -LiteralPath $ScreenshotPath -PathType Leaf) -or (Get-Item -LiteralPath $ScreenshotPath).Length -eq 0) {
                throw "Screenshot file was not created or is empty."
            }
            Write-Host "[PASS] Screenshot created using $captureMethod`: $ScreenshotPath" -ForegroundColor Green
        } catch {
            Write-Host "[SKIP] Screenshot unavailable; overall result is not PASS: $($_.Exception.Message)" -ForegroundColor Yellow
            $screenshotSkipped = $true
        }
    }

    if ($keepOpenRequested) {
        Write-Host "[INFO] -KeepOpen: smoke PID $($process.Id) is still running at HWND $($window.Handle)." -ForegroundColor Cyan
    } else {
        if (-not (Close-SmokeProcess -Process $process)) {
            $assertionsFailed = $true
        } else {
            Write-Host "[PASS] Smoke process closed." -ForegroundColor Green
        }
    }
    if ($assertionsFailed) {
        $exitCode = 1
    } elseif ($screenshotSkipped) {
        $exitCode = 2
    } else {
        $exitCode = 0
    }
} catch {
    Write-Host "[FAIL] Environment/startup/window prerequisite failed: $($_.Exception.Message)" -ForegroundColor Red
    $exitCode = 2
} finally {
    if ($null -ne $process) {
        if (-not $keepOpenRequested -and -not $process.HasExited) {
            try {
                $process.Kill()
                $null = $process.WaitForExit(5000)
                Write-Host "[INFO] Cleanup force-closed smoke PID $($process.Id)." -ForegroundColor Yellow
            } catch {
                if ($process.HasExited) {
                    Write-Host "[INFO] Smoke PID $($process.Id) exited during cleanup." -ForegroundColor Yellow
                } else {
                    Write-Host "[FAIL] Cleanup could not stop smoke PID $($process.Id): $($_.Exception.Message)" -ForegroundColor Red
                    $exitCode = 1
                }
            }
        }
        $process.Dispose()
    }
}

switch ($exitCode) {
    0 { Write-Host "[PASS] GPUI smoke verification passed." -ForegroundColor Green }
    1 { Write-Host "[FAIL] GPUI smoke verification failed an assertion or cleanup check." -ForegroundColor Red }
    2 { Write-Host "[SKIP] GPUI smoke verification incomplete due to environment/prerequisite or unavailable screenshot." -ForegroundColor Yellow }
}
Write-Host "[INFO] Exit code: $exitCode (0=PASS, 1=FAIL, 2=SKIP/environment)"
exit $exitCode
