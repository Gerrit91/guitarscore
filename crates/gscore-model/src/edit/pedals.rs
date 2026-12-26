//! The sustain pedal: pressing and lifting it over a stretch of a track.

use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::pedal::{PedalSpan, PedalSpot, marks_of};
use crate::position::TrackIndex;
use crate::song::Song;

impl Song {
    /// Holds the sustain pedal of `track` down over `span` (pressed anew at its start), or
    /// with `down` off keeps it up there. Pedals held outside it stay.
    pub fn set_pedal(
        &mut self,
        at: TrackIndex,
        span: PedalSpan,
        down: bool,
    ) -> Result<Change, ModelError> {
        let bars = self.measure_count();
        let end = PedalSpot::end_of(bars.saturating_sub(1));
        if !span.start.is_before(span.end) || end.is_before(span.end) {
            return Err(ModelError::Invalid(
                "the pedal needs a stretch of the song to be held over".to_owned(),
            ));
        }
        let mut spans: Vec<PedalSpan> = self
            .pedal_spans(at)
            .into_iter()
            .flat_map(|held| held.without(span))
            .collect();
        if down {
            spans.push(span.tidy());
            spans.sort_by_key(|held| held.start.order());
        }
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let mut previous = Vec::new();
            for (bar, measure) in track.measures.iter_mut().enumerate() {
                let marks = marks_of(&spans, bar);
                if marks != measure.pedals {
                    previous.push((bar, std::mem::replace(&mut measure.pedals, marks)));
                }
            }
            Ok(Change {
                kind: ChangeKind::PedalsChanged { at, previous },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::test_support::{GUITAR_6, measure, rest, song as test_song, track};

    const TRACK: TrackIndex = TrackIndex::new(0);

    fn song() -> Song {
        let bar = || measure((4, 4), vec![vec![rest(4)]]);
        let piano = track("Piano", GUITAR_6, vec![bar(), bar(), bar()]);
        crate::interop::from_gp(test_song(vec![piano])).expect("a song")
    }

    fn span(from: (usize, f32), to: (usize, f32)) -> PedalSpan {
        PedalSpan {
            start: PedalSpot::new(from.0, from.1),
            end: PedalSpot::new(to.0, to.1),
        }
    }

    #[test]
    fn a_pedal_is_held_pressed_anew_cut_and_undone() {
        let mut song = song();
        let before = song.clone();
        let first = song.set_pedal(TRACK, span((0, 0.0), (1, 0.5)), true);
        let _ = song
            .set_pedal(TRACK, span((1, 0.5), (2, 1.0)), true)
            .unwrap();
        // One ends where the next starts: the pedal goes up and down there.
        assert_eq!(
            song.pedal_spans(TRACK),
            [span((0, 0.0), (1, 0.5)), span((1, 0.5), (2, 1.0))]
        );
        assert!(song.pedal_is_held(TRACK, span((0, 0.5), (1, 0.25))));

        // Off in the middle leaves the two ends.
        let cut = song
            .set_pedal(TRACK, span((0, 0.5), (1, 1.0)), false)
            .unwrap();
        assert_eq!(
            song.pedal_spans(TRACK),
            [span((0, 0.0), (0, 0.5)), span((2, 0.0), (2, 1.0))]
        );
        assert!(!song.pedal_is_held(TRACK, span((0, 0.0), (1, 0.5))));

        song.revert(&cut).unwrap();
        assert_eq!(song.pedal_spans(TRACK).len(), 2);
        let _ = song
            .set_pedal(TRACK, span((0, 0.0), (2, 1.0)), false)
            .unwrap();
        assert!(song.pedal_spans(TRACK).is_empty());
        assert!(first.is_ok());
        assert!(crate::compare::differences(&before, &song).is_empty());

        // Past the end, or nothing.
        assert!(
            song.set_pedal(TRACK, span((0, 0.0), (3, 0.5)), true)
                .is_err()
        );
        assert!(
            song.set_pedal(TRACK, span((1, 0.5), (1, 0.5)), true)
                .is_err()
        );
    }
}
