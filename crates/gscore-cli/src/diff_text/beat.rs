//! Beat positions in words and readable descriptions of beats and notes.

use gscore_model::{
    AccentKind, BeatKind, BeatView, BendKind, Fraction, HarmonicKind, NoteKind, NoteValue,
    NoteView, SlideKind, TimeSignature, Vibrato,
};

/// Names a beat position by its place in the bar for common signatures: "beat 3",
/// "beat 2&", "beat 4e". An onset that does not land on a beat or a sixteenth subdivision
/// (a tuplet, for example) falls back to the beat's index in the voice ("beat 2").
pub(crate) fn beat_position_words(
    onset: Fraction,
    signature: Option<TimeSignature>,
    index: usize,
) -> String {
    let fallback = || format!("beat {}", index.saturating_add(1));
    let Some(signature) = signature else {
        return fallback();
    };
    // Signature denominator 2, 4, 8 or 16 gives a dyadic beat unit we can count.
    if !matches!(signature.denominator(), 2 | 4 | 8 | 16) {
        return fallback();
    }
    let denominator = u64::from(signature.denominator());
    // Whole-note onset in beat units: onset * denominator / onset.denominator.
    let Some(scaled) = onset
        .numerator
        .checked_mul(denominator)
        .filter(|&_| onset.denominator != 0)
    else {
        return fallback();
    };
    let whole = scaled / onset.denominator;
    let remainder = scaled % onset.denominator;
    let beat = usize::try_from(whole).ok().and_then(|n| n.checked_add(1));
    let Some(beat) = beat else {
        return fallback();
    };
    if remainder == 0 {
        return format!("beat {beat}");
    }
    // Reduce remainder / onset.denominator to see the subdivision.
    let divisor = gcd(remainder, onset.denominator);
    let top = remainder / divisor.max(1);
    let bottom = onset.denominator / divisor.max(1);
    let suffix = match (bottom, top) {
        (2, 1) => "&",
        (4, 1) => "e",
        (4, 3) => "a",
        _ => return fallback(),
    };
    format!("beat {beat}{suffix}")
}

/// Greatest common divisor; 1 for zeros.
fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a.max(1)
}

/// A note value in words: "quarter note", "dotted eighth note", "eighth note (3:2)".
pub(crate) fn note_value_words(value: NoteValue) -> String {
    let name = match value.value() {
        1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "sixteenth",
        32 => "thirty-second",
        64 => "sixty-fourth",
        128 => "hundred-twenty-eighth",
        _ => "note",
    };
    let mut text = match value.dots() {
        1 => format!("dotted {name} note"),
        2 => format!("double-dotted {name} note"),
        _ => format!("{name} note"),
    };
    if let Some((enters, times)) = value.tuplet() {
        text.push_str(&format!(" ({enters}:{times})"));
    }
    text
}

/// One beat in words, as used by `diff-text` and descriptions of added or removed beats:
/// "eighth note: string 6 fret 0", "quarter rest", "empty".
pub(crate) fn describe_beat(beat: &BeatView<'_>) -> String {
    let duration = beat
        .note_value()
        .map_or_else(|_| "unknown length".to_owned(), note_value_words);
    let mut text = match beat.kind() {
        BeatKind::Empty => return "empty".to_owned(),
        BeatKind::Rest => format!("{duration} rest"),
        BeatKind::Normal => {
            let notes: Vec<String> = beat.notes().map(|note| describe_note(&note)).collect();
            if notes.is_empty() {
                duration
            } else {
                format!("{duration}: {}", notes.join(", "))
            }
        }
    };
    let beat_text = beat.text();
    if !beat_text.trim().is_empty() {
        text.push_str(&format!(", text \"{}\"", beat_text.trim()));
    }
    let lyrics = beat.lyrics();
    if !lyrics.is_empty() {
        text.push_str(&format!(", lyrics \"{}\"", lyrics.join(" / ")));
    }
    if beat.is_grace() {
        text.push_str(", grace beat");
    }
    if let Some(slap) = beat.slap() {
        text.push_str(&format!(
            ", {}",
            match slap {
                gscore_model::SlapKind::Tapping => "tapping",
                gscore_model::SlapKind::Slapping => "slap",
                gscore_model::SlapKind::Popping => "pop",
            }
        ));
    }
    if beat.is_dead_slapped() {
        text.push_str(", dead slapped");
    }
    if let Some(pattern) = beat.rasgueado() {
        text.push_str(", rasgueado");
        if pattern != gscore_model::Rasgueado::Plain {
            text.push_str(&format!(" {}", pattern.label()));
        }
    }
    if let Some(stroke) = beat.brush_stroke() {
        text.push_str(&format!(
            ", brush {}",
            match stroke {
                gscore_model::StrokeDirection::Up => "up",
                gscore_model::StrokeDirection::Down => "down",
            }
        ));
    }
    if let Some(stroke) = beat.pick_stroke() {
        text.push_str(&format!(
            ", pick {}",
            match stroke {
                gscore_model::StrokeDirection::Up => "up",
                gscore_model::StrokeDirection::Down => "down",
            }
        ));
    }
    if beat.has_fade_in() {
        text.push_str(", fade in");
    }
    if let Some(hairpin) = beat.hairpin() {
        text.push_str(&format!(", {}", hairpin.name().to_lowercase()));
    }
    if let Some(wah) = beat.wah() {
        text.push_str(&format!(", wah {}", wah.name().to_lowercase()));
    }
    if let Some(barre) = beat.barre() {
        text.push_str(&format!(", barre {}", barre.label()));
    }
    if let Some(golpe) = beat.golpe() {
        text.push_str(&format!(", golpe {}", golpe.name().to_lowercase()));
    }
    if let Some(color) = beat.highlight() {
        text.push_str(&format!(", highlighted {}", color.id()));
    }
    if beat.has_timer() {
        text.push_str(", timer");
    }
    if beat.is_slashed() {
        text.push_str(", slashed");
    }
    if beat.has_whammy_bar() {
        text.push_str(", whammy bar");
    }
    if let Some(legato) = beat.legato() {
        if legato.origin {
            text.push_str(", legato start");
        } else if legato.destination {
            text.push_str(", legato end");
        }
    }
    if let Some(octave) = beat.octave() {
        text.push_str(&format!(", {}", octave.label()));
    }
    text
}

/// One note in words: "string 2 fret 3", with its kind and effects.
pub(crate) fn describe_note(note: &NoteView<'_>) -> String {
    let string = note
        .string()
        .map_or_else(|_| "?".to_owned(), |s| s.get().to_string());
    let fret = note.fret_text();
    let kind_text = match note.kind() {
        NoteKind::Dead => format!("dead note on string {string}"),
        NoteKind::Tie => format!("tied note on string {string} fret {fret}"),
        NoteKind::Rest => format!("rest on string {string}"),
        NoteKind::Unknown => format!("note on string {string} fret {fret}"),
        NoteKind::Normal => format!("string {string} fret {fret}"),
    };
    let mut effects: Vec<String> = Vec::new();
    if note.is_ghost() {
        effects.push("ghost".to_owned());
    }
    if let Some(color) = note.highlight() {
        effects.push(format!("highlighted {}", color.id()));
    }
    if note.is_hammer() {
        effects.push("hammer-on/pull-off".to_owned());
    }
    if let Some(accent) = note.accent() {
        effects.push(
            match accent {
                AccentKind::Normal => "accent",
                AccentKind::Heavy => "heavy accent",
            }
            .to_owned(),
        );
    }
    if note.is_palm_muted() {
        effects.push("palm mute".to_owned());
    }
    if note.is_let_ring() {
        effects.push("let ring".to_owned());
    }
    if note.is_staccato() {
        effects.push("staccato".to_owned());
    }
    if let Some(vibrato) = note.vibrato() {
        effects.push(
            match vibrato {
                Vibrato::Slight => "vibrato",
                Vibrato::Wide => "wide vibrato",
            }
            .to_owned(),
        );
    }
    if note.has_trill() {
        effects.push("trill".to_owned());
    }
    if let Some(ornament) = note.ornament() {
        effects.push(ornament.label().to_lowercase());
    }
    if note.has_tremolo_picking() {
        effects.push("tremolo picking".to_owned());
    }
    if let Some(harmonic) = note.harmonic() {
        effects.push(
            match harmonic.kind {
                HarmonicKind::Natural => "natural harmonic",
                HarmonicKind::Artificial => "artificial harmonic",
                HarmonicKind::Tapped => "tapped harmonic",
                HarmonicKind::Pinch => "pinch harmonic",
                HarmonicKind::Semi => "semi harmonic",
            }
            .to_owned(),
        );
    }
    if let Some(bend) = note.bend() {
        let direction = match bend.kind {
            BendKind::Up => "bend",
            BendKind::Release => "release bend",
        };
        effects.push(format!("{direction} {} quarter tones", bend.quarter_tones));
    }
    if let Some(slide) = note.slides().next() {
        effects.push(
            match slide {
                SlideKind::IntoFromAbove | SlideKind::OutDownwards | SlideKind::PickSlideDown => {
                    "slide down"
                }
                SlideKind::IntoFromBelow | SlideKind::OutUpwards | SlideKind::PickSlideUp => {
                    "slide up"
                }
                SlideKind::ShiftSlideTo => "shift slide",
                SlideKind::LegatoSlideTo => "legato slide",
            }
            .to_owned(),
        );
    }
    if let Some(grace) = note.grace() {
        effects.push(format!("grace {}", grace_words(grace)));
    }
    if note.shows_string_number() {
        effects.push("show string number".to_owned());
    }
    let mut text = kind_text;
    if !effects.is_empty() {
        effects.sort_unstable();
        text.push_str(", ");
        text.push_str(&effects.join(", "));
    }
    text
}

fn grace_words(grace: gscore_model::Grace) -> String {
    if grace.dead {
        "dead note".to_owned()
    } else {
        format!("fret {}", grace.fret.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(n: u8, d: u16) -> TimeSignature {
        TimeSignature::new(n, d).unwrap()
    }

    fn pos(onset: Fraction, index: usize) -> String {
        beat_position_words(onset, Some(ts(4, 4)), index)
    }

    #[test]
    fn common_onsets_are_named_by_count_and_subdivision() {
        assert_eq!(pos(Fraction::new(0, 1), 0), "beat 1");
        assert_eq!(pos(Fraction::new(1, 4), 1), "beat 2");
        assert_eq!(pos(Fraction::new(3, 8), 2), "beat 2&");
        assert_eq!(pos(Fraction::new(5, 16), 3), "beat 2e");
        assert_eq!(pos(Fraction::new(15, 16), 4), "beat 4a");
        assert_eq!(pos(Fraction::new(1, 1), 5), "beat 5");
    }

    #[test]
    fn tuplets_and_odd_onsets_fall_back_to_the_index() {
        assert_eq!(pos(Fraction::new(1, 12), 2), "beat 3");
        assert_eq!(beat_position_words(Fraction::new(1, 12), None, 4), "beat 5");
        // 5/8 counts eighth-note beats.
        assert_eq!(
            beat_position_words(Fraction::new(3, 8), Some(ts(5, 8)), 0),
            "beat 4"
        );
    }
}
