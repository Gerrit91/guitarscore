//! Bars made as long as their time signature with rests (Tools › Fill bars with rests, `fix_bars`).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use common::pos;
use gscore_edit::{Editor, parse_line, wrong_bars};
use gscore_model::testing::{self, TestNote};
use gscore_model::{BeatIndex, BeatKind, BeatPosition, Song, VoiceIndex, differences};

const FIX: &str = "fix_bars track=1 from=1 to=1";

fn edited(song: &Song, lines: &[&str]) -> Editor {
    let mut editor = Editor::new(song.clone());
    for line in lines {
        editor.execute(parse_line(line).unwrap().unwrap()).unwrap();
    }
    editor
}

/// The beats of a voice of bar 1: `x1/8` for notes, `1/4` for a rest.
fn beats(song: &Song, voice: usize) -> String {
    let at = BeatPosition {
        voice: VoiceIndex::new(voice),
        ..pos(0, 0, 0)
    };
    let staff = song.staff(at.track, at.staff).unwrap();
    let voice = staff.measure(at.measure).unwrap().voice(at.voice).unwrap();
    let beats: Vec<String> = voice
        .beats()
        .map(|beat| {
            let note = if beat.kind() == BeatKind::Rest {
                ""
            } else {
                "x"
            };
            format!("{note}{}", beat.note_value().unwrap())
        })
        .collect();
    beats.join(" ")
}

fn notes(lengths: &[u16]) -> Song {
    let note = [TestNote::new(6, 0)];
    let beats: Vec<_> = lengths.iter().map(|&length| (length, &note[..])).collect();
    testing::song_with_notes(&beats).unwrap()
}

#[test]
fn a_short_bar_gets_rests_at_its_end_in_one_undo_step() {
    let song = notes(&[8]);
    let mut editor = edited(&song, &[FIX]);
    assert_eq!(beats(editor.song(), 0), "x1/8 1/8 1/4 1/2");
    assert!(editor.song().wrong_bars().is_empty());
    editor.undo().unwrap();
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn a_long_bar_loses_only_the_rests_it_ends_with() {
    // Three quarters, a half rest: the last beat of the bar stays a rest.
    let song = notes(&[4, 4, 4]);
    let long = edited(
        &song,
        &["insert_beat track=1 measure=1 beat=4 duration=1/2", FIX],
    );
    assert_eq!(beats(long.song(), 0), "x1/4 x1/4 x1/4 1/4");
    // A rest between notes keeps the notes where they are, so it stays.
    let inside = edited(
        &notes(&[4, 4, 4, 4]),
        &["insert_beat track=1 measure=1 beat=2 duration=1/4"],
    );
    let bars = inside.song().wrong_bars();
    assert_eq!(bars.len(), 1);
    assert!(bars[0].is_too_long() && !bars[0].can_fix());
    assert!(!parse_line(FIX).unwrap().unwrap().enabled(inside.song()));
}

#[test]
fn a_rest_with_a_text_is_not_removed() {
    let song = edited(
        &notes(&[4, 4, 4, 4]),
        &[
            "insert_beat track=1 measure=1 beat=5 duration=1/4",
            "set_beat_text track=1 measure=1 beat=5 text=ring",
        ],
    );
    assert!(!song.song().wrong_bars()[0].can_fix());
}

#[test]
fn a_triplet_is_finished_and_each_voice_is_its_own() {
    let song = edited(
        &notes(&[4]),
        &[
            "set_duration track=1 measure=1 beat=1 duration=1/8*3:2",
            "insert_beat track=1 measure=1 voice=2 beat=1 duration=1/2",
        ],
    );
    let range = gscore_edit::Selection::Beats {
        track: pos(0, 0, 0).track,
        staff: pos(0, 0, 0).staff,
        voice: VoiceIndex::new(1),
        anchor: gscore_edit::BeatSpot {
            measure: pos(0, 0, 0).measure,
            beat: BeatIndex::new(0),
        },
        focus: gscore_edit::BeatSpot {
            measure: pos(0, 0, 0).measure,
            beat: BeatIndex::new(0),
        },
    };
    assert_eq!(wrong_bars(song.song(), range).len(), 1, "only voice 2");
    let fixed = edited(song.song(), &[FIX]);
    assert_eq!(beats(fixed.song(), 0), "x1/8*3:2 1/4*3:2 1/4 1/2");
    assert_eq!(beats(fixed.song(), 1), "1/2 1/2");
}

#[test]
fn the_command_reads_back_what_it_writes() {
    let command = parse_line(FIX).unwrap().unwrap();
    assert_eq!(parse_line(&command.to_line()).unwrap().unwrap(), command);
}
