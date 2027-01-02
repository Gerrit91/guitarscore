//! Parsing command lines: `id key=value key=value ...` with 1-based positions.
//!
//! The same parser serves `gscore-cli edit -c "..."` and script files, so scripts written for
//! one are exactly the regression tests for the other. Blank lines and comments are ignored;
//! a comment starts at a `#` that begins a word (so a note name such as `C#4` keeps its
//! sharp). There is no quoting, because no value contains a space.

use std::collections::BTreeMap;
use std::fmt;

use gscore_model::{
    BeatEffect, BeatIndex, BeatMark, BeatPosition, Clef, Direction, Dynamic, Feel, Fermata, Fret,
    LineBase, LineRules, LineScope, MARK_PLACE_RANGE, MAX_BARS_PER_SYSTEM, MAX_STRINGS, MAX_TEMPO,
    MarkEnds, MarkPlace, MeasureIndex, NoteEffect, NoteValue, PageAlign, PageLine, PageLineKind,
    PageSetup, PassageParts, Pitch, Repeat, SimileMark, Song, SongTextField, StaffIndex, StaffLine,
    StringNumber, SystemBreak, TrackIndex, TrackStaves, TransposeBy, ViewTrack, VoiceIndex,
};

use crate::command::{Command, MarkMove};
use crate::cursor::Cursor;
use crate::info::{self, CommandInfo};
use crate::palm_mutes::{HIGHEST_FRET, NoteFilter};
use crate::selection::{BeatSpot, Selection};

/// Why a command line could not be turned into a [`Command`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// No command has this id.
    UnknownCommand(String),
    /// The command has no such parameter.
    UnknownParameter {
        /// The command id.
        command: String,
        /// The parameter key.
        parameter: String,
    },
    /// A parameter was given twice.
    DuplicateParameter {
        /// The command id.
        command: String,
        /// The parameter key.
        parameter: String,
    },
    /// A required parameter is missing.
    MissingParameter {
        /// The command id.
        command: String,
        /// The parameter name.
        parameter: &'static str,
    },
    /// A parameter value is invalid.
    BadValue {
        /// The command id.
        command: String,
        /// The parameter name.
        parameter: String,
        /// What was given.
        value: String,
        /// What was expected.
        expected: &'static str,
    },
    /// The line is not a sequence of `key=value` words.
    Syntax {
        /// The command id.
        command: String,
        /// The offending word.
        token: String,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnknownCommand(command) => {
                write!(
                    f,
                    "unknown command \"{command}\"; run `gscore-cli commands`"
                )
            }
            ParseError::UnknownParameter { command, parameter } => {
                write!(f, "{command}: unknown parameter \"{parameter}\"")
            }
            ParseError::DuplicateParameter { command, parameter } => {
                write!(f, "{command}: parameter \"{parameter}\" given twice")
            }
            ParseError::MissingParameter { command, parameter } => {
                write!(f, "{command}: missing parameter \"{parameter}\"")
            }
            ParseError::BadValue {
                command,
                parameter,
                value,
                expected,
            } => write!(
                f,
                "{command}: invalid value \"{value}\" for \"{parameter}\" (expected {expected})"
            ),
            ParseError::Syntax { command, token } => {
                write!(f, "{command}: expected key=value, found \"{token}\"")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses one command line. `Ok(None)` means a blank or comment line.
pub fn parse_line(line: &str) -> Result<Option<Command>, ParseError> {
    parse_line_depth(line, 0)
}

/// Parses one command line typed at `cursor`: the same commands as [`parse_line`], with
/// less to type. A place left out is the cursor's (track, staff, bar, voice, beat and
/// string), or for a range the `selection`'s; `track=all` means every track where a command
/// can take them all. Values may come without their names, in the parameters' order
/// (`set_fret 12`), and a text may contain spaces. `Ok(None)` means a blank line.
pub fn parse_line_at(
    line: &str,
    cursor: Cursor,
    selection: Option<Selection>,
) -> Result<Option<Command>, ParseError> {
    let Some(id) = line.split_whitespace().next() else {
        return Ok(None);
    };
    let info = info::find_command(id).ok_or_else(|| ParseError::UnknownCommand(id.to_owned()))?;
    if info.id == "batch" {
        return parse_line(line);
    }
    let mut args = Args::new(info.id);
    for (key, value) in typed_values(info, line)? {
        // A value of several words reads back as one text.
        let value = if value.contains(' ') {
            encode_text(&value)
        } else {
            value
        };
        if args.values.insert(key.clone(), value).is_some() {
            return Err(ParseError::DuplicateParameter {
                command: info.id.to_owned(),
                parameter: key,
            });
        }
    }
    fill_places(info, &mut args, cursor, selection);
    let command = build(info, &mut args)?;
    args.finish()?;
    Ok(Some(command))
}

/// Parameters that say where a command works, which the cursor fills in.
const PLACES: [&str; 6] = ["track", "staff", "measure", "voice", "beat", "string"];

/// The values typed in `line`: words before the first `name=` go to the parameters in
/// order, and a word without a name belongs to the value before it.
fn typed_values(info: &CommandInfo, line: &str) -> Result<Vec<(String, String)>, ParseError> {
    let known = |key: &str| key == "staff" || info.params.iter().any(|param| param.name == key);
    let mut bare: Vec<&str> = Vec::new();
    let mut given: Vec<(String, String)> = Vec::new();
    for word in line.split_whitespace().skip(1) {
        match word.split_once('=') {
            // A "=" inside a text ("a=b") belongs to it unless it names a parameter.
            Some((key, value)) if known(key) || (given.is_empty() && bare.is_empty()) => {
                if key.is_empty() || value.is_empty() {
                    return Err(ParseError::Syntax {
                        command: info.id.to_owned(),
                        token: word.to_owned(),
                    });
                }
                if !known(key) {
                    return Err(ParseError::UnknownParameter {
                        command: info.id.to_owned(),
                        parameter: key.to_owned(),
                    });
                }
                given.push((key.to_owned(), value.to_owned()));
            }
            _ => match given.last_mut() {
                Some((_, value)) => {
                    value.push(' ');
                    value.push_str(word);
                }
                None => bare.push(word),
            },
        }
    }
    let free = |place: bool| {
        info.params
            .iter()
            .map(|param| param.name)
            .filter(|name| PLACES.contains(name) == place)
            .filter(|name| !given.iter().any(|(key, _)| key == name))
            .collect::<Vec<_>>()
    };
    let mut slots = free(false);
    if slots.is_empty() {
        // "delete_measure 5": the place is all there is to say.
        slots = free(true);
        slots.truncate(usize::from(slots.len() == 1));
    }
    // "7/8" is a time signature's two numbers.
    let signature: Vec<&str>;
    if let [one] = bare.as_slice()
        && slots.starts_with(&["numerator", "denominator"])
    {
        signature = one.split('/').collect();
        bare = signature;
    }
    let last = slots.len().saturating_sub(1);
    let mut named: Vec<(String, String)> = Vec::new();
    for (index, word) in bare.into_iter().enumerate() {
        if let Some(slot) = slots.get(index) {
            named.push(((*slot).to_owned(), word.to_owned()));
        } else if let Some((_, value)) = named.get_mut(last) {
            value.push(' ');
            value.push_str(word);
        } else {
            return Err(ParseError::Syntax {
                command: info.id.to_owned(),
                token: word.to_owned(),
            });
        }
    }
    named.append(&mut given);
    Ok(named)
}

/// Fills in the places that were not typed.
fn fill_places(info: &CommandInfo, args: &mut Args, cursor: Cursor, selection: Option<Selection>) {
    let known = |key: &str| info.params.iter().any(|param| param.name == key);
    let one = |index: usize| index.saturating_add(1).to_string();
    let mut places = Vec::new();
    if known("from_beat") {
        let typed = ["from", "to", "from_beat", "to_beat", "track"]
            .iter()
            .any(|key| args.values.contains_key(*key));
        match selection {
            Some(Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            }) if !typed => {
                let (first, last) = (anchor.min(focus), anchor.max(focus));
                places.extend([
                    ("track", one(track.get())),
                    ("staff", one(staff.get())),
                    ("voice", one(voice.get())),
                    ("from", one(first.measure.get())),
                    ("from_beat", one(first.beat.get())),
                    ("to", one(last.measure.get())),
                    ("to_beat", one(last.beat.get())),
                ]);
            }
            _ => {
                let bars = selection.map_or((cursor.measure, cursor.measure), |selection| {
                    (selection.first_measure(), selection.last_measure())
                });
                // One end alone is a range of that bar.
                let end = |key: &str, other: &str, bar: MeasureIndex| {
                    let other = args.values.get(other).cloned();
                    (!args.values.contains_key(key))
                        .then(|| other.unwrap_or_else(|| one(bar.get())))
                };
                let from = end("from", "to", bars.0);
                let to = end("to", "from", bars.1);
                places.extend(from.map(|from| ("from", from)));
                places.extend(to.map(|to| ("to", to)));
                let whole_song = matches!(selection, Some(Selection::Measures { track: None, .. }));
                if !whole_song {
                    places.push(("track", one(cursor.track.get())));
                }
                if args.values.contains_key("from_beat") {
                    places.push(("staff", one(cursor.staff.get())));
                    places.push(("voice", one(cursor.voice.get())));
                }
            }
        }
    } else {
        for (name, value) in [
            ("track", one(cursor.track.get())),
            ("measure", one(cursor.measure.get())),
            ("voice", one(cursor.voice.get())),
            ("beat", one(cursor.beat.get())),
            ("string", cursor.string.to_string()),
        ] {
            if known(name) {
                places.push((name, value));
            }
        }
        if known("voice") && known("beat") {
            // Another track's staves are not the cursor's.
            let staff = if args.values.contains_key("track") {
                0
            } else {
                cursor.staff.get()
            };
            places.push(("staff", one(staff)));
        }
    }
    for (name, value) in places {
        args.values.entry(name.to_owned()).or_insert(value);
    }
    let every_track = matches!(
        info.id,
        "transpose_notes"
            | "transpose_tunings"
            | "set_palm_mutes"
            | "set_let_rings"
            | "move_to_string"
            | "refinger"
            | "transpose_passage"
    );
    if every_track && args.values.get("track").is_some_and(|track| track == "all") {
        args.values.remove("track");
    }
}

/// Most nested `batch` commands accepted (a hostile script must not overflow the stack).
const MAX_BATCH_DEPTH: usize = 32;

fn parse_line_depth(line: &str, depth: usize) -> Result<Option<Command>, ParseError> {
    if depth > MAX_BATCH_DEPTH {
        return Err(ParseError::Syntax {
            command: "batch".to_owned(),
            token: "batches nested too deeply".to_owned(),
        });
    }
    // A comment starts at a `#` that begins a word; a `#` inside a value (the sharp of
    // `C#4`) stays. The `#` itself may start the line.
    let line = line
        .char_indices()
        .find(|&(index, ch)| {
            ch == '#'
                && (index == 0
                    || line
                        .get(..index)
                        .is_some_and(|before| before.ends_with(char::is_whitespace)))
        })
        .and_then(|(index, _)| line.get(..index))
        .unwrap_or(line);
    let mut words = line.split_whitespace();
    let Some(id) = words.next() else {
        return Ok(None);
    };
    let info = info::find_command(id).ok_or_else(|| ParseError::UnknownCommand(id.to_owned()))?;

    // A batch is a list of encoded command lines, not `key=value` pairs.
    if info.id == "batch" {
        let mut commands = Vec::new();
        for word in words {
            let text = decode_text_value(info.id, "command", word)?;
            let command = parse_line_depth(&text, depth.saturating_add(1))?.ok_or_else(|| {
                ParseError::Syntax {
                    command: info.id.to_owned(),
                    token: "an empty command".to_owned(),
                }
            })?;
            commands.push(command);
        }
        return Ok(Some(Command::Batch { commands }));
    }

    let mut args = Args::new(info.id);
    for word in words {
        let Some((key, value)) = word.split_once('=') else {
            return Err(ParseError::Syntax {
                command: info.id.to_owned(),
                token: word.to_owned(),
            });
        };
        if key.is_empty() || value.is_empty() {
            return Err(ParseError::Syntax {
                command: info.id.to_owned(),
                token: word.to_owned(),
            });
        }
        if args.values.contains_key(key) {
            return Err(ParseError::DuplicateParameter {
                command: info.id.to_owned(),
                parameter: key.to_owned(),
            });
        }
        args.values.insert(key.to_owned(), value.to_owned());
    }

    let command = build(info, &mut args)?;
    args.finish()?;
    Ok(Some(command))
}

/// Turns the remaining `key=value` pairs into the typed command.
fn build(info: &'static CommandInfo, args: &mut Args) -> Result<Command, ParseError> {
    match info.id {
        "set_fret" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let fret = fret_arg(args)?;
            Ok(Command::SetFret { at, string, fret })
        }
        "clear_note" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            Ok(Command::ClearNote { at, string })
        }
        "move_note" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let semitones = semitones_arg(args)?;
            Ok(Command::MoveNote {
                at,
                string,
                semitones,
            })
        }
        "set_duration" => {
            let at = position(args)?;
            let duration = duration_arg(args)?;
            Ok(Command::SetDuration { at, duration })
        }
        "paste_beats" => {
            let at = position(args)?;
            let data = args.required("music")?;
            let music = crate::PastedBeats::parse(&data)
                .ok_or_else(|| bad(args.command, "music", "invalid data", "a complete v1 paste"))?;
            Ok(Command::PasteBeats { at, music })
        }
        "paste_note" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let data = args.required("music")?;
            let music = crate::PastedBeats::parse(&data)
                .ok_or_else(|| bad(args.command, "music", "invalid data", "a complete v1 paste"))?;
            Ok(Command::PasteNote { at, string, music })
        }
        "insert_beat" => {
            let at = position(args)?;
            let duration = duration_arg(args)?;
            Ok(Command::InsertBeat { at, duration })
        }
        "delete_beat" => {
            let at = position(args)?;
            Ok(Command::DeleteBeat { at })
        }
        "insert_measure" => Ok(Command::InsertMeasure {
            measure: MeasureIndex::new(required_position(args, "measure")?),
        }),
        "delete_measure" => Ok(Command::DeleteMeasure {
            measure: MeasureIndex::new(required_position(args, "measure")?),
        }),
        "move_measures" => Ok(Command::MoveMeasures {
            from: MeasureIndex::new(required_position(args, "measure")?),
            count: count_arg(args)?,
            to: MeasureIndex::new(required_position(args, "to")?),
        }),
        "insert_track" => Ok(Command::InsertTrack {
            at: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
        }),
        "delete_track" => Ok(Command::DeleteTrack {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
        }),
        "duplicate_track" => Ok(Command::DuplicateTrack {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
        }),
        "move_track" => Ok(Command::MoveTrack {
            from: TrackIndex::new(required_position(args, "from")?),
            to: TrackIndex::new(required_position(args, "to")?),
        }),
        "rename_track" => Ok(Command::RenameTrack {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            name: text_arg(args, "name")?,
        }),
        "set_track_short_name" => Ok(Command::SetTrackShortName {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            short_name: text_arg(args, "short_name")?,
        }),
        "set_track_color" => Ok(Command::SetTrackColor {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            color: color_arg(args)?,
        }),
        "set_track_symbol" => Ok(Command::SetTrackSymbol {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            symbol: symbol_arg(args, "symbol")?,
        }),
        "set_track_instrument" => Ok(Command::SetTrackInstrument {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            instrument: symbol_arg(args, "instrument")?,
        }),
        "set_track_sound" => {
            let track = TrackIndex::new(optional_position(args, "track")?.unwrap_or(0));
            let raw = args.required("state")?;
            let state = if raw == "none" {
                None
            } else {
                Some(decode_text_value(args.command, "state", &raw)?)
            };
            Ok(Command::SetTrackSound { track, state })
        }
        "add_track_sound" => {
            let track = TrackIndex::new(optional_position(args, "track")?.unwrap_or(0));
            let name = text_arg(args, "name")?;
            let program = match args.take("program") {
                Some(text) if text == "none" => None,
                Some(text) => {
                    let value: u8 = text.parse().map_err(|_| {
                        bad(
                            args.command,
                            "program",
                            &text,
                            "a whole number from 0 to 127, or none",
                        )
                    })?;
                    if value > 127 {
                        return Err(bad(
                            args.command,
                            "program",
                            &text,
                            "a whole number from 0 to 127, or none",
                        ));
                    }
                    Some(value)
                }
                None => None,
            };
            let path = match args.take("path") {
                Some(text) if text != "none" => {
                    Some(decode_text_value(args.command, "path", &text)?)
                }
                _ => None,
            };
            Ok(Command::AddTrackSound {
                track,
                name,
                program,
                path,
            })
        }
        "rename_track_sound" => Ok(Command::RenameTrackSound {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            sound: sound_arg(args)?,
            name: text_arg(args, "name")?,
        }),
        "set_track_sound_program" => Ok(Command::SetTrackSoundProgram {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            sound: sound_arg(args)?,
            program: midi_value_arg(args, "program")?,
        }),
        "move_track_sound" => Ok(Command::MoveTrackSound {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            sound: sound_arg(args)?,
            to: required_position(args, "to")?.saturating_add(1),
        }),
        "delete_track_sound" => Ok(Command::DeleteTrackSound {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            sound: sound_arg(args)?,
        }),
        "set_sound_switch" => {
            let track = TrackIndex::new(optional_position(args, "track")?.unwrap_or(0));
            let measure = MeasureIndex::new(required_position(args, "measure")?);
            let position = position_arg(args)?;
            let sound = sound_arg(args)?;
            let value = match args.take("value") {
                Some(text) if text != "none" => {
                    Some(decode_text_value(args.command, "value", &text)?)
                }
                _ => None,
            };
            Ok(Command::SetSoundSwitch {
                track,
                measure,
                position,
                sound,
                value,
            })
        }
        "remove_sound_switch" => Ok(Command::RemoveSoundSwitch {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
        }),
        "set_midi_point" => Ok(Command::SetMidiPoint {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            messages: {
                let text = text_arg(args, "messages")?;
                let expected = "messages like `PC 12, CC 69=2`, values 0 to 127, at most 16";
                gscore_model::MidiMessage::parse_list(&text)
                    .ok_or_else(|| bad(args.command, "messages", &text, expected))?
            },
        }),
        "remove_midi_point" => Ok(Command::RemoveMidiPoint {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
        }),
        "set_mix_point" => Ok(Command::SetMixPoint {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            target: mix_target_arg(args)?,
            value: midi_value_arg(args, "value")?,
            gradual: bool_arg(args, "gradual")?,
        }),
        "switch_mix_points" => Ok(Command::SwitchMixPoints {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            target: mix_target_arg(args)?,
            on: bool_arg(args, "on")?,
        }),
        "remove_mix_point" => Ok(Command::RemoveMixPoint {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            target: mix_target_arg(args)?,
        }),
        "set_pedal" => {
            let measure = MeasureIndex::new(required_position(args, "measure")?);
            Ok(Command::SetPedal {
                track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
                measure,
                position: position_arg(args)?,
                to: MeasureIndex::new(optional_position(args, "to")?.unwrap_or(measure.get())),
                to_position: match args.take("to_position") {
                    Some(text) => thousandths(args, "to_position", &text)?,
                    None => 1000,
                },
                on: bool_arg(args, "on")?,
            })
        }
        "set_master_point" => Ok(Command::SetMasterPoint {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            target: mix_target_arg(args)?,
            value: midi_value_arg(args, "value")?,
            gradual: bool_arg(args, "gradual")?,
        }),
        "switch_master_points" => Ok(Command::SwitchMasterPoints {
            target: mix_target_arg(args)?,
            on: bool_arg(args, "on")?,
        }),
        "remove_master_point" => Ok(Command::RemoveMasterPoint {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            target: mix_target_arg(args)?,
        }),
        "set_tempo_point" => Ok(Command::SetTempoPoint {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            tempo: tempo_arg(args)?,
            gradual: bool_arg(args, "gradual")?,
        }),
        "set_tempo_label" => Ok(Command::SetTempoLabel {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
            label: text_arg(args, "label")?,
            hidden: bool_arg(args, "hidden")?,
        }),
        "remove_tempo_point" => Ok(Command::RemoveTempoPoint {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            position: position_arg(args)?,
        }),
        "set_song_sound" => {
            let raw = args.required("state")?;
            let state = if raw == "none" {
                None
            } else {
                Some(decode_text_value(args.command, "state", &raw)?)
            };
            Ok(Command::SetSongSound { state })
        }
        "set_song_media" => {
            let raw = args.required("state")?;
            let state = if raw == "none" {
                None
            } else {
                Some(decode_text_value(args.command, "state", &raw)?)
            };
            Ok(Command::SetSongMedia { state })
        }
        "set_track_volume" => Ok(Command::SetTrackVolume {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            volume: midi_value_arg(args, "volume")?,
        }),
        "set_track_staves" => {
            let track = TrackIndex::new(optional_position(args, "track")?.unwrap_or(0));
            let text = args.required("staves")?;
            let staves = staves_named(args, &text)?;
            Ok(Command::SetTrackStaves { track, staves })
        }
        "set_grand_staff" => Ok(Command::SetGrandStaff {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            on: bool_arg(args, "on")?,
        }),
        "set_master_volume" => Ok(Command::SetMasterVolume {
            volume: midi_value_arg(args, "volume")?,
        }),
        "set_master_pan" => Ok(Command::SetMasterPan {
            pan: midi_value_arg(args, "pan")?,
        }),
        "set_track_pan" => Ok(Command::SetTrackPan {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            pan: midi_value_arg(args, "pan")?,
        }),
        "set_track_reverb" => Ok(Command::SetTrackReverb {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            reverb: midi_value_arg(args, "reverb")?,
        }),
        "set_track_chorus" => Ok(Command::SetTrackChorus {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            chorus: midi_value_arg(args, "chorus")?,
        }),
        "set_track_let_ring" => Ok(Command::SetTrackLetRing {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            on: bool_arg(args, "on")?,
        }),
        "set_track_mute" => Ok(Command::SetTrackMute {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            mute: bool_arg(args, "mute")?,
        }),
        "set_track_solo" => Ok(Command::SetTrackSolo {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            solo: bool_arg(args, "solo")?,
        }),
        "set_track_program" => Ok(Command::SetTrackProgram {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            program: midi_value_arg(args, "program")?,
        }),
        "set_track_drums" => Ok(Command::SetTrackDrums {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            drums: bool_arg(args, "drums")?,
        }),
        "set_track_capo" => Ok(Command::SetTrackCapo {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            capo: midi_value_arg(args, "capo")?,
        }),
        "set_track_written_pitch" => Ok(Command::SetTrackWrittenPitch {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            semitones: semitones_arg(args)?,
            octave: match args.take("octave") {
                Some(text) => text
                    .parse()
                    .map_err(|_| bad(args.command, "octave", &text, "octaves from -3 to 3"))?,
                None => 0,
            },
        }),
        "set_concert_tone" => Ok(Command::SetConcertTone {
            on: bool_arg(args, "on")?,
        }),
        "set_track_strings" => Ok(Command::SetTrackStrings {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            strings: string_count_arg(args)?,
        }),
        "set_track_tuning" => {
            let track = TrackIndex::new(optional_position(args, "track")?.unwrap_or(0));
            let text = args.required("strings")?;
            let strings: Result<Vec<Pitch>, _> = text.split(',').map(Pitch::parse).collect();
            let expected = "note names or MIDI numbers from the lowest string up: E1,A1,D2,G2";
            let strings = strings.map_err(|_| bad(args.command, "strings", &text, expected))?;
            let capo = match args.take("capo") {
                None => 0,
                Some(text) => text
                    .parse()
                    .ok()
                    .filter(|capo| *capo <= 127)
                    .ok_or_else(|| bad(args.command, "capo", &text, "a fret from 0 to 127"))?,
            };
            Ok(Command::SetTrackTuning {
                track,
                strings,
                capo,
            })
        }
        "set_track_string_pitch" => Ok(Command::SetTrackStringPitch {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            string: string_arg(args)?,
            pitch: pitch_arg(args)?,
        }),
        "set_track_tuning_name" => Ok(Command::SetTrackTuningName {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            name: text_arg(args, "name")?,
        }),
        "set_song_text" => Ok(Command::SetSongText {
            field: field_arg(args)?,
            text: text_arg(args, "text")?,
        }),
        "set_page_setup" => Ok(Command::SetPageSetup {
            setup: page_setup_arg(args)?,
        }),
        "set_page_line" => page_line_arg(args),
        "set_system_break" => Ok(Command::SetSystemBreak {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            kind: system_break_arg(args)?,
        }),
        "set_score_line_break" => Ok(Command::SetScoreLineBreak {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            on: bool_arg(args, "on")?,
        }),
        "set_line_rules" => {
            let on = args
                .values
                .contains_key("on")
                .then(|| bool_arg(args, "on"))
                .transpose()?;
            let rules = line_rules_arg(args)?;
            Ok(Command::SetLineRules {
                scope: line_scope_arg(args)?,
                rules: on.unwrap_or(true).then_some(rules),
            })
        }
        "set_line_base" => {
            let scope = line_scope_arg(args)?;
            let text = args.required("base")?;
            let view = || {
                let number: usize = text.strip_prefix("view")?.parse().ok()?;
                number.checked_sub(1)
            };
            let base = match text.as_str() {
                "auto" => LineBase::Auto,
                "song" => LineBase::Song,
                _ => LineBase::View(view().ok_or_else(|| {
                    let expected = "auto, song (all tracks) or a score view (view1)";
                    bad(args.command, "base", &text, expected)
                })?),
            };
            Ok(Command::SetLineBase { scope, base })
        }
        "set_section_line_rules" => Ok(Command::SetSectionLineRules {
            scope: line_scope_arg(args)?,
            measure: MeasureIndex::new(required_position(args, "measure")?),
            rules: line_rules_arg(args)?,
        }),
        "set_line_bars" => Ok(Command::SetLineBars {
            scope: line_scope_arg(args)?,
            measure: MeasureIndex::new(required_position(args, "measure")?),
            line: required_position(args, "line")?,
            bars: match args.take("bars") {
                None => None,
                Some(text) => Some(text.parse().map_err(|_| {
                    bad(args.command, "bars", &text, "a whole number from 1 to 32")
                })?),
            },
        }),
        "take_file_lines" => Ok(Command::TakeFileLines {
            scope: line_scope_arg(args)?,
        }),
        "set_bars_per_system" => Ok(Command::SetBarsPerSystem {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            bars: bars_arg(args)?,
        }),
        "set_measure_scale" | "set_bar_width" => Ok(Command::SetMeasureScale {
            track: optional_position(args, "track")?.map(TrackIndex::new),
            staff: StaffIndex::new(optional_position(args, "staff")?.unwrap_or(0)),
            measure: MeasureIndex::new(required_position(args, "measure")?),
            percent: width_arg(args)?,
        }),
        "set_beat_spacing" | "move_beat" => Ok(Command::SetBeatSpacing {
            at: position(args)?,
            offset: offset_arg(args)?,
        }),
        "move_mark" => {
            let at = position(args)?;
            let (mark, place) = mark_args(args)?;
            Ok(Command::MoveMark { at, mark, place })
        }
        "set_tempo" => Ok(Command::SetTempo {
            tempo: tempo_arg(args)?,
        }),
        "transpose_song" | "transpose" => Ok(Command::TransposeSong {
            semitones: semitones_arg(args)?,
        }),
        "set_transposition" => Ok(Command::SetTransposition {
            semitones: semitones_arg(args)?,
        }),
        "transpose_track" => Ok(Command::TransposeTrack {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            semitones: semitones_arg(args)?,
        }),
        "transpose_notes" => Ok(Command::TransposeNotes {
            track: optional_position(args, "track")?.map(TrackIndex::new),
            semitones: semitones_arg(args)?,
        }),
        "transpose_tunings" | "retune" => Ok(Command::TransposeTunings {
            track: optional_position(args, "track")?.map(TrackIndex::new),
            semitones: semitones_arg(args)?,
        }),
        "set_transpose_active" => Ok(Command::SetTransposeActive {
            active: bool_arg(args, "on")?,
        }),
        "set_beat_rest" => Ok(Command::SetBeatRest {
            at: position(args)?,
        }),
        "paste_tie" => Ok(Command::PasteTie {
            at: position(args)?,
            string: string_arg(args)?,
        }),
        "set_tie" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let tie = bool_arg(args, "tie")?;
            Ok(Command::SetTie { at, string, tie })
        }
        "set_beat_tie" => {
            let at = position(args)?;
            let tie = bool_arg(args, "tie")?;
            Ok(Command::SetBeatTie { at, tie })
        }
        "set_grace_beat" => {
            let at = position(args)?;
            let grace = bool_arg(args, "grace")?;
            Ok(Command::SetGraceBeat { at, grace })
        }
        "set_beat_text" => Ok(Command::SetBeatText {
            at: position(args)?,
            text: text_arg(args, "text")?,
        }),
        "set_lyric_line" => {
            let text = args.required("line")?;
            let line: u8 = text
                .parse()
                .map_err(|_| bad(args.command, "line", &text, "a line from 1 to 5"))?;
            if !(1..=5).contains(&line) {
                return Err(bad(args.command, "line", &text, "a line from 1 to 5"));
            }
            Ok(Command::SetLyricLine {
                track: optional_position(args, "track")?.map(TrackIndex::new),
                line: line.saturating_sub(1),
                start: MeasureIndex::new(required_position(args, "measure")?),
                text: text_arg(args, "text")?,
            })
        }
        "set_dead_note" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let dead = bool_arg(args, "dead")?;
            Ok(Command::SetDeadNote { at, string, dead })
        }
        "set_chord_diagram" => {
            let at = position(args)?;
            let name = text_arg(args, "name")?;
            let base_text = args.take("base").unwrap_or_else(|| "0".to_owned());
            let base: u8 = base_text
                .parse()
                .map_err(|_| bad(args.command, "base", &base_text, "a fret from 0 to 24"))?;
            let frets_text = text_arg(args, "frets")?;
            let mut diagram = gscore_model::ChordDiagram::new(name);
            diagram.base_fret = base;
            let mut frets = Vec::new();
            for (index, value) in frets_text.split(',').enumerate() {
                // A fret alone belongs to the next string; "string:fret" names its string.
                let (string, value) = match value.split_once(':') {
                    Some((string, fret)) => {
                        let string = string.trim().parse::<u8>().map_err(|_| {
                            bad(args.command, "frets", value, "string:fret, such as 0:3")
                        })?;
                        (string, fret)
                    }
                    None => (u8::try_from(index).unwrap_or(u8::MAX), value),
                };
                let value = value.trim();
                let fret: i8 = if value.eq_ignore_ascii_case("x") {
                    -1
                } else {
                    value.parse().map_err(|_| {
                        bad(args.command, "frets", value, "a fret from 0 to 24, or x")
                    })?
                };
                frets.push((string, fret));
            }
            diagram.frets = frets;
            let count = |args: &mut Args, name: &'static str, default: u8| match args.take(name) {
                None => Ok(default),
                Some(text) => text
                    .parse::<u8>()
                    .map_err(|_| bad(args.command, name, &text, "a count from 1 up")),
            };
            diagram.string_count = count(args, "strings", diagram.string_count)?;
            diagram.fret_count = count(args, "shown_frets", diagram.fret_count)?;
            if let Some(text) = args.take("fingers") {
                let mut hand = Vec::new();
                for value in text.split(',') {
                    let sign = value.trim().to_ascii_lowercase();
                    let mut fingers = gscore_model::Finger::ALL.into_iter().skip(1);
                    let finger = fingers.find(|own| own.sign(gscore_model::Hand::Left) == sign);
                    if finger.is_none() && sign != "x" {
                        return Err(bad(args.command, "fingers", value, "1 to 4, t or x"));
                    }
                    hand.push(finger);
                }
                diagram.set_fingers(&hand);
            }
            diagram.show_fingers = match args.take("show_fingers") {
                None => !diagram.fingers.is_empty(),
                Some(text) => text
                    .parse()
                    .map_err(|_| bad(args.command, "show_fingers", &text, "true or false"))?,
            };
            let hidden = |args: &mut Args, name: &'static str| match args.take(name) {
                None => Ok(false),
                Some(text) => text
                    .parse::<bool>()
                    .map(|shown| !shown)
                    .map_err(|_| bad(args.command, name, &text, "true or false")),
            };
            diagram.hide_grid = hidden(args, "show_diagram")?;
            diagram.hide_name = hidden(args, "show_name")?;
            Ok(Command::SetChordDiagram {
                at,
                diagram: Some(diagram),
            })
        }
        "set_dynamic" => Ok(Command::SetDynamic {
            at: position(args)?,
            dynamic: dynamic_arg(args)?,
        }),
        "set_measure_tempo" => Ok(Command::SetMeasureTempo {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            tempo: tempo_arg(args)?,
        }),
        "set_time_signature" => Ok(Command::SetTimeSignature {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            numerator: numerator_arg(args)?,
            denominator: denominator_arg(args)?,
        }),
        "set_time_signature_here" => Ok(Command::SetTimeSignatureHere {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            numerator: numerator_arg(args)?,
            denominator: denominator_arg(args)?,
        }),
        "set_key_signature" => Ok(Command::SetKeySignature {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            key: key_arg(args)?,
            minor: bool_arg(args, "minor")?,
        }),
        "set_section" => Ok(Command::SetSection {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            title: text_arg(args, "title")?,
            color: optional_color_arg(args)?,
        }),
        "clear_section" => Ok(Command::ClearSection {
            measure: MeasureIndex::new(required_position(args, "measure")?),
        }),
        "set_repeat" => {
            let end = midi_value_arg(args, "end")?;
            Ok(Command::SetRepeat {
                measure: MeasureIndex::new(required_position(args, "measure")?),
                repeat: Repeat {
                    start: bool_arg(args, "start")?,
                    end_repeats: (end > 0).then_some(end),
                    endings: endings_arg(args)?,
                },
            })
        }
        "set_double_bar" => Ok(Command::SetDoubleBar {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            double_bar: bool_arg(args, "double_bar")?,
        }),
        "set_feel" => {
            let text = args.required("feel")?;
            let feel = Feel::from_id(&text).ok_or_else(|| {
                bad(
                    args.command,
                    "feel",
                    &text,
                    "none, eighth, sixteenth, dotted_eighth, dotted_sixteenth, scottish_eighth or scottish_sixteenth",
                )
            })?;
            Ok(Command::SetFeel {
                measure: MeasureIndex::new(required_position(args, "measure")?),
                feel,
            })
        }
        "set_fermata" => {
            let text = args.required("fermata")?;
            let fermata = if text == "none" {
                None
            } else {
                Some(Fermata::from_id(&text).ok_or_else(|| {
                    bad(
                        args.command,
                        "fermata",
                        &text,
                        "none, very_short, short, medium, long or very_long",
                    )
                })?)
            };
            Ok(Command::SetFermata {
                measure: MeasureIndex::new(required_position(args, "measure")?),
                at: fermata_at(args)?,
                fermata,
            })
        }
        "set_directions" => {
            let text = args.required("directions")?;
            let mut directions = Vec::new();
            if text != "none" {
                for id in text.split(',').map(str::trim) {
                    let direction = Direction::from_id(id).ok_or_else(|| {
                        bad(
                            args.command,
                            "directions",
                            &text,
                            "none, or sign ids joined by commas (segno,da_coda)",
                        )
                    })?;
                    if !directions.contains(&direction) {
                        directions.push(direction);
                    }
                }
            }
            // One order whatever was typed: the line written back is the same.
            let directions = Direction::ALL
                .into_iter()
                .filter(|direction| directions.contains(direction))
                .collect();
            Ok(Command::SetDirections {
                measure: MeasureIndex::new(required_position(args, "measure")?),
                directions,
            })
        }
        "set_score_view" => {
            let view = required_position(args, "view")?;
            let name = text_arg(args, "name")?;
            let raw = args.required("tracks")?;
            let mut tracks = Vec::new();
            for entry in raw.split(',') {
                let parsed = entry.split_once(':').and_then(|(track, staves)| {
                    let track: usize = track.parse().ok()?;
                    Some(ViewTrack {
                        track: TrackIndex::new(track.checked_sub(1)?),
                        staves: TrackStaves::from_id(staves)?,
                    })
                });
                tracks.push(parsed.ok_or_else(|| {
                    bad(
                        args.command,
                        "tracks",
                        &raw,
                        "tracks with their staves, as 3:tab,1:both",
                    )
                })?);
            }
            let hide_empty_staves = match args.take("hide_empty") {
                None => false,
                Some(text) => match text.as_str() {
                    "true" | "yes" | "1" => true,
                    "false" | "no" | "0" => false,
                    _ => return Err(bad(args.command, "hide_empty", &text, "true or false")),
                },
            };
            Ok(Command::SetScoreView {
                view,
                name,
                tracks,
                hide_empty_staves,
            })
        }
        "delete_score_view" => Ok(Command::DeleteScoreView {
            view: required_position(args, "view")?,
        }),
        "set_multi_voice" => Ok(Command::SetMultiVoice {
            on: bool_arg(args, "on")?,
        }),
        "set_track_visible" => Ok(Command::SetTrackVisible {
            track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
            visible: bool_arg(args, "visible")?,
        }),
        "set_clef" => {
            let text = args.required("clef")?;
            let clef = Clef::from_id(&text)
                .ok_or_else(|| bad(args.command, "clef", &text, "treble, bass, alto or tenor"))?;
            Ok(Command::SetClef {
                track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
                measure: MeasureIndex::new(required_position(args, "measure")?),
                last: optional_position(args, "last")?.map(MeasureIndex::new),
                clef,
            })
        }
        "set_pickup" => Ok(Command::SetPickup {
            pickup: bool_arg(args, "pickup")?,
        }),
        "set_free_time" => Ok(Command::SetFreeTime {
            measure: MeasureIndex::new(required_position(args, "measure")?),
            free_time: bool_arg(args, "free_time")?,
        }),
        "set_simile_mark" => {
            let text = args.required("mark")?;
            let mark = if text == "none" {
                None
            } else {
                Some(SimileMark::from_id(&text).ok_or_else(|| {
                    bad(
                        args.command,
                        "mark",
                        &text,
                        "none, simple, first_of_double or second_of_double",
                    )
                })?)
            };
            Ok(Command::SetSimileMark {
                track: TrackIndex::new(optional_position(args, "track")?.unwrap_or(0)),
                measure: MeasureIndex::new(required_position(args, "measure")?),
                mark,
            })
        }
        "set_note_effect" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let effect = note_effect_arg(args)?;
            Ok(Command::SetNoteEffect { at, string, effect })
        }
        "set_held_bend" => {
            let at = position(args)?;
            let string = string_arg(args)?;
            let value = text_arg(args, "value")?;
            let shape = crate::effect_text::parse_held_bend(&value).map_err(|_| {
                bad(
                    args.command,
                    "value",
                    &value,
                    "a bend shape (kind:position:value,...) or none",
                )
            })?;
            Ok(Command::SetHeldBend { at, string, shape })
        }
        "set_palm_mutes" => {
            let range = range_arg(args)?;
            let filter = note_filter_arg(args)?;
            let on = bool_arg(args, "on")?;
            Ok(Command::SetPalmMutes { range, filter, on })
        }
        "set_let_rings" => {
            let range = range_arg(args)?;
            let filter = note_filter_arg(args)?;
            let on = bool_arg(args, "on")?;
            Ok(Command::SetLetRings { range, filter, on })
        }
        "move_to_voice" => {
            let range = range_arg(args)?;
            let filter = note_filter_arg(args)?;
            let (from, to) = voices_arg(args, range)?;
            Ok(Command::MoveToVoice {
                range,
                filter,
                from,
                to,
            })
        }
        "swap_voices" => {
            let range = range_arg(args)?;
            let (from, to) = voices_arg(args, range)?;
            Ok(Command::SwapVoices { range, from, to })
        }
        "clear_voices" => {
            let range = range_arg(args)?;
            let voice = optional_position(args, "clear_voice")?.map(VoiceIndex::new);
            Ok(Command::ClearVoices { range, voice })
        }
        "transpose_passage" => {
            let range = range_arg(args)?;
            let steps = args.take("steps");
            let by = match (&steps, args.values.contains_key("semitones")) {
                (Some(text), false) => text.parse().ok().map(TransposeBy::Steps),
                (None, true) => Some(TransposeBy::Semitones(semitones_arg(args)?)),
                _ => None,
            };
            let by = by.filter(|by| by.is_valid()).ok_or_else(|| {
                let given = steps.unwrap_or_default();
                let wanted = "-7 to 7 but not 0, or semitones instead";
                bad(args.command, "steps", &given, wanted)
            })?;
            let parts = match args.take("what").as_deref() {
                None | Some("both") => PassageParts::Both,
                Some("notes") => PassageParts::Notes,
                Some("chords") => PassageParts::ChordNames,
                Some(other) => {
                    return Err(bad(args.command, "what", other, "notes, chords or both"));
                }
            };
            Ok(Command::TransposePassage { range, by, parts })
        }
        "fix_bars" => Ok(Command::FixBars {
            range: range_arg(args)?,
        }),
        "refinger" => {
            let range = range_arg(args)?;
            let filter = note_filter_arg(args)?;
            let frets = text_arg(args, "to_frets")?;
            let frets = fret_range(args.command, "to_frets", &frets)?;
            let strings = strings_arg(args, "to_strings")?;
            Ok(Command::Refinger {
                range,
                filter,
                area: gscore_model::NeckArea { frets, strings },
            })
        }
        "move_to_string" => {
            let range = range_arg(args)?;
            let filter = note_filter_arg(args)?;
            let direction = text_arg(args, "direction")?;
            let higher = match direction.as_str() {
                "higher" | "up" => true,
                "lower" | "down" => false,
                _ => {
                    return Err(bad(
                        args.command,
                        "direction",
                        &direction,
                        "higher or lower",
                    ));
                }
            };
            let keep_fret = match args.take("keep").as_deref() {
                None | Some("pitch") => false,
                Some("fret") => true,
                Some(other) => return Err(bad(args.command, "keep", other, "pitch or fret")),
            };
            Ok(Command::MoveToString {
                range,
                filter,
                step: gscore_model::StringStep { higher, keep_fret },
            })
        }
        "set_beat_effect" => {
            let at = position(args)?;
            let effect = beat_effect_arg(args)?;
            Ok(Command::SetBeatEffect { at, effect })
        }
        "undo" => Ok(Command::Undo),
        "redo" => Ok(Command::Redo),
        // Every entry in COMMANDS is handled above; a new one must be added here.
        other => Err(ParseError::UnknownCommand(other.to_owned())),
    }
}

/// The beat address from `track` (default 1), `measure`, `voice` (default 1) and `beat`.
fn position(args: &mut Args) -> Result<BeatPosition, ParseError> {
    let track = optional_position(args, "track")?.unwrap_or(0);
    // A line written before staves existed (or for a one-staff track) means staff 1.
    let staff = optional_position(args, "staff")?.unwrap_or(0);
    let measure = required_position(args, "measure")?;
    let voice = optional_position(args, "voice")?.unwrap_or(0);
    let beat = required_position(args, "beat")?;
    Ok(BeatPosition {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(staff),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(beat),
    })
}

/// A range of notes: `from` and `to` measures (1-based) of one `track` or of every track,
/// or, with `from_beat` and `to_beat`, a run of beats of one track's `staff` and `voice`.
fn range_arg(args: &mut Args) -> Result<Selection, ParseError> {
    let track = optional_position(args, "track")?;
    let from = MeasureIndex::new(required_position(args, "from")?);
    let to = MeasureIndex::new(required_position(args, "to")?);
    let from_beat = optional_position(args, "from_beat")?;
    let Some(from_beat) = from_beat else {
        return Ok(Selection::Measures {
            anchor: from,
            focus: to,
            track: track.map(TrackIndex::new),
        });
    };
    let to_beat = required_position(args, "to_beat")?;
    let track = track.ok_or_else(|| ParseError::MissingParameter {
        command: args.command.to_owned(),
        parameter: "track",
    })?;
    let staff = optional_position(args, "staff")?.unwrap_or(0);
    let voice = optional_position(args, "voice")?.unwrap_or(0);
    Ok(Selection::Beats {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(staff),
        voice: VoiceIndex::new(voice),
        anchor: BeatSpot {
            measure: from,
            beat: BeatIndex::new(from_beat),
        },
        focus: BeatSpot {
            measure: to,
            beat: BeatIndex::new(to_beat),
        },
    })
}

/// The voices `from_voice` (a beat range's own when left out, else the first) and `to_voice`.
fn voices_arg(args: &mut Args, range: Selection) -> Result<(VoiceIndex, VoiceIndex), ParseError> {
    let own = match range {
        Selection::Beats { voice, .. } => voice,
        Selection::Measures { .. } => VoiceIndex::new(0),
    };
    let from = optional_position(args, "from_voice")?.map_or(own, VoiceIndex::new);
    let to = VoiceIndex::new(required_position(args, "to_voice")?);
    Ok((from, to))
}

/// The lowest and the highest fret in `text`, the parameter `name`: `5-9`, or one fret.
fn fret_range(
    command: &'static str,
    name: &'static str,
    text: &str,
) -> Result<(u8, u8), ParseError> {
    let expected = "the lowest and the highest fret from 0 to 127, such as 0-3";
    let fret = |part: &str| {
        let fret = part.trim().parse::<u8>().ok();
        fret.filter(|fret| *fret <= HIGHEST_FRET)
    };
    let parsed = match text.split_once('-') {
        Some((low, high)) => fret(low).zip(fret(high)),
        None => fret(text).map(|fret| (fret, fret)),
    };
    parsed
        .filter(|(low, high)| low <= high)
        .ok_or_else(|| bad(command, name, text, expected))
}

/// Comma-separated string numbers; none when left out.
fn strings_arg(args: &mut Args, name: &'static str) -> Result<Vec<StringNumber>, ParseError> {
    let Some(text) = args.take(name) else {
        return Ok(Vec::new());
    };
    let expected = "string numbers from 1 up, comma-separated, such as 5,6";
    let string = |part: &str| StringNumber::new(part.trim().parse::<u8>().ok()?).ok();
    let strings: Option<Vec<_>> = text.split(',').map(string).collect();
    strings.ok_or_else(|| bad(args.command, name, &text, expected))
}

/// The `strings` (comma-separated, every string when left out) and `frets` (`low-high`,
/// every fret when left out) of a note filter.
fn note_filter_arg(args: &mut Args) -> Result<NoteFilter, ParseError> {
    let strings = strings_arg(args, "strings")?;
    let (lowest, highest) = match args.take("frets") {
        None => (0, HIGHEST_FRET),
        Some(text) => fret_range(args.command, "frets", &text)?,
    };
    let single_notes = match args.take("chords") {
        None => false,
        Some(text) => match text.as_str() {
            "skip" => true,
            "take" => false,
            _ => return Err(bad(args.command, "chords", &text, "skip or take")),
        },
    };
    Ok(NoteFilter::new(strings, lowest, highest).single_notes(single_notes))
}

/// Where in its measure a fermata stands: `at=3/4` (whole notes from the start), 0 when
/// omitted.
fn fermata_at(args: &mut Args) -> Result<gscore_model::Duration, ParseError> {
    let Some(text) = args.take("at") else {
        return Ok(gscore_model::Duration::ZERO);
    };
    let (numerator, denominator) = text.split_once('/').unwrap_or((text.as_str(), "1"));
    match (numerator.trim().parse(), denominator.trim().parse()) {
        (Ok(numerator), Ok(denominator)) => gscore_model::Duration::new(numerator, denominator)
            .map_err(|_| {
                bad(
                    args.command,
                    "at",
                    &text,
                    "a fraction such as 0, 1/4 or 3/4",
                )
            }),
        _ => Err(bad(
            args.command,
            "at",
            &text,
            "a fraction such as 0, 1/4 or 3/4",
        )),
    }
}

/// A 1-based position, converted to the model's 0-based index.
fn optional_position(args: &mut Args, name: &'static str) -> Result<Option<usize>, ParseError> {
    let Some(text) = args.take(name) else {
        return Ok(None);
    };
    let value: u64 = text.parse().map_err(|_| {
        bad(
            args.command,
            name,
            &text,
            "a positive whole number (positions are 1-based)",
        )
    })?;
    let zero_based = value.checked_sub(1).ok_or_else(|| {
        bad(
            args.command,
            name,
            &text,
            "a positive whole number (positions are 1-based)",
        )
    })?;
    usize::try_from(zero_based).map(Some).map_err(|_| {
        bad(
            args.command,
            name,
            &text,
            "a whole number that fits this platform",
        )
    })
}

/// A required 1-based position, converted to the model's 0-based index.
fn required_position(args: &mut Args, name: &'static str) -> Result<usize, ParseError> {
    optional_position(args, name)?.ok_or_else(|| ParseError::MissingParameter {
        command: args.command.to_owned(),
        parameter: name,
    })
}

/// The `string` parameter.
fn string_arg(args: &mut Args) -> Result<StringNumber, ParseError> {
    let text = args.required("string")?;
    let number: u8 = text
        .parse()
        .map_err(|_| bad(args.command, "string", &text, "a string number from 1 up"))?;
    StringNumber::new(number)
        .map_err(|_| bad(args.command, "string", &text, "a string number from 1 up"))
}

/// The `fret` parameter.
fn fret_arg(args: &mut Args) -> Result<Fret, ParseError> {
    let text = args.required("fret")?;
    let value: u8 = text
        .parse()
        .map_err(|_| bad(args.command, "fret", &text, "a fret from 0 to 127"))?;
    Fret::new(value).map_err(|_| bad(args.command, "fret", &text, "a fret from 0 to 127"))
}

/// The `pitch` parameter: a note name such as `E2`, or a MIDI number.
fn pitch_arg(args: &mut Args) -> Result<Pitch, ParseError> {
    let text = args.required("pitch")?;
    Pitch::parse(&text).map_err(|_| {
        bad(
            args.command,
            "pitch",
            &text,
            "a note name such as E2 or C#4, or a MIDI number from 0 to 127",
        )
    })
}

/// The `field` parameter: which song text field to set.
fn field_arg(args: &mut Args) -> Result<SongTextField, ParseError> {
    let text = args.required("field")?;
    let expected = "title, subtitle, artist, album, lyricist, composer, copyright, \
                    tab_author, instructions or notes";
    SongTextField::from_id(&text).ok_or_else(|| bad(args.command, "field", &text, expected))
}

/// The `dynamic` parameter: a mark from `ppp` to `fff`.
fn dynamic_arg(args: &mut Args) -> Result<Dynamic, ParseError> {
    let text = args.required("dynamic")?;
    Dynamic::from_id(&text).ok_or_else(|| {
        bad(
            args.command,
            "dynamic",
            &text,
            "ppp, pp, p, mp, mf, f, ff or fff",
        )
    })
}

/// The `tempo` parameter: quarter notes per minute.
fn tempo_arg(args: &mut Args) -> Result<u32, ParseError> {
    let text = args.required("tempo")?;
    let expected = "a tempo from 1 to 1000 BPM";
    let tempo: u32 = text
        .parse()
        .map_err(|_| bad(args.command, "tempo", &text, expected))?;
    if !(1..=MAX_TEMPO).contains(&tempo) {
        return Err(bad(args.command, "tempo", &text, expected));
    }
    Ok(tempo)
}

/// The `strings` parameter: how many strings a track has.
fn string_count_arg(args: &mut Args) -> Result<usize, ParseError> {
    let text = args.required("strings")?;
    let expected = "a whole number of strings from 1 to 12";
    let value: usize = text
        .parse()
        .map_err(|_| bad(args.command, "strings", &text, expected))?;
    if !(1..=MAX_STRINGS).contains(&value) {
        return Err(bad(args.command, "strings", &text, expected));
    }
    Ok(value)
}

/// The `count` parameter: how many measures, at least one.
fn count_arg(args: &mut Args) -> Result<usize, ParseError> {
    let text = args.required("count")?;
    let expected = "a whole number of measures from 1 to 65535";
    let value: usize = text
        .parse()
        .map_err(|_| bad(args.command, "count", &text, expected))?;
    if !(1..=usize::from(u16::MAX)).contains(&value) {
        return Err(bad(args.command, "count", &text, expected));
    }
    Ok(value)
}

/// The `duration` parameter.
fn duration_arg(args: &mut Args) -> Result<NoteValue, ParseError> {
    let text = args.required("duration")?;
    text.parse::<NoteValue>().map_err(|_| {
        bad(
            args.command,
            "duration",
            &text,
            "a note length such as 1/4, 1/8. or 1/16.. (optionally *3:2)",
        )
    })
}

/// The id of a line break in the command language.
pub(crate) fn system_break_id(kind: SystemBreak) -> &'static str {
    match kind {
        SystemBreak::None => "none",
        SystemBreak::Line => "line",
        SystemBreak::Page => "page",
    }
}

/// The `break` parameter.
fn system_break_arg(args: &mut Args) -> Result<SystemBreak, ParseError> {
    let text = args.required("break")?;
    [SystemBreak::None, SystemBreak::Line, SystemBreak::Page]
        .into_iter()
        .find(|kind| system_break_id(*kind) == text)
        .ok_or_else(|| bad(args.command, "break", &text, "line, page or none"))
}

/// The `bars` parameter: 1 to 32, or `auto`.
fn bars_arg(args: &mut Args) -> Result<Option<u8>, ParseError> {
    let text = args.required("bars")?;
    if text == "auto" {
        return Ok(None);
    }
    let expected = "a whole number from 1 to 32, or auto";
    let bars: u8 = text
        .parse()
        .map_err(|_| bad(args.command, "bars", &text, expected))?;
    if !(1..=MAX_BARS_PER_SYSTEM).contains(&bars) {
        return Err(bad(args.command, "bars", &text, expected));
    }
    Ok(Some(bars))
}

/// What a line's rules hold for (`for`).
fn line_scope_arg(args: &mut Args) -> Result<LineScope, ParseError> {
    let Some(text) = args.take("for") else {
        return Ok(LineScope::Song);
    };
    let number = |name: &str| {
        let number: usize = text.strip_prefix(name)?.parse().ok()?;
        number.checked_sub(1)
    };
    match text.as_str() {
        "song" => Ok(LineScope::Song),
        _ => number("track")
            .map(|track| LineScope::Track(TrackIndex::new(track)))
            .or_else(|| number("view").map(LineScope::View))
            .ok_or_else(|| {
                let expected = "song, a track (track1) or a score view (view1)";
                bad(args.command, "for", &text, expected)
            }),
    }
}

/// The rules of a line, each left open without its parameter.
fn line_rules_arg(args: &mut Args) -> Result<LineRules, ParseError> {
    use gscore_model::line_rule_ids::{bars_of, last_of, start_of};
    let wrong = |args: &Args, name, text: &str, expected| bad(args.command, name, text, expected);
    let bars =
        match args.take("bars") {
            Some(text) => Some(bars_of(&text).ok_or_else(|| {
                wrong(args, "bars", &text, "a whole number from 1 to 32, or auto")
            })?),
            None => None,
        };
    let even_grid = args
        .values
        .contains_key("even")
        .then(|| bool_arg(args, "even"))
        .transpose()?;
    let start = match args.take("start") {
        Some(text) => {
            Some(start_of(&text).ok_or_else(|| wrong(args, "start", &text, "flow, line or page"))?)
        }
        None => None,
    };
    let last = match args.take("last") {
        Some(text) => Some(
            last_of(&text)
                .ok_or_else(|| wrong(args, "last", &text, "auto, stretch, join or short"))?,
        ),
        None => None,
    };
    Ok(LineRules {
        bars,
        even_grid,
        start,
        last,
    })
}

/// The `width` parameter of a bar's width scale: percent of its natural width, or `auto`.
fn width_arg(args: &mut Args) -> Result<Option<u16>, ParseError> {
    let text = args.required("width")?;
    if text == "auto" {
        return Ok(None);
    }
    let expected = "a whole number from 25 to 400 (percent of the natural width), or auto";
    let percent: u16 = text
        .parse()
        .map_err(|_| bad(args.command, "width", &text, expected))?;
    if !(25..=400).contains(&percent) {
        return Err(bad(args.command, "width", &text, expected));
    }
    Ok(Some(percent))
}

fn staves_named(args: &Args, text: &str) -> Result<TrackStaves, ParseError> {
    TrackStaves::from_id(text).ok_or_else(|| {
        let expected = "both, tab, notation, tab+slash, notation+slash, both+slash or slash";
        bad(args.command, "staves", text, expected)
    })
}

/// The mark a `move_mark` line names, and where it goes.
fn mark_args(args: &mut Args) -> Result<(BeatMark, MarkMove), ParseError> {
    let id = args.required("mark")?;
    let kind = BeatMark::kind_of(&id).ok_or_else(|| {
        bad(
            args.command,
            "mark",
            &id,
            "the name of a mark, such as hammer",
        )
    })?;
    let string = if BeatMark::of_note(kind) {
        Some(string_arg(args)?)
    } else {
        None
    };
    let x = args.required("x")?;
    if x == "none" {
        let back = match args.take("staves") {
            None => MarkMove::BackEverywhere,
            Some(text) => MarkMove::Back(staves_named(args, &text)?),
        };
        return Ok((BeatMark { kind, string }, back));
    }
    let y = args.required("y")?;
    let line = args.required("line")?;
    let staves = args.required("staves")?;
    let command = args.command;
    let number = |name, text: &str| {
        text.parse::<i16>()
            .ok()
            .filter(|value| (-MARK_PLACE_RANGE..=MARK_PLACE_RANGE).contains(value))
            .ok_or_else(|| {
                let expected = "a whole number from -30000 to 30000 (hundredths of a staff space)";
                bad(command, name, text, expected)
            })
    };
    // Two numbers with a comma, right and down.
    let end = |args: &mut Args, name| {
        let Some(text) = args.take(name) else {
            return Ok((0, 0));
        };
        let (x, y) = text.split_once(',').unwrap_or((&text, "0"));
        Ok((number(name, x)?, number(name, y)?))
    };
    let ends = MarkEnds {
        start: end(args, "start")?,
        end: end(args, "end")?,
    };
    let place = MarkPlace {
        ends,
        x: number("x", &x)?,
        y: number("y", &y)?,
        line: StaffLine::of_id(&line).ok_or_else(|| {
            let expected = "notation_top, notation_bottom, tab_top or tab_bottom";
            bad(args.command, "line", &line, expected)
        })?,
        staves: staves_named(args, &staves)?,
    };
    Ok((BeatMark { kind, string }, MarkMove::To(place)))
}

/// The `offset` parameter of a moved beat: hundredths of a staff space; `0` (or `none`) puts
/// the column back.
fn offset_arg(args: &mut Args) -> Result<Option<i16>, ParseError> {
    let text = args.required("offset")?;
    if text == "none" {
        return Ok(None);
    }
    let expected = "a whole number from -400 to 400 (hundredths of a staff space), or 0";
    let offset: i16 = text
        .parse()
        .map_err(|_| bad(args.command, "offset", &text, expected))?;
    if !(-400..=400).contains(&offset) {
        return Err(bad(args.command, "offset", &text, expected));
    }
    Ok((offset != 0).then_some(offset))
}

/// A whole number parameter, or `default` when it is left out.
fn number_or(
    args: &mut Args,
    name: &'static str,
    default: u16,
    expected: &'static str,
) -> Result<u16, ParseError> {
    match args.take(name) {
        Some(text) => text
            .parse()
            .map_err(|_| bad(args.command, name, &text, expected)),
        None => Ok(default),
    }
}

/// A `true`/`false` parameter, or `default` when it is left out.
fn bool_or(args: &mut Args, name: &'static str, default: bool) -> Result<bool, ParseError> {
    if args.values.contains_key(name) {
        bool_arg(args, name)
    } else {
        Ok(default)
    }
}

/// The places of the four voices' rhythm at the tab.
fn tab_voices(text: &str) -> Option<[gscore_model::TabRhythm; 4]> {
    let place = |id: &str| {
        let mut all = gscore_model::TabRhythm::ALL.into_iter();
        all.find(|place| place.id() == id)
    };
    let places: Option<Vec<_>> = text.split(',').map(place).collect();
    places?.try_into().ok()
}

/// The page setup's parameters; left-out ones take Guitar Pro's A4 defaults.
fn page_setup_arg(args: &mut Args) -> Result<PageSetup, ParseError> {
    let d = PageSetup::default();
    let mm = "a whole number of millimetres";
    let setup = PageSetup {
        width_mm: number_or(args, "width", d.width_mm, mm)?,
        height_mm: number_or(args, "height", d.height_mm, mm)?,
        margins: gscore_model::Margins {
            top: number_or(args, "top", d.margins.top, mm)?,
            right: number_or(args, "right", d.margins.right, mm)?,
            bottom: number_or(args, "bottom", d.margins.bottom, mm)?,
            left: number_or(args, "left", d.margins.left, mm)?,
        },
        scale_percent: number_or(args, "scale", d.scale_percent, "a whole percentage")?,
        page_numbers: bool_or(args, "page_numbers", d.page_numbers)?,
        copyright: bool_or(args, "copyright", d.copyright)?,
        running_header: bool_or(args, "header", d.running_header)?,
        tab_rhythm: bool_or(args, "tab_rhythm", d.tab_rhythm)?,
        chord_list: bool_or(args, "chord_list", d.chord_list)?,
        diagrams: bool_or(args, "diagrams", d.diagrams)?,
        bar_numbers: match args.take("bar_numbers") {
            Some(text) => gscore_model::BarNumbers::ALL
                .into_iter()
                .find(|numbers| numbers.id() == text)
                .ok_or_else(|| bad(args.command, "bar_numbers", &text, "all, line or none"))?,
            None => d.bar_numbers,
        },
        lyrics: match args.take("lyrics") {
            Some(text) => gscore_model::LyricPlace::ALL
                .into_iter()
                .find(|place| place.id() == text)
                .ok_or_else(|| bad(args.command, "lyrics", &text, "below, above or hidden"))?,
            None => d.lyrics,
        },
        dynamics: bool_or(args, "dynamics", d.dynamics)?,
        slide_text: bool_or(args, "slide_text", d.slide_text)?,
        concert_tone: bool_or(args, "concert_tone", d.concert_tone)?,
        standard_reading: bool_or(args, "standard_reading", d.standard_reading)?,
        tab_voices: match args.take("tab_voices") {
            Some(text) => tab_voices(&text).ok_or_else(|| {
                let what = "four of above, below and hidden, with commas";
                bad(args.command, "tab_voices", &text, what)
            })?,
            None => d.tab_voices,
        },
        first_indent_mm: number_or(args, "first_indent", d.first_indent_mm, mm)?,
        line_space_percent: number_or(
            args,
            "line_space",
            d.line_space_percent,
            "a whole percentage",
        )?,
    };
    setup.check().map_err(|_| {
        bad(
            args.command,
            "width",
            &format!("{}x{}", setup.width_mm, setup.height_mm),
            "a page of 70 to 1000 mm with margins (and the first line's indent, at most \
             100 mm) leaving 40 mm for the music, a scale of 50 to 200 % and a line space \
             of 0 to 300 %",
        )
    })?;
    Ok(setup)
}

/// A line of the page's header or footer; what is not given is as Guitar Pro has it.
fn page_line_arg(args: &mut Args) -> Result<Command, ParseError> {
    let id = args.required("line")?;
    let kind = PageLineKind::from_id(&id).ok_or_else(|| {
        let ids = "title, subtitle, artist, album, words, music, words_and_music, tab_author, \
                   copyright, page_number, later_page_number or running_header";
        bad(args.command, "line", &id, ids)
    })?;
    let text = match args.values.contains_key("text") {
        true => Some(text_arg(args, "text")?),
        false => None,
    };
    let align = args
        .take("align")
        .map(|align| {
            PageAlign::from_id(&align)
                .ok_or_else(|| bad(args.command, "align", &align, "left, center or right"))
        })
        .transpose()?;
    let size = args
        .take("size")
        .map(|size| {
            PageLine::size_from(&size)
                .ok_or_else(|| bad(args.command, "size", &size, "points from 4 to 72"))
        })
        .transpose()?;
    let bold = match args.values.contains_key("bold") {
        true => Some(bool_arg(args, "bold")?),
        false => None,
    };
    let line = PageLine {
        text,
        align,
        size,
        bold,
        shown: bool_or(args, "shown", true)?,
    };
    Song::check_page_line(kind, &line).map_err(|_| {
        let text = line.text.clone().unwrap_or_default();
        let short = "one line of at most 4096 characters (two for the copyright)";
        bad(args.command, "text", &text, short)
    })?;
    Ok(Command::SetPageLine { kind, line })
}

/// A `true`/`false` parameter.
fn bool_arg(args: &mut Args, name: &'static str) -> Result<bool, ParseError> {
    let text = args.required(name)?;
    match text.as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err(bad(args.command, name, &text, "true or false")),
    }
}

/// What starts a text written by [`encode_text`]. Percent-encoding never produces two
/// `%` in a row, so such a value is never mistaken for a plain one.
const ENCODED: &str = "%%";

/// `text` as one command-line word that [`text_arg`] reads back exactly: `%%`, then every
/// byte other than ASCII letters, digits, `-`, `_`, `.` and `~` as `%XX`. Never empty.
pub(crate) fn encode_text(text: &str) -> String {
    let mut out = String::from(ENCODED);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A text parameter: as written, or decoded if it was written by [`encode_text`].
fn text_arg(args: &mut Args, name: &'static str) -> Result<String, ParseError> {
    let text = args.required(name)?;
    decode_text_value(args.command, name, &text)
}

/// A command-line word as text: as written, or decoded if it was written by
/// [`encode_text`].
fn decode_text_value(
    command: &'static str,
    name: &'static str,
    text: &str,
) -> Result<String, ParseError> {
    let Some(encoded) = text.strip_prefix(ENCODED) else {
        return Ok(text.to_owned());
    };
    let expected = "text written by GuitarScore (%XX escapes)";
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let digits = after
                .get(..2)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                .ok_or_else(|| bad(command, name, text, expected))?;
            bytes.push(digits);
            rest = after.get(2..).unwrap_or_default();
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).map_err(|_| bad(command, name, text, expected))
}

/// Decodes a text written by [`encode_text`], for display (for example in the history
/// table). `None` if `text` is not an encoded value or is malformed.
pub(crate) fn decode_text(text: &str) -> Option<String> {
    let encoded = text.strip_prefix(ENCODED)?;
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut rest = encoded.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        if byte == b'%' {
            let hex = after.get(..2)?;
            let value = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            bytes.push(value);
            rest = after.get(2..)?;
        } else {
            bytes.push(byte);
            rest = after;
        }
    }
    String::from_utf8(bytes).ok()
}

/// The `numerator` parameter: beats per measure.
fn numerator_arg(args: &mut Args) -> Result<u8, ParseError> {
    let text = args.required("numerator")?;
    let expected = "a whole number of beats from 1 to 64";
    let value: u8 = text
        .parse()
        .map_err(|_| bad(args.command, "numerator", &text, expected))?;
    if !(1..=64).contains(&value) {
        return Err(bad(args.command, "numerator", &text, expected));
    }
    Ok(value)
}

/// The `denominator` parameter: the note value of one beat.
fn denominator_arg(args: &mut Args) -> Result<u16, ParseError> {
    let text = args.required("denominator")?;
    let expected = "a note value: 1, 2, 4, 8, 16, 32, 64 or 128";
    let value: u16 = text
        .parse()
        .map_err(|_| bad(args.command, "denominator", &text, expected))?;
    if value > 128 || !value.is_power_of_two() {
        return Err(bad(args.command, "denominator", &text, expected));
    }
    Ok(value)
}

/// The `effect` and `value` parameters of a note effect.
fn note_effect_arg(args: &mut Args) -> Result<NoteEffect, ParseError> {
    let effect = args.required("effect")?;
    let value = text_arg(args, "value")?;
    let text = format!("{effect}={value}");
    crate::effect_text::parse_note_effect(&effect, &value).map_err(|_| {
        bad(
            args.command,
            "value",
            &text,
            "a known note effect id and its value",
        )
    })
}

/// The `effect` and `value` parameters of a beat effect.
fn beat_effect_arg(args: &mut Args) -> Result<BeatEffect, ParseError> {
    let effect = args.required("effect")?;
    let value = text_arg(args, "value")?;
    let text = format!("{effect}={value}");
    crate::effect_text::parse_beat_effect(&effect, &value).map_err(|_| {
        bad(
            args.command,
            "value",
            &text,
            "a known beat effect id and its value",
        )
    })
}

/// The `key` parameter: sharps or flats.
fn key_arg(args: &mut Args) -> Result<i8, ParseError> {
    let text = args.required("key")?;
    let expected = "a whole number from -7 to 7";
    let value: i8 = text
        .parse()
        .map_err(|_| bad(args.command, "key", &text, expected))?;
    if !(-7..=7).contains(&value) {
        return Err(bad(args.command, "key", &text, expected));
    }
    Ok(value)
}

/// How far to transpose the song: 0 to none, -12 to -1 (down) or 1 to 12 (up).
fn semitones_arg(args: &mut Args) -> Result<i32, ParseError> {
    let text = args.required("semitones")?;
    let expected = "a whole number from -12 to 12 (0 for none)";
    let value: i32 = text
        .parse()
        .map_err(|_| bad(args.command, "semitones", &text, expected))?;
    if !(-gscore_model::MAX_TRANSPOSE..=gscore_model::MAX_TRANSPOSE).contains(&value) {
        return Err(bad(args.command, "semitones", &text, expected));
    }
    Ok(value)
}

/// A 0-127 parameter (volume, pan).
/// A sound number, 1-based (sound 1 is the track's own).
fn sound_arg(args: &mut Args) -> Result<usize, ParseError> {
    let text = args.required("sound")?;
    let value: usize = text.parse().map_err(|_| {
        bad(
            args.command,
            "sound",
            &text,
            "a whole number from 1 up (sound 1 is the track's own)",
        )
    })?;
    if value == 0 {
        return Err(bad(
            args.command,
            "sound",
            &text,
            "a whole number from 1 up (sound 1 is the track's own)",
        ));
    }
    Ok(value)
}

/// A place in a bar, in thousandths (0 to 1000).
fn position_arg(args: &mut Args) -> Result<u16, ParseError> {
    let text = args.required("position")?;
    thousandths(args, "position", &text)
}

/// A place in a bar.
fn thousandths(args: &Args, name: &'static str, text: &str) -> Result<u16, ParseError> {
    let expected = "a whole number from 0 to 1000 (thousandths of the bar)";
    let value: Option<u16> = text.parse().ok();
    value
        .filter(|value| *value <= 1000)
        .ok_or_else(|| bad(args.command, name, text, expected))
}

fn mix_target_arg(args: &mut Args) -> Result<gscore_model::MixTarget, ParseError> {
    let text = args.required("target")?;
    match text.as_str() {
        "volume" => Ok(gscore_model::MixTarget::Volume),
        "pan" => Ok(gscore_model::MixTarget::Pan),
        _ => Err(bad(args.command, "target", &text, "`volume` or `pan`")),
    }
}

fn midi_value_arg(args: &mut Args, name: &'static str) -> Result<u8, ParseError> {
    let text = args.required(name)?;
    let expected = "a whole number from 0 to 127";
    let value: u8 = text
        .parse()
        .map_err(|_| bad(args.command, name, &text, expected))?;
    if value > 127 {
        return Err(bad(args.command, name, &text, expected));
    }
    Ok(value)
}

/// A bit set of alternative endings (bit 0 is ending 1).
fn endings_arg(args: &mut Args) -> Result<u8, ParseError> {
    let text = args.required("endings")?;
    text.parse().map_err(|_| {
        bad(
            args.command,
            "endings",
            &text,
            "a whole number from 0 to 255",
        )
    })
}

/// A `rrggbb` color, optionally written as `0xrrggbb`.
fn color_arg(args: &mut Args) -> Result<gscore_model::TrackColor, ParseError> {
    let text = args.required("color")?;
    parse_color(args.command, "color", &text)
}

/// An instrument symbol by its stored id ("electricGuitar", "drums", ...).
fn symbol_arg(
    args: &mut Args,
    parameter: &'static str,
) -> Result<gscore_model::InstrumentSymbol, ParseError> {
    let text = args.required(parameter)?;
    gscore_model::InstrumentSymbol::from_id(&text).ok_or_else(|| ParseError::BadValue {
        command: args.command.to_owned(),
        parameter: parameter.to_owned(),
        value: text,
        expected: "an instrument symbol id (see `gscore-cli commands`)",
    })
}

/// A section color, or the default when the parameter is omitted.
fn optional_color_arg(args: &mut Args) -> Result<gscore_model::TrackColor, ParseError> {
    match args.take("color") {
        Some(text) => parse_color(args.command, "color", &text),
        None => Ok(gscore_model::Section::DEFAULT_COLOR),
    }
}

/// A color value as `rrggbb` or `0xrrggbb`.
fn parse_color(
    command: &'static str,
    name: &'static str,
    text: &str,
) -> Result<gscore_model::TrackColor, ParseError> {
    let expected = "a color as rrggbb in hexadecimal";
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    let rgb = u32::from_str_radix(hex, 16)
        .ok()
        .filter(|rgb| *rgb <= 0x00FF_FFFF)
        .ok_or_else(|| bad(command, name, text, expected))?;
    Ok(gscore_model::TrackColor::new(rgb))
}

/// A bad-value error for `command`.
fn bad(
    command: &'static str,
    parameter: &'static str,
    value: &str,
    expected: &'static str,
) -> ParseError {
    ParseError::BadValue {
        command: command.to_owned(),
        parameter: parameter.to_owned(),
        value: value.to_owned(),
        expected,
    }
}

/// The parameter pairs of one command line, consumed as the command is built.
struct Args {
    command: &'static str,
    values: BTreeMap<String, String>,
}

impl Args {
    fn new(command: &'static str) -> Self {
        Args {
            command,
            values: BTreeMap::new(),
        }
    }

    /// Takes a parameter value, if it was given.
    fn take(&mut self, name: &'static str) -> Option<String> {
        self.values.remove(name)
    }

    /// Takes a required parameter value.
    fn required(&mut self, name: &'static str) -> Result<String, ParseError> {
        self.take(name).ok_or_else(|| ParseError::MissingParameter {
            command: self.command.to_owned(),
            parameter: name,
        })
    }

    /// Reports parameters the command does not know.
    fn finish(self) -> Result<(), ParseError> {
        match self.values.first_key_value() {
            Some((parameter, _)) => Err(ParseError::UnknownParameter {
                command: self.command.to_owned(),
                parameter: parameter.clone(),
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
