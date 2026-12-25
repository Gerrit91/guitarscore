//! A song after random edits (`gscore-edit`) is exported as a MIDI file (`gscore-play`),
//! opened again (`gscore-gp`, `gscore-session`), and saved: it has the tracks, bars and
//! notes that were played, at their time, and the saved file has them too. A note may only
//! be missing when the song says so.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gscore_edit::TabEditor;
use gscore_model::{Difference, Song, TrackIndex, differences};
use gscore_play::{MidiEvent, Sequence, to_smf};
use gscore_session::{FileFormat, SaveOptions};

mod sessions;

use sessions::{run, session, shortened, songs};

/// How far a note may be from where it was, in ticks: half a sixteenth note, as strums and
/// ornaments are put on the note grid.
const NEAR: u64 = 120;

fn opened(name: &str, bytes: Vec<u8>) -> Result<Song, String> {
    let opened = gscore_session::open_bytes(Path::new(name), bytes);
    opened
        .map(|opened| opened.0.song)
        .map_err(|error| format!("{name} does not open: {error:?}"))
}

/// The tracks of `sequence` that play a note: the name, and where each pitch starts.
fn played(sequence: &Sequence) -> Vec<(String, BTreeMap<u8, Vec<u64>>)> {
    let tracks = sequence.tracks.iter().enumerate();
    let tracks = tracks.map(|(index, track)| {
        let mut starts: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        for event in sequence.events.iter().filter(|event| event.track == index) {
            if let MidiEvent::NoteOn { key, .. } = event.event {
                starts.entry(key).or_default().push(event.tick);
            }
        }
        (track.name.trim().to_owned(), starts)
    });
    tracks.filter(|(_, starts)| !starts.is_empty()).collect()
}

/// [`played`], the same drum twice at once as one hit.
fn heard(sequence: &Sequence) -> Vec<(String, BTreeMap<u8, Vec<u64>>)> {
    let mut sequence = sequence.clone();
    let kits: Vec<bool> = sequence.tracks.iter().map(|t| t.sound.percussion).collect();
    let mut hits = BTreeSet::new();
    sequence.events.retain(|event| match event.event {
        MidiEvent::NoteOn { key, .. } if kits[event.track] => {
            hits.insert((event.track, event.tick, key))
        }
        _ => true,
    });
    played(&sequence)
}

/// What each played bar of `song` has: start, signature, key and section.
fn bars(song: &Song, sequence: &Sequence) -> Vec<String> {
    let bars = sequence.measures.iter().map(|bar| {
        format!(
            "{} {:?} {:?} {:?}",
            bar.start,
            bar.signature,
            song.key_signature(bar.measure),
            song.section(bar.measure)
                .map(|section| section.title.trim().to_owned())
        )
    });
    bars.collect()
}

/// What is wrong with `song`'s MIDI file when it is opened.
fn wrong(song: &Song) -> Option<String> {
    let sequence = Sequence::new(song, None).ok()?;
    if played(&sequence).is_empty() {
        return None;
    }
    let back = match opened("a.mid", to_smf(&sequence, song).unwrap()) {
        Ok(back) => back,
        Err(error) => return Some(error),
    };
    let again = Sequence::new(&back, None).unwrap();
    if back.title() != song.title().trim() {
        return Some(format!("the title is {:?}", back.title()));
    }
    let [mut wanted, mut got] = [bars(song, &sequence), bars(&back, &again)];
    // The file ends where its last note does.
    wanted.truncate(got.len());
    got.truncate(wanted.len());
    if let Some((wanted, got)) = wanted.iter().zip(&got).find(|(a, b)| a != b) {
        return Some(format!("a bar is {got}, was {wanted}"));
    }
    // A song's tempo is a whole number of beats a minute, which a fermata's is not (its time
    // in the file is checked in `gscore-play`).
    let steady = sequence.tempo.pauses().is_empty();
    for bar in again.measures.iter().filter(|_| steady) {
        let [wanted, got] = [&sequence, &again].map(|s| s.tempo.micros_at(bar.start));
        if wanted.abs_diff(got) > 1_000 {
            return Some(format!("bar {} comes at {got} µs, not {wanted}", bar.start));
        }
    }
    let [wanted, mut got] = [heard(&sequence), played(&again)];
    if wanted.len() != got.len() {
        return Some(format!("{} tracks, not {}", got.len(), wanted.len()));
    }
    let said: Vec<&str> = back.notes().collect();
    let count = |tracks: &[(String, BTreeMap<u8, Vec<u64>>)]| {
        let starts = tracks.iter().flat_map(|(_, starts)| starts.values());
        starts.map(Vec::len).sum::<usize>()
    };
    let missing = count(&wanted).abs_diff(count(&got));
    if !said.is_empty()
        && (missing == 0
            || said
                .concat()
                .contains(&format!(" {missing} note(s) could not")))
    {
        got.clear();
    }
    for ((name, wanted), (_, got)) in wanted.iter().zip(&got) {
        let near = |a: &[u64], b: &[u64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= NEAR)
        };
        for key in wanted.keys().chain(got.keys()) {
            let [wanted, got] =
                [wanted, got].map(|starts| starts.get(key).cloned().unwrap_or_default());
            if !near(&wanted, &got) {
                return Some(format!(
                    "{name}: pitch {key} at {got:?}, not {wanted:?} ({said:?})"
                ));
            }
        }
    }
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    let saved = match gscore_session::save_bytes(&back, options) {
        Ok((bytes, _)) => opened("a.gp", bytes).unwrap(),
        Err(error) => return Some(format!("not saved: {error:?}").chars().take(300).collect()),
    };
    let found = differences(&back, &saved);
    let first = found.first().map(Difference::readable);
    first.map(|first| format!("saved and opened: {first}"))
}

fn seeds() -> u64 {
    std::env::var("SEEDS").map_or(3, |seeds| seeds.parse().unwrap())
}

#[test]
fn a_song_opened_from_its_midi_file_has_its_notes() {
    let mut failures = Vec::new();
    for (name, song) in songs() {
        let midi = to_smf(&Sequence::new(&song, None).unwrap(), &song).unwrap();
        let said = opened("a.mid", midi).unwrap().notes().count();
        assert_eq!(said, 0, "{name}: nothing is moved or left out");
        if let Some(problem) = wrong(&song) {
            failures.push(format!("{name}: {problem}"));
        }
        for seed in 1..=seeds() {
            let edited = |lines: &[String]| {
                let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
                for line in lines {
                    run(&mut editor, line);
                }
                editor.song().clone()
            };
            let lines = session(&song, seed, 25);
            if let Some(problem) = wrong(&edited(&lines)) {
                // The same kind of problem, or cutting down ends at another one.
                let kind = |problem: &str| problem.chars().take(8).collect::<String>();
                let same = |lines: &[String]| {
                    wrong(&edited(lines)).is_some_and(|other| kind(&other) == kind(&problem))
                };
                let lines = shortened(lines, same);
                let problem = wrong(&edited(&lines)).unwrap();
                failures.push(format!(
                    "{name}, {seed}: {problem}\n  {}",
                    lines.join("\n  ")
                ));
            }
        }
    }
    let shown: Vec<_> = failures.iter().take(12).map(String::as_str).collect();
    assert!(
        failures.is_empty(),
        "{} failed:\n{}",
        failures.len(),
        shown.join("\n")
    );
}

/// Guitar Pro's own MIDI files of the test songs open with every track and bar, and with no
/// note moved or left out.
#[test]
fn guitar_pros_midi_files_open_whole() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    for (name, song) in songs() {
        let Some(name) = name.strip_suffix(".gp") else {
            continue;
        };
        let bytes = std::fs::read(dir.join(format!("{name}.mid"))).unwrap();
        let back = opened("a.mid", bytes).unwrap();
        assert_eq!(back.notes().count(), 0, "{name}");
        let [wanted, got] = [&song, &back].map(|song| Sequence::new(song, None).unwrap());
        let names = |sequence: &Sequence| {
            let tracks = played(sequence).into_iter();
            tracks.map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(names(&got), names(&wanted), "{name}");
        assert_eq!(got.measures.len(), wanted.measures.len(), "{name}");
    }
}
