//! Marks that can be moved by hand (design mode): the last step of a layout.
//!
//! Whoever draws such a mark leaves a [`MarkTag`] right behind it. When everything stands,
//! [`place`] takes the tags out again, moves the marks that have a place of their own, and
//! says where each mark is, so the design mode can offer it.

use std::ops::Range;

use gscore_model::{
    BeatMark, BeatPosition, MarkKind, MeasureIndex, Song, StaffIndex, StringNumber, TrackIndex,
};

use crate::Context;
use crate::draw::{DrawOp, Point, Rect};
use crate::measure::{mark_area, move_op};
use crate::place::BeatPlace;
use crate::score_mark::{ScoreMark, ScoreMarkKind};

/// How near two places must be to be the same one, in staff spaces.
const NEAR: f32 = 0.05;

/// Says whose mark the operations before it draw. Never in a finished layout.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkTag {
    /// How many operations the mark is, right before this one.
    pub(crate) ops: usize,
    pub(crate) kind: MarkKind,
    /// The string of the mark's note, 1 = highest.
    pub(crate) string: Option<u8>,
    /// The column of the mark's beat.
    pub(crate) x: f32,
    /// The staff's edge the mark's height is measured from.
    pub(crate) edge: f32,
    /// The bar it is drawn in, once known.
    pub(crate) bar: Option<(TrackIndex, StaffIndex, MeasureIndex)>,
}

/// Leaves the tag of the mark whose operations start at `from`.
pub(crate) fn tag(
    ops: &mut Vec<DrawOp>,
    from: usize,
    kind: MarkKind,
    string: Option<u8>,
    x: f32,
    edge: f32,
) {
    let count = ops.len().saturating_sub(from);
    if count > 0 {
        ops.push(DrawOp::Mark(MarkTag {
            ops: count,
            kind,
            string,
            x,
            edge,
            bar: None,
        }));
    }
}

/// The string number of a tab line (0 = top).
pub(crate) fn string_of(line: usize) -> Option<u8> {
    u8::try_from(line.saturating_add(1)).ok()
}

/// Says that the tags among `ops` from `from` on are of `bar`.
pub(crate) fn tags_of(
    ops: &mut [DrawOp],
    from: usize,
    bar: (TrackIndex, StaffIndex, MeasureIndex),
) {
    for op in ops.iter_mut().skip(from) {
        if let DrawOp::Mark(tag) = op {
            tag.bar.get_or_insert(bar);
        }
    }
}

/// A mark on the page that can be moved, and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovableMark {
    /// The beat it belongs to.
    pub at: BeatPosition,
    /// Which of the beat's marks it is.
    pub mark: BeatMark,
    /// Its box, in staff spaces.
    pub rect: Rect,
    /// Whether it stands at a place of its own.
    pub moved: bool,
    /// What its place is measured from: its left side where the layout puts it, and its
    /// staff's edge.
    pub origin: Point,
}

fn bottom(rect: &Rect) -> f32 {
    rect.origin.y + rect.height
}

fn touch(a: &Rect, b: &Rect) -> bool {
    a.origin.x < b.origin.x + b.width
        && b.origin.x < a.origin.x + a.width
        && a.origin.y < bottom(b)
        && b.origin.y < bottom(a)
}

/// What is known of one tagged mark.
struct Found {
    ops: Range<usize>,
    kind: MarkKind,
    x: f32,
    area: Rect,
    edge: f32,
    at: BeatPosition,
    mark: BeatMark,
}

/// Takes the tags out of `ops` and moves the marks that have a place of their own, with their
/// boxes among `clickable`. `beats` gives a bar's beats with their columns.
pub(crate) fn place<'a>(
    ops: &mut Vec<DrawOp>,
    clickable: &mut [ScoreMark],
    song: &Song,
    beats: impl Fn(TrackIndex, StaffIndex, MeasureIndex) -> &'a [BeatPlace],
    ctx: &Context<'_>,
) -> Vec<MovableMark> {
    let mut found: Vec<Found> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        let DrawOp::Mark(tag) = op else { continue };
        let drawn = index.saturating_sub(tag.ops)..index;
        let Some((track, staff, measure)) = tag.bar else {
            continue;
        };
        let mark = BeatMark {
            kind: tag.kind,
            string: tag.string.and_then(|string| StringNumber::new(string).ok()),
        };
        let owner = beats(track, staff, measure)
            .iter()
            .filter(|beat| (beat.x - tag.x).abs() < NEAR)
            .map(|beat| BeatPosition {
                track,
                staff,
                measure,
                voice: beat.voice,
                beat: beat.beat,
            })
            .find(|&at| song.has_mark(at, mark));
        let area = mark_area(ops.get(drawn.clone()).unwrap_or_default(), ctx);
        if let (Some(at), Some(area)) = (owner, area) {
            found.push(Found {
                ops: drawn,
                kind: tag.kind,
                x: tag.x,
                area,
                edge: tag.edge,
                at,
                mark,
            });
        }
    }
    let mut marks: Vec<MovableMark> = Vec::new();
    let mut first_of: Vec<&Found> = Vec::new();
    for found in &found {
        // A chord's notes hammered on together write their letters on top of each other: one
        // mark, which moves as one.
        let double = first_of.iter().position(|first| {
            first.kind == found.kind
                && (first.at.track, first.at.staff) == (found.at.track, found.at.staff)
                && (first.x - found.x).abs() < NEAR
                && (first.area.origin.x - found.area.origin.x).abs() < NEAR
                && (bottom(&first.area) - bottom(&found.area)).abs() < NEAR
        });
        let owner = double
            .and_then(|index| first_of.get(index))
            .unwrap_or(&found);
        let place = song.mark_place(owner.at, owner.mark);
        let by = place.map_or(Point::new(0.0, 0.0), |place| {
            Point::new(
                f32::from(place.x) / 100.0,
                found.edge + f32::from(place.y) / 100.0 - bottom(&found.area),
            )
        });
        if place.is_some() {
            for op in ops.get_mut(found.ops.clone()).unwrap_or_default() {
                move_op(op, by);
            }
        }
        if double.is_some() {
            continue;
        }
        if found.kind == MarkKind::Chord {
            for mark in clickable.iter_mut() {
                let own = ScoreMarkKind::ChordDiagram {
                    track: found.at.track,
                    measure: found.at.measure,
                    voice: found.at.voice,
                    beat: found.at.beat,
                };
                // Its box and the drawing start at one place, on each staff that has it.
                if mark.kind == own && touch(&found.area, &mark.rect) {
                    mark.rect.origin.x += by.x;
                    mark.rect.origin.y += by.y;
                }
            }
        }
        marks.push(MovableMark {
            at: found.at,
            mark: found.mark,
            rect: Rect {
                origin: Point::new(found.area.origin.x + by.x, found.area.origin.y + by.y),
                ..found.area
            },
            moved: place.is_some(),
            origin: Point::new(found.area.origin.x, found.edge),
        });
        first_of.push(found);
    }
    ops.retain(|op| !matches!(op, DrawOp::Mark(_)));
    marks
}
