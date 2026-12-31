//! Track tuning edits: the capo, the number of strings and one string's open pitch.
//!
//! A lower staff with the same strings follows (a guitar on a grand staff); one with strings of
//! its own (a keyboard's) keeps them.
//!
//! These are per-track settings, so they use [`Song::edit_track_settings`] and keep every
//! measure's layout stamp; the layout cache keys a track's layout on its string count,
//! tuning and capo, which makes it lay the affected measures out again.

use super::super::grand_staff::StavesBefore;
use super::super::{Change, ChangeKind, MAX_STRINGS, track_mut};
use crate::error::ModelError;
use crate::position::{Pitch, StaffIndex, StringNumber, TrackIndex};
use crate::song::Song;
use crate::tuning::MAX_TUNING_NAME;

/// Semitones between neighbouring strings when a track grows a lower one: the standard
/// fourth of guitar and bass tunings.
const FOURTH: i8 = 5;
/// The lowest string's pitch of a track that somehow has none (a validated song never
/// does), used as the starting point for added strings.
const FALLBACK_LOWEST: i8 = 40;

impl Song {
    /// Runs `edit`, which changes the tuning of the track's first staff, and gives the lower
    /// staves that had the same strings, or the same capo, the new ones.
    fn tune_staves(
        &mut self,
        at: TrackIndex,
        edit: impl FnOnce(&mut Self) -> Result<Change, ModelError>,
    ) -> Result<Change, ModelError> {
        let track = self.inner().tracks.get(at.get());
        let Some(track) = track.filter(|track| !track.staves.is_empty()) else {
            return edit(self);
        };
        let previous = Box::new(StavesBefore::of(track));
        let (strings, capo) = (track.strings.clone(), track.offset);
        let _ = edit(self)?;
        let change = self.edit_track_settings(|inner| {
            let track = track_mut(inner, at)?;
            for staff in &mut track.staves {
                if staff.strings == strings {
                    staff.strings.clone_from(&track.strings);
                    staff.has_tuning = track.has_tuning;
                    staff.tuning_label.clone_from(&track.tuning_label);
                }
                if staff.offset == capo {
                    staff.offset = track.offset;
                }
            }
            Ok(Change {
                kind: ChangeKind::Staves { at, previous },
            })
        })?;
        self.touch_all_measures();
        Ok(change)
    }

    /// The staves tuned as the first one is, with it.
    pub(in crate::edit) fn staves_tuned_alike(&self, at: TrackIndex) -> Vec<StaffIndex> {
        let Some(track) = self.inner().tracks.get(at.get()) else {
            return Vec::new();
        };
        let alike = (1..).zip(&track.staves);
        let alike = alike.filter(|(_, staff)| staff.strings == track.strings);
        std::iter::once(0)
            .chain(alike.map(|(staff, _)| staff))
            .map(StaffIndex::new)
            .collect()
    }

    /// Sets the capo fret (0 for no capo, up to 127).
    pub fn set_track_capo(&mut self, at: TrackIndex, capo: u8) -> Result<Change, ModelError> {
        if capo > 127 {
            return Err(ModelError::Invalid(format!(
                "capo {capo} is above the MIDI range"
            )));
        }
        self.tune_staves(at, |song| {
            song.edit_track_settings(|inner| {
                let track = track_mut(inner, at)?;
                let previous = track.offset;
                track.offset = i32::from(capo);
                Ok(Change {
                    kind: ChangeKind::TrackCapo { at, previous },
                })
            })
        })
    }

    /// Whether the track's string count can become `count`: 1 to [`MAX_STRINGS`], not the
    /// count it has, and no notes left on the strings that would go. Commands use this to
    /// decide whether they are enabled, so the answer always matches [`Self::set_track_strings`].
    pub fn check_track_strings(&self, at: TrackIndex, count: usize) -> Result<(), ModelError> {
        if !(1..=MAX_STRINGS).contains(&count) {
            return Err(ModelError::Invalid(format!(
                "{count} strings (supported: 1 to {MAX_STRINGS})"
            )));
        }
        let track = self
            .track(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such track")))?;
        let current = track.string_count();
        if count == current {
            return Err(ModelError::Invalid(format!(
                "the track already has {current} strings"
            )));
        }
        if count > current {
            // New strings go down in fourths from the lowest; none may fall below MIDI's
            // lowest note, or the song could no longer be saved.
            let lowest = track
                .staff_data()
                .strings
                .last()
                .map_or(FALLBACK_LOWEST, |(_, pitch)| *pitch);
            let added = i32::try_from(count.saturating_sub(current)).unwrap_or(i32::MAX);
            let new_lowest =
                i32::from(lowest).saturating_sub(added.saturating_mul(i32::from(FOURTH)));
            if new_lowest < 0 {
                return Err(ModelError::Invalid(format!(
                    "{count} strings tuned down in fourths would go below the lowest note \
                     there is; tune the lowest string higher first"
                )));
            }
        }
        if count < current {
            let staves = self.staves_tuned_alike(at).into_iter();
            let notes = staves
                .filter_map(|staff| track.on_staff(staff))
                .flat_map(|staff| staff.measures().collect::<Vec<_>>())
                .flat_map(|measure| measure.voices().collect::<Vec<_>>())
                .flat_map(|voice| voice.beats().collect::<Vec<_>>())
                .flat_map(|beat| beat.notes().collect::<Vec<_>>())
                .filter(|note| {
                    note.string()
                        .ok()
                        .is_some_and(|string| usize::from(string.get()) > count)
                })
                .count();
            if notes > 0 {
                return Err(ModelError::Invalid(format!(
                    "{notes} note(s) are on the strings that would be removed; clear them first"
                )));
            }
        }
        Ok(())
    }

    /// Changes the number of strings, keeping the existing ones. Going down removes the
    /// lowest strings, and is refused while notes are on them; going up adds lower strings
    /// in fourths, the usual way an extended-range instrument is tuned.
    pub fn set_track_strings(
        &mut self,
        at: TrackIndex,
        count: usize,
    ) -> Result<Change, ModelError> {
        self.check_track_strings(at, count)?;
        self.tune_staves(at, |song| {
            song.edit_track_settings(|inner| {
                let track = track_mut(inner, at)?;
                let previous = track.strings.clone();
                let previous_has_tuning = track.has_tuning;
                let previous_label = track.tuning_label.clone();
                let current = track.strings.len();
                if count > current {
                    let mut pitch = track
                        .strings
                        .last()
                        .map_or(FALLBACK_LOWEST, |(_, pitch)| *pitch);
                    for number in current..count {
                        pitch = pitch.saturating_sub(FOURTH);
                        let number = number.saturating_add(1);
                        let number = i8::try_from(number).map_err(|_| {
                            ModelError::Invalid(
                                "too many strings for a Guitar Pro track".to_owned(),
                            )
                        })?;
                        track.strings.push((number, pitch));
                    }
                } else {
                    track.strings.truncate(count);
                }
                // An explicit string count is a tuning the user set, even for a track whose
                // file had none (a vocal or piano track); the old name no longer fits.
                track.has_tuning = true;
                track.tuning_label = None;
                Ok(Change {
                    kind: ChangeKind::TrackStrings {
                        at,
                        previous,
                        previous_has_tuning,
                        previous_label,
                    },
                })
            })
        })
    }

    /// Names the track's tuning, as shown above the score and kept in Guitar Pro 7 files; an
    /// empty name leaves it to be named by its notes. A change of a string takes it away.
    pub fn set_track_tuning_name(
        &mut self,
        at: TrackIndex,
        name: &str,
    ) -> Result<Change, ModelError> {
        let name = name.trim();
        if name.chars().count() > MAX_TUNING_NAME {
            return Err(ModelError::Invalid(format!(
                "a tuning's name has at most {MAX_TUNING_NAME} letters"
            )));
        }
        if name.chars().any(char::is_control) {
            return Err(ModelError::Invalid(
                "a tuning's name is one line of text".to_owned(),
            ));
        }
        if self.track(at).is_some_and(|track| track.is_percussion()) {
            return Err(ModelError::Invalid(format!("{at} is a drum kit")));
        }
        self.tune_staves(at, |song| {
            song.edit_track_settings(|inner| {
                let track = track_mut(inner, at)?;
                let previous_label = track.tuning_label.take();
                let previous_has_tuning = track.has_tuning;
                if !name.is_empty() {
                    track.tuning_label = Some(name.to_owned());
                    track.has_tuning = true;
                }
                Ok(Change {
                    kind: ChangeKind::TrackStrings {
                        at,
                        previous: track.strings.clone(),
                        previous_has_tuning,
                        previous_label,
                    },
                })
            })
        })
    }

    /// Sets the open pitch of one string.
    pub fn set_track_string_pitch(
        &mut self,
        at: TrackIndex,
        string: StringNumber,
        pitch: Pitch,
    ) -> Result<Change, ModelError> {
        let value = i8::try_from(pitch.get())
            .map_err(|_| ModelError::Invalid(format!("pitch {pitch} is above MIDI's range")))?;
        self.tune_staves(at, |song| {
            song.edit_track_settings(|inner| {
                let track = track_mut(inner, at)?;
                let entry = track
                    .strings
                    .iter_mut()
                    .find(|(number, _)| u8::try_from(*number).ok() == Some(string.get()))
                    .ok_or_else(|| ModelError::Invalid(format!("{at} has no {string}")))?;
                let previous = entry.1;
                entry.1 = value;
                let previous_has_tuning = track.has_tuning;
                let previous_label = track.tuning_label.clone();
                // The user gave this track a tuning; a name from the file no longer describes it.
                track.has_tuning = true;
                track.tuning_label = None;
                Ok(Change {
                    kind: ChangeKind::TrackStringPitch {
                        at,
                        string,
                        previous,
                        previous_has_tuning,
                        previous_label,
                    },
                })
            })
        })
    }
}
