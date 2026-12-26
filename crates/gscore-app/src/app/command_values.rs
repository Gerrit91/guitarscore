//! The command palette's commands with a value: short ones ("bar 12", "bend 1/4",
//! "repeat 10") and every command of `gscore-cli edit` by its id, with the places left out
//! filled in from the cursor.

use gscore_edit::{COMMANDS, Command, CommandInfo, ParseError, Selection, parse_line_at};
use gscore_model::{
    BeatPosition, BendShape, Fret, MAX_TEMPO, MeasureIndex, NoteEffect, Repeat, Song, StringNumber,
    TrackColor,
};

use super::GuitarScoreApp;
use super::edit_palette::{PaletteSnapshot, section_barline};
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
    Ready { line: String, label: String },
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
}

/// What a line does, with the words that say so.
type Planned = Result<(String, Run), String>;

/// A short command.
struct Short {
    /// Its names; the first is the one shown.
    names: &'static [&'static str],
    label: &'static str,
    example: &'static str,
    /// Values offered as rows of their own once the name is typed.
    values: &'static [&'static str],
    plan: fn(&str, &Place<'_>) -> Planned,
}

const SHORTS: &[Short] = &[
    Short {
        names: &["bar", "go", "goto", "measure"],
        label: "Go to bar or section",
        example: "bar 12, bar chorus",
        values: &[],
        plan: go_to_bar,
    },
    Short {
        names: &["track"],
        label: "Go to track",
        example: "track 2, track bass",
        values: &[],
        plan: go_to_track,
    },
    Short {
        names: &["select"],
        label: "Select bars",
        example: "select 5-12",
        values: &[],
        plan: select_bars,
    },
    Short {
        names: &["repeat"],
        label: "Repeat bars",
        example: "repeat 10, repeat off",
        values: &["2", "4", "off"],
        plan: repeat,
    },
    Short {
        names: &["bend"],
        label: "Bend by",
        example: "bend 1/4, bend full",
        values: &["1/4", "1/2", "full", "1 1/2", "off"],
        plan: bend,
    },
    Short {
        names: &["fret"],
        label: "Set fret",
        example: "fret 12",
        values: &[],
        plan: fret,
    },
    Short {
        names: &["tempo", "bpm"],
        label: "Set tempo from here",
        example: "tempo 140",
        values: &[],
        plan: tempo,
    },
    Short {
        names: &["time"],
        label: "Set time signature from here",
        example: "time 7/8",
        values: &["4/4", "3/4", "6/8"],
        plan: time,
    },
    Short {
        names: &["key"],
        label: "Set key signature from here",
        example: "key Em, key Bb",
        values: &[],
        plan: key,
    },
    Short {
        names: &["section"],
        label: "Name a section here",
        example: "section Chorus",
        values: &[],
        plan: section,
    },
    Short {
        names: &["text"],
        label: "Write text over the beat",
        example: "text let it ring",
        values: &[],
        plan: text,
    },
    Short {
        names: &["insert"],
        label: "Insert empty bars",
        example: "insert 4",
        values: &[],
        plan: insert,
    },
    Short {
        names: &["speed"],
        label: "Playback speed in %",
        example: "speed 80",
        values: &["50", "75", "100"],
        plan: speed,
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
    on_note("left_hand_tap", ON_OFF),
    on_note("string_number", ON_OFF),
    on_note("vibrato", &["slight", "wide", "off"]),
    on_note(
        "grace",
        &["5:fast:before", "5:fast:on", "5:fast:before:hammer", "off"],
    ),
    on_note("finger", &["left:1", "right:p"]),
    on_beat("pick_stroke", &["down", "up", "off"]),
    on_beat("brush_stroke", &["down", "up", "off"]),
    on_beat("arpeggio", &["down", "up", "off"]),
    on_beat("slap", &["tapping", "slapping", "popping", "off"]),
    on_beat("fade_in", ON_OFF),
    on_beat("fade_out", ON_OFF),
    on_beat("volume_swell", ON_OFF),
    on_beat("whammy", &["0:0,6:-4,12:0", "0:0,12:-4", "off"]),
    on_beat("dead_slapped", ON_OFF),
    on_beat("rasgueado", ON_OFF),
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

/// What `line` does at `place`; `None` when it names no command with a value.
fn plan(line: &str, place: &Place<'_>) -> Option<Planned> {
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
        _ => vec![value.to_owned(), format!("{value}:true")],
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
        Some(commands) => {
            let count = commands.len();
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
    if place.selection.is_some() && !placed && sets && has("beat") {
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
    Ok(commands)
}

/// `line` as a row to run, if it can run at `place`.
pub(super) fn ready(line: &str, place: &Place<'_>) -> Option<Offer> {
    let (label, _) = plan(line, place)?.ok()?;
    Some(Offer::Ready {
        line: line.trim().to_owned(),
        label,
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

/// The commands with a value for what is typed so far, each with its rank among the
/// palette's rows.
pub(super) fn offers(typed: &str, place: &Place<'_>) -> Vec<(Offer, u8)> {
    let (name, value) = split(typed);
    let mut offers = Vec::new();
    if name.is_empty() {
        return offers;
    }
    match plan(typed, place) {
        Some(Ok(_)) => offers.extend(ready(typed, place).map(|offer| (offer, 0))),
        // After whatever else matches the words.
        Some(Err(problem)) => offers.push((Offer::Problem(problem), 8)),
        None => {}
    }
    // What a command takes, as `gscore-cli commands` lists it.
    let command = named(typed, 2, long)
        .or_else(|| named(typed, 1, long).filter(|_| short(&name).is_none()))
        .filter(|_| named(typed, 1, effect).is_none());
    if let Some((info, _)) = command {
        offers.extend(
            takes(info)
                .into_iter()
                .map(|line| (Offer::Problem(line), 9)),
        );
    }
    let wanted = typed.trim().to_lowercase().replace([' ', '-'], "_");
    for effect in EFFECTS {
        let exact = effect.name == wanted;
        if !exact && (wanted.len() < 3 || !effect.name.contains(&wanted)) && wanted != "?" {
            continue;
        }
        let shown = effect.name.replace('_', " ");
        offers.push((
            Offer::Start {
                text: format!("{shown} "),
                label: format!("Set {shown}\u{2026}"),
                example: effect
                    .values
                    .iter()
                    .take(3)
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", "),
            },
            3,
        ));
        if exact {
            for value in effect.values {
                offers.extend(ready(&format!("{shown} {value}"), place).map(|offer| (offer, 2)));
            }
        }
    }
    // The commands by id once enough is typed to mean one.
    if wanted.len() > 2 || wanted == "?" {
        for info in COMMANDS {
            let found = wanted == "?" || info.id.contains(&wanted);
            if NOT_TYPED.contains(&info.id) || info.id == wanted || !found {
                continue;
            }
            let params: Vec<&str> = info
                .params
                .iter()
                .map(|param| param.name)
                .filter(|name| !is_place(name))
                .collect();
            offers.push((
                Offer::Start {
                    text: format!("{} ", info.id),
                    label: format!("{}\u{2026}", info.id),
                    example: params.join(" "),
                },
                4,
            ));
        }
    }
    if !value.is_empty() {
        return offers;
    }
    for short in SHORTS {
        let named = short.names.iter().any(|own| own.starts_with(name.as_str()));
        let said = name.len() > 2 && short.label.to_lowercase().contains(name.as_str());
        if !named && !said && name != "?" {
            continue;
        }
        let first = short.names.first().copied().unwrap_or_default();
        offers.push((
            Offer::Start {
                text: format!("{first} "),
                label: format!("{}\u{2026}", short.label),
                example: short.example.to_owned(),
            },
            1,
        ));
        if short.names.contains(&name.as_str()) {
            for value in short.values {
                offers.extend(ready(&format!("{first} {value}"), place).map(|offer| (offer, 1)));
            }
        }
    }
    offers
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
    let shape = if is_off(value) {
        None
    } else {
        let reach = bend_reach(value)
            .ok_or("How far, in steps of 1/4: 1/4 (0.25), 1/2, full, 1 1/2 \u{2026} 3, or off")?;
        Some(BendShape::up(reach).map_err(|error| error.to_string())?)
    };
    let held = place.snapshot.held_bend.is_some();
    let commands = targets
        .iter()
        .map(|&(at, string)| bend_command(at, string, shape.clone(), held))
        .collect();
    let notes = place.notes_text();
    let label = if shape.is_some() {
        format!("Bend {notes} by {}", bend_text(value))
    } else {
        format!("Remove the bend of {notes}")
    };
    Ok((label, Run::Edit(commands)))
}

/// The amount as the score writes it.
fn bend_text(value: &str) -> String {
    let reach = bend_reach(value).unwrap_or(0);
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
    let cursor = place.snapshot.cursor;
    let string = StringNumber::new(cursor.string).map_err(|error| error.to_string())?;
    Ok((
        format!("Fret {} on string {}", fret.get(), cursor.string),
        Run::Edit(vec![Command::SetFret {
            at: cursor.position(),
            string,
            fret,
        }]),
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

fn key(value: &str, place: &Place<'_>) -> Planned {
    let mut wanted: String = value.split_whitespace().collect::<String>().to_lowercase();
    for (word, short) in [("major", ""), ("minor", "m")] {
        if let Some(root) = wanted.strip_suffix(word) {
            wanted = format!("{root}{short}");
        }
    }
    let (key, minor, name) = KEYS
        .iter()
        .find_map(|&(key, major, minor)| {
            if major.to_lowercase() == wanted {
                Some((key, false, format!("{major} major")))
            } else if minor.to_lowercase() == wanted {
                let root = minor.trim_end_matches('m');
                Some((key, true, format!("{root} minor")))
            } else {
                None
            }
        })
        .ok_or("A key such as C, Em, F#m or Bb")?;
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

impl GuitarScoreApp {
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
            Run::Speed(speed) => self.set_playback_speed(speed),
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

    fn problem(line: &str) -> String {
        at_cursor(&tune(), None, |place| plan(line, place))
            .unwrap()
            .unwrap_err()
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
    fn every_value_offered_works() {
        for effect in EFFECTS {
            for value in effect.values {
                run(&format!("{} {value}", effect.name.replace('_', " ")), None);
            }
        }
        for short in SHORTS {
            for name in short.names {
                assert!(effect(name).is_none(), "{name} means two things");
                for value in short.values {
                    let line = format!("{name} {value}");
                    let planned = at_cursor(&tune(), None, |place| plan(&line, place));
                    assert!(matches!(planned, Some(Ok(_))), "{line}");
                }
            }
        }
    }

    #[test]
    fn every_edit_command_can_be_found_and_typed() {
        let song = tune();
        at_cursor(&song, None, |place| {
            let all = offers("?", place);
            for info in COMMANDS {
                if NOT_TYPED.contains(&info.id) {
                    continue;
                }
                assert!(
                    all.iter().any(|(offer, _)| matches!(
                        offer,
                        Offer::Start { text, .. } if text.trim() == info.id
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
