//! Chord names and diagrams: MusicXML takes a name apart.

use super::tree::Element;
use crate::model::{ChordDiagram, Fingering};

/// How the kinds of MusicXML are written behind the root.
const KINDS: [(&str, &str); 28] = [
    ("major", ""),
    ("minor", "m"),
    ("dominant", "7"),
    ("major-seventh", "maj7"),
    ("minor-seventh", "m7"),
    ("major-minor", "mM7"),
    ("major-sixth", "6"),
    ("minor-sixth", "m6"),
    ("dominant-ninth", "9"),
    ("major-ninth", "maj9"),
    ("minor-ninth", "m9"),
    ("dominant-11th", "11"),
    ("major-11th", "maj11"),
    ("minor-11th", "m11"),
    ("dominant-13th", "13"),
    ("major-13th", "maj13"),
    ("minor-13th", "m13"),
    ("suspended-second", "sus2"),
    ("suspended-fourth", "sus4"),
    ("diminished", "dim"),
    ("diminished-seventh", "dim7"),
    ("half-diminished", "m7b5"),
    ("augmented", "aug"),
    ("augmented-seventh", "aug7"),
    ("power", "5"),
    ("Neapolitan", "N"),
    ("Italian", "It"),
    ("French", "Fr"),
];

fn sharps(alter: i32) -> String {
    let sign = if alter < 0 { "b" } else { "#" };
    sign.repeat(usize::try_from(alter.unsigned_abs().min(2)).unwrap_or(0))
}

/// The letter `<name>-step` of `parent`'s child `name`, with its sharps or flats.
fn letter(parent: &Element, name: &str) -> Option<String> {
    let own = parent.child(name)?;
    let step = own.text(&format!("{name}-step"));
    let alter = own.number::<f64>(&format!("{name}-alter")).unwrap_or(0.0);
    let alter = [-2, -1, 0, 1, 2]
        .into_iter()
        .find(|own| (f64::from(*own) - alter).abs() < 0.5);
    (!step.is_empty()).then(|| format!("{step}{}", sharps(alter.unwrap_or(0))))
}

/// The chord `harmony` writes; `None` without a root (a function such as "V").
pub(super) fn chord(harmony: &Element) -> Option<ChordDiagram> {
    let mut name = letter(harmony, "root")?;
    if let Some(kind) = harmony.child("kind") {
        let known = KINDS.iter().find(|(own, _)| *own == kind.own_text());
        let written = kind.attribute("text");
        name.push_str(if written.is_empty() {
            known.map_or("", |(_, sign)| sign)
        } else {
            written
        });
        // A kind's own text may say the added notes already.
        for degree in harmony.all("degree").filter(|_| written.is_empty()) {
            let value = degree.text("degree-value");
            let alter = sharps(degree.number("degree-alter").unwrap_or(0));
            let sign = match degree.text("degree-type") {
                "add" if alter.is_empty() => "add",
                "subtract" => "no",
                _ => "",
            };
            name.push_str(&format!("{sign}{alter}{value}"));
        }
    }
    if let Some(bass) = letter(harmony, "bass") {
        name.push('/');
        name.push_str(&bass);
    }
    let mut chord = ChordDiagram {
        name,
        string_count: 6,
        fret_count: 5,
        base_fret: 1,
        ..ChordDiagram::default()
    };
    if let Some(frame) = harmony.child("frame") {
        let strings = frame.number("frame-strings").unwrap_or(6_u8).clamp(1, 12);
        chord.string_count = strings;
        chord.fret_count = frame.number("frame-frets").unwrap_or(5_u8).clamp(1, 12);
        chord.base_fret = frame.number("first-fret").unwrap_or(1_u8).clamp(1, 24);
        // Ours count from the lowest string, MusicXML's from the highest.
        chord.frets = (0..strings).map(|string| (string, -1)).collect();
        for note in frame.all("frame-note") {
            let string = note.number::<u8>("string");
            let string = string.and_then(|string| strings.checked_sub(string));
            let fret = note.number::<i8>("fret").filter(|f| (0..=36).contains(f));
            let own = chord.frets.iter_mut().find(|(own, _)| Some(*own) == string);
            if let (Some((_, own)), Some(fret)) = (own, fret) {
                *own = fret;
            }
            let finger = match note.text("fingering") {
                "1" => Fingering::Index,
                "2" => Fingering::Middle,
                "3" => Fingering::Annular,
                "4" => Fingering::Little,
                "T" | "t" => Fingering::Thumb,
                _ => continue,
            };
            chord.fingers.extend(string.map(|string| (string, finger)));
            chord.show_fingers = true;
        }
    }
    Some(chord)
}
