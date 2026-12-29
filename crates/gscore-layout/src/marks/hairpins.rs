//! Crescendo and decrescendo hairpins: one straight wedge in the row of the dynamics, over
//! all the beats with the same mark, across barlines and from line to line.

use std::sync::Arc;

use gscore_model::Hairpin;

use super::{COLUMN_LEFT_REACH, COLUMN_RIGHT_REACH, DYNAMIC_BELOW_STAFF, DYNAMIC_CLEARANCE};
use super::{DynamicSpot, MeasureMarks, Placed};
use crate::draw::{ColorToken, DrawOp, Point};
use crate::measure::MeasureLayout;

/// How far apart a hairpin's lines are at its open end.
const OPENING: f32 = 1.3;
const THICKNESS: f32 = 0.15;
/// How far the middle of the wedge is above the baseline of the dynamics.
const MIDDLE_RISE: f32 = 0.6;
/// The wedge's top above that baseline.
const TOP: f32 = MIDDLE_RISE + OPENING / 2.0;
/// Gap between a hairpin and a dynamic beside it.
const DYNAMIC_GAP: f32 = 0.4;
/// Gap between a hairpin's end and the next note, or the barline.
const END_GAP: f32 = 0.6;
/// The shortest hairpin drawn.
const SHORTEST: f32 = 1.2;

/// The part of a hairpin in one measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    kind: Hairpin,
    /// The first and last column under it.
    from: usize,
    to: usize,
    /// How many columns of the whole hairpin come before this part, and how many it has.
    before: usize,
    total: usize,
}

impl Part {
    fn columns(&self) -> usize {
        self.to.saturating_sub(self.from).saturating_add(1)
    }

    fn starts(&self) -> bool {
        self.before == 0
    }

    fn ends(&self) -> bool {
        self.before.saturating_add(self.columns()) >= self.total
    }

    /// Whether a dynamic under `column` stands beside this part or at its start.
    fn meets(&self, column: usize) -> bool {
        (self.from..=self.to.saturating_add(1)).contains(&column)
    }
}

/// Finds the hairpins of a track's `measures` and gives each measure its parts. A dynamic
/// written under one starts a new wedge: the one before it leads up to it.
pub(super) fn plan(measures: &[Arc<MeasureLayout>], marks: &mut [MeasureMarks]) {
    // The run being gathered: its kind and its columns, as (measure, column).
    let mut run: Option<(Hairpin, Vec<(usize, usize)>)> = None;
    let mut runs = Vec::new();
    for (index, measure) in measures.iter().enumerate() {
        let dynamics = marks.get(index).map(|marks| marks.dynamics.as_slice());
        for (column, hairpin) in measure.column_hairpins().enumerate() {
            let changes = dynamics
                .unwrap_or_default()
                .iter()
                .any(|&(at, _)| at == column);
            let goes_on = !changes && run.as_ref().map(|(kind, _)| *kind) == hairpin;
            if !goes_on {
                runs.extend(run.take());
            }
            if let Some(kind) = hairpin {
                run.get_or_insert_with(|| (kind, Vec::new()))
                    .1
                    .push((index, column));
            }
        }
    }
    runs.extend(run);
    for (kind, columns) in runs {
        let total = columns.len();
        for (before, (measure, column)) in columns.into_iter().enumerate() {
            let Some(parts) = marks.get_mut(measure).map(|marks| &mut marks.hairpins) else {
                continue;
            };
            match parts.last_mut() {
                Some(part) if part.before.saturating_add(part.columns()) == before => {
                    part.to = column;
                }
                _ => parts.push(Part {
                    kind,
                    from: column,
                    to: column,
                    before,
                    total,
                }),
            }
        }
    }
}

/// How far below the notation staff the dynamics' baseline must be for the wedge of `part`
/// to clear the notes and beams over it.
pub(super) fn depth(
    layout: &MeasureLayout,
    part: &Part,
    xs: &[f32],
    beams: &[(f32, f32, f32)],
) -> f32 {
    let Some(&first) = xs.get(part.from) else {
        return DYNAMIC_BELOW_STAFF;
    };
    let left = first - COLUMN_LEFT_REACH;
    let right = xs
        .get(part.to)
        .map_or(f32::MAX, |last| last + COLUMN_RIGHT_REACH);
    (part.from..=part.to)
        .filter_map(|column| layout.column_depth(column))
        .chain(
            beams
                .iter()
                .filter(|&&(from, to, _)| from < right && to > left)
                .map(|&(_, _, depth)| depth),
        )
        .map(|ink| ink + DYNAMIC_CLEARANCE + TOP)
        .fold(DYNAMIC_BELOW_STAFF, f32::max)
}

/// The depth a dynamic under `column` shares with the hairpins beside it (0 without one):
/// they stand in one row.
pub(super) fn depth_beside(
    layout: &MeasureLayout,
    parts: &[Part],
    column: usize,
    xs: &[f32],
    beams: &[(f32, f32, f32)],
) -> f32 {
    parts
        .iter()
        .filter(|part| part.meets(column))
        .map(|part| depth(layout, part, xs, beams))
        .fold(0.0, f32::max)
}

/// A piece of a wedge on one line of music: what one measure adds to it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wedge {
    kind: Hairpin,
    /// The bar it starts in, and its first column.
    measure: gscore_model::MeasureIndex,
    x: f32,
    left: f32,
    right: f32,
    /// The baseline of the dynamics' row there.
    baseline: f32,
    /// How much of the whole hairpin (0 to 1) is over at its left and right end.
    done: (f32, f32),
    starts: bool,
    ends: bool,
}

/// The wedge piece of `part` in a measure whose dynamics stand at `spots`.
pub(super) fn wedge(
    placed: &Placed<'_>,
    part: &Part,
    xs: &[f32],
    spots: &[DynamicSpot],
    baseline: f32,
    ctx: &crate::Context<'_>,
) -> Option<Wedge> {
    let first = *xs.get(part.from)?;
    let spot = |column: usize| spots.iter().find(|spot| spot.column == column);
    let left = match spot(part.from) {
        Some(spot) => spot.right(ctx) + DYNAMIC_GAP,
        None => first - 0.4,
    };
    let next = part.to.saturating_add(1);
    let right = match (part.ends(), spot(next), xs.get(next)) {
        (true, Some(spot), _) => spot.left - DYNAMIC_GAP,
        (true, None, Some(next)) => next - END_GAP,
        (true, None, None) => placed.right - END_GAP,
        (false, _, _) => placed.right,
    };
    let share = |columns: usize| columns as f32 / part.total.max(1) as f32;
    Some(Wedge {
        kind: part.kind,
        measure: placed.layout.index(),
        x: first,
        left,
        right: right.max(left + SHORTEST),
        baseline,
        done: (
            share(part.before),
            share(part.before.saturating_add(part.columns())),
        ),
        starts: part.starts(),
        ends: part.ends(),
    })
}

/// Draws the wedges of one line of music: the pieces of one hairpin as a single straight
/// one, as low as its lowest measure needs. One that goes on to the next line stays partly
/// open there and opens (or closes) on from that.
pub(crate) fn draw(
    pieces: &[Wedge],
    (track, staff): (gscore_model::TrackIndex, gscore_model::StaffIndex),
    ops: &mut Vec<DrawOp>,
) {
    let mut joined: Vec<Wedge> = Vec::new();
    for piece in pieces {
        match joined.last_mut() {
            Some(last) if !last.ends && !piece.starts && last.kind == piece.kind => {
                last.right = piece.right;
                last.done.1 = piece.done.1;
                last.ends = piece.ends;
                last.baseline = last.baseline.max(piece.baseline);
            }
            _ => joined.push(*piece),
        }
    }
    for wedge in joined {
        let open = |done: f32| match wedge.kind {
            Hairpin::Crescendo => done,
            Hairpin::Decrescendo => 1.0 - done,
        } * OPENING
            / 2.0;
        let middle = wedge.baseline - MIDDLE_RISE;
        let from = ops.len();
        for side in [-1.0, 1.0] {
            ops.push(DrawOp::Line {
                from: Point::new(wedge.left, middle + side * open(wedge.done.0)),
                to: Point::new(wedge.right, middle + side * open(wedge.done.1)),
                thickness: THICKNESS,
                color: ColorToken::Notation,
            });
        }
        let kind = gscore_model::MarkKind::Hairpin;
        crate::movable::tag_run(ops, from, kind, wedge.x, middle, (false, false));
        crate::movable::tags_of(ops, from, (track, staff, wedge.measure));
    }
}
