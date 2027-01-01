//! End to end through a real MIDI port: plays to ALSA's "Midi Through" port and listens on
//! the same port, so nothing sounds. Skipped (with a message) where that port does not
//! exist, e.g. on systems without the ALSA sequencer.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gscore_audio::{MidiOutPlayer, midi_output_ports};
use gscore_model::testing::{self, GUITAR_6, TestNote};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, StringNumber, TrackIndex, VoiceIndex,
};
use gscore_play::{PlayState, Player, Sequence};

const THROUGH: &str = "Midi Through";

/// The port tests share one ALSA port; run them one at a time so they do not hear each
/// other's notes. (A poisoned lock only means an earlier test failed; keep going.)
static PORT_TEST: Mutex<()> = Mutex::new(());

fn lock_port() -> std::sync::MutexGuard<'static, ()> {
    PORT_TEST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Four quarter notes: open strings 6, 5, 4, 3 (E2 A2 D3 G3 = 40 45 50 55).
fn four_notes() -> Arc<Sequence> {
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    for (beat, string) in [(0, 6), (1, 5), (2, 4), (3, 3)] {
        let at = BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let _change = song
            .set_note(
                at,
                StringNumber::new(string).unwrap(),
                Fret::new(0).unwrap(),
            )
            .unwrap();
    }
    Arc::new(Sequence::new(&song, None).unwrap())
}

#[test]
fn a_sequence_arrives_in_order_at_a_midi_port() {
    let _guard = lock_port();
    let Ok(ports) = midi_output_ports() else {
        eprintln!("skipped: no MIDI system");
        return;
    };
    if !ports.iter().any(|p| p.contains(THROUGH)) {
        eprintln!("skipped: no \"{THROUGH}\" port in {ports:?}");
        return;
    }

    // Listen on the through port.
    let input = midir::MidiInput::new("GuitarScore test").unwrap();
    let port = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).is_ok_and(|n| n.contains(THROUGH)))
        .unwrap();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let _listening = input
        .connect(
            &port,
            "listen",
            move |_, message, _| {
                let _ = tx.send(message.to_vec());
            },
            (),
        )
        .unwrap();

    let mut player = MidiOutPlayer::connect(Some(THROUGH)).unwrap();
    player.load(four_notes()).unwrap();
    player.set_tempo_scale(4.0).unwrap(); // one 4/4 bar at 120 BPM: 0.5 s
    let started = Instant::now();
    player.play().unwrap();

    let mut keys = Vec::new();
    let mut silenced = false;
    while started.elapsed() < Duration::from_secs(5) && !silenced {
        if let Ok(message) = rx.recv_timeout(Duration::from_millis(100)) {
            match message.as_slice() {
                [status, key, velocity] if status & 0xF0 == 0x90 && *velocity > 0 => {
                    keys.push(*key);
                }
                // All notes off at the end.
                [status, 123, 0] if status & 0xF0 == 0xB0 => silenced = true,
                _ => {}
            }
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(keys, [40, 45, 50, 55]);
    assert!(silenced, "the end silences the channel");
    assert!(
        elapsed >= Duration::from_millis(350) && elapsed < Duration::from_secs(3),
        "{elapsed:?}"
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while player.state() != PlayState::Stopped && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(player.state(), PlayState::Stopped);
    assert_eq!(player.error(), None);
}

#[test]
fn a_pitch_bend_reaches_the_port() {
    let _guard = lock_port();
    let Ok(ports) = midi_output_ports() else {
        eprintln!("skipped: no MIDI system");
        return;
    };
    if !ports.iter().any(|p| p.contains(THROUGH)) {
        eprintln!("skipped: no \"{THROUGH}\" port in {ports:?}");
        return;
    }

    let input = midir::MidiInput::new("GuitarScore bend test").unwrap();
    let port = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).is_ok_and(|n| n.contains(THROUGH)))
        .unwrap();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let _listening = input
        .connect(
            &port,
            "listen",
            move |_, message, _| {
                let _ = tx.send(message.to_vec());
            },
            (),
        )
        .unwrap();

    let song = testing::song_with_notes(&[(1, &[TestNote::new(6, 3).with_bend(4)])]).unwrap();
    let mut player = MidiOutPlayer::connect(Some(THROUGH)).unwrap();
    player
        .load(Arc::new(Sequence::new(&song, None).unwrap()))
        .unwrap();
    player.set_tempo_scale(4.0).unwrap();
    player.play().unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut bent = false;
    let mut stopped_at = None;
    while Instant::now() < deadline && !bent {
        if let Ok(message) = rx.recv_timeout(Duration::from_millis(100)) {
            bent = message.first().is_some_and(|status| status & 0xF0 == 0xE0);
        }
        // Once the player has stopped, still read what is already on its way through the
        // port (a busy machine delivers it late), then give up.
        if player.state() == PlayState::Stopped {
            let since = *stopped_at.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(500) {
                break;
            }
        }
    }
    assert!(bent, "a pitch bend reached the port");
    assert_eq!(player.error(), None);
}

/// What a device gets: everything in force at the place clicked, the changes as they come,
/// and in a loop that starts over only what differs.
#[test]
fn a_device_is_set_up_where_playback_begins_and_not_again_in_every_pass() {
    use gscore_model::MidiAction::{Control, Program};
    use gscore_model::MidiMessage;
    use gscore_play::{DEVICE_TRACK, TimedEvent, device_event};
    let _guard = lock_port();
    let ports = midi_output_ports().unwrap_or_default();
    if !ports.iter().any(|port| port.contains(THROUGH)) {
        eprintln!("skipped: no \"{THROUGH}\" port in {ports:?}");
        return;
    }
    let input = midir::MidiInput::new("GuitarScore test").unwrap();
    let port = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).is_ok_and(|n| n.contains(THROUGH)))
        .unwrap();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let _listening = input
        .connect(
            &port,
            "test in",
            move |_, m, _| {
                // What the song's own channel is sent is another test's.
                if m.first().is_some_and(|status| status & 0x0F == 4) {
                    let _ = tx.send(m.to_vec());
                }
            },
            (),
        )
        .unwrap();
    let at = |tick, action| TimedEvent {
        tick,
        track: DEVICE_TRACK,
        event: device_event(MidiMessage::new(5, action)).next().unwrap(),
    };
    let quarter = u64::from(gscore_play::PPQ);
    let mut song = Sequence::clone(&four_notes());
    song.events.clear();
    // Number 85 is one the app uses for itself: a device gets it all the same.
    let song = song.with_device_events(&[
        at(0, Program(1)),
        at(0, Control(85, 5)),
        at(quarter, Control(69, 2)),
        at(3 * quarter, Program(7)),
    ]);
    let mut player = MidiOutPlayer::connect(Some(THROUGH)).unwrap();
    let heard = |wait: u64| -> Vec<Vec<u8>> {
        let end = Instant::now() + Duration::from_millis(wait);
        let mut all = Vec::new();
        while let Ok(message) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            all.push(message);
        }
        all
    };
    let (one, own) = (vec![0xC4, 1], vec![0xB4, 85, 5]);
    let (two, seven) = (vec![0xB4, 69, 2], vec![0xC4, 7]);
    player.load(Arc::new(song)).unwrap();
    player.set_tempo_scale(2.0).unwrap();
    assert_eq!(heard(50), Vec::<Vec<u8>>::new(), "loading sends nothing");
    player.seek(2 * quarter).unwrap();
    let before = vec![one.clone(), own.clone(), two.clone()];
    assert_eq!(heard(50), before);
    // Round the last two beats: the program of the first pass comes back at each start.
    player.set_loop(Some((2 * quarter, 4 * quarter))).unwrap();
    player.play().unwrap();
    let passes = heard(1_200);
    player.stop().unwrap();
    let pass = [vec![seven], before].concat();
    assert!(passes.len() >= 2 * pass.len(), "{passes:?}");
    for (index, message) in passes.iter().enumerate() {
        assert_eq!(message, &pass[index % pass.len()], "{index}: {passes:?}");
    }
    // A loop with nothing new in it stays quiet, and so do pause and stop.
    player.seek(quarter).unwrap();
    let _ = heard(50);
    player.set_loop(Some((quarter, 3 * quarter))).unwrap();
    player.play().unwrap();
    let passes = heard(1_200);
    assert_eq!(passes, vec![two], "once, when it begins");
    player.stop().unwrap();
    assert_eq!(heard(50), Vec::<Vec<u8>>::new());
}

/// What the app's two lights show.
#[test]
fn messages_are_counted_going_out_and_coming_in() {
    use gscore_model::MidiAction::Control;
    use gscore_model::MidiMessage;
    let _guard = lock_port();
    let inputs = gscore_audio::midi_input_ports().unwrap_or_default();
    let Some(port) = inputs.iter().find(|port| port.contains(THROUGH)) else {
        eprintln!("skipped: no \"{THROUGH}\" port in {inputs:?}");
        return;
    };
    let (tx, woken) = mpsc::channel();
    let input = gscore_audio::MidiIn::connect(port, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let sent = Arc::new(gscore_audio::MidiSent::default());
    let player = MidiOutPlayer::connect_counted(Some(THROUGH), Arc::clone(&sent)).unwrap();
    assert_eq!((sent.count(), sent.last_to_device()), (0, None));
    let message = MidiMessage::new(4, Control(69, 2));
    let event = gscore_play::device_event(message).next().unwrap();
    player.send_to_device(event).unwrap();
    // A controller is no note to enter, but it came.
    woken.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(input.received() >= 1);
    assert_eq!(input.messages().count(), 0);
    drop(player);
    assert_eq!(
        (sent.count(), sent.last_to_device()),
        (1, Some((event, 0b1000)))
    );
    // On every channel: one message in the app, sixteen on the way.
    let player = MidiOutPlayer::connect_counted(Some(THROUGH), Arc::clone(&sent)).unwrap();
    for event in gscore_play::device_event(MidiMessage::new(MidiMessage::ALL, Control(1, 9))) {
        player.send_to_device(event).unwrap();
    }
    drop(player);
    assert_eq!(sent.count(), 17);
    assert_eq!(sent.last_to_device().unwrap().1, u16::MAX);
}

#[test]
fn an_unknown_port_is_an_error_not_a_panic() {
    let Err(error) = MidiOutPlayer::connect(Some("no such port 1234567")) else {
        panic!("connected to a port that does not exist");
    };
    assert!(error.to_string().contains("no such port") || error.to_string().contains("MIDI"));
}
