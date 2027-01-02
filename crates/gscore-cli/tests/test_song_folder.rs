//! A folder of real songs through everything the app does with a song: it is read, every
//! track is drawn alone and all together, the song is turned into a performance and a MIDI
//! file, and it is saved and read back in each format.
//!
//! The folder is a local collection that is not in the repository:
//! `GSCORE_SONG_DIR=<folder> cargo test -p gscore-cli --test test_song_folder -- --ignored
//! --nocapture`. `GSCORE_SONG_EVERY=50` takes every 50th file only. Files are only read.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use gscore_io::{FileFormat, import_guitar_pro_from_bytes};
use gscore_layout::{Fonts, Layout, LayoutOptions, layout_track, layout_tracks};
use gscore_model::{Song, TrackIndex};
use gscore_play::{MidiEvent, Sequence, to_smf};
use gscore_session::{SaveError, SaveOptions, export_bytes, save_bytes};

/// A step that takes longer than this on one song is reported.
const SLOW: Duration = Duration::from_secs(5);

thread_local! {
    /// Where this thread's last panic was.
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The files below `root` with an extension GuitarScore opens, sorted.
fn songs(root: &Path) -> Vec<PathBuf> {
    let mut folders = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| {
                ["gp3", "gp4", "gp5", "gpx", "gp", "tg"]
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            }) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// What was found in one file: each kind of problem with its first example.
#[derive(Default)]
struct Found(BTreeMap<String, String>);

impl Found {
    /// Notes `text` once per kind; numbers do not make a kind.
    fn add(&mut self, step: &str, text: &str) {
        let mut kind = String::new();
        for c in text.chars() {
            if !c.is_ascii_digit() {
                kind.push(c);
            } else if !kind.ends_with('N') {
                kind.push('N');
            }
        }
        let kind: String = kind.chars().take(160).collect();
        self.0
            .entry(format!("{step}: {kind}"))
            .or_insert_with(|| text.chars().take(300).collect());
    }

    /// Runs `work`; a panic and a long time are problems.
    fn step<T>(&mut self, step: &str, work: impl FnOnce() -> T) -> Option<T> {
        let start = Instant::now();
        let done = catch_unwind(AssertUnwindSafe(work));
        if start.elapsed() > SLOW {
            self.add(step, &format!("slow, {} ms", start.elapsed().as_millis()));
        }
        if done.is_err() {
            self.add(step, &format!("PANIC {}", PANIC.take()));
        }
        done.ok()
    }
}

fn check_layout(found: &mut Found, step: &str, layout: &Layout) {
    let drawn = format!("{:?}", layout.ops);
    if !layout.height.is_finite()
        || drawn.contains(": NaN")
        || drawn.contains(": inf")
        || drawn.contains(": -inf")
    {
        found.add(step, "something is drawn nowhere (not a number)");
    }
    if layout.ops.is_empty() {
        found.add(step, "nothing is drawn");
    }
}

fn check_sequence(found: &mut Found, sequence: &Sequence) {
    let step = "play";
    if sequence.skipped_notes > 0 {
        found.add(step, "notes left out, their pitch is unknown");
    }
    if sequence.degraded_pitch_bends > 0 {
        found.add(step, "bends left out, no channel free");
    }
    if sequence.micros() == 0 {
        found.add(step, "takes no time");
    }
    let mut tick = 0;
    let mut sounding: BTreeMap<(String, u8), i32> = BTreeMap::new();
    for timed in &sequence.events {
        if timed.tick < tick {
            found.add(step, "events out of order");
        }
        tick = timed.tick;
        match timed.event {
            MidiEvent::NoteOn { channel, key, .. } => {
                *sounding.entry((format!("{channel:?}"), key)).or_default() += 1;
            }
            MidiEvent::NoteOff { channel, key } => {
                *sounding.entry((format!("{channel:?}"), key)).or_default() -= 1;
            }
            _ => {}
        }
    }
    if sounding.values().any(|&count| count > 0) {
        found.add(step, "a note never ends");
    }
}

/// The differences between a song and what was saved of it, by field.
fn differing<'a>(
    found: &mut Found,
    step: &str,
    differences: impl IntoIterator<Item = &'a gscore_model::Difference>,
) {
    let mut seen = BTreeSet::new();
    for difference in differences {
        if seen.insert(difference.what.clone()) {
            let text: String = difference.to_string().chars().take(300).collect();
            let kind = format!("{step}: {} differs", difference.what);
            found.0.entry(kind).or_insert(text);
        }
    }
}

fn check(path: &Path, fonts: &Fonts) -> Found {
    let mut found = Found::default();
    let bytes = std::fs::read(path).unwrap();
    let Some(read) = found.step("open", || import_guitar_pro_from_bytes(&bytes)) else {
        return found;
    };
    let imported = match read {
        Ok(imported) => imported,
        Err(error) => {
            found.add("open", &error.to_string());
            return found;
        }
    };
    let song: &Song = &imported.song;
    let tracks: Vec<TrackIndex> = (0..song.track_count()).map(TrackIndex::new).collect();
    let options = LayoutOptions::default();
    for &track in &tracks {
        match found.step("draw", || layout_track(song, track, &options, fonts)) {
            Some(Ok(layout)) => check_layout(&mut found, "draw", &layout),
            Some(Err(error)) => found.add("draw", &error.to_string()),
            None => {}
        }
    }
    if let Some(&first) = tracks.first() {
        let all = || layout_tracks(song, &tracks, first, &options, fonts);
        match found.step("draw all", all) {
            Some(Ok(layout)) => check_layout(&mut found, "draw all", &layout),
            Some(Err(error)) => found.add("draw all", &error.to_string()),
            None => {}
        }
    }
    // Muting and soloing are for listening: every track goes into a MIDI file, as in the app.
    let mut heard = song.clone();
    for &track in &tracks {
        let _ = heard.set_track_mute(track, false).unwrap();
        let _ = heard.set_track_solo(track, false).unwrap();
    }
    match found.step("play", || Sequence::new(&heard, None)) {
        Some(Ok(sequence)) => {
            check_sequence(&mut found, &sequence);
            match found.step("midi", || to_smf(&sequence, &heard)) {
                Some(Ok(file)) => {
                    let again = found.step("midi", || import_guitar_pro_from_bytes(&file.bytes));
                    if let Some(Err(error)) = again {
                        found.add("midi", &format!("not read back: {error}"));
                    }
                }
                Some(Err(error)) => found.add("midi", &format!("{error:?}")),
                None => {}
            }
        }
        Some(Err(error)) => found.add("play", &error.to_string()),
        None => {}
    }
    let save = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    match found.step("save", || save_bytes(song, save)) {
        // What GP7 has no place for is told to the user, and is no fault.
        Some(Ok(_) | Err(SaveError::Losses(_))) | None => {}
        Some(Err(SaveError::ReadBackDifferences(list))) => differing(&mut found, "save", &list),
        Some(Err(error)) => found.add("save", &error.to_string()),
    }
    let old = matches!(
        imported.format,
        FileFormat::Gp3 | FileFormat::Gp4 | FileFormat::Gp5
    );
    if old {
        // Its own format has a place for everything it holds.
        match found.step("same format", || export_bytes(song, imported.format)) {
            Some(Ok((_, losses))) => differing(&mut found, "same format", &losses),
            Some(Err(error)) => found.add("same format", &error.to_string()),
            None => {}
        }
    }
    match found.step("musicxml", || gscore_io::export_musicxml(song)) {
        Some(Ok(xml)) => {
            let again = found.step("musicxml", || import_guitar_pro_from_bytes(&xml));
            if let Some(Err(error)) = again {
                found.add("musicxml", &format!("not read back: {error}"));
            }
        }
        Some(Err(error)) => found.add("musicxml", &error.to_string()),
        None => {}
    }
    found
}

/// Prints every kind of problem with the number of files that have it and one of them.
#[test]
#[ignore = "needs GSCORE_SONG_DIR, a folder of songs"]
fn a_folder_of_songs_goes_through_the_whole_app() {
    let root = PathBuf::from(std::env::var("GSCORE_SONG_DIR").unwrap());
    let every = std::env::var("GSCORE_SONG_EVERY").map_or(1, |every| every.parse().unwrap());
    let files: Vec<PathBuf> = songs(&root).into_iter().step_by(every).collect();
    assert!(!files.is_empty(), "no songs in the folder");
    std::panic::set_hook(Box::new(|info| {
        PANIC.set(format!("{info}").replace('\n', " "));
    }));
    let fonts = Fonts::bundled().unwrap();
    let next = AtomicUsize::new(0);
    let kinds: Mutex<BTreeMap<String, (usize, PathBuf, String)>> = Mutex::default();
    let clean = AtomicUsize::new(0);
    // Half the cores: the computer stays usable.
    let workers = std::thread::available_parallelism().map_or(1, |cores| cores.get().div_ceil(2));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = check(path, &fonts);
                    if found.0.is_empty() {
                        clean.fetch_add(1, Ordering::Relaxed);
                    }
                    let mut kinds = kinds.lock().unwrap();
                    for (kind, example) in found.0 {
                        kinds.entry(kind).or_insert((0, path.clone(), example)).0 += 1;
                    }
                }
            });
        }
    });
    let _ = std::panic::take_hook();
    let clean = clean.into_inner();
    println!("{} files, {clean} without a finding", files.len());
    let mut kinds: Vec<_> = kinds.into_inner().unwrap().into_iter().collect();
    kinds.sort_by_key(|(_, (count, ..))| std::cmp::Reverse(*count));
    for (kind, (count, path, example)) in &kinds {
        println!(
            "{count:>6}  {kind}\n        {}\n        {example}",
            path.display()
        );
    }
    assert!(
        !kinds
            .iter()
            .any(|(kind, _)| kind.contains("PANIC") || kind.contains("panicked")),
        "a song made the app panic"
    );
}
