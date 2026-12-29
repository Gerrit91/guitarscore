//! The layout arranger's rules saved with a song: in every format, after bars were put in
//! elsewhere, and merged.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use gscore_io::FileFormat;
use gscore_model::testing::{GUITAR_6, song};
use gscore_model::{
    LastLine, LineBars, LineBase, LineRules, LineScope, MeasureIndex, ScoreView, SectionStart,
    Song, TrackColor, TrackIndex, TrackStaves, ViewTrack,
};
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
        last: Some(LastLine::Join),
        ..number(3)
    };
    let _ = song.set_line_rules(LineScope::Song, Some(whole)).unwrap();
    let _ = song
        .set_section_line_rules(LineScope::Song, SOLO, solo)
        .unwrap();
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
        assert_eq!(
            back.line_rules(LineScope::Song),
            song.line_rules(LineScope::Song),
            "{format:?}"
        );
        assert_eq!(
            back.arranged_sections(LineScope::Song),
            song.arranged_sections(LineScope::Song)
        );
    }
}

#[test]
fn a_section_moved_by_another_program_is_found_by_its_name() {
    let mut elsewhere = saved(&arranged());
    let _ = elsewhere.insert_measure(MeasureIndex::new(4)).unwrap();
    // As its file has it: the rules only in the notes.
    for at in [VERSE, MeasureIndex::new(9)] {
        let _ = elsewhere
            .set_section_line_rules(LineScope::Song, at, LineRules::default())
            .unwrap();
    }
    let back = for_editing(elsewhere);
    let solo = back
        .section_line_rules(LineScope::Song, MeasureIndex::new(9))
        .unwrap();
    assert_eq!(solo.bars, Some(LineBars::Number(3)));
}

#[test]
fn both_sides_may_arrange_a_section() {
    let mut base = plain();
    let _ = base
        .set_line_rules(LineScope::Song, Some(number(4)))
        .unwrap();
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    let _ = mine
        .set_section_line_rules(LineScope::Song, VERSE, number(5))
        .unwrap();
    let _ = theirs
        .set_section_line_rules(LineScope::Song, SOLO, number(2))
        .unwrap();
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
    assert_eq!(
        song.section_line_rules(LineScope::Song, VERSE),
        Some(number(5))
    );
    assert_eq!(
        song.section_line_rules(LineScope::Song, SOLO),
        Some(number(2))
    );
    // The same one differently is a question.
    let _ = theirs
        .set_section_line_rules(LineScope::Song, VERSE, number(2))
        .unwrap();
    assert_eq!(merged(&mine, &theirs).0, 1);
}

/// Two guitars, a score view, and rules for each way to see them.
fn with_views() -> Song {
    let mut song = song(&[GUITAR_6, GUITAR_6], 12).unwrap();
    let _ = song
        .set_section(SOLO, "Solo", TrackColor::new(0x80))
        .unwrap();
    for (track, name) in [(0, "Lead"), (1, "Rhythm")] {
        let _ = song.rename_track(TrackIndex::new(track), name).unwrap();
    }
    let view = ScoreView {
        name: "Both".to_owned(),
        tracks: vec![ViewTrack {
            track: TrackIndex::new(0),
            staves: TrackStaves::default(),
        }],
        hide_empty_staves: false,
    };
    let _ = song.set_score_views(&[view]).unwrap();
    for (scope, bars) in [
        (LineScope::Track(TrackIndex::new(1)), 6),
        (LineScope::View(0), 5),
    ] {
        let _ = song.set_line_rules(scope, Some(number(bars))).unwrap();
        let _ = song
            .set_section_line_rules(scope, SOLO, number(bars - 1))
            .unwrap();
    }
    song
}

#[test]
fn the_rules_of_single_views_survive_a_save_without_any_for_the_song() {
    let song = with_views();
    let back = for_editing(saved(&song));
    assert_eq!(back.line_rules(LineScope::Song), None);
    for scope in song.line_views() {
        assert_eq!(back.line_rules(scope), song.line_rules(scope), "{scope:?}");
        assert_eq!(back.arranged_sections(scope), song.arranged_sections(scope));
    }
}

#[test]
fn a_merge_keeps_a_tracks_rules_on_the_track_the_other_side_moved() {
    let base = with_views();
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    let _ = mine
        .move_track(TrackIndex::new(1), TrackIndex::new(0))
        .unwrap();
    let rhythm = LineScope::Track(TrackIndex::new(1));
    let _ = theirs.set_line_rules(rhythm, Some(number(8))).unwrap();
    let merged = merge_all(
        &saved(&base),
        &saved(&mine),
        &saved(&theirs),
        MergeChoices::default(),
    );
    assert_eq!(merged.sound.conflicts, []);
    let song = for_editing(merged.song);
    let at = (0..2).find(|&at| song.track(TrackIndex::new(at)).unwrap().name() == "Rhythm");
    let rhythm = LineScope::Track(TrackIndex::new(at.unwrap()));
    assert_eq!(song.line_rules(rhythm), Some(number(8)));
    assert_eq!(song.section_line_rules(rhythm, SOLO), Some(number(5)));
}

#[test]
fn what_a_view_is_based_on_is_saved_and_merged() {
    let view = |name: &str| ScoreView {
        name: name.to_owned(),
        tracks: vec![ViewTrack {
            track: TrackIndex::new(0),
            staves: TrackStaves::NOTATION_AND_TAB,
        }],
        hide_empty_staves: false,
    };
    let mut base = arranged();
    let views = ["One", "Two", "Three"].map(view);
    let _ = base.set_score_views(&views).unwrap();
    let [one, two, three] = [0, 1, 2].map(LineScope::View);
    let track = LineScope::Track(TrackIndex::new(0));
    // The one it is based on may come later.
    let mut mine = base.clone();
    let _ = mine.set_line_base(one, LineBase::View(2)).unwrap();
    let _ = mine.set_line_base(track, LineBase::View(1)).unwrap();
    let back = for_editing(saved(&mine));
    assert_eq!(back.line_base(one), LineBase::View(2));
    assert_eq!(back.line_base(two), LineBase::Song);
    assert_eq!(back.line_base(track), LineBase::View(1));
    let mut theirs = base.clone();
    let _ = theirs.set_line_base(two, LineBase::Auto).unwrap();
    let _ = theirs.set_line_rules(three, Some(number(5))).unwrap();
    let merged = merge_all(
        &saved(&base),
        &saved(&mine),
        &saved(&theirs),
        MergeChoices::default(),
    );
    assert_eq!(merged.sound.conflicts, []);
    let song = for_editing(merged.song);
    assert_eq!(song.line_bases(one), [three, LineScope::Song]);
    assert_eq!(song.arranged_sections(one)[0].bars, Some(5));
    assert_eq!(song.line_base(two), LineBase::Auto);
}
