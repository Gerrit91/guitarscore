//! Value conversions for the GPIF export: ids, XML escaping, dynamics, note values,
//! slides, harmonics, directions.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// GuitarScore addition: returns the counter's current id and advances it.
pub(super) fn next_id(counter: &mut i32) -> GpResult<i32> {
    let id = *counter;
    *counter = counter
        .checked_add(1)
        .ok_or_else(|| GpError::FormatError("too many elements to number".to_owned()))?;
    Ok(id)
}

/// GuitarScore addition: the id of a track's bar for a measure; bars are numbered track by
/// track (`track * measure_count + measure`).
pub(super) fn bar_id(track: usize, measure_count: usize, measure: usize) -> GpResult<i32> {
    track
        .checked_mul(measure_count)
        .and_then(|first| first.checked_add(measure))
        .and_then(|id| i32::try_from(id).ok())
        .ok_or_else(|| GpError::FormatError("too many bars to number".to_owned()))
}

pub(super) fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// GuitarScore addition: `text` as a CDATA block, split where it would close the block
/// early (an input holding `]]>` cannot break the XML). Guitar Pro writes free text such
/// as a sound path in CDATA.
pub(super) fn cdata(text: &str) -> String {
    format!("<![CDATA[{}]]>", text.replace("]]>", "]]]]><![CDATA[>"))
}

pub(super) fn velocity_to_dynamic(velocity: i16) -> &'static str {
    let levels: [(i16, &str); 8] = [
        (MIN_VELOCITY, "PPP"),
        (MIN_VELOCITY + VELOCITY_INCREMENT, "PP"),
        (MIN_VELOCITY + VELOCITY_INCREMENT * 2, "P"),
        (MIN_VELOCITY + VELOCITY_INCREMENT * 3, "MP"),
        (MIN_VELOCITY + VELOCITY_INCREMENT * 4, "MF"),
        (FORTE, "F"),
        (MIN_VELOCITY + VELOCITY_INCREMENT * 6, "FF"),
        (MIN_VELOCITY + VELOCITY_INCREMENT * 7, "FFF"),
    ];
    let mut best = "F";
    let mut best_diff = u16::MAX;
    for (v, name) in &levels {
        let diff = velocity.abs_diff(*v);
        if diff < best_diff {
            best_diff = diff;
            best = name;
        }
    }
    best
}

pub(super) fn note_value_str(value: u16) -> &'static str {
    match value {
        1 => "Whole",
        2 => "Half",
        4 => "Quarter",
        8 => "Eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        128 => "128th",
        _ => "Quarter",
    }
}

pub(super) fn slide_types_to_flags(slides: &[SlideType]) -> i32 {
    let mut flags = 0i32;
    for s in slides {
        flags |= match s {
            SlideType::ShiftSlideTo => 0x01,
            SlideType::LegatoSlideTo => 0x02,
            SlideType::OutDownwards => 0x04,
            SlideType::OutUpWards => 0x08,
            SlideType::IntoFromBelow => 0x10,
            SlideType::IntoFromAbove => 0x20,
            SlideType::PickSlideDown => 0x40,
            SlideType::PickSlideUp => 0x80,
            SlideType::None => 0,
        };
    }
    flags
}

pub(super) fn harmonic_type_str(kind: &HarmonicType) -> &'static str {
    match kind {
        HarmonicType::Natural => "Natural",
        HarmonicType::Artificial => "Artificial",
        HarmonicType::Pinch => "Pinch",
        HarmonicType::Tapped => "Tap",
        HarmonicType::Semi => "Semi",
    }
}

pub(super) fn direction_sign_str(d: &DirectionSign) -> &'static str {
    match d {
        DirectionSign::Coda => "Coda",
        DirectionSign::DoubleCoda => "DoubleCoda",
        DirectionSign::Segno => "Segno",
        DirectionSign::SegnoSegno => "SegnoSegno",
        DirectionSign::Fine => "Fine",
        DirectionSign::DaCapo => "DaCapo",
        DirectionSign::DaCapoAlCoda => "DaCapoAlCoda",
        DirectionSign::DaCapoAlDoubleCoda => "DaCapoAlDoubleCoda",
        DirectionSign::DaCapoAlFine => "DaCapoAlFine",
        DirectionSign::DaSegno => "DaSegno",
        DirectionSign::DaSegnoAlCoda => "DaSegnoAlCoda",
        DirectionSign::DaSegnoAlDoubleCoda => "DaSegnoAlDoubleCoda",
        DirectionSign::DaSegnoAlFine => "DaSegnoAlFine",
        DirectionSign::DaSegnoSegno => "DaSegnoSegno",
        DirectionSign::DaSegnoSegnoAlCoda => "DaSegnoSegnoAlCoda",
        DirectionSign::DaSegnoSegnoAlDoubleCoda => "DaSegnoSegnoAlDoubleCoda",
        DirectionSign::DaSegnoSegnoAlFine => "DaSegnoSegnoAlFine",
        DirectionSign::DaCoda => "DaCoda",
        DirectionSign::DaDoubleCoda => "DaDoubleCoda",
    }
}

/// GuitarScore addition: the numbers Guitar Pro gets for a bend or whammy. The file's own
/// while the points still are the ones they give (they are finer than the points),
/// otherwise the points': GPIF holds an origin, a middle that may be held, and a
/// destination, so of more points `middle` is written with its neighbours of the same value.
pub(super) fn bend_numbers(bend: &BendEffect, middle: &BendPoint) -> Option<WrittenBend> {
    let points = bend.points.as_slice();
    if let Some(written) = bend.written
        && gpif_import::shape_points(&written).as_deref() == Some(points)
        && is_finite(&written)
    {
        return Some(written);
    }
    let (first, last) = (points.first()?, points.last()?);
    let interior = points
        .get(1..points.len().saturating_sub(1))
        .unwrap_or_default();
    let (reached, left) = match interior {
        [only] => (only, only),
        _ => interior
            .chunk_by(|a, b| a.value == b.value)
            .find(|held| held.contains(middle))
            .and_then(|held| held.first().zip(held.last()))
            .unwrap_or((middle, middle)),
    };
    let value = |p: &BendPoint| f64::from(p.value) * f64::from(GP_BEND_SEMITONE);
    let offset =
        |p: &BendPoint| Some(f64::from(p.position) * 100.0 / f64::from(BEND_EFFECT_MAX_POSITION));
    Some(WrittenBend {
        origin: value(first),
        middle: Some(value(reached)),
        destination: value(last),
        origin_offset: offset(first),
        middle_offset_1: offset(reached),
        middle_offset_2: offset(left),
        destination_offset: offset(last),
    })
}

/// Whether every number of `shape` can be written.
fn is_finite(shape: &WrittenBend) -> bool {
    [shape.origin, shape.destination]
        .into_iter()
        .chain(shape.middle)
        .chain(shape.origin_offset)
        .chain(shape.middle_offset_1)
        .chain(shape.middle_offset_2)
        .chain(shape.destination_offset)
        .all(f64::is_finite)
}

/// GuitarScore addition: `shape` as Guitar Pro names its numbers after `Bend` in a note's
/// properties: origin, middle and destination value, then the four offsets. What the file
/// left out is left out again: a middle at its usual place would lie after the end of a
/// quick bend, where it is no part of it.
pub(super) fn bend_fields(shape: &WrittenBend) -> impl Iterator<Item = (&'static str, f64)> {
    [
        ("OriginValue", Some(shape.origin)),
        ("MiddleValue", shape.middle),
        ("DestinationValue", Some(shape.destination)),
        ("OriginOffset", shape.origin_offset),
        ("MiddleOffset1", shape.middle_offset_1),
        ("MiddleOffset2", shape.middle_offset_2),
        ("DestinationOffset", shape.destination_offset),
    ]
    .into_iter()
    .filter_map(|(name, number)| Some((name, number?)))
}

/// GuitarScore addition: the three values Guitar Pro gets, in quarter tones, for our own
/// shape properties (see `split_shape_stamp`).
pub(super) fn bend_stamp(shape: &WrittenBend) -> String {
    [shape.origin, middle_value(shape), shape.destination]
        .map(|value| (value / f64::from(GP_BEND_SEMITONE)).round().to_string())
        .join(" ")
}

fn middle_value(shape: &WrittenBend) -> f64 {
    shape
        .middle
        .unwrap_or((shape.origin + shape.destination) / 2.0)
}
