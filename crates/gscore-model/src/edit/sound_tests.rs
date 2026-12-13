//! Tests for a track's sounds and the switches between them.

use crate::interop::from_gp;
use crate::position::{MeasureIndex, TrackIndex};
use crate::sound::{SoundEntry, SoundSwitch};
use crate::test_support::{GUITAR_6, beat, measure, rest, song as test_song, track};

fn song() -> crate::Song {
    from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![
            measure((4, 4), vec![vec![rest(4)]]),
            measure((4, 4), vec![vec![beat(1, &[(6, 3)])]]),
            measure((4, 4), vec![vec![rest(4)]]),
        ],
    )]))
    .expect("a song")
}

fn clean() -> SoundEntry {
    SoundEntry {
        name: "Clean".to_owned(),
        path: "Stringed/Electric Guitars/Clean Guitar;Clean;Factory".to_owned(),
        role: Some("Factory".to_owned()),
        program: Some(27),
    }
}

#[test]
fn adding_a_sound_and_undoing_restores_the_track() {
    let mut song = song();
    let before = song.clone();
    let change = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("added");
    assert_eq!(song.sound_count(TrackIndex::new(0)), 2);
    let entry = song.sound_entries(TrackIndex::new(0));
    assert_eq!(entry[1].name, "Clean");
    assert_eq!(entry[1].program, Some(27));
    assert_eq!(
        song.track_sound_at(TrackIndex::new(0), 1).unwrap().program,
        27
    );

    song.revert(&change).expect("undone");
    assert!(crate::differences(&before, &song).is_empty());
}

#[test]
fn a_switch_is_set_removed_and_undone_on_its_bar() {
    let mut song = song();
    let _ = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("added");
    let before = song.clone();
    let change = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.5, 1, Some(clean().path)),
        )
        .expect("switched");
    let switches = song.sound_switches(TrackIndex::new(0), MeasureIndex::new(1));
    assert_eq!(switches.len(), 1);
    assert_eq!((switches[0].position, switches[0].sound), (0.5, 1));
    // The sound in force follows the switch.
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(1), 0.4),
        0
    );
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(1), 0.5),
        1
    );
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(1), 0.9),
        1
    );
    // It holds into the bars after it, and the bars before it keep the track's own.
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(2), 0.0),
        1
    );
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(0), 1.0),
        0
    );

    song.revert(&change).expect("undone");
    assert!(crate::differences(&before, &song).is_empty());
}

#[test]
fn a_switch_survives_the_bars_around_it_moving_or_going() {
    let mut song = song();
    let _ = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("added");
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.25, 1, None),
        )
        .expect("switched");
    // A bar before it moves it along with its own bar.
    let change = song.insert_measure(MeasureIndex::new(0)).expect("inserted");
    assert_eq!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(2))
            .len(),
        1
    );
    assert!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(0))
            .is_empty()
    );
    song.revert(&change).expect("undone");
    assert_eq!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(1))
            .len(),
        1
    );
    // Deleting the bar deletes its switch with it.
    let _ = song.delete_measure(MeasureIndex::new(1)).expect("deleted");
    assert!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(1))
            .is_empty()
    );
}

#[test]
fn deleting_a_sound_removes_its_switches_and_moves_the_later_ones_down() {
    let mut song = song();
    let _ = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("clean");
    let mut distorted = clean();
    distorted.name = "Distorted".to_owned();
    distorted.program = Some(30);
    let _ = song
        .add_track_sound(TrackIndex::new(0), distorted)
        .expect("distorted");
    assert_eq!(song.sound_count(TrackIndex::new(0)), 3);
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .expect("to clean");
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.5, 2, None),
        )
        .expect("to distorted");

    let change = song
        .delete_track_sound(TrackIndex::new(0), 1)
        .expect("deleted");
    let switches = song.sound_switches(TrackIndex::new(0), MeasureIndex::new(1));
    assert_eq!(switches.len(), 1, "the clean switch went with its sound");
    assert_eq!(switches[0].sound, 1, "distorted moved down to sound 2");
    assert_eq!(song.sound_count(TrackIndex::new(0)), 2);

    song.revert(&change).expect("undone");
    assert_eq!(song.sound_count(TrackIndex::new(0)), 3);
    assert_eq!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(1))
            .len(),
        2
    );
}

#[test]
fn a_track_keeps_its_own_sound() {
    let mut song = song();
    assert!(song.delete_track_sound(TrackIndex::new(0), 0).is_err());
    assert!(
        song.set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(0),
            SoundSwitch::new(0.0, 3, None),
        )
        .is_err()
    );
}
