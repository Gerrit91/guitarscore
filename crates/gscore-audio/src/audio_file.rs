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
/// [`crate::write_wav_part_with`]. `watch` is told how far it is and may stop it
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
            // Lossy streams may pad their last frame (MP3 has no place to say).
            assert!(
                frames >= info.frames && frames <= info.frames + 4096,
                "{format:?}: {frames} against {}",
                info.frames
            );
            let loudest = decoded.channels[0]
                .iter()
                .fold(0.0_f32, |most, sample| most.max(sample.abs()));
            assert!(loudest > 0.01, "{format:?}: the note is heard ({loudest})");
        }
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
