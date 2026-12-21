const DROPPED_MODULES: &[&str] = &[
    "Plugin_Gesture",
    "gesture.enabled",
    "hotcorner",
    "Plugin_Keycast",
    "keycast.enabled",
    "QuickLook",
    "Plugin_TextExpander",
    "textExpander.enabled",
    "keyboardRemapper.enabled",
    "windowManager.enabled",
    "WindowKit",
    "file_locksmith.enabled",
    "Picasa",
    "remote_boost.enabled",
    "feedback.submit",
    "update/channel",
];

pub fn is_dropped(name: &str) -> bool {
    DROPPED_MODULES.contains(&name)
}
