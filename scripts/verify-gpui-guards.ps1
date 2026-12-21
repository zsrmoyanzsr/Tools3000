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

function Remove-CommentsForScan(
    [string]$Line,
    [string]$Extension,
    [bool]$HashComments,
    [ref]$InBlockComment
) {
    $builder = [System.Text.StringBuilder]::new()
    $quoteChars = @('"', "'")
    if ($Extension -eq ".rs") {
        $quoteChars = @('"')
    } elseif ($Extension -in @(".js", ".ts", ".tsx", ".cs")) {
        $quoteChars = @('"', "'", '`')
    }

    $inString = $null
    $escaped = $false
    $escapeChar = if ($Extension -eq ".ps1") { '`' } else { '\' }

    for ($index = 0; $index -lt $Line.Length; $index++) {
        $char = $Line[$index]
        $next = if ($index + 1 -lt $Line.Length) { $Line[$index + 1] } else { [char]0 }

        if ($InBlockComment.Value) {
            if ($char -eq '*' -and $next -eq '/') {
                $InBlockComment.Value = $false
                $index++
            }
            continue
        }

        if ($null -ne $inString) {
            [void]$builder.Append($char)
            if ($escaped) {
                $escaped = $false
                continue
            }
            if ($char -eq $escapeChar) {
                $escaped = $true
                continue
            }
            if ($char -eq $inString) {
                $inString = $null
            }
            continue
        }

        if ($quoteChars -contains $char) {
            $inString = $char
            [void]$builder.Append($char)
            continue
        }
        if ($char -eq '/' -and $next -eq '/') {
            break
        }
        if ($char -eq '/' -and $next -eq '*') {
            $InBlockComment.Value = $true
            $index++
            continue
        }
        if ($HashComments -and $char -eq '#') {
            break
        }

        [void]$builder.Append($char)
    }

    return $builder.ToString()
}

$SourceExtensions = @(
    ".rs", ".toml", ".ps1", ".cmd", ".bat", ".json", ".js", ".ts", ".tsx",
    ".cpp", ".h", ".hpp", ".c", ".cs", ".xml", ".yml", ".yaml"
)

$SourceRules = @(
    [pscustomobject]@{ Name = "WebView2Loader"; Pattern = '(?i)\bWebView2Loader\b|\bCreateCoreWebView2Environment\b|\bWebView2CompositionController\b|\bwebview2::' },
    [pscustomobject]@{ Name = "WebView2 dependency"; Pattern = '(?im)^\s*webview2(?:-sys)?\s*=' },
    [pscustomobject]@{ Name = "React ui/ path"; Pattern = '(?i)(?:^|[\s"''`(=])(?:\.{1,2}[\\/])*ui[\\/]' },
    [pscustomobject]@{ Name = "React runtime"; Pattern = '(?i)\breact(?:-dom)?\b' },
    [pscustomobject]@{ Name = "gesture entry"; Pattern = '(?i)\bPlugin_Gesture\b|\bgesture\s*\.|\bgesture::' },
    [pscustomobject]@{ Name = "hotcorner entry"; Pattern = '(?i)hot_?corner' },
    [pscustomobject]@{ Name = "keycast entry"; Pattern = '(?i)\bPlugin_Keycast\b|\bkeycast\s*\.|\bkeycast::' },
    [pscustomobject]@{ Name = "QuickLook entry"; Pattern = '(?i)\bQuickLook\b|\bquick_look::' },
    [pscustomobject]@{ Name = "Text Expander entry"; Pattern = '(?i)\bPlugin_TextExpander\b|\btextExpander\s*\.|\btext_expander::' },
    [pscustomobject]@{ Name = "Keyboard Remapper entry"; Pattern = '(?i)\bPlugin_KeyboardRemapper\b|\bkeyboardRemapper\s*\.|\bkeyboard_remapper::' },
    [pscustomobject]@{ Name = "Window Manager/WindowKit entry"; Pattern = '(?i)\bwindowManager\s*\.|\bwindow_manager::|\bWindowKit\b' },
    [pscustomobject]@{ Name = "File Locksmith entry"; Pattern = '(?i)\bfile_locksmith\s*\.|\bfile_locksmith::|\bFileLocksmith\b' },
    [pscustomobject]@{ Name = "Picasa entry"; Pattern = '(?i)\bPicasa(?:_?Viewer)?\b|\bpicasa::' },
    [pscustomobject]@{ Name = "remote entry"; Pattern = '(?i)\bremote_boost\s*\.|\bremote_boost::|\bRemoteMaster(?:Engine)?\b|\bPlugin_Remote\b' },
    [pscustomobject]@{ Name = "feedback entry"; Pattern = '(?i)\bfeedback\s*\.|\bfeedback::|\bPlugin_Feedback\b' },
    [pscustomobject]@{ Name = "upstream update entry"; Pattern = '(?i)\bupdate/channel\b|\bupdate\.channel\b|\bupdateChannel\s*[=:]|\bapi\.tools3000\.org\b|\bgithub\.com\b|\bupstream\b.{0,40}\b(?:update|channel)\b' }
)

$DroppedRules = @(
    [pscustomobject]@{ Name = "gesture artifact"; Pattern = '(?i)\bPlugin_Gesture\b|\bgesture\.dll\b|\bgesture\.plugin\.json\b' },
    [pscustomobject]@{ Name = "hotcorner artifact"; Pattern = '(?i)hot_?corner' },
    [pscustomobject]@{ Name = "keycast artifact"; Pattern = '(?i)\bPlugin_Keycast\b|\bkeycast\.dll\b|\bkeycast\.plugin\.json\b' },
    [pscustomobject]@{ Name = "QuickLook artifact"; Pattern = '(?i)\bQuickLook\b|\bquick_?look\b' },
    [pscustomobject]@{ Name = "Text Expander artifact"; Pattern = '(?i)\bPlugin_TextExpander\b|\bTextExpander\b|\btext_expander\b' },
    [pscustomobject]@{ Name = "Keyboard Remapper artifact"; Pattern = '(?i)\bKeyboardRemapper\b|\bkeyboard_remapper\b' },
    [pscustomobject]@{ Name = "Window Manager/WindowKit artifact"; Pattern = '(?i)\bWindowKit\b|\bwindow_?manager\b' },
    [pscustomobject]@{ Name = "File Locksmith artifact"; Pattern = '(?i)\bFileLocksmith\b|\bfile_locksmith\b' },
    [pscustomobject]@{ Name = "Picasa artifact"; Pattern = '(?i)\bPicasa(?:_?Viewer)?\b|\bpicasaviewer\b' },
    [pscustomobject]@{ Name = "remote artifact"; Pattern = '(?i)\bremote_boost\b|\bRemoteMaster(?:Engine)?\b|\bRemoteBoost\b|\bPlugin_Remote\b' },
    [pscustomobject]@{ Name = "feedback artifact"; Pattern = '(?i)feedback' },
    [pscustomobject]@{ Name = "upstream update artifact"; Pattern = '(?i)\bupdate/channel\b|\bupdate\.channel\b|\bapi\.tools3000\.org\b|\bgithub\.com\b' }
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
        $extension = $file.Extension.ToLowerInvariant()
        $hashComments = $extension -in @(".ps1", ".cmd", ".bat", ".toml", ".yml", ".yaml")
        $inBlockComment = $false
        $inDroppedDenylist = $false
        for ($index = 0; $index -lt $lines.Count; $index++) {
            $codeLine = (Remove-CommentsForScan $lines[$index] $extension $hashComments ([ref]$inBlockComment)).Trim()
            if ($codeLine.Length -eq 0) {
                continue
            }

            $denylistOpenedThisLine = $false
            if ($codeLine -match '(?i)(?:dropped|deny|denied|forbidden|excluded|blocked|unsupported)[A-Za-z0-9_]*\s*(?:=|:).*[\[\(\{]') {
                $inDroppedDenylist = $true
                $denylistOpenedThisLine = $true
                $lastOpeningDelimiter = [Math]::Max(
                    $codeLine.LastIndexOf('['),
                    [Math]::Max($codeLine.LastIndexOf('('), $codeLine.LastIndexOf('{')))
                if ($lastOpeningDelimiter -ge 0) {
                    $afterOpeningDelimiter = $codeLine.Substring($lastOpeningDelimiter + 1)
                    if ($afterOpeningDelimiter.Contains(']') -or
                        $afterOpeningDelimiter.Contains(')') -or
                        $afterOpeningDelimiter.Contains('}')) {
                        $inDroppedDenylist = $false
                    }
                }
            }
            $isNegativeContext = $inDroppedDenylist -or
                $codeLine -match '(?i)\b(?:dropped|deny|denied|forbidden|excluded|exclude|blocked|unsupported|not_supported|disabled|reject)[A-Za-z0-9_]*\b'

            foreach ($rule in $SourceRules) {
                $isDroppedModuleRule = $rule.Name -notin @("WebView2Loader", "WebView2 dependency", "React ui/ path", "React runtime")
                if ($isDroppedModuleRule -and $isNegativeContext) {
                    continue
                }
                if ($codeLine -match $rule.Pattern) {
                    Add-Violation "GPUI source" $file.FullName ($index + 1) $rule.Name $lines[$index]
                }
            }

            if ($inDroppedDenylist -and -not $denylistOpenedThisLine -and
                ($codeLine.Contains(']') -or $codeLine.Contains(')') -or $codeLine.Contains('}'))) {
                $inDroppedDenylist = $false
            }
        }
    }
    Write-Host "[INFO] Scanned $($files.Count) GPUI source/config files."
}

function Test-HasFailClosedDroppedArtifactGate([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $false
    }
    $content = Get-Content -LiteralPath $Path -Raw
    return ($content -match '(?i)\$DroppedArtifacts\s*=') -and
        ($content -match '(?i)\bthrow\b')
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
        $deployScript = Join-Path $ProjectRoot "deploy.ps1"
        if (Test-HasFailClosedDroppedArtifactGate $deployScript) {
            $repositoryDeployFiles = @($repositoryDeployFiles | Where-Object { $_ -ne "scripts/build.ps1" })
            Write-Host "[INFO] deploy.ps1 has a fail-closed dropped-artifact gate; build/package references are not treated as auto-deploy."
        }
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
    $removalMarker = '(?i)\bRemove-Item\b|\bDelTree\b|\bRemove-[A-Za-z]+\b|\btaskkill\b|\bStop-Process\b|-E\s+(?:rm|remove)(?:\s|$)'
    $negativeMarker = '(?i)\b(?:Dropped|Deny|Denied|Forbidden|Excluded|Exclude|Skip|Ignored|Blocked)[A-Za-z0-9_]*\b|-notmatch|-notlike|-notcontains'
    $artifactMarker = '(?i)\.(?:exe|dll|plugin\.json)\b'

    foreach ($file in $deployFiles) {
        $lines = @(Get-Content -LiteralPath $file)
        $isCmake = [System.IO.Path]::GetFileName($file) -eq "CMakeLists.txt"
        $extension = [System.IO.Path]::GetExtension($file).ToLowerInvariant()
        $hashComments = $isCmake -or $extension -in @(".ps1", ".cmd", ".bat", ".toml", ".yml", ".yaml")
        $inBlockComment = $false
        $inDeployArray = $false
        $deployArrayIsNegative = $false
        $inCmakeBlock = $false
        $cmakeBlockDeploys = $false
        $inCmakeRemoval = $false

        for ($index = 0; $index -lt $lines.Count; $index++) {
            $line = $lines[$index]
            $trimmed = (Remove-CommentsForScan $line $extension $hashComments ([ref]$inBlockComment)).Trim()
            if ($trimmed.Length -eq 0) {
                continue
            }

            if ($isCmake -and $inCmakeRemoval -and $trimmed -match '(?i)^COMMAND\b') {
                $inCmakeRemoval = $false
            }
            $isRemoval = $trimmed -match $removalMarker -or $inCmakeRemoval
            $isNegative = $trimmed -match $negativeMarker

            if ($trimmed -match '(?i)\$[A-Za-z0-9_]*(?:RequiredArtifacts|Artifacts|Files|Plugins|Payload|Binaries)[A-Za-z0-9_]*\s*=\s*@\(') {
                $inDeployArray = $true
                $deployArrayIsNegative = $isNegative -or $isRemoval
            }

            if ($isCmake) {
                if ($trimmed -match '(?i)-E\s+(?:rm|remove)(?:\s|$)') {
                    $inCmakeRemoval = $true
                }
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
                $inCmakeRemoval = $false
            }
        }
    }

    Write-Host "[INFO] Scanned $($deployFiles.Count) GPUI/build/deploy files."
}

function Test-CMakeGpuiBuildIntegration {
    if (-not $GpuiPresent) {
        return
    }
    $cmakePath = Join-Path $ProjectRoot "CMakeLists.txt"
    if (-not (Test-Path -LiteralPath $cmakePath -PathType Leaf)) {
        return
    }
    $cmake = Get-Content -LiteralPath $cmakePath -Raw
    if ($cmake -notmatch 'TOOLS3000_ENABLE_GPUI') {
        return
    }
    $requiredPatterns = [ordered]@{
        "default-off option" = 'option\s*\(\s*TOOLS3000_ENABLE_GPUI\s+"[^"]+"\s+OFF\s*\)'
        "drop_guard rustflag" = '-Zcrate-attr=feature\(drop_guard\)'
        "trim_prefix_suffix rustflag" = '-Zcrate-attr=feature\(trim_prefix_suffix\)'
        "abort panic strategy" = 'CARGO_PROFILE_RELEASE_PANIC=abort'
        "shared nightly rustc" = 'which\s+--toolchain\s+nightly\s+rustc'
        "forced GPUI C ABI link" = '/INCLUDE:t3k_gpui_start'
        "locked nightly lib build" = '\+nightly\s+build\s+--release\s+--locked\s+--lib'
        "isolated Cargo target directory" = 'CARGO_TARGET_DIR='
        "host compile definition" = 'TOOLS3000_ENABLE_GPUI=1'
    }
    foreach ($entry in $requiredPatterns.GetEnumerator()) {
        if ($cmake -notmatch $entry.Value) {
            Add-Violation "GPUI CMake" $cmakePath 1 $entry.Key "Missing required CMake integration: $($entry.Key)"
        }
    }
    foreach ($line in ($cmake -split '\r?\n')) {
        $codeLine = ($line -split '#', 2)[0]
        if ($codeLine -match '\-\-offline\b') {
            Add-Violation "GPUI CMake" $cmakePath 1 "forced offline build" $line
        }
    }
}

function Test-LinkSuppressionFlags {
    # These flags can hide the duplicate Rust std symbols that the shared
    # nightly toolchain is meant to prevent. Scan build paths, not documentation.
    $files = [System.Collections.Generic.List[System.IO.FileInfo]]::new()
    $rootCmake = Join-Path $ProjectRoot "CMakeLists.txt"
    if (Test-Path -LiteralPath $rootCmake -PathType Leaf) {
        $files.Add((Get-Item -LiteralPath $rootCmake))
    }
    foreach ($relativeRoot in @("scripts", "tests")) {
        $directory = Join-Path $ProjectRoot $relativeRoot
        if (-not (Test-Path -LiteralPath $directory -PathType Container)) {
            continue
        }
        foreach ($file in Get-ChildItem -LiteralPath $directory -Recurse -File) {
            $relative = Get-RelativePath $file.FullName
            # The guard tests and their negative fixtures contain the forbidden
            # tokens as data; the guard itself must not flag its rule definitions.
            if ($relative -in @("scripts/verify-gpui-guards.ps1", "scripts/test-gpui-guards.ps1") -or
                $relative.StartsWith("tests/fixtures/gpui-guards/", [System.StringComparison]::OrdinalIgnoreCase)) {
                continue
            }
            $isCmake = $file.Name -eq "CMakeLists.txt"
            if ($isCmake -or $file.Extension.ToLowerInvariant() -in $SourceExtensions -or
                $file.Extension.ToLowerInvariant() -eq ".cmake") {
                $files.Add($file)
            }
        }
    }

    $rules = @(
        [pscustomobject]@{ Name = "link suppression"; Pattern = '(?i)/FORCE:MULTIPLE\b' },
        [pscustomobject]@{ Name = "link suppression"; Pattern = '(?i)/NODEFAULTLIB\b' },
        [pscustomobject]@{ Name = "link suppression"; Pattern = '(?i)--allow-multiple-definition\b' }
    )
    foreach ($file in $files) {
        $lines = @(Get-Content -LiteralPath $file.FullName)
        $extension = $file.Extension.ToLowerInvariant()
        $isCmake = $file.Name -eq "CMakeLists.txt"
        $hashComments = $isCmake -or $extension -in @(".ps1", ".cmd", ".bat", ".toml", ".yml", ".yaml")
        $inBlockComment = $false
        for ($index = 0; $index -lt $lines.Count; $index++) {
            $codeLine = Remove-CommentsForScan $lines[$index] $extension $hashComments ([ref]$inBlockComment)
            foreach ($rule in $rules) {
                if ($codeLine -match $rule.Pattern) {
                    Add-Violation "GPUI link" $file.FullName ($index + 1) $rule.Name $lines[$index]
                }
            }
        }
    }
    Write-Host "[INFO] Scanned $($files.Count) GPUI build files for link suppression flags."
}

Test-SourceBoundaries
Test-DeploymentBoundaries
Test-CMakeGpuiBuildIntegration
Test-LinkSuppressionFlags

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
