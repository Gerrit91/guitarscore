#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use super::*;

/// A 16-bit PCM WAV file of `channels` interleaved channels.
fn wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

fn never() -> bool {
    false
}

#[test]
fn a_stereo_wav_decodes_with_its_overview() {
    // One second at 8 kHz: left a ramp up, right the same ramp down.
    let frames = 8_000;
    let samples: Vec<i16> = (0..frames)
        .flat_map(|i| {
            let value = (i * 4) as i16;
            [value, -value]
        })
        .collect();
    let recording = decode_recording_bytes(&wav(8_000, 2, &samples), Some("wav"), &never)
        .expect("a WAV decodes");
    assert_eq!(recording.sample_rate(), 8_000);
    assert_eq!(recording.channels(), 2);
    assert_eq!(recording.frames(), frames);
    assert_eq!(recording.duration_micros(), 1_000_000);
    assert_eq!(recording.damaged(), 0);
    // 16-bit samples come back as they were (within the float round trip).
    for (got, want) in recording.samples().iter().zip(&samples).step_by(97) {
        assert!(got.abs_diff(*want) <= 1, "{got} against {want}");
    }
    let peaks = recording.peaks();
    assert_eq!(peaks.len(), frames.div_ceil(PEAK_FRAMES));
    let (low, high) = peaks[3];
    assert!(low <= -(3 * PEAK_FRAMES as i16 * 4) + 1 && high >= 3 * PEAK_FRAMES as i16 * 4 - 1);
    assert!(low >= -(4 * PEAK_FRAMES as i16 * 4) && high <= 4 * PEAK_FRAMES as i16 * 4);
}

#[test]
fn mono_stays_mono_and_surround_keeps_the_front_and_centre() {
    let mono =
        decode_recording_bytes(&wav(22_050, 1, &[1000; 100]), None, &never).expect("mono decodes");
    assert_eq!((mono.channels(), mono.frames()), (1, 100));

    // 5.1 in WAV order: L R C LFE Ls Rs. The LFE and surrounds are left out.
    let frame = [1000_i16, -1000, 2000, 30_000, 30_000, 30_000];
    let samples: Vec<i16> = frame.iter().copied().cycle().take(6 * 50).collect();
    let surround =
        decode_recording_bytes(&wav(48_000, 6, &samples), None, &never).expect("5.1 decodes");
    assert_eq!((surround.channels(), surround.frames()), (2, 50));
    let left = surround.samples()[0];
    let right = surround.samples()[1];
    assert!(left.abs_diff(2000) <= 2, "left {left}");
    assert!(right.abs_diff(0) <= 2, "right {right}");
}

#[test]
fn an_ogg_vorbis_file_decodes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/audio/sine-a4.ogg");
    let recording = decode_recording(&path, &never).expect("the Ogg file decodes");
    assert!(recording.frames() > 0);
    let loudest = recording
        .peaks()
        .iter()
        .map(|&(low, high)| high.max(low.saturating_neg()))
        .max()
        .unwrap();
    assert!(loudest > 1000, "a sine is heard: {loudest}");
}

#[test]
fn broken_input_is_an_error_not_a_panic() {
    let good = wav(8_000, 2, &[500; 2_000]);
    for broken in [
        Vec::new(),
        b"RIFF....WAVE".to_vec(),
        vec![0xFF; 4096],
        good[..30].to_vec(),
        good.iter()
            .enumerate()
            .map(|(i, b)| if i % 7 == 3 { !b } else { *b })
            .collect(),
    ] {
        // A damaged data part may still decode (as noise); a damaged header must not panic.
        let _ = decode_recording_bytes(&broken, Some("wav"), &never);
    }
    let error = decode_recording_bytes(b"not audio at all", None, &never).unwrap_err();
    assert!(
        matches!(
            error,
            RecordingError::Unsupported(_) | RecordingError::Malformed(_)
        ),
        "{error:?}"
    );
    assert!(!error.to_string().is_empty());
    let missing = decode_recording(Path::new("/no/such/recording.wav"), &never).unwrap_err();
    assert!(matches!(missing, RecordingError::Io(_)), "{missing:?}");
}

#[test]
fn limits_and_cancelling_stop_decoding() {
    // Two minutes at 8 kHz mono against a one-minute limit.
    let long = wav(8_000, 1, &vec![0; 8_000 * 120]);
    let decoder = Decoder::from_bytes(&long, Some("wav"), &DecodeOptions::default()).unwrap();
    let error = decode_all(decoder, &never, 60).unwrap_err();
    assert!(matches!(error, RecordingError::TooLarge(_)), "{error:?}");

    let error = decode_recording_bytes(&long, None, &|| true).unwrap_err();
    assert_eq!(error, RecordingError::Cancelled);

    assert!(check_size(MAX_RECORDING_BYTES).is_ok());
    assert!(matches!(
        check_size(MAX_RECORDING_BYTES + 1),
        Err(RecordingError::TooLarge(_))
    ));
}

#[test]
fn samples_are_clipped_and_nan_is_silence() {
    assert_eq!(quantize(2.0), 32767);
    assert_eq!(quantize(-2.0), -32767);
    assert_eq!(quantize(f32::NAN), 0);
    assert_eq!(quantize(f32::INFINITY), 32767);
    assert_eq!(quantize(0.5), 16384);
}

/// The browser's decoder hands over planar channels: they become the same 16-bit
/// recording and overview a decoded file does, a centre channel mixed in, the limits held.
#[test]
fn channels_from_the_browser_make_a_recording() {
    let left: Vec<f32> = (0..2_000).map(|i| (i as f32 / 2_000.0) - 0.5).collect();
    let right: Vec<f32> = left.iter().map(|x| -x).collect();
    let recording = recording_from_channels(48_000, &[left.clone(), right]).unwrap();
    assert_eq!(recording.channels(), 2);
    assert_eq!(recording.frames(), 2_000);
    assert_eq!(recording.sample_rate(), 48_000);
    assert_eq!(recording.peaks().len(), 2_000_usize.div_ceil(PEAK_FRAMES));
    assert_eq!(recording.samples()[0], quantize(-0.5));
    assert_eq!(recording.samples()[1], quantize(0.5));
    assert!(recording.clip().is_some());

    let mono = recording_from_channels(44_100, &[left]).unwrap();
    assert_eq!(mono.channels(), 1);
    assert!(matches!(
        recording_from_channels(0, &[vec![0.0]]),
        Err(RecordingError::Unsupported(_))
    ));
    assert!(matches!(
        recording_from_channels(48_000, &[]),
        Err(RecordingError::Malformed(_))
    ));
}
