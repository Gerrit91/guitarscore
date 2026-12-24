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

/// A tiny linear congruential generator (the constants are Knuth's), so that a seed names
/// a session.
struct Rng(u64);

impl Rng {
    /// A number from `from` to `to`.
    fn number(&mut self, from: i32, to: i32) -> i32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let span = u64::try_from(to - from + 1).unwrap();
        from + i32::try_from((self.0 >> 33) % span).unwrap()
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        let last = i32::try_from(of.len()).unwrap() - 1;
        of[usize::try_from(self.number(0, last)).unwrap()]
    }
}

/// Edits, with `T`, `M`, `B` and `S` for a track, a bar, a beat and a string, `a..b` for a
/// number, and `x|y` for one of several words.
const EDITS: &[&str] = &[
    "set_fret track=T measure=M beat=B string=S fret=0..24",
    "set_fret track=T measure=M beat=B string=S fret=0..12",
    "set_fret track=T measure=M voice=2 beat=1..3 string=S fret=0..12",
    "clear_note track=T measure=M beat=B string=S",
    "set_duration track=T measure=M beat=B duration=1/2|1/4|1/8|1/16|1/8.|1/8*3:2|1/16*3:2",
    "insert_beat track=T measure=M beat=B duration=1/4|1/8|1/16|1/8*3:2",
    "insert_beat track=T measure=M voice=2 beat=1 duration=1/4|1/8",
    "delete_beat track=T measure=M beat=B",
    "set_beat_rest track=T measure=M beat=B",
    "set_tie track=T measure=M beat=B string=S tie=yes|no",
    "set_beat_tie track=T measure=M beat=B tie=yes|no",
    "set_grace_beat track=T measure=M beat=B grace=yes|no",
    "set_beat_text track=T measure=M beat=B text=Hello|a|%%",
    "set_chord_diagram track=T measure=M beat=B name=C|Am7 frets=x,3,2,0,1,0",
    "set_dead_note track=T measure=M beat=B string=S dead=yes|no",
    "set_dynamic track=T measure=M beat=B dynamic=pp|mf|fff",
    "set_beat_spacing track=T measure=M beat=B offset=-100..200",
    "set_note_effect track=T measure=M beat=B string=S effect=bend value=up:0:4|none",
    "set_note_effect track=T measure=M beat=B string=S \
     effect=hammer|ghost|let_ring|staccato|palm_mute value=true|false",
    "set_beat_effect track=T measure=M beat=B effect=pick_stroke value=down|up|none",
    "set_beat_effect track=T measure=M beat=B effect=whammy value=0:0,12:-4|none",
    "set_palm_mutes track=T from=M to=M strings=5,6 on=true|false",
    "insert_measure measure=M",
    "insert_measure measure=M",
    "delete_measure measure=M",
    "move_measures measure=M count=1..2 to=M",
    "set_time_signature measure=M numerator=3|4|6|7 denominator=4|8",
    "set_time_signature_here measure=M numerator=2|3|5 denominator=4",
    "set_key_signature measure=M key=-4..4 minor=false|true",
    "set_section measure=M title=Verse|Solo",
    "clear_section measure=M",
    "set_repeat measure=M start=true|false end=0..3 endings=0..2",
    "set_double_bar measure=M double_bar=true|false",
    "set_feel measure=M feel=none|eighth|sixteenth",
    "set_directions measure=M directions=none|segno|da_coda|coda|da_capo_al_coda|fine",
    "set_fermata measure=M fermata=long|short|none",
    "set_clef track=T measure=M clef=treble|bass|alto|tenor",
    "set_free_time measure=M free_time=true|false",
    "set_simile_mark track=T measure=M mark=none|simple",
    "set_measure_tempo measure=M tempo=60..200",
    "set_tempo tempo=60..200",
    "set_system_break track=T measure=M break=none|line|page",
    "set_score_line_break measure=M on=true|false",
    "set_bars_per_system track=T bars=1..5",
    "set_measure_scale measure=M width=50..200",
    "set_measure_scale track=T measure=M width=50..200",
    "insert_track track=T",
    "duplicate_track track=T",
    "move_track from=T to=T",
    "delete_track track=T",
    "rename_track track=T name=Lead|Rhythm",
    "set_track_volume track=T volume=0..127",
    "set_track_pan track=T pan=0..127",
    "set_track_program track=T program=0..100",
    "set_track_capo track=T capo=0..5",
    "set_track_strings track=T strings=4..8",
    "set_track_string_pitch track=T string=6 pitch=D2|E2",
    "set_track_staves track=T staves=both|tab|notation",
    "set_track_drums track=T drums=true|false",
    "add_track_sound track=T name=Lead|Clean program=0..100",
    "set_sound_switch track=T measure=M position=0|250|500 sound=1..2",
    "delete_track_sound track=T sound=1..2",
    "transpose_notes track=T semitones=-2|2",
    "transpose_tunings track=T semitones=-2|1",
    "transpose_track track=T semitones=-3|3",
    "set_lyric_line track=T line=1 measure=M text=%%la%20la|oh-no",
];

/// One of [`EDITS`] at a place in `song`.
fn random_edit(rng: &mut Rng, song: &Song) -> String {
    let count = |count: usize| i32::try_from(count).unwrap().max(1);
    let edit = rng.one(EDITS);
    let words = edit.split(' ').filter(|word| !word.is_empty());
    let words = words.map(|word| {
        let Some((name, value)) = word.split_once('=') else {
            return word.to_owned();
        };
        let value = match value {
            "T" => rng.number(1, count(song.track_count())).to_string(),
            "M" => rng.number(1, count(song.measure_count())).to_string(),
            "B" => rng.number(1, 6).to_string(),
            "S" => rng.number(1, 6).to_string(),
            _ => match value.split_once("..") {
                Some((from, to)) => rng
                    .number(from.parse().unwrap(), to.parse().unwrap())
                    .to_string(),
                None => rng.one(&value.split('|').collect::<Vec<_>>()).to_owned(),
            },
        };
        format!("{name}={value}")
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Runs `line`; whether the song took it.
fn run(editor: &mut TabEditor, line: &str) -> bool {
    let command = gscore_edit::parse_line(line).unwrap_or_else(|error| panic!("{line}: {error}"));
    editor.execute_command(command.unwrap()).is_ok()
}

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

/// `lines` without the edits that `song` goes wrong without.
fn shortened(song: &Song, mut lines: Vec<String>, fonts: &Fonts) -> Vec<String> {
    let mut step = lines.len().div_ceil(2);
    loop {
        let mut at = 0;
        while at < lines.len() {
            let mut fewer = lines.clone();
            fewer.drain(at..(at + step).min(lines.len()));
            if fault(song, &fewer, fonts).is_some() {
                lines = fewer;
            } else {
                at += step;
            }
        }
        if step == 1 {
            return lines;
        }
        step = step.div_ceil(2);
    }
}

/// A linked recording with a sync point on every other bar and on notes inside some.
const MEDIA: &str = r#"{"enabled":true,"points":[{"measure":0,"beat":0,"media_micros":0},
    {"measure":0,"beat":1,"media_micros":600000},{"measure":0,"beat":2,"media_micros":1100000},
    {"measure":2,"beat":0,"media_micros":4000000},{"measure":3,"beat":1,"media_micros":6500000},
    {"measure":4,"beat":0,"media_micros":8000000}]}"#;

/// The test songs a session starts from, by name, each linked to a recording.
fn songs() -> Vec<(String, Song)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let extension = path.extension().and_then(|extension| extension.to_str());
            matches!(extension, Some("gp" | "gp5"))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    paths
        .iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let mut song = gscore_session::open(path).unwrap().song;
            let _ = song.set_media_state(Some(MEDIA.to_owned())).unwrap();
            (name, song)
        })
        .collect()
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
        "staff.gp5",
        &["transpose_tunings track=1 semitones=-12"],
        "a bass of an old song, whose bars name no clef, was written with a treble clef",
    ),
];

fn session(song: &Song, seed: u64, length: usize) -> Vec<String> {
    let mut rng = Rng(seed);
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let mut lines = Vec::new();
    while lines.len() < length {
        let line = random_edit(&mut rng, editor.song());
        if run(&mut editor, &line) {
            lines.push(line);
        }
    }
    lines
}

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
                let lines = shortened(&song, lines, &fonts);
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
