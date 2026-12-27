//! The ways to play a chord on a tuning, the easiest first.

use crate::chord_notes::{ChordNotes, ChordPart};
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

/// A way to lay a chord out over the strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Voicing {
    /// Any.
    #[default]
    All,
    /// Up to four different notes without the root, which the bass plays.
    Rootless,
    /// Root, third and seventh (or sixth) alone.
    Shell,
    /// Four notes as close as they get, the second from the top an octave lower.
    Drop2,
    /// The same with the third from the top.
    Drop3,
}

/// Which of a chord's shapes are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShapeFilter {
    /// How the notes are laid out.
    pub voicing: Voicing,
    /// Any note of the chord may be the lowest, not only the root.
    pub inversions: bool,
    /// The lowest string played, 1 for the highest string.
    pub from_string: Option<usize>,
    /// The highest note, in semitones above the root.
    pub top: Option<u8>,
}

impl ShapeFilter {
    /// `chord` with the notes this asks for; `None` when it has none to ask for.
    fn applied(&self, chord: &ChordNotes) -> Option<ChordNotes> {
        let mut chord = *chord;
        match self.voicing {
            Voicing::All | Voicing::Drop2 | Voicing::Drop3 => {}
            Voicing::Rootless => chord.set_out(0),
            Voicing::Shell => {
                let notes = chord.notes();
                let first = |of: &[u8]| of.iter().copied().find(|note| notes.contains(note));
                let shell = [0, first(&[4, 3, 5, 2])?, first(&[10, 11, 9])?];
                let bass = chord.bass;
                chord = ChordNotes::of_notes(chord.root, &shell);
                chord.bass = bass;
            }
        }
        Some(chord)
    }

    /// The most strings such a shape has.
    fn strings(&self) -> usize {
        match self.voicing {
            Voicing::All => usize::MAX,
            Voicing::Shell => 3,
            Voicing::Rootless | Voicing::Drop2 | Voicing::Drop3 => 4,
        }
    }

    /// Whether a shape that sounds `pitches` (from the lowest string) is one of these.
    fn fits(&self, pitches: &[u8], root: u8) -> bool {
        let mut sorted = pitches.to_vec();
        sorted.sort_unstable();
        let top = sorted.last().copied().unwrap_or(0);
        let above = (top % 12).wrapping_add(12).wrapping_sub(root) % 12;
        if self.top.is_some_and(|top| top != above) {
            return false;
        }
        match (self.voicing, sorted.as_slice()) {
            (Voicing::All, _) => true,
            (Voicing::Rootless, notes) => {
                let mut classes: Vec<u8> = notes.iter().map(|note| note % 12).collect();
                classes.sort_unstable();
                classes.dedup();
                classes.len() == notes.len() && notes.len() > 2
            }
            (Voicing::Shell, notes) => notes.len() == 3,
            (Voicing::Drop2 | Voicing::Drop3, &[dropped, low, middle, high]) => {
                let raised = dropped.saturating_add(12);
                let close = low < middle && middle < high && high.saturating_sub(low) < 12;
                let between = if self.voicing == Voicing::Drop2 {
                    middle < raised && raised < high
                } else {
                    low < raised && raised < middle
                };
                // Four different notes.
                close && between
            }
            _ => false,
        }
    }
}

/// The shapes for `chord` on the open strings `open`, the lowest first, up to fret `last`: for
/// each string its fret, 0 open and -1 not played. The easiest come first.
pub fn chord_shapes(
    chord: &ChordNotes,
    filter: &ShapeFilter,
    open: &[Pitch],
    last: u8,
) -> Vec<Vec<i8>> {
    let Some(chord) = filter.applied(chord) else {
        return Vec::new();
    };
    let class = |interval: &u8| interval.saturating_add(chord.root) % 12;
    let classes = |part: ChordPart| -> Vec<u8> {
        let notes = chord.with_part(part);
        notes.iter().map(class).collect()
    };
    let needed = classes(ChordPart::Must);
    let may = classes(ChordPart::May);
    let notes: Vec<u8> = needed.iter().chain(&may).copied().collect();
    if notes.is_empty() {
        return Vec::new();
    }
    // The dropped voicings have an inversion on every note.
    let dropped = matches!(filter.voicing, Voicing::Drop2 | Voicing::Drop3);
    let rootless = chord.part(0) == ChordPart::Out;
    let bass = match chord.bass {
        Some(bass) => vec![bass],
        None if filter.inversions || dropped || rootless => notes.clone(),
        None => vec![chord.root],
    };
    let mut search = Search {
        full: notes.len() > 2,
        needed,
        may,
        some: chord.some(),
        notes,
        bass,
        filter: *filter,
        root: chord.root,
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

/// The strings one finger lies over at the lowest fret of `frets` (from the lowest string, 0
/// open, -1 not played): the first and the last of them, and the fret. `None` where every
/// note has a finger of its own.
pub(crate) fn chord_barre(frets: &[i8]) -> Option<(usize, usize, i8)> {
    let start = frets.iter().copied().filter(|fret| *fret > 0).min()?;
    let (from, to) = barre_over(frets, start)?;
    let down = frets.iter().filter(|fret| **fret > 0).count();
    // An open chord with a finger for each note is played with them.
    let own_fingers = down <= FINGERS && frets.contains(&0);
    (!own_fingers).then_some((from, to, start))
}

/// The strings a finger can lie over at fret `start`, the lowest of `frets`, if it saves the
/// hand anything.
fn barre_over(frets: &[i8], start: i8) -> Option<(usize, usize)> {
    let strings = || frets.iter().copied().enumerate();
    let low = || strings().filter(|(_, fret)| *fret == start);
    let (from, to) = (low().next()?.0, low().next_back()?.0);
    let count = low().count();
    let open = strings().any(|(string, fret)| fret == 0 && (from..=to).contains(&string));
    let down = frets.iter().filter(|fret| **fret > 0).count();
    // Two strings at the nut take two fingers as easily.
    (count > 1 && !open && (count > 2 || down > 3 || start > 4)).then_some((from, to))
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
    /// Those that may be missing, and how many of them have to be there.
    may: Vec<u8>,
    some: usize,
    /// Whether it is more than a power chord, which is played on few strings.
    full: bool,
    /// The notes that may be the lowest.
    bass: Vec<u8>,
    filter: ShapeFilter,
    root: u8,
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
        let down = frets.iter().filter(|fret| **fret >= 0).count();
        let begun = down > 0;
        for fret in std::iter::once(0).chain(start..=end) {
            let fret = i8::try_from(fret).unwrap_or(i8::MAX);
            let Some(class) = self.class(string, fret) else {
                continue;
            };
            let fits = if begun {
                self.notes.contains(&class) || self.bass.contains(&class)
            } else {
                self.bass.contains(&class)
                    && self
                        .filter
                        .from_string
                        .is_none_or(|from| self.open.len().checked_sub(string) == Some(from))
            };
            // One string between the others may be silenced, no more.
            let silenced = begun && frets.last().is_some_and(|before| *before < 0);
            if fits && !(silenced && gap) && down < self.filter.strings() {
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
        let there = self.may.iter().filter(|note| classes.contains(note));
        if there.count() < self.some {
            return None;
        }
        let pitch = |(string, fret): (usize, i8)| {
            let fret = u8::try_from(fret).ok()?;
            self.open.get(string)?.checked_add(fret)
        };
        let pitches: Vec<u8> = played().filter_map(pitch).collect();
        if !self.filter.fits(&pitches, self.root) {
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
        let down = fingers.clone().count();
        let low = fingers.clone().filter(|fret| *fret == start).count();
        let barre = barre_over(frets, start).is_some();
        let needed = if barre {
            down.saturating_sub(low).saturating_add(1)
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
    use crate::chord_name::{CHORD_QUALITIES, ChordSymbol};

    const STANDARD: [u8; 6] = [40, 45, 50, 55, 59, 64];

    fn shapes_on(name: &str, open: &[u8]) -> Vec<String> {
        filtered(name, open, ShapeFilter::default())
    }

    fn filtered(name: &str, open: &[u8], filter: ShapeFilter) -> Vec<String> {
        let open: Vec<Pitch> = open
            .iter()
            .map(|&pitch| Pitch::new(pitch).unwrap())
            .collect();
        let shapes = chord_shapes(&ChordNotes::parse(name).unwrap(), &filter, &open, 24);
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
                    let found = chord_shapes(&symbol.into(), &ShapeFilter::default(), &open, 24);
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
    fn a_filter_leaves_the_voicings_asked_for() {
        let of = |name: &str, filter: ShapeFilter| filtered(name, &STANDARD, filter);
        let voicing = |voicing| ShapeFilter {
            voicing,
            ..ShapeFilter::default()
        };
        for (name, way, shape) in [
            ("Cmaj7", Voicing::Drop2, "xx5557"),
            ("Cmaj7", Voicing::Drop2, "x3545x"),
            ("Cmaj7", Voicing::Drop3, "8x998x"),
            ("Cmaj7", Voicing::Shell, "8x99xx"),
            ("Cmaj7", Voicing::Shell, "x324xx"),
            ("Dm7", Voicing::Shell, "x535xx"),
            ("G13", Voicing::Rootless, "xx3455"),
            ("A9", Voicing::Rootless, "xx5657"),
        ] {
            let found = of(name, voicing(way));
            assert!(
                found.contains(&shape.to_owned()),
                "{name} {way:?} {shape}: {found:?}"
            );
        }
        // A triad has no seventh for a shell and no four notes to drop one of.
        assert!(of("C", voicing(Voicing::Shell)).is_empty());
        assert!(of("C", voicing(Voicing::Drop2)).is_empty());
        let from_fourth = ShapeFilter {
            from_string: Some(4),
            ..voicing(Voicing::Drop2)
        };
        let found = of("Cmaj7", from_fourth);
        assert!(!found.is_empty());
        let on_four = |shape: &String| shape.starts_with("xx") && !shape.starts_with("xxx");
        assert!(found.iter().all(on_four), "{found:?}");
        // The fifth, G, on top.
        let open = STANDARD.map(|pitch| Pitch::new(pitch).unwrap());
        let fifth = ShapeFilter {
            top: Some(7),
            ..ShapeFilter::default()
        };
        let chord = ChordNotes::parse("Cmaj7").unwrap();
        let found = chord_shapes(&chord, &fifth, &open, 24);
        assert!(!found.is_empty());
        for shape in found {
            let sounds = shape.iter().zip(STANDARD).filter(|(fret, _)| **fret >= 0);
            let highest = sounds
                .map(|(fret, open)| open + u8::try_from(*fret).unwrap())
                .max();
            assert_eq!(highest.unwrap() % 12, 7, "{shape:?}");
        }
        let turned = ShapeFilter {
            inversions: true,
            ..ShapeFilter::default()
        };
        assert!(of("C", turned).contains(&"xx2010".to_owned()));
        assert!(!of("C", ShapeFilter::default()).contains(&"xx2010".to_owned()));
    }

    #[test]
    fn a_chord_with_changes_has_shapes_with_all_of_them() {
        // The Hendrix chord with a flat ninth more, and an altered one with two changes.
        for name in ["G7(b9,b13)", "C7(b9)", "Ebmaj7(b5,no3)", "G7alt"] {
            let chord = ChordNotes::parse(name).unwrap();
            let found = shapes(name);
            assert!(!found.is_empty(), "{name}");
            let open = STANDARD.map(|pitch| Pitch::new(pitch).unwrap());
            for shape in chord_shapes(&chord, &ShapeFilter::default(), &open, 24) {
                let sounds = shape.iter().zip(STANDARD).filter(|(fret, _)| **fret >= 0);
                let sounds: Vec<u8> = sounds
                    .map(|(fret, open)| {
                        (open + u8::try_from(*fret).unwrap() + 12 - chord.root) % 12
                    })
                    .collect();
                let must = chord.with_part(ChordPart::Must);
                assert!(
                    must.iter().all(|note| sounds.contains(note)),
                    "{name} {shape:?}"
                );
                if name == "G7alt" {
                    let altered = [1, 3, 6, 8].iter().filter(|note| sounds.contains(note));
                    assert!(altered.count() >= 2, "{shape:?}");
                }
            }
        }
    }

    #[test]
    fn a_finger_lies_over_the_strings_it_has_to() {
        assert_eq!(chord_barre(&[1, 3, 3, 2, 1, 1]), Some((0, 5, 1)));
        assert_eq!(chord_barre(&[-1, 2, 4, 4, 3, 2]), Some((1, 5, 2)));
        assert_eq!(chord_barre(&[-1, -1, 3, 2, 1, 1]), Some((4, 5, 1)));
        assert_eq!(chord_barre(&[-1, -1, 5, 5, 5, 7]), Some((2, 4, 5)));
        // Open chords have a finger for each note.
        for open in [
            [-1, 0, 2, 2, 2, 0],
            [0, 2, 2, 0, 0, 0],
            [-1, -1, 0, 2, 3, 2],
        ] {
            assert_eq!(chord_barre(&open), None);
        }
        assert_eq!(chord_barre(&[0, 0, 0, 0, 0, 0]), None);
        assert_eq!(chord_barre(&[]), None);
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
