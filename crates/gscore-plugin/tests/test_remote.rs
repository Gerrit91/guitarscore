//! Plugins in host processes (M24 step 3): the test plugin run by `guitarscore-plugin-host`
//! (built with these tests), its sound back at the latency it states, its parameters,
//! describing and scanning in hosts of their own; and a plugin that crashes or hangs only
//! bypasses itself.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)] // A failing unwrap fails the test.
#![allow(unused_crate_dependencies)]

mod common;

use std::time::{Duration, Instant};

use common::{GAIN, ID, library_path};
use gscore_plugin::remote::{self, PROCESS_LATENCY, RemoteEffect, WATCHDOG};
use gscore_plugin::{AudioConfig, PluginError};

const CONFIG: AudioConfig = AudioConfig {
    sample_rate: 48_000,
    max_frames: 64,
};
const CRASH: u32 = 2;
const HANG: u32 = 3;
const NO_STATE: u32 = 5;

/// Plays `blocks` blocks of 0.5 through `effect` in real time (as an audio device asks
/// for them), returning everything that came back.
fn play(effect: &mut RemoteEffect, blocks: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..blocks {
        let (mut left, mut right) = (vec![0.5_f32; 64], vec![0.5_f32; 64]);
        effect.process(&mut left, &mut right);
        out.extend(left);
        std::thread::sleep(Duration::from_micros(1300));
    }
    out
}

#[test]
fn a_plugin_that_changes_its_latency_is_restarted_and_its_new_latency_made_up() {
    const LONG: u32 = 4;
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    assert_eq!(effect.latency(), 64 + PROCESS_LATENCY);
    let _ = play(&mut effect, 20);
    // It asks its host for a restart, after which it is 64 frames later.
    effect.set_param(LONG, 1.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while effect.latency() != 128 + PROCESS_LATENCY && Instant::now() < deadline {
        let _ = play(&mut effect, 10);
    }
    assert_eq!(effect.latency(), 128 + PROCESS_LATENCY);
    assert_eq!(effect.failure(), None, "restarted in place, not failed");
    // It goes on playing (the gain at its default of 1).
    let out = play(&mut effect, 60);
    let tail = &out[out.len() - 64 * 20..];
    let good = tail.iter().filter(|&&s| (s - 0.5).abs() < 1e-6).count();
    assert!(good * 10 >= tail.len() * 9, "{good} of {}", tail.len());
}

#[test]
fn the_host_program_is_found() {
    let found = remote::host_program().unwrap();
    assert!(found.is_file(), "{}", found.display());
    // Built with this package's tests, so from this very code.
    assert_eq!(remote::current_host_program(), Ok(found));
}

#[test]
fn a_library_that_crashes_while_scanned_is_reported_as_crashed() {
    // The blocklist is built from this answer, so a crash must not look like a plain open
    // error (which would be retried at every scan).
    let result = remote::scan(&common::crash_library_path());
    assert!(
        matches!(result, Err(PluginError::Crashed { .. })),
        "got {result:?}"
    );
}

#[test]
fn a_vst3_plugin_runs_in_a_host_process() {
    // The test VST3 plugin: a gain, so its sound can be told apart from silence.
    let bundle = common::vst3_bundle();
    let library = gscore_plugin::Library::open(&bundle).unwrap();
    let id = library
        .plugins()
        .into_iter()
        .find(|plugin| plugin.name == "GuitarScore Test VST3 Gain")
        .unwrap()
        .id;
    let mut effect = RemoteEffect::start(&bundle, &id, &[], CONFIG).unwrap();
    assert_eq!(effect.latency(), 64 + PROCESS_LATENCY);
    effect.set_param(1, 0.5); // normalized 0.5 is plain 1.0
    let out = play(&mut effect, 60);
    let lead = PROCESS_LATENCY as usize;
    assert!(out[..lead].iter().all(|&s| s == 0.0), "silence first");
    let back = &out[lead..];
    let good = back.iter().filter(|&&s| (s - 0.5).abs() < 1e-6).count();
    assert!(
        good * 10 >= back.len() * 9,
        "most blocks are back in time: {good} of {}",
        back.len()
    );
    assert_eq!(effect.failure(), None);
}

#[test]
fn sound_comes_back_from_the_host_at_the_stated_latency() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    assert_eq!(effect.latency(), 64 + PROCESS_LATENCY);
    effect.set_param(GAIN, 0.5);
    let out = play(&mut effect, 60);
    let lead = PROCESS_LATENCY as usize;
    assert!(out[..lead].iter().all(|&s| s == 0.0), "silence first");
    // The test plugin reports latency but does not delay: its sound is back after the
    // pipeline, halved.
    let back = &out[lead..];
    let good = back.iter().filter(|&&s| (s - 0.25).abs() < 1e-6).count();
    assert!(
        good * 10 >= back.len() * 9,
        "most blocks are back in time: {good} of {}",
        back.len()
    );
    assert_eq!(effect.failure(), None);
}

#[test]
fn sound_comes_back_after_repeated_resets() {
    // Stopping and starting again must not leave the pipeline without free packets.
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    effect.set_param(GAIN, 0.5);
    for pass in 0..8 {
        effect.reset();
        let out = play(&mut effect, 24);
        let back = &out[PROCESS_LATENCY as usize..];
        assert!(
            back.iter().any(|s| (*s - 0.25).abs() < 1e-6),
            "pass {pass}: the plugin's sound came back"
        );
    }
}

#[test]
fn offline_every_block_is_waited_for() {
    // An export renders as fast as it can: nothing may be lost to the pace.
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    effect.set_offline(true);
    effect.set_param(GAIN, 0.5);
    let mut out = Vec::new();
    for _ in 0..200 {
        let (mut left, mut right) = (vec![0.5_f32; 64], vec![0.5_f32; 64]);
        effect.process(&mut left, &mut right);
        out.extend(left);
    }
    let lead = PROCESS_LATENCY as usize;
    assert!(out[lead..].iter().all(|&s| (s - 0.25).abs() < 1e-6));
}

#[test]
fn a_plugin_that_crashes_only_bypasses_itself() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    let _ = play(&mut effect, 20);
    effect.set_param(CRASH, 1.0);
    let started = Instant::now();
    while effect.failure().is_none() {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the crash is noticed"
        );
        let _ = play(&mut effect, 1);
    }
    assert!(
        effect.failure().unwrap().contains("crashed"),
        "{:?}",
        effect.failure()
    );
    // The sound passes unchanged from now on.
    let (mut left, mut right) = (vec![0.3_f32; 64], vec![0.3_f32; 64]);
    effect.process(&mut left, &mut right);
    assert!(left.iter().chain(&right).all(|&s| s == 0.3));
}

#[test]
fn a_plugin_that_hangs_is_stopped_by_the_watchdog() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    let _ = play(&mut effect, 10);
    effect.set_param(HANG, 1.0);
    let started = Instant::now();
    while effect.failure().is_none() {
        assert!(
            started.elapsed() < WATCHDOG * 4,
            "the hang is noticed within the watchdog's time"
        );
        let _ = play(&mut effect, 1);
    }
    assert!(
        effect.failure().unwrap().contains("stopped answering"),
        "{:?}",
        effect.failure()
    );
    // Dropping it does not wait for the hung process.
    let dropped = Instant::now();
    drop(effect);
    assert!(dropped.elapsed() < Duration::from_secs(5));
}

#[test]
fn describe_and_scan_run_in_hosts_of_their_own() {
    let settings = 1.5_f64.to_le_bytes();
    let (info, params, values, texts, latency) =
        remote::describe(&library_path(), ID, &settings).unwrap();
    assert_eq!(info.id, ID);
    assert_eq!(params.len(), 1);
    assert_eq!(values, vec![1.5]);
    assert_eq!(texts, vec!["1.50x".to_owned()]);
    assert_eq!(latency, 64);
    let plugins = remote::scan(&library_path()).unwrap();
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].id, ID);
}

#[test]
fn a_missing_plugin_or_library_is_an_error_not_a_crash() {
    assert!(matches!(
        RemoteEffect::start(&library_path(), "org.example.none", &[], CONFIG),
        Err(PluginError::Start { .. })
    ));
    let missing = library_path().with_file_name("none.clap");
    assert!(matches!(
        remote::scan(&missing),
        Err(PluginError::Open { .. })
    ));
    assert!(remote::describe(&missing, ID, &[]).is_err());
}

#[test]
fn a_plugin_without_an_editor_says_so() {
    let effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    let status = effect.status();
    assert_eq!(status.editor(), Ok(false));
    status.open_editor("Test", 1.0, None);
    let started = Instant::now();
    let answer = loop {
        match status.editor() {
            Ok(false) if started.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => break other,
        }
    };
    assert!(answer.unwrap_err().contains("no editor"));
    // The plugin keeps running; dropping the effect with a handle still held ends it.
    assert_eq!(effect.failure(), None);
    drop(effect);
    assert_eq!(status.take_state(), None);
}

/// A real plugin named by `GSCORE_TEST_CLAP` opens its editor and keeps playing (checked
/// by hand on a machine with a display; skipped otherwise).
#[test]
fn a_real_plugins_editor_does_not_stop_its_sound() {
    let Ok(spec) = std::env::var("GSCORE_TEST_CLAP") else {
        return;
    };
    let (path, id) = spec
        .split_once('#')
        .map_or((spec.as_str(), None), |(p, i)| (p, Some(i)));
    let library = gscore_plugin::Library::open(path.as_ref()).unwrap();
    let plugins = library.plugins();
    let id = id.map_or_else(
        || plugins.iter().find(|p| p.is_effect()).unwrap().id.clone(),
        str::to_owned,
    );
    let mut effect = RemoteEffect::start(path.as_ref(), &id, &[], CONFIG).unwrap();
    // Excite the reverb, then let its tail ring.
    let intro = play(&mut effect, 20);
    assert!(
        intro[PROCESS_LATENCY as usize..]
            .iter()
            .any(|s| s.abs() > 1e-4)
    );
    let above_before = windows_kept_above();
    effect
        .status()
        .open_editor("GuitarScore editor check", 1.0, None);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(effect.status().editor(), Ok(true), "the editor opened");
    // Without a parent window (the app on Wayland) the editor is kept above the others.
    if let (Some(before), Some(after)) = (above_before, windows_kept_above()) {
        assert!(
            after > before,
            "the editor is kept above: {before} -> {after}"
        );
    }
    assert_eq!(effect.failure(), None);
    // The tail still comes through after the editor opened.
    let after = play(&mut effect, 40);
    let heard = after.iter().filter(|s| s.abs() > 1e-5).count();
    assert!(
        heard > 100,
        "the plugin still sounds after its editor opened: {heard} samples, failure {:?}",
        effect.failure()
    );
    effect.status().close_editor();
}

/// How many of the window manager's client windows are kept above (`None` without a
/// display).
#[cfg(all(unix, not(target_os = "macos")))]
fn windows_kept_above() -> Option<usize> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
    let (connection, screen) = x11rb::rust_connection::RustConnection::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| Some(connection.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let (list, state, above) = (
        atom(b"_NET_CLIENT_LIST")?,
        atom(b"_NET_WM_STATE")?,
        atom(b"_NET_WM_STATE_ABOVE")?,
    );
    let windows: Vec<u32> = connection
        .get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .collect();
    Some(
        windows
            .into_iter()
            .filter(|&window| {
                connection
                    .get_property(false, window, state, AtomEnum::ATOM, 0, 64)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .and_then(|reply| reply.value32().map(|mut atoms| atoms.any(|a| a == above)))
                    .unwrap_or(false)
            })
            .count(),
    )
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn windows_kept_above() -> Option<usize> {
    None
}

/// A real VST3 plugin's editor in the host process: the window opens there and the sound
/// keeps coming. Checked by hand with `GSCORE_TEST_VST3` and a display.
#[test]
fn a_real_vst3_editor_does_not_stop_its_sound() {
    let Ok(spec) = std::env::var("GSCORE_TEST_VST3") else {
        return;
    };
    let (path, id) = spec
        .split_once('#')
        .map_or((spec.as_str(), None), |(p, i)| (p, Some(i)));
    let library = gscore_plugin::Library::open(path.as_ref()).unwrap();
    let plugins = library.plugins();
    let id = id.map_or_else(
        || plugins.iter().find(|p| p.is_effect()).unwrap().id.clone(),
        str::to_owned,
    );
    let mut effect = RemoteEffect::start(path.as_ref(), &id, &[], CONFIG).unwrap();
    let intro = play(&mut effect, 20);
    assert!(
        intro[PROCESS_LATENCY as usize..]
            .iter()
            .any(|s| s.abs() > 1e-4)
    );
    effect
        .status()
        .open_editor("GuitarScore VST3 editor check", 1.0, None);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(effect.status().editor(), Ok(true), "the editor opened");
    assert_eq!(effect.failure(), None);
    let after = play(&mut effect, 40);
    let heard = after.iter().filter(|s| s.abs() > 1e-5).count();
    assert!(
        heard > 100,
        "the plugin still sounds after its editor opened: {heard} samples, failure {:?}",
        effect.failure()
    );
    effect.status().close_editor();
}

#[test]
fn a_host_stopped_on_purpose_is_no_crash() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    let _ = play(&mut effect, 20);
    let status = effect.status();
    // Its block was replaced or dropped: the host is asked to quit and its output ends.
    drop(effect);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) && status.failure().is_none() {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(status.failure(), None, "not reported as crashed");
    assert!(!status.alive(), "and no longer plays");
}

#[test]
fn the_settings_come_when_asked_for_and_not_by_themselves() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    let _ = play(&mut effect, 20);
    let status = effect.status();
    // Nothing comes while nobody asks (no polling of the plugin's state).
    std::thread::sleep(Duration::from_millis(1_200));
    let _ = play(&mut effect, 5);
    assert_eq!(status.take_state(), None, "not sent by itself");
    // Asked for, they come even unchanged: the app waits for them before it saves.
    let ticket = status.request_state();
    let start = Instant::now();
    while !status.state_answered(ticket) && start.elapsed() < Duration::from_secs(5) {
        let _ = play(&mut effect, 1);
    }
    assert!(status.state_answered(ticket), "answered");
    assert!(status.take_state().is_some(), "its settings");
}

/// A plugin that cannot save its settings still answers: a save waited its whole second for
/// it, every time.
#[test]
fn a_plugin_that_cannot_give_its_settings_does_not_hold_a_save_up() {
    let settings = 1.5_f64.to_le_bytes();
    let mut effect = RemoteEffect::start(&library_path(), ID, &settings, CONFIG).unwrap();
    effect.set_param(NO_STATE, 1.0);
    let _ = play(&mut effect, 60);
    let status = effect.status();
    let ticket = status.request_state();
    let start = Instant::now();
    while !status.state_answered(ticket) && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(status.state_answered(ticket), "answered");
    assert_eq!(
        status.take_state().as_deref(),
        Some(&settings[..]),
        "as before"
    );
}

/// A device that asks for much at once gets every block, all as late as the plugin says:
/// above 512 frames they came later than that, from 2048 on hardly any came.
#[test]
fn a_large_device_buffer_makes_the_plugin_later_but_not_silent() {
    for asked in [480, 1000, 1024, 4096_usize] {
        let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
        effect.set_asked(asked);
        assert!(effect.latency() as usize >= asked + 64);
        // A ramp: what comes out says which frame went in.
        let (mut at, mut out) = (0_u32, Vec::new());
        let start = Instant::now();
        while out.len() < 36_000 {
            for part in (0..asked).step_by(64) {
                let mut left = [0.0_f32; 64];
                let left = &mut left[..64.min(asked - part)];
                for sample in left.iter_mut() {
                    at += 1;
                    *sample = at as f32 / 65_536.0;
                }
                effect.process(left, &mut [0.0; 64][..left.len()]);
                out.extend_from_slice(left);
            }
            let due = Duration::from_secs_f64(out.len() as f64 / 48_000.0);
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
        // The plugin's own 64 frames are only stated: its sound is not late by them.
        let late = effect.latency() as usize - 64;
        let heard: Vec<(usize, f32)> = (out.iter().copied().enumerate())
            .skip(late)
            .filter(|(_, sample)| *sample != 0.0)
            .collect();
        for (index, sample) in &heard {
            assert_eq!(
                (sample * 65_536.0) as usize,
                index + 1 - late,
                "{asked} at once"
            );
        }
        let share = heard.len() as f64 / (out.len() - late) as f64;
        assert!(share > 0.9, "{asked} at once: {share} is heard");
    }
}

/// Sound asked for faster than the host takes it (as after a stall) loses blocks, but not
/// the knobs turned in them.
#[test]
fn a_knob_turned_while_blocks_are_lost_still_arrives() {
    let mut effect = RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap();
    for round in 0..20_u32 {
        let gain = if round % 2 == 0 { 0.5 } else { 1.5 };
        for block in 0..300 {
            if block == 200 {
                effect.set_param(GAIN, gain);
            }
            effect.process(&mut [0.5; 64], &mut [0.5; 64]);
        }
        let out = play(&mut effect, 60);
        let last = out.iter().rev().find(|sample| **sample != 0.0).unwrap();
        assert!(
            (f64::from(*last) - 0.5 * gain).abs() < 1e-6,
            "round {round}: {last}"
        );
    }
}

#[test]
fn hosts_dropped_together_stop_together() {
    let mut effects: Vec<RemoteEffect> = (0..4)
        .map(|_| RemoteEffect::start(&library_path(), ID, &[], CONFIG).unwrap())
        .collect();
    for effect in &mut effects {
        let _ = play(effect, 5);
    }
    let statuses: Vec<_> = effects.iter().map(RemoteEffect::status).collect();
    // Dropping does not wait for each host (the app quitting dropped them one by one, each
    // waited for, and quitting grew with the plugins).
    let start = Instant::now();
    drop(effects);
    let dropped = start.elapsed();
    remote::wait_for_stopping_hosts(Duration::from_secs(10));
    let stopped = start.elapsed();
    assert!(
        dropped < Duration::from_millis(200),
        "dropped at once: {dropped:?}"
    );
    assert!(
        stopped < Duration::from_secs(3),
        "all stopped together: {stopped:?}"
    );
    assert!(statuses.iter().all(|status| !status.alive()));
    assert!(
        statuses.iter().all(|status| status.failure().is_none()),
        "no crash"
    );
}
