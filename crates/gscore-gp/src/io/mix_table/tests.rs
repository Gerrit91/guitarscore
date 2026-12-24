//! Tests of the mix table reading and writing.

use crate::io::Song;
use crate::model::{Beat, MixTableChange, MixTableItem, Voice};

#[test]
fn tempo_changes_above_255_bpm_survive_gp5() {
    // The reader used to clamp tempo changes to 255 BPM (a u8), losing fast tempos.
    let mut song = Song::default();
    song.tracks.push(Default::default());
    song.measure_headers.push(Default::default());
    let beat = Beat {
        effect: crate::model::BeatEffects {
            mix_table_change: Some(MixTableChange {
                tempo: Some(MixTableItem {
                    value: 280,
                    ..MixTableItem::default()
                }),
                ..MixTableChange::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let measure = crate::model::Measure {
        voices: vec![Voice {
            beats: vec![beat],
            ..Voice::default()
        }],
        ..Default::default()
    };
    song.tracks[0].measures.push(measure);

    let bytes = song.write((5, 1, 0), None).expect("written");
    let mut reread = Song::default();
    reread.read_gp5(&bytes).expect("read back");
    let tempo = reread.tracks[0].measures[0].voices[0].beats[0]
        .effect
        .mix_table_change
        .as_ref()
        .and_then(|m| m.tempo.as_ref())
        .map(|t| t.value);
    assert_eq!(tempo, Some(280));
}

/// Each value has a mark of its own for "all tracks": the volume's was taken for every one.
#[test]
fn each_mix_value_keeps_its_own_mark_for_all_tracks() {
    for version in [(4, 0, 6), (5, 1, 0)] {
        for marked in 0..6 {
            let item = |index| {
                Some(MixTableItem {
                    value: 8,
                    all_tracks: index == marked,
                    ..MixTableItem::default()
                })
            };
            let written = MixTableChange {
                volume: item(0),
                balance: item(1),
                chorus: item(2),
                reverb: item(3),
                phaser: item(4),
                tremolo: item(5),
                ..MixTableChange::default()
            };
            let mut song = Song::default();
            song.version.number = version;
            let mut bytes = Vec::new();
            crate::io::mix_table::SongMixTableWriteOps::write_mix_table_change(
                &song,
                &mut bytes,
                &Some(written.clone()),
                &version,
            );
            let read = crate::io::mix_table::SongMixTableOps::read_mix_table_change(
                &mut song, &bytes, &mut 0,
            )
            .expect("read");
            let marks = |change: &MixTableChange| {
                [
                    &change.volume,
                    &change.balance,
                    &change.chorus,
                    &change.reverb,
                    &change.phaser,
                    &change.tremolo,
                ]
                .map(|item| item.as_ref().is_some_and(|item| item.all_tracks))
            };
            assert_eq!(marks(&read), marks(&written), "{version:?}");
        }
    }
}
