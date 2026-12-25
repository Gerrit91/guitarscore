//! The automation channel driven end to end (M26): a real client talks to the app through
//! loopback TCP while the app is stepped headlessly, exactly as an agent would drive it.
//!
//! `testdata/basic/advanced_ornaments.gp` has enough bars for a range; the app's sound
//! output is not needed (playback may fall back to a notice when no MIDI port or SoundFont
//! exists, which is still a valid answer).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use gscore_app::GuitarScoreApp;
use gscore_automation::{Client, Link, token};
use gscore_io::FileFormat;
use serde_json::json;

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

#[test]
fn an_agent_can_open_move_play_and_stop_the_running_app() {
    let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
    let addr = link.addr();
    let secret = link.token().to_owned();
    let path = testdata("basic/advanced_ornaments.gp");
    assert!(path.is_file(), "{} is missing", path.display());

    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.attach_control(link, None);
            app
        });

    let (sender, receiver) = std::sync::mpsc::channel();
    let client = std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(|| -> Result<(), String> {
            let mut client = Client::connect(addr, secret)?;
            let info = client.call("app.info", json!({}))?;
            let methods = info["methods"]
                .as_array()
                .ok_or("app.info did not list its methods")?;
            if !methods.iter().any(|method| method["name"] == "song.open") {
                return Err("app.info does not list song.open".to_owned());
            }

            let opened = client.call("song.open", json!({ "path": path }))?;
            let song = &opened["songs"][0];
            let measures = song["measures"]
                .as_u64()
                .ok_or("the opened song has no measure count")?;
            if measures < 2 {
                return Err(format!("the song has only {measures} bar(s)"));
            }
            if song["path"].as_str() != Some(path.to_string_lossy().as_ref()) {
                return Err("the opened song does not name its file".to_owned());
            }
            let issues = client.call("app.issues", json!({}))?;
            if issues["count"].as_u64().is_none() {
                return Err(format!("app.issues did not count: {issues}"));
            }

            // The cursor: measures, tracks and strings are 1-based.
            let state = client.call("cursor.set", json!({ "measure": 2, "track": 1 }))?;
            if state["cursor"]["measure"] != 2 {
                return Err(format!("the cursor did not move: {state}"));
            }
            let error = client
                .call("cursor.set", json!({ "measure": 100_000 }))
                .err()
                .ok_or("a bar past the end was accepted")?;
            if !error.contains("does not exist") {
                return Err(format!("the wrong reason: {error}"));
            }

            // Play the first two bars, looped, then stop. Stop is asynchronous (the
            // player's own thread acknowledges it), so poll the state.
            let played = client.call(
                "play",
                json!({ "from_measure": 1, "to_measure": 2, "loop": true }),
            )?;
            if played["playback"]["loop"] != true {
                return Err(format!("the loop was not turned on: {played}"));
            }
            // The looped bars stay selected over the next frames (the page used to drop a
            // grid selection the editor did not share, and playback ran on past them).
            std::thread::sleep(Duration::from_millis(100));
            let state = client.call("app.state", json!({}))?;
            if state["selection"]["from_measure"] != 1 || state["selection"]["to_measure"] != 2 {
                return Err(format!("the looped bars were not kept selected: {state}"));
            }
            client.call("stop", json!({}))?;
            let deadline = Instant::now().checked_add(Duration::from_secs(10));
            loop {
                let state = client.call("app.state", json!({}))?;
                if state["playback"]["state"] == "stopped" {
                    break;
                }
                if deadline.is_none_or(|deadline| Instant::now() > deadline) {
                    return Err(format!("playback did not stop: {state}"));
                }
                std::thread::sleep(Duration::from_millis(20));
            }

            // An unknown method is refused, not silently ignored.
            let error = client
                .call("song.explode", json!({}))
                .err()
                .ok_or("an unknown method was accepted")?;
            if !error.contains("not a method") {
                return Err(format!("the wrong reason: {error}"));
            }
            Ok(())
        });
        let _ = sender.send(outcome.map_err(|_| "the client panicked".to_owned()));
    });

    let started = Instant::now();
    let outcome = loop {
        harness.step();
        if let Ok(outcome) = receiver.try_recv() {
            break outcome;
        }
        if started.elapsed() > Duration::from_secs(60) {
            break Err("the control channel did not answer in time".to_owned());
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    client.join().unwrap();
    outcome.unwrap().unwrap();
}

#[test]
fn a_request_that_arrives_while_the_window_is_idle_is_answered() {
    // The waker is what makes this work: eframe repaints only on input, so a request must
    // ask for a frame. Here the harness is stepped only after the request is waiting.
    let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
    let addr = link.addr();
    let secret = link.token().to_owned();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(800.0, 600.0))
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.attach_control(link, None);
            app
        });
    harness.run();
    // The client connects and asks from its own thread; the main thread is not stepping
    // while it waits.
    let client = std::thread::spawn(move || {
        let mut client = Client::connect(addr, secret)?;
        client.call("app.state", json!({}))
    });
    // Let the request arrive, then step: the answer comes from these frames.
    let started = Instant::now();
    while !client.is_finished() && started.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    let state = client.join().unwrap().unwrap();
    assert!(state["songs"].is_array(), "{state}");
}

/// Every client counts its requests from 1, so two may wait with the same number: each still
/// gets the answer to its own.
#[test]
fn two_clients_with_the_same_request_number_get_their_own_answers() {
    let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
    let addr = link.addr();
    let secret = link.token().to_owned();
    let dir = std::env::temp_dir().join(format!("gscore-two-clients-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(800.0, 600.0))
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback_mut().use_soundfont(font);
            app.attach_control(link, None);
            app
        });
    // Each call is the first request of a client of its own.
    let ask = |method: &'static str, params: serde_json::Value| {
        let secret = secret.clone();
        std::thread::spawn(move || Client::connect(addr, secret)?.call(method, params))
    };
    let step_until = |harness: &mut Harness<'_, GuitarScoreApp>, done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !done() && started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(2));
            harness.step();
        }
    };
    let song = gscore_model::testing::song(&[&[64, 59, 55, 50, 45, 40]], 400).unwrap();
    let bytes = gscore_io::export_to_bytes(&song, FileFormat::Gp);
    let song = dir.join("long.gp");
    std::fs::write(&song, bytes.unwrap()).unwrap();
    let opened = ask("song.open", json!({ "path": song }));
    step_until(&mut harness, &|| opened.is_finished());
    opened.join().unwrap().unwrap();

    // The whole song first, then one bar, which is written long before it.
    let render = |to: usize| {
        let path = dir.join(format!("{to}.wav"));
        let bars = json!({ "from_measure": 1, "to_measure": to, "path": path });
        ask("audio.render", bars)
    };
    let long = render(400);
    std::thread::sleep(Duration::from_millis(100));
    let short = render(1);
    step_until(&mut harness, &|| short.is_finished() && long.is_finished());
    for (to, client) in [(400, long), (1, short)] {
        assert_eq!(client.join().unwrap().unwrap()["to_measure"], to);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
