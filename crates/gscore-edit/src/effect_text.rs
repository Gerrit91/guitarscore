//! The text form of a note or beat effect for command lines and the recovery journal:
//! an effect id (`hammer`, `bend`, ...) and a value (`true`, `heavy`, `up:0:0,6:4,12:0`).

use crate::technique_text;
use gscore_model::{
    AccentKind, Accidental, Barre, BeamJoin, BeatEffect, BendKind, BendPoint, BendShape, Fret,
    Golpe, Grace, GraceSpeed, Hairpin, Harmonic, HarmonicKind, Highlight, Legato, NoteEffect,
    OctaveSign, Ornament, Rasgueado, SlapKind, SlideKind, Stroke, StrokeDirection, Vibrato, Wah,
    WhammyShape,
};

/// How a note effect is written: its id and its value.
pub(crate) fn note_effect_text(effect: &NoteEffect) -> (&'static str, String) {
    match effect {
        NoteEffect::Hammer(on) => ("hammer", on.to_string()),
        NoteEffect::Bend(None) => ("bend", "none".to_owned()),
        NoteEffect::Bend(Some(shape)) => ("bend", shape_text(shape)),
        NoteEffect::Slide(kind, on) => ("slide", format!("{}:{on}", slide_id(*kind))),
        NoteEffect::Harmonic(None) => ("harmonic", "none".to_owned()),
        NoteEffect::Harmonic(Some(harmonic)) => (
            "harmonic",
            match harmonic.node {
                Some(node) => format!("{}:{node}", harmonic_id(harmonic.kind)),
                None => harmonic_id(harmonic.kind).to_owned(),
            },
        ),
        NoteEffect::Ghost(on) => ("ghost", on.to_string()),
        NoteEffect::Highlight(color) => ("highlight", highlight_text(*color)),
        NoteEffect::Accent(None) => ("accent", "none".to_owned()),
        NoteEffect::Accent(Some(accent)) => (
            "accent",
            match accent {
                AccentKind::Normal => "normal",
                AccentKind::Heavy => "heavy",
            }
            .to_owned(),
        ),
        NoteEffect::PalmMute(on) => ("palm_mute", on.to_string()),
        NoteEffect::LetRing(on) => ("let_ring", on.to_string()),
        NoteEffect::Staccato(on) => ("staccato", on.to_string()),
        NoteEffect::Trill(trill) => ("trill", technique_text::trill_text(*trill)),
        NoteEffect::TremoloPicking(speed) => {
            ("tremolo_picking", technique_text::tremolo_text(*speed))
        }
        NoteEffect::LeftHandTap(on) => ("left_hand_tap", on.to_string()),
        NoteEffect::StringNumber(on) => ("string_number", on.to_string()),
        NoteEffect::Finger(hand, finger) => ("finger", technique_text::finger_text(*hand, *finger)),
        NoteEffect::Vibrato(None) => ("vibrato", "none".to_owned()),
        NoteEffect::Vibrato(Some(vibrato)) => ("vibrato", vibrato_id(*vibrato).to_owned()),
        NoteEffect::Grace(None) => ("grace", "none".to_owned()),
        NoteEffect::Grace(Some(grace)) => ("grace", grace_text(grace)),
        NoteEffect::Ornament(ornament) => {
            ("ornament", ornament.map_or("none", Ornament::id).to_owned())
        }
        NoteEffect::Accidental(accidental) => (
            "accidental",
            accidental.map_or("auto", Accidental::id).to_owned(),
        ),
    }
}

/// A grace note as `fret:speed:timing`, with `:dead` for a dead one and `:hammer` for a
/// hammer-on or pull-off into the main note (`5:normal:before`, `5:fast:on:dead:hammer`).
fn grace_text(grace: &Grace) -> String {
    let speed = match grace.speed {
        GraceSpeed::Fast => "fast",
        GraceSpeed::Normal => "normal",
        GraceSpeed::Slow => "slow",
    };
    let timing = if grace.on_beat { "on" } else { "before" };
    let dead = if grace.dead { ":dead" } else { "" };
    let hammer = if grace.hammer { ":hammer" } else { "" };
    format!("{}:{speed}:{timing}{dead}{hammer}", grace.fret.get())
}

/// Reads [`grace_text`]'s form, or `none`.
fn parse_grace(value: &str) -> Result<Option<Grace>, String> {
    const FORM: &str = "grace: fret:fast|normal|slow:before|on[:dead][:hammer], or none";
    if value == "none" {
        return Ok(None);
    }
    let mut parts = value.split(':');
    let fret = parts
        .next()
        .and_then(|fret| fret.parse::<u8>().ok())
        .and_then(|fret| Fret::new(fret).ok())
        .ok_or_else(|| FORM.to_owned())?;
    let speed = match parts.next() {
        Some("fast") => GraceSpeed::Fast,
        Some("normal") => GraceSpeed::Normal,
        Some("slow") => GraceSpeed::Slow,
        _ => return Err(FORM.to_owned()),
    };
    let on_beat = match parts.next() {
        Some("before") => false,
        Some("on") => true,
        _ => return Err(FORM.to_owned()),
    };
    let mut next = parts.next();
    let dead = next == Some("dead");
    if dead {
        next = parts.next();
    }
    let hammer = next == Some("hammer");
    if hammer {
        next = parts.next();
    }
    if next.is_some() {
        return Err(FORM.to_owned());
    }
    Ok(Some(Grace {
        fret,
        speed,
        on_beat,
        dead,
        hammer,
    }))
}

/// How a beat effect is written: its id and its value.
pub(crate) fn beat_effect_text(effect: &BeatEffect) -> (&'static str, String) {
    match effect {
        BeatEffect::PickStroke(stroke) => ("pick_stroke", stroke_text(*stroke).to_owned()),
        BeatEffect::BrushStroke(stroke) => ("brush_stroke", stroke_value_text(*stroke)),
        BeatEffect::Slap(None) => ("slap", "none".to_owned()),
        BeatEffect::Slap(Some(slap)) => ("slap", slap_id(*slap).to_owned()),
        BeatEffect::FadeIn(on) => ("fade_in", on.to_string()),
        BeatEffect::Whammy(None) => ("whammy", "none".to_owned()),
        BeatEffect::Whammy(Some(shape)) => ("whammy", points_text(&shape.points)),
        BeatEffect::Legato(None) => ("legato", "none".to_owned()),
        BeatEffect::Legato(Some(legato)) => (
            "legato",
            match (legato.origin, legato.destination) {
                (true, true) => "both",
                (true, false) => "origin",
                (false, true) => "destination",
                (false, false) => "none",
            }
            .to_owned(),
        ),
        BeatEffect::Vibrato(None) => ("vibrato", "none".to_owned()),
        BeatEffect::Vibrato(Some(vibrato)) => ("vibrato", vibrato_id(*vibrato).to_owned()),
        BeatEffect::Arpeggio(stroke) => ("arpeggio", stroke_value_text(*stroke)),
        BeatEffect::DeadSlapped(on) => ("dead_slapped", on.to_string()),
        BeatEffect::Rasgueado(pattern) => (
            "rasgueado",
            pattern.map_or("none", Rasgueado::name).to_owned(),
        ),
        BeatEffect::FadeOut(on) => ("fade_out", on.to_string()),
        BeatEffect::VolumeSwell(on) => ("volume_swell", on.to_string()),
        BeatEffect::Octave(sign) => ("octave", sign.map_or("none", OctaveSign::label).to_owned()),
        BeatEffect::Hairpin(hairpin) => (
            "hairpin",
            hairpin.map_or_else(
                || "none".to_owned(),
                |hairpin| hairpin.name().to_lowercase(),
            ),
        ),
        BeatEffect::Wah(wah) => (
            "wah",
            wah.map_or_else(|| "none".to_owned(), |wah| wah.name().to_lowercase()),
        ),
        BeatEffect::Barre(None) => ("barre", "none".to_owned()),
        BeatEffect::Barre(Some(barre)) => {
            let half = if barre.half { ":half" } else { "" };
            ("barre", format!("{}{half}", barre.fret))
        }
        BeatEffect::Golpe(golpe) => (
            "golpe",
            golpe.map_or_else(|| "none".to_owned(), |golpe| golpe.name().to_lowercase()),
        ),
        BeatEffect::Timer(on) => ("timer", on.to_string()),
        BeatEffect::Highlight(color) => ("highlight", highlight_text(*color)),
        BeatEffect::Slashed(on) => ("slashed", on.to_string()),
        BeatEffect::Stem(up) => (
            "stem",
            match up {
                Some(true) => "up",
                Some(false) => "down",
                None => "auto",
            }
            .to_owned(),
        ),
        BeatEffect::Beam(join) => (
            "beam",
            match join {
                BeamJoin::Auto => "auto",
                BeamJoin::Join => "join",
                BeamJoin::Split => "split",
                BeamJoin::SplitSecondary => "split_secondary",
            }
            .to_owned(),
        ),
    }
}

/// Reads a note effect from its id and value.
pub(crate) fn parse_note_effect(id: &str, value: &str) -> Result<NoteEffect, String> {
    Ok(match id {
        "hammer" => NoteEffect::Hammer(boolean(value)?),
        "bend" => NoteEffect::Bend(parse_shape(value, true)?),
        "slide" => {
            let (kind, on) = split_bool(value, "slide:true")?;
            NoteEffect::Slide(parse_slide(kind)?, on)
        }
        "harmonic" => NoteEffect::Harmonic(parse_harmonic(value)?),
        "ghost" => NoteEffect::Ghost(boolean(value)?),
        "highlight" => NoteEffect::Highlight(parse_highlight(value)?),
        "accent" => NoteEffect::Accent(match value {
            "none" => None,
            "normal" => Some(AccentKind::Normal),
            "heavy" => Some(AccentKind::Heavy),
            _ => return Err("accent: normal, heavy or none".to_owned()),
        }),
        "palm_mute" => NoteEffect::PalmMute(boolean(value)?),
        "let_ring" => NoteEffect::LetRing(boolean(value)?),
        "staccato" => NoteEffect::Staccato(boolean(value)?),
        "trill" => NoteEffect::Trill(technique_text::parse_trill(value)?),
        "tremolo_picking" => NoteEffect::TremoloPicking(technique_text::parse_tremolo(value)?),
        "left_hand_tap" => NoteEffect::LeftHandTap(boolean(value)?),
        "string_number" => NoteEffect::StringNumber(boolean(value)?),
        "finger" => {
            let (hand, finger) = technique_text::parse_finger(value)?;
            NoteEffect::Finger(hand, finger)
        }
        "vibrato" => NoteEffect::Vibrato(match value {
            "none" => None,
            "slight" => Some(Vibrato::Slight),
            "wide" => Some(Vibrato::Wide),
            _ => return Err("vibrato: slight, wide or none".to_owned()),
        }),
        "grace" => NoteEffect::Grace(parse_grace(value)?),
        "accidental" => NoteEffect::Accidental(match value {
            "auto" | "none" => None,
            id => Some(Accidental::from_id(id).ok_or_else(|| {
                "accidental: sharp, flat, natural, double_sharp, double_flat or auto".to_owned()
            })?),
        }),
        "ornament" => NoteEffect::Ornament(match value {
            "none" => None,
            id => Some(Ornament::from_id(id).ok_or_else(|| {
                "ornament: upper_mordent, lower_mordent, turn, inverted_turn or none".to_owned()
            })?),
        }),
        _ => return Err(format!("unknown note effect \"{id}\"")),
    })
}

/// Reads a beat effect from its id and value.
pub(crate) fn parse_beat_effect(id: &str, value: &str) -> Result<BeatEffect, String> {
    Ok(match id {
        "pick_stroke" => BeatEffect::PickStroke(parse_stroke(value)?),
        "brush_stroke" => BeatEffect::BrushStroke(parse_stroke_value(value, Stroke::BRUSH_SPEED)?),
        "slap" => BeatEffect::Slap(match value {
            "none" => None,
            "tapping" => Some(SlapKind::Tapping),
            "slapping" => Some(SlapKind::Slapping),
            "popping" => Some(SlapKind::Popping),
            _ => return Err("slap: tapping, slapping, popping or none".to_owned()),
        }),
        "fade_in" => BeatEffect::FadeIn(boolean(value)?),
        "fade_out" => BeatEffect::FadeOut(boolean(value)?),
        "volume_swell" => BeatEffect::VolumeSwell(boolean(value)?),
        "octave" => BeatEffect::Octave(match value {
            "none" => None,
            label => Some(
                OctaveSign::from_label(label)
                    .ok_or_else(|| "octave: 8va, 8vb, 15ma, 15mb or none".to_owned())?,
            ),
        }),
        "hairpin" => BeatEffect::Hairpin(match value {
            "none" => None,
            name => Some(
                Hairpin::from_name(name)
                    .ok_or_else(|| "hairpin: crescendo, decrescendo or none".to_owned())?,
            ),
        }),
        "wah" => BeatEffect::Wah(match value {
            "none" => None,
            name => {
                Some(Wah::from_name(name).ok_or_else(|| "wah: open, closed or none".to_owned())?)
            }
        }),
        "barre" => BeatEffect::Barre(parse_barre(value)?),
        "golpe" => BeatEffect::Golpe(match value {
            "none" => None,
            name => Some(
                Golpe::from_name(name).ok_or_else(|| "golpe: finger, thumb or none".to_owned())?,
            ),
        }),
        "timer" => BeatEffect::Timer(boolean(value)?),
        "highlight" => BeatEffect::Highlight(parse_highlight(value)?),
        "slashed" => BeatEffect::Slashed(boolean(value)?),
        "stem" => BeatEffect::Stem(match value {
            "up" => Some(true),
            "down" => Some(false),
            "auto" => None,
            _ => return Err("stem: up, down or auto".to_owned()),
        }),
        "beam" => BeatEffect::Beam(match value {
            "auto" => BeamJoin::Auto,
            "join" => BeamJoin::Join,
            "split" => BeamJoin::Split,
            "split_secondary" => BeamJoin::SplitSecondary,
            _ => return Err("beam: join, split, split_secondary or auto".to_owned()),
        }),
        "arpeggio" => BeatEffect::Arpeggio(parse_stroke_value(value, Stroke::ARPEGGIO_SPEED)?),
        "dead_slapped" => BeatEffect::DeadSlapped(boolean(value)?),
        "rasgueado" => BeatEffect::Rasgueado(match value {
            "none" | "false" => None,
            // What scripts wrote before there were patterns.
            "true" => Some(Rasgueado::Plain),
            name => Some(Rasgueado::from_name(name).ok_or_else(|| {
                "rasgueado: a pattern (ami_triplet, amii, peami, ...), plain or none".to_owned()
            })?),
        }),
        "whammy" => BeatEffect::Whammy(match value {
            "none" => None,
            _ => Some(WhammyShape::new(parse_points(value)?).map_err(|e| e.to_string())?),
        }),
        "legato" => BeatEffect::Legato(match value {
            "none" => None,
            "origin" => Some(Legato {
                origin: true,
                destination: false,
            }),
            "destination" => Some(Legato {
                origin: false,
                destination: true,
            }),
            "both" => Some(Legato {
                origin: true,
                destination: true,
            }),
            _ => return Err("legato: origin, destination, both or none".to_owned()),
        }),
        "vibrato" => BeatEffect::Vibrato(match value {
            "none" => None,
            "slight" => Some(Vibrato::Slight),
            "wide" => Some(Vibrato::Wide),
            _ => return Err("vibrato: slight, wide or none".to_owned()),
        }),
        _ => return Err(format!("unknown beat effect \"{id}\"")),
    })
}

fn highlight_text(color: Option<Highlight>) -> String {
    color.map_or("none", Highlight::id).to_owned()
}

/// Reads a highlight's color, or `none`.
fn parse_highlight(value: &str) -> Result<Option<Highlight>, String> {
    if value == "none" {
        return Ok(None);
    }
    let color = Highlight::from_id(value);
    let known = || "highlight: yellow, orange, red, green, blue, purple or none".to_owned();
    color.map(Some).ok_or_else(known)
}

/// Reads a barre: its fret, with `:half` for a half barre, or `none`.
fn parse_barre(value: &str) -> Result<Option<Barre>, String> {
    if value == "none" {
        return Ok(None);
    }
    let (fret, half) = match value.split_once(':') {
        Some((fret, "half")) => (fret, true),
        Some(_) => return Err("barre: a fret, fret:half or none".to_owned()),
        None => (value, false),
    };
    let fret = fret
        .parse::<u8>()
        .map_err(|_| "barre: a fret, fret:half or none".to_owned())?;
    let barre = Barre { fret, half };
    barre.validate().map_err(|error| error.to_string())?;
    Ok(Some(barre))
}

fn bend_kind_id(kind: BendKind) -> &'static str {
    match kind {
        BendKind::Up => "up",
        BendKind::Release => "release",
    }
}

/// A held note's bend as `set_held_bend` writes it: a shape, or `none`.
pub(crate) fn held_bend_text(shape: Option<&BendShape>) -> String {
    shape.map_or_else(|| "none".to_owned(), shape_text)
}

/// A held note's bend as `set_held_bend` reads it.
pub(crate) fn parse_held_bend(value: &str) -> Result<Option<BendShape>, String> {
    parse_shape(value, true)
}

fn shape_text(shape: &BendShape) -> String {
    format!(
        "{}:{}",
        bend_kind_id(shape.kind),
        points_text(&shape.points)
    )
}

fn points_text(points: &[BendPoint]) -> String {
    points
        .iter()
        .map(|point| format!("{}:{}", point.position, point.value))
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_shape(value: &str, with_kind: bool) -> Result<Option<BendShape>, String> {
    if value == "none" {
        return Ok(None);
    }
    let (kind, points) = if with_kind {
        let (kind, points) = value
            .split_once(':')
            .ok_or_else(|| "bend: kind:points, such as up:0:0,12:4".to_owned())?;
        let kind = match kind {
            "up" => BendKind::Up,
            "release" => BendKind::Release,
            _ => return Err("bend kind: up or release".to_owned()),
        };
        (kind, points)
    } else {
        (BendKind::Up, value)
    };
    let points = parse_points(points)?;
    BendShape::new(kind, points)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn parse_points(value: &str) -> Result<Vec<BendPoint>, String> {
    let mut points = Vec::new();
    for pair in value.split(',') {
        let (position, point_value) = pair
            .split_once(':')
            .ok_or_else(|| "a point is position:value, such as 6:4".to_owned())?;
        let position: u8 = position
            .parse()
            .map_err(|_| "a point position from 0 to 12".to_owned())?;
        let point_value: i8 = point_value
            .parse()
            .map_err(|_| "a point value in quarter tones, -48 to 48".to_owned())?;
        points.push(BendPoint {
            position,
            value: point_value,
        });
    }
    if points.is_empty() {
        return Err("a shape needs at least one point".to_owned());
    }
    Ok(points)
}

fn slide_id(kind: SlideKind) -> &'static str {
    match kind {
        SlideKind::IntoFromAbove => "into_from_above",
        SlideKind::IntoFromBelow => "into_from_below",
        SlideKind::ShiftSlideTo => "shift_slide_to",
        SlideKind::LegatoSlideTo => "legato_slide_to",
        SlideKind::OutDownwards => "out_downwards",
        SlideKind::OutUpwards => "out_upwards",
        SlideKind::PickSlideDown => "pick_slide_down",
        SlideKind::PickSlideUp => "pick_slide_up",
    }
}

fn parse_slide(id: &str) -> Result<SlideKind, String> {
    Ok(match id {
        "into_from_above" => SlideKind::IntoFromAbove,
        "into_from_below" => SlideKind::IntoFromBelow,
        "shift_slide_to" => SlideKind::ShiftSlideTo,
        "legato_slide_to" => SlideKind::LegatoSlideTo,
        "out_downwards" => SlideKind::OutDownwards,
        "out_upwards" => SlideKind::OutUpwards,
        "pick_slide_down" => SlideKind::PickSlideDown,
        "pick_slide_up" => SlideKind::PickSlideUp,
        _ => return Err(format!("unknown slide \"{id}\"")),
    })
}

fn harmonic_id(kind: HarmonicKind) -> &'static str {
    match kind {
        HarmonicKind::Natural => "natural",
        HarmonicKind::Artificial => "artificial",
        HarmonicKind::Tapped => "tapped",
        HarmonicKind::Pinch => "pinch",
        HarmonicKind::Semi => "semi",
    }
}

fn parse_harmonic(value: &str) -> Result<Option<Harmonic>, String> {
    if value == "none" {
        return Ok(None);
    }
    let (kind, node) = match value.split_once(':') {
        Some((kind, node)) => (kind, Some(node)),
        None => (value, None),
    };
    let kind = match kind {
        "natural" => HarmonicKind::Natural,
        "artificial" => HarmonicKind::Artificial,
        "tapped" => HarmonicKind::Tapped,
        "pinch" => HarmonicKind::Pinch,
        "semi" => HarmonicKind::Semi,
        _ => return Err(format!("unknown harmonic kind \"{kind}\"")),
    };
    let node = match node {
        Some(node) => Some(
            node.parse()
                .map_err(|_| "a harmonic node fret from 0 to 127".to_owned())?,
        ),
        None => None,
    };
    Ok(Some(Harmonic { kind, node }))
}

fn stroke_text(stroke: Option<StrokeDirection>) -> &'static str {
    match stroke {
        None => "none",
        Some(StrokeDirection::Up) => "up",
        Some(StrokeDirection::Down) => "down",
    }
}

fn strike_direction_id(direction: StrokeDirection) -> &'static str {
    match direction {
        StrokeDirection::Up => "up",
        StrokeDirection::Down => "down",
    }
}

/// A brush or arpeggio as `direction:speed:timing` (`down:32:on`, `up:8:before`), or
/// `none`.
fn stroke_value_text(stroke: Option<Stroke>) -> String {
    match stroke {
        None => "none".to_owned(),
        Some(stroke) => format!(
            "{}:{}:{}",
            strike_direction_id(stroke.direction),
            stroke.speed,
            if stroke.on_beat { "on" } else { "before" }
        ),
    }
}

/// Reads [`stroke_value_text`]; the old form without speed or timing (`up`, `down`) stays
/// valid and takes `default_speed`, starting on the beat.
fn parse_stroke_value(value: &str, default_speed: u8) -> Result<Option<Stroke>, String> {
    const FORM: &str = "stroke: up, down or none, or direction:speed:on|before";
    if value == "none" {
        return Ok(None);
    }
    let mut parts = value.split(':');
    let direction = match parts.next() {
        Some("up") => StrokeDirection::Up,
        Some("down") => StrokeDirection::Down,
        _ => return Err(FORM.to_owned()),
    };
    let Some(speed) = parts.next() else {
        return Ok(Some(Stroke {
            direction,
            speed: default_speed,
            on_beat: true,
        }));
    };
    let speed: u8 = speed.parse().map_err(|_| FORM.to_owned())?;
    let on_beat = match parts.next() {
        Some("on") => true,
        Some("before") => false,
        _ => return Err(FORM.to_owned()),
    };
    if parts.next().is_some() {
        return Err(FORM.to_owned());
    }
    let stroke = Stroke {
        direction,
        speed,
        on_beat,
    };
    stroke.validate().map_err(|error| error.to_string())?;
    Ok(Some(stroke))
}

fn parse_stroke(value: &str) -> Result<Option<StrokeDirection>, String> {
    Ok(match value {
        "none" => None,
        "up" => Some(StrokeDirection::Up),
        "down" => Some(StrokeDirection::Down),
        _ => return Err("stroke: up, down or none".to_owned()),
    })
}

fn slap_id(kind: SlapKind) -> &'static str {
    match kind {
        SlapKind::Tapping => "tapping",
        SlapKind::Slapping => "slapping",
        SlapKind::Popping => "popping",
    }
}

fn vibrato_id(kind: Vibrato) -> &'static str {
    match kind {
        Vibrato::Slight => "slight",
        Vibrato::Wide => "wide",
    }
}

fn boolean(value: &str) -> Result<bool, String> {
    match value {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err("true or false".to_owned()),
    }
}

fn split_bool<'a>(value: &'a str, expected: &str) -> Result<(&'a str, bool), String> {
    let (name, on) = value
        .rsplit_once(':')
        .ok_or_else(|| format!("expected {expected}"))?;
    Ok((name, boolean(on)?))
}
