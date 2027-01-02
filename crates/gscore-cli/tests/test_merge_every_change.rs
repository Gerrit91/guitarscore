//! Every command that changes a song, one by one and in pairs, through the comparison and
//! the merge: a change is shown, asked about, and given back whole by the side taken; two
//! people's changes that have nothing to do with each other are both kept. A command that
//! is in no list here fails [`every_command_is_merged_in_these_tests`].

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use gscore_edit::TabEditor;
use gscore_model::{Choice, Song, TrackIndex};
use gscore_sound_state::merge::{MergeChoices, MergedSong, merge_all, merge_all_two};
use gscore_sound_state::sound_diff;

mod sessions;

use sessions::{Rng, reopened, songs, unlike};

/// What is there before (`;` between lines), and the change.
const CHANGES: &[(&str, &str)] = &[
    // Notes and beats.
    ("", "set_fret track=1 measure=2 beat=1 string=2 fret=9"),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "clear_note track=1 measure=2 beat=1 string=2",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "move_note track=1 measure=2 beat=1 string=2 semitones=2",
    ),
    ("", "set_duration track=1 measure=2 beat=1 duration=1/16"),
    ("", "insert_beat track=1 measure=2 beat=1 duration=1/16"),
    ("", "delete_beat track=1 measure=2 beat=1"),
    ("", "set_beat_rest track=1 measure=2 beat=1"),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_dead_note track=1 measure=2 beat=1 string=2 dead=yes",
    ),
    (
        "set_fret track=1 measure=1 beat=1 string=2 fret=9;set_fret track=1 measure=1 beat=2 string=2 fret=9",
        "set_tie track=1 measure=1 beat=2 string=2 tie=yes",
    ),
    (
        "set_fret track=1 measure=1 beat=1 string=2 fret=9;set_fret track=1 measure=1 beat=2 string=2 fret=9",
        "set_beat_tie track=1 measure=1 beat=2 tie=yes",
    ),
    ("", "set_grace_beat track=1 measure=2 beat=1 grace=yes"),
    ("", "set_dynamic track=1 measure=2 beat=1 dynamic=pp"),
    ("", "set_beat_text track=1 measure=2 beat=1 text=ring"),
    (
        "",
        "set_chord_diagram track=1 measure=2 beat=1 name=Am7 frets=x,0,2,0,1,0",
    ),
    ("", "set_beat_spacing track=1 measure=2 beat=1 offset=50"),
    (
        "",
        "set_beat_effect track=1 measure=2 beat=1 effect=pick_stroke value=down",
    ),
    (
        "",
        "set_beat_effect track=1 measure=2 beat=1 effect=whammy value=0:0,12:-4",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_note_effect track=1 measure=2 beat=1 string=2 effect=bend value=up:0:4",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_note_effect track=1 measure=2 beat=1 string=2 effect=ghost value=true",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_note_effect track=1 measure=2 beat=1 string=2 effect=vibrato value=wide",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_palm_mutes track=1 from=2 to=2 on=true",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "set_let_rings track=1 from=2 to=2 on=true",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "move_to_string track=1 from=2 to=2 strings=2 direction=higher",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "move_to_voice track=1 from=2 to=2 from_voice=1 to_voice=2",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "swap_voices track=1 from=2 to=2 from_voice=1 to_voice=2",
    ),
    (
        "move_to_voice track=1 from=2 to=2 from_voice=1 to_voice=2",
        "clear_voices track=1 from=2 to=2",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "transpose_passage track=1 from=2 to=2 semitones=2 what=both",
    ),
    (
        "set_fret track=1 measure=2 beat=1 string=2 fret=9",
        "refinger track=1 from=2 to=2 to_frets=12-16 to_strings=3,4",
    ),
    (
        "set_duration track=1 measure=2 beat=1 duration=1/16",
        "fix_bars track=1 from=2 to=2",
    ),
    (
        "set_beat_text track=1 measure=2 beat=1 text=ring",
        "move_mark track=1 measure=2 beat=1 mark=text x=40 y=20 line=tab_top staves=both",
    ),
    // Bars.
    ("", "set_section measure=2 title=Solo"),
    (
        "set_section measure=2 title=Solo",
        "clear_section measure=2",
    ),
    ("", "set_double_bar measure=2 double_bar=true"),
    ("", "set_measure_tempo measure=2 tempo=77"),
    ("", "set_tempo tempo=77"),
    (
        "",
        "set_tempo_point measure=2 position=500 tempo=99 gradual=true",
    ),
    (
        "set_measure_tempo measure=2 tempo=77",
        "set_tempo_label measure=2 position=0 label=Slow hidden=false",
    ),
    (
        "set_measure_tempo measure=2 tempo=77",
        "remove_tempo_point measure=2 position=0",
    ),
    ("", "set_key_signature measure=2 key=-2 minor=false"),
    ("", "set_time_signature measure=2 numerator=7 denominator=4"),
    (
        "",
        "set_time_signature_here measure=2 numerator=3 denominator=4",
    ),
    ("", "set_repeat measure=2 start=true end=2 endings=0"),
    ("", "set_directions measure=2 directions=segno"),
    ("", "set_fermata measure=2 fermata=long"),
    ("", "set_feel measure=2 feel=eighth"),
    ("", "set_free_time measure=2 free_time=true"),
    ("", "set_pickup pickup=true"),
    ("", "set_clef track=1 measure=2 clef=alto"),
    ("", "set_grand_staff track=1 on=true"),
    (
        "",
        "set_track_tuning track=1 strings=B0,E1,A1,D2,G2,C3,F3 capo=1",
    ),
    ("", "set_simile_mark track=1 measure=2 mark=simple"),
    ("", "insert_measure measure=2"),
    ("", "delete_measure measure=2"),
    (
        "insert_measure measure=2;set_fret track=1 measure=2 beat=1 string=1 fret=3",
        "move_measures measure=2 count=1 to=1",
    ),
    // Sound along the song.
    (
        "add_track_sound track=1 name=Clean program=27",
        "set_sound_switch track=1 measure=2 position=500 sound=2",
    ),
    (
        "add_track_sound track=1 name=Clean program=27;set_sound_switch track=1 measure=2 position=500 sound=2",
        "remove_sound_switch track=1 measure=2 position=500",
    ),
    (
        "",
        "set_midi_point track=1 measure=2 position=500 messages=%%PC%2012",
    ),
    (
        "set_midi_point track=1 measure=2 position=500 messages=%%PC%2012",
        "remove_midi_point track=1 measure=2 position=500",
    ),
    (
        "",
        "set_mix_point track=1 measure=2 position=0 target=volume value=60 gradual=false",
    ),
    (
        "",
        "set_mix_point track=1 measure=2 position=0 target=pan value=20 gradual=true",
    ),
    (
        "set_mix_point track=1 measure=2 position=0 target=volume value=60 gradual=false",
        "remove_mix_point track=1 measure=2 position=0 target=volume",
    ),
    (
        "set_mix_point track=1 measure=2 position=0 target=volume value=60 gradual=false",
        "switch_mix_points track=1 target=volume on=false",
    ),
    (
        "",
        "set_master_point measure=2 position=0 target=volume value=60 gradual=false",
    ),
    (
        "set_master_point measure=2 position=0 target=volume value=60 gradual=false",
        "remove_master_point measure=2 position=0 target=volume",
    ),
    (
        "set_master_point measure=2 position=0 target=volume value=60 gradual=false",
        "switch_master_points target=volume on=false",
    ),
    (
        "",
        "set_pedal track=1 measure=2 position=0 to_position=500 on=true",
    ),
    // Tracks.
    ("", "rename_track track=1 name=Other"),
    ("", "set_track_short_name track=1 short_name=Oth."),
    ("", "set_track_color track=1 color=0x00ff00"),
    ("", "set_track_symbol track=1 symbol=banjo"),
    ("", "set_track_instrument track=1 instrument=trumpet"),
    ("", "set_track_capo track=1 capo=2"),
    ("", "set_track_volume track=1 volume=33"),
    ("", "set_track_pan track=1 pan=111"),
    ("", "set_track_reverb track=1 reverb=77"),
    ("", "set_track_chorus track=1 chorus=55"),
    ("", "set_track_let_ring track=1 on=true"),
    ("", "set_track_mute track=1 mute=true"),
    ("", "set_track_solo track=1 solo=true"),
    ("", "set_track_program track=1 program=61"),
    ("", "set_track_drums track=1 drums=true"),
    ("", "set_track_staves track=1 staves=notation"),
    (
        "insert_track track=2",
        "set_track_visible track=1 visible=false",
    ),
    ("", "set_track_written_pitch track=1 semitones=-2 octave=0"),
    ("", "set_track_strings track=1 strings=7"),
    ("", "set_track_string_pitch track=1 string=6 pitch=D2"),
    ("", "set_track_tuning_name track=1 name=Mine"),
    ("", "transpose_tunings track=1 semitones=-2"),
    ("", "transpose_notes track=1 semitones=2"),
    ("", "transpose_track track=1 semitones=-3"),
    ("", "add_track_sound track=1 name=Clean program=27"),
    (
        "add_track_sound track=1 name=Clean program=27",
        "rename_track_sound track=1 sound=2 name=Solo",
    ),
    (
        "add_track_sound track=1 name=Clean program=27",
        "set_track_sound_program track=1 sound=2 program=30",
    ),
    (
        "add_track_sound track=1 name=Clean program=27",
        "delete_track_sound track=1 sound=2",
    ),
    (
        "add_track_sound track=1 name=Clean program=27",
        "move_track_sound track=1 sound=2 to=1",
    ),
    ("", "set_lyric_line track=1 line=1 measure=1 text=la"),
    ("", "insert_track track=1"),
    ("", "duplicate_track track=1"),
    ("insert_track track=2", "delete_track track=2"),
    ("insert_track track=2", "move_track from=2 to=1"),
    // The song.
    ("", "set_song_text field=title text=Other"),
    ("", "set_song_text field=artist text=Other"),
    ("", "set_song_text field=copyright text=Other"),
    ("", "set_song_text field=instructions text=Other"),
    ("", "set_song_text field=notes text=Other"),
    ("", "set_master_volume volume=64"),
    ("", "set_master_pan pan=20"),
    ("", "set_transposition semitones=-3"),
    ("", "transpose_song semitones=2"),
    ("", "set_concert_tone on=true"),
    ("", "set_multi_voice on=true"),
    // Views and layout.
    (
        "",
        "set_score_view view=1 name=Band tracks=1:tab hide_empty=true",
    ),
    (
        "set_score_view view=1 name=Band tracks=1:tab hide_empty=true",
        "delete_score_view view=1",
    ),
    ("", "set_page_setup width=216 height=279"),
    (
        "",
        "set_page_line line=title text=%25TITLE%25 align=right shown=true",
    ),
    ("", "set_system_break track=1 measure=2 break=line"),
    ("", "set_score_line_break measure=2 on=true"),
    ("", "set_bars_per_system track=1 bars=2"),
    ("", "set_measure_scale track=1 measure=2 width=150"),
    (
        "",
        "set_line_rules for=song bars=3 even=true start=flow last=join",
    ),
    (
        "set_line_rules for=song bars=3",
        "set_line_base for=track1 base=song",
    ),
    (
        "set_section measure=2 title=Solo",
        "set_section_line_rules for=song measure=2 bars=2 start=line",
    ),
    (
        "set_section measure=2 title=Solo",
        "set_line_bars for=song measure=2 line=1 bars=1",
    ),
];

/// Commands without a change of their own to merge, and why.
const LEFT_OUT: &[(&str, &str)] = &[
    ("undo", "takes a change back"),
    ("redo", "makes a change again"),
    ("batch", "holds other commands"),
    (
        "set_transpose_active",
        "for listening only: no file keeps it",
    ),
    ("paste_beats", "sets beats, as set_fret and insert_beat do"),
    ("paste_note", "sets a note, as set_fret does"),
    ("paste_tie", "sets a tie, as set_tie does"),
    ("set_held_bend", "sets bends, as set_note_effect does"),
    ("take_file_lines", "sets lines, as set_system_break does"),
    (
        "set_track_sound",
        "gscore-sound-state's merge tests change every setting",
    ),
    (
        "set_song_sound",
        "gscore-sound-state's merge tests change every setting",
    ),
    (
        "set_song_media",
        "gscore-sound-state's merge tests change it",
    ),
];

/// Two changes that a merge joins in another way than one after the other, and why.
const RELATED: &[(&str, &str, &str)] = &[
    (
        "move_measures",
        "set_master_point",
        "the master's volume goes with its bar",
    ),
    (
        "move_measures",
        "remove_master_point",
        "the master's volume goes with its bar",
    ),
    (
        "set_track_drums",
        "set_track_strings",
        "a drum kit has no strings",
    ),
    (
        "transpose_passage",
        "transpose_notes",
        "the same notes went up on both sides: once",
    ),
    (
        "transpose_song",
        "insert_track",
        "the new track is as its person wrote it",
    ),
    (
        "transpose_song",
        "duplicate_track",
        "the new track is as its person wrote it",
    ),
    (
        "set_transposition",
        "insert_track",
        "the new track is as its person wrote it",
    ),
    (
        "set_transposition",
        "duplicate_track",
        "the new track is as its person wrote it",
    ),
    (
        "insert_measure",
        "duplicate_track",
        "the new track has nothing in the new bar",
    ),
    (
        "move_measures",
        "duplicate_track",
        "the new track's bars stay in place",
    ),
];

fn related(one: &str, other: &str) -> bool {
    let (one, other) = (id(one), id(other));
    (RELATED.iter()).any(|&(a, b, _)| (a, b) == (one, other) || (a, b) == (other, one))
}

fn id(line: &str) -> &str {
    line.split(' ').next().unwrap()
}

#[test]
fn every_command_is_merged_in_these_tests() {
    let missing: Vec<&str> = (gscore_edit::COMMANDS.iter())
        .map(|command| command.id)
        .filter(|command| {
            let merged = CHANGES.iter().any(|(_, line)| id(line) == *command);
            let left_out = LEFT_OUT.iter().any(|(id, _)| id == command);
            merged == left_out
        })
        .collect();
    assert!(
        missing.is_empty(),
        "in neither of CHANGES and LEFT_OUT, or in both: {missing:?}"
    );
}

/// `song` after `lines` (`;` between them), or why one is refused.
fn after(song: &Song, lines: &str) -> Result<Song, String> {
    let song = gscore_sound_state::state::for_editing(song.clone());
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    for line in lines.split(';').filter(|line| !line.is_empty()) {
        let command = gscore_edit::parse_line(line)
            .map_err(|error| format!("{line}: {error}"))?
            .unwrap();
        (editor.execute_command(command)).map_err(|error| format!("{line}: {error}"))?;
    }
    Ok(editor.song().clone())
}

/// A test song, as its file has it.
fn song(name: &str) -> Song {
    let songs = songs();
    let (_, song) = songs.iter().find(|(own, _)| own == name).unwrap();
    reopened(song).unwrap()
}

fn asked(merged: &MergedSong) -> Vec<String> {
    (merged.score.conflicts.iter())
        .chain(&merged.sound.conflicts)
        .map(|conflict| conflict.location.clone())
        .collect()
}

/// Runs `check` for every item, on all processors, and returns what it finds.
fn on_all<T: Sync>(items: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get().min(8));
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let work = || {
            let mut found = Vec::new();
            while let Some(item) =
                items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            {
                found.extend(check(item));
            }
            found
        };
        let threads: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        (threads.into_iter())
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    })
}

#[test]
fn every_change_is_shown_asked_about_and_given_back_by_the_side_taken() {
    let songs = [
        ("staff.gp", song("staff.gp")),
        ("multi_staff.gp", song("multi_staff.gp")),
    ];
    let mut cases = Vec::new();
    for (name, song) in &songs {
        cases.extend(CHANGES.iter().map(|change| (*name, song, change)));
    }
    let wrong = on_all(&cases, |(name, song, (before, line))| {
        let case = format!("{name}: {line}");
        let base = match after(song, before).and_then(|song| reopened(&song)) {
            Ok(base) => base,
            Err(error) => return vec![format!("{case}: {error}")],
        };
        let changed = match after(&base, line).and_then(|song| reopened(&song)) {
            Ok(changed) => changed,
            Err(error) => return vec![format!("{case}: {error}")],
        };
        let mut wrong = Vec::new();
        for (way, mine, theirs) in [("theirs", &base, &changed), ("mine", &changed, &base)] {
            let shown = gscore_model::diff(mine, theirs);
            let sound = sound_diff(mine, theirs, &shown.track_pairings());
            if shown.is_empty() && sound == gscore_sound_state::SoundDiff::default() {
                wrong.push(format!("{case}, as {way}: the comparison shows nothing"));
            }
            let mut questions = Vec::new();
            for (choice, side) in [(Choice::Mine, mine), (Choice::Theirs, theirs)] {
                let all = [choice; 500];
                let choices = MergeChoices {
                    score: &all,
                    sound: &all,
                };
                let merged = merge_all_two(mine, theirs, choices);
                if let Some(found) = unlike(side, &merged.song) {
                    wrong.push(format!("{case}, as {way}, {choice:?} taken: {found}"));
                }
                questions.push(asked(&merged));
            }
            if questions[0].is_empty() {
                wrong.push(format!("{case}, as {way}: not asked"));
            }
            let merged = merge_all(&base, mine, theirs, MergeChoices::default());
            if !asked(&merged).is_empty() {
                wrong.push(format!("{case}, {way} only: asked {:?}", asked(&merged)));
            }
            if let Some(found) = unlike(&changed, &merged.song) {
                wrong.push(format!("{case}, {way} only: {found}"));
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Two people's changes in every combination: where nothing is asked and the order of the
/// two changes makes no difference, the merge has both.
#[test]
fn two_changes_that_merge_by_themselves_are_both_there() {
    let song = song("staff.gp");
    let mut cases = Vec::new();
    for (index, mine) in CHANGES.iter().enumerate() {
        for theirs in &CHANGES[index + 1..] {
            if !related(mine.1, theirs.1) {
                cases.push((mine, theirs));
            }
        }
    }
    let compared = std::sync::atomic::AtomicUsize::new(0);
    let wrong = on_all(&cases, |((before, mine), (also, theirs))| {
        let before = if before == also {
            (*before).to_owned()
        } else {
            format!("{before};{also}")
        };
        let sides = || {
            let base = after(&song, &before).ok()?;
            let (a, b) = (after(&base, mine).ok()?, after(&base, theirs).ok()?);
            let both = (after(&a, theirs).ok()?, after(&b, mine).ok()?);
            unlike(&both.0, &both.1)
                .is_none()
                .then_some((base, a, b, both.0))
        };
        let Some((base, a, b, both)) = sides() else {
            return Vec::new();
        };
        let mut wrong = Vec::new();
        for (way, a, b) in [("", &a, &b), (", sides swapped", &b, &a)] {
            let merged = merge_all(&base, a, b, MergeChoices::default());
            if asked(&merged).is_empty() {
                compared.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if let Some(found) = unlike(&both, &merged.song) {
                    wrong.push(format!("{mine} + {theirs}{way}: {found}"));
                }
            }
        }
        wrong
    });
    let compared = compared.into_inner();
    println!("{compared} merges compared");
    assert!(compared > 5_000, "only {compared} merges could be compared");
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Both sides retune a guitar on a grand staff: that is one question, and both staves take the
/// answer.
#[test]
fn a_grand_staffs_tuning_is_one_question() {
    let base = after(&song("staff.gp"), "set_grand_staff track=1 on=true").unwrap();
    let tuned = |pitch: &str| {
        let line = format!("set_track_string_pitch track=1 string=6 pitch={pitch}");
        after(&base, &line).unwrap()
    };
    let (mine, theirs) = (tuned("D2"), tuned("C2"));
    for (choice, side) in [(Choice::Mine, &mine), (Choice::Theirs, &theirs)] {
        let choices = MergeChoices {
            score: &[choice; 20],
            sound: &[],
        };
        let merged = merge_all(&base, &mine, &theirs, choices);
        assert_eq!(asked(&merged).len(), 1, "{:?}", asked(&merged));
        assert_eq!(unlike(side, &merged.song), None);
    }
}

/// One side puts a track on a grand staff, the other adds a bar: the bar's lower staff goes on in
/// the bass clef, also as the first bar.
#[test]
fn a_bar_added_beside_a_new_grand_staff_has_its_clefs() {
    let base = song("multi_staff.gp");
    let staves = after(&base, "set_grand_staff track=1 on=true").unwrap();
    let last = base.measure_count();
    for bar in [1, 2, last] {
        let longer = after(&base, &format!("insert_measure measure={bar}")).unwrap();
        for (mine, theirs) in [(&staves, &longer), (&longer, &staves)] {
            let merged = merge_all(&base, mine, theirs, MergeChoices::default()).song;
            assert_eq!(merged.measure_count(), last + 1);
            let track = merged.track(TrackIndex::new(0)).unwrap();
            let lower = track.all_staves().nth(1).unwrap();
            for measure in lower.measures() {
                let clef = measure.clef();
                assert_eq!(clef, Some(gscore_model::Clef::Bass), "bar {bar} added");
            }
            assert_eq!(unlike(&merged, &reopened(&merged).unwrap()), None);
        }
    }
}

/// A merge is answered question by question, in any mixture: what comes out can be saved,
/// and the file has just that.
#[test]
fn any_mixture_of_answers_gives_a_song_that_can_be_saved() {
    let song = song("multi_staff.gp");
    let count = std::env::var("SEEDS").map_or(24, |seeds| seeds.parse().unwrap());
    let seeds: Vec<u64> = (0..count).collect();
    let wrong = on_all(&seeds, |seed| {
        let mut rng = Rng(*seed + 7000);
        let mut side = || {
            let mut own = song.clone();
            for _ in 0..12 {
                let last = i32::try_from(CHANGES.len()).unwrap() - 1;
                let (before, line) = CHANGES[usize::try_from(rng.number(0, last)).unwrap()];
                own = after(&own, &format!("{before};{line}")).unwrap_or(own);
            }
            reopened(&own).unwrap()
        };
        let (mine, theirs) = (side(), side());
        let mut wrong = Vec::new();
        for original in [None, Some(&song)] {
            let merge = |choices: MergeChoices<'_>| match original {
                Some(base) => merge_all(base, &mine, &theirs, choices),
                None => merge_all_two(&mine, &theirs, choices),
            };
            for _ in 0..4 {
                let mut answers = || -> Vec<Choice> {
                    let answer = |number| {
                        if number == 0 {
                            Choice::Mine
                        } else {
                            Choice::Theirs
                        }
                    };
                    (0..500).map(|_| answer(rng.number(0, 1))).collect()
                };
                let (score, sound) = (answers(), answers());
                let merged = merge(MergeChoices {
                    score: &score,
                    sound: &sound,
                });
                let case = format!("seed {seed}, original {}", original.is_some());
                match reopened(&merged.song) {
                    Ok(again) => wrong.extend(
                        unlike(&merged.song, &again).map(|found| format!("{case}: saved {found}")),
                    ),
                    Err(error) => wrong.push(format!("{case}: {error}")),
                }
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
