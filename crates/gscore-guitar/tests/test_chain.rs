//! The effect chain: impulse responses read from WAV files (and damaged ones refused), a
//! cabinet or body response, a room response in stereo, the computed reverb, bypass, and
//! tails that ring on and then stop. (No allocation: `test_no_alloc`.)

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::sync::Arc;

use gscore_guitar::{
    BLOCKS, BlockKind, BlockSettings, ChainSpec, CompRatio, CompressorKnobs, GateKnobs,
    ImpulseKnobs, ImpulseResponse, RoomKnobs, TremoloKnobs,
};

const RATE: u32 = 48_000;
/// The convolver's lag.
const LAG: usize = 64;

/// A WAV file of `channels` interleaved, `bits` 16 or 24 PCM, or 32 float when `float`.
fn wav(channels: &[Vec<f32>], rate: u32, bits: u16, float: bool) -> Vec<u8> {
    let frames = channels[0].len();
    let count = channels.len() as u16;
    let width = usize::from(bits / 8);
    let mut data = Vec::new();
    for i in 0..frames {
        for channel in channels {
            let x = channel[i];
            match (bits, float) {
                (16, false) => data.extend(((x * 32767.0) as i16).to_le_bytes()),
                (24, false) => data.extend(&((x * 8_388_607.0) as i32).to_le_bytes()[..3]),
                (32, true) => data.extend(x.to_le_bytes()),
                _ => panic!("format"),
            }
        }
    }
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend((if float { 3_u16 } else { 1 }).to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(count) * width as u32).to_le_bytes());
    out.extend((count * bits / 8).to_le_bytes());
    out.extend(bits.to_le_bytes());
    // A chunk the reader must skip.
    out.extend(b"LIST");
    out.extend(3_u32.to_le_bytes());
    out.extend([1, 2, 3, 0]);
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

fn decaying(length: usize, seed: f32) -> Vec<f32> {
    (0..length)
        .map(|i| (i as f32 * seed).sin() * (-(i as f32) / (length as f32 / 5.0)).exp())
        .collect()
}

#[test]
fn wav_files_of_every_format_are_read() {
    let left = decaying(2_000, 0.3);
    let right = decaying(2_000, 0.7);
    for (bits, float) in [(16, false), (24, false), (32, true)] {
        let mono =
            ImpulseResponse::from_wav(&wav(std::slice::from_ref(&left), 44_100, bits, float))
                .unwrap();
        assert_eq!(mono.channel_count(), 1);
        assert_eq!(mono.sample_rate(), 44_100);
        let stereo =
            ImpulseResponse::from_wav(&wav(&[left.clone(), right.clone()], RATE, bits, float))
                .unwrap();
        assert_eq!(stereo.channel_count(), 2, "{bits} bits");
        assert!((stereo.seconds() - 2_000.0 / RATE as f32).abs() < 1e-4);
        // Unit energy, also after resampling.
        let energy = |samples: &[f32]| samples.iter().map(|x| x * x).sum::<f32>();
        assert!((energy(&mono.mono_at_rate(44_100)) - 1.0).abs() < 1e-3);
        assert!((energy(&mono.mono_at_rate(RATE)) - 1.0).abs() < 0.05);
    }
}

#[test]
fn damaged_or_unusable_files_are_errors_not_panics() {
    let good = wav(&[decaying(500, 0.3)], RATE, 16, false);
    assert!(ImpulseResponse::from_wav(&good).is_ok());
    for cut in [0, 4, 12, 20, 30, 44, 50] {
        let _ = ImpulseResponse::from_wav(&good[..cut.min(good.len())]);
    }
    assert!(ImpulseResponse::from_wav(b"not a wav file at all").is_err());
    assert!(ImpulseResponse::from_wav(&wav(&[vec![0.0; 100]], RATE, 16, false)).is_err());
    // Random bytes behind a valid header.
    let mut state = 1_u32;
    for _ in 0..200 {
        let mut bytes = good.clone();
        for byte in bytes.iter_mut().skip(12) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            if state.is_multiple_of(7) {
                *byte = (state >> 8) as u8;
            }
        }
        let _ = ImpulseResponse::from_wav(&bytes);
    }
}

fn settings() -> [BlockSettings; BLOCKS] {
    [BlockSettings::default(); BLOCKS]
}

#[test]
fn a_unit_response_passes_the_signal_one_partition_late() {
    let unit = Arc::new(ImpulseResponse::from_samples(&[1.0], RATE).unwrap());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Impulse(unit));
    let mut knobs = settings();
    knobs[0].impulse = ImpulseKnobs {
        mix: 1.0,
        gain_db: 0.0,
        low_cut: 20.0,
        high_cut: 20_000.0,
    };
    let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
    // About 760 Hz: well inside the cut filters, which barely shift its phase.
    let input: Vec<f32> = (0..2_000).map(|i| (i as f32 * 0.1).sin()).collect();
    let (mut left, mut right) = (vec![0.0; 2_000], vec![0.0; 2_000]);
    chain.process(&input, &mut left, &mut right);
    // The cut filters at their extremes still shift its phase a little (the 20 Hz low
    // cut by about 0.04 rad at 760 Hz).
    for n in 1_000..2_000 {
        assert!((left[n] - input[n - LAG]).abs() < 0.06, "{n}");
        assert_eq!(left[n], right[n], "mono stays mono");
    }
    // Bypassed: the signal passes as it is.
    knobs[0].bypass = true;
    chain.set_settings(&knobs);
    chain.process(&input, &mut left, &mut right);
    assert_eq!(left, input);
}

#[test]
fn cabinet_and_room_delay_both_paths_one_block_and_take_live_gain() {
    let unit = Arc::new(ImpulseResponse::from_samples(&[1.0], RATE).unwrap());
    for kind in [BlockKind::Impulse(unit.clone()), BlockKind::room(unit, 1.0)] {
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(kind);
        let mut knobs = settings();
        let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
        for mix in [0.0, 1.0] {
            knobs[0].impulse.mix = mix;
            knobs[0].room.mix = mix;
            let mut reference = 0.0;
            for db in [0.0, -6.0] {
                knobs[0].impulse.gain_db = db;
                knobs[0].room.gain_db = db;
                chain.reset();
                chain.set_settings(&knobs);
                let mut input = [0.0; LAG + 1];
                input[0] = 1.0;
                let mut left = [0.0; LAG + 1];
                let mut right = left;
                chain.process(&input, &mut left, &mut right);
                assert_eq!(left, right);
                assert_eq!(left[..LAG], [0.0; LAG]);
                assert!(left[LAG] > 0.0);
                if db == 0.0 {
                    reference = left[LAG];
                } else if mix == 1.0 {
                    assert!((left[LAG] / reference - 10.0_f32.powf(db / 20.0)).abs() < 1e-5);
                }
            }
        }
    }
}

#[test]
fn a_room_is_stereo_and_its_tail_rings_on_then_stops() {
    let room = Arc::new(
        ImpulseResponse::from_channels(vec![decaying(24_000, 0.21), decaying(24_000, 0.53)], RATE)
            .unwrap(),
    );
    let mut spec = ChainSpec::default();
    spec.blocks[2] = Some(BlockKind::room(room, 1.0));
    let mut knobs = settings();
    knobs[2].room = RoomKnobs {
        mix: 0.5,
        ..RoomKnobs::default()
    };
    let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
    let mut input = vec![0.0_f32; 4_800];
    input[0] = 1.0;
    let (mut left, mut right) = (vec![0.0; 4_800], vec![0.0; 4_800]);
    chain.process(&input, &mut left, &mut right);
    assert!(
        left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 1e-4),
        "stereo"
    );
    assert!(chain.ringing(), "the room still sounds");
    let silence = vec![0.0_f32; 4_800];
    for _ in 0..200 {
        chain.process(&silence, &mut left, &mut right);
    }
    assert!(!chain.ringing(), "and stops in the end");
    assert!(left.iter().all(|x| x.abs() < 1e-5));
}

#[test]
fn a_longer_room_rings_on_longer() {
    // A room recorded down to about -60 dB in 0.7 s; the same recording at three times its
    // length must still sound where the original has died away.
    let room = Arc::new(
        ImpulseResponse::from_channels(vec![decaying(24_000, 0.21), decaying(24_000, 0.53)], RATE)
            .unwrap(),
    );
    let energy_after = |length: f32| {
        let spec = ChainSpec {
            blocks: [
                None,
                None,
                Some(BlockKind::room(Arc::clone(&room), length)),
                None,
                None,
            ],
        };
        let mut knobs = settings();
        knobs[2].room = RoomKnobs {
            mix: 1.0,
            low_cut: 20.0,
            high_cut: 20_000.0,
            ..RoomKnobs::default()
        };
        let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
        let count = 48_000 * 2;
        let mut input = vec![0.0_f32; count];
        input[0] = 1.0;
        let (mut left, mut right) = (vec![0.0; count], vec![0.0; count]);
        chain.process(&input, &mut left, &mut right);
        // What is left between half a second and a second after the strike.
        left.get(24_000..48_000)
            .unwrap_or_default()
            .iter()
            .map(|x| x * x)
            .sum::<f32>()
    };
    let recorded = energy_after(1.0);
    let longer = energy_after(3.0);
    let shorter = energy_after(0.5);
    assert!(longer > 50.0 * recorded.max(1e-12), "{longer} {recorded}");
    // Half as long dies away sooner than the recording.
    assert!(shorter < recorded);
}

#[test]
fn the_computed_reverb_and_every_block_together_stay_finite() {
    let mut chain = gscore_guitar_chain_all_blocks();
    let input: Vec<f32> = (0..64)
        .map(|i| ((i * 31) % 17) as f32 / 8.5 - 1.0)
        .collect();
    let (mut left, mut right) = ([0.0_f32; 64], [0.0_f32; 64]);
    for _ in 0..2_000 {
        chain.process(&input, &mut left, &mut right);
        assert!(
            left.iter()
                .chain(&right)
                .all(|x| x.is_finite() && x.abs() < 50.0)
        );
    }
    assert!(chain.ringing());
}

/// A chain with a body, the computed reverb and a room.
fn gscore_guitar_chain_all_blocks() -> gscore_guitar::Chain {
    let body = Arc::new(ImpulseResponse::from_samples(&decaying(4_000, 0.4), RATE).unwrap());
    let room = Arc::new(ImpulseResponse::from_samples(&decaying(30_000, 0.17), RATE).unwrap());
    let spec = ChainSpec {
        blocks: [
            Some(BlockKind::Impulse(body)),
            None,
            Some(BlockKind::Reverb),
            Some(BlockKind::room(room, 1.0)),
            None,
        ],
    };
    let mut knobs = settings();
    knobs[2].reverb.mix = 0.4;
    spec.prepare(RATE).instance(&knobs, 0.0)
}

#[test]
fn the_reverbs_high_cut_darkens_only_the_reverb() {
    // Noise into a reverb that is all reverb, with a high cut at 20 kHz and at 1.5 kHz.
    let highs = |high_cut: f32| {
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(BlockKind::Reverb);
        let mut knobs = settings();
        knobs[0].reverb.mix = 1.0;
        knobs[0].reverb.low_cut = 20.0;
        knobs[0].reverb.high_cut = high_cut;
        let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
        let mut state = 7_u32;
        let input: Vec<f32> = (0..48_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32) - 0.5
            })
            .collect();
        let (mut left, mut right) = (vec![0.0; 48_000], vec![0.0; 48_000]);
        chain.process(&input, &mut left, &mut right);
        // The sample-to-sample change: large for bright sound, small for dark.
        let change: f32 = left
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).powi(2))
            .sum();
        let level: f32 = left.iter().map(|x| x * x).sum();
        change / level.max(1e-12)
    };
    assert!(highs(1_500.0) < 0.5 * highs(20_000.0));
}

#[test]
fn a_compressor_flattens_a_chords_crest() {
    // A chord (three partials) through a CA-76 driven hard: the peaks come down against the
    // body, so the crest factor (peak over RMS) falls.
    let crest = |compressed: bool| {
        let mut spec = ChainSpec::default();
        spec.blocks[0] = compressed.then_some(BlockKind::Compressor);
        let mut knobs = settings();
        knobs[0].compressor = CompressorKnobs {
            input_db: 12.0,
            output_db: 0.0,
            attack_ms: 0.02,
            release_ms: 200.0,
            ratio: CompRatio::Twenty,
            mix: 1.0,
            ..CompressorKnobs::default()
        };
        let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
        // A strummed chord: loud when picked, then ringing out.
        let input: Vec<f32> = (0..RATE as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let ring = (-t * 3.0).exp();
                0.4 * ring
                    * ((t * 110.0 * std::f32::consts::TAU).sin()
                        + (t * 165.0 * std::f32::consts::TAU).sin()
                        + (t * 220.0 * std::f32::consts::TAU).sin())
            })
            .collect();
        let (mut left, mut right) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        chain.process(&input, &mut left, &mut right);
        // From a little after the attack to the end of the ring.
        let steady = &left[1_000..];
        let peak = steady.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
        let rms = (steady.iter().map(|x| x * x).sum::<f32>() / steady.len() as f32).sqrt();
        peak / rms.max(1e-12)
    };
    let (dry, wet) = (crest(false), crest(true));
    assert!(wet < 0.6 * dry, "{wet} against {dry}");
}

#[test]
fn the_output_level_scales_the_chain_and_stays_in_range() {
    let spec = ChainSpec::default();
    let settings = [BlockSettings::default(); BLOCKS];
    // +6 dB is about twice the signal; the empty chain is otherwise a passthrough.
    let mut chain = spec.prepare(RATE).instance(&settings, 6.0);
    let frames = 64;
    let mut left = vec![0.1_f32; frames];
    let mut right = vec![0.1_f32; frames];
    chain.process_in_place(&mut left, &mut right, false);
    let last = left.last().copied().unwrap_or(0.0);
    assert!((last - 0.2).abs() < 1e-3, "{last}");
    // A value that is not a number means unity; a huge one is clamped to the range, not
    // applied as it is (the signal would be destroyed).
    for (db, expected) in [(f32::NAN, 0.1), (f32::INFINITY, 0.1), (1_000.0, 0.1)] {
        let mut chain = spec.prepare(RATE).instance(&settings, db);
        let mut left = vec![0.1_f32; frames];
        let mut right = vec![0.1_f32; frames];
        chain.process_in_place(&mut left, &mut right, false);
        let last = left.last().copied().unwrap_or(0.0);
        if db.is_finite() {
            // Clamped to +24 dB: about 15.8 times.
            assert!((last - 0.1 * 15.849).abs() < 0.1, "{db}: {last}");
        } else {
            assert!((last - expected).abs() < 1e-4, "{db}: {last}");
        }
    }
}

/// A Spectrum block passes the sound unchanged, and the chain can capture the signal
/// reaching it for a display: the probe is the input at that place, and the output is
/// what the blocks before it made.
#[test]
fn a_spectrum_block_passes_the_sound_and_captures_its_input() {
    let settings = [BlockSettings::default(); BLOCKS];
    let mut amp_only = ChainSpec {
        blocks: [Some(BlockKind::Amp), None, None, None, None],
    }
    .prepare(RATE)
    .instance(&settings, 0.0);
    let mut with_spectrum = ChainSpec {
        blocks: [
            Some(BlockKind::Amp),
            Some(BlockKind::Spectrum),
            None,
            None,
            None,
        ],
    }
    .prepare(RATE)
    .instance(&settings, 0.0);
    with_spectrum.set_probe(Some(1));
    let mut signal = [0.0_f32; 64];
    let mut right = [0.0_f32; 64];
    for (index, sample) in signal.iter_mut().enumerate() {
        *sample = 0.2 * (index as f32 * 0.3).sin();
        right[index] = -0.1 * (index as f32 * 0.2).cos();
    }
    let mut amp_left = signal;
    let mut amp_right = right;
    let mut spectrum_left = signal;
    let mut spectrum_right = right;
    amp_only.process_stereo(&mut amp_left, &mut amp_right);
    with_spectrum.process_stereo(&mut spectrum_left, &mut spectrum_right);
    // The place changes nothing.
    for ((a, b), (c, d)) in amp_left
        .iter()
        .zip(&spectrum_left)
        .zip(amp_right.iter().zip(&spectrum_right))
    {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
        assert!((c - d).abs() < 1e-6, "{c} != {d}");
    }
    // The probe is what reached the Spectrum block: the amp's output, not the raw signal.
    let (probe_left, probe_right) = with_spectrum.probe().expect("a captured block");
    assert_eq!(probe_left.len(), 64);
    for (probe, amp) in probe_left.iter().zip(&amp_left) {
        assert!((probe - amp).abs() < 1e-6, "{probe} != {amp}");
    }
    for (probe, amp) in probe_right.iter().zip(&amp_right) {
        assert!((probe - amp).abs() < 1e-6, "{probe} != {amp}");
    }
    // A place before the first block captures the input itself.
    with_spectrum.set_probe(Some(0));
    let input_left = signal;
    let input_right = right;
    let mut left = input_left;
    let mut right = input_right;
    with_spectrum.process_stereo(&mut left, &mut right);
    let (probe_left, probe_right) = with_spectrum.probe().expect("the input");
    for ((probe, input), (probe_r, input_r)) in probe_left
        .iter()
        .zip(&input_left)
        .zip(probe_right.iter().zip(&input_right))
    {
        assert!((probe - input).abs() < 1e-6, "{probe} != {input}");
        assert!((probe_r - input_r).abs() < 1e-6, "{probe_r} != {input_r}");
    }
    // Without a probe, the chain captures nothing.
    with_spectrum.set_probe(None);
    with_spectrum.process_stereo(&mut left, &mut right);
    assert!(with_spectrum.probe().is_none());
}

/// Any block's input can be captured for a spectrum display, not only a Spectrum block's:
/// the compressor and the EQ ask for their own place too, and a chain carries the capture
/// buffers whether or not it has a Spectrum block.
#[test]
fn any_blocks_input_can_be_probed_without_a_spectrum_block() {
    let settings = [BlockSettings::default(); BLOCKS];
    let mut chain = ChainSpec {
        blocks: [Some(BlockKind::Amp), Some(BlockKind::Eq), None, None, None],
    }
    .prepare(RATE)
    .instance(&settings, 0.0);
    let mut input_left = [0.0_f32; 64];
    let mut input_right = [0.0_f32; 64];
    for (index, sample) in input_left.iter_mut().enumerate() {
        *sample = 0.2 * (index as f32 * 0.3).sin();
        input_right[index] = -0.1 * (index as f32 * 0.2).cos();
    }
    // What the amp alone makes of the input: the signal reaching the EQ at place 1.
    let mut amp_only = ChainSpec {
        blocks: [Some(BlockKind::Amp), None, None, None, None],
    }
    .prepare(RATE)
    .instance(&settings, 0.0);
    let mut expected_left = input_left;
    let mut expected_right = input_right;
    amp_only.process_stereo(&mut expected_left, &mut expected_right);

    chain.set_probe(Some(1));
    let mut left = input_left;
    let mut right = input_right;
    chain.process_stereo(&mut left, &mut right);
    let (probe_left, probe_right) = chain.probe().expect("the EQ's input");
    assert_eq!(probe_left.len(), 64);
    for (probe, expected) in probe_left.iter().zip(&expected_left) {
        assert!((probe - expected).abs() < 1e-6, "{probe} != {expected}");
    }
    for (probe, expected) in probe_right.iter().zip(&expected_right) {
        assert!((probe - expected).abs() < 1e-6, "{probe} != {expected}");
    }
}

/// The gate, tremolo, phaser and flanger in one chain: their knobs reach them, a phaser or
/// flanger makes a mono signal stereo, and nothing odd comes out, even with the most
/// feedback.
#[test]
fn the_modulation_blocks_run_in_a_chain_with_their_knobs() {
    let spec = ChainSpec {
        blocks: [
            Some(BlockKind::Gate),
            Some(BlockKind::Tremolo),
            Some(BlockKind::Phaser),
            Some(BlockKind::Flanger),
            None,
        ],
    };
    let mut knobs = settings();
    knobs[1].tremolo = TremoloKnobs {
        rate_hz: 4.0,
        depth: 1.0,
    };
    knobs[2].phaser.feedback = gscore_guitar::knob_ranges::PHASER_FEEDBACK.1;
    knobs[3].flanger.feedback = gscore_guitar::knob_ranges::FLANGER_FEEDBACK.1;
    let mut chain = spec.prepare(RATE).instance(&knobs, 0.0);
    let input: Vec<f32> = (0..48_000)
        .map(|i| 0.5 * (std::f32::consts::TAU * 330.0 * i as f32 / RATE as f32).sin())
        .collect();
    let (mut left, mut right) = (vec![0.0; 48_000], vec![0.0; 48_000]);
    chain.process(&input, &mut left, &mut right);
    assert!(
        left.iter()
            .chain(&right)
            .all(|x| x.is_finite() && x.abs() < 20.0)
    );
    assert!(
        left.iter().zip(&right).any(|(l, r)| (l - r).abs() > 0.05),
        "stereo after the phaser and flanger"
    );
    // The full-depth tremolo dips to silence halfway through each quarter-second pulse.
    let around = |at: usize| {
        left[at - 200..at + 200]
            .iter()
            .fold(0.0_f32, |peak, x| peak.max(x.abs()))
    };
    // (The phaser's and flanger's notches take some of the level, so it is compared with
    // the swell.)
    let (dip, swell) = (around(6_000), around(12_000));
    assert!(dip < 0.05 && swell > 4.0 * dip, "dip {dip}, swell {swell}");

    // A gate set high shuts a quiet signal out.
    let mut knobs = settings();
    knobs[0].gate = GateKnobs {
        threshold_db: -10.0,
        release_ms: 5.0,
    };
    let gate_only = ChainSpec {
        blocks: [Some(BlockKind::Gate), None, None, None, None],
    };
    let mut chain = gate_only.prepare(RATE).instance(&knobs, 0.0);
    let quiet: Vec<f32> = input.iter().map(|x| x * 0.01).collect();
    chain.process(&quiet, &mut left, &mut right);
    assert!(left[24_000..].iter().all(|&x| x == 0.0), "gated");
}

#[test]
fn a_wah_after_an_amp_still_follows_the_picking() {
    use gscore_guitar::WahMode;
    // Soft and hard playing through a loud amp, which makes both alike; the wah behind it
    // opens for the hard one only, so that one comes out brighter against the dry amp.
    let brightness = |volume: f32, mode: WahMode| {
        let mut settings = [BlockSettings::default(); BLOCKS];
        settings[0].amp.gain = 1.0;
        settings[1].wah.mode = mode;
        settings[1].wah.position = 0.0;
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(BlockKind::Amp);
        spec.blocks[1] = Some(BlockKind::Wah);
        let mut chain = spec.prepare(48_000).instance(&settings, 0.0);
        let mut out = Vec::new();
        for block in 0..75_usize {
            let input: Vec<f32> = (0..64)
                .map(|i| {
                    let at = (block * 64 + i) as f32 / 48_000.0;
                    volume * (std::f32::consts::TAU * 220.0 * at).sin()
                })
                .collect();
            let (mut left, mut right) = ([0.0_f32; 64], [0.0_f32; 64]);
            chain.process(&input, &mut left, &mut right);
            out.extend(left);
        }
        // The slope of the sound against its size: more highs, more slope.
        let tail = &out[1_200..];
        let slope: f32 = tail
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).powi(2))
            .sum();
        slope / tail.iter().map(|x| x * x).sum::<f32>()
    };
    let opened = |volume| brightness(volume, WahMode::Touch) / brightness(volume, WahMode::Fixed);
    let (soft, hard) = (opened(0.005), opened(0.2));
    assert!(soft < 1.5 && hard > 2.0 * soft, "soft {soft}, hard {hard}");
}
