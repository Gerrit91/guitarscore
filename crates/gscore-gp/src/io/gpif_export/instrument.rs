//! GuitarScore addition: a track's GP7 instrument set and each note's articulation and
//! written pitch.
//!
//! Guitar Pro 7 shows a track's bars as empty when its `<InstrumentSet>` has no
//! articulation table or its notes carry no `ConcertPitch` and `TransposedPitch`; a drum
//! note without its `InstrumentArticulation` crashes it. A file's own set and values are
//! written back; a song from another format, a new track or an edited note gets them as
//! Guitar Pro writes them (checked against Guitar Pro's files, 2026-12-04).

use crate::model::note::{Note, SpelledPitch};
use crate::model::track::Track;

/// Guitar Pro's drum kit (from `testdata/basic/multi_staff.gp`, as Guitar Pro 7 writes it
/// in most files): its notation table and which MIDI drum each articulation plays.
const DRUM_KIT_SET: &str = include_str!("drum_kit_set.xml");

/// Where a drum note sits when it has no pitch of its own: Guitar Pro writes a C at
/// octave −1 on every note of a drum kit.
const DRUM_PITCH: (&str, &str, i32) = ("C", "", -1);

/// One articulation of an instrument set: the MIDI note it plays and the ones it is
/// entered with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Articulation {
    output: i32,
    inputs: Vec<i32>,
}

/// A track's instrument set as written, and its articulations.
#[derive(Debug, Clone)]
pub(super) struct Instrument {
    pub(super) set_xml: String,
    articulations: Vec<Articulation>,
}

impl Instrument {
    /// The instrument set of `track`: the file's own while the track keeps its instrument
    /// type, otherwise Guitar Pro's for that type.
    pub(super) fn of(track: &Track, program: i32) -> Self {
        let kind = instrument_type(track, program);
        let set_xml = track
            .gpif_instrument_set
            .as_ref()
            .filter(|set| set.contains("<Articulation>"))
            .filter(|set| first_text(set, "Type").as_deref() == Some(kind.as_str()))
            .cloned()
            .unwrap_or_else(|| default_set(track, &kind));
        let articulations = articulations(&set_xml);
        Self {
            set_xml,
            articulations,
        }
    }

    /// The articulation `note` plays. A drum keeps the file's articulation while that one
    /// still plays its MIDI note; otherwise the first one entered with or playing it.
    pub(super) fn articulation(&self, note: &Note, percussion: bool) -> i32 {
        let valid = |index: i32| {
            usize::try_from(index)
                .ok()
                .and_then(|index| self.articulations.get(index))
        };
        if !percussion {
            return note
                .gpif_articulation
                .filter(|index| valid(*index).is_some())
                .unwrap_or(0);
        }
        let drum = i32::from(note.value);
        let plays = |articulation: &Articulation| {
            articulation.output == drum || articulation.inputs.contains(&drum)
        };
        if let Some(kept) = note.gpif_articulation
            && valid(kept).is_some_and(plays)
        {
            return kept;
        }
        let position = |found: Option<usize>| found.and_then(|index| i32::try_from(index).ok());
        position(
            self.articulations
                .iter()
                .position(|articulation| articulation.inputs.contains(&drum)),
        )
        .or_else(|| {
            position(
                self.articulations
                    .iter()
                    .position(|articulation| articulation.output == drum),
            )
        })
        .or(note
            .gpif_articulation
            .filter(|index| valid(*index).is_some()))
        .unwrap_or(0)
    }
}

/// What a note's written pitch depends on: its staff and the bar's key.
#[derive(Debug, Clone, Copy)]
pub(super) struct PitchContext<'a> {
    /// The staff's strings, the highest first (as the model holds them).
    pub(super) strings: &'a [(i8, i8)],
    /// The track's transposition in semitones (an octave down for a guitar: −12).
    pub(super) transpose: i32,
    pub(super) percussion: bool,
    /// The bar's key: flats are written below 0.
    pub(super) key: i8,
}

/// The note's concert and transposed pitch, `note.string` counted as GPIF counts it (1 is
/// the lowest string). The file's own spelling while the note is where it was read.
pub(super) fn written_pitch(
    note: &Note,
    context: PitchContext<'_>,
) -> (SpelledPitch, SpelledPitch) {
    let open = crate::io::gpif_import::gpif_open_pitch(context.strings, note.string);
    // The key the instrument reads.
    let read_key = crate::model::key_shifted(context.key, context.transpose.saturating_neg());
    if let Some(kept) = note.gpif_pitch.as_deref()
        && kept.string == note.string
        && kept.fret == note.value
        && kept.open == open
        && kept.key.is_none_or(|key| key == context.key)
    {
        let mut transposed = kept.transposed.clone();
        // The instrument is written another way than when the note was read.
        let moved = kept.transpose.saturating_sub(context.transpose);
        if moved % 12 == 0 {
            transposed.octave = transposed.octave.saturating_add(moved / 12);
        } else {
            transposed = spell_for(
                kept.concert.midi().saturating_sub(context.transpose),
                read_key,
                note.swaps_accidental(context.key),
            );
        }
        return (kept.concert.clone(), transposed);
    }
    let (Some(open), false) = (open, context.percussion) else {
        let (step, accidental, octave) = DRUM_PITCH;
        let pitch = SpelledPitch {
            step: step.to_owned(),
            accidental: accidental.to_owned(),
            octave,
        };
        return (pitch.clone(), pitch);
    };
    let concert = i32::from(open).saturating_add(i32::from(note.value));
    let swapped = note.swaps_accidental(context.key);
    (
        spell_for(concert, context.key, swapped),
        spell_for(concert.saturating_sub(context.transpose), read_key, swapped),
    )
}

/// A `<Property>` holding `pitch`, as Guitar Pro writes it.
pub(super) fn pitch_property(name: &str, pitch: &SpelledPitch) -> String {
    let accidental = if pitch.accidental.is_empty() {
        "<Accidental />".to_owned()
    } else {
        format!(
            "<Accidental>{}</Accidental>",
            super::escape_xml(&pitch.accidental)
        )
    };
    format!(
        "<Property name=\"{name}\"><Pitch><Step>{}</Step>{accidental}<Octave>{}</Octave></Pitch></Property>",
        super::escape_xml(&pitch.step),
        pitch.octave
    )
}

/// A spelled pitch's MIDI note as Guitar Pro numbers them: `octave * 12 + step + accidental`.
pub(crate) fn spelled_midi(pitch: &SpelledPitch) -> i32 {
    let step = match pitch.step.as_str() {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        "B" => 11,
        _ => 0,
    };
    let accidental = match pitch.accidental.as_str() {
        "#" => 1,
        // Guitar Pro writes a double sharp as an x.
        "x" | "##" => 2,
        "b" => -1,
        "bb" => -2,
        _ => 0,
    };
    pitch
        .octave
        .saturating_mul(12)
        .saturating_add(step)
        .saturating_add(accidental)
        .clamp(0, 127)
}

/// `pitch` as a bar in `key` spells it, or with the other kind of accidental (`swapped`).
pub(crate) fn spell_for(pitch: i32, key: i8, swapped: bool) -> SpelledPitch {
    let flats = (key < 0) != swapped;
    spell_in(pitch, flats, if swapped { 0 } else { key })
}

/// `pitch` spelled for a bar in `key`: as [`spell`], and in keys of six or more flats a
/// B is a C flat (seven: an E is an F flat), in keys of six or more sharps an F is an E
/// sharp (seven: a C is a B sharp), as Guitar Pro spells them.
fn spell_in(pitch: i32, flats: bool, key: i8) -> SpelledPitch {
    let class = pitch.rem_euclid(12);
    let respelled = |step: &str, accidental: &str, octave: i32| SpelledPitch {
        step: step.to_owned(),
        accidental: accidental.to_owned(),
        octave,
    };
    let octave = pitch.div_euclid(12);
    match (class, key) {
        (11, ..=-6) => respelled("C", "b", octave.saturating_add(1)),
        (4, ..=-7) => respelled("F", "b", octave),
        (5, 6..) => respelled("E", "#", octave),
        (0, 7..) => respelled("B", "#", octave.saturating_sub(1)),
        _ => spell(pitch, flats),
    }
}

/// MIDI note `pitch` spelled with sharps or flats; Guitar Pro's octave is the MIDI note
/// divided by 12 (its low E string, MIDI 40, is an E in octave 3).
fn spell(pitch: i32, flats: bool) -> SpelledPitch {
    const SHARPS: [(&str, &str); 12] = [
        ("C", ""),
        ("C", "#"),
        ("D", ""),
        ("D", "#"),
        ("E", ""),
        ("F", ""),
        ("F", "#"),
        ("G", ""),
        ("G", "#"),
        ("A", ""),
        ("A", "#"),
        ("B", ""),
    ];
    const FLATS: [(&str, &str); 12] = [
        ("C", ""),
        ("D", "b"),
        ("D", ""),
        ("E", "b"),
        ("E", ""),
        ("F", ""),
        ("G", "b"),
        ("G", ""),
        ("A", "b"),
        ("A", ""),
        ("B", "b"),
        ("B", ""),
    ];
    let names = if flats { &FLATS } else { &SHARPS };
    let class = usize::try_from(pitch.rem_euclid(12)).unwrap_or(0);
    let (step, accidental) = names.get(class).copied().unwrap_or(("C", ""));
    SpelledPitch {
        step: step.to_owned(),
        accidental: accidental.to_owned(),
        octave: pitch.div_euclid(12),
    }
}

/// The track's GP7 instrument type: as read, a drum kit for a percussion track, and for a
/// track from another format by its General MIDI program (as alphaTab and oxiguitar pick
/// it), or by its strings when the program is not a guitar's or a bass's.
fn instrument_type(track: &Track, program: i32) -> String {
    if let Some(kind) = &track.instrument_type {
        return kind.clone();
    }
    if track.percussion_track {
        return "drumKit".to_owned();
    }
    let by_program = match program {
        24 => Some("nylonGuitar"),
        25 => Some("steelGuitar"),
        26..=31 => Some("electricGuitar"),
        32 => Some("acousticBass"),
        33..=39 => Some("electricBass"),
        _ => None,
    };
    if let Some(kind) = by_program {
        return kind.to_owned();
    }
    let highest = track.strings.iter().map(|(_, pitch)| *pitch).max();
    // A bass's highest string is G2 (43), a six-string bass's C3 (48); a guitar's is far
    // above (E4, 64).
    if highest.is_some_and(|pitch| pitch < 55) {
        "electricBass".to_owned()
    } else {
        "electricGuitar".to_owned()
    }
}

/// Guitar Pro's instrument set for `kind`: its drum kit, or one pitched articulation.
fn default_set(track: &Track, kind: &str) -> String {
    if kind == "drumKit" {
        return DRUM_KIT_SET.trim().to_owned();
    }
    let name = track
        .instrument_name
        .clone()
        .unwrap_or_else(|| default_name(kind));
    format!(
        "<InstrumentSet><Name>{}</Name><Type>{}</Type><LineCount>5</LineCount><Elements>\
         <Element><Name>Pitched</Name><Type>pitched</Type><SoundbankName /><Articulations>\
         <Articulation><Name /><StaffLine>0</StaffLine>\
         <Noteheads>noteheadBlack noteheadHalf noteheadWhole</Noteheads>\
         <TechniquePlacement>outside</TechniquePlacement><TechniqueSymbol />\
         <InputMidiNumbers /><OutputRSESound /><OutputMidiNumber>0</OutputMidiNumber>\
         </Articulation></Articulations></Element></Elements></InstrumentSet>",
        super::escape_xml(&name),
        super::escape_xml(kind)
    )
}

/// The name Guitar Pro gives an instrument type (`electricBass`: Electric Bass).
fn default_name(kind: &str) -> String {
    let mut name = String::new();
    for (index, character) in kind.chars().enumerate() {
        if index == 0 {
            name.extend(character.to_uppercase());
        } else {
            if character.is_uppercase() {
                name.push(' ');
            }
            name.push(character);
        }
    }
    name
}

/// The articulations of an instrument set, in order.
fn articulations(set: &str) -> Vec<Articulation> {
    set.split("<Articulation>")
        .skip(1)
        .map(|articulation| {
            let number = |tag: &str| first_text(articulation, tag).unwrap_or_default();
            Articulation {
                output: number("OutputMidiNumber").trim().parse().unwrap_or(0),
                inputs: number("InputMidiNumbers")
                    .split_whitespace()
                    .filter_map(|input| input.parse().ok())
                    .collect(),
            }
        })
        .collect()
}

/// The text of the first `<tag>` in `xml` (empty for `<tag />`).
fn first_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)?.saturating_add(open.len());
    let end = xml.get(start..)?.find(&format!("</{tag}>"))?;
    xml.get(start..start.saturating_add(end)).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn pitches_are_spelled_as_guitar_pro_spells_them() {
        let low_e = spell(40, false);
        assert_eq!(
            (low_e.step.as_str(), low_e.accidental.as_str(), low_e.octave),
            ("E", "", 3)
        );
        let sharp = spell(61, false);
        assert_eq!((sharp.step.as_str(), sharp.accidental.as_str()), ("C", "#"));
        let flat = spell(61, true);
        assert_eq!((flat.step.as_str(), flat.accidental.as_str()), ("D", "b"));
        // In G flat major (six flats) a B is a C flat, an octave up by name.
        let c_flat = spell_in(71, true, -6);
        assert_eq!(
            (
                c_flat.step.as_str(),
                c_flat.accidental.as_str(),
                c_flat.octave
            ),
            ("C", "b", 6)
        );
    }

    #[test]
    fn a_drum_finds_the_articulation_that_plays_it() {
        let track = Track {
            percussion_track: true,
            ..Default::default()
        };
        let kit = Instrument::of(&track, 0);
        assert!(kit.articulations.len() > 50);
        let mut hi_hat = Note {
            value: 42,
            ..Default::default()
        };
        let found = kit.articulation(&hi_hat, true);
        let articulation = &kit.articulations[usize::try_from(found).unwrap()];
        assert!(articulation.output == 42 || articulation.inputs.contains(&42));
        // A kept articulation that still plays the note stays.
        let other = kit
            .articulations
            .iter()
            .enumerate()
            .rposition(|(_, articulation)| {
                articulation.output == 42 || articulation.inputs.contains(&42)
            })
            .unwrap();
        hi_hat.gpif_articulation = Some(i32::try_from(other).unwrap());
        assert_eq!(
            kit.articulation(&hi_hat, true),
            i32::try_from(other).unwrap()
        );
    }

    /// Each note's articulation and pitches, in the order the XML lists the notes.
    fn note_marks(xml: &str) -> Vec<String> {
        xml.split("<Note id=")
            .skip(1)
            .map(|note| {
                let note = note.split("</Note>").next().unwrap_or_default();
                let property = |name: &str| {
                    note.split(&format!("<Property name=\"{name}\">"))
                        .nth(1)
                        .and_then(|rest| rest.split("</Property>").next())
                        .unwrap_or("missing")
                        .split_whitespace()
                        .collect::<String>()
                };
                format!(
                    "{} {} {}",
                    first_text(note, "InstrumentArticulation").unwrap_or_else(|| "missing".into()),
                    property("ConcertPitch"),
                    property("TransposedPitch")
                )
            })
            .collect()
    }

    /// Guitar Pro 7 shows bars without these as empty and crashes on such a drum note
    /// (2026-12-04): a save writes them as Guitar Pro does, whether kept from the file or
    /// worked out for a song from another format.
    #[test]
    fn every_note_is_written_with_guitar_pros_articulation_and_pitch() {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/multi_staff.gp"
        ));
        let mut song = crate::model::Song::default();
        song.read_gp(bytes).unwrap();
        let kept = song.write_gpif().unwrap();
        for track in &mut song.tracks {
            track.gpif_instrument_set = None;
            for staff in track.staves_mut() {
                for note in staff
                    .measures
                    .iter_mut()
                    .flat_map(|measure| &mut measure.voices)
                    .flat_map(|voice| &mut voice.beats)
                    .flat_map(|beat| &mut beat.notes)
                {
                    note.gpif_pitch = None;
                    note.gpif_articulation = None;
                }
            }
        }
        let computed = song.write_gpif().unwrap();
        let marks = note_marks(&kept);
        assert_eq!(marks.len(), 335);
        assert!(
            marks.iter().all(|mark| !mark.contains("missing")),
            "{marks:?}"
        );
        assert_eq!(note_marks(&computed), marks);
        assert_eq!(
            computed.matches("<Articulation>").count(),
            kept.matches("<Articulation>").count()
        );
    }

    #[test]
    fn a_string_track_without_a_type_gets_guitar_pros_pitched_set() {
        let guitar = Track {
            strings: vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
            ..Default::default()
        };
        let set = Instrument::of(&guitar, 0).set_xml;
        assert!(set.contains("<Type>electricGuitar</Type>"), "{set}");
        assert!(set.contains("<Name>Electric Guitar</Name>"), "{set}");
        let bass = Track {
            strings: vec![(1, 43), (2, 38), (3, 33), (4, 28)],
            ..Default::default()
        };
        assert!(
            Instrument::of(&bass, 0)
                .set_xml
                .contains("<Type>electricBass</Type>")
        );
    }
}
