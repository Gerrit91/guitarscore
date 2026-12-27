//! Which tuning the tracks of a file without tablature were played in.
//!
//! The guitars of a song mostly share one, so it is looked for once: its lowest string is
//! the lowest note any of them plays, and whether that string is dropped by a whole tone
//! shows in the chords. A plain power chord is easy in either tuning and tells nothing; a
//! shape that needs a stretch in one of them does. Where the chords do not tell, it is the
//! tuning that is usual at that pitch. The bass follows the guitars an octave below.

use std::collections::BTreeSet;

use crate::io::smf::{Placement, tuning_for};
use crate::io::smf_choices::MidiInstrument;

/// The lowest string of a guitar and of a four-string bass in standard tuning.
const LOW_E: i16 = 40;
const HIGH_E: i16 = 64;
const LOW_BASS_E: i16 = 28;
/// From here down a bass has five strings.
const LOW_BASS_B: i16 = 23;
/// How far the open strings are above the lowest: in standard tuning, and with the lowest a
/// whole tone lower.
const GUITAR: [i16; 6] = [0, 5, 10, 15, 19, 24];
const DROPPED_GUITAR: [i16; 6] = [0, 7, 12, 17, 21, 26];
const BASS: [i16; 5] = [0, 5, 10, 15, 20];
const DROPPED_BASS: [i16; 5] = [0, 7, 12, 17, 22];
/// The lowest strings below E that are usual without a dropped string: E flat, C sharp and
/// B standard.
const USUALLY_STANDARD: [i16; 3] = [39, 37, 35];
const LAST_FRET: i16 = 24;
/// One in so many different chords is few.
const FEW: usize = 10;

// What a chord's shape costs, in tenths of a fret. Measured on tabs of known tunings.
/// The frets a hand covers at ease, and those it can stretch over.
const EASY: i16 = 2;
const WIDEST: i16 = 4;
const TOO_WIDE: i16 = 40;
/// Each string left out between the notes.
const SKIPPED: i16 = 3;
/// The most a chord costs, also one that cannot be played: a single odd one decides nothing.
const MOST: i16 = 5;

/// What a track plays, and on what.
pub(super) struct Played {
    pub(super) instrument: MidiInstrument,
    /// The pitches struck together, each chord once.
    pub(super) chords: BTreeSet<Vec<u8>>,
}

impl Played {
    fn pitches(&self) -> impl Iterator<Item = u8> {
        self.chords.iter().flatten().copied()
    }

    /// Whether no note is below `open` strings, the lowest first, and few are above their
    /// frets: a harmonic sounds higher than any fret.
    fn fits(&self, open: &[i16]) -> bool {
        let lowest = open.first().copied().unwrap_or(0);
        let highest = open.last().copied().unwrap_or(0).saturating_add(LAST_FRET);
        let high = |chord: &&Vec<u8>| chord.iter().any(|pitch| i16::from(*pitch) > highest);
        let above = self.chords.iter().filter(high).count();
        above.saturating_mul(FEW) <= self.chords.len()
            && self.pitches().all(|pitch| i16::from(pitch) >= lowest)
    }
}

/// The tuning for `track` of `tracks` on its instrument, from the lowest string up; empty for
/// one without strings.
pub(super) fn guess(tracks: &[Played], track: usize) -> Vec<u8> {
    let Some(own) = tracks.get(track) else {
        return Vec::new();
    };
    let bass = match own.instrument {
        MidiInstrument::Guitar => false,
        MidiInstrument::Bass => true,
        MidiInstrument::Drums | MidiInstrument::Notation => return Vec::new(),
    };
    let (low, dropped) = of_song(tracks);
    let shape: &[i16] = match (bass, dropped) {
        (false, false) => &GUITAR,
        (false, true) => &DROPPED_GUITAR,
        (true, false) => &BASS,
        (true, true) => &DROPPED_BASS,
    };
    let (low, strings) = if bass {
        let low = low.saturating_sub(12);
        (low, if low <= LOW_BASS_B { 5 } else { 4 })
    } else {
        (low, shape.len())
    };
    let shape = shape.iter().take(strings);
    let mut open: Vec<i16> = shape.map(|above| low.saturating_add(*above)).collect();
    if bass && !own.fits(&open) {
        // Lower than the guitars go: a fifth string.
        open = BASS.map(|above| LOW_BASS_B.saturating_add(above)).to_vec();
    }
    if !bass && !own.fits(&open) && low < LOW_E {
        // Higher than its strings go: the usual highest one over them.
        open.push(HIGH_E);
    }
    if own.fits(&open) {
        let open = open.into_iter();
        return open.map(|pitch| u8::try_from(pitch).unwrap_or(0)).collect();
    }
    let pitches: Vec<u8> = own.pitches().collect();
    let strings = tuning_for(bass, Placement::Strings, &pitches);
    let open = strings.iter().rev();
    open.map(|(_, pitch)| u8::try_from(*pitch).unwrap_or(0))
        .collect()
}

/// The lowest string of the song's guitars and whether it is dropped; without guitars, what
/// they would have over the bass.
fn of_song(tracks: &[Played]) -> (i16, bool) {
    let on = |instrument| {
        tracks
            .iter()
            .filter(move |own| own.instrument == instrument)
    };
    let guitars = || on(MidiInstrument::Guitar);
    // A note further down is moved by an octave.
    let reached = |lowest: i16| move |pitch: &i16| *pitch >= lowest.saturating_sub(12);
    let lowest = guitars()
        .flat_map(Played::pitches)
        .map(i16::from)
        .filter(reached(LOW_E))
        .min();
    let low = lowest.or_else(|| {
        let bass = on(MidiInstrument::Bass).flat_map(Played::pitches);
        let bass = bass.map(i16::from).filter(reached(LOW_BASS_E)).min();
        bass.map(|pitch| pitch.saturating_add(12))
    });
    let low = low.unwrap_or(LOW_E).min(LOW_E);
    if low >= LOW_E.saturating_sub(1) {
        return (low, false);
    }
    let (mut easier, mut chords) = (0_i64, 0_i64);
    for chord in guitars().flat_map(|own| &own.chords) {
        if (2..=GUITAR.len()).contains(&chord.len()) {
            let gain = cost(chord, low, GUITAR).saturating_sub(cost(chord, low, DROPPED_GUITAR));
            easier = easier.saturating_add(gain.into());
            chords = chords.saturating_add(1);
        }
    }
    // A hundredth of a fret for each chord.
    let dropped = if easier.saturating_abs().saturating_mul(10) > chords {
        easier > 0
    } else {
        !USUALLY_STANDARD.contains(&low)
    };
    (low, dropped)
}

/// What the easiest shape for `chord` costs on strings `above` the `low` one.
fn cost(chord: &[u8], low: i16, above: [i16; 6]) -> i16 {
    // Every choice of as many strings as there are notes, the lowest note on the lowest.
    let choices =
        (1_u8..64).filter(|strings| usize::try_from(strings.count_ones()) == Ok(chord.len()));
    let shapes = choices.filter_map(|strings| {
        let used = (0_u8..)
            .zip(above)
            .filter(|(string, _)| strings >> string & 1 == 1);
        let mut fingers: Option<(i16, i16)> = None;
        for (pitch, (_, above)) in chord.iter().zip(used) {
            let fret = i16::from(*pitch).checked_sub(low.checked_add(above)?)?;
            if !(0..=LAST_FRET).contains(&fret) {
                return None;
            }
            if fret > 0 {
                let (first, last) = fingers.unwrap_or((fret, fret));
                fingers = Some((first.min(fret), last.max(fret)));
            }
        }
        let spread = fingers.map_or(0, |(first, last)| last.saturating_sub(first));
        let over = |frets: i16| spread.saturating_sub(frets).max(0);
        let ends = 8_u32
            .saturating_sub(strings.leading_zeros())
            .saturating_sub(strings.trailing_zeros());
        let skipped = ends.saturating_sub(strings.count_ones());
        let skipped = i16::try_from(skipped).unwrap_or(0).saturating_mul(SKIPPED);
        let wide = over(WIDEST).saturating_mul(TOO_WIDE);
        Some(over(EASY).saturating_add(wide).saturating_add(skipped))
    });
    shapes.min().unwrap_or(MOST).min(MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn played(instrument: MidiInstrument, chords: &[&[u8]]) -> Played {
        Played {
            instrument,
            chords: chords.iter().map(|chord| chord.to_vec()).collect(),
        }
    }

    fn guitar(chords: &[&[u8]]) -> Played {
        played(MidiInstrument::Guitar, chords)
    }

    const DROP_A: [u8; 6] = [33, 40, 45, 50, 54, 59];
    const A_STANDARD: [u8; 6] = [33, 38, 43, 48, 52, 57];

    #[test]
    fn a_shape_that_is_easy_with_a_dropped_string_tells_it() {
        // One finger over three strings, and a ninth on top of it.
        let song = [guitar(&[&[33, 40, 45], &[36, 43, 48, 52], &[33, 40, 47]])];
        assert_eq!(guess(&song, 0), DROP_A);
        // Full barre chords in standard tuning, a fourth deeper than usual.
        let song = [guitar(&[
            &[35, 42, 47, 51, 54, 59],
            &[36, 43, 48, 52, 55, 60],
            &[33, 38],
        ])];
        assert_eq!(guess(&song, 0), A_STANDARD);
    }

    #[test]
    fn plain_power_chords_get_the_usual_tuning() {
        let on = |low: u8| guess(&[guitar(&[&[low], &[low + 3, low + 10, low + 15]])], 0);
        assert_eq!(on(40), [40, 45, 50, 55, 59, 64]);
        assert_eq!(on(39), [39, 44, 49, 54, 58, 63]);
        assert_eq!(on(38), [38, 45, 50, 55, 59, 64]);
        assert_eq!(on(35), [35, 40, 45, 50, 54, 59]);
        assert_eq!(on(33), DROP_A);
    }

    #[test]
    fn a_songs_tracks_share_the_tuning() {
        let song = [
            guitar(&[&[33, 40, 45]]),
            // A solo that never goes low.
            guitar(&[&[64], &[67], &[71]]),
            played(MidiInstrument::Bass, &[&[21], &[24]]),
            played(MidiInstrument::Notation, &[&[60]]),
            played(MidiInstrument::Drums, &[&[36]]),
        ];
        assert_eq!(guess(&song, 0), DROP_A);
        assert_eq!(guess(&song, 1), DROP_A);
        assert_eq!(guess(&song, 2), [21, 28, 33, 38, 43]);
        assert!(guess(&song, 3).is_empty() && guess(&song, 4).is_empty());
        assert!(guess(&song, 9).is_empty());
    }

    #[test]
    fn a_bass_has_the_strings_it_needs() {
        let bass = |low: u8| guess(&[played(MidiInstrument::Bass, &[&[low], &[45]])], 0);
        assert_eq!(bass(28), [28, 33, 38, 43]);
        assert_eq!(bass(26), [26, 33, 38, 43]);
        assert_eq!(bass(23), [23, 28, 33, 38, 43]);
        // Under a guitar in standard tuning.
        let song = [guitar(&[&[40]]), played(MidiInstrument::Bass, &[&[24]])];
        assert_eq!(guess(&song, 1), [23, 28, 33, 38, 43]);
    }

    #[test]
    fn a_few_high_harmonics_need_no_other_guitar() {
        let mut chords: Vec<Vec<u8>> = (40..60).map(|pitch| vec![pitch]).collect();
        chords.extend([vec![33, 40, 45], vec![88]]);
        let mut song = [Played {
            instrument: MidiInstrument::Guitar,
            chords: chords.into_iter().collect(),
        }];
        assert_eq!(guess(&song, 0), DROP_A);
        // Many are a guitar with a string more.
        song[0].chords.extend((84..88).map(|pitch| vec![pitch]));
        assert_eq!(guess(&song, 0), [33, 40, 45, 50, 54, 59, 64]);
    }

    #[test]
    fn notes_out_of_reach_harm_nothing() {
        for chords in [
            &[&[0_u8][..], &[127]][..],
            &[&[0, 1, 2, 3, 4, 5, 6, 7]],
            &[],
        ] {
            assert_eq!(guess(&[guitar(chords)], 0).len(), 6);
        }
    }
}
