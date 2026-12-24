//! Copy a beat intact. Only the model sees the underlying Guitar Pro data.

use super::{Change, ChangeKind, beat_size, beats::voice_in_or_create};
use crate::{BeatPosition, BeatView, Fret, ModelError, NoteValue, Song, StringNumber};

/// Music to paste, including properties that have no individual editing command.
/// Deserialization confers no trust. Insertion checks every beat against its target.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CopiedBeat(gscore_gp::Beat);

impl CopiedBeat {
    /// Copy the beat, leaving timing caches and the source editor's tie history behind.
    pub fn from_view(beat: &BeatView<'_>) -> Self {
        let mut copy = Self(beat.inner.clone());
        copy.detach();
        copy
    }

    fn detach(&mut self) {
        self.0.start = None;
        for note in &mut self.0.notes {
            note.tie_chain = 0;
            note.tie_filled = false;
        }
    }

    /// Omit the label above the beat for a paste without texts.
    pub fn clear_text(&mut self) {
        self.0.text.clear();
    }

    /// Whether this beat ornaments the next one.
    pub fn is_grace(&self) -> bool {
        self.0.grace
    }

    /// Whether the beat has notes that require a matching destination staff.
    pub fn has_notes(&self) -> bool {
        !self.0.notes.is_empty()
    }

    /// Check imported music without requiring its curves to be drawable in
    /// the point editor. Imported offsets can coincide or run backwards.
    pub fn validate(&self, strings: usize) -> Result<(), ModelError> {
        let beat = &self.0;
        NoteValue::from_gp(&beat.duration)?;
        if beat.status == gscore_gp::BeatStatus::Empty || beat.kept.placeholder {
            return Err(ModelError::Invalid(
                "cannot paste a placeholder beat".into(),
            ));
        }
        if beat.spacing.is_some_and(|s| !s.is_finite()) {
            return Err(ModelError::Invalid("invalid beat spacing".into()));
        }
        for note in &beat.notes {
            let string = StringNumber::from_gp(note.string)?;
            if usize::from(string.get()) > strings {
                return Err(ModelError::Invalid(format!(
                    "{string}, but the destination has {strings} string(s)"
                )));
            }
            Fret::from_gp(note.value)?;
            if !note.duration_percent.is_finite() {
                return Err(ModelError::Invalid(
                    "invalid note duration percentage".into(),
                ));
            }
        }
        for curve in beat
            .effect
            .tremolo_bar
            .iter()
            .chain(beat.notes.iter().filter_map(|n| n.effect.bend.as_ref()))
        {
            if curve.points.iter().any(|p| {
                p.position > crate::BEND_MAX_POSITION
                    || p.value.unsigned_abs() > crate::BEND_MAX_VALUE.unsigned_abs()
            }) {
                return Err(ModelError::Invalid(
                    "invalid pasted bend or whammy curve".into(),
                ));
            }
        }
        Ok(())
    }
}

impl Song {
    /// Insert one copied run into a single voice. A failed edit leaves the
    /// measure untouched. The surrounding batch owns deletions and bar headers.
    pub fn paste_beats(
        &mut self,
        at: BeatPosition,
        beats: &[CopiedBeat],
    ) -> Result<Change, ModelError> {
        let strings = self
            .staff(at.track, at.staff)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: missing destination staff")))?
            .string_count();
        if beats.is_empty() {
            return Err(ModelError::Invalid("nothing to paste".into()));
        }
        let mut retained = 0usize;
        for beat in beats {
            beat.validate(strings)?;
            retained = retained
                .saturating_add(beat_size(&beat.0))
                .saturating_add(beat.0.text.len());
        }
        self.keep_sync_points(|song| {
            let change = song.edit_measure_at(at, |measure| {
                let (voice, created_voice) = voice_in_or_create(measure, at)?;
                let index = at.beat.get();
                if index > voice.beats.len() {
                    return Err(ModelError::Invalid(format!(
                        "{at}: paste beyond end of voice"
                    )));
                }
                voice.beats.splice(
                    index..index,
                    beats.iter().cloned().map(|mut beat| {
                        beat.detach();
                        beat.0
                    }),
                );
                Ok(Change {
                    kind: ChangeKind::BeatInserted {
                        at,
                        created_voice,
                        count: beats.len(),
                        retained,
                    },
                })
            })?;
            super::beat_anchors::inserted(song, at, beats.len());
            Ok(change)
        })
    }
}
