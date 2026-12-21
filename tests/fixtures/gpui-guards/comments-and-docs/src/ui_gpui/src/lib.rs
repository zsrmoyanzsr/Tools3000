/// Plugin_Gesture is disabled by policy.
/// gesture.disabled by policy; remote transport is unused; feedback.submit is forbidden.
//! WebView2Loader and QuickLook are mentioned only in documentation.
/*
Plugin_Keycast, textExpander.enabled, WindowKit, file_locksmith.enabled,
Picasa, remote_boost.enabled, feedback.submit, update/channel.
*/
const POLICY: &str = "gesture disabled by policy; remote transport is unused; feedback is forbidden";
const URL: &str = "https://example.test/path";

pub fn ok() {} // Plugin_Gesture must not be enabled here.
