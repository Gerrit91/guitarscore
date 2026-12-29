//! The lines a file was saved with (Guitar Pro keeps the bars of every line), and taking them
//! over into the layout arranger's rules.

use std::collections::BTreeMap;
use std::ops::Range;

use gscore_gp::{LastLine, LineBars, LineRules, SectionStart};

use super::Change;
use crate::error::ModelError;
use crate::page::MAX_BARS_PER_SYSTEM;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;
use crate::{LineScope, SystemBreak};

/// The bars Guitar Pro 7 puts on every line of a new song, whether they fit or not: of one
/// track, and of all together.
const UNTOUCHED: (usize, usize) = (3, 4);

/// Without a number of bars per line, more bars than this between two line breaks are not
/// taken for one line: the program that wrote the file has parted them as they fit.
const LONGEST_LINE: usize = 8;

impl Song {
    /// The bars of every line as the file has them for `scope`; `None` if it does not say, as
    /// for a score view.
    pub fn file_lines(&self, scope: LineScope) -> Option<Vec<Range<usize>>> {
        let count = self.measure_count();
        let (breaks, most): (Vec<bool>, Option<u8>) = match scope {
            LineScope::View(_) => return None,
            LineScope::Song => (
                self.score_line_breaks(),
                self.tracks().filter_map(|own| own.bars_per_system()).min(),
            ),
            LineScope::Track(track) => {
                let track = self.track(track)?;
                let breaks = track.measures().map(|own| own.system_break());
                (
                    breaks.map(|own| own != SystemBreak::None).collect(),
                    track.bars_per_system(),
                )
            }
        };
        let most = most.map(|bars| usize::from(bars).max(1));
        let broken = breaks.iter().skip(1).any(|on| *on);
        if !broken && most.is_none() {
            return None;
        }
        let mut lines: Vec<Range<usize>> = Vec::new();
        for index in 0..count {
            let new = breaks.get(index) == Some(&true);
            let full = |line: &Range<usize>| most.is_some_and(|most| line.len() >= most);
            match lines.last_mut() {
                Some(line) if !new && !full(line) => line.end = index.saturating_add(1),
                _ => lines.push(index..index.saturating_add(1)),
            }
        }
        let known = |line: &Range<usize>| most.is_some() || line.len() <= LONGEST_LINE;
        lines.iter().all(known).then_some(lines)
    }

    /// [`Song::file_lines`], if somebody or some program chose them: `None` for those Guitar
    /// Pro gives every new song.
    pub fn chosen_file_lines(&self, scope: LineScope) -> Option<Vec<Range<usize>>> {
        let lines = self.file_lines(scope)?;
        let usual = match scope {
            LineScope::Track(_) => UNTOUCHED.0,
            _ => UNTOUCHED.1,
        };
        let (last, others) = lines.split_last()?;
        let untouched = others.iter().all(|line| line.len() == usual) && last.len() <= usual;
        (!untouched).then_some(lines)
    }

    /// Whether every shown staff of `scope` rests in the bar.
    fn rests_in(&self, scope: LineScope, bar: usize) -> bool {
        let at = MeasureIndex::new(bar);
        let silent = |track: TrackIndex| {
            self.track(track).is_none_or(|track| {
                (0..track.staff_count()).all(|staff| {
                    let staff = self.staff(track.index(), crate::StaffIndex::new(staff));
                    let bar = staff.and_then(|staff| staff.measure(at));
                    bar.is_none_or(|bar| {
                        bar.voices()
                            .all(|voice| voice.beats().all(|beat| beat.notes().len() == 0))
                    })
                })
            })
        };
        match scope {
            LineScope::Track(track) => silent(track),
            _ => (0..self.track_count()).map(TrackIndex::new).all(silent),
        }
    }

    /// Takes the lines of the file ([`Song::file_lines`]) over into the rules of `scope`, in
    /// place of those it has: each section gets the number of bars most of its lines hold, and
    /// lines with another number get it set for them alone.
    pub fn take_file_lines(&mut self, scope: LineScope) -> Result<Change, ModelError> {
        let lines = self.file_lines(scope).ok_or_else(|| {
            ModelError::Invalid("the file does not say which bars its lines hold".to_owned())
        })?;
        // Two bars' rest and more are drawn as one, so rules would put more on a line.
        let rests: Vec<bool> = (0..self.measure_count())
            .map(|bar| self.rests_in(scope, bar))
            .collect();
        let has_rest = |line: &Range<usize>| {
            let around = line.start.saturating_sub(1)..line.end.saturating_add(1);
            let bars = rests.get(around.start..around.end.min(rests.len()));
            bars.unwrap_or_default()
                .windows(2)
                .any(|two| two.iter().all(|rest| *rest))
        };
        let starts: Vec<usize> = (0..self.measure_count())
            .filter(|&bar| self.section(MeasureIndex::new(bar)).is_some())
            .collect();
        // Sections that start on a line of their own, with their lines. One that starts
        // within a line goes on in the lines of the section before it.
        let mut heads: Vec<(usize, Vec<Range<usize>>)> = Vec::new();
        for line in lines {
            match heads.last_mut() {
                Some((_, own)) if !starts.contains(&line.start) => own.push(line),
                _ => heads.push((line.start, vec![line])),
            }
        }
        let usual = most_common(heads.iter().flat_map(|own| &own.1));
        let number = |bars: usize| {
            let bars = u8::try_from(bars).unwrap_or(MAX_BARS_PER_SYSTEM);
            bars.min(MAX_BARS_PER_SYSTEM)
        };
        let own_bars = |bars: usize| (bars != usual).then(|| LineBars::Number(number(bars)));
        let whole = LineRules {
            bars: Some(LineBars::Number(number(usual))),
            ..LineRules::default()
        };
        let mut changes = vec![self.set_line_rules(scope, Some(whole))?];
        changes.push(self.set_hand_lines(scope, MeasureIndex::new(0), &[])?);
        for (at, (first, lines)) in heads.iter().enumerate() {
            let section = starts.contains(first);
            // The bars before the first section follow the whole song.
            let bars = if section {
                most_common(lines.iter())
            } else {
                usual
            };
            let mut hand = Vec::new();
            let mut last = None;
            for (index, line) in lines.iter().enumerate() {
                let ends = index.saturating_add(1) == lines.len();
                if ends && line.len() < bars && !has_rest(line) && section {
                    // Few bars would join the line before.
                    last = Some(LastLine::Stretch);
                } else if line.len() != bars || has_rest(line) {
                    hand.push((index, number(line.len())));
                }
            }
            let next = heads
                .get(at.saturating_add(1))
                .map_or(usize::MAX, |own| own.0);
            let within = starts.iter().filter(|own| (*first..next).contains(own));
            for &start in within {
                let rules = LineRules {
                    bars: own_bars(bars),
                    start: (start != *first).then_some(SectionStart::FlowsOn),
                    last,
                    even_grid: None,
                    inherit: false,
                };
                let at = MeasureIndex::new(start);
                changes.push(self.set_section_line_rules(scope, at, rules)?);
                changes.push(self.set_hand_lines(scope, at, &[])?);
            }
            if !hand.is_empty() {
                changes.push(self.set_hand_lines(scope, MeasureIndex::new(*first), &hand)?);
            }
        }
        Ok(Change::batch(changes))
    }
}

/// The number of bars most of `lines` hold; the larger one if two are as common.
fn most_common<'a>(lines: impl Iterator<Item = &'a Range<usize>>) -> usize {
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for line in lines {
        let count = counts.entry(line.len()).or_default();
        *count = count.saturating_add(1);
    }
    counts
        .into_iter()
        .max_by_key(|(bars, count)| (*count, *bars))
        .map_or(1, |(bars, _)| bars.max(1))
}
