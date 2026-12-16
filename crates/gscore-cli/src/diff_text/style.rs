//! Colour choice and the tiny ANSI painter used by the diff renderer.

/// When to colour removed (red) and added (green) text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorChoice {
    /// Only when stdout is a terminal.
    Auto,
    /// Always, even when piped.
    Always,
    /// Never.
    Never,
}

impl ColorChoice {
    /// Parses `auto`, `always` or `never`.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "auto" => Some(ColorChoice::Auto),
            "always" => Some(ColorChoice::Always),
            "never" => Some(ColorChoice::Never),
            _ => None,
        }
    }

    /// Whether to emit ANSI escapes; `auto` follows whether stdout is a terminal.
    pub(crate) fn enabled(self, stdout_is_terminal: bool) -> bool {
        match self {
            ColorChoice::Auto => stdout_is_terminal,
            ColorChoice::Always => true,
            ColorChoice::Never => false,
        }
    }
}

/// Wraps removed and added text in ANSI red/green when colour is on, otherwise returns it
/// unchanged. The plain output never contains escape bytes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Paint {
    enabled: bool,
}

impl Paint {
    /// A painter for the chosen mode and terminal state.
    pub(crate) fn new(enabled: bool) -> Self {
        Paint { enabled }
    }

    /// Removed text in red.
    pub(crate) fn red(&self, text: &str) -> String {
        self.wrap("\x1b[31m", text)
    }

    /// Added text in green.
    pub(crate) fn green(&self, text: &str) -> String {
        self.wrap("\x1b[32m", text)
    }

    fn wrap(&self, code: &str, text: &str) -> String {
        if self.enabled {
            format!("{code}{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_choices_follow_the_terminal_only_in_auto() {
        assert!(ColorChoice::Auto.enabled(true));
        assert!(!ColorChoice::Auto.enabled(false));
        assert!(ColorChoice::Always.enabled(false));
        assert!(!ColorChoice::Never.enabled(true));
        assert_eq!(ColorChoice::parse("always"), Some(ColorChoice::Always));
        assert_eq!(ColorChoice::parse("sometimes"), None);
    }

    #[test]
    fn paint_adds_escapes_only_when_enabled() {
        let off = Paint::new(false);
        assert_eq!(off.red("-x"), "-x");
        assert_eq!(off.green("+x"), "+x");
        let on = Paint::new(true);
        assert_eq!(on.red("-x"), "\x1b[31m-x\x1b[0m");
        assert_eq!(on.green("+x"), "\x1b[32m+x\x1b[0m");
    }
}
