#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::state::{for_editing, for_saving};
use gscore_io::FileFormat;
use gscore_model::{Fret, MarkKind};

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
        for staff in staves(song, track) {
            let staff = StaffIndex::new(staff);
            for measure in song.staff(track, staff).unwrap().measures() {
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
        };
        let _ = song.set_mark_place(at, mark, Some(place)).unwrap();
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
    let mut saves = 0;
    for path in files() {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(imported) = gscore_io::import_guitar_pro_from_bytes(&bytes) else {
            continue;
        };
        let mut song = for_editing(imported.song);
        move_dynamics(&mut song);
        let before = marks(&song);
        for format in [FileFormat::Gp, imported.format] {
            let (saved, _) = for_saving(song.clone());
            let Ok(bytes) = gscore_io::export_to_bytes(&saved, format) else {
                continue;
            };
            let read = gscore_io::import_guitar_pro_from_bytes(&bytes)
                .unwrap()
                .song;
            let state = crate::SongState::of_song(&read)
                .unwrap()
                .unwrap_or_default();
            let mut opened = read.clone();
            let back = state.apply_to_song(&mut opened);
            let name = path.display();
            assert_eq!(back, PutBack::default(), "{name} as {format:?}");
            assert_eq!(marks(&opened), before, "{name} as {format:?}");
            assert_eq!(marks(&for_editing(read)), before, "{name} as {format:?}");
            saves += 1;
        }
    }
    assert!(saves > 20, "{saves}");
}

fn prints(bars: &str) -> Vec<Option<u32>> {
    bars.chars().map(|bar| Some(u32::from(bar))).collect()
}

fn aligned(old: &str, new: &str) -> String {
    same_bars(&prints(old), &prints(new))
        .into_iter()
        .map(|bar| {
            bar.map_or('-', |bar| {
                char::from_digit(u32::try_from(bar).unwrap(), 36).unwrap()
            })
        })
        .collect()
}

#[test]
fn bars_are_found_again_after_changes_in_another_program() {
    // Nothing changed; one bar changed among equal ones.
    assert_eq!(aligned("aabca", "aabca"), "01234");
    assert_eq!(aligned("aaaaa", "aaxaa"), "01-34");
    // Bars put in at the start, in the middle, at the end; taken out.
    assert_eq!(aligned("abc", "xyabc"), "234");
    assert_eq!(aligned("abcd", "abxcd"), "0134");
    assert_eq!(aligned("abc", "abcxx"), "012");
    assert_eq!(aligned("abcd", "acd"), "0-12");
    // Two changes around a riff: found by the one bar that is there once.
    assert_eq!(aligned("arrbrrc", "xarrbrryz"), "123456-");
    // Only equal bars left between two changes: nobody can say which is which.
    assert_eq!(aligned("arrb", "xrrry"), "----");
    assert_eq!(aligned("abc", ""), "---");
    assert_eq!(aligned("", "abc"), "");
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
    clear_moved(&mut elsewhere);
    let state = crate::SongState::of_song(&elsewhere).unwrap().unwrap();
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
fn the_message_names_bars_and_tracks() {
    let back = PutBack {
        bars: vec![11, 13],
        tracks: vec!["Lead".to_owned()],
    };
    assert_eq!(
        back.message().unwrap(),
        "Moved marks in bars 12 and 14 were put back, because the notes there have changed. \
         Moved marks of “Lead” were put back, because the track was not found."
    );
    let many = PutBack {
        bars: (0..10).collect(),
        tracks: Vec::new(),
    };
    assert!(many.message().unwrap().contains("7, 8 and 2 more were"));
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
        let place = MarkPlace { x, y: 50 };
        let _ = song.set_mark_place(spot.0, spot.1, Some(place)).unwrap();
        for_saving(song).0
    };
    let xs = |song: &Song| -> Vec<i16> { marks(song).iter().map(|mark| mark.x).collect() };
    let saved = for_saving(base.clone()).0;
    let choices = crate::MergeChoices::default;
    let (mine, theirs) = (with(first, 1), with(last, 2));
    let merged = crate::merge_all(&saved, &mine, &theirs, choices());
    assert_eq!(xs(&merged.song), [1, 2]);
    // One side put it back: it stays put back.
    let merged = crate::merge_all(&mine, &saved, &mine, choices());
    assert_eq!(xs(&merged.song), [0_i16; 0]);
    // The same mark on both sides: mine.
    let merged = crate::merge_all(&saved, &mine, &with(first, 9), choices());
    assert_eq!(xs(&merged.song), [1]);
}
