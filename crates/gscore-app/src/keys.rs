//! Turns egui's keyboard events into key presses for the keymap (AGENTS.md section 5,
//! decision 7; `craft-keymap`'s layout rules, M26).
//!
//! egui reports a key press as a `Key` event (the logical key, following the layout, and
//! the physical key, its US position) and, if the press typed something, a `Text` event
//! with the character right after it. The press is the `Key` event; its text teaches the
//! [`Layout`] what the user's keyboard types where, and a press that ran an action takes
//! its text along. egui turns Ctrl+C/X/V into clipboard events, which map back to
//! Cmd+C/X/V.
//!
//! While an input method composes text (IME), no key press is a command.

use egui::{Event, ImeEvent};
use gscore_edit::{Action, Chord, ChordKey, KeyInput, Keymap, Layout, Matcher, Mods, Platform};

/// A key press read from the events, and whether the next event is the text it typed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Press {
    /// The key, as the keymap reads it.
    pub(crate) input: KeyInput,
    /// A held key repeating.
    pub(crate) repeat: bool,
    /// The next event is the text this press typed (taken along when it runs an action).
    pub(crate) typed_text: bool,
}

/// Keyboard state that lasts across frames: the layout learnt from typing, the previous
/// press (for double presses), and whether an input method is composing.
#[derive(Debug)]
pub(crate) struct KeyReader {
    /// An input method is composing.
    composing: bool,
    /// What the user's layout types where.
    layout: Layout,
    /// The previous press.
    matcher: Matcher,
    /// Whose modifiers egui reports (⌘ on macOS, Ctrl elsewhere).
    platform: Platform,
}

impl Default for KeyReader {
    fn default() -> Self {
        KeyReader::new(Platform::current())
    }
}

impl KeyReader {
    /// A reader for `platform`'s modifier keys.
    pub(crate) fn new(platform: Platform) -> Self {
        KeyReader {
            composing: false,
            layout: Layout::new(),
            matcher: Matcher::new(),
            platform,
        }
    }

    /// The key press `events[index]` is, if it is one the keymap could bind. `shift_held`
    /// is whether Shift is down (for a paste event, which carries no modifiers).
    pub(crate) fn press(
        &mut self,
        events: &[Event],
        index: usize,
        shift_held: bool,
    ) -> Option<Press> {
        let event = events.get(index)?;
        let text = match events.get(index.saturating_add(1)) {
            Some(Event::Text(text)) => Some(text.as_str()),
            _ => None,
        };
        let clipboard = |key: ChordKey, shift: bool| {
            let mods = Mods {
                cmd: true,
                shift,
                ..Mods::NONE
            };
            Some(Press {
                input: KeyInput::new(mods).with_typed(key).with_physical(key),
                repeat: false,
                typed_text: false,
            })
        };
        match event {
            Event::Ime(ime) => {
                // A non-empty preedit means the input method is composing; a commit or an
                // empty preedit ends it.
                match ime {
                    ImeEvent::Preedit { text, .. } => self.composing = !text.is_empty(),
                    ImeEvent::Commit(_) => self.composing = false,
                    _ => {}
                }
                None
            }
            Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } if !self.composing => {
                let mods = mods_of(modifiers, self.platform);
                let mut input = KeyInput::new(mods);
                if let Some(typed) = chord_key(*key) {
                    input = input.with_typed(typed);
                }
                if let Some(physical) = physical_key.and_then(chord_key) {
                    input = input.with_physical(physical);
                    if let Some(text) = text {
                        self.layout.observe(physical, mods, text);
                    }
                }
                Some(Press {
                    input,
                    repeat: *repeat,
                    typed_text: text.is_some(),
                })
            }
            Event::Copy => clipboard(ChordKey::C, false),
            Event::Cut => clipboard(ChordKey::X, false),
            Event::Paste(_) => clipboard(ChordKey::V, shift_held),
            _ => None,
        }
    }

    /// The action `press` runs, with step entry on or off; `now` in seconds.
    pub(crate) fn action(
        &mut self,
        keymap: &Keymap,
        press: &Press,
        now: f64,
        step_entry: bool,
    ) -> Option<Action> {
        keymap.press(
            &mut self.matcher,
            &self.layout,
            &press.input,
            now,
            press.repeat,
            step_entry,
        )
    }

    /// The chord `press` means, as the shortcut editor records it.
    pub(crate) fn chord(&self, press: &Press) -> Option<Chord> {
        self.layout.resolve(&press.input)
    }
}

/// The modifiers egui reports, as the keymap reads them on `platform`: on macOS Cmd is ⌘ and
/// Ctrl the Control key; elsewhere Ctrl is Cmd.
fn mods_of(modifiers: &egui::Modifiers, platform: Platform) -> Mods {
    if platform.is_mac() {
        Mods {
            cmd: modifiers.mac_cmd || modifiers.command,
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
        }
    } else {
        Mods {
            cmd: modifiers.ctrl || modifiers.command,
            ctrl: false,
            alt: modifiers.alt,
            shift: modifiers.shift,
        }
    }
}

/// The keymap's key for an egui key (egui's names, or its variant names).
fn chord_key(key: egui::Key) -> Option<ChordKey> {
    ChordKey::parse(key.name()).or_else(|| ChordKey::parse(&format!("{key:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gscore_edit::ActionId;

    fn key(key: egui::Key, physical: egui::Key, modifiers: egui::Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(physical),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// What `events` run, in order, with the built-in keymap on Linux.
    fn run(events: &[Event]) -> Vec<Action> {
        let keymap = Keymap::new(Platform::Linux);
        let mut reader = KeyReader::new(Platform::Linux);
        (0..events.len())
            .filter_map(|index| {
                let press = reader.press(events, index, false)?;
                reader.action(&keymap, &press, 0.0, false)
            })
            .collect()
    }

    #[test]
    fn every_egui_key_the_keymap_binds_reads() {
        for key in [
            egui::Key::Minus,
            egui::Key::Plus,
            egui::Key::Num5,
            egui::Key::ArrowLeft,
            egui::Key::PageDown,
            egui::Key::F11,
            egui::Key::Period,
            egui::Key::Comma,
            egui::Key::Equals,
            egui::Key::Insert,
            egui::Key::Space,
            egui::Key::Escape,
        ] {
            assert!(chord_key(key).is_some(), "{key:?}");
        }
    }

    #[test]
    fn key_events_run_actions_and_text_alone_does_not() {
        use egui::Key as K;
        let plain = Action::Plain;
        // QWERTY `+`: Shift+`=`, then its text.
        assert_eq!(
            run(&[
                key(K::Plus, K::Equals, egui::Modifiers::SHIFT),
                Event::Text("+".into())
            ]),
            [plain(ActionId::DurationShorter)]
        );
        assert_eq!(run(&[Event::Text("+".into())]), []);
        assert_eq!(
            run(&[key(K::Minus, K::Minus, egui::Modifiers::COMMAND)]),
            [plain(ActionId::ZoomOut)]
        );
        assert_eq!(
            run(&[key(K::ArrowLeft, K::ArrowLeft, egui::Modifiers::NONE)]),
            [plain(ActionId::CursorLeft)]
        );
        assert_eq!(run(&[Event::Copy]), [plain(ActionId::Copy)]);
        // AZERTY: the unshifted `(` key enters fret 5.
        assert_eq!(
            run(&[
                key(K::Num5, K::Num5, egui::Modifiers::NONE),
                Event::Text("(".into())
            ]),
            [Action::Digit(5)]
        );
    }

    #[test]
    fn keys_pressed_while_an_input_method_composes_are_ignored() {
        use egui::Key as K;
        let composing = Event::Ime(ImeEvent::Preedit {
            text: "´".into(),
            active_range_chars: None,
        });
        let five = key(K::Num5, K::Num5, egui::Modifiers::NONE);
        assert_eq!(run(&[composing, five.clone()]), []);
        assert_eq!(
            run(&[Event::Ime(ImeEvent::Commit("é".into())), five]),
            [Action::Digit(5)]
        );
    }
}
