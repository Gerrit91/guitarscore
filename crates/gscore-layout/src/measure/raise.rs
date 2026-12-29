//! The marks over a tab, moved up for the rhythm written over it.
//!
//! They are drawn as over a plain tab first. Then what stands free over the tab moves up as a
//! whole, and what rises out of it (a bend's arrow) stretches; what belongs to the numbers
//! (ties, slides, the numbers themselves) stays.

use std::ops::Range;

use crate::draw::{DrawOp, Point};

/// How far over the top line the ink of the top string's numbers reaches.
const NUMBERS: f32 = 0.85;

/// Moves the operations of `ops` from `start` on up by `rise`, clear of the rhythm over the tab
/// whose top line is at `top`. An operation whose lowest point is outside `own` is
/// another staff's.
pub(crate) fn raise(ops: &mut [DrawOp], start: usize, top: f32, rise: f32, own: Range<f32>) {
    if rise <= 0.0 {
        return;
    }
    let edge = top - NUMBERS;
    let mut raised = false;
    for op in ops.iter_mut().skip(start) {
        // A mark's height is measured from the edge it moved with.
        if let DrawOp::Mark(tag) = op {
            tag.edge -= if raised { rise } else { 0.0 };
            continue;
        }
        raised = false;
        // A slur keeps its shape: it moves as a whole or not at all.
        let bends = matches!(op, DrawOp::Line { .. } | DrawOp::Curve { .. });
        let mut points = points(op);
        let lowest = points.iter().map(|point| point.y).fold(f32::MIN, f32::max);
        if !own.contains(&lowest) || (lowest >= edge && !bends) {
            continue;
        }
        raised = true;
        for point in &mut points {
            if lowest < edge || point.y < edge {
                point.y -= rise;
            }
        }
    }
}

/// The points an operation is drawn from.
fn points(op: &mut DrawOp) -> Vec<&mut Point> {
    match op {
        DrawOp::Line { from, to, .. } => vec![from, to],
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            ..
        }
        | DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            ..
        } => vec![from, control1, control2, to],
        DrawOp::Polygon { points, .. } => points.iter_mut().collect(),
        DrawOp::Rect { rect, .. } => vec![&mut rect.origin],
        DrawOp::Glyph { at, .. } | DrawOp::Text { at, .. } | DrawOp::VerticalText { at, .. } => {
            vec![at]
        }
        DrawOp::Mark(_) => Vec::new(),
    }
}
