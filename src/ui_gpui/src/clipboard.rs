use gpui::AsyncApp;

use crate::bridge::{Bridge, HostMessage};

/// Capability bit enabled by the clipboard UI PR.
pub(crate) const CAPABILITY: u32 = 0;

/// Clipboard UI module skeleton. Window/entity creation belongs to the clipboard UI PR.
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
        "clipboard.show" | "clipboard.toggle" | "clipboard.hide" | "clipboard.updated"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_clipboard_commands() {
        for name in [
            "clipboard.show",
            "clipboard.toggle",
            "clipboard.hide",
            "clipboard.updated",
        ] {
            assert!(recognizes_command(name));
        }
        assert!(!recognizes_command("launcher.show"));
    }
}
