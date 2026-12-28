//! How a track's instrument is written: a guitar an octave above where it sounds, a B flat
//! trumpet two semitones. A per-track setting (see `Song::edit_track_settings`); the layout
//! cache keys a staff on it.

use super::super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::position::TrackIndex;
use crate::song::Song;

/// How far an instrument may sound from its written notes, in semitones and octaves.
const SEMITONES: std::ops::RangeInclusive<i32> = -11..=11;
/// See [`SEMITONES`].
const OCTAVES: std::ops::RangeInclusive<i32> = -3..=3;

/// How a track's instrument is written, as stored: semitones, octaves and whether they were
/// given at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NotationTranspose {
    chromatic: i32,
    octave: i32,
    set: bool,
}

impl NotationTranspose {
    pub(crate) fn of(track: &gscore_gp::Track) -> Self {
        NotationTranspose {
            chromatic: track.transpose_chromatic,
            octave: track.transpose_octave,
            set: track.transpose_set,
        }
    }

    /// Stores it in `track` and returns the one before.
    pub(crate) fn store(self, track: &mut gscore_gp::Track) -> Self {
        let previous = Self::of(track);
        track.transpose_chromatic = self.chromatic;
        track.transpose_octave = self.octave;
        track.transpose_set = self.set;
        previous
    }
}

impl Song {
    /// Whether the track's written pitch can be `chromatic` semitones and `octave` octaves:
    /// commands use it to decide whether they are enabled.
    pub fn check_notation_transposition(
        &self,
        at: TrackIndex,
        chromatic: i32,
        octave: i32,
    ) -> Result<(), ModelError> {
        let track = self
            .track(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such track")))?;
        if track.is_percussion() {
            return Err(ModelError::Invalid(format!(
                "{at}: a drum kit has no written pitch"
            )));
        }
        if !SEMITONES.contains(&chromatic) || !OCTAVES.contains(&octave) {
            return Err(ModelError::Invalid(format!(
                "an instrument sounds at most 11 semitones and 3 octaves from its notes, not \
                 {chromatic} and {octave}"
            )));
        }
        Ok(())
    }

    /// Sets how the track's instrument is written: it sounds `chromatic` semitones and
    /// `octave` octaves above the notes on its staff (-2 and 0 for a B flat trumpet, 0 and -1
    /// for a guitar). The tab and the sound stay.
    pub fn set_notation_transposition(
        &mut self,
        at: TrackIndex,
        chromatic: i32,
        octave: i32,
    ) -> Result<Change, ModelError> {
        self.check_notation_transposition(at, chromatic, octave)?;
        self.edit_track_settings(|inner| {
            let new = NotationTranspose {
                chromatic,
                octave,
                set: true,
            };
            let previous = new.store(track_mut(inner, at)?);
            Ok(Change {
                kind: ChangeKind::TrackNotationTranspose { at, previous },
            })
        })
    }
}
