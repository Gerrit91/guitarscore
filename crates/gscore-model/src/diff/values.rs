//! Readable formatting of beat and note effect values.

use crate::dynamics::Dynamic;
use crate::effects::{
    AccentKind, Bend, BendKind, Harmonic, HarmonicKind, Legato, SlapKind, SlideKind, Stroke,
    StrokeDirection, Vibrato, Whammy,
};
use crate::grace::Grace;
use crate::techniques::{Fade, Finger, TremoloSpeed, Trill, TrillSpeed};
use crate::views::NoteKind;

use super::describe::{BeatExtra, text_or_nothing};

pub(crate) fn note_value_denominator(value: Option<u16>) -> String {
    match value {
        Some(value) => format!("1/{value}"),
        None => "invalid".to_owned(),
    }
}

/// Augmentation dots.
pub(crate) fn dots_text(dots: Option<u8>) -> String {
    match dots {
        Some(0) => "none".to_owned(),
        Some(1) => "1".to_owned(),
        Some(2) => "2".to_owned(),
        Some(other) => other.to_string(),
        None => "invalid".to_owned(),
    }
}

/// A tuplet such as `3:2`.
pub(crate) fn tuplet_text(tuplet: Option<(u8, u8)>) -> String {
    match tuplet {
        Some((enters, times)) => format!("{enters}:{times}"),
        None => "none".to_owned(),
    }
}

/// `up` or `down`.
pub(crate) fn direction_text(direction: StrokeDirection) -> &'static str {
    match direction {
        StrokeDirection::Up => "up",
        StrokeDirection::Down => "down",
    }
}

/// A stroke (brush or arpeggio) with direction, spread and timing.
pub(crate) fn stroke_text(stroke: Option<&Stroke>) -> String {
    match stroke {
        Some(stroke) => format!(
            "{} over 1/{}, {}",
            direction_text(stroke.direction),
            stroke.speed,
            if stroke.on_beat {
                "on the beat"
            } else {
                "before the beat"
            }
        ),
        None => "nothing".to_owned(),
    }
}

/// A slap or tap technique.
pub(crate) fn slap_text(slap: Option<&SlapKind>) -> String {
    match slap {
        Some(SlapKind::Tapping) => "tapping".to_owned(),
        Some(SlapKind::Slapping) => "slapping".to_owned(),
        Some(SlapKind::Popping) => "popping".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// A fade.
pub(crate) fn fade_text(fade: Option<&Fade>) -> String {
    match fade {
        Some(Fade::In) => "fade in".to_owned(),
        Some(Fade::Out) => "fade out".to_owned(),
        Some(Fade::Swell) => "volume swell".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// A crescendo or decrescendo.
pub(crate) fn hairpin_text(hairpin: Option<crate::Hairpin>) -> String {
    hairpin.map_or_else(
        || "nothing".to_owned(),
        |hairpin| hairpin.name().to_lowercase(),
    )
}

/// The wah pedal's position.
pub(crate) fn wah_text(wah: Option<crate::Wah>) -> String {
    wah.map_or_else(|| "nothing".to_owned(), |wah| wah.name().to_lowercase())
}

/// A rasgueado's pattern.
pub(crate) fn rasgueado_text(pattern: Option<crate::Rasgueado>) -> String {
    pattern.map_or_else(|| "no".to_owned(), crate::Rasgueado::label)
}

/// A barre as written over the staff.
pub(crate) fn barre_text(barre: Option<crate::Barre>) -> String {
    barre.map_or_else(|| "nothing".to_owned(), crate::Barre::label)
}

/// The color behind a beat or a note.
pub(crate) fn highlight_text(highlight: Option<crate::Highlight>) -> String {
    highlight.map_or("nothing", crate::Highlight::id).to_owned()
}

/// A golpe.
pub(crate) fn golpe_text(golpe: Option<crate::Golpe>) -> String {
    golpe.map_or_else(|| "nothing".to_owned(), |golpe| golpe.name().to_lowercase())
}

/// The stem direction the user chose.
pub(crate) fn stem_text(up: Option<bool>) -> String {
    match up {
        Some(true) => "up",
        Some(false) => "down",
        None => "automatic",
    }
    .to_owned()
}

/// How a beam goes on to the next beat.
pub(crate) fn beam_text(join: crate::BeamJoin) -> String {
    match join {
        crate::BeamJoin::Auto => "automatic",
        crate::BeamJoin::Join => "joined",
        crate::BeamJoin::Split => "split",
        crate::BeamJoin::SplitSecondary => "joined by the first beam only",
    }
    .to_owned()
}

/// A mordent or turn.
pub(crate) fn ornament_text(ornament: Option<crate::Ornament>) -> String {
    ornament.map_or_else(
        || "nothing".to_owned(),
        |ornament| ornament.label().to_lowercase(),
    )
}

/// A note's own spelling.
pub(crate) fn accidental_text(spelling: Option<&str>) -> String {
    spelling.map_or_else(|| "as the key".to_owned(), |text| text.replace('_', " "))
}

/// A whammy bar movement.
pub(crate) fn whammy_text(whammy: Option<&Whammy>) -> String {
    match whammy {
        Some(whammy) if whammy.quarter_tones >= 0 => {
            format!("up {} quarter tones", whammy.quarter_tones)
        }
        Some(whammy) => format!("down {} quarter tones", whammy.quarter_tones.unsigned_abs()),
        None => "nothing".to_owned(),
    }
}

/// A legato run's role.
pub(crate) fn legato_text(legato: Option<&Legato>) -> String {
    match legato {
        Some(legato) => match (legato.origin, legato.destination) {
            (true, true) => "origin and destination".to_owned(),
            (true, false) => "origin".to_owned(),
            (false, true) => "destination".to_owned(),
            (false, false) => "nothing".to_owned(),
        },
        None => "nothing".to_owned(),
    }
}

/// A vibrato width.
pub(crate) fn vibrato_text(vibrato: Option<&Vibrato>) -> String {
    match vibrato {
        Some(Vibrato::Slight) => "slight".to_owned(),
        Some(Vibrato::Wide) => "wide".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// A chord diagram or legacy chord annotation.
pub(crate) fn chord_text(extra: &BeatExtra) -> String {
    if let Some(chord) = &extra.chord {
        let frets: Vec<String> = chord
            .frets
            .iter()
            .map(|(string, fret)| format!("{string}:{fret}"))
            .collect();
        return format!(
            "{} ({} strings, base fret {}, frets {}{}{})",
            text_or_nothing(&chord.name),
            chord.string_count,
            chord.base_fret,
            if frets.is_empty() {
                "none".to_owned()
            } else {
                frets.join(" ")
            },
            if chord.hide_grid { ", name only" } else { "" },
            if chord.hide_name { ", no name" } else { "" },
        );
    }
    extra
        .legacy_chord
        .clone()
        .unwrap_or_else(|| "nothing".to_owned())
}

/// A scale degree name of a slide.
pub(crate) fn slide_text(slide: SlideKind) -> &'static str {
    match slide {
        SlideKind::IntoFromAbove => "into from above",
        SlideKind::IntoFromBelow => "into from below",
        SlideKind::ShiftSlideTo => "shift slide to",
        SlideKind::LegatoSlideTo => "legato slide to",
        SlideKind::OutDownwards => "out downwards",
        SlideKind::OutUpwards => "out upwards",
        SlideKind::PickSlideDown => "pick slide down",
        SlideKind::PickSlideUp => "pick slide up",
    }
}

/// Slides in file order.
pub(crate) fn slides_text(slides: &[SlideKind]) -> String {
    if slides.is_empty() {
        return "nothing".to_owned();
    }
    slides
        .iter()
        .map(|slide| slide_text(*slide))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A bend's kind and reach.
pub(crate) fn bend_text(bend: Option<&Bend>) -> String {
    match bend {
        Some(bend) => format!(
            "{} {} quarter tones",
            match bend.kind {
                BendKind::Up => "bend up",
                BendKind::Release => "release",
            },
            bend.quarter_tones
        ),
        None => "nothing".to_owned(),
    }
}

/// A harmonic's kind and node.
pub(crate) fn harmonic_text(harmonic: Option<&Harmonic>) -> String {
    match harmonic {
        Some(harmonic) => {
            let kind = match harmonic.kind {
                HarmonicKind::Natural => "natural",
                HarmonicKind::Artificial => "artificial",
                HarmonicKind::Tapped => "tapped",
                HarmonicKind::Pinch => "pinch",
                HarmonicKind::Semi => "semi",
            };
            match harmonic.node {
                Some(node) => format!("{kind} harmonic at fret {node}"),
                None => format!("{kind} harmonic"),
            }
        }
        None => "nothing".to_owned(),
    }
}

/// An accent's strength.
pub(crate) fn accent_text(accent: Option<&AccentKind>) -> String {
    match accent {
        Some(AccentKind::Normal) => "normal".to_owned(),
        Some(AccentKind::Heavy) => "heavy".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// A trill's other fret and speed.
pub(crate) fn trill_text(trill: Option<&Trill>) -> String {
    match trill {
        Some(trill) => format!(
            "fret {}, {}",
            trill
                .fret
                .map_or_else(|| "next".to_owned(), |fret| fret.to_string()),
            match trill.speed {
                TrillSpeed::Sixteenth => "sixteenth notes",
                TrillSpeed::ThirtySecond => "32nd notes",
                TrillSpeed::SixtyFourth => "64th notes",
            }
        ),
        None => "nothing".to_owned(),
    }
}

/// Tremolo picking speed.
pub(crate) fn tremolo_text(speed: Option<&TremoloSpeed>) -> String {
    match speed {
        Some(TremoloSpeed::Eighth) => "eighth notes".to_owned(),
        Some(TremoloSpeed::Sixteenth) => "sixteenth notes".to_owned(),
        Some(TremoloSpeed::ThirtySecond) => "32nd notes".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// Left- and right-hand fingering, by the fingers' names: a piano numbers them otherwise than a
/// guitar.
pub(crate) fn fingers_text((left, right): (Option<Finger>, Option<Finger>)) -> String {
    let named = [("left", left), ("right", right)].into_iter();
    let named = named.filter_map(|(hand, finger)| Some((hand, finger?.name().to_lowercase())));
    let texts: Vec<String> = named.map(|(hand, name)| format!("{hand} {name}")).collect();
    if texts.is_empty() {
        "nothing".to_owned()
    } else {
        texts.join(", ")
    }
}

/// A grace note's fret, speed and flags.
pub(crate) fn grace_text(grace: Option<&Grace>) -> String {
    match grace {
        Some(grace) => {
            let mut parts = vec![format!(
                "fret {}, {}",
                grace.fret.get(),
                match grace.speed {
                    crate::grace::GraceSpeed::Fast => "fast",
                    crate::grace::GraceSpeed::Normal => "normal",
                    crate::grace::GraceSpeed::Slow => "slow",
                }
            )];
            if grace.on_beat {
                parts.push("on the beat".to_owned());
            }
            if grace.dead {
                parts.push("dead".to_owned());
            }
            if grace.hammer {
                parts.push("hammer-on".to_owned());
            }
            parts.join(", ")
        }
        None => "nothing".to_owned(),
    }
}

/// A note's dynamic mark.
pub(crate) fn dynamic_text(dynamic: Dynamic) -> String {
    dynamic.id().to_owned()
}

/// A note kind's readable name.
pub(crate) fn note_kind_text(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Normal => "normal",
        NoteKind::Tie => "tie",
        NoteKind::Dead => "dead",
        NoteKind::Rest => "rest",
        NoteKind::Unknown => "unknown",
    }
}
