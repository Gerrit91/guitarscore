//! Plugin instruments in the synth engine (M24 step 5): a track whose engine is `Plugin`
//! and that has an instrument is played by it, note by note, its bends as pitch moves,
//! instead of the SoundFont; without one the SoundFont plays it; stopping ends its notes;
//! and the test synthesizer (`gscore-plugin`'s `examples/test_synth.rs`, built by
//! `cargo test --workspace`) plays a song in a host process.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::sync::{Arc, Mutex};

use gscore_audio::testing::sine_soundfont;
use gscore_audio::{Instrument, InstrumentEvent, InstrumentNote, Player, SoundBank, SynthEngine};
use gscore_model::Song;
use gscore_model::testing::{self, TestNote};
use gscore_model::{MeasureIndex, SoundEntry, SoundSwitch, TrackIndex};
use gscore_play::{Sequence, TrackEngine};

const RATE: u32 = 48_000;

/// Records the notes it gets (with the frame they came at); sounds 0.25 while one plays.
#[derive(Default)]
struct Recorder {
    notes: Arc<Mutex<Vec<(u64, InstrumentNote)>>>,
    transports: Arc<Mutex<Vec<gscore_guitar::Transport>>>,
    frames: u64,
    sounding: usize,
    latency: u32,
}

impl Instrument for Recorder {
    fn note(&mut self, at: usize, note: InstrumentNote) {
        match note.event {
            InstrumentEvent::On { .. } => self.sounding += 1,
            InstrumentEvent::Off => self.sounding = self.sounding.saturating_sub(1),
            InstrumentEvent::Tuning { .. } => {}
        }
        self.notes
            .lock()
            .unwrap()
            .push((self.frames + at as u64, note));
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let level = if self.sounding > 0 { 0.25 } else { 0.0 };
        left.fill(level);
        right.fill(level);
        self.frames += left.len() as u64;
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_transport(&mut self, transport: gscore_guitar::Transport) {
        self.transports.lock().unwrap().push(transport);
    }
}

fn bank() -> SoundBank {
    SoundBank::read(&mut sine_soundfont("Test Sine").as_slice()).unwrap()
}

fn render(engine: &mut SynthEngine, seconds: f32) -> Vec<f32> {
    let frames = (seconds * RATE as f32) as usize;
    let mut left = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    engine.render(&mut left, &mut right);
    left
}

/// The power at `frequency` (a windowed DFT bin).
fn power(samples: &[f32], frequency: f32) -> f64 {
    let n = samples.len() as f64;
    let w = std::f64::consts::TAU * f64::from(frequency) / f64::from(RATE);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        re += f64::from(x) * hann * (w * i as f64).cos();
        im += f64::from(x) * hann * (w * i as f64).sin();
    }
    re * re + im * im
}

/// One A3 (third string, second fret) of a beat on the song's first track.
fn a3() -> Song {
    testing::song_with_notes(&[(1, &[TestNote::new(3, 2)])]).unwrap()
}

fn plugin_sequence(song: &Song) -> Sequence {
    let mut sequence = Sequence::new(song, None).unwrap();
    let performance = Arc::make_mut(&mut sequence.performance);
    performance.tracks[0].engine = TrackEngine::Plugin;
    for lane in &mut performance.tracks[0].lanes {
        lane.engine = TrackEngine::Plugin;
    }
    performance.index_engine_notes();
    sequence
}

fn engine_with(recorder: Recorder, sequence: Sequence) -> SynthEngine {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    let _ = engine.set_instrument(0, Some(Player::new(Box::new(recorder))));
    engine.load(Arc::new(sequence));
    engine.play();
    engine
}

#[test]
fn a_sound_switch_plays_the_second_sounds_instrument() {
    let mut song =
        testing::song_with_notes(&[(2, &[TestNote::new(3, 2)]), (2, &[TestNote::new(3, 2)])])
            .unwrap();
    let _ = song.add_track_sound(
        TrackIndex::new(0),
        SoundEntry {
            name: "Second".to_owned(),
            path: String::new(),
            role: None,
            program: Some(30),
        },
    );
    let _ = song.set_sound_switch(
        TrackIndex::new(0),
        MeasureIndex::new(0),
        SoundSwitch::new(0.5, 1, None),
    );
    let mut sequence = Sequence::new(&song, None).unwrap();
    let performance = Arc::make_mut(&mut sequence.performance);
    assert_eq!(performance.tracks[0].lanes.len(), 2);
    let lane = performance.tracks[0].lanes[1].id;
    for (index, entry) in performance.tracks[0].lanes.iter_mut().enumerate() {
        entry.engine = if index == 1 {
            TrackEngine::Plugin
        } else {
            TrackEngine::SoundFont
        };
    }
    performance.index_engine_notes();
    let recorder = Recorder::default();
    let notes = Arc::clone(&recorder.notes);
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    let _ = engine.set_instrument(lane, Some(Player::new(Box::new(recorder))));
    engine.load(Arc::new(sequence));
    engine.play();
    let _ = render(&mut engine, 3.0);
    let notes = notes.lock().unwrap().clone();
    assert!(
        notes.iter().any(|(_, note)| note.key == 57),
        "the second sound's instrument gets the second note: {notes:?}"
    );
}

#[test]
fn a_plugin_track_is_played_by_its_instrument_not_the_soundfont() {
    let recorder = Recorder::default();
    let notes = Arc::clone(&recorder.notes);
    let mut engine = engine_with(recorder, plugin_sequence(&a3()));
    let out = render(&mut engine, 3.0);
    let notes = notes.lock().unwrap().clone();
    // A3 is key 57: it starts at the song's start and ends with its bar (two seconds at
    // 120 BPM).
    assert!(
        matches!(
            notes.first(),
            Some((
                0,
                InstrumentNote {
                    key: 57,
                    event: InstrumentEvent::On { .. },
                    ..
                }
            ))
        ),
        "{notes:?}"
    );
    let (ended, off) = notes
        .iter()
        .find(|(_, note)| note.event == InstrumentEvent::Off)
        .unwrap();
    assert_eq!(off.id, notes[0].1.id);
    let bar = u64::from(RATE * 2);
    assert!(ended.abs_diff(bar) < 256, "ends with its bar: {ended}");
    assert!(out[bar as usize + 256..].iter().all(|&s| s.abs() < 1e-6));
    // Its sound is heard, and the SoundFont's sine is not.
    let held = &out[4800..19_200];
    assert!(held.iter().all(|&s| s > 0.01), "the instrument sounds");
    assert!(power(held, 220.0) < 1e-3 * power(held, 0.0).max(1.0));
}

#[test]
fn without_an_instrument_the_soundfont_plays_a_plugin_track() {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(plugin_sequence(&a3())));
    engine.play();
    let out = render(&mut engine, 0.5);
    let held = &out[4800..19_200];
    assert!(power(held, 220.0) > 1.0, "the sine plays A3");
}

#[test]
fn a_bend_moves_the_notes_pitch_up_to_its_target() {
    let song = testing::song_with_notes(&[(1, &[TestNote::new(3, 2).with_bend(4)])]).unwrap();
    let recorder = Recorder::default();
    let notes = Arc::clone(&recorder.notes);
    let mut engine = engine_with(recorder, plugin_sequence(&song));
    let _ = render(&mut engine, 3.0);
    let tunings: Vec<f32> = notes
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(_, note)| match note.event {
            InstrumentEvent::Tuning { semitones } => Some(semitones),
            _ => None,
        })
        .collect();
    assert!(tunings.len() > 4, "the bend moves in steps: {tunings:?}");
    assert!(tunings.windows(2).all(|pair| pair[1] >= pair[0] - 1e-6));
    let top = tunings.iter().copied().fold(0.0, f32::max);
    assert!((top - 2.0).abs() < 0.05, "a whole tone up: {top}");
}

#[test]
fn stopping_ends_the_instruments_notes() {
    let song = testing::song_with_notes(&[(1, &[TestNote::new(3, 2)])]).unwrap();
    let recorder = Recorder::default();
    let notes = Arc::clone(&recorder.notes);
    let mut engine = engine_with(recorder, plugin_sequence(&song));
    let _ = render(&mut engine, 0.1);
    engine.stop();
    let out = render(&mut engine, 0.1);
    let notes = notes.lock().unwrap().clone();
    let ons = notes
        .iter()
        .filter(|(_, n)| matches!(n.event, InstrumentEvent::On { .. }))
        .count();
    let offs = notes
        .iter()
        .filter(|(_, n)| n.event == InstrumentEvent::Off)
        .count();
    assert_eq!(ons, offs, "{notes:?}");
    assert!(
        out[64..].iter().all(|&s| s.abs() < 1e-6),
        "silent after the stop"
    );
}

#[test]
fn an_instrument_follows_the_songs_tempo_position_and_bar() {
    let recorder = Recorder::default();
    let transports = Arc::clone(&recorder.transports);
    let mut engine = engine_with(recorder, plugin_sequence(&a3()));
    let _ = render(&mut engine, 1.0);
    let seen = transports.lock().unwrap().clone();
    let last = *seen.last().unwrap();
    // The test song: 120 BPM in 4/4; one second is two quarter notes in.
    assert!((last.bpm - 120.0).abs() < 1e-3, "{last:?}");
    assert!(last.playing);
    assert!((last.beats - 2.0).abs() < 0.05, "{last:?}");
    assert_eq!((last.numerator, last.denominator, last.bar), (4, 4, 0));
    assert!(seen.windows(2).all(|pair| pair[1].beats >= pair[0].beats));
    engine.stop();
    let _ = render(&mut engine, 0.05);
    let stopped = *transports.lock().unwrap().last().unwrap();
    assert!(!stopped.playing && stopped.beats < 0.01, "{stopped:?}");
}

#[test]
fn a_late_instrument_is_made_up_for() {
    let recorder = Recorder {
        latency: 1024,
        ..Recorder::default()
    };
    let mut engine = engine_with(recorder, plugin_sequence(&a3()));
    let _ = render(&mut engine, 0.05);
    assert_eq!(engine.meters().compensation(), 1024);
}

/// The test synthesizer, where `cargo test --workspace` builds `gscore-plugin`'s examples.
fn test_synth() -> Option<std::path::PathBuf> {
    let name = format!(
        "{}test_synth{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let exe = std::env::current_exe().unwrap();
    let found = exe
        .ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.exists());
    if found.is_none() {
        eprintln!("the test synth is not built: run `cargo test --workspace`");
        return None;
    }
    // It plays in the dedicated host, which only a build of `gscore-plugin` makes.
    if let Err(reason) = gscore_plugin::remote::current_host_program() {
        eprintln!("{reason}: run `cargo test --workspace`");
        return None;
    }
    found
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_test_synth_plays_a_song_offline_in_tune_and_on_time() {
    let Some(library) = test_synth() else {
        return;
    };
    let control = Arc::new(gscore_audio::PluginControl::default());
    let source = gscore_audio::PluginSource::instrument(
        &library,
        "org.guitarscore.test.synth",
        Vec::new(),
        Arc::clone(&control),
    );
    let instrument = source.instance(RATE).unwrap();
    let late = instrument.latency() as usize;
    let mut player = Player::new(instrument);
    player.set_offline(true);
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    let _ = engine.set_instrument(0, Some(player));
    engine.load(Arc::new(plugin_sequence(&a3())));
    engine.play();
    let out = render(&mut engine, 1.0);
    assert_eq!(control.problem(), None);
    assert!(out[..late].iter().all(|&s| s == 0.0), "late by its latency");
    let held = &out[late + 2400..late + 19_200];
    assert!(
        power(held, 220.0) > 100.0 * power(held, 233.08),
        "A3, in tune"
    );
}

/// Makes [`Recorder`]s under `key`, counting them.
struct Counting {
    key: String,
    made: Arc<std::sync::atomic::AtomicUsize>,
}

impl gscore_audio::InstrumentSource for Counting {
    fn key(&self) -> &str {
        &self.key
    }

    fn instance(&self, _sample_rate: u32) -> Option<Box<dyn Instrument>> {
        self.made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Some(Box::new(Recorder::default()))
    }
}

#[test]
fn an_instrument_that_changed_its_own_settings_is_not_started_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("gscore-keep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sine.sf2");
    std::fs::write(&path, sine_soundfont("Test Sine")).unwrap();
    let player = gscore_audio::SynthPlayer::start(&path).unwrap();
    // Instances are made by the synthesizer's thread, which runs only with an output.
    let loading = Instant::now();
    while player.is_loading() && loading.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(10));
    }
    if let Some(error) = player.error() {
        eprintln!("skipped: no usable audio device ({error})");
        return;
    }
    let made = Arc::new(AtomicUsize::new(0));
    let source = |key: &str| -> Arc<dyn gscore_audio::InstrumentSource> {
        Arc::new(Counting {
            key: key.to_owned(),
            made: Arc::clone(&made),
        })
    };
    // Instances are made on the synthesizer's own thread: wait for `count`, at most
    // `seconds`, and a little more for one too many.
    let settle = |count: usize, seconds: f32| {
        let start = Instant::now();
        while made.load(Ordering::SeqCst) < count
            && start.elapsed() < Duration::from_secs_f32(seconds)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(100));
        made.load(Ordering::SeqCst)
    };
    player
        .set_instrument(0, Some(source("pad#settings-1")))
        .unwrap();
    assert_eq!(settle(1, 10.0), 1, "started once");
    // Its editor changed its settings: the running one plays them already.
    player.keep_instrument(0, source("pad#settings-2").as_ref());
    player
        .set_instrument(0, Some(source("pad#settings-2")))
        .unwrap();
    assert_eq!(settle(2, 0.4), 1, "kept, not started again");
    // Other settings than it plays (another tone chosen) start it anew.
    player
        .set_instrument(0, Some(source("pad#settings-3")))
        .unwrap();
    assert_eq!(settle(2, 10.0), 2, "a real change starts it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_plugin_instrument_on_a_drum_track_is_heard() {
    // Groove Agent on a drum track got its notes, but the kit's SoundFont parts were mixed
    // in its place (2026-12-02): the plugin is the whole kit.
    let mut song = a3();
    let _ = song.set_track_drums(TrackIndex::new(0), true).unwrap();
    let recorder = Recorder::default();
    let notes = Arc::clone(&recorder.notes);
    let mut engine = engine_with(recorder, plugin_sequence(&song));
    let out = render(&mut engine, 3.0);
    assert!(!notes.lock().unwrap().is_empty(), "it gets its notes");
    let held = &out[4800..19_200];
    let peak = held.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.05, "and is heard: {peak}");
}

#[test]
fn a_note_held_at_a_pause_starts_again_on_resume_but_a_drum_hit_does_not() {
    for (percussion, starts) in [(false, 2), (true, 1)] {
        let recorder = Recorder::default();
        let notes = Arc::clone(&recorder.notes);
        let mut sequence = plugin_sequence(&a3());
        Arc::make_mut(&mut sequence.performance).tracks[0]
            .sound
            .percussion = percussion;
        let mut engine = engine_with(recorder, sequence);
        let _ = render(&mut engine, 0.5);
        engine.pause();
        let _ = render(&mut engine, 0.5);
        engine.play();
        let _ = render(&mut engine, 0.2);
        let played = notes
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, note)| matches!(note.event, InstrumentEvent::On { .. }))
            .count();
        assert_eq!(played, starts, "percussion: {percussion}");
    }
}
