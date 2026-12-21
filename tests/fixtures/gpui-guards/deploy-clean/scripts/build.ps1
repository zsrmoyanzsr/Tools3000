# Copy-Item "Plugin_Keycast.dll" -Destination "deploy_dist/plugins"
Copy-Item "Plugin_Capture.dll" -Destination "deploy_dist/plugins" # Plugin_Gesture must not be copied
$RequiredPackageArtifacts = @(
    "plugins\Plugin_Gesture.dll",
    "plugins\Plugin_Keycast.dll"
)
