//! Plugin instruments (M24 step 5): the test synthesizer (`examples/test_synth.rs`) played
//! by notes, in this process and in a host process; and, when `GSCORE_TEST_INSTRUMENT`
//! names an installed instrument (`<library>[#id]`, CLAP or VST3), that one too.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)] // A failing unwrap fails the test.
#![allow(unused_crate_dependencies)]

#[allow(dead_code)] // the shared helpers for the gain plugin are not used here.
mod common;

use std::path::PathBuf;
use std::time::Duration;

use gscore_plugin::remote::{PROCESS_LATENCY, RemoteEffect};
use gscore_plugin::{AudioConfig, Effect, Library, Note, NoteKind, PluginError};

const ID: &str = "org.guitarscore.test.synth";
const RATE: u32 = 48_000;
const CONFIG: AudioConfig = AudioConfig {
    sample_rate: RATE,
    max_frames: 64,
};

fn synth_path() -> PathBuf {
    common::example_path("test_synth")
}

fn on(at: u32, id: u32, key: u8) -> Note {
    Note {
        at,
        id,
        key,
        kind: NoteKind::On { velocity: 1.0 },
    }
}

fn off(at: u32, id: u32, key: u8) -> Note {
    Note {
        at,
        id,
        key,
        kind: NoteKind::Off,
    }
}

/// The pitch of `samples` in Hz, from their upward zero crossings.
fn pitch(samples: &[f32]) -> f64 {
    let crossings: Vec<usize> = samples
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0] <= 0.0 && pair[1] > 0.0)
        .map(|(index, _)| index)
        .collect();
    let (first, last) = (crossings[0], *crossings.last().unwrap());
    let periods = (crossings.len() - 1) as f64;
    f64::from(RATE) * periods / (last - first) as f64
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |max, s| max.max(s.abs()))
}

#[test]
fn the_test_synth_is_an_instrument_not_an_effect() {
    let library = Library::open(&synth_path()).unwrap();
    let info = library.plugins().into_iter().find(|p| p.id == ID).unwrap();
    assert!(info.is_instrument());
    assert!(!info.is_effect());
    // Without an audio input it has no place in a sound chain...
    assert!(matches!(
        Effect::new(&library, ID),
        Err(PluginError::Unsupported { .. })
    ));
    // ...but plays a track.
    assert!(Effect::new_instrument(&library, ID).is_ok());
}

#[test]
fn notes_play_at_their_pitch_and_frame_and_end() {
    let library = Library::open(&synth_path()).unwrap();
    let mut synth = Effect::new_instrument(&library, ID).unwrap();
    let mut processor = synth.activate(CONFIG).unwrap();
    // A4 starts at frame 100 of the first 4800 frames; its sound replaces what was given.
    let (mut left, mut right) = (vec![0.25_f32; 4800], vec![0.25_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[on(100, 7, 69)])
        .unwrap();
    assert!(left[..100].iter().all(|&s| s == 0.0), "silent before it");
    assert!(peak(&left[100..]) > 0.4, "it sounds");
    assert!(
        (pitch(&left[100..]) - 440.0).abs() < 2.0,
        "{}",
        pitch(&left)
    );
    assert_eq!(left, right);
    // Bent up a whole tone: B4.
    let tuning = Note {
        at: 0,
        id: 7,
        key: 69,
        kind: NoteKind::Tuning { semitones: 2.0 },
    };
    let (mut left, mut right) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[tuning])
        .unwrap();
    assert!((pitch(&left) - 493.88).abs() < 2.0, "{}", pitch(&left));
    // Ended at frame 10: silence after it.
    let (mut left, mut right) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[off(10, 7, 69)])
        .unwrap();
    assert!(left[10..].iter().all(|&s| s == 0.0));
    synth.deactivate(processor);
}

#[test]
fn an_instrument_in_a_host_process_plays_its_notes_late_by_the_pipeline() {
    let mut synth = RemoteEffect::start_instrument(&synth_path(), ID, &[], CONFIG).unwrap();
    assert_eq!(synth.latency(), PROCESS_LATENCY);
    let mut out = Vec::new();
    for block in 0..120 {
        if block == 4 {
            // 10 frames into the fifth block.
            synth.note(10, on(0, 1, 69));
        }
        if block == 80 {
            synth.note(0, off(0, 1, 69));
        }
        let (mut left, mut right) = (vec![0.0_f32; 64], vec![0.0_f32; 64]);
        synth.process(&mut left, &mut right);
        out.extend(left);
        std::thread::sleep(Duration::from_micros(1300));
    }
    assert_eq!(synth.failure(), None);
    let start = 4 * 64 + 10 + PROCESS_LATENCY as usize;
    assert!(
        out[..start].iter().all(|&s| s == 0.0),
        "silent before the note"
    );
    assert!(out[start + 1].abs() > 0.0, "the note starts on its frame");
    let end = 80 * 64 + PROCESS_LATENCY as usize;
    assert!((pitch(&out[start..end]) - 440.0).abs() < 2.0);
    assert!(
        out[end..].iter().all(|&s| s == 0.0),
        "silent after it ended"
    );
}

#[test]
fn an_installed_instrument_plays_notes() {
    // e.g. GSCORE_TEST_INSTRUMENT=".../lib/clap/Surge XT.clap" or ".../Surge XT.vst3".
    let Some(spec) = std::env::var_os("GSCORE_TEST_INSTRUMENT") else {
        return;
    };
    let spec = spec.to_string_lossy().into_owned();
    let (path, id) = match spec.split_once('#') {
        Some((path, id)) => (PathBuf::from(path), Some(id.to_owned())),
        None => (PathBuf::from(&spec), None),
    };
    let library = Library::open(&path).unwrap();
    let id = id.unwrap_or_else(|| {
        library
            .plugins()
            .into_iter()
            .find(|p| p.is_instrument())
            .unwrap()
            .id
    });
    let mut synth = RemoteEffect::start_instrument(&path, &id, &[], CONFIG).unwrap();
    let mut out = Vec::new();
    for block in 0..400 {
        if block == 10 {
            synth.note(0, on(0, 1, 60));
        }
        if block == 300 {
            synth.note(0, off(0, 1, 60));
        }
        let (mut left, mut right) = (vec![0.0_f32; 64], vec![0.0_f32; 64]);
        synth.process(&mut left, &mut right);
        out.extend(left);
        std::thread::sleep(Duration::from_micros(1300));
    }
    assert_eq!(synth.failure(), None);
    let start = 10 * 64 + synth.latency() as usize;
    assert!(peak(&out[start..start + 200 * 64]) > 0.01, "{id} sounds");
}

/// The VST3 test synthesizer in the test bundle (`examples/test_vst3.rs`).
fn vst3_synth() -> (Library, String) {
    let library = Library::open(&common::vst3_bundle()).unwrap();
    let id = library
        .plugins()
        .into_iter()
        .find(|plugin| plugin.name == "GuitarScore Test VST3 Synth")
        .unwrap()
        .id;
    (library, id)
}

/// One VST3 plugin at a time in this process (a bundle's entry points are not re-entrant).
static VST3: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_vst3_synth_is_an_instrument_whose_separate_controller_lists_its_parameter() {
    let _one = VST3.lock().unwrap();
    let (library, id) = vst3_synth();
    let plugins = library.plugins();
    let info = plugins.iter().find(|plugin| plugin.id == id).unwrap();
    assert!(info.is_instrument() && !info.is_effect());
    assert_eq!(
        info.features.iter().filter(|f| *f == "instrument").count(),
        1,
        "each feature word once: {:?}",
        info.features
    );
    // The controller class is not a plugin of its own.
    assert!(
        !plugins
            .iter()
            .any(|plugin| plugin.name.contains("Controller"))
    );
    assert!(matches!(
        Effect::new(&library, &id),
        Err(PluginError::Unsupported { .. })
    ));
    let mut synth = Effect::new_instrument(&library, &id).unwrap();
    // Its controller lists the parameter only once connected to its component, both ways
    // (Surge XT listed none before, 2026-11-29).
    let params = synth.params();
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].name, "Level");
}

#[test]
fn the_vst3_synth_plays_notes_at_their_pitch_and_tuning() {
    let _one = VST3.lock().unwrap();
    let (library, id) = vst3_synth();
    let mut synth = Effect::new_instrument(&library, &id).unwrap();
    let mut processor = synth.activate(CONFIG).unwrap();
    let (mut left, mut right) = (vec![0.25_f32; 4800], vec![0.25_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[on(100, 7, 69)])
        .unwrap();
    assert!(left[..100].iter().all(|&s| s == 0.0), "silent before it");
    assert!(peak(&left[100..]) > 0.3, "it sounds");
    assert!(
        (pitch(&left[100..]) - 440.0).abs() < 2.0,
        "{}",
        pitch(&left)
    );
    let tuning = Note {
        at: 0,
        id: 7,
        key: 69,
        kind: NoteKind::Tuning { semitones: 2.0 },
    };
    let (mut left, mut right) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[tuning])
        .unwrap();
    assert!((pitch(&left) - 493.88).abs() < 2.0, "{}", pitch(&left));
    let (mut left, mut right) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
    processor
        .process_notes(&mut left, &mut right, &[off(10, 7, 69)])
        .unwrap();
    assert!(left[10..].iter().all(|&s| s == 0.0));
    synth.deactivate(processor);
}

#[test]
fn the_vst3_synth_plays_in_a_host_process() {
    let bundle = common::vst3_bundle();
    let id = {
        let _one = VST3.lock().unwrap();
        vst3_synth().1
    };
    let mut synth = RemoteEffect::start_instrument(&bundle, &id, &[], CONFIG).unwrap();
    let mut out = Vec::new();
    for block in 0..60 {
        if block == 2 {
            synth.note(0, on(0, 1, 69));
        }
        let (mut left, mut right) = (vec![0.0_f32; 64], vec![0.0_f32; 64]);
        synth.process(&mut left, &mut right);
        out.extend(left);
        std::thread::sleep(Duration::from_micros(1300));
    }
    assert_eq!(synth.failure(), None);
    let start = 2 * 64 + PROCESS_LATENCY as usize;
    assert!(out[..start].iter().all(|&s| s == 0.0));
    assert!((pitch(&out[start..]) - 440.0).abs() < 3.0);
}

/// A note that ends while blocks are lost (sound asked for faster than the host takes it, as
/// after a stall) does not hang.
#[test]
fn a_note_that_ends_while_blocks_are_lost_does_not_hang() {
    let mut synth = RemoteEffect::start_instrument(&synth_path(), ID, &[], CONFIG).unwrap();
    let pace = |synth: &mut RemoteEffect, blocks: usize| {
        let mut out = Vec::new();
        for _ in 0..blocks {
            let (mut left, mut right) = ([0.0; 64], [0.0; 64]);
            synth.process(&mut left, &mut right);
            out.extend(left);
            std::thread::sleep(Duration::from_micros(1300));
        }
        out
    };
    for round in 0..20 {
        synth.note(0, on(0, round, 69));
        assert!(
            peak(&pace(&mut synth, 40)) > 0.1,
            "round {round}: it sounds"
        );
        for block in 0..300 {
            if block == 200 {
                synth.note(0, off(0, round, 69));
            }
            synth.process(&mut [0.0; 64], &mut [0.0; 64]);
        }
        let out = pace(&mut synth, 80);
        assert!(
            peak(&out[64 * 60..]) < 1e-3,
            "round {round}: the note hangs"
        );
    }
}
