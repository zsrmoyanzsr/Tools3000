use crate::bridge::{Bridge, HostMessage};

/// Launcher UI module skeleton. Window/entity creation belongs to the launcher UI PR.
pub(crate) fn handle_command(message: &HostMessage, _bridge: &Bridge) -> bool {
    matches!(
        message.name.as_str(),
        "launcher.show" | "launcher.toggle" | "launcher.hide" | "launcher.results"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recognizes_launcher_commands() {
        let bridge = Bridge::default();
        for name in [
            "launcher.show",
            "launcher.toggle",
            "launcher.hide",
            "launcher.results",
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
                name: "settings.show".to_owned(),
                params: json!({}),
            },
            &bridge,
        ));
    }
}
