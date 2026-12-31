//! A track written on a grand staff, and on one staff again, sounds as before: over random
//! songs every note keeps its time, length, pitch and loudness, no bar gets too long, and both
//! are undone without a trace.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeMap;

use gscore_edit::TabEditor;
use gscore_model::{Song, TrackIndex, differences};
use gscore_play::Sequence;

mod sessions;

use sessions::{Rng, random_edit, run, shortened, songs};

/// Every note but its string, and when it ends with how its pitch moves until then: `None` for one that rings on or is cut off by
/// the next note on its string. The strings are only where a keyboard's notes are stored, and
/// two hands' notes that shared one no longer do.
type Heard = Vec<(String, Option<String>)>;

fn heard(song: &Song, tremolos_once: bool) -> Heard {
    let sequence = Sequence::new(song, None).unwrap();
    let notes = &sequence.performance.notes;
    let mut starts: BTreeMap<_, Vec<(u64, u64)>> = BTreeMap::new();
    for note in notes {
        let string = starts.entry((note.track, note.string)).or_default();
        string.push((note.onset, note.start));
    }
    // Only then can notes that are not played one after the other share a string.
    let shared = too_long(song) > 0 || shares(song);
    // How often a tremolo strikes depends on how long the note rings.
    let again = |note: &gscore_play::PlayedNote| {
        notes.iter().any(|before| {
            (before.track, before.string, before.key) == (note.track, note.string, note.key)
                && before.end == note.start
                && before.end - before.start <= 240
        })
    };
    let mut heard: Heard = notes
        .iter()
        .filter(|note| !tremolos_once || !again(note))
        .map(|note| {
            let others = &starts[&(note.track, note.string)];
            let own = others.iter().filter(|(onset, _)| *onset == note.onset);
            let cut = own.count() > 1
                || others.iter().any(|(onset, start)| {
                    *onset > note.onset && (*onset <= note.end || *start <= note.end)
                });
            let known = !note.let_ring && note.stroke.is_none() && !(shared && cut);
            let end = known.then(|| format!("{} {:?}", note.end, note.pitch));
            // The parts of a divided chord are strummed each on its own.
            let start = note.stroke.map_or(note.start, |_| note.onset);
            // A scrape and a dead note have no pitch.
            let key =
                (!note.dead && note.attack != gscore_play::Attack::Scrape).then_some(note.key);
            let text = format!(
                "{} {start:06} key {key:?} {} {:?} {} {} {}",
                note.track,
                note.velocity,
                note.attack,
                note.dead,
                note.grace,
                note.pitch.is_some()
            );
            (text, end)
        })
        .collect();
    heard.sort();
    heard
}

/// Whether the song has a pedal, a grace note (it shortens the note before it on its string) or
/// a bar with several voices or staves.
fn shares(song: &Song) -> bool {
    song.tracks().any(|track| {
        track.staff_count() > 1
            || track.measures().any(|bar| {
                let mut beats = bar.voices().flat_map(|voice| voice.beats());
                // A repeated bar may be longer than the one it is played in.
                if bar.simile_mark().is_some() || beats.any(|beat| beat.is_grace()) {
                    return true;
                }
                let used = bar.voices().filter(|voice| {
                    let mut beats = voice.beats();
                    beats.any(|beat| beat.notes().len() > 0)
                });
                used.count() > 1 || !song.pedal_marks(track.index(), bar.index()).is_empty()
            })
    })
}

/// The first note that is not the same in both.
fn different(was: &Heard, now: &Heard) -> Option<String> {
    if was.len() != now.len() {
        return Some(format!("{} notes, now {}", was.len(), now.len()));
    }
    let mut pairs = was.iter().zip(now);
    let only = |these: &Heard, those: &Heard| {
        let own = these.iter().filter(|note| !those.contains(note)).take(3);
        own.map(|note| format!("\n    {note:?}"))
            .collect::<String>()
    };
    let _ = pairs.find(|(was, now)| {
        was.0 != now.0 || (was.1.is_some() && now.1.is_some() && was.1 != now.1)
    })?;
    Some(format!("{}\n  now{}", only(was, now), only(now, was)))
}

/// The first note that is gone. The beats of a bar with too many of them sound together with the
/// next bar's, so a note's length, and how often its trill goes, depend on its string there.
fn lost(was: &Heard, now: &Heard) -> Option<String> {
    let mut gone = was
        .iter()
        .filter(|(text, _)| !now.iter().any(|own| own.0 == *text));
    gone.next().map(|note| format!("lost {note:?}"))
}

fn too_long(song: &Song) -> usize {
    let issues = song.issues();
    let long = |issue: &&gscore_model::Issue| format!("{issue:?}").contains("Overfull");
    let bars = issues.iter().filter(long);
    let bars: std::collections::BTreeSet<_> = bars
        .map(|issue| (issue.track, issue.staff, issue.measure))
        .collect();
    bars.len()
}

/// Whether the track starts with a tied note, which holds whatever a repeat played before it.
fn holds_nothing(song: &Song, track: usize) -> bool {
    let track = song.track(TrackIndex::new(track)).unwrap();
    track.all_staves().any(|staff| {
        let bar = staff.view().measures().next();
        let voices = bar.iter().flat_map(|bar| bar.voices());
        let firsts = voices.filter_map(|voice| voice.beats().find(|beat| beat.notes().len() > 0));
        let mut notes = firsts.flat_map(|beat| beat.notes());
        notes.any(|note| note.kind() == gscore_model::NoteKind::Tie)
    })
}

/// What writing `track` on other staves does wrong.
fn fault(editor: &mut TabEditor, track: usize) -> Option<(&'static str, String)> {
    let start = editor.song().clone();
    if holds_nothing(&start, track) {
        return None;
    }
    for on in [true, false] {
        let before = editor.song().clone();
        let line = format!("set_grand_staff track={} on={on}", track + 1);
        if !run(editor, &line) {
            assert!(differences(&before, editor.song()).is_empty(), "{line}");
            let drums = start.track(TrackIndex::new(track)).unwrap().is_percussion();
            // A repeat sign on one staff only is refused with its reason.
            let mark = start.tracks().any(|track| {
                let mut staves = track.all_staves();
                let marks = |staff: gscore_model::StaffView<'_>| -> Vec<_> {
                    staff.measures().map(|bar| bar.simile_mark()).collect()
                };
                let first = staves.next().map(marks);
                staves.any(|staff| Some(marks(staff)) != first)
            });
            return (!drums && !mark).then_some(("is refused", line));
        }
        // A pickup bar lasts as long as its notes, and one staff may have had more rests.
        let first = gscore_model::MeasureIndex::new(0);
        if before.bar_length(first) != editor.song().bar_length(first) {
            return None;
        }
        let compare = |tremolos_once| {
            let was = heard(&before, tremolos_once);
            let now = heard(editor.song(), tremolos_once);
            if too_long(&before) > 0 {
                lost(&was, &now)
            } else {
                different(&was, &now)
            }
        };
        if let Some(text) = compare(false)
            && compare(true).is_some()
        {
            let kind = if on {
                "two staves are heard"
            } else {
                "one staff is heard"
            };
            return Some((kind, text));
        }
        if too_long(editor.song()) > too_long(&before) && !on {
            return Some(("a bar is too long", line));
        }
        let mut undone = TabEditor::new(before.clone(), TrackIndex::new(0));
        assert!(run(&mut undone, &line));
        let _ = undone.undo().unwrap();
        if !differences(&before, undone.song()).is_empty() {
            return Some(("undo leaves something", line));
        }
    }
    None
}

fn faults(song: &Song, lines: &[String]) -> Option<(&'static str, String)> {
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    for line in lines {
        let _ = run(&mut editor, line);
    }
    (0..editor.song().track_count()).find_map(|track| fault(&mut editor, track))
}

#[test]
fn a_grand_staff_sounds_the_same_and_is_undone() {
    let number = |name, usual| {
        std::env::var(name).map_or(usual, |text: String| text.parse::<u64>().unwrap())
    };
    let (first, seeds) = (number("FIRST", 0), number("SEEDS", 4));
    let found: Vec<String> = std::thread::scope(|scope| {
        let songs = songs();
        let threads: Vec<_> = songs
            .into_iter()
            .map(|(name, song)| {
                scope.spawn(move || {
                    let mut found = Vec::new();
                    for seed in first..first + seeds {
                        let mut rng = Rng(seed);
                        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
                        let mut lines = Vec::new();
                        while lines.len() < 25 {
                            let line = random_edit(&mut rng, editor.song());
                            if run(&mut editor, &line) {
                                lines.push(line);
                            }
                        }
                        if let Some((kind, _)) = faults(&song, &lines) {
                            let lines = shortened(lines, |lines| {
                                faults(&song, lines).is_some_and(|(own, _)| own == kind)
                            });
                            let text = faults(&song, &lines).map(|own| own.1);
                            found.push(format!(
                                "{name} seed {seed}: {kind}: {}\n  {}",
                                text.unwrap_or_default(),
                                lines.join("\n  ")
                            ));
                        }
                    }
                    found
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert!(
        found.is_empty(),
        "{} found\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Every note of a song as it is stored: its place, its time in the bar, string and fret.
fn placed(song: &Song) -> Vec<String> {
    let mut all = Vec::new();
    for track in song.tracks() {
        for bar in track.measures() {
            for voice in bar.voices() {
                let mut at = gscore_model::Duration::ZERO;
                for beat in voice.beats() {
                    let length = beat.note_value().unwrap();
                    for note in beat.notes() {
                        all.push(format!(
                            "{} {} {} {at:?} {length} string {:?} fret {:?} {:?} {}",
                            track.index(),
                            bar.index(),
                            voice.index(),
                            note.string(),
                            note.fret(),
                            note.kind(),
                            note.is_hammer(),
                        ));
                    }
                    if !beat.is_grace() {
                        at = at.checked_add(length.duration().unwrap()).unwrap();
                    }
                }
            }
        }
    }
    all.sort();
    all
}

/// Someone clicks on the grand staff of a guitar or a bass by mistake: back on one staff every
/// note is on its string and fret, in its voice, and the tab is shown as before.
#[test]
fn a_guitar_comes_back_from_a_grand_staff_as_it_was() {
    let mut tried = 0;
    for (name, song) in songs() {
        for seed in 0..6 {
            let mut rng = Rng(seed);
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            let mut lines = Vec::new();
            // The songs as they are, then after some edits.
            while seed > 0 && lines.len() < 15 {
                let line = random_edit(&mut rng, editor.song());
                if !line.contains("grand_staff") && run(&mut editor, &line) {
                    lines.push(line);
                }
            }
            for track in 0..editor.song().track_count() {
                let before = editor.song().clone();
                let view = before.track(TrackIndex::new(track)).unwrap();
                if view.is_percussion() || view.staff_count() > 1 || !view.staves().tablature() {
                    continue;
                }
                tried += 1;
                for on in [true, false] {
                    let line = format!("set_grand_staff track={} on={on}", track + 1);
                    assert!(run(&mut editor, &line), "{name} {seed}: {line}");
                }
                let after = editor.song().track(TrackIndex::new(track)).unwrap();
                let view = before.track(TrackIndex::new(track)).unwrap();
                assert_eq!(after.staves(), view.staves());
                assert_eq!(after.note_tuning().unwrap(), view.note_tuning().unwrap());
                let (was, now) = (placed(&before), placed(editor.song()));
                let lost: Vec<_> = was.iter().filter(|note| !now.contains(note)).collect();
                let new: Vec<_> = now.iter().filter(|note| !was.contains(note)).collect();
                assert!(
                    lost.is_empty() && new.is_empty(),
                    "{name} seed {seed} track {track}: lost {lost:#?} new {new:#?} {lines:#?}"
                );
            }
        }
    }
    assert!(tried > 30, "{tried} tracks");
}
