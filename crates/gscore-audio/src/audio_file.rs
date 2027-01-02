//! Audio export in other formats than WAV: FLAC, MP3, Ogg Vorbis and M4A (AAC), encoded by
//! `craft-audio`. WAV keeps its own streaming writer (`wav.rs`); the others are rendered
//! into memory first (about 21 MB a minute) and encoded as a whole, as craft-audio's Ogg
//! Vorbis encoder needs.
//!
//! The formats themselves are known in the browser build too (its menu lists them as not
//! available); writing them is native only.

#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;

#[cfg(not(target_arch = "wasm32"))]
use craft_audio::{AudioBuffer, BitDepth, EncodeFormat, EncodeOptions};
#[cfg(not(target_arch = "wasm32"))]
use gscore_play::{PlayError, Sequence};

#[cfg(not(target_arch = "wasm32"))]
use crate::loudness::RenderChoices;
#[cfg(not(target_arch = "wasm32"))]
use crate::synth::SoundBank;
#[cfg(not(target_arch = "wasm32"))]
use crate::wav::{
    Cores, RenderStep, StemPart, Watch, WavInfo, render_part_with, write_wav_watched,
};

/// Bit rate of the lossy formats: transparent for a mix, about 1.9 MB a minute.
#[cfg(not(target_arch = "wasm32"))]
const LOSSY_BITRATE: u32 = 256_000;

/// A format the song can be exported as audio in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioFileFormat {
    /// 16-bit PCM WAV.
    Wav,
    /// FLAC, lossless, 24-bit.
    Flac,
    /// MP3 at 256 kbit/s.
    Mp3,
    /// Ogg Vorbis at about 256 kbit/s.
    Ogg,
    /// AAC-LC in an M4A file at 256 kbit/s.
    M4a,
}

impl AudioFileFormat {
    /// Every format, in the order a menu lists them.
    pub const ALL: [AudioFileFormat; 5] = [
        AudioFileFormat::Wav,
        AudioFileFormat::Flac,
        AudioFileFormat::Mp3,
        AudioFileFormat::Ogg,
        AudioFileFormat::M4a,
    ];

    /// The file name extension, lower case, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            AudioFileFormat::Wav => "wav",
            AudioFileFormat::Flac => "flac",
            AudioFileFormat::Mp3 => "mp3",
            AudioFileFormat::Ogg => "ogg",
            AudioFileFormat::M4a => "m4a",
        }
    }

    /// What a file dialog's filter calls it.
    pub fn label(self) -> &'static str {
        match self {
            AudioFileFormat::Wav => "WAV audio",
            AudioFileFormat::Flac => "FLAC audio (lossless)",
            AudioFileFormat::Mp3 => "MP3 audio",
            AudioFileFormat::Ogg => "Ogg Vorbis audio",
            AudioFileFormat::M4a => "M4A audio (AAC)",
        }
    }

    /// The format a file name's extension names (case ignored), if it is one of these.
    pub fn from_extension(extension: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.extension().eq_ignore_ascii_case(extension))
    }

    /// The sample rate a file of this format is rendered at when `wanted` is asked for: the
    /// lossy formats take only the common rates, 48 kHz above 44.1 kHz.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sample_rate(self, wanted: u32) -> u32 {
        match self.encoder().and_then(EncodeFormat::sample_rates) {
            Some(rates) if !rates.contains(&wanted) => {
                if wanted > 44_100 && rates.contains(&48_000) {
                    48_000
                } else {
                    44_100
                }
            }
            _ => wanted,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn encoder(self) -> Option<EncodeFormat> {
        match self {
            AudioFileFormat::Wav => None,
            AudioFileFormat::Flac => Some(EncodeFormat::Flac),
            AudioFileFormat::Mp3 => Some(EncodeFormat::Mp3),
            AudioFileFormat::Ogg => Some(EncodeFormat::Ogg),
            AudioFileFormat::M4a => Some(EncodeFormat::Aac),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn options(self, encoder: EncodeFormat) -> EncodeOptions {
        let options = EncodeOptions::new(encoder);
        match self {
            AudioFileFormat::Flac => options.with_bit_depth(BitDepth::Int24),
            _ => options.with_bitrate(LOSSY_BITRATE),
        }
    }
}

/// Renders `sequence` with `choices` and writes it to `writer` in `format`, at `sample_rate`
/// (moved to one the format takes, see [`AudioFileFormat::sample_rate`]). `part` is as for
/// [`crate::write_wav_with`]. `watch` is told how far it is and may stop it
/// ([`PlayError::Cancelled`]; what was written so far is then no whole file).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub fn write_audio_file(
    format: AudioFileFormat,
    mut writer: impl Write,
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &RenderChoices<'_>,
    part: StemPart,
    watch: Watch<'_>,
) -> Result<WavInfo, PlayError> {
    let sample_rate = format.sample_rate(sample_rate);
    let Some(encoder) = format.encoder() else {
        return write_wav_watched(
            &mut writer,
            sequence,
            bank,
            sample_rate,
            choices,
            part,
            crate::WavFormat::default(),
            watch,
        );
    };
    let mut buffer = AudioBuffer {
        sample_rate,
        channels: vec![Vec::new(), Vec::new()],
    };
    let mut keep = |l: f32, r: f32| {
        let [left, right] = buffer.channels.as_mut_slice() else {
            return Err(PlayError::Device(
                "the audio buffer is not stereo".to_owned(),
            ));
        };
        left.push(finite(l));
        right.push(finite(r));
        Ok(())
    };
    let frames = render_part_with(
        sequence,
        bank,
        sample_rate,
        choices,
        part,
        Cores::Spare,
        watch,
        &mut keep,
    )?;
    if watch(RenderStep::Encoding).is_break() {
        return Err(PlayError::Cancelled);
    }
    let bad = |error: String| {
        PlayError::Device(format!(
            "cannot write the {} file: {error}",
            format.extension().to_uppercase()
        ))
    };
    let bytes = craft_audio::encode(&buffer, &format.options(encoder))
        .map_err(|error| bad(error.to_string()))?;
    let bytes = match format {
        AudioFileFormat::Mp3 => with_info_frame(bytes, frames),
        _ => bytes,
    };
    // Encoding cannot be interrupted: a cancel meanwhile counts now.
    if watch(RenderStep::Encoding).is_break() {
        return Err(PlayError::Cancelled);
    }
    writer
        .write_all(&bytes)
        .and_then(|()| writer.flush())
        .map_err(|error| bad(error.to_string()))?;
    Ok(WavInfo {
        sample_rate,
        frames,
    })
}

/// The bitrate a recording is saved in a song at: a little above the recordings in Guitar
/// Pro's own example songs (about 150 kbit/s Ogg Vorbis).
#[cfg(not(target_arch = "wasm32"))]
const SAVED_RECORDING_BITRATE: u32 = 192_000;

/// The recording in `bytes` (a file of `extension`) as Ogg Vorbis in stereo at most, when it
/// is of a kind that is stored in full (WAV, AIFF, FLAC); `None` for one compressed already,
/// which would only lose by it. Ogg starts where the recording does, so sync points stay
/// right.
#[cfg(not(target_arch = "wasm32"))]
pub fn compressed_recording(bytes: &[u8], extension: &str) -> Option<Result<Vec<u8>, String>> {
    let full = ["wav", "wave", "aiff", "aif", "aifc", "flac"];
    if !full.iter().any(|kind| kind.eq_ignore_ascii_case(extension)) {
        return None;
    }
    let compress = || {
        let (_, mut buffer) = craft_audio::decode(bytes, Some(extension))?;
        buffer.channels.truncate(2);
        for sample in buffer.channels.iter_mut().flatten() {
            *sample = finite(*sample);
        }
        let options = EncodeOptions::new(EncodeFormat::Ogg).with_bitrate(SAVED_RECORDING_BITRATE);
        craft_audio::encode(&buffer, &options)
    };
    Some(compress().map_err(|error| error.to_string()))
}

/// An MP3 `stream` of `samples` samples with the frame in front that says where its sound
/// begins and ends (the "Info" frame with LAME's tag, which players and DAWs read). MP3
/// encoding shifts the sound by [`craft_audio::mp3::DELAY`]: without the tag a file starts
/// 24 ms late. A stream it cannot read is left as it is.
#[cfg(not(target_arch = "wasm32"))]
fn with_info_frame(stream: Vec<u8>, samples: u64) -> Vec<u8> {
    /// A decoder's own part of the delay, which the tag leaves out.
    const DECODER_DELAY: u64 = 529;
    let info = || {
        let &[sync, version, rate, mode] = stream.first_chunk::<4>()?;
        // Without the bit for a frame one byte longer.
        let mut frame = vec![sync, version, rate & !0b10, mode];
        let header = craft_audio::mpa::parse_header(&frame).ok()?;
        // MPEG-1, or the lower sample rates with half the frame.
        let (side_info, frame_samples) = match version & 0b1000 {
            0 => (17, 576),
            _ => (32, 1152),
        };
        let delay = u64::from(craft_audio::mp3::DELAY);
        let count = samples.saturating_add(delay).div_ceil(frame_samples);
        let delay = delay.saturating_sub(DECODER_DELAY);
        let padding = count
            .saturating_mul(frame_samples)
            .saturating_sub(delay)
            .saturating_sub(samples)
            .min(0xFFF);
        let bytes = stream.len().saturating_add(header.frame_bytes);
        frame.resize(frame.len().saturating_add(side_info), 0);
        frame.extend(b"Info");
        // It has the frames, the bytes, a table to seek by and a quality.
        frame.extend(0b1111_u32.to_be_bytes());
        frame.extend(u32::try_from(count).ok()?.to_be_bytes());
        frame.extend(u32::try_from(bytes).ok()?.to_be_bytes());
        // Every frame is as long: a hundredth of the time is a hundredth of the bytes.
        frame.extend((0..100_u16).filter_map(|percent| u8::try_from(percent * 256 / 100).ok()));
        frame.extend(0_u32.to_be_bytes());
        frame.extend(b"LAME     ");
        frame.extend([0; 12]);
        // Twelve bits each.
        let both = u32::try_from((delay << 12) | padding).ok()?;
        frame.extend(both.to_be_bytes().into_iter().skip(1));
        frame.extend([0; 10]);
        frame.extend(crc16(&frame).to_be_bytes());
        (frame.len() <= header.frame_bytes).then(|| {
            frame.resize(header.frame_bytes, 0);
            frame
        })
    };
    match info() {
        Some(mut frame) => {
            frame.extend(stream);
            frame
        }
        None => stream,
    }
}

/// The checksum LAME's tag ends with (CRC-16/ARC).
#[cfg(not(target_arch = "wasm32"))]
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 == 1 { 0xA001 } else { 0 }
        })
    })
}

/// A sample inside full scale; NaN and infinities are silence (an encoder must not see them).
#[cfg(not(target_arch = "wasm32"))]
fn finite(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing::sine_soundfont;
    use crate::wav::BusChoices;

    fn render(format: AudioFileFormat, rate: u32) -> (Vec<u8>, WavInfo) {
        use gscore_model::testing::{self, TestNote};
        let bytes = sine_soundfont("Sine");
        let bank = SoundBank::from_bytes(&bytes).unwrap();
        let song = testing::song_with_notes(&[(4, &[TestNote::new(1, 5)]), (4, &[])]).unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        let buses = BusChoices::default();
        let choices = RenderChoices {
            models: &[],
            track_models: &[],
            chains: &[],
            trims: &[],
            rooms: &[],
            kits: &[],
            parts: &[],
            buses: &buses,
        };
        let mut out = Vec::new();
        let info = write_audio_file(
            format,
            &mut out,
            &sequence,
            &bank,
            rate,
            &choices,
            StemPart::Tracks,
            &mut |_| std::ops::ControlFlow::Continue(()),
        )
        .unwrap();
        (out, info)
    }

    #[test]
    fn every_format_writes_a_file_that_decodes_to_the_song() {
        for format in AudioFileFormat::ALL {
            let (bytes, info) = render(format, 44_100);
            assert_eq!(info.sample_rate, 44_100, "{format:?}");
            let (decoded_info, decoded) =
                craft_audio::decode(&bytes, Some(format.extension())).unwrap();
            assert_eq!(decoded_info.sample_rate, 44_100, "{format:?}");
            assert_eq!(decoded.channels.len(), 2, "{format:?}");
            let frames = decoded.frames() as u64;
            assert_eq!(frames, info.frames, "{format:?}");
            let loudest = decoded.channels[0]
                .iter()
                .fold(0.0_f32, |most, sample| most.max(sample.abs()));
            assert!(loudest > 0.01, "{format:?}: the note is heard ({loudest})");
        }
    }

    /// Next to others in a DAW, a file of any format starts when its sound does.
    #[test]
    fn no_format_shifts_the_sound() {
        for rate in [44_100, 48_000] {
            let mut tone = vec![0.0_f32; 60_000];
            for (i, sample) in tone.iter_mut().skip(20_000).take(600).enumerate() {
                *sample = 0.6 * (i as f32 * 0.25).sin() * (1.0 - i as f32 / 600.0);
            }
            let buffer = AudioBuffer {
                sample_rate: rate,
                channels: vec![tone.clone(), tone.clone()],
            };
            for format in AudioFileFormat::ALL {
                let Some(encoder) = format.encoder() else {
                    continue;
                };
                let mut bytes = craft_audio::encode(&buffer, &format.options(encoder)).unwrap();
                if format == AudioFileFormat::Mp3 {
                    bytes = with_info_frame(bytes, tone.len() as u64);
                }
                let (_, decoded) = craft_audio::decode(&bytes, Some(format.extension())).unwrap();
                let heard = &decoded.channels[0];
                assert_eq!(heard.len(), tone.len(), "{format:?} at {rate}");
                let alike = |late: usize| -> f32 {
                    let heard = heard.iter().skip(18_000 + late);
                    heard.zip(&tone[20_000..20_600]).map(|(a, b)| a * b).sum()
                };
                let best = (0..4_000).max_by(|a, b| alike(*a).total_cmp(&alike(*b)));
                assert_eq!(best, Some(2_000), "{format:?} at {rate}");
            }
        }
    }

    /// A recording saved in a song is small, as long as before, and the same every time.
    #[test]
    fn a_recording_stored_in_full_is_compressed() {
        let tone: Vec<f32> = (0..96_000).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        let buffer = AudioBuffer {
            sample_rate: 96_000,
            channels: vec![tone.clone(), tone],
        };
        let full = craft_audio::encode(&buffer, &EncodeOptions::new(EncodeFormat::Flac)).unwrap();
        let small = compressed_recording(&full, "FLAC").unwrap().unwrap();
        assert!(small.len() < 60_000, "{}", small.len());
        let (info, heard) = craft_audio::decode(&small, Some("ogg")).unwrap();
        assert_eq!((info.sample_rate, heard.frames()), (96_000, 96_000));
        assert!(compressed_recording(&full, "flac").unwrap().unwrap() == small);
        for extension in ["wav", "aiff", "flac"] {
            let broken = compressed_recording(b"no audio", extension).unwrap();
            assert!(broken.is_err(), "{extension}");
        }
        assert!(compressed_recording(b"any", "mp3").is_none());
    }

    #[test]
    fn the_lossy_formats_take_a_rate_they_can_carry() {
        assert_eq!(AudioFileFormat::Mp3.sample_rate(96_000), 48_000);
        assert_eq!(AudioFileFormat::M4a.sample_rate(44_100), 44_100);
        assert_eq!(AudioFileFormat::Mp3.sample_rate(22_000), 44_100);
        assert_eq!(AudioFileFormat::Flac.sample_rate(96_000), 96_000);
        assert_eq!(AudioFileFormat::Wav.sample_rate(16_000), 16_000);
        let (_, info) = render(AudioFileFormat::Mp3, 96_000);
        assert_eq!(info.sample_rate, 48_000);
    }

    #[test]
    fn extensions_name_their_formats() {
        for format in AudioFileFormat::ALL {
            assert_eq!(
                AudioFileFormat::from_extension(&format.extension().to_uppercase()),
                Some(format)
            );
        }
        assert_eq!(AudioFileFormat::from_extension("aiff"), None);
    }
}
