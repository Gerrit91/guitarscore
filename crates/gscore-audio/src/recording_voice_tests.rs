#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use super::*;

const RATE: u32 = 48_000;

/// A mono sine clip of `frequency` Hz, `seconds` long, at `rate`.
fn sine(frequency: f64, seconds: f64, rate: u32) -> Arc<Clip> {
    let frames = (seconds * f64::from(rate)) as usize;
    let samples: Vec<i16> = (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            ((2.0 * std::f64::consts::PI * frequency * t).sin() * 16_000.0) as i16
        })
        .collect();
    Arc::new(Clip::new(rate, 1, samples.into()).unwrap())
}

/// Renders `seconds` in blocks of 64 with the piece's clock running at `speed` from
/// `start` microseconds.
fn play(voice: &mut RecordingVoice, start: u64, speed: f32, seconds: f64) -> Vec<f32> {
    let frames = (seconds * f64::from(RATE)) as usize;
    let mut out = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    for (index, (l, r)) in out.chunks_mut(64).zip(right.chunks_mut(64)).enumerate() {
        let real = (index * 64) as f64 / f64::from(RATE);
        let piece = start + (real * f64::from(speed) * 1e6) as u64;
        voice.render(Some(piece), speed, l, r);
    }
    out
}

/// The power of `signal` at `frequency` Hz (Goertzel), per sample.
fn power(signal: &[f32], frequency: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * frequency / f64::from(RATE);
    let coefficient = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for &sample in signal {
        let s0 = f64::from(sample) + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2) / signal.len() as f64
}

/// The strongest frequency of `signal` between 100 and 1000 Hz, to 1 Hz.
fn frequency(signal: &[f32]) -> f64 {
    (100..1000)
        .map(f64::from)
        .max_by(|a, b| power(signal, *a).total_cmp(&power(signal, *b)))
        .unwrap()
}

#[test]
fn at_speed_one_the_recording_comes_out_as_it_is() {
    let clip = sine(440.0, 2.0, RATE);
    let mut voice = RecordingVoice::new(RATE);
    assert!(voice.set_clip(Some(Arc::clone(&clip))).is_none());
    let out = play(&mut voice, 500_000, 1.0, 0.5);
    // After the fade-in, sample for sample the clip from half a second on.
    for (index, sample) in out.iter().enumerate().skip(480) {
        let want = f32::from(clip.samples()[24_000 + index]) / 32768.0;
        assert!(
            (sample - want).abs() < 1e-4,
            "frame {index}: {sample} against {want}"
        );
    }
}

#[test]
fn a_slower_speed_keeps_the_pitch_and_follows_the_piece() {
    for speed in [0.5_f32, 0.75, 1.25] {
        let mut voice = RecordingVoice::new(RATE);
        let _ = voice.set_clip(Some(sine(440.0, 6.0, RATE)));
        let out = play(&mut voice, 0, speed, 2.0);
        let heard = frequency(&out[4_800..]);
        assert!((heard - 440.0).abs() <= 2.0, "speed {speed}: {heard} Hz");
        // Lined-up grains do not cancel: the level holds (a sine of 16 000 is 0.49 peak,
        // 0.12 mean power).
        let mean =
            out[4_800..].iter().map(|s| f64::from(s * s)).sum::<f64>() / (out.len() - 4_800) as f64;
        assert!(mean > 0.10, "speed {speed}: mean power {mean}");
        assert!(
            out.iter()
                .all(|sample| sample.is_finite() && sample.abs() <= 0.5)
        );
        // The voice keeps where the piece is: two real seconds are 2 × speed of the clip.
        let expected = 2.0 * f64::from(speed) * f64::from(RATE);
        assert!(
            (voice.nominal - expected).abs() < 64.0 * 2.0,
            "{}",
            voice.nominal
        );
    }
}

#[test]
fn another_sample_rate_is_resampled_at_its_pitch() {
    let mut voice = RecordingVoice::new(RATE);
    let _ = voice.set_clip(Some(sine(440.0, 2.0, 22_050)));
    let out = play(&mut voice, 0, 1.0, 1.0);
    let heard = frequency(&out[2_400..]);
    assert!((heard - 440.0).abs() < 2.0, "{heard} Hz");
}

#[test]
fn a_seek_jumps_and_a_stop_fades_out() {
    // A clip silent for its first second, then a sine.
    let mut samples = vec![0_i16; RATE as usize];
    samples.extend(sine(440.0, 1.0, RATE).samples().iter().copied());
    let clip = Arc::new(Clip::new(RATE, 1, samples.into()).unwrap());
    let mut voice = RecordingVoice::new(RATE);
    let _ = voice.set_clip(Some(clip));
    let quiet = play(&mut voice, 0, 1.0, 0.2);
    assert!(quiet.iter().all(|sample| sample.abs() < 1e-6));
    // A seek into the sine: heard within the fade.
    let loud = play(&mut voice, 1_200_000, 1.0, 0.1);
    assert!(loud[480..].iter().any(|sample| sample.abs() > 0.3));
    // Stopped: silent after the fade-out, and nothing more once at rest.
    let mut left = vec![0.0_f32; 1024];
    let mut right = vec![0.0_f32; 1024];
    voice.render(None, 1.0, &mut left, &mut right);
    assert!(left[300..].iter().all(|sample| *sample == 0.0));
    assert!(!voice.playing);
    let mut left = vec![0.0_f32; 64];
    let mut right = vec![0.0_f32; 64];
    voice.render(None, 1.0, &mut left, &mut right);
    assert!(left.iter().all(|sample| *sample == 0.0));
}

#[test]
fn level_mute_and_a_clip_change() {
    let mut voice = RecordingVoice::new(RATE);
    let first = sine(440.0, 1.0, RATE);
    let _ = voice.set_clip(Some(Arc::clone(&first)));
    voice.set_gain(0.0);
    let _ = play(&mut voice, 0, 1.0, 0.05);
    let muted = play(&mut voice, 50_000, 1.0, 0.1);
    assert!(muted.iter().all(|sample| sample.abs() < 1e-6));
    voice.set_gain(f32::NAN);
    assert_eq!(voice.gain, 0.0);
    let old = voice.set_clip(None).unwrap();
    assert!(Arc::ptr_eq(&old, &first));
    assert!(!voice.has_clip());
    let mut left = [0.0_f32; 64];
    let mut right = [0.0_f32; 64];
    voice.render(Some(0), 1.0, &mut left, &mut right);
    assert!(left.iter().all(|sample| *sample == 0.0));
    // A clip of another shape is refused.
    assert!(Clip::new(RATE, 3, vec![0; 6].into()).is_none());
    assert!(Clip::new(RATE, 2, vec![0; 3].into()).is_none());
    assert!(Clip::new(0, 1, vec![0; 3].into()).is_none());
}
