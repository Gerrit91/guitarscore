//! Mordents and turns: a note played as a quick figure of itself and its neighbours in the
//! key, all on its string with one pick stroke.

use gscore_model::Ornament;

use crate::effects::QUARTER;
use crate::performance::Attack;
use crate::sounding::Sounding;

/// One quick note of a mordent, a 32nd, and of a turn, a 16th; shorter on a short note, so
/// that the whole figure fits.
const MORDENT_NOTE: u64 = QUARTER / 8;
const TURN_NOTE: u64 = QUARTER / 4;
/// Neither ever takes more than this share of the note for one quick note.
const NOTE_SHARE: u64 = 4;

/// An ornament to play and how far its neighbours are, in semitones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Figure {
    ornament: Ornament,
    above: u8,
    below: u8,
}

impl Figure {
    /// `ornament` on a note written at `pitch`, in the key with `key` sharps (or, below 0,
    /// flats): its neighbours are the key's next notes above and below.
    pub(super) fn new(ornament: Ornament, pitch: u8, key: i8) -> Figure {
        // Each sharp moves the major scale's tonic up a fifth.
        let tonic = i32::from(key).saturating_mul(7).rem_euclid(12);
        let in_key = |pitch: i32| {
            matches!(
                pitch.saturating_sub(tonic).rem_euclid(12),
                0 | 2 | 4 | 5 | 7 | 9 | 11
            )
        };
        let pitch = i32::from(pitch);
        // A scale's steps are one or two semitones.
        let step = |by: i32| {
            if in_key(pitch.saturating_add(by)) {
                1
            } else {
                2
            }
        };
        Figure {
            ornament,
            above: step(1),
            below: step(-1),
        }
    }

    /// The quick notes before the note itself is held, in semitones from it.
    fn quick(self) -> Vec<i16> {
        let above = i16::from(self.above);
        let below = i16::from(self.below).saturating_neg();
        match self.ornament {
            Ornament::UpperMordent => vec![0, above],
            Ornament::LowerMordent => vec![0, below],
            Ornament::Turn => vec![above, 0, below],
            Ornament::InvertedTurn => vec![below, 0, above],
        }
    }

    fn note_ticks(self) -> u64 {
        match self.ornament {
            Ornament::UpperMordent | Ornament::LowerMordent => MORDENT_NOTE,
            Ornament::Turn | Ornament::InvertedTurn => TURN_NOTE,
        }
    }
}

/// `value` moved by `semitones`, if it stays in range.
fn moved(value: u8, semitones: i16) -> Option<u8> {
    u8::try_from(i16::from(value).checked_add(semitones)?).ok()
}

/// Replaces the notes with an ornament by its notes: the quick ones, then the note itself
/// for the rest of its time.
pub(super) fn play(notes: Vec<Sounding>) -> Vec<Sounding> {
    let mut out = Vec::with_capacity(notes.len());
    for note in notes {
        let Some(figure) = note.ornament else {
            out.push(note);
            continue;
        };
        let note = Sounding {
            ornament: None,
            ..note
        };
        let length = note.end.saturating_sub(note.start);
        let step = figure.note_ticks().min(length / NOTE_SHARE);
        if step == 0 {
            out.push(note);
            continue;
        }
        let mut start = note.start;
        for semitones in figure.quick() {
            let end = start.saturating_add(step);
            out.push(Sounding {
                start,
                end,
                key: moved(note.key, semitones).unwrap_or(note.key),
                fret: note.fret.and_then(|fret| moved(fret, semitones)),
                // One pick stroke; the rest are hammered on and pulled off.
                attack: if start == note.start {
                    note.attack
                } else {
                    Attack::Legato
                },
                // What happens to the note happens to it once it is held.
                slide: None,
                bend: None,
                bend_curve: None,
                vibrato: None,
                vibrato_span: None,
                let_ring: false,
                ..note
            });
            start = end;
        }
        out.push(Sounding {
            start,
            attack: Attack::Legato,
            ..note
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(pitch: u8, key: i8) -> (u8, u8) {
        let figure = Figure::new(Ornament::Turn, pitch, key);
        (figure.above, figure.below)
    }

    #[test]
    fn the_neighbours_are_the_keys_next_notes() {
        // C major: E is a semitone under F, C a semitone over B, D has whole steps.
        assert_eq!(steps(64, 0), (1, 2));
        assert_eq!(steps(60, 0), (2, 1));
        assert_eq!(steps(62, 0), (2, 2));
        // G major has an F sharp, F major a B flat.
        assert_eq!(steps(64, 1), (2, 2));
        assert_eq!(steps(69, -1), (1, 2));
        // A note outside the key lies between two of its notes.
        assert_eq!(steps(61, 0), (1, 1));
    }
}
