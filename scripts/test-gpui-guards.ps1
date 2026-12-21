#!/usr/bin/env pwsh

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$Guard = Join-Path $ProjectRoot "scripts/verify-gpui-guards.ps1"
$FixtureRoot = Join-Path $ProjectRoot "tests/fixtures/gpui-guards"

$Cases = @(
    @{
        Name = "comments-and-docs"
        ExpectedExit = 0
        Required = @()
    },
    @{
        Name = "entrypoints"
        ExpectedExit = 1
        Required = @(
            "Plugin_Gesture", "gesture.enabled", "hotcorner", "Plugin_Keycast",
            "keycast.enabled", "QuickLook", "Plugin_TextExpander", "textExpander.enabled",
            "keyboardRemapper.enabled", "windowManager.enabled", "WindowKit",
            "file_locksmith.enabled", "Picasa", "remote_boost.enabled", "feedback.submit",
            "WebView2Loader", "webview2 =", "ui/dist", "update/channel"
        )
    },
    @{
        Name = "denylist"
        ExpectedExit = 0
        Required = @()
    },
    @{
        Name = "deploy-copy"
        ExpectedExit = 1
        Required = @("Plugin_Gesture.dll")
    },
    @{
        Name = "deploy-clean"
        ExpectedExit = 0
        Required = @()
    },
    @{
        Name = "cmake-gpui"
        ExpectedExit = 0
        Required = @()
    },
    @{
        Name = "cmake-gpui-broken"
        ExpectedExit = 1
        Required = @("drop_guard rustflag", "forced offline build")
    },
    @{
        Name = "link-suppression-broken"
        ExpectedExit = 1
        Required = @("link suppression", "/FORCE:MULTIPLE", "/NODEFAULTLIB", "--allow-multiple-definition")
    }
)

foreach ($case in $Cases) {
    $caseRoot = Join-Path $FixtureRoot $case.Name
    if (-not (Test-Path -LiteralPath $caseRoot -PathType Container)) {
        throw "Missing GPUI guard fixture: $caseRoot"
    }

    $output = & pwsh -NoProfile -File $Guard -ProjectRoot $caseRoot 2>&1
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne $case.ExpectedExit) {
        $output | ForEach-Object { Write-Host $_ }
        throw "Fixture '$($case.Name)' expected exit $($case.ExpectedExit), got $exitCode"
    }

    foreach ($required in $case.Required) {
        if (-not ($output -join "`n").Contains($required)) {
            $output | ForEach-Object { Write-Host $_ }
            throw "Fixture '$($case.Name)' did not report expected token '$required'"
        }
    }

    Write-Host "[OK] GPUI guard fixture: $($case.Name)"
}

Write-Host "[OK] All $($Cases.Count) GPUI guard fixture cases passed."
