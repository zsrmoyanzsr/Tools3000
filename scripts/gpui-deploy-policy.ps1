#!/usr/bin/env pwsh

# Shared, read-only artifact policy for the GPUI baseline/deployment helpers.
# Dot-source this file; it deliberately performs no checks or writes on load.

Set-StrictMode -Version Latest

function Get-GpuiProjectRoot {
    $root = Split-Path -Parent $PSScriptRoot
    # A linked worktree may live at <main>\.tools3000-test-cache\<name>.
    # Defaults must still point at the main repository, never the worktree.
    $parent = Split-Path -Parent $root
    if ([string]::Equals((Split-Path -Leaf $parent), ".tools3000-test-cache", [StringComparison]::OrdinalIgnoreCase)) {
        $root = $parent
    }
    while ([string]::Equals((Split-Path -Leaf $root), ".tools3000-test-cache", [StringComparison]::OrdinalIgnoreCase)) {
        $root = Split-Path -Parent $root
    }
    return [IO.Path]::GetFullPath($root).TrimEnd([char[]]@('\', '/'))
}

function Get-GpuiRelativePath {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Root)
    $fullPath = [IO.Path]::GetFullPath($Path)
    $fullRoot = [IO.Path]::GetFullPath($Root).TrimEnd([char[]]@('\', '/'))
    $prefix = $fullRoot + [IO.Path]::DirectorySeparatorChar
    if ($fullPath.Equals($fullRoot, [StringComparison]::OrdinalIgnoreCase)) {
        return "."
    }
    if (-not $fullPath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Path is outside the expected root: $Path"
    }
    return $fullPath.Substring($prefix.Length)
}

function Get-GpuiRetainedRequiredArtifacts {
    # Mirrors the retained plugin/release gate introduced by PR #4.
    # Clipboard is a host/Rust capability, not a separately deployed plugin.
    return @(
        "Tools3000.exe",
        "Tools3000_Service.exe",
        "tools3000-cli.exe",
        "Tools3000Core.dll",
        "plugins\Plugin_Capture.dll",
        "plugins\Plugin_Capture.plugin.json",
        "plugins\Plugin_Search.dll",
        "plugins\Plugin_Search.plugin.json",
        "plugins\Plugin_DialogEnhancer.dll",
        "plugins\Plugin_DialogEnhancer.plugin.json",
        "LICENSE",
        "LICENSE-EXCEPTION.md",
        "THIRD_PARTY_NOTICES.txt",
        "SBOM.spdx.json",
        "msvcp140.dll",
        "msvcp140_atomic_wait.dll",
        "concrt140.dll",
        "vcruntime140.dll",
        "vcruntime140_1.dll"
    )
}

function Get-GpuiRetainedPluginFiles {
    return @(
        "Plugin_Capture.dll", "Plugin_Capture.plugin.json",
        "Plugin_Search.dll", "Plugin_Search.plugin.json",
        "Plugin_DialogEnhancer.dll", "Plugin_DialogEnhancer.plugin.json"
    )
}

function Test-GpuiSamePath {
    param([string]$Left, [string]$Right)
    if ([string]::IsNullOrWhiteSpace($Left) -or [string]::IsNullOrWhiteSpace($Right)) {
        return $false
    }
    return [string]::Equals(
        [IO.Path]::GetFullPath($Left).TrimEnd([char[]]@('\', '/')),
        [IO.Path]::GetFullPath($Right).TrimEnd([char[]]@('\', '/')),
        [StringComparison]::OrdinalIgnoreCase
    )
}

function Test-GpuiDroppedModuleName {
    param([string]$Name)
    if ([string]::IsNullOrWhiteSpace($Name)) { return $false }
    $leaf = Split-Path -Leaf $Name
    if ($leaf -match '(?i)WebView2Loader|EmbeddedBrowser|msedge') { return $true }
    if ($leaf -match '(?i)^Plugin_(?:Gesture|HotCorner|Keycast|QuickLook|TextExpander|KeyboardRemapper|WindowKit|WindowManager|FileLocksmith|PicasaViewer|Picasa_Viewer|Remote|RemoteBoost|Feedback).*\.dll$') {
        return $true
    }
    if ($leaf -match '(?i)^Tools3000_(?:WindowKit|WindowManager|PicasaViewer|Picasa_Viewer|Gesture|HotCorner|Keycast|QuickLook|TextExpander|KeyboardRemapper|Remote|RemoteBoost|FileLocksmith|Feedback|Update).*\.exe$') {
        return $true
    }
    return $false
}

function Get-GpuiModuleBaseline {
    param([object[]]$Modules, [string]$DeployDir)
    $banned = @($Modules | Where-Object { Test-GpuiDroppedModuleName -Name $_.ModuleName } | ForEach-Object ModuleName)
    $expectedPlugins = @("Plugin_Capture.dll", "Plugin_Search.dll", "Plugin_DialogEnhancer.dll")
    $pluginChecks = @($expectedPlugins | ForEach-Object {
        $expectedName = $_
        $expectedPath = Join-Path (Join-Path $DeployDir "plugins") $expectedName
        $loaded = @($Modules | Where-Object { [string]::Equals($_.ModuleName, $expectedName, [StringComparison]::OrdinalIgnoreCase) })
        $exact = @($loaded | Where-Object { Test-GpuiSamePath -Left $_.FileName -Right $expectedPath })
        [pscustomobject]@{
            module = $_
            expectedPath = $expectedPath
            loadedPaths = @($loaded | ForEach-Object FileName)
            status = if ($exact.Count -gt 0) { "PASS" } elseif ($loaded.Count -eq 0) { "WARN" } else { "WARN" }
            reason = if ($exact.Count -gt 0) { "loaded-from-expected-directory" } elseif ($loaded.Count -eq 0) { "not-loaded" } else { "loaded-from-unexpected-path" }
        }
    })
    return [pscustomobject]@{
        moduleCount = @($Modules).Count
        bannedModules = $banned
        retainedPluginChecks = $pluginChecks
        retainedPluginWarningCount = @($pluginChecks | Where-Object status -eq "WARN").Count
    }
}

function Test-GpuiScheduledTaskAction {
    param($Action, [string]$ExpectedExecutable, [string]$ExpectedWorkingDirectory)
    if ($null -eq $Action) { return $false }
    if (-not (Test-GpuiSamePath -Left ([string]$Action.Execute) -Right $ExpectedExecutable)) { return $false }
    if (-not [regex]::IsMatch([string]$Action.Arguments, '(?:^|\s)--silent(?:\s|$)')) { return $false }
    return Test-GpuiSamePath -Left ([string]$Action.WorkingDirectory) -Right $ExpectedWorkingDirectory
}

function Test-GpuiStartTimeMatch {
    param([string]$ActualStartTime, [string]$ExpectedStartTime)
    if ([string]::IsNullOrWhiteSpace($ExpectedStartTime)) { return $true }
    try {
        $actual = [DateTime]::Parse($ActualStartTime, [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::RoundtripKind)
        $expected = [DateTime]::Parse($ExpectedStartTime, [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::RoundtripKind)
        return ($actual - $expected).Duration() -le [TimeSpan]::FromSeconds(1)
    } catch {
        return $false
    }
}

function Test-GpuiDroppedRelativePath {
    param([Parameter(Mandatory)][string]$RelativePath)
    $path = $RelativePath.Replace('/', '\')
    if ($path -match '(?i)^(?:ui|webview2_data|msedge|webview2)(?:\\.|$)') {
        return $true
    }
    $leaf = Split-Path -Leaf $path
    if ($leaf -match '(?i)^WebView2Loader.*\.dll$') { return $true }
    if ($leaf -match '(?i)^EmbeddedBrowser.*\.(?:dll|exe)$') { return $true }
    if ($leaf -match '(?i)^msedge.*\.(?:dll|exe)$') { return $true }
    if ($leaf -match '(?i)^Tools3000_(?:WindowKit|WindowManager|PicasaViewer|Picasa_Viewer|Gesture|HotCorner|Keycast|QuickLook|TextExpander|KeyboardRemapper|Remote|RemoteBoost|FileLocksmith|Feedback|Update).*\.exe$') {
        return $true
    }
    if ($leaf -match '(?i)^Plugin_(?:Gesture|HotCorner|Keycast|QuickLook|TextExpander|KeyboardRemapper|WindowKit|WindowManager|FileLocksmith|PicasaViewer|Picasa_Viewer|Remote|RemoteBoost|Feedback).*\.(?:dll|plugin\.json)$') {
        return $true
    }
    return $false
}

function Test-GpuiUnknownArtifactRelativePath {
    param(
        [string]$RelativePath,
        [string[]]$RequiredArtifacts,
        [string[]]$AllowedPluginFiles
    )
    if (Test-GpuiDroppedRelativePath -RelativePath $RelativePath) { return $false }
    $leaf = Split-Path -Leaf $RelativePath
    if ($leaf -match '(?i)^Tools3000_.*\.exe$' -and $RequiredArtifacts -notcontains $RelativePath) {
        return $true
    }
    if ($leaf -match '(?i)^Plugin_.*\.(?:dll|json)$' -and $AllowedPluginFiles -notcontains $leaf) {
        return $true
    }
    return $false
}

function Get-GpuiDroppedArtifacts {
    param([Parameter(Mandatory)][string]$DeployDir)
    $items = [Collections.Generic.List[object]]::new()
    $droppedDirectories = @("ui", "webview2_data", "msedge", "webview2")
    foreach ($name in $droppedDirectories) {
        $path = Join-Path $DeployDir $name
        if (Test-Path -LiteralPath $path -PathType Container) {
            $items.Add([pscustomobject]@{
                RelativePath = $name
                FullPath = $path
                Kind = "Directory"
                LengthBytes = $null
            })
        }
    }

    foreach ($file in Get-ChildItem -LiteralPath $DeployDir -Recurse -File -Force -ErrorAction Stop) {
        $relative = Get-GpuiRelativePath -Path $file.FullName -Root $DeployDir
        $coveredByDirectory = $false
        foreach ($name in $droppedDirectories) {
            if ($relative.StartsWith($name + "\", [StringComparison]::OrdinalIgnoreCase)) {
                $coveredByDirectory = $true
                break
            }
        }
        if (-not $coveredByDirectory -and (Test-GpuiDroppedRelativePath -RelativePath $relative)) {
            $items.Add([pscustomobject]@{
                RelativePath = $relative
                FullPath = $file.FullName
                Kind = "File"
                LengthBytes = $file.Length
            })
        }
    }
    return @($items | Sort-Object RelativePath)
}
