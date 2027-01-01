//! Command behaviour: each command edits what it says, undo restores the song, and every
//! successful edit still saves and reloads without differences.

// This whole crate is test code: failing loudly (panic, unwrap, indexing) is how tests
// report problems. clippy's in-test allowances only cover `#[test]` functions, not helpers.
#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

mod common;

use common::{
    apply_all_then_undo_all, apply_then_undo, assert_roundtrips, assert_roundtrips_with_settings,
    note, pos, quarter, test_songs,
};
use gscore_edit::{Command, EditError, Editor};
use gscore_model::{
    AccentKind, BeatEffect, BeatKind, BendKind, BendPoint, BendShape, Duration, Dynamic, Fret,
    Harmonic, HarmonicKind, Legato, MeasureIndex, NoteEffect, NoteValue, Pitch, SlapKind,
    SlideKind, SongTextField, StringNumber, Stroke, StrokeDirection, TimeSignature, TrackColor,
    TrackIndex, Vibrato, WhammyShape, differences, testing,
};

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

fn fret(value: u8) -> Fret {
    Fret::new(value).unwrap()
}

#[test]
fn set_fret_adds_a_note_and_undo_restores_the_song() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let command = Command::SetFret {
        at: pos(0, 0, 0),
        string: string(6),
        fret: fret(5),
    };
    let mut editor = Editor::new(song.clone());
    editor.execute(command.clone()).unwrap();
    let beat = editor.song().beat(pos(0, 0, 0)).unwrap();
    assert_eq!(beat.kind(), BeatKind::Normal);
    let notes: Vec<_> = beat.notes().collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].fret().unwrap(), fret(5));

    apply_then_undo(&song, &command);
}

#[test]
fn clear_note_removes_a_note_and_the_last_one_makes_a_rest() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song.clone());
    editor
        .execute(Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(5),
        })
        .unwrap();
    let with_note = editor.song().clone();

    let clear = Command::ClearNote {
        at: pos(0, 0, 0),
        string: string(1),
    };
    editor.execute(clear.clone()).unwrap();
    assert_eq!(
        editor.song().beat(pos(0, 0, 0)).unwrap().kind(),
        BeatKind::Rest
    );

    apply_then_undo(&with_note, &clear);
}

#[test]
fn set_duration_changes_the_beat_length() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let command = Command::SetDuration {
        at: pos(0, 0, 0),
        duration: NoteValue::new(8, 1, Some((3, 2))).unwrap(),
    };
    let mut editor = Editor::new(song.clone());
    editor.execute(command.clone()).unwrap();
    assert_eq!(
        editor
            .song()
            .beat(pos(0, 0, 0))
            .unwrap()
            .duration()
            .unwrap(),
        Duration::new(1, 8).unwrap()
    );

    apply_then_undo(&song, &command);
}

#[test]
fn insert_and_delete_beat_change_the_voice_and_undo_it() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song.clone());
    let insert = Command::InsertBeat {
        at: pos(0, 0, 1),
        duration: quarter(),
    };
    editor.execute(insert.clone()).unwrap();
    assert_eq!(
        editor.song().beat(pos(0, 0, 1)).unwrap().kind(),
        BeatKind::Rest,
        "the new rest is at beat 2"
    );
    assert_eq!(
        editor
            .song()
            .beat(pos(0, 0, 0))
            .unwrap()
            .duration()
            .unwrap(),
        Duration::new(1, 4).unwrap()
    );
    apply_then_undo(&song, &insert);

    let delete = Command::DeleteBeat { at: pos(0, 0, 0) };
    apply_then_undo(&song, &delete);
}

#[test]
fn insert_measure_adds_a_bar_to_every_track_and_delete_removes_it() {
    let song = testing::song(&[testing::GUITAR_6, testing::BASS_4], 2).unwrap();
    let insert = Command::InsertMeasure {
        measure: MeasureIndex::new(1),
    };
    let mut editor = Editor::new(song.clone());
    editor.execute(insert.clone()).unwrap();
    assert_eq!(editor.song().measure_count(), 3);
    for track in editor.song().tracks() {
        assert_eq!(track.measures().len(), 3);
    }
    let added = editor
        .song()
        .track(TrackIndex::new(0))
        .unwrap()
        .measure(MeasureIndex::new(1))
        .unwrap();
    assert_eq!(
        added.time_signature().unwrap(),
        TimeSignature::new(4, 4).unwrap()
    );
    apply_then_undo(&song, &insert);

    let delete = Command::DeleteMeasure {
        measure: MeasureIndex::new(0),
    };
    apply_then_undo(&song, &delete);
}

#[test]
fn failed_commands_change_nothing_and_are_not_in_the_history() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song.clone());
    let bad = Command::SetFret {
        at: pos(0, 0, 99),
        string: string(1),
        fret: fret(5),
    };
    assert!(editor.execute(bad).is_err());
    assert!(!editor.can_undo());
    assert!(!editor.can_redo());
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn undo_and_redo_walk_the_history() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song.clone());
    assert!(matches!(editor.undo(), Err(EditError::NothingToUndo)));
    assert!(matches!(editor.redo(), Err(EditError::NothingToRedo)));

    editor
        .execute(Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(5),
        })
        .unwrap();
    assert!(editor.can_undo());
    editor.undo().unwrap();
    assert!(editor.can_redo());
    assert!(differences(&song, editor.song()).is_empty());
    editor.redo().unwrap();
    assert!(!differences(&song, editor.song()).is_empty());
    editor.undo().unwrap();
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn a_new_edit_clears_the_redo_stack() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song.clone());
    editor
        .execute(Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(5),
        })
        .unwrap();
    editor.undo().unwrap();
    assert!(editor.can_redo());
    editor
        .execute(Command::SetFret {
            at: pos(0, 0, 0),
            string: string(2),
            fret: fret(7),
        })
        .unwrap();
    assert!(!editor.can_redo());
}

#[test]
fn the_history_limit_drops_the_oldest_edits() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::with_history_limit(song, 2);
    for (beat, value) in [(0, 1), (1, 2), (2, 3)] {
        editor
            .execute(Command::SetFret {
                at: pos(0, 0, beat),
                string: string(1),
                fret: fret(value),
            })
            .unwrap();
    }
    assert_eq!(editor.undo_depth(), 2);
}

#[test]
fn the_history_is_capped_by_memory_and_keeps_the_newest_edit() {
    let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 4).unwrap();
    let mut editor = Editor::new(song);
    assert_eq!(editor.history_bytes(), 0);
    let note = Command::SetFret {
        at: pos(0, 0, 0),
        string: string(1),
        fret: fret(5),
    };
    editor.execute(note).unwrap();
    let small = editor.history_bytes();
    assert!(small > 0);
    // Deleting a measure keeps both tracks' measures: a larger entry.
    editor
        .execute(Command::DeleteMeasure {
            measure: MeasureIndex::new(3),
        })
        .unwrap();
    let both = editor.history_bytes();
    assert!(both > 2 * small, "{both} vs {small}");
    // Undo gives the memory back; redo takes it again.
    editor.undo().unwrap();
    assert_eq!(editor.history_bytes(), small);
    editor.redo().unwrap();
    assert_eq!(editor.history_bytes(), both);

    // Room for about one entry: the oldest go, the newest stays even when it is too big.
    let mut editor = editor.with_history_bytes(both - small);
    assert_eq!(editor.undo_depth(), 1);
    editor
        .execute(Command::DeleteMeasure {
            measure: MeasureIndex::new(2),
        })
        .unwrap();
    assert_eq!(editor.undo_depth(), 1);
    let mut tiny = editor.with_history_bytes(1);
    assert_eq!(tiny.undo_depth(), 1, "the newest entry stays");
    tiny.undo().unwrap();
    assert_eq!(tiny.history_bytes(), 0);
}

#[test]
fn enabled_matches_whether_the_command_applies() {
    let commands = [
        Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(5),
        },
        Command::SetFret {
            at: pos(0, 0, 0),
            string: string(99),
            fret: fret(5),
        },
        Command::SetFret {
            at: pos(999, 0, 0),
            string: string(1),
            fret: fret(5),
        },
        Command::ClearNote {
            at: pos(0, 0, 0),
            string: string(1),
        },
        Command::SetDuration {
            at: pos(0, 0, 0),
            duration: quarter(),
        },
        Command::SetDuration {
            at: pos(999, 0, 0),
            duration: quarter(),
        },
        Command::InsertBeat {
            at: pos(0, 0, 0),
            duration: quarter(),
        },
        Command::InsertBeat {
            at: pos(0, 0, 999),
            duration: quarter(),
        },
        Command::DeleteBeat { at: pos(0, 0, 0) },
        Command::InsertMeasure {
            measure: MeasureIndex::new(0),
        },
        Command::InsertMeasure {
            measure: MeasureIndex::new(999),
        },
        Command::DeleteMeasure {
            measure: MeasureIndex::new(0),
        },
        Command::DeleteMeasure {
            measure: MeasureIndex::new(999),
        },
    ];
    for (name, song) in test_songs() {
        for command in &commands {
            let enabled = command.enabled(&song);
            let mut edited = song.clone();
            let result = command.apply(&mut edited);
            assert_eq!(
                enabled,
                result.is_ok(),
                "{name}: {} said enabled={enabled}, apply={result:?}",
                command.id()
            );
        }
    }
}

#[test]
fn every_successful_edit_still_saves_and_reloads() {
    let commands = [
        Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(5),
        },
        Command::SetFret {
            at: pos(0, 0, 0),
            string: string(1),
            fret: fret(7),
        },
        Command::SetDuration {
            at: pos(0, 0, 0),
            duration: NoteValue::new(8, 1, None).unwrap(),
        },
        Command::InsertBeat {
            at: pos(0, 0, 1),
            duration: quarter(),
        },
        Command::DeleteBeat { at: pos(0, 0, 1) },
        Command::ClearNote {
            at: pos(0, 0, 0),
            string: string(1),
        },
        Command::InsertMeasure {
            measure: MeasureIndex::new(1),
        },
        Command::SetFret {
            at: pos(1, 0, 0),
            string: string(2),
            fret: fret(3),
        },
        Command::DeleteMeasure {
            measure: MeasureIndex::new(1),
        },
    ];
    for (_, song) in test_songs() {
        let mut editor = Editor::new(song);
        for command in &commands {
            if editor.execute(command.clone()).is_ok() {
                assert_roundtrips(editor.song());
            }
        }
    }
}

#[test]
fn tuplets_and_double_dots_round_trip_after_editing() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    for duration in [
        NoteValue::new(8, 0, Some((3, 2))).unwrap(),
        NoteValue::new(16, 2, None).unwrap(),
        NoteValue::new(32, 0, Some((5, 4))).unwrap(),
    ] {
        editor
            .execute(Command::SetDuration {
                at: pos(0, 0, 0),
                duration,
            })
            .unwrap();
        assert_roundtrips(editor.song());
        editor
            .execute(Command::InsertBeat {
                at: pos(0, 0, 1),
                duration,
            })
            .unwrap();
        assert_roundtrips(editor.song());
    }
}

#[test]
fn a_first_measure_can_be_edited_into_a_track_with_no_measures() {
    use gscore_model::testing;

    let song = testing::song(&[testing::GUITAR_6], 0).unwrap();
    let mut editor = Editor::new(song);
    editor
        .execute(Command::InsertMeasure {
            measure: MeasureIndex::new(0),
        })
        .unwrap();
    assert_eq!(editor.song().measure_count(), 1);
    assert!(editor.song().issues().is_empty());
    assert_roundtrips(editor.song());
}

#[test]
fn applying_everything_and_undoing_everything_restores_the_song() {
    let commands = [
        Command::SetFret {
            at: pos(0, 0, 0),
            string: string(3),
            fret: fret(4),
        },
        Command::SetDuration {
            at: pos(0, 0, 0),
            duration: note(8),
        },
        Command::InsertBeat {
            at: pos(0, 0, 1),
            duration: note(16),
        },
        Command::DeleteBeat { at: pos(0, 0, 2) },
        Command::InsertMeasure {
            measure: MeasureIndex::new(1),
        },
        Command::SetFret {
            at: pos(1, 0, 0),
            string: string(1),
            fret: fret(12),
        },
        Command::DeleteMeasure {
            measure: MeasureIndex::new(1),
        },
    ];
    for (_, song) in test_songs() {
        apply_all_then_undo_all(&song, &commands);
    }
}

#[test]
fn every_track_command_edits_and_undoes() {
    let song = testing::song(&[testing::GUITAR_6, testing::BASS_4], 2).unwrap();
    for command in [
        Command::InsertTrack {
            at: TrackIndex::new(1),
        },
        Command::DeleteTrack {
            track: TrackIndex::new(0),
        },
        Command::DuplicateTrack {
            track: TrackIndex::new(0),
        },
        Command::MoveTrack {
            from: TrackIndex::new(0),
            to: TrackIndex::new(1),
        },
        Command::RenameTrack {
            track: TrackIndex::new(0),
            name: "Renamed".to_owned(),
        },
        Command::SetTrackColor {
            track: TrackIndex::new(0),
            color: TrackColor::new(0x00FF00),
        },
        Command::SetTrackSymbol {
            track: TrackIndex::new(0),
            symbol: gscore_model::InstrumentSymbol::Banjo,
        },
        Command::SetTrackInstrument {
            track: TrackIndex::new(0),
            instrument: gscore_model::InstrumentSymbol::Piano,
        },
        Command::SetTrackVolume {
            track: TrackIndex::new(0),
            volume: 30,
        },
        Command::SetTrackPan {
            track: TrackIndex::new(0),
            pan: 20,
        },
        Command::SetTrackReverb {
            track: TrackIndex::new(0),
            reverb: 70,
        },
        Command::SetTrackChorus {
            track: TrackIndex::new(1),
            chorus: 30,
        },
        Command::SetTrackMute {
            track: TrackIndex::new(0),
            mute: true,
        },
        Command::SetTrackSolo {
            track: TrackIndex::new(1),
            solo: true,
        },
        Command::SetTrackProgram {
            track: TrackIndex::new(1),
            program: 40,
        },
        Command::SetTrackDrums {
            track: TrackIndex::new(0),
            drums: true,
        },
        Command::SetTrackCapo {
            track: TrackIndex::new(0),
            capo: 2,
        },
        Command::SetTrackStrings {
            track: TrackIndex::new(0),
            strings: 7,
        },
        Command::SetTrackStringPitch {
            track: TrackIndex::new(0),
            string: string(6),
            pitch: Pitch::new(38).unwrap(),
        },
        Command::SetTrackTuningName {
            track: TrackIndex::new(0),
            name: "Low & slow".to_owned(),
        },
    ] {
        apply_then_undo(&song, &command);
    }
}

#[test]
fn the_song_sound_state_edits_and_undoes() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    for command in [
        Command::SetSongSound {
            state: Some(r#"{"buses":{"reverb":{"level":96}}}"#.to_owned()),
        },
        Command::SetSongSound {
            state: Some("none".to_owned()),
        },
    ] {
        apply_then_undo(&song, &command);
    }

    let mut editor = Editor::new(song);
    assert_eq!(editor.song().sound_state(), None);
    editor
        .execute(Command::SetSongSound {
            state: Some("payload".to_owned()),
        })
        .unwrap();
    assert_eq!(editor.song().sound_state(), Some("payload"));
    editor
        .execute(Command::SetSongSound { state: None })
        .unwrap();
    assert_eq!(editor.song().sound_state(), None);
    editor.undo().unwrap();
    assert_eq!(editor.song().sound_state(), Some("payload"));
}

#[test]
fn the_song_media_state_edits_and_undoes() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    for command in [
        Command::SetSongMedia {
            state: Some(r#"{"source":"recording.wav","points":[]}"#.to_owned()),
        },
        Command::SetSongMedia {
            state: Some("none".to_owned()),
        },
    ] {
        apply_then_undo(&song, &command);
    }

    let mut editor = Editor::new(song);
    assert_eq!(editor.song().media_state(), None);
    editor
        .execute(Command::SetSongMedia {
            state: Some("payload".to_owned()),
        })
        .unwrap();
    assert_eq!(editor.song().media_state(), Some("payload"));
    editor
        .execute(Command::SetSongMedia { state: None })
        .unwrap();
    assert_eq!(editor.song().media_state(), None);
    editor.undo().unwrap();
    assert_eq!(editor.song().media_state(), Some("payload"));
}

#[test]
fn song_text_and_tempo_edit_and_undo() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    for command in [
        Command::SetSongText {
            field: SongTextField::Title,
            text: "A new title – with ünïcode".to_owned(),
        },
        Command::SetSongText {
            field: SongTextField::Artist,
            text: "Artist".to_owned(),
        },
        Command::SetSongText {
            field: SongTextField::Copyright,
            text: "© 2026".to_owned(),
        },
        Command::SetSongText {
            field: SongTextField::Notes,
            text: "one\ntwo\nthree".to_owned(),
        },
        Command::SetTempo { tempo: 140 },
    ] {
        apply_then_undo(&song, &command);
    }

    let mut editor = Editor::new(song);
    editor
        .execute(Command::SetSongText {
            field: SongTextField::Title,
            text: "Title".to_owned(),
        })
        .unwrap();
    editor
        .execute(Command::SetSongText {
            field: SongTextField::Artist,
            text: "Artist".to_owned(),
        })
        .unwrap();
    editor.execute(Command::SetTempo { tempo: 96 }).unwrap();
    assert_eq!(editor.undo_depth(), 3, "separate edits are separate steps");

    // One Apply in the settings window is one batch: one step, and one undo restores
    // every field it changed.
    let before = editor.song().info();
    editor
        .execute(Command::Batch {
            commands: vec![
                Command::SetSongText {
                    field: SongTextField::Title,
                    text: "Changed".to_owned(),
                },
                Command::SetSongText {
                    field: SongTextField::Artist,
                    text: "Also changed".to_owned(),
                },
                Command::SetTempo { tempo: 120 },
            ],
        })
        .unwrap();
    assert_eq!(editor.undo_depth(), 4, "the Apply batch is one step");
    assert_eq!(editor.song().info().tempo, 120);
    editor.undo().unwrap();
    assert_eq!(
        editor.song().info(),
        before,
        "one undo restores every field"
    );
    editor.redo().unwrap();

    // Merging joins typing in one field only: another field starts its own step, so its
    // undo restores it (a merged step keeps only the first command's undo data).
    editor
        .execute_with_merge(
            Command::SetSongText {
                field: SongTextField::Title,
                text: "Typed".to_owned(),
            },
            true,
        )
        .unwrap();
    editor
        .execute_with_merge(
            Command::SetSongText {
                field: SongTextField::Title,
                text: "Typed on".to_owned(),
            },
            true,
        )
        .unwrap();
    editor
        .execute_with_merge(
            Command::SetSongText {
                field: SongTextField::Artist,
                text: "Typed artist".to_owned(),
            },
            true,
        )
        .unwrap();
    assert_eq!(editor.undo_depth(), 6);
    editor.undo().unwrap();
    assert_eq!(editor.song().info().artist, "Also changed");
    editor.undo().unwrap();
    assert_eq!(editor.song().info().title, "Changed");
    assert_roundtrips(editor.song());
}

#[test]
fn rests_ties_and_headers_edit_and_undo() {
    let song = testing::one_beat_with_raw_notes(&[(1, 3)]).unwrap();
    let commands = [
        Command::SetBeatRest { at: pos(0, 0, 0) },
        Command::SetTie {
            at: pos(0, 0, 0),
            string: string(1),
            tie: true,
        },
        Command::SetDeadNote {
            at: pos(0, 0, 0),
            string: string(1),
            dead: true,
        },
        Command::SetDynamic {
            at: pos(0, 0, 0),
            dynamic: Dynamic::Pp,
        },
        Command::SetMeasureTempo {
            measure: MeasureIndex::new(0),
            tempo: 144,
        },
        Command::SetTimeSignature {
            measure: MeasureIndex::new(0),
            numerator: 3,
            denominator: 4,
        },
        Command::SetKeySignature {
            measure: MeasureIndex::new(0),
            key: 2,
            minor: true,
        },
        Command::SetSection {
            measure: MeasureIndex::new(0),
            title: "Intro".to_owned(),
            color: TrackColor::DEFAULT,
        },
    ];
    for command in commands {
        apply_then_undo(&song, &command);
    }

    // ClearSection needs a marker to remove.
    let mut editor = Editor::new(song.clone());
    editor
        .execute(Command::SetSection {
            measure: MeasureIndex::new(0),
            title: "Chorus".to_owned(),
            color: TrackColor::new(0x00FF00),
        })
        .unwrap();
    let with_section = editor.song().clone();
    apply_then_undo(
        &with_section,
        &Command::ClearSection {
            measure: MeasureIndex::new(0),
        },
    );
}

#[test]
fn note_and_beat_effects_edit_and_undo() {
    let song = testing::one_beat_with_raw_notes(&[(1, 3)]).unwrap();
    let at = pos(0, 0, 0);
    let string = string(1);
    let note_effects = [
        NoteEffect::Hammer(true),
        NoteEffect::Ghost(true),
        NoteEffect::Highlight(Some(gscore_model::Highlight::Red)),
        NoteEffect::PalmMute(true),
        NoteEffect::LetRing(true),
        NoteEffect::Staccato(true),
        NoteEffect::Trill(Some(gscore_model::Trill {
            fret: Some(4),
            speed: gscore_model::TrillSpeed::ThirtySecond,
        })),
        NoteEffect::TremoloPicking(Some(gscore_model::TremoloSpeed::Eighth)),
        NoteEffect::Accent(Some(AccentKind::Heavy)),
        NoteEffect::Vibrato(Some(Vibrato::Wide)),
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Natural,
            node: None,
        })),
        NoteEffect::Slide(SlideKind::ShiftSlideTo, true),
        NoteEffect::Bend(Some(
            BendShape::new(
                BendKind::Up,
                vec![
                    BendPoint {
                        position: 0,
                        value: 0,
                    },
                    BendPoint {
                        position: 12,
                        value: 4,
                    },
                ],
            )
            .unwrap(),
        )),
        NoteEffect::Ornament(Some(gscore_model::Ornament::UpperMordent)),
        NoteEffect::Ornament(Some(gscore_model::Ornament::LowerMordent)),
        NoteEffect::Ornament(Some(gscore_model::Ornament::Turn)),
        NoteEffect::Ornament(Some(gscore_model::Ornament::InvertedTurn)),
    ];
    for effect in note_effects {
        apply_then_undo(&song, &Command::SetNoteEffect { at, string, effect });
    }
    let beat_effects = [
        BeatEffect::PickStroke(Some(StrokeDirection::Down)),
        BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Up))),
        BeatEffect::Slap(Some(SlapKind::Tapping)),
        BeatEffect::FadeIn(true),
        BeatEffect::Octave(Some(gscore_model::OctaveSign::Ottava)),
        BeatEffect::Hairpin(Some(gscore_model::Hairpin::Crescendo)),
        BeatEffect::Hairpin(Some(gscore_model::Hairpin::Decrescendo)),
        BeatEffect::Wah(Some(gscore_model::Wah::Open)),
        BeatEffect::Wah(Some(gscore_model::Wah::Closed)),
        BeatEffect::Rasgueado(Some(gscore_model::Rasgueado::Plain)),
        BeatEffect::Rasgueado(Some(gscore_model::Rasgueado::PmpAnapaest)),
        BeatEffect::Barre(Some(gscore_model::Barre {
            fret: 5,
            half: false,
        })),
        BeatEffect::Barre(Some(gscore_model::Barre {
            fret: 12,
            half: true,
        })),
        BeatEffect::Golpe(Some(gscore_model::Golpe::Finger)),
        BeatEffect::Golpe(Some(gscore_model::Golpe::Thumb)),
        BeatEffect::Slashed(true),
        BeatEffect::Highlight(Some(gscore_model::Highlight::Blue)),
        BeatEffect::Stem(Some(true)),
        BeatEffect::Stem(Some(false)),
        BeatEffect::Beam(gscore_model::BeamJoin::Join),
        BeatEffect::Beam(gscore_model::BeamJoin::Split),
        BeatEffect::Beam(gscore_model::BeamJoin::SplitSecondary),
        BeatEffect::Vibrato(Some(Vibrato::Slight)),
        BeatEffect::Legato(Some(Legato {
            origin: true,
            destination: true,
        })),
        BeatEffect::Whammy(Some(
            WhammyShape::new(vec![
                BendPoint {
                    position: 0,
                    value: 0,
                },
                BendPoint {
                    position: 6,
                    value: -4,
                },
                BendPoint {
                    position: 12,
                    value: 0,
                },
            ])
            .unwrap(),
        )),
    ];
    for effect in beat_effects {
        apply_then_undo(&song, &Command::SetBeatEffect { at, effect });
    }
}

#[test]
fn a_batch_is_one_edit_and_undoes_all_its_parts() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let command = Command::Batch {
        commands: vec![
            Command::SetFret {
                at: pos(0, 0, 0),
                string: string(1),
                fret: fret(7),
            },
            Command::SetMeasureTempo {
                measure: MeasureIndex::new(0),
                tempo: 100,
            },
            Command::SetSection {
                measure: MeasureIndex::new(0),
                title: "Start".to_owned(),
                color: TrackColor::DEFAULT,
            },
        ],
    };
    let mut editor = Editor::new(song.clone());
    editor.execute(command.clone()).unwrap();
    assert!(
        editor
            .song()
            .beat(pos(0, 0, 0))
            .unwrap()
            .notes()
            .any(|note| note.fret().ok() == Some(fret(7)))
    );
    assert_eq!(editor.undo_depth(), 1, "a batch is one undo entry");
    editor.undo().unwrap();
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn removing_strings_that_hold_notes_is_disabled_and_changes_nothing() {
    // A whole note on string 6, the lowest.
    let song = testing::one_beat_with_raw_notes(&[(6, 3)]).unwrap();
    let command = Command::SetTrackStrings {
        track: TrackIndex::new(0),
        strings: 5,
    };
    assert!(!command.enabled(&song));
    let mut edited = song.clone();
    assert!(command.apply(&mut edited).is_err());
    assert!(differences(&song, &edited).is_empty());

    // With the note cleared, the same command works and undoes.
    let mut editor = Editor::new(song.clone());
    editor
        .execute(Command::ClearNote {
            at: pos(0, 0, 0),
            string: string(6),
        })
        .unwrap();
    let cleared = editor.song().clone();
    apply_then_undo(&cleared, &command);
}

#[test]
fn the_new_track_settings_survive_a_save_and_reload() {
    let mut editor = Editor::new(testing::song(&[testing::GUITAR_6], 2).unwrap());
    for command in [
        Command::SetTrackProgram {
            track: TrackIndex::new(0),
            program: 29,
        },
        Command::SetTrackCapo {
            track: TrackIndex::new(0),
            capo: 3,
        },
        Command::SetTrackStrings {
            track: TrackIndex::new(0),
            strings: 7,
        },
        Command::SetTrackStringPitch {
            track: TrackIndex::new(0),
            string: string(7),
            pitch: Pitch::new(38).unwrap(),
        },
        Command::SetTrackTuningName {
            track: TrackIndex::new(0),
            name: "Low & slow".to_owned(),
        },
    ] {
        editor.execute(command).unwrap();
    }
    assert_roundtrips_with_settings(editor.song());
    let track = editor.song().track(TrackIndex::new(0)).unwrap();
    assert_eq!(track.string_count(), 7);
    assert_eq!(track.capo().unwrap(), 3);
    assert_eq!(
        editor
            .song()
            .track_sound(TrackIndex::new(0))
            .unwrap()
            .program,
        29
    );
}

#[test]
fn adding_a_track_keeps_the_song_consistent() {
    let song = testing::song(&[testing::GUITAR_6], 3).unwrap();
    let mut editor = Editor::new(song);
    editor
        .execute(Command::InsertTrack {
            at: TrackIndex::new(1),
        })
        .unwrap();
    assert_eq!(editor.song().track_count(), 2);
    let inserted = editor.song().track(TrackIndex::new(1)).unwrap();
    assert_eq!(inserted.measures().len(), 3);
    assert!(
        inserted
            .measures()
            .all(|measure| !measure.has_notes() && measure.time_signature().is_ok())
    );
    assert!(editor.song().issues().is_empty());

    editor
        .execute(Command::DuplicateTrack {
            track: TrackIndex::new(1),
        })
        .unwrap();
    let names: Vec<String> = editor
        .song()
        .tracks()
        .map(|track| track.name().to_owned())
        .collect();
    assert_eq!(names.len(), 3);
    assert_ne!(names[1], names[2], "the copy gets its own name");

    // Moving the last track to the front keeps every measure addressable.
    let last = editor.song().track_count().saturating_sub(1);
    editor
        .execute(Command::MoveTrack {
            from: TrackIndex::new(last),
            to: TrackIndex::new(0),
        })
        .unwrap();
    assert!(editor.song().issues().is_empty());
    assert_eq!(
        editor.song().track(TrackIndex::new(0)).unwrap().index(),
        TrackIndex::new(0)
    );
}

#[test]
fn track_commands_report_impossible_requests() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    for command in [
        Command::DeleteTrack {
            track: TrackIndex::new(0),
        },
        Command::MoveTrack {
            from: TrackIndex::new(0),
            to: TrackIndex::new(1),
        },
        Command::RenameTrack {
            track: TrackIndex::new(5),
            name: "Nobody".to_owned(),
        },
        Command::SetTrackVolume {
            track: TrackIndex::new(5),
            volume: 20,
        },
    ] {
        let result = editor.execute(command.clone());
        assert!(result.is_err(), "{} should fail", command.id());
        assert_eq!(
            editor.song().track_count(),
            1,
            "{} must not change the song",
            command.id()
        );
    }
}

#[test]
fn dragging_a_volume_slider_is_one_undo_step() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let before = song
        .track_sound(TrackIndex::new(0))
        .map(|sound| sound.volume);
    let mut editor = Editor::new(song);
    for volume in [100, 80, 60, 40] {
        editor
            .execute_with_merge(
                Command::SetTrackVolume {
                    track: TrackIndex::new(0),
                    volume,
                },
                true,
            )
            .unwrap();
    }
    assert_eq!(editor.undo_depth(), 1, "one drag is one undo step");
    assert_eq!(
        editor
            .song()
            .track_sound(TrackIndex::new(0))
            .map(|sound| sound.volume),
        Some(40)
    );
    editor.undo().unwrap();
    assert_eq!(
        editor
            .song()
            .track_sound(TrackIndex::new(0))
            .map(|sound| sound.volume),
        before
    );
}

#[test]
fn two_separate_slider_drags_are_two_undo_steps() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let before = song
        .track_sound(TrackIndex::new(0))
        .map(|sound| sound.volume);
    let mut editor = Editor::new(song);
    let volume = |editor: &Editor| {
        editor
            .song()
            .track_sound(TrackIndex::new(0))
            .map(|sound| sound.volume)
    };
    // First drag: start a new entry, then merge within the drag.
    editor
        .execute_with_merge(
            Command::SetTrackVolume {
                track: TrackIndex::new(0),
                volume: 100,
            },
            false,
        )
        .unwrap();
    editor
        .execute_with_merge(
            Command::SetTrackVolume {
                track: TrackIndex::new(0),
                volume: 80,
            },
            true,
        )
        .unwrap();
    // The button is released (a merge barrier) and the next press is a second drag; the
    // commands during it ask to merge, but the barrier keeps it a separate undo step.
    editor.break_merge();
    editor
        .execute_with_merge(
            Command::SetTrackVolume {
                track: TrackIndex::new(0),
                volume: 60,
            },
            true,
        )
        .unwrap();
    editor
        .execute_with_merge(
            Command::SetTrackVolume {
                track: TrackIndex::new(0),
                volume: 40,
            },
            true,
        )
        .unwrap();
    assert_eq!(editor.undo_depth(), 2, "two drags are two undo steps");
    editor.undo().unwrap();
    assert_eq!(volume(&editor), Some(80), "undo ends the second drag");
    editor.undo().unwrap();
    assert_eq!(volume(&editor), before, "undo ends the first drag");
}

#[test]
fn a_master_drag_is_one_undo_step_and_scales_what_plays() {
    let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let own = song.track_sound(TrackIndex::new(1)).unwrap();
    let mut editor = Editor::new(song);
    for volume in [120, 100, 64] {
        editor
            .execute_with_merge(Command::SetMasterVolume { volume }, true)
            .unwrap();
    }
    assert_eq!(editor.undo_depth(), 1, "one drag is one undo step");
    let played = editor.song().played_sound(TrackIndex::new(1)).unwrap();
    assert_eq!(
        u16::from(played.volume),
        u16::from(own.volume) * 64 / u16::from(gscore_model::MASTER_UNITY)
    );
    assert_eq!(
        editor.song().track_sound(TrackIndex::new(1)).unwrap(),
        own,
        "the track's own volume stays"
    );
    editor.execute(Command::SetMasterPan { pan: 74 }).unwrap();
    assert_eq!(editor.undo_depth(), 2, "pan is a step of its own");
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(
        editor.song().master_mix(),
        gscore_model::MasterMix::default()
    );
}

#[test]
fn choosing_staves_is_undoable() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    let track = TrackIndex::new(0);
    editor
        .execute(Command::SetTrackStaves {
            track,
            staves: gscore_model::TrackStaves::NOTATION_ONLY,
        })
        .unwrap();
    assert_eq!(
        editor.song().track(track).unwrap().staves(),
        gscore_model::TrackStaves::NOTATION_ONLY
    );
    editor.undo().unwrap();
    assert_eq!(
        editor.song().track(track).unwrap().staves(),
        gscore_model::TrackStaves::NOTATION_AND_TAB
    );
}

#[test]
fn a_bar_width_is_set_for_the_song_and_for_one_staff_and_undone() {
    let song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let measure = MeasureIndex::new(0);
    let staff = gscore_model::StaffIndex::new(0);
    for track in [None, Some(TrackIndex::new(0))] {
        let command = Command::SetMeasureScale {
            track,
            staff,
            measure,
            percent: Some(150),
        };
        let mut editor = Editor::new(song.clone());
        editor.execute(command.clone()).unwrap();
        let scale = editor
            .song()
            .measure_scale(TrackIndex::new(0), staff, measure);
        assert!((scale - 1.5).abs() < 1e-6, "{scale}");
        apply_then_undo(&song, &command);
    }
    // Back to the natural width: a bar that had one loses its property.
    let mut widened = song.clone();
    let _ = widened
        .set_measure_scale(gscore_model::ScaleScope::Song, measure, Some(1.25))
        .unwrap();
    let command = Command::SetMeasureScale {
        track: None,
        staff,
        measure,
        percent: None,
    };
    let mut editor = Editor::new(widened.clone());
    editor.execute(command.clone()).unwrap();
    assert_eq!(editor.song().song_measure_scale(measure), None);
    apply_then_undo(&widened, &command);
}

#[test]
fn a_moved_beat_column_is_one_undoable_step() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let command = Command::SetBeatSpacing {
        at: pos(0, 0, 1),
        offset: Some(50),
    };
    let mut editor = Editor::new(song.clone());
    editor.execute(command.clone()).unwrap();
    let spacing = editor
        .song()
        .beat(pos(0, 0, 1))
        .and_then(|beat| beat.spacing());
    assert_eq!(spacing, Some(0.5));
    apply_then_undo(&song, &command);
    // Out of range is refused before the song changes.
    let mut editor = Editor::new(song.clone());
    assert!(
        editor
            .execute(Command::SetBeatSpacing {
                at: pos(0, 0, 0),
                offset: Some(401),
            })
            .is_err()
    );
    assert!(editor.song().beat(pos(0, 0, 0)).is_some());
}

/// Score views are added, replaced and deleted by their number, each undone in one step;
/// commands that would break the views are refused before they run.
#[test]
fn score_views_are_added_replaced_and_deleted() {
    use gscore_model::{TrackStaves, ViewTrack};
    let song = testing::song_with_notes_on_tracks(3, &[]).unwrap();
    let entry = |track: usize| ViewTrack {
        track: TrackIndex::new(track),
        staves: TrackStaves::TAB_ONLY,
    };
    let set = |view: usize, name: &str, tracks: Vec<ViewTrack>| Command::SetScoreView {
        view,
        name: name.to_owned(),
        tracks,
        hide_empty_staves: false,
    };
    apply_then_undo(&song, &set(0, "Drums", vec![entry(2)]));
    apply_then_undo(
        &song,
        &Command::SetTrackVisible {
            track: TrackIndex::new(1),
            visible: false,
        },
    );

    let mut editor = Editor::new(song.clone());
    editor.execute(set(0, "Drums", vec![entry(2)])).unwrap();
    editor
        .execute(set(1, "Guitars", vec![entry(1), entry(0)]))
        .unwrap();
    editor
        .execute(set(0, "Kit", vec![entry(2), entry(0)]))
        .unwrap();
    let names: Vec<String> = editor
        .song()
        .score_views()
        .into_iter()
        .map(|view| view.name)
        .collect();
    assert_eq!(names, ["Kit", "Guitars"]);
    apply_then_undo(editor.song(), &Command::DeleteScoreView { view: 0 });
    for refused in [
        set(3, "Gap", vec![entry(0)]),
        set(2, "kit", vec![entry(0)]),
        set(2, "Empty", Vec::new()),
        set(2, "Twice", vec![entry(0), entry(0)]),
        set(2, "Missing", vec![entry(3)]),
        Command::DeleteScoreView { view: 2 },
    ] {
        assert!(
            editor.execute(refused.clone()).is_err(),
            "{}",
            refused.to_line()
        );
    }
    assert_eq!(editor.song().score_views().len(), 2);
}

/// A track's short name is set and undone; one longer than the limit is refused.
#[test]
fn a_tracks_short_name_is_set_and_undone() {
    let song = testing::song_with_notes_on_tracks(2, &[]).unwrap();
    apply_then_undo(
        &song,
        &Command::SetTrackShortName {
            track: TrackIndex::new(1),
            short_name: "vln.".to_owned(),
        },
    );
    let mut editor = Editor::new(song);
    let long = Command::SetTrackShortName {
        track: TrackIndex::new(0),
        short_name: "x".repeat(gscore_model::MAX_SHORT_NAME_CHARS + 1),
    };
    assert!(editor.execute(long).is_err());
}

fn set_fret(beat: usize, value: u8) -> Command {
    Command::SetFret {
        at: pos(0, 0, beat),
        string: string(1),
        fret: fret(value),
    }
}

#[test]
fn undoing_back_to_a_state_gives_its_content_mark_again() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    let opened = editor.content_mark();
    editor.execute(set_fret(0, 5)).unwrap();
    let one = editor.content_mark();
    assert_ne!(one, opened);
    editor.execute(set_fret(1, 7)).unwrap();
    let two = editor.content_mark();
    assert_ne!(two, one);
    editor.undo().unwrap();
    assert_eq!(
        editor.content_mark(),
        one,
        "undo returns to the state's mark"
    );
    editor.undo().unwrap();
    assert_eq!(
        editor.content_mark(),
        opened,
        "all the way back to the opened song"
    );
    editor.redo().unwrap();
    editor.redo().unwrap();
    assert_eq!(
        editor.content_mark(),
        two,
        "redo brings the same state back"
    );
    // A failed command changes nothing.
    let failed = editor.execute(Command::SetFret {
        at: pos(0, 0, 99),
        string: string(1),
        fret: fret(1),
    });
    assert!(failed.is_err());
    assert_eq!(editor.content_mark(), two);
}

#[test]
fn a_new_edit_after_undo_never_reuses_an_old_mark() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    editor.execute(set_fret(0, 5)).unwrap();
    let five = editor.content_mark();
    editor.undo().unwrap();
    // The same edit again is a new history entry, but the same song: a different mark is
    // fine (it errs towards "unsaved"); the old one must never come back.
    editor.execute(set_fret(0, 7)).unwrap();
    assert_ne!(editor.content_mark(), five);
}

#[test]
fn a_merged_drag_step_changes_the_mark() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::new(song);
    let volume = |volume| Command::SetTrackVolume {
        track: TrackIndex::new(0),
        volume,
    };
    editor.execute_with_merge(volume(100), true).unwrap();
    let first = editor.content_mark();
    assert!(
        editor.execute_with_merge(volume(80), true).unwrap(),
        "merged"
    );
    assert_ne!(
        editor.content_mark(),
        first,
        "the song changed although the history did not grow"
    );
}

#[test]
fn trimming_the_history_moves_the_state_undo_can_reach() {
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut editor = Editor::with_history_limit(song, 1);
    let opened = editor.content_mark();
    editor.execute(set_fret(0, 1)).unwrap();
    let after_first = editor.content_mark();
    editor.execute(set_fret(1, 2)).unwrap();
    editor.undo().unwrap();
    // Only one step can be undone: the song is the one after the first edit, not the
    // opened one.
    assert_eq!(editor.content_mark(), after_first);
    assert_ne!(editor.content_mark(), opened);
}
