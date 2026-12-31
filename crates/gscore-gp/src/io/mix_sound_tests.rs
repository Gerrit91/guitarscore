//! GP3-5 keep a sound change as a mix-table instrument change on a beat. A switch is
//! written that way and read back as a switch.

use crate::io::Song;
use crate::model::{SoundEntry, SoundSwitch};

#[test]
fn a_sound_switch_written_as_a_mix_table_change_reads_back() {
    let mut song = Song::default();
    song.read_gp5(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ))
    .expect("reads");
    song.tracks[0].sound_entries = vec![
        SoundEntry {
            name: "Clean".to_owned(),
            path: String::new(),
            role: None,
            program: Some(27),
            ..SoundEntry::default()
        },
        SoundEntry {
            name: "Distorted".to_owned(),
            path: String::new(),
            role: None,
            program: Some(30),
            ..SoundEntry::default()
        },
    ];
    song.tracks[0].measures[0].sound_switches = vec![SoundSwitch {
        position: 0.5,
        sound: 1,
        value: None,
    }];
    let bytes = song.write((5, 1, 0), None).expect("writes");
    let mut back = Song::default();
    back.read_gp5(&bytes).expect("reads back");
    let program = back.tracks[0]
        .sound_entries
        .iter()
        .position(|entry| entry.program == Some(30))
        .unwrap_or_else(|| panic!("{:?}", back.tracks[0].sound_entries));
    assert!(
        back.tracks[0].measures[0]
            .sound_switches
            .iter()
            .any(|switch| switch.sound == program),
        "{:?}",
        back.tracks[0].measures[0].sound_switches
    );
}

/// A switch read from a GP5 mix table and then deleted is not written back from the beat
/// it came from.
#[test]
fn a_deleted_switch_leaves_the_mix_table_on_save() {
    let mut song = Song::default();
    song.read_gp5(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ))
    .expect("reads");
    song.tracks[0].sound_entries = vec![
        SoundEntry {
            name: "Clean".to_owned(),
            program: Some(27),
            ..SoundEntry::default()
        },
        SoundEntry {
            name: "Distorted".to_owned(),
            program: Some(30),
            ..SoundEntry::default()
        },
    ];
    song.tracks[0].measures[0].sound_switches = vec![SoundSwitch {
        position: 0.0,
        sound: 1,
        value: None,
    }];
    let bytes = song.write((5, 1, 0), None).expect("writes");
    let mut back = Song::default();
    back.read_gp5(&bytes).expect("reads back");
    assert!(!back.tracks[0].measures[0].sound_switches.is_empty());

    back.tracks[0].measures[0].sound_switches.clear();
    let bytes = back.write((5, 1, 0), None).expect("writes again");
    let mut again = Song::default();
    again.read_gp5(&bytes).expect("reads again");
    assert!(
        again
            .tracks
            .iter()
            .all(|track| track.measures.iter().all(|m| m.sound_switches.is_empty())),
        "{:?}",
        again.tracks[0].measures[0].sound_switches
    );
}

/// Read from GP7, where beats have no stored start, a sound change was left out of a GP3-5
/// file; in GP3 and GP4 it came back at its bar's start.
#[test]
fn a_sound_change_keeps_its_place_in_every_older_format() {
    let mut source = Song::default();
    source
        .read_gp5(include_bytes!(
            "../../../../testdata/basic/note_lengths.gp5"
        ))
        .expect("reads");
    let mut song = Song::default();
    song.read_gp(&source.write_gp().expect("writes"))
        .expect("reads back");
    let sound = |program| SoundEntry {
        name: format!("Sound {program}"),
        program: Some(program),
        ..SoundEntry::default()
    };
    song.tracks[0].sound_entries = vec![sound(27), sound(30)];
    // The first beat that starts inside its bar.
    let (bar, position) = song.tracks[0]
        .measures
        .iter()
        .enumerate()
        .find_map(|(bar, measure)| {
            let mut beats = crate::io::placed_beats(&measure.voices[0]);
            let (start, _) = beats.find(|&(start, _)| start > 0)?;
            Some((bar, start as f32 / crate::io::measure_ticks(measure) as f32))
        })
        .expect("such a beat");
    song.tracks[0].measures[bar].sound_switches = vec![SoundSwitch {
        position,
        sound: 1,
        value: None,
    }];
    for version in [(3, 0, 0), (4, 0, 6), (5, 1, 0)] {
        let bytes = song.write(version, None).expect("writes");
        let mut back = Song::default();
        match version.0 {
            3 => back.read_gp3(&bytes),
            4 => back.read_gp4(&bytes),
            _ => back.read_gp5(&bytes),
        }
        .expect("reads");
        let track = &back.tracks[0];
        let changes: Vec<(usize, f32, Option<i32>)> = track
            .measures
            .iter()
            .enumerate()
            .flat_map(|(bar, measure)| measure.sound_switches.iter().map(move |s| (bar, s)))
            // GP7 also says at the start which sound the song begins with.
            .filter(|(bar, _)| *bar > 0)
            .map(|(bar, s)| (bar, s.position, track.sound_entries[s.sound].program))
            .collect();
        assert_eq!(changes, [(bar, position, Some(30))], "{version:?}");
    }
}
