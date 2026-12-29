//! Edits that cross file format, layout and playback boundaries.
#![allow(
    unused_crate_dependencies,
    clippy::unwrap_used,
    clippy::indexing_slicing
)]

use gscore_edit::{Command, Cursor, Selection, TabEditor};
use gscore_io::{FileFormat, export_musicxml, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::{
    LineScope, MeasureIndex, MixTarget, NoteKind, PassageParts, Song, TrackColor, TrackIndex,
    TransposeBy,
    testing::{GUITAR_6, song},
};
use gscore_play::Sequence;
use gscore_sound_state::state::{for_editing, for_saving};

const TRACK: TrackIndex = TrackIndex::new(0);

fn reopened(song: &Song) -> Song {
    let (saved, dropped) = for_saving(song.clone());
    assert!(!dropped);
    let bytes = export_to_bytes(&saved, FileFormat::Gp).unwrap();
    for_editing(import_guitar_pro_from_bytes(&bytes).unwrap().song)
}

#[test]
fn a_tie_across_a_key_change_survives_scale_steps_gp_and_musicxml() {
    let xml = br#"<score-partwise version="4.0">
        <part-list><score-part id="P1"><part-name>Guitar</part-name></score-part></part-list>
        <part id="P1"><measure number="1">
        <attributes><divisions>1</divisions><key><fifths>0</fifths></key></attributes>
        <note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration>
        <tie type="start"/><type>whole</type></note></measure>
        <measure number="2"><attributes><key><fifths>2</fifths></key></attributes>
        <note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration>
        <tie type="stop"/><type>whole</type></note></measure></part></score-partwise>"#;
    let mut score = import_guitar_pro_from_bytes(xml).unwrap().song;
    let first = Cursor::start(TRACK).position();
    let _ = score
        .transpose_passage(&[first], TransposeBy::Steps(1), PassageParts::Notes)
        .unwrap();
    let gp = reopened(&score);
    let xml = import_guitar_pro_from_bytes(&export_musicxml(&gp).unwrap())
        .unwrap()
        .song;
    for sample in [&score, &gp, &xml] {
        let track = sample.track(TRACK).unwrap();
        let mut positions = Vec::new();
        for index in 0..2 {
            let bar = track.measure(MeasureIndex::new(index)).unwrap();
            let beat = bar.voices().next().unwrap().beats().next().unwrap();
            let note = beat.notes().next().unwrap();
            assert_eq!(note.kind() == NoteKind::Tie, index == 1);
            assert_eq!(track.written_pitch(&note).unwrap().get(), 65);
            positions.push((note.string().unwrap(), note.fret().unwrap()));
        }
        assert_eq!(positions[0], positions[1]);
        let played = Sequence::new(sample, None).unwrap();
        assert_eq!(played.performance.notes.len(), 1);
        assert_eq!(played.performance.notes[0].key, 65);
        assert!(played.performance.notes[0].end > played.measures[1].start);
    }
}

#[test]
fn manual_track_and_song_lines_survive_section_edits_and_reopening() {
    let mut score = song(&[GUITAR_6], 8).unwrap();
    let first = MeasureIndex::new(0);
    let layouts = [(LineScope::Song, 3), (LineScope::Track(TRACK), 2)];
    for (scope, bars) in layouts {
        let _ = score.set_line_bars(scope, first, 0, Some(bars)).unwrap();
    }
    for name in ["Intro", "Verse", ""] {
        let _ = score.set_section(first, name, TrackColor::new(1)).unwrap();
        score = reopened(&score);
        for (scope, bars) in layouts {
            assert_eq!(
                score.arranged_sections(scope)[0].hand,
                [(0, bars)],
                "{name}"
            );
        }
    }
}

#[test]
fn playback_keeps_copied_volume_and_pan_through_meter_changes_and_save() {
    let mut editor = TabEditor::new(song(&[GUITAR_6], 8).unwrap(), TRACK);
    editor
        .execute_command(Command::SetTimeSignatureHere {
            measure: MeasureIndex::new(1),
            numerator: 2,
            denominator: 4,
        })
        .unwrap();
    for (target, values) in [(MixTarget::Volume, [20, 120]), (MixTarget::Pan, [110, 10])] {
        for (bar, value) in [1, 4].into_iter().zip(values) {
            editor
                .execute_command(Command::SetMixPoint {
                    track: TRACK,
                    measure: MeasureIndex::new(bar),
                    position: 0,
                    target,
                    value,
                    gradual: bar == 1,
                })
                .unwrap();
        }
    }
    let mix = |seq: &Sequence, index: usize| {
        let bar = &seq.measures[index];
        (bar.start..bar.end)
            .step_by(120)
            .map(|tick| {
                let sound = seq.sound_at(TRACK, tick).unwrap();
                (sound.volume, sound.pan)
            })
            .collect::<Vec<_>>()
    };
    let before = Sequence::new(editor.song(), None).unwrap();
    let copied = mix(&before, 2);
    assert_ne!(copied.first(), copied.last());
    editor.set_selection(Some(Selection::Measures {
        anchor: MeasureIndex::new(2),
        focus: MeasureIndex::new(2),
        track: None,
    }));
    editor.copy_selection().unwrap();
    // Both beyond the ramp and inside it, where the previous bar is
    // still moving toward a point on the far side of the insertion.
    for destination in [6, 3] {
        editor
            .paste_measures_inserting(MeasureIndex::new(destination))
            .unwrap();
        for sample in [editor.song(), &reopened(editor.song())] {
            let after = Sequence::new(sample, None).unwrap();
            assert_eq!(mix(&after, destination), copied);
            for bar in 0..before.measures.len() {
                let shifted = bar.saturating_add(usize::from(bar >= destination));
                assert_eq!(
                    mix(&after, shifted),
                    mix(&before, bar),
                    "original bar {bar}"
                );
            }
        }
        editor.undo().unwrap();
        assert_eq!(Sequence::new(editor.song(), None).unwrap(), before);
    }
}
