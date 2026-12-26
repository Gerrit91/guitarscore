//! Tempo changes anywhere in the song: setting and removing one point of a bar.

use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::metadata::MAX_TEMPO;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;

/// A tempo change at its place in the written song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoChange {
    /// The bar.
    pub measure: MeasureIndex,
    /// The place in the bar, in thousandths (1000 only at the song's end).
    pub place: u16,
    /// Quarter notes per minute.
    pub tempo: u32,
    /// Whether the tempo moves evenly from here to the next change.
    pub gradual: bool,
    /// Whether it is played and not shown.
    pub hidden: bool,
    /// What is written there, such as "rit."; empty for nothing.
    pub label: String,
    /// How the tempo is written, if not in whole quarters a minute.
    pub mark: Option<gscore_gp::TempoMark>,
}

impl Song {
    /// Every tempo change with its bar, in order. The song's start is one of them only when
    /// it is written there or moves gradually; [`Self::tempo`] is what the song starts with.
    pub fn tempo_changes(&self) -> Vec<TempoChange> {
        let places = self.inner().tempo_places().into_iter();
        places
            .map(|place| TempoChange {
                measure: MeasureIndex::new(place.bar),
                place: (place.position * 1000.0).round() as u16,
                tempo: place.tempo.max(1).unsigned_abs(),
                gradual: place.gradual,
                hidden: place.hidden,
                mark: place.mark.saying(place.tempo),
                label: place.name,
            })
            .collect()
    }

    /// Sets the tempo at `position` (a share) of `measure`: replaces a change at the same
    /// place, else adds one. At the song's start it is the song's tempo.
    pub fn set_tempo_point(
        &mut self,
        measure: MeasureIndex,
        position: f32,
        tempo: u32,
        gradual: bool,
    ) -> Result<Change, ModelError> {
        let tempo = i16::try_from(tempo)
            .ok()
            .filter(|_| (1..=MAX_TEMPO).contains(&tempo))
            .ok_or_else(|| {
                ModelError::Invalid(format!("tempo {tempo} (supported: 1 to {MAX_TEMPO} BPM)"))
            })?;
        self.edit_tempo_point(measure, position, Some((tempo, gradual)))
    }

    /// Removes the tempo change at `position` of `measure`, if there is one. The song's
    /// start keeps its tempo and only stops moving gradually.
    pub fn remove_tempo_point(
        &mut self,
        measure: MeasureIndex,
        position: f32,
    ) -> Result<Change, ModelError> {
        self.edit_tempo_point(measure, position, None)
    }

    /// Whether a tempo starts at `position` of `measure` that can have a label.
    pub fn has_tempo_at(&self, measure: MeasureIndex, position: f32) -> bool {
        let position = f64::from(crate::sound::clamp_position(position));
        self.inner().has_tempo_at(measure.get(), position)
    }

    /// Says what is written at the tempo change at `position` of `measure`: its label (empty
    /// for none), and whether the tempo is hidden in the score.
    pub fn set_tempo_sign(
        &mut self,
        measure: MeasureIndex,
        position: f32,
        label: &str,
        hidden: bool,
    ) -> Result<Change, ModelError> {
        let position = f64::from(crate::sound::clamp_position(position));
        let label = label.trim();
        let previous = self.edit_headers(|inner| {
            inner
                .edit_tempo_sign(measure.get(), position, label, hidden)
                .ok_or_else(|| ModelError::Invalid(format!("{measure}: no tempo change there")))
        })?;
        self.touch_tempo(measure);
        Ok(Change {
            kind: ChangeKind::TempoPoint {
                measure,
                previous: Box::new(previous),
            },
        })
    }

    /// The label of the song's own tempo, such as "Moderato"; empty for none.
    pub fn tempo_label(&self) -> &str {
        self.inner().gpif_tempo_text.as_deref().unwrap_or_default()
    }

    /// The song in its start tempo throughout: what plays while its tempo changes are
    /// switched off.
    pub fn without_tempo_changes(&self) -> Result<Self, ModelError> {
        let mut song = self.clone();
        for change in self.tempo_changes() {
            let position = f32::from(change.place) / 1000.0;
            let _ = song.remove_tempo_point(change.measure, position)?;
        }
        Ok(song)
    }

    fn edit_tempo_point(
        &mut self,
        measure: MeasureIndex,
        position: f32,
        to: Option<(i16, bool)>,
    ) -> Result<Change, ModelError> {
        let position = f64::from(crate::sound::clamp_position(position));
        let previous = self.edit_headers(|inner| {
            inner
                .edit_tempo_point(measure.get(), position, to)
                .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))
        })?;
        self.touch_tempo(measure);
        Ok(Change {
            kind: ChangeKind::TempoPoint {
                measure,
                previous: Box::new(previous),
            },
        })
    }

    /// The bar's own layout shows its tempo, and so may the next one's.
    pub(super) fn touch_tempo(&mut self, measure: MeasureIndex) {
        for bar in [measure, MeasureIndex::new(measure.get().saturating_add(1))] {
            // There is no next bar at the song's end.
            let _ = self.edit_measure(TrackIndex::new(0), bar, |_| Ok(()));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::test_support::{GUITAR_6, measure, rest, song as test_song, track};

    /// Two bars of quarter rests in 4/4 and one in 3/4.
    fn song() -> Song {
        let bar = |beats: i8| {
            let rests = (0..beats).map(|_| rest(4)).collect();
            measure((beats, 4), vec![rests])
        };
        let guitar = track("Guitar", GUITAR_6, vec![bar(4), bar(4), bar(3)]);
        crate::interop::from_gp(test_song(vec![guitar])).expect("a song")
    }

    fn changes(song: &Song) -> Vec<(usize, u16, u32, bool)> {
        let changes = song.tempo_changes().into_iter();
        changes
            .map(|c| (c.measure.get(), c.place, c.tempo, c.gradual))
            .filter(|&(bar, place, _, gradual)| (bar, place) != (0, 0) || gradual)
            .collect()
    }

    #[test]
    fn without_its_changes_a_song_keeps_its_start_tempo() {
        let mut song = song();
        let start = song.tempo();
        for (bar, place) in [(0, 0.0), (0, 0.25), (1, 0.0), (1, 1.0 / 3.0), (2, 0.5)] {
            let at = MeasureIndex::new(bar);
            let _ = song.set_tempo_point(at, place, start + 30, true).unwrap();
        }
        let _ = song
            .set_tempo_point(MeasureIndex::new(0), 0.0, start, true)
            .unwrap();
        let level = song.without_tempo_changes().unwrap();
        assert_eq!(changes(&level), []);
        assert_eq!(level.measure_tempos(), [start; 3]);
        assert_eq!(changes(&song).len(), 5);
    }

    /// On a beat, between two, at a bar's start, at a third of a bar and at the song's start:
    /// each is set, replaced, removed and undone.
    #[test]
    fn a_tempo_is_set_replaced_removed_and_undone_anywhere() {
        let start = song().tempo();
        for (bar, place) in [(1, 500), (1, 430), (1, 0), (2, 333), (0, 250), (0, 0)] {
            let mut song = song();
            let before = song.clone();
            let at = MeasureIndex::new(bar);
            let position = f32::from(place) / 1000.0;
            let set = song.set_tempo_point(at, position, 90, true).unwrap();
            assert_eq!(changes(&song), [(bar, place, 90, true)], "{bar} {place}");
            let with_one = song.clone();
            let again = song.set_tempo_point(at, position, 140, true).unwrap();
            assert_eq!(changes(&song), [(bar, place, 140, true)]);
            song.revert(&again).unwrap();
            assert!(crate::differences(&with_one, &song).is_empty());
            let removed = song.remove_tempo_point(at, position).unwrap();
            assert!(changes(&song).is_empty(), "{:?}", changes(&song));
            let kept = if (bar, place) == (0, 0) { 90 } else { start };
            assert_eq!(song.tempo(), kept);
            song.revert(&removed).unwrap();
            song.revert(&set).unwrap();
            assert!(crate::differences(&before, &song).is_empty());
            assert_eq!(song.tempo(), start);
        }
        let mut song = song();
        assert!(
            song.set_tempo_point(MeasureIndex::new(3), 0.0, 90, false)
                .is_err()
        );
        assert!(
            song.set_tempo_point(MeasureIndex::new(1), 0.0, 0, false)
                .is_err()
        );
    }

    #[test]
    fn a_tempos_label_stays_with_it_and_is_undone() {
        let label = |song: &Song, bar, place| {
            let mut changes = song.tempo_changes().into_iter();
            let found = changes.find(|c| (c.measure.get(), c.place) == (bar, place));
            found.map(|change| (change.label, change.hidden))
        };
        for (bar, place) in [(1, 500), (1, 430), (1, 0), (2, 333)] {
            let mut song = song();
            let at = MeasureIndex::new(bar);
            let position = f32::from(place) / 1000.0;
            assert!(song.set_tempo_sign(at, position, "rit.", false).is_err());
            let _ = song.set_tempo_point(at, position, 90, true).unwrap();
            let set = song.set_tempo_sign(at, position, " rit. ", true).unwrap();
            let named = Some(("rit.".to_owned(), true));
            assert_eq!(label(&song, bar, place), named, "{bar} {place}");
            // Another tempo there keeps it; without a tempo it is gone.
            let _ = song.set_tempo_point(at, position, 80, false).unwrap();
            assert_eq!(label(&song, bar, place), named);
            let removed = song.remove_tempo_point(at, position).unwrap();
            let again = song.set_tempo_point(at, position, 80, false).unwrap();
            assert_eq!(label(&song, bar, place), Some((String::new(), false)));
            song.revert(&again).unwrap();
            song.revert(&removed).unwrap();
            assert_eq!(label(&song, bar, place), named);
            song.revert(&set).unwrap();
        }
        // The song's own tempo has one too.
        let mut song = song();
        let start = MeasureIndex::new(0);
        let set = song.set_tempo_sign(start, 0.0, "Moderato", true).unwrap();
        assert_eq!(
            (song.tempo_label(), song.tempo_is_hidden(start)),
            ("Moderato", true)
        );
        song.revert(&set).unwrap();
        assert_eq!(
            (song.tempo_label(), song.tempo_is_hidden(start)),
            ("", false)
        );
    }

    #[test]
    fn the_end_of_a_bar_is_the_next_ones_start() {
        let mut song = song();
        let _ = song
            .set_tempo_point(MeasureIndex::new(0), 1.0, 90, false)
            .unwrap();
        assert_eq!(changes(&song), [(1, 0, 90, false)]);
        assert_eq!(song.measure_tempos(), [song.tempo(), 90, 90]);
    }
}
