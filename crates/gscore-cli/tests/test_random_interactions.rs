//! Random edits before the operations that follow notes and lines across a song: moving
//! tied notes through changes of key (`gscore-model`), and naming, moving and deleting the
//! first section with lines set by hand. Both as undone, saved (`gscore-io`) and played.
#![allow(
    unused_crate_dependencies,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use gscore_edit::TabEditor;
use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, LineScope, MeasureIndex, NoteKind, PassageParts, Song,
    StaffIndex, StringNumber, TrackColor, TrackIndex, TransposeBy, VoiceIndex, differences,
    testing::{GUITAR_6, song},
};
use gscore_play::Sequence;
use gscore_sound_state::state::{for_editing, for_saving};

mod sessions;

use sessions::{Rng, run};

const TRACK: TrackIndex = TrackIndex::new(0);

fn reopened(song: &Song) -> Song {
    let (saved, _) = for_saving(song.clone());
    let bytes = export_to_bytes(&saved, FileFormat::Gp).unwrap();
    for_editing(import_guitar_pro_from_bytes(&bytes).unwrap().song)
}

/// The pitches of the played notes.
fn keys(song: &Song) -> Vec<u8> {
    let played = Sequence::new(song, None).unwrap();
    played
        .performance
        .notes
        .iter()
        .map(|note| note.key)
        .collect()
}

fn at(bar: usize) -> BeatPosition {
    BeatPosition {
        track: TRACK,
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(bar),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    }
}

#[test]
fn tied_notes_stay_one_note_through_any_keys_and_steps() {
    const BARS: usize = 6;
    let mut moved = 0;
    for seed in 0..200 {
        let mut rng = Rng(seed);
        let mut score = song(&[GUITAR_6], BARS).unwrap();
        let mut held = [0; 6];
        for bar in 0..BARS {
            let measure = MeasureIndex::new(bar);
            let key = i8::try_from(rng.number(-5, 5)).unwrap();
            let _ = score.set_key_signature(measure, key, false).unwrap();
            for string in [1_u8, 3, 5] {
                let fret = &mut held[usize::from(string)];
                let tied = bar > 0 && rng.number(0, 1) == 1;
                if !tied {
                    *fret = u8::try_from(rng.number(5, 12)).unwrap();
                }
                let string = StringNumber::new(string).unwrap();
                let fret = Fret::new(*fret).unwrap();
                let _ = score.set_note(at(bar), string, fret).unwrap();
                if tied {
                    let _ = score.set_note_tie(at(bar), string, true).unwrap();
                }
            }
        }
        let before = score.clone();
        let struck = keys(&score).len();
        let steps = i8::try_from(rng.number(1, 3)).unwrap();
        let steps = if rng.number(0, 1) == 1 { steps } else { -steps };
        // From one bar only: the whole of a held note goes along, wherever it is chosen.
        let chosen = at(usize::try_from(rng.number(0, 5)).unwrap());
        let Ok(change) = score.transpose_passage(
            &[chosen],
            TransposeBy::Steps(steps.into()),
            PassageParts::Notes,
        ) else {
            continue;
        };
        moved += 1;
        let track = score.track(TRACK).unwrap();
        let mut last = [None; 7];
        for bar in 0..BARS {
            let measure = track.measure(MeasureIndex::new(bar)).unwrap();
            let beat = measure.voices().next().unwrap().beats().next().unwrap();
            let mut now = [None; 7];
            for note in beat.notes() {
                let string = usize::from(note.string().unwrap().get());
                let pitch = track.written_pitch(&note).unwrap().get();
                if note.kind() == NoteKind::Tie {
                    assert_eq!(last[string], Some(pitch), "seed {seed}, bar {bar}");
                }
                now[string] = Some(pitch);
            }
            last = now;
        }
        assert_eq!(keys(&score).len(), struck, "seed {seed}: struck again");
        assert_eq!(keys(&reopened(&score)), keys(&score), "seed {seed}: saved");
        score.revert(&change).unwrap();
        assert!(differences(&before, &score).is_empty(), "seed {seed}");
    }
    assert!(moved > 150, "only {moved} of 200 could be moved");
}

#[test]
fn lines_set_by_hand_survive_any_edits_of_the_sections() {
    let scopes = [LineScope::Song, LineScope::Track(TRACK)];
    let lines = |song: &Song| scopes.map(|scope| song.arranged_sections(scope));
    for seed in 0..200 {
        let mut rng = Rng(seed);
        let mut editor = TabEditor::new(song(&[GUITAR_6], 9).unwrap(), TRACK);
        let mut told = Vec::new();
        let mut states = vec![editor.song().clone()];
        for _ in 0..8 {
            let bar = [1, 1, 5][usize::try_from(rng.number(0, 2)).unwrap()];
            let line = match rng.number(0, 5) {
                0 => format!("set_section measure={bar} title=Verse"),
                1 => format!("set_section measure={bar} title=Intro"),
                2 => format!("clear_section measure={bar}"),
                3 => format!("insert_measure measure={bar}"),
                4 => format!("delete_measure measure={bar}"),
                _ => format!(
                    "set_line_bars for={} measure={bar} line=1 bars={}",
                    rng.one(&["song", "track1"]),
                    rng.number(1, 4)
                ),
            };
            if run(&mut editor, &line) {
                told.push(line);
                states.push(editor.song().clone());
            }
        }
        let edited = editor.song();
        assert_eq!(
            lines(&reopened(edited)),
            lines(edited),
            "seed {seed}: saved\n{}",
            told.join("\n")
        );
        // Naming and clearing the first section alone moves no bar to another line.
        let first = MeasureIndex::new(0);
        let mut named = edited.clone();
        let hand = |song: &Song| lines(song).map(|all| all[0].hand.clone());
        for title in ["Name", "Other"] {
            let _ = named.set_section(first, title, TrackColor::new(1)).unwrap();
            assert_eq!(hand(&named), hand(edited), "seed {seed}: {title}");
        }
        states.pop();
        while let Some(before) = states.pop() {
            editor.undo().unwrap();
            assert_eq!(lines(editor.song()), lines(&before), "seed {seed}: undone");
        }
    }
}
