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
    pub(crate) signs: &'static [&'static str],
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
        &["maj7", "M7", "\u{394}7"],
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
        &["m7b5", "\u{f8}7", "min7b5", "-7b5"],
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
        let text = tidy_name(text);
        let text = text.as_str();
        let read = |text: &str, bass: Option<u8>| {
            let (root, rest) = note(text)?;
            let quality = CHORD_QUALITIES
                .iter()
                .position(|own| own.signs.contains(&rest) || jazz_sign(own.sign()) == rest)?;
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

/// A chord's name as this crate writes it ("Cmaj7", "Am7b5") in the symbols of jazz lead
/// sheets: a triangle for the major seventh, a minus for minor, "ø" for half-diminished.
pub fn jazz_chord_name(name: &str) -> String {
    let Some((_, rest)) = note(name) else {
        return name.to_owned();
    };
    let root = name.strip_suffix(rest).unwrap_or(name);
    // Only a bass follows a slash, which has no sign; "6/9" has none to change.
    format!("{root}{}", jazz_sign(rest))
}

/// `text` with the one triangle this reads for its other character, and for the sign that
/// keyboards have.
pub(crate) fn tidy_name(text: &str) -> String {
    text.trim().replace(['\u{2206}', '^'], "\u{394}")
}

/// What follows the root in the symbols of jazz.
pub(crate) fn jazz_sign(sign: &str) -> String {
    if let Some(rest) = sign.strip_prefix("m7b5") {
        return format!("\u{f8}{rest}");
    }
    let sign = sign
        .replace("mMaj7", "-\u{394}")
        .replace("maj7", "\u{394}")
        .replace("maj", "\u{394}")
        .replace("dim", "\u{b0}")
        .replace("aug", "+");
    match sign.strip_prefix('m') {
        Some(rest) => format!("-{rest}"),
        None => sign,
    }
}

/// A note's name as chord symbols write it, by its pitch class.
pub fn note_name(class: u8) -> &'static str {
    NAMES.get(usize::from(class % 12)).copied().unwrap_or("?")
}

/// The note `text` starts with, and what follows it.
pub(crate) fn note(text: &str) -> Option<(u8, &str)> {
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
    chord_symbol(pitches).map(|symbol| symbol.name())
}

/// The chord `pitches` sound, as [`chord_name`] finds it.
pub fn chord_symbol(pitches: &[Pitch]) -> Option<ChordSymbol> {
    let bass = pitches.iter().map(|pitch| pitch.get()).min()? % 12;
    let mut classes: Vec<u8> = pitches.iter().map(|pitch| pitch.get() % 12).collect();
    classes.sort_unstable();
    classes.dedup();
    if classes.len() < 2 {
        return None;
    }
    // The bass as the root first, then the others: a root position reads before an
    // inversion of another chord.
    let roots = std::iter::once(bass).chain(classes.iter().copied().filter(|&c| c != bass));
    let mut best: Option<(usize, ChordSymbol)> = None;
    for root in roots {
        let played = above(root, pitches);
        for (quality, own) in CHORD_QUALITIES.iter().enumerate() {
            // A power chord is only one over its own root: a fourth is no chord.
            if own.sign() == "5" && root != bass {
                continue;
            }
            let Some(missing) = missing(own, &played, false) else {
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
    best.map(|(_, symbol)| symbol)
}

/// The notes of `pitches` in semitones above `root`, each once.
fn above(root: u8, pitches: &[Pitch]) -> Vec<u8> {
    let from_root = |pitch: &Pitch| (pitch.get() % 12).wrapping_add(12).wrapping_sub(root) % 12;
    let mut notes: Vec<u8> = pitches.iter().map(from_root).collect();
    notes.sort_unstable();
    notes.dedup();
    notes
}

/// How many notes of a kind `played` lacks, if they are ones a guitarist may leave out (the
/// root too, when it is `given`) and nothing else is played.
fn missing(own: &ChordQuality, played: &[u8], given: bool) -> Option<usize> {
    let known = played.iter().all(|note| own.intervals.contains(note));
    let left_out = || own.intervals.iter().filter(|note| !played.contains(note));
    let may = |note: &u8| own.optional.contains(note) || given && *note == 0;
    (known && left_out().all(may)).then(|| left_out().count())
}

/// A chord read on a root that was chosen for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootedChord {
    /// Its name without the bass: "Am7", or its notes spelled out, "D7(b9,no3)".
    pub name: String,
    /// Its kind by its place in [`CHORD_QUALITIES`], if it is one of them.
    pub quality: Option<usize>,
}

/// What `pitches` are when `root` (0 for C to 11) is the root, whether it is played or not.
/// Every set of notes has a name so. `None` without a note.
pub fn chord_on_root(pitches: &[Pitch], root: u8) -> Option<RootedChord> {
    (!pitches.is_empty()).then(|| rooted(root, &above(root, pitches)))
}

/// What the notes `played`, in semitones above `root`, are.
pub(crate) fn rooted(root: u8, played: &[u8]) -> RootedChord {
    let kinds = CHORD_QUALITIES.iter().enumerate();
    let known = kinds
        .filter_map(|(quality, own)| Some((missing(own, played, true)?, quality, own)))
        .min_by_key(|(missing, ..)| *missing);
    // One note alone is not a chord of its own kind.
    if let Some((_, quality, own)) = known.filter(|_| played.len() > 1) {
        return RootedChord {
            name: format!("{}{}", note_name(root), own.sign()),
            quality: Some(quality),
        };
    }
    let has = |note: u8| played.contains(&note);
    let (minor, seventh) = (!has(4) && has(3), has(10) || has(11));
    let mut name = note_name(root).to_owned();
    if minor {
        name.push('m');
    }
    name.push_str(match (has(10), has(11)) {
        (true, _) => "7",
        (false, true) if minor => "Maj7",
        (false, true) => "maj7",
        (false, false) => "",
    });
    let third = has(3) || has(4);
    let suspended = match (third, has(5), has(2)) {
        (false, true, _) => Some(5),
        (false, false, true) => Some(2),
        _ => None,
    };
    name.push_str(match suspended {
        Some(5) => "sus4",
        Some(_) => "sus2",
        None => "",
    });
    let mut added: Vec<String> = Vec::new();
    for &note in played {
        let plain = matches!(note, 0 | 4 | 7 | 10) || note == 3 && minor;
        if plain || Some(note) == suspended || note == 11 && !has(10) {
            continue;
        }
        let degree = chord_degree(note, played);
        let add = matches!(degree, "9" | "11") && !seventh;
        added.push(if note == 11 {
            "maj7".to_owned()
        } else if add {
            format!("add{degree}")
        } else {
            degree.to_owned()
        });
    }
    if !third && suspended.is_none() {
        added.push("no3".to_owned());
    }
    if !added.is_empty() {
        name = format!("{name}({})", added.join(","));
    }
    RootedChord {
        name,
        quality: None,
    }
}

/// What a note is in a chord: "1" for the root, "b3", "5", "#11". `note` and the notes of
/// the chord, `chord`, are in semitones above the root.
pub fn chord_degree(note: u8, chord: &[u8]) -> &'static str {
    let has = |note: u8| chord.contains(&note);
    let third = has(3) || has(4);
    let seventh = has(10) || has(11);
    match note % 12 {
        0 => "1",
        1 => "b9",
        2 if third || has(5) => "9",
        2 => "2",
        3 if has(4) => "#9",
        3 => "b3",
        4 => "3",
        5 if third => "11",
        5 => "4",
        // With the fifth beside it, it is another note than the fifth.
        6 if has(7) => "#11",
        6 => "b5",
        7 => "5",
        8 if has(7) => "b13",
        8 => "#5",
        9 if has(3) && has(6) && !seventh => "bb7",
        9 if seventh => "13",
        9 => "6",
        10 => "b7",
        _ => "7",
    }
}

impl ChordQuality {
    /// Its notes in semitones above the root.
    pub fn intervals(&self) -> &'static [u8] {
        self.intervals
    }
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
    fn any_notes_have_a_name_on_a_chosen_root() {
        let on = |midi: &[u8], root: u8| {
            let pitches: Vec<Pitch> = midi.iter().map(|&m| Pitch::new(m).unwrap()).collect();
            let chord = chord_on_root(&pitches, root).unwrap();
            (chord.name, chord.quality.is_some())
        };
        let known = |name: &str| (name.to_owned(), true);
        let spelled = |name: &str| (name.to_owned(), false);
        // A, C, E and G: on A, on C, and on D, which is not played.
        let am7 = [45, 48, 52, 55];
        assert_eq!(on(&am7, 9), known("Am7"));
        assert_eq!(on(&am7, 0), known("C6"));
        assert_eq!(on(&am7, 2), known("D11"));
        // Without its root, a dominant seventh keeps its name: C#, E and G.
        assert_eq!(on(&[49, 52, 55], 9), known("A7"));
        // Eb, A and D is no known chord.
        let odd = [39, 45, 50];
        assert_eq!(name(&odd), None);
        assert_eq!(on(&odd, 3), spelled("Ebmaj7(b5,no3)"));
        assert_eq!(on(&odd, 2), spelled("D(b9,no3)"));
        for root in 0..12 {
            for note in 40..60 {
                assert!(!on(&[note, note + 1, note + 5], root).0.is_empty());
            }
        }
    }

    #[test]
    fn jazz_symbols_are_written_and_read() {
        for (plain, jazz) in [
            ("Cmaj7", "C\u{394}"),
            ("Cmaj9/G", "C\u{394}9/G"),
            ("F#m", "F#-"),
            ("Bbm7", "Bb-7"),
            ("Bm7b5", "B\u{f8}"),
            ("Bdim7", "B\u{b0}7"),
            ("Am7/G", "A-7/G"),
            ("CmMaj7", "C-\u{394}"),
            ("Caug", "C+"),
            ("G7", "G7"),
            ("C6/9", "C6/9"),
        ] {
            assert_eq!(jazz_chord_name(plain), jazz);
            assert_eq!(ChordSymbol::parse(jazz).unwrap().name(), plain, "{jazz}");
        }
        for quality in 0..CHORD_QUALITIES.len() {
            let chord = ChordSymbol {
                root: 10,
                quality,
                bass: Some(2),
            };
            let jazz = jazz_chord_name(&chord.name());
            assert_eq!(ChordSymbol::parse(&jazz), Some(chord), "{jazz}");
        }
        assert_eq!(ChordSymbol::parse("C^7"), ChordSymbol::parse("Cmaj7"));
        assert_eq!(jazz_chord_name("Ebmaj7(b5,no3)"), "Eb\u{394}(b5,no3)");
    }

    #[test]
    fn notes_have_their_place_in_the_chord() {
        let degrees = |sign: &str| {
            let of = |kind: &&ChordQuality| kind.signs.contains(&sign);
            let own = CHORD_QUALITIES.iter().find(of).unwrap().intervals();
            let names: Vec<_> = own.iter().map(|&note| chord_degree(note, own)).collect();
            names.join(" ")
        };
        assert_eq!(degrees("m7"), "1 b3 5 b7");
        assert_eq!(degrees("sus2"), "1 2 5");
        assert_eq!(degrees("7sus4"), "1 4 5 b7");
        assert_eq!(degrees("dim7"), "1 b3 b5 bb7");
        assert_eq!(degrees("7#5"), "1 3 #5 b7");
        assert_eq!(degrees("7#9"), "1 #9 3 5 b7");
        assert_eq!(degrees("7#11"), "1 3 #11 5 b7");
        assert_eq!(degrees("13"), "1 9 3 11 5 13 b7");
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
