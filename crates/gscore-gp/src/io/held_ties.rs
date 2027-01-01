//! GuitarScore addition: GP3-5 files may tie a note to one further back, over beats that do
//! not have its string. Guitar Pro 7 ties beat by beat: opening such a file, it puts a tied
//! note on every beat in between, as its own saves of old files show.

use std::collections::HashMap;

use crate::model::*;

/// A beat's place in a track: its measure and its index in the voice.
type Place = (usize, usize);

/// The last note on a string.
#[derive(Clone, Copy)]
struct Last {
    /// Its index among the voice's beats, placeholders left out.
    beat: usize,
    measure: usize,
    value: i16,
    velocity: i16,
}

/// Puts a tied note on every beat a tie passes over, in every voice. A rest in between is
/// held through too, as Guitar Pro does within a bar; a tie that passes over a rest and a bar
/// line stays as it is, and so does one that has no note to start from.
pub(crate) fn fill_ties(tracks: &mut [Track]) {
    for track in tracks {
        let voices = track.measures.iter().map(|m| m.voices.len()).max();
        for voice in 0..voices.unwrap_or(0) {
            // A rest one string is held through is none for the next string.
            while fill_voice(&mut track.measures, voice) {}
        }
    }
}

/// One pass over a voice; whether it put a note anywhere.
fn fill_voice(measures: &mut [Measure], voice: usize) -> bool {
    // The voice's beats so far, and whether each is a rest.
    let mut beats: Vec<(Place, bool)> = Vec::new();
    let mut last: HashMap<i8, Last> = HashMap::new();
    let mut held: Vec<(Place, Note)> = Vec::new();
    for (measure, own) in measures.iter().enumerate() {
        let own = own.voices.get(voice).into_iter().flat_map(|v| &v.beats);
        for (index, beat) in own.enumerate() {
            if beat.status == BeatStatus::Empty {
                continue;
            }
            let here = beats.len();
            beats.push(((measure, index), beat.status == BeatStatus::Rest));
            if beat.status != BeatStatus::Normal {
                continue;
            }
            for note in &beat.notes {
                if note.kind == NoteType::Tie
                    && let Some(from) = last.get(&note.string)
                {
                    let between = beats.get(from.beat.saturating_add(1)..here);
                    let between = between.unwrap_or_default();
                    let rests = between.iter().any(|&(_, rest)| rest);
                    if !rests || from.measure == measure {
                        held.extend(between.iter().map(|&(place, _)| {
                            let tied = Note {
                                string: note.string,
                                value: from.value,
                                velocity: from.velocity,
                                kind: NoteType::Tie,
                                ..Note::default()
                            };
                            (place, tied)
                        }));
                    }
                }
                let now = Last {
                    beat: here,
                    measure,
                    value: note.value,
                    velocity: note.velocity,
                };
                last.insert(note.string, now);
            }
        }
    }
    let filled = !held.is_empty();
    for ((measure, beat), note) in held {
        let beat = measures
            .get_mut(measure)
            .and_then(|measure| measure.voices.get_mut(voice))
            .and_then(|voice| voice.beats.get_mut(beat));
        if let Some(beat) = beat {
            beat.status = BeatStatus::Normal;
            // By string, as the files have them.
            let at = beat.notes.partition_point(|own| own.string < note.string);
            beat.notes.insert(at, note);
        }
    }
    filled
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn note(string: i8, value: i16, kind: NoteType) -> Note {
        Note {
            string,
            value,
            kind,
            ..Note::default()
        }
    }

    fn beat(notes: Vec<Note>) -> Beat {
        let status = if notes.is_empty() {
            BeatStatus::Rest
        } else {
            BeatStatus::Normal
        };
        Beat {
            notes,
            status,
            ..Beat::default()
        }
    }

    /// One track with a voice of these bars, filled: each beat's (string, fret, tied).
    fn filled(bars: Vec<Vec<Beat>>) -> Vec<Vec<(i8, i16, bool)>> {
        let bar = |beats| Measure {
            voices: vec![Voice {
                beats,
                ..Voice::default()
            }],
            ..Measure::default()
        };
        let mut tracks = vec![Track {
            measures: bars.into_iter().map(bar).collect(),
            ..Track::default()
        }];
        fill_ties(&mut tracks);
        let beats = tracks[0].measures.iter().flat_map(|m| &m.voices[0].beats);
        beats
            .map(|beat| {
                assert_eq!(beat.status == BeatStatus::Rest, beat.notes.is_empty());
                let notes = beat.notes.iter();
                notes
                    .map(|n| (n.string, n.value, n.kind == NoteType::Tie))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_note_is_held_on_every_beat_its_tie_passes_over() {
        use NoteType::{Normal, Tie};
        let bars = vec![
            vec![
                beat(vec![note(2, 7, Normal), note(3, 7, Normal)]),
                beat(vec![note(3, 8, Normal)]),
            ],
            vec![
                beat(vec![note(1, 5, Normal)]),
                beat(vec![note(2, 7, Tie), note(3, 7, Normal)]),
            ],
        ];
        assert_eq!(
            filled(bars),
            [
                vec![(2, 7, false), (3, 7, false)],
                vec![(2, 7, true), (3, 8, false)],
                vec![(1, 5, false), (2, 7, true)],
                vec![(2, 7, true), (3, 7, false)],
            ]
        );
    }

    #[test]
    fn a_rest_is_held_through_within_a_bar_only() {
        use NoteType::{Normal, Tie};
        let tie = || beat(vec![note(2, 3, Tie)]);
        let bars = vec![
            vec![beat(vec![note(2, 3, Normal)]), beat(Vec::new()), tie()],
            vec![beat(Vec::new()), tie()],
        ];
        let tied = vec![(2, 3, true)];
        assert_eq!(
            filled(bars),
            [
                vec![(2, 3, false)],
                tied.clone(),
                tied.clone(),
                Vec::new(),
                tied
            ]
        );
    }

    #[test]
    fn a_tie_from_the_beat_before_or_from_nothing_stays_as_it_is() {
        use NoteType::{Normal, Tie};
        let bars = vec![vec![
            beat(vec![note(4, 2, Tie)]),
            beat(vec![note(1, 3, Normal)]),
            beat(vec![note(1, 3, Tie)]),
        ]];
        assert_eq!(
            filled(bars),
            [vec![(4, 2, true)], vec![(1, 3, false)], vec![(1, 3, true)]]
        );
    }
}
