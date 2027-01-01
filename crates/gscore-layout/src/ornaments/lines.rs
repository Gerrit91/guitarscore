//! Ornaments that connect notes or run along the staff: slurs, slides, legato runs, the
//! whammy line, and the palm-mute / let-ring rows below the staff.

use super::symbols::draw_slanted_wiggle;
use super::{Fret, LINE_THICKNESS};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::movable;
use crate::notation::draw_round_slur;
use gscore_model::{BEND_MAX_POSITION, BendPoint, MarkKind, SlideKind, WhammyShape};

/// How far a slur between two notes dips or rises.
const SLUR_CURVE: f32 = 0.9;
/// A hammer-on's slur: how far its ends sit from the string line (a share of the fret
/// number's size: clear of the digits with some air, two-digit numbers too), and how deep
/// it dips against its length, at least and at most.
const HAMMER_REACH: f32 = 0.62;
const HAMMER_DEPTH: (f32, f32, f32) = (0.1, 0.3, 1.3);
/// The baseline of the H and P letters above the tab staff's top line.
const HAMMER_LETTER_RISE: f32 = 1.3;
/// How far a slide line rises or falls on each side of the string line.
const SLIDE_SLANT: f32 = 0.35;
/// Height above the top line where a beat-level legato slur starts and ends; above the
/// measure numbers.
const LEGATO_BASE: f32 = 1.9;
/// How high a beat-level legato slur arches above its ends.
const LEGATO_ARCH: f32 = 1.0;
/// Whammy line heights above the top line: high and low end.
const WHAMMY_HEIGHTS: (f32, f32) = (3.4, 2.1);
/// Gap between the whammy line's high end and its labels' baseline, and their size.
const WHAMMY_LABEL_GAP: f32 = 0.5;
const WHAMMY_LABEL_SIZE: f32 = super::AMOUNT_SIZE;
/// How far above its lane line a whammy line's labels reach (their top).
pub(crate) const WHAMMY_REACH: f32 = WHAMMY_HEIGHTS.0
    + WHAMMY_LABEL_GAP
    + WHAMMY_LABEL_SIZE * crate::metrics::TextMetrics::NOTO_SANS.cap_height;
/// Whammy line: start after the note, stop before the next one, shortest length.
const WHAMMY_INSET: (f32, f32, f32) = (0.8, 0.8, 1.5);
/// Baseline of the first under-staff annotation row, below the bottom staff line.
pub(crate) const ANNOTATION_LANE: f32 = 2.2;
/// Distance between two under-staff annotation rows.
pub(crate) const ANNOTATION_ROW_GAP: f32 = 1.6;
/// How far an under-staff row's line is above its label's baseline.
pub(crate) const ANNOTATION_LINE_RISE: f32 = 0.4;
/// The size of "P.M." and "let ring" under the staff.
const RUN_SIZE: f32 = 1.2;
/// Gap between an under-staff label and its dashed line.
const LABEL_GAP: f32 = 0.3;
/// Dash and gap lengths of the under-staff lines.
const DASH: (f32, f32) = (0.5, 0.3);
/// Thickness of the under-staff rows; heavier than slurs so they read as text rows.
pub(crate) const ANNOTATION_THICKNESS: f32 = 0.2;
/// Safety cap for the dash loop.
const MAX_DASHES: usize = 4096;

/// Draws the slur or line that connects two neighbouring notes. `below` is the side a
/// hammer-on's slur bows to on the notation staff, when it is shown. `next_x` is where the
/// beat after the first note stands, a rest perhaps: a text goes before it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_link(
    origin_x: f32,
    target_x: f32,
    next_x: f32,
    top: f32,
    origin: &Fret,
    target: &Fret,
    below: Option<bool>,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    if origin.marks.direct_slide().is_none() && origin.marks.hammer {
        draw_hammer_run(
            &[(origin_x, origin), (target_x, target)],
            top,
            below,
            ctx,
            ops,
        );
        return;
    }
    let from_x = origin_x + origin.half_width() + 0.05;
    let to_x = target_x - target.half_width() - 0.05;
    if to_x <= from_x {
        return;
    }
    let y = top + ctx.staff.line_y(origin.line);
    if let Some(slide) = origin.marks.direct_slide() {
        if slide == SlideKind::LegatoSlideTo {
            // A legato slide is written as the slur alone (with "sl."), as Guitar Pro does.
            // Drawing the shift-slide's straight line through it as well made the two
            // lines clash.
            draw_slur(
                from_x,
                y,
                to_x,
                top + ctx.staff.line_y(target.line),
                -SLUR_CURVE,
                ops,
            );
            let string = movable::string_of(origin.line);
            movable::tag_slur(ops, MarkKind::SlurTab, string, origin_x, top);
            if !ctx.options.slide_text {
                return;
            }
            let from = ops.len();
            ops.push(DrawOp::Text {
                text: "sl.".to_owned(),
                at: Point::new((from_x + to_x.min(next_x)) / 2.0, y - SLUR_CURVE - 0.3),
                size: super::LETTER_SIZE,
                font: TextFont::Regular,
                anchor: TextAnchor::Middle,
                color: ColorToken::Annotation,
            });
            movable::tag(ops, from, MarkKind::Slide, string, origin_x, top);
        } else {
            // A shift slide is a line slanting the way the pitch goes, crossing the string
            // line, as in Guitar Pro's tablature.
            let descending = matches!((origin.fret, target.fret), (Some(a), Some(b)) if b < a);
            let rise = if descending {
                SLIDE_SLANT
            } else {
                -SLIDE_SLANT
            };
            ops.push(DrawOp::Line {
                from: Point::new(from_x, y - rise),
                to: Point::new(to_x, y + rise),
                thickness: LINE_THICKNESS,
                color: ColorToken::Notation,
            });
        }
    }
}

/// A run of hammer-ons and pull-offs on one string (each fret number at its x, in order):
/// one slur over the numbers, from the top of the first to the top of the last, so the
/// numbers may stand close; under them when the notation staff's slur bows below (`below`,
/// as Guitar Pro writes it), or without a notation staff on the lowest string. Each step's
/// letter (H or P, from the two frets) goes in a row just above the tab staff.
pub(crate) fn draw_hammer_run(
    run: &[(f32, &Fret)],
    top: f32,
    below: Option<bool>,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let (Some(&(first_x, first)), Some(&(last_x, last))) = (run.first(), run.last()) else {
        return;
    };
    if last_x <= first_x {
        return;
    }
    let lowest = ctx.staff.lines().saturating_sub(1);
    let below = below.unwrap_or(first.line == lowest && last.line == lowest);
    // Half a fret number's height, and a little air.
    let reach = ctx.options.fret_size * HAMMER_REACH;
    // Or a harmonic's frame, which is taller.
    let end_y = |fret: &Fret| {
        let y = top + ctx.staff.line_y(fret.line);
        let reach = fret.frame_reach(below).map_or(reach, |up| reach.max(up));
        if below { y + reach } else { y - reach }
    };
    // Part of a circle from just inside one number to just inside the last, as on the
    // notation staff (Guitar Pro draws both alike), flatter on the tab.
    let step = run
        .windows(2)
        .map(|pair| match pair {
            [(a, _), (b, _)] => b - a,
            _ => 0.0,
        })
        .fold(f32::MAX, f32::min);
    let inset = step.min(2.0) * 0.15;
    let (from, to) = (
        Point::new(first_x + inset, end_y(first)),
        Point::new(last_x - inset, end_y(last)),
    );
    let depth = ((to.x - from.x) * HAMMER_DEPTH.0).clamp(HAMMER_DEPTH.1, HAMMER_DEPTH.2);
    let arc = draw_round_slur(
        from,
        to,
        depth,
        if below { 1.0 } else { -1.0 },
        ColorToken::Notation,
        ops,
    );
    let string = movable::string_of(first.line);
    movable::tag_slur(ops, MarkKind::SlurTab, string, first_x, top);
    for pair in run.windows(2) {
        let [(origin_x, origin), (target_x, target)] = pair else {
            continue;
        };
        let pull_off = matches!(
            (origin.fret, target.fret),
            (Some(from), Some(to)) if to < from
        );
        // In the row above the staff, or above a slur that rises into it (on the top string).
        let x = (origin_x + target_x) / 2.0;
        let mut baseline = top - HAMMER_LETTER_RISE;
        if !below {
            baseline = baseline.min(arc.outermost(x - 0.5, x + 0.5) - 0.4);
        }
        let from = ops.len();
        ops.push(DrawOp::Text {
            text: if pull_off { "P" } else { "H" }.to_owned(),
            at: Point::new(x, baseline),
            size: super::LETTER_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        });
        let string = movable::string_of(origin.line);
        movable::tag(ops, from, MarkKind::HammerTab, string, *origin_x, top);
    }
}

/// Draws the wiggle of a pick slide from the muted note at `origin_x` to the next note at
/// `target_x`, along the string line.
pub(crate) fn draw_pick_slide(
    origin_x: f32,
    target_x: f32,
    top: f32,
    origin: &Fret,
    target: &Fret,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let from_x = origin_x + origin.half_width() + 0.1;
    let to_x = target_x - target.half_width() - 0.1;
    if to_x <= from_x {
        return;
    }
    let from = Point::new(from_x, top + ctx.staff.line_y(origin.line));
    let to = Point::new(to_x, top + ctx.staff.line_y(target.line));
    draw_slanted_wiggle(from, to, 0.16, 0.45, ops);
}

/// Draws a short piece of a shift slide that stops at a system break, in the direction the
/// pitch goes. It is slanted, not flat: flat on the string line it would be invisible.
pub(crate) fn draw_slide_fragment(
    from_x: f32,
    to_x: f32,
    y: f32,
    descending: bool,
    ops: &mut Vec<DrawOp>,
) {
    if to_x <= from_x {
        return;
    }
    let rise = if descending {
        SLIDE_SLANT
    } else {
        -SLIDE_SLANT
    };
    ops.push(DrawOp::Line {
        from: Point::new(from_x, y - rise),
        to: Point::new(to_x, y + rise),
        thickness: LINE_THICKNESS,
        color: ColorToken::Notation,
    });
}

/// A level dashed line from `from_x` to `end_x` at `y`, in `color`.
pub(crate) fn draw_dashes(
    from_x: f32,
    end_x: f32,
    y: f32,
    color: ColorToken,
    ops: &mut Vec<DrawOp>,
) {
    let mut x = from_x;
    for _ in 0..MAX_DASHES {
        if x >= end_x {
            break;
        }
        let next = (x + DASH.0).min(end_x);
        ops.push(DrawOp::Line {
            from: Point::new(x, y),
            to: Point::new(next, y),
            thickness: ANNOTATION_THICKNESS,
            color,
        });
        x = next + DASH.1;
    }
}

/// Draws the slur of a tie from its origin to the hidden continuation.
pub(crate) fn draw_tie(
    origin_x: f32,
    target_x: f32,
    top: f32,
    origin: &Fret,
    target: &Fret,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let from_x = origin_x + origin.half_width() + 0.05;
    let to_x = target_x - target.half_width() - 0.05;
    if to_x <= from_x {
        return;
    }
    let y = top + ctx.staff.line_y(origin.line);
    // A short tie between close numbers stays shallow, not a deep notch.
    let curve = SLUR_CURVE.min((to_x - from_x) * 0.35);
    draw_slur(
        from_x,
        y,
        to_x,
        top + ctx.staff.line_y(target.line),
        curve,
        ops,
    );
}

/// A short fragment of a tie that continues across a system break.
pub(crate) fn draw_tie_fragment(
    from_x: f32,
    to_x: f32,
    y: f32,
    thickness: f32,
    ops: &mut Vec<DrawOp>,
) {
    let distance = to_x - from_x;
    let handle = distance / 3.0;
    ops.push(DrawOp::Curve {
        from: Point::new(from_x, y),
        to: Point::new(to_x, y),
        control1: Point::new(from_x + handle, y + SLUR_CURVE),
        control2: Point::new(to_x - handle, y + SLUR_CURVE),
        thickness,
        color: ColorToken::Notation,
    });
}

/// Draws a whole beat-level legato run as one slur above the staff.
pub(crate) fn draw_legato_run(start_x: f32, end_x: f32, top: f32, ops: &mut Vec<DrawOp>) {
    let start = start_x - 0.6;
    let end = end_x + 0.6;
    if end <= start {
        return;
    }
    draw_slur(
        start,
        top - LEGATO_BASE,
        end,
        top - LEGATO_BASE,
        -LEGATO_ARCH,
        ops,
    );
    movable::tag_slur(ops, MarkKind::LegatoTab, None, start_x, top);
}

/// Draws the whammy-bar line of the column at `x`, within its space up to `span_end`, as
/// Guitar Pro does: a line that follows the shape over the beat (a dip goes down and back
/// up), with the depth in whole steps written above each turning point.
pub(crate) fn draw_whammy(
    x: f32,
    span_end: f32,
    top: f32,
    whammy: &WhammyShape,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let points = &whammy.points;
    let values = || points.iter().map(|p| f32::from(p.value));
    let down = values().fold(0.0_f32, |deepest, value| deepest.max(-value));
    let up = values().fold(0.0_f32, |highest, value| highest.max(value));
    if down + up <= 0.0 {
        return;
    }
    let right = ctx.options.page_width - ctx.options.margin_right;
    let start_x = x + WHAMMY_INSET.0;
    let end_x = (span_end - WHAMMY_INSET.1)
        .max(start_x + WHAMMY_INSET.2)
        .min(right);
    if end_x <= start_x {
        return;
    }
    // The deepest point sits at the band's low end, the highest at its high end.
    let (high, low) = (top - WHAMMY_HEIGHTS.0, top - WHAMMY_HEIGHTS.1);
    let per_quarter = (low - high) / (down + up);
    let at = |position: u8, value: i8| {
        Point::new(
            start_x + (end_x - start_x) * f32::from(position) / f32::from(BEND_MAX_POSITION),
            low - (f32::from(value) + down) * per_quarter,
        )
    };
    let mut corners: Vec<Point> = points.iter().map(|p| at(p.position, p.value)).collect();
    // Held level before the first point and after the last.
    if let Some(first) = corners.first().copied()
        && first.x > start_x
    {
        corners.insert(0, Point::new(start_x, first.y));
    }
    if let Some(last) = corners.last().copied()
        && last.x < end_x
    {
        corners.push(Point::new(end_x, last.y));
    }
    let from = ops.len();
    for pair in corners.windows(2) {
        let [from, to] = pair else { continue };
        ops.push(DrawOp::Line {
            from: *from,
            to: *to,
            thickness: LINE_THICKNESS,
            color: ColorToken::Annotation,
        });
    }
    for (index, point) in points.iter().enumerate() {
        if !is_turning_point(points, index) {
            continue;
        }
        // Labels at the ends of the line stay inside it, clear of the neighbours' labels.
        let anchor = match point.position {
            0 => TextAnchor::Start,
            BEND_MAX_POSITION => TextAnchor::End,
            _ => TextAnchor::Middle,
        };
        ops.push(DrawOp::Text {
            text: whammy_label(point.value),
            at: Point::new(at(point.position, point.value).x, high - WHAMMY_LABEL_GAP),
            size: WHAMMY_LABEL_SIZE,
            font: TextFont::Regular,
            anchor,
            color: ColorToken::Annotation,
        });
    }
    movable::tag(ops, from, MarkKind::Whammy, None, x, top);
}

/// Whether point `index` of a whammy shape gets a label: it is away from 0 and the bar
/// stops there or turns (the first point of a level stretch; the start when it is held).
fn is_turning_point(points: &[BendPoint], index: usize) -> bool {
    let value = |i: usize| points.get(i).map(|p| p.value);
    let Some(here) = value(index) else {
        return false;
    };
    if here == 0 {
        return false;
    }
    let before = index.checked_sub(1).and_then(value);
    if before == Some(here) {
        return false;
    }
    let incoming = before.map(|before| here.cmp(&before));
    // The next point that differs, so a held level counts as a stop.
    let outgoing = points
        .iter()
        .skip(index.saturating_add(1))
        .map(|p| p.value)
        .find(|next| *next != here)
        .map(|next| next.cmp(&here));
    incoming.is_none() || outgoing != incoming
}

/// A whammy depth in whole steps, as Guitar Pro writes it: -1, -1/2, +1 1/2.
pub(crate) fn whammy_label(quarter_tones: i8) -> String {
    let sign = if quarter_tones < 0 { "-" } else { "+" };
    let quarters = quarter_tones.unsigned_abs();
    let whole = quarters / 4;
    let fraction = match quarters % 4 {
        1 => "1/4",
        2 => "1/2",
        3 => "3/4",
        _ => "",
    };
    match (whole, fraction) {
        (whole, "") => format!("{sign}{whole}"),
        (0, fraction) => format!("{sign}{fraction}"),
        (whole, fraction) => format!("{sign}{whole} {fraction}"),
    }
}

/// The baseline of under-staff row `lane` (0 = right under the staff) of a staff whose
/// top line is at `top`.
pub(crate) fn under_staff_baseline(lane: usize, top: f32, ctx: &Context<'_>) -> f32 {
    top + ctx.staff.height() + ANNOTATION_LANE + lane as f32 * ANNOTATION_ROW_GAP
}

/// Draws a `P.M.` or `let ring` row below the staff from `start_x` to `end_x`. `lane` is
/// the row index below the staff (0 for the first present row). Without `label` the run
/// goes on from the measure before; unless `closed` it goes on into the next one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_under_staff_run(
    start_x: f32,
    end_x: f32,
    label: Option<&str>,
    closed: bool,
    lane: usize,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> f32 {
    let baseline = under_staff_baseline(lane, top, ctx);
    // A run that goes on from the measure before has no label: its line simply continues.
    let line_start = match label {
        Some(label) => {
            ops.push(DrawOp::Text {
                text: label.to_owned(),
                at: Point::new(start_x, baseline),
                size: RUN_SIZE,
                font: TextFont::Bold,
                anchor: TextAnchor::Start,
                color: ColorToken::Annotation,
            });
            start_x + crate::pdf::bold_text_width(label, RUN_SIZE) + LABEL_GAP
        }
        None => start_x,
    };
    let y = baseline - ANNOTATION_LINE_RISE;
    draw_under_line(line_start, end_x, y, closed, ops);
    line_start
}

/// The dashed line of an under-staff row at `y`; nothing when it has no length. With `closed`
/// it ends in a small tick, as in Guitar Pro's own tablature (not where the run goes on into
/// the next measure).
pub(crate) fn draw_under_line(from: f32, to: f32, y: f32, closed: bool, ops: &mut Vec<DrawOp>) {
    if to <= from {
        return;
    }
    draw_dashes(from, to, y, ColorToken::Annotation, ops);
    if closed {
        ops.push(DrawOp::Line {
            from: Point::new(to, y - 0.3),
            to: Point::new(to, y + 0.3),
            thickness: ANNOTATION_THICKNESS,
            color: ColorToken::Annotation,
        });
    }
}

/// Draws the sign of a golpe with the thumb at `x`, in under-staff row `lane`.
pub(crate) fn draw_golpe_below(
    x: f32,
    lane: usize,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let bottom = under_staff_baseline(lane, top, ctx);
    let scale = super::beat::GOLPE_SCALE;
    let from = ops.len();
    super::notes::draw_glyph_centered(crate::glyph::Glyph::Golpe, x, bottom, scale, ctx, ops);
    movable::tag(ops, from, MarkKind::GolpeThumb, None, x, top);
}

/// Draws a slur from `from_x` to `to_x`; `curve` is positive for a dip below the notes and
/// negative for an arch above them.
fn draw_slur(from_x: f32, from_y: f32, to_x: f32, to_y: f32, curve: f32, ops: &mut Vec<DrawOp>) {
    let distance = to_x - from_x;
    let handle = distance / 3.0;
    ops.push(DrawOp::Curve {
        from: Point::new(from_x, from_y),
        to: Point::new(to_x, to_y),
        control1: Point::new(from_x + handle, from_y + curve),
        control2: Point::new(to_x - handle, to_y + curve),
        thickness: LINE_THICKNESS,
        color: ColorToken::Notation,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(values: &[(u8, i8)]) -> Vec<String> {
        let points: Vec<BendPoint> = values
            .iter()
            .map(|&(position, value)| BendPoint { position, value })
            .collect();
        (0..points.len())
            .filter(|&index| is_turning_point(&points, index))
            .filter_map(|index| points.get(index))
            .map(|point| whammy_label(point.value))
            .collect()
    }

    #[test]
    fn whammy_depths_are_written_in_whole_steps() {
        let labels: Vec<_> = [-8, -4, -2, -6, 4, 6, -1].map(whammy_label).into();
        assert_eq!(
            labels,
            ["-2", "-1", "-1/2", "-1 1/2", "+1", "+1 1/2", "-1/4"]
        );
    }

    #[test]
    fn only_turning_points_away_from_zero_are_labelled() {
        // A dip is labelled at its bottom, a dive at its end, a release at its start.
        assert_eq!(labelled(&[(0, 0), (6, -8), (12, 0)]), ["-2"]);
        assert_eq!(labelled(&[(0, 0), (12, -8)]), ["-2"]);
        assert_eq!(labelled(&[(0, -8), (12, 0)]), ["-2"]);
        // A held level is labelled once; a point on the way down is not labelled.
        assert_eq!(labelled(&[(0, 0), (4, -8), (8, -8), (12, 0)]), ["-2"]);
        assert_eq!(labelled(&[(0, 0), (6, -4), (12, -8)]), ["-2"]);
        // Down, then up past zero: both extremes.
        assert_eq!(labelled(&[(0, 0), (4, -4), (8, 4), (12, 0)]), ["-1", "+1"]);
    }
}
