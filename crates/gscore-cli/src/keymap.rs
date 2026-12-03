//! `keymap`: the app's key bindings: every action id with its keys on this platform, and
//! the built-in keymap. The user's changes live in the settings (`config.toml`).

use gscore_edit::{ACTIONS, DEFAULT_KEYMAP, Keymap};

use crate::CliError;

/// Prints where the app keeps changed shortcuts, the action ids with their built-in keys,
/// and the built-in keymap.
pub(crate) fn run() -> Result<String, CliError> {
    let mut out = String::new();
    match gscore_session::default_config_dir() {
        Some(dir) => out.push_str(&format!(
            "Shortcuts are changed in the app (Settings > Editor) and kept in {}\n\
             (`shortcuts`); a keymap.txt from an older version is imported once.\n\n",
            dir.join(gscore_session::SETTINGS_FILE).display()
        )),
        None => out.push_str("No config directory is known (HOME is not set).\n\n"),
    }
    out.push_str("Actions:\n");
    let keymap = Keymap::default();
    for action in ACTIONS {
        let keys = keymap.keys_text(action.action);
        let keys = if keys.is_empty() {
            "(unbound)".to_owned()
        } else {
            keys
        };
        out.push_str(&format!(
            "  {:<20} {:<18} {keys}\n",
            action.id, action.label
        ));
    }
    out.push_str("\nBuilt-in keymap:\n\n");
    out.push_str(DEFAULT_KEYMAP);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::run_cli;

    #[test]
    fn keymap_lists_actions_and_the_built_in_keys() {
        let out = run_cli(["keymap"]).unwrap();
        assert!(
            out.contains("cursor_left") && out.contains("Cmd+Z = undo"),
            "{out}"
        );
        assert!(out.contains("Right = cursor_right"), "{out}");
    }
}
