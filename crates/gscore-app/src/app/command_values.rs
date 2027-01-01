//! The command palette's commands with a value: short ones ("bar 12", "bend 1/4",
//! "repeat 10") and every command of `gscore-cli edit` by its id, with the places left out
//! filled in from the cursor.

use gscore_edit::{COMMANDS, Command, CommandInfo, ParseError, Selection, parse_line_at};
use gscore_model::{
    BeatPosition, BendShape, ChordNotes, Fret, MAX_TEMPO, MeasureIndex, NoteEffect, Repeat, Song,
    StringNumber, TrackColor,
};

use super::GuitarScoreApp;
use super::chord_editor;
use super::command_search::Sign;
use super::command_windows::{Editor, editors};
use super::edit_palette::{PaletteSnapshot, section_barline};
use super::icons::Icon;
use super::shape_editor::{self, ShapeTarget};
use super::tiles::Face;
use super::tuplet_dialog;
use crate::state::MeasureSelection;

/// Where a command runs: the song, the cursor with what is selected.
pub(super) struct Place<'a> {
    pub(super) song: &'a Song,
    pub(super) snapshot: &'a PaletteSnapshot,
    pub(super) selection: Option<Selection>,
}

impl Place<'_> {
    /// The selected bars, or the cursor's.
    fn bars(&self) -> (MeasureIndex, MeasureIndex) {
        let here = self.snapshot.cursor.measure;
        self.selection.map_or((here, here), |selection| {
            (selection.first_measure(), selection.last_measure())
        })
    }

    /// "bar 3" or "bars 3-6".
    fn bars_text(&self) -> String {
        let (first, last) = self.bars();
        let (first, last) = (number(first.get()), number(last.get()));
        if first == last {
            format!("bar {first}")
        } else {
            format!("bars {first}\u{2013}{last}")
        }
    }

    fn notes_text(&self) -> &'static str {
        if self.snapshot.note_targets.len() == 1 {
            "the note"
        } else {
            "the selected notes"
        }
    }
}

/// The number shown for an index.
fn number(index: usize) -> usize {
    index.saturating_add(1)
}

/// A row the palette offers.
pub(super) enum Offer {
    /// Ready to run: the line to run and what it will do.
    Ready {
        line: String,
        label: String,
        detail: String,
    },
    /// Needs a value: the text to go on from, its name and an example.
    Start {
        text: String,
        label: String,
        example: String,
    },
    /// Why the value typed does not work.
    Problem(String),
}

/// What a line does when it runs.
#[derive(Debug, PartialEq)]
enum Run {
    Edit(Vec<Command>),
    Bar(usize),
    Track(usize),
    Bars(usize, usize),
    Speed(f32),
    FixedTempo(Option<u32>),
}

/// What a line does, with the words that say so.
type Planned = Result<(String, Run), String>;

/// A short command.
struct Short {
    /// Its names; the first is the one shown.
    names: &'static [&'static str],
    group: &'static str,
    label: &'static str,
    /// Other words that find it.
    words: &'static str,
    sign: Sign,
    example: &'static str,
    /// What it asks for once it is chosen.
    ask: &'static str,
    /// Values to choose from then (the song's own names come from [`own_values`]).
    values: &'static [&'static str],
    plan: fn(&str, &Place<'_>) -> Planned,
}

const SHORTS: &[Short] = &[
    Short {
        names: &["bar", "go", "goto", "measure"],
        group: "Go",
        label: "Bar or section",
        words: "go to jump measure",
        sign: Sign::Icon(Icon::NextBar),
        example: "bar 12, bar chorus",
        ask: "A bar's number, or a section",
        values: &[],
        plan: go_to_bar,
    },
    Short {
        names: &["track"],
        group: "Go",
        label: "Track",
        words: "go to instrument jump",
        sign: Sign::Icon(Icon::Band),
        example: "track 2, track bass",
        ask: "A track's number or name",
        values: &[],
        plan: go_to_track,
    },
    Short {
        names: &["select"],
        group: "Edit",
        label: "Select bars",
        words: "selection range",
        sign: Sign::Icon(Icon::Grid),
        example: "select 5-12",
        ask: "The first and the last bar, such as 5-12",
        values: &[],
        plan: select_bars,
    },
    Short {
        names: &["frets"],
        group: "Note",
        label: "Play in other frets",
        words: "fingering position strings neck region move",
        sign: Sign::Icon(Icon::Fretboard),
        example: "frets 5-9",
        ask: "The lowest and the highest fret, such as 5-9 or 0-24 strings 1-2; the pitches stay",
        values: &["0-4", "5-9", "7-11", "12-16", "0-24 strings 1-2"],
        plan: frets,
    },
    Short {
        names: &["transpose"],
        group: "Note",
        label: "Transpose the selection or the bar",
        words: "transposition interval semitones harmony third key scale higher lower",
        sign: Sign::Icon(Icon::TuningFork),
        example: "transpose third up, transpose -2",
        ask: "Semitones such as 3 or -2, or an interval in the key such as third up; the chords \
              move too",
        values: &[
            "third up",
            "third down",
            "fifth up",
            "sixth down",
            "octave up",
            "octave down",
            "1",
            "-1",
        ],
        plan: transpose,
    },
    Short {
        names: &["chord"],
        group: "Note",
        label: "Chord by name",
        words: "diagram shape voicing",
        sign: Sign::Face(Face::ChordGrid),
        example: "chord Am7",
        ask: "A chord, such as Am7 or C/E; a number behind it takes another of its shapes",
        values: &[
            "C", "Am", "G", "F", "Dm", "E7", "Am7", "Cmaj7", "Dsus4", "E5",
        ],
        plan: chord,
    },
    Short {
        names: &["repeat"],
        group: "Bar",
        label: "Repeat bars",
        words: "times loop sign",
        sign: Sign::Face(Face::RepeatEnd),
        example: "repeat 10, repeat off",
        ask: "How many times the bars are played: 2 to 100, or off",
        values: &["2", "3", "4", "8", "off"],
        plan: repeat,
    },
    Short {
        names: &["bend"],
        group: "Note effect",
        label: "Bend by",
        words: "full half quarter shape prebend bend/release release hold",
        sign: Sign::Face(Face::BendMore),
        example: "bend 1/4, bend full",
        ask: "Steps: 1/4 (0.25), 1/2, full, up to 3; or a shape, such as prebend 1/2; or off",
        values: &[
            "full",
            "1/2",
            "1/4",
            "1 1/2",
            "2",
            "bend/release",
            "bend/release/bend",
            "prebend",
            "prebend/release",
            "release only",
            "off",
        ],
        plan: bend,
    },
    Short {
        names: &["fingers", "fingering"],
        group: "Note effect",
        label: "Finger pattern",
        words: "right hand left hand picking pattern",
        sign: Sign::Face(Face::Text("pima")),
        example: "fingers pima",
        ask: "A letter for each note: p i m a c, or 0 1 2 3 4 T for the left hand; - skips one",
        values: &["pima", "pimami", "pim", "1234"],
        plan: fingers,
    },
    Short {
        names: &["fret"],
        group: "Note",
        label: "Set fret",
        words: "number",
        sign: Sign::Icon(Icon::Fretboard),
        example: "fret 12",
        ask: "The fret on the cursor's string",
        values: &[],
        plan: fret,
    },
    Short {
        names: &["tuplet"],
        group: "Note",
        label: "Set tuplet",
        words: "triplet quintuplet n:m",
        sign: Sign::Face(Face::Text("n:m")),
        example: "tuplet 5:4",
        ask: "Notes in the time of: 3:2 is a triplet, 5:4 a quintuplet; or off",
        values: &["3:2", "5:4", "6:4", "7:4", "9:8", "off"],
        plan: tuplet,
    },
    Short {
        names: &["tempo", "bpm"],
        group: "Bar",
        label: "Set tempo from here",
        words: "speed beats change",
        sign: Sign::Face(Face::Tempo),
        example: "tempo 140",
        ask: "Beats per minute, such as 140",
        values: &[],
        plan: tempo,
    },
    Short {
        names: &["time"],
        group: "Bar",
        label: "Set time signature from here",
        words: "meter change",
        sign: Sign::Face(Face::TimeSig),
        example: "time 7/8",
        ask: "Any time signature, such as 7/8",
        values: &["4/4", "3/4", "2/4", "6/8", "7/8", "12/8"],
        plan: time,
    },
    Short {
        names: &["key"],
        group: "Bar",
        label: "Set key signature from here",
        words: "major minor sharps flats change",
        sign: Sign::Face(Face::KeySig),
        example: "key Em, key Bb",
        ask: "A key, such as Em or Bb",
        values: &[],
        plan: key,
    },
    Short {
        names: &["section"],
        group: "Bar",
        label: "Name a section here",
        words: "verse chorus marker",
        sign: Sign::Face(Face::Section),
        example: "section Chorus",
        ask: "The section's name",
        values: &[],
        plan: section,
    },
    Short {
        names: &["text"],
        group: "Note",
        label: "Write text over the beat",
        words: "comment lettering",
        sign: Sign::Face(Face::BeatText),
        example: "text let it ring",
        ask: "The text",
        values: &[],
        plan: text,
    },
    Short {
        names: &["insert"],
        group: "Bar",
        label: "Insert empty bars",
        words: "add measures",
        sign: Sign::Icon(Icon::Add),
        example: "insert 4",
        ask: "How many empty bars, 1 to 100",
        values: &[],
        plan: insert,
    },
    Short {
        names: &["speed"],
        group: "Play",
        label: "Speed in %",
        words: "playback slow fast percent practice",
        sign: Sign::Icon(Icon::SpeedTrainer),
        example: "speed 80",
        ask: "Percent of the tempo, 25 to 150",
        values: &["100", "90", "75", "50"],
        plan: speed,
    },
    Short {
        names: &["fixed"],
        group: "Play",
        label: "Fixed tempo in BPM",
        words: "one tempo whole song fixed bpm speed",
        sign: Sign::Icon(Icon::SpeedTrainer),
        example: "fixed 96, fixed off",
        ask: "The tempo in quarters per minute, 20 to 400, or off",
        values: &["off", "60", "80", "100", "120", "140"],
        plan: fixed_tempo,
    },
];

/// Actions of the palette, not edits to type.
const NOT_TYPED: &[&str] = &["undo", "redo"];

const ON_OFF: &[&str] = &["on", "off"];

/// The effects, each a command of its own, with values to choose from.
struct Effect {
    name: &'static str,
    /// On single notes, else on whole beats.
    on_note: bool,
    values: &'static [&'static str],
}

const fn on_note(name: &'static str, values: &'static [&'static str]) -> Effect {
    Effect {
        name,
        on_note: true,
        values,
    }
}

const fn on_beat(name: &'static str, values: &'static [&'static str]) -> Effect {
    Effect {
        name,
        on_note: false,
        values,
    }
}

const EFFECTS: &[Effect] = &[
    on_note("hammer", ON_OFF),
    on_note(
        "slide",
        &[
            "shift_slide_to",
            "legato_slide_to",
            "into_from_above",
            "into_from_below",
            "out_downwards",
            "out_upwards",
            "pick_slide_down",
            "pick_slide_up",
        ],
    ),
    on_note(
        "harmonic",
        &["natural", "artificial", "tapped", "pinch", "semi", "off"],
    ),
    on_note("ghost", ON_OFF),
    on_note("accent", &["normal", "heavy", "off"]),
    on_note("palm_mute", ON_OFF),
    on_note("let_ring", ON_OFF),
    on_note("staccato", ON_OFF),
    on_note("trill", ON_OFF),
    on_note("tremolo_picking", ON_OFF),
    on_note(
        "ornament",
        &[
            "upper_mordent",
            "lower_mordent",
            "turn",
            "inverted_turn",
            "off",
        ],
    ),
    on_note(
        "accidental",
        &[
            "sharp",
            "flat",
            "natural",
            "double_sharp",
            "double_flat",
            "auto",
        ],
    ),
    on_note("left_hand_tap", ON_OFF),
    on_note("string_number", ON_OFF),
    on_note("vibrato", &["slight", "wide", "off"]),
    on_note(
        "grace",
        &["5:fast:before", "5:fast:on", "5:fast:before:hammer", "off"],
    ),
    on_note("finger", &["left:1", "right:p"]),
    on_beat("pick_stroke", &["down", "du", "ddu", "up", "off"]),
    on_beat("brush_stroke", &["down", "du", "d-du -udu", "up", "off"]),
    on_beat("arpeggio", &["down", "du", "up", "off"]),
    on_beat("slap", &["slapping", "sp", "popping", "tapping", "off"]),
    on_beat("fade_in", ON_OFF),
    on_beat("fade_out", ON_OFF),
    on_beat("volume_swell", ON_OFF),
    on_beat(
        "whammy",
        &[
            "dip",
            "dive",
            "return",
            "inverted dip",
            "release up",
            "release down",
            "off",
        ],
    ),
    on_beat("dead_slapped", ON_OFF),
    on_beat(
        "rasgueado",
        &[
            "ii",
            "mi",
            "mii triplet",
            "mii anapaest",
            "pmp triplet",
            "pmp anapaest",
            "pei triplet",
            "pei anapaest",
            "pai triplet",
            "pai anapaest",
            "ami triplet",
            "ami anapaest",
            "ppp",
            "amii",
            "amip",
            "eami",
            "eamii",
            "peami",
            "plain",
            "off",
        ],
    ),
    on_beat("wah", &["open", "closed", "off"]),
    on_beat("barre", &["1", "5", "5 half", "7", "off"]),
    on_beat("golpe", &["finger", "thumb", "off"]),
    on_beat("slashed", ON_OFF),
    on_beat(
        "highlight",
        &["yellow", "orange", "red", "green", "blue", "purple", "off"],
    ),
    on_beat("timer", ON_OFF),
    on_beat("stem", &["up", "down", "auto"]),
    on_beat("beam", &["join", "split", "split_secondary", "auto"]),
    on_beat("octave", &["8va", "8vb", "15ma", "15mb", "off"]),
    on_beat("hairpin", &["crescendo", "decrescendo", "off"]),
    on_beat("legato", &["origin", "destination", "both", "off"]),
];

/// Splits a line into its name and the value behind it.
fn split(line: &str) -> (String, &str) {
    let line = line.trim();
    let (name, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    (name.to_lowercase(), value.trim())
}

fn short(name: &str) -> Option<&'static Short> {
    SHORTS.iter().find(|short| short.names.contains(&name))
}

/// The start of `line` that `find` knows, of at least `fewest` words ("palm mute" is
/// `palm_mute`), and what follows it.
fn named<T>(line: &str, fewest: usize, find: impl Fn(&str) -> Option<T>) -> Option<(T, &str)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    (fewest..=words.len().min(5)).rev().find_map(|count| {
        let name = words.get(..count)?.join("_").to_lowercase();
        let found = find(&name)?;
        // The text behind the name, as typed.
        let mut rest = line.trim_start();
        for word in words.get(..count)? {
            rest = rest.strip_prefix(word)?.trim_start();
        }
        Some((found, rest.trim_end()))
    })
}

fn effect(name: &str) -> Option<&'static Effect> {
    let name = match name {
        "brush" | "strum" => "brush_stroke",
        "pick" | "pickstroke" => "pick_stroke",
        "slap_pop" => "slap",
        name => name,
    };
    EFFECTS.iter().find(|effect| effect.name == name)
}

/// An edit command by its id, which may leave out how it starts: "capo" is
/// `set_track_capo`.
fn long(name: &str) -> Option<&'static CommandInfo> {
    ["", "set_", "set_track_", "set_measure_", "set_beat_"]
        .iter()
        .find_map(|start| gscore_edit::find_command(&format!("{start}{name}")))
        .filter(|info| !NOT_TYPED.contains(&info.id))
}

/// `line` with the command that a value alone stands for: "7/8" is a time signature, "1/8" a
/// note's length, "5:4" a tuplet, "G maj" or "Em" a key, "prebend 1/2" a bend, "dive" the
/// whammy bar.
fn spelled_out(line: &str) -> String {
    let line = line.trim();
    let digits = |sign: char| {
        line.split_once(sign).filter(|(a, b)| {
            let number = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
            number(a) && number(b)
        })
    };
    let command = if let Some((over, _)) = digits('/') {
        if over == "1" { "set_duration" } else { "time" }
    } else if digits(':').is_some() {
        "tuplet"
    } else if key_of(line).is_some_and(|(_, minor, _)| minor || line.contains(' ')) {
        "key"
    } else if !line.to_lowercase().starts_with("bend ")
        && shape(ShapeTarget::Bend, line)
            .is_some_and(|(name, ..)| !matches!(name, "Bend" | "Release"))
    {
        "bend"
    } else if shape(ShapeTarget::Whammy, line)
        .is_some_and(|(name, ..)| matches!(name, "Dip" | "Dive" | "Inverted Dip"))
    {
        "whammy"
    } else {
        return line.to_owned();
    };
    format!("{command} {line}")
}

/// The preset `text` names, with how far it goes behind the name: "prebend/release 1/2".
/// Alone, a bend is a full one and the whammy bar goes two steps.
fn shape(
    target: ShapeTarget,
    text: &str,
) -> Option<(
    &'static str,
    gscore_model::BendKind,
    Vec<gscore_model::BendPoint>,
)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    (1..=words.len()).rev().find_map(|count| {
        let (name, amount) = words.split_at_checked(count)?;
        let reach = match (amount.is_empty(), target) {
            (true, ShapeTarget::Bend) => 4,
            (true, ShapeTarget::Whammy) => 8,
            (false, _) => bend_reach(&amount.join(" "))?,
        };
        let name = name.concat().to_lowercase();
        if name.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        let name: String = name.chars().filter(|c| c.is_alphabetic()).collect();
        shape_editor::preset(target, &name, i8::try_from(reach).ok()?)
    })
}

/// What `line` does at `place`; `None` when it names no command with a value.
fn plan(line: &str, place: &Place<'_>) -> Option<Planned> {
    let line = &spelled_out(line);
    // Names of several words first: "track volume 90" is not a track's name.
    if let Some((effect, value)) = named(line, 2, effect) {
        return plan_effect(effect, value, place);
    }
    if let Some((info, value)) = named(line, 2, long) {
        return Some(plan_edit(info, value, place));
    }
    let (name, value) = split(line);
    if let Some(short) = short(&name) {
        if value.is_empty() {
            return None;
        }
        return Some((short.plan)(value, place));
    }
    if let Some(effect) = effect(&name) {
        return plan_effect(effect, value, place);
    }
    // A number alone is a bar.
    if value.is_empty() && name.len() > 1 && name.chars().all(|c| c.is_ascii_digit()) {
        return go_to_bar(&name, place).ok().map(Ok);
    }
    Some(plan_edit(long(&name)?, value, place))
}

/// Sets `effect` to `value` on the selected notes or beats.
fn plan_effect(effect: &Effect, value: &str, place: &Place<'_>) -> Option<Planned> {
    if value.is_empty() {
        return None;
    }
    if effect.name == "stem" && !place.snapshot.stems_turn {
        return Some(Err(
            "Stems are turned in standard notation, which this track does not show".to_owned(),
        ));
    }
    if let Some(pattern) = Pattern::read(effect.name, value) {
        return Some(plan_pattern(effect.name, &pattern, place));
    }
    // A whammy shape by its name, written as its points.
    let points = (effect.name == "whammy")
        .then(|| shape(ShapeTarget::Whammy, value))
        .flatten()
        .map(|(_, _, points)| {
            let points = points.iter();
            let points: Vec<String> = points
                .map(|point| format!("{}:{}", point.position, point.value))
                .collect();
            points.join(",")
        });
    let id = if effect.on_note {
        "set_note_effect"
    } else {
        "set_beat_effect"
    };
    let info = gscore_edit::find_command(id)?;
    // The ways the file's effects write "on" and "off".
    let written = match value.to_lowercase().as_str() {
        "on" => vec!["true".to_owned()],
        "off" => vec!["none".to_owned(), "false".to_owned()],
        _ => match points {
            Some(points) => vec![points],
            // "5 half" is a half barre at fret 5, "upper mordent" an ornament.
            None if effect.name == "barre" => vec![value.replace(' ', ":")],
            None if value.contains(' ') => vec![value.replace(' ', "_")],
            None => vec![value.to_owned(), format!("{value}:true")],
        },
    };
    let name = effect.name;
    let commands = written.iter().find_map(|value| {
        edits_at_places(info, &format!("effect={name} value={value}"), place).ok()
    });
    let shown = name.replace('_', " ");
    Some(match commands {
        Some(_) if effect.on_note && place.snapshot.note_targets.is_empty() => {
            Err("Put the cursor on a note first".to_owned())
        }
        Some(mut commands) => {
            // As the tiles do: a sign the pitch cannot be written with leaves the note alone.
            commands.retain(|command| can_be_written(command, place.song));
            let count = commands.len();
            if count == 0 {
                let sign = value.replace('_', " ");
                return Some(Err(format!("No selected note can be written with {sign}")));
            }
            let what = match (effect.on_note, count) {
                (true, 1) => "the note".to_owned(),
                (true, _) => format!("{count} notes"),
                (false, 1) => "the beat".to_owned(),
                (false, _) => format!("{count} beats"),
            };
            Ok((
                format!("Set {shown} of {what}: {}", value.replace('_', " ")),
                Run::Edit(commands),
            ))
        }
        None => Err(format!("{shown}: {}", effect.values.join(", "))),
    })
}

/// Whether `command` works on its note: an accidental never changes the pitch, so not every
/// one fits.
fn can_be_written(command: &Command, song: &Song) -> bool {
    let Command::SetNoteEffect {
        at,
        string,
        effect: NoteEffect::Accidental(Some(accidental)),
    } = command
    else {
        return true;
    };
    let pitch = song.staff(at.track, at.staff).and_then(|track| {
        let beat = song.beat(*at)?;
        let note = beat
            .notes()
            .find(|note| note.string().ok() == Some(*string))?;
        track.shown_pitch(&note).ok()
    });
    pitch.is_some_and(|pitch| {
        gscore_model::Accidental::choices(pitch).any(|fits| fits == *accidental)
    })
}

/// What each letter of a pattern sets, and the sign that shows it: "du" is down, up.
type Letters = &'static [(char, &'static str, char)];

const STROKES: Letters = &[('d', "down", 'd'), ('u', "up", 'u')];
const SLAPS: Letters = &[
    ('s', "slapping", 'S'),
    ('p', "popping", 'P'),
    ('t', "tapping", 'T'),
];
const WAHS: Letters = &[
    ('o', "open", 'o'),
    ('c', "closed", '+'),
    ('+', "closed", '+'),
];

/// A pattern over beats: a value for each, `None` where the beat has no stroke.
struct Pattern(Vec<(Option<&'static str>, char)>);

impl Pattern {
    /// `text` as a pattern of `effect`, such as "d-du -udu". Spaces only group the letters.
    fn read(effect: &str, text: &str) -> Option<Self> {
        let letters = match effect {
            "pick_stroke" | "brush_stroke" | "arpeggio" => STROKES,
            "slap" => SLAPS,
            "wah" => WAHS,
            _ => return None,
        };
        let steps: Option<Vec<_>> = text
            .to_lowercase()
            .chars()
            .filter(|letter| !letter.is_whitespace())
            .map(|letter| {
                if letter == '-' {
                    return Some((None, '\u{2013}'));
                }
                let known = letters.iter().find(|(known, _, _)| *known == letter);
                known.map(|(_, value, sign)| (Some(*value), *sign))
            })
            .collect();
        steps
            .map(Pattern)
            .filter(|pattern| pattern.0.iter().any(|(value, _)| value.is_some()))
    }
}

/// The beats a pattern goes over, each voice of a track by itself: the selected ones, or
/// the cursor's bar.
fn pattern_beats(place: &Place<'_>) -> Vec<Vec<BeatPosition>> {
    let cursor = place.snapshot.cursor;
    let beats = if place.selection.is_some() || place.snapshot.several {
        place.snapshot.beats.clone()
    } else {
        let bar = Selection::Measures {
            anchor: cursor.measure,
            focus: cursor.measure,
            track: Some(cursor.track),
        };
        let mut beats = bar.positions(place.song);
        beats.retain(|at| at.staff == cursor.staff && at.voice == cursor.voice);
        beats
    };
    let mut voices: Vec<Vec<BeatPosition>> = Vec::new();
    for at in beats {
        let same = |voice: &&mut Vec<BeatPosition>| {
            voice.first().is_some_and(|first| {
                (first.track, first.staff, first.voice) == (at.track, at.staff, at.voice)
            })
        };
        match voices.iter_mut().find(same) {
            Some(voice) => voice.push(at),
            None => voices.push(vec![at]),
        }
    }
    voices
}

/// The signs of a pattern as its row shows them, bar by bar.
#[derive(Default)]
struct Shown {
    text: String,
    count: usize,
    bar: Option<MeasureIndex>,
}

impl Shown {
    fn add(&mut self, bar: MeasureIndex, sign: char) {
        self.count = self.count.saturating_add(1);
        if self.count > 24 {
            if self.count == 25 {
                self.text.push('\u{2026}');
            }
            return;
        }
        if self.bar.is_some_and(|before| before != bar) {
            self.text.push(' ');
        }
        self.bar = Some(bar);
        self.text.push(sign);
    }
}

/// Sets `effect` beat by beat, starting the pattern again when it runs out. A rest takes a
/// letter but gets nothing, so the hand keeps moving through it.
fn plan_pattern(effect: &str, pattern: &Pattern, place: &Place<'_>) -> Planned {
    let info = gscore_edit::find_command("set_beat_effect").ok_or("No such command")?;
    let mut commands = Vec::new();
    let mut shown = Shown::default();
    for (index, voice) in pattern_beats(place).iter().enumerate() {
        for (at, (value, sign)) in voice.iter().zip(pattern.0.iter().cycle()) {
            let rest = place
                .song
                .beat(*at)
                .is_none_or(|beat| beat.notes().next().is_none());
            if index == 0 {
                shown.add(at.measure, if rest { '\u{b7}' } else { *sign });
            }
            if rest {
                continue;
            }
            let cursor = gscore_edit::Cursor {
                track: at.track,
                staff: at.staff,
                measure: at.measure,
                voice: at.voice,
                beat: at.beat,
                string: 1,
            };
            let value = value.unwrap_or("none");
            let line = format!("{} effect={effect} value={value}", info.id);
            commands.extend(parse_line_at(&line, cursor, None).map_err(|e| e.to_string())?);
        }
    }
    if commands.is_empty() {
        return Err(format!("No notes in {}", place.bars_text()));
    }
    let name = capital(&effect.replace('_', " "));
    let beats = counted(commands.len(), "beat");
    Ok((
        format!("{name} on {beats}: {}", shown.text),
        Run::Edit(commands),
    ))
}

/// "1 beat", "8 beats".
fn counted(count: usize, what: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {what}{plural}")
}

/// A finger for each note, the notes of a chord from the lowest string up. The letters say
/// which hand: "pima" or "1234".
fn fingers(value: &str, place: &Place<'_>) -> Planned {
    let info = gscore_edit::find_command("set_note_effect").ok_or("No such command")?;
    let value = value.to_lowercase();
    let letters: Vec<char> = value.chars().filter(|c| !c.is_whitespace()).collect();
    let only = |known: &str| letters.iter().all(|c| *c == '-' || known.contains(*c));
    let hand = if only("pimac") {
        "right"
    } else if only("01234t") {
        "left"
    } else {
        return Err("p i m a c for the right hand, or 0 1 2 3 4 T for the left".to_owned());
    };
    if letters.iter().all(|letter| *letter == '-') {
        return Err("A finger for at least one note".to_owned());
    }
    let mut commands = Vec::new();
    let mut shown = Shown::default();
    for (index, voice) in pattern_beats(place).iter().enumerate() {
        let mut next = letters.iter().cycle();
        for at in voice {
            let Some(beat) = place.song.beat(*at) else {
                continue;
            };
            let mut strings: Vec<u8> = beat
                .notes()
                .filter_map(|note| note.string().ok().map(|string| string.get()))
                .collect();
            strings.sort_unstable_by(|a, b| b.cmp(a));
            for string in strings {
                let letter = next.next().copied().unwrap_or('-');
                if index == 0 {
                    shown.add(at.measure, if letter == '-' { '\u{2013}' } else { letter });
                }
                if letter == '-' {
                    continue;
                }
                let cursor = gscore_edit::Cursor {
                    track: at.track,
                    staff: at.staff,
                    measure: at.measure,
                    voice: at.voice,
                    beat: at.beat,
                    string,
                };
                let line = format!("{} effect=finger value={hand}:{letter}", info.id);
                commands.extend(parse_line_at(&line, cursor, None).map_err(|e| e.to_string())?);
            }
        }
    }
    if commands.is_empty() {
        return Err(format!("No notes in {}", place.bars_text()));
    }
    let notes = counted(commands.len(), "note");
    Ok((
        format!("{} hand on {notes}: {}", capital(hand), shown.text),
        Run::Edit(commands),
    ))
}

/// One edit command as `gscore-cli edit` takes it.
fn plan_edit(info: &'static CommandInfo, value: &str, place: &Place<'_>) -> Planned {
    match edits_at_places(info, value, place) {
        Ok(commands) => {
            let details = match commands.as_slice() {
                [command] => command.details(),
                commands => format!("{} times, {value}", commands.len()),
            };
            Ok((format!("{}: {details}", info.label), Run::Edit(commands)))
        }
        Err(ParseError::MissingParameter { parameter, .. }) => {
            Err(format!("{}: {parameter} is missing", info.label))
        }
        Err(ParseError::Syntax { token, .. }) => Err(format!("Not understood: {token}")),
        Err(error) => Err(error.to_string()),
    }
}

/// The commands of `info` with `value`: at every selected note or beat when it sets
/// something there and no place was typed, else once at the cursor.
fn edits_at_places(
    info: &'static CommandInfo,
    value: &str,
    place: &Place<'_>,
) -> Result<Vec<Command>, ParseError> {
    let line = format!("{} {value}", info.id);
    let cursor = place.snapshot.cursor;
    let has = |name: &str| info.params.iter().any(|param| param.name == name);
    let placed = value
        .split_whitespace()
        .any(|word| word.split_once('=').is_some_and(|(key, _)| is_place(key)));
    let sets = info.id.starts_with("set_") || info.id == "clear_note";
    let mut cursors = Vec::new();
    if (place.selection.is_some() || place.snapshot.several) && !placed && sets && has("beat") {
        let on = |at: &BeatPosition, string: u8| gscore_edit::Cursor {
            track: at.track,
            staff: at.staff,
            measure: at.measure,
            voice: at.voice,
            beat: at.beat,
            string,
        };
        if has("string") {
            let notes = &place.snapshot.note_targets;
            cursors.extend(notes.iter().map(|(at, string)| on(at, string.get())));
        } else {
            let beats = &place.snapshot.beats;
            cursors.extend(beats.iter().map(|at| on(at, cursor.string)));
        }
    }
    if cursors.is_empty() {
        cursors.push(cursor);
    }
    let mut commands = Vec::with_capacity(cursors.len());
    for cursor in cursors {
        commands.extend(parse_line_at(&line, cursor, place.selection)?);
    }
    // A clef goes to all the selected bars, as in its window.
    let (first, end) = place.bars();
    if !placed && first != end {
        for command in &mut commands {
            if let Command::SetClef {
                measure,
                last: last @ None,
                ..
            } = command
            {
                (*measure, *last) = (first, Some(end));
            }
        }
    }
    // Voices are cleared in the selected bars, else in the whole track, as from the menus.
    let ranged = ["from=", "track="].iter().any(|key| value.contains(key));
    if place.selection.is_none() && !ranged {
        for command in &mut commands {
            if let Command::ClearVoices { voice, .. } = command {
                *command = Command::voice_clear(place.song, cursor, None, *voice);
            }
        }
    }
    Ok(commands)
}

/// `line` as a row to run, if it can run at `place`.
pub(super) fn ready(line: &str, place: &Place<'_>) -> Option<Offer> {
    let (label, _) = plan(line, place)?.ok()?;
    Some(Offer::Ready {
        line: line.trim().to_owned(),
        label,
        detail: String::new(),
    })
}

/// Whether the cursor fills in the parameter `name` when it is left out.
fn is_place(name: &str) -> bool {
    matches!(
        name,
        "track" | "staff" | "measure" | "voice" | "beat" | "string"
    )
}

/// What a command takes, a line for each value and one for the places.
fn takes(info: &CommandInfo) -> Vec<String> {
    let mut lines = Vec::new();
    for param in info.params.iter().filter(|param| !is_place(param.name)) {
        let optional = if param.required { "" } else { " (optional)" };
        let on_note = match info.id {
            "set_note_effect" => Some(true),
            "set_beat_effect" => Some(false),
            _ => None,
        };
        let help = match on_note.filter(|_| param.name == "effect") {
            Some(on_note) => EFFECTS
                .iter()
                .filter(|effect| effect.on_note == on_note)
                .map(|effect| effect.name)
                .chain(on_note.then_some("bend"))
                .collect::<Vec<_>>()
                .join(", "),
            None => param.help.to_owned(),
        };
        lines.push(format!("{}{optional}: {help}", param.name));
    }
    let places: Vec<&str> = info
        .params
        .iter()
        .map(|param| param.name)
        .filter(|name| is_place(name))
        .collect();
    if let Some(first) = places.first() {
        lines.push(format!(
            "{}: from the cursor, or typed as {first}=1",
            places.join(", ")
        ));
    }
    lines
}

/// A command of the catalogue: a row the search can find.
pub(super) struct Entry {
    pub(super) offer: Offer,
    pub(super) group: &'static str,
    /// Its other names, separated by ", ", and words that find it.
    pub(super) words: String,
    pub(super) sign: Option<Sign>,
    /// An edit command by its id, which stands behind the others.
    pub(super) by_id: bool,
    /// Without a selection it works on the cursor's bar, not on one note.
    pub(super) on_bar: bool,
}

/// Every command with a value: the short ones, the effects, and the edit commands by id.
pub(super) fn catalogue() -> Vec<Entry> {
    let mut entries = Vec::new();
    for short in SHORTS {
        let first = first_name(short);
        entries.push(Entry {
            offer: Offer::Start {
                text: format!("{first} "),
                label: format!("{}\u{2026}", short.label),
                example: short.example.to_owned(),
            },
            group: short.group,
            words: format!("{}, {}", short.names.join(", "), short.words),
            sign: Some(short.sign),
            by_id: false,
            on_bar: matches!(first, "fingers" | "frets" | "transpose"),
        });
    }
    for effect in EFFECTS {
        // One that is only on or off is its action's row; "ghost off" can still be typed.
        let switch = effect
            .values
            .iter()
            .all(|value| matches!(*value, "on" | "off"));
        if switch && effect_action(effect.name).is_some() {
            continue;
        }
        let shown = effect.name.replace('_', " ");
        let examples: Vec<&str> = effect.values.iter().take(3).copied().collect();
        let sign = effect_action(effect.name)
            .and_then(super::edit_effects::fx_item)
            .map(|item| Sign::Face(item.face));
        entries.push(Entry {
            offer: Offer::Start {
                text: format!("{shown} "),
                label: format!("{}\u{2026}", capital(&shown)),
                example: examples.join(", ").replace('_', " "),
            },
            group: effect_group(effect),
            words: format!("set {shown}, {}", effect_words(effect.name)),
            sign,
            by_id: false,
            on_bar: false,
        });
    }
    for info in COMMANDS {
        if NOT_TYPED.contains(&info.id) {
            continue;
        }
        // One that needs nothing more runs at once.
        let offer = if next_param(info, "").is_none() && info.id != "batch" {
            Offer::Ready {
                line: info.id.to_owned(),
                label: info.label.to_owned(),
                detail: info.id.to_owned(),
            }
        } else {
            Offer::Start {
                text: format!("{} ", info.id),
                label: format!("{}\u{2026}", info.label),
                example: info.id.to_owned(),
            }
        };
        entries.push(Entry {
            offer,
            group: "Command",
            words: info.id.replace('_', " "),
            sign: None,
            by_id: true,
            on_bar: false,
        });
    }
    entries
}

/// Other words that find an effect.
fn effect_words(name: &str) -> &'static str {
    match name {
        "brush_stroke" => "strum, strumming pattern",
        "pick_stroke" => "pickstroke, picking pattern",
        "arpeggio" => "pattern",
        "slap" => "slap pop, pattern",
        "barre" => "bar chord",
        "golpe" => "tap body, flamenco",
        "highlight" => "color, mark, marker",
        "rasgueado" => "rasguado, flamenco, strum, roll",
        "ornament" => "mordent, turn, gruppetto, pralltriller",
        "accidental" => "enharmonic, respell",
        "slashed" => "rhythm slash",
        "stem" => "stem direction",
        "beam" => "beaming, break beam",
        "wah" => "wah-wah, wahwah, pedal, pattern",
        _ => "",
    }
}

fn effect_group(effect: &Effect) -> &'static str {
    if effect.on_note {
        "Note effect"
    } else {
        "Beat effect"
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// The action whose tile shows the effect `name`.
fn effect_action(name: &str) -> Option<gscore_edit::ActionId> {
    use gscore_edit::ActionId;
    Some(match name {
        "hammer" => ActionId::ToggleHammer,
        "slide" => ActionId::ToggleShiftSlide,
        "harmonic" => ActionId::ToggleNaturalHarmonic,
        "ghost" => ActionId::ToggleGhostNote,
        "accent" => ActionId::ToggleAccent,
        "palm_mute" => ActionId::TogglePalmMute,
        "let_ring" => ActionId::ToggleLetRing,
        "staccato" => ActionId::ToggleStaccato,
        "trill" => ActionId::ToggleTrill,
        "tremolo_picking" => ActionId::ToggleTremoloPicking,
        "left_hand_tap" => ActionId::ToggleLeftHandTap,
        "string_number" => ActionId::ToggleStringNumber,
        "vibrato" => ActionId::ToggleVibrato,
        "grace" => ActionId::GraceNote,
        "finger" => ActionId::EditLeftFinger,
        "pick_stroke" => ActionId::TogglePickDown,
        "brush_stroke" => ActionId::ToggleBrushDown,
        "arpeggio" => ActionId::ToggleArpeggioDown,
        "slap" => ActionId::ToggleSlapping,
        "fade_in" => ActionId::ToggleFadeIn,
        "fade_out" => ActionId::ToggleFadeOut,
        "volume_swell" => ActionId::ToggleVolumeSwell,
        "whammy" => ActionId::ToggleWhammy,
        "dead_slapped" => ActionId::ToggleDeadSlapped,
        "rasgueado" => ActionId::ToggleRasgueado,
        "wah" => ActionId::ToggleWahOpen,
        "barre" => ActionId::EditBarre,
        "golpe" => ActionId::ToggleGolpeFinger,
        "slashed" => ActionId::ToggleSlashed,
        "timer" => ActionId::ToggleTimer,
        "highlight" => ActionId::HighlightYellow,
        "accidental" => ActionId::ChangeAccidental,
        "stem" => ActionId::ToggleStemUp,
        "beam" => ActionId::ToggleBeamJoin,
        "ornament" => ActionId::ToggleUpperMordent,
        "octave" => ActionId::ToggleOttava,
        "hairpin" => ActionId::ToggleCrescendo,
        "legato" => ActionId::ToggleLegato,
        _ => return None,
    })
}

/// What a line typed in full does.
pub(super) struct Typed {
    /// The row to run, or why it does not work.
    pub(super) offer: Option<Offer>,
    /// What the command takes, while it lacks something.
    pub(super) help: Vec<String>,
    /// The windows that do more than the command.
    pub(super) editors: &'static [(&'static str, Editor)],
}

/// `line` as a command with its values; nothing for a name alone or a search.
pub(super) fn typed(line: &str, place: &Place<'_>) -> Typed {
    let line = &spelled_out(line);
    let (name, value) = split(line);
    let offer = match plan(line, place) {
        Some(Ok(_)) => ready(line, place),
        Some(Err(problem)) if !value.is_empty() => Some(Offer::Problem(problem)),
        Some(Err(_)) | None => None,
    };
    if offer.is_none() {
        return Typed {
            offer,
            help: Vec::new(),
            editors: &[],
        };
    }
    let known = named(line, 2, effect)
        .map(|(effect, _)| (effect.name, None))
        .or_else(|| named(line, 2, long).map(|(info, _)| (info.id, Some(info))))
        .or_else(|| short(&name).map(|short| (first_name(short), None)))
        .or_else(|| effect(&name).map(|effect| (effect.name, None)))
        .or_else(|| long(&name).map(|info| (info.id, Some(info))));
    let info = known.and_then(|(_, info)| info);
    Typed {
        help: match &offer {
            Some(Offer::Problem(_)) => info.map(takes).unwrap_or_default(),
            _ => Vec::new(),
        },
        editors: known.map_or(&[], |(name, _)| editors(name)),
        offer,
    }
}

fn first_name(short: &Short) -> &'static str {
    short.names.first().copied().unwrap_or_default()
}

/// The next value `info` needs besides those `given` by name. Places come from the cursor,
/// and a range from the selection.
fn next_param(info: &'static CommandInfo, given: &str) -> Option<&'static gscore_edit::ParamInfo> {
    let has = |key: &str| {
        given
            .split_whitespace()
            .any(|word| word.split_once('=').is_some_and(|(name, _)| name == key))
    };
    let ranged = is_ranged(info);
    info.params.iter().find(|param| {
        param.required
            && !is_place(param.name)
            && !has(param.name)
            && !(ranged && matches!(param.name, "from" | "to"))
    })
}

/// Whether `info` works on a range of notes, which the selection gives.
fn is_ranged(info: &CommandInfo) -> bool {
    info.params.iter().any(|param| param.name == "from_beat")
}

/// A command that was chosen and asks for its value.
pub(super) struct Step {
    /// What the command does.
    pub(super) title: String,
    /// What to type.
    pub(super) ask: String,
    pub(super) offers: Vec<Offer>,
    /// The windows that do more than the command.
    pub(super) editors: &'static [(&'static str, Editor)],
}

/// What the command that `line` starts ("bend ", or "set_fret " with the values it already
/// has) asks for next, with `typed` in the field: what is typed first, then the values to
/// choose from that match it.
pub(super) fn step(line: &str, typed: &str, place: &Place<'_>) -> Step {
    let (name, given) = split(line);
    let typed = typed.trim();
    let (title, ask, before, values, windows) = if let Some((effect, _)) = named(line, 1, effect) {
        (
            format!(
                "{}: {}",
                effect_group(effect),
                capital(&effect.name.replace('_', " "))
            ),
            effect_ask(effect),
            line.to_owned(),
            effect
                .values
                .iter()
                .map(|&value| value.to_owned())
                .collect(),
            editors(effect.name),
        )
    } else if let Some(short) = short(&name) {
        let mut values = own_values(&name, place);
        values.extend(short.values.iter().map(|&value| value.to_owned()));
        (
            format!("{}: {}", short.group, short.label),
            short.ask.to_owned(),
            line.to_owned(),
            values,
            editors(first_name(short)),
        )
    } else if let Some(info) = long(&name) {
        return edit_step(info, line, given, typed, place);
    } else {
        (
            String::new(),
            String::new(),
            line.to_owned(),
            Vec::new(),
            editors(""),
        )
    };
    let mut offers = Vec::new();
    if !typed.is_empty() {
        offers.extend(ready(&format!("{before}{typed}"), place));
    }
    let mut problem = None;
    for value in values.iter().filter(|value| matches(value, typed)) {
        // The value stands on the left, what it does on the right.
        match plan(&format!("{before}{value}"), place) {
            Some(Ok((label, _))) => offers.push(Offer::Ready {
                line: format!("{before}{value}"),
                label: value.replace('_', " "),
                detail: label,
            }),
            Some(Err(error)) => problem = Some(error),
            None => {}
        }
    }
    if offers.is_empty() {
        if !typed.is_empty()
            && let Some(Err(error)) = plan(&format!("{before}{typed}"), place)
        {
            problem = Some(error);
        }
        offers.extend(problem.map(Offer::Problem));
    }
    Step {
        title,
        ask,
        offers,
        editors: windows,
    }
}

/// Whether `value` is one to show for what is typed (not the typed value itself, which has
/// its own row).
fn matches(value: &str, typed: &str) -> bool {
    let (value, typed) = (value.to_lowercase(), typed.to_lowercase());
    value != typed && value.replace('_', " ").contains(&typed.replace('_', " "))
}

fn effect_ask(effect: &Effect) -> String {
    match effect.name {
        "grace" => "Fret:fast, normal or slow:before or on (the beat)".to_owned(),
        "whammy" => {
            "A shape and how many steps, such as dive 1; or points as position:quarter tones"
                .to_owned()
        }
        "trill" => "On, off, or the fret:note length".to_owned(),
        "finger" => "The hand:finger".to_owned(),
        "barre" => "The fret, with \"half\" behind it for a half barre".to_owned(),
        "pick_stroke" | "brush_stroke" | "arpeggio" => {
            "Down, up, or a pattern over the beats: d down, u up, - none, such as d-du -udu"
                .to_owned()
        }
        "slap" => "Choose one, or a pattern: s slap, p pop, t tap, - none, such as ssp-".to_owned(),
        "wah" => "Open, closed, or a pattern: o open, c closed, - none, such as oc-c".to_owned(),
        _ => "Choose a value".to_owned(),
    }
}

/// The values a short command takes from the song: its sections, its tracks, the keys.
fn own_values(name: &str, place: &Place<'_>) -> Vec<String> {
    match name {
        "bar" => {
            let mut titles: Vec<String> = Vec::new();
            for bar in 0..place.song.measure_count() {
                if let Some(section) = place.song.section(MeasureIndex::new(bar))
                    && !section.title.trim().is_empty()
                    && !titles.contains(&section.title)
                {
                    titles.push(section.title);
                }
            }
            titles
        }
        "track" => place
            .song
            .tracks()
            .map(|track| track.name().to_owned())
            .collect(),
        "key" => KEYS
            .iter()
            .flat_map(|(_, major, minor)| [(*major).to_owned(), (*minor).to_owned()])
            .collect(),
        // What is played there first.
        "chord" => place.snapshot.held.name.clone().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Words the edit commands take as values. A command offers those it accepts.
const WORDS: &[&str] = &[
    "on",
    "off",
    "ppp",
    "pp",
    "p",
    "mp",
    "mf",
    "f",
    "ff",
    "fff",
    "treble",
    "bass",
    "alto",
    "tenor",
    "1/1",
    "1/2",
    "1/4",
    "1/8",
    "1/16",
    "1/32",
    "1/64",
    "eighth",
    "sixteenth",
    "dotted_eighth",
    "dotted_sixteenth",
    "scottish_eighth",
    "scottish_sixteenth",
    "very_short",
    "short",
    "medium",
    "long",
    "very_long",
    "simple",
    "first_of_double",
    "second_of_double",
    "line",
    "page",
    "title",
    "subtitle",
    "artist",
    "album",
    "lyricist",
    "composer",
    "copyright",
    "tab_author",
    "instructions",
    "notes",
    "none",
];

/// Asks for the next value `info` needs; the values so far stand in `line` by name.
fn edit_step(
    info: &'static CommandInfo,
    line: &str,
    given: &str,
    typed: &str,
    place: &Place<'_>,
) -> Step {
    let ranged = is_ranged(info);
    let windows = editors(info.id);
    let title = info.label.to_owned();
    let Some(next) = next_param(info, given) else {
        // Only text or places are left to type ("batch", which has no parameters).
        let offers = match plan(&format!("{line}{typed}"), place) {
            Some(Ok(_)) => ready(&format!("{line}{typed}"), place)
                .into_iter()
                .collect(),
            Some(Err(problem)) => vec![Offer::Problem(problem)],
            None => Vec::new(),
        };
        return Step {
            title,
            ask: info.help.to_owned(),
            offers,
            editors: windows,
        };
    };
    let on_note = match info.id {
        "set_note_effect" => Some(true),
        "set_beat_effect" => Some(false),
        _ => None,
    };
    if let Some(on_note) = on_note {
        // Each effect asks for its own values.
        let mut offers: Vec<Offer> = EFFECTS
            .iter()
            .filter(|effect| effect.on_note == on_note)
            .map(|effect| (effect.name, effect.values.join(", ")))
            .chain(on_note.then(|| ("bend", "full, 1/2, 1/4".to_owned())))
            .filter(|(name, _)| name.replace('_', " ").contains(&typed.to_lowercase()))
            .map(|(name, example)| Offer::Start {
                text: format!("{} ", name.replace('_', " ")),
                label: name.replace('_', " "),
                example,
            })
            .collect();
        if offers.is_empty() {
            offers.push(Offer::Problem("No such effect".to_owned()));
        }
        return Step {
            title,
            ask: "Choose an effect".to_owned(),
            offers,
            editors: windows,
        };
    }
    let known = |word: &str| {
        word.split_once('=')
            .is_some_and(|(key, _)| info.params.iter().any(|param| param.name == key))
    };
    // What the line becomes with `value`: ready, or on to the next value.
    let with = |value: &str| -> Result<Offer, String> {
        let bare = value.split_whitespace().next().is_some_and(known)
            || (next.name == "numerator" && value.contains('/'));
        let full = if bare {
            format!("{line}{value}")
        } else {
            format!("{line}{}={value}", next.name)
        };
        let rest = full.strip_prefix(info.id).unwrap_or_default();
        match edits_at_places(info, rest, place) {
            Ok(_) => ready(&full, place).ok_or_else(String::new),
            Err(ParseError::MissingParameter { parameter, .. }) if parameter != next.name => {
                Ok(Offer::Start {
                    text: format!("{full} "),
                    label: format!("{} {value}", next.name),
                    example: format!("then {parameter}"),
                })
            }
            Err(ParseError::BadValue {
                value, expected, ..
            }) => Err(format!("{value} does not fit: {expected}")),
            Err(error) => Err(error.to_string()),
        }
    };
    let mut offers = Vec::new();
    let mut problem = None;
    if !typed.is_empty() {
        match with(typed) {
            Ok(offer) => offers.push(offer),
            Err(error) => problem = Some(error),
        }
    }
    // A free text takes any word: nothing to choose from.
    if with("zq").is_err() {
        for word in WORDS.iter().filter(|word| matches(word, typed)) {
            let shown = word.replace('_', " ");
            offers.extend(with(word).ok().map(|offer| match offer {
                Offer::Ready { line, .. } => Offer::Ready {
                    line,
                    label: shown,
                    detail: String::new(),
                },
                Offer::Start { text, example, .. } => Offer::Start {
                    text,
                    label: shown,
                    example,
                },
                problem => problem,
            }));
        }
    }
    if offers.is_empty() {
        offers.extend(problem.map(Offer::Problem));
    }
    let optional: Vec<String> = info
        .params
        .iter()
        .filter(|param| {
            (!param.required && !is_place(param.name))
                || (ranged && matches!(param.name, "from" | "to"))
        })
        .map(|param| format!("{}=", param.name))
        .collect();
    let mut ask = format!("{}: {}", next.name, next.help);
    if !optional.is_empty() {
        ask.push_str(&format!(" (also: {})", optional.join(" ")));
    }
    Step {
        title,
        ask,
        offers,
        editors: windows,
    }
}

/// A bar's number that exists in the song, as an index.
fn bar_index(value: &str, place: &Place<'_>) -> Result<usize, String> {
    let count = place.song.measure_count();
    value
        .trim()
        .parse::<usize>()
        .ok()
        .and_then(|bar| bar.checked_sub(1))
        .filter(|&bar| bar < count)
        .ok_or_else(|| format!("The song has bars 1 to {count}"))
}

fn go_to_bar(value: &str, place: &Place<'_>) -> Planned {
    if value.starts_with(|c: char| c.is_ascii_digit()) {
        let bar = bar_index(value, place)?;
        return Ok((format!("Go to bar {}", number(bar)), Run::Bar(bar)));
    }
    // The next section of that name after the cursor's bar, else the first.
    let wanted = value.to_lowercase();
    let found: Vec<(usize, String)> = (0..place.song.measure_count())
        .filter_map(|bar| {
            let title = place.song.section(MeasureIndex::new(bar))?.title;
            title
                .to_lowercase()
                .contains(&wanted)
                .then_some((bar, title))
        })
        .collect();
    let here = place.snapshot.cursor.measure.get();
    let (bar, title) = found
        .iter()
        .find(|(bar, _)| *bar > here)
        .or_else(|| found.first())
        .ok_or_else(|| format!("No section is called \u{201c}{value}\u{201d}"))?;
    Ok((
        format!("Go to {title} (bar {})", number(*bar)),
        Run::Bar(*bar),
    ))
}

fn go_to_track(value: &str, place: &Place<'_>) -> Planned {
    let tracks = place.song.tracks();
    let count = tracks.len();
    let index = match value.parse::<usize>() {
        Ok(track) => track
            .checked_sub(1)
            .filter(|&track| track < count)
            .ok_or_else(|| format!("The song has tracks 1 to {count}"))?,
        Err(_) => {
            let wanted = value.to_lowercase();
            tracks
                .into_iter()
                .position(|track| track.name().to_lowercase().contains(&wanted))
                .ok_or_else(|| format!("No track is called \u{201c}{value}\u{201d}"))?
        }
    };
    let name = place
        .song
        .track(gscore_model::TrackIndex::new(index))
        .map_or_else(String::new, |track| track.name().to_owned());
    Ok((
        format!("Go to track {} ({name})", number(index)),
        Run::Track(index),
    ))
}

fn select_bars(value: &str, place: &Place<'_>) -> Planned {
    let (first, last) = value
        .split_once(['-', '\u{2013}', ' '])
        .unwrap_or((value, value));
    let first = bar_index(first, place)?;
    let last = bar_index(last, place)?;
    let (first, last) = (first.min(last), first.max(last));
    Ok((
        format!("Select bars {} to {}", number(first), number(last)),
        Run::Bars(first, last),
    ))
}

fn is_off(value: &str) -> bool {
    matches!(value.to_lowercase().as_str(), "off" | "none" | "0")
}

/// Moves the selection, or the cursor's bar, by semitones or by an interval in the key.
fn transpose(value: &str, place: &Place<'_>) -> Planned {
    let by = interval(value).ok_or("Semitones such as 3 or -2, or third up, fifth down")?;
    let here = place.snapshot.cursor;
    let range = place.selection.unwrap_or(Selection::Measures {
        anchor: here.measure,
        focus: here.measure,
        track: Some(here.track),
    });
    let command = Command::TransposePassage {
        range,
        by,
        parts: gscore_model::PassageParts::Both,
    };
    let text = super::transpose::by_text(by);
    let bars = place.bars_text();
    match command.apply(&mut place.song.clone()) {
        Ok(_) => Ok((format!("Move {bars} {text}"), Run::Edit(vec![command]))),
        Err(error) => Err(error.to_string()),
    }
}

/// A distance as it is typed: `3`, `-2`, `+1 semitones`, `third up`, `down a fifth`.
fn interval(text: &str) -> Option<gscore_model::TransposeBy> {
    use gscore_model::TransposeBy;
    let text = text.to_lowercase();
    let (mut down, mut steps, mut semitones) = (false, None, None);
    for word in text.split_whitespace() {
        let mut names = (1..).zip(super::transpose::SCALE_INTERVALS);
        if let Some((own, _)) =
            names.find(|(_, name)| name.rsplit(' ').next() == Some(word.trim_end_matches('s')))
        {
            steps = Some(own);
        } else if let Ok(number) = word.replace('\u{2212}', "-").parse::<i32>() {
            semitones = Some(number);
        } else {
            match word {
                "down" | "lower" => down = true,
                "up" | "higher" | "a" | "an" | "semitone" | "semitones" => {}
                _ => return None,
            }
        }
    }
    let signed = |own: i32| if down { own.saturating_neg() } else { own };
    let by = match (steps, semitones) {
        (Some(steps), None) => TransposeBy::Steps(signed(steps)),
        (None, Some(semitones)) => TransposeBy::Semitones(signed(semitones)),
        _ => return None,
    };
    by.is_valid().then_some(by)
}

/// Refingers the selection, or the cursor's bar, into the frets given, on the strings given.
fn frets(value: &str, place: &Place<'_>) -> Planned {
    let (value, strings) = value.split_once("string").unwrap_or((value, ""));
    let strings = strings.trim_start_matches('s').trim();
    let Some(strings) = string_numbers(strings) else {
        return Err("The strings to play on, such as 1-2 or 3,4".to_owned());
    };
    let ends = value.split_once(['-', '\u{2013}']);
    let fret = |text: &str| text.trim().parse::<u8>().ok().filter(|fret| *fret <= 36);
    let ends = ends.and_then(|(low, high)| fret(low).zip(fret(high)));
    let Some(frets) = ends.filter(|(low, high)| low <= high) else {
        return Err("The lowest and the highest fret, such as 5-9".to_owned());
    };
    let (low, high) = frets;
    let here = place.snapshot.cursor;
    let range = place.selection.unwrap_or(Selection::Measures {
        anchor: here.measure,
        focus: here.measure,
        track: Some(here.track),
    });
    let filter = gscore_edit::NoteFilter::default();
    let area = gscore_model::NeckArea { frets, strings };
    let found = gscore_edit::refingering(place.song, range, &filter, &area);
    let bars = place.bars_text();
    if found.moved().is_empty() {
        return Err(format!(
            "No note of {bars} can be nearer to frets {low}-{high}"
        ));
    }
    let notes = counted(found.moved().len(), "note");
    Ok((
        format!("Play {bars} in frets {low}\u{2013}{high}: {notes} on another string"),
        Run::Edit(vec![Command::Refinger {
            range,
            filter,
            area,
        }]),
    ))
}

/// Strings such as `1-2` or `3,4`; none for an empty text.
fn string_numbers(text: &str) -> Option<Vec<StringNumber>> {
    let number = |text: &str| text.trim().parse::<u8>().ok().filter(|own| *own <= 12);
    let mut strings = Vec::new();
    for part in text.split(',').filter(|_| !text.is_empty()) {
        let (from, to) = part.split_once(['-', '\u{2013}']).unwrap_or((part, part));
        let (from, to) = (number(from)?, number(to)?);
        for string in from.min(to)..=from.max(to) {
            strings.push(StringNumber::new(string).ok()?);
        }
    }
    Some(strings)
}

/// Repeat signs around the selected bars (or the cursor's), played `value` times.
fn repeat(value: &str, place: &Place<'_>) -> Planned {
    let off = is_off(value);
    let times = value.trim_start_matches('x').parse::<u8>().ok();
    // The file counts the jumps back: played ten times is nine of them.
    let jumps = times.and_then(|times| times.checked_sub(1));
    if !off && !jumps.is_some_and(|jumps| (1..=99).contains(&jumps)) {
        return Err("How many times it is played: 2 to 100, or off".to_owned());
    }
    let (first, last) = place.bars();
    let own = |bar: MeasureIndex| place.song.repeat(bar).unwrap_or_default();
    let end = if off { None } else { jumps };
    let commands = if first == last {
        vec![Command::SetRepeat {
            measure: first,
            repeat: Repeat {
                start: !off,
                end_repeats: end,
                ..own(first)
            },
        }]
    } else {
        vec![
            Command::SetRepeat {
                measure: first,
                repeat: Repeat {
                    start: !off,
                    ..own(first)
                },
            },
            Command::SetRepeat {
                measure: last,
                repeat: Repeat {
                    end_repeats: end,
                    ..own(last)
                },
            },
        ]
    };
    let bars = place.bars_text();
    let label = if off {
        format!("Remove the repeat signs of {bars}")
    } else {
        format!("Play {bars} {} times (repeat signs)", times.unwrap_or(0))
    };
    Ok((label, Run::Edit(commands)))
}

/// How far a bend goes, in quarter tones: "full" is a whole step, as the score writes it,
/// "1/4" (or 0.25) a quarter of one.
fn bend_reach(value: &str) -> Option<i16> {
    let value = value.to_lowercase().replace(',', ".");
    if value == "full" {
        return Some(4);
    }
    let mut steps = 0.0_f32;
    for part in value.split_whitespace() {
        steps += match part.split_once('/') {
            Some((over, under)) => {
                let (over, under): (f32, f32) = (over.parse().ok()?, under.parse().ok()?);
                if under <= 0.0 {
                    return None;
                }
                over / under
            }
            None if part == "full" => 1.0,
            None => part.parse().ok()?,
        };
    }
    let quarters = steps * 4.0;
    // Three whole steps, the most a bend can be drawn with in the editor.
    (1..=12_i16).find(|&whole| (f32::from(whole) - quarters).abs() < 0.01)
}

fn bend(value: &str, place: &Place<'_>) -> Planned {
    // A whole shape, as the edit command takes it: "up:0:0,6:4,12:0".
    if value.contains(':') {
        let info = gscore_edit::find_command("set_note_effect").ok_or("No such command")?;
        return plan_edit(info, &format!("effect=bend value={value}"), place);
    }
    let targets = &place.snapshot.note_targets;
    if targets.is_empty() {
        return Err("Put the cursor on a note first".to_owned());
    }
    let notes = place.notes_text();
    // "bend release" goes up and back, as one would say it.
    let named = match value.to_lowercase().split_once("release") {
        Some(("", amount)) => match amount.trim().strip_prefix("only") {
            Some(amount) => shape(ShapeTarget::Bend, &format!("release {amount}")),
            None => shape(ShapeTarget::Bend, &format!("bend/release {amount}")),
        },
        _ => shape(ShapeTarget::Bend, value),
    };
    let (label, bent) = if is_off(value) {
        (format!("Remove the bend of {notes}"), None)
    } else if let Some((name, kind, points)) = named {
        let reach = points.iter().map(|point| point.value).max().unwrap_or(0);
        let bent = BendShape::new(kind, points).map_err(|error| error.to_string())?;
        let reach = reach_text(reach.into());
        (format!("{name} of {notes} by {reach}"), Some(bent))
    } else {
        let reach = bend_reach(value).ok_or(
            "Steps of 1/4: 1/4 (0.25), 1/2, full \u{2026} 3, a shape such as prebend 1/2, or off",
        )?;
        let bent = BendShape::up(reach).map_err(|error| error.to_string())?;
        (format!("Bend {notes} by {}", reach_text(reach)), Some(bent))
    };
    let held = place.snapshot.held_bend.is_some();
    let commands = targets
        .iter()
        .map(|&(at, string)| bend_command(at, string, bent.clone(), held))
        .collect();
    Ok((label, Run::Edit(commands)))
}

/// Sets how many notes of the selected beats stand in the time of how many; each beat keeps
/// its written length.
fn tuplet(value: &str, place: &Place<'_>) -> Planned {
    const ASK: &str = "Notes in the time of, such as 3:2 or 5:4 (up to 32), or off";
    let (label, chosen) = if is_off(value) {
        ("No tuplet".to_owned(), None)
    } else {
        let number = |text: &str| {
            let number = text.trim().parse::<u8>().ok();
            number.filter(|number| (1..=tuplet_dialog::MAX).contains(number))
        };
        let (enters, times) = match value.split_once(':') {
            Some((enters, times)) => number(enters).zip(number(times)),
            None => {
                number(value).and_then(|enters| Some((enters, tuplet_dialog::usual_times(enters)?)))
            }
        }
        .filter(|(enters, times)| enters != times)
        .ok_or(ASK)?;
        let label = format!("Tuplet {enters}:{times}");
        (label, Some((enters, times)))
    };
    let beats = place.snapshot.beats.iter();
    let lengths = beats.zip(&place.snapshot.beat_values);
    let commands: Vec<Command> = lengths
        .filter_map(|(at, length)| {
            let length = (*length)?;
            let duration =
                gscore_model::NoteValue::new(length.value(), length.dots(), chosen).ok()?;
            Some(Command::SetDuration { at: *at, duration })
        })
        .collect();
    if commands.is_empty() {
        return Err("Put the cursor on a note or a rest first".to_owned());
    }
    let beats = counted(commands.len(), "beat");
    Ok((format!("{label} on {beats}"), Run::Edit(commands)))
}

/// The amount as the score writes it.
fn reach_text(reach: i16) -> String {
    let (whole, rest) = (reach.div_euclid(4), reach.rem_euclid(4));
    let part = match rest {
        1 => "1/4",
        2 => "1/2",
        3 => "3/4",
        _ => "",
    };
    match (whole, part) {
        (1, "") => "a whole step (full)".to_owned(),
        (0, part) => format!("{part} step"),
        (whole, "") => format!("{whole} steps"),
        (whole, part) => format!("{whole} {part} steps"),
    }
}

fn bend_command(
    at: BeatPosition,
    string: StringNumber,
    shape: Option<BendShape>,
    held: bool,
) -> Command {
    if held {
        Command::SetHeldBend { at, string, shape }
    } else {
        Command::SetNoteEffect {
            at,
            string,
            effect: NoteEffect::Bend(shape),
        }
    }
}

fn fret(value: &str, place: &Place<'_>) -> Planned {
    let fret = value
        .parse::<u8>()
        .ok()
        .and_then(|fret| Fret::new(fret).ok())
        .ok_or("A fret from 0 up")?;
    let cursors = &place.snapshot.cursors;
    let commands: Result<Vec<_>, String> = cursors
        .iter()
        .map(|cursor| {
            Ok(Command::SetFret {
                at: cursor.position(),
                string: StringNumber::new(cursor.string).map_err(|error| error.to_string())?,
                fret,
            })
        })
        .collect();
    let on = if place.snapshot.several {
        format!("at {} cursors", cursors.len())
    } else {
        format!("on string {}", place.snapshot.cursor.string)
    };
    Ok((format!("Fret {} {on}", fret.get()), Run::Edit(commands?)))
}

/// Puts a chord's diagram over the beat, and its notes on the beat when it has none.
fn chord(value: &str, place: &Place<'_>) -> Planned {
    let (name, nth) = match value.trim().rsplit_once(' ') {
        Some((name, nth)) if nth.parse::<usize>().is_ok() => (name, nth.parse().unwrap_or(1)),
        _ => (value, 1_usize),
    };
    let chord = ChordNotes::parse(name).ok_or("A chord, such as Am7, C/E or G7(b9,b13)")?;
    let snapshot = place.snapshot;
    if snapshot.open_strings.is_empty() {
        return Err("This track has no strings".to_owned());
    }
    if snapshot.beats.is_empty() {
        return Err("Put the cursor on a beat first".to_owned());
    }
    let mut shapes = gscore_model::chord_shapes(
        &chord,
        &gscore_model::ShapeFilter::default(),
        &snapshot.open_strings,
        snapshot.last_fret,
    );
    // The chord played there, by its own name, is the shape it is played with.
    let held = &snapshot.held;
    if held.name.as_deref().and_then(ChordNotes::parse) == Some(chord) {
        shapes.retain(|shape| *shape != held.shape);
        shapes.insert(0, held.shape.clone());
    }
    let Some(shape) = nth.checked_sub(1).and_then(|index| shapes.get(index)) else {
        return Err(match shapes.len() {
            0 => format!("No hand can play {} on this tuning", chord.name()),
            count => format!("{} has {count} shapes here", chord.name()),
        });
    };
    let at = snapshot.held.at;
    let empty = snapshot.held.beat.iter().all(|fret| *fret < 0);
    let mut commands = Vec::new();
    if empty {
        commands.extend(chord_editor::notes(at, &snapshot.held.beat, shape));
    }
    // In the symbols it was asked for in.
    let jazz = name.contains(['-', '^', '\u{394}', '\u{2206}', '\u{f8}', '\u{b0}', '+']);
    let written = if jazz {
        gscore_model::jazz_chord_name(&chord.name())
    } else {
        chord.name()
    };
    let diagram = Some(gscore_model::ChordDiagram::of_shape(&written, shape));
    commands.push(Command::SetChordDiagram { at, diagram });
    let what = if empty {
        "with its notes"
    } else {
        "over the beat"
    };
    Ok((
        format!("{written} as {}, {what}", chord_editor::text(shape)),
        Run::Edit(commands),
    ))
}

fn tempo(value: &str, place: &Place<'_>) -> Planned {
    let tempo = value
        .parse::<u32>()
        .ok()
        .filter(|tempo| (1..=MAX_TEMPO).contains(tempo))
        .ok_or_else(|| format!("A tempo from 1 to {MAX_TEMPO}"))?;
    let (measure, _) = place.bars();
    Ok((
        format!("Tempo {tempo} from bar {}", number(measure.get())),
        Run::Edit(vec![Command::SetMeasureTempo { measure, tempo }]),
    ))
}

fn time(value: &str, place: &Place<'_>) -> Planned {
    let (numerator, denominator) = value
        .split_once('/')
        .and_then(|(over, under)| {
            let (over, under): (u8, u8) = (over.trim().parse().ok()?, under.trim().parse().ok()?);
            Some((over, under))
        })
        .filter(|&(over, under)| {
            (1..=32).contains(&over) && matches!(under, 1 | 2 | 4 | 8 | 16 | 32)
        })
        .ok_or("A time signature such as 4/4 or 7/8")?;
    let (measure, _) = place.bars();
    Ok((
        format!(
            "Time signature {numerator}/{denominator} from bar {}",
            number(measure.get())
        ),
        Run::Edit(vec![Command::SetTimeSignature {
            measure,
            numerator,
            denominator: denominator.into(),
        }]),
    ))
}

/// The major and minor keys by their signature, from seven flats to seven sharps.
const KEYS: [(i8, &str, &str); 15] = [
    (-7, "Cb", "Abm"),
    (-6, "Gb", "Ebm"),
    (-5, "Db", "Bbm"),
    (-4, "Ab", "Fm"),
    (-3, "Eb", "Cm"),
    (-2, "Bb", "Gm"),
    (-1, "F", "Dm"),
    (0, "C", "Am"),
    (1, "G", "Em"),
    (2, "D", "Bm"),
    (3, "A", "F#m"),
    (4, "E", "C#m"),
    (5, "B", "G#m"),
    (6, "F#", "D#m"),
    (7, "C#", "A#m"),
];

/// The key `text` names ("Em", "G maj", "F# minor"): its signature, whether it is minor, and
/// its name.
fn key_of(text: &str) -> Option<(i8, bool, String)> {
    let mut wanted: String = text.split_whitespace().collect::<String>().to_lowercase();
    for (word, short) in [("major", ""), ("minor", "m"), ("maj", ""), ("min", "m")] {
        if let Some(root) = wanted.strip_suffix(word) {
            wanted = format!("{root}{short}");
        }
    }
    KEYS.iter().find_map(|&(key, major, minor)| {
        if major.to_lowercase() == wanted {
            Some((key, false, format!("{major} major")))
        } else if minor.to_lowercase() == wanted {
            let root = minor.trim_end_matches('m');
            Some((key, true, format!("{root} minor")))
        } else {
            None
        }
    })
}

fn key(value: &str, place: &Place<'_>) -> Planned {
    let (key, minor, name) = key_of(value).ok_or("A key such as C, Em, F#m or Bb")?;
    let (measure, _) = place.bars();
    Ok((
        format!("Key of {name} from bar {}", number(measure.get())),
        Run::Edit(vec![Command::SetKeySignature {
            measure,
            key,
            minor,
        }]),
    ))
}

fn section(value: &str, place: &Place<'_>) -> Planned {
    let (measure, _) = place.bars();
    let color: TrackColor = place
        .song
        .section(measure)
        .map_or(gscore_model::Section::DEFAULT_COLOR, |section| {
            section.color
        });
    let command = Command::SetSection {
        measure,
        title: value.to_owned(),
        color,
    };
    let barline = section_barline(place.song, &command);
    let mut commands = vec![command];
    commands.extend(barline);
    Ok((
        format!(
            "Section \u{201c}{value}\u{201d} at bar {}",
            number(measure.get())
        ),
        Run::Edit(commands),
    ))
}

fn text(value: &str, place: &Place<'_>) -> Planned {
    Ok((
        format!("Write \u{201c}{value}\u{201d} over the beat"),
        Run::Edit(vec![Command::SetBeatText {
            at: place.snapshot.cursor.position(),
            text: value.to_owned(),
        }]),
    ))
}

fn insert(value: &str, place: &Place<'_>) -> Planned {
    let count = value
        .split_whitespace()
        .next()
        .and_then(|count| count.parse::<usize>().ok())
        .filter(|count| (1..=100).contains(count))
        .ok_or("How many bars: 1 to 100")?;
    let (measure, _) = place.bars();
    let bars = if count == 1 { "bar" } else { "bars" };
    Ok((
        format!(
            "Insert {count} empty {bars} before bar {}",
            number(measure.get())
        ),
        Run::Edit(vec![Command::InsertMeasure { measure }; count]),
    ))
}

fn speed(value: &str, _: &Place<'_>) -> Planned {
    let percent = value
        .trim_end_matches('%')
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|percent| (25..=150).contains(percent))
        .ok_or("A speed from 25 to 150 %")?;
    Ok((
        format!("Play at {percent} % of the tempo"),
        Run::Speed(f32::from(percent) / 100.0),
    ))
}

fn fixed_tempo(value: &str, _: &Place<'_>) -> Planned {
    let value = value.trim();
    if value.eq_ignore_ascii_case("off") {
        return Ok((
            "Play at the written tempo".to_owned(),
            Run::FixedTempo(None),
        ));
    }
    let bpm = value
        .trim_end_matches("BPM")
        .trim_end_matches("bpm")
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|bpm| (20..=400).contains(bpm))
        .ok_or("A fixed tempo from 20 to 400 BPM, or off")?;
    Ok((
        format!("Play at a fixed {bpm} BPM"),
        Run::FixedTempo(Some(bpm)),
    ))
}

impl GuitarScoreApp {
    /// The edits `line` makes where `snapshot` was taken; none if it only moves or fails.
    pub(super) fn line_edits(&self, line: &str, snapshot: &PaletteSnapshot) -> Vec<Command> {
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        let place = Place {
            song: tab.document.song(),
            snapshot,
            selection: super::edit_palette::palette_position(&self.playback, tab).1,
        };
        match plan(line, &place) {
            Some(Ok((_, Run::Edit(commands)))) => commands,
            _ => Vec::new(),
        }
    }

    /// Runs a command line of the palette where `snapshot` was taken; an edit is one undo
    /// step.
    pub(super) fn run_command_line(&mut self, line: &str, snapshot: &PaletteSnapshot) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let place = Place {
            song: tab.document.song(),
            snapshot,
            selection: super::edit_palette::palette_position(&self.playback, tab).1,
        };
        let Some(Ok((_, run))) = plan(line, &place) else {
            return;
        };
        let track = snapshot.cursor.track.get();
        match run {
            Run::Edit(commands) => self.apply_commands(commands),
            Run::Bar(bar) => self.place_cursor_at(track, bar),
            Run::Track(track) => self.move_cursor_to(track, snapshot.cursor.measure.get()),
            Run::Bars(first, last) => {
                self.select_measures(MeasureSelection::on(track, first).to(last));
            }
            Run::Speed(speed) => self.play_at_speed(speed),
            Run::FixedTempo(bpm) => self.set_fixed_tempo(bpm),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gscore_edit::Cursor;
    use gscore_model::{BeatIndex, StaffIndex, TrackIndex, VoiceIndex, testing};

    /// Four bars with a note on the first beat of the first two.
    fn tune() -> Song {
        let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
        for bar in 0..2 {
            let _ = Command::SetFret {
                at: BeatPosition {
                    track: TrackIndex::new(0),
                    staff: StaffIndex::new(0),
                    measure: MeasureIndex::new(bar),
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(0),
                },
                string: StringNumber::new(1).unwrap(),
                fret: Fret::new(5).unwrap(),
            }
            .apply(&mut song)
            .unwrap();
        }
        song
    }

    fn at_cursor<T>(
        song: &Song,
        selection: Option<Selection>,
        run: impl FnOnce(&Place<'_>) -> T,
    ) -> T {
        let snapshot = PaletteSnapshot::of(song, Cursor::start(TrackIndex::new(0)), selection);
        run(&Place {
            song,
            snapshot: &snapshot,
            selection,
        })
    }

    fn first_bars(count: usize) -> Option<Selection> {
        Some(Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(count - 1),
            track: Some(TrackIndex::new(0)),
        })
    }

    /// The label of `line` and the song after it.
    fn run(line: &str, selection: Option<Selection>) -> (String, Song) {
        let mut song = tune();
        let planned = at_cursor(&song, selection, |place| plan(line, place));
        let (label, run) = planned
            .unwrap_or_else(|| panic!("{line} is no command"))
            .unwrap_or_else(|problem| panic!("{line}: {problem}"));
        let Run::Edit(commands) = run else {
            panic!("{line} edits nothing");
        };
        for command in commands {
            let _ = command.apply(&mut song).unwrap();
        }
        (label, song)
    }

    #[test]
    fn voices_are_cleared_in_the_selected_bars_or_the_track() {
        let range = |selection| {
            let place = at_cursor(&tune(), selection, |place| {
                let info = COMMANDS.iter().find(|info| info.id == "clear_voices");
                edits_at_places(info.unwrap(), "", place).unwrap()
            });
            match place.as_slice() {
                [Command::ClearVoices { range, voice: None }] => {
                    (range.first_measure().get(), range.last_measure().get())
                }
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(range(None), (0, 3));
        assert_eq!(range(first_bars(2)), (0, 1));
    }

    #[test]
    fn a_clef_goes_to_every_selected_bar() {
        use gscore_model::Clef::{Bass, Treble};
        let clefs = |song: &Song| {
            let track = song.track(TrackIndex::new(0)).unwrap();
            (0..3)
                .map(|bar| track.shown_clef(MeasureIndex::new(bar)).unwrap())
                .collect::<Vec<_>>()
        };
        let (_, song) = run("set_clef clef=bass", first_bars(2));
        assert_eq!(clefs(&song), [Bass, Bass, Treble]);
        // Without a selection it holds.
        let (_, song) = run("set_clef clef=bass", None);
        assert_eq!(clefs(&song), [Bass; 3]);
    }

    fn problem(line: &str) -> String {
        at_cursor(&tune(), None, |place| plan(line, place))
            .unwrap()
            .unwrap_err()
    }

    #[test]
    fn transpose_takes_semitones_and_steps_in_the_key() {
        let fret = |song: &Song, bar: usize| {
            let beat = song.beat(BeatPosition {
                track: TrackIndex::new(0),
                staff: StaffIndex::new(0),
                measure: MeasureIndex::new(bar),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            });
            let note = beat.unwrap().notes().next().unwrap();
            note.fret().unwrap().get()
        };
        // The fifth fret of the first string is an A, in C major: a third up is C.
        for (line, selected, moved) in [
            ("transpose 2", None, (7, 5)),
            ("transpose -2", Some(2), (3, 3)),
            ("transpose third up", Some(1), (8, 5)),
            ("transpose down a third", Some(2), (1, 1)),
        ] {
            let (_, song) = run(line, selected.and_then(first_bars));
            assert_eq!((fret(&song, 0), fret(&song, 1)), moved, "{line}");
        }
        assert!(problem("transpose sideways").contains("third up"));
        assert!(problem("transpose 0").contains("third up"));
    }

    /// A bar of eight eighths with a rest as the fifth, and a chord on the first.
    fn eighths() -> Song {
        let mut song = tune();
        let at = |beat: usize| BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let apply = |song: &mut Song, line: &str, beat: usize| {
            let cursor = Cursor {
                beat: BeatIndex::new(beat),
                ..Cursor::start(TrackIndex::new(0))
            };
            let command = parse_line_at(line, cursor, None).unwrap().unwrap();
            let _ = command.apply(song).unwrap();
        };
        apply(&mut song, "set_duration 1/8", 0);
        for beat in 0..8 {
            if song.beat(at(beat)).is_none() {
                apply(
                    &mut song,
                    &format!("insert_beat 1/8 beat={}", beat + 1),
                    beat - 1,
                );
            }
            apply(&mut song, "set_duration 1/8", beat);
            if beat != 4 {
                apply(&mut song, "set_fret 5 string=1", beat);
            }
        }
        apply(&mut song, "set_fret 7 string=4", 0);
        song
    }

    fn run_on(mut song: Song, line: &str, selection: Option<Selection>) -> (String, Song) {
        let planned = at_cursor(&song, selection, |place| plan(line, place));
        let (label, run) = planned.unwrap().unwrap();
        let Run::Edit(commands) = run else {
            panic!("{line} edits nothing");
        };
        for command in commands {
            let _ = command.apply(&mut song).unwrap();
        }
        (label, song)
    }

    fn strokes(song: &Song) -> String {
        let bar = first_bars(1).unwrap();
        let beats = bar.positions(song).into_iter();
        beats
            .map(|at| match song.beat(at).unwrap().brush_stroke() {
                Some(gscore_model::StrokeDirection::Down) => 'd',
                Some(gscore_model::StrokeDirection::Up) => 'u',
                None => '-',
            })
            .collect()
    }

    #[test]
    fn a_value_alone_names_its_command() {
        for (typed, line) in [
            ("7/8", "time 7/8"),
            ("1/8", "set_duration 1/8"),
            ("5:4", "tuplet 5:4"),
            ("G maj", "key G maj"),
            ("em", "key em"),
            ("prebend 1/2", "bend prebend 1/2"),
            ("bend-release", "bend bend-release"),
            ("dive 1", "whammy dive 1"),
            // These are words to search for, or commands of their own.
            ("g", "g"),
            ("release", "release"),
            ("bend release", "bend release"),
            ("bend", "bend"),
            ("bar 3", "bar 3"),
        ] {
            assert_eq!(spelled_out(typed), line);
        }
        let (label, _) = run("G min", None);
        assert_eq!(label, "Key of G minor from bar 1");
    }

    #[test]
    fn a_bend_takes_a_shape_by_name() {
        let points = |line: &str| {
            let (label, song) = run(line, None);
            let at = Cursor::start(TrackIndex::new(0)).position();
            let beat = song.beat(at).unwrap();
            let note = beat.notes().next().unwrap();
            let shape = note.bend_shape().unwrap();
            let points = shape.points.iter();
            let points: Vec<_> = points.map(|p| (p.position, p.value)).collect();
            (label, points)
        };
        let (label, shape) = points("prebend 1/2");
        assert_eq!(label, "Pre-Bend of the note by 1/2 step");
        assert_eq!(shape, [(0, 2), (12, 2)]);
        let there_and_back = [(0, 0), (3, 4), (6, 4), (9, 0), (12, 0)];
        assert_eq!(points("bend release").1, there_and_back);
        assert_eq!(points("bend-release").1, there_and_back);
        assert_eq!(points("bend release only 2").1, [(0, 8), (6, 0), (12, 0)]);
        // The whammy bar has names too, two steps unless told.
        let (_, song) = run("dive", None);
        let beat = song.beat(Cursor::start(TrackIndex::new(0)).position());
        let points = beat.unwrap().whammy_shape().unwrap().points;
        assert_eq!(points.last().map(|point| point.value), Some(-8));
    }

    #[test]
    fn a_tuplet_keeps_the_written_length() {
        let length = |song: &Song| {
            let beat = song.beat(Cursor::start(TrackIndex::new(0)).position());
            let value = beat.unwrap().note_value().unwrap();
            (value.value(), value.tuplet())
        };
        let (label, song) = run_on(eighths(), "3:2", None);
        assert_eq!(label, "Tuplet 3:2 on 1 beat");
        assert_eq!(length(&song), (8, Some((3, 2))));
        let (_, song) = run_on(song, "tuplet 5", None);
        assert_eq!(length(&song), (8, Some((5, 4))));
        let (_, song) = run_on(song, "tuplet off", None);
        assert_eq!(length(&song), (8, None));
        assert!(problem("tuplet 0:2").contains("3:2"));
    }

    #[test]
    fn a_stroke_pattern_goes_over_the_bar_and_starts_again() {
        // Without a selection: the cursor's bar. The rest takes its letter.
        let (label, song) = run_on(eighths(), "brush udud udud", None);
        assert_eq!(strokes(&song), "udud-dud");
        assert_eq!(label, "Brush stroke on 7 beats: udud\u{b7}dud");
        // Shorter than the bar, it starts again; "-" takes a stroke away.
        let (_, song) = run_on(song, "strum d-", first_bars(1));
        assert_eq!(strokes(&song), "d-d---d-");
        // One word is still one value for the cursor's beat.
        let (_, song) = run_on(song, "brush up", None);
        assert_eq!(strokes(&song), "u-d---d-");
        assert!(problem("brush udx").contains("down"));
    }

    #[test]
    fn a_wah_pattern_goes_over_the_bar() {
        let (label, song) = run_on(eighths(), "wah oc-+", None);
        assert_eq!(label, "Wah on 7 beats: o+\u{2013}+\u{b7}+\u{2013}+");
        let at = |beat: usize| {
            let bar = first_bars(1).unwrap().positions(&song);
            song.beat(bar[beat]).unwrap().wah()
        };
        assert_eq!(at(0), Some(gscore_model::Wah::Open));
        assert_eq!(at(1), Some(gscore_model::Wah::Closed));
        assert_eq!(at(2), None);
        let (_, song) = run_on(song.clone(), "wah closed", None);
        let first = first_bars(1).unwrap().positions(&song)[0];
        assert_eq!(
            song.beat(first).unwrap().wah(),
            Some(gscore_model::Wah::Closed)
        );
    }

    #[test]
    fn a_finger_pattern_goes_note_by_note_from_the_low_string() {
        let (label, song) = run_on(eighths(), "fingers p-im", None);
        assert_eq!(label, "Right hand on 6 notes: p\u{2013}imp\u{2013}im");
        let bar = first_bars(1).unwrap();
        let hand = gscore_model::Hand::Right;
        let found: Vec<String> = bar
            .positions(&song)
            .into_iter()
            .flat_map(|at| {
                let beat = song.beat(at).unwrap();
                let mut notes: Vec<_> = beat
                    .notes()
                    .map(|note| {
                        let finger = note.finger(hand);
                        let sign = finger.map_or("-", |finger| finger.sign(hand));
                        (note.string().unwrap().get(), sign.to_owned())
                    })
                    .collect();
                notes.sort_by_key(|note| std::cmp::Reverse(note.0));
                notes.into_iter().map(|(_, sign)| sign)
            })
            .collect();
        assert_eq!(found.concat(), "p-imp-im");
        assert!(problem("fingers p1").contains("right hand"));
    }

    #[test]
    fn repeat_counts_how_often_the_bars_are_played() {
        let (label, song) = run("repeat 10", first_bars(3));
        assert_eq!(label, "Play bars 1\u{2013}3 10 times (repeat signs)");
        assert!(song.repeat(MeasureIndex::new(0)).unwrap().start);
        // Drawn as "x10": the jumps back are one less.
        let end = song.repeat(MeasureIndex::new(2)).unwrap().end_repeats;
        assert_eq!(end, Some(9));
        let (_, one) = run("repeat 2", None);
        let own = one.repeat(MeasureIndex::new(0)).unwrap();
        assert_eq!((own.start, own.end_repeats), (true, Some(1)));
        for wrong in ["repeat 1", "repeat 300", "repeat x"] {
            assert!(problem(wrong).contains("2 to 100"), "{wrong}");
        }
    }

    #[test]
    fn bends_are_typed_as_the_score_writes_them() {
        for (value, quarters) in [
            ("full", 4),
            ("1", 4),
            ("1/4", 1),
            ("0.25", 1),
            ("0,5", 2),
            ("1 1/2", 6),
            ("1.5", 6),
        ] {
            assert_eq!(bend_reach(value), Some(quarters), "{value}");
        }
        for wrong in ["0.3", "9", "1/0", "-1", "nan", "lots"] {
            assert_eq!(bend_reach(wrong), None, "{wrong}");
        }
        let (label, song) = run("bend 0.25", first_bars(2));
        assert_eq!(label, "Bend the selected notes by 1/4 step");
        let quarter = BendShape::up(1).unwrap();
        for bar in 0..2 {
            let at = BeatPosition {
                measure: MeasureIndex::new(bar),
                ..Cursor::start(TrackIndex::new(0)).position()
            };
            let beat = song.beat(at).unwrap();
            let note = beat.notes().next().unwrap();
            assert_eq!(note.bend_shape().as_ref(), Some(&quarter));
        }
    }

    #[test]
    fn places_and_names_lead_to_bars() {
        let bar = |line: &str| {
            let mut song = tune();
            for (bar, title) in [(1, "Chorus"), (3, "Chorus 2")] {
                let _ = Command::SetSection {
                    measure: MeasureIndex::new(bar),
                    title: title.to_owned(),
                    color: gscore_model::Section::DEFAULT_COLOR,
                }
                .apply(&mut song)
                .unwrap();
            }
            at_cursor(&song, None, |place| plan(line, place))
                .unwrap()
                .map(|(_, run)| run)
        };
        assert_eq!(bar("bar 3"), Ok(Run::Bar(2)));
        assert_eq!(bar("go chorus"), Ok(Run::Bar(1)));
        assert_eq!(bar("bar chorus 2"), Ok(Run::Bar(3)));
        assert_eq!(bar("select 3-2"), Ok(Run::Bars(1, 2)));
        assert!(bar("bar 5").is_err());
        assert!(bar("bar 0").is_err());
    }

    #[test]
    fn a_chord_is_put_on_the_beat_by_its_name() {
        let song = tune();
        let run = |line: &str| {
            let planned = at_cursor(&song, None, |place| plan(line, place)).unwrap();
            let (label, Run::Edit(commands)) = planned.unwrap() else {
                panic!("{line}");
            };
            let mut song = song.clone();
            for command in commands {
                let _ = command.apply(&mut song).unwrap();
            }
            let beat = song.beat(Cursor::start(TrackIndex::new(0)).position());
            let beat = beat.unwrap();
            (label, beat.chord_diagram().unwrap(), beat.notes().count())
        };
        let (label, diagram, notes) = run("chord Am7");
        assert!(label.contains("x02010, over the beat"), "{label}");
        assert_eq!(diagram.name, "Am7");
        assert_eq!(notes, 1, "the beat keeps its own note");
        assert_eq!(run("chord A-7").1.name, "A-7");
        assert_ne!(run("chord Am7 2").1.frets, diagram.frets);
        // Selected notes: their chord is offered first, and put on the first of them.
        at_cursor(&song, first_bars(1), |place| {
            let held = &place.snapshot.held;
            let first = step("chord ", "", place).offers.into_iter().next();
            let Some(Offer::Ready { line, .. }) = first else {
                panic!("nothing offered");
            };
            let name = held.name.clone().unwrap_or_else(|| "C".to_owned());
            assert_eq!(line, format!("chord {name}"));
        });
        assert!(problem("chord Am7 999").contains("shapes"));
        assert!(problem("chord Hm").contains("Am7"));
    }

    #[test]
    fn frets_play_the_bar_in_another_part_of_the_neck() {
        let mut song = tune();
        let places = |song: &Song| {
            let beat = song
                .beat(Cursor::start(TrackIndex::new(0)).position())
                .unwrap();
            let place = |note: gscore_model::NoteView<'_>| {
                (note.string().unwrap().get(), note.fret().unwrap().get())
            };
            beat.notes().map(place).collect::<Vec<_>>()
        };
        let before = places(&song);
        let Some(Run::Edit(commands)) = ["frets 0-4", "frets 5-9", "frets 10-14"]
            .iter()
            .find_map(|line| at_cursor(&song, None, |place| plan(line, place))?.ok())
            .map(|(_, run)| run)
        else {
            panic!("no frets to move to");
        };
        let _ = commands[0].apply(&mut song).unwrap();
        assert_ne!(places(&song), before);
        assert!(problem("frets 9-5").contains("5-9"));
        assert!(problem("frets five").contains("5-9"));
        assert!(problem("frets 0-9 strings x").contains("strings"));
        let strings = |text| string_numbers(text).map(|own| own.iter().map(|s| s.get()).collect());
        assert_eq!(strings("2-1"), Some(vec![1, 2]));
        assert_eq!(strings("3, 4"), Some(vec![3, 4]));
        assert_eq!(strings(""), Some(vec![]));
    }

    #[test]
    fn every_value_offered_works() {
        for effect in EFFECTS {
            for value in effect.values {
                // The note is an A: a sharp or a flat would change its pitch.
                if effect.name == "accidental" && matches!(*value, "sharp" | "flat") {
                    assert!(problem(&format!("accidental {value}")).contains(value));
                    continue;
                }
                run(&format!("{} {value}", effect.name.replace('_', " ")), None);
            }
        }
        for short in SHORTS {
            for name in short.names {
                assert!(effect(name).is_none(), "{name} means two things");
                let own = own_values(
                    name,
                    &Place {
                        song: &tune(),
                        snapshot: &PaletteSnapshot::of(
                            &tune(),
                            Cursor::start(TrackIndex::new(0)),
                            None,
                        ),
                        selection: None,
                    },
                );
                let fixed = short.values.iter().map(|&value| value.to_owned());
                for value in own.into_iter().chain(fixed) {
                    let line = format!("{name} {value}");
                    let planned = at_cursor(&tune(), None, |place| plan(&line, place));
                    // Frets the bar is played in already, or cannot be played in, say so.
                    let nothing = |why: &String| why.starts_with("No note of bar");
                    if *name == "frets" && matches!(&planned, Some(Err(why)) if nothing(why)) {
                        continue;
                    }
                    assert!(matches!(planned, Some(Ok(_))), "{line}");
                }
            }
        }
    }

    #[test]
    fn every_edit_command_can_be_found_and_typed() {
        let song = tune();
        at_cursor(&song, None, |place| {
            let all = catalogue();
            for info in COMMANDS {
                if NOT_TYPED.contains(&info.id) {
                    continue;
                }
                assert!(
                    all.iter().any(|entry| matches!(
                        &entry.offer,
                        Offer::Start { text: line, .. } | Offer::Ready { line, .. }
                            if line.trim() == info.id
                    )),
                    "{} is not listed",
                    info.id
                );
                // Known by its id, whatever it still needs.
                assert_eq!(long(info.id).map(|found| found.id), Some(info.id));
                if info.id != "batch" {
                    assert!(plan(info.id, place).is_some(), "{}", info.id);
                }
            }
        });
        let (label, song) = run("track capo 2", None);
        assert_eq!(label, "Set the track capo: track 1, capo 2");
        assert_eq!(song.track(TrackIndex::new(0)).unwrap().capo().unwrap(), 2);
        run("time signature 7/8", None);
        run("duration 1/8", None);
        run("delete measure 2", None);
        run("vibrato wide", first_bars(2));
        assert!(problem("set_fret").contains("fret is missing"));
    }

    #[test]
    fn every_command_chosen_asks_for_its_value() {
        let song = tune();
        at_cursor(&song, None, |place| {
            for entry in catalogue() {
                let Offer::Start { text, .. } = entry.offer else {
                    continue;
                };
                let step = step(&text, "", place);
                assert!(!step.title.is_empty(), "{text}");
                assert!(!step.ask.is_empty(), "{text}");
            }
            let first = |line: &str, typed: &str| match step(line, typed, place).offers.first() {
                Some(Offer::Ready { line, .. }) => line.clone(),
                Some(Offer::Start { text, .. }) => text.clone(),
                Some(Offer::Problem(problem)) => format!("! {problem}"),
                None => String::new(),
            };
            assert_eq!(first("bend ", ""), "bend full");
            assert_eq!(first("bend ", "0.25"), "bend 0.25");
            assert!(first("bend ", "far").starts_with('!'));
            assert_eq!(
                first("track ", ""),
                format!("track {}", place.song.tracks().next().unwrap().name())
            );
            assert_eq!(first("palm mute ", ""), "palm mute on");
            assert_eq!(first("set_fret ", ""), "");
            assert_eq!(first("set_fret ", "12"), "set_fret fret=12");
            assert_eq!(first("set_clef ", "ten"), "set_clef clef=tenor");
            assert_eq!(first("set_palm_mutes ", ""), "set_palm_mutes on=on");
            assert_eq!(first("set_note_effect ", "vib"), "vibrato ");
            assert_eq!(first("set_key_signature ", "2"), "set_key_signature key=2 ");
            assert_eq!(
                first("set_key_signature key=2 ", ""),
                "set_key_signature key=2 minor=on"
            );
        });
    }

    #[test]
    fn a_command_with_a_place_runs_there_only() {
        let count = |line: &str| {
            let planned = at_cursor(&tune(), first_bars(2), |place| plan(line, place));
            match planned {
                Some(Ok((_, Run::Edit(commands)))) => commands.len(),
                other => panic!("{line}: {other:?}"),
            }
        };
        assert_eq!(count("set_note_effect ghost on"), 2);
        assert_eq!(count("set_note_effect ghost on measure=2"), 1);
        assert_eq!(count("insert_beat 1/4"), 1);
    }
}
