//! Marks that can be moved by hand (design mode): the last step of a layout.
//!
//! Whoever draws such a mark leaves a [`MarkTag`] right behind it. When everything stands,
//! [`place`] takes the tags out again, moves the marks that have a place of their own, and
//! says where each mark is, so the design mode can offer it.

use std::ops::Range;

use gscore_model::{
    BeatMark, BeatPosition, MARK_PLACE_RANGE, MarkKind, MarkPlace, MeasureIndex, Song, StaffIndex,
    StaffLine, StringNumber, TrackIndex, TrackStaves,
};

use crate::Context;
use crate::draw::{DrawOp, Point, Rect};
use crate::measure::{mark_area, move_op};
use crate::place::{MeasurePlace, SystemPlace};
use crate::score_mark::{ScoreMark, ScoreMarkKind};

/// How near two places must be to be the same one, in staff spaces.
const NEAR: f32 = 0.05;

/// How far a mark can be moved, in staff spaces: across from where the layout puts it, and up
/// or down from there or from the outer lines of its staves, so it can go to their other side.
/// Enough to get out of another mark's way, and it still belongs to its beat.
const REACH: (f32, f32) = (5.0, 6.0);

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
    /// An outer line of the staff it is drawn at.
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
    /// The left end of its lower side where the layout puts it.
    pub usual: Point,
    /// The first and last place across that it can have, from `usual`: near its note, and
    /// never out of its own bar.
    pub across: (f32, f32),
    /// The highest and the lowest its lower side can be put.
    pub down: (f32, f32),
    /// The staves its track shows, which its place is for.
    pub staves: TrackStaves,
    /// The staff lines its height can be measured from, and where they are.
    lines: Lines,
}

/// The outer lines of the staves a mark can stand at, in the order of [`StaffLine::ALL`].
type Lines = [Option<f32>; StaffLine::ALL.len()];

fn known(lines: &Lines) -> impl Iterator<Item = (StaffLine, f32)> + '_ {
    let known = |(line, y): (StaffLine, &Option<f32>)| Some((line, (*y)?));
    StaffLine::ALL.into_iter().zip(lines).filter_map(known)
}

impl MovableMark {
    /// The place that puts the left end of the mark's lower side at `corner`, or as near to it
    /// as the mark can go. Its height is measured from the staff line it is nearest to then,
    /// so it stays with that line when the staves move apart.
    pub fn place_at(&self, corner: Point) -> MarkPlace {
        let x = (corner.x - self.usual.x).clamp(self.across.0, self.across.1);
        let low = corner.y.clamp(self.down.0, self.down.1);
        let high = low - self.rect.height;
        // The free space between them, and for a mark across several lines their distance.
        let far = |y: f32| {
            let gap = (y - low).max(high - y).max(0.0);
            (gap, (y - low.midpoint(high)).abs())
        };
        let nearest = known(&self.lines).min_by(|a, b| {
            let (a, b) = (far(a.1), far(b.1));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        let (line, y) = nearest.unwrap_or((StaffLine::NotationTop, self.usual.y));
        MarkPlace {
            x: hundredths(x),
            y: hundredths(low - y),
            line,
            staves: self.staves,
        }
    }
}

/// Staff spaces as a song keeps them.
fn hundredths(value: f32) -> i16 {
    let range = f32::from(MARK_PLACE_RANGE);
    #[allow(clippy::cast_possible_truncation)]
    let value = (value * 100.0).round().clamp(-range, range) as i16;
    value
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

/// How far left and right a mark of `area` can go in `bar`. One that reaches over the bar's
/// edge by itself (a long text) can stay as far out as it is.
fn across(area: &Rect, bar: &MeasurePlace) -> (f32, f32) {
    let left = (bar.left - area.origin.x).clamp(-REACH.0, 0.0);
    let right = (bar.right - area.origin.x - area.width).clamp(0.0, REACH.0);
    (left, right)
}

/// The lines a mark of `kind` can stand at, drawn at the staff that starts at `edge`. A note's
/// mark belongs to its staff; a beat's (a dynamic, a text, a chord diagram) stands for the
/// notation and the tab alike.
fn lines(kind: MarkKind, edge: f32, system: &SystemPlace) -> Lines {
    let tab = system
        .shows_tab
        .then(|| (system.tab_top, system.tab_bottom()));
    let height = crate::notation::staff().height();
    let notation = system.notation_top.map(|top| (top, top + height));
    let on_tab = edge > system.tab_top - NEAR;
    let (notation, tab) = match (notation, tab) {
        (Some(_), Some(_)) if BeatMark::of_note(kind) && on_tab => (None, tab),
        (Some(_), Some(_)) if BeatMark::of_note(kind) => (notation, None),
        both => both,
    };
    [
        notation.map(|staff| staff.0),
        notation.map(|staff| staff.1),
        tab.map(|staff| staff.0),
        tab.map(|staff| staff.1),
    ]
}

/// The highest and lowest a mark can go that the layout puts at `usual`: beyond all of `lines`.
fn down(usual: f32, lines: &Lines) -> (f32, f32) {
    let top = known(lines).fold(usual, |top, line| top.min(line.1));
    let end = known(lines).fold(usual, |end, line| end.max(line.1));
    (top - REACH.1, end + REACH.1)
}

/// What is known of one tagged mark.
struct Found {
    ops: Range<usize>,
    kind: MarkKind,
    x: f32,
    area: Rect,
    at: BeatPosition,
    mark: BeatMark,
    /// As [`MovableMark::across`].
    across: (f32, f32),
    lines: Lines,
    staves: TrackStaves,
}

/// Takes the tags out of `ops` and moves the marks that have a place of their own, with their
/// boxes among `clickable`. `bar` gives a staff's bar with its columns, its line and the
/// staves shown.
///
/// A place across is measured from the note. When the lines break somewhere else the bar's
/// clef may be gone or another bar stand beside it, so a mark is kept inside its own bar here;
/// the place the song has for it stays what it was.
pub(crate) fn place<'a>(
    ops: &mut Vec<DrawOp>,
    clickable: &mut [ScoreMark],
    song: &Song,
    bar: impl Fn(
        TrackIndex,
        StaffIndex,
        MeasureIndex,
    ) -> Option<(&'a MeasurePlace, &'a SystemPlace, TrackStaves)>,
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
        let Some((bar, system, staves)) = bar(track, staff, measure) else {
            continue;
        };
        let owner = bar
            .beats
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
                at,
                mark,
                across: across(&area, bar),
                lines: lines(tag.kind, tag.edge, system),
                staves,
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
        // The places for other staves wait until those are shown again.
        let place = song.mark_place(owner.at, owner.mark, found.staves);
        let place = place.and_then(|place| {
            let line = known(&found.lines).find(|(line, _)| *line == place.line)?;
            Some((place, line.1))
        });
        let by = place.map_or(Point::new(0.0, 0.0), |(place, line)| {
            Point::new(
                (f32::from(place.x) / 100.0).clamp(found.across.0, found.across.1),
                line + f32::from(place.y) / 100.0 - bottom(&found.area),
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
            usual: Point::new(found.area.origin.x, bottom(&found.area)),
            across: found.across,
            down: down(bottom(&found.area), &found.lines),
            staves: found.staves,
            lines: found.lines,
        });
        first_of.push(found);
    }
    ops.retain(|op| !matches!(op, DrawOp::Mark(_)));
    marks
}
