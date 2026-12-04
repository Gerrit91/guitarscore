//! The recording played along with (M27), rendered offline through the synth engine: it
//! comes out where the synchronized piece is, at practice speed too, and moves with seeks.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::sync::Arc;

use gscore_audio::testing::sine_soundfont;
use gscore_audio::{Clip, SoundBank, SynthEngine};
use gscore_model::{BeatIndex, MeasureIndex};
use gscore_play::{MediaSync, Sequence, SyncPoint};

const RATE: u32 = 48_000;

/// A silent mono recording with a short pulse at each of `seconds`.
fn pulses(seconds: &[f64], length: f64) -> Arc<Clip> {
    let mut samples = vec![0_i16; (length * f64::from(RATE)) as usize];
    for &at in seconds {
        let start = (at * f64::from(RATE)) as usize;
        for sample in samples.iter_mut().skip(start).take(48) {
            *sample = 30_000;
        }
    }
    Arc::new(Clip::new(RATE, 1, samples.into()).unwrap())
}

/// An empty four-bar song (nothing of its own to hear) synchronized so bar 1 is at 1 s of
/// the recording and bar 3 at 3.5 s.
fn synchronized() -> Arc<Sequence> {
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let point = |measure: usize, seconds: f64| SyncPoint {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(0),
        occurrence: 0,
        media_micros: (seconds * 1e6) as u64,
    };
    let sync = MediaSync::new(&song, &sequence, &[point(0, 1.0), point(2, 3.5)]).unwrap();
    Arc::new(sync.synchronize(&sequence))
}

/// The engine's output for `seconds` (left channel).
fn render(engine: &mut SynthEngine, seconds: f64) -> Vec<f32> {
    let frames = (seconds * f64::from(RATE)) as usize;
    let mut left = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    engine.render(&mut left, &mut right);
    left
}

/// The output frames where a pulse starts (the signal rises above a third of full scale).
fn onsets(signal: &[f32]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut quiet = true;
    for (index, sample) in signal.iter().enumerate() {
        if quiet && sample.abs() > 0.3 {
            found.push(index);
            quiet = false;
        } else if sample.abs() < 0.01 {
            quiet = true;
        }
    }
    found
}

fn engine() -> SynthEngine {
    let bank = SoundBank::from_bytes(&sine_soundfont("Sine")).unwrap();
    SynthEngine::new(&bank, RATE).unwrap()
}

#[test]
fn the_recording_plays_where_the_piece_is_at_any_speed() {
    let sequence = synchronized();
    // Playing from the start, the piece starts where bar 1 is in the recording.
    let start = sequence.tempo.micros_at(0) as f64 / 1e6;
    assert!((start - 1.0).abs() < 1e-3, "{start}");
    for speed in [1.0_f32, 0.75] {
        let mut engine = engine();
        assert!(
            engine
                .set_recording(Some(pulses(&[1.5, 2.5, 3.5], 6.0)))
                .is_none()
        );
        let _ = engine.load(Arc::clone(&sequence));
        engine.set_tempo_scale(speed);
        engine.play();
        let out = render(&mut engine, 4.0);
        let heard = onsets(&out);
        let expected: Vec<f64> = [1.5, 2.5, 3.5]
            .iter()
            .map(|at| (at - start) / f64::from(speed) * f64::from(RATE))
            .collect();
        assert_eq!(heard.len(), expected.len(), "speed {speed}: {heard:?}");
        // Within a block and a grain's line-up of where the piece's clock puts it; slowed
        // down, an overlap-add stretch also plays a transient early from a grain that
        // started before it: by up to two grain-halves (30 ms each) × (1 / speed - 1).
        let smear = 2.0 * 0.03 * (1.0 / f64::from(speed) - 1.0);
        for (got, want) in heard.iter().zip(&expected) {
            assert!(
                (*got as f64 - want).abs() < 64.0 + (0.011 + smear) * f64::from(RATE),
                "speed {speed}: pulse at {got}, expected {want}"
            );
        }
    }
}

#[test]
fn a_seek_moves_the_recording_and_pause_and_mute_silence_it() {
    let sequence = synchronized();
    let mut engine = engine();
    let _ = engine.set_recording(Some(pulses(&[3.6], 6.0)));
    let _ = engine.load(Arc::clone(&sequence));
    // Bar 3 is at 3.5 s of the recording: seeking there plays its pulse 0.1 s later.
    let bar_three = sequence.measures[2].start;
    engine.seek(bar_three);
    engine.play();
    let out = render(&mut engine, 0.5);
    let heard = onsets(&out);
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert!(heard[0].abs_diff(4_800) < 600, "{heard:?}");

    engine.pause();
    let paused = render(&mut engine, 0.5);
    assert!(paused[1_000..].iter().all(|sample| sample.abs() < 1e-6));

    engine.set_recording_gain(0.0);
    engine.seek(bar_three);
    engine.play();
    let muted = render(&mut engine, 0.5);
    assert!(muted.iter().all(|sample| sample.abs() < 0.01));

    // Taking the recording away hands it back to be freed elsewhere.
    assert!(engine.set_recording(None).is_some());
}

#[test]
fn the_tracks_are_silent_while_something_else_is_heard() {
    // One long note on the song's track.
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).unwrap();
    let mut sequence = Sequence::new(&song, None).unwrap();
    let channel = sequence.tracks[0].channel;
    sequence.events = vec![gscore_play::TimedEvent {
        tick: 0,
        track: 0,
        event: gscore_play::MidiEvent::NoteOn {
            channel,
            key: 69,
            velocity: 120,
        },
    }];
    let sequence = Arc::new(sequence);
    let loudest = |out: &[f32]| out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let play = |clip: Option<Arc<Clip>>, silent: bool| {
        let mut engine = engine();
        let _ = engine.set_recording(clip);
        engine.set_tracks_silent(silent);
        let _ = engine.load(Arc::clone(&sequence));
        engine.play();
        loudest(&render(&mut engine, 0.5))
    };
    let silence = || Some(pulses(&[], 6.0));
    assert!(play(silence(), false) > 0.05, "the song is heard beside it");
    assert!(play(silence(), true) < 1e-6, "only the (silent) recording");
    // A video plays outside the engine: the app asks for silence without a recording
    // (and only then; `Playback::tracks_silent` in the app).
    assert!(play(None, true) < 1e-6, "a video heard instead");
    assert!(play(None, false) > 0.05, "nothing instead: the song plays");
}

#[test]
fn a_lead_starts_the_recording_later_in_the_piece() {
    // Bar 1 is at 1 s of the piece's clock; with a lead of 0.5 s the recording starts half
    // a second into it, so its pulse at 1.5 s comes at 2 s of the piece, 1 s after bar 1.
    let sequence = synchronized();
    let mut engine = engine();
    let _ = engine.set_recording(Some(pulses(&[1.5], 4.0)));
    engine.set_recording_lead(500_000);
    let _ = engine.load(Arc::clone(&sequence));
    engine.play();
    let heard = onsets(&render(&mut engine, 2.0));
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert!(heard[0].abs_diff(RATE as usize) < 1_200, "{heard:?}");
}
