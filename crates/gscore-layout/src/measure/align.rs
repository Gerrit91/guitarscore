//! Lining up one measure across the tracks of a multi-track system: every track's columns
//! go on one time grid, so beats that start together stand one above the other, and the
//! key and time signatures and the first beat start at the same x in every track.
//!
//! Each track's [`MeasureLayout`] is still laid out (and cached) on its own; aligning only
//! changes the spaces between its columns and the room before them.

use std::collections::BTreeSet;
use std::sync::Arc;

use gscore_model::Duration;

use super::columns::as_f64;
use super::{Column, MeasureLayout};
use crate::options::Spacing;

/// The layouts of one measure in several tracks, with their columns on a common time grid:
/// a gap between two neighbouring start times is the larger of what its length asks for
/// and what any track's notes there need, and a column that spans several gaps (another
/// track has beats in between) gets at least its own natural space. One track (or none) is
/// returned unchanged.
///
/// Guitar Pro's design mode applies across the tracks too: the gaps follow the widest bar's
/// width scale (as a bar is as wide as its widest track), and a column moved in one track
/// moves every track's column at that time (and with it the rest of the bar), so the beats
/// still stand one above the other.
pub(crate) fn align(measures: &[Arc<MeasureLayout>], spacing: &Spacing) -> Vec<Arc<MeasureLayout>> {
    if measures.len() < 2 {
        return measures.to_vec();
    }
    // The tracks' bars of one column have the same.
    let notes = measures.first().map(|m| m.note_spacing);
    let spacing = spacing.with(notes.unwrap_or_default());
    let key_width = |m: &MeasureLayout| m.key_width();
    let time_width = |m: &MeasureLayout| m.time_signature.as_ref().map_or(0.0, |t| t.width);
    let widest =
        |f: &dyn Fn(&MeasureLayout) -> f32| measures.iter().map(|m| f(m)).fold(0.0_f32, f32::max);
    let keys = widest(&key_width);
    // A clef may change in one track only.
    let clefs = widest(&|m| m.clef_width);
    let times = widest(&time_width);
    let lead = widest(&MeasureLayout::lead);

    let mut grid: BTreeSet<Duration> = BTreeSet::new();
    for measure in measures {
        grid.extend(measure.columns.iter().map(|column| column.onset));
    }
    let end = measures
        .iter()
        .map(|m| m.end)
        .chain(grid.iter().next_back().copied())
        .max();
    let grid: Vec<Duration> = grid.into_iter().collect();
    let Some(end) = end else {
        return measures.to_vec();
    };
    let at = |onset: Duration| grid.binary_search(&onset).ok();
    let scale = measures
        .iter()
        .map(|m| m.scale)
        .fold(f32::NEG_INFINITY, f32::max);
    let scale = if scale.is_finite() {
        scale.max(0.0)
    } else {
        1.0
    };
    // The length of each gap, from a start time to the next one (or to the end), at the
    // bar's width scale.
    let mut gaps: Vec<f32> = grid
        .iter()
        .enumerate()
        .map(|(index, onset)| {
            let next = grid.get(index.saturating_add(1)).copied().unwrap_or(end);
            spacing.after(next.checked_sub(*onset).map_or(0.0, as_f64)) * scale
        })
        .collect();
    // The design mode's offset at each start time: the largest move any track's column
    // there has (a move left counts by its size too).
    let mut shifts = vec![0.0_f32; grid.len()];
    for measure in measures {
        for column in &measure.columns {
            if let Some(shift) = at(column.onset).and_then(|index| shifts.get_mut(index))
                && column.spacing.abs() > shift.abs()
            {
                *shift = column.spacing;
            }
        }
    }
    // Every column's span on the grid: its gap index and the next column's (or the end).
    let spans: Vec<Vec<(usize, usize)>> = measures
        .iter()
        .map(|measure| {
            let columns = &measure.columns;
            columns
                .iter()
                .enumerate()
                .filter_map(|(index, column)| {
                    let from = at(column.onset)?;
                    let to = columns
                        .get(index.saturating_add(1))
                        .and_then(|next| at(next.onset))
                        .unwrap_or(grid.len());
                    Some((from, to.max(from.saturating_add(1))))
                })
                .collect()
        })
        .collect();
    let needs = |need: fn(&Column) -> f32| -> Vec<Vec<f32>> {
        let columns = measures.iter().map(|measure| measure.columns.iter());
        columns.map(|columns| columns.map(need).collect()).collect()
    };
    widen(&mut gaps, &spans, &needs(|column| column.space));
    // What the notes need, for a line too short for the measure.
    let mut floors = vec![0.0; gaps.len()];
    widen(&mut floors, &spans, &needs(|column| column.floor));
    for (floor, gap) in floors.iter_mut().zip(&gaps) {
        *floor = floor.min(*gap);
    }
    let sum = |gaps: &[f32], from: usize, to: usize| -> f32 {
        gaps.get(from..to).map_or(0.0, |gaps| gaps.iter().sum())
    };

    measures
        .iter()
        .zip(&spans)
        .map(|(measure, spans)| {
            let mut aligned = MeasureLayout::clone(measure);
            aligned.signature_pad = (clefs + keys) - (measure.clef_width + key_width(measure));
            aligned.lead = lead + (times - time_width(measure));
            // The widest lead already keeps a measure number free.
            aligned.number_room = None;
            // Each column moves by the offsets of every start time since the column before
            // it; what comes after the last column moves the barline.
            let mut taken = 0;
            for (column, &(from, to)) in aligned.columns.iter_mut().zip(spans) {
                // Both are sums over the common grid, so a squeezed line keeps the tracks'
                // columns one above the other.
                column.space = sum(&gaps, from, to);
                column.floor = sum(&floors, from, to);
                let upto = from.saturating_add(1).max(taken);
                column.spacing = shifts.get(taken..upto).map_or(0.0, |s| s.iter().sum());
                taken = upto;
            }
            aligned.tail_spacing = shifts.get(taken..).map_or(0.0, |s| s.iter().sum());
            Arc::new(aligned)
        })
        .collect()
}

/// Widens the `gaps` of the time grid to what the columns of every track need, each from
/// its span's first gap to its last.
fn widen(gaps: &mut [f32], spans: &[Vec<(usize, usize)>], needs: &[Vec<f32>]) {
    let columns = || {
        let tracks = spans.iter().zip(needs);
        tracks.flat_map(|(spans, needs)| spans.iter().zip(needs))
    };
    // Neighbouring columns of one track keep their distance...
    for (&(from, to), &need) in columns() {
        if to == from.saturating_add(1)
            && let Some(gap) = gaps.get_mut(from)
        {
            *gap = gap.max(need);
        }
    }
    // ...and so does a column with other tracks' beats in between: the missing room goes
    // into the last gap it spans.
    for (&(from, to), &need) in columns() {
        let sum: f32 = gaps.get(from..to).map_or(0.0, |gaps| gaps.iter().sum());
        if sum < need
            && let Some(last) = gaps.get_mut(to.saturating_sub(1))
        {
            *last += need - sum;
        }
    }
}
