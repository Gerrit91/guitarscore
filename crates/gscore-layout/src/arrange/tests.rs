#![allow(clippy::arithmetic_side_effects)]

use super::*;
use gscore_model::{MeasureIndex, SectionStart};

const LINE: f32 = 100.0;

/// A bar of `width`, whose notes need half of that.
fn bar(width: f32) -> MeasureWidth {
    MeasureWidth {
        fixed: 0.0,
        stretchable: width,
        floor: width / 2.0,
        tightest: width / 2.0,
    }
}

fn section(
    first: usize,
    bars: Option<u8>,
    even_grid: bool,
    start: SectionStart,
) -> ArrangedSection {
    ArrangedSection {
        first: MeasureIndex::new(first),
        bars,
        even_grid,
        start,
    }
}

type Found = (Vec<SystemPlan>, Vec<CrowdedBars>);

/// The lines of bars `widths`, `rests` as `(first, bars)`.
fn lines(sections: &[ArrangedSection], widths: &[f32], rests: &[(usize, usize)]) -> Found {
    let widths: Vec<MeasureWidth> = widths.iter().copied().map(bar).collect();
    let mut runs = vec![1; widths.len()];
    for &(first, bars) in rests {
        runs[first..first + bars].fill(0);
        runs[first] = bars;
    }
    arrange(&Arrangement {
        sections,
        pages: &[],
        rests: &runs,
        planned: &widths,
        drawn: &widths,
        prefixes: &vec![0.0; widths.len()],
        indent: 0.0,
        line_width: LINE,
    })
}

fn ends(found: &Found) -> Vec<usize> {
    let mut at = 0;
    for plan in &found.0 {
        assert_eq!(plan.measures.start, at, "no bar is lost or shown twice");
        at = plan.measures.end;
    }
    found.0.iter().map(|plan| plan.measures.end).collect()
}

const NEW: SectionStart = SectionStart::Line;
const FLOWS: SectionStart = SectionStart::FlowsOn;

#[test]
fn a_number_is_kept_and_a_leftover_has_its_own_line() {
    let found = lines(&[section(0, Some(4), false, NEW)], &[10.0; 9], &[]);
    assert_eq!(ends(&found), [4, 8, 9]);
    assert_eq!(found.0[0].stretch, 2.5);
    assert_eq!(found.0[2].stretch, 1.0, "the leftover is not stretched");
    assert!(found.1.is_empty());
    // The last line is no leftover when it has all its bars.
    let found = lines(&[section(0, Some(4), false, NEW)], &[10.0; 4], &[]);
    assert_eq!(found.0[0].stretch, 2.5);
}

#[test]
fn automatic_lines_take_a_single_leftover() {
    // Three fit, squeezed a little; the seventh bar joins the second line.
    let found = lines(&[section(0, None, false, NEW)], &[40.0; 7], &[]);
    assert_eq!(ends(&found), [3, 7]);
    assert!(found.0[1].stretch >= 0.0);
    // Not where its notes would be crowded.
    let found = lines(&[section(0, None, false, NEW)], &[110.0; 3], &[]);
    assert_eq!(ends(&found), [1, 2, 3]);
}

#[test]
fn every_section_follows_its_own_rules() {
    let sections = [
        section(0, Some(4), false, NEW),
        section(6, Some(3), false, FLOWS),
        section(12, Some(3), false, FLOWS),
        section(13, Some(3), false, NEW),
    ];
    // Another number starts a line though it should flow on; the same one flows on.
    let found = lines(&sections, &[10.0; 16], &[]);
    assert_eq!(ends(&found), [4, 6, 9, 12, 13, 16]);
}

#[test]
fn crowded_lines_are_kept_and_named() {
    // Four bars of 60 whose notes need 30 each: 120 on 100.
    let found = lines(&[section(0, Some(4), false, NEW)], &[60.0; 4], &[]);
    assert_eq!(ends(&found), [4]);
    assert!((found.0[0].stretch + 20.0 / 120.0).abs() < 1e-5);
    let named = CrowdedBars {
        measures: 0..4,
        fewer: false,
    };
    assert_eq!(found.1, [named]);
    // Nothing could be read: fewer bars, and it says so.
    let found = lines(&[section(0, Some(32), false, NEW)], &[60.0; 32], &[]);
    assert!(ends(&found).len() > 1);
    assert!(found.1[0].fewer);
    assert!(found.0.iter().all(|plan| plan.stretch >= LEAST_SQUEEZE));
}

#[test]
fn a_long_rest_has_its_own_line_and_a_short_one_half_its_places() {
    // 2 bars, 16 bars' rest, 2 bars, 3 bars' rest (two places), 1 bar.
    let mut widths = vec![10.0; 24];
    widths[3..18].fill(0.0);
    widths[21..23].fill(0.0);
    let rests = [(2, 16), (20, 3)];
    let found = lines(&[section(0, Some(4), false, NEW)], &widths, &rests);
    assert_eq!(ends(&found), [2, 18, 23, 24]);
    assert_eq!(found.0[1].stretch, 10.0, "over the whole line");
}

#[test]
fn an_even_grid_has_equal_bars_on_every_line() {
    let widths = [5.0, 40.0, 10.0, 10.0, 20.0, 5.0];
    let found = lines(&[section(0, Some(4), true, FLOWS)], &widths, &[]);
    assert_eq!(ends(&found), [4, 6]);
    for plan in &found.0 {
        for (at, factor) in plan.measures.clone().zip(&plan.each) {
            let own = bar(widths[at]);
            let wide = if *factor >= 1.0 {
                own.stretchable * factor
            } else {
                own.tightest + (own.stretchable - own.tightest) * factor
            };
            assert!((wide - 25.0).abs() < 1e-4, "bar {at}: {wide}");
        }
    }
    // Only the bar that is too dense for its place is named.
    let found = lines(
        &[section(0, Some(4), true, FLOWS)],
        &[10.0, 60.0, 10.0],
        &[],
    );
    assert_eq!(found.1.len(), 1);
    assert_eq!(found.1[0].measures, 1..2);
}

#[test]
fn an_even_grid_counts_its_bars_itself() {
    // 25 on average, but a bar that needs 40 leaves room for two.
    let found = lines(&[section(0, None, true, FLOWS)], &[25.0; 8], &[]);
    assert_eq!(ends(&found), [4, 8]);
    let mut widths = [15.0; 8];
    widths[3] = 80.0;
    let found = lines(&[section(0, None, true, FLOWS)], &widths, &[]);
    assert_eq!(ends(&found), [2, 4, 6, 8]);
    assert!(found.1.is_empty());
}

#[test]
fn odd_input_loses_no_bar() {
    for number in [None, Some(0), Some(1), Some(32)] {
        for even in [false, true] {
            for width in [0.0, 1.0, 1e6, f32::NAN] {
                let sections = [section(0, number, even, FLOWS)];
                let found = lines(&sections, &[width; 11], &[(3, 5)]);
                assert_eq!(ends(&found).last(), Some(&11));
                assert!(ends(&lines(&sections, &[], &[])).is_empty());
            }
        }
    }
}
