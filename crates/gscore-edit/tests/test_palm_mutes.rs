//! Palm mutes set on many notes at once (Tools › Palm mutes, `set_palm_mutes`).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use common::pos;
use gscore_edit::{BeatSpot, Command, Editor, NoteFilter, Selection, matching_notes, parse_line};
use gscore_model::testing::{self, TestNote};
use gscore_model::{
    BeatIndex, MeasureIndex, NoteEffect, Song, StaffIndex, StringNumber, TrackIndex, VoiceIndex,
    differences,
};

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

/// One bar of eighths on a guitar: a power chord on the low strings, chugs on the low E
/// and the A string at different frets, and a melody note on the high e.
fn riff() -> Song {
    let chord = [TestNote::new(6, 0), TestNote::new(5, 2)];
    let low = [TestNote::new(6, 0)];
    let third = [TestNote::new(6, 3)];
    let fifth = [TestNote::new(6, 5)];
    let a_string = [TestNote::new(5, 3)];
    let high = [TestNote::new(1, 0)];
    testing::song_with_notes(&[
        (8, &chord),
        (8, &low),
        (8, &third),
        (8, &fifth),
        (8, &a_string),
        (8, &high),
        (8, &low),
        (8, &low),
    ])
    .unwrap()
}

/// The whole first bar of track 1.
fn bar() -> Selection {
    Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(0),
        track: Some(TrackIndex::new(0)),
    }
}

/// Every palm-muted note as (beat, string).
fn muted(song: &Song) -> Vec<(usize, u8)> {
    let mut found = Vec::new();
    for beat in 0..8 {
        if let Some(view) = song.beat(pos(0, 0, beat)) {
            for note in view.notes() {
                if note.is_palm_muted() {
                    found.push((beat, note.string().unwrap().get()));
                }
            }
        }
    }
    found
}

#[test]
fn the_low_strings_up_to_a_fret_are_palm_muted_in_one_undo_step() {
    let song = riff();
    let mut editor = Editor::new(song.clone());
    let command = Command::SetPalmMutes {
        range: bar(),
        filter: NoteFilter::new([string(6), string(5)], 0, 3),
        on: true,
    };
    assert!(command.enabled(editor.song()));
    editor.execute(command.clone()).unwrap();
    // Everything on the low E and A up to fret 3; not the fifth fret, not the high e.
    assert_eq!(
        muted(editor.song()),
        vec![(0, 6), (0, 5), (1, 6), (2, 6), (4, 5), (6, 6), (7, 6)]
    );
    // Done again it has nothing left to do.
    assert!(!command.enabled(editor.song()));
    // One step takes it all back.
    editor.undo().unwrap();
    assert!(differences(&song, editor.song()).is_empty());
    assert!(!editor.can_undo());
}

#[test]
fn palm_mutes_come_off_only_the_notes_the_filter_takes() {
    let mut editor = Editor::new(riff());
    editor
        .execute(Command::SetPalmMutes {
            range: bar(),
            filter: NoteFilter::default(),
            on: true,
        })
        .unwrap();
    assert_eq!(muted(editor.song()).len(), 9, "every note");
    editor
        .execute(Command::SetPalmMutes {
            range: bar(),
            filter: NoteFilter::new([string(5)], 0, 127),
            on: false,
        })
        .unwrap();
    assert_eq!(
        muted(editor.song()),
        vec![(0, 6), (1, 6), (2, 6), (3, 6), (5, 1), (6, 6), (7, 6)]
    );
}

#[test]
fn a_run_of_beats_leaves_the_beats_around_it_alone() {
    let mut editor = Editor::new(riff());
    let spot = |beat: usize| BeatSpot {
        measure: MeasureIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    // Selected from right to left, as a drag to the left does.
    let range = Selection::Beats {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        voice: VoiceIndex::new(0),
        anchor: spot(3),
        focus: spot(1),
    };
    let filter = NoteFilter::new([string(6)], 0, 127);
    assert_eq!(matching_notes(editor.song(), range, &filter).len(), 3);
    editor
        .execute(Command::SetPalmMutes {
            range,
            filter,
            on: true,
        })
        .unwrap();
    assert_eq!(muted(editor.song()), vec![(1, 6), (2, 6), (3, 6)]);
}

#[test]
fn drum_tracks_are_left_alone() {
    let beats = [TestNote::new(6, 0)];
    let mut editor =
        Editor::new(testing::song_with_notes_on_tracks(2, &[(4, &beats), (4, &beats)]).unwrap());
    editor
        .execute(Command::SetTrackDrums {
            track: TrackIndex::new(1),
            drums: true,
        })
        .unwrap();
    let every_track = Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(0),
        track: None,
    };
    let found = matching_notes(editor.song(), every_track, &NoteFilter::default());
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|note| note.at.track == TrackIndex::new(0)));
}

#[test]
fn a_palm_mute_set_already_counts_as_done() {
    let mut editor = Editor::new(riff());
    editor
        .execute(Command::SetNoteEffect {
            at: pos(0, 0, 1),
            string: string(6),
            effect: NoteEffect::PalmMute(true),
        })
        .unwrap();
    let filter = NoteFilter::new([string(6)], 0, 0);
    let found = matching_notes(editor.song(), bar(), &filter);
    assert_eq!(found.len(), 4, "the open low E four times");
    assert_eq!(found.iter().filter(|note| note.palm_muted).count(), 1);
}

#[test]
fn chords_can_be_left_out() {
    let filter = NoteFilter::new([string(6)], 0, 0);
    let song = riff();
    let beats = |filter: &NoteFilter| -> Vec<usize> {
        matching_notes(&song, bar(), filter)
            .iter()
            .map(|note| note.at.beat.get())
            .collect()
    };
    // The power chord's low E counts as an open low E ...
    assert_eq!(beats(&filter), vec![0, 1, 6, 7]);
    // ... unless chords are skipped: only the notes played alone are left.
    let single = filter.single_notes(true);
    assert!(single.skips_chords());
    assert_eq!(beats(&single), vec![1, 6, 7]);
    let mut editor = Editor::new(riff());
    editor
        .execute(Command::SetPalmMutes {
            range: bar(),
            filter: single,
            on: true,
        })
        .unwrap();
    assert_eq!(muted(editor.song()), vec![(1, 6), (6, 6), (7, 6)]);
}

#[test]
fn the_command_line_reads_strings_and_frets() {
    let parsed = parse_line("set_palm_mutes track=1 from=1 to=4 strings=6,5 frets=0-3 on=true")
        .unwrap()
        .unwrap();
    assert_eq!(
        parsed,
        Command::SetPalmMutes {
            range: Selection::Measures {
                anchor: MeasureIndex::new(0),
                focus: MeasureIndex::new(3),
                track: Some(TrackIndex::new(0)),
            },
            filter: NoteFilter::new([string(5), string(6)], 0, 3),
            on: true,
        }
    );
    // One fret alone, and every track.
    let parsed = parse_line("palm_mute from=2 to=2 frets=7 on=false")
        .unwrap()
        .unwrap();
    assert_eq!(
        parsed,
        Command::SetPalmMutes {
            range: Selection::Measures {
                anchor: MeasureIndex::new(1),
                focus: MeasureIndex::new(1),
                track: None,
            },
            filter: NoteFilter::new([], 7, 7),
            on: false,
        }
    );
    // Chords skipped.
    let parsed = parse_line("set_palm_mutes from=1 to=1 strings=6 frets=0 chords=skip on=true")
        .unwrap()
        .unwrap();
    let Command::SetPalmMutes { filter, .. } = parsed else {
        panic!("{parsed:?}");
    };
    assert_eq!(
        filter,
        NoteFilter::new([string(6)], 0, 0).single_notes(true)
    );
    for bad in [
        "set_palm_mutes from=1 to=2 frets=5-2 on=true",
        "set_palm_mutes from=1 to=2 chords=never on=true",
        "set_palm_mutes from=1 to=2 strings=0 on=true",
        "set_palm_mutes from=1 to=2 frets=200 on=true",
        // A run of beats needs its track.
        "set_palm_mutes from=1 from_beat=1 to=1 to_beat=3 on=true",
    ] {
        assert!(parse_line(bad).is_err(), "{bad}");
    }
}

#[test]
fn let_ring_goes_on_the_chosen_strings_and_leaves_palm_mutes_alone() {
    let ringing = |song: &Song| {
        let mut found = Vec::new();
        for beat in 0..8 {
            for note in song.beat(pos(0, 0, beat)).unwrap().notes() {
                if note.is_let_ring() {
                    found.push((beat, note.string().unwrap().get()));
                }
            }
        }
        found
    };
    let mut editor = Editor::new(riff());
    let all = |on| Command::SetPalmMutes {
        range: bar(),
        filter: NoteFilter::default(),
        on,
    };
    editor.execute(all(true)).unwrap();
    let palm_muted = editor.song().clone();
    let command = parse_line("set_let_rings track=1 from=1 to=1 strings=5,1 on=true")
        .unwrap()
        .unwrap();
    assert_eq!(
        parse_line(&command.to_line()).unwrap(),
        Some(command.clone())
    );
    assert!(command.enabled(editor.song()));
    editor.execute(command.clone()).unwrap();
    assert_eq!(ringing(editor.song()), vec![(0, 5), (4, 5), (5, 1)]);
    assert_eq!(muted(editor.song()).len(), 9);
    assert!(!command.enabled(editor.song()));
    // One step takes it back.
    editor.undo().unwrap();
    assert!(differences(&palm_muted, editor.song()).is_empty());
    // Nothing rings: there is nothing to take off.
    let off = parse_line("set_let_rings from=1 to=1 on=false")
        .unwrap()
        .unwrap();
    assert!(!off.enabled(editor.song()));
    assert!(editor.execute(off).is_err());
}
