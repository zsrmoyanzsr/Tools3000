#!/usr/bin/env pwsh
#requires -Version 5.1
<#
.SYNOPSIS
Dry-run fixtures for verify-gpui-host-smoke.ps1 window selection.

.DESCRIPTION
Exercises each single-window argument path under StrictMode without starting a
process or requiring the host-smoke executable to exist.
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$verifierPath = Join-Path $PSScriptRoot "verify-gpui-host-smoke.ps1"
$shellPath = (Get-Process -Id $PID).Path
$failures = 0

foreach ($windowName in @("settings", "launcher", "clipboard")) {
    $output = & $shellPath -NoProfile -File $verifierPath -Windows $windowName -DryRun 2>&1
    if ($LASTEXITCODE -ne 0) {
        $failures++
        Write-Host "[FAIL] -Windows $windowName dry-run exited $LASTEXITCODE`: $($output -join ' ')" -ForegroundColor Red
        continue
    }
    if (($output -join "`n") -notmatch [regex]::Escape("Selected windows: $windowName;")) {
        $failures++
        Write-Host "[FAIL] -Windows $windowName selected the wrong window set: $($output -join ' ')" -ForegroundColor Red
        continue
    }
    if (($output -join "`n") -notmatch "DryRun completed; no process started") {
        $failures++
        Write-Host "[FAIL] -Windows $windowName dry-run did not report no process start: $($output -join ' ')" -ForegroundColor Red
    }
}

if ($failures -gt 0) { exit 1 }
Write-Host "[PASS] GPUI host-smoke window-selection dry-runs passed; no process was started." -ForegroundColor Green
exit 0
