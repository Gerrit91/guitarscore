//! Messages for the player's MIDI device at a point in a bar.

use gscore_gp::{MidiMessage, MidiPoint};

use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;
use crate::sound::clamp_position;

/// Points closer together than this (a share of the bar) are the same.
const SAME_PLACE: f32 = 6e-4;

impl Song {
    /// The points of `measure` of `track` where messages go to the player's MIDI device,
    /// in bar order.
    pub fn midi_points(&self, track: TrackIndex, measure: MeasureIndex) -> &[MidiPoint] {
        self.inner()
            .tracks
            .get(track.get())
            .and_then(|track| track.measures.get(measure.get()))
            .map_or(&[], |measure| measure.midi_points.as_slice())
    }

    /// Whether any track has such a point.
    pub fn has_midi_points(&self) -> bool {
        let tracks = self.inner().tracks.iter();
        tracks
            .flat_map(|track| &track.measures)
            .any(|measure| !measure.midi_points.is_empty())
    }

    /// Takes every such point away, without an undo step: the song is being read.
    pub fn clear_midi_points(&mut self) {
        if !self.has_midi_points() {
            return;
        }
        for track in &mut self.inner_mut().tracks {
            for measure in &mut track.measures {
                measure.midi_points.clear();
            }
        }
    }

    /// Sends `messages` at `position` (a share of the bar) in `measure` of `track`, instead
    /// of what was sent there; `None` takes the point away.
    pub fn set_midi_point(
        &mut self,
        at: TrackIndex,
        measure: MeasureIndex,
        position: f32,
        messages: Option<&[MidiMessage]>,
    ) -> Result<Change, ModelError> {
        let position = clamp_position(position);
        if messages.is_some_and(|messages| {
            messages.len() > MidiMessage::MOST || !messages.iter().all(|one| one.is_valid())
        }) {
            return Err(ModelError::Invalid(format!(
                "a point sends at most {} MIDI messages with values from 0 to 127",
                MidiMessage::MOST
            )));
        }
        self.edit_measure(at, measure, |bar| {
            let previous = bar.midi_points.clone();
            bar.midi_points
                .retain(|point| (point.position - position).abs() >= SAME_PLACE);
            if let Some(messages) = messages {
                bar.midi_points.push(MidiPoint {
                    position,
                    messages: messages.to_vec(),
                });
                bar.midi_points
                    .sort_by(|a, b| a.position.total_cmp(&b.position));
            }
            Ok(previous)
        })
        .map(|previous| Change {
            kind: ChangeKind::MidiPointsChanged {
                at,
                measure,
                previous,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::test_support::{GUITAR_6, measure, rest, song as test_song, track};
    use gscore_gp::MidiAction;

    #[test]
    fn a_point_is_set_replaced_taken_away_and_undone() {
        let bar = || measure((4, 4), vec![vec![rest(4)]]);
        let guitar = track("Guitar", GUITAR_6, vec![bar(), bar()]);
        let mut song = crate::interop::from_gp(test_song(vec![guitar])).expect("a song");
        let (at, bar) = (TrackIndex::new(0), MeasureIndex::new(1));
        let (lead, clean) = (
            [MidiMessage::new(1, MidiAction::Program(3))],
            [MidiMessage::new(1, MidiAction::Control(69, 0))],
        );
        let _ = song.set_midi_point(at, bar, 0.5, Some(&lead)).unwrap();
        let _ = song.set_midi_point(at, bar, 0.0, Some(&clean)).unwrap();
        let places = |song: &Song| -> Vec<(f32, Vec<MidiMessage>)> {
            let points = song.midi_points(at, bar).iter();
            points.map(|p| (p.position, p.messages.clone())).collect()
        };
        let both = vec![(0.0, clean.to_vec()), (0.5, lead.to_vec())];
        assert_eq!(places(&song), both);
        let change = song.set_midi_point(at, bar, 0.5, Some(&clean)).unwrap();
        assert_eq!(places(&song)[1].1, clean);
        song.revert(&change).unwrap();
        assert_eq!(places(&song), both);
        let change = song.set_midi_point(at, bar, 0.5, None).unwrap();
        assert_eq!(places(&song).len(), 1);
        song.revert(&change).unwrap();
        assert_eq!(places(&song), both);
        let wrong = [MidiMessage::new(1, MidiAction::Program(128))];
        assert!(song.set_midi_point(at, bar, 0.5, Some(&wrong)).is_err());
    }
}
