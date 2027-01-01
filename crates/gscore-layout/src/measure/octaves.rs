//! Octave signs: "8va", "8vb", "15ma" or "15mb" with a dashed line over or under all the
//! beats it is for, which ends in a hook towards them. Like a palm mute it goes on over the
//! barlines of its system.

use std::ops::RangeInclusive;
use std::sync::Arc;

use gscore_model::{MarkKind, OctaveSign};

use super::{MeasureLayout, UnderJoins};
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::movable;
use crate::notation::NotationItem;
use crate::ornaments::{ANNOTATION_THICKNESS, draw_dashes};

/// The size of the sign's text: larger than "P.M.", as the player must not miss it.
const SIZE: f32 = 1.3;
/// How high the text is, and how long the line's hook towards the notes: the line is level
/// with the text's side away from them, so the sign is as high with its line as without.
const HOOK: f32 = 0.9;
/// How far the text's baseline is from the outer edge of the sign's room over the staff.
const HEIGHT: f32 = 0.95;
/// The gap between the text and the line.
const LABEL_GAP: f32 = 0.3;
/// The shortest line: a sign over one narrow beat has none.
const SHORTEST: f32 = 0.8;

/// The octave lines of `line[offset]` that go on over its barlines: how far out of the staff
/// the line coming in, and the one going on, has to stand for the notes in the other measures.
pub(super) fn joins(line: &[Arc<MeasureLayout>], offset: usize) -> (Option<f32>, Option<f32>) {
    let Some(measure) = line.get(offset) else {
        return (None, None);
    };
    let (before, after) = line.split_at(offset);
    let (first, last) = measure.octave_ends();
    let incoming = first.and_then(|sign| {
        let mut reach = None;
        for other in before.iter().rev() {
            if other.octave_ends().1 != Some(sign) {
                break;
            }
            let run = other.octave_runs().pop();
            let Some((run, _)) = run else { break };
            reach = Some(reach.unwrap_or(0.0_f32).max(other.run_reach(&run)));
            if *run.start() != 0 {
                break;
            }
        }
        reach
    });
    let outgoing = last.and_then(|sign| {
        let mut reach = None;
        for other in after.iter().skip(1) {
            if other.octave_ends().0 != Some(sign) {
                break;
            }
            let run = other.octave_runs().into_iter().next();
            let Some((run, _)) = run else { break };
            reach = Some(reach.unwrap_or(0.0_f32).max(other.run_reach(&run)));
            if run.end().saturating_add(1) != other.columns.len() {
                break;
            }
        }
        reach
    });
    (incoming, outgoing)
}

impl MeasureLayout {
    /// The signs of the first and the last column.
    fn octave_ends(&self) -> (Option<OctaveSign>, Option<OctaveSign>) {
        let sign = |column: Option<&super::Column>| column.and_then(|column| column.octave);
        (sign(self.columns.first()), sign(self.columns.last()))
    }

    /// The columns under one sign each.
    fn octave_runs(&self) -> Vec<(RangeInclusive<usize>, OctaveSign)> {
        let mut runs: Vec<(RangeInclusive<usize>, OctaveSign)> = Vec::new();
        for (index, column) in self.columns.iter().enumerate() {
            let Some(sign) = column.octave else { continue };
            match runs.last_mut() {
                Some((run, own)) if *own == sign && run.end().saturating_add(1) == index => {
                    *run = *run.start()..=index;
                }
                _ => runs.push((index..=index, sign)),
            }
        }
        runs
    }

    /// How far out of the notation staff the sign over the columns of `run` stands.
    fn run_reach(&self, run: &RangeInclusive<usize>) -> f32 {
        run.clone()
            .filter_map(|index| Some(self.octave_reach(index)?.1))
            .fold(0.0, f32::max)
    }

    /// Draws the octave signs at the staff with its top line and height in `staff`; `ends` are
    /// the left and right end of the measure's content. Without `notation` it is the tab.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_octaves(
        &self,
        xs: &[f32],
        ends: (f32, f32),
        staff: (f32, f32),
        notation: bool,
        joins: UnderJoins,
        ops: &mut Vec<DrawOp>,
    ) {
        for (run, sign) in self.octave_runs() {
            let (Some(&first), Some(&last)) = (xs.get(*run.start()), xs.get(*run.end())) else {
                continue;
            };
            let next = run.end().saturating_add(1);
            let incoming = joins.octave_from_previous.filter(|_| *run.start() == 0);
            let outgoing = joins.octave_to_next.filter(|_| next == self.columns.len());
            let reach = [incoming, outgoing]
                .into_iter()
                .flatten()
                .fold(self.run_reach(&run), f32::max);
            let (top, height) = staff;
            let y = match (sign.below(), notation) {
                (true, true) => top + height + reach,
                (true, false) => top + height + 1.7,
                (false, true) => top - reach + HEIGHT,
                (false, false) => top - 1.2,
            };
            let end = match (outgoing, xs.get(next)) {
                (None, Some(next)) => last.midpoint(*next),
                _ => ends.1,
            };
            let from = ops.len();
            let start = if incoming.is_some() {
                ends.0
            } else {
                let graces = self.columns.get(*run.start());
                let width = crate::pdf::bold_text_width(sign.label(), SIZE);
                // Centered on the first note, or from its grace notes on, and in its bar.
                let graces = graces.map_or(0.0, |column| column.grace_width);
                let lead = (width / 2.0).max(graces);
                let start = (first - lead).max(ends.0).min(ends.1 - width);
                ops.push(DrawOp::Text {
                    text: sign.label().to_owned(),
                    at: Point::new(start, y),
                    size: SIZE,
                    font: TextFont::Bold,
                    anchor: TextAnchor::Start,
                    color: ColorToken::Annotation,
                });
                start + width + LABEL_GAP
            };
            let line = if sign.below() { y } else { y - HOOK };
            if end > start + SHORTEST || incoming.is_some() {
                draw_dashes(start, end, line, ColorToken::Annotation, ops);
                if outgoing.is_none() {
                    let hook = if sign.below() { -HOOK } else { HOOK };
                    ops.push(DrawOp::Line {
                        from: Point::new(end, line),
                        to: Point::new(end, line + hook),
                        thickness: ANNOTATION_THICKNESS,
                        color: ColorToken::Annotation,
                    });
                }
            }
            let goes_on = (incoming.is_some(), outgoing.is_some());
            movable::tag_run(ops, from, MarkKind::Octave, first, top, goes_on);
        }
    }

    /// Whether the octave sign of column `index` goes below the notation staff, and how far
    /// out of the staff its outer edge is, clear of the column's notes.
    pub(super) fn octave_reach(&self, index: usize) -> Option<(bool, f32)> {
        /// The usual distance, and the sign's height with the gap to a note.
        const USUAL: (f32, f32) = (1.75, 2.25);
        const ROOM: f32 = 1.25;
        const STEM: f32 = 3.5;
        let column = self.columns.get(index)?;
        if column.octave?.below() {
            let notes = self.column_depth(index).unwrap_or(0.0);
            return Some((true, USUAL.0.max(notes + ROOM)));
        }
        let notes = column.notation.iter().flatten().filter_map(|item| {
            let NotationItem::Chord(chord) = item else {
                return None;
            };
            let high = chord.heads.last()?;
            let stem = chord.stem_up() && chord.value >= 2;
            let reach = match (stem, high.accidental) {
                (true, _) => STEM,
                (false, Some(_)) => 1.76,
                (false, None) => 0.5,
            };
            Some(high.position.saturating_sub(8) as f32 / 2.0 + reach)
        });
        let graces = column
            .graces
            .iter()
            .filter_map(|grace| grace.position)
            .max();
        let graces = graces.map(|high| {
            high.saturating_sub(8) as f32 / 2.0
                + super::graces::STEM_LENGTH * super::graces::GRACE_SCALE
        });
        let highest = notes.chain(graces).fold(0.0, f32::max);
        Some((false, USUAL.1.max(highest + ROOM)))
    }
}
