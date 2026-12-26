//! Barre signs: `B V` over the staff, with a dashed line over all the beats the barre is
//! held for, across barlines and from line to line.

use std::sync::Arc;

use gscore_model::Barre;

use super::{MeasureMarks, Placed};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::measure::MeasureLayout;
use crate::ornaments::draw_dashes;

const SIZE: f32 = 1.0;
/// How far left of its beat the sign starts.
const LEAD: f32 = 0.5;
/// Gap between the sign and its line, and between a line's end and what follows it.
const GAP: f32 = 0.4;
/// How far the line is above the sign's baseline, and how far its hook comes down.
const RISE: f32 = 0.35;
const HOOK: f32 = 0.6;
const HOOK_THICKNESS: f32 = 0.12;
/// The shortest line drawn.
const SHORTEST: f32 = 0.8;

/// The part of a held barre in one measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    barre: Barre,
    /// The first and last column under it.
    from: usize,
    to: usize,
    /// Whether the barre starts and ends in this measure.
    starts: bool,
    ends: bool,
}

/// Finds the barres of a track's `measures` and gives each measure its parts: beats one
/// after the other with the same barre are one.
pub(super) fn plan(measures: &[Arc<MeasureLayout>], marks: &mut [MeasureMarks]) {
    let mut held: Option<Barre> = None;
    // The measure of the part before.
    let mut before: Option<usize> = None;
    for (index, measure) in measures.iter().enumerate() {
        for (column, barre) in measure.column_barres().enumerate() {
            let goes_on = barre.is_some() && barre == held;
            if held.is_some()
                && !goes_on
                && let Some(part) = before.and_then(|at| last_part(marks, at))
            {
                part.ends = true;
            }
            held = barre;
            let Some(barre) = barre else {
                continue;
            };
            if goes_on
                && before == Some(index)
                && let Some(part) = last_part(marks, index)
            {
                part.to = column;
                continue;
            }
            if let Some(marks) = marks.get_mut(index) {
                marks.barres.push(Part {
                    barre,
                    from: column,
                    to: column,
                    starts: !goes_on,
                    ends: false,
                });
                before = Some(index);
            }
        }
    }
    if held.is_some()
        && let Some(part) = before.and_then(|at| last_part(marks, at))
    {
        part.ends = true;
    }
}

fn last_part(marks: &mut [MeasureMarks], measure: usize) -> Option<&mut Part> {
    marks.get_mut(measure)?.barres.last_mut()
}

/// Draws a measure's barres on `baseline`. One that goes on from the line before is named
/// again at the start of its line.
pub(super) fn draw(
    placed: &Placed<'_>,
    xs: &[f32],
    baseline: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    // Where the sign before ends: the next one never runs into it.
    let mut free = f32::NEG_INFINITY;
    for part in &placed.marks.barres {
        let Some(&first) = xs.get(part.from) else {
            continue;
        };
        let mut line = placed.left;
        if part.starts || placed.first {
            let label = part.barre.label();
            let x = (first - LEAD).max(free);
            line = x + ctx.fonts.text.width(&label, SIZE) + GAP;
            free = line;
            ops.push(DrawOp::Text {
                text: label,
                at: Point::new(x, baseline),
                size: SIZE,
                font: TextFont::Regular,
                anchor: TextAnchor::Start,
                color: ColorToken::Annotation,
            });
        }
        let y = baseline - RISE;
        let end = if part.ends {
            // Up to the next beat, which is no longer held.
            let next = xs.get(part.to.saturating_add(1)).map(|next| next - LEAD);
            next.unwrap_or(placed.right) - GAP
        } else {
            placed.right
        };
        if end - line < SHORTEST {
            continue;
        }
        draw_dashes(line, end, y, ColorToken::Annotation, ops);
        if part.ends {
            ops.push(DrawOp::Line {
                from: Point::new(end, y),
                to: Point::new(end, y + HOOK),
                thickness: HOOK_THICKNESS,
                color: ColorToken::Annotation,
            });
        }
        free = free.max(end + GAP);
    }
}
