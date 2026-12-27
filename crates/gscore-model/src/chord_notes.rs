//! A chord note by note: which of the twelve notes above its root have to be played, which
//! may be missing and which are not in it. Any chord can be written so, not only those of
//! [`CHORD_QUALITIES`]; its name is read and written with its changes, "G7(b9,b13)".

use crate::chord_name::{
    CHORD_QUALITIES, ChordSymbol, jazz_sign, note, note_name, rooted, tidy_name,
};

/// What a note is to a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordPart {
    /// It has to be played.
    Must,
    /// It belongs to the chord and may be missing.
    May,
    /// It is not played.
    Out,
}

/// A chord note by note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChordNotes {
    /// The root, 0 (C) to 11 (B).
    pub root: u8,
    /// The bass, when it is not the root.
    pub bass: Option<u8>,
    /// Every note, by its semitones above the root.
    parts: [ChordPart; 12],
    /// How many of the notes that may be missing have to be there.
    some: usize,
}

/// What may follow a chord's kind, the longer signs first: the note it adds, and the one it
/// takes the place of.
const CHANGES: &[(&str, Option<usize>, &[usize])] = &[
    ("add13", Some(9), &[]),
    ("add11", Some(5), &[]),
    ("add9", Some(2), &[]),
    ("add6", Some(9), &[]),
    ("maj7", Some(11), &[]),
    ("\u{394}", Some(11), &[]),
    ("sus4", Some(5), &[3, 4]),
    ("sus2", Some(2), &[3, 4]),
    ("bb7", Some(9), &[]),
    ("no1", None, &[0]),
    ("no3", None, &[3, 4]),
    ("no5", None, &[7]),
    ("#11", Some(6), &[]),
    ("b13", Some(8), &[]),
    ("b9", Some(1), &[]),
    ("#9", Some(3), &[]),
    ("b5", Some(6), &[7]),
    ("#5", Some(8), &[7]),
    ("13", Some(9), &[]),
    ("11", Some(5), &[]),
    ("9", Some(2), &[]),
    ("6", Some(9), &[]),
];

impl From<ChordSymbol> for ChordNotes {
    fn from(chord: ChordSymbol) -> Self {
        let mut parts = [ChordPart::Out; 12];
        if let Some(quality) = CHORD_QUALITIES.get(chord.quality) {
            for (note, part) in (0..).zip(&mut parts) {
                if quality.optional.contains(&note) {
                    *part = ChordPart::May;
                } else if quality.intervals.contains(&note) {
                    *part = ChordPart::Must;
                }
            }
        }
        ChordNotes {
            root: chord.root,
            bass: chord.bass,
            parts,
            some: 0,
        }
    }
}

impl ChordNotes {
    /// The chord of exactly the notes `played`, in semitones above `root`.
    pub fn of_notes(root: u8, played: &[u8]) -> Self {
        let mut chord = ChordNotes {
            root,
            bass: None,
            parts: [ChordPart::Out; 12],
            some: 0,
        };
        for &note in played {
            chord.set_part(note, ChordPart::Must);
        }
        chord
    }

    /// A dominant seventh with at least two of its altered notes: b9, #9, b5 and #5.
    fn altered(root: u8) -> Self {
        let mut chord = Self::of_notes(root, &[0, 4, 10]);
        for note in [1, 3, 6, 8] {
            chord.set_part(note, ChordPart::May);
        }
        chord.some = 2;
        chord
    }

    /// Reads a name: `Am7`, `D/F#`, `G7(b9,b13)`, `C7#9#5`, `G7alt`, `A-7`. `None` for any
    /// other text.
    pub fn parse(text: &str) -> Option<Self> {
        let text = tidy_name(text);
        if let Some(symbol) = ChordSymbol::parse(&text) {
            return Some(symbol.into());
        }
        Self::read(&text).or_else(|| {
            let (chord, bass) = text.rsplit_once('/')?;
            let (bass, _) = note(bass.trim()).filter(|(_, rest)| rest.is_empty())?;
            let mut chord = Self::read(chord.trim_end())?;
            chord.bass = Some(bass).filter(|bass| *bass != chord.root);
            Some(chord)
        })
    }

    /// Reads a name without a bass.
    fn read(text: &str) -> Option<Self> {
        let (root, rest) = note(text)?;
        if matches!(rest, "alt" | "7alt") {
            return Some(Self::altered(root));
        }
        // The kind with the longest sign whose changes make sense.
        let mut kinds: Vec<(usize, usize)> = Vec::new();
        for (quality, own) in CHORD_QUALITIES.iter().enumerate() {
            let jazz = jazz_sign(own.sign());
            let signs = own.signs.iter().copied().chain([jazz.as_str()]);
            let lengths = signs.filter(|sign| rest.starts_with(sign)).map(str::len);
            if let Some(length) = lengths.max() {
                kinds.push((length, quality));
            }
        }
        kinds.sort_by_key(|(length, _)| std::cmp::Reverse(*length));
        kinds.into_iter().find_map(|(length, quality)| {
            let mut chord = Self::from(ChordSymbol {
                root,
                quality,
                bass: None,
            });
            chord.change(rest.get(length..)?).then_some(chord)
        })
    }

    /// Makes the changes in `text`; whether that is all it says.
    fn change(&mut self, text: &str) -> bool {
        let between = |sign: char| matches!(sign, '(' | ')' | ',' | ' ');
        let mut text = text.trim_start_matches(between);
        // Between more notes, the fifth is the first that is not missed.
        if !text.is_empty() && self.part(7) == ChordPart::Must {
            self.set_part(7, ChordPart::May);
        }
        while !text.is_empty() {
            let known = CHANGES.iter();
            let found = known.filter_map(|(sign, add, out)| {
                text.strip_prefix(sign).map(|rest| (rest, add, out))
            });
            let Some((rest, add, out)) = found.into_iter().next() else {
                return false;
            };
            for (note, part) in self.parts.iter_mut().enumerate() {
                if out.contains(&note) {
                    *part = ChordPart::Out;
                }
                if *add == Some(note) {
                    *part = ChordPart::Must;
                }
            }
            text = rest.trim_start_matches(between);
        }
        true
    }

    /// What the note `note` semitones above the root is to the chord.
    pub fn part(&self, note: u8) -> ChordPart {
        let part = self.parts.get(usize::from(note % 12));
        part.copied().unwrap_or(ChordPart::Out)
    }

    /// Changes one note of the chord.
    pub fn set_part(&mut self, note: u8, part: ChordPart) {
        if let Some(own) = self.parts.get_mut(usize::from(note % 12)) {
            *own = part;
        }
        self.some = 0;
    }

    /// Leaves a note out, the rest stays as it is.
    pub(crate) fn set_out(&mut self, note: usize) {
        if let Some(own) = self.parts.get_mut(note) {
            *own = ChordPart::Out;
        }
    }

    /// How many of the notes that may be missing have to be played.
    pub(crate) fn some(&self) -> usize {
        self.some
    }

    /// The notes with this `part`, in semitones above the root.
    pub fn with_part(&self, part: ChordPart) -> Vec<u8> {
        let all = (0..).zip(self.parts);
        all.filter(|(_, own)| *own == part)
            .map(|(note, _)| note)
            .collect()
    }

    /// The notes that belong to the chord, in semitones above the root, which is one of them
    /// even where it is left out.
    pub fn notes(&self) -> Vec<u8> {
        (0..12)
            .filter(|note| *note == 0 || self.part(*note) != ChordPart::Out)
            .collect()
    }

    /// Its kind by its place in [`CHORD_QUALITIES`], if it is one of them.
    pub fn quality(&self) -> Option<usize> {
        rooted(self.root, &self.notes()).quality
    }

    /// Its name: "Am7/G", "G7(b9,b13)".
    pub fn name(&self) -> String {
        let mut altered = Self::altered(self.root);
        altered.bass = self.bass;
        let mut name = if *self == altered {
            format!("{}7alt", note_name(self.root))
        } else {
            rooted(self.root, &self.notes()).name
        };
        if let Some(bass) = self.bass {
            name.push('/');
            name.push_str(note_name(bass));
        }
        name
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::chord_name::jazz_chord_name;

    fn parts(name: &str) -> (Vec<u8>, Vec<u8>) {
        let chord = ChordNotes::parse(name).unwrap_or_else(|| panic!("{name}"));
        (
            chord.with_part(ChordPart::Must),
            chord.with_part(ChordPart::May),
        )
    }

    #[test]
    fn names_with_changes_are_read() {
        assert_eq!(parts("G7"), (vec![0, 4, 10], vec![7]));
        assert_eq!(parts("G7(b9,b13)"), (vec![0, 1, 4, 8, 10], vec![7]));
        assert_eq!(parts("G7b9b13"), parts("G7(b9,b13)"));
        assert_eq!(parts("C7#9#5"), (vec![0, 3, 4, 8, 10], vec![]));
        assert_eq!(parts("Cadd9 (no5)"), (vec![0, 2, 4], vec![]));
        assert_eq!(parts("C7(no1)"), (vec![4, 10], vec![7]));
        assert_eq!(parts("C\u{394}(13)"), (vec![0, 4, 9, 11], vec![7]));
        assert_eq!(parts("C^7#5"), (vec![0, 4, 8, 11], vec![]));
        assert_eq!(parts("G7alt"), (vec![0, 4, 10], vec![1, 3, 6, 8]));
        let over = ChordNotes::parse("G7(b9)/F").unwrap();
        assert_eq!((over.root, over.bass), (7, Some(5)));
        for text in ["", "Riff", "Break", "Am riff", "C7(b9,x)", "E chorus", "H7"] {
            assert_eq!(ChordNotes::parse(text), None, "{text}");
        }
        for name in ["G7alt", "G7alt/B", "G7(b9,b13)", "C6/9", "Am7/G", "Bm7b5"] {
            assert_eq!(ChordNotes::parse(name).unwrap().name(), name);
        }
    }

    #[test]
    fn every_set_of_notes_has_a_name_that_says_what_it_is() {
        for set in 1_u16..1 << 11 {
            let notes: Vec<u8> = (0..12)
                .filter(|note| *note == 0 || set & (1 << (note - 1)) != 0)
                .collect();
            let name = ChordNotes::of_notes(3, &notes).name();
            for name in [name.clone(), jazz_chord_name(&name)] {
                let read = ChordNotes::parse(&name).unwrap_or_else(|| panic!("{name} {notes:?}"));
                let must = read.with_part(ChordPart::Must);
                // A missing fifth goes without saying.
                assert!(
                    must.iter().all(|note| *note == 7 || notes.contains(note)),
                    "{name} {notes:?}"
                );
                let all = read.notes();
                assert!(
                    notes.iter().all(|note| all.contains(note)),
                    "{name} {notes:?}"
                );
            }
        }
    }

    #[test]
    fn notes_are_changed_one_by_one() {
        let mut chord = ChordNotes::parse("C7").unwrap();
        chord.set_part(1, ChordPart::Must);
        assert_eq!(chord.name(), "C7b9");
        chord.set_part(8, ChordPart::Must);
        assert_eq!(chord.name(), "C7(b9,b13)");
        // Left out by the hand, the root still names it.
        chord.set_part(0, ChordPart::Out);
        assert_eq!(chord.name(), "C7(b9,b13)");
        assert_eq!(chord.quality(), None);
        chord.set_part(1, ChordPart::Out);
        chord.set_part(8, ChordPart::Out);
        assert_eq!(chord.name(), "C7");
        assert!(chord.quality().is_some());
    }
}
