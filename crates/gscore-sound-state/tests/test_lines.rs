//! The layout arranger's rules saved with a song: in every format, after bars were put in
//! elsewhere, and merged.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use gscore_io::FileFormat;
use gscore_model::testing::{GUITAR_6, song};
use gscore_model::{LineBars, LineRules, MeasureIndex, SectionStart, Song, TrackColor};
use gscore_sound_state::state::{for_editing, for_saving};
use gscore_sound_state::{MergeChoices, merge_all};

const VERSE: MeasureIndex = MeasureIndex::new(2);
const SOLO: MeasureIndex = MeasureIndex::new(8);

fn number(bars: u8) -> LineRules {
    LineRules {
        bars: Some(LineBars::Number(bars)),
        ..LineRules::default()
    }
}

fn plain() -> Song {
    let mut song = song(&[GUITAR_6], 12).unwrap();
    for (at, name) in [(VERSE, "Verse"), (SOLO, "Solo")] {
        let _ = song.set_section(at, name, TrackColor::new(0x80)).unwrap();
    }
    song
}

fn arranged() -> Song {
    let mut song = plain();
    let whole = LineRules {
        even_grid: Some(true),
        ..number(4)
    };
    let solo = LineRules {
        start: Some(SectionStart::Page),
        ..number(3)
    };
    let _ = song.set_line_rules(Some(whole)).unwrap();
    let _ = song.set_section_line_rules(SOLO, solo).unwrap();
    song
}

fn saved(song: &Song) -> Song {
    for_saving(song.clone()).0
}

#[test]
fn rules_survive_a_save_in_every_format() {
    let song = arranged();
    for format in [
        FileFormat::Gp3,
        FileFormat::Gp4,
        FileFormat::Gp5,
        FileFormat::Gp,
    ] {
        let bytes = gscore_io::export_to_bytes(&saved(&song), format).unwrap();
        let back = gscore_io::import_guitar_pro_from_bytes(&bytes)
            .unwrap()
            .song;
        let back = for_editing(back);
        assert_eq!(back.line_rules(), song.line_rules(), "{format:?}");
        assert_eq!(back.arranged_sections(), song.arranged_sections());
    }
}

#[test]
fn a_section_moved_by_another_program_is_found_by_its_name() {
    let mut elsewhere = saved(&arranged());
    let _ = elsewhere.insert_measure(MeasureIndex::new(4)).unwrap();
    // As its file has it: the rules only in the notes.
    for at in [VERSE, MeasureIndex::new(9)] {
        let _ = elsewhere
            .set_section_line_rules(at, LineRules::default())
            .unwrap();
    }
    let back = for_editing(elsewhere);
    let solo = back.section_line_rules(MeasureIndex::new(9)).unwrap();
    assert_eq!(solo.bars, Some(LineBars::Number(3)));
}

#[test]
fn both_sides_may_arrange_a_section() {
    let mut base = plain();
    let _ = base.set_line_rules(Some(number(4))).unwrap();
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    let _ = mine.set_section_line_rules(VERSE, number(5)).unwrap();
    let _ = theirs.set_section_line_rules(SOLO, number(2)).unwrap();
    let merged = |mine: &Song, theirs: &Song| {
        let merged = merge_all(
            &saved(&base),
            &saved(mine),
            &saved(theirs),
            MergeChoices::default(),
        );
        (merged.sound.conflicts.len(), for_editing(merged.song))
    };
    let (conflicts, song) = merged(&mine, &theirs);
    assert_eq!(conflicts, 0);
    assert_eq!(song.section_line_rules(VERSE), Some(number(5)));
    assert_eq!(song.section_line_rules(SOLO), Some(number(2)));
    // The same one differently is a question.
    let _ = theirs.set_section_line_rules(VERSE, number(2)).unwrap();
    assert_eq!(merged(&mine, &theirs).0, 1);
}
