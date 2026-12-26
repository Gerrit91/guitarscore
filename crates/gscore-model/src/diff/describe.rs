//! Readable descriptions of beats and notes and shared diff helpers.

use crate::compare::{BeatContent, NoteContent, plain_value, shorten};
use crate::duration::{Duration, NoteValue};
use crate::effects::OctaveSign;
use crate::error::ModelError;
use crate::techniques::ChordDiagram;
use crate::views::{BeatKind, BeatView, NoteKind};

use super::FieldChange;

/// Beat fields that the shared [`BeatContent`] comparison does not carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BeatExtra {
    /// How many augmentation dots the beat has.
    pub(crate) dots: Option<u8>,
    /// The tuplet as `enters:times`, if any.
    pub(crate) tuplet: Option<(u8, u8)>,
    /// The note value denominator (`4` for a quarter).
    pub(crate) note_value: Option<u16>,
    /// The chord diagram shown at the beat.
    pub(crate) chord: Option<ChordDiagram>,
    /// A GP3-5 chord annotation, as readable text.
    pub(crate) legacy_chord: Option<String>,
    /// The octave sign over or under the beat.
    pub(crate) octave: Option<OctaveSign>,
}

impl BeatExtra {
    /// Reads the extra beat fields from a beat view.
    pub(crate) fn of(beat: &BeatView<'_>) -> Self {
        let note_value = beat.note_value().ok();
        let legacy_chord = beat
            .inner
            .effect
            .chord
            .as_ref()
            .map(|chord| plain_value(&format!("{chord:?}")));
        BeatExtra {
            dots: note_value.map(NoteValue::dots),
            tuplet: note_value.and_then(NoteValue::tuplet),
            note_value: note_value.map(NoteValue::value),
            chord: beat.chord_diagram(),
            legacy_chord,
            octave: beat.octave(),
        }
    }
}

/// Adds a field change when the two formatted values differ.
pub(crate) fn push(out: &mut Vec<FieldChange>, what: &'static str, before: String, after: String) {
    if before != after {
        out.push(FieldChange {
            what,
            before: shorten(&before),
            after: shorten(&after),
        });
    }
}

/// `yes` or `no`.
pub(crate) fn yes_no(value: bool) -> String {
    if value {
        "yes".to_owned()
    } else {
        "no".to_owned()
    }
}

/// `value` or `nothing` when empty.
pub(crate) fn text_or_nothing(text: &str) -> String {
    if text.is_empty() {
        "nothing".to_owned()
    } else {
        shorten(text)
    }
}

/// A beat's fixed length as `1/4`, or `invalid`.
pub(crate) fn duration_text(duration: &Result<Duration, ModelError>) -> String {
    match duration {
        Ok(duration) => duration.to_string(),
        Err(error) => format!("invalid ({error})"),
    }
}

/// The names of a note's active effects.
fn note_effect_names(note: &NoteContent) -> Vec<String> {
    let mut names = Vec::new();
    if note.hammer {
        names.push("hammer-on/pull-off".to_owned());
    }
    if note.bend.is_some() {
        names.push("bend".to_owned());
    }
    if !note.slides.is_empty() {
        names.push("slide".to_owned());
    }
    if note.harmonic.is_some() {
        names.push("harmonic".to_owned());
    }
    if note.ghost {
        names.push("ghost note".to_owned());
    }
    if note.accent.is_some() {
        names.push("accent".to_owned());
    }
    if note.palm_mute {
        names.push("palm mute".to_owned());
    }
    if note.let_ring {
        names.push("let ring".to_owned());
    }
    if note.staccato {
        names.push("staccato".to_owned());
    }
    if note.trill.is_some() {
        names.push("trill".to_owned());
    }
    if let Some(ornament) = note.ornament {
        names.push(ornament.label().to_lowercase());
    }
    if note.tremolo_picking.is_some() {
        names.push("tremolo picking".to_owned());
    }
    if note.vibrato.is_some() {
        names.push("vibrato".to_owned());
    }
    if note.grace.is_some() {
        names.push("grace note".to_owned());
    }
    if note.left_hand_tap {
        names.push("left-hand tap".to_owned());
    }
    names
}

/// A note as a person reads it.
pub(crate) fn note_description(note: &NoteContent) -> String {
    let string = note.string.unwrap_or(0);
    let fret = note
        .fret
        .map_or_else(|| "?".to_owned(), |fret| fret.to_string());
    let mut text = format!("string {string} fret {fret}");
    match note.kind {
        NoteKind::Normal => {}
        NoteKind::Tie => text.push_str(", tied"),
        NoteKind::Dead => text.push_str(", dead"),
        NoteKind::Rest => text.push_str(", rest"),
        NoteKind::Unknown => text.push_str(", unknown kind"),
    }
    let effects = note_effect_names(note);
    if !effects.is_empty() {
        text.push_str(", ");
        text.push_str(&effects.join(", "));
    }
    text
}

/// A note's name for a changed beat's field comparison.
pub(crate) fn beat_description(content: &BeatContent, extra: &BeatExtra) -> String {
    let length = match extra.note_value {
        Some(value) => {
            let name = match value {
                1 => "whole",
                2 => "half",
                4 => "quarter",
                8 => "eighth",
                16 => "sixteenth",
                32 => "thirty-second",
                64 => "sixty-fourth",
                128 => "hundred-twenty-eighth",
                other => {
                    let mut parts = format!("1/{other}");
                    if extra.dots == Some(1) {
                        parts = format!("dotted {parts}");
                    } else if extra.dots == Some(2) {
                        parts = format!("double-dotted {parts}");
                    }
                    if let Some((enters, times)) = extra.tuplet {
                        parts.push_str(&format!(" ({enters}:{times} tuplet)"));
                    }
                    return format_beat_description(
                        content,
                        parts,
                        matches!(content.kind, BeatKind::Rest),
                    );
                }
            };
            let mut parts = name.to_owned();
            if extra.dots == Some(1) {
                parts = format!("dotted {parts}");
            } else if extra.dots == Some(2) {
                parts = format!("double-dotted {parts}");
            }
            if let Some((enters, times)) = extra.tuplet {
                parts.push_str(&format!(" ({enters}:{times} tuplet)"));
            }
            parts
        }
        None => duration_text(&content.duration),
    };
    format_beat_description(content, length, matches!(content.kind, BeatKind::Rest))
}

/// Joins a beat's length name with its note and text description.
fn format_beat_description(content: &BeatContent, length: String, rest: bool) -> String {
    let base = if rest {
        format!("{length} rest")
    } else {
        format!("{length} note")
    };
    let mut text = if content.grace {
        format!("grace {base}")
    } else {
        base
    };
    let notes: Vec<String> = content
        .notes
        .iter()
        .map(|note| {
            let string = note.string.unwrap_or(0);
            let fret = note
                .fret
                .map_or_else(|| "?".to_owned(), |fret| fret.to_string());
            format!("string {string} fret {fret}")
        })
        .collect();
    if !notes.is_empty() {
        text.push_str(", ");
        text.push_str(&notes.join(", "));
    }
    if !content.text.is_empty() {
        text.push_str(&format!(", text \"{}\"", shorten(&content.text)));
    }
    text
}
