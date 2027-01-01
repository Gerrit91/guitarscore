//! Selection: a beat range in one track and voice (it may cross bar lines), or a range of
//! measures across every track; and the keyboard actions that make and use it.
//!
//! Copy and cut keep opaque model beats (`clipboard.rs`). Pasting inserts each voice's
//! run intact and groups the edit as one [`Command::Batch`], so an edit
//! (and its entry in the recovery journal) is one line and one undo step. Placeholder beats
//! (Guitar Pro's unused-voice fillers, which saving drops) are never selected or copied.

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, MeasureIndex, Song, StaffIndex, TrackIndex, VoiceIndex,
};

mod automation;
mod carry;
mod clipboard;
pub(crate) mod graces;
mod paste;
mod pieces;
mod pitch;

pub(crate) use clipboard::Clip;
pub use clipboard::Clipboard;
pub use pitch::SamePitch;

use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::tab_editor::{Outcome, TabEditor};

/// What a paste of bars takes from the copied bars besides their notes: how many times
/// they are pasted, and which of the bars' own attributes come along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteOptions {
    /// How many times the copied bars are pasted (1 to [`MAX_PASTE_COPIES`]).
    pub copies: usize,
    /// Take the copied bars' time signatures.
    pub time_signatures: bool,
    /// Take their tempo changes.
    pub tempo: bool,
    /// Take their volume, pan and sound changes, and the master's when every track was
    /// copied.
    pub automations: bool,
    /// Take their section markers.
    pub sections: bool,
    /// Take their beat texts.
    pub texts: bool,
    /// Write the notes into this voice and leave the others there alone; the copied bars
    /// may then have notes in one voice only. `None`: every voice is replaced by its own.
    pub into_voice: Option<VoiceIndex>,
    /// Keep the notes' pitch on a track with other strings, not their frets
    /// ([`TabEditor::paste_keeping_pitch`]).
    pub keep_pitch: bool,
}

/// Most times copied bars are pasted at once (a typed number is capped here).
pub const MAX_PASTE_COPIES: usize = 64;

impl Default for PasteOptions {
    fn default() -> Self {
        PasteOptions {
            copies: 1,
            time_signatures: true,
            tempo: true,
            automations: true,
            sections: true,
            texts: true,
            into_voice: None,
            keep_pitch: false,
        }
    }
}

impl PasteOptions {
    /// The same options with `copies` kept within 1 to [`MAX_PASTE_COPIES`].
    pub fn with_copies(mut self, copies: usize) -> Self {
        self.copies = copies.clamp(1, MAX_PASTE_COPIES);
        self
    }
}

/// One beat of a voice, as an end of a beat selection. Spots order by measure, then beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BeatSpot {
    /// The measure.
    pub measure: MeasureIndex,
    /// The beat in the measure's voice.
    pub beat: BeatIndex,
}

impl BeatSpot {
    /// The spot of `cursor`'s beat.
    pub fn of(cursor: Cursor) -> Self {
        BeatSpot {
            measure: cursor.measure,
            beat: cursor.beat,
        }
    }
}

/// What is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// A range of whole beats in one track and voice (inclusive, either direction), possibly
    /// over several measures.
    Beats {
        /// The track.
        track: TrackIndex,
        /// Which staff of it (0 for most tracks).
        staff: StaffIndex,
        /// The voice.
        voice: VoiceIndex,
        /// Where the selection started.
        anchor: BeatSpot,
        /// Where it ends now.
        focus: BeatSpot,
    },
    /// A range of whole measures, in one track or in every track.
    Measures {
        /// Where the selection started.
        anchor: MeasureIndex,
        /// Where it ends now.
        focus: MeasureIndex,
        /// The one selected track, or `None` for every track.
        track: Option<TrackIndex>,
    },
}

impl Selection {
    /// The first selected measure.
    pub fn first_measure(self) -> MeasureIndex {
        match self {
            Selection::Beats { anchor, focus, .. } => anchor.min(focus).measure,
            Selection::Measures { anchor, focus, .. } => anchor.min(focus),
        }
    }

    /// The last selected measure.
    pub fn last_measure(self) -> MeasureIndex {
        match self {
            Selection::Beats { anchor, focus, .. } => anchor.max(focus).measure,
            Selection::Measures { anchor, focus, .. } => anchor.max(focus),
        }
    }

    /// Every selected beat that exists in `song`, in order: for a beat selection, its beats
    /// of the one voice; for a measure selection, every beat of every track and voice in
    /// those measures. Placeholder beats are left out.
    pub fn positions(self, song: &Song) -> Vec<BeatPosition> {
        let mut positions = Vec::new();
        let mut push_measure = |track: TrackIndex,
                                staff: StaffIndex,
                                measure: MeasureIndex,
                                voice: VoiceIndex,
                                from: usize,
                                to: Option<usize>| {
            let Some(view) = song
                .staff(track, staff)
                .and_then(|t| t.measure(measure))
                .and_then(|m| m.voice(voice))
            else {
                return;
            };
            for (index, beat) in view.beats().enumerate() {
                let inside = index >= from && to.is_none_or(|to| index <= to);
                if inside && beat.kind() != BeatKind::Empty && !beat.is_grace() {
                    positions.push(BeatPosition {
                        track,
                        staff,
                        measure,
                        voice,
                        beat: BeatIndex::new(index),
                    });
                }
            }
        };
        match self {
            Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            } => {
                let first = anchor.min(focus);
                let last = anchor.max(focus);
                let count = song.measure_count();
                for index in first.measure.get()..=last.measure.get().min(count.saturating_sub(1)) {
                    let measure = MeasureIndex::new(index);
                    let from = if measure == first.measure {
                        first.beat.get()
                    } else {
                        0
                    };
                    let to = (measure == last.measure).then_some(last.beat.get());
                    push_measure(track, staff, measure, voice, from, to);
                }
            }
            Selection::Measures {
                anchor,
                focus,
                track,
            } => {
                let first = anchor.min(focus).get();
                let last = anchor.max(focus).get();
                let tracks: Vec<usize> = match track {
                    Some(track) if track.get() < song.track_count() => vec![track.get()],
                    Some(_) => Vec::new(),
                    None => (0..song.track_count()).collect(),
                };
                for track in tracks {
                    // Every staff of the track: a measure selection takes whole bars of
                    // the whole track.
                    let staves = song
                        .track(TrackIndex::new(track))
                        .map_or(1, |t| t.staff_count());
                    for staff in 0..staves {
                        for index in first..=last {
                            let measure = MeasureIndex::new(index);
                            let voices = song
                                .staff(TrackIndex::new(track), StaffIndex::new(staff))
                                .and_then(|t| t.measure(measure))
                                .map_or(0, |m| m.voices().len());
                            for voice in 0..voices {
                                push_measure(
                                    TrackIndex::new(track),
                                    StaffIndex::new(staff),
                                    measure,
                                    VoiceIndex::new(voice),
                                    0,
                                    None,
                                );
                            }
                        }
                    }
                }
            }
        }
        positions
    }
}

impl TabEditor {
    /// The current selection.
    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    /// Replaces the selection; `None` clears it.
    pub fn set_selection(&mut self, selection: Option<Selection>) {
        if selection.is_some() {
            self.keep_one_cursor();
        }
        self.selection = selection;
    }

    /// The anchor of a beat selection in the cursor's track and voice, if there is one.
    fn beat_anchor(&self) -> Option<BeatSpot> {
        match self.selection {
            Some(Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                ..
            }) if track == self.cursor.track
                && staff == self.cursor.staff
                && voice == self.cursor.voice =>
            {
                Some(anchor)
            }
            _ => None,
        }
    }

    /// Moves the cursor one beat (across bar lines, never adding beats) and extends the beat
    /// selection to it; without one, the selection starts at the beat the cursor was on.
    pub(crate) fn extend_selection(&mut self, forward: bool) -> Outcome {
        let anchor = self
            .beat_anchor()
            .unwrap_or_else(|| BeatSpot::of(self.cursor));
        let song = self.editor.song();
        if forward {
            self.cursor.right(song);
        } else {
            self.cursor.left(song);
        }
        self.selection = Some(Selection::Beats {
            track: self.cursor.track,
            staff: self.cursor.staff,
            voice: self.cursor.voice,
            anchor,
            focus: BeatSpot::of(self.cursor),
        });
        Outcome::Moved
    }

    /// Moves the cursor to `spot` (a beat of the cursor's track and voice) and extends the
    /// beat selection to it; without one, the selection starts at the beat the cursor was
    /// on. What Shift+Up and Shift+Down do with the beat the page's layout found on the
    /// neighbouring line (see [`crate::Request::SelectLine`]).
    pub fn extend_selection_to_spot(&mut self, spot: BeatSpot) -> Outcome {
        let anchor = self
            .beat_anchor()
            .unwrap_or_else(|| BeatSpot::of(self.cursor));
        let song = self.editor.song();
        if spot.measure.get() >= song.measure_count() {
            return Outcome::Nothing;
        }
        self.cursor.measure = spot.measure;
        self.cursor.beat = spot.beat;
        self.cursor.clamp(song);
        self.selection = Some(Selection::Beats {
            track: self.cursor.track,
            staff: self.cursor.staff,
            voice: self.cursor.voice,
            anchor,
            focus: BeatSpot::of(self.cursor),
        });
        Outcome::Moved
    }

    /// Moves the cursor to the track's first (`to_start`) or last beat and extends the
    /// beat selection to it, as Shift+Home and Shift+End do.
    pub(crate) fn extend_selection_to(&mut self, to_start: bool) -> Outcome {
        let anchor = self
            .beat_anchor()
            .unwrap_or_else(|| BeatSpot::of(self.cursor));
        let song = self.editor.song();
        if to_start {
            self.cursor.start_of_track(song);
        } else {
            self.cursor.end_of_track(song);
        }
        self.selection = Some(Selection::Beats {
            track: self.cursor.track,
            staff: self.cursor.staff,
            voice: self.cursor.voice,
            anchor,
            focus: BeatSpot::of(self.cursor),
        });
        Outcome::Moved
    }

    /// Selects the cursor's whole beat (every string), unless a beat selection in its voice
    /// already holds it.
    pub(crate) fn select_beat(&mut self) -> Outcome {
        let spot = BeatSpot::of(self.cursor);
        if let Some(Selection::Beats { anchor, focus, .. }) = self.selection
            && self.beat_anchor().is_some()
            && (anchor.min(focus)..=anchor.max(focus)).contains(&spot)
        {
            return Outcome::Nothing;
        }
        self.selection = Some(Selection::Beats {
            track: self.cursor.track,
            staff: self.cursor.staff,
            voice: self.cursor.voice,
            anchor: spot,
            focus: spot,
        });
        Outcome::Moved
    }

    /// Removes every note of the selected beats (they become rests), as one undo step. The
    /// selection stays. Beats without notes are left alone; when a beat selection holds
    /// only rests, the rests themselves are deleted (as Delete on one beat deletes a rest),
    /// so a second press after the notes became rests removes them.
    pub(crate) fn clear_selection(&mut self, selection: Selection) -> Result<Outcome, EditError> {
        let song = self.song();
        let positions = selection.positions(song);
        let commands: Vec<Command> = positions
            .iter()
            .filter(|at| {
                song.beat(**at)
                    .is_some_and(|beat| beat.notes().next().is_some())
            })
            .map(|&at| Command::SetBeatRest { at })
            .collect();
        if commands.is_empty() {
            return self.delete_selected_rests(selection, &positions);
        }
        self.execute(Command::Batch { commands }, self.cursor, false)
    }

    /// Deletes the beats at `positions` (all rests) of a beat selection, as one undo step:
    /// the last first, so the earlier ones keep their places. The cursor goes where the
    /// first one was and the selection ends. A measure selection is left alone (its bars
    /// are deleted as bars).
    fn delete_selected_rests(
        &mut self,
        selection: Selection,
        positions: &[BeatPosition],
    ) -> Result<Outcome, EditError> {
        let (Selection::Beats { .. }, Some(first)) = (selection, positions.first()) else {
            return Ok(Outcome::Nothing);
        };
        let commands: Vec<Command> = positions
            .iter()
            .rev()
            .map(|&at| Command::DeleteBeat { at })
            .collect();
        let after = Cursor {
            track: first.track,
            staff: first.staff,
            measure: first.measure,
            voice: first.voice,
            beat: first.beat,
            ..self.cursor
        };
        let outcome = self.execute(Command::Batch { commands }, after, false)?;
        self.selection = None;
        Ok(outcome)
    }
}
