//! Marks moved by hand, saved with a song: they survive every format, other programs' edits as
//! far as they can, and merges.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use gscore_io::FileFormat;
use gscore_model::{
    BeatIndex, BeatMark, BeatPosition, Fret, MarkKind, MarkPlace, MeasureIndex, Song, StaffIndex,
    TrackIndex, VoiceIndex,
};
use gscore_sound_state::moved::{MarkState, MovedState, PutBack};
use gscore_sound_state::state::{for_editing, for_saving};
use gscore_sound_state::{MergeChoices, SongState, merge_all};

fn files() -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn read(name: &str) -> Song {
    let path = files()
        .into_iter()
        .find(|path| path.ends_with(name))
        .unwrap();
    let bytes = std::fs::read(path).unwrap();
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song
}

/// A dynamic on every beat with notes, moved: any beat has a place for one.
fn move_dynamics(song: &mut Song) -> usize {
    let mut spots = Vec::new();
    for track in 0..song.track_count() {
        let track = TrackIndex::new(track);
        for staff in (0..2).map(StaffIndex::new) {
            let Some(view) = song.staff(track, staff) else {
                continue;
            };
            for measure in view.measures() {
                for voice in measure.voices() {
                    for beat in voice.beats().filter(|beat| beat.notes().len() > 0) {
                        spots.push(BeatPosition {
                            track,
                            staff,
                            measure: measure.index(),
                            voice: voice.index(),
                            beat: beat.index(),
                        });
                    }
                }
            }
        }
    }
    let mark = BeatMark {
        kind: MarkKind::Dynamic,
        string: None,
    };
    for (index, &at) in spots.iter().enumerate() {
        let place = MarkPlace {
            x: i16::try_from(index % 1000).unwrap(),
            y: -300,
            line: gscore_model::StaffLine::TabTop,
            staves: gscore_model::TrackStaves::NOTATION_AND_TAB,
            ends: gscore_model::MarkEnds::default(),
        };
        let _ = song.set_mark_place(at, mark, Some(place)).unwrap();
        // And another for when the tab is hidden.
        let notation = MarkPlace {
            line: gscore_model::StaffLine::NotationBottom,
            staves: gscore_model::TrackStaves::NOTATION_ONLY,
            ..place
        };
        let _ = song.set_mark_place(at, mark, Some(notation)).unwrap();
        // A line with its ends moved.
        let line = BeatMark {
            kind: MarkKind::PalmMute,
            string: None,
        };
        if song.has_mark(at, line) {
            let ends = gscore_model::MarkEnds {
                start: (-20, 0),
                end: (130, 0),
            };
            let place = MarkPlace { ends, ..place };
            let _ = song.set_mark_place(at, line, Some(place)).unwrap();
        }
    }
    spots.len()
}

fn marks(song: &Song) -> Vec<MarkState> {
    let staves = MovedState::of_song(song);
    let staves = staves.into_iter().flat_map(|state| state.staves);
    staves.flat_map(|staff| staff.marks).collect()
}

/// Every mark of every test file is where it was after a save and an open, in every format
/// the file can be saved in without losing music.
#[test]
fn moved_marks_survive_a_save_in_every_format() {
    let (mut saves, mut ends) = (0, 0);
    for path in files() {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(imported) = gscore_io::import_guitar_pro_from_bytes(&bytes) else {
            continue;
        };
        let mut song = for_editing(imported.song);
        move_dynamics(&mut song);
        let before = marks(&song);
        ends += before.iter().filter(|mark| mark.end == (130, 0)).count();
        for format in [FileFormat::Gp, imported.format] {
            let (saved, _) = for_saving(song.clone());
            let Ok(bytes) = gscore_io::export_to_bytes(&saved, format) else {
                continue;
            };
            let read = gscore_io::import_guitar_pro_from_bytes(&bytes)
                .unwrap()
                .song;
            let state = SongState::of_song(&read).unwrap().unwrap_or_default();
            let mut opened = read.clone();
            let back = state.apply_to_song(&mut opened);
            let name = path.display();
            assert_eq!(back, PutBack::default(), "{name} as {format:?}");
            assert_eq!(marks(&opened), before, "{name} as {format:?}");
            assert_eq!(marks(&for_editing(read)), before, "{name} as {format:?}");
            saves += 1;
        }
    }
    assert!(saves > 20 && ends > 0, "{saves} {ends}");
}

#[test]
fn a_bar_changed_elsewhere_puts_its_marks_back_and_says_so() {
    let mut song = for_editing(read("basic/ornaments.gp5"));
    move_dynamics(&mut song);
    let before = marks(&song);
    let (mut elsewhere, _) = for_saving(song);
    let at = before.first().unwrap();
    let position = BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(at.bar),
        voice: VoiceIndex::new(at.voice),
        beat: BeatIndex::new(at.beat),
    };
    let string = elsewhere
        .beat(position)
        .unwrap()
        .notes()
        .next()
        .unwrap()
        .string()
        .unwrap();
    let _ = elsewhere
        .set_note(position, string, Fret::new(19).unwrap())
        .unwrap();
    // As another program saves it: our marks only in the notes.
    let bytes = gscore_io::export_to_bytes(&elsewhere, FileFormat::Gp).unwrap();
    let mut elsewhere = gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song;
    let state = SongState::of_song(&elsewhere).unwrap().unwrap();
    let back = state.apply_to_song(&mut elsewhere);
    assert_eq!(back.bars, [at.bar]);
    assert!(marks(&elsewhere).iter().all(|mark| mark.bar != at.bar));
    let bar = at.bar + 1;
    assert_eq!(
        back.message().unwrap(),
        format!("Moved marks in bar {bar} were put back, because the notes there have changed.")
    );
}

#[test]
fn a_merge_keeps_the_marks_both_sides_moved() {
    let base = for_editing(read("basic/ornaments.gp5"));
    let mut all = base.clone();
    move_dynamics(&mut all);
    let spots = all.staff_moved_marks(TrackIndex::new(0), StaffIndex::new(0));
    let (first, last) = (spots.first().unwrap(), spots.last().unwrap());
    let with = |spot: &(BeatPosition, BeatMark, MarkPlace), x: i16| {
        let mut song = base.clone();
        let place = MarkPlace {
            x,
            y: 50,
            line: gscore_model::StaffLine::TabTop,
            staves: gscore_model::TrackStaves::NOTATION_AND_TAB,
            ends: gscore_model::MarkEnds::default(),
        };
        let _ = song.set_mark_place(spot.0, spot.1, Some(place)).unwrap();
        for_saving(song).0
    };
    let xs = |song: &Song| -> Vec<i16> { marks(song).iter().map(|mark| mark.x).collect() };
    let saved = for_saving(base.clone()).0;
    let choices = MergeChoices::default;
    let (mine, theirs) = (with(first, 1), with(last, 2));
    let merged = merge_all(&saved, &mine, &theirs, choices());
    assert_eq!(xs(&merged.song), [1, 2]);
    // One side put it back: it stays put back.
    let merged = merge_all(&mine, &saved, &mine, choices());
    assert_eq!(xs(&merged.song), [0_i16; 0]);
    // The same mark on both sides: mine.
    let merged = merge_all(&saved, &mine, &with(first, 9), choices());
    assert_eq!(xs(&merged.song), [1]);
}
