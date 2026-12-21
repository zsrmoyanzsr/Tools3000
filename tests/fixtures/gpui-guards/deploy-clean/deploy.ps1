$DroppedArtifacts = @(
    "plugins\Plugin_Gesture.dll",
    "plugins\Plugin_Keycast.dll"
)
foreach ($Artifact in $DroppedArtifacts) {
    if (Test-Path -LiteralPath $Artifact) {
        throw "Release artifact contains a dropped module: $Artifact"
    }
}
