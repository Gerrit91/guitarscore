//! The layout arranger's lines: worked out from the rules of the song's sections (how many
//! bars a line holds, whether they are equally wide, where a section starts) instead of from
//! line breaks.

use std::collections::BTreeSet;
use std::ops::Range;

use gscore_model::{ArrangedSection, LastLine, MeasureIndex, StaffIndex, TrackIndex};

use crate::options::{LayoutOptions, NoteSpacing};
use crate::system::{LAST_SYSTEM_STRETCH_FROM, MeasureWidth, SystemPlan, justify};

/// Below this the notes keep so little of the room they need that nothing can be read, and
/// the signs alone may not fit: then a line holds fewer bars than its rule says.
const LEAST_SQUEEZE: f32 = -0.75;
/// A rest of this many bars has a line of its own on an upright A4 page, where the bars per
/// line are not said.
const OWN_LINE_REST: f32 = 4.0;

/// Bars with notes too close together to read well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrowdedBars {
    /// The bars (indices from 0), all on one line.
    pub measures: Range<usize>,
    /// Even so, the lines hold fewer bars than their rule says.
    pub fewer: bool,
}

/// Neighboring notes on a track's staves that stand too close together.
#[derive(Debug, Clone, PartialEq)]
pub struct CrowdedNotes {
    /// The track.
    pub track: TrackIndex,
    /// Its staff.
    pub staff: StaffIndex,
    /// The bar.
    pub measure: MeasureIndex,
    /// Where they start on the page.
    pub left: f32,
    /// Where they end.
    pub right: f32,
}

/// The crowded bars of `plans`: every line of `fewer`, and on the others the neighboring bars
/// with crowded `notes` together.
pub(crate) fn crowded_bars(
    plans: &[SystemPlan],
    fewer: Vec<Range<usize>>,
    notes: &[CrowdedNotes],
) -> Vec<CrowdedBars> {
    let bars: BTreeSet<usize> = notes.iter().map(|own| own.measure.get()).collect();
    let mut found: Vec<CrowdedBars> = Vec::new();
    for plan in plans {
        if fewer.contains(&plan.measures) {
            found.push(CrowdedBars {
                measures: plan.measures.clone(),
                fewer: true,
            });
            continue;
        }
        let mut before = false;
        for bar in plan.measures.clone() {
            let own = bars.contains(&bar);
            let end = bar.saturating_add(1);
            match found.last_mut() {
                Some(last) if own && before => last.measures.end = end,
                _ if own => found.push(CrowdedBars {
                    measures: bar..end,
                    fewer: false,
                }),
                _ => {}
            }
            before = own;
        }
    }
    found
}

/// A line as it was worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrangedLine {
    /// Its bars (indices from 0).
    pub measures: Range<usize>,
    /// Where the section it is counted from starts: the one it follows, not always the last
    /// that started before it.
    pub section: MeasureIndex,
    /// Which line of that section it is, from 0.
    pub line: usize,
    /// It holds a number of bars set for it alone.
    pub by_hand: bool,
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
        // One line cannot follow two rules, and lines set by hand are counted from here.
        let same = before.bars == section.bars
            && before.even_grid == section.even_grid
            && section.hand.is_empty();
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

/// One line: its units, and whether it may stay short.
#[derive(Debug, Clone)]
struct Line {
    units: Vec<Unit>,
    short: bool,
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

/// The lines, those that hold fewer bars than their rule says, and how each line came about.
pub(crate) type Arranged = (Vec<SystemPlan>, Vec<Range<usize>>, Vec<ArrangedLine>);

/// The section whose rules the line starting at `first` follows.
fn followed(sections: &[ArrangedSection], first: usize) -> Option<&ArrangedSection> {
    sections.iter().rev().find(|own| own.first.get() <= first)
}

/// How much room the notes of `measure` get: what `options` say, but the plain room where a line
/// holds a number of bars.
pub(crate) fn spacing_at(
    sections: &[ArrangedSection],
    measure: MeasureIndex,
    options: &LayoutOptions,
) -> NoteSpacing {
    match followed(sections, measure.get()) {
        Some(ArrangedSection { bars: Some(_), .. }) => NoteSpacing::PLAIN,
        _ => options.note_spacing,
    }
}

/// Works the lines out. Every measure is on exactly one, in order.
pub(crate) fn arrange(all: &Arrangement<'_>) -> Arranged {
    let count = all.drawn.len();
    let starts = line_starts(all.sections, all.pages, count);
    // The same on every line, so that the bar lines of the whole song stand below each other.
    let margin = all.prefixes.iter().copied().fold(0.0, f32::max);
    let (mut plans, mut fewer) = (Vec::new(), Vec::new());
    let mut told: Vec<ArrangedLine> = Vec::new();
    let mut first = 0;
    while first < count {
        let end = (first.saturating_add(1)..count)
            .find(|&index| starts.get(index) == Some(&true))
            .unwrap_or(count);
        let rules = followed(all.sections, first);
        let number = rules
            .and_then(|own| own.bars)
            .map(|bars| usize::from(bars).max(1));
        // The bars left over are those of the section that ends here.
        let ending = all.sections.iter().rev().find(|own| own.first.get() < end);
        let last = ending.map_or(LastLine::Auto, |own| own.last);
        let even = rules.is_some_and(|own| own.even_grid);
        let by_rule = |units: &[Unit], number: Option<usize>, last: LastLine| {
            let (mut plans, mut fewer) = (Vec::new(), Vec::new());
            if even {
                grid(all, units, number, last, margin, &mut plans, &mut fewer);
            } else {
                let mut lines = match number {
                    Some(number) => numbered(all, units, number, last),
                    None => free(all, units, last),
                };
                // A song that has just begun is not pulled over the whole page.
                if let [only] = lines.as_mut_slice()
                    && number.is_none()
                    && last == LastLine::Auto
                    && span(&only.units) == Some(0..count)
                {
                    only.short = true;
                }
                for line in &lines {
                    justified(all, line, &mut plans, &mut fewer);
                }
            }
            (plans, fewer)
        };
        let section = rules.map_or(MeasureIndex::new(0), |own| own.first);
        // After a page break the section's lines are counted on.
        let mut line = match told.last() {
            Some(before) if before.section == section => before.line.saturating_add(1),
            _ => 0,
        };
        let units = units(all, first..end, number);
        let mut left = units.as_slice();
        while !left.is_empty() {
            let mut hand = rules.into_iter().flat_map(|own| &own.hand);
            let next = hand.find(|own| own.0 >= line).copied();
            let (found, squeezed, by_hand) = match next {
                Some((at, bars)) if at == line => {
                    let own = by_hand(all, left, usize::from(bars));
                    let places = own.iter().map(|unit| unit.places).sum();
                    let (plans, fewer) = by_rule(&own, Some(places), LastLine::Stretch);
                    (plans, fewer, true)
                }
                // As many lines by the rules as there are before the next one set by hand.
                next => {
                    let (mut plans, fewer) = by_rule(left, number, last);
                    let count = next.map_or(usize::MAX, |next| next.0.saturating_sub(line));
                    plans.truncate(count);
                    (plans, fewer, false)
                }
            };
            let Some(reached) = found.last().map(|plan| plan.measures.end) else {
                break;
            };
            let kept = squeezed.into_iter();
            fewer.extend(kept.filter(|own| own.start < reached));
            for plan in found {
                told.push(ArrangedLine {
                    measures: plan.measures.clone(),
                    section,
                    line,
                    by_hand,
                });
                line = line.saturating_add(1);
                plans.push(plan);
            }
            let done = left.partition_point(|unit| unit.measures.start < reached);
            left = left.get(done..).unwrap_or_default();
        }
        first = end;
    }
    (plans, fewer, told)
}

/// The units of `units` that a line set to `bars` bars takes: at least one, and no more than
/// can be read. A multi-bar rest counts with all its bars, and a long one shares the line.
fn by_hand(all: &Arrangement<'_>, units: &[Unit], bars: usize) -> Vec<Unit> {
    let first = units.first().map_or(0, |unit| unit.measures.start);
    let end = first.saturating_add(bars);
    let wanted = units.partition_point(|unit| unit.measures.end <= end);
    let fits = |count: &usize| {
        let line = units.get(..*count).unwrap_or_default();
        on_a_line(all, line) >= LEAST_SQUEEZE
    };
    let count = (1..=wanted).rev().find(fits).unwrap_or(1);
    let own = units.iter().take(count).cloned();
    own.map(|unit| Unit {
        alone: false,
        ..unit
    })
    .collect()
}

/// Where runs of rests are cut: at both ends of the lines set by hand, as far as it is known
/// which bars these hold. `runs`: whether a bar belongs to a multi-bar rest without cuts.
pub(crate) fn cuts(sections: &[ArrangedSection], runs: &[bool], starts: &mut [bool]) {
    for section in sections {
        let Some(last) = section.hand.last().map(|own| own.0) else {
            continue;
        };
        let mut at = section.first.get();
        for line in 0..=last {
            let own = section.hand.iter().find(|own| own.0 == line);
            let next = match (own, section.bars) {
                (Some((_, bars)), _) => {
                    if let Some(slot) = starts.get_mut(at) {
                        *slot = true;
                    }
                    let next = at.saturating_add(usize::from(*bars));
                    if let Some(slot) = starts.get_mut(next) {
                        *slot = true;
                    }
                    next
                }
                (None, Some(bars)) => {
                    let next = at.saturating_add(usize::from(bars));
                    // With rests a line holds more bars than its number.
                    let rests = runs.get(at..next.min(runs.len()));
                    if rests.is_none_or(|rests| rests.contains(&true)) {
                        break;
                    }
                    next
                }
                (None, None) => break,
            };
            at = next;
        }
    }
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

/// Whether `left` bars left over join a line of `before`, drawn at `factor` with them.
fn joins(last: LastLine, left: usize, before: usize, factor: f32) -> bool {
    match last {
        LastLine::Auto => left.saturating_mul(2) <= before && factor >= 0.0,
        LastLine::Join => factor >= LEAST_SQUEEZE,
        LastLine::Stretch | LastLine::Short => false,
    }
}

/// The factor `units` have on a line of their own.
fn on_a_line(all: &Arrangement<'_>, units: &[Unit]) -> f32 {
    let first = units.first().map_or(0, |unit| unit.measures.start);
    planned(all, units).whole_on(room(all, first))
}

/// Lines of as many bars as fit. A few left over join the line before them, or else share its
/// bars evenly.
fn free(all: &Arrangement<'_>, units: &[Unit], last: LastLine) -> Vec<Line> {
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
        if let [.., before, left] = found.as_mut_slice() {
            let both = [before.as_slice(), left.as_slice()].concat();
            if joins(last, left.len(), before.len(), on_a_line(all, &both)) {
                *before = both;
                let _ = found.pop();
            } else if last == LastLine::Auto && left.len().saturating_mul(2) <= before.len() {
                let (above, below) = both.split_at(evenly(all, &both, before.len()));
                (*before, *left) = (above.to_vec(), below.to_vec());
            }
        }
        let count = found.len();
        lines.extend(found.into_iter().enumerate().map(|(at, units)| Line {
            units,
            short: last == LastLine::Short && at.saturating_add(1) == count,
            fewer: false,
        }));
    }
    lines
}

/// Where to part `units` into two lines about equally full; `most` fit on the first.
fn evenly(all: &Arrangement<'_>, units: &[Unit], most: usize) -> usize {
    let uneven = |at: usize| {
        let (above, below) = units.split_at(at);
        let first = below.first().map_or(0, |unit| unit.measures.start);
        let fits = planned_narrowest(all, below) <= room(all, first);
        let widths = planned(all, above).natural() - planned(all, below).natural();
        if fits { widths.abs() } else { f32::INFINITY }
    };
    (1..=most.min(units.len()))
        .rev()
        .min_by(|a, b| uneven(*a).total_cmp(&uneven(*b)))
        .unwrap_or(most)
}

fn planned_narrowest(all: &Arrangement<'_>, units: &[Unit]) -> f32 {
    let bars = units.iter().flat_map(|unit| unit.measures.clone());
    bars.filter_map(|index| all.planned.get(index))
        .map(MeasureWidth::narrowest)
        .sum()
}

/// How many of `units` a line of `number` bars takes, at least one, how many places the last
/// of them gets, and how many are left. A rest is content with half its places when no more
/// are left.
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

/// Lines of `number` bars each, but around long rests and at the section's end.
fn numbered(all: &Arrangement<'_>, units: &[Unit], number: usize, last: LastLine) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for mut units in stretches(units) {
        let mut before: Option<usize> = None;
        while !units.is_empty() {
            let (wanted, _, left) = taken(units, number);
            // Only when nothing could be read any more.
            let fits = |bars: &usize| {
                let line = units.get(..*bars).unwrap_or_default();
                on_a_line(all, line) >= LEAST_SQUEEZE
            };
            let bars = (1..=wanted).rev().find(fits).unwrap_or(1);
            let (line, rest) = units.split_at_checked(bars).unwrap_or((units, &[]));
            units = rest;
            // With all its bars it is a whole line, also at the end of a section.
            let over = units.is_empty() && left > 0;
            if over && let Some(before) = before.and_then(|at| lines.get_mut(at)) {
                let both = [before.units.as_slice(), line].concat();
                let places = number.saturating_sub(left);
                if joins(last, places, number, on_a_line(all, &both)) {
                    before.units = both;
                    continue;
                }
            }
            before = Some(lines.len());
            lines.push(Line {
                units: line.to_vec(),
                short: over && last == LastLine::Short,
                fewer: bars < wanted,
            });
        }
    }
    lines
}

/// Puts `line` on the page, filled to its end unless it may stay short and is mostly empty.
fn justified(
    all: &Arrangement<'_>,
    line: &Line,
    plans: &mut Vec<SystemPlan>,
    fewer: &mut Vec<Range<usize>>,
) {
    let Some(measures) = span(&line.units) else {
        return;
    };
    let width = sum(all.drawn.get(measures.clone()).unwrap_or_default());
    let room = room(all, measures.start);
    let start = all.line_width - room;
    let alone = line.units.iter().any(|unit| unit.alone);
    let short = start + width.natural() < all.line_width * LAST_SYSTEM_STRETCH_FROM;
    let stretch = if line.short && !alone && short {
        1.0
    } else {
        fill(&width, room)
    };
    if line.fewer {
        fewer.push(measures.clone());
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

/// Lines whose bars are all equally wide, counted from the same place on every line. A line
/// with bars left over has equal bars of its own.
fn grid(
    all: &Arrangement<'_>,
    units: &[Unit],
    number: Option<usize>,
    last: LastLine,
    margin: f32,
    plans: &mut Vec<SystemPlan>,
    fewer: &mut Vec<Range<usize>>,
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
    let (bars, fits_fewer) = match number {
        Some(number) => {
            let bars = most(number, LEAST_SQUEEZE);
            (bars, bars < number)
        }
        // As many as the bars need on average, and no bar crowded.
        None => (most(usual_count(all, units, across), 0.0), false),
    };
    for mut units in stretches(units) {
        // Each line's units with their places, and the places the line is divided into.
        let mut lines: Vec<(Vec<(&Unit, usize)>, usize)> = Vec::new();
        while !units.is_empty() {
            let (count, last_places, left) = taken(units, bars);
            let (line, rest) = units.split_at_checked(count).unwrap_or((units, &[]));
            units = rest;
            let mut line: Vec<(&Unit, usize)> = line
                .iter()
                .map(|unit| {
                    let places = if unit.alone { bars } else { unit.places };
                    (unit, places.min(bars))
                })
                .collect();
            if let Some((unit, places)) = line.last_mut()
                && !unit.alone
            {
                *places = last_places;
            }
            let own: usize = line.iter().map(|(_, places)| places).sum();
            if units.is_empty() && left > 0 && own < bars {
                if let Some((before, divided)) = lines.last_mut() {
                    let both = divided.saturating_add(own);
                    let factor = before
                        .iter()
                        .chain(&line)
                        .map(|(unit, places)| {
                            let width = planned(all, std::slice::from_ref(unit));
                            fill(&width, across / both as f32 * *places as f32)
                        })
                        .fold(f32::INFINITY, f32::min);
                    if joins(last, own, bars, factor) {
                        before.extend(line);
                        *divided = both;
                        continue;
                    }
                }
                let divided = if last == LastLine::Short { bars } else { own };
                lines.push((line, divided.max(1)));
            } else {
                lines.push((line, bars));
            }
        }
        for (line, divided) in lines {
            let (Some((start, _)), Some((end, _))) = (line.first(), line.last()) else {
                continue;
            };
            let measures = start.measures.start..end.measures.end;
            let cell = across / divided as f32;
            // What the line starts with may take less than the widest of the song; its first
            // bar gets the difference. The indent is taken off it.
            let before = room(all, measures.start) - across;
            let mut each = Vec::with_capacity(measures.len());
            for (at, (unit, places)) in line.iter().enumerate() {
                let extra = if at == 0 { before } else { 0.0 };
                let width = sum(all.drawn.get(unit.measures.clone()).unwrap_or_default());
                let stretch = fill(&width, cell * *places as f32 + extra);
                each.extend(unit.measures.clone().map(|_| stretch));
            }
            if fits_fewer {
                fewer.push(measures.clone());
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
