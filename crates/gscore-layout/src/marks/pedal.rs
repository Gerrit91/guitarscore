//! Sustain pedal marks: "Ped." where the pedal goes down and a star where it comes up, with a
//! thin line between them, in a row under all else that belongs to the track. A line held
//! over the end of a system goes on in the next one.

use gscore_model::{MarkKind, PedalSpan};

use super::{MeasureMarks, Placed};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point};
use crate::glyph::Glyph;
use crate::movable::tag_run;

const SCALE: f32 = 0.8;
/// How far left of its beat "Ped." starts, and a star ends.
const LEAD: f32 = 0.6;
/// Gap between the signs and the line, and between a sign and the next one.
const GAP: f32 = 0.3;
const THICKNESS: f32 = 0.12;
/// The shortest line drawn.
const SHORTEST: f32 = 0.6;
/// The row: the gap over the signs, and how far their baseline is under the row's top.
const ROW_GAP: f32 = 0.6;
pub(crate) const BASELINE: f32 = ROW_GAP + 2.2 * SCALE;
/// The height of the whole row.
pub(crate) const ROW: f32 = BASELINE + 0.3;

/// The part of a held pedal in one measure: where it goes down and comes up there (0 to 1),
/// `None` where it is held from the measure before or into the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Part {
    down: Option<f32>,
    up: Option<f32>,
}

/// Gives each measure its parts of the pedals `spans`.
pub(crate) fn plan(spans: &[PedalSpan], marks: &mut [MeasureMarks]) {
    for span in spans {
        let start = span.start.measure;
        // One lifted right on a barline ends the measure before it.
        let (last, up) = match span.end.measure.checked_sub(1) {
            Some(before) if span.end.position < 1e-3 => (before, 1.0),
            _ => (span.end.measure, span.end.position),
        };
        for measure in start..=last {
            if let Some(marks) = marks.get_mut(measure) {
                marks.pedals.push(Part {
                    down: (measure == start).then_some(span.start.position),
                    up: (measure == last).then_some(up),
                });
            }
        }
    }
}

/// Draws a measure's pedals on `baseline`. `free` is where the last sign on this line of
/// music ends: the next one never runs into it.
pub(crate) fn draw(
    placed: &Placed<'_>,
    baseline: f32,
    ctx: &Context<'_>,
    free: &mut f32,
    ops: &mut Vec<DrawOp>,
) {
    let (xs, _) = placed
        .layout
        .column_positions(placed.content, placed.stretch);
    let at = |position: f32| {
        let x = placed.layout.switch_x(&xs, position, placed.right);
        x.unwrap_or(placed.content)
    };
    for part in &placed.marks.pedals {
        let drawn = ops.len();
        let mut sign = |glyph: Glyph, right: bool, x: f32| {
            let bbox = ctx.fonts.music.bbox(glyph);
            let width = (bbox.x_max - bbox.x_min) * SCALE;
            let left = if right { x - width } else { x }.max(*free);
            ops.push(DrawOp::Glyph {
                glyph,
                at: Point::new(left - bbox.x_min * SCALE, baseline),
                scale: SCALE,
                color: ColorToken::Notation,
            });
            *free = left + width + GAP;
            (left - GAP, *free)
        };
        let from = match part.down {
            Some(position) => sign(Glyph::PedalDown, false, at(position) - LEAD).1,
            None if placed.first => placed.content - LEAD,
            None => placed.left,
        };
        let to = match part.up {
            Some(position) => sign(Glyph::PedalUp, true, at(position) - LEAD).0,
            None => placed.right,
        };
        if to - from >= SHORTEST || part.up.is_none() && to > from {
            ops.push(DrawOp::Line {
                from: Point::new(from, baseline),
                to: Point::new(to, baseline),
                thickness: THICKNESS,
                color: ColorToken::Notation,
            });
        }
        let goes_on = (part.down.is_none(), part.up.is_none());
        let x = part.down.map_or(placed.left, at);
        tag_run(ops, drawn, MarkKind::Pedal, x, baseline, goes_on);
    }
}
