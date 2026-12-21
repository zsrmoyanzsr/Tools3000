use crate::bridge::{Bridge, HostMessage};

/// Clipboard UI module skeleton. Window/entity creation belongs to the clipboard UI PR.
pub(crate) fn handle_command(message: &HostMessage, _bridge: &Bridge) -> bool {
    matches!(
        message.name.as_str(),
        "clipboard.show" | "clipboard.toggle" | "clipboard.hide" | "clipboard.updated"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recognizes_clipboard_commands() {
        let bridge = Bridge::default();
        for name in [
            "clipboard.show",
            "clipboard.toggle",
            "clipboard.hide",
            "clipboard.updated",
        ] {
            assert!(handle_command(
                &HostMessage {
                    name: name.to_owned(),
                    params: json!({}),
                },
                &bridge,
            ));
        }
        assert!(!handle_command(
            &HostMessage {
                name: "launcher.show".to_owned(),
                params: json!({}),
            },
            &bridge,
        ));
    }
}
