//! Editing: the command registry with undo/redo.
//!
//! Every edit is a [`Command`]: an id, a label, parameters, an `enabled` check, `apply`
//! (which returns an opaque [`gscore_model::Change`]) and the change kept for undo. The
//! [`Editor`] owns a [`Song`] and the undo/redo history; it never mutates the model outside
//! a command. Commands are transactional because the model applies each change to a copy
//! first (see [`gscore_model::Song`]).
//!
//! Commands are driven from text, which is what `gscore-cli commands`, `gscore-cli edit
//! -c ...` and script files use: one command per line, `id key=value key=value ...`.
//! Positions are 1-based everywhere. `parse_line` turns a line into a [`Command`]; a blank
//! line or a `#` comment line becomes `None`.
//!
//! Interactive editing (M8) works at a [`Cursor`]: the [`TabEditor`] runs [`Action`]s from
//! the [`Keymap`] (typed characters and key names to action ids) as commands.

#![warn(clippy::arithmetic_side_effects)]

mod action;
mod bar_lengths;
mod command;
mod cursor;
mod editor;
mod effect_text;
mod fingering;
mod info;
mod keymap;
mod multi_cursor;
pub use multi_cursor::Places as CursorState;
mod palm_mutes;
mod parse;
mod pasted_beats;
mod pedal;
pub use pasted_beats::PastedBeats;
mod selection;
mod staff_line;
mod step_entry;
mod strings;
mod tab_editor;
mod technique_text;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod voices;

pub use action::{ACTIONS, Action, ActionId, ActionInfo, Letter, VoiceAction};
pub use bar_lengths::wrong_bars;
pub use command::{Command, MarkMove, Recorded};
pub use cursor::Cursor;
pub use editor::{DEFAULT_HISTORY_BYTES, DEFAULT_HISTORY_LIMIT, EditError, Editor, HistoryEntry};
pub use fingering::{FingeringError, Neck, Place, hand_before, pitch_name};
pub use info::{COMMANDS, CommandInfo, ParamInfo, find_command};
pub use keymap::{
    Chord, ChordKey, DEFAULT_KEYMAP, KeyInput, Keymap, KeymapError, Layout, Matcher, Mods,
    Overrides, Platform, STEP_ENTRY, import_legacy, legacy_chords, overrides_list,
};
pub use palm_mutes::{HIGHEST_FRET, MatchedNote, NoteFilter, NoteMark, matching_notes};
pub use parse::{ParseError, parse_line, parse_line_at};
pub use pedal::{pedal_command, pedal_span_of};
pub use selection::{BeatSpot, Clipboard, MAX_PASTE_COPIES, PasteOptions, SamePitch, Selection};
pub use staff_line::StaffCursor;
pub use step_entry::StepInput;
pub use strings::refingering;
pub use tab_editor::{FRET_DIGIT_WINDOW_MS, Outcome, Request, TabEditor};

// The integration tests save edited songs again with `gscore-io`; this marks the
// test-only dependency for the library test target's unused-dependency check.
#[cfg(test)]
use gscore_io as _;
