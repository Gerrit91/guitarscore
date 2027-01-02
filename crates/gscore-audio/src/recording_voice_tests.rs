#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use super::*;
use gscore_guitar::{BlockKind, BlockSettings, ChainSpec};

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

/// Where a click written at the clip's `at` frames comes out, played from the start.
fn click_at(voice: &mut RecordingVoice, speed: f32, seconds: f64) -> usize {
    let out = play(voice, 0, speed, seconds);
    let loudest = out.iter().enumerate();
    loudest
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0
}

#[test]
fn a_transposed_recording_is_in_the_new_key_and_as_loud() {
    for (semitones, clip_rate) in [(-2.0, RATE), (1.0, 44_100), (0.5, RATE), (12.0, RATE)] {
        let mut voice = RecordingVoice::new(RATE);
        assert!(voice.set_clip(Some(sine(330.0, 3.0, clip_rate))).is_none());
        let dry = play(&mut voice, 0, 1.0, 1.0);
        voice.set_pitch(semitones);
        let out = play(&mut voice, 0, 1.0, 1.0);
        let want = 330.0 * 2.0_f64.powf(f64::from(semitones) / 12.0);
        let heard = frequency(&out[12_000..]);
        assert!(
            (heard - want).abs() <= 1.5,
            "{semitones}: {heard}, not {want}"
        );
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        let louder = rms(&out[12_000..]) / rms(&dry[12_000..]);
        assert!((0.9..1.1).contains(&louder), "{semitones}: {louder}");
        // It is there from the start: no hole while the shifter fills.
        assert!(rms(&out[480..1_440]) > 0.6 * rms(&dry[480..1_440]));
    }
}

#[test]
fn a_transposed_recording_stays_in_time() {
    // A short click half a second in, at three speeds.
    let mut samples = vec![0_i16; RATE as usize * 3];
    for (i, sample) in samples[24_000..24_096].iter_mut().enumerate() {
        *sample = ((i as f64 * 0.4).sin() * 20_000.0) as i16;
    }
    let clip = Arc::new(Clip::new(RATE, 1, samples.into()).unwrap());
    for speed in [1.0_f32, 0.5, 1.25] {
        let mut voice = RecordingVoice::new(RATE);
        assert!(voice.set_clip(Some(Arc::clone(&clip))).is_none());
        let seconds = 1.0 / f64::from(speed);
        let dry = click_at(&mut voice, speed, seconds);
        voice.set_pitch(-1.0);
        let shifted = click_at(&mut voice, speed, seconds);
        // Within ten milliseconds, less than two instruments of a band are apart.
        assert!(
            dry.abs_diff(shifted) < 480,
            "speed {speed}: {dry}, {shifted}"
        );
    }
}

#[test]
fn another_speed_while_transposed_keeps_the_time() {
    let mut samples = vec![0_i16; RATE as usize * 4];
    for (i, sample) in samples[72_000..72_096].iter_mut().enumerate() {
        *sample = ((i as f64 * 0.4).sin() * 20_000.0) as i16;
    }
    let mut voice = RecordingVoice::new(RATE);
    let clip = Clip::new(RATE, 1, samples.into()).unwrap();
    assert!(voice.set_clip(Some(Arc::new(clip))).is_none());
    voice.set_pitch(2.0);
    // A second at half speed, then on at full speed: the click a second after that.
    let _ = play(&mut voice, 0, 0.5, 1.0);
    let out = play(&mut voice, 500_000, 1.0, 1.5);
    let loudest = out.iter().enumerate();
    let at = loudest
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    assert!(at.0.abs_diff(48_000) < 480, "{at:?}");
}

#[test]
fn back_at_zero_the_recording_comes_out_as_it_is() {
    let clip = sine(440.0, 3.0, RATE);
    let mut never = RecordingVoice::new(RATE);
    assert!(never.set_clip(Some(Arc::clone(&clip))).is_none());
    let mut back = RecordingVoice::new(RATE);
    assert!(back.set_clip(Some(clip)).is_none());
    back.set_pitch(3.0);
    let _ = play(&mut back, 0, 1.0, 0.5);
    back.set_pitch(0.0);
    let plain = play(&mut never, 500_000, 1.0, 0.5);
    assert_eq!(play(&mut back, 500_000, 1.0, 0.5), plain);
}

/// Effects with `kind` in the first place, its knobs set by `set`.
fn effects(kind: BlockKind, set: impl Fn(&mut BlockSettings)) -> (Option<Box<Chain>>, ChainKnobs) {
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(kind);
    let mut knobs = ChainKnobs::default();
    set(&mut knobs.settings[0]);
    (crate::prepare_chain(&spec, &knobs, RATE), knobs)
}

fn loudest(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0, |peak, x| x.abs().max(peak))
}

#[test]
fn the_effects_shape_the_recording_before_its_level() {
    let mut voice = RecordingVoice::new(RATE);
    drop(voice.set_clip(Some(sine(440.0, 2.0, RATE))));
    let dry = loudest(&play(&mut voice, 0, 1.0, 0.5));
    // A low shelf or bell of the EQ far from 440 Hz would say little: its level does.
    let (chain, mut knobs) = effects(BlockKind::Eq, |_| {});
    knobs.output_db = -6.0;
    drop(voice.set_chain(chain, knobs));
    let _ = play(&mut voice, 500_000, 1.0, 0.25);
    let quieter = loudest(&play(&mut voice, 750_000, 1.0, 0.25));
    assert!((quieter / dry - 0.5).abs() < 0.02, "{quieter} of {dry}");
    knobs.output_db = 0.0;
    voice.set_chain_settings(knobs);
    let _ = play(&mut voice, 1_000_000, 1.0, 0.25);
    let again = loudest(&play(&mut voice, 1_250_000, 1.0, 0.25));
    assert!((again / dry - 1.0).abs() < 0.02, "{again} of {dry}");
    // Muted, nothing of it is left.
    voice.set_gain(0.0);
    let _ = play(&mut voice, 1_500_000, 1.0, 0.1);
    assert_eq!(loudest(&play(&mut voice, 1_600_000, 1.0, 0.1)), 0.0);
}

#[test]
fn effects_that_are_late_leave_the_recording_in_time() {
    // Silence, then a tone from one second on.
    let mut samples = vec![0_i16; 48_000];
    samples.extend(sine(440.0, 1.0, RATE).samples().iter());
    let clip = Arc::new(Clip::new(RATE, 1, samples.into()).unwrap());
    for speed in [1.0_f32, 0.5] {
        // Where the tone starts, in seconds: dry, then through the effects.
        let starts = [false, true].map(|late| {
            let mut voice = RecordingVoice::new(RATE);
            drop(voice.set_clip(Some(Arc::clone(&clip))));
            if late {
                let (chain, knobs) = effects(BlockKind::Pitch, |settings| {
                    settings.pitch.semitones = -12.0;
                    settings.pitch.live = false;
                });
                assert!(chain.as_ref().unwrap().latency() > 500);
                drop(voice.set_chain(chain, knobs));
            }
            let out = play(&mut voice, 800_000, speed, 0.8);
            out.iter().position(|x| x.abs() > 0.1).unwrap() as f64 / f64::from(RATE)
        });
        let [dry, late] = starts;
        assert!((late - dry).abs() < 0.01, "{starts:?} at speed {speed}");
    }
}

#[test]
fn an_echo_goes_on_when_the_piece_stops() {
    let mut voice = RecordingVoice::new(RATE);
    drop(voice.set_clip(Some(sine(440.0, 2.0, RATE))));
    let rest = |voice: &mut RecordingVoice| {
        let (mut left, mut right) = (vec![0.0; 24_000], vec![0.0; 24_000]);
        for (l, r) in left.chunks_mut(64).zip(right.chunks_mut(64)) {
            voice.render(None, 1.0, l, r);
        }
        loudest(&left[2_400..])
    };
    let _ = play(&mut voice, 0, 1.0, 0.5);
    assert_eq!(rest(&mut voice), 0.0, "dry, it stops");
    let (chain, knobs) = effects(BlockKind::Delay, |_| {});
    drop(voice.set_chain(chain, knobs));
    let _ = play(&mut voice, 0, 1.0, 1.0);
    assert!(rest(&mut voice) > 0.01);
    // Another recording does not start with it.
    drop(voice.set_clip(Some(sine(440.0, 2.0, RATE))));
    assert_eq!(rest(&mut voice), 0.0);
}
