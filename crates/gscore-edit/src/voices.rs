//! Notes in another voice: moved there (`Command::MoveToVoice`), or two voices swapped
//! (`Command::SwapVoices`).

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, Change, Duration, ModelError, Song, StaffIndex,
    StringNumber, TrackIndex, VoiceIndex,
};

use crate::action::VoiceAction;
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::palm_mutes::{HIGHEST_FRET, NoteFilter, places};
use crate::selection::{BeatSpot, Selection};
use crate::tab_editor::{Outcome, TabEditor};

/// The notes of `range` that `filter` takes in voice `from`.
pub(crate) fn notes(
    song: &Song,
    range: Selection,
    filter: &NoteFilter,
    from: VoiceIndex,
) -> Vec<(BeatPosition, StringNumber)> {
    let mut notes = places(song, range, filter);
    notes.retain(|(at, _)| at.voice == from);
    notes
}

/// Voice `from` of the first bar of `range`, on every staff it takes.
fn staves(song: &Song, range: Selection, from: VoiceIndex) -> Vec<BeatPosition> {
    let at = |track, staff| BeatPosition {
        track,
        staff,
        measure: range.first_measure(),
        voice: from,
        beat: BeatIndex::new(0),
    };
    let tracks = match range {
        Selection::Beats { track, staff, .. } => return vec![at(track, staff)],
        Selection::Measures {
            track: Some(track), ..
        } => vec![track],
        Selection::Measures { track: None, .. } => {
            (0..song.track_count()).map(TrackIndex::new).collect()
        }
    };
    let staves = tracks.into_iter().flat_map(|track| {
        let count = song.track(track).map_or(0, |view| view.staff_count());
        (0..count).map(move |staff| at(track, StaffIndex::new(staff)))
    });
    staves.collect()
}

/// Swaps two voices in the bars of `range`, on every staff that has notes in them.
pub(crate) fn swap(
    song: &mut Song,
    range: Selection,
    from: VoiceIndex,
    to: VoiceIndex,
) -> Result<Change, ModelError> {
    if let Some(problem) = swap_problem(song, range, from, to) {
        return Err(problem);
    }
    let last = range.last_measure();
    let staves = staves(song, range, from);
    song.keep_sync_points(|song| {
        let mut changes = Vec::new();
        for at in staves {
            if song.voice_swap_problem(at, last, to).is_some() {
                continue;
            }
            match song.swap_voices(at, last, to) {
                Ok(change) => changes.push(change),
                Err(error) => {
                    for change in changes.iter().rev() {
                        let _ = song.revert(change);
                    }
                    return Err(error);
                }
            }
        }
        Ok(Change::batch(changes))
    })
}

/// Merges `voice`, or every voice after the first, into the first one in the bars of `range`,
/// on every staff that uses them.
pub(crate) fn clear(
    song: &mut Song,
    range: Selection,
    voice: Option<VoiceIndex>,
) -> Result<Change, ModelError> {
    let voices = cleared(voice);
    let last = range.last_measure();
    let staves = staves(song, range, VoiceIndex::new(0));
    song.keep_sync_points(|song| {
        let mut changes: Vec<Change> = Vec::new();
        for at in staves {
            if !is_used(song, at, last, &voices) {
                continue;
            }
            match song.clear_voices(at, last, &voices) {
                Ok(change) => changes.push(change),
                Err(error) => {
                    for change in changes.iter().rev() {
                        let _ = song.revert(change);
                    }
                    return Err(error);
                }
            }
        }
        if changes.is_empty() {
            return Err(ModelError::Invalid(clear_problem(voice)));
        }
        Ok(Change::batch(changes))
    })
}

/// The voices `Command::ClearVoices` empties: `voice`, or every one after the first.
fn cleared(voice: Option<VoiceIndex>) -> Vec<VoiceIndex> {
    match voice {
        Some(voice) => vec![voice],
        None => [1, 2, 3].map(VoiceIndex::new).to_vec(),
    }
}

fn clear_problem(voice: Option<VoiceIndex>) -> String {
    match voice {
        Some(voice) if voice.get() == 0 => "the other voices are merged into voice 1".to_owned(),
        Some(voice) => format!("{voice} is not used there"),
        None => "only voice 1 is used there".to_owned(),
    }
}

/// Whether one of `voices` after the first has beats, notes or rests, from `at` to `last`.
fn is_used(
    song: &Song,
    at: BeatPosition,
    last: gscore_model::MeasureIndex,
    voices: &[VoiceIndex],
) -> bool {
    let end = last.get().saturating_add(1).min(song.measure_count());
    (at.measure.get()..end).any(|measure| {
        let bar = song.measure_at(BeatPosition {
            measure: gscore_model::MeasureIndex::new(measure),
            ..at
        });
        bar.is_some_and(|bar| {
            let mut voices = voices.iter().filter(|voice| voice.get() > 0);
            voices.any(|voice| bar.voice(*voice).is_some_and(|voice| !voice.is_empty()))
        })
    })
}

/// Why nothing would be swapped: the first staff's reason, when no staff has any notes.
fn swap_problem(
    song: &Song,
    range: Selection,
    from: VoiceIndex,
    to: VoiceIndex,
) -> Option<ModelError> {
    let last = range.last_measure();
    let mut first = None;
    for at in staves(song, range, from) {
        let problem = song.voice_swap_problem(at, last, to)?;
        first = first.or(Some(problem));
    }
    first.or_else(|| Some(ModelError::Invalid("no bar there".to_owned())))
}

/// When the beat at `at` starts in its bar; the bar's start for a beat that is not there.
fn onset(song: &Song, at: BeatPosition) -> Duration {
    let onset = song.beat_onset(at).ok().flatten();
    onset.unwrap_or(Duration::ZERO)
}

/// The beat of the voice of `at` that sounds or rests at `time` in its bar.
fn beat_at(song: &Song, at: BeatPosition, time: Duration) -> BeatIndex {
    let bar = song.measure_at(at);
    let voice = bar.as_ref().and_then(|bar| bar.voice(at.voice));
    let mut found = BeatIndex::new(0);
    let mut onset = Duration::ZERO;
    for beat in voice.iter().flat_map(|voice| voice.beats()) {
        if beat.is_grace() || beat.kind() == BeatKind::Empty {
            continue;
        }
        if onset > time {
            break;
        }
        found = beat.index();
        let length = beat.duration().ok();
        let Some(next) = length.and_then(|length| onset.checked_add(length).ok()) else {
            break;
        };
        onset = next;
    }
    found
}

impl Cursor {
    /// The cursor in `voice`, on its beat at the same time.
    pub fn in_voice(mut self, song: &Song, voice: VoiceIndex) -> Cursor {
        let time = onset(song, self.position());
        self.voice = voice;
        self.beat = beat_at(song, self.position(), time);
        self
    }
}

impl TabEditor {
    /// Runs an action about the voices at the cursor or on the selection.
    pub(crate) fn perform_voice(&mut self, action: VoiceAction) -> Result<Outcome, EditError> {
        let (cursor, selection) = (self.cursor(), self.selection());
        let command = match action {
            VoiceAction::Choose(voice) => {
                if voice == cursor.voice {
                    return Ok(Outcome::Nothing);
                }
                self.choose_voice(voice);
                return Ok(Outcome::Moved);
            }
            VoiceAction::Move(to) => Command::voice_move(cursor, selection, to),
            VoiceAction::Swap(to) => Command::voice_swap(cursor, selection, to),
            VoiceAction::Multivoice => Command::SetMultiVoice {
                on: !self.song().multi_voice(),
            },
        };
        self.execute_command(command)
    }

    /// The cursor goes to `voice`, to its beat at the same time. The selected beats, which
    /// are of one voice, are let go; selected bars stay.
    pub fn choose_voice(&mut self, voice: VoiceIndex) {
        let cursor = self.cursor().in_voice(self.song(), voice);
        if matches!(self.selection(), Some(Selection::Beats { .. })) {
            self.set_selection(None);
        }
        self.set_cursor(cursor);
    }

    /// Runs an edit that writes voices anew. The cursor and the selected beats stay in their
    /// voice, at the time they were at: their numbers change where rests come and go.
    pub(crate) fn execute_voices(
        &mut self,
        command: Command,
        merge: bool,
    ) -> Result<Outcome, EditError> {
        let cursor = self.cursor();
        let selection = self.selection();
        let place = |spot: BeatSpot, voice| BeatPosition {
            measure: spot.measure,
            beat: spot.beat,
            voice,
            ..cursor.position()
        };
        let time = |at| (at, onset(self.song(), at));
        let own = time(cursor.position());
        let mut places = self.places();
        let others: Vec<_> = self
            .cursors()
            .iter()
            .map(|at| time(at.position()))
            .collect();
        let ends = match selection {
            Some(Selection::Beats {
                voice,
                anchor,
                focus,
                ..
            }) => Some([anchor, focus].map(|spot| time(place(spot, voice)))),
            _ => None,
        };
        // The cursor goes along with the notes of a voice that is merged into the first one.
        let emptied = matches!(&command, Command::ClearVoices { voice, .. }
            if cleared(*voice).contains(&cursor.voice));
        let outcome = self.execute(command, cursor, merge)?;
        let now = |(at, time): (BeatPosition, Duration)| beat_at(self.song(), at, time);
        if self.has_several_cursors() {
            places.map(|cursor| {
                let at = cursor.position();
                let time = others.iter().find(|(other, _)| *other == at);
                Cursor {
                    beat: time.map_or(cursor.beat, |time| now(*time)),
                    ..*cursor
                }
            });
            self.go_to(places);
            return Ok(outcome);
        }
        let cursor = Cursor {
            beat: now(own),
            ..cursor
        };
        let selection = match (selection, ends) {
            (
                Some(Selection::Beats {
                    track,
                    staff,
                    voice,
                    ..
                }),
                Some([anchor, focus]),
            ) => {
                let spot = |at: (BeatPosition, Duration)| BeatSpot {
                    measure: at.0.measure,
                    beat: now(at),
                };
                Some(Selection::Beats {
                    track,
                    staff,
                    voice,
                    anchor: spot(anchor),
                    focus: spot(focus),
                })
            }
            (selection, _) => selection,
        };
        self.set_cursor(cursor);
        self.set_selection(selection);
        if emptied {
            self.choose_voice(VoiceIndex::new(0));
        }
        Ok(outcome)
    }
}

impl Command {
    /// The edit that moves the note at `cursor`, or the notes of `selection`, from the
    /// cursor's voice to `to`.
    pub fn voice_move(cursor: Cursor, selection: Option<Selection>, to: VoiceIndex) -> Self {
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
        let from = match range {
            Selection::Beats { voice, .. } => voice,
            Selection::Measures { .. } => cursor.voice,
        };
        Command::MoveToVoice {
            range,
            filter,
            from,
            to,
        }
    }

    /// The edit that swaps the cursor's voice with `to`, in the bars of `selection` or the
    /// cursor's.
    pub fn voice_swap(cursor: Cursor, selection: Option<Selection>, to: VoiceIndex) -> Self {
        let range = selection.unwrap_or(Selection::Measures {
            anchor: cursor.measure,
            focus: cursor.measure,
            track: Some(cursor.track),
        });
        let from = match range {
            Selection::Beats { voice, .. } => voice,
            Selection::Measures { .. } => cursor.voice,
        };
        Command::SwapVoices { range, from, to }
    }

    /// The edit that merges `voice`, or every voice after the first, into voice 1: in the
    /// selected bars, else in the cursor's whole track.
    pub fn voice_clear(
        song: &Song,
        cursor: Cursor,
        selection: Option<Selection>,
        voice: Option<VoiceIndex>,
    ) -> Self {
        let bars = selection.filter(|range| matches!(range, Selection::Measures { .. }));
        let range = bars.unwrap_or(Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(0),
            focus: gscore_model::MeasureIndex::new(song.measure_count().saturating_sub(1)),
            track: Some(cursor.track),
        });
        Command::ClearVoices { range, voice }
    }

    /// Whether it moves notes between voices, whose rests come and go with that.
    pub(crate) fn changes_voices(&self) -> bool {
        match self {
            Command::MoveToVoice { .. }
            | Command::SwapVoices { .. }
            | Command::ClearVoices { .. } => true,
            Command::Batch { commands } => commands.iter().any(Command::changes_voices),
            _ => false,
        }
    }

    /// Why this change of voice cannot be done on `song`; `None` when it can, and for any
    /// other command.
    pub fn voice_problem(&self, song: &Song) -> Option<String> {
        let problem = match self {
            Command::MoveToVoice {
                range,
                filter,
                from,
                to,
            } => song.voice_move_problem(&notes(song, *range, filter, *from), *to),
            Command::SwapVoices { range, from, to } => swap_problem(song, *range, *from, *to),
            Command::ClearVoices { range, voice } => {
                let voices = cleared(*voice);
                let staves = staves(song, *range, VoiceIndex::new(0));
                let used = staves
                    .into_iter()
                    .any(|at| is_used(song, at, range.last_measure(), &voices));
                (!used).then(|| ModelError::Invalid(clear_problem(*voice)))
            }
            _ => None,
        };
        problem.map(|error| match error {
            ModelError::Invalid(text) => text,
            other => other.to_string(),
        })
    }
}
