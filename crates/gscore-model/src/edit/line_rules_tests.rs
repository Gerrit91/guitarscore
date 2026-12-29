//! The layout arranger's rules: set, kept with their sections, undone.

use gscore_gp::{LineBars, LineRules, SectionStart};

use crate::testing::{GUITAR_6, song};
use crate::{MeasureIndex, Song, TrackColor};

fn sections() -> Song {
    let mut song = song(&[GUITAR_6], 12).unwrap();
    for (bar, title) in [(2, "Verse"), (8, "Solo")] {
        let _ = song
            .set_section(MeasureIndex::new(bar), title, TrackColor::new(0x80))
            .unwrap();
    }
    song
}

#[test]
fn a_section_follows_the_song_but_for_its_own_rules() {
    let mut song = sections();
    let before = song.clone();
    assert!(song.arranged_sections().is_empty());
    let own = LineRules {
        bars: Some(LineBars::Number(3)),
        ..LineRules::default()
    };
    // The first section's rules arrange the whole song.
    let first = song
        .set_section_line_rules(MeasureIndex::new(8), own)
        .unwrap();
    let rules = LineRules {
        bars: Some(LineBars::Number(4)),
        even_grid: Some(true),
        start: None,
    };
    let second = song.set_line_rules(Some(rules)).unwrap();
    let found: Vec<_> = song
        .arranged_sections()
        .iter()
        .map(|own| (own.first.get(), own.bars, own.even_grid, own.start))
        .collect();
    let flows = SectionStart::FlowsOn;
    assert_eq!(
        found,
        [
            (0, Some(4), true, flows),
            (2, Some(4), true, flows),
            (8, Some(3), true, flows)
        ]
    );
    song.revert(&second).unwrap();
    assert_eq!(song.arranged_sections()[1].start, SectionStart::Line);
    song.revert(&first).unwrap();
    assert_eq!(song.line_rules(), None);
    assert_eq!(song.inner(), before.inner());
}

#[test]
fn rules_go_along_with_their_section() {
    let mut song = sections();
    let own = LineRules {
        bars: Some(LineBars::Number(3)),
        ..LineRules::default()
    };
    let solo = MeasureIndex::new(8);
    let _ = song.set_section_line_rules(solo, own).unwrap();
    // Renamed it keeps them, and a bar put in before it moves them along.
    let _ = song
        .set_section(solo, "Guitar solo", TrackColor::new(1))
        .unwrap();
    assert_eq!(song.section_line_rules(solo), Some(own));
    let inserted = song.insert_measure(MeasureIndex::new(3)).unwrap();
    assert_eq!(song.section_line_rules(MeasureIndex::new(9)), Some(own));
    song.revert(&inserted).unwrap();
    // Without the section there are none; its undo brings them back.
    let gone = song.set_section(solo, "", TrackColor::new(1)).unwrap();
    assert_eq!(song.section_line_rules(solo), None);
    song.revert(&gone).unwrap();
    assert_eq!(song.section_line_rules(solo), Some(own));
}

#[test]
fn rules_out_of_range_or_without_a_section_are_refused() {
    let mut song = sections();
    let before = song.clone();
    for bars in [0, 33] {
        let rules = LineRules {
            bars: Some(LineBars::Number(bars)),
            ..LineRules::default()
        };
        assert!(song.set_line_rules(Some(rules)).is_err());
        assert!(
            song.set_section_line_rules(MeasureIndex::new(2), rules)
                .is_err()
        );
    }
    for bar in [3, 99] {
        let rules = LineRules::default();
        assert!(
            song.set_section_line_rules(MeasureIndex::new(bar), rules)
                .is_err()
        );
    }
    assert_eq!(song.inner(), before.inner());
}
