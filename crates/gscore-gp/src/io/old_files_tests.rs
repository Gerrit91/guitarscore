//! What files of Guitar Pro 3 to 5 hold that has to be put right when they are read, so that
//! the song plays as in Guitar Pro and a save as `.gp` keeps all of it.
#![allow(clippy::indexing_slicing, clippy::expect_used)]

use crate::model::{
    Beat, BeatStatus, Lyrics, MIN_VELOCITY, Marker, Measure, Note, NoteType, Song, Track, Voice,
};

const OLD: [(u8, u8, u8); 3] = [(3, 0, 0), (4, 0, 6), (5, 1, 0)];

fn note(string: i8, value: i16, kind: NoteType) -> Note {
    Note {
        string,
        value,
        kind,
        ..Note::default()
    }
}

fn beat(notes: Vec<Note>) -> Beat {
    Beat {
        notes,
        status: BeatStatus::Normal,
        ..Beat::default()
    }
}

/// A song of `tracks` tracks with these beats in its one bar.
fn song(tracks: usize, beats: Vec<Beat>) -> Song {
    let measure = Measure {
        voices: vec![Voice {
            beats,
            ..Voice::default()
        }],
        ..Measure::default()
    };
    let track = Track {
        measures: vec![measure],
        ..Track::default()
    };
    Song {
        measure_headers: vec![Default::default()],
        channels: vec![Default::default(); 64],
        tracks: vec![track; tracks],
        ..Song::default()
    }
}

/// `song` written as `version` and read again.
fn through(song: &Song, version: (u8, u8, u8)) -> Song {
    let bytes = song.write(version, None).expect("written");
    let mut read = Song::default();
    match version.0 {
        3 => read.read_gp3(&bytes),
        4 => read.read_gp4(&bytes),
        _ => read.read_gp5(&bytes),
    }
    .expect("read");
    read
}

/// `song` saved as `.gp` and read again.
fn saved(song: &Song) -> Song {
    let mut read = Song::default();
    read.read_gp(&song.write_gp().expect("written"))
        .expect("read");
    read
}

fn beats(song: &Song) -> Vec<Vec<(i8, i16, NoteType)>> {
    let beats = song.tracks[0].measures[0].voices[0].beats.iter();
    beats
        .map(|beat| {
            let notes = beat.notes.iter();
            notes
                .map(|note| (note.string, note.value, note.kind.clone()))
                .collect()
        })
        .collect()
}

#[test]
fn a_tie_over_a_beat_without_its_string_is_held_there_too() {
    use NoteType::{Normal, Tie};
    let written = song(
        1,
        vec![
            beat(vec![note(2, 7, Normal), note(3, 7, Normal)]),
            beat(vec![note(3, 8, Normal)]),
            beat(vec![note(2, 0, Tie), note(3, 7, Normal)]),
        ],
    );
    for version in OLD {
        let read = through(&written, version);
        let held = [
            vec![(2, 7, Normal), (3, 7, Normal)],
            vec![(2, 7, Tie), (3, 8, Normal)],
            vec![(2, 7, Tie), (3, 7, Normal)],
        ];
        assert_eq!(beats(&read), held, "{version:?}");
        assert_eq!(beats(&saved(&read)), held, "{version:?}");
    }
}

#[test]
fn notes_in_a_rest_are_left_out() {
    let mut hidden = beat(vec![note(2, 7, NoteType::Normal)]);
    hidden.status = BeatStatus::Rest;
    let written = song(1, vec![beat(vec![note(1, 3, NoteType::Normal)]), hidden]);
    for version in OLD {
        let read = through(&written, version);
        let rest = &read.tracks[0].measures[0].voices[0].beats[1];
        assert_eq!(rest.status, BeatStatus::Rest, "{version:?}");
        assert!(rest.notes.is_empty(), "{version:?}");
    }
}

#[test]
fn a_dynamic_outside_the_scale_is_the_nearest_one() {
    for (velocity, read_as) in [(MIN_VELOCITY - 16, MIN_VELOCITY), (143, 127)] {
        let mut loud = note(1, 3, NoteType::Normal);
        loud.velocity = velocity;
        let written = song(1, vec![beat(vec![loud])]);
        for version in OLD {
            let read = through(&written, version);
            let velocity =
                |song: &Song| song.tracks[0].measures[0].voices[0].beats[0].notes[0].velocity;
            assert_eq!(velocity(&read), read_as, "{version:?}");
            assert_eq!(velocity(&saved(&read)), read_as, "{version:?}");
        }
    }
}

/// The file counts tracks from 1, and 0 names none.
#[test]
fn words_are_on_the_track_the_file_names() {
    let mut written = song(3, vec![beat(vec![note(1, 3, NoteType::Normal)])]);
    written.lyrics = Lyrics {
        track_choice: 1,
        lines: vec![(0, 1, " one two \r\n".to_owned())],
    };
    for version in &OLD[1..] {
        let bytes = written.write(*version, None).expect("written");
        let text = bytes.windows(7).position(|at| at == b"one two");
        // Before the text: the track, the line's bar, the text's size and a space.
        let track = text.expect("the words") - 1 - 12;
        assert_eq!(bytes[track..track + 4], [2, 0, 0, 0], "{version:?}");

        let read = through(&written, *version);
        assert_eq!(read.lyrics.track_choice, 1, "{version:?}");
        assert_eq!(read.lyrics.lines[0].2, "one two", "{version:?}");
        let again = saved(&read);
        assert_eq!(again.lyrics.track_choice, 1, "{version:?}");
        assert_eq!(again.lyrics.lines, [(0, 1, "one two".to_owned())]);

        let mut none = bytes.clone();
        none[track] = 0;
        let mut read = Song::default();
        match version.0 {
            4 => read.read_gp4(&none),
            _ => read.read_gp5(&none),
        }
        .expect("read");
        assert_eq!(read.lyrics.track_choice, 0, "{version:?}");
    }
}

#[test]
fn a_section_without_a_name_stays_without_one() {
    for color in [Marker::DEFAULT_COLOR, 255] {
        let mut written = song(1, vec![beat(vec![note(1, 3, NoteType::Normal)])]);
        written.measure_headers[0].marker = Some(Marker {
            title: " ".to_owned(),
            color,
            ..Marker::default()
        });
        for version in OLD {
            let read = through(&written, version);
            for song in [&read, &saved(&read)] {
                let marker = song.measure_headers[0].marker.as_ref().expect("a section");
                assert_eq!((marker.title.as_str(), marker.color), ("", color));
            }
        }
    }
}

#[test]
fn a_note_of_an_unknown_kind_is_a_plain_one() {
    let written = song(1, vec![beat(vec![note(1, 3, NoteType::Unknown(7))])]);
    for version in OLD {
        let read = through(&written, version);
        assert_eq!(beats(&read), [[(1, 3, NoteType::Normal)]], "{version:?}");
    }
}

/// A note written above MIDI's highest, and a drum in C sharp major, where a C is a B sharp:
/// neither has an accidental of its own after a save.
#[test]
fn a_very_high_note_and_a_drum_keep_the_usual_accidental() {
    use crate::model::SpelledPitch;
    let mut written = song(2, vec![beat(vec![note(1, 30, NoteType::Normal)])]);
    written.measure_headers[0].key_signature.key = 7;
    for track in &mut written.tracks {
        track.strings = vec![(1, 100)];
        track.measures[0].key_signature.key = 7;
    }
    written.tracks[1].percussion_track = true;
    written.tracks[1].measures[0].voices[0].beats[0].notes[0].value = 38;
    let read = saved(&written);
    let kept = |track: usize| {
        let note = &read.tracks[track].measures[0].voices[0].beats[0].notes[0];
        assert!(!note.swap_accidentals);
        note.gpif_pitch.as_deref().expect("a pitch")
    };
    let high = kept(0);
    assert_eq!(high.concert.midi(), 130);
    assert_eq!(high.concert, SpelledPitch::in_key(130, 7, false));
    assert_eq!((kept(1).key, kept(1).open), (None, None));
}
