use crate::bridge::{Bridge, HostMessage};

/// Settings UI module skeleton. Appearance is acknowledged here until the theme PR lands.
pub(crate) fn handle_command(message: &HostMessage, _bridge: &Bridge) -> bool {
    matches!(
        message.name.as_str(),
        "settings.show" | "settings.hide" | "settings.navigate" | "appearance.changed"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recognizes_settings_commands() {
        let bridge = Bridge::default();
        for name in [
            "settings.show",
            "settings.hide",
            "settings.navigate",
            "appearance.changed",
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
                name: "clipboard.show".to_owned(),
                params: json!({}),
            },
            &bridge,
        ));
    }
}
