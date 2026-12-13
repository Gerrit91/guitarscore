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
