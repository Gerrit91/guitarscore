//! The layout arranger's rules: set, kept with their sections, undone.

use gscore_gp::{LineBars, LineRules, SectionStart};

use crate::testing::{GUITAR_6, song};
use crate::{
    LineScope, MeasureIndex, ScoreView, Song, TrackColor, TrackIndex, TrackStaves, ViewTrack,
};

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
    assert!(song.arranged_sections(LineScope::Song).is_empty());
    let own = LineRules {
        bars: Some(LineBars::Number(3)),
        ..LineRules::default()
    };
    // The first section's rules arrange the whole song.
    let first = song
        .set_section_line_rules(LineScope::Song, MeasureIndex::new(8), own)
        .unwrap();
    let rules = LineRules {
        bars: Some(LineBars::Number(4)),
        even_grid: Some(true),
        ..LineRules::default()
    };
    let second = song.set_line_rules(LineScope::Song, Some(rules)).unwrap();
    let found: Vec<_> = song
        .arranged_sections(LineScope::Song)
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
    assert_eq!(
        song.arranged_sections(LineScope::Song)[1].start,
        SectionStart::Line
    );
    song.revert(&first).unwrap();
    assert_eq!(song.line_rules(LineScope::Song), None);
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
    let _ = song
        .set_section_line_rules(LineScope::Song, solo, own)
        .unwrap();
    // Renamed it keeps them, and a bar put in before it moves them along.
    let _ = song
        .set_section(solo, "Guitar solo", TrackColor::new(1))
        .unwrap();
    assert_eq!(song.section_line_rules(LineScope::Song, solo), Some(own));
    let inserted = song.insert_measure(MeasureIndex::new(3)).unwrap();
    assert_eq!(
        song.section_line_rules(LineScope::Song, MeasureIndex::new(9)),
        Some(own)
    );
    song.revert(&inserted).unwrap();
    // Without the section there are none; its undo brings them back.
    let gone = song.set_section(solo, "", TrackColor::new(1)).unwrap();
    assert_eq!(song.section_line_rules(LineScope::Song, solo), None);
    song.revert(&gone).unwrap();
    assert_eq!(song.section_line_rules(LineScope::Song, solo), Some(own));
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
        assert!(song.set_line_rules(LineScope::Song, Some(rules)).is_err());
        assert!(
            song.set_section_line_rules(LineScope::Song, MeasureIndex::new(2), rules)
                .is_err()
        );
    }
    for bar in [3, 99] {
        let rules = LineRules::default();
        assert!(
            song.set_section_line_rules(LineScope::Song, MeasureIndex::new(bar), rules)
                .is_err()
        );
    }
    assert_eq!(song.inner(), before.inner());
}

fn number(bars: u8) -> LineRules {
    LineRules {
        bars: Some(LineBars::Number(bars)),
        ..LineRules::default()
    }
}

fn bars(song: &Song, scope: LineScope) -> Vec<Option<u8>> {
    let sections = song.arranged_sections(scope);
    sections.iter().map(|own| own.bars).collect()
}

fn view(name: &str) -> ScoreView {
    ScoreView {
        name: name.to_owned(),
        tracks: vec![ViewTrack {
            track: TrackIndex::new(0),
            staves: TrackStaves::default(),
        }],
        hide_empty_staves: false,
    }
}

const SONG: LineScope = LineScope::Song;

/// Two guitars and a score view, with a solo at the ninth bar.
fn with_solo() -> (Song, MeasureIndex) {
    let mut song = song(&[GUITAR_6, GUITAR_6], 12).unwrap();
    let solo = MeasureIndex::new(8);
    let _ = song.set_section(solo, "Solo", TrackColor::new(1)).unwrap();
    let _ = song.set_score_views(&[view("One")]).unwrap();
    (song, solo)
}

#[test]
fn a_score_view_inherits_what_it_has_not_of_its_own() {
    let (mut song, solo) = with_solo();
    let one = LineScope::View(0);
    // Alone it arranges only that view, not the others.
    let first = song.set_section_line_rules(one, solo, number(2)).unwrap();
    assert_eq!(bars(&song, one), [None, Some(2)]);
    assert!(bars(&song, SONG).is_empty());
    song.revert(&first).unwrap();
    assert!(!song.is_arranged(one));

    let _ = song.set_line_rules(SONG, Some(number(4))).unwrap();
    let _ = song.set_section_line_rules(SONG, solo, number(3)).unwrap();
    assert_eq!(bars(&song, one), [Some(4), Some(3)]);
    // The view's own number for all, but the song's for the solo is more exact.
    let _ = song.set_line_rules(one, Some(number(6))).unwrap();
    assert_eq!(bars(&song, one), [Some(6), Some(3)]);
    let _ = song.set_section_line_rules(one, solo, number(2)).unwrap();
    assert_eq!(bars(&song, one), [Some(6), Some(2)]);
    assert_eq!(bars(&song, SONG), [Some(4), Some(3)]);
    // As the song again: its sections too.
    let cleared = song.set_line_rules(one, None).unwrap();
    assert_eq!(bars(&song, one), [Some(4), Some(3)]);
    song.revert(&cleared).unwrap();
    assert_eq!(bars(&song, one), [Some(6), Some(2)]);
}

#[test]
fn a_track_alone_stands_by_itself() {
    let (mut song, solo) = with_solo();
    let guitar = LineScope::Track(TrackIndex::new(1));
    let _ = song.set_line_rules(SONG, Some(number(4))).unwrap();
    let _ = song.set_section_line_rules(SONG, solo, number(3)).unwrap();
    assert!(!song.is_arranged(guitar));
    assert!(bars(&song, guitar).is_empty());
    let _ = song
        .set_line_rules(guitar, Some(LineRules::default()))
        .unwrap();
    assert_eq!(bars(&song, guitar), [None, None]);
    let _ = song.set_line_rules(guitar, Some(number(6))).unwrap();
    let _ = song
        .set_section_line_rules(guitar, solo, number(2))
        .unwrap();
    assert_eq!(bars(&song, SONG), [Some(4), Some(3)]);

    // The rules go along with their track, and come back with it.
    let moved = song
        .move_track(TrackIndex::new(1), TrackIndex::new(0))
        .unwrap();
    assert_eq!(
        bars(&song, LineScope::Track(TrackIndex::new(0))),
        [Some(6), Some(2)]
    );
    song.revert(&moved).unwrap();
    let deleted = song.delete_track(TrackIndex::new(1)).unwrap();
    assert!(song.line_rules(guitar).is_none());
    song.revert(&deleted).unwrap();
    // Off and on again, the sections still have theirs.
    let _ = song.set_line_rules(guitar, None).unwrap();
    assert!(bars(&song, guitar).is_empty());
    let _ = song.set_line_rules(guitar, Some(number(5))).unwrap();
    assert_eq!(bars(&song, guitar), [Some(5), Some(2)]);
}

#[test]
fn a_score_views_rules_follow_it() {
    let mut song = song(&[GUITAR_6, GUITAR_6], 4).unwrap();
    let _ = song.set_score_views(&[view("One"), view("Two")]).unwrap();
    let _ = song
        .set_line_rules(LineScope::View(1), Some(number(5)))
        .unwrap();
    // Renamed, moved, and with the one before it deleted.
    let _ = song
        .set_score_views(&[view("One"), view("Strings")])
        .unwrap();
    assert_eq!(song.line_rules(LineScope::View(1)), Some(number(5)));
    let _ = song
        .set_score_views(&[view("Strings"), view("One")])
        .unwrap();
    assert_eq!(song.line_rules(LineScope::View(0)), Some(number(5)));
    let deleted = song.set_score_views(&[view("One")]).unwrap();
    assert_eq!(song.line_rules(LineScope::View(0)), None);
    song.revert(&deleted).unwrap();
    assert_eq!(song.line_rules(LineScope::View(0)), Some(number(5)));
    assert!(song.line_rules(LineScope::View(7)).is_none());
    assert!(
        song.set_line_rules(LineScope::View(7), Some(number(5)))
            .is_err()
    );
}
