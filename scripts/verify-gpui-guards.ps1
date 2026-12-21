#!/usr/bin/env pwsh
param(
    [string]$ProjectRoot = (Split-Path -Parent $PSScriptRoot)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ProjectRoot = [System.IO.Path]::GetFullPath($ProjectRoot).TrimEnd([char[]]@('\', '/'))
if (-not (Test-Path -LiteralPath $ProjectRoot -PathType Container)) {
    throw "Project root does not exist: $ProjectRoot"
}

$SourceRoot = Join-Path $ProjectRoot "src/ui_gpui"
$GpuiManifest = Join-Path $SourceRoot "Cargo.toml"
$GpuiPresent = Test-Path -LiteralPath $GpuiManifest -PathType Leaf
$Violations = [System.Collections.Generic.List[string]]::new()

function Get-RelativePath([string]$Path) {
    $fullPath = [System.IO.Path]::GetFullPath($Path)
    $prefix = $ProjectRoot + [System.IO.Path]::DirectorySeparatorChar
    if ($fullPath.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        return $fullPath.Substring($prefix.Length).Replace('\', '/')
    }
    return $fullPath.Replace('\', '/')
}

function Add-Violation(
    [string]$Category,
    [string]$Path,
    [int]$LineNumber,
    [string]$Rule,
    [string]$Text
) {
    $snippet = $Text.Trim()
    if ($snippet.Length -gt 240) {
        $snippet = $snippet.Substring(0, 237) + "..."
    }
    $Violations.Add("[$Category] $(Get-RelativePath $Path):$LineNumber ($Rule): $snippet")
}

$SourceExtensions = @(
    ".rs", ".toml", ".ps1", ".cmd", ".bat", ".json", ".js", ".ts", ".tsx",
    ".cpp", ".h", ".hpp", ".c", ".cs", ".xml", ".yml", ".yaml"
)

$SourceRules = @(
    [pscustomobject]@{ Name = "WebView2"; Pattern = '(?i)webview2(?:loader)?' },
    [pscustomobject]@{ Name = "React ui/ path"; Pattern = '(?i)(?:^|[\s"''`(=])(?:\.{1,2}[\\/])*ui[\\/]' },
    [pscustomobject]@{ Name = "React runtime"; Pattern = '(?i)\breact(?:-dom)?\b' },
    [pscustomobject]@{ Name = "gesture entry"; Pattern = '(?i)gestures?|plugin_gesture' },
    [pscustomobject]@{ Name = "hotcorner entry"; Pattern = '(?i)hot_?corner' },
    [pscustomobject]@{ Name = "keycast entry"; Pattern = '(?i)key_?cast|plugin_keycast' },
    [pscustomobject]@{ Name = "QuickLook entry"; Pattern = '(?i)quick_?look' },
    [pscustomobject]@{ Name = "Text Expander entry"; Pattern = '(?i)text_?expander' },
    [pscustomobject]@{ Name = "Keyboard Remapper entry"; Pattern = '(?i)keyboard_?remapper' },
    [pscustomobject]@{ Name = "Window Manager/WindowKit entry"; Pattern = '(?i)window_?manager|windowkit' },
    [pscustomobject]@{ Name = "File Locksmith entry"; Pattern = '(?i)file_?locksmith' },
    [pscustomobject]@{ Name = "Picasa entry"; Pattern = '(?i)picasa(?:_?viewer)?' },
    [pscustomobject]@{ Name = "remote entry"; Pattern = '(?i)remote(?:_?boost)?|RemoteMaster(?:Engine)?' },
    [pscustomobject]@{ Name = "feedback entry"; Pattern = '(?i)feedback' },
    [pscustomobject]@{ Name = "upstream update entry"; Pattern = '(?i)\bupstream\b.{0,60}\b(?:update|channel)\b|\b(?:update|channel)\b.{0,60}\bupstream\b|\bapi\.tools3000\.org\b|\bgithub\.com\b' }
)

$DroppedRules = @(
    [pscustomobject]@{ Name = "gesture artifact"; Pattern = '(?i)gestures?|plugin_gesture' },
    [pscustomobject]@{ Name = "hotcorner artifact"; Pattern = '(?i)hot_?corner' },
    [pscustomobject]@{ Name = "keycast artifact"; Pattern = '(?i)key_?cast|plugin_keycast' },
    [pscustomobject]@{ Name = "QuickLook artifact"; Pattern = '(?i)quick_?look' },
    [pscustomobject]@{ Name = "Text Expander artifact"; Pattern = '(?i)text_?expander' },
    [pscustomobject]@{ Name = "Keyboard Remapper artifact"; Pattern = '(?i)keyboard_?remapper' },
    [pscustomobject]@{ Name = "Window Manager/WindowKit artifact"; Pattern = '(?i)window_?manager|windowkit' },
    [pscustomobject]@{ Name = "File Locksmith artifact"; Pattern = '(?i)file_?locksmith' },
    [pscustomobject]@{ Name = "Picasa artifact"; Pattern = '(?i)picasa(?:_?viewer)?' },
    [pscustomobject]@{ Name = "remote artifact"; Pattern = '(?i)remote(?:_?boost)?|RemoteMaster(?:Engine)?' },
    [pscustomobject]@{ Name = "feedback artifact"; Pattern = '(?i)feedback' },
    [pscustomobject]@{ Name = "upstream update artifact"; Pattern = '(?i)\bupstream\b.{0,60}\b(?:update|channel)\b|\b(?:update|channel)\b.{0,60}\bupstream\b|\bapi\.tools3000\.org\b|\bgithub\.com\b' }
)

function Test-ExcludedSourcePath([string]$Path) {
    $relative = Get-RelativePath $Path
    $parts = $relative -split '/'
    foreach ($part in $parts) {
        if ($part -in @("vendor", "target", ".git")) {
            return $true
        }
    }
    return $false
}

function Find-SourceFiles {
    if (-not (Test-Path -LiteralPath $SourceRoot -PathType Container)) {
        return @()
    }
    return @(Get-ChildItem -LiteralPath $SourceRoot -Recurse -File | Where-Object {
        -not (Test-ExcludedSourcePath $_.FullName) -and
        $_.Extension.ToLowerInvariant() -in $SourceExtensions
    })
}

function Test-SourceBoundaries {
    $files = @(Find-SourceFiles)
    if ($files.Count -eq 0) {
        Write-Host "[SKIP] No GPUI source files found under src/ui_gpui."
        return
    }

    foreach ($file in $files) {
        $lines = @(Get-Content -LiteralPath $file.FullName)
        $inDroppedDenylist = $false
        for ($index = 0; $index -lt $lines.Count; $index++) {
            $trimmed = $lines[$index].Trim()
            if ($trimmed.Length -eq 0 -or $trimmed.StartsWith("//") -or
                $trimmed.StartsWith("#") -or $trimmed.StartsWith("/*") -or
                $trimmed.StartsWith("*") -or $trimmed.StartsWith("*/")) {
                continue
            }

            $denylistOpenedThisLine = $false
            if ($trimmed -match '(?i)(?:dropped|deny|denied|forbidden|excluded|blocked|unsupported)[A-Za-z0-9_]*\s*(?:=|:).*[\[\(\{]') {
                $inDroppedDenylist = $true
                $denylistOpenedThisLine = $true
                $lastOpeningDelimiter = [Math]::Max(
                    $trimmed.LastIndexOf('['),
                    [Math]::Max($trimmed.LastIndexOf('('), $trimmed.LastIndexOf('{')))
                if ($lastOpeningDelimiter -ge 0) {
                    $afterOpeningDelimiter = $trimmed.Substring($lastOpeningDelimiter + 1)
                    if ($afterOpeningDelimiter.Contains(']') -or
                        $afterOpeningDelimiter.Contains(')') -or
                        $afterOpeningDelimiter.Contains('}')) {
                        $inDroppedDenylist = $false
                    }
                }
            }
            $isNegativeContext = $inDroppedDenylist -or
                $trimmed -match '(?i)\b(?:dropped|deny|denied|forbidden|excluded|exclude|blocked|unsupported|not_supported|disabled|reject)[A-Za-z0-9_]*\b'

            foreach ($rule in $SourceRules) {
                $isDroppedModuleRule = $rule.Name -notin @("WebView2", "React ui/ path", "React runtime")
                if ($isDroppedModuleRule -and $isNegativeContext) {
                    continue
                }
                if ($lines[$index] -match $rule.Pattern) {
                    Add-Violation "GPUI source" $file.FullName ($index + 1) $rule.Name $lines[$index]
                }
            }

            if ($inDroppedDenylist -and -not $denylistOpenedThisLine -and
                ($trimmed.Contains(']') -or $trimmed.Contains(')') -or $trimmed.Contains('}'))) {
                $inDroppedDenylist = $false
            }
        }
    }
    Write-Host "[INFO] Scanned $($files.Count) GPUI source/config files."
}

function Test-DeploymentBoundaries {
    $deployFiles = [System.Collections.Generic.List[string]]::new()
    $workflow = Join-Path $ProjectRoot ".github/workflows/gpui-ci.yml"
    if (Test-Path -LiteralPath $workflow -PathType Leaf) {
        $deployFiles.Add($workflow)
    }

    if ($GpuiPresent) {
        $repositoryDeployFiles = @(
            "CMakeLists.txt",
            "deploy.ps1",
            "scripts/build.ps1",
            "scripts/release.ps1",
            ".github/workflows/release.yml",
            "packaging/installer/installer.iss"
        )
        foreach ($relative in $repositoryDeployFiles) {
            $candidate = Join-Path $ProjectRoot $relative
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                $deployFiles.Add($candidate)
            }
        }
    } else {
        Write-Host "[SKIP] Repository deploy allowlist enforcement waits for src/ui_gpui/Cargo.toml; only the new GPUI workflow is checked now."
    }

    $deployMarker = '(?i)Copy-Item|Move-Item|Rename-Item|file\s*\(\s*COPY|install\s*\(\s*(?:FILES|PROGRAMS)|cmake\s+-E\s+(?:copy|copy_directory)|RequiredArtifacts|ArtifactsToDeploy|FilesToDeploy|PluginsToDeploy|DeployDir|deploy_dist|StagingDir|Stage(?:Dir|Path)?|\$[A-Za-z0-9_]*(?:Artifact|Exe|Plugin|Binary|Payload)[A-Za-z0-9_]*\s*=|set\s*\(\s*[A-Za-z0-9_]*(?:DEPLOY|ARTIFACT|PLUGIN|PAYLOAD|FILES)'
    $removalMarker = '(?i)\bRemove-Item\b|\bDelTree\b|\bRemove-[A-Za-z]+\b|\btaskkill\b|\bStop-Process\b'
    $negativeMarker = '(?i)\b(?:Dropped|Deny|Denied|Forbidden|Excluded|Exclude|Skip|Ignored|Blocked)[A-Za-z0-9_]*\b|-notmatch|-notlike|-notcontains'
    $artifactMarker = '(?i)\.(?:exe|dll|plugin\.json)\b'

    foreach ($file in $deployFiles) {
        $lines = @(Get-Content -LiteralPath $file)
        $isCmake = [System.IO.Path]::GetFileName($file) -eq "CMakeLists.txt"
        $inDeployArray = $false
        $deployArrayIsNegative = $false
        $inCmakeBlock = $false
        $cmakeBlockDeploys = $false

        for ($index = 0; $index -lt $lines.Count; $index++) {
            $line = $lines[$index]
            $trimmed = $line.Trim()
            if ($trimmed.Length -eq 0 -or $trimmed.StartsWith("#") -or $trimmed.StartsWith("//")) {
                continue
            }

            $isRemoval = $trimmed -match $removalMarker
            $isNegative = $trimmed -match $negativeMarker

            if ($trimmed -match '(?i)\$[A-Za-z0-9_]*(?:RequiredArtifacts|Artifacts|Files|Plugins|Payload|Binaries)[A-Za-z0-9_]*\s*=\s*@\(') {
                $inDeployArray = $true
                $deployArrayIsNegative = $isNegative -or $isRemoval
            }

            if ($isCmake) {
                if ($trimmed -match '(?i)^\s*(?:install\s*\(|file\s*\(\s*COPY)') {
                    $inCmakeBlock = $true
                    $cmakeBlockDeploys = $true
                } elseif ($trimmed -match '(?i)^\s*add_custom_command\s*\(') {
                    $inCmakeBlock = $true
                    $cmakeBlockDeploys = $false
                }

                if ($inCmakeBlock -and $trimmed -match '(?i)-E\s+(?:copy|copy_if_different|copy_directory)|-E\s+make_directory\s+.*(?:plugins|deploy|staging)|(?:LIBRARY|ARCHIVE|RUNTIME)\s+DESTINATION') {
                    $cmakeBlockDeploys = $true
                }
            }

            $isDeployLine = $trimmed -match $deployMarker -or
                ((-not $isCmake) -and $trimmed -match $artifactMarker) -or
                $inDeployArray -or ($inCmakeBlock -and $cmakeBlockDeploys)
            if ($isDeployLine -and -not $isRemoval -and -not $isNegative -and -not $deployArrayIsNegative) {
                foreach ($rule in $DroppedRules) {
                    if ($trimmed -match $rule.Pattern) {
                        Add-Violation "deploy allowlist" $file ($index + 1) $rule.Name $line
                    }
                }
            }

            if ($inDeployArray -and $trimmed.Contains(')')) {
                $inDeployArray = $false
                $deployArrayIsNegative = $false
            }

            if ($isCmake -and $inCmakeBlock -and $trimmed -match '\)\s*$') {
                $inCmakeBlock = $false
                $cmakeBlockDeploys = $false
            }
        }
    }

    Write-Host "[INFO] Scanned $($deployFiles.Count) GPUI/build/deploy files."
}

Test-SourceBoundaries
Test-DeploymentBoundaries

if ($Violations.Count -gt 0) {
    Write-Host "[FAIL] GPUI migration guard violations:" -ForegroundColor Red
    foreach ($violation in $Violations) {
        Write-Host " - $violation" -ForegroundColor Red
    }
    exit 1
}

Write-Host "[OK] GPUI migration guards passed." -ForegroundColor Green
if (-not $GpuiPresent) {
    Write-Host "[SKIP] GPUI crate checks will activate when src/ui_gpui/Cargo.toml is merged."
}
