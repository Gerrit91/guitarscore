//! Copying, cutting and pasting with several cursors.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

use gscore_edit::{Action, ActionId, BeatSpot, Command, Cursor, Outcome, Selection, TabEditor};
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{
    BeatIndex, Fret, MeasureIndex, NoteEffect, NoteKind, NoteValue, Song, StringNumber, TrackIndex,
    VoiceIndex, differences,
};

fn spot(measure: usize, beat: usize, string: u8) -> Cursor {
    Cursor {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(beat),
        string,
        ..Cursor::start(TrackIndex::new(0))
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

/// Writes `bar` in place of the first voice of measure `measure`: `1:5+3:7/4` for notes on
/// strings 1 and 3, `-/2` for a rest.
fn write(song: &mut Song, measure: usize, bar: &str) {
    let at = |beat| spot(measure, beat, 1).position();
    while song.beat(at(0)).is_some() {
        let _ = song.delete_beat(at(0)).unwrap();
    }
    for (index, beat) in bar.split_whitespace().enumerate() {
        let (notes, value) = beat.split_once('/').unwrap();
        let (value, triplet) = match value.strip_suffix('t') {
            Some(value) => (value, Some((3, 2))),
            None => (value, None),
        };
        let value = NoteValue::new(value.parse().unwrap(), 0, triplet).unwrap();
        let _ = song.insert_beat(at(index), value).unwrap();
        for note in notes.split('+').filter(|note| *note != "-") {
            let (on, fret) = note.split_once(':').unwrap();
            let fret = Fret::new(fret.parse().unwrap()).unwrap();
            let on = string(on.parse().unwrap());
            let _ = song.set_note(at(index), on, fret).unwrap();
        }
    }
}

/// A bar as [`write`] takes it.
fn read(song: &Song, measure: usize) -> String {
    let staff = song.track(TrackIndex::new(0)).unwrap();
    let bar = staff.measure(MeasureIndex::new(measure)).unwrap();
    let beats = bar.voice(VoiceIndex::new(0)).unwrap().beats().map(|beat| {
        let mut notes: Vec<_> = beat
            .notes()
            .map(|note| {
                let fret = note.fret().unwrap().get();
                format!("{}:{fret}", note.string().unwrap().get())
            })
            .collect();
        notes.sort();
        if notes.is_empty() {
            notes.push("-".to_owned());
        }
        let value = beat.note_value().unwrap();
        let dots = ".".repeat(value.dots().into());
        let tuplet = if value.tuplet().is_some() { "t" } else { "" };
        format!("{}/{}{dots}{tuplet}", notes.join("+"), value.value())
    });
    beats.collect::<Vec<_>>().join(" ")
}

fn editor(bars: &[&str]) -> TabEditor {
    let mut song = testing::song(&[GUITAR_6], bars.len()).unwrap();
    for (measure, bar) in bars.iter().enumerate() {
        write(&mut song, measure, bar);
    }
    TabEditor::new(song, TrackIndex::new(0))
}

fn go(editor: &mut TabEditor, places: &[Cursor]) {
    editor.keep_one_cursor();
    editor.set_cursor(places[0]);
    for place in &places[1..] {
        editor.toggle_cursor(*place);
    }
}

fn plain(editor: &mut TabEditor, id: ActionId) -> Outcome {
    editor.perform(Action::Plain(id), 0).unwrap()
}

fn copied(editor: &mut TabEditor, places: &[Cursor]) {
    let before = editor.song().clone();
    go(editor, places);
    assert_eq!(plain(editor, ActionId::Copy), Outcome::Nothing);
    assert!(differences(&before, editor.song()).is_empty());
    assert_eq!(editor.cursors().len(), places.len());
}

const FOUR: &str = "1:1+3:5/4 1:2+3:6/4 1:3+3:7/4 1:4+3:8/4";

#[test]
fn as_many_cursors_take_one_note_each_on_their_strings() {
    let mut editor = editor(&[FOUR, "2:9/4 2:9/4 2:9/4 2:9/4"]);
    copied(&mut editor, &[spot(0, 0, 1), spot(0, 2, 3)]);
    assert_eq!(editor.clipboard_text().unwrap(), "GuitarScore: 2 notes");
    let before = editor.song().clone();
    let places = [spot(1, 1, 1), spot(1, 3, 4)];
    go(&mut editor, &places);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 1), "2:9/4 1:1+2:9/4 2:9/4 2:9+4:7/4");
    let mut now = editor.cursors();
    now.sort_by_key(|cursor| cursor.beat);
    assert_eq!(now, places);
    // One undo step.
    editor.undo().unwrap();
    assert!(differences(&before, editor.song()).is_empty());
    assert_eq!(editor.cursors().len(), 2);
}

#[test]
fn a_note_brings_its_effects_and_its_length() {
    let mut editor = editor(&["1:5/8 1:7/8 -/4 -/2", "1:3+2:9/4 -/4 1:3/2"]);
    let vibrato = Command::SetNoteEffect {
        at: spot(0, 0, 1).position(),
        string: string(1),
        effect: NoteEffect::LetRing(true),
    };
    editor.execute_command(vibrato).unwrap();
    copied(&mut editor, &[spot(0, 0, 1), spot(0, 1, 1)]);
    go(&mut editor, &[spot(1, 0, 1), spot(1, 2, 1)]);
    plain(&mut editor, ActionId::Paste);
    // The other note of the beat stays, and the beat is as long as the copied one.
    assert_eq!(read(editor.song(), 1), "1:5+2:9/8 -/4 1:7/8");
    let rings = |beat| {
        let at = spot(1, beat, 1).position();
        let beat = editor.song().beat(at).unwrap();
        let mut notes = beat
            .notes()
            .filter(|note| note.string().unwrap().get() == 1);
        notes.next().unwrap().is_let_ring()
    };
    assert_eq!([rings(0), rings(2)], [true, false]);
}

#[test]
fn one_cursor_takes_them_as_far_apart_as_they_were() {
    // Onto notes, into an empty bar, and across the bar line past the song's end.
    let mut editor = editor(&[FOUR, "2:9/4 2:9/4 2:9/4 2:9/4", "-/1"]);
    let places = [spot(0, 0, 1), spot(0, 2, 3), spot(0, 3, 1)];
    copied(&mut editor, &places);
    go(&mut editor, &[spot(1, 0, 6)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(
        read(editor.song(), 1),
        "1:1+2:9/4 2:9/4 2:9+3:7/4 1:4+2:9/4"
    );
    assert_eq!(editor.cursors(), [spot(1, 0, 6)]);
    go(&mut editor, &[spot(2, 0, 1)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 2), "1:1/4 -/4 3:7/4 1:4/4");
    go(&mut editor, &[spot(2, 2, 1)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 2), "1:1/4 -/4 1:1+3:7/4 1:4/4");
    assert_eq!(read(editor.song(), 3), "3:7/4 1:4/4 -/2");
    editor.undo().unwrap();
    assert_eq!(editor.song().measure_count(), 3);
}

#[test]
fn one_cursor_preserves_spacing_over_longer_sounding_beats() {
    let mut editor = editor(&[FOUR, "2:9/2 2:9/2"]);
    copied(&mut editor, &[spot(0, 0, 1), spot(0, 2, 1)]);
    go(&mut editor, &[spot(1, 0, 1)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 1), "1:1+2:9/4 -/4 1:3+2:9/4 -/4");
    editor.undo().unwrap();
    assert_eq!(read(editor.song(), 1), "2:9/2 2:9/2");
}

#[test]
fn pasting_a_group_preserves_onsets_across_subdivisions_and_undo() {
    let sources = [
        ("1:5/8 -/8 -/4 1:7/4 -/4", 3),
        ("1:5/8t -/8t -/8t -/4 1:7/8t -/8t -/8t -/4", 4),
        ("1:5/4 -/4 1:7/8 -/8 -/4", 2),
    ];
    for (source, second) in sources {
        for destination in ["2:9/2 2:9/2", "-/1", "2:9/4 -/4 2:9/4 -/4"] {
            for whole in [false, true] {
                let mut editor = editor(&[source, destination]);
                let before = editor.song().clone();
                go(&mut editor, &[spot(0, 0, 1), spot(0, second, 1)]);
                if whole {
                    plain(&mut editor, ActionId::SelectBeat);
                }
                plain(&mut editor, ActionId::Copy);
                go(&mut editor, &[spot(1, 0, 1)]);
                plain(&mut editor, ActionId::Paste);
                let track = editor.song().track(TrackIndex::new(0)).unwrap();
                let measure = track.measure(MeasureIndex::new(1)).unwrap();
                let mut elapsed = gscore_model::Duration::ZERO;
                let mut notes = Vec::new();
                for beat in measure.voices().next().unwrap().beats() {
                    for note in beat.notes().filter(|n| n.string().unwrap() == string(1)) {
                        notes.push((elapsed, note.fret().unwrap().get()));
                    }
                    elapsed = elapsed.checked_add(beat.duration().unwrap()).unwrap();
                }
                assert_eq!(
                    notes,
                    [
                        (gscore_model::Duration::ZERO, 5),
                        (gscore_model::Duration::new(1, 2).unwrap(), 7)
                    ],
                    "{source} into {destination}, whole={whole}"
                );
                assert_eq!(elapsed, gscore_model::Duration::new(1, 1).unwrap());
                editor.undo().unwrap();
                assert!(differences(&before, editor.song()).is_empty());
            }
        }
    }
}

#[test]
fn a_piece_inside_a_longer_beat_splits_it() {
    let mut editor = editor(&[FOUR, "2:9/1", "-/4 2:9/2 -/4", "2:9/2"]);
    copied(&mut editor, &[spot(0, 0, 1), spot(0, 2, 1)]);
    for (bar, beat, expected) in [
        (1, 0, "1:1+2:9/4 -/4 1:3/4 -/4"),
        (2, 0, "1:1/4 2:9/4 1:3/4 -/4"),
        // Even in a short bar the third quarter stays on beat three.
        (3, 0, "1:1+2:9/4 -/4 1:3/4 -/4"),
    ] {
        go(&mut editor, &[spot(bar, beat, 1)]);
        plain(&mut editor, ActionId::Paste);
        assert_eq!(read(editor.song(), bar), expected, "bar {bar}");
    }
}

#[test]
fn whole_beats_replace_beats() {
    let mut editor = editor(&["1:1+3:5/8 1:2/8 1:3+3:7/4 -/2", "2:9/4 2:9/4 2:9/2", "-/1"]);
    go(&mut editor, &[spot(0, 0, 1), spot(0, 2, 1)]);
    plain(&mut editor, ActionId::SelectLineDown);
    plain(&mut editor, ActionId::Copy);
    assert_eq!(editor.clipboard_text().unwrap(), "GuitarScore: 2 beats");
    go(&mut editor, &[spot(1, 1, 5), spot(1, 2, 5)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 1), "2:9/4 1:1+3:5/8 1:3+3:7/4");
    go(&mut editor, &[spot(2, 0, 5)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 2), "1:1+3:5/8 -/8 1:3+3:7/4 -/2");
}

#[test]
fn cut_leaves_rests_and_pasting_brings_it_back() {
    for whole in [false, true] {
        let mut editor = editor(&["1:1/4 1:2+3:6/4 1:3/4 1:4/4"]);
        let before = editor.song().clone();
        go(&mut editor, &[spot(0, 0, 1), spot(0, 1, 1)]);
        if whole {
            plain(&mut editor, ActionId::SelectLineDown);
        }
        plain(&mut editor, ActionId::Cut);
        let left = if whole { "-/4" } else { "3:6/4" };
        assert_eq!(read(editor.song(), 0), format!("-/4 {left} 1:3/4 1:4/4"));
        assert_eq!(editor.cursors().len(), 2);
        plain(&mut editor, ActionId::Paste);
        assert_eq!(read(editor.song(), 0), read(&before, 0));
    }
}

#[test]
fn a_note_and_its_tie_are_cut_and_deleted_together() {
    for id in [ActionId::Cut, ActionId::Delete] {
        let mut editor = editor(&["1:5/4 1:5/4 1:3/4 1:4/4"]);
        let tie = Command::SetTie {
            at: spot(0, 1, 1).position(),
            string: string(1),
            tie: true,
        };
        editor.execute_command(tie).unwrap();
        go(&mut editor, &[spot(0, 1, 1), spot(0, 0, 1)]);
        plain(&mut editor, id);
        assert_eq!(read(editor.song(), 0), "-/4 -/4 1:3/4 1:4/4", "{id}");
        if id == ActionId::Cut {
            plain(&mut editor, ActionId::Paste);
            let beat = editor.song().beat(spot(0, 1, 1).position()).unwrap();
            assert_eq!(beat.notes().next().unwrap().kind(), NoteKind::Tie);
        }
    }
}

#[test]
fn one_copy_goes_to_every_cursor() {
    let bars = [FOUR, "2:9/4 2:9/4 2:9/4 2:9/4", "-/1", "2:9/4 2:9/4 2:9/2"];
    // The beat under one cursor.
    let mut editor = editor(&bars);
    go(&mut editor, &[spot(0, 1, 1)]);
    plain(&mut editor, ActionId::Copy);
    let places = [spot(1, 0, 1), spot(1, 2, 4), spot(3, 1, 2)];
    go(&mut editor, &places);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(read(editor.song(), 1), "1:2+3:6/4 2:9/4 1:2+3:6/4 2:9/4");
    assert_eq!(read(editor.song(), 3), "2:9/4 1:2+3:6/4 2:9/2");
    let mut now = editor.cursors();
    now.sort_by_key(Cursor::position);
    assert_eq!(now, places);
    // Two selected beats, the second pair running over the end of its bar.
    let anchor = BeatSpot::of(spot(0, 0, 1));
    let focus = BeatSpot::of(spot(0, 1, 1));
    go(&mut editor, &[spot(0, 0, 1)]);
    let at = spot(0, 0, 1);
    editor.set_selection(Some(Selection::Beats {
        track: at.track,
        staff: at.staff,
        voice: at.voice,
        anchor,
        focus,
    }));
    plain(&mut editor, ActionId::Copy);
    go(&mut editor, &[spot(1, 0, 1), spot(3, 0, 1)]);
    plain(&mut editor, ActionId::Paste);
    assert_eq!(
        read(editor.song(), 1),
        "1:1+3:5/4 1:2+3:6/4 1:2+3:6/4 2:9/4"
    );
    assert_eq!(read(editor.song(), 3), "1:1+3:5/4 1:2+3:6/4 2:9/2");
    // A whole bar, once for the two cursors in one bar.
    editor.set_selection(Some(Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(0),
        track: Some(at.track),
    }));
    plain(&mut editor, ActionId::Copy);
    let before = editor.song().clone();
    go(&mut editor, &[spot(1, 1, 1), spot(1, 3, 1), spot(3, 2, 1)]);
    plain(&mut editor, ActionId::Paste);
    for bar in [1, 3] {
        assert_eq!(read(editor.song(), bar), FOUR);
    }
    assert_eq!(read(editor.song(), 2), "-/1");
    editor.undo().unwrap();
    assert!(differences(&before, editor.song()).is_empty());
}

#[test]
fn nothing_under_the_cursors_keeps_the_last_copy() {
    let mut editor = editor(&[FOUR]);
    copied(&mut editor, &[spot(0, 0, 1), spot(0, 1, 1)]);
    go(&mut editor, &[spot(0, 0, 5), spot(0, 1, 5)]);
    assert!(editor.perform(Action::Plain(ActionId::Copy), 0).is_err());
    assert_eq!(editor.clipboard_text().unwrap(), "GuitarScore: 2 notes");
}

/// Copies and pastes at random places: the bars that were right stay right when the lengths
/// are the same, undo brings every one back, and the journal's lines give the same song.
#[test]
fn random_copies_undo_and_replay() {
    let bars = [
        FOUR,
        "1:1/8 1:2/8 2:3/4 -/4 3:4/4",
        "-/1",
        "2:9/2 -/2",
        "1:5/8t 1:6/8t 1:7/8t 2:1/4 -/2",
        "4:2/1",
    ];
    let mut seed = 7_u64;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        usize::try_from(seed >> 33).unwrap() % below
    };
    let mut pasted = 0;
    for round in 0..400 {
        let mut editor = editor(&bars);
        let start = editor.song().clone();
        let mut place = |editor: &mut TabEditor, count: usize| {
            let places: Vec<_> = (0..count)
                .map(|_| {
                    let bar = random(bars.len());
                    let beats = bars[bar].split_whitespace().count();
                    let on = u8::try_from(random(4) + 1).unwrap();
                    spot(bar, random(beats), on)
                })
                .collect();
            go(editor, &places);
            if random(3) == 0 && editor.has_several_cursors() {
                plain(editor, ActionId::SelectLineDown);
            }
        };
        place(&mut editor, 1 + round % 4);
        if editor.perform(Action::Plain(ActionId::Copy), 0).is_err() {
            continue;
        }
        let _ = editor.take_applied();
        for _ in 0..2 {
            place(&mut editor, 1 + round % 3);
            match editor.perform(Action::Plain(ActionId::Paste), 0) {
                Ok(_) => pasted += 1,
                // A triplet's gap that no rests fit into.
                Err(error) => assert!(error.to_string().contains("no rests fit"), "{error}"),
            }
        }
        let mut replayed = TabEditor::new(start.clone(), TrackIndex::new(0));
        for recorded in editor.take_applied() {
            let line = recorded.command.to_line();
            let parsed = gscore_edit::parse_line(&line).unwrap().unwrap();
            assert_eq!(parsed, recorded.command);
            replayed.execute_command(parsed).unwrap();
        }
        assert!(differences(editor.song(), replayed.song()).is_empty());
        while editor.undo().is_ok() {}
        assert!(differences(&start, editor.song()).is_empty(), "{round}");
    }
    assert!(pasted > 500, "{pasted}");
}

/// A bar's `voice` as [`read`] gives the first one.
fn read_voice(song: &Song, measure: usize, voice: usize) -> Vec<(String, usize)> {
    let staff = song.track(TrackIndex::new(0)).unwrap();
    let bar = staff.measure(MeasureIndex::new(measure)).unwrap();
    let Some(voice) = bar.voice(VoiceIndex::new(voice)) else {
        return Vec::new();
    };
    let beats = voice.beats().map(|beat| {
        let value = beat.note_value().unwrap().value();
        (format!("1/{value}"), beat.notes().len())
    });
    beats.collect()
}

#[test]
fn the_notes_at_the_cursors_move_to_another_voice_in_one_undo_step() {
    let bars = ["1:5+6:3/4 1:7/8 1:8/8 1:5+6:0/4 1:3/4", "6:1/2 1:5/2"];
    let mut editor = editor(&bars);
    let before = editor.song().clone();
    // The bass notes, picked in any order.
    go(&mut editor, &[spot(1, 0, 6), spot(0, 0, 6), spot(0, 3, 6)]);
    assert_eq!(
        plain(&mut editor, ActionId::MoveToVoiceTwo),
        Outcome::Edited
    );
    let song = editor.song();
    assert_eq!(read(song, 0), "1:5/4 1:7/8 1:8/8 1:5/4 1:3/4");
    let notes = |measure| -> usize {
        read_voice(song, measure, 1)
            .iter()
            .map(|(_, notes)| notes)
            .sum()
    };
    assert_eq!((notes(0), notes(1)), (2, 1));
    assert_eq!(read_voice(song, 0, 1)[0], ("1/4".to_owned(), 1));
    assert_eq!(editor.cursors().len(), 3);
    editor.undo().unwrap();
    assert!(differences(&before, editor.song()).is_empty());

    // Whole beats: all their notes go.
    go(&mut editor, &[spot(0, 0, 1), spot(0, 3, 6)]);
    plain(&mut editor, ActionId::SelectLineUp);
    plain(&mut editor, ActionId::MoveToVoiceTwo);
    let own: usize = read_voice(editor.song(), 0, 0)
        .iter()
        .map(|beat| beat.1)
        .sum();
    let other: usize = read_voice(editor.song(), 0, 1)
        .iter()
        .map(|beat| beat.1)
        .sum();
    assert_eq!((own, other), (3, 4));
    editor.undo().unwrap();

    // A cursor on a note and one on its tie: they go together, once.
    let string = string(1);
    let tied = spot(0, 2, 1).position();
    let command = Command::SetFret {
        at: tied,
        string,
        fret: Fret::new(7).unwrap(),
    };
    editor.execute_command(command).unwrap();
    let tie = Command::SetTie {
        at: tied,
        string,
        tie: true,
    };
    editor.execute_command(tie).unwrap();
    go(&mut editor, &[spot(0, 1, 1), spot(0, 2, 1)]);
    plain(&mut editor, ActionId::MoveToVoiceTwo);
    let other: usize = read_voice(editor.song(), 0, 1)
        .iter()
        .map(|beat| beat.1)
        .sum();
    assert_eq!(other, 2);

    // Nothing there to move: it says so, and nothing changes.
    let mut empty = self::editor(&["1:5/2 -/2"]);
    let before = empty.song().clone();
    go(&mut empty, &[spot(0, 0, 4), spot(0, 1, 1)]);
    let to_voice = Action::Plain(ActionId::MoveToVoiceTwo);
    assert!(empty.perform(to_voice, 0).is_err());
    assert!(differences(&before, empty.song()).is_empty());
}
