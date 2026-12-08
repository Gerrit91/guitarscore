//! A track's sound (program, volume, pan, reverb, chorus) must survive a GP7 save.
//!
//! A new song lost its pan and reverb on the way through the GP7 writer and reader
//! ("pan Some(64) became Some(105)" in the save dialog). Every field is set here and
//! compared after a write and read back.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::{Song, TrackIndex, settings_differences};

fn reread(song: &Song) -> Song {
    let bytes = export_to_bytes(song, FileFormat::Gp).expect("the song is written");
    import_guitar_pro_from_bytes(&bytes)
        .expect("the written song is read back")
        .song
}

#[test]
fn a_new_song_keeps_its_pan_and_reverb() {
    let song = Song::new_score().expect("a new song");
    let before = song.track_sound(TrackIndex::new(0)).expect("track 1");
    let after = reread(&song);
    assert!(
        settings_differences(&song, &after).is_empty(),
        "{:?}",
        settings_differences(&song, &after)
    );
    assert_eq!(
        after.track_sound(TrackIndex::new(0)),
        Some(before),
        "a new song's sound survives the save unchanged"
    );
}

#[test]
fn several_tracks_keep_their_own_sound() {
    let mut song = Song::new_score().expect("a new song");
    for index in 1..3 {
        let _ = song.insert_track(TrackIndex::new(index)).unwrap();
    }
    for (index, (volume, pan, reverb, chorus)) in
        [(91, 37, 43, 12), (64, 105, 11, 0), (127, 0, 127, 64)]
            .into_iter()
            .enumerate()
    {
        let track = TrackIndex::new(index);
        let _ = song.set_track_volume(track, volume).unwrap();
        let _ = song.set_track_pan(track, pan).unwrap();
        let _ = song.set_track_reverb(track, reverb).unwrap();
        let _ = song.set_track_chorus(track, chorus).unwrap();
    }
    let after = reread(&song);
    assert!(
        settings_differences(&song, &after).is_empty(),
        "{:?}",
        settings_differences(&song, &after)
    );
    for index in 0..3 {
        assert_eq!(
            after.track_sound(TrackIndex::new(index)),
            song.track_sound(TrackIndex::new(index)),
            "track {}",
            index + 1
        );
    }
}

#[test]
fn many_tracks_keep_their_own_sound() {
    let mut song = Song::new_score().expect("a new song");
    for index in 1..20 {
        let _ = song.insert_track(TrackIndex::new(index)).unwrap();
    }
    for index in 0..20 {
        let track = TrackIndex::new(index);
        let _ = song.set_track_volume(track, 60 + index as u8).unwrap();
        let _ = song.set_track_pan(track, (index * 6) as u8 % 128).unwrap();
        let _ = song.set_track_reverb(track, 20 + index as u8).unwrap();
        let _ = song.set_track_chorus(track, 10 + index as u8).unwrap();
    }
    let after = reread(&song);
    let differences = settings_differences(&song, &after);
    assert!(differences.is_empty(), "{differences:?}");
}

#[test]
fn every_track_sound_field_survives_a_save() {
    let mut song = Song::new_score().expect("a new song");
    let track = TrackIndex::new(0);
    let _ = song.set_track_program(track, 30).unwrap();
    let _ = song.set_track_volume(track, 91).unwrap();
    let _ = song.set_track_pan(track, 37).unwrap();
    let _ = song.set_track_reverb(track, 43).unwrap();
    let _ = song.set_track_chorus(track, 12).unwrap();
    let before = song.track_sound(track).expect("track 1");
    assert_eq!(
        before.program, 30,
        "the program to compare is not the default"
    );

    let after = reread(&song);
    assert!(
        settings_differences(&song, &after).is_empty(),
        "{:?}",
        settings_differences(&song, &after)
    );
    assert_eq!(after.track_sound(track), Some(before));
    let sound = after.track_sound(track).expect("track 1");
    assert_eq!((sound.volume, sound.pan), (91, 37));
    assert_eq!((sound.reverb, sound.chorus), (43, 12));
    assert_eq!(sound.program, before.program);
}
