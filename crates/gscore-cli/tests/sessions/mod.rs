//! Random editing sessions for the workflow tests: a seed names a session, and one that
//! fails is cut down to the edits that matter.

#![allow(dead_code, unreachable_pub)]

use std::path::{Path, PathBuf};

use gscore_edit::TabEditor;
use gscore_model::{Difference, Song, TrackIndex, differences};
use gscore_play::Sequence;
use gscore_session::{FileFormat, SaveOptions};
use gscore_sound_state::state::{SongState, for_editing, for_saving, with_state_applied};

/// A tiny linear congruential generator (the constants are Knuth's), so that a seed names
/// a session.
pub struct Rng(pub u64);

impl Rng {
    /// A number from `from` to `to`.
    pub fn number(&mut self, from: i32, to: i32) -> i32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let span = u64::try_from(to - from + 1).unwrap();
        from + i32::try_from((self.0 >> 33) % span).unwrap()
    }

    pub fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        let last = i32::try_from(of.len()).unwrap() - 1;
        of[usize::try_from(self.number(0, last)).unwrap()]
    }
}

/// Edits, with `T`, `M`, `B` and `S` for a track, a bar, a beat and a string, `a..b` for a
/// number, and `x|y` for one of several words.
pub const EDITS: &[&str] = &[
    "set_fret track=T measure=M beat=B string=S fret=0..24",
    "set_fret track=T measure=M beat=B string=S fret=0..12",
    "set_fret track=T measure=M voice=2 beat=1..3 string=S fret=0..12",
    "clear_note track=T measure=M beat=B string=S",
    "move_note track=T measure=M beat=B string=S semitones=-12|-1|2|5",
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
    "set_note_effect track=T measure=M beat=B string=S effect=slide \
     value=shift_slide_to:true|out_downwards:true|into_from_below:true",
    "set_note_effect track=T measure=M beat=B string=S effect=vibrato value=slight|wide|none",
    "set_note_effect track=T measure=M beat=B string=S effect=bend value=up:0:0,6:4,12:0",
    "set_beat_effect track=T measure=M beat=B effect=pick_stroke value=down|up|none",
    "set_beat_effect track=T measure=M beat=B effect=whammy value=0:0,12:-4|none",
    "set_palm_mutes track=T from=M to=M strings=5,6 on=true|false",
    "set_let_rings track=T from=M to=M strings=1,2,3 on=true|false",
    "refinger track=T from=M to=M to_frets=0-4|5-9|10-14|0-24 to_strings=1,2,3,4,5,6|1,2|3,4",
    "fix_bars track=T from=M to=M",
    "move_to_voice track=T from=M to=M strings=5,6|1,2|3 from_voice=1|2 to_voice=1|2|3",
    "swap_voices track=T from=M to=M from_voice=1|2 to_voice=2|1|4",
    "clear_voices track=T from=M to=M clear_voice=2|3",
    "clear_voices track=T from=M to=M",
    "move_to_string track=T from=M to=M strings=2,3,4 direction=higher|lower",
    "move_to_string track=T from=M to=M strings=5,6 direction=higher|lower keep=fret|pitch",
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
    "set_pickup pickup=true|false",
    "set_simile_mark track=T measure=M mark=none|simple",
    "set_measure_tempo measure=M tempo=60..200",
    "set_tempo tempo=60..200",
    "set_system_break track=T measure=M break=none|line|page",
    "set_score_line_break measure=M on=true|false",
    "set_bars_per_system track=T bars=1..5",
    "set_line_rules for=song|track1 bars=1..6 even=true|false start=flow|line|page last=auto|stretch|join|short",
    "set_line_rules for=track1|track2 bars=1..6 even=true|false",
    "set_section_line_rules measure=M bars=1..6 start=flow|line|page",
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
    "set_track_written_pitch track=T semitones=-9..3 octave=-1..1",
    "set_track_strings track=T strings=4..8",
    "set_track_string_pitch track=T string=6 pitch=D2|E2",
    "set_track_staves track=T staves=both|tab|notation",
    "set_grand_staff track=T on=true|false",
    "set_track_tuning track=T strings=E1,A1,D2,G2|E2,A2,D3,G3,B3,E4|G3,D4,A4,E5 capo=0..3",
    "set_track_drums track=T drums=true|false",
    "add_track_sound track=T name=Lead|Clean program=0..100",
    "set_sound_switch track=T measure=M position=0|250|500 sound=1..2",
    "delete_track_sound track=T sound=1..2",
    "transpose_notes track=T semitones=-2|2",
    "transpose_tunings track=T semitones=-2|1",
    "transpose_track track=T semitones=-3|3",
    "set_lyric_line track=T line=1 measure=M text=%%la%20la|oh-no",
    // Volume, pan, tempo and pedal along the song.
    "set_mix_point track=T measure=M position=0|250|500|1000 target=volume|pan value=0..127 \
     gradual=true|false",
    "set_mix_point track=T measure=M position=0|250|500|1000 target=volume|pan value=0..127 \
     gradual=true|false",
    "remove_mix_point track=T measure=M position=0|250|500|1000 target=volume|pan",
    "switch_mix_points track=T target=volume|pan on=true|false",
    "set_master_point measure=M position=0|250|500|1000 target=volume|pan value=0..127 \
     gradual=true|false",
    "remove_master_point measure=M position=0|250|500|1000 target=volume|pan",
    "switch_master_points target=volume|pan on=true|false",
    "set_master_volume volume=0..127",
    "set_tempo_point measure=M position=0|250|500 tempo=60..200 gradual=true|false",
    "remove_tempo_point measure=M position=0|250|500",
    "set_tempo_label measure=M position=0|250|500 label=Faster|Slow hidden=true|false",
    "remove_sound_switch track=T measure=M position=0|250|500",
    "set_midi_point track=T measure=M position=0|250|500 messages=%%PC%203|%%CC%2069%3D2%20ch%20all|%%PC%201%2CCC%207%3D100",
    "remove_midi_point track=T measure=M position=0|250|500",
    "move_track_sound track=T sound=1..2 to=1..2",
    "rename_track_sound track=T sound=1..2 name=Clean|Solo",
    "set_track_sound_program track=T sound=1..2 program=0..100",
    "set_pedal track=T measure=M position=0|500 to=M to_position=500|1000 on=true|false",
    // Signs and lines put in place by hand.
    "move_mark track=T measure=M beat=B mark=hammer|slide|bend string=S x=-200..200 y=-300..300 \
     line=tab_top|notation_top staves=both|tab|notation",
    "move_mark track=T measure=M beat=B mark=text|dynamic|chord x=-200..200 y=-300..300 \
     line=tab_top|notation_top staves=both|tab|notation start=0,0|50,-20 end=0,0|-50,10",
    "move_mark track=T measure=M beat=B mark=text|dynamic|chord x=none",
    "set_line_bars for=song|track1|view1 measure=M line=1..3 bars=1..6",
    "set_line_base for=track1|track2|view1 base=auto|song|view1|view2",
    "take_file_lines for=song|track1",
    "set_score_view view=1..2 name=Band|Solo tracks=1:both|1:tab,2:both|2:notation \
     hide_empty=true|false",
    "delete_score_view view=1..2",
    "set_track_visible track=T visible=true|false",
    "set_page_line line=title|artist|page_number text=%25TITLE%25|A%20song align=left|right \
     shown=true|false",
    // What notes are written as, and passages. Not `set_transpose_active`: it is for
    // listening only and no file keeps it.
    "set_concert_tone on=true|false",
    "set_transposition semitones=-3..3",
    "set_multi_voice on=true|false",
    "set_held_bend track=T measure=M beat=B string=S value=up:0:0,12:4|none",
    "transpose_passage track=T from=M to=M steps=-3|-1|2|4 what=notes|chords|both",
    "transpose_passage track=T from=M to=M semitones=-2|3|12 what=both",
    "transpose_song semitones=-2|3",
    "set_track_instrument track=T instrument=acousticPiano|trumpet|nylonGuitar",
    "set_track_let_ring track=T on=true|false",
    "set_track_mute track=T mute=true|false",
    "set_track_solo track=T solo=true|false",
];

/// One of [`EDITS`] at a place in `song`.
pub fn random_edit(rng: &mut Rng, song: &Song) -> String {
    let edit = rng.one(EDITS);
    filled(edit, rng, song)
}

/// `edit`, one of [`EDITS`], at a place in `song`.
pub fn filled(edit: &str, rng: &mut Rng, song: &Song) -> String {
    let count = |count: usize| i32::try_from(count).unwrap().max(1);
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
pub fn run(editor: &mut TabEditor, line: &str) -> bool {
    let command = gscore_edit::parse_line(line).unwrap_or_else(|error| panic!("{line}: {error}"));
    editor.execute_command(command.unwrap()).is_ok()
}

/// A linked recording with a sync point on every other bar and on notes inside some.
pub const MEDIA: &str = r#"{"enabled":true,"points":[{"measure":0,"beat":0,"media_micros":0},
    {"measure":0,"beat":1,"media_micros":600000},{"measure":0,"beat":2,"media_micros":1100000},
    {"measure":2,"beat":0,"media_micros":4000000},{"measure":3,"beat":1,"media_micros":6500000},
    {"measure":4,"beat":0,"media_micros":8000000}]}"#;

/// The test songs a session starts from, by name, each linked to a recording.
pub fn songs() -> Vec<(String, Song)> {
    let dir = std::env::var_os("SONGS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic"),
        PathBuf::from,
    );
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

/// `length` random edits that `song` takes, one after the other.
pub fn session(song: &Song, seed: u64, length: usize) -> Vec<String> {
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

/// `lines` without the edits that `fails` does without.
pub fn shortened(mut lines: Vec<String>, fails: impl Fn(&[String]) -> bool) -> Vec<String> {
    let mut step = lines.len().div_ceil(2).max(1);
    loop {
        let mut at = 0;
        while at < lines.len() {
            let mut fewer = lines.clone();
            fewer.drain(at..(at + step).min(lines.len()));
            if fails(&fewer) {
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

/// `song` as a file has it: saved and opened again, or why it cannot be.
pub fn reopened(song: &Song) -> Result<Song, String> {
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    let (saved, _) = for_saving(song.clone());
    let (bytes, _) = gscore_session::save_bytes(&saved, options).map_err(|error| {
        format!("not saved: {error:?}")
            .chars()
            .take(300)
            .collect::<String>()
    })?;
    let opened = gscore_session::open_bytes(Path::new("a.gp"), bytes).unwrap();
    Ok(with_state_applied(opened.0.song))
}

/// How `got` differs from `wanted` when opened, in its music, its sync or how it plays.
pub fn unlike(wanted: &Song, got: &Song) -> Option<String> {
    let [wanted, got] = &[wanted, got].map(|song| for_editing(song.clone()));
    let found = differences(wanted, got);
    if !found.is_empty() {
        let found: Vec<String> = found.iter().take(3).map(Difference::readable).collect();
        return Some(found.join("; "));
    }
    let shown = gscore_model::diff(wanted, got);
    if !shown.is_empty() {
        let shown: String = format!("{shown:?}").chars().take(600).collect();
        return Some(format!("the comparison shows {shown}"));
    }
    if wanted.media_state() != got.media_state() {
        return Some("the linked recording".to_owned());
    }
    let kept = |song: &Song| SongState::of_song(song).unwrap();
    if kept(wanted) != kept(got) {
        let lines = |song: &Song| -> Vec<String> {
            let text = format!("{:#?}", kept(song));
            text.lines().map(|line| line.trim().to_owned()).collect()
        };
        let (wanted, got) = (lines(wanted), lines(got));
        let only = |these: &[String], others: &[String]| {
            let these = these.iter().filter(|line| !others.contains(line));
            these.take(12).cloned().collect::<Vec<_>>().join(" ")
        };
        return Some(format!(
            "GuitarScore's own settings, {} lines instead of {}: [{}] instead of [{}]",
            got.len(),
            wanted.len(),
            only(&got, &wanted),
            only(&wanted, &got)
        ));
    }
    let played = |song: &Song| Sequence::new(song, None).ok();
    (played(wanted) != played(got)).then(|| "how it plays".to_owned())
}
