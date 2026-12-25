//! Workflows across the crates that make up a session with a song: every test song is
//! edited (`gscore-edit`), saved and opened or lost in a crash and recovered
//! (`gscore-session`, `gscore-io`), and must then play (`gscore-play`), look
//! (`gscore-layout`) and sound (`gscore-audio`) as it did before.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};

use gscore_edit::TabEditor;
use gscore_layout::{Fonts, LayoutOptions, layout_tracks};
use gscore_model::{Song, TrackIndex, differences};
use gscore_play::Sequence;
use gscore_session::{Backup, FileFormat, Journal, SaveOptions};

/// Edits of every kind that changes what is heard or drawn. A song too short, or without
/// the string or track, refuses some of them.
const EDITS: &[&str] = &[
    "set_fret track=1 measure=1 beat=1 string=1 fret=7",
    "set_duration track=1 measure=1 beat=1 duration=1/8",
    "insert_beat track=1 measure=1 voice=1 beat=2 duration=1/16",
    "set_fret track=1 measure=1 beat=2 string=2 fret=3",
    "set_note_effect measure=1 beat=2 string=2 effect=hammer value=true",
    "set_note_effect measure=1 beat=1 string=1 effect=bend value=up:0:4",
    "set_dynamic measure=1 beat=1 dynamic=mp",
    "set_dead_note measure=1 beat=2 string=2 dead=yes",
    "insert_measure measure=2",
    "set_fret track=1 measure=2 beat=1 string=3 fret=5",
    "set_time_signature_here measure=2 numerator=3 denominator=4",
    "set_measure_tempo measure=2 tempo=90",
    "set_section measure=2 title=Bridge",
    "set_repeat measure=2 start=true end=2 endings=0",
    "set_feel measure=1 feel=eighth",
    "set_fermata measure=1 fermata=long",
    "set_key_signature measure=1 key=-2 minor=false",
    "set_system_break measure=2 break=line",
    "insert_track track=2",
    "set_fret track=2 measure=1 beat=1 string=1 fret=2",
    "rename_track track=2 name=Lead",
    "move_track from=2 to=1",
    "set_master_volume volume=64",
    "set_tempo tempo=133",
    "set_song_text field=title text=Edited",
];

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("gscore-workflow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every test song of every format, by name.
fn test_songs() -> Vec<(String, Vec<u8>, Song)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| ["gp", "gpx", "gp5"].contains(&extension))
        })
        .collect();
    paths.sort();
    assert!(paths.len() >= 15, "{paths:?}");
    paths
        .into_iter()
        .map(|path| {
            let (imported, bytes) = gscore_session::open_with_bytes(&path).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, bytes, imported.song)
        })
        .collect()
}

/// `song` after the command `lines`, all of which it must take.
fn after(song: &Song, lines: &[&str]) -> Song {
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    for line in lines {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        if let Err(error) = editor.execute_command(command) {
            panic!("{line}: {error}");
        }
    }
    editor.song().clone()
}

/// Each track's name, volume and pan.
fn mix(song: &Song) -> Vec<(String, u8, u8)> {
    (0..song.track_count())
        .map(TrackIndex::new)
        .map(|track| {
            let sound = song.track_sound(track).unwrap();
            let name = song.track(track).unwrap().name().to_owned();
            (name, sound.volume, sound.pan)
        })
        .collect()
}

/// Makes every edit `editor`'s song takes; the lines it took.
fn edit(editor: &mut TabEditor) -> Vec<&'static str> {
    EDITS
        .iter()
        .copied()
        .filter(|line| {
            let command = gscore_edit::parse_line(line)
                .unwrap_or_else(|error| panic!("{line}: {error}"))
                .unwrap();
            editor.execute_command(command).is_ok()
        })
        .collect()
}

fn save(song: &Song, path: &Path) {
    gscore_session::save_with_backup(
        song,
        path,
        SaveOptions {
            format: FileFormat::Gp,
            allow_losses: false,
        },
        Backup::Never,
    )
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
}

/// `again` plays the same events and draws the same score as `song`.
fn assert_same(name: &str, song: &Song, again: &Song, fonts: &Fonts) {
    let changed: Vec<_> = differences(song, again);
    assert!(changed.is_empty(), "{name}: {changed:?}");
    assert!(
        Sequence::new(song, None).unwrap() == Sequence::new(again, None).unwrap(),
        "{name} plays differently"
    );
    let all: Vec<TrackIndex> = (0..song.track_count()).map(TrackIndex::new).collect();
    let options = LayoutOptions::default();
    assert!(
        layout_tracks(song, &all, TrackIndex::new(0), &options, fonts).unwrap()
            == layout_tracks(again, &all, TrackIndex::new(0), &options, fonts).unwrap(),
        "{name} is drawn differently"
    );
}

fn render(song: &Song) -> Vec<u8> {
    let bank = gscore_audio::SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine"))
        .unwrap();
    let mut wav = Vec::new();
    gscore_audio::write_wav_at(&mut wav, &Sequence::new(song, None).unwrap(), &bank, 22_050)
        .unwrap();
    wav
}

#[test]
fn an_edited_song_plays_and_looks_the_same_after_saving_and_opening() {
    let dir = TempDir::new("save");
    let fonts = Fonts::bundled().unwrap();
    for (name, _, song) in test_songs() {
        let before = Sequence::new(&song, None).unwrap();
        let mut editor = TabEditor::new(song, TrackIndex::new(0));
        let taken = edit(&mut editor);
        assert!(taken.len() >= 18, "{name} took only {taken:?}");
        assert!(before != Sequence::new(editor.song(), None).unwrap());
        let path = dir.0.join(format!("{name}.gp"));
        save(editor.song(), &path);
        let opened = gscore_session::open(&path).unwrap().song;
        assert_same(&name, editor.song(), &opened, &fonts);
        // Edited again from the file and undone: still the saved song.
        let mut again = TabEditor::new(opened, TrackIndex::new(0));
        let steps = edit(&mut again).len();
        for _ in 0..steps {
            let _ = again.undo().unwrap();
        }
        assert_same(&name, editor.song(), again.song(), &fonts);
    }
}

#[test]
fn a_song_recovered_after_a_crash_plays_and_looks_as_it_was_left() {
    let dir = TempDir::new("crash");
    let fonts = Fonts::bundled().unwrap();
    for (name, bytes, song) in test_songs() {
        let root = dir.0.join(&name);
        let mut journal = Journal::start(&root, None, &bytes).unwrap();
        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
        let steps = edit(&mut editor).len();
        // A few taken back, so the journal holds undo and redo too.
        let _ = editor.undo().unwrap();
        let _ = editor.undo().unwrap();
        let _ = editor.redo().unwrap();
        let commands = editor.take_applied();
        journal.record(&commands, editor.song());
        // Dropped without closing, as in a crash.
        drop(journal);
        let sessions = gscore_session::find_sessions(&root);
        assert_eq!(sessions.len(), 1, "{name}");
        let mut recovered = gscore_session::recover(&sessions[0]).unwrap();
        assert_eq!(recovered.lost, 0, "{name}");
        assert_same(&name, editor.song(), recovered.editor.song(), &fonts);
        // Its undo history leads back to the song as it was opened.
        for _ in 1..steps {
            let _ = recovered.editor.undo().unwrap();
        }
        assert_same(&name, &song, recovered.editor.song(), &fonts);
    }
}

#[test]
fn a_saved_song_renders_the_same_samples() {
    let dir = TempDir::new("render");
    for (name, _, song) in test_songs() {
        // One format is enough: the others hold the same songs.
        if !name.ends_with(".gp") {
            continue;
        }
        let mut editor = TabEditor::new(song, TrackIndex::new(0));
        let _ = edit(&mut editor);
        let path = dir.0.join(&name);
        save(editor.song(), &path);
        let opened = gscore_session::open(&path).unwrap().song;
        let expected = render(editor.song());
        assert!(expected.iter().skip(44).any(|byte| *byte != 0), "{name}");
        assert!(expected == render(&opened), "{name} sounds different");
    }
}

#[test]
fn a_song_of_an_older_format_plays_at_its_own_volume_and_place() {
    let sounds = |name: &str| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
        let song = gscore_session::open(&dir.join(name)).unwrap().song;
        Sequence::new(&song, None).unwrap().tracks[0].sound
    };
    for name in ["staff", "ornaments", "steel_guitar_dadgad"] {
        let old = sounds(&format!("{name}.gp5"));
        assert_eq!((old.volume, old.pan), (120, 64), "{name}");
        assert_eq!(old.pan, sounds(&format!("{name}.gp")).pan, "{name}");
    }
}

#[test]
fn a_song_exported_as_guitar_pro_5_keeps_its_mix() {
    for (name, _, song) in test_songs() {
        let song = after(
            &song,
            &[
                "insert_track track=2",
                "set_track_volume track=2 volume=40",
                "set_track_pan track=2 pan=100",
            ],
        );
        let (bytes, _) = gscore_session::export_bytes(&song, FileFormat::Gp5).unwrap();
        let back = gscore_session::open_bytes(Path::new("export.gp5"), bytes)
            .unwrap()
            .0
            .song;
        // The tracks' own values: GP5 has no place for the master's.
        let (before, after) = (mix(&song), mix(&back));
        assert_eq!(before.len(), after.len(), "{name}");
        for (before, after) in before.iter().zip(&after) {
            // Steps of 8 are the closest the format has.
            let near = before.1.abs_diff(after.1) <= 4 && before.2.abs_diff(after.2) <= 4;
            assert!(near, "{name}: {before:?} {after:?}");
        }
    }
}

#[test]
fn tracks_two_people_added_keep_their_own_mix_after_a_merge_and_a_save() {
    let dir = TempDir::new("merge");
    for (name, _, base) in test_songs() {
        let mine = after(
            &base,
            &[
                "insert_track track=2",
                "rename_track track=2 name=Mine",
                "set_track_volume track=2 volume=40",
                "set_track_pan track=2 pan=10",
                "set_fret track=2 measure=1 beat=1 string=1 fret=3",
            ],
        );
        let theirs = after(
            &base,
            &[
                "insert_track track=1",
                "rename_track track=1 name=Theirs",
                "set_track_volume track=1 volume=90",
                "set_track_pan track=1 pan=110",
                "set_fret track=1 measure=1 beat=1 string=2 fret=5",
            ],
        );
        let merged = gscore_sound_state::merge_all(&base, &mine, &theirs, Default::default()).song;
        for added in [("Mine", 40, 10), ("Theirs", 90, 110)] {
            let found = mix(&merged)
                .into_iter()
                .any(|(name, volume, pan)| (name.as_str(), volume, pan) == added);
            assert!(found, "{name}: {added:?} in {:?}", mix(&merged));
        }
        assert_saved_and_opened_the_same(&dir, &name, &merged);
    }
}

#[test]
fn a_changed_bar_stays_one_bar_when_the_other_side_inserts_one_before_it() {
    let fonts = Fonts::bundled().unwrap();
    for (name, _, base) in test_songs() {
        let bars = base.measure_count();
        for bar in [1, bars.div_ceil(2), bars] {
            let insert = format!("insert_measure measure={bar}");
            let switch =
                |bar: usize| format!("set_sound_switch track=1 measure={bar} position=500 sound=1");
            let mine = after(&base, &[&switch(bar)]);
            let theirs = after(&base, &[&insert]);
            let both = after(&base, &[&insert, &switch(bar + 1)]);
            let merged = gscore_sound_state::merge_all(&base, &mine, &theirs, Default::default());
            assert!(merged.score.conflicts.is_empty(), "{name}, bar {bar}");
            assert_same(&format!("{name}, bar {bar}"), &both, &merged.song, &fonts);
        }
    }
}

#[test]
fn a_merged_song_of_many_tracks_keeps_every_instrument() {
    let dir = TempDir::new("many");
    let (_, _, song) = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "staff.gp")
        .unwrap();
    let add = |track: usize| format!("insert_track track={track}");
    let lines: Vec<String> = (2..=12).map(add).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let base = after(&song, &lines);
    let mine = after(&base, &["set_track_volume track=11 volume=33"]);
    let theirs = after(&base, &["set_track_volume track=12 volume=77"]);
    let merged = gscore_sound_state::merge_all(&base, &mine, &theirs, Default::default()).song;
    let volumes = mix(&merged);
    assert_eq!((volumes[10].1, volumes[11].1), (33, 77));
    assert_saved_and_opened_the_same(&dir, "many", &merged);
}

fn assert_saved_and_opened_the_same(dir: &TempDir, name: &str, song: &Song) {
    let path = dir.0.join(format!("{name}.gp"));
    save(song, &path);
    let opened = gscore_session::open(&path).unwrap().song;
    assert_same(name, song, &opened, &Fonts::bundled().unwrap());
}

#[test]
fn every_test_song_exports_to_every_format_in_any_time_signature() {
    for (name, _, base) in test_songs() {
        for signature in [
            None,
            Some((3, 4)),
            Some((6, 8)),
            Some((7, 8)),
            Some((12, 8)),
        ] {
            let song = match signature {
                None => base.clone(),
                Some((beats, value)) => {
                    let line = format!(
                        "set_time_signature_here measure=1 numerator={beats} denominator={value}"
                    );
                    after(&base, &[&line])
                }
            };
            for format in [
                FileFormat::Gp,
                FileFormat::Gpx,
                FileFormat::Gp5,
                FileFormat::Gp4,
                FileFormat::Gp3,
            ] {
                let (bytes, _) = gscore_session::export_bytes(&song, format)
                    .unwrap_or_else(|error| panic!("{name}, {signature:?}: {error}"));
                let back = gscore_io::import_guitar_pro_from_bytes(&bytes)
                    .unwrap()
                    .song;
                assert_eq!(back.measure_count(), song.measure_count(), "{name}");
                let first = |song: &Song| {
                    let track = song.track(TrackIndex::new(0)).unwrap();
                    track.measures().next().unwrap().time_signature().unwrap()
                };
                assert_eq!(first(&back), first(&song), "{name}, {format:?}");
            }
        }
    }
}

/// Edits of what [`EDITS`] leaves out: sounds, lyrics, views, and deleting.
const MORE_EDITS: &[&str] = &[
    "set_lyric_line track=1 line=1 measure=1 text=la",
    "add_track_sound track=1 name=Lead program=30",
    "set_sound_switch track=1 measure=1 position=500 sound=2",
    "rename_track_sound track=1 sound=1 name=Clean",
    "move_track_sound track=1 sound=2 to=1",
    "set_score_view view=1 name=Solo tracks=1:tab",
    "set_track_volume track=1 volume=50",
    "set_track_program track=1 program=30",
    "delete_track_sound track=1 sound=1",
    "duplicate_track track=1",
    "delete_beat track=1 measure=1 beat=1",
    "delete_measure measure=1",
    "delete_track track=1",
];

#[test]
fn undoing_everything_gives_back_the_opened_song_and_redoing_the_edited_one() {
    // What is written to a file, played, and shown by the views, which no file has.
    let state = |song: &Song| {
        let (bytes, _) = gscore_session::export_bytes(song, FileFormat::Gp).unwrap();
        let sequence = Sequence::new(song, None).unwrap();
        (bytes, sequence, song.score_views())
    };
    for (name, _, song) in test_songs() {
        let opened = state(&song);
        // Each edit alone, then all in a row.
        let mut together = TabEditor::new(song.clone(), TrackIndex::new(0));
        let mut taken = 0;
        for line in EDITS.iter().chain(MORE_EDITS) {
            let command = gscore_edit::parse_line(line).unwrap().unwrap();
            taken += usize::from(together.execute_command(command.clone()).is_ok());
            let mut alone = TabEditor::new(song.clone(), TrackIndex::new(0));
            if alone.execute_command(command).is_err() {
                continue;
            }
            let edited = state(alone.song());
            let _ = alone.undo().unwrap();
            assert!(state(alone.song()) == opened, "{name}: undo {line}");
            let _ = alone.redo().unwrap();
            assert!(state(alone.song()) == edited, "{name}: redo {line}");
        }
        let edited = state(together.song());
        for _ in 0..taken {
            let _ = together.undo().unwrap();
        }
        assert!(!together.can_undo());
        assert!(state(together.song()) == opened, "{name}: undo all");
        for _ in 0..taken {
            let _ = together.redo().unwrap();
        }
        assert!(state(together.song()) == edited, "{name}: redo all");
    }
}

#[test]
fn volume_and_pan_changes_are_heard_the_same_after_a_save_in_every_format() {
    use gscore_model::{MixPoint, MixTarget};
    let point = |position, target, value, gradual| MixPoint {
        position,
        target,
        value,
        gradual,
    };
    let (_, _, plain) = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "note_lengths.gp")
        .unwrap();
    // The older formats know steps of 8.
    let points = [
        (0, 1, point(0.0, MixTarget::Volume, 48, false)),
        (0, 1, point(0.5, MixTarget::Pan, 0, false)),
        (0, 2, point(0.0, MixTarget::Volume, 48, true)),
        (0, 3, point(0.0, MixTarget::Volume, 112, false)),
    ];
    let song = gscore_model::testing::with_mix_points(&plain, &points);
    let played = |song: &Song| Sequence::new(song, None).unwrap().performance.tracks[0].clone();
    let changes = played(&song).mix_changes;
    assert!(changes.len() > 10, "the gradual one is many: {changes:?}");
    assert!(played(&plain).mix_changes.is_empty());
    assert!(render(&song) != render(&plain), "the changes are heard");
    for (name, format) in [
        ("a.gp", FileFormat::Gp),
        ("a.gp5", FileFormat::Gp5),
        ("a.gp4", FileFormat::Gp4),
        ("a.gp3", FileFormat::Gp3),
    ] {
        let (bytes, losses) = gscore_session::export_bytes(&song, format).unwrap();
        let mix = |loss: &&gscore_model::Difference| loss.what == "volume and pan changes";
        assert_eq!(losses.iter().find(mix), None, "{name}");
        let opened = gscore_session::open_bytes(Path::new(name), bytes).unwrap();
        assert_eq!(played(&opened.0.song).mix_changes, changes, "{name}");
        if format == FileFormat::Gp {
            assert!(
                render(&opened.0.song) == render(&song),
                "{name} sounds different"
            );
        }
    }
}

#[test]
fn tempo_changes_are_heard_the_same_after_a_save_in_every_format() {
    let (_, _, plain) = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "note_lengths.gp")
        .unwrap();
    // At a bar's start, on a later beat, and gradually over a bar.
    let changes = [(0, 2, 0, 90, 0), (0, 2, 1, 150, 0), (0, 4, 0, 60, 4)];
    let song = gscore_model::testing::with_tempo_changes(&plain, &changes);
    let tempo = |song: &Song| Sequence::new(song, None).unwrap().tempo;
    let expected = tempo(&song);
    assert!(expected.points().len() > 10, "{expected:?}");
    for (name, format) in [
        ("a.gp", FileFormat::Gp),
        ("a.gp5", FileFormat::Gp5),
        ("a.gp4", FileFormat::Gp4),
        ("a.gp3", FileFormat::Gp3),
    ] {
        let (bytes, losses) = gscore_session::export_bytes(&song, format).unwrap();
        let tempos = |loss: &&gscore_model::Difference| loss.what.contains("tempo");
        assert_eq!(losses.iter().find(tempos), None, "{name}");
        let opened = gscore_session::open_bytes(Path::new(name), bytes).unwrap();
        assert_eq!(tempo(&opened.0.song), expected, "{name}");
        // And from there to a Guitar Pro 7 file, as an old song is saved.
        let again = gscore_session::export_bytes(&opened.0.song, FileFormat::Gp).unwrap();
        let again = gscore_session::open_bytes(Path::new("b.gp"), again.0).unwrap();
        assert_eq!(tempo(&again.0.song), expected, "{name} saved as .gp");
    }
    // A bar inserted before them moves them along.
    let longer = after(&song, &["insert_measure measure=1"]);
    assert_eq!(longer.tempo_at(gscore_model::MeasureIndex::new(3)), 90);
}

#[test]
fn beams_and_stems_the_user_set_look_the_same_after_a_save() {
    let fonts = Fonts::bundled().unwrap();
    let (_, _, plain) = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "note_lengths.gp")
        .unwrap();
    // Every bar: a split, a join and both stem directions.
    let set: Vec<_> = (0..plain.measure_count())
        .flat_map(|bar| {
            [
                (bar, 1, true, false, Some(false)),
                (bar, 2, false, true, Some(true)),
                (bar, 4, false, true, None),
            ]
        })
        .collect();
    let song = gscore_model::testing::with_beams(&plain, &set);
    let drawn = |song: &Song| {
        let options = LayoutOptions::default();
        let first = TrackIndex::new(0);
        layout_tracks(song, &[first], first, &options, &fonts).unwrap()
    };
    let expected = drawn(&song);
    assert!(expected != drawn(&plain), "they are drawn");
    for (name, format) in [("a.gp", FileFormat::Gp), ("a.gp5", FileFormat::Gp5)] {
        let (bytes, _) = gscore_session::export_bytes(&song, format).unwrap();
        let opened = gscore_session::open_bytes(Path::new(name), bytes).unwrap();
        // And from there to a Guitar Pro 7 file, as an old song is saved.
        let again = gscore_session::export_bytes(&opened.0.song, FileFormat::Gp).unwrap();
        let again = gscore_session::open_bytes(Path::new("b.gp"), again.0).unwrap();
        let looks = |found: &Song| {
            let found = differences(&song, found);
            let of_beams =
                |d: &&gscore_model::Difference| d.what.contains("beam") || d.what.contains("stem");
            found.iter().find(of_beams).cloned()
        };
        assert_eq!(looks(&opened.0.song), None, "{name}");
        assert_eq!(looks(&again.0.song), None, "{name} saved as .gp");
        if format == FileFormat::Gp {
            assert!(
                drawn(&opened.0.song) == expected,
                "{name} is drawn differently"
            );
        }
    }
}

/// A master fade-out is heard on every track, on top of the track's own changes, and is
/// still there after a save. Where Guitar Pro has it switched off it stays silent, and an
/// older format says that it is lost.
#[test]
fn master_volume_changes_are_played_saved_and_named_when_lost() {
    use gscore_model::{MixPoint, MixTarget};
    let point = |target, position, value, gradual| MixPoint {
        position,
        target,
        value,
        gradual,
    };
    let (_, _, plain) = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "note_lengths.gp")
        .unwrap();
    let own = [(0, 1, point(MixTarget::Volume, 0.0, 50, false))];
    let own = gscore_model::testing::with_mix_points(&plain, &own);
    let fade = [
        (2, point(MixTarget::Volume, 0.0, 97, true)),
        (2, point(MixTarget::Pan, 0.5, 0, false)),
        (3, point(MixTarget::Volume, 0.0, 0, false)),
    ];
    let fading = |bypassed| gscore_model::testing::with_master_points(&own, &fade, bypassed);
    let song = fading(None);
    let sequence = |song: &Song| Sequence::new(song, None).unwrap();
    let played = |song: &Song| sequence(song).performance.tracks[0].clone();
    let sound_at = |bar: usize, share: u64| {
        let sequence = sequence(&song);
        let span = &sequence.measures[bar];
        let tick = span.start + (span.end - span.start) * share / 4;
        let sound = sequence.sound_at(TrackIndex::new(0), tick).unwrap();
        (sound.volume, sound.pan)
    };
    let pan = played(&plain).sound.pan;
    assert_eq!(sound_at(1, 0), (50, pan));
    assert_eq!(sound_at(2, 0), (50, pan));
    let (half, left) = sound_at(2, 2);
    assert!(
        (24..=26).contains(&half) && left == pan.saturating_sub(64),
        "{half} {left}"
    );
    assert_eq!(sound_at(3, 0).0, 0);

    let switched_off = fading(Some("DSPParam_00 DSPParam_01"));
    assert_eq!(played(&switched_off).mix_changes, played(&own).mix_changes);
    let only_pan = fading(Some("DSPParam_00"));
    assert!(
        played(&only_pan)
            .mix_changes
            .iter()
            .all(|change| change.volume == 50)
    );

    let lost = "master volume and pan changes";
    for (song, format, named) in [
        (&song, FileFormat::Gp, false),
        (&switched_off, FileFormat::Gp, false),
        (&song, FileFormat::Gp5, true),
        (&switched_off, FileFormat::Gp5, false),
    ] {
        let (bytes, losses) = gscore_session::export_bytes(song, format).unwrap();
        let found = losses.iter().any(|loss| loss.what == lost);
        assert_eq!(found, named, "{format:?}: {losses:?}");
        if format == FileFormat::Gp {
            let opened = gscore_session::open_bytes(Path::new("a.gp"), bytes).unwrap();
            assert_eq!(played(&opened.0.song).mix_changes, played(song).mix_changes);
        }
    }

    let changed = gscore_model::diff::diff(&own, &song).song;
    let text = |what| {
        changed
            .iter()
            .find(|field| field.what == what)
            .map(|field| field.after.clone())
    };
    assert_eq!(
        text("master volume changes").as_deref(),
        Some("bar 3: 97, gradual; bar 4: 0")
    );
    assert_eq!(
        text("master pan changes").as_deref(),
        Some("bar 3 at 50%: 0")
    );
}

/// Saved and opened, a tempo is written with the note it counted; a changed one counts
/// quarters. Guitar Pro 5 has only quarters, and the comparison says so.
#[test]
fn a_tempo_in_dotted_quarters_looks_the_same_after_a_save() {
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp"),
    )
    .unwrap();
    let song = gscore_session::open_bytes(Path::new("a.gp"), bytes).unwrap();
    let song = gscore_model::testing::with_tempo_mark(&song.0.song, 1, 3, 80.0, 120);
    let saved = |song: &Song, format, name: &str| {
        let (bytes, _) = gscore_session::export_bytes(song, format).unwrap();
        gscore_session::open_bytes(Path::new(name), bytes)
            .unwrap()
            .0
            .song
    };
    let signs = |song: &Song| -> Vec<String> {
        let fonts = Fonts::bundled().unwrap();
        let first = [TrackIndex::new(0)];
        let layout =
            layout_tracks(song, &first, first[0], &LayoutOptions::default(), &fonts).unwrap();
        let texts = layout.ops.iter().filter_map(|op| match op {
            gscore_layout::DrawOp::Text { text, .. } => Some(text.clone()),
            _ => None,
        });
        texts.filter(|text| text.starts_with("= ")).collect()
    };
    let bar = gscore_model::MeasureIndex::new(1);
    assert!(signs(&song).contains(&"= 80".to_owned()));
    let opened = saved(&song, FileFormat::Gp, "a.gp");
    assert_eq!(opened.tempo_mark(bar), song.tempo_mark(bar));
    assert_eq!(signs(&opened), signs(&song));

    let old = saved(&song, FileFormat::Gp5, "a.gp5");
    assert_eq!(old.tempo_mark(bar), None);
    let named = differences(&song, &old);
    assert!(
        named.iter().any(|loss| loss.what == "tempo's note"),
        "{named:?}"
    );

    let mut edited = opened;
    let _ = edited.set_measure_tempo(bar, 90).unwrap();
    let again = saved(&edited, FileFormat::Gp, "a.gp");
    assert_eq!(again.tempo_mark(bar), None);
    assert!(signs(&again).contains(&"= 90".to_owned()));
}

/// The lines around the music go to Guitar Pro 5 and back, follow a later edit of the song's
/// information, and what Guitar Pro 5 has no place for is named.
#[test]
fn a_songs_own_page_lines_survive_every_format_that_has_them() {
    let song = test_songs()
        .into_iter()
        .find(|(name, ..)| name == "staff.gp");
    let song = song.unwrap().2;
    let song = gscore_model::testing::with_style(
        &song,
        &[
            ("Header/Music", "Tune: %MUSIC%"),
            ("Footer/PageNumber", "%PAGE% of %PAGES%"),
            ("Odd/OddFooter", "%PAGE% of %PAGES%"),
        ],
        &[("Header/drawAlbum", false)],
    );
    let through = |song: &Song, format, name: &str| {
        let (bytes, _) = gscore_session::export_bytes(song, format).unwrap();
        gscore_session::open_bytes(Path::new(name), bytes)
            .unwrap()
            .0
            .song
    };
    let old = through(&song, FileFormat::Gp5, "a.gp5");
    assert_eq!(old.page_texts(), song.page_texts());
    let mut new = through(&old, FileFormat::Gp, "a.gp");
    assert_eq!(new.page_texts(), song.page_texts());
    let field = gscore_model::SongTextField::Composer;
    let _ = new.set_text(field, "Somebody else").unwrap();
    let new = through(&new, FileFormat::Gp, "a.gp");
    let fonts = Fonts::bundled().unwrap();
    let first = [TrackIndex::new(0)];
    let options = LayoutOptions::default().on_pages();
    let layout = layout_tracks(&new, &first, first[0], &options, &fonts).unwrap();
    let written = |wanted: &str| {
        layout.ops.iter().any(|op| match op {
            gscore_layout::DrawOp::Text { text, .. } => text == wanted,
            _ => false,
        })
    };
    assert!(written("Tune: Somebody else"));
    assert!(written(&format!("1 of {}", layout.pages.len())));

    let tabber = gscore_model::testing::with_style(&song, &[], &[("Header/drawTabber", true)]);
    let (_, lost) = gscore_session::export_bytes(&tabber, FileFormat::Gp5).unwrap();
    assert!(
        lost.iter()
            .any(|loss| loss.what == "header and footer texts"),
        "{lost:?}"
    );
}
