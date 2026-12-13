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
        },
        SoundEntry {
            name: "Distorted".to_owned(),
            path: String::new(),
            role: None,
            program: Some(30),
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
