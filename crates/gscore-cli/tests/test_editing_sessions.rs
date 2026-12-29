//! Long editing sessions: random edits of every kind all over a song (`gscore-edit`) must
//! be drawn (`gscore-layout`) by the cache as they are afresh, survive a save
//! (`gscore-session`, `gscore-io`) as drawn and as played (`gscore-play`), and undo to the
//! song as it was opened. A session that fails is cut down to the edits that matter.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::Path;

use gscore_edit::TabEditor;
use gscore_layout::{Fonts, LayoutCache, LayoutOptions, layout_tracks};
use gscore_model::{Difference, Song, TrackIndex, differences};
use gscore_play::Sequence;
use gscore_session::{FileFormat, Journal, SaveError, SaveOptions};
use gscore_sound_state::state::{for_editing, for_saving};

mod sessions;

use sessions::{EDITS, Rng, filled, random_edit, run, session, shortened, songs};

fn all_tracks(song: &Song) -> Vec<TrackIndex> {
    (0..song.track_count()).map(TrackIndex::new).collect()
}

/// What is wrong after `lines` on `song`, if anything.
fn fault(song: &Song, lines: &[String], fonts: &Fonts) -> Option<String> {
    let options = LayoutOptions::default();
    let first = TrackIndex::new(0);
    let fresh = |song: &Song| layout_tracks(song, &all_tracks(song), first, &options, fonts);
    let mut cache = LayoutCache::default();
    let mut editor = TabEditor::new(song.clone(), first);
    let mut taken = 0_usize;
    for (index, line) in lines.iter().enumerate() {
        taken += usize::from(run(&mut editor, line));
        let song = editor.song();
        let cached = cache.layout_tracks(song, &all_tracks(song), first, &options, fonts);
        if (index % 4 == 3 || index + 1 == lines.len()) && cached.ok() != fresh(song).ok() {
            return Some("the cache draws it differently".to_owned());
        }
    }
    let edited = editor.song();
    let drawn = match fresh(edited) {
        Ok(layout) => layout,
        Err(error) => return Some(format!("not drawn: {error}")),
    };
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    // As the app and `gscore-cli edit` save it, with GuitarScore's own settings.
    let (saved, _) = for_saving(edited.clone());
    let bytes = match gscore_session::save_bytes(&saved, options) {
        Ok((bytes, _)) => bytes,
        Err(SaveError::Losses(found) | SaveError::ReadBackDifferences(found)) => {
            let found: Vec<String> = found.iter().map(Difference::readable).collect();
            return Some(format!("not saved: {}", found.join("; ")));
        }
        Err(error) => return Some(format!("not saved: {error}")),
    };
    let opened = gscore_session::open_bytes(Path::new("a.gp"), bytes).unwrap();
    let opened = for_editing(opened.0.song);
    if let Some(difference) = differences(edited, &opened).first() {
        return Some(format!("saved differently: {}", difference.readable()));
    }
    if edited.media_state() != opened.media_state() {
        return Some("the linked recording is saved differently".to_owned());
    }
    let played = |song: &Song| Sequence::new(song, None).ok();
    if played(edited) != played(&opened) {
        return Some("plays differently after a save".to_owned());
    }
    if fresh(&opened).ok().as_ref() != Some(&drawn) {
        return Some("drawn differently after a save".to_owned());
    }
    for _ in 0..taken {
        let _ = editor.undo().unwrap();
    }
    let undone = editor.song();
    if let Some(difference) = differences(song, undone).first() {
        return Some(format!("undone differently: {}", difference.readable()));
    }
    if undone.media_state() != song.media_state() {
        return Some("the linked recording is undone differently".to_owned());
    }
    if played(undone) != played(song) {
        return Some("plays differently when undone".to_owned());
    }
    (fresh(undone).ok() != fresh(song).ok()).then(|| "drawn differently when undone".to_owned())
}

/// Sessions that once went wrong, cut down: the song, the edits, and what they broke.
const FOUND: &[(&str, &[&str], &str)] = &[
    (
        "note_lengths.gp",
        &["set_grace_beat track=1 measure=9 beat=2 grace=yes"],
        "a grace beat was folded into the next one when read",
    ),
    (
        "ornaments.gp",
        &["set_grace_beat track=1 measure=3 beat=1 grace=yes"],
        "the hammer-on of a new grace beat was heard only after a save",
    ),
    (
        "staff.gp",
        &["insert_beat track=1 measure=11 voice=2 beat=1 duration=1/4"],
        "voice 2 alone in a bar became voice 1",
    ),
    (
        "staff.gp",
        &["set_beat_effect track=1 measure=1 beat=1 effect=whammy value=0:0,12:-4"],
        "a whammy bar with two points came back with three",
    ),
    (
        "staff.gp",
        &[
            "set_track_drums track=1 drums=true",
            "add_track_sound track=1 name=Clean program=14",
            "duplicate_track track=1",
            "duplicate_track track=1",
        ],
        "a copied drum track began with its last sound, which had lost its program",
    ),
    (
        "staff.gp",
        &[
            "set_track_drums track=1 drums=true",
            "set_track_program track=1 program=25",
        ],
        "the kit of a drum track",
    ),
    (
        "staff.gp",
        &[
            "insert_track track=1",
            "set_track_drums track=1 drums=true",
            "set_track_drums track=1 drums=false",
        ],
        "a track that was drums stayed on the drum channel",
    ),
    (
        "staff.gp",
        &[
            "transpose_track track=1 semitones=3",
            "set_track_drums track=1 drums=true",
        ],
        "a transposed track turned into drums played other drums until it was saved",
    ),
    (
        "staff.gp",
        &[
            "insert_measure measure=1",
            "set_directions measure=16 directions=da_capo_al_coda",
            "set_measure_tempo measure=16 tempo=113",
        ],
        "back at the first bar the later tempo went on",
    ),
    (
        "advanced_ornaments.gp",
        &[
            "insert_measure measure=1",
            "set_tempo tempo=147",
            "move_measures measure=2 count=1 to=1",
        ],
        "the song's tempo was not its new first bar's",
    ),
    (
        "multi_staff.gp",
        &["clear_note track=4 measure=9 beat=5 string=5"],
        "undo put a drum hit in the place of another on the same string",
    ),
    (
        "multi_staff.gp",
        &["move_measures measure=6 count=1 to=2"],
        "a tied note moved to another string when read",
    ),
    (
        "multi_staff.gp",
        &["insert_measure measure=1"],
        "a new bar was written with a treble clef in every staff",
    ),
    (
        "advanced_ornaments.gp",
        &["set_fret track=1 measure=16 beat=1 string=6 fret=3"],
        "a second note on a tremolo-picked beat could not be saved",
    ),
    (
        "staff.gp5",
        &[
            "add_track_sound track=1 name=Lead program=70",
            "set_sound_switch track=1 measure=1 position=500 sound=2",
        ],
        "a repeated first bar went on in the sound its first pass ended with",
    ),
    (
        "staff.gp5",
        &["transpose_tunings track=1 semitones=-12"],
        "a bass of an old song, whose bars name no clef, was written with a treble clef",
    ),
    (
        "staff.gp",
        &[
            "set_track_mute track=1 mute=true",
            "set_track_solo track=1 solo=true",
        ],
        "a track both muted and soloed could not be saved",
    ),
    (
        "steel_guitar_dadgad.gp5",
        &[
            "insert_beat track=1 measure=1 voice=2 beat=1 duration=1/4",
            "fix_bars track=1 from=1 to=1",
        ],
        "a filled bar kept the place holder of its unused voice between the rests",
    ),
    (
        "steel_guitar_dadgad.gp",
        &[
            "set_master_point measure=1 position=0 target=volume value=18 gradual=true",
            "set_master_volume volume=15",
        ],
        "a master volume moving from the start kept the old one, and the song could not be saved",
    ),
    (
        "steel_guitar_dadgad.gp",
        &[
            "insert_measure measure=1",
            "set_master_point measure=2 position=0 target=pan value=60 gradual=true",
            "delete_measure measure=1",
        ],
        "a change that became the song's start had a value of its own until it was saved",
    ),
    (
        "steel_guitar_dadgad.gp",
        &[
            "insert_measure measure=1",
            "set_mix_point track=1 measure=2 position=0 target=volume value=60 gradual=true",
            "delete_measure measure=1",
        ],
        "a change that became the song's start had a value of its own until it was saved",
    ),
    (
        "steel_guitar_dadgad.gp",
        &[
            "insert_measure measure=1",
            "set_mix_point track=1 measure=2 position=0 target=volume value=60 gradual=false",
            "delete_measure measure=1",
        ],
        "a change that became the song's start had a value of its own until it was saved",
    ),
];

#[test]
fn sessions_that_once_went_wrong_are_exact() {
    let fonts = Fonts::bundled().unwrap();
    let songs = songs();
    let mut faults = Vec::new();
    for (name, lines, what) in FOUND {
        let (_, song) = songs.iter().find(|(song, _)| song == name).unwrap();
        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
        for line in *lines {
            assert!(run(&mut editor, line), "{name}: {line} not taken");
        }
        let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
        if let Some(fault) = fault(song, &lines, &fonts) {
            faults.push(format!("{name}, {what}: {fault}"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn a_long_session_is_drawn_saved_and_undone_exactly() {
    let fonts = Fonts::bundled().unwrap();
    let seeds: u64 = std::env::var("SEEDS").map_or(2, |seeds| seeds.parse().unwrap());
    let mut faults = Vec::new();
    for (name, song) in songs() {
        for seed in 0..seeds {
            let lines = session(&song, seed, 40);
            if fault(&song, &lines, &fonts).is_some() {
                let lines = shortened(lines, |lines| fault(&song, lines, &fonts).is_some());
                let what = fault(&song, &lines, &fonts).unwrap_or_default();
                faults.push(format!(
                    "{name}, seed {seed}: {what}\n  {}",
                    lines.join("\n  ")
                ));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// What a crash after `lines` on the song in `bytes` loses, if anything: every edit and undo
/// step must come back from the journal, and the song from the last snapshot alone.
fn lost_in_a_crash(root: &Path, bytes: &[u8], seed: u64) -> Option<String> {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let opened = gscore_session::open_bytes(Path::new("a.gp"), bytes.to_vec()).unwrap();
    let song = for_editing(opened.0.song);
    assert!(song.media_state().is_some());
    let mut rng = Rng(seed);
    let mut journal = Journal::start(root, None, bytes).unwrap();
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    let mut lines = Vec::new();
    while lines.len() < 40 {
        let line = match rng.number(1, 12) {
            1 if editor.can_undo() => "undo".to_owned(),
            2 if editor.can_redo() => "redo".to_owned(),
            _ => random_edit(&mut rng, editor.song()),
        };
        let taken = match line.as_str() {
            "undo" => editor.undo().is_ok(),
            "redo" => editor.redo().is_ok(),
            line => run(&mut editor, line),
        };
        if taken {
            lines.push(line);
            let applied = editor.take_applied();
            journal.record(&applied, editor.song());
        }
    }
    let session = lines.join("\n  ");
    let left = editor.song().clone();
    journal.snapshot(&left);
    drop(journal);
    let found = gscore_session::find_sessions(root);
    let recover = || gscore_session::recover(&found[0]);
    let recovered = match recover() {
        Ok(recovered) => recovered,
        Err(error) => return Some(format!("not recovered: {error}\n  {session}")),
    };
    if recovered.lost > 0 || recovered.from_snapshot {
        let line = lines.get(recovered.replayed);
        return Some(format!(
            "{} edits lost, from {line:?} on (snapshot: {})\n  {session}",
            recovered.lost, recovered.from_snapshot
        ));
    }
    let mut back = recovered.editor;
    let mut steps = 0;
    loop {
        let changed = differences(editor.song(), back.song());
        if editor.song().media_state() != back.song().media_state() {
            return Some(format!(
                "{steps} undone: another linked recording\n  {session}"
            ));
        }
        if !changed.is_empty() || editor.undo_depth() != back.undo_depth() {
            return Some(format!(
                "{steps} undone: {:?}\n  {session}",
                changed.first()
            ));
        }
        if !editor.can_undo() {
            break;
        }
        editor.undo().unwrap();
        back.undo().unwrap();
        steps += 1;
    }
    // The file it started from is unreadable: the snapshot has the song as it was left.
    std::fs::write(found[0].dir.join("base"), "gone").unwrap();
    let recovered = match recover() {
        Ok(recovered) => recovered,
        Err(error) => return Some(format!("no snapshot: {error}\n  {session}")),
    };
    let changed = differences(&left, recovered.editor.song());
    if left.media_state() != recovered.editor.song().media_state() {
        return Some(format!(
            "the snapshot: another linked recording\n  {session}"
        ));
    }
    (recovered.lost > 0 || !changed.is_empty()).then(|| {
        let lost = recovered.lost;
        format!(
            "the snapshot: {lost} lost, {:?}\n  {session}",
            changed.first()
        )
    })
}

#[test]
fn nothing_of_a_long_session_is_lost_in_a_crash() {
    let root = std::env::temp_dir().join(format!("gscore-sessions-{}", std::process::id()));
    let seeds: u64 = std::env::var("SEEDS").map_or(2, |seeds| seeds.parse().unwrap());
    let mut faults = Vec::new();
    for (name, song) in songs() {
        let (song, _) = for_saving(song);
        let (bytes, _) = gscore_session::export_bytes(&song, FileFormat::Gp).unwrap();
        for seed in 100..100 + seeds {
            if let Some(what) = lost_in_a_crash(&root, &bytes, seed) {
                faults.push(format!("{name}, seed {seed}: {what}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// So that a session really mixes all of them.
#[test]
fn every_edit_can_be_read_and_some_song_takes_it() {
    let songs = songs();
    for (index, edit) in EDITS.iter().enumerate() {
        let taken = (0..4000).any(|round| {
            let mut rng = Rng(round * 7919 + 1);
            let (_, song) = &songs[usize::try_from(round).unwrap() % songs.len()];
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            for _ in 0..12 {
                let _ = run(&mut editor, &random_edit(&mut rng, song));
            }
            run(&mut editor, &filled(edit, &mut rng, song))
        });
        assert!(taken, "edit {index} is never taken: {edit}");
    }
}
