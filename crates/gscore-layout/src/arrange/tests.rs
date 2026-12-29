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
        last: LastLine::Auto,
        hand: Vec::new(),
    }
}

type Found = Arranged;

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

/// Four bars per line with what becomes of the leftover.
fn four(even_grid: bool, last: LastLine, widths: &[f32]) -> Found {
    let rules = ArrangedSection {
        last,
        ..section(0, Some(4), even_grid, NEW)
    };
    lines(&[rules], widths, &[])
}

#[test]
fn up_to_half_a_line_left_over_joins_the_line_before() {
    for even in [false, true] {
        for (bars, expected) in [
            (4, vec![4]),
            (8, vec![4, 8]),
            (9, vec![4, 9]),
            (10, vec![4, 10]),
            (11, vec![4, 8, 11]),
            (3, vec![3]),
        ] {
            let found = four(even, LastLine::Auto, &vec![10.0; bars]);
            assert_eq!(ends(&found), expected, "even {even}");
            assert!(found.1.is_empty());
            // Every line is filled.
            for plan in &found.0 {
                let factor = 10.0 / plan.measures.len() as f32;
                assert!((plan.stretch - factor).abs() < 1e-4, "{plan:?}");
            }
        }
        // The notes of five bars of 48 need 120: filled lines of four and one.
        let found = four(even, LastLine::Auto, &[48.0; 9]);
        assert_eq!(ends(&found), [4, 8, 9]);
        assert!((found.0[2].stretch - 100.0 / 48.0).abs() < 1e-4);
    }
}

#[test]
fn the_last_line_can_be_chosen() {
    for even in [false, true] {
        let ends_of = |last, width| ends(&four(even, last, &[width; 9]));
        assert_eq!(ends_of(LastLine::Stretch, 10.0), [4, 8, 9]);
        assert_eq!(ends_of(LastLine::Short, 10.0), [4, 8, 9]);
        assert_eq!(ends_of(LastLine::Join, 48.0), [4, 9]);
        let short = four(even, LastLine::Short, &[10.0; 9]);
        let kept = if even { 2.5 } else { 1.0 };
        assert!((short.0[2].stretch - kept).abs() < 1e-4);
        // Even where its notes are squeezed.
        let squeezed = four(even, LastLine::Join, &[48.0; 9]);
        assert!(squeezed.0[1].stretch < 0.0);
        assert_eq!(ends(&four(even, LastLine::Join, &[10.0; 11])), [4, 11]);
    }
}

#[test]
fn automatic_lines_leave_no_single_bar() {
    // Five fit, squeezed a little; the eleventh bar joins the second line.
    let found = lines(&[section(0, None, false, NEW)], &[25.0; 7], &[]);
    let sizes = ends(&found);
    assert!(
        found.0.iter().all(|plan| plan.measures.len() >= 2),
        "{sizes:?}"
    );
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
    assert_eq!(ends(&found), [6, 9, 13, 16]);
}

#[test]
fn crowded_lines_are_kept() {
    // Four bars of 60 whose notes need 30 each: 120 on 100.
    let found = lines(&[section(0, Some(4), false, NEW)], &[60.0; 4], &[]);
    assert_eq!(ends(&found), [4]);
    assert!((found.0[0].stretch + 20.0 / 120.0).abs() < 1e-5);
    assert!(found.1.is_empty());
    // Nothing could be read: fewer bars, and it says so.
    let found = lines(&[section(0, Some(32), false, NEW)], &[60.0; 32], &[]);
    assert!(ends(&found).len() > 1);
    assert!(!found.1.is_empty());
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
    assert_eq!(ends(&found), [2, 18, 24]);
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
            // The two left over would be crowded above, and halve their line.
            let expected = if at < 4 { 25.0 } else { 50.0 };
            assert!((wide - expected).abs() < 1e-4, "bar {at}: {wide}");
        }
    }
    // Only the bar that is too dense for its place is squeezed.
    let found = lines(
        &[section(0, Some(4), true, FLOWS)],
        &[10.0, 60.0, 10.0, 10.0],
        &[],
    );
    let squeezed = found.0[0].each.iter().map(|factor| *factor < 0.0);
    assert_eq!(squeezed.collect::<Vec<_>>(), [false, true, false, false]);
}

#[test]
fn crowded_bars_are_named_by_line() {
    let notes = |bar| CrowdedNotes {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(bar),
        left: 0.0,
        right: 1.0,
    };
    let plan = |measures| SystemPlan {
        measures,
        stretch: 1.0,
        each: Vec::new(),
    };
    let plans = [plan(0..4), plan(4..8), plan(8..12)];
    // Neighbors together, but not over a line's end; a line with fewer bars is whole.
    let fewer = std::iter::once(8..12).collect();
    let found = crowded_bars(&plans, fewer, &[1, 3, 4, 5, 5, 9].map(notes));
    let named = |measures, fewer| CrowdedBars { measures, fewer };
    assert_eq!(
        found,
        [
            named(1..2, false),
            named(3..4, false),
            named(4..6, false),
            named(8..12, true),
        ]
    );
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

/// The bars of each line, those set by hand negative, and which line of its section each is.
fn told(found: &Found) -> Vec<(i32, usize)> {
    let lines = found.2.iter().map(|line| {
        let bars = i32::try_from(line.measures.len()).unwrap_or(0);
        (if line.by_hand { -bars } else { bars }, line.line)
    });
    lines.collect()
}

#[test]
fn a_line_set_by_hand_keeps_its_bars_and_the_others_follow_the_rules() {
    let hand = |even: bool, bars: Option<u8>, hand: Vec<(usize, u8)>| {
        let first = ArrangedSection {
            hand,
            ..section(0, bars, even, SectionStart::Line)
        };
        let sections = [first, section(12, Some(4), even, SectionStart::Line)];
        lines(&sections, &[20.0; 16], &[])
    };
    for even in [false, true] {
        // Counted again after it, and the section after them does not change.
        let found = hand(even, Some(4), vec![(1, 5)]);
        assert_eq!(told(&found), [(4, 0), (-5, 1), (3, 2), (4, 0)]);
        assert_eq!(ends(&found), [4, 9, 12, 16]);
        let found = hand(even, Some(4), vec![(0, 3), (1, 2)]);
        assert_eq!(told(&found), [(-3, 0), (-2, 1), (4, 2), (3, 3), (4, 0)]);
        // Lines there are none of are left out, and more bars than there are.
        let found = hand(even, Some(4), vec![(2, 9), (7, 2)]);
        assert_eq!(told(&found), [(4, 0), (4, 1), (-4, 2), (4, 0)]);
    }
    let found = hand(false, None, vec![(1, 2)]);
    assert_eq!(told(&found)[1], (-2, 1));
}

#[test]
fn a_line_set_by_hand_holds_a_rest_with_all_its_bars() {
    let own = ArrangedSection {
        hand: vec![(0, 5)],
        ..section(0, Some(4), false, SectionStart::Line)
    };
    let found = lines(&[own], &[10.0; 9], &[(1, 4)]);
    assert_eq!(told(&found), [(-5, 0), (4, 1)]);
}
