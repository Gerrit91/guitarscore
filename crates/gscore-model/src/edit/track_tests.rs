//! Tests for the track settings M15 adds: program, drum kit, capo, string count and the
//! tuning of one string. Each edit must change only what it says and undo exactly.

use crate::interop::from_gp;
use crate::position::{Pitch, StringNumber, TrackIndex};
use crate::test_support::{
    GUITAR_6, GUITAR_7, beat, measure, one_measure, song as test_song, track,
};
use crate::{Song, differences};

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

fn pitches(song: &Song) -> Vec<u8> {
    song.track(TrackIndex::new(0))
        .unwrap()
        .tuning()
        .unwrap()
        .unwrap_or_default()
        .iter()
        .map(|string| string.pitch.get())
        .collect()
}

fn assert_unchanged(before: &Song, song: &Song) {
    assert!(
        differences(before, song).is_empty(),
        "{:?}",
        differences(before, song)
    );
}

#[test]
fn setting_the_program_changes_the_sound_and_undo_restores_it() {
    let mut song = from_gp(one_measure(vec![])).unwrap();
    let before = song.clone();
    let previous = song.track_sound(TrackIndex::new(0)).unwrap().program;

    let change = song.set_track_program(TrackIndex::new(0), 29).unwrap();
    assert_eq!(song.track_sound(TrackIndex::new(0)).unwrap().program, 29);
    assert_ne!(previous, 29);

    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(song.set_track_program(TrackIndex::new(0), 128).is_err());
    assert_unchanged(&before, &song);
}

#[test]
fn a_track_becomes_a_drum_kit_and_back() {
    let mut gp = one_measure(vec![]);
    gp.tracks[0].instrument_type = Some("electricGuitar".to_owned());
    gp.tracks[0].instrument_name = Some("Electric Guitar".to_owned());
    let mut song = from_gp(gp).unwrap();
    let before = song.clone();

    let change = song.set_track_drums(TrackIndex::new(0), true).unwrap();
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert!(track.is_percussion());
    assert_eq!(track.instrument_kind(), crate::InstrumentKind::Drums);
    assert!(song.track_sound(TrackIndex::new(0)).unwrap().percussion);

    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    // A track that is already a drum kit loses the kit when it stops being one.
    let _ = song.set_track_drums(TrackIndex::new(0), true).unwrap();
    let change = song.set_track_drums(TrackIndex::new(0), false).unwrap();
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert!(!track.is_percussion());
    assert_eq!(track.instrument_kind(), crate::InstrumentKind::Strings);
    song.revert(&change).unwrap();
    assert!(song.track(TrackIndex::new(0)).unwrap().is_percussion());
}

#[test]
fn a_guitar_becomes_a_piano_without_moving_its_notes_and_undo_restores_it() {
    let bar = measure((4, 4), vec![vec![beat(4, &[(1, 3), (6, 2)])]]);
    let mut song = from_gp(test_song(vec![track("Guitar", GUITAR_6, vec![bar])])).unwrap();
    let before = song.clone();
    let at = TrackIndex::new(0);
    let written = before.track(at).unwrap().notation_transposition();
    let change = song
        .set_track_instrument(at, crate::InstrumentSymbol::Piano)
        .unwrap();
    let track = song.track(at).unwrap();
    assert_eq!(track.instrument_kind(), crate::InstrumentKind::Other);
    assert_eq!(track.instrument_name(), Some("Acoustic Piano"));
    assert!(track.tuning().unwrap().is_none());
    assert_eq!(track.notation_transposition(), written);
    let notes = |song: &Song| -> Vec<u8> {
        let track = song.track(at).unwrap();
        let bar = track.measures().next().unwrap();
        let voice = bar.voices().next().unwrap();
        let beat = voice.beats().next().unwrap();
        let notes = beat.notes();
        notes
            .map(|note| track.written_pitch(&note).unwrap().get())
            .collect()
    };
    assert_eq!(notes(&song), [67, 42]);
    assert_eq!(notes(&before), [67, 42]);
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    for none in [
        crate::InstrumentSymbol::Drums,
        crate::InstrumentSymbol::Other,
    ] {
        assert!(song.set_track_instrument(at, none).is_err());
    }
    let _ = song.set_track_drums(at, true).unwrap();
    let piano = crate::InstrumentSymbol::Piano;
    assert!(song.set_track_instrument(at, piano).is_err());
}

#[test]
fn the_capo_moves_the_sounding_pitch_and_undo_restores_it() {
    let mut song = from_gp(one_measure(vec![beat(4, &[(6, 3)])])).unwrap();
    let before = song.clone();
    let pitch = |song: &Song| {
        let track = song.track(TrackIndex::new(0)).unwrap();
        let beat = song
            .beat(crate::BeatPosition {
                staff: crate::StaffIndex::new(0),
                track: TrackIndex::new(0),
                measure: crate::MeasureIndex::new(0),
                voice: crate::VoiceIndex::new(0),
                beat: crate::BeatIndex::new(0),
            })
            .unwrap();
        track
            .sounding_pitch(&beat.notes().next().unwrap())
            .unwrap()
            .get()
    };
    assert_eq!(pitch(&song), 43);

    let change = song.set_track_capo(TrackIndex::new(0), 2).unwrap();
    assert_eq!(song.track(TrackIndex::new(0)).unwrap().capo().unwrap(), 2);
    assert_eq!(pitch(&song), 45);

    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn growing_a_track_adds_lower_strings_in_fourths() {
    let mut song = from_gp(one_measure(vec![])).unwrap();
    let before = song.clone();

    let change = song.set_track_strings(TrackIndex::new(0), 7).unwrap();
    assert_eq!(
        pitches(&song),
        GUITAR_7
            .iter()
            .map(|&p| u8::try_from(p).unwrap())
            .collect::<Vec<_>>()
    );
    assert_eq!(song.track(TrackIndex::new(0)).unwrap().string_count(), 7);

    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn growing_a_low_tuning_below_the_lowest_note_is_refused() {
    let mut song = from_gp(one_measure(vec![])).unwrap();
    let at = TrackIndex::new(0);
    // The lowest string down at MIDI 20: twelve strings in fourths would reach -10.
    let _ = song
        .set_track_string_pitch(at, string(6), Pitch::new(20).unwrap())
        .unwrap();
    let before = song.clone();
    assert!(song.check_track_strings(at, 12).is_err());
    assert!(song.set_track_strings(at, 12).is_err());
    assert_unchanged(&before, &song);
    // Nine strings stop at MIDI 5: allowed, and the tuning still reads.
    let _ = song.set_track_strings(at, 9).unwrap();
    assert_eq!(pitches(&song).last(), Some(&5));
}

#[test]
fn removing_strings_with_notes_on_them_is_refused_but_undo_works() {
    let mut song = from_gp(one_measure(vec![beat(4, &[(6, 3)])])).unwrap();
    let before = song.clone();
    assert!(song.check_track_strings(TrackIndex::new(0), 5).is_err());
    assert!(song.set_track_strings(TrackIndex::new(0), 5).is_err());
    assert_unchanged(&before, &song);

    // The same reduction is fine once the notes on the removed strings are gone.
    let cleared = song.clear_note(
        crate::BeatPosition {
            staff: crate::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: crate::MeasureIndex::new(0),
            voice: crate::VoiceIndex::new(0),
            beat: crate::BeatIndex::new(0),
        },
        string(6),
    );
    assert!(cleared.is_ok());
    let change = song.set_track_strings(TrackIndex::new(0), 5).unwrap();
    assert_eq!(song.track(TrackIndex::new(0)).unwrap().string_count(), 5);
    assert_eq!(
        pitches(&song),
        GUITAR_6[..5]
            .iter()
            .map(|&p| u8::try_from(p).unwrap())
            .collect::<Vec<_>>()
    );
    song.revert(&change).unwrap();
    assert_eq!(song.track(TrackIndex::new(0)).unwrap().string_count(), 6);
}

#[test]
fn tuning_one_string_changes_only_that_string() {
    let mut gp = test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![])],
    )]);
    gp.tracks[0].tuning_label = Some("E standard".to_owned());
    let mut song = from_gp(gp).unwrap();
    let before = song.clone();

    let change = song
        .set_track_string_pitch(TrackIndex::new(0), string(6), Pitch::new(38).unwrap())
        .unwrap();
    assert_eq!(
        pitches(&song),
        [64, 59, 55, 50, 45, 38],
        "only string 6 changes"
    );
    // The old name no longer describes the tuning.
    assert_eq!(
        song.track(TrackIndex::new(0))
            .unwrap()
            .tuning_name()
            .unwrap(),
        Some("Drop D".to_owned())
    );

    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert_eq!(
        song.track(TrackIndex::new(0))
            .unwrap()
            .tuning_name()
            .unwrap()
            .as_deref(),
        Some("E standard")
    );
    assert!(
        song.set_track_string_pitch(TrackIndex::new(0), string(9), Pitch::new(40).unwrap())
            .is_err()
    );
}

#[test]
fn track_settings_of_a_missing_track_are_errors() {
    let mut song = from_gp(one_measure(vec![])).unwrap();
    let before = song.clone();
    let missing = TrackIndex::new(9);
    assert!(song.set_track_program(missing, 0).is_err());
    assert!(song.set_track_drums(missing, true).is_err());
    assert!(song.set_track_capo(missing, 1).is_err());
    assert!(song.set_track_strings(missing, 7).is_err());
    assert!(
        song.set_track_string_pitch(missing, string(1), Pitch::new(40).unwrap())
            .is_err()
    );
    assert_unchanged(&before, &song);
}

#[test]
fn how_an_instrument_is_written_is_set_checked_and_undone() {
    let track = TrackIndex::new(0);
    let mut song = from_gp(one_measure(vec![])).unwrap();
    let before = song.clone();
    let written = |song: &Song| song.track(track).unwrap().notation_transposition();
    // A file that says nothing: a guitar sounds an octave lower.
    assert_eq!(written(&song), (0, -1));
    assert_eq!(song.track(track).unwrap().staff_shift(), 12);

    let change = song.set_notation_transposition(track, -2, 0).unwrap();
    let view = song.track(track).unwrap();
    assert_eq!((view.key_shift(), view.staff_shift()), (2, 2));
    assert_eq!(view.shown_key(-2), 0);
    assert!(!differences(&before, &song).is_empty());
    let sounds = |song: &Song| song.inner().tracks[0].transpose_sound;
    assert_eq!(sounds(&song), sounds(&before));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    // At pitch is a choice of its own, not "nothing said".
    let _ = song.set_notation_transposition(track, 0, 0).unwrap();
    assert_eq!(written(&song), (0, 0));

    // A kit has no written pitch, and back as an instrument it is a guitar again.
    let drums = song.set_track_drums(track, true).unwrap();
    assert!(song.set_notation_transposition(track, -2, 0).is_err());
    let _ = song.set_track_drums(track, false).unwrap();
    assert_eq!(written(&song), (0, -1));
    let _ = song.set_track_drums(track, true).unwrap();
    song.revert(&drums).unwrap();
    assert_eq!(written(&song), (0, 0));

    for (semitones, octave) in [(12, 0), (-12, 0), (0, 4), (0, -4)] {
        assert!(
            song.set_notation_transposition(track, semitones, octave)
                .is_err()
        );
    }
}

#[test]
fn a_shifted_tuning_or_a_capo_is_read_as_standard_where_the_song_asks_for_it() {
    let track = TrackIndex::new(0);
    // Open strings from string 1 down, a capo, and how far they are from standard.
    let cases: [(&[u8], u8, i32); 9] = [
        (&[64, 59, 55, 50, 45, 40], 0, 0),
        (&[63, 58, 54, 49, 44, 39], 0, -1),
        (&[62, 57, 53, 48, 43, 36], 0, -2),
        (&[64, 59, 55, 50, 45, 38], 0, 0),
        (&[64, 59, 55, 50, 45, 40], 3, 3),
        (&[63, 58, 54, 49, 44, 39], 1, 0),
        // Not a standard tuning moved up or down.
        (&[62, 57, 55, 50, 45, 38], 0, 0),
        (&[42, 37, 32, 27], 0, -1),
        (&[59, 54, 50, 45, 40, 35], 0, -5),
    ];
    for (strings, capo, shift) in cases {
        let mut song = from_gp(one_measure(vec![])).unwrap();
        if strings.len() != 6 {
            let _ = song.set_track_strings(track, strings.len()).unwrap();
        }
        for (number, pitch) in (1..).zip(strings) {
            let _ = song
                .set_track_string_pitch(track, string(number), Pitch::new(*pitch).unwrap())
                .unwrap();
        }
        let _ = song.set_track_capo(track, capo).unwrap();
        let view = song.track(track).unwrap();
        assert_eq!(view.tuning_shift(), shift, "{strings:?} {capo}");
        assert_eq!(view.key_shift(), 0);
        let setup = crate::PageSetup {
            standard_reading: true,
            ..song.page_setup()
        };
        let _ = song.set_page_setup(setup).unwrap();
        let view = song.track(track).unwrap();
        assert_eq!((view.key_shift(), view.staff_shift()), (-shift, 12 - shift));
        // B major on a guitar in Eb reads as C.
        if shift == -1 {
            assert_eq!(view.shown_key(5), 0);
        }
        // An instrument with a key of its own keeps it; concert tone shows what sounds.
        let _ = song.set_notation_transposition(track, -2, 0).unwrap();
        assert_eq!(song.track(track).unwrap().key_shift(), 2);
        let setup = crate::PageSetup {
            concert_tone: true,
            ..setup
        };
        let _ = song.set_page_setup(setup).unwrap();
        assert_eq!(song.track(track).unwrap().key_shift(), 0);
    }
}
