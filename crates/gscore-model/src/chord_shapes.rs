//! The ways to play a chord on a tuning, the easiest first.

use crate::chord_name::{CHORD_QUALITIES, ChordSymbol};
use crate::position::Pitch;

/// How many frets a shape covers from its lowest finger, and the highest fret it starts at.
const COVERS: u8 = 4;
const HIGHEST_START: u8 = 15;
const FINGERS: usize = 4;
/// The most shapes returned, and the most steps the search takes (an instrument with many
/// strings has very many).
const MOST: usize = 60;
const STEPS: usize = 400_000;

// What makes a shape hard, against one finger more.
const BARRE: f32 = 1.0;
const STRETCH: f32 = 0.7;
const UP_THE_NECK: f32 = 0.15;
/// A string between two played ones that has to be kept quiet.
const SILENCED: f32 = 2.5;
/// A string over the shape, or under it, that is not to be struck.
const UNPLAYED_HIGH: f32 = 1.4;
const UNPLAYED_LOW: f32 = 0.5;
const THIN: f32 = 4.0;
/// A note of the chord left out.
const LEFT_OUT: f32 = 1.0;
/// An open string beside a finger up the neck, for each fret over the third.
const OPEN_BELOW: f32 = 0.9;
const LOW_FRETS: i8 = 3;
/// What a full shape without open strings is easier: it is the same all over the neck.
const MOVABLE: f32 = 1.2;
const MANY_STRINGS: usize = 5;

/// The shapes for `chord` on the open strings `open`, the lowest first, up to fret `last`: for
/// each string its fret, 0 open and -1 not played. The easiest come first.
pub fn chord_shapes(chord: ChordSymbol, open: &[Pitch], last: u8) -> Vec<Vec<i8>> {
    let Some(quality) = CHORD_QUALITIES.get(chord.quality) else {
        return Vec::new();
    };
    let above = |interval: &u8| interval.saturating_add(chord.root) % 12;
    let notes: Vec<u8> = quality.intervals.iter().map(above).collect();
    let needed = quality.intervals.iter();
    let needed = needed.filter(|interval| !quality.optional.contains(interval));
    let bass = chord.bass.unwrap_or(chord.root);
    let mut search = Search {
        needed: needed.map(above).collect(),
        full: notes.len() > 2,
        notes,
        bass,
        open: open.iter().map(|pitch| pitch.get()).collect(),
        steps: STEPS,
        found: Vec::new(),
    };
    for start in 1..=HIGHEST_START.min(last) {
        let end = start.saturating_add(COVERS).saturating_sub(1).min(last);
        search.next(&mut Vec::with_capacity(open.len()), start, end, false);
    }
    let mut found = search.found;
    found.sort_by(|a, b| a.hard.total_cmp(&b.hard));
    // One with a string less that is no easier for the hand says nothing new.
    let mut kept: Vec<Shape> = Vec::new();
    for shape in found {
        let covered = kept.iter().any(|other| {
            let mut pairs = other.frets.iter().zip(&shape.frets);
            other.fingers <= shape.fingers && pairs.all(|(more, own)| own == more || *own < 0)
        });
        if !covered || !search.full {
            kept.push(shape);
        }
        if kept.len() >= MOST {
            break;
        }
    }
    kept.into_iter().map(|shape| shape.frets).collect()
}

struct Shape {
    frets: Vec<i8>,
    fingers: usize,
    hard: f32,
}

struct Search {
    /// The pitch classes of the chord, and those a shape has to have.
    notes: Vec<u8>,
    needed: Vec<u8>,
    /// Whether it is more than a power chord, which is played on few strings.
    full: bool,
    bass: u8,
    /// The open strings, the lowest first.
    open: Vec<u8>,
    steps: usize,
    found: Vec<Shape>,
}

impl Search {
    fn class(&self, string: usize, fret: i8) -> Option<u8> {
        let fret = u8::try_from(fret).ok()?;
        Some(self.open.get(string)?.checked_add(fret)? % 12)
    }

    /// Tries everything on the string after those in `frets`, with fingers from fret `start`
    /// to `end`; `gap` when a string was silenced already.
    fn next(&mut self, frets: &mut Vec<i8>, start: u8, end: u8, gap: bool) {
        self.steps = self.steps.saturating_sub(1);
        if self.steps == 0 {
            return;
        }
        let string = frets.len();
        if string == self.open.len() {
            if let Some(shape) = self.shape(frets, start) {
                self.found.push(shape);
            }
            return;
        }
        let begun = frets.iter().any(|fret| *fret >= 0);
        for fret in std::iter::once(0).chain(start..=end) {
            let fret = i8::try_from(fret).unwrap_or(i8::MAX);
            let Some(class) = self.class(string, fret) else {
                continue;
            };
            let fits = if begun {
                self.notes.contains(&class) || class == self.bass
            } else {
                class == self.bass
            };
            // One string between the others may be silenced, no more.
            let silenced = begun && frets.last().is_some_and(|before| *before < 0);
            if fits && !(silenced && gap) {
                frets.push(fret);
                self.next(frets, start, end, gap || silenced);
                frets.pop();
            }
        }
        frets.push(-1);
        self.next(frets, start, end, gap);
        frets.pop();
    }

    /// `frets` as a shape whose lowest finger is on fret `start`, if it is this chord and a
    /// hand can play it.
    fn shape(&self, frets: &[i8], start: u8) -> Option<Shape> {
        let start = i8::try_from(start).ok()?;
        let fingers = frets.iter().copied().filter(|fret| *fret > 0);
        let lowest = fingers.clone().min();
        // A shape without fingers is found once, at the nut.
        if lowest.unwrap_or(1) != start {
            return None;
        }
        let strings = || frets.iter().copied().enumerate();
        let played = || strings().filter(|(_, fret)| *fret >= 0);
        let classes: Vec<u8> = played()
            .filter_map(|(string, fret)| self.class(string, fret))
            .collect();
        if !self.needed.iter().all(|note| classes.contains(note)) {
            return None;
        }
        let first = played().next()?.0;
        let last = played().next_back()?.0;
        let inside = |string: &usize| (first..=last).contains(string);
        let silenced = strings().filter(|(string, fret)| *fret < 0 && inside(string));
        let silenced = silenced.collect::<Vec<_>>();
        if silenced.len() > 1 {
            return None;
        }
        // One finger lies over all strings at the lowest fret, unless one between them is open.
        let low: Vec<usize> = strings()
            .filter(|(_, fret)| *fret == start)
            .map(|(string, _)| string)
            .collect();
        let over = low.first().zip(low.last());
        let barre = low.len() > 1
            && over.is_some_and(|(from, to)| {
                !strings().any(|(string, fret)| fret == 0 && (*from..=*to).contains(&string))
            });
        let down = fingers.clone().count();
        // Two strings at the nut take two fingers as easily.
        let barre = barre && (low.len() > 2 || down > 3 || start > 4);
        let needed = if barre {
            down.saturating_sub(low.len()).saturating_add(1)
        } else {
            down
        };
        if needed > FINGERS {
            return None;
        }
        let highest = fingers.max().unwrap_or(start);
        let stretch = highest.saturating_sub(start);
        let absent = self.notes.iter().filter(|note| !classes.contains(note));
        let count = |number: usize| u16::try_from(number).map_or(f32::MAX, f32::from);
        let mut hard = count(needed) + f32::from(stretch) * STRETCH;
        if barre {
            hard += BARRE;
        }
        if lowest.is_some() {
            hard += f32::from(start) * UP_THE_NECK;
            let open = played().filter(|(_, fret)| *fret == 0).count();
            let up = highest.saturating_sub(LOW_FRETS).max(0);
            hard += count(open) * f32::from(up) * OPEN_BELOW;
            if open == 0 && silenced.is_empty() && down >= MANY_STRINGS {
                hard -= MOVABLE;
            }
        }
        // The few strings of a power chord lie side by side.
        let silence = if self.full { SILENCED } else { 2.0 * SILENCED };
        hard += count(silenced.len()) * silence + count(absent.count()) * LEFT_OUT;
        // A shape on the three highest strings alone sounds thin.
        hard += count(first) * UNPLAYED_LOW + count(first.saturating_sub(2)) * THIN;
        let over = frets.len().saturating_sub(last).saturating_sub(1);
        hard += if self.full {
            count(over) * UNPLAYED_HIGH
        } else {
            // Three strings are a power chord; more only make it harder.
            count(played().count().abs_diff(3)) * UNPLAYED_HIGH
        };
        Some(Shape {
            frets: frets.to_vec(),
            fingers: needed,
            hard,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    const STANDARD: [u8; 6] = [40, 45, 50, 55, 59, 64];

    fn shapes_on(name: &str, open: &[u8]) -> Vec<String> {
        let open: Vec<Pitch> = open
            .iter()
            .map(|&pitch| Pitch::new(pitch).unwrap())
            .collect();
        let shapes = chord_shapes(ChordSymbol::parse(name).unwrap(), &open, 24);
        let written = |shape: &Vec<i8>| {
            let fret = |fret: &i8| match fret {
                -1 => "x".to_owned(),
                0..=9 => fret.to_string(),
                _ => format!("({fret})"),
            };
            shape.iter().map(fret).collect()
        };
        shapes.iter().map(written).collect()
    }

    fn shapes(name: &str) -> Vec<String> {
        shapes_on(name, &STANDARD)
    }

    #[test]
    fn the_first_shape_is_the_one_everybody_learns() {
        let first = |name| shapes(name)[0].clone();
        for (name, shape) in [
            ("C", "x32010"),
            ("A", "x02220"),
            ("G", "320003"),
            ("E", "022100"),
            ("D", "xx0232"),
            ("Am", "x02210"),
            ("Em", "022000"),
            ("Dm", "xx0231"),
            ("E7", "020100"),
            ("A7", "x02020"),
            ("D7", "xx0212"),
            ("Am7", "x02010"),
            ("Em7", "020000"),
            ("Cmaj7", "x32000"),
            ("Asus2", "x02200"),
            ("Dsus4", "xx0233"),
            ("F", "133211"),
            ("E5", "022xxx"),
            ("A5", "x022xx"),
        ] {
            assert_eq!(first(name), shape, "{name}: {:?}", &shapes(name)[..4]);
        }
    }

    #[test]
    fn barre_chords_and_other_positions_are_there() {
        assert!(shapes("C/G")[..3].contains(&"332010".to_owned()));
        for (name, shape) in [
            ("F", "133211"),
            ("F", "xx3211"),
            ("Bm", "x24432"),
            ("Bb", "x13331"),
            ("G", "355433"),
            ("C", "x35553"),
            ("C", "8(10)(10)988"),
            ("G5", "355xxx"),
            ("B7", "x21202"),
            ("E7#9", "07678x"),
            ("C/G", "332010"),
            ("D/F#", "200232"),
            ("Bm7b5", "x2323x"),
            ("C9", "x32330"),
        ] {
            let found = shapes(name);
            let at = found.iter().position(|own| own == shape);
            assert!(at.is_some(), "{name} {shape}: {at:?} {found:?}");
        }
    }

    #[test]
    fn every_shape_is_the_chord_and_can_be_played() {
        for root in 0..12 {
            for (quality, kind) in CHORD_QUALITIES.iter().enumerate() {
                for bass in [None, Some((root + 4) % 12)] {
                    let symbol = ChordSymbol {
                        root,
                        quality,
                        bass,
                    };
                    let open = STANDARD.map(|pitch| Pitch::new(pitch).unwrap());
                    let found = chord_shapes(symbol, &open, 24);
                    // Five notes over a sixth in the bass may be out of reach.
                    assert!(!found.is_empty() || bass.is_some(), "{}", symbol.name());
                    for shape in &found {
                        let sounds = shape.iter().zip(STANDARD).filter(|(fret, _)| **fret >= 0);
                        let sounds: Vec<u8> = sounds
                            .map(|(fret, open)| (open + u8::try_from(*fret).unwrap()) % 12)
                            .collect();
                        assert_eq!(sounds[0], bass.unwrap_or(root));
                        for interval in kind.intervals {
                            let there = sounds.contains(&((root + interval) % 12));
                            assert!(there || kind.optional.contains(interval));
                        }
                        let down = shape.iter().filter(|fret| **fret > 0);
                        let (low, high) = (down.clone().min(), down.max());
                        assert!(low.zip(high).is_none_or(|(low, high)| high - low <= 3));
                    }
                }
            }
        }
    }

    #[test]
    fn other_tunings_have_their_own_shapes() {
        // One finger, or none, in drop D and open G; a bass and a ukulele.
        assert_eq!(shapes_on("D5", &[38, 45, 50, 55, 59, 64])[0], "000xxx");
        assert_eq!(shapes_on("G/D", &[38, 43, 50, 55, 59, 62])[0], "000000");
        assert_eq!(shapes_on("G5", &[28, 33, 38, 43])[0], "355x");
        assert_eq!(shapes_on("C", &[60, 64, 67, 72])[0], "0000");
        // Many strings end in good time, none at all in nothing.
        let twelve: Vec<u8> = (0..12).map(|string| 28 + string * 4).collect();
        let _ = shapes_on("C13", &twelve);
        assert!(shapes_on("C", &[]).is_empty());
    }
}
