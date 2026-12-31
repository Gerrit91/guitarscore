//! Value conversions for the GPIF import: note values, dynamics, ids, slides, harmonics,
//! directions, bends and whammy, tunings.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::*;
use crate::io::get_bend_type;
use crate::model::TempoMark;

// ---------------------------------------------------------------------------
// Helper functions
// ---------------------------------------------------------------------------

/// Extract the tempo number from a Tempo automation's `<Value>`, e.g. the
/// `125` in `<Value>125 2</Value>`. The value may be plain text (`Tempo`) or a
/// structured element (`SyncPoint` wraps `<BarIndex>`, `<ModifiedTempo>`, …);
/// [`AutomationValue`] collects both shapes into a list of text items.
pub(super) fn automation_tempo(auto: &Automation) -> Option<f64> {
    let (tempo, unit) = written_tempo(auto)?;
    // GuitarScore fix: the note the tempo counts, which was not read ("80 3" is 80 dotted
    // quarters, 120 quarters).
    let quarters = match unit {
        Some("1") => 0.5,
        Some("3") => 1.5,
        Some("4") => 2.0,
        Some("5") => 3.0,
        _ => 1.0,
    };
    Some(tempo * quarters)
}

/// The tempo as written, and Guitar Pro's number of the note it counts.
fn written_tempo(auto: &Automation) -> Option<(f64, Option<&str>)> {
    let mut words = auto.value.as_ref()?.items.first()?.split_whitespace();
    Some((words.next()?.parse().ok()?, words.next()))
}

/// How the tempo is written, if not in whole quarters.
pub(super) fn automation_mark(auto: &Automation) -> TempoMark {
    written_tempo(auto).map_or_else(TempoMark::default, |(count, unit)| {
        TempoMark::new(unit.and_then(|unit| unit.parse().ok()).unwrap_or(2), count)
    })
}

/// Whether the tempo moves gradually to the next change.
pub(super) fn is_gradual(auto: &Automation) -> bool {
    auto.linear.as_deref() == Some("true")
}

/// Whether Guitar Pro does not show the automation.
pub(super) fn is_hidden(auto: &Automation) -> bool {
    auto.visible.as_deref() == Some("false")
}

/// What is written at the automation, empty for nothing.
pub(super) fn automation_name(auto: &Automation) -> String {
    auto.text.as_deref().unwrap_or_default().trim().to_owned()
}

/// Convert GPIF note value string to Duration.value.
/// Falls back to Quarter (4) for unknown values.
pub(super) fn note_value_to_duration(s: &str) -> u16 {
    match s {
        "Whole" => 1,
        "Half" => 2,
        "Quarter" => 4,
        "Eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" => 64,
        "128th" => 128,
        _ => 4,
    }
}

/// Convert GPIF dynamic string to MIDI velocity
pub(crate) fn dynamic_to_velocity(s: &str) -> i16 {
    match s {
        "PPP" => MIN_VELOCITY,
        "PP" => MIN_VELOCITY + VELOCITY_INCREMENT,
        "P" => MIN_VELOCITY + VELOCITY_INCREMENT * 2,
        "MP" => MIN_VELOCITY + VELOCITY_INCREMENT * 3,
        "MF" => MIN_VELOCITY + VELOCITY_INCREMENT * 4,
        "F" => FORTE,
        "FF" => MIN_VELOCITY + VELOCITY_INCREMENT * 6,
        "FFF" => MIN_VELOCITY + VELOCITY_INCREMENT * 7,
        _ => FORTE,
    }
}

/// Parse space-separated integer IDs from a string.
pub(super) fn parse_ids(s: &str) -> Vec<i32> {
    s.split_whitespace()
        .filter_map(|tok| tok.parse::<i32>().ok())
        .collect()
}

/// Parse slide flags bitmask into a list of `SlideType` values.
///
/// Uses the same encoding as GP5 binary format:
/// - bit 0 (0x01): Shift slide to next note
/// - bit 1 (0x02): Legato slide to next note
/// - bit 2 (0x04): Slide out downwards
/// - bit 3 (0x08): Slide out upwards
/// - bit 4 (0x10): Slide in from below
/// - bit 5 (0x20): Slide in from above
pub(super) fn parse_slide_flags(flags: i32) -> Vec<SlideType> {
    let mut v = Vec::with_capacity(6);
    if (flags & 0x01) != 0 {
        v.push(SlideType::ShiftSlideTo);
    }
    if (flags & 0x02) != 0 {
        v.push(SlideType::LegatoSlideTo);
    }
    if (flags & 0x04) != 0 {
        v.push(SlideType::OutDownwards);
    }
    if (flags & 0x08) != 0 {
        v.push(SlideType::OutUpWards);
    }
    if (flags & 0x10) != 0 {
        v.push(SlideType::IntoFromBelow);
    }
    if (flags & 0x20) != 0 {
        v.push(SlideType::IntoFromAbove);
    }
    // GuitarScore addition: pick slides (pick scrapes).
    if (flags & 0x40) != 0 {
        v.push(SlideType::PickSlideDown);
    }
    if (flags & 0x80) != 0 {
        v.push(SlideType::PickSlideUp);
    }
    v
}

/// Parse a GPIF harmonic type string (e.g. "Natural", "Artificial", "Pinch")
/// into a `HarmonicEffect`. Falls back to `Natural` for unrecognised values.
/// "Feedback" is mapped to `Pinch` as Guitar Pro treats them equivalently.
pub(super) fn parse_harmonic_type(htype: &str) -> HarmonicEffect {
    let kind = match htype {
        "Natural" => HarmonicType::Natural,
        "Artificial" => HarmonicType::Artificial,
        "Pinch" => HarmonicType::Pinch,
        "Tap" | "Tapped" => HarmonicType::Tapped,
        "Semi" => HarmonicType::Semi,
        "Feedback" => HarmonicType::Pinch,
        _ => HarmonicType::Natural,
    };
    HarmonicEffect {
        kind,
        ..Default::default()
    }
}

/// Parse direction string to DirectionSign enum.
pub(super) fn parse_direction_sign(s: &str) -> Option<DirectionSign> {
    match s {
        "Coda" => Some(DirectionSign::Coda),
        "DoubleCoda" => Some(DirectionSign::DoubleCoda),
        "Segno" => Some(DirectionSign::Segno),
        "SegnoSegno" => Some(DirectionSign::SegnoSegno),
        "Fine" => Some(DirectionSign::Fine),
        "DaCapo" => Some(DirectionSign::DaCapo),
        "DaCapoAlCoda" => Some(DirectionSign::DaCapoAlCoda),
        "DaCapoAlDoubleCoda" => Some(DirectionSign::DaCapoAlDoubleCoda),
        "DaCapoAlFine" => Some(DirectionSign::DaCapoAlFine),
        "DaSegno" => Some(DirectionSign::DaSegno),
        "DaSegnoAlCoda" => Some(DirectionSign::DaSegnoAlCoda),
        "DaSegnoAlDoubleCoda" => Some(DirectionSign::DaSegnoAlDoubleCoda),
        "DaSegnoAlFine" => Some(DirectionSign::DaSegnoAlFine),
        "DaSegnoSegno" => Some(DirectionSign::DaSegnoSegno),
        "DaSegnoSegnoAlCoda" => Some(DirectionSign::DaSegnoSegnoAlCoda),
        "DaSegnoSegnoAlDoubleCoda" => Some(DirectionSign::DaSegnoSegnoAlDoubleCoda),
        "DaSegnoSegnoAlFine" => Some(DirectionSign::DaSegnoSegnoAlFine),
        "DaCoda" => Some(DirectionSign::DaCoda),
        "DaDoubleCoda" => Some(DirectionSign::DaDoubleCoda),
        _ => None,
    }
}

/// Build bend effect from GPIF origin/destination values (float, in 1/100 semitone).
pub(super) fn build_bend_effect(origin: f64, destination: f64) -> BendEffect {
    let mut bend = BendEffect::default();
    let semitone = f64::from(GP_BEND_SEMITONE);
    let origin_val = round_f64_to_i8(origin / semitone);
    let dest_val = round_f64_to_i8(destination / semitone);

    if origin == 0.0 && destination > 0.0 {
        bend.kind = BendType::Bend;
    } else if origin > 0.0 && destination == 0.0 {
        bend.kind = BendType::ReleaseUp;
    } else if origin > 0.0 && destination > 0.0 {
        if destination > origin {
            bend.kind = BendType::Bend;
        } else if destination < origin {
            bend.kind = BendType::ReleaseUp;
        } else {
            bend.kind = BendType::Bend;
        }
    }

    bend.value = round_f64_to_i16(destination.max(origin) / semitone * 2.0);
    bend.points.push(BendPoint {
        position: 0,
        value: origin_val,
        vibrato: false,
    });
    bend.points.push(BendPoint {
        position: 6,
        value: i8::try_from(
            (i16::from(origin_val).saturating_add(i16::from(dest_val))).wrapping_div(2),
        )
        .unwrap_or_default(),
        vibrato: false,
    });
    bend.points.push(BendPoint {
        position: 12,
        value: dest_val,
        vibrato: false,
    });
    bend
}

/// GuitarScore addition: the points of a GPIF bend or whammy shape, in quarter tones and
/// positions 0-12: the origin, the middle (two points while it is held), the destination.
/// The middle is kept as stored, so a bend-and-release or a whammy dip (origin =
/// destination) survives; it used to be averaged away. So is its second offset, without
/// which a held bend was released at once. `None` for a shape that does not move from 0.
pub(crate) fn shape_points(shape: &WrittenBend) -> Option<Vec<BendPoint>> {
    let middle = middle_value(shape);
    if shape.origin == 0.0 && middle == 0.0 && shape.destination == 0.0 {
        return None;
    }
    let value = |hundredths: f64| round_f64_to_i8(hundredths / f64::from(GP_BEND_SEMITONE));
    let position = |percent: f64| {
        let position = percent.clamp(0.0, 100.0) * f64::from(BEND_EFFECT_MAX_POSITION) / 100.0;
        u8::try_from(round_f64_to_i32(position)).unwrap_or(BEND_EFFECT_MAX_POSITION)
    };
    let point = |position, value| BendPoint {
        position,
        value,
        vibrato: false,
    };
    let reached = shape.middle_offset_1.unwrap_or(50.0);
    let left = shape.middle_offset_2.unwrap_or(reached);
    // GuitarScore fix: a bend that is over early (or starts late) leaves its middle, on the
    // straight way between its ends, at the place it has in a new bend. Outside the bend it
    // says nothing; read as a point, it made a quick bend reach its height far too late.
    let starts = shape.origin_offset.unwrap_or(0.0);
    let ends = shape.destination_offset.unwrap_or(100.0);
    let on_the_way = (shape.origin.min(shape.destination)..=shape.origin.max(shape.destination))
        .contains(&middle);
    if on_the_way && starts <= ends && (reached > ends || starts > reached) {
        return Some(vec![
            point(position(starts), value(shape.origin)),
            point(position(ends), value(shape.destination)),
        ]);
    }
    let (reached, left) = (position(reached), position(left));
    let origin = position(shape.origin_offset.unwrap_or(0.0)).min(reached);
    let mut points = vec![
        point(origin, value(shape.origin)),
        point(reached, value(middle)),
    ];
    if left > reached {
        points.push(point(left, value(middle)));
    }
    points.push(point(
        position(shape.destination_offset.unwrap_or(100.0)).max(left),
        value(shape.destination),
    ));
    Some(points)
}

/// The middle value of a shape: half way when the file has none.
fn middle_value(shape: &WrittenBend) -> f64 {
    shape
        .middle
        .unwrap_or((shape.origin + shape.destination) / 2.0)
}

/// GuitarScore addition: a whammy-bar effect from its GPIF shape (see [`shape_points`]).
pub(crate) fn build_whammy_effect(shape: WrittenBend) -> Option<BendEffect> {
    let points = shape_points(&shape)?;
    let kind = if shape.destination == shape.origin {
        BendType::Dip
    } else if shape.destination < shape.origin {
        BendType::Dive
    } else {
        BendType::ReleaseUp
    };
    Some(BendEffect {
        kind,
        points,
        written: Some(shape),
        ..BendEffect::default()
    })
}

/// GuitarScore addition: a note bend from its GPIF shape (see [`shape_points`]). The kind
/// follows the shape: up (destination higher), release (lower), bend-and-release (back to
/// the origin through a higher middle), prebend (held above 0).
pub(crate) fn build_note_bend(shape: WrittenBend) -> Option<BendEffect> {
    let points = shape_points(&shape)?;
    let WrittenBend {
        origin,
        destination,
        ..
    } = shape;
    let middle = middle_value(&shape);
    let kind = if destination > origin {
        BendType::Bend
    } else if destination < origin {
        BendType::ReleaseUp
    } else if middle > origin {
        BendType::BendRelease
    } else if middle < origin {
        BendType::PrebendRelease
    } else {
        BendType::Prebend
    };
    let highest = origin.max(middle).max(destination);
    Some(BendEffect {
        kind,
        value: round_f64_to_i16(highest / f64::from(GP_BEND_SEMITONE) * 2.0),
        points,
        written: Some(shape),
        ..BendEffect::default()
    })
}

/// GuitarScore addition: our own shape properties (`GuitarScoreBend`, `GuitarScoreWhammy`)
/// end in `@ origin middle destination`: the three values (quarter tones) Guitar Pro was
/// given beside them. The property's shape counts only while the file's three points still
/// hold those values; a bend or whammy changed in Guitar Pro (which may keep properties it
/// does not know) wins over the stale copy.
pub(crate) fn split_shape_stamp(text: &str) -> Option<(&str, [i8; 3])> {
    let (shape, stamp) = text.split_once('@')?;
    let mut values = stamp
        .split_whitespace()
        .map(|value| value.parse::<i8>().ok());
    let stamp = [values.next()??, values.next()??, values.next()??];
    values.next().is_none().then_some((shape, stamp))
}

/// Whether a file's three shape values (in GPIF's units: [`GP_BEND_SEMITONE`] to the
/// model's step) are the ones `stamp` records.
pub(crate) fn matches_stamp(
    stamp: [i8; 3],
    origin: f64,
    middle: Option<f64>,
    destination: f64,
) -> bool {
    let quarter_tones = |value: f64| value / f64::from(GP_BEND_SEMITONE);
    let close =
        |value: f64, expected: i8| (quarter_tones(value) - f64::from(expected)).abs() < 0.01;
    let [first, mid, last] = stamp;
    close(origin, first)
        && middle.is_some_and(|middle| close(middle, mid))
        && close(destination, last)
}

/// GuitarScore addition: a note bend from our own `GuitarScoreBend` property: the kind
/// number (`from_bend_type`) then `position:value` points. `None` for text that is not a
/// shape.
pub(crate) fn parse_bend_shape(text: &str) -> Option<BendEffect> {
    let mut tokens = text.split_whitespace();
    let kind = get_bend_type(tokens.next()?.parse::<i8>().ok()?).ok()?;
    let mut points = Vec::new();
    for pair in tokens {
        let (position, value) = pair.split_once(':')?;
        let position = position.parse::<u8>().ok()?;
        let value = value.parse::<i8>().ok()?;
        if position > BEND_EFFECT_MAX_POSITION {
            return None;
        }
        points.push(BendPoint {
            position,
            value,
            vibrato: false,
        });
    }
    if points.is_empty() {
        return None;
    }
    Some(BendEffect {
        kind,
        points,
        ..BendEffect::default()
    })
}

/// GuitarScore addition: a whole whammy shape from our own `GuitarScoreWhammy` property
/// (`"0:0 6:-4 12:0"`: position in 0-12 and value in quarter tones). `None` for text that
/// is not a shape.
pub(crate) fn parse_whammy_shape(text: &str) -> Option<BendEffect> {
    let mut points = Vec::new();
    for pair in text.split_whitespace() {
        let (position, value) = pair.split_once(':')?;
        let position = position.parse::<u8>().ok()?;
        let value = value.parse::<i8>().ok()?;
        if position > BEND_EFFECT_MAX_POSITION {
            return None;
        }
        points.push(BendPoint {
            position,
            value,
            vibrato: false,
        });
    }
    if points.len() < 2 {
        return None;
    }
    let first = points.first()?.value;
    let last = points.last()?.value;
    let kind = if last == first {
        BendType::Dip
    } else if last < first {
        BendType::Dive
    } else {
        BendType::ReleaseUp
    };
    Some(BendEffect {
        kind,
        points,
        ..BendEffect::default()
    })
}

/// GuitarScore addition: the capo fret from a property list (`CapoFret`), if present.
/// Hostile values are clamped to the MIDI range instead of becoming an unplayable capo.
pub(super) fn extract_capo(properties: &[Property]) -> Option<i32> {
    properties
        .iter()
        .find(|p| p.name == "CapoFret")
        .and_then(|p| p.fret)
        .map(|capo| capo.clamp(0, 127))
}

/// GuitarScore addition: the channel's reverb and chorus sends (`GuitarScoreReverb`,
/// `GuitarScoreChorus`, MIDI values 0-127), if the file stores them. GP7 has no per-track
/// send, so only GuitarScore writes them; hostile values are clamped.
pub(super) fn extract_sends(properties: &[Property]) -> (Option<i8>, Option<i8>) {
    let send = |name: &str| {
        properties
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.number)
            .and_then(|value| i8::try_from(value.clamp(0, 127)).ok())
    };
    (send(REVERB_PROPERTY), send(CHORUS_PROPERTY))
}

/// GuitarScore addition: the track's symbol id, if the file stores one.
pub(crate) fn extract_symbol(properties: &[Property]) -> Option<String> {
    properties
        .iter()
        .find(|p| p.name == SYMBOL_PROPERTY)
        .and_then(|p| p.text.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The track property holding the app's instrument symbol (a GuitarScore addition).
pub(crate) const SYMBOL_PROPERTY: &str = "GuitarScoreSymbol";

/// GuitarScore addition: whether the track shows slash notation, from a GuitarScore
/// property (GP7 keeps the same switch in `PartConfiguration` bit 2, which wins when the
/// file has one).
pub(crate) fn extract_slash(properties: &[Property]) -> Option<bool> {
    properties
        .iter()
        .find(|p| p.name == SLASH_PROPERTY)
        .and_then(|p| p.number)
        .map(|value| value != 0)
}

/// The track property holding the slash-notation switch (a GuitarScore addition).
pub(crate) const SLASH_PROPERTY: &str = "GuitarScoreSlash";

/// The track property holding the reverb send (a GuitarScore addition).
pub(crate) const REVERB_PROPERTY: &str = "GuitarScoreReverb";
/// The track property holding the chorus send (a GuitarScore addition).
pub(crate) const CHORUS_PROPERTY: &str = "GuitarScoreChorus";

/// GuitarScore addition: the user-given tuning name from a property list, if non-empty.
pub(super) fn extract_tuning_label(properties: &[Property]) -> Option<String> {
    properties
        .iter()
        .find(|p| p.name == "Tuning")
        .and_then(|p| p.label.as_deref())
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
}

/// Extract tuning pitches from a property list.
///
/// GuitarScore fix: GPIF lists pitches from the lowest string up, while the legacy model
/// numbers strings from the highest (string 1) down, so the list is reversed.
pub(super) fn extract_tuning(properties: &[Property]) -> Vec<(i8, i8)> {
    for prop in properties {
        if prop.name == "Tuning"
            && let Some(pitches_str) = &prop.pitches
        {
            let pitches: Vec<i8> = pitches_str
                .split_whitespace()
                .filter_map(|s| s.parse::<i8>().ok())
                .collect();
            return pitches
                .iter()
                .rev()
                .enumerate()
                .map(|(i, &pitch)| (i8::try_from(i.saturating_add(1)).unwrap_or(i8::MAX), pitch))
                .collect();
        }
    }
    Vec::new()
}
