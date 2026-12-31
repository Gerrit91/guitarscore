//! The keymap: which key runs which action (AGENTS.md section 5, decision 7), kept by
//! `craft-keymap` (M26).
//!
//! A binding is a chord in `craft-keymap`'s text form (`Cmd+Z`, `Shift+G`, `+`, `Left`).
//! `Cmd` is ⌘ on macOS and Ctrl elsewhere; `Ctrl` is the Mac's Control key. Which chord a
//! key press means on the user's layout is `craft-keymap`'s [`Layout`]: letters as the
//! layout types them, **digits as typed, else by the key's position** (AZERTY's unshifted
//! `&é"'(` row enters frets, and with Shift as typed), punctuation as typed without the Shift it needs (`+` is `+`
//! on QWERTY and QWERTZ alike).
//!
//! The built-in bindings are [`DEFAULT_KEYMAP`], one per line, `<chord> = <action id>`. The
//! user's changes are `craft-keymap` [`Overrides`], kept in the settings file.
//!
//! Step entry (M23) is a context of its own: the actions it alone uses
//! ([`ActionId::step_entry_only`]) are bound there, and while the mode is on its keys come
//! before the others. So `A` enters the note A in step entry and an accent otherwise.
//!
//! The actions whose key is their parameter (a fret digit, a note's letter) are one command
//! per value (`enter_fret {"digit":5}`), so each digit is matched by position on its own.
//! Their keys are fixed.

use std::collections::BTreeMap;
use std::fmt;

use craft_keymap::{
    Active, Binding, CommandDef, CommandRef, Lookup, Policy, PressKind, Problem, Scope, Scopes,
};
use serde_json::{Value, json};

pub use craft_keymap::keymap::overrides_list;
pub use craft_keymap::{
    Chord, Key as ChordKey, KeyInput, Layout, Matcher, Mods, Overrides, Platform,
};

use crate::action::{ACTIONS, Action, ActionId, Letter};

/// The step-entry context: its bindings only work, and win, while step entry is on.
pub const STEP_ENTRY: &str = "StepEntry";

/// The built-in keymap, one binding per line. Keys are the project's (`docs/workflow.md`);
/// actions without a key there stay unbound.
pub const DEFAULT_KEYMAP: &str = "\
# GuitarScore's built-in keymap: one binding per line, `<chord> = <action id>`.
#
# A chord is a key (A-Z, 0-9, + - . , = and other punctuation, Left, Right, Up, Down, Home,
# End, PageUp, PageDown, Insert, Delete, Backspace, Enter, Tab, Escape, Space, F1-F24,
# IntlBackslash) with modifiers: Cmd+Z, Shift+G, Alt+Left. Cmd is the Command key on macOS
# and Ctrl elsewhere. Punctuation is the character typed (+ on QWERTY is Shift+=, on QWERTZ
# its own key). `gscore-cli keymap` lists the action ids.

Left = cursor_left
Right = cursor_right
Up = cursor_up_string
Down = cursor_down_string
# On standard notation Up and Down move the note; with these the cursor goes alone.
Cmd+Alt+Up = cursor_line_up
Cmd+Alt+Down = cursor_line_down
Enter = enter_note
Shift+Left = select_left
Shift+Right = select_right
Shift+Up = select_line_up
Shift+Down = select_line_down
Home = cursor_measure_start
End = cursor_measure_end
Shift+Home = select_home
Shift+End = select_end
Cmd+Home = cursor_home
Cmd+End = cursor_end
Cmd+Left = previous_measure
Cmd+Right = next_measure
Cmd+Shift+Left = select_home
Cmd+Shift+Right = select_end
# Guitar Pro's section and track navigation.
Cmd+Alt+Left = previous_section
Cmd+Alt+Right = next_section
Cmd+Up = previous_track
Cmd+Down = next_track

0 = enter_fret
1 = enter_fret
2 = enter_fret
3 = enter_fret
4 = enter_fret
5 = enter_fret
6 = enter_fret
7 = enter_fret
8 = enter_fret
9 = enter_fret
# With Shift too: AZERTY types the digits with Shift (and without, by the key's position).
Shift+0 = enter_fret
Shift+1 = enter_fret
Shift+2 = enter_fret
Shift+3 = enter_fret
Shift+4 = enter_fret
Shift+5 = enter_fret
Shift+6 = enter_fret
Shift+7 = enter_fret
Shift+8 = enter_fret
Shift+9 = enter_fret

+ = duration_shorter
- = duration_longer

Insert = insert_beat
# Guitar Pro's Edit Section: the title and colour of the section the bar starts.
Shift+Insert = edit_section
# Guitar Pro also has Ctrl+Shift+Insert, but ours is Paste Around (`docs/workflow.md`).
Cmd+Alt+N = add_track
Delete = delete
Cmd+Insert = insert_measure
Cmd+Delete = delete_measure

Cmd+A = select_all
Cmd+C = copy
Cmd+Shift+C = copy_all_tracks
Cmd+X = cut
Cmd+V = paste
Cmd+Shift+V = paste_around
Cmd+Shift+Insert = paste_around
Cmd+Z = undo
Cmd+Y = redo
Cmd+Shift+Z = redo

Space = play_pause
Shift+Space = play_from_start
Cmd+S = save
Cmd+Shift+S = save_as
Cmd+Alt+S = save_all
Cmd+P = print
Cmd+N = new_song
Cmd+O = open_file
Cmd+, = open_settings
Cmd+Shift+P = command_palette
# On macOS Ctrl+Space: Spotlight has the other one.
Cmd+Space = command_palette
Cmd+W = close_tab
Cmd+Shift+W = close_all
Cmd+Q = quit
Shift+H = show_history
Shift+N = toggle_step_entry
Cmd+Tab = next_tab
Cmd+Shift+Tab = previous_tab

# Guitar Pro's staff dialogs and design mode (step entry keeps F for a note name).
Cmd+K = key_signature
Cmd+T = time_signature
F = fermata
Cmd+Alt+D = toggle_design_mode

# Guitar Pro's one semitone up and down.
Alt+Shift+Up = transpose_up_semitone
Alt+Shift+Down = transpose_down_semitone

# Palette: note values, rest and tie, techniques.
Cmd+1 = note_whole
Cmd+2 = note_half
Cmd+3 = note_quarter
Cmd+4 = note_eighth
Cmd+5 = note_sixteenth
Cmd+6 = note_thirty_second
Cmd+7 = note_sixty_fourth
. = toggle_dot
R = make_rest
L = toggle_tie
Alt+Up = fret_to_higher_string
Alt+Down = fret_to_lower_string
Cmd+Shift+Up = note_to_higher_string
Cmd+Shift+Down = note_to_lower_string
Cmd+Alt+1 = voice_1
Cmd+Alt+2 = voice_2
Cmd+Alt+3 = voice_3
Cmd+Alt+4 = voice_4
Alt+1 = move_to_voice_1
Alt+2 = move_to_voice_2
Alt+3 = move_to_voice_3
Alt+4 = move_to_voice_4
Cmd+M = toggle_multivoice
X = toggle_dead_note
G = toggle_ghost_note
Shift+G = grace_note
H = toggle_hammer
S = toggle_shift_slide
Shift+S = toggle_legato_slide
B = toggle_bend
V = toggle_vibrato
Shift+V = toggle_wide_vibrato
A = sound_automation
Shift+A = toggle_accent
Alt+Shift+A = toggle_heavy_accent
P = toggle_palm_mute
I = toggle_let_ring
N = toggle_natural_harmonic
D = toggle_pick_down
U = toggle_pick_up
Shift+D = toggle_brush_down
Shift+U = toggle_brush_up
T = edit_beat_text
Shift+L = edit_lyrics
Shift+T = toggle_tapping
# `<`: its own key on ISO keyboards, Shift+, on US ones.
IntlBackslash = toggle_fade_in
Shift+, = toggle_fade_in
W = toggle_whammy

Cmd++ = zoom_in
Cmd+= = zoom_in
Cmd+- = zoom_out
Cmd+0 = zoom_reset
PageUp = scroll_page_up
PageDown = scroll_page_down
F11 = toggle_fullscreen
F3 = toggle_mixer
F2 = toggle_practice_view
# Diff view: the next and previous changed bar.
F8 = next_change
Shift+F8 = previous_change

# Step entry: these keys only work while it is on (Shift+N switches it on and off).
# Letters enter notes by name, with Shift they add them to the chord entered last, Alt+digit
# types a fret that keeps the beat open for the next note of a chord.
Escape = leave_step_entry
C = step_note
D = step_note
E = step_note
F = step_note
G = step_note
A = step_note
B = step_note
Shift+C = step_chord_note
Shift+D = step_chord_note
Shift+E = step_chord_note
Shift+F = step_chord_note
Shift+G = step_chord_note
Shift+A = step_chord_note
Shift+B = step_chord_note
Alt+0 = enter_chord_fret
Alt+1 = enter_chord_fret
Alt+2 = enter_chord_fret
Alt+3 = enter_chord_fret
Alt+4 = enter_chord_fret
Alt+5 = enter_chord_fret
Alt+6 = enter_chord_fret
Alt+7 = enter_chord_fret
Alt+8 = enter_chord_fret
Alt+9 = enter_chord_fret
R = step_rest
Alt+Up = step_semitone_up
Alt+Down = step_semitone_down
Cmd+Up = step_octave_up
Cmd+Down = step_octave_down
Cmd+Shift+Up = step_string_up
Cmd+Shift+Down = step_string_down
";

/// The note letters, in the order the catalog lists them.
const LETTERS: [char; 7] = ['c', 'd', 'e', 'f', 'g', 'a', 'b'];

/// The step-entry context as `craft-keymap` reads what is active.
const STEP_CONTEXTS: &[&str] = &[STEP_ENTRY];

/// A problem in a keymap text, with its 1-based line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeymapError {
    /// The line it is on.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// Keys bound to actions: the built-in bindings and the user's [`Overrides`].
#[derive(Debug, Clone)]
pub struct Keymap {
    inner: craft_keymap::Keymap,
}

impl Default for Keymap {
    /// The built-in keymap for the platform the app runs on.
    fn default() -> Self {
        Keymap::new(Platform::current())
    }
}

impl PartialEq for Keymap {
    /// Two keymaps are equal when they bind the same: same platform, same overrides.
    fn eq(&self, other: &Keymap) -> bool {
        self.inner.platform() == other.inner.platform()
            && self.inner.overrides() == other.inner.overrides()
    }
}

/// The value a key gives an action whose key is its parameter: the digit of a fret action,
/// the letter of a note action. `None` for other actions, and for a key that does not fit.
fn param_of(action: ActionId, key: ChordKey) -> Option<Value> {
    match action {
        ActionId::EnterFret | ActionId::EnterChordFret => {
            digit_of(key).map(|digit| json!({ "digit": digit }))
        }
        ActionId::StepNote | ActionId::StepChordNote => {
            letter_of(key).map(|letter| json!({ "letter": letter.to_string() }))
        }
        _ => None,
    }
}

/// The digit a digit key stands for.
fn digit_of(key: ChordKey) -> Option<u8> {
    if !key.is_digit() {
        return None;
    }
    key.name().parse().ok()
}

/// The note letter (lower case) a letter key stands for.
fn letter_of(key: ChordKey) -> Option<char> {
    if !key.is_letter() {
        return None;
    }
    let letter = key.name().chars().next()?.to_ascii_lowercase();
    Letter::from_char(letter).map(|_| letter)
}

/// Whether `chord` can be a key of `action`, for the actions whose key is their parameter:
/// the modifiers each needs and a digit or note letter. The error says what it needs.
fn chord_fits(action: ActionId, chord: &Chord) -> Result<(), String> {
    let mods = chord.mods;
    let plain = !mods.cmd && !mods.ctrl && !mods.alt;
    let fits = match action {
        ActionId::EnterFret => plain && digit_of(chord.key).is_some(),
        ActionId::EnterChordFret => {
            mods.alt && !mods.cmd && !mods.ctrl && !mods.shift && digit_of(chord.key).is_some()
        }
        ActionId::StepNote => plain && !mods.shift && letter_of(chord.key).is_some(),
        ActionId::StepChordNote => plain && mods.shift && letter_of(chord.key).is_some(),
        _ => true,
    };
    if fits {
        return Ok(());
    }
    let needs = match action {
        ActionId::StepNote => "a letter from A to G",
        ActionId::StepChordNote => "Shift with a letter from A to G",
        ActionId::EnterChordFret => "Alt with a digit",
        _ => "a digit key",
    };
    Err(format!("{action} needs {needs}, not `{chord}`"))
}

/// The scope `action`'s bindings work in.
fn home_scope(action: ActionId) -> Scope {
    if action.step_entry_only() {
        // A fixed name that `Scope::new` accepts (tested).
        Scope::new(STEP_ENTRY).unwrap_or_else(Scope::app)
    } else {
        Scope::app()
    }
}

/// The command a binding of `action` with `key` runs.
fn command_for(action: ActionId, key: ChordKey) -> CommandRef {
    match param_of(action, key) {
        Some(params) => CommandRef::with_params(action.id(), params),
        None => CommandRef::new(action.id()),
    }
}

/// The commands of `action`: one, or one per value of its parameter.
fn commands_of(action: ActionId) -> Vec<(CommandRef, String)> {
    let label = action.label();
    match action {
        ActionId::EnterFret | ActionId::EnterChordFret => (0..=9u8)
            .map(|digit| {
                (
                    CommandRef::with_params(action.id(), json!({ "digit": digit })),
                    format!("{label} {digit}"),
                )
            })
            .collect(),
        ActionId::StepNote | ActionId::StepChordNote => LETTERS
            .iter()
            .map(|letter| {
                (
                    CommandRef::with_params(action.id(), json!({ "letter": letter.to_string() })),
                    format!("{label} {}", letter.to_ascii_uppercase()),
                )
            })
            .collect(),
        _ => vec![(CommandRef::new(action.id()), label.to_owned())],
    }
}

/// Reads a keymap text, `<chord> = <action id>` per line (`#` starts a comment). Every
/// problem is reported with its line.
fn parse_text(text: &str) -> (Vec<(ActionId, Chord)>, Vec<KeymapError>) {
    let mut bindings = Vec::new();
    let mut errors = Vec::new();
    // The chords bound per layer (the step-entry context or the rest), for the doubles check.
    let mut seen: BTreeMap<(bool, Chord), ActionId> = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let number = index.saturating_add(1);
        let mut error = |message: String| {
            errors.push(KeymapError {
                line: number,
                message,
            })
        };
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // The last `=` separates chord and action, so `=` itself can be bound.
        let Some((key, id)) = line.rsplit_once('=') else {
            error(format!("`{line}` is not `<chord> = <action>`"));
            continue;
        };
        let id = id.trim();
        let Some(action) = ActionId::from_id(id) else {
            error(format!("unknown action `{id}`"));
            continue;
        };
        let chord = match Chord::parse(key.trim()) {
            Ok(chord) => chord,
            Err(message) => {
                error(format!("`{}`: {message}", key.trim()));
                continue;
            }
        };
        if let Err(message) = chord_fits(action, &chord) {
            error(message);
            continue;
        }
        match seen.get(&(action.step_entry_only(), chord)) {
            Some(&existing) if existing != action => {
                error(format!(
                    "`{chord}` is bound to both {existing} and {action}"
                ));
            }
            _ => {
                seen.insert((action.step_entry_only(), chord), action);
                bindings.push((action, chord));
            }
        }
    }
    (bindings, errors)
}

/// The catalog: every action with its built-in bindings.
fn catalog(defaults: &[(ActionId, Chord)]) -> Vec<CommandDef> {
    let mut catalog = Vec::new();
    for info in ACTIONS {
        let action = info.action;
        for (command, label) in commands_of(action) {
            let mut def = CommandDef::new(command.clone(), label, home_scope(action));
            for (_, chord) in defaults.iter().filter(|(bound, chord)| {
                *bound == action && command_for(action, chord.key) == command
            }) {
                def = def.with_default(Binding::new(*chord));
            }
            catalog.push(def);
        }
    }
    catalog
}

/// What `active` is for step entry on or off.
fn active(step_entry: bool) -> Active<'static> {
    if step_entry {
        Active {
            contexts: STEP_CONTEXTS,
            ..Active::NONE
        }
    } else {
        Active::NONE
    }
}

/// The action a command of the catalog runs.
fn action_of(command: &CommandRef) -> Option<Action> {
    let id = ActionId::from_id(&command.id)?;
    let digit = || {
        command
            .params
            .get("digit")
            .and_then(Value::as_u64)
            .and_then(|digit| u8::try_from(digit).ok())
            .filter(|digit| *digit <= 9)
    };
    let letter = || {
        command
            .params
            .get("letter")
            .and_then(Value::as_str)
            .and_then(|text| text.chars().next())
            .and_then(Letter::from_char)
    };
    Some(match id {
        ActionId::EnterFret => Action::Digit(digit()?),
        ActionId::EnterChordFret => Action::ChordDigit(digit()?),
        ActionId::StepNote => Action::Note {
            letter: letter()?,
            chord: false,
        },
        ActionId::StepChordNote => Action::Note {
            letter: letter()?,
            chord: true,
        },
        id => Action::Plain(id),
    })
}

/// A stored override that could not be used, in words.
fn describe(problem: &Problem) -> String {
    match problem {
        Problem::UnknownCommand { key } => format!("unknown action `{key}`"),
        Problem::BadBinding { key, text, error } => format!("{key}: `{text}`: {error}"),
        Problem::Reserved { key, text } => {
            format!("{key}: `{text}` belongs to the operating system")
        }
        Problem::UnknownScope { key, text } => format!("{key}: `{text}` names an unknown scope"),
        Problem::DuplicateKey { key } => format!("{key} is listed twice"),
        Problem::TooManyCommands { ignored } => format!("{ignored} entries over the limit"),
        other => format!("{other:?}"),
    }
}

impl Keymap {
    /// The built-in keymap on `platform` (labels, the system's reserved chords).
    pub fn new(platform: Platform) -> Keymap {
        // The built-in text is tested to read without problems.
        let (mut defaults, _) = parse_text(DEFAULT_KEYMAP);
        if platform == Platform::Mac {
            // ⌘Space opens Spotlight there.
            for (_, chord) in &mut defaults {
                if *chord == Chord::new(Mods::CMD, ChordKey::Space) {
                    *chord = Chord::new(Mods::CTRL, ChordKey::Space);
                }
            }
        }
        let scopes = Scopes::new().with_context(STEP_ENTRY);
        let inner = craft_keymap::Keymap::new(catalog(&defaults), scopes, platform)
            .with_reserved(craft_keymap::reserved::system(platform));
        Keymap { inner }
    }

    /// Checks a keymap text in the built-in format: every problem, with its line.
    pub fn check(text: &str) -> Result<(), Vec<KeymapError>> {
        let (_, errors) = parse_text(text);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// This keymap with the user's `overrides` applied.
    pub fn with_overrides(mut self, overrides: Overrides) -> Keymap {
        self.set_overrides(overrides);
        self
    }

    /// Applies the user's `overrides` in place of the current ones.
    pub fn set_overrides(&mut self, overrides: Overrides) {
        self.inner.set_overrides(overrides);
    }

    /// The user's changes to the built-in bindings, as the settings store them.
    pub fn overrides(&self) -> &Overrides {
        self.inner.overrides()
    }

    /// What is wrong with the stored overrides (unknown actions, chords that do not parse or
    /// that the system takes); those entries are skipped.
    pub fn problems(&self) -> Vec<String> {
        self.inner.problems().iter().map(describe).collect()
    }

    /// The platform whose keys the keymap shows.
    pub fn platform(&self) -> Platform {
        self.inner.platform()
    }

    /// The action `chord` runs, with step entry on or off (its keys win while it is on).
    pub fn action_in(&self, chord: &Chord, step_entry: bool) -> Option<Action> {
        match self.inner.lookup(chord, false, &active(step_entry)) {
            Lookup::Run(command) => action_of(&command),
            Lookup::Cycle(commands) => commands.first().and_then(action_of),
            _ => None,
        }
    }

    /// The action `chord` runs outside step entry.
    pub fn action(&self, chord: &Chord) -> Option<Action> {
        self.action_in(chord, false)
    }

    /// The action a key press runs on the user's layout, with step entry on or off. `now` is
    /// the press's time in seconds and `repeat` whether a held key repeats.
    pub fn press(
        &self,
        matcher: &mut Matcher,
        layout: &Layout,
        input: &KeyInput,
        now: f64,
        repeat: bool,
        step_entry: bool,
    ) -> Option<Action> {
        let active = active(step_entry);
        let press = craft_keymap::Press {
            input,
            repeat,
            now,
            active: &active,
            outer: &[],
        };
        matcher
            .press(layout, &self.inner, &press)
            .and_then(|hit| action_of(&hit.command))
    }

    /// The chords bound to `action` (pressed once), for menus and help.
    pub fn keys_for(&self, action: ActionId) -> Vec<Chord> {
        commands_of(action)
            .iter()
            .flat_map(|(command, _)| self.inner.bindings(command))
            .filter(|binding| binding.trigger.press == PressKind::Single)
            .map(|binding| binding.trigger.chord)
            .collect()
    }

    /// `chord` as this platform writes it (`⇧⌘Z` on macOS, `Ctrl+Shift+Z` elsewhere).
    pub fn label(&self, chord: &Chord) -> String {
        chord.display(self.inner.platform())
    }

    /// The keys of `action` as this platform writes them, comma separated; empty if none.
    pub fn keys_text(&self, action: ActionId) -> String {
        self.keys_for(action)
            .iter()
            .map(|chord| self.label(chord))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Every binding, as `(chord, action)`, in catalog order.
    pub fn bindings(&self) -> Vec<(Chord, ActionId)> {
        ACTIONS
            .iter()
            .flat_map(|info| {
                self.keys_for(info.action)
                    .into_iter()
                    .map(move |chord| (chord, info.action))
            })
            .collect()
    }

    /// The other action that `chord` runs where `action` would (in the same scope), if any:
    /// what binding `chord` to `action` takes the key from.
    pub fn conflict(&self, action: ActionId, chord: &Chord) -> Option<ActionId> {
        let scope = home_scope(action);
        self.inner.holders(chord).into_iter().find_map(|command| {
            let def = self.inner.bindable(&command)?;
            let other = ActionId::from_id(&command.id)?;
            (other != action && def.scope == scope).then_some(other)
        })
    }

    /// Binds `action` to `chord`, replacing all of its old keys (a custom shortcut replacing
    /// a built-in one); a chord another action had is taken over. Fails with a message for
    /// the actions whose keys are fixed, and for a chord the system takes.
    pub fn bind(&mut self, action: ActionId, chord: Chord) -> Result<(), String> {
        if action.has_fixed_keys() {
            return Err(format!(
                "{action} always uses its own keys; `{}` cannot replace them",
                self.label(&chord)
            ));
        }
        self.inner
            .set_bindings(
                &CommandRef::new(action.id()),
                vec![Binding::new(chord)],
                Policy::Steal,
            )
            .map(|_| ())
            .map_err(|error| format!("`{}`: {error}", self.label(&chord)))
    }

    /// Binds `chord` to `action` besides the keys it has; a chord another action had is
    /// taken over. Fails as [`Keymap::bind`] does.
    pub fn add_key(&mut self, action: ActionId, chord: Chord) -> Result<(), String> {
        if action.has_fixed_keys() {
            return self.bind(action, chord);
        }
        self.inner
            .assign(
                &CommandRef::new(action.id()),
                Binding::new(chord),
                Policy::Steal,
            )
            .map(|_| ())
            .map_err(|error| format!("`{}`: {error}", self.label(&chord)))
    }

    /// Removes every key bound to `action`.
    pub fn unbind(&mut self, action: ActionId) {
        for (command, _) in commands_of(action) {
            self.inner.clear(&command);
        }
    }

    /// Restores the built-in key(s) of `action`, dropping a custom one.
    pub fn revert_action(&mut self, action: ActionId) {
        for (command, _) in commands_of(action) {
            self.inner.reset(&command);
        }
    }

    /// Restores every built-in key.
    pub fn reset_all(&mut self) {
        self.inner.reset_all();
    }

    /// Whether `action`'s keys differ from the built-in ones.
    pub fn is_changed(&self, action: ActionId) -> bool {
        commands_of(action).iter().any(|(command, _)| {
            self.inner.bindings(command) != self.inner.default_bindings(command)
        })
    }
}

/// Reads a key in the keymap format before M26 (`ctrl+z`, `+`, `G`, `<`, `shift+Left`): the
/// chords it stands for. Characters were bound as typed: a capital letter is the letter with
/// Shift, `<` is the ISO key or Shift+, on US keyboards; `ctrl` was Cmd on macOS.
pub fn legacy_chords(text: &str) -> Result<Vec<Chord>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("no key given".to_owned());
    }
    // The key is after the last `+`, except that the key itself may be `+`.
    let (modifier_text, key_text) = if text == "+" {
        ("", "+")
    } else if let Some(rest) = text.strip_suffix("++") {
        (rest, "+")
    } else {
        text.rsplit_once('+').unwrap_or(("", text))
    };
    let mut mods = Mods::NONE;
    for name in modifier_text
        .split('+')
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        match name.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" => mods.cmd = true,
            "alt" | "option" => mods.alt = true,
            "shift" => mods.shift = true,
            _ => return Err(format!("unknown modifier `{name}`")),
        }
    }
    let key_text = key_text.trim();
    let mut chars = key_text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        let key = ChordKey::parse(key_text).ok_or_else(|| format!("unknown key `{key_text}`"))?;
        return Ok(vec![Chord::new(mods, key)]);
    };
    // Shift chose the character, unless Ctrl or Alt made it a shortcut of a letter or digit.
    if !(mods.cmd || mods.alt) || !c.is_alphanumeric() {
        mods.shift = false;
    }
    let with_shift = Mods {
        shift: true,
        ..mods
    };
    Ok(match c {
        '<' => vec![
            Chord::new(mods, ChordKey::IntlBackslash),
            Chord::new(with_shift, ChordKey::Comma),
        ],
        '>' => vec![
            Chord::new(with_shift, ChordKey::IntlBackslash),
            Chord::new(with_shift, ChordKey::Period),
        ],
        c if c.is_ascii_uppercase() && !(mods.cmd || mods.alt) => {
            let key = ChordKey::from_char(c).ok_or_else(|| format!("unknown key `{c}`"))?;
            vec![Chord::new(with_shift, key)]
        }
        c => {
            let key = ChordKey::from_char(c).ok_or_else(|| format!("unknown key `{c}`"))?;
            vec![Chord::new(mods, key)]
        }
    })
}

/// The user's shortcuts from before M26 as [`Overrides`]: a keymap `file` (a whole keymap in
/// the old format: an action it does not list had no key), then the shortcut editor's
/// `changed` actions with their keys on top. Returns the overrides and what could not be
/// used (bad lines, unknown actions, keys that do not read).
pub fn import_legacy(
    file: Option<&str>,
    changed: &[(String, Vec<String>)],
) -> (Overrides, Vec<String>) {
    let mut keymap = Keymap::default();
    let mut problems = Vec::new();
    let set = |keymap: &mut Keymap,
               problems: &mut Vec<String>,
               action: ActionId,
               chords: Vec<Chord>,
               policy| {
        let bindings = chords.into_iter().map(Binding::new).collect();
        if let Err(error) =
            keymap
                .inner
                .set_bindings(&CommandRef::new(action.id()), bindings, policy)
        {
            problems.push(format!("{action}: {error}"));
        }
    };
    if let Some(text) = file {
        let mut keys: BTreeMap<&'static str, Vec<Chord>> = BTreeMap::new();
        let mut bad = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let number = index.saturating_add(1);
            let parsed = line
                .rsplit_once('=')
                .ok_or_else(|| "not `<key> = <action>`".to_owned())
                .and_then(|(key, id)| {
                    let action = ActionId::from_id(id.trim())
                        .ok_or_else(|| format!("unknown action `{}`", id.trim()))?;
                    Ok((action, legacy_chords(key)?))
                });
            match parsed {
                Ok((action, chords)) if !action.has_fixed_keys() => {
                    keys.entry(action.id()).or_default().extend(chords);
                }
                Ok(_) => {}
                Err(message) => bad.push(format!("keymap file line {number}: {message}")),
            }
        }
        for info in ACTIONS.iter().filter(|info| !info.action.has_fixed_keys()) {
            let chords = keys.remove(info.id).unwrap_or_default();
            set(
                &mut keymap,
                &mut problems,
                info.action,
                chords,
                Policy::Keep,
            );
        }
        problems.extend(bad);
    }
    for (id, texts) in changed {
        let Some(action) = ActionId::from_id(id) else {
            problems.push(format!("unknown action `{id}`"));
            continue;
        };
        if action.has_fixed_keys() {
            continue;
        }
        let mut chords = Vec::new();
        for text in texts {
            match legacy_chords(text) {
                Ok(more) => chords.extend(more),
                Err(message) => problems.push(format!("{action}: `{text}`: {message}")),
            }
        }
        set(&mut keymap, &mut problems, action, chords, Policy::Steal);
    }
    (keymap.overrides().clone(), problems)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }

    #[test]
    fn the_built_in_text_reads_without_problems_and_binds_every_line() {
        let (bindings, errors) = parse_text(DEFAULT_KEYMAP);
        assert!(errors.is_empty(), "{errors:?}");
        let keymap = Keymap::new(Platform::Linux);
        assert!(keymap.problems().is_empty());
        for (action, chord) in bindings {
            assert!(
                keymap.keys_for(action).contains(&chord),
                "{action}: {chord}"
            );
        }
        assert!(Scope::new(STEP_ENTRY).is_some());
    }

    #[test]
    fn a_custom_binding_replaces_the_action_and_takes_over_the_chord() {
        let mut keymap = Keymap::new(Platform::Linux);
        keymap.bind(ActionId::Copy, chord("Cmd+K")).unwrap();
        assert_eq!(keymap.keys_for(ActionId::Copy), [chord("Cmd+K")]);
        assert_eq!(keymap.action(&chord("Cmd+C")), None);
        keymap.bind(ActionId::Cut, chord("Cmd+K")).unwrap();
        assert!(keymap.keys_for(ActionId::Copy).is_empty());
        assert_eq!(keymap.keys_for(ActionId::Cut), [chord("Cmd+K")]);
        assert!(keymap.is_changed(ActionId::Copy));
        keymap.revert_action(ActionId::Copy);
        assert_eq!(keymap.keys_for(ActionId::Copy), [chord("Cmd+C")]);
        keymap.reset_all();
        assert_eq!(keymap, Keymap::new(Platform::Linux));
    }

    #[test]
    fn a_key_can_be_added_to_the_ones_an_action_has() {
        let mut keymap = Keymap::new(Platform::Linux);
        let built_in = chord("Cmd+C");
        assert_eq!(keymap.keys_for(ActionId::Copy), [built_in]);
        keymap.add_key(ActionId::Copy, chord("F6")).unwrap();
        keymap.add_key(ActionId::Copy, chord("F6")).unwrap();
        // Another action's key moves over.
        keymap.add_key(ActionId::Copy, chord("Cmd+X")).unwrap();
        let keys = [built_in, chord("F6"), chord("Cmd+X")];
        assert_eq!(keymap.keys_for(ActionId::Copy), keys);
        assert!(keymap.keys_for(ActionId::Cut).is_empty());
        for key in keys {
            assert_eq!(keymap.action(&key), Some(Action::Plain(ActionId::Copy)));
        }
        // They are kept with the settings.
        let again = Keymap::new(Platform::Linux).with_overrides(keymap.overrides().clone());
        assert_eq!(again.keys_for(ActionId::Copy), keys);
        // The same keys are refused as for a changed shortcut.
        assert!(keymap.add_key(ActionId::Copy, chord("Alt+F4")).is_err());
        assert!(keymap.add_key(ActionId::EnterFret, chord("F7")).is_err());
        assert_eq!(keymap.keys_for(ActionId::Copy), keys);
        keymap.revert_action(ActionId::Copy);
        assert_eq!(keymap.keys_for(ActionId::Copy), [built_in]);
    }

    #[test]
    fn fixed_keys_and_system_chords_cannot_be_bound() {
        let mut keymap = Keymap::new(Platform::Windows);
        assert!(keymap.bind(ActionId::EnterFret, chord("K")).is_err());
        assert!(keymap.bind(ActionId::Undo, chord("Alt+F4")).is_err());
        assert_eq!(keymap.keys_for(ActionId::Undo), [chord("Cmd+Z")]);
    }

    #[test]
    fn step_entry_keys_only_work_in_step_entry() {
        let keymap = Keymap::new(Platform::Linux);
        let a = chord("A");
        assert_eq!(
            keymap.action_in(&a, false),
            Some(Action::Plain(ActionId::SoundAutomation))
        );
        assert_eq!(
            keymap.action_in(&chord("Shift+A"), false),
            Some(Action::Plain(ActionId::ToggleAccent))
        );
        assert_eq!(
            keymap.action_in(&a, true),
            Some(Action::Note {
                letter: Letter::A,
                chord: false
            })
        );
        assert_eq!(
            keymap.action_in(&chord("Shift+A"), true),
            Some(Action::Note {
                letter: Letter::A,
                chord: true
            })
        );
        assert_eq!(
            keymap.action_in(&chord("Alt+3"), false),
            Some(Action::Plain(ActionId::MoveToVoiceThree))
        );
        assert_eq!(
            keymap.action_in(&chord("Alt+3"), true),
            Some(Action::ChordDigit(3))
        );
        // Keys of the rest still work in step entry.
        assert_eq!(
            keymap.action_in(&chord("Cmd+Z"), true),
            Some(Action::Plain(ActionId::Undo))
        );
        // A step key may take a key of the rest without a conflict (X is the dead note):
        // step entry's wins while it is on; within step entry `A` is taken.
        assert_eq!(keymap.conflict(ActionId::StepRest, &chord("X")), None);
        assert_eq!(
            keymap.conflict(ActionId::StepRest, &a),
            Some(ActionId::StepNote)
        );
        assert_eq!(
            keymap.conflict(ActionId::Undo, &a),
            Some(ActionId::SoundAutomation)
        );
    }

    #[test]
    fn keys_whose_value_is_their_parameter_must_fit() {
        for bad in [
            "H = step_note",
            "Shift+A = step_note",
            "A = step_chord_note",
            "Alt+X = enter_chord_fret",
            "Cmd+5 = enter_fret",
        ] {
            assert!(Keymap::check(bad).is_err(), "{bad}");
        }
        assert!(Keymap::check("A = step_note").is_ok());
    }

    #[test]
    fn keymap_texts_report_every_problem_with_its_line() {
        let text = "\
# comment
Left = cursor_left
Right = no_such_action
Hyper+E = undo
Left = cursor_right
X = enter_fret
just text
";
        let errors = Keymap::check(text).unwrap_err();
        let lines: Vec<usize> = errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, [3, 4, 5, 6, 7], "{errors:?}");
        assert!(errors[2].to_string().contains("bound to both"));
    }

    #[test]
    fn labels_follow_the_platform() {
        assert_eq!(
            Keymap::new(Platform::Mac).keys_text(ActionId::Redo),
            "⌘Y, ⇧⌘Z"
        );
        assert_eq!(
            Keymap::new(Platform::Windows).keys_text(ActionId::Redo),
            "Ctrl+Y, Ctrl+Shift+Z"
        );
    }

    #[test]
    fn the_command_palette_has_a_second_key_that_spotlight_does_not_take() {
        let palette = ActionId::CommandPalette;
        for platform in [Platform::Linux, Platform::Windows] {
            let keymap = Keymap::new(platform);
            assert_eq!(keymap.keys_text(palette), "Ctrl+Shift+P, Ctrl+Space");
        }
        let mac = Keymap::new(Platform::Mac);
        assert_eq!(
            mac.keys_for(palette),
            [chord("Cmd+Shift+P"), chord("Ctrl+Space")]
        );
        assert!(mac.problems().is_empty());
        assert_eq!(
            mac.action(&chord("Ctrl+Space")),
            Some(Action::Plain(palette))
        );
        assert_eq!(mac.action(&chord("Cmd+Space")), None);
    }

    #[test]
    fn old_keys_read_as_the_chords_they_meant() {
        let read = |text: &str| legacy_chords(text).unwrap();
        assert_eq!(read("ctrl+z"), [chord("Cmd+Z")]);
        assert_eq!(read("ctrl+shift+c"), [chord("Cmd+Shift+C")]);
        assert_eq!(read("g"), [chord("G")]);
        assert_eq!(read("G"), [chord("Shift+G")]);
        assert_eq!(read("+"), [chord("+")]);
        assert_eq!(read("ctrl++"), [chord("Cmd++")]);
        assert_eq!(read("shift+Left"), [chord("Shift+Left")]);
        assert_eq!(read("<"), [chord("IntlBackslash"), chord("Shift+,")]);
        assert_eq!(read("alt+3"), [chord("Alt+3")]);
        for bad in ["", "altgr+e", "F99", "Enterr"] {
            assert!(legacy_chords(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn old_shortcuts_become_overrides() {
        // The shortcut editor's changes alone.
        let changed = vec![("copy".to_owned(), vec!["ctrl+k".to_owned()])];
        let (overrides, problems) = import_legacy(None, &changed);
        assert!(problems.is_empty(), "{problems:?}");
        let keymap = Keymap::default().with_overrides(overrides);
        assert_eq!(keymap.keys_for(ActionId::Copy), [chord("Cmd+K")]);
        assert_eq!(keymap.keys_for(ActionId::Undo), [chord("Cmd+Z")]);

        // A keymap file is a whole keymap: an action it leaves out has no key.
        let file = "ctrl+z = undo\nF5 = play_pause\nnonsense\n";
        let (overrides, problems) = import_legacy(Some(file), &[]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let keymap = Keymap::default().with_overrides(overrides);
        assert_eq!(keymap.keys_for(ActionId::PlayPause), [chord("F5")]);
        assert!(keymap.keys_for(ActionId::Copy).is_empty());
        // Fret digits keep their keys.
        assert_eq!(keymap.action(&chord("5")), Some(Action::Digit(5)));
    }
}
