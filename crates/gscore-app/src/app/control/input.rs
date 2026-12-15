//! Synthetic input for the control channel (M26): `ui.click`, `ui.key` and `ui.drag` become
//! the events egui would have received from a person, handed over in `App::raw_input_hook`
//! just before the next frame is processed, so the reply describes the frame that saw them.
//!
//! Positions are egui points (the window's logical pixels), not screenshot pixels: a click
//! on a control found in a screenshot is at `pixel / pixels_per_point`. A click can also
//! name its control instead (`access`, `ui.find`).
//!
//! Everything comes from the socket and is checked: finite coordinates, known buttons and
//! keys, bounded counts and steps.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use serde_json::Value;

/// The most clicks one `ui.click` may ask for.
const MAX_CLICKS: u32 = 3;
/// The most moves one `ui.drag` may ask for.
const MAX_STEPS: u32 = 200;
/// The moves a `ui.drag` makes without `steps`.
const DEFAULT_STEPS: u32 = 8;

/// One request's input, ready for the next frame.
#[derive(Debug)]
pub(super) struct Injected {
    /// The events, as a person's input would have produced them.
    pub(super) events: Vec<Event>,
    /// The modifier keys held for them.
    pub(super) modifiers: Modifiers,
}

/// `ui.click`: `{"x", "y", "button"?, "count"?, "shift"?, "alt"?, "ctrl"?, "command"?}`.
pub(super) fn click(params: &Value) -> Result<Injected, String> {
    let pos = point(params)?;
    let button = button(params)?;
    let count = match params.get("count") {
        None | Some(Value::Null) => 1,
        Some(value) => {
            let number = value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| "\"count\" must be a whole number of at least 1".to_owned())?;
            if !(1..=MAX_CLICKS).contains(&number) {
                return Err(format!("\"count\" must be 1 to {MAX_CLICKS}"));
            }
            number
        }
    };
    let modifiers = modifiers(params)?;
    let mut events = Vec::with_capacity(1 + 2 * usize::try_from(count).unwrap_or(1));
    events.push(Event::PointerMoved(pos));
    for _ in 0..count {
        events.push(Event::PointerButton {
            pos,
            button,
            pressed: true,
            modifiers,
        });
        events.push(Event::PointerButton {
            pos,
            button,
            pressed: false,
            modifiers,
        });
    }
    Ok(Injected { events, modifiers })
}

/// `ui.key`: `{"key", "text"?, "shift"?, "alt"?, "ctrl"?, "command"?}`. `key` is egui's
/// name ("A", "0", "Enter", "Left", "F5"); `text` is what the key types, taken from the key
/// when it is absent (letters, digits and punctuation do not type text for the named keys).
pub(super) fn key(params: &Value) -> Result<Injected, String> {
    let Some(name) = params.get("key").and_then(Value::as_str) else {
        return Err("\"key\" must be a key name such as \"A\", \"Enter\" or \"Left\"".to_owned());
    };
    let key = named_key(name).ok_or_else(|| format!("unknown key {name:?}"))?;
    let modifiers = modifiers(params)?;
    let text = match params.get("text") {
        None | Some(Value::Null) => typed_text(key, modifiers),
        Some(Value::String(text)) if text.len() <= 64 => Some(text.clone()),
        Some(Value::String(_)) => {
            return Err("\"text\" must be at most 64 bytes".to_owned());
        }
        Some(_) => return Err("\"text\" must be text".to_owned()),
    };
    let mut events = vec![Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }];
    if let Some(text) = text {
        events.push(Event::Text(text));
    }
    events.push(Event::Key {
        key,
        physical_key: Some(key),
        pressed: false,
        repeat: false,
        modifiers,
    });
    Ok(Injected { events, modifiers })
}

/// `ui.drag`: `{"from": {"x", "y"}, "to": {"x", "y"}, "button"?, "steps"?, "shift"?, ...}`
/// — a press at `from`, moves in even steps with the button down, and the release at `to`.
pub(super) fn drag(params: &Value) -> Result<Injected, String> {
    let from = point_field(params, "from")?;
    let to = point_field(params, "to")?;
    let button = button(params)?;
    let modifiers = modifiers(params)?;
    let steps = match params.get("steps") {
        None | Some(Value::Null) => DEFAULT_STEPS,
        Some(value) => {
            let number = value
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
                .ok_or_else(|| "\"steps\" must be a whole number of at least 1".to_owned())?;
            if !(1..=MAX_STEPS).contains(&number) {
                return Err(format!("\"steps\" must be 1 to {MAX_STEPS}"));
            }
            number
        }
    };
    let mut events = Vec::with_capacity(usize::try_from(steps).unwrap_or(1) + 3);
    events.push(Event::PointerMoved(from));
    events.push(Event::PointerButton {
        pos: from,
        button,
        pressed: true,
        modifiers,
    });
    for step in 1..=steps {
        let t = if step == steps {
            1.0
        } else {
            f32::from(u16::try_from(step).unwrap_or(u16::MAX))
                / f32::from(u16::try_from(steps).unwrap_or(u16::MAX))
        };
        events.push(Event::PointerMoved(from.lerp(to, t)));
    }
    events.push(Event::PointerButton {
        pos: to,
        button,
        pressed: false,
        modifiers,
    });
    Ok(Injected { events, modifiers })
}

/// The point in `params`.
fn point(params: &Value) -> Result<Pos2, String> {
    let x = coordinate(params, "x")?;
    let y = coordinate(params, "y")?;
    Ok(Pos2::new(x, y))
}

/// The point named `field` inside `params` (`{"x", "y"}`).
fn point_field(params: &Value, field: &str) -> Result<Pos2, String> {
    let Some(inner) = params.get(field) else {
        return Err(format!("missing \"{field}\""));
    };
    if !inner.is_object() {
        return Err(format!(
            "\"{field}\" must be an object with \"x\" and \"y\""
        ));
    }
    let x = coordinate(inner, "x").map_err(|error| format!("{field}.{error}"))?;
    let y = coordinate(inner, "y").map_err(|error| format!("{field}.{error}"))?;
    Ok(Pos2::new(x, y))
}

/// A finite coordinate.
fn coordinate(params: &Value, name: &str) -> Result<f32, String> {
    match params.get(name) {
        Some(value) => value
            .as_f64()
            .filter(|number| number.is_finite())
            .and_then(|number| {
                // The screen is far smaller than an f32 can hold; refuse what cannot be one.
                let narrow = number as f32;
                narrow.is_finite().then_some(narrow)
            })
            .ok_or_else(|| format!("\"{name}\" must be a finite number")),
        None => Err(format!("missing \"{name}\"")),
    }
}

/// The pointer button, `"left"` unless said otherwise.
fn button(params: &Value) -> Result<PointerButton, String> {
    match params.get("button") {
        None | Some(Value::Null) => Ok(PointerButton::Primary),
        Some(Value::String(name)) => match name.as_str() {
            "left" | "primary" => Ok(PointerButton::Primary),
            "right" | "secondary" => Ok(PointerButton::Secondary),
            "middle" => Ok(PointerButton::Middle),
            other => Err(format!("unknown button {other:?} (left, right or middle)")),
        },
        Some(_) => Err("\"button\" must be text".to_owned()),
    }
}

/// The modifier keys as booleans (`shift`, `alt`, `ctrl`, `command`), or in a `modifiers`
/// array.
fn modifiers(params: &Value) -> Result<Modifiers, String> {
    let mut modifiers = Modifiers::NONE;
    if let Some(list) = params.get("modifiers") {
        let Some(names) = list.as_array() else {
            return Err("\"modifiers\" must be an array of names".to_owned());
        };
        for name in names {
            let Some(name) = name.as_str() else {
                return Err("\"modifiers\" must be an array of names".to_owned());
            };
            match name {
                "shift" => modifiers.shift = true,
                "alt" => modifiers.alt = true,
                "ctrl" => modifiers.ctrl = true,
                "command" | "cmd" => {
                    modifiers.mac_cmd = true;
                    modifiers.command = true;
                }
                other => {
                    return Err(format!(
                        "unknown modifier {other:?} (shift, alt, ctrl, command)"
                    ));
                }
            }
        }
    }
    for (name, field) in [
        ("shift", &mut modifiers.shift),
        ("alt", &mut modifiers.alt),
        ("ctrl", &mut modifiers.ctrl),
    ] {
        if let Some(held) = params.get(name) {
            *field = held
                .as_bool()
                .ok_or_else(|| format!("\"{name}\" must be true or false"))?;
        }
    }
    if let Some(held) = params.get("command") {
        let held = held
            .as_bool()
            .ok_or_else(|| "\"command\" must be true or false".to_owned())?;
        modifiers.mac_cmd = held;
        modifiers.command = held;
    }
    // As on the desktop: Command is Control elsewhere, and both follow Ctrl there.
    if !modifiers.command && modifiers.ctrl {
        modifiers.command = true;
        #[cfg(not(target_os = "macos"))]
        {
            modifiers.mac_cmd = false;
        }
    }
    Ok(modifiers)
}

/// The key egui knows as `name`: its own names, the arrow names with "Arrow" in front, and
/// the usual short forms.
fn named_key(name: &str) -> Option<Key> {
    let name = name.trim();
    if let Some(name) = name.strip_prefix("Arrow").or_else(|| {
        Some(name).filter(|name| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "left" | "right" | "up" | "down"
            )
        })
    }) {
        let wanted = match name.to_ascii_lowercase().as_str() {
            "left" => Key::ArrowLeft,
            "right" => Key::ArrowRight,
            "up" => Key::ArrowUp,
            "down" => Key::ArrowDown,
            _ => return None,
        };
        return Some(wanted);
    }
    let name = match name.to_ascii_lowercase().as_str() {
        "esc" => "Escape",
        "return" => "Enter",
        "spacebar" => "Space",
        _ => name,
    };
    Key::ALL
        .iter()
        .copied()
        .find(|key| key.name().eq_ignore_ascii_case(name))
}

/// The text `key` types, as a keyboard would: letters (upper case with Shift), digits and
/// punctuation; nothing for Enter, Tab, the arrows and the other named keys.
fn typed_text(key: Key, modifiers: Modifiers) -> Option<String> {
    let character = match key {
        Key::A => 'a',
        Key::B => 'b',
        Key::C => 'c',
        Key::D => 'd',
        Key::E => 'e',
        Key::F => 'f',
        Key::G => 'g',
        Key::H => 'h',
        Key::I => 'i',
        Key::J => 'j',
        Key::K => 'k',
        Key::L => 'l',
        Key::M => 'm',
        Key::N => 'n',
        Key::O => 'o',
        Key::P => 'p',
        Key::Q => 'q',
        Key::R => 'r',
        Key::S => 's',
        Key::T => 't',
        Key::U => 'u',
        Key::V => 'v',
        Key::W => 'w',
        Key::X => 'x',
        Key::Y => 'y',
        Key::Z => 'z',
        Key::Num0 => '0',
        Key::Num1 => '1',
        Key::Num2 => '2',
        Key::Num3 => '3',
        Key::Num4 => '4',
        Key::Num5 => '5',
        Key::Num6 => '6',
        Key::Num7 => '7',
        Key::Num8 => '8',
        Key::Num9 => '9',
        Key::Colon => ':',
        Key::Comma => ',',
        Key::Minus => '-',
        Key::Period => '.',
        Key::Plus => '+',
        Key::Equals => '=',
        Key::Semicolon => ';',
        Key::Backslash => '\\',
        Key::Slash => '/',
        Key::Pipe => '|',
        Key::Questionmark => '?',
        Key::Exclamationmark => '!',
        Key::OpenBracket => '[',
        Key::CloseBracket => ']',
        Key::OpenCurlyBracket => '{',
        Key::CloseCurlyBracket => '}',
        Key::Backtick => '`',
        Key::Quote => '\'',
        Key::Space => ' ',
        _ => return None,
    };
    let character = if modifiers.shift && character.is_ascii_alphabetic() {
        character.to_ascii_uppercase()
    } else {
        character
    };
    Some(character.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use serde_json::json;

    #[test]
    fn a_click_moves_then_presses_and_releases() {
        let click = click(&json!({"x": 10.0, "y": 20})).unwrap();
        assert_eq!(click.events.len(), 3);
        assert_eq!(click.events[0], Event::PointerMoved(Pos2::new(10.0, 20.0)));
        assert!(matches!(
            click.events[1],
            Event::PointerButton {
                pressed: true,
                button: PointerButton::Primary,
                ..
            }
        ));
        assert!(matches!(
            click.events[2],
            Event::PointerButton { pressed: false, .. }
        ));
    }

    #[test]
    fn a_key_types_its_character_unless_named() {
        let pressed = key(&json!({"key": "a"})).unwrap();
        assert!(matches!(
            pressed.events[0],
            Event::Key {
                key: Key::A,
                pressed: true,
                ..
            }
        ));
        assert_eq!(pressed.events[1], Event::Text("a".to_owned()));
        assert!(matches!(
            pressed.events[2],
            Event::Key { pressed: false, .. }
        ));

        let shifted = key(&json!({"key": "A", "shift": true})).unwrap();
        assert_eq!(shifted.events[1], Event::Text("A".to_owned()));

        let enter = key(&json!({"key": "Enter"})).unwrap();
        assert_eq!(enter.events.len(), 2, "Enter types no text");

        let typed = key(&json!({"key": "Enter", "text": "done"})).unwrap();
        assert_eq!(typed.events[1], Event::Text("done".to_owned()));
    }

    #[test]
    fn arrow_names_and_short_forms_are_understood() {
        for name in ["Left", "ArrowLeft"] {
            let key = key(&json!({"key": name})).unwrap();
            assert!(matches!(
                key.events[0],
                Event::Key {
                    key: Key::ArrowLeft,
                    ..
                }
            ));
        }
        assert_eq!(named_key("esc"), Some(Key::Escape));
        assert_eq!(named_key("Return"), Some(Key::Enter));
        assert_eq!(named_key("F5"), Some(Key::F5));
        assert_eq!(named_key("no such key"), None);
    }

    #[test]
    fn a_drag_presses_moves_and_releases_at_its_ends() {
        let drag = drag(&json!({
            "from": {"x": 0, "y": 0},
            "to": {"x": 80, "y": 40},
            "steps": 4
        }))
        .unwrap();
        assert!(matches!(drag.events[0], Event::PointerMoved(from) if from == Pos2::ZERO));
        assert!(matches!(
            drag.events[1],
            Event::PointerButton { pressed: true, .. }
        ));
        let moves: Vec<Pos2> = drag
            .events
            .iter()
            .filter_map(|event| match event {
                Event::PointerMoved(pos) => Some(*pos),
                _ => None,
            })
            .collect();
        assert_eq!(moves.len(), 5, "the start and four steps");
        assert_eq!(moves[1], Pos2::new(20.0, 10.0));
        assert_eq!(moves[4], Pos2::new(80.0, 40.0));
        assert!(matches!(
            drag.events.last(),
            Some(Event::PointerButton { pressed: false, pos, .. }) if *pos == Pos2::new(80.0, 40.0)
        ));
    }

    /// The events go through egui as a keyboard and mouse would: a button under the point
    /// is clicked. (This is the bridge's own test; egui_kittest calls no raw-input hook, so
    /// the app's frame is not driven here — see docs/milestones/m26-handoff-craft-libs.md.)
    #[test]
    fn an_injected_click_reaches_a_widget() {
        let injected = click(&json!({"x": 40.0, "y": 24.0})).unwrap();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 120.0));
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let button = |ui: &mut egui::Ui, clicked: &mut bool| {
            let response = ui.add(egui::Button::new("Press").min_size(egui::vec2(120.0, 40.0)));
            *clicked = *clicked || response.clicked();
        };
        // A first frame lays the button out; the input acts on the frame after.
        let mut clicked = false;
        let mut output = ctx.run_ui(raw.clone(), |ui| button(ui, &mut clicked));
        output.textures_delta.clear();
        assert!(!clicked);
        raw.events = injected.events;
        let mut output = ctx.run_ui(raw, |ui| button(ui, &mut clicked));
        output.textures_delta.clear();
        assert!(clicked, "the button under the point was clicked");
    }

    /// A click the bridge builds with Shift held grows the score's selection from the
    /// cursor through the real page (B3): the modifier travels with the events, and the
    /// press path acts on it.
    #[test]
    fn a_shift_click_from_the_bridge_grows_the_page_selection() {
        use std::path::PathBuf;
        use std::time::Duration;

        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use gscore_edit::Selection;

        use crate::Instant;

        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_eframe(|cc| crate::app::GuitarScoreApp::new(&cc.egui_ctx, Some(path)));
        let started = Instant::now();
        while harness.state().is_busy() {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "opening timed out"
            );
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run();
        let page = harness.get_by_label("Score page").rect();
        // The same points the page's own shift-click test uses: on the first line of music,
        // below the header, at two beats of different bars.
        let click_at =
            |harness: &mut Harness<'static, crate::app::GuitarScoreApp>, dx: f32, shift: bool| {
                let injected = click(&json!({
                    "x": page.left() + dx,
                    "y": page.top() + 300.0,
                    "shift": shift,
                }))
                .unwrap();
                harness.event(Event::ModifiersChanged(injected.modifiers));
                for event in injected.events {
                    harness.event(event);
                }
                harness.run();
                harness.event(Event::ModifiersChanged(Modifiers::NONE));
                harness.run();
            };
        click_at(&mut harness, 250.0, false);
        let cursor = harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .measure;
        click_at(&mut harness, 350.0, true);
        let Some(Selection::Beats { anchor, focus, .. }) =
            harness.state().document().unwrap().editor().selection()
        else {
            panic!("a shift-click makes a beat selection");
        };
        assert_eq!(anchor.measure, cursor, "the cursor's bar stays the anchor");
        assert!(
            focus.measure > anchor.measure,
            "the selection grew to the clicked bar: {focus:?}"
        );
    }

    #[test]
    fn hostile_parameters_are_refused_with_their_name() {
        assert!(click(&json!({})).unwrap_err().contains("x"));
        assert!(click(&json!({"x": "10", "y": 1})).is_err());
        assert!(click(&json!({"x": 1.0, "y": 1.0, "button": "thumb"})).is_err());
        assert!(click(&json!({"x": 1, "y": 1, "count": 0})).is_err());
        assert!(click(&json!({"x": 1, "y": 1, "count": 99})).is_err());
        assert!(click(&json!({"x": 1, "y": 1, "shift": "yes"})).is_err());
        assert!(click(&json!({"x": 1, "y": 1, "modifiers": ["hyper"]})).is_err());
        assert!(key(&json!({})).is_err());
        assert!(key(&json!({"key": "Hyper"})).is_err());
        assert!(key(&json!({"key": "A", "text": 3})).is_err());
        assert!(
            drag(&json!({"from": {"x": 0, "y": 0}}))
                .unwrap_err()
                .contains("to")
        );
        assert!(
            drag(&json!({"from": {"x": 0, "y": 0}, "to": {"x": 1, "y": 1}, "steps": 0})).is_err()
        );
        assert!(
            drag(&json!({"from": {"x": 0, "y": 0}, "to": {"x": 1, "y": 1}, "steps": 999})).is_err()
        );
    }
}
