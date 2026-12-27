//! Which finger holds what in a chord shape: a suggestion for a shape without fingers, and
//! where one finger lies over several strings.
//!
//! Shapes run from the lowest string: a fret, 0 open, -1 not played.

use crate::chord_shapes::chord_barre;
use crate::techniques::Finger;

/// The fingers in the order they lie on the frets.
const HAND: [Finger; 4] = [Finger::Index, Finger::Middle, Finger::Ring, Finger::Little];

/// The fingers a hand would take for `frets`, one for each string that is held down. None at
/// all where four fingers are not enough.
pub fn chord_fingers(frets: &[i8]) -> Vec<Option<Finger>> {
    let mut fingers = vec![None; frets.len()];
    let Some(low) = frets.iter().copied().filter(|fret| *fret > 0).min() else {
        return fingers;
    };
    // What one finger holds: its fret and its strings.
    let mut held: Vec<(i8, Vec<usize>)> = Vec::new();
    let barre = chord_barre(frets);
    for (string, &fret) in frets.iter().enumerate().filter(|(_, fret)| **fret > 0) {
        let under_barre = barre.is_some_and(|(.., start)| fret == start);
        match held.iter_mut().find(|(own, _)| under_barre && *own == fret) {
            Some((_, strings)) => strings.push(string),
            None => held.push((fret, vec![string])),
        }
    }
    held.sort_by(|one, other| (one.0, &one.1).cmp(&(other.0, &other.1)));
    // Whether what the finger at `at` holds can go to the one before it, lying flat.
    let flat = |held: &[(i8, Vec<usize>)], at: usize| {
        let pair = (held.get(at.saturating_sub(1)), held.get(at));
        let (Some((fret, below)), Some((other, above))) = pair else {
            return false;
        };
        let from = below.last().copied().unwrap_or(0);
        let to = above.first().copied().unwrap_or(0);
        let between = frets.get(from..to).unwrap_or_default();
        at > 0 && fret == other && between.iter().all(|own| own >= fret)
    };
    // Too many for a finger each: another one lies flat, the highest first, and then over
    // all the strings it can take.
    while held.len() > HAND.len() {
        let Some(mut at) = (1..held.len()).rev().find(|&at| flat(&held, at)) else {
            return fingers;
        };
        while flat(&held, at) {
            let (_, strings) = held.remove(at);
            at = at.saturating_sub(1);
            if let Some((_, below)) = held.get_mut(at) {
                below.extend(strings);
            }
        }
    }
    // One or two fingers beside open strings keep the hand at the nut: Em is 2 and 3.
    let at_nut = held.len() <= 2 && frets.contains(&0) && low <= 3;
    let mut next = 0;
    let count = held.len();
    for (index, (fret, strings)) in held.iter().enumerate() {
        let from = if at_nut { 1 } else { low };
        // A finger for each fret, as long as there are enough for the rest.
        let reach = usize::try_from(fret.saturating_sub(from)).unwrap_or(0);
        let rest = count.saturating_sub(index);
        let finger = reach.max(next).min(HAND.len().saturating_sub(rest));
        next = finger.saturating_add(1);
        for string in strings {
            if let Some(slot) = fingers.get_mut(*string) {
                *slot = HAND.get(finger).copied();
            }
        }
    }
    fingers
}

/// Where one finger lies over several strings of `frets`: the first and the last of them, and
/// the fret. By the `fingers` where there are any, else where the shape asks for it.
pub fn chord_barres(frets: &[i8], fingers: &[Option<Finger>]) -> Vec<(usize, usize, i8)> {
    if fingers.iter().all(Option::is_none) {
        return chord_barre(frets).into_iter().collect();
    }
    let held = || {
        let strings = frets.iter().copied().zip(fingers).enumerate();
        strings.filter_map(|(string, (fret, finger))| Some((string, fret, (*finger)?)))
    };
    let mut barres = Vec::new();
    for (from, fret, finger) in held().filter(|(_, fret, _)| *fret > 0) {
        let same = |(_, other, own): &(usize, i8, Finger)| *other == fret && *own == finger;
        let first = held().find(|one| same(one)).map(|(string, ..)| string);
        let last = held().rfind(|one| same(one));
        if let Some((to, ..)) = last.filter(|(to, ..)| first == Some(from) && *to > from) {
            barres.push((from, to, fret));
        }
    }
    barres
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::techniques::Hand;

    fn fingered(frets: &[i8]) -> String {
        let fingers = chord_fingers(frets).into_iter();
        fingers
            .map(|finger| finger.map_or("-", |finger| finger.sign(Hand::Left)))
            .collect()
    }

    #[test]
    fn chords_get_the_fingers_a_hand_takes() {
        let known: [(&str, &[i8], &str); 14] = [
            ("C", &[-1, 3, 2, 0, 1, 0], "-32-1-"),
            ("D", &[-1, -1, 0, 2, 3, 2], "---132"),
            ("G", &[3, 2, 0, 0, 0, 3], "21---3"),
            ("A", &[-1, 0, 2, 2, 2, 0], "--123-"),
            ("Am", &[-1, 0, 2, 2, 1, 0], "--231-"),
            ("E", &[0, 2, 2, 1, 0, 0], "-231--"),
            ("Em", &[0, 2, 2, 0, 0, 0], "-23---"),
            ("Em7", &[0, 2, 0, 0, 0, 0], "-2----"),
            ("F", &[1, 3, 3, 2, 1, 1], "134211"),
            ("F#m7", &[2, 4, 2, 2, 2, 2], "131111"),
            ("B", &[-1, 2, 4, 4, 4, 2], "-12341"),
            ("Cm7", &[-1, 3, 5, 3, 4, 3], "-13121"),
            ("D9", &[-1, 5, 4, 5, 5, 5], "-21333"),
            ("A5", &[5, 7, 7, -1, -1, -1], "134---"),
        ];
        for (name, frets, fingers) in known {
            assert_eq!(fingered(frets), fingers, "{name}");
        }
        // No hand has five fingers on the neck.
        assert_eq!(fingered(&[1, 2, 3, 4, 5, 6]), "------");
        assert_eq!(fingered(&[0, 0, 0, 0, 0, 0]), "------");
        assert_eq!(fingered(&[]), "");
    }

    #[test]
    fn a_barre_is_where_a_finger_has_several_strings() {
        let f = [1, 3, 3, 2, 1, 1];
        assert_eq!(chord_barres(&f, &chord_fingers(&f)), [(0, 5, 1)]);
        assert_eq!(chord_barres(&f, &[]), [(0, 5, 1)], "without fingers, too");
        let d9 = [-1, 5, 4, 5, 5, 5];
        assert_eq!(chord_barres(&d9, &chord_fingers(&d9)), [(3, 5, 5)]);
        // A as three fingers, and with one.
        let a = [-1, 0, 2, 2, 2, 0];
        assert!(chord_barres(&a, &chord_fingers(&a)).is_empty());
        let flat = [
            None,
            None,
            Some(Finger::Index),
            Some(Finger::Index),
            Some(Finger::Index),
            None,
        ];
        assert_eq!(chord_barres(&a, &flat), [(2, 4, 2)]);
    }

    #[test]
    fn every_shape_listed_has_its_fingers() {
        use crate::{ChordNotes, Pitch, ShapeFilter, chord_shapes};
        let open = [40, 45, 50, 55, 59, 64].map(|pitch| Pitch::new(pitch).unwrap());
        for name in ["C", "F#m7b5", "Bbmaj7", "G7(b9,b13)", "Eb13", "Dm9"] {
            let chord = ChordNotes::parse(name).unwrap();
            for shape in chord_shapes(&chord, &ShapeFilter::default(), &open, 24) {
                let fingers = chord_fingers(&shape);
                for (string, fret) in shape.iter().enumerate() {
                    assert_eq!(fingers[string].is_some(), *fret > 0, "{name} {shape:?}");
                }
                // No finger is on two frets, and none crosses another.
                let mut held: Vec<_> = fingers
                    .iter()
                    .zip(&shape)
                    .filter_map(|(finger, fret)| {
                        Some((
                            HAND.iter().position(|own| Some(own) == finger.as_ref())?,
                            *fret,
                        ))
                    })
                    .collect();
                held.sort_unstable();
                held.dedup();
                assert!(
                    held.windows(2)
                        .all(|two| two[0].0 < two[1].0 && two[0].1 <= two[1].1)
                );
            }
        }
    }
}
