//! The clipboard keys on Windows. egui-winit turns Ctrl+Insert, Shift+Insert and
//! Shift+Delete into copy, paste and cut there (the old Windows clipboard keys), and the
//! key press itself never arrives, so the keymap's Insert Measure (Ctrl+Insert) and Edit
//! Section (Shift+Insert) could not be pressed: Shift+Insert ran Paste Around instead.
//!
//! The app therefore turns egui-winit's clipboard shortcuts off on Windows and makes the
//! clipboard events here: Ctrl+C/X/V always (as egui-winit does), the Insert and Delete
//! keys only while a text field has the keyboard, where they keep copying and pasting.

use egui::{Event, Key, Modifiers};

/// A clipboard event a key press stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clipboard {
    Cut,
    Copy,
    Paste,
}

/// What `key` with `modifiers` does to the clipboard, egui-winit's rules on Windows, with
/// the Insert and Delete keys kept for text fields (`text_focused`).
fn clipboard_of(key: Key, modifiers: Modifiers, text_focused: bool) -> Option<Clipboard> {
    if key == Key::Cut
        || (modifiers.command_only() && key == Key::X)
        || (text_focused && modifiers.shift && key == Key::Delete)
    {
        Some(Clipboard::Cut)
    } else if key == Key::Copy
        || (modifiers.command_only() && key == Key::C)
        || (text_focused && modifiers.ctrl && key == Key::Insert)
    {
        Some(Clipboard::Copy)
    } else if key == Key::Paste
        || (modifiers.command_only() && key == Key::V)
        || (text_focused && modifiers.shift && key == Key::Insert)
    {
        Some(Clipboard::Paste)
    } else {
        None
    }
}

/// Replaces the key presses in `events` that stand for a clipboard action with the
/// clipboard event, as egui-winit would have (a paste reads the text with `read`, and an
/// empty clipboard pastes nothing). Every other event, key releases included, stays.
pub(crate) fn translate(
    events: &mut Vec<Event>,
    text_focused: bool,
    mut read: impl FnMut() -> Option<String>,
) {
    for event in std::mem::take(events) {
        let clipboard = match &event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => clipboard_of(*key, *modifiers, text_focused),
            _ => None,
        };
        match clipboard {
            None => events.push(event),
            Some(Clipboard::Cut) => events.push(Event::Cut),
            Some(Clipboard::Copy) => events.push(Event::Copy),
            Some(Clipboard::Paste) => {
                if let Some(text) = read()
                    .map(|text| text.replace("\r\n", "\n"))
                    .filter(|text| !text.is_empty())
                {
                    events.push(Event::Paste(text));
                }
            }
        }
    }
}

/// The system clipboard's text, if it holds any.
#[cfg(target_os = "windows")]
pub(crate) fn read_text() -> Option<String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get_text())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn translated(events: Vec<Event>, text_focused: bool, clipboard: &str) -> Vec<Event> {
        let mut events = events;
        translate(&mut events, text_focused, || Some(clipboard.to_owned()));
        events
    }

    const SHIFT: Modifiers = Modifiers::SHIFT;

    #[test]
    fn the_insert_keys_reach_the_keymap_outside_text_fields() {
        // Shift+Insert is Edit Section and Ctrl+Insert Insert Measure: key presses, not a
        // paste (once Paste Around) and a copy.
        for (key, modifiers) in [
            (Key::Insert, SHIFT),
            (Key::Insert, Modifiers::CTRL | Modifiers::COMMAND),
            (Key::Delete, SHIFT),
        ] {
            let events = vec![press(key, modifiers)];
            assert_eq!(translated(events.clone(), false, "x"), events);
        }
    }

    #[test]
    fn the_insert_keys_still_copy_and_paste_in_a_text_field() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        assert_eq!(
            translated(vec![press(Key::Insert, SHIFT)], true, "a\r\nb"),
            [Event::Paste("a\nb".to_owned())]
        );
        assert_eq!(
            translated(vec![press(Key::Insert, ctrl)], true, ""),
            [Event::Copy]
        );
        assert_eq!(
            translated(vec![press(Key::Delete, SHIFT)], true, ""),
            [Event::Cut]
        );
    }

    #[test]
    fn ctrl_c_x_v_are_the_clipboard_everywhere() {
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        for text_focused in [false, true] {
            assert_eq!(
                translated(
                    vec![
                        press(Key::C, ctrl),
                        press(Key::X, ctrl),
                        press(Key::V, ctrl)
                    ],
                    text_focused,
                    "riff"
                ),
                [Event::Copy, Event::Cut, Event::Paste("riff".to_owned())]
            );
        }
        // Ctrl+Shift+V stays a key press (the keymap's Paste Around), as with egui-winit.
        let events = vec![press(Key::V, ctrl | SHIFT)];
        assert_eq!(translated(events.clone(), false, "riff"), events);
        // An empty clipboard pastes nothing, and a key release is left alone.
        let release = Event::Key {
            key: Key::V,
            physical_key: Some(Key::V),
            pressed: false,
            repeat: false,
            modifiers: ctrl,
        };
        assert_eq!(
            translated(vec![press(Key::V, ctrl), release.clone()], false, ""),
            [release]
        );
    }
}
