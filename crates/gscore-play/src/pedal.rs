//! The sustain pedal: a note that ends while it is down rings on until it comes up.

use std::collections::HashMap;

use gscore_model::{Song, TrackIndex};

use crate::sequence::MeasureSpan;
use crate::sounding::Sounding;

/// A stretch of the performance the pedal is down over, in ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    down: u64,
    up: u64,
    /// Whether it is held on over the end of the measure.
    goes_on: bool,
}

/// Lets the notes of the performance's track `number` (the song's `track`) ring on while its
/// pedal is down: to where it comes up, or to where the same note is struck again. On an
/// instrument with strings to pluck, any next note on the string ends it.
pub(crate) fn hold(
    song: &Song,
    track: TrackIndex,
    number: usize,
    measures: &[MeasureSpan],
    notes: &mut [Sounding],
) {
    let held = held(song, track, measures);
    if held.is_empty() {
        return;
    }
    let Some(sound) = song.played_sound(track).filter(|sound| !sound.percussion) else {
        return;
    };
    // Guitars and basses, and banjo, shamisen, koto and the like.
    let plucked = matches!(sound.program, 24..=39 | 104..=107);
    let place = |note: &Sounding| if plucked { note.string } else { note.key };
    let mut order: Vec<usize> = notes
        .iter()
        .enumerate()
        .filter(|(_, note)| note.track == number)
        .map(|(index, _)| index)
        .collect();
    order.sort_by_key(|&index| notes.get(index).map_or(0, |note| note.start));
    // From the last note back: where the next one at each place starts.
    let mut next: HashMap<u8, u64> = HashMap::new();
    for index in order.into_iter().rev() {
        let Some(note) = notes.get_mut(index) else {
            continue;
        };
        let after = held.partition_point(|held| held.up <= note.end);
        if let Some(held) = held.get(after).filter(|held| held.down < note.end)
            && !note.dead
        {
            let struck = next.get(&place(note)).copied().unwrap_or(u64::MAX);
            note.end = held.up.min(struck).max(note.end);
        }
        next.insert(place(note), note.start);
    }
}

/// Where the pedal is down in the played `measures`, in order.
fn held(song: &Song, track: TrackIndex, measures: &[MeasureSpan]) -> Vec<Held> {
    let spans = song.pedal_spans(track);
    let mut all: Vec<Held> = Vec::new();
    for played in measures {
        let bar = played.measure.get();
        let length = played.end.saturating_sub(played.start) as f64;
        // The place may be written in thousandths of the bar.
        let tick = |position: f32| {
            let ticks = (f64::from(position) * length).round() as u64;
            played.start.saturating_add(ticks)
        };
        for span in &spans {
            if span.start.measure > bar || span.end.measure < bar {
                continue;
            }
            let comes_in = span.start.measure < bar;
            let goes_on = span.end.measure > bar;
            let part = Held {
                down: if comes_in {
                    played.start
                } else {
                    tick(span.start.position)
                },
                up: if goes_on {
                    played.end
                } else {
                    tick(span.end.position)
                },
                goes_on,
            };
            match all.last_mut() {
                Some(before) if before.goes_on && comes_in => {
                    before.up = part.up;
                    before.goes_on = goes_on;
                }
                _ if part.up > part.down => all.push(part),
                _ => {}
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )]
    use super::*;
    use gscore_model::{MeasureIndex, PedalSpan, PedalSpot, TimeSignature};

    const TRACK: TrackIndex = TrackIndex::new(0);

    fn played(order: &[usize]) -> Vec<MeasureSpan> {
        let bar = |(index, &measure): (usize, &usize)| MeasureSpan {
            measure: MeasureIndex::new(measure),
            start: index as u64 * 4000,
            end: (index as u64 + 1) * 4000,
            pause: 0,
            holds: Vec::new(),
            lead: 0,
            signature: TimeSignature::new(4, 4).unwrap(),
        };
        order.iter().enumerate().map(bar).collect()
    }

    fn song(program: u8) -> Song {
        let mut song = gscore_model::testing::song(&[&[64, 59, 55, 50, 45, 40]], 3).unwrap();
        let _ = song.set_track_program(TRACK, program).unwrap();
        let span = PedalSpan {
            start: PedalSpot::new(0, 0.5),
            end: PedalSpot::new(1, 0.25),
        };
        let _ = song.set_pedal(TRACK, span, true).unwrap();
        song
    }

    #[test]
    fn notes_ring_until_the_pedal_comes_up() {
        let song = song(0);
        let note = |key, start, end| Sounding::new(0, 1, key, 90, start, end);
        let mut notes = vec![
            note(60, 0, 1000),
            note(62, 1000, 2000),
            note(64, 2000, 3000),
            note(60, 2500, 2700),
            note(60, 3000, 3100),
            note(65, 4900, 5200),
        ];
        hold(&song, TRACK, 0, &played(&[0, 1, 2]), &mut notes);
        let ends: Vec<u64> = notes.iter().map(|note| note.end).collect();
        // The first two are over when it goes down; a note struck again ends the one before.
        assert_eq!(ends, [1000, 2000, 5000, 3000, 5000, 5200]);
    }

    #[test]
    fn a_guitar_string_rings_until_its_next_note() {
        let song = song(25);
        let mut notes = vec![
            Sounding::new(0, 1, 60, 90, 2000, 2500),
            Sounding::new(0, 1, 62, 90, 3000, 3500),
        ];
        hold(&song, TRACK, 0, &played(&[0, 1, 2]), &mut notes);
        assert_eq!((notes[0].end, notes[1].end), (3000, 5000));
    }

    #[test]
    fn a_jump_away_lifts_the_pedal() {
        let song = song(0);
        // Bar 1 is repeated: it is held to its end each time, and over the barline once.
        let held = held(&song, TRACK, &played(&[0, 0, 1]));
        let spans: Vec<(u64, u64)> = held.iter().map(|held| (held.down, held.up)).collect();
        assert_eq!(spans, [(2000, 4000), (6000, 9000)]);
    }
}
