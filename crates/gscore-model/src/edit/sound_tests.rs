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

/// The sound each bar starts with and the program it plays, bar by bar.
fn played(song: &crate::Song) -> Vec<(String, u8)> {
    let at = TrackIndex::new(0);
    let entries = song.sound_entries(at);
    (0..song.measure_count())
        .map(|bar| {
            let sound = song.sound_at(at, MeasureIndex::new(bar), 0.5);
            (
                entries[sound].name.clone(),
                song.track_sound_at(at, sound).unwrap().program,
            )
        })
        .collect()
}

/// The test song with "Clean" added and switched to in bar 2.
fn two_sounds() -> crate::Song {
    let mut song = song();
    let _ = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("added");
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .expect("set");
    song
}

#[test]
fn moving_a_sound_first_keeps_what_every_bar_plays() {
    let mut song = two_sounds();
    let before = song.clone();
    let heard = played(&song);
    let change = song
        .move_track_sound(TrackIndex::new(0), 1, 0)
        .expect("moved");
    let entries = song.sound_entries(TrackIndex::new(0));
    assert_eq!(entries[0].name, "Clean");
    // The track's own program is the new first sound's.
    assert_eq!(song.track_sound(TrackIndex::new(0)).unwrap().program, 27);
    assert_eq!(played(&song), heard);

    song.revert(&change).expect("undone");
    assert!(crate::differences(&before, &song).is_empty());
    assert_eq!(played(&song), heard);
}

#[test]
fn deleting_the_first_sound_makes_the_next_one_the_tracks_own() {
    let mut song = two_sounds();
    let before = song.clone();
    let change = song
        .delete_track_sound(TrackIndex::new(0), 0)
        .expect("deleted");
    assert_eq!(song.sound_count(TrackIndex::new(0)), 1);
    assert_eq!(song.sound_entries(TrackIndex::new(0))[0].name, "Clean");
    assert_eq!(song.track_sound(TrackIndex::new(0)).unwrap().program, 27);
    // Its switch went with nothing left to switch from.
    assert!((0..song.measure_count()).all(|bar| {
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(bar))
            .iter()
            .all(|switch| switch.sound == 0)
    }));

    song.revert(&change).expect("undone");
    assert!(crate::differences(&before, &song).is_empty());
}

#[test]
fn a_track_keeps_its_own_sound() {
    // Its only sound.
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

#[test]
fn a_pinned_track_plays_only_its_pinned_sound() {
    let mut song = song();
    let _ = song
        .add_track_sound(TrackIndex::new(0), clean())
        .expect("added");
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .expect("switched");
    // Pinned to its own sound, the switch is ignored.
    let own = song.with_sounds_pinned(&[(TrackIndex::new(0), 0)]);
    assert_eq!(
        own.sound_at(TrackIndex::new(0), MeasureIndex::new(2), 0.0),
        0
    );
    // Pinned to the second, it plays from the start.
    let second = song.with_sounds_pinned(&[(TrackIndex::new(0), 1)]);
    assert_eq!(
        second.sound_at(TrackIndex::new(0), MeasureIndex::new(0), 0.0),
        1
    );
    // The song itself keeps its switch; a pin to no such sound changes nothing.
    assert_eq!(
        song.sound_at(TrackIndex::new(0), MeasureIndex::new(2), 0.0),
        1
    );
    let none = song.with_sounds_pinned(&[(TrackIndex::new(0), 7)]);
    assert_eq!(
        none.sound_at(TrackIndex::new(0), MeasureIndex::new(2), 0.0),
        1
    );
}

#[test]
fn two_sounds_of_a_track_never_have_the_same_name() {
    let mut song = song();
    let at = TrackIndex::new(0);
    let names = |song: &crate::Song| -> Vec<String> {
        let entries = song.sound_entries(at).into_iter();
        entries.map(|entry| entry.name).collect()
    };
    let own = names(&song)[0].clone();
    for _ in 0..3 {
        let _ = song.add_track_sound(at, clean()).expect("added");
    }
    let name = clean().name;
    let numbered = |number: usize| format!("{name} {number}");
    assert_eq!(
        names(&song),
        [own.clone(), name.clone(), numbered(2), numbered(3)]
    );

    let _ = song.rename_track_sound(at, 3, &own).expect("renamed");
    assert_eq!(names(&song)[3], format!("{own} 2"));
    // Its own name is free, and so is the one it left.
    let _ = song.rename_track_sound(at, 1, &name).expect("kept");
    assert_eq!(names(&song)[1], name);
    let _ = song
        .rename_track_sound(at, 3, &numbered(3))
        .expect("renamed");
    assert_eq!(names(&song)[3], numbered(3));

    let longest = "x".repeat(crate::MAX_TRACK_NAME_CHARS);
    let _ = song.rename_track_sound(at, 1, &longest).expect("long");
    let _ = song.rename_track_sound(at, 2, &longest).expect("long");
    let second = names(&song)[2].clone();
    assert!(second.ends_with("x 2"));
    assert_eq!(second.chars().count(), crate::MAX_TRACK_NAME_CHARS);
}

/// A file has a third of a bar exactly; a command names it in thousandths.
#[test]
fn a_switch_on_a_third_of_a_bar_is_found_by_its_thousandths() {
    let track = TrackIndex::new(0);
    let bar = MeasureIndex::new(1);
    let mut song = two_sounds();
    for position in [1.0 / 3.0, 2.0 / 3.0] {
        let count = song.sound_switches(track, bar).len();
        let switch = |position| SoundSwitch::new(position, 1, None);
        let _ = song.set_sound_switch(track, bar, switch(position)).unwrap();
        let named = (position * 1000.0).round() / 1000.0;
        let _ = song.set_sound_switch(track, bar, switch(named)).unwrap();
        assert_eq!(song.sound_switches(track, bar).len(), count + 1);
        let _ = song.remove_sound_switch(track, bar, named).unwrap();
        assert_eq!(song.sound_switches(track, bar).len(), count);
    }
}

/// Every way to place up to four changes between three sounds, and each sound deleted.
#[test]
fn a_deleted_sound_leaves_no_change_without_effect() {
    let at = TrackIndex::new(0);
    let places = [(0, 0.0), (0, 0.5), (1, 0.0), (2, 0.25)];
    let points = |song: &crate::Song| -> Vec<(usize, f32, usize)> {
        (0..song.measure_count())
            .flat_map(|bar| {
                let switches = song.sound_switches(at, MeasureIndex::new(bar)).into_iter();
                switches.map(move |switch| (bar, switch.position, switch.sound))
            })
            .collect()
    };
    for case in 0..4_usize.pow(4) {
        let mut song = song();
        for name in ["B", "C"] {
            let sound = SoundEntry {
                name: name.to_owned(),
                ..clean()
            };
            let _ = song.add_track_sound(at, sound).expect("added");
        }
        for (index, (bar, position)) in (0..).zip(places) {
            let choice = case / 4_usize.pow(index) % 4;
            if let Some(sound) = choice.checked_sub(1) {
                let switch = SoundSwitch::new(position, sound, None);
                let _ = song
                    .set_sound_switch(at, MeasureIndex::new(bar), switch)
                    .expect("set");
            }
        }
        let before = points(&song);
        for gone in 0..3 {
            let mut edited = song.clone();
            let change = edited.delete_track_sound(at, gone).expect("deleted");
            let after = points(&edited);
            let place = |sound: usize| sound - usize::from(sound > gone);

            // Each place plays what it did; one that played the deleted sound goes on with
            // the sound before it, or the track's own.
            let mut playing = 0;
            for (bar, position) in places {
                if let Some(point) = before.iter().find(|p| (p.0, p.1) == (bar, position))
                    && point.2 != gone
                {
                    playing = place(point.2);
                }
                let heard = edited.sound_at(at, MeasureIndex::new(bar), position);
                assert_eq!(heard, playing, "{before:?} without {gone}: {after:?}");
            }

            // What is left without effect had none before.
            let mut playing = 0;
            for (bar, position, sound) in &after {
                if *sound == playing {
                    let index = before
                        .iter()
                        .position(|p| (p.0, p.1) == (*bar, *position))
                        .expect("no new points");
                    let earlier = index.checked_sub(1).map_or(0, |index| before[index].2);
                    assert_eq!(
                        earlier, before[index].2,
                        "{before:?} without {gone}: {after:?}"
                    );
                }
                playing = *sound;
            }
            edited.revert(&change).expect("undone");
            assert_eq!(points(&edited), before);
        }
        // Down to one sound, only the opening point may be left.
        let _ = song.delete_track_sound(at, 2).expect("deleted");
        let _ = song.delete_track_sound(at, 1).expect("deleted");
        assert!(points(&song).iter().all(|p| (p.0, p.1) == (0, 0.0)));
    }
}

/// Renaming a sound lost what Guitar Pro keeps for it (patch, pickups, effect chain).
#[test]
fn renaming_a_sound_keeps_its_guitar_pro_data_in_a_save() {
    let mut inner = gscore_gp::Song::default();
    inner
        .read_gp(include_bytes!("../../../../testdata/basic/staff.gp"))
        .expect("read");
    let mut song = from_gp(inner).expect("a song");
    let saved = |song: &crate::Song| {
        let mut back = gscore_gp::Song::default();
        back.read_gp(&song.inner().write_gp().expect("written"))
            .expect("read back");
        back.tracks[0].gpif_sounds.clone().expect("its sounds")
    };
    let before = saved(&song);
    assert!(before.contains("<![CDATA[Blues]]>") && before.contains("<EffectChain>"));

    let first = song
        .rename_track_sound(TrackIndex::new(0), 0, "Crunch")
        .expect("renamed");
    let second = song
        .rename_track_sound(TrackIndex::new(0), 0, "Lead")
        .expect("renamed again");
    assert_eq!(
        saved(&song),
        before.replace("<![CDATA[Blues]]>", "<![CDATA[Lead]]>")
    );
    song.revert(&second).expect("undone");
    song.revert(&first).expect("undone");
    assert_eq!(saved(&song), before);
}
