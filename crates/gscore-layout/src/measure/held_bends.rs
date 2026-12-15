//! Bend arrows in tablature over a held note: a note bent up, then tied notes whose bends
//! go on from where the note before them ended (a bend over a held note is stored in
//! pieces, one per written note), drawn as one arrow over the whole held note. Tied notes
//! that only hold the bent pitch carry no bend; the arrow reaches over them only when a
//! piece after them bends on.
//!
//! Within a system, an arrow that goes on into the next measure is drawn once, over the
//! barline, by [`super::draw_barline_links`]. Across a system break the next line's tied
//! note draws a level arrow that goes on from the bent pitch.

use super::{Item, MeasureLayout, UnderJoins};
use crate::Context;
use crate::draw::DrawOp;
use crate::ornaments::Fret;

/// A bend arrow on one string line of a measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Arrow {
    /// The column of the note it starts at, and the last column it covers.
    pub(crate) start: usize,
    pub(crate) last: usize,
    /// How far the held note is bent at the arrow's end, and at its highest, in quarter
    /// tones.
    pub(crate) end_value: i16,
    pub(crate) reach: i16,
    /// It starts with a tied note that goes on with a bend from before it (from the
    /// measure before, or from a line before), not with a bent note.
    pub(crate) continued: bool,
}

impl MeasureLayout {
    /// The fret numbers on `line`, in column order, with their columns.
    fn frets_on(&self, line: usize) -> Vec<(usize, &Fret)> {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                column.items.iter().find_map(|item| match item {
                    Item::Fret(fret) if fret.line == line => Some((index, fret)),
                    _ => None,
                })
            })
            .collect()
    }

    /// The bend arrows on `line`, in order.
    pub(crate) fn bend_arrows(&self, line: usize) -> Vec<Arrow> {
        let mut arrows = Vec::new();
        let mut current: Option<Arrow> = None;
        for (index, fret) in self.frets_on(line) {
            let reach = fret.marks.bend.map_or(0, |bend| bend.quarter_tones);
            if fret.marks.bend_continues {
                match current.as_mut() {
                    Some(arrow) if arrow.end_value == fret.marks.bend_from => {
                        arrow.last = index;
                        arrow.end_value = fret.marks.bend_to;
                        arrow.reach = arrow.reach.max(reach);
                    }
                    _ => {
                        arrows.extend(current.take());
                        current = Some(Arrow {
                            start: index,
                            last: index,
                            end_value: fret.marks.bend_to,
                            reach: reach.max(fret.marks.bend_to),
                            continued: true,
                        });
                    }
                }
            } else if fret.starts_bend_arrow() {
                arrows.extend(current.take());
                current = Some(Arrow {
                    start: index,
                    last: index,
                    end_value: fret.marks.bend_to,
                    reach,
                    continued: false,
                });
            } else if !(fret.tie_destination && fret.marks.bend.is_none()) {
                // A tied note that only holds the pitch leaves the arrow open: a piece
                // after it may bend on. Anything else ends it.
                arrows.extend(current.take());
            }
        }
        arrows.extend(current);
        arrows
    }

    /// Draws the measure's bend arrows over the tab at `top`, columns at `xs`, the measure
    /// ending at `right`. An arrow that goes on over a barline within the system
    /// (`joins`) is left to the barline's link, which draws it whole.
    pub(super) fn draw_bend_arrows(
        &self,
        xs: &[f32],
        right: f32,
        top: f32,
        joins: UnderJoins,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let span_end = |index: usize| xs.get(index.saturating_add(1)).copied().unwrap_or(right);
        for line in 0..ctx.staff.lines() {
            let bit = line_bit(line);
            let arrows = self.bend_arrows(line);
            let count = arrows.len();
            for (number, arrow) in arrows.into_iter().enumerate() {
                let from_previous = number == 0 && joins.bend_from_previous & bit != 0;
                let to_next = number.saturating_add(1) == count && joins.bend_to_next & bit != 0;
                if from_previous || to_next {
                    continue;
                }
                let (Some(&x), Some(fret)) = (xs.get(arrow.start), self.fret_at(arrow.start, line))
                else {
                    continue;
                };
                let end = span_end(arrow.last);
                if arrow.continued {
                    fret.draw_bend_continuation(x, end, arrow.reach, top, ctx, ops);
                } else {
                    fret.draw_bend_arrow(x, end, arrow.reach, top, ctx, ops);
                }
            }
        }
    }

    /// The fret number at `column` on `line`.
    pub(crate) fn fret_at(&self, column: usize, line: usize) -> Option<&Fret> {
        self.columns
            .get(column)?
            .items
            .iter()
            .find_map(|item| match item {
                Item::Fret(fret) if fret.line == line => Some(fret),
                _ => None,
            })
    }

    /// Whether `line`'s last fret number is in the measure's last column.
    fn ends_line(&self, line: usize, column: usize) -> bool {
        self.frets_on(line)
            .last()
            .is_some_and(|&(last, _)| last == column)
            && column.saturating_add(1) == self.columns.len()
    }
}

/// The arrow on `line` that goes on over the barline from `origin` into `target` (the next
/// measure in the same system), if one does: an arrow that starts in `origin` (not one
/// that goes on from before it) and covers its last column, and in `target` an arrow that
/// goes on from it at the first column, starting where it ended.
pub(crate) fn bend_over_barline(
    origin: &MeasureLayout,
    target: &MeasureLayout,
    line: usize,
) -> Option<(Arrow, Arrow)> {
    let before = origin.bend_arrows(line).last().copied()?;
    let after = target.bend_arrows(line).first().copied()?;
    let joined = !before.continued
        && origin.ends_line(line, before.last)
        && after.continued
        && after.start == 0
        && target
            .fret_at(0, line)
            .is_some_and(|fret| fret.marks.bend_from == before.end_value);
    joined.then_some((before, after))
}

/// Bit `line` of a set of lines (lines beyond 31 are never set).
pub(crate) fn line_bit(line: usize) -> u32 {
    u32::try_from(line)
        .ok()
        .and_then(|line| 1_u32.checked_shl(line))
        .unwrap_or(0)
}
