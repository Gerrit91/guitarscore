//! Chords and their names ("Am", "G7", "C/E"): named from their notes, and read.

use crate::position::Pitch;

/// Note names, with the flats and sharps chord symbols usually use.
const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// A kind of chord.
#[derive(Debug)]
pub struct ChordQuality {
    /// What is written after the root; the first is the usual one, the others are read too.
    signs: &'static [&'static str],
    /// Its name in words.
    pub label: &'static str,
    /// Its notes above the root, in semitones (the root's 0 included), ascending.
    pub(crate) intervals: &'static [u8],
    /// Those a shape may leave out.
    pub(crate) optional: &'static [u8],
}

impl ChordQuality {
    /// What is written after the root.
    pub fn sign(&self) -> &'static str {
        self.signs.first().copied().unwrap_or("")
    }
}

const fn quality(
    signs: &'static [&'static str],
    label: &'static str,
    intervals: &'static [u8],
    optional: &'static [u8],
) -> ChordQuality {
    ChordQuality {
        signs,
        label,
        intervals,
        optional,
    }
}

/// The kinds of chords, the plain triads first so they win over a richer reading of the
/// same notes.
pub const CHORD_QUALITIES: &[ChordQuality] = &[
    quality(&["", "maj", "M"], "Major", &[0, 4, 7], &[]),
    quality(&["m", "min", "-"], "Minor", &[0, 3, 7], &[]),
    quality(&["5"], "Power chord", &[0, 7], &[]),
    quality(&["7", "dom7"], "Seventh", &[0, 4, 7, 10], &[7]),
    quality(
        &["maj7", "M7", "\u{394}"],
        "Major seventh",
        &[0, 4, 7, 11],
        &[7],
    ),
    quality(&["m7", "min7", "-7"], "Minor seventh", &[0, 3, 7, 10], &[7]),
    quality(
        &["mMaj7", "mM7", "m(maj7)"],
        "Minor, major seventh",
        &[0, 3, 7, 11],
        &[7],
    ),
    quality(&["6", "maj6"], "Sixth", &[0, 4, 7, 9], &[7]),
    quality(&["m6", "min6"], "Minor sixth", &[0, 3, 7, 9], &[7]),
    quality(&["sus2"], "Suspended second", &[0, 2, 7], &[]),
    quality(&["sus4", "sus"], "Suspended fourth", &[0, 5, 7], &[]),
    quality(
        &["7sus4", "7sus"],
        "Seventh, suspended fourth",
        &[0, 5, 7, 10],
        &[7],
    ),
    quality(&["add9", "add2"], "Added ninth", &[0, 2, 4, 7], &[7]),
    quality(&["dim", "\u{b0}", "o"], "Diminished", &[0, 3, 6], &[]),
    quality(
        &["m7b5", "\u{f8}", "min7b5"],
        "Half-diminished",
        &[0, 3, 6, 10],
        &[],
    ),
    quality(&["aug", "+"], "Augmented", &[0, 4, 8], &[]),
    quality(
        &["dim7", "\u{b0}7", "o7"],
        "Diminished seventh",
        &[0, 3, 6, 9],
        &[],
    ),
    quality(
        &["madd9", "m(add9)"],
        "Minor, added ninth",
        &[0, 2, 3, 7],
        &[7],
    ),
    quality(&["6/9", "69"], "Sixth and ninth", &[0, 2, 4, 7, 9], &[7]),
    quality(&["9"], "Ninth", &[0, 2, 4, 7, 10], &[7]),
    quality(&["maj9", "M9"], "Major ninth", &[0, 2, 4, 7, 11], &[7]),
    quality(&["m9", "min9"], "Minor ninth", &[0, 2, 3, 7, 10], &[7]),
    quality(&["7b5"], "Seventh, flat fifth", &[0, 4, 6, 10], &[]),
    quality(
        &["7#5", "7b13", "aug7", "+7"],
        "Seventh, sharp fifth",
        &[0, 4, 8, 10],
        &[],
    ),
    quality(&["7b9"], "Seventh, flat ninth", &[0, 1, 4, 7, 10], &[7]),
    quality(&["7#9"], "Seventh, sharp ninth", &[0, 3, 4, 7, 10], &[7]),
    quality(
        &["7#11"],
        "Seventh, sharp eleventh",
        &[0, 4, 6, 7, 10],
        &[7],
    ),
    quality(
        &["maj7#11", "M7#11"],
        "Major seventh, sharp eleventh",
        &[0, 4, 6, 7, 11],
        &[7],
    ),
    quality(&["11"], "Eleventh", &[0, 2, 4, 5, 7, 10], &[2, 4, 7]),
    quality(
        &["m11", "min11"],
        "Minor eleventh",
        &[0, 2, 3, 5, 7, 10],
        &[2, 7],
    ),
    quality(&["13"], "Thirteenth", &[0, 2, 4, 5, 7, 9, 10], &[2, 5, 7]),
    quality(
        &["m13", "min13"],
        "Minor thirteenth",
        &[0, 2, 3, 5, 7, 9, 10],
        &[2, 5, 7],
    ),
    quality(
        &["maj13", "M13"],
        "Major thirteenth",
        &[0, 2, 4, 5, 7, 9, 11],
        &[2, 5, 7],
    ),
];

/// A chord by its name: a root, a kind and the note in the bass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChordSymbol {
    /// The root, 0 (C) to 11 (B).
    pub root: u8,
    /// Its kind, by its place in [`CHORD_QUALITIES`].
    pub quality: usize,
    /// The bass, when it is not the root.
    pub bass: Option<u8>,
}

impl ChordSymbol {
    /// Reads a name such as `Am7`, `F#m7b5` or `C/E`; `None` for any other text.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let read = |text: &str, bass: Option<u8>| {
            let (root, rest) = note(text)?;
            let quality = CHORD_QUALITIES
                .iter()
                .position(|own| own.signs.contains(&rest))?;
            let bass = bass.filter(|bass| *bass != root);
            Some(ChordSymbol {
                root,
                quality,
                bass,
            })
        };
        // The slash of a 6/9 chord is none before a bass.
        read(text, None).or_else(|| {
            let (chord, bass) = text.rsplit_once('/')?;
            let (bass, _) = note(bass.trim()).filter(|(_, rest)| rest.is_empty())?;
            read(chord.trim_end(), Some(bass))
        })
    }

    /// Its usual name.
    pub fn name(&self) -> String {
        let sign = CHORD_QUALITIES
            .get(self.quality)
            .map_or("", ChordQuality::sign);
        let mut name = format!("{}{sign}", note_name(self.root));
        if let Some(bass) = self.bass {
            name.push('/');
            name.push_str(note_name(bass));
        }
        name
    }
}

/// A note's name as chord symbols write it, by its pitch class.
pub fn note_name(class: u8) -> &'static str {
    NAMES.get(usize::from(class % 12)).copied().unwrap_or("?")
}

/// The note `text` starts with, and what follows it.
fn note(text: &str) -> Option<(u8, &str)> {
    let letter = text.chars().next()?;
    let natural = match letter.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest = text.get(1..)?;
    for (signs, step) in [(['#', '\u{266f}'], 1), (['b', '\u{266d}'], 11_u8)] {
        if let Some(rest) = rest.strip_prefix(signs) {
            return Some((step.saturating_add(natural) % 12, rest));
        }
    }
    Some((natural, rest))
}

/// The name of the chord `pitches` sound, or `None` when they are no chord this knows
/// (fewer than two different notes, or no known quality). The lowest note is the bass:
/// a chord over another bass note is written with a slash ("C/E").
pub fn chord_name(pitches: &[Pitch]) -> Option<String> {
    let bass = pitches.iter().map(|pitch| pitch.get()).min()? % 12;
    let mut classes: Vec<u8> = pitches.iter().map(|pitch| pitch.get() % 12).collect();
    classes.sort_unstable();
    classes.dedup();
    if classes.len() < 2 {
        return None;
    }
    // The bass as the root first, then the others: a root position reads before an
    // inversion of another chord.
    let roots = || std::iter::once(bass).chain(classes.iter().copied().filter(|&c| c != bass));
    let above = |root: u8| -> Vec<u8> {
        let from_root = |&class: &u8| class.wrapping_add(12).wrapping_sub(root) % 12;
        classes.iter().map(from_root).collect()
    };
    // How many notes of a kind are missing, if they are ones a guitarist may leave out.
    let missing = |own: &ChordQuality, played: &[u8]| {
        let known = played.iter().all(|note| own.intervals.contains(note));
        let left_out = || own.intervals.iter().filter(|note| !played.contains(note));
        (known && left_out().all(|note| own.optional.contains(note))).then(|| left_out().count())
    };
    let mut best: Option<(usize, ChordSymbol)> = None;
    for root in roots() {
        let played = above(root);
        for (quality, own) in CHORD_QUALITIES.iter().enumerate() {
            // A power chord is only one over its own root: a fourth is no chord.
            if own.sign() == "5" && root != bass {
                continue;
            }
            let Some(missing) = missing(own, &played) else {
                continue;
            };
            // The most complete one; of those, the first.
            if best.is_none_or(|(least, _)| missing < least) {
                let bass = (root != bass).then_some(bass);
                let symbol = ChordSymbol {
                    root,
                    quality,
                    bass,
                };
                best = Some((missing, symbol));
            }
        }
    }
    best.map(|(_, symbol)| symbol.name())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn name(midi: &[u8]) -> Option<String> {
        let pitches: Vec<Pitch> = midi.iter().map(|&m| Pitch::new(m).unwrap()).collect();
        chord_name(&pitches)
    }

    #[test]
    fn common_guitar_chords_are_named() {
        // Open chords, lowest string first.
        assert_eq!(name(&[48, 52, 55, 60, 64]).as_deref(), Some("C"));
        assert_eq!(name(&[45, 52, 57, 60, 64]).as_deref(), Some("Am"));
        assert_eq!(name(&[43, 47, 50, 55, 59, 65]).as_deref(), Some("G7"));
        assert_eq!(name(&[50, 57, 62, 66]).as_deref(), Some("D"));
        assert_eq!(name(&[40, 47, 52]).as_deref(), Some("E5"));
        assert_eq!(name(&[50, 57, 62, 67]).as_deref(), Some("Dsus4"));
        // C over its third in the bass.
        assert_eq!(name(&[52, 55, 60, 64]).as_deref(), Some("C/E"));
        assert_eq!(name(&[46, 53, 58, 62]).as_deref(), Some("Bb"));
    }

    #[test]
    fn a_chord_is_named_without_its_fifth() {
        // The three highest strings at 0, 0 and 1: G, B and F.
        assert_eq!(name(&[55, 59, 65]).as_deref(), Some("G7"));
        assert_eq!(name(&[48, 52, 59]).as_deref(), Some("Cmaj7"));
        assert_eq!(name(&[45, 55, 60]).as_deref(), Some("Am7"));
        assert_eq!(name(&[48, 52, 58, 62]).as_deref(), Some("C9"));
        // A complete chord reads before one with a note missing.
        assert_eq!(name(&[48, 52, 57]).as_deref(), Some("Am/C"));
        // The third is not left out.
        assert_eq!(name(&[39, 45, 50]), None);
    }

    #[test]
    fn single_notes_and_clusters_have_no_name() {
        assert_eq!(name(&[]), None);
        assert_eq!(name(&[40]), None);
        assert_eq!(name(&[40, 52]), None, "an octave is one note");
        assert_eq!(name(&[40, 69]), None, "a fourth is no power chord");
        assert_eq!(name(&[60, 61, 62]), None);
    }

    #[test]
    fn a_name_is_read_and_written_again() {
        let read = |text: &str| ChordSymbol::parse(text).map(|symbol| symbol.name());
        for name in [
            "C", "Am7", "F#m7b5", "Bb", "C/E", "Ebmaj7/G", "D6/9", "D6/9/A", "Bsus4",
        ] {
            assert_eq!(read(name).as_deref(), Some(name));
        }
        // Written in other ways.
        for (text, name) in [
            ("am", "Am"),
            ("bb", "Bb"),
            ("Dbmin7", "C#m7"),
            (" GM7 ", "Gmaj7"),
            ("A/A", "A"),
            ("E+", "Eaug"),
            ("Cb", "B"),
        ] {
            assert_eq!(read(text).as_deref(), Some(name), "{text}");
        }
        for text in ["", "H", "Chord", "C/", "C/x", "\u{e4}m", "#"] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
