use gpui::AsyncApp;

use crate::bridge::{Bridge, HostMessage};

/// Capability bit enabled by the launcher UI PR.
pub(crate) const CAPABILITY: u32 = 0;

/// Launcher UI module skeleton. Window/entity creation belongs to the launcher UI PR.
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
        "launcher.show" | "launcher.toggle" | "launcher.hide" | "launcher.results"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_launcher_commands() {
        for name in [
            "launcher.show",
            "launcher.toggle",
            "launcher.hide",
            "launcher.results",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("settings.show"));
    }
}
