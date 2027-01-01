//! Marks lifted clear of what is drawn around them.
//!
//! Each mark (the H and P of hammer-ons and pull-offs, a trill, a tap, an accent over the
//! tab, a bend's amount) has its usual height, which does not know what else stands there:
//! a chord's other slurs, the bend of the beat before, a high note. Once a measure is
//! drawn, the marks that run into something move up until they are clear of it. A mark
//! that is clear stays exactly where it is.

use std::ops::Range;

use gscore_model::MarkKind;

use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, Rect, TextAnchor, TextFont};
use crate::glyph::Glyph;
use crate::movable::{MarkTag, Shape};

/// How far two boxes must reach into each other to run into each other: font boxes are a
/// little generous.
const EPSILON: f32 = 0.08;
/// The gap a lifted mark keeps to what is under it, and any mark to a note.
const GAP: f32 = 0.18;
/// How far a mark may be lifted at most; one with no room under that stays in place.
const MOST: f32 = 14.0;
/// How far a mark may be lifted over what crosses a barline: the room usually kept free.
const LEAST_ROOM: f32 = 3.5;
/// The gap between an octave sign and a measure number.
pub(crate) const OCTAVE_NUMBER_GAP: f32 = 0.35;
/// How many times one mark is lifted at most, each time over another obstacle.
const TRIES: usize = 64;
/// Straight pieces a curve is looked at in.
const CURVE_PIECES: u8 = 16;

/// A box on the page (y down).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Area {
    const NONE: Area = Area {
        left: f32::MAX,
        top: f32::MAX,
        right: f32::MIN,
        bottom: f32::MIN,
    };

    fn around(points: impl IntoIterator<Item = Point>) -> Area {
        points.into_iter().fold(Area::NONE, |area, point| Area {
            left: area.left.min(point.x),
            top: area.top.min(point.y),
            right: area.right.max(point.x),
            bottom: area.bottom.max(point.y),
        })
    }

    fn with(self, other: Area) -> Area {
        Area {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn up(self, by: f32) -> Area {
        Area {
            top: self.top - by,
            bottom: self.bottom - by,
            ..self
        }
    }
}

/// Something a mark must keep clear of.
#[derive(Debug, Clone, Copy)]
struct Obstacle {
    /// The drawing operation it belongs to.
    op: usize,
    area: Area,
    /// A notehead or fret number: a mark keeps a gap to it, where others may touch.
    note: bool,
}

impl Obstacle {
    fn meets(&self, mark: &Area) -> bool {
        let across = self.area.right.min(mark.right) - self.area.left.max(mark.left);
        let down = self.area.bottom.min(mark.bottom) - self.area.top.max(mark.top);
        across > EPSILON && down > if self.note { -GAP + 0.01 } else { EPSILON }
    }
}

/// A mark that may be lifted: its drawing operations and the box around them.
#[derive(Debug, Clone)]
struct Mark {
    ops: Range<usize>,
    area: Area,
    /// The letter of a hammer-on or pull-off, and its middle: a chord writes it once.
    letter: Option<(char, f32)>,
    /// It hangs under the staff (a string number) and gives way downwards.
    hangs: bool,
}

/// Lifts the marks among `ops` from `start` on that run into something. `stacks` are the
/// operations of each column's stacked marks, which move together. `notation` is the
/// notation staff's bottom line, if it is shown: a mark of the tab under it is not lifted
/// over it. Returns the tops of the lifted marks.
pub(super) fn settle(
    ops: &mut Vec<DrawOp>,
    start: usize,
    stacks: &[Range<usize>],
    notation: Option<f32>,
    ctx: &Context<'_>,
) -> Vec<f32> {
    let marks = marks(ops, start, stacks, notation, ctx);
    if marks.is_empty() {
        return Vec::new();
    }
    let all: Vec<Obstacle> = ops
        .iter()
        .enumerate()
        .skip(start)
        .flat_map(|(op, draw)| obstacles(op, draw, ctx))
        .collect();
    lift_clear(ops, marks, all, notation, MOST)
}

/// [`settle`] for what is drawn over the barlines once every measure stands, `ops` from
/// `start` on: its letters, and the marks and measure numbers it runs into. A bend's arrow at
/// the end of a bar counts too, as it reaches the number of the next.
pub(crate) fn settle_links(ops: &mut Vec<DrawOp>, start: usize, ctx: &Context<'_>) {
    let links: Vec<Obstacle> = ops
        .iter()
        .enumerate()
        .filter(|(op, draw)| *op >= start || matches!(draw, DrawOp::Polygon { .. }))
        .flat_map(|(op, draw)| obstacles(op, draw, ctx))
        .collect();
    if links.is_empty() {
        return;
    }
    let mut marks = marks(ops, 0, &[], None, ctx);
    for (index, op) in ops.iter().enumerate() {
        if is_bar_number(op, ctx) {
            marks.push(Mark {
                ops: index..index.saturating_add(1),
                area: area_of(op, ctx),
                letter: None,
                hangs: false,
            });
        }
    }
    marks.retain(|mark| mark.ops.start >= start || links.iter().any(|link| link.meets(&mark.area)));
    if marks.is_empty() {
        return;
    }
    let near = |area: &Area| {
        marks.iter().any(|mark| {
            area.right > mark.area.left
                && area.left < mark.area.right
                && area.top < mark.area.bottom + GAP
                && area.bottom > mark.area.top - LEAST_ROOM
        })
    };
    let all: Vec<Obstacle> = ops
        .iter()
        .enumerate()
        .flat_map(|(op, draw)| obstacles(op, draw, ctx))
        .filter(|other| near(&other.area))
        .collect();
    let _ = lift_clear(ops, marks, all, None, LEAST_ROOM);
}

/// Whether `op` is a measure number.
fn is_bar_number(op: &DrawOp, ctx: &Context<'_>) -> bool {
    matches!(op, DrawOp::Text {
        text,
        size,
        anchor: TextAnchor::Start,
        color: ColorToken::Annotation,
        ..
    } if (*size - ctx.options.measure_number_size).abs() < f32::EPSILON
        && text.chars().all(|c| c.is_ascii_digit()))
}

/// Puts the measure numbers that an octave sign runs into, or nearly does, over it.
pub(crate) fn numbers_over_octaves(ops: &mut [DrawOp], ctx: &Context<'_>) {
    let signs: Vec<Area> = ops
        .iter()
        .enumerate()
        .filter_map(|(index, op)| match op {
            DrawOp::Mark(tag) if tag.kind == MarkKind::Octave => {
                let drawn = ops.get(index.saturating_sub(tag.ops)..index)?.iter();
                Some(drawn.fold(Area::NONE, |area, op| area.with(area_of(op, ctx))))
            }
            _ => None,
        })
        .collect();
    for op in ops.iter_mut().filter(|op| is_bar_number(op, ctx)) {
        let own = area_of(op, ctx);
        let over = signs
            .iter()
            .filter(|sign| {
                own.left < sign.right + OCTAVE_NUMBER_GAP
                    && own.right > sign.left - OCTAVE_NUMBER_GAP
                    && own.top < sign.bottom + OCTAVE_NUMBER_GAP
                    && own.bottom > sign.top - OCTAVE_NUMBER_GAP
            })
            .map(|sign| own.bottom - sign.top + OCTAVE_NUMBER_GAP)
            .reduce(f32::max);
        if let Some(by) = over {
            lift(op, by);
        }
    }
}

/// Puts the parts of an octave sign's line in several bars back on one height, where some of
/// them gave way: that of the one furthest from the staff.
pub(crate) fn level_octaves(ops: &mut [DrawOp]) {
    struct Part {
        ops: Range<usize>,
        y: f32,
    }
    let mut lines: Vec<(MarkTag, Vec<Part>)> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        let DrawOp::Mark(tag) = op else { continue };
        let (MarkKind::Octave, Shape::Run(goes_on, _)) = (tag.kind, tag.shape) else {
            continue;
        };
        let own = index.saturating_sub(tag.ops)..index;
        // The dashes; a hook stands upright.
        let level = ops.get(own.clone()).unwrap_or_default().iter();
        let y = level.rev().find_map(|op| match op {
            DrawOp::Line { from, to, .. } if from.y.to_bits() == to.y.to_bits() => Some(from.y),
            _ => None,
        });
        let Some(y) = y else { continue };
        let part = Part { ops: own, y };
        let staff = |tag: &MarkTag| tag.bar.map(|(track, staff, _)| (track, staff));
        let before = lines
            .iter_mut()
            .rev()
            .find(|(last, _)| staff(last) == staff(tag))
            .filter(|(last, _)| goes_on && matches!(last.shape, Shape::Run(_, true)));
        match before {
            Some((last, parts)) => {
                *last = tag.clone();
                parts.push(part);
            }
            None => lines.push((tag.clone(), vec![part])),
        }
    }
    for (last, parts) in lines {
        let heights = parts.iter().map(|part| part.y);
        let furthest = if last.edge < parts.first().map_or(f32::MIN, |part| part.y) {
            heights.fold(f32::MIN, f32::max)
        } else {
            heights.fold(f32::MAX, f32::min)
        };
        for part in &parts {
            for op in ops.get_mut(part.ops.clone()).unwrap_or_default() {
                lift(op, part.y - furthest);
            }
        }
    }
}

/// Moves each of `marks` that runs into one of `all` up until it is clear, by `most` at
/// most; see [`settle`].
fn lift_clear(
    ops: &mut Vec<DrawOp>,
    marks: Vec<Mark>,
    all: Vec<Obstacle>,
    notation: Option<f32>,
    most: f32,
) -> Vec<f32> {
    let clashes = |mark: &Mark| {
        all.iter()
            .any(|other| !mark.ops.contains(&other.op) && other.meets(&mark.area))
    };
    if !marks.iter().any(clashes) {
        return Vec::new();
    }
    let upper = |mark: &Mark| notation.is_some_and(|line| mark.area.bottom < line);
    // A chord's strings hammered on together write one letter, over the outermost slur,
    // where a letter over each would stand in the next one's slur.
    let doubled: Vec<usize> = marks
        .iter()
        .filter(|mark| {
            mark.letter.is_some_and(|(letter, x)| {
                let same: Vec<&Mark> = marks
                    .iter()
                    .filter(|other| {
                        upper(other) == upper(mark)
                            && other
                                .letter
                                .is_some_and(|(l, at)| l == letter && (at - x).abs() < EPSILON)
                    })
                    .collect();
                same.iter().any(|other| clashes(other))
                    && same.iter().any(|other| {
                        (other.area.top, other.ops.start) < (mark.area.top, mark.ops.start)
                    })
            })
        })
        .map(|mark| mark.ops.start)
        .collect();
    let mut marks: Vec<Mark> = marks
        .into_iter()
        .filter(|mark| !doubled.contains(&mark.ops.start))
        .collect();
    // From the lowest up: the lower mark keeps its place, the one over it gives way.
    // Those that hang come first, from the highest down.
    marks.sort_by(|a, b| {
        b.hangs.cmp(&a.hangs).then(if a.hangs {
            a.area.top.total_cmp(&b.area.top)
        } else {
            b.area.bottom.total_cmp(&a.area.bottom)
        })
    });
    let mut standing: Vec<Obstacle> = all
        .into_iter()
        .filter(|other| {
            !doubled.contains(&other.op) && !marks.iter().any(|m| m.ops.contains(&other.op))
        })
        .collect();
    let mut tops = Vec::new();
    for mark in &marks {
        let mut area = mark.area;
        for _ in 0..TRIES {
            let met = standing.iter().filter(|other| other.meets(&area));
            let by = if mark.hangs {
                met.map(|other| other.area.bottom)
                    .reduce(f32::max)
                    .map(|under| area.top - under - GAP)
            } else {
                met.map(|other| other.area.top)
                    .reduce(f32::min)
                    .map(|over| area.bottom - over + GAP)
            };
            let Some(by) = by else {
                break;
            };
            area = area.up(by);
        }
        let lifted = mark.area.bottom - area.bottom;
        let crosses = !upper(mark) && notation.is_some_and(|line| area.top < line);
        if lifted.abs() > most || crosses || standing.iter().any(|other| other.meets(&area)) {
            area = mark.area;
        } else if lifted.abs() > 0.0 {
            for op in ops.get_mut(mark.ops.clone()).unwrap_or_default() {
                lift(op, lifted);
            }
            if !mark.hangs {
                tops.push(area.top);
            }
        }
        standing.push(Obstacle {
            op: mark.ops.start,
            area,
            note: false,
        });
    }
    let mut index = 0_usize;
    let mut kept = true;
    ops.retain(|op| {
        // A letter's tag goes with it.
        if !matches!(op, DrawOp::Mark(_)) {
            kept = !doubled.contains(&index);
        }
        index = index.saturating_add(1);
        kept
    });
    tops
}

/// The marks among `ops` from `start` on that may be lifted.
fn marks(
    ops: &[DrawOp],
    start: usize,
    stacks: &[Range<usize>],
    notation: Option<f32>,
    ctx: &Context<'_>,
) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let mut add = |range: Range<usize>, letter: Option<(char, f32)>| {
        let area = ops
            .get(range.clone())
            .unwrap_or_default()
            .iter()
            .fold(Area::NONE, |area, op| area.with(area_of(op, ctx)));
        if area != Area::NONE {
            marks.push(Mark {
                ops: range,
                area,
                letter,
                hangs: false,
            });
        }
    };
    let mut hanging: Vec<usize> = Vec::new();
    for stack in stacks {
        add(stack.clone(), None);
    }
    for (index, op) in ops.iter().enumerate().skip(start) {
        if stacks.iter().any(|stack| stack.contains(&index)) {
            continue;
        }
        let one = index..index.saturating_add(1);
        match op {
            DrawOp::Glyph {
                glyph:
                    Glyph::Trill
                    | Glyph::UpperMordent
                    | Glyph::LowerMordent
                    | Glyph::Turn
                    | Glyph::InvertedTurn,
                ..
            } => add(one, None),
            DrawOp::Text {
                text,
                at,
                color: ColorToken::Notation,
                font: TextFont::Regular,
                anchor: TextAnchor::Middle,
                ..
            } => {
                // A circled letter or number: four arcs, then the text.
                let circle = index.saturating_sub(4);
                let arcs = ops.get(circle..index).unwrap_or_default();
                let circled = arcs.len() == 4
                    && circle >= start
                    && arcs.iter().all(|arc| {
                        let area = area_of(arc, ctx);
                        matches!(arc, DrawOp::Curve { .. })
                            && area.left <= at.x + EPSILON
                            && area.right >= at.x - EPSILON
                            && area.right - area.left < 2.0
                    });
                match text.as_str() {
                    _ if circled => add(circle..index.saturating_add(1), None),
                    "H" => add(one, Some(('H', at.x))),
                    "P" => add(one, Some(('P', at.x))),
                    _ => {}
                }
            }
            // A fingering sign beside a head, in the way of a slur.
            DrawOp::Text {
                size,
                color: ColorToken::Notation,
                anchor: TextAnchor::End,
                ..
            } if (*size - crate::notation::FINGER_SIZE).abs() < f32::EPSILON => add(one, None),
            // A bend's amount stands over its arrowhead, or over a release's fall.
            DrawOp::Text {
                text,
                color: ColorToken::Annotation,
                ..
            } => {
                let arrow = index
                    .checked_sub(1)
                    .filter(|&before| before >= start)
                    .and_then(|before| ops.get(before))
                    .is_some_and(|before| matches!(before, DrawOp::Polygon { .. }));
                if arrow || text == "full" || text.contains('/') {
                    add(one, None);
                }
            }
            // An octave sign with its line; one under the staff gives way downwards.
            DrawOp::Mark(tag) if tag.kind == MarkKind::Octave => {
                let own = index.saturating_sub(tag.ops)..index;
                if own.start >= start {
                    let drawn = ops.get(own.clone()).unwrap_or_default().iter();
                    let under = drawn.fold(Area::NONE, |area, op| area.with(area_of(op, ctx)));
                    if under.top > tag.edge {
                        hanging.push(own.start);
                    }
                    add(own, None);
                }
            }
            _ => {}
        }
    }
    // A string number under the notation staff hangs from it (the tab's marks are stacks).
    if let Some(line) = notation {
        for mark in &mut marks {
            mark.hangs = mark.ops.len() == 5
                && mark.area.top > line
                && !stacks.iter().any(|stack| stack.contains(&mark.ops.start));
        }
    }
    for mark in &mut marks {
        mark.hangs |= hanging.contains(&mark.ops.start);
    }
    marks
}

/// What `op` puts in a mark's way: its box, or the boxes of a line's short pieces. The
/// staff and its ledger lines, barlines and masks are in nobody's way.
fn obstacles(op: usize, draw: &DrawOp, ctx: &Context<'_>) -> Vec<Obstacle> {
    let one = |area: Area, note: bool| vec![Obstacle { op, area, note }];
    let pieces = |points: Vec<Point>, thickness: f32| {
        points
            .windows(2)
            .map(|pair| {
                let area = Area::around(pair.iter().copied());
                let half = thickness / 2.0 + EPSILON;
                Obstacle {
                    op,
                    area: Area {
                        left: area.left - half,
                        top: area.top - half,
                        right: area.right + half,
                        bottom: area.bottom + half,
                    },
                    note: false,
                }
            })
            .collect()
    };
    match draw {
        DrawOp::Glyph { color, .. }
        | DrawOp::Text { color, .. }
        | DrawOp::Rect { color, .. }
        | DrawOp::Polygon { color, .. }
        | DrawOp::Line { color, .. }
        | DrawOp::Curve { color, .. }
        | DrawOp::Slur { color, .. }
            if matches!(
                color,
                ColorToken::Paper
                    | ColorToken::Staff
                    | ColorToken::Barline
                    | ColorToken::Highlight(_)
                    | ColorToken::HighlightEdge(_)
            ) =>
        {
            Vec::new()
        }
        DrawOp::Glyph { glyph, .. } => one(area_of(draw, ctx), is_notehead(*glyph)),
        DrawOp::Text { text, color, .. } if !text.trim().is_empty() => {
            one(area_of(draw, ctx), color.is_fret())
        }
        DrawOp::Rect { .. } | DrawOp::Polygon { .. } => one(area_of(draw, ctx), false),
        DrawOp::Line {
            from,
            to,
            thickness,
            ..
        } => {
            let steps = CURVE_PIECES;
            let at = |step: u8| {
                let t = f32::from(step) / f32::from(steps);
                Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
            };
            pieces((0..=steps).map(at).collect(), *thickness)
        }
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            thickness,
            ..
        }
        | DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            thickness,
            ..
        } => {
            let at = |step: u8| {
                let t = f32::from(step) / f32::from(CURVE_PIECES);
                let u = 1.0 - t;
                let mix = |a: f32, b: f32, c: f32, d: f32| {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                Point::new(
                    mix(from.x, control1.x, control2.x, to.x),
                    mix(from.y, control1.y, control2.y, to.y),
                )
            };
            pieces((0..=CURVE_PIECES).map(at).collect(), *thickness)
        }
        _ => Vec::new(),
    }
}

pub(crate) fn is_notehead(glyph: Glyph) -> bool {
    matches!(
        glyph,
        Glyph::NoteheadWhole
            | Glyph::NoteheadHalf
            | Glyph::NoteheadBlack
            | Glyph::NoteheadX
            | Glyph::NoteheadCircleX
            | Glyph::NoteheadDiamond
            | Glyph::NoteheadTriangle
            | Glyph::NoteheadTriangleOpen
            | Glyph::NoteheadHarmonic
    )
}

/// The box around `op`'s ink.
fn area_of(op: &DrawOp, ctx: &Context<'_>) -> Area {
    match op {
        DrawOp::Glyph {
            glyph, at, scale, ..
        } => {
            let bbox = ctx.fonts.music.bbox(*glyph);
            Area {
                left: at.x + bbox.x_min * scale,
                top: at.y - bbox.y_max * scale,
                right: at.x + bbox.x_max * scale,
                bottom: at.y - bbox.y_min * scale,
            }
        }
        DrawOp::Text {
            text,
            at,
            size,
            anchor,
            font,
            ..
        } => {
            let width = crate::text_width(text, *size, *font);
            let left = match anchor {
                TextAnchor::Start => at.x,
                TextAnchor::Middle => at.x - width / 2.0,
                TextAnchor::End => at.x - width,
            };
            Area {
                left,
                top: at.y - ctx.fonts.text.cap_height * size,
                right: left + width,
                bottom: at.y,
            }
        }
        DrawOp::Rect { rect, .. } => Area {
            left: rect.origin.x,
            top: rect.origin.y,
            right: rect.origin.x + rect.width,
            bottom: rect.origin.y + rect.height,
        },
        DrawOp::Polygon { points, .. } => Area::around(points.iter().copied()),
        DrawOp::Line { from, to, .. }
        | DrawOp::Curve { from, to, .. }
        | DrawOp::Slur { from, to, .. } => Area::around([*from, *to]),
        DrawOp::VerticalText { .. } | DrawOp::Mark(_) => Area::NONE,
    }
}

/// The box around the ink of a mark's operations; `None` without any.
pub(crate) fn mark_area(ops: &[DrawOp], ctx: &Context<'_>) -> Option<Rect> {
    let area = ops.iter().fold(Area::NONE, |area, op| {
        area.with(op.course().map_or_else(|| area_of(op, ctx), Area::around))
    });
    (area != Area::NONE).then(|| Rect {
        origin: Point::new(area.left, area.top),
        width: area.right - area.left,
        height: area.bottom - area.top,
    })
}

/// Moves `op` up by `by`.
fn lift(op: &mut DrawOp, by: f32) {
    move_op(op, Point::new(0.0, -by));
}

/// Moves `op` by `by`.
pub(crate) fn move_op(op: &mut DrawOp, by: Point) {
    let go = |point: &mut Point| {
        point.x += by.x;
        point.y += by.y;
    };
    match op {
        DrawOp::Glyph { at, .. } | DrawOp::Text { at, .. } | DrawOp::VerticalText { at, .. } => {
            go(at);
        }
        DrawOp::Rect { rect, .. } => go(&mut rect.origin),
        DrawOp::Polygon { points, .. } => {
            for point in points {
                go(point);
            }
        }
        DrawOp::Line { from, to, .. } => {
            go(from);
            go(to);
        }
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
        } => {
            for point in [from, to, control1, control2] {
                go(point);
            }
        }
        DrawOp::Mark(_) => {}
    }
}
