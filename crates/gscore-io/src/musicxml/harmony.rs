//! Chord names: MusicXML wants a root, a kind and a bass, not the name.

use gscore_model::{ChordDiagram, Hand};

use super::xml::Xml;

/// The kinds with a MusicXML name of their own. Others are written as they are.
const KINDS: [(&[&str], &str); 24] = [
    (&["", "maj", "M"], "major"),
    (&["m", "min", "-"], "minor"),
    (&["7", "dom7"], "dominant"),
    (
        &["maj7", "M7", "Maj7", "\u{394}", "\u{394}7", "7M"],
        "major-seventh",
    ),
    (&["m7", "min7", "-7"], "minor-seventh"),
    (&["mM7", "mmaj7", "m(maj7)", "m7M"], "major-minor"),
    (&["6"], "major-sixth"),
    (&["m6", "min6"], "minor-sixth"),
    (&["9"], "dominant-ninth"),
    (&["maj9", "M9", "Maj9"], "major-ninth"),
    (&["m9", "min9"], "minor-ninth"),
    (&["11"], "dominant-11th"),
    (&["maj11", "M11"], "major-11th"),
    (&["m11", "min11"], "minor-11th"),
    (&["13"], "dominant-13th"),
    (&["maj13", "M13"], "major-13th"),
    (&["m13", "min13"], "minor-13th"),
    (&["sus2"], "suspended-second"),
    (&["sus4", "sus"], "suspended-fourth"),
    (&["dim", "\u{b0}", "o"], "diminished"),
    (&["dim7", "\u{b0}7", "o7"], "diminished-seventh"),
    (&["m7b5", "m7(b5)", "\u{f8}", "\u{f8}7"], "half-diminished"),
    (&["aug", "+"], "augmented"),
    (&["5"], "power"),
];

/// A letter with its sharps or flats, off the start of `text`.
fn letter(text: &str) -> Option<(char, i32, &str)> {
    let step = text.chars().next().filter(|c| ('A'..='G').contains(c))?;
    let mut rest = text.get(1..)?;
    let mut alter = 0_i32;
    loop {
        let (by, after) = if let Some(after) = rest.strip_prefix(['#', '\u{266f}']) {
            (1, after)
        } else if let Some(after) = rest.strip_prefix(['b', '\u{266d}']) {
            (-1, after)
        } else {
            return Some((step, alter, rest));
        };
        alter = alter.saturating_add(by);
        rest = after;
    }
}

/// Writes the chord of a beat on `staff`: its name and its diagram. False when the name says
/// no root.
pub(super) fn write(xml: &mut Xml, chord: &ChordDiagram, staff: usize) -> bool {
    let name = chord.name.trim();
    let Some((step, alter, kind)) = letter(name) else {
        return false;
    };
    let slash = kind.rsplit_once('/');
    let bass = slash.and_then(|(_, bass)| letter(bass).filter(|(.., rest)| rest.is_empty()));
    let kind = match (slash, bass) {
        (Some((kind, _)), Some(_)) => kind,
        _ => kind,
    };
    xml.open("harmony", &[]);
    xml.open("root", &[]);
    xml.leaf("root-step", step);
    if alter != 0 {
        xml.leaf("root-alter", alter);
    }
    xml.close();
    let known = KINDS.iter().find(|(names, _)| names.contains(&kind.trim()));
    let value = known.map_or("other", |(_, value)| value);
    xml.leaf_with("kind", &[("text", &kind.trim())], value);
    if let Some((step, alter, _)) = bass {
        xml.open("bass", &[]);
        xml.leaf("bass-step", step);
        if alter != 0 {
            xml.leaf("bass-alter", alter);
        }
        xml.close();
    }
    frame(xml, chord);
    xml.leaf("staff", staff);
    xml.close();
    true
}

/// The diagram: which fret each string is held at.
fn frame(xml: &mut Xml, chord: &ChordDiagram) {
    let held = chord.frets.iter().filter(|(_, fret)| *fret >= 0);
    let mut held: Vec<(u8, i8)> = held.copied().collect();
    if held.is_empty() || chord.string_count == 0 || chord.fret_count == 0 {
        return;
    }
    held.sort_unstable();
    xml.open("frame", &[]);
    xml.leaf("frame-strings", chord.string_count);
    xml.leaf("frame-frets", chord.fret_count);
    if chord.base_fret > 1 {
        xml.leaf("first-fret", chord.base_fret);
    }
    for (string, fret) in held {
        let finger = chord.finger(string).filter(|_| fret > 0);
        // Ours count from the lowest string, MusicXML's from the highest.
        let Some(string) = chord.string_count.checked_sub(string).filter(|s| *s > 0) else {
            continue;
        };
        xml.open("frame-note", &[]);
        xml.leaf("string", string);
        xml.leaf("fret", fret);
        if let Some(finger) = finger {
            xml.leaf("fingering", finger.sign(Hand::Left).to_uppercase());
        }
        xml.close();
    }
    xml.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(name: &str) -> Option<String> {
        let mut chord = ChordDiagram::new(name);
        chord.frets = vec![(0, -1), (1, 3), (2, 2), (3, 0), (4, 1), (5, 0)];
        chord.fingers = vec![(1, gscore_model::Finger::Ring)];
        let mut xml = Xml::default();
        write(&mut xml, &chord, 1).then(|| xml.finish().replace('\n', ""))
    }

    #[test]
    fn a_chords_name_is_taken_apart() {
        let has = |name: &str, parts: &[&str]| {
            let text = written(name).expect(name);
            for part in parts {
                assert!(text.contains(part), "{name}: no {part} in {text}");
            }
        };
        has("C", &["<root-step>C</root-step>", "text=\"\">major</kind>"]);
        has(
            "F#m7",
            &["<root-alter>1</root-alter>", "\"m7\">minor-seventh<"],
        );
        has(
            "Bbmaj7/D",
            &["<root-alter>-1<", ">major-seventh<", "<bass-step>D<"],
        );
        // No kind of MusicXML's: written as it is.
        has("Gb7/#11", &["<root-step>G<", "text=\"7/#11\">other<"]);
        assert!(!written("Gb7/#11").unwrap_or_default().contains("<bass>"));
        assert_eq!(written("Riff A"), None);
        assert_eq!(written(""), None);
    }

    #[test]
    fn a_diagrams_strings_are_counted_from_the_highest() {
        let text = written("C").unwrap_or_default();
        assert!(
            text.contains("<string>5</string><fret>3</fret><fingering>3</fingering>"),
            "{text}"
        );
        assert!(!text.contains("<string>6</string>"), "not played: {text}");
    }
}
