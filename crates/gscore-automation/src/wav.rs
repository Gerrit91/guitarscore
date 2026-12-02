//! Cutting a rendered WAV file down to the bars the caller asked to hear.
//!
//! The app renders audio offline through the same engine and settings it plays with
//! (`gscore_audio::write_wav_with` writes the whole song), because the audio thread has no
//! capture tap and adding one would put a lock-free ring buffer in the callback. The
//! control channel then keeps the time span of the requested bars, with a little tail for
//! the notes to ring out, so an agent hears exactly those bars. The WAV is parsed here
//! rather than by a codec crate: it is PCM the app itself wrote, and the parser is a
//! header walk with every offset checked.

/// A 16-bit PCM WAV's layout, as far as this module needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    channels: u16,
    sample_rate: u32,
    data_offset: usize,
    data_len: usize,
}

/// The layout and samples of `wav` between `start_seconds` and `end_seconds` (plus
/// `tail_seconds`), as a complete new WAV file.
///
/// `end_seconds` of `None` runs to the end of the file. A start past the end, or an end at
/// or before the start, is an error rather than an empty file.
pub fn slice_16bit_pcm(
    wav: &[u8],
    start_seconds: f64,
    end_seconds: Option<f64>,
    tail_seconds: f64,
) -> Result<Vec<u8>, String> {
    if !start_seconds.is_finite() || start_seconds < 0.0 {
        return Err("the start time is not a valid number of seconds".to_owned());
    }
    if !tail_seconds.is_finite() || tail_seconds < 0.0 {
        return Err("the tail time is not a valid number of seconds".to_owned());
    }
    let layout = parse(wav)?;
    let rate = f64::from(layout.sample_rate.max(1));
    let frame_size = usize::from(layout.channels).saturating_mul(2);
    if frame_size == 0 {
        return Err("the WAV has no channels".to_owned());
    }
    let frames = layout.data_len.checked_div(frame_size).unwrap_or(0);

    let start_frame = seconds_to_frame(start_seconds, rate, frames);
    let end_frame = match end_seconds {
        Some(end) => {
            if !end.is_finite() || end < 0.0 {
                return Err("the end time is not a valid number of seconds".to_owned());
            }
            seconds_to_frame(end, rate, frames).max(start_frame)
        }
        None => frames,
    };
    let end_frame = if let Some(tail) = tail_samples(tail_seconds, rate) {
        end_frame.saturating_add(tail).min(frames)
    } else {
        end_frame
    };
    if end_frame <= start_frame {
        return Err(format!(
            "the requested span ({start_seconds:.3} s to {:.3} s) is empty",
            end_seconds.unwrap_or(start_seconds)
        ));
    }

    let from = layout
        .data_offset
        .saturating_add(start_frame.saturating_mul(frame_size));
    let to = layout
        .data_offset
        .saturating_add(end_frame.saturating_mul(frame_size));
    let samples = wav
        .get(from..to)
        .ok_or_else(|| "the WAV's sample data ends early".to_owned())?;
    Ok(build(layout.channels, layout.sample_rate, samples))
}

/// The sample index of `seconds`, clamped to the file.
fn seconds_to_frame(seconds: f64, rate: f64, frames: usize) -> usize {
    let frame = (seconds * rate).round();
    if !frame.is_finite() || frame <= 0.0 {
        return 0;
    }
    // The cast cannot be a float-to-int trap: the value is finite and positive, and the
    // clamp happens after it.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frame = frame as u64;
    usize::try_from(frame).unwrap_or(usize::MAX).min(frames)
}

/// How many samples `tail_seconds` is, or `None` if it rounds to nothing.
fn tail_samples(tail_seconds: f64, rate: f64) -> Option<usize> {
    let samples = (tail_seconds * rate).round();
    if !samples.is_finite() || samples < 1.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let samples = samples as u64;
    usize::try_from(samples).ok()
}

/// Walks the RIFF chunks and checks that this is 16-bit PCM.
fn parse(wav: &[u8]) -> Result<Layout, String> {
    if wav.get(0..4) != Some(&b"RIFF"[..]) || wav.get(8..12) != Some(&b"WAVE"[..]) {
        return Err("the file is not a RIFF/WAVE file".to_owned());
    }
    let mut at = 12_usize;
    let mut channels = None;
    let mut sample_rate = None;
    let mut bits = None;
    let mut format = None;
    let mut data = None;
    while at.saturating_add(8) <= wav.len() {
        let id = wav.get(at..at.saturating_add(4)).unwrap_or_default();
        let length = read_u32(wav, at.saturating_add(4))?;
        let length = usize::try_from(length).map_err(|_| "a chunk is too large".to_owned())?;
        let body = at.saturating_add(8);
        let end = body.checked_add(length);
        if id == b"fmt " {
            if length < 16 {
                return Err("the fmt chunk is too short".to_owned());
            }
            let body_end = end.ok_or_else(|| "a chunk is too large".to_owned())?;
            let fmt = wav
                .get(body..body_end.min(wav.len()))
                .ok_or_else(|| "the fmt chunk ends early".to_owned())?;
            format = Some(read_u16(fmt, 0)?);
            channels = Some(read_u16(fmt, 2)?);
            sample_rate = Some(read_u32(fmt, 4)?);
            bits = Some(read_u16(fmt, 14)?);
        } else if id == b"data" {
            let wanted = length.min(wav.len().saturating_sub(body));
            data = Some((body, wanted));
        }
        // Chunks are word-aligned: an odd length is followed by one pad byte.
        let step = length.saturating_add(length & 1).saturating_add(8);
        at = at.saturating_add(step);
    }
    if format != Some(1) {
        return Err("the WAV is not 16-bit PCM audio".to_owned());
    }
    if bits != Some(16) {
        return Err("the WAV is not 16-bit PCM audio".to_owned());
    }
    let channels = channels
        .filter(|&value| (1..=2).contains(&value))
        .ok_or_else(|| "the WAV has an unsupported number of channels".to_owned())?;
    let sample_rate = sample_rate
        .filter(|&value| value > 0)
        .ok_or_else(|| "the WAV has no sample rate".to_owned())?;
    let (data_offset, data_len) = data.ok_or_else(|| "the WAV has no data chunk".to_owned())?;
    Ok(Layout {
        channels,
        sample_rate,
        data_offset,
        data_len,
    })
}

/// A canonical 16-bit PCM WAV header with `samples` as its data.
fn build(channels: u16, sample_rate: u32, samples: &[u8]) -> Vec<u8> {
    let data_len = u32::try_from(samples.len()).unwrap_or(u32::MAX);
    let block_align = channels.saturating_mul(2);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));
    let mut out = Vec::with_capacity(44_usize.saturating_add(samples.len()));
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&data_len.saturating_add(36).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(
        samples
            .get(..samples.len().min(data_len as usize))
            .unwrap_or_default(),
    );
    out
}

fn read_u16(bytes: &[u8], at: usize) -> Result<u16, String> {
    let value: [u8; 2] = bytes
        .get(at..at.saturating_add(2))
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| "a WAV field ends early".to_owned())?;
    Ok(u16::from_le_bytes(value))
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let value: [u8; 4] = bytes
        .get(at..at.saturating_add(4))
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| "a WAV field ends early".to_owned())?;
    Ok(u32::from_le_bytes(value))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )]

    use super::*;

    /// A WAV of `frames` frames, every frame a rising sample so a cut can be checked.
    fn ramp(frames: usize, channels: u16, rate: u32) -> Vec<u8> {
        let mut samples = Vec::with_capacity(frames * usize::from(channels) * 2);
        for frame in 0..frames {
            let value = i16::try_from(frame % 3000).unwrap_or(0);
            for _ in 0..channels {
                samples.extend_from_slice(&value.to_le_bytes());
            }
        }
        build(channels, rate, &samples)
    }

    fn data_of(wav: &[u8]) -> &[u8] {
        let layout = parse(wav).unwrap();
        &wav[layout.data_offset..layout.data_offset + layout.data_len]
    }

    #[test]
    fn a_span_keeps_the_right_frames_and_fixes_the_header() {
        let wav = ramp(1000, 2, 1000);
        // 0.1 s to 0.2 s at 1000 Hz is frames 100 to 200.
        let cut = slice_16bit_pcm(&wav, 0.1, Some(0.2), 0.0).unwrap();
        let layout = parse(&cut).unwrap();
        assert_eq!(layout.channels, 2);
        assert_eq!(layout.sample_rate, 1000);
        assert_eq!(data_of(&cut).len(), 100 * 4);
        assert_eq!(
            u32::from_le_bytes(cut[40..44].try_into().unwrap()) as usize,
            100 * 4
        );
        // The first kept frame is frame 100.
        assert_eq!(data_of(&cut)[0..4], data_of(&wav)[400..404]);
    }

    #[test]
    fn the_tail_extends_past_the_end_without_passing_the_file() {
        let wav = ramp(1000, 1, 1000);
        let cut = slice_16bit_pcm(&wav, 0.9, Some(0.95), 0.2).unwrap();
        // 0.9 s to 0.95 s is 50 frames, the 0.2 s tail is 200, clamped at 1000.
        assert_eq!(data_of(&cut).len(), 100 * 2);
        let cut = slice_16bit_pcm(&wav, 0.1, Some(0.1), 0.01).unwrap();
        assert_eq!(data_of(&cut).len(), 10 * 2);
    }

    #[test]
    fn an_empty_span_is_an_error() {
        let wav = ramp(1000, 1, 1000);
        assert!(slice_16bit_pcm(&wav, 0.5, Some(0.5), 0.0).is_err());
        assert!(slice_16bit_pcm(&wav, 2.0, Some(3.0), 0.0).is_err());
        assert!(slice_16bit_pcm(&wav, -1.0, Some(1.0), 0.0).is_err());
        assert!(slice_16bit_pcm(&wav, f64::NAN, None, 0.0).is_err());
        assert!(slice_16bit_pcm(&wav, 0.0, Some(f64::INFINITY), 0.0).is_err());
        assert!(slice_16bit_pcm(&wav, 0.0, None, f64::NAN).is_err());
    }

    #[test]
    fn a_damaged_or_foreign_file_is_refused() {
        assert!(slice_16bit_pcm(b"", 0.0, None, 0.0).is_err());
        assert!(slice_16bit_pcm(b"RIFF\0\0\0\0WAVE", 0.0, None, 0.0).is_err());
        let mut stereo = ramp(10, 2, 8000);
        // 24-bit audio (or a truncated fmt) is refused, not misread.
        let mut at = 12;
        while at + 8 <= stereo.len() {
            if &stereo[at..at + 4] == b"fmt " {
                stereo[at + 8 + 14] = 24;
                stereo[at + 8 + 15] = 0;
                break;
            }
            let length = u32::from_le_bytes(stereo[at + 4..at + 8].try_into().unwrap()) as usize;
            at += 8 + length + (length & 1);
        }
        assert!(slice_16bit_pcm(&stereo, 0.0, None, 0.0).is_err());
    }

    #[test]
    fn a_data_chunk_that_claims_more_than_it_has_is_clipped() {
        let mut wav = ramp(100, 1, 1000);
        let at = 40;
        wav[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        let cut = slice_16bit_pcm(&wav, 0.0, None, 0.0).unwrap();
        assert_eq!(data_of(&cut).len(), 200);
    }
}
