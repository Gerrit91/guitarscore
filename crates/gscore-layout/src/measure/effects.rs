//! A measure's ornaments that are not tied to one note: the whammy line and vibrato in the
//! lanes above the tab (or a notation-only staff), the beat effects (pick strokes, tapping,
//! fade-ins), beat-level legato slurs, and the palm-mute and let-ring rows below the staff.

use crate::movable;
use gscore_model::MarkKind;
use std::sync::Arc;

use super::{Column, Item, MeasureLayout, Tops};
use crate::Context;
use crate::draw::{DrawOp, mark_voice};
use crate::ornaments;

/// Gap between a column's highest note (or mark) and a beat effect above it.
const BEAT_CLEARANCE: f32 = 0.6;
/// How far below a column's highest point a notation-only staff's ornament lanes start
/// (the lowest lane, the trill's, is 2.2 above it).
pub(super) const LANE_CLEARANCE: f32 = 1.4;

impl MeasureLayout {
    /// The whammy line and the vibrato of each column, in the lanes above `lanes` (one line
    /// per column). Neighbouring columns with the same vibrato (a note and the notes tied to
    /// it) share one wiggle, as in Guitar Pro; one that goes on into the next measure
    /// reaches the barline, and one carried in from the measure before (a tied note) starts
    /// at the measure's start, `left`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_column_ornaments(
        &self,
        xs: &[f32],
        left: f32,
        right: f32,
        lanes: &[f32],
        stacks: &[f32],
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let span_end = |index: usize| xs.get(index.saturating_add(1)).copied().unwrap_or(right);
        for (index, column) in self.columns.iter().enumerate() {
            let (Some(&at), Some(&top)) = (xs.get(index), lanes.get(index)) else {
                continue;
            };
            if let Some(whammy) = &column.marks.whammy {
                let from = ops.len();
                ornaments::draw_whammy(at, span_end(index), top, whammy, ctx, ops);
                mark_voice(ops, from, column.only_voice(), ctx);
            }
        }
        // Over a note bent up, a vibrato goes above the bend's arrow and label (also right
        // after one: its label stands just before this column), and above the column's
        // lane marks (an accent, a trill, ...).
        let vibrato_top = |index: usize| {
            let top = lanes.get(index).copied().unwrap_or(0.0);
            let over_bend = if self.vibrato_meets_bend(index) {
                ornaments::VIBRATO_OVER_BEND
            } else {
                0.0
            };
            let over_marks = ornaments::vibrato_lift(stacks.get(index).copied().unwrap_or(0.0));
            top - over_bend.max(over_marks)
        };
        let mut index = 0;
        while let Some(column) = self.columns.get(index) {
            let Some(vibrato) = column.marks.vibrato else {
                index = index.saturating_add(1);
                continue;
            };
            let start = index;
            let mut end = index;
            while self
                .columns
                .get(end.saturating_add(1))
                .is_some_and(|next| next.marks.vibrato == Some(vibrato))
            {
                end = end.saturating_add(1);
            }
            let top = (start..=end).map(vibrato_top).fold(f32::MAX, f32::min);
            let last = end.saturating_add(1) == self.columns.len();
            let from = if start == 0 && carried_in(column) {
                Some(left)
            } else {
                None
            };
            if let Some(&at) = xs.get(start) {
                let to = if last {
                    Some(right - ornaments::WIGGLE_INSET.0)
                } else {
                    None
                };
                let start = ops.len();
                ornaments::draw_vibrato_span(at, from, span_end(end), to, top, vibrato, ops);
                let goes_on = (from.is_some(), last);
                movable::tag_run(ops, start, MarkKind::Vibrato, at, top, goes_on);
                mark_voice(ops, start, column.only_voice(), ctx);
            }
            index = end.saturating_add(1);
        }
    }

    /// Pick strokes, tapping, slapping, popping and fade-ins: in their row above the
    /// notation staff (higher over a high note), or in their lane above the tab.
    pub(super) fn draw_beat_effects(
        &self,
        xs: &[f32],
        right: f32,
        ceilings: &[f32],
        tops: Tops,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        if tops.notation.is_none() && !tops.show_tab {
            return;
        }
        let span_end = |index: usize| xs.get(index.saturating_add(1)).copied().unwrap_or(right);
        let sign_row = if self.has_sign_row() {
            ornaments::UPPER_SIGN_ROW
        } else {
            0.0
        };
        for (index, column) in self.columns.iter().enumerate() {
            let Some(&at) = xs.get(index) else {
                continue;
            };
            if !column.marks.has_beat_lane() {
                continue;
            }
            let ceiling = ceilings.get(index).copied().unwrap_or(f32::MAX);
            let bottom = tops.beat_bottom.min(ceiling - BEAT_CLEARANCE);
            let edge = tops.notation.unwrap_or(tops.tab);
            let from = ops.len();
            ornaments::draw_beat_marks(at, span_end(index), bottom, edge, &column.marks, ctx, ops);
            ornaments::draw_upper_signs(at, bottom - sign_row, &column.marks, ctx, ops);
            mark_voice(ops, from, column.only_voice(), ctx);
        }
    }

    /// Whether a column has beat effects drawn above the staff.
    pub(crate) fn has_beat_effects(&self) -> bool {
        self.columns.iter().any(|c| c.marks.has_beat_lane())
    }

    /// Whether the wah and golpe signs stand in a row of their own over the bar's other beat
    /// effects.
    pub(crate) fn has_sign_row(&self) -> bool {
        let marks = || self.columns.iter().map(|column| &column.marks);
        marks().any(ornaments::ColumnMarks::has_upper_sign)
            && marks().any(ornaments::ColumnMarks::has_lower_beat_mark)
    }

    /// Whether a column has a vibrato over a note bent up: the vibrato goes higher, and
    /// the tab needs that room above it.
    pub(crate) fn has_vibrato_over_bend(&self) -> bool {
        (0..self.columns.len()).any(|index| {
            self.columns
                .get(index)
                .is_some_and(|column| column.marks.vibrato.is_some())
                && self.vibrato_meets_bend(index)
        })
    }

    /// Whether a vibrato in column `index` would meet a bend's arrow or label: the column
    /// or the one before it bends a note up.
    fn vibrato_meets_bend(&self, index: usize) -> bool {
        let bends = |at: usize| self.columns.get(at).is_some_and(column_bends_up);
        bends(index) || index.checked_sub(1).is_some_and(bends)
    }

    /// How far the marks in the lanes above the tab reach above its top line: a vibrato,
    /// trill or whammy line, a bend's arrow and label, and highest a vibrato over a bend.
    pub(crate) fn tab_lane_reach(&self, ctx: &Context<'_>) -> f32 {
        let bends = self.columns.iter().any(column_bends_up);
        let lanes = if self.has_vibrato_over_bend() {
            ornaments::BENT_VIBRATO_REACH
        } else if self.has_lane_ornaments() {
            ornaments::LANE_REACH.max(if bends { ornaments::BEND_REACH } else { 0.0 })
        } else if bends {
            ornaments::BEND_REACH
        } else {
            0.0
        };
        lanes
            .max(self.whammy_reach())
            .max(self.lane_stack_reach(ctx))
            .max(self.raised_beat_lane_reach(ctx))
    }

    /// How far a whammy line's labels reach above its lane line (0 without one).
    pub(crate) fn whammy_reach(&self) -> f32 {
        if self
            .columns
            .iter()
            .any(|column| column.marks.whammy.is_some())
        {
            ornaments::WHAMMY_REACH
        } else {
            0.0
        }
    }

    /// Over a tab alone: how far a beat effect reaches above the tab's top line where it
    /// rises over a column's stacked lane marks (0 where the beat lane stays in place).
    fn raised_beat_lane_reach(&self, ctx: &Context<'_>) -> f32 {
        // The beat marks' height in their lane (a pick stroke, a T/S/P letter).
        const BEAT_MARK_HEIGHT: f32 = 1.1;
        if ctx.notation.is_some() {
            return 0.0;
        }
        let sign_row = if self.has_sign_row() {
            ornaments::UPPER_SIGN_ROW
        } else {
            0.0
        };
        (0..self.columns.len())
            .filter(|&index| {
                self.columns
                    .get(index)
                    .is_some_and(|column| column.marks.has_beat_lane())
            })
            .map(|index| {
                let reach = ornaments::lane_stack_reach(&self.tab_lane_marks(index, ctx), ctx);
                let bottom = reach + BEAT_CLEARANCE;
                if bottom > ornaments::TAB_BEAT_LANE {
                    bottom + BEAT_MARK_HEIGHT + sign_row
                } else {
                    0.0
                }
            })
            .fold(0.0, f32::max)
    }

    /// How far the columns' stacked lane marks reach above the tab's top line, with a
    /// vibrato lifted over them.
    pub(crate) fn lane_stack_reach(&self, ctx: &Context<'_>) -> f32 {
        (0..self.columns.len())
            .map(|index| {
                let reach = ornaments::lane_stack_reach(&self.tab_lane_marks(index, ctx), ctx);
                let vibrato = self
                    .columns
                    .get(index)
                    .is_some_and(|column| column.marks.vibrato.is_some());
                if vibrato {
                    reach.max(ornaments::LANE_REACH + ornaments::vibrato_lift(reach))
                } else {
                    reach
                }
            })
            .fold(0.0, f32::max)
    }

    /// The lane marks above the tab of column `index` (accents and staccato only
    /// without a notation staff, which otherwise writes them by its heads).
    pub(crate) fn tab_lane_marks(
        &self,
        index: usize,
        ctx: &Context<'_>,
    ) -> Vec<ornaments::LaneMark> {
        self.columns.get(index).map_or_else(Vec::new, |column| {
            ornaments::lane_marks(column.frets(), ctx.notation.is_none(), false)
        })
    }

    /// Whether a column has ornaments in the tab's lanes: a trill, a pinch harmonic's
    /// label, a vibrato or a whammy line.
    pub(crate) fn has_lane_ornaments(&self) -> bool {
        self.columns.iter().any(|column| {
            column.marks.vibrato.is_some()
                || column.marks.whammy.is_some()
                || column.items.iter().any(|item| match item {
                    Item::Fret(fret) => {
                        fret.marks.trill.is_some()
                            || fret.marks.ornament.is_some()
                            || fret
                                .marks
                                .harmonic
                                .is_some_and(|h| h.kind == gscore_model::HarmonicKind::Pinch)
                    }
                    Item::Rest { .. } => false,
                })
        })
    }

    /// One slur over each contiguous beat-level legato run.
    pub(super) fn draw_legato(&self, xs: &[f32], top: f32, ops: &mut Vec<DrawOp>) {
        let active =
            |column: &Column| column.marks.legato_origin || column.marks.legato_destination;
        let mut index = 0;
        while let Some(column) = self.columns.get(index) {
            if !active(column) {
                index = index.saturating_add(1);
                continue;
            }
            let start = index;
            let mut end = index;
            while self.columns.get(end.saturating_add(1)).is_some_and(active) {
                end = end.saturating_add(1);
            }
            if let (Some(&start_x), Some(&end_x)) = (xs.get(start), xs.get(end)) {
                let next = xs.get(end.saturating_add(1)).copied();
                let run_end = next.map_or(end_x, |next| (end_x + next) / 2.0);
                ornaments::draw_legato_run(start_x, run_end, top, ops);
            }
            index = end.saturating_add(1);
        }
    }

    /// How many rows of marks (tuplets on a tab without notation when `tuplets`, palm
    /// mute, let ring, golpes with the thumb) this measure has below the tab staff.
    pub(crate) fn under_staff_lanes(&self, tuplets: bool) -> usize {
        let marks = [UnderRow::PalmMute, UnderRow::LetRing]
            .into_iter()
            .filter(|row| self.columns.iter().any(|column| row.matches(column)))
            .count();
        marks
            .saturating_add(usize::from(tuplets && self.has_tuplets()))
            .saturating_add(usize::from(self.has_golpe_below()))
    }

    /// Whether a beat has a golpe with the thumb, written below the staff.
    fn has_golpe_below(&self) -> bool {
        self.columns.iter().any(|column| column.marks.golpe_thumb)
    }

    /// Whether a beat of this measure is in a tuplet.
    pub(super) fn has_tuplets(&self) -> bool {
        self.columns.iter().any(|column| column.tuplet.is_some())
    }

    /// The lane `row` takes below the staff in this measure (see
    /// [`MeasureLayout::draw_under_staff`]), or `None` when no note of it has the mark.
    fn under_lane(&self, row: UnderRow, tuplets: bool) -> Option<usize> {
        let mut lane = usize::from(tuplets && self.has_tuplets());
        for other in UnderRow::ALL {
            let present = self.columns.iter().any(|column| other.matches(column));
            if other == row {
                return present.then_some(lane);
            }
            lane = lane.saturating_add(usize::from(present));
        }
        None
    }

    /// Whether `row`'s mark is on this measure's first beat and on its last.
    fn under_ends(&self, row: UnderRow) -> (bool, bool) {
        (
            self.columns
                .first()
                .is_some_and(|column| row.matches(column)),
            self.columns
                .last()
                .is_some_and(|column| row.matches(column)),
        )
    }

    /// Which of `line[offset]`'s palm-mute and let-ring runs go on from the measure before
    /// it and into the one after it in the same system: the mark is on both beats either
    /// side of the barline and both measures write it in the same lane.
    pub(crate) fn under_joins(
        line: &[Arc<MeasureLayout>],
        offset: usize,
        tuplets: bool,
    ) -> UnderJoins {
        let mut joins = UnderJoins::default();
        let Some(measure) = line.get(offset) else {
            return joins;
        };
        let previous = offset.checked_sub(1).and_then(|before| line.get(before));
        let next = line.get(offset.saturating_add(1));
        for (index, row) in UnderRow::ALL.into_iter().enumerate() {
            let lane = measure.under_lane(row, tuplets);
            let (first, last) = measure.under_ends(row);
            let joined = |other: Option<&Arc<MeasureLayout>>,
                          other_end: fn((bool, bool)) -> bool| {
                other.is_some_and(|other| {
                    other_end(other.under_ends(row)) && other.under_lane(row, tuplets) == lane
                })
            };
            if let Some(slot) = joins.from_previous.get_mut(index) {
                *slot = first && joined(previous, |(_, last)| last);
            }
            if let Some(slot) = joins.to_next.get_mut(index) {
                *slot = last && joined(next, |(first, _)| first);
            }
        }
        (joins.octave_from_previous, joins.octave_to_next) = super::octaves::joins(line, offset);
        let lines = measure
            .columns
            .iter()
            .flat_map(|column| column.items.iter())
            .filter_map(|item| match item {
                Item::Fret(fret) => Some(fret.line),
                Item::Rest { .. } => None,
            })
            .max()
            .map_or(0, |line| line.saturating_add(1));
        for line in 0..lines {
            let bit = super::held_bends::line_bit(line);
            if previous.is_some_and(|previous| {
                super::held_bends::bend_over_barline(previous, measure, line).is_some()
            }) {
                joins.bend_from_previous |= bit;
            }
            if next.is_some_and(|next| {
                super::held_bends::bend_over_barline(measure, next, line).is_some()
            }) {
                joins.bend_to_next |= bit;
            }
        }
        if let Some(next) = next {
            for (_, _, head, _, _) in super::held_bends::notation_bends_over_barline(measure, next)
            {
                if let Some(string) = head.string {
                    joins.notation_bend_to_next |= super::held_bends::string_bit(string);
                }
            }
        }
        joins
    }

    /// The rows below the staff: tuplets first (when `tuplets`: a tab without a notation
    /// staff to carry them), then palm mute, let ring and the golpes with the thumb. A run that goes on from the
    /// measure before (`joins`) starts at the measure's start without a label; one that
    /// goes on into the next runs to the measure's end without its closing tick. `left` is
    /// where the measure's content starts (just after its barline), `right` where it ends.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_under_staff(
        &self,
        xs: &[f32],
        left: f32,
        right: f32,
        top: f32,
        tuplets: bool,
        joins: UnderJoins,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let mut lane = 0;
        if tuplets && self.has_tuplets() {
            self.draw_tab_tuplets(
                xs,
                right,
                ornaments::under_staff_baseline(0, top, ctx),
                ctx,
                ops,
            );
            lane = 1;
        }
        for (row_index, row) in UnderRow::ALL.into_iter().enumerate() {
            let from_previous = joins.from_previous.get(row_index).copied().unwrap_or(false);
            let to_next = joins.to_next.get(row_index).copied().unwrap_or(false);
            // Only rows that occur in this measure take a lane, so a measure with let ring
            // alone keeps it close to the staff.
            if !self.columns.iter().any(|column| row.matches(column)) {
                continue;
            }
            let mut index = 0;
            while let Some(column) = self.columns.get(index) {
                if !row.matches(column) {
                    index = index.saturating_add(1);
                    continue;
                }
                let start = index;
                let mut end = index;
                while self
                    .columns
                    .get(end.saturating_add(1))
                    .is_some_and(|column| row.matches(column))
                {
                    end = end.saturating_add(1);
                }
                if let Some(&first_x) = xs.get(start) {
                    let last_column = end.saturating_add(1) == self.columns.len();
                    let joined_out = to_next && last_column;
                    let joined_in = from_previous && start == 0;
                    let end_x = if joined_out {
                        right
                    } else {
                        xs.get(end.saturating_add(1))
                            .copied()
                            .map_or(right, |next| {
                                (next + xs.get(end).copied().unwrap_or(next)) / 2.0
                            })
                    };
                    let (start_x, label) = if joined_in {
                        (left, None)
                    } else {
                        (first_x - 0.7, Some(row.label()))
                    };
                    let from = ops.len();
                    let line = ornaments::draw_under_staff_run(
                        start_x,
                        end_x,
                        label,
                        !joined_out,
                        lane,
                        top,
                        ctx,
                        ops,
                    );
                    let line = movable::LineShape {
                        start: start_x,
                        line,
                        end: end_x,
                        from_previous: joined_in,
                        to_next: joined_out,
                    };
                    movable::tag_line(ops, from, row.kind(), first_x, top, line);
                }
                index = end.saturating_add(1);
            }
            lane = lane.saturating_add(1);
        }
        for (column, &at) in self.columns.iter().zip(xs) {
            if column.marks.golpe_thumb {
                ornaments::draw_golpe_below(at, lane, top, ctx, ops);
            }
        }
    }
}

/// What of a measure goes on over its barlines within the system, as one line: its
/// palm-mute and let-ring runs (in [`UnderRow::ALL`]'s order), and its bend arrows (bits
/// by string line, see [`super::held_bends::bend_over_barline`]; the barline's link draws
/// those).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct UnderJoins {
    pub(crate) from_previous: [bool; 2],
    pub(crate) to_next: [bool; 2],
    pub(crate) bend_from_previous: u32,
    pub(crate) bend_to_next: u32,
    /// The strings (see `held_bends::string_bit`) whose last note's bend goes on, on the
    /// notation staff, over the barline to the next measure's first note.
    pub(crate) notation_bend_to_next: u32,
    /// The octave sign's line that comes in from the measure before and the one that goes on
    /// into the next: how far out of the staff it has to stand for the notes there.
    pub(crate) octave_from_previous: Option<f32>,
    pub(crate) octave_to_next: Option<f32>,
}

/// A row of marks below the staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnderRow {
    PalmMute,
    LetRing,
}

impl UnderRow {
    /// The rows from the staff down.
    const ALL: [UnderRow; 2] = [UnderRow::PalmMute, UnderRow::LetRing];

    fn label(self) -> &'static str {
        match self {
            UnderRow::PalmMute => "P.M.",
            UnderRow::LetRing => "let ring",
        }
    }

    fn kind(self) -> MarkKind {
        match self {
            UnderRow::PalmMute => MarkKind::PalmMute,
            UnderRow::LetRing => MarkKind::LetRing,
        }
    }

    fn matches(self, column: &Column) -> bool {
        column.items.iter().any(|item| {
            let Item::Fret(fret) = item else {
                return false;
            };
            match self {
                UnderRow::PalmMute => fret.marks.palm_mute,
                UnderRow::LetRing => fret.marks.let_ring,
            }
        })
    }
}

/// Whether a note of `column` is bent up (its arrow rises above the tab).
fn column_bends_up(column: &Column) -> bool {
    column.items.iter().any(|item| {
        matches!(item, Item::Fret(fret)
            if fret.marks.bend.is_some_and(|bend| bend.kind == gscore_model::BendKind::Up)
                // A tied note holding a bent pitch: the bend's hold line runs over it.
                || (fret.tie_destination && fret.marks.bend.is_none() && fret.marks.bend_from > 0))
    })
}

/// Whether a column only continues notes tied from before it (a vibrato over it goes on
/// from the note it is tied to).
fn carried_in(column: &Column) -> bool {
    let mut frets = column.items.iter().filter_map(|item| match item {
        Item::Fret(fret) => Some(fret),
        Item::Rest { .. } => None,
    });
    frets.next().is_some_and(|first| first.tie_destination)
        && frets.all(|fret| fret.tie_destination)
}
