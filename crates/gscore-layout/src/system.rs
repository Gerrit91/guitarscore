//! Systems: breaking the measures into lines and justifying each line to the page width.

use std::ops::Range;

/// Below this fill ratio the last system keeps its natural width instead of being stretched
/// to the full line.
const LAST_SYSTEM_STRETCH_FROM: f32 = 0.75;
/// How far a line may squeeze its measures to take one more: the room each column has
/// beyond what its notes need shrinks to this share at most (Guitar Pro squeezes lines
/// too, rather than leaving a bar alone on the next).
const MIN_SQUEEZE: f32 = 0.6;

/// The widths of one measure, as line breaking sees them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MeasureWidth {
    /// Width that never stretches.
    pub(crate) fixed: f32,
    /// Width that stretches when the system is justified.
    pub(crate) stretchable: f32,
    /// The least the stretchable width can be squeezed to (what its notes need).
    pub(crate) floor: f32,
    /// The least it takes alone on a page's line that is too short for it, or on a line that
    /// takes a kept measure. The same as the floor, but for several tracks, whose lines are
    /// not squeezed to take one more measure.
    pub(crate) tightest: f32,
}

impl MeasureWidth {
    fn natural(&self) -> f32 {
        self.fixed + self.stretchable
    }

    /// The room beyond the floor, which a squeezed line shrinks.
    fn squeezable(&self) -> f32 {
        (self.stretchable - self.floor.clamp(0.0, self.stretchable.max(0.0))).max(0.0)
    }

    /// The factor that keeps it within `room`: when even its floor is too wide, below 0,
    /// which closes up the notes beyond what they need (crowded is better than cut off).
    fn whole_on(&self, room: f32) -> f32 {
        let excess = self.natural() - room;
        let beyond = self.stretchable - self.tightest;
        let factor = if excess <= beyond {
            1.0 - excess / beyond
        } else {
            -(excess - beyond) / self.tightest
        };
        if factor.is_finite() {
            factor.clamp(-1.0, 1.0)
        } else {
            1.0
        }
    }

    /// The width without any room beyond what its notes need.
    fn crowded(&self) -> f32 {
        self.fixed + self.tightest.min(self.stretchable)
    }

    /// The width squeezed as far as a line may.
    fn narrowest(&self) -> f32 {
        self.natural() - self.squeezable() * (1.0 - MIN_SQUEEZE)
    }
}

/// One line of measures and how much its measures stretch.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SystemPlan {
    /// The measures on this line (indices into the measure list).
    pub(crate) measures: Range<usize>,
    /// Factor for the stretchable widths: above 1 a justified line, below 1 a squeezed one
    /// (only the room beyond each column's floor shrinks, by this factor; below 0 the
    /// floors do, see [`MeasureWidth::whole_on`]).
    pub(crate) stretch: f32,
}

/// Where lines must or may break, besides the width.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Breaks<'a> {
    /// `forced[i]`: measure `i` starts a new line (a line or page break).
    pub(crate) forced: &'a [bool],
    /// `glued[i]`: measure `i` stays on the line of the measure before it, whatever
    /// `forced` says, and does not count towards `max_measures` (a bar folded into a
    /// multi-bar rest).
    pub(crate) glued: &'a [bool],
    /// `kept[i]`: measure `i` stays on the line of the measure before it, which is squeezed
    /// to what its notes need; when even that is too wide, the measure before (and those it
    /// is kept with) comes down to it. Also past `max_measures`, but not past `forced`.
    pub(crate) kept: &'a [bool],
    /// At most this many measures on a line.
    pub(crate) max_measures: Option<usize>,
    /// Put every measure on one line, however wide it gets.
    pub(crate) single_line: bool,
    /// On pages, where nothing may run past the margin.
    pub(crate) whole: bool,
}

/// Breaks measures into systems of at most `line_width`, each starting with the prefix of
/// the measure that starts it (clef, and maybe a key signature), and before every forced
/// break and after `max_measures`. A measure wider than a line gets a line of its own. Every
/// system but the last is stretched to the full width; the last only if it is already mostly
/// full.
pub(crate) fn break_systems(
    widths: &[MeasureWidth],
    line_width: f32,
    prefixes: &[f32],
    breaks: Breaks<'_>,
) -> Vec<SystemPlan> {
    let prefix_at = |index: usize| prefixes.get(index).copied().unwrap_or_default();
    let is = |list: &[bool], index: usize| list.get(index).copied().unwrap_or(false);
    if breaks.single_line && !widths.is_empty() {
        return vec![SystemPlan {
            measures: 0..widths.len(),
            stretch: 1.0,
        }];
    }
    let mut plans = Vec::new();
    let mut start = 0;
    // The line so far squeezed as far as it may.
    let mut used = prefix_at(0);
    // The measures on the line so far that count towards `max_measures`.
    let mut counted = 0_usize;
    for (index, width) in widths.iter().enumerate() {
        if is(breaks.glued, index) {
            used += width.narrowest();
            continue;
        }
        let forced = is(breaks.forced, index);
        let full = breaks.max_measures.is_some_and(|max| counted >= max.max(1));
        if index > start && (forced || full || used + width.narrowest() > line_width) {
            let kept = !forced && is(breaks.kept, index);
            let fits = |from: usize| {
                let line = widths.get(from..=index).unwrap_or_default();
                let crowded: f32 = line.iter().map(MeasureWidth::crowded).sum();
                prefix_at(from) + crowded <= line_width
            };
            if !kept || !fits(start) {
                // Where the measures kept together with this one begin.
                let together = (start..=index)
                    .rev()
                    .find(|&at| !is(breaks.kept, at) && !is(breaks.glued, at))
                    .filter(|&first| kept && first > start && fits(first));
                let next = together.unwrap_or(index);
                plans.push(start..next);
                start = next;
                let moved = widths.get(start..index).unwrap_or_default();
                used = prefix_at(start) + moved.iter().map(MeasureWidth::narrowest).sum::<f32>();
                counted = (start..index).filter(|&at| !is(breaks.glued, at)).count();
            }
        }
        used += width.narrowest();
        counted = counted.saturating_add(1);
    }
    if start < widths.len() {
        plans.push(start..widths.len());
    }

    let count = plans.len();
    plans
        .into_iter()
        .enumerate()
        .map(|(number, measures)| {
            let line: &[MeasureWidth] = widths.get(measures.clone()).unwrap_or_default();
            let prefix = prefix_at(measures.start);
            let fixed: f32 = prefix + line.iter().map(|w| w.fixed).sum::<f32>();
            let stretchable: f32 = line.iter().map(|w| w.stretchable).sum();
            let squeezable: f32 = line.iter().map(MeasureWidth::squeezable).sum();
            let natural = fixed + stretchable;
            let is_last = number.saturating_add(1) == count;
            let stretch = if natural > line_width {
                // A measure too wide for a page would be cut off: its notes close up.
                match line {
                    [alone] if breaks.whole => alone.whole_on(line_width - prefix),
                    // A kept measure is on the line although it would not have come here.
                    _ if measures.clone().skip(1).any(|at| is(breaks.kept, at)) => {
                        let room = line.iter().map(|w| (w.stretchable - w.tightest).max(0.0));
                        squeeze(natural - line_width, room.sum(), 0.0)
                    }
                    _ => squeeze(natural - line_width, squeezable, MIN_SQUEEZE),
                }
            } else if is_last && natural < line_width * LAST_SYSTEM_STRETCH_FROM {
                1.0
            } else {
                justify(line_width - fixed, stretchable)
            };
            SystemPlan { measures, stretch }
        })
        .collect()
}

/// The factor that makes `stretchable` fill `room`; never below 1 (an overfull line keeps
/// its natural width) and 1 for nonsense input.
fn justify(room: f32, stretchable: f32) -> f32 {
    let factor = room / stretchable;
    if factor.is_finite() && factor > 1.0 {
        factor
    } else {
        1.0
    }
}

/// The factor that takes `excess` off a line whose columns have `squeezable` room beyond
/// their floors; never below `least` (a measure wider than the line stays
/// overfull) and 1 for nonsense input.
fn squeeze(excess: f32, squeezable: f32, least: f32) -> f32 {
    let factor = 1.0 - excess / squeezable;
    if factor.is_finite() {
        factor.clamp(least, 1.0)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constant system-start width for the tests.
    const PREFIX: [f32; 64] = [2.0; 64];

    fn w(fixed: f32, stretchable: f32) -> MeasureWidth {
        // No room to squeeze: what the notes need is all of it.
        MeasureWidth {
            fixed,
            stretchable,
            floor: stretchable,
            tightest: stretchable,
        }
    }

    #[test]
    fn a_line_squeezes_to_take_one_more_measure() {
        // Three measures of 1 + 12 (floor 6) on a 36 line: 39 natural, 3 too wide; 18 of
        // room beyond the floors, so a factor of 1 - 3/18.
        let roomy = MeasureWidth {
            fixed: 1.0,
            stretchable: 12.0,
            floor: 6.0,
            tightest: 6.0,
        };
        let plans = break_systems(&[roomy; 4], 36.0, &[0.0; 4], Breaks::default());
        assert_eq!(ranges(&plans), vec![0..3, 3..4]);
        assert!((plans[0].stretch - (1.0 - 3.0 / 18.0)).abs() < 1e-5);
        // Never below the floors' share: a fourth one would need more.
        let tight = break_systems(&[roomy; 4], 30.0, &[0.0; 4], Breaks::default());
        assert_eq!(ranges(&tight)[0], 0..2);
        assert_eq!(squeeze(100.0, 1.0, MIN_SQUEEZE), MIN_SQUEEZE);
        assert_eq!(squeeze(1.0, 0.0, MIN_SQUEEZE), 1.0);
        assert_eq!(squeeze(f32::NAN, 1.0, MIN_SQUEEZE), 1.0);
    }

    #[test]
    fn a_kept_measure_squeezes_its_line_or_takes_the_one_before_along() {
        // As above, three fit on a line of 36 and the fourth would need more than 60 % of
        // the room; without any room they are 7 each.
        let roomy = MeasureWidth {
            fixed: 1.0,
            stretchable: 12.0,
            floor: 6.0,
            tightest: 6.0,
        };
        let lines = |line: f32, kept: &[bool], forced: &[bool], max: Option<usize>| {
            let breaks = Breaks {
                kept,
                forced,
                max_measures: max,
                ..Breaks::default()
            };
            break_systems(&[roomy; 5], line, &[0.0; 5], breaks)
        };
        let fourth = [false, false, false, true, false];
        let plans = lines(36.0, &fourth, &[], None);
        assert_eq!(ranges(&plans), vec![0..4, 4..5]);
        // 52 natural, 16 too wide, 24 of room.
        assert!((plans[0].stretch - (1.0 - 16.0 / 24.0)).abs() < 1e-5);
        // Four need 28: on 27 the third comes down to the fourth.
        assert_eq!(
            ranges(&lines(27.0, &fourth, &[], None)),
            vec![0..2, 2..4, 4..5]
        );
        // Past the bars per line, but not past a break.
        assert_eq!(
            ranges(&lines(200.0, &fourth, &[], Some(3))),
            vec![0..4, 4..5]
        );
        assert_eq!(
            ranges(&lines(200.0, &fourth, &fourth, None)),
            vec![0..3, 3..5]
        );
        // All kept: lines as full as can be, none lost, none empty.
        assert_eq!(
            ranges(&lines(15.0, &[true; 5], &[], None)),
            vec![0..2, 2..4, 4..5]
        );
        assert_eq!(ranges(&lines(3.0, &[true; 5], &[], None)).len(), 5);
    }

    #[test]
    fn a_measure_too_wide_for_a_page_closes_up() {
        let wide = MeasureWidth {
            fixed: 1.0,
            stretchable: 40.0,
            floor: 40.0,
            tightest: 10.0,
        };
        let on = |whole, line| {
            let breaks = Breaks {
                whole,
                ..Breaks::default()
            };
            break_systems(&[wide], line, &[0.0], breaks)[0].stretch
        };
        // 20 too wide, of 30 of room.
        assert!((on(true, 21.0) - 1.0 / 3.0).abs() < 1e-5);
        // Even the floor of 10 has only 5.
        assert!((on(true, 6.0) + 0.5).abs() < 1e-5);
        assert_eq!(on(false, 21.0), 1.0);
    }

    #[test]
    fn measures_fill_lines_greedily() {
        let widths = [w(1.0, 9.0); 5];
        let plans = break_systems(&widths, 40.0, &PREFIX, Breaks::default());
        let ranges: Vec<_> = plans.iter().map(|p| p.measures.clone()).collect();
        assert_eq!(ranges, [0..3, 3..5]);
        // 2 + 3 * 1 fixed and 27 stretchable, stretched to fill 40.
        assert!((plans[0].stretch - (40.0 - 5.0) / 27.0).abs() < 1e-5);
        // The last line is 2 + 20 = 22 of 40 (55%): natural width.
        assert_eq!(plans[1].stretch, 1.0);
    }

    #[test]
    fn a_mostly_full_last_line_is_justified() {
        let plans = break_systems(&[w(1.0, 25.0)], 32.0, &PREFIX, Breaks::default());
        assert!(plans[0].stretch > 1.0);
    }

    #[test]
    fn a_measure_wider_than_the_line_gets_its_own_line() {
        let plans = break_systems(
            &[w(1.0, 5.0), w(1.0, 100.0), w(1.0, 5.0)],
            32.0,
            &PREFIX,
            Breaks::default(),
        );
        let ranges: Vec<_> = plans.iter().map(|p| p.measures.clone()).collect();
        assert_eq!(ranges, [0..1, 1..2, 2..3]);
        assert_eq!(plans[1].stretch, 1.0, "overfull lines are not squeezed");
    }

    fn ranges(plans: &[SystemPlan]) -> Vec<Range<usize>> {
        plans.iter().map(|p| p.measures.clone()).collect()
    }

    /// Bars folded into a multi-bar rest stay on their rest's line, whatever is forced,
    /// and do not count towards the bar limit.
    #[test]
    fn glued_bars_stay_on_their_line_and_are_not_counted() {
        let mut widths = [w(1.0, 4.0); 8];
        for width in widths.iter_mut().skip(2).take(4) {
            *width = w(0.0, 0.0);
        }
        let glued = [false, false, true, true, true, true, false, false];
        let forced = [false, false, false, true, false, false, false, false];
        let breaks = Breaks {
            forced: &forced,
            glued: &glued,
            max_measures: Some(3),
            ..Breaks::default()
        };
        assert_eq!(
            ranges(&break_systems(&widths, 32.0, &PREFIX, breaks)),
            [0..7, 7..8]
        );
    }

    #[test]
    fn forced_breaks_and_a_bar_limit_start_new_lines() {
        let widths = [w(1.0, 4.0); 8];
        // Room for 6 measures a line by width.
        let free = break_systems(&widths, 32.0, &PREFIX, Breaks::default());
        assert_eq!(ranges(&free), [0..6, 6..8]);
        let forced = [false, false, true, false, false, false, false, true];
        let breaks = Breaks {
            forced: &forced,
            max_measures: None,
            ..Breaks::default()
        };
        assert_eq!(
            ranges(&break_systems(&widths, 32.0, &PREFIX, breaks)),
            [0..2, 2..7, 7..8]
        );
        let limited = Breaks {
            forced: &forced,
            max_measures: Some(3),
            ..Breaks::default()
        };
        assert_eq!(
            ranges(&break_systems(&widths, 32.0, &PREFIX, limited)),
            [0..2, 2..5, 5..7, 7..8]
        );
        // A break on the first measure changes nothing; a limit of 0 means one a line.
        let first = [true];
        let odd = Breaks {
            forced: &first,
            max_measures: Some(0),
            ..Breaks::default()
        };
        assert_eq!(
            ranges(&break_systems(&widths[..3], 32.0, &PREFIX, odd)),
            [0..1, 1..2, 2..3]
        );
    }

    #[test]
    fn nothing_to_break_gives_no_systems() {
        assert!(break_systems(&[], 32.0, &PREFIX, Breaks::default()).is_empty());
        assert_eq!(justify(10.0, 0.0), 1.0);
        assert_eq!(justify(f32::NAN, 1.0), 1.0);
    }
}
