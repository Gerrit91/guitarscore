//! Moving notes to other strings: the one beside theirs (`Command::MoveToString`), or those
//! where they lie in certain frets (`Command::Refinger`).

use gscore_model::{BeatPosition, NeckArea, Refingering, Song, StringNumber, StringStep};

use crate::command::Command;
use crate::cursor::Cursor;
use crate::palm_mutes::{HIGHEST_FRET, NoteFilter, places};
use crate::selection::{BeatSpot, Selection};

/// Where the notes of `range` that `filter` takes go when they are played in `area`
/// (`Command::Refinger`), and which of them cannot.
pub fn refingering(
    song: &Song,
    range: Selection,
    filter: &NoteFilter,
    area: &NeckArea,
) -> Refingering {
    song.refingering(&places(song, range, filter), area.clone())
}

impl Command {
    /// The edit that moves the note at `cursor`, or every note of `selection`, to the
    /// string beside theirs.
    pub fn string_move(cursor: Cursor, selection: Option<Selection>, step: StringStep) -> Self {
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
            step,
        }
    }

    /// The edit that moves `notes`, picked one by one, to the string beside theirs. Notes that
    /// a tie, a hammer-on or a slide joins move once, however many of them were picked; those that cannot go are left out.
    pub fn string_moves(
        song: &Song,
        notes: &[(BeatPosition, StringNumber)],
        step: StringStep,
    ) -> Self {
        let going = song.notes_to_move(notes, step);
        let mut notes = notes.to_vec();
        if !going.is_empty() {
            notes.retain(|note| going.contains(note));
        }
        // The string in front moves first and makes room for the one behind it.
        notes.sort_by_key(|(_, string)| string.get());
        if !step.higher {
            notes.reverse();
        }
        let mut moved = Vec::new();
        let mut commands = Vec::new();
        for (at, string) in notes {
            if !moved.contains(&(at, string)) {
                moved.extend(song.joined_notes(&[(at, string)]));
                let cursor = Cursor {
                    track: at.track,
                    staff: at.staff,
                    measure: at.measure,
                    voice: at.voice,
                    beat: at.beat,
                    string: string.get(),
                };
                commands.push(Command::string_move(cursor, None, step));
            }
        }
        Command::Batch { commands }
    }

    /// Why this move to another string cannot be done on `song`; `None` when it can, and
    /// for any other command.
    pub fn string_move_problem(&self, song: &Song) -> Option<String> {
        let Command::MoveToString {
            range,
            filter,
            step,
        } = self
        else {
            return None;
        };
        let notes = places(song, *range, filter);
        let problem = song.string_move_problem(&notes, *step)?;
        Some(problem.to_string())
    }

    /// Where `cursors` go with this edit: along with their notes to another string.
    pub(crate) fn cursors_after(&self, song: &Song, cursors: &mut [Cursor]) {
        let moves = match self {
            Command::Batch { commands } => commands.as_slice(),
            command => std::slice::from_ref(command),
        };
        let mut notes = Vec::new();
        let mut way = None;
        for command in moves {
            let Command::MoveToString {
                range,
                filter,
                step,
            } = command
            else {
                return;
            };
            notes.extend(places(song, *range, filter));
            way = Some(*step);
        }
        let Some(step) = way else {
            return;
        };
        let going = song.notes_to_move(&notes, step);
        for cursor in cursors {
            let own = |(at, string): &(BeatPosition, StringNumber)| {
                *at == cursor.position() && string.get() == cursor.string
            };
            if going.iter().any(own) {
                cursor.string = if step.higher {
                    cursor.string.saturating_sub(1)
                } else {
                    cursor.string.saturating_add(1)
                };
            }
        }
    }
}
