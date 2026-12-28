//! The chords a track shows over its beats, each once.

use crate::{BeatPosition, ChordDiagram, Song, TrackIndex};

/// A chord of a track and the beats it stands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedChord {
    /// The chord as its first beat shows it.
    pub diagram: ChordDiagram,
    /// Its beats, in the order of the score.
    pub places: Vec<BeatPosition>,
}

impl ChordDiagram {
    /// Whether `other` is the same chord: its name and its frets, whatever the fingers.
    pub fn same_chord(&self, other: &Self) -> bool {
        self.name.trim() == other.name.trim() && self.shape() == other.shape()
    }
}

impl Song {
    /// The chords over the beats of `track`, each once, in the order they first appear.
    pub fn chords_used(&self, track: TrackIndex) -> Vec<UsedChord> {
        let mut found = Vec::new();
        for staff in self
            .track(track)
            .iter()
            .flat_map(|track| track.all_staves())
        {
            for measure in staff.measures() {
                for voice in measure.voices() {
                    for beat in voice.beats() {
                        let Some(diagram) = beat.chord_diagram() else {
                            continue;
                        };
                        let at = BeatPosition {
                            track,
                            staff: staff.index(),
                            measure: measure.index(),
                            voice: voice.index(),
                            beat: beat.index(),
                        };
                        found.push((at, diagram));
                    }
                }
            }
        }
        // By bar, not staff by staff.
        found.sort_by_key(|(at, _)| at.measure);
        let mut chords: Vec<UsedChord> = Vec::new();
        for (at, diagram) in found {
            match chords
                .iter_mut()
                .find(|chord| chord.diagram.same_chord(&diagram))
            {
                Some(chord) => chord.places.push(at),
                None => chords.push(UsedChord {
                    diagram,
                    places: vec![at],
                }),
            }
        }
        chords
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, GUITAR_6};
    use crate::{BeatIndex, MeasureIndex, StaffIndex, VoiceIndex};

    #[test]
    fn each_chord_is_listed_once_where_it_first_appears() {
        let mut song = testing::song(&[GUITAR_6, GUITAR_6], 2).unwrap();
        let at = |track: usize, measure: usize, beat: usize| BeatPosition {
            track: TrackIndex::new(track),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(measure),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let am = ChordDiagram::of_shape("Am", &[-1, 0, 2, 2, 1, 0]);
        let high = ChordDiagram::of_shape("Am", &[5, 7, 7, 5, 5, 5]);
        let mut plain = am.clone();
        plain.fingers.clear();
        plain.show_fingers = false;
        for (at, chord) in [
            (at(0, 1, 0), &plain),
            (at(0, 0, 2), &high),
            (at(0, 0, 0), &am),
            (at(1, 0, 0), &high),
        ] {
            let _ = song.set_chord_diagram(at, Some(chord)).unwrap();
        }
        let used = song.chords_used(TrackIndex::new(0));
        assert_eq!(used.len(), 2);
        assert_eq!(used[0].diagram, am, "the fingers do not make it another");
        assert_eq!(used[0].places, [at(0, 0, 0), at(0, 1, 0)]);
        assert_eq!(used[1].diagram, high, "the same name in another place");
        assert!(song.chords_used(TrackIndex::new(9)).is_empty());
    }
}
