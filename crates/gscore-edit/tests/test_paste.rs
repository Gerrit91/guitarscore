//! Cross-track paste boundaries, imported curves and replay of copied ties.
#![allow(unused_crate_dependencies)]
#![allow(clippy::unwrap_used)]

mod common;

use gscore_edit::{Action, ActionId, BeatSpot, Command, Cursor, Selection, TabEditor};
use gscore_model::{
    BeatIndex, BeatPosition, BendPoint, Fret, MeasureIndex, NoteKind, StaffIndex, StringNumber,
    TrackIndex, VoiceIndex, differences,
    testing::{self, GUITAR_6},
};

fn at(track: usize, bar: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(0),
        voice: VoiceIndex::new(0),
        measure: MeasureIndex::new(bar),
        beat: BeatIndex::new(beat),
    }
}

fn undo(editor: &mut TabEditor, before: &gscore_model::Song) {
    assert_eq!(editor.undo_depth(), 1);
    assert!(editor.perform(Action::Plain(ActionId::Undo), 0).is_ok());
    assert!(differences(before, editor.song()).is_empty());
}

#[test]
fn a_late_incompatible_string_rolls_back_the_whole_paste() {
    let mut song = testing::song(&[GUITAR_6, testing::BASS_4], 2).unwrap();
    for (pos, string) in [(at(0, 0, 0), 1), (at(0, 1, 1), 6), (at(1, 1, 1), 2)] {
        let _ = song
            .set_note(
                pos,
                StringNumber::new(string).unwrap(),
                Fret::new(4).unwrap(),
            )
            .unwrap();
    }
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let bars = |track| Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(1),
        track: Some(TrackIndex::new(track)),
    };
    editor.set_selection(Some(bars(0)));
    editor.copy_selection().unwrap();
    let target = Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(0),
        track: Some(TrackIndex::new(1)),
    };
    editor.set_selection(Some(target));
    assert!(editor.paste_clipboard().is_err());
    assert_eq!(editor.selection(), Some(target));
    assert_eq!(editor.undo_depth(), 0);
    assert!(editor.last_command().is_none());
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn a_fourth_voice_crosses_empty_voice_slots_and_replays() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 1).unwrap();
    let pos = BeatPosition {
        voice: VoiceIndex::new(3),
        ..at(0, 0, 0)
    };
    let _ = song.insert_beat(pos, common::note(4)).unwrap();
    let _ = song
        .set_note(pos, StringNumber::new(3).unwrap(), Fret::new(7).unwrap())
        .unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    editor.set_selection(Some(Selection::Measures {
        anchor: pos.measure,
        focus: pos.measure,
        track: Some(pos.track),
    }));
    editor.copy_selection().unwrap();
    editor.set_selection(None);
    editor.set_track(TrackIndex::new(1));
    editor.paste_clipboard().unwrap();
    let expected = testing::with_copied_voices(&song, pos.track, TrackIndex::new(1), 0..1).unwrap();
    assert!(differences(&expected, editor.song()).is_empty());
    let mut replayed = song.clone();
    let line = editor.last_command().unwrap().to_line();
    let _ = gscore_edit::parse_line(&line)
        .unwrap()
        .unwrap()
        .apply(&mut replayed)
        .unwrap();
    assert!(differences(&expected, &replayed).is_empty());
    undo(&mut editor, &song);
}

#[test]
fn copied_curves_keep_their_pitch_and_time_or_fail_atomically() {
    for (offset, end) in [(6, 4), (6, 0), (6, 5), (2, 3), (6, 49), (13, 4)] {
        let song = testing::imported_curves(offset, end).unwrap();
        let mut source = TabEditor::new(song.clone(), TrackIndex::new(0));
        if end == 49 || offset == 13 {
            assert!(source.cut_selection().is_err());
            assert_eq!(source.undo_depth(), 0);
            assert!(differences(&song, source.song()).is_empty());
            continue;
        }
        source.copy_selection().unwrap();
        let before = testing::song(&[GUITAR_6], 1).unwrap();
        let mut editor = TabEditor::new(before.clone(), TrackIndex::new(0));
        editor.set_clipboard(source.clipboard());
        let result = editor.paste_clipboard();
        result.unwrap();
        let expected = [
            BendPoint {
                position: 0,
                value: 0,
            },
            BendPoint {
                position: 6,
                value: 4,
            },
            BendPoint {
                position: offset,
                value: end,
            },
        ];
        let line = editor.last_command().unwrap().to_line();
        let mut replayed = before.clone();
        let _ = gscore_edit::parse_line(&line)
            .unwrap()
            .unwrap()
            .apply(&mut replayed)
            .unwrap();
        for result in [editor.song(), &replayed] {
            let beat = result.beat(at(0, 0, 0)).unwrap();
            assert_eq!(
                beat.notes().next().unwrap().bend_shape().unwrap().points,
                expected
            );
            assert_eq!(beat.whammy_shape().unwrap().points, expected);
        }
        assert_eq!(
            source
                .song()
                .beat(at(0, 0, 0))
                .unwrap()
                .whammy_shape()
                .unwrap()
                .points
                .len(),
            3
        );
        undo(&mut editor, &before);
    }
}

#[test]
fn a_copied_tie_cannot_fill_the_gap_back_to_an_unrelated_note() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 4).unwrap();
    let string = StringNumber::new(1).unwrap();
    let tie = Command::PasteTie {
        at: at(0, 2, 0),
        string,
    };
    assert!(tie.apply(&mut song).is_err());
    let _ = song
        .set_note(at(1, 0, 0), string, Fret::new(3).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 2, 0), string, Fret::new(9).unwrap())
        .unwrap();
    common::apply_then_undo(&song, &tie);
    let _ = tie.apply(&mut song).unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let bar = |track| Selection::Measures {
        track: Some(TrackIndex::new(track)),
        anchor: MeasureIndex::new(2),
        focus: MeasureIndex::new(2),
    };
    editor.set_selection(Some(bar(0)));
    editor.copy_selection().unwrap();
    editor.set_selection(Some(bar(1)));
    editor.paste_clipboard().unwrap();
    let mut expected = song.clone();
    let _ = expected
        .set_note(at(1, 2, 0), string, Fret::new(9).unwrap())
        .unwrap();
    let _ = expected.paste_tie(at(1, 2, 0), string).unwrap();
    assert!(differences(&expected, editor.song()).is_empty());
    undo(&mut editor, &song);
}

#[test]
fn a_pickup_and_a_partial_last_bar_leave_both_neighbors_alone() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 3).unwrap();
    let string = StringNumber::new(1).unwrap();
    for (pos, fret) in [
        (at(0, 0, 3), 5),
        (at(0, 1, 0), 5),
        (at(0, 2, 0), 7),
        (at(1, 0, 2), 8),
        (at(1, 2, 1), 9),
    ] {
        let _ = song
            .set_note(pos, string, Fret::new(fret).unwrap())
            .unwrap();
    }
    let _ = song.set_note_tie(at(0, 1, 0), string, true).unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let spot = |pos: BeatPosition| BeatSpot {
        measure: pos.measure,
        beat: pos.beat,
    };
    let first = at(0, 0, 3);
    editor.set_selection(Some(Selection::Beats {
        track: first.track,
        staff: first.staff,
        voice: first.voice,
        anchor: spot(at(0, 2, 0)),
        focus: spot(first),
    }));
    editor.copy_selection().unwrap();
    editor.set_selection(None);
    editor.set_cursor(Cursor {
        track: TrackIndex::new(1),
        beat: first.beat,
        ..editor.cursor()
    });
    editor.paste_clipboard().unwrap();
    let saved = common::reloaded(editor.song());
    for result in [editor.song(), &saved] {
        for (m, b, fret, kind) in [
            (0, 2, 8, NoteKind::Normal),
            (0, 3, 5, NoteKind::Normal),
            (1, 0, 5, NoteKind::Tie),
            (2, 0, 7, NoteKind::Normal),
            (2, 1, 9, NoteKind::Normal),
        ] {
            let note = result.beat(at(1, m, b)).unwrap().notes().next().unwrap();
            assert_eq!((note.fret().unwrap().get(), note.kind()), (fret, kind));
        }
    }
    undo(&mut editor, &song);
}

/// `(bar, place in thousandths, value, gradual)`.
type Points = Vec<(usize, u16, u32, bool)>;

const VOLUME: gscore_model::MixTarget = gscore_model::MixTarget::Volume;

fn thousandths(position: f32) -> u16 {
    (position * 1000.0).round() as u16
}

fn volumes(song: &gscore_model::Song, track: usize) -> Points {
    let bars = (0..song.measure_count()).map(MeasureIndex::new);
    let points = bars.flat_map(|bar| {
        let points = song.mix_points(TrackIndex::new(track), bar).into_iter();
        points.map(move |p| {
            (
                bar.get(),
                thousandths(p.position),
                p.value.into(),
                p.gradual,
            )
        })
    });
    points.collect()
}

fn master_volumes(song: &gscore_model::Song) -> Points {
    let points = song.master_points(VOLUME).into_iter();
    points
        .map(|(bar, p)| {
            (
                bar.get(),
                thousandths(p.position),
                p.value.into(),
                p.gradual,
            )
        })
        .collect()
}

fn tempos(song: &gscore_model::Song) -> Points {
    let changes = song.tempo_changes().into_iter();
    changes
        .map(|c| (c.measure.get(), c.place, c.tempo, c.gradual))
        .filter(|&(bar, place, ..)| (bar, place) != (0, 0))
        .collect()
}

fn sounds(song: &gscore_model::Song, track: usize) -> Vec<(usize, u16, usize)> {
    let bars = (0..song.measure_count()).map(MeasureIndex::new);
    let switches = bars.flat_map(|bar| {
        let switches = song.sound_switches(TrackIndex::new(track), bar).into_iter();
        switches.map(move |s| (bar.get(), thousandths(s.position), s.sound))
    });
    switches.collect()
}

fn mix(track: usize, bar: usize, position: u16, value: u8, gradual: bool) -> Command {
    Command::SetMixPoint {
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(bar),
        position,
        target: VOLUME,
        value,
        gradual,
    }
}

fn master(bar: usize, position: u16, value: u8) -> Command {
    Command::SetMasterPoint {
        measure: MeasureIndex::new(bar),
        position,
        target: VOLUME,
        value,
        gradual: false,
    }
}

/// Two guitars of eight bars with `commands` done, and nothing to undo.
#[allow(clippy::unwrap_used)]
fn eight_bars(commands: &[Command]) -> TabEditor {
    let song = testing::song(&[GUITAR_6, GUITAR_6], 8).unwrap();
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    for command in commands {
        editor.execute_command(command.clone()).unwrap();
    }
    TabEditor::new(editor.song().clone(), TrackIndex::new(0))
}

#[allow(clippy::unwrap_used)]
fn copy_bars(editor: &mut TabEditor, first: usize, last: usize, track: Option<usize>) {
    editor.set_selection(Some(Selection::Measures {
        anchor: MeasureIndex::new(first),
        focus: MeasureIndex::new(last),
        track: track.map(TrackIndex::new),
    }));
    editor.copy_selection().unwrap();
}

/// Copied bars keep the volume a change before them set, and what follows a paste keeps its
/// own; inserted, twice, and undone.
#[test]
fn inserted_bars_sound_as_copied_and_the_rest_as_before() {
    let mut editor = eight_bars(&[
        mix(0, 1, 0, 40, false),
        mix(0, 3, 500, 90, false),
        mix(1, 6, 0, 20, false),
        master(2, 250, 60),
        master(5, 0, 110),
    ]);
    let before = editor.song().clone();
    // Bars 3 and 4: the volume is 40 from bar 2 on, then 90.
    copy_bars(&mut editor, 2, 3, None);
    let options = gscore_edit::PasteOptions::default().with_copies(2);
    editor
        .paste_measures_inserting_with(MeasureIndex::new(7), options)
        .unwrap();
    let song = editor.song();
    let own = [(1, 0, 40, false), (3, 500, 90, false)];
    let pasted = [
        (7, 0, 40, false),
        (8, 500, 90, false),
        (9, 0, 40, false),
        (10, 500, 90, false),
    ];
    // The last bar was at 90 before, as the pasted ones end.
    assert_eq!(volumes(song, 0), [&own[..], &pasted[..]].concat());
    // The other track: the copied bars are at its mixer's volume, its last bar at 20.
    let start = song.track_sound(TrackIndex::new(1)).unwrap().volume.into();
    assert_eq!(
        volumes(song, 1),
        [(6, 0, 20, false), (7, 0, start, false), (11, 0, 20, false)]
    );
    let start = song.master_mix().volume.into();
    assert_eq!(
        master_volumes(song),
        [
            (2, 250, 60, false),
            (5, 0, 110, false),
            (7, 0, start, false),
            (7, 250, 60, false),
            (9, 0, start, false),
            (9, 250, 60, false),
            (11, 0, 110, false),
        ]
    );
    undo(&mut editor, &before);
}

#[test]
fn a_ramp_crosses_a_short_measure_in_less_time() {
    let mut editor = eight_bars(&[
        mix(0, 1, 0, 20, true),
        Command::SetTimeSignatureHere {
            measure: MeasureIndex::new(1),
            numerator: 2,
            denominator: 4,
        },
        mix(0, 3, 0, 110, false),
    ]);
    copy_bars(&mut editor, 2, 2, None);
    editor
        .paste_measures_inserting(MeasureIndex::new(7))
        .unwrap();
    assert!(volumes(editor.song(), 0).contains(&(7, 0, 50, true)));
}

#[test]
fn a_copied_slice_of_a_ramp_keeps_both_endpoints() {
    let mut editor = eight_bars(&[mix(0, 1, 0, 20, true), mix(0, 5, 0, 100, false)]);
    let before = editor.song().clone();
    copy_bars(&mut editor, 2, 2, None);
    editor
        .paste_measures_inserting(MeasureIndex::new(7))
        .unwrap();
    assert_eq!(
        volumes(editor.song(), 0),
        [
            (1, 0, 20, true),
            (5, 0, 100, false),
            (7, 0, 40, true),
            (7, 1000, 60, false),
            (8, 0, 100, false),
        ]
    );
    undo(&mut editor, &before);
}

/// Written over other bars, the changes there go, and the value after them stays; without
/// the option they are left alone.
#[test]
fn overwritten_bars_take_the_copied_changes_only_when_asked() {
    let changes = [
        mix(0, 1, 333, 30, true),
        mix(0, 2, 0, 50, false),
        mix(0, 5, 667, 80, false),
        master(5, 0, 90),
    ];
    let mut editor = eight_bars(&changes);
    let before = editor.song().clone();
    copy_bars(&mut editor, 1, 1, Some(0));
    let without = gscore_edit::PasteOptions {
        automations: false,
        ..gscore_edit::PasteOptions::default()
    };
    let at = MeasureIndex::new(5);
    editor.paste_measures_overwriting_with(at, without).unwrap();
    assert_eq!(volumes(editor.song(), 0), volumes(&before, 0));
    editor.undo().unwrap();

    copy_bars(&mut editor, 1, 1, Some(0));
    editor.paste_measures_overwriting(at).unwrap();
    let start = before
        .track_sound(TrackIndex::new(0))
        .unwrap()
        .volume
        .into();
    assert_eq!(
        volumes(editor.song(), 0),
        [
            (1, 333, 30, true),
            (2, 0, 50, false),
            (5, 0, start, false),
            (5, 333, 30, true),
            (5, 1000, 50, false),
            (6, 0, 80, false),
        ]
    );
    // One track's bars leave the master alone.
    assert_eq!(master_volumes(editor.song()), [(5, 0, 90, false)]);
    undo(&mut editor, &before);

    // Ctrl+V does the same, here into the other track.
    copy_bars(&mut editor, 1, 1, Some(0));
    editor.set_selection(Some(Selection::Measures {
        anchor: at,
        focus: at,
        track: Some(TrackIndex::new(1)),
    }));
    editor.paste_clipboard().unwrap();
    let there = volumes(editor.song(), 1);
    assert_eq!(there[0], (5, 333, 30, true), "{there:?}");
    assert_eq!(volumes(editor.song(), 0), volumes(&before, 0));
}

/// Nothing changes in bars without automation: no points appear.
#[test]
fn a_paste_without_automation_writes_none() {
    let mut editor = eight_bars(&[]);
    copy_bars(&mut editor, 1, 2, None);
    editor
        .paste_measures_inserting(MeasureIndex::new(4))
        .unwrap();
    assert!(volumes(editor.song(), 0).is_empty());
    assert!(master_volumes(editor.song()).is_empty());
    assert!(sounds(editor.song(), 0).is_empty());
    assert!(tempos(editor.song()).is_empty());
}

/// A tempo within a bar and a gradual one come along, and those written over go.
#[test]
fn tempo_changes_anywhere_in_a_bar_are_pasted() {
    let tempo = |bar: usize, position, tempo, gradual| Command::SetTempoPoint {
        measure: MeasureIndex::new(bar),
        position,
        tempo,
        gradual,
    };
    let mut editor = eight_bars(&[
        tempo(1, 0, 100, true),
        tempo(1, 375, 140, false),
        tempo(5, 0, 80, false),
        tempo(5, 500, 200, true),
    ]);
    let before = editor.song().clone();
    copy_bars(&mut editor, 1, 1, None);
    editor
        .paste_measures_overwriting(MeasureIndex::new(5))
        .unwrap();
    assert_eq!(
        tempos(editor.song()),
        [
            (1, 0, 100, true),
            (1, 375, 140, false),
            (5, 0, 100, true),
            (5, 375, 140, false),
        ]
    );
    undo(&mut editor, &before);
}

/// Sound changes go along to the same track, and to another one only for the sounds it has.
#[test]
fn sound_changes_are_pasted_where_the_track_has_the_sound() {
    let add = |track: usize, name: &str| Command::AddTrackSound {
        track: TrackIndex::new(track),
        name: name.to_owned(),
        program: Some(30),
        path: None,
    };
    let switch = |bar: usize, position, sound| Command::SetSoundSwitch {
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(bar),
        position,
        sound,
        value: None,
    };
    let mut editor = eight_bars(&[
        add(0, "Lead"),
        add(0, "Clean"),
        add(1, "Clean"),
        switch(1, 0, 2),
        switch(2, 500, 3),
        switch(3, 0, 1),
    ]);
    let before = editor.song().clone();
    copy_bars(&mut editor, 2, 2, Some(0));
    editor
        .paste_measures_inserting(MeasureIndex::new(6))
        .unwrap();
    assert_eq!(
        sounds(editor.song(), 0)[3..],
        [(6, 0, 1), (6, 500, 2), (7, 0, 0)]
    );
    undo(&mut editor, &before);

    copy_bars(&mut editor, 2, 2, Some(0));
    let at = MeasureIndex::new(6);
    editor.set_selection(Some(Selection::Measures {
        anchor: at,
        focus: at,
        track: Some(TrackIndex::new(1)),
    }));
    editor.paste_clipboard().unwrap();
    // The second track has no "Lead"; its "Clean" is its second sound.
    let there = sounds(editor.song(), 1);
    assert!(there.contains(&(6, 500, 1)), "{there:?}");
    assert_eq!(there.last(), Some(&(7, 0, 0)));
}

#[test]
fn copied_bars_bring_their_sustain_pedal() {
    use gscore_model::{PedalSpan, PedalSpot};
    let span = |from: (usize, f32), to: (usize, f32)| PedalSpan {
        start: PedalSpot::new(from.0, from.1),
        end: PedalSpot::new(to.0, to.1),
    };
    let track = TrackIndex::new(0);
    let pedal = |from: usize, to: usize| {
        gscore_edit::pedal_command(track, span((from, 0.5), (to, 0.5)), true)
    };
    let mut editor = eight_bars(&[pedal(0, 2), pedal(5, 7)]);
    // The second bar is held all through; pasted over the seventh, the pedal there is cut.
    copy_bars(&mut editor, 1, 1, Some(0));
    editor
        .paste_measures_overwriting(MeasureIndex::new(6))
        .unwrap();
    assert_eq!(
        editor.song().pedal_spans(track),
        [
            span((0, 0.5), (2, 0.5)),
            span((5, 0.5), (5, 1.0)),
            span((6, 0.0), (6, 1.0)),
            span((7, 0.0), (7, 0.5)),
        ]
    );
    // A bar without a pedal takes it away.
    copy_bars(&mut editor, 3, 3, Some(0));
    editor
        .paste_measures_overwriting(MeasureIndex::new(6))
        .unwrap();
    assert_eq!(editor.song().pedal_spans(track).len(), 3);
}

/// Whole bars go into one voice and leave the other voices, the tempo and the automation
/// there alone.
#[test]
fn bars_are_pasted_into_one_voice_beside_the_others() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 2).unwrap();
    let mut put = |pos, string, fret| {
        let string = StringNumber::new(string).unwrap();
        let _ = song
            .set_note(pos, string, Fret::new(fret).unwrap())
            .unwrap();
    };
    put(at(0, 0, 0), 1, 5);
    put(at(0, 1, 0), 1, 7);
    put(at(1, 0, 0), 6, 3);
    put(at(1, 1, 0), 6, 1);
    let frets = |song: &gscore_model::Song, bar: usize, voice: usize| -> Vec<u8> {
        let pos = BeatPosition {
            voice: VoiceIndex::new(voice),
            ..at(0, bar, 0)
        };
        let beat = song.beat(pos);
        let notes = beat.iter().flat_map(|beat| beat.notes());
        notes.map(|note| note.fret().unwrap().get()).collect()
    };
    for voice in 1..4 {
        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
        copy_bars(&mut editor, 0, 1, Some(1));
        editor.set_selection(None);
        editor.set_cursor(Cursor::start(TrackIndex::new(0)));
        let options = gscore_edit::PasteOptions {
            into_voice: Some(VoiceIndex::new(voice)),
            ..gscore_edit::PasteOptions::default()
        };
        let start = MeasureIndex::new(0);
        editor
            .paste_measures_overwriting_with(start, options)
            .unwrap();
        let now = editor.song();
        assert_eq!((frets(now, 0, 0), frets(now, 0, voice)), (vec![5], vec![3]));
        assert_eq!((frets(now, 1, 0), frets(now, 1, voice)), (vec![7], vec![1]));
        assert_eq!(editor.cursor().voice.get(), voice);
        // Now two voices have notes: they cannot go into one.
        copy_bars(&mut editor, 0, 1, Some(0));
        let refused = editor.paste_measures_overwriting_with(start, options);
        assert!(refused.unwrap_err().to_string().contains("several voices"));
        undo(&mut editor, &song);
    }
}

/// Two guitars, the second tuned a tone lower, and a bar of the first's notes `(string, fret)`.
fn two_tunings(from: usize, notes: &[(u8, u8)]) -> TabEditor {
    const D_STANDARD: [i8; 6] = [62, 57, 53, 48, 43, 38];
    let mut song = testing::song(&[GUITAR_6, &D_STANDARD], 2).unwrap();
    for (beat, (string, fret)) in notes.iter().enumerate() {
        let string = StringNumber::new(*string).unwrap();
        let fret = Fret::new(*fret).unwrap();
        let _ = song.set_note(at(from, 0, beat), string, fret).unwrap();
    }
    TabEditor::new(song, TrackIndex::new(0))
}

fn one_bar(track: usize, bar: usize) -> Selection {
    Selection::Measures {
        anchor: MeasureIndex::new(bar),
        focus: MeasureIndex::new(bar),
        track: Some(TrackIndex::new(track)),
    }
}

/// String, fret and pitch of the first `count` beats' notes.
fn frets(editor: &TabEditor, track: usize, bar: usize, count: usize) -> Vec<(u8, i16, u8)> {
    let song = editor.song();
    let view = song.track(TrackIndex::new(track)).unwrap();
    let beats = (0..count).map(|beat| {
        let beat = song.beat(at(track, bar, beat)).unwrap();
        let note = beat.notes().next().unwrap();
        let pitch = view.sounding_pitch(&note).unwrap().get();
        (
            note.string().unwrap().get(),
            note.steps_from_open().unwrap(),
            pitch,
        )
    });
    beats.collect()
}

#[test]
fn bars_keep_their_pitch_on_a_guitar_tuned_lower() {
    use gscore_edit::{PasteOptions, SamePitch};
    let mut editor = two_tunings(0, &[(6, 0), (5, 2)]);
    let before = editor.song().clone();
    let heard = frets(&editor, 0, 0, 2);
    editor.set_selection(Some(one_bar(0, 0)));
    editor.copy_selection().unwrap();
    assert_eq!(editor.same_pitch(), SamePitch::SameStrings);
    editor.set_selection(Some(one_bar(1, 1)));
    assert_eq!(editor.same_pitch(), SamePitch::Refretted { below: 0 });
    let options = PasteOptions {
        keep_pitch: true,
        ..PasteOptions::default()
    };
    let bar = MeasureIndex::new(1);
    editor
        .paste_measures_overwriting_with(bar, options)
        .unwrap();
    let there = frets(&editor, 1, 1, 2);
    assert_eq!(there, [(6, 2, 40), (5, 4, 47)]);
    assert!(there.iter().zip(&heard).all(|(now, was)| now.2 == was.2));
    undo(&mut editor, &before);
    // Without the option the frets stay, as before.
    editor.set_selection(Some(one_bar(1, 1)));
    editor.paste_clipboard().unwrap();
    assert_eq!(frets(&editor, 1, 1, 2), [(6, 0, 38), (5, 2, 45)]);
}

#[test]
fn notes_below_the_strings_are_pasted_as_negative_frets_and_copied_again() {
    use gscore_edit::SamePitch;
    let mut editor = two_tunings(1, &[(6, 0), (6, 1), (6, 2)]);
    let spot = |beat| BeatSpot {
        measure: MeasureIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let beats = |track| Selection::Beats {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(0),
        voice: VoiceIndex::new(0),
        anchor: spot(0),
        focus: spot(2),
    };
    editor.set_selection(Some(beats(1)));
    editor.copy_selection().unwrap();
    editor.set_selection(Some(beats(0)));
    assert_eq!(editor.same_pitch(), SamePitch::Refretted { below: 2 });
    editor.paste_keeping_pitch().unwrap();
    let low = [(6, -2, 38), (6, -1, 39), (6, 0, 40)];
    assert_eq!(frets(&editor, 0, 0, 3), low);
    // The command is replayed from the journal as it was.
    let line = editor.last_command().unwrap().to_line();
    assert_eq!(
        gscore_edit::parse_line(&line).unwrap(),
        editor.last_command().cloned()
    );
    // Such a note can be copied as any other.
    editor.copy_selection().unwrap();
    editor.set_selection(None);
    editor.set_cursor(Cursor {
        measure: MeasureIndex::new(1),
        ..editor.cursor()
    });
    editor.paste_clipboard().unwrap();
    assert_eq!(frets(&editor, 0, 1, 3), low);
}
