//! The layout arranger's rules: set, kept with their sections, undone.

use gscore_gp::{LineBars, LineRules, SectionStart};

use crate::testing::{GUITAR_6, song};
use crate::{
    ArrangedSection, LineBase, LineScope, MeasureIndex, ScoreView, Song, TrackColor, TrackIndex,
    TrackStaves, ViewTrack,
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
    // Without any all is automatic.
    let sections = song.arranged_sections(LineScope::Song);
    let usual = |own: &ArrangedSection| own.bars.is_none() && own.start == SectionStart::Line;
    assert!(sections.len() == 3 && sections.iter().all(usual));
    let own = LineRules {
        bars: Some(LineBars::Number(3)),
        ..LineRules::default()
    };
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
    assert_eq!(bars(&song, SONG), [None, None]);
    song.revert(&first).unwrap();
    assert_eq!(bars(&song, one), [None, None]);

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
    assert_eq!(bars(&song, guitar), [None, None]);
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
    // Reset, nothing is left of it; undone all is back.
    let _ = song.set_line_bars(guitar, solo, 0, Some(3)).unwrap();
    let reset = song.set_line_rules(guitar, None).unwrap();
    assert_eq!(bars(&song, guitar), [None, None]);
    assert!(!song.has_own_lines(guitar));
    song.revert(&reset).unwrap();
    assert_eq!(bars(&song, guitar), [Some(6), Some(2)]);
    assert_eq!(song.hand_lines(guitar, solo), [(0, 3)]);
}

#[test]
fn a_track_alone_can_be_based_on_all_tracks() {
    let (mut song, solo) = with_solo();
    let guitar = LineScope::Track(TrackIndex::new(1));
    let _ = song.set_line_rules(SONG, Some(number(4))).unwrap();
    let _ = song.set_section_line_rules(SONG, solo, number(3)).unwrap();
    assert_eq!(song.line_base(guitar), LineBase::Auto);
    let told = song.set_line_base(guitar, LineBase::Song).unwrap();
    assert_eq!(bars(&song, guitar), [Some(4), Some(3)]);
    assert!(!song.has_own_lines(guitar));
    // What all tracks get later holds too, and its own comes first.
    let _ = song.set_line_rules(SONG, Some(number(5))).unwrap();
    let _ = song
        .set_section_line_rules(guitar, solo, number(2))
        .unwrap();
    assert_eq!(bars(&song, guitar), [Some(5), Some(2)]);
    // Reset, it is still based on them.
    let _ = song.set_line_rules(guitar, None).unwrap();
    assert_eq!(bars(&song, guitar), [Some(5), Some(3)]);
    song.revert(&told).unwrap();
    assert_eq!(bars(&song, guitar), [None, None]);
}

#[test]
fn views_are_based_on_each_other_but_not_in_a_circle() {
    let (mut song, solo) = with_solo();
    let names = ["One", "Two", "Three"].map(view);
    let _ = song.set_score_views(&names).unwrap();
    let [one, two, three] = [0, 1, 2].map(LineScope::View);
    let _ = song.set_line_rules(SONG, Some(number(4))).unwrap();
    let _ = song.set_section_line_rules(one, solo, number(3)).unwrap();
    let _ = song.set_line_base(two, LineBase::View(0)).unwrap();
    let _ = song.set_line_base(three, LineBase::View(1)).unwrap();
    assert_eq!(song.line_bases(three), [two, one, SONG]);
    assert_eq!(bars(&song, three), [Some(4), Some(3)]);
    let _ = song.set_line_rules(two, Some(number(6))).unwrap();
    assert_eq!(bars(&song, three), [Some(6), Some(3)]);
    for base in 0..3 {
        assert!(song.set_line_base(one, LineBase::View(base)).is_err());
    }
    assert!(song.set_line_base(one, LineBase::View(3)).is_err());
    assert!(song.set_line_base(SONG, LineBase::Auto).is_err());

    // The views two and one are based on are deleted, one after the other and both at once:
    // the lines stay, also what they had from all tracks, and an undo brings all back.
    let before = song.clone();
    let deleted = song.set_score_views(&[names[0].clone(), names[2].clone()]);
    let last = LineScope::View(1);
    assert_eq!(song.line_base(last), LineBase::View(0));
    assert_eq!(bars(&song, last), [Some(6), Some(3)]);
    let again = song.set_score_views(&names[2..]).unwrap();
    assert_eq!(song.line_base(one), LineBase::Song);
    assert_eq!(bars(&song, one), [Some(6), Some(3)]);
    song.revert(&again).unwrap();
    song.revert(&deleted.unwrap()).unwrap();
    assert_eq!(song.line_bases(three), [two, one, SONG]);
    assert_eq!(song.line_rules(three), None);
    assert_eq!(
        song.arranged_sections(three),
        before.arranged_sections(three)
    );
    let _ = song.set_score_views(&names[2..]).unwrap();
    assert_eq!(bars(&song, one), [Some(6), Some(3)]);
    // Without a base it stands by itself.
    let _ = song.set_line_rules(one, None).unwrap();
    let _ = song.set_line_base(one, LineBase::Auto).unwrap();
    assert_eq!(bars(&song, one), [None, None]);
}

#[test]
fn rules_put_back_leave_nothing_behind() {
    let (mut song, solo) = with_solo();
    for scope in [
        SONG,
        LineScope::Track(TrackIndex::new(1)),
        LineScope::View(0),
    ] {
        let none = LineRules::default();
        let _ = song.set_line_rules(scope, Some(number(6))).unwrap();
        let _ = song.set_line_rules(scope, Some(none)).unwrap();
        assert_eq!(song.line_rules(scope), None);
        let _ = song.set_section_line_rules(scope, solo, number(2)).unwrap();
        let _ = song.set_line_bars(scope, solo, 1, Some(3)).unwrap();
        let _ = song.set_section_line_rules(scope, solo, none).unwrap();
        assert!(song.has_own_lines(scope));
        let _ = song.set_line_bars(scope, solo, 1, None).unwrap();
        assert!(!song.has_own_lines(scope));
        assert_eq!(song.line_rules(scope), None);
    }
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

#[test]
fn naming_the_first_section_preserves_manual_lines_and_undo() {
    let mut song = song(&[GUITAR_6], 4).unwrap();
    let first = MeasureIndex::new(0);
    let track = LineScope::Track(TrackIndex::new(0));
    let _ = song.set_line_bars(track, first, 0, Some(2)).unwrap();
    let named = song
        .set_section(first, "Intro", TrackColor::new(1))
        .unwrap();
    assert_eq!(song.hand_lines(track, first), [(0, 2)]);
    let edited = song.set_line_bars(track, first, 0, Some(3)).unwrap();
    let cleared = song.set_section(first, "", TrackColor::new(1)).unwrap();
    assert_eq!(song.hand_lines(track, first), [(0, 3)]);
    for change in [cleared, edited, named] {
        song.revert(&change).unwrap();
    }
    assert_eq!(song.hand_lines(track, first), [(0, 2)]);
}

#[test]
fn lines_set_by_hand_stay_with_their_section_and_view() {
    let (mut song, solo) = with_solo();
    let before = song.clone();
    let guitar = LineScope::Track(TrackIndex::new(1));
    let first = MeasureIndex::new(0);
    let one = song.set_line_bars(guitar, solo, 1, Some(5)).unwrap();
    let two = song.set_line_bars(guitar, solo, 0, Some(3)).unwrap();
    let three = song.set_line_bars(guitar, first, 2, Some(1)).unwrap();
    assert_eq!(song.hand_lines(guitar, solo), [(0, 3), (1, 5)]);
    assert_eq!(song.hand_lines(guitar, first), [(2, 1)]);
    for other in [
        SONG,
        LineScope::View(0),
        LineScope::Track(TrackIndex::new(0)),
    ] {
        assert!(song.hand_lines(other, solo).is_empty());
    }
    assert_eq!(song.arranged_sections(guitar)[1].hand, [(0, 3), (1, 5)]);
    // Bars put in before the section, and another name for it.
    let bar = song.insert_measure(MeasureIndex::new(2)).unwrap();
    let solo_now = MeasureIndex::new(9);
    let name = song
        .set_section(solo_now, "End", TrackColor::new(1))
        .unwrap();
    assert_eq!(song.hand_lines(guitar, solo_now), [(0, 3), (1, 5)]);
    let gone = song.set_line_bars(guitar, solo_now, 0, None).unwrap();
    assert_eq!(song.hand_lines(guitar, solo_now), [(1, 5)]);
    for change in [gone, name, bar, three, two, one] {
        song.revert(&change).unwrap();
    }
    for scope in [guitar, SONG] {
        assert_eq!(
            song.arranged_sections(scope),
            before.arranged_sections(scope)
        );
        assert_eq!(song.line_rules(scope), None);
    }
    assert!(
        song.set_line_bars(guitar, MeasureIndex::new(3), 0, Some(2))
            .is_err()
    );
    assert!(song.set_line_bars(guitar, solo, 0, Some(0)).is_err());
}

#[test]
fn guitar_pros_usual_lines_are_not_chosen_ones() {
    let mut song = song(&[GUITAR_6], 8).unwrap();
    let index = TrackIndex::new(0);
    let track = LineScope::Track(index);
    let chosen = |song: &Song| song.chosen_file_lines(track).is_some();
    assert!(!chosen(&song), "no lines at all");
    let _ = song.set_bars_per_system(index, Some(3)).unwrap();
    assert!(!chosen(&song));
    assert_eq!(song.file_lines(track).unwrap(), [0..3, 3..6, 6..8]);
    // One line with another number, or another number for all.
    let one = song
        .set_system_break(index, MeasureIndex::new(2), crate::SystemBreak::Line)
        .unwrap();
    assert!(chosen(&song));
    song.revert(&one).unwrap();
    let _ = song.set_bars_per_system(index, Some(4)).unwrap();
    assert!(chosen(&song));
}
