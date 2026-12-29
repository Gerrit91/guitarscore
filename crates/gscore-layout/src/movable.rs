//! Marks that can be moved by hand (design mode): the last step of a layout.
//!
//! Whoever draws such a mark leaves a [`MarkTag`] right behind it. When everything stands,
//! [`place`] takes the tags out again, moves the marks that have a place of their own, and
//! says where each mark is, so the design mode can offer it.

use std::ops::Range;

use gscore_model::{
    BeatMark, BeatPosition, MARK_PLACE_RANGE, MarkEnds, MarkKind, MarkPlace, MeasureIndex, Song,
    StaffIndex, StaffLine, StringNumber, TrackIndex, TrackStaves,
};

use crate::Context;
use crate::draw::{DrawOp, Point, Rect};
use crate::measure::{mark_area, move_op};
use crate::ornaments::{ANNOTATION_LINE_RISE, draw_under_line};
use crate::place::{BeatPlace, MeasurePlace, SystemPlace};
use crate::score_mark::{ScoreMark, ScoreMarkKind};

/// How near two places must be to be the same one, in staff spaces.
const NEAR: f32 = 0.05;

/// How far a mark can be moved up or down, in staff spaces: from where the layout puts it or
/// from the outer lines of its staves, so it can go to their other side. Across it can go
/// anywhere in its bar.
const REACH: f32 = 6.0;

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
    /// The voice it is drawn for, where each voice has its own.
    pub(crate) voice: Option<usize>,
    /// An outer line of the staff it is drawn at.
    pub(crate) edge: f32,
    /// The bar it is drawn in, once known.
    pub(crate) bar: Option<(TrackIndex, StaffIndex, MeasureIndex)>,
    pub(crate) shape: Shape,
}

/// What a mark is drawn as, and so how it can be changed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// A letter, a text, a diagram: moved as a whole.
    Whole,
    /// A bar's part of a mark that can go on over barlines, moved as a whole: whether it goes
    /// on from the bar before, and into the next.
    Run(bool, bool),
    /// One curve, whose ends can be moved too.
    Slur,
    /// A bar's part of a label with a dashed line under the staff.
    Line(LineShape),
}

/// One bar's part of a "P.M." or "let ring" line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineShape {
    /// Where it starts: its label, or its dashes when it goes on from the bar before.
    pub(crate) start: f32,
    /// Where its dashes start.
    pub(crate) line: f32,
    /// Where it ends.
    pub(crate) end: f32,
    /// Whether it goes on from the bar before, and into the next.
    pub(crate) from_previous: bool,
    pub(crate) to_next: bool,
}

/// One of the two ends of a slur or a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkEnd {
    /// The left one.
    Start,
    /// The right one.
    End,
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
    tag_shape(ops, from, (kind, string), x, edge, Shape::Whole);
}

/// Leaves the tag of a bar's part of a mark that `goes_on` from the bar before, and into the
/// next.
pub(crate) fn tag_run(
    ops: &mut Vec<DrawOp>,
    from: usize,
    kind: MarkKind,
    x: f32,
    edge: f32,
    goes_on: (bool, bool),
) {
    let shape = Shape::Run(goes_on.0, goes_on.1);
    tag_shape(ops, from, (kind, None), x, edge, shape);
}

/// Says that the tags among `ops` from `from` on are of `voice`.
pub(crate) fn tags_of_voice(ops: &mut [DrawOp], from: usize, voice: usize) {
    for op in ops.iter_mut().skip(from) {
        if let DrawOp::Mark(tag) = op {
            tag.voice.get_or_insert(voice);
        }
    }
}

/// Leaves the tag of the slur that is the last operation.
pub(crate) fn tag_slur(
    ops: &mut Vec<DrawOp>,
    kind: MarkKind,
    string: Option<u8>,
    x: f32,
    edge: f32,
) {
    let from = ops.len().saturating_sub(1);
    tag_shape(ops, from, (kind, string), x, edge, Shape::Slur);
}

/// Leaves the tag of a bar's part of a line under the staff.
pub(crate) fn tag_line(
    ops: &mut Vec<DrawOp>,
    from: usize,
    kind: MarkKind,
    x: f32,
    edge: f32,
    line: LineShape,
) {
    tag_shape(ops, from, (kind, None), x, edge, Shape::Line(line));
}

fn tag_shape(
    ops: &mut Vec<DrawOp>,
    from: usize,
    (kind, string): (MarkKind, Option<u8>),
    x: f32,
    edge: f32,
    shape: Shape,
) {
    let count = ops.len().saturating_sub(from);
    if count > 0 {
        ops.push(DrawOp::Mark(MarkTag {
            ops: count,
            kind,
            string,
            x,
            voice: None,
            edge,
            bar: None,
            shape,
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
    /// The left end of its lower side, as [`Self::usual`]: of a slur or a line without what its
    /// ends were moved on their own.
    pub corner: Point,
    /// Where the two ends of a slur or a line are.
    pub ends: Option<[Point; 2]>,
    /// The left end of its lower side where the layout puts it.
    pub usual: Point,
    /// The first and last place across that it can have, from `usual`: anywhere in its
    /// own bar.
    pub across: (f32, f32),
    /// The highest and the lowest its lower side can be put.
    pub down: (f32, f32),
    /// The staves its track shows, which its place is for.
    pub staves: TrackStaves,
    /// The staff lines its height can be measured from, and where they are.
    lines: Lines,
    /// Its height where the layout puts it.
    height: f32,
    /// How its ends can be moved, and how far they are.
    reach: Option<EndReach>,
    own_ends: MarkEnds,
}

/// How the ends of a slur or a line can be moved.
#[derive(Debug, Clone, Copy, PartialEq)]
struct EndReach {
    /// Where the layout puts them.
    usual: [Point; 2],
    /// How far left and right they can be: the bars they are in.
    room: (f32, f32),
    /// The least distance between them.
    least: f32,
    /// Whether they stay on one height (a line's).
    level: bool,
}

impl EndReach {
    /// How far an end can be moved for `by`, right and down.
    fn within(&self, by: Point) -> Point {
        let y = if self.level { 0.0 } else { by.y };
        Point::new(by.x, y.clamp(-REACH, REACH))
    }

    /// Where the ends are for a mark moved by `by` with its ends moved by `ends`.
    fn at(&self, by: Point, ends: MarkEnds) -> [Point; 2] {
        let put = |usual: Point, own: (i16, i16)| {
            let own = self.within(Point::new(
                f32::from(own.0) / 100.0,
                f32::from(own.1) / 100.0,
            ));
            // Out of the room only as far as the layout has it there itself.
            let x = (usual.x + by.x + own.x)
                .max(self.room.0.min(usual.x))
                .min(self.room.1.max(usual.x));
            Point::new(x, usual.y + by.y + own.y)
        };
        let [start, end] = self.usual;
        let (mut start, mut end) = (put(start, ends.start), put(end, ends.end));
        start.x = start.x.min((self.room.1 - self.least).max(self.usual[0].x));
        end.x = end.x.max(start.x + self.least);
        [start, end]
    }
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
        let high = low - self.height;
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
            ends: self.own_ends,
        }
    }

    /// The place that puts one end of a slur or a line at `to`, or as near to it as that end can
    /// go; the other end stays. `None` for a mark without ends.
    pub fn place_with_end(&self, end: MarkEnd, to: Point) -> Option<MarkPlace> {
        let (reach, [start_at, end_at]) = (self.reach?, self.ends?);
        let by = Point::new(self.corner.x - self.usual.x, self.corner.y - self.usual.y);
        let [usual_start, usual_end] = reach.usual;
        let own = |usual: Point, x: f32| {
            let own = reach.within(Point::new(x - usual.x - by.x, to.y - usual.y - by.y));
            (hundredths(own.x), hundredths(own.y))
        };
        let (first, last) = (reach.room.0, reach.room.1);
        let mut place = self.place_at(self.corner);
        match end {
            MarkEnd::Start => {
                let x = to.x.min(end_at.x - reach.least);
                place.ends.start = own(usual_start, x.max(first.min(usual_start.x)));
            }
            MarkEnd::End => {
                let x = to.x.max(start_at.x + reach.least);
                place.ends.end = own(usual_end, x.min(last.max(usual_end.x)));
            }
        }
        Some(place)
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

/// Whether a click on `kind` is one on the mark `found`, whose box moves with it.
fn clicks(kind: ScoreMarkKind, found: &Found) -> bool {
    let at = found.at;
    match (kind, found.kind) {
        (
            ScoreMarkKind::ChordDiagram {
                track,
                measure,
                voice,
                beat,
            },
            MarkKind::Chord,
        ) => (track, measure, voice, beat) == (at.track, at.measure, at.voice, at.beat),
        (ScoreMarkKind::Section { measure }, MarkKind::Section)
        | (ScoreMarkKind::Tempo { measure }, MarkKind::Tempo)
        | (ScoreMarkKind::Directions { measure }, MarkKind::Target | MarkKind::Jump) => {
            measure == at.measure
        }
        (ScoreMarkKind::SoundSwitch { track, measure, .. }, MarkKind::Sound) => {
            (track, measure) == (at.track, at.measure)
        }
        _ => false,
    }
}

/// How far left and right a mark of `area` can go between `room`'s edges, its bar's. One that
/// reaches over them by itself (a long text) can stay as far out as it is.
fn across(area: &Rect, room: (f32, f32)) -> (f32, f32) {
    let left = (room.0 - area.origin.x).min(0.0);
    let right = (room.1 - area.origin.x - area.width).max(0.0);
    (left, right)
}

/// The lines a mark of `kind` can stand at, drawn at the staff that starts at `edge`: its own
/// staff's, or the outer ones of the notation and the tab together (see
/// [`BeatMark::of_one_staff`]).
fn lines(kind: MarkKind, edge: f32, system: &SystemPlace) -> Lines {
    let tab = system
        .shows_tab
        .then(|| (system.tab_top, system.tab_bottom()));
    let height = crate::notation::staff().height();
    let notation = system.notation_top.map(|top| (top, top + height));
    // Over the rhythm on a tab the edge is above the tab.
    let on_tab = notation.is_none_or(|(_, bottom)| edge > bottom + NEAR);
    let (notation, tab) = match (notation, tab) {
        (Some(_), Some(_)) if BeatMark::of_one_staff(kind) && on_tab => (None, tab),
        (Some(_), Some(_)) if BeatMark::of_one_staff(kind) => (notation, None),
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
    (top - REACH, end + REACH)
}

/// What is known of one tagged mark.
struct Found {
    /// Its operations; those of a line in the bars it goes on into too.
    parts: Vec<Range<usize>>,
    kind: MarkKind,
    shape: Shape,
    x: f32,
    area: Rect,
    at: BeatPosition,
    /// Its line of the page, and the last bar it is in.
    system: usize,
    last: MeasureIndex,
    mark: BeatMark,
    /// The left and right edge of the bars it is in.
    room: (f32, f32),
    lines: Lines,
    staves: TrackStaves,
}

impl Found {
    /// How the ends of a slur or a line can be moved.
    fn reach(&self, ops: &[DrawOp]) -> Option<EndReach> {
        let (usual, least, level) = match self.shape {
            Shape::Whole | Shape::Run(..) => return None,
            Shape::Slur => {
                let (DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }) =
                    ops.get(self.parts.first()?.start)?
                else {
                    return None;
                };
                ([*from, *to], SHORTEST, false)
            }
            Shape::Line(line) => {
                let y = bottom(&self.area) - ANNOTATION_LINE_RISE;
                let ends = [Point::new(line.start, y), Point::new(line.end, y)];
                (ends, line.line - line.start, true)
            }
        };
        let [start, end] = usual;
        Some(EndReach {
            usual,
            room: self.room,
            // One that is shorter by itself may stay so.
            least: least.min(end.x - start.x).max(0.0),
            level,
        })
    }

    /// Takes in the part of a line or a run in the next bar, whose right edge is at `right`.
    fn go_on(&mut self, part: Range<usize>, next: Shape, area: Rect, right: f32) {
        match (&mut self.shape, next) {
            (Shape::Line(line), Shape::Line(next)) => {
                line.end = next.end;
                line.to_next = next.to_next;
            }
            (own, next) => *own = next,
        }
        self.parts.push(part);
        let low = bottom(&self.area).max(bottom(&area));
        self.area.origin.y = self.area.origin.y.min(area.origin.y);
        self.area.height = low - self.area.origin.y;
        self.area.width = (area.origin.x + area.width).max(self.area.origin.x + self.area.width)
            - self.area.origin.x;
        self.last = MeasureIndex::new(self.last.get().saturating_add(1));
        self.room.1 = right;
    }
}

/// The shortest a slur can be made.
const SHORTEST: f32 = 1.0;

/// Draws the slur `op` between other `ends`. It keeps its form: longer, it stands out more.
fn put_slur(op: &mut DrawOp, [start, end]: [Point; 2]) {
    let (DrawOp::Curve {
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
    }) = op
    else {
        return;
    };
    let (old, new) = (
        Point::new(to.x - from.x, to.y - from.y),
        Point::new(end.x - start.x, end.y - start.y),
    );
    let length = old.x * old.x + old.y * old.y;
    if length < 1e-6 {
        return;
    }
    // Turned and stretched as the line between its ends is.
    let along = (new.x * old.x + new.y * old.y) / length;
    let aside = (new.y * old.x - new.x * old.y) / length;
    let first = *from;
    for control in [control1, control2] {
        let (x, y) = (control.x - first.x, control.y - first.y);
        *control = Point::new(
            start.x + x * along - y * aside,
            start.y + x * aside + y * along,
        );
    }
    (*from, *to) = (start, end);
}

/// Takes the tags out of `ops` and moves the marks that have a place of their own, with their
/// boxes among `clickable`. `bar` gives a staff's bar with its columns, its line and the
/// staves shown.
///
/// A place across is measured from the note. When the lines break somewhere else the bar's
/// clef may be gone or another bar stand beside it, so a mark is kept inside its own bar here
/// (a slur or a line inside the bars it is in); the place the song has for it stays what it was.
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
    let found = find(ops, song, bar, ctx);
    let mut marks: Vec<MovableMark> = Vec::new();
    let mut first_of: Vec<&Found> = Vec::new();
    // The dashes of moved lines, drawn anew.
    let mut dashes: Vec<DrawOp> = Vec::new();
    for found in &found {
        // A chord's notes hammered on together write their letters on top of each other: one
        // mark, which moves as one.
        let bar = |found: &Found| (found.at.track, found.at.staff, found.at.measure);
        let near = first_of.iter().rev().copied();
        let mut near = near.take_while(|first| bar(first) == bar(found));
        let double = near.find(|first| {
            first.kind == found.kind
                && (first.x - found.x).abs() < NEAR
                && (first.area.origin.x - found.area.origin.x).abs() < NEAR
                && (bottom(&first.area) - bottom(&found.area)).abs() < NEAR
        });
        let owner = double.unwrap_or(found);
        let across = across(&found.area, found.room);
        // The places for other staves wait until those are shown again.
        let place = song.mark_place(owner.at, owner.mark, found.staves);
        let place = place.and_then(|place| {
            let line = known(&found.lines).find(|(line, _)| *line == place.line)?;
            Some((place, line.1))
        });
        let by = place.map_or(Point::new(0.0, 0.0), |(place, line)| {
            Point::new(
                (f32::from(place.x) / 100.0).clamp(across.0, across.1),
                line + f32::from(place.y) / 100.0 - bottom(&found.area),
            )
        });
        let own_ends = place.map_or(MarkEnds::default(), |(place, _)| place.ends);
        let reach = found.reach(ops);
        let ends = reach.map(|reach| reach.at(by, own_ends));
        let mut rect = Rect {
            origin: Point::new(found.area.origin.x + by.x, found.area.origin.y + by.y),
            ..found.area
        };
        if place.is_some() {
            match (found.shape, ends) {
                (Shape::Slur, Some(ends)) => {
                    let part = found.parts.first().cloned().unwrap_or_default();
                    let drawn = ops.get_mut(part).unwrap_or_default();
                    drawn.iter_mut().for_each(|op| put_slur(op, ends));
                    rect = mark_area(drawn, ctx).unwrap_or(rect);
                }
                (Shape::Line(line), Some([start, end])) => {
                    let label = Point::new(start.x - line.start, by.y);
                    for part in &found.parts {
                        // Its tag stands in for its dashes, and is taken out below.
                        let Some(tag) = ops.get(part.end).cloned() else {
                            continue;
                        };
                        for op in ops.get_mut(part.clone()).unwrap_or_default() {
                            match op {
                                DrawOp::Text { .. } => move_op(op, label),
                                _ => *op = tag.clone(),
                            }
                        }
                    }
                    let from = line.line + label.x;
                    draw_under_line(from, end.x, end.y, !line.to_next, &mut dashes);
                    rect.origin.x = start.x;
                    rect.width = end.x.max(from) - start.x;
                }
                _ => {
                    for part in &found.parts {
                        for op in ops.get_mut(part.clone()).unwrap_or_default() {
                            move_op(op, by);
                        }
                    }
                }
            }
        }
        if double.is_some() {
            continue;
        }
        if place.is_some() {
            for mark in clickable.iter_mut() {
                // Its box and the drawing start at one place, on each staff that has it.
                if clicks(mark.kind, found) && touch(&found.area, &mark.rect) {
                    mark.rect.origin.x += by.x;
                    mark.rect.origin.y += by.y;
                }
            }
        }
        let usual = Point::new(found.area.origin.x, bottom(&found.area));
        marks.push(MovableMark {
            at: found.at,
            mark: found.mark,
            rect,
            moved: place.is_some(),
            corner: Point::new(usual.x + by.x, usual.y + by.y),
            ends,
            usual,
            across,
            down: down(usual.y, &found.lines),
            staves: found.staves,
            lines: found.lines,
            height: found.area.height,
            reach,
            own_ends,
        });
        first_of.push(found);
    }
    ops.retain(|op| !matches!(op, DrawOp::Mark(_)));
    ops.append(&mut dashes);
    marks
}

/// The tagged marks among `ops`, each with its beat.
fn find<'a>(
    ops: &[DrawOp],
    song: &Song,
    bar: impl Fn(
        TrackIndex,
        StaffIndex,
        MeasureIndex,
    ) -> Option<(&'a MeasurePlace, &'a SystemPlace, TrackStaves)>,
    ctx: &Context<'_>,
) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        let DrawOp::Mark(tag) = op else { continue };
        let drawn = index.saturating_sub(tag.ops)..index;
        let Some((track, staff, measure)) = tag.bar else {
            continue;
        };
        let area = mark_area(ops.get(drawn.clone()).unwrap_or_default(), ctx);
        let (Some(area), Some((place, system, staves))) = (area, bar(track, staff, measure)) else {
            continue;
        };
        let (goes_on, is_line) = match tag.shape {
            Shape::Line(line) => (line.from_previous, true),
            Shape::Run(from_previous, _) => (from_previous, false),
            Shape::Whole | Shape::Slur => (false, false),
        };
        if goes_on {
            let before = found.iter_mut().rev().find(|own| {
                own.kind == tag.kind
                    && (own.at.track, own.at.staff, own.system) == (track, staff, place.system)
                    && own.last.get().saturating_add(1) == measure.get()
                    && match own.shape {
                        Shape::Line(line) => line.to_next,
                        Shape::Run(_, to_next) => to_next,
                        Shape::Whole | Shape::Slur => false,
                    }
            });
            let on_line = before.is_some();
            if let Some(before) = before {
                before.go_on(drawn.clone(), tag.shape, area, place.right);
            }
            // Carried in from the line above, a run is a mark of its own here.
            if on_line || is_line {
                continue;
            }
        }
        let mark = BeatMark {
            kind: tag.kind,
            string: tag.string.and_then(|string| StringNumber::new(string).ok()),
        };
        let at_x = |x: f32| {
            let voice = tag.voice;
            let beats = place.beats.iter();
            beats.filter(move |beat| {
                (beat.x - x).abs() < NEAR && voice.is_none_or(|voice| beat.voice.get() == voice)
            })
        };
        let first = || place.beats.iter().filter(|beat| beat.beat.get() == 0);
        let candidates: Vec<&BeatPlace> = if BeatMark::of_bar(tag.kind) {
            first().collect()
        } else if BeatMark::of_place(tag.kind) {
            let before = place.beats.iter().map(|beat| beat.x);
            let last = before.filter(|x| *x < tag.x + NEAR).reduce(f32::max);
            last.map_or_else(|| first().collect(), |x| at_x(x).collect())
        } else {
            at_x(tag.x).collect()
        };
        let owner = candidates
            .into_iter()
            .map(|beat| BeatPosition {
                track,
                staff,
                measure,
                voice: beat.voice,
                beat: beat.beat,
            })
            .find(|&at| song.has_mark(at, mark));
        let Some(at) = owner else { continue };
        let mut room = (place.left, place.right);
        // A slur over the barline ends in the next bar, a crescendo further on.
        let mut last = measure;
        while matches!(tag.shape, Shape::Slur | Shape::Run(..))
            && area.origin.x + area.width > room.1
        {
            let next = MeasureIndex::new(last.get().saturating_add(1));
            let next = bar(track, staff, next).filter(|(next, ..)| next.system == place.system);
            let Some((next, ..)) = next else { break };
            (last, room.1) = (next.measure, next.right);
        }
        found.push(Found {
            parts: vec![drawn],
            kind: tag.kind,
            shape: tag.shape,
            x: tag.x,
            area,
            at,
            system: place.system,
            last,
            mark,
            room,
            lines: lines(tag.kind, tag.edge, system),
            staves,
        });
    }
    found
}
