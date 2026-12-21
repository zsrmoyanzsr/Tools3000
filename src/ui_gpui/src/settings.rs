use gpui::AsyncApp;

use crate::bridge::{Bridge, HostMessage};

/// Capability bit enabled by the settings UI PR.
pub(crate) const CAPABILITY: u32 = 0;

/// Settings UI module skeleton. Window/entity creation belongs to the settings UI PR.
pub(crate) fn handle_command(
    message: &HostMessage,
    _bridge: &Bridge,
    _cx: &mut AsyncApp,
) -> bool {
    recognizes_command(&message.name)
}

pub(crate) fn recognizes_command(name: &str) -> bool {
    matches!(
        name,
        "settings.show" | "settings.hide" | "settings.navigate" | "appearance.changed"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_settings_commands() {
        for name in [
            "settings.show",
            "settings.hide",
            "settings.navigate",
            "appearance.changed",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("clipboard.show"));
    }
}
