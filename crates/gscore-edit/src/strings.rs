//! Moving notes to the string beside theirs (`Command::MoveToString`).

use gscore_model::StringNumber;

use crate::command::Command;
use crate::cursor::Cursor;
use crate::palm_mutes::{HIGHEST_FRET, NoteFilter, places};
use crate::selection::{BeatSpot, Selection};

impl Command {
    /// The edit that moves the note at `cursor`, or every note of `selection`, to the
    /// string beside theirs.
    pub fn string_move(cursor: Cursor, selection: Option<Selection>, higher: bool) -> Self {
        let spot = BeatSpot {
            measure: cursor.measure,
            beat: cursor.beat,
        };
        let (range, filter) = match selection {
            Some(selection) => (selection, NoteFilter::default()),
            None => (
                Selection::Beats {
                    track: cursor.track,
                    staff: cursor.staff,
                    voice: cursor.voice,
                    anchor: spot,
                    focus: spot,
                },
                NoteFilter::new(StringNumber::new(cursor.string).ok(), 0, HIGHEST_FRET),
            ),
        };
        Command::MoveToString {
            range,
            filter,
            higher,
        }
    }

    /// Why this move to another string cannot be done on `song`; `None` when it can, and
    /// for any other command.
    pub fn string_move_problem(&self, song: &gscore_model::Song) -> Option<String> {
        let Command::MoveToString {
            range,
            filter,
            higher,
        } = self
        else {
            return None;
        };
        let notes = places(song, *range, filter);
        let problem = song.string_move_problem(&notes, *higher)?;
        Some(problem.to_string())
    }

    /// Where `cursor` goes with this edit: along with its note to another string.
    pub(crate) fn cursor_after(&self, song: &gscore_model::Song, mut cursor: Cursor) -> Cursor {
        let Command::MoveToString {
            range,
            filter,
            higher,
        } = self
        else {
            return cursor;
        };
        let own = places(song, *range, filter)
            .iter()
            .any(|(at, string)| *at == cursor.position() && string.get() == cursor.string);
        if own {
            cursor.string = if *higher {
                cursor.string.saturating_sub(1)
            } else {
                cursor.string.saturating_add(1)
            };
        }
        cursor
    }
}
