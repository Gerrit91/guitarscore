//! The layout arranger's lines: worked out from the rules of the song's sections (how many
//! bars a line holds, whether they are equally wide, where a section starts) instead of from
//! line breaks.

use std::ops::Range;

use gscore_model::ArrangedSection;

use crate::options::LayoutOptions;
use crate::system::{LAST_SYSTEM_STRETCH_FROM, MeasureWidth, SystemPlan, justify};

/// Below this the notes keep so little of the room they need that nothing can be read, and
/// the signs alone may not fit: then a line holds fewer bars than its rule says.
const LEAST_SQUEEZE: f32 = -0.75;
/// Notes this little below the room they need are not called crowded yet.
const CROWDED_BELOW: f32 = -0.03;
/// A rest of this many bars has a line of its own on an upright A4 page, where the bars per
/// line are not said.
const OWN_LINE_REST: f32 = 4.0;

/// Bars whose notes are closer together than they need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrowdedBars {
    /// The bars (indices from 0): a line, or one bar of an even grid.
    pub measures: Range<usize>,
    /// Even so, the lines hold fewer bars than their rule says.
    pub fewer: bool,
}

/// What the lines are worked out from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Arrangement<'a> {
    pub(crate) sections: &'a [ArrangedSection],
    /// Whether a line has to start at a measure, whatever the rules say (a page break).
    pub(crate) pages: &'a [bool],
    /// `rests[i]`: how many bars the multi-bar rest that starts at measure `i` holds; 0 for
    /// one folded into it, 1 for any other. As they are without the cursor: a rest it opens
    /// must not change the lines.
    pub(crate) rests: &'a [usize],
    /// The measures' widths with those rests, for choosing the lines.
    pub(crate) planned: &'a [MeasureWidth],
    /// Their widths as they are drawn, for filling the lines.
    pub(crate) drawn: &'a [MeasureWidth],
    /// What a line starting at a measure begins with (the clef, a key signature).
    pub(crate) prefixes: &'a [f32],
    /// The first line's indent.
    pub(crate) indent: f32,
    pub(crate) line_width: f32,
}

/// Which measures start a line whatever stands before them. The first does not count.
pub(crate) fn line_starts(sections: &[ArrangedSection], pages: &[bool], count: usize) -> Vec<bool> {
    let mut starts: Vec<bool> = (0..count)
        .map(|index| pages.get(index).copied().unwrap_or(false))
        .collect();
    for (before, section) in sections.iter().zip(sections.iter().skip(1)) {
        // One line cannot follow two rules.
        let same = before.bars == section.bars && before.even_grid == section.even_grid;
        if (section.start != gscore_model::SectionStart::FlowsOn || !same)
            && let Some(slot) = starts.get_mut(section.first.get())
        {
            *slot = true;
        }
    }
    starts
}

/// A bar, or a multi-bar rest with the bars folded into it.
#[derive(Debug, Clone)]
struct Unit {
    measures: Range<usize>,
    /// The places it takes on a line with a number of bars.
    places: usize,
    /// A rest long enough for a line of its own.
    alone: bool,
}

/// One line: its units, and whether it ends a section with room left, so that it stays short.
#[derive(Debug, Clone)]
struct Line {
    units: Vec<Unit>,
    last: bool,
    fewer: bool,
}

/// The widths of several measures side by side.
fn sum<'a>(widths: impl IntoIterator<Item = &'a MeasureWidth>) -> MeasureWidth {
    let zero = MeasureWidth {
        fixed: 0.0,
        stretchable: 0.0,
        floor: 0.0,
        tightest: 0.0,
    };
    widths.into_iter().fold(zero, |sum, width| MeasureWidth {
        fixed: sum.fixed + width.fixed,
        stretchable: sum.stretchable + width.stretchable,
        floor: sum.floor + width.floor,
        tightest: sum.tightest + width.tightest,
    })
}

/// The factor that makes `width` fill `room`, stretched or squeezed.
fn fill(width: &MeasureWidth, room: f32) -> f32 {
    if width.natural() > room {
        width.whole_on(room)
    } else {
        justify(room - width.fixed, width.stretchable)
    }
}

fn planned(all: &Arrangement<'_>, units: &[Unit]) -> MeasureWidth {
    let bars = units.iter().flat_map(|unit| unit.measures.clone());
    sum(bars.filter_map(|index| all.planned.get(index)))
}

/// The room a line has for its bars when it starts at `first`.
fn room(all: &Arrangement<'_>, first: usize) -> f32 {
    let indent = if first == 0 { all.indent } else { 0.0 };
    all.line_width - all.prefixes.get(first).copied().unwrap_or_default() - indent
}

/// Works the lines out. Every measure is on exactly one, in order.
pub(crate) fn arrange(all: &Arrangement<'_>) -> (Vec<SystemPlan>, Vec<CrowdedBars>) {
    let count = all.drawn.len();
    let starts = line_starts(all.sections, all.pages, count);
    // The same on every line, so that the bar lines of the whole song stand below each other.
    let margin = all.prefixes.iter().copied().fold(0.0, f32::max);
    let (mut plans, mut crowded) = (Vec::new(), Vec::new());
    let mut first = 0;
    while first < count {
        let end = (first.saturating_add(1)..count)
            .find(|&index| starts.get(index) == Some(&true))
            .unwrap_or(count);
        let rules = all
            .sections
            .iter()
            .rev()
            .find(|own| own.first.get() <= first);
        let number = rules
            .and_then(|own| own.bars)
            .map(|bars| usize::from(bars).max(1));
        let units = units(all, first..end, number);
        if rules.is_some_and(|own| own.even_grid) {
            grid(all, &units, number, margin, &mut plans, &mut crowded);
        } else {
            let lines = match number {
                Some(number) => numbered(all, &units, number),
                None => free(all, &units),
            };
            for line in &lines {
                justified(all, line, &mut plans, &mut crowded);
            }
        }
        first = end;
    }
    (plans, crowded)
}

/// The bars and rests of `measures` with the places they take.
fn units(all: &Arrangement<'_>, measures: Range<usize>, number: Option<usize>) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    let long = OWN_LINE_REST * all.line_width / LayoutOptions::default().line_width();
    for index in measures {
        let next = index.saturating_add(1);
        let bars = all.rests.get(index).copied().unwrap_or(1);
        if bars == 0
            && let Some(rest) = units.last_mut()
        {
            rest.measures.end = next;
            continue;
        }
        units.push(Unit {
            measures: index..next,
            places: bars.div_ceil(2).max(1),
            alone: bars > 1
                && match number {
                    Some(number) => bars >= number,
                    None => bars as f32 >= long.round().max(2.0),
                },
        });
    }
    units
}

/// The units in stretches that share lines: a long rest is one of its own.
fn stretches(units: &[Unit]) -> impl Iterator<Item = &[Unit]> {
    units.chunk_by(|before, next| !before.alone && !next.alone)
}

/// Lines of as many bars as fit. A single bar left over joins the line before it.
fn free(all: &Arrangement<'_>, units: &[Unit]) -> Vec<Line> {
    let mut lines = Vec::new();
    for units in stretches(units) {
        let mut found: Vec<Vec<Unit>> = Vec::new();
        for unit in units {
            if let Some(line) = found.last_mut() {
                let first = line.first().map_or(0, |unit| unit.measures.start);
                line.push(unit.clone());
                let fits = planned_narrowest(all, line) <= room(all, first);
                if fits {
                    continue;
                }
                let _ = line.pop();
            }
            found.push(vec![unit.clone()]);
        }
        if found.last().is_some_and(|line| line.len() == 1)
            && let Some(left) = found.pop()
        {
            if let Some(before) = found.last_mut() {
                let first = before.first().map_or(0, |unit| unit.measures.start);
                let joined = [before.as_slice(), left.as_slice()].concat();
                if planned(all, &joined).whole_on(room(all, first)) >= 0.0 {
                    *before = joined;
                } else {
                    found.push(left);
                }
            } else {
                found.push(left);
            }
        }
        push_lines(found, false, &mut lines);
    }
    lines
}

fn planned_narrowest(all: &Arrangement<'_>, units: &[Unit]) -> f32 {
    let bars = units.iter().flat_map(|unit| unit.measures.clone());
    bars.filter_map(|index| all.planned.get(index))
        .map(MeasureWidth::narrowest)
        .sum()
}

fn push_lines(found: Vec<Vec<Unit>>, fewer: bool, lines: &mut Vec<Line>) {
    let count = found.len();
    lines.extend(found.into_iter().enumerate().map(|(at, units)| Line {
        units,
        last: at.saturating_add(1) == count,
        fewer,
    }));
}

/// How many of `units` a line of `number` bars takes, at least one, and how many places the
/// last of them gets, and how many are left. A rest is content with half its places when no more are left.
fn taken(units: &[Unit], number: usize) -> (usize, usize, usize) {
    let mut left = number;
    let mut last = number;
    for (at, unit) in units.iter().enumerate() {
        let places = unit.places.min(number);
        let given = places.min(left);
        if given == 0 || (given.saturating_mul(2) < places) {
            return (at.max(1), last, left);
        }
        left = left.saturating_sub(given);
        last = given;
    }
    (units.len(), last, left)
}

/// Lines of `number` bars each, but for the last of the section and around long rests.
fn numbered(all: &Arrangement<'_>, units: &[Unit], number: usize) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for mut units in stretches(units) {
        while !units.is_empty() {
            let first = units.first().map_or(0, |unit| unit.measures.start);
            let (wanted, _, left) = taken(units, number);
            // Only when nothing could be read any more.
            let fits = |bars: &usize| {
                let line = units.get(..*bars).unwrap_or_default();
                planned(all, line).whole_on(room(all, first)) >= LEAST_SQUEEZE
            };
            let bars = (1..=wanted).rev().find(fits).unwrap_or(1);
            let (line, rest) = units.split_at_checked(bars).unwrap_or((units, &[]));
            units = rest;
            lines.push(Line {
                units: line.to_vec(),
                // With all its bars it is a whole line, also at the end of a section.
                last: units.is_empty() && left > 0,
                fewer: bars < wanted,
            });
        }
    }
    lines
}

/// Puts `line` on the page, filled to its end unless it is the last one and mostly empty.
fn justified(
    all: &Arrangement<'_>,
    line: &Line,
    plans: &mut Vec<SystemPlan>,
    crowded: &mut Vec<CrowdedBars>,
) {
    let Some(measures) = span(&line.units) else {
        return;
    };
    let width = sum(all.drawn.get(measures.clone()).unwrap_or_default());
    let room = room(all, measures.start);
    let start = all.line_width - room;
    let alone = line.units.iter().any(|unit| unit.alone);
    let short = start + width.natural() < all.line_width * LAST_SYSTEM_STRETCH_FROM;
    let stretch = if line.last && !alone && short {
        1.0
    } else {
        fill(&width, room)
    };
    if stretch < CROWDED_BELOW || line.fewer {
        crowded.push(CrowdedBars {
            measures: measures.clone(),
            fewer: line.fewer,
        });
    }
    plans.push(SystemPlan {
        measures,
        stretch,
        each: Vec::new(),
    });
}

fn span(units: &[Unit]) -> Option<Range<usize>> {
    Some(units.first()?.measures.start..units.last()?.measures.end)
}

/// Lines whose bars are all equally wide, counted from the same place on every line. What is
/// left over keeps its place.
fn grid(
    all: &Arrangement<'_>,
    units: &[Unit],
    number: Option<usize>,
    margin: f32,
    plans: &mut Vec<SystemPlan>,
    crowded: &mut Vec<CrowdedBars>,
) {
    let across = all.line_width - margin;
    // The least any bar is squeezed with so many bars on a line.
    let least = |bars: usize| {
        let cell = across / bars.max(1) as f32;
        units
            .iter()
            .filter(|unit| !unit.alone)
            .map(|unit| {
                let width = planned(all, std::slice::from_ref(unit));
                fill(&width, cell * unit.places.min(bars) as f32)
            })
            .fold(f32::INFINITY, f32::min)
    };
    let most = |wanted: usize, squeeze: f32| {
        (1..=wanted)
            .rev()
            .find(|&bars| least(bars) >= squeeze)
            .unwrap_or(1)
    };
    let (bars, fewer) = match number {
        Some(number) => {
            let bars = most(number, LEAST_SQUEEZE);
            (bars, bars < number)
        }
        // As many as the bars need on average, and no bar crowded.
        None => (most(usual_count(all, units, across), 0.0), false),
    };
    let cell = across / bars as f32;
    for mut units in stretches(units) {
        while !units.is_empty() {
            let (count, last_places, _) = taken(units, bars);
            let (line, rest) = units.split_at_checked(count).unwrap_or((units, &[]));
            units = rest;
            let Some(measures) = span(line) else {
                break;
            };
            // What the line starts with may take less than the widest of the song; its first
            // bar gets the difference. The indent is taken off it.
            let before = room(all, measures.start) - across;
            let mut each = Vec::with_capacity(measures.len());
            for (at, unit) in line.iter().enumerate() {
                let last = at.saturating_add(1) == line.len();
                let places = if unit.alone {
                    bars
                } else if last {
                    last_places
                } else {
                    unit.places.min(bars)
                };
                let extra = if at == 0 { before } else { 0.0 };
                let width = sum(all.drawn.get(unit.measures.clone()).unwrap_or_default());
                let stretch = fill(&width, cell * places as f32 + extra);
                if stretch < CROWDED_BELOW {
                    crowded.push(CrowdedBars {
                        measures: unit.measures.clone(),
                        fewer: false,
                    });
                }
                each.extend(unit.measures.clone().map(|_| stretch));
            }
            if fewer {
                crowded.push(CrowdedBars {
                    measures: measures.clone(),
                    fewer,
                });
            }
            plans.push(SystemPlan {
                measures,
                stretch: each.iter().copied().fold(f32::INFINITY, f32::min),
                each,
            });
        }
    }
}

/// How many of `units` fill `across` at their natural width on average.
fn usual_count(all: &Arrangement<'_>, units: &[Unit], across: f32) -> usize {
    let shared: Vec<Unit> = units.iter().filter(|unit| !unit.alone).cloned().collect();
    let places: usize = shared.iter().map(|unit| unit.places).sum();
    let mean = planned(all, &shared).natural() / places.max(1) as f32;
    let count = (across / mean).round();
    if count.is_finite() {
        (count as usize).clamp(1, usize::from(gscore_model::MAX_BARS_PER_SYSTEM))
    } else {
        1
    }
}

#[cfg(test)]
mod tests;
