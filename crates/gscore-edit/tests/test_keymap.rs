//! The keymap: the built-in bindings, and key presses as QWERTY, QWERTZ and AZERTY layouts
//! report them (AGENTS.md section 5, decision 7; `craft-keymap`'s layout rules, M26).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

use gscore_edit::{
    ACTIONS, Action, ActionId, Chord, ChordKey, KeyInput, Keymap, Layout, Matcher, Mods, Platform,
};

fn chord(text: &str) -> Chord {
    Chord::parse(text).unwrap()
}

const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

/// What a key press runs: the key the layout typed (egui's logical key; `None` when egui
/// has no name for the character), the key at that position on a US keyboard, the text it
/// typed and the modifiers held.
fn press(typed: Option<ChordKey>, physical: ChordKey, text: &str, mods: Mods) -> Option<Action> {
    let keymap = Keymap::new(Platform::Linux);
    let mut layout = Layout::new();
    let mut input = KeyInput::new(mods).with_physical(physical);
    if let Some(typed) = typed {
        input = input.with_typed(typed);
    }
    // The app lets the layout learn from what was typed; it does not `adjust` presses
    // (that takes the keys at the US bracket positions as brackets, and German `+` is one).
    layout.observe(physical, mods, text);
    keymap.press(&mut Matcher::new(), &layout, &input, 0.0, false, false)
}

#[test]
fn the_built_in_keymap_has_the_default_keys() {
    let keymap = Keymap::new(Platform::Linux);
    let bound = |key: &str| keymap.action(&chord(key));
    let plain = |id| Some(Action::Plain(id));
    assert_eq!(bound("Left"), plain(ActionId::CursorLeft));
    assert_eq!(bound("Down"), plain(ActionId::CursorDownString));
    assert_eq!(bound("7"), Some(Action::Digit(7)));
    assert_eq!(bound("+"), plain(ActionId::DurationShorter));
    assert_eq!(bound("-"), plain(ActionId::DurationLonger));
    assert_eq!(bound("Cmd+Insert"), plain(ActionId::InsertMeasure));
    assert_eq!(bound("Shift+Insert"), plain(ActionId::EditSection));
    assert_eq!(bound("Cmd+Shift+C"), plain(ActionId::CopyAllTracks));
    assert_eq!(bound("Cmd+Shift+V"), plain(ActionId::PasteAround));
    assert_eq!(bound("Cmd+Shift+Insert"), plain(ActionId::PasteAround));
    assert_eq!(bound("Cmd+Z"), plain(ActionId::Undo));
    assert_eq!(bound("Cmd+Y"), plain(ActionId::Redo));
    assert_eq!(bound("Cmd+W"), plain(ActionId::CloseTab));
    // Home and End go to the bar's edges; with Ctrl, to the track's.
    assert_eq!(bound("Home"), plain(ActionId::CursorMeasureStart));
    assert_eq!(bound("End"), plain(ActionId::CursorMeasureEnd));
    assert_eq!(bound("Cmd+Home"), plain(ActionId::CursorHome));
    assert_eq!(bound("Cmd+End"), plain(ActionId::CursorEnd));
    // Ctrl+Left/Right step a bar at a time, not to the track's edges.
    assert_eq!(bound("Cmd+Left"), plain(ActionId::PreviousMeasure));
    assert_eq!(bound("Cmd+Right"), plain(ActionId::NextMeasure));
    assert_eq!(bound("Cmd+A"), plain(ActionId::SelectAll));
    assert_eq!(bound("Space"), plain(ActionId::PlayPause));
    assert_eq!(bound("F11"), plain(ActionId::ToggleFullscreen));
    // Lower and upper case letters are two keys.
    assert_eq!(bound("G"), plain(ActionId::ToggleGhostNote));
    assert_eq!(bound("Shift+G"), plain(ActionId::GraceNote));
    assert_eq!(bound("Ctrl+Shift+Z"), plain(ActionId::Undo));
    assert_eq!(
        keymap.keys_for(ActionId::Undo),
        [chord("Cmd+Z"), chord("Ctrl+Shift+Z")]
    );
    // Guitar Pro's shortcuts (2026-12-08): the staff dialogs, section and track
    // navigation, the transport, the tabs and the page.
    assert_eq!(bound("Cmd+K"), plain(ActionId::KeySignature));
    assert_eq!(bound("Cmd+T"), plain(ActionId::TimeSignature));
    assert_eq!(bound("F"), plain(ActionId::Fermata));
    assert_eq!(bound("Cmd+Alt+Left"), plain(ActionId::PreviousSection));
    assert_eq!(bound("Cmd+Alt+Right"), plain(ActionId::NextSection));
    assert_eq!(bound("Cmd+Up"), plain(ActionId::PreviousTrack));
    assert_eq!(bound("Cmd+Down"), plain(ActionId::NextTrack));
    assert_eq!(bound("Cmd+Tab"), plain(ActionId::NextTab));
    assert_eq!(bound("Cmd+Shift+Tab"), plain(ActionId::PreviousTab));
    assert_eq!(bound("Shift+Space"), plain(ActionId::PlayFromStart));
    assert_eq!(bound("Alt+Shift+Up"), plain(ActionId::TransposeUpSemitone));
    assert_eq!(
        bound("Alt+Shift+Down"),
        plain(ActionId::TransposeDownSemitone)
    );
    assert_eq!(bound("Cmd+Alt+D"), plain(ActionId::ToggleDesignMode));
    // Guitar Pro's Add Track is Ctrl+Shift+Insert, which is our Paste Around (AGENTS.md
    // section 7); its other chord is Alt+Cmd+N.
    assert_eq!(bound("Cmd+Alt+N"), plain(ActionId::AddTrack));
    assert_eq!(bound("Cmd+Alt+S"), plain(ActionId::SaveAll));
    assert_eq!(bound("Cmd+Shift+W"), plain(ActionId::CloseAll));
}

#[test]
fn qwerty_qwertz_and_azerty_reach_the_same_actions() {
    use ChordKey as K;
    let plain = |id| Some(Action::Plain(id));
    // QWERTY: `+` is Shift+`=`, `-` and digits are unshifted.
    assert_eq!(
        press(Some(K::Plus), K::Equals, "+", SHIFT),
        plain(ActionId::DurationShorter)
    );
    assert_eq!(
        press(Some(K::Num5), K::Num5, "5", Mods::NONE),
        Some(Action::Digit(5))
    );
    // QWERTZ: `+` has its own key (US `]`), Y and Z are swapped: Ctrl+Z is the key
    // labelled Z.
    assert_eq!(
        press(Some(K::Plus), K::CloseBracket, "+", Mods::NONE),
        plain(ActionId::DurationShorter)
    );
    assert_eq!(press(Some(K::Z), K::Y, "", CMD), plain(ActionId::Undo));
    // AZERTY: the digit row types `&é"'(-è_çà` without Shift. A key whose character egui
    // has no name for enters its position's digit; `'` is unbound, so its digit runs.
    assert_eq!(
        press(None, K::Num5, "(", Mods::NONE),
        Some(Action::Digit(5))
    );
    assert_eq!(
        press(None, K::Num2, "é", Mods::NONE),
        Some(Action::Digit(2))
    );
    assert_eq!(
        press(Some(K::Quote), K::Num4, "'", Mods::NONE),
        Some(Action::Digit(4))
    );
    // With Shift the row types the digits, as before.
    assert_eq!(
        press(Some(K::Num7), K::Num7, "7", SHIFT),
        Some(Action::Digit(7))
    );
    // The 6 key types `-`, which is bound: it makes the note longer (Shift+6 is fret 6).
    assert_eq!(
        press(Some(K::Minus), K::Num6, "-", Mods::NONE),
        plain(ActionId::DurationLonger)
    );
    // Named keys keep Shift: Shift+Left extends the selection instead of moving.
    assert_eq!(
        press(Some(K::Left), K::Left, "", SHIFT),
        plain(ActionId::SelectLeft)
    );
    assert_eq!(
        press(Some(K::Left), K::Left, "", Mods::NONE),
        plain(ActionId::CursorLeft)
    );
    // Shift with a letter is the capital's action.
    assert_eq!(
        press(Some(K::G), K::G, "G", SHIFT),
        plain(ActionId::GraceNote)
    );
}

#[test]
fn the_less_than_key_fades_in_on_iso_and_us_keyboards() {
    use ChordKey as K;
    let fade = Some(Action::Plain(ActionId::ToggleFadeIn));
    // German and French: the key next to left Shift.
    assert_eq!(
        press(Some(K::IntlBackslash), K::IntlBackslash, "<", Mods::NONE),
        fade
    );
    // US: Shift+, (egui has no `<`, so it reports the comma key).
    assert_eq!(press(Some(K::Comma), K::Comma, "<", SHIFT), fade);
    // German Shift+, types `;`: not a fade-in.
    assert_eq!(press(Some(K::Semicolon), K::Comma, ";", SHIFT), None);
}

#[test]
fn every_action_can_be_bound() {
    for info in ACTIONS.iter().filter(|a| !a.action.has_fixed_keys()) {
        let mut keymap = Keymap::new(Platform::Linux);
        keymap.bind(info.action, chord("F1")).unwrap();
        // Step entry's actions answer in step entry.
        assert_eq!(
            keymap.action_in(&chord("F1"), true),
            Some(Action::Plain(info.action)),
            "{}",
            info.id
        );
    }
}
