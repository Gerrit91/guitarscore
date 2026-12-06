//! A recording to play along with (M27), decoded by `craft-audio` (WAV, AIFF, FLAC, MP3,
//! Ogg Vorbis, Opus, AAC/M4A, ALAC, ...).
//!
//! Decoding streams block by block and keeps at most two channels as 16-bit samples, so a
//! long song stays affordable in memory: about 10 MB a minute at 44.1 kHz. Every limit is
//! checked while decoding, before the memory is spent: the file's size, its length, its
//! sample rate. A waveform overview (a minimum and maximum per [`PEAK_FRAMES`] frames) is
//! made on the way for the sync strip. Decoding runs on a worker thread, never on the UI or
//! the audio thread; `cancel` stops it early (another file was picked).
//!
//! The browser decodes with its own decoder (`decodeAudioData`) and hands the channels to
//! [`recording_from_channels`]; only the file decoding here is native.

#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use craft_audio::{AudioError, DecodeOptions, Decoder};

/// The file extensions offered when picking a recording.
#[cfg(not(target_arch = "wasm32"))]
pub const RECORDING_EXTENSIONS: &[&str] = craft_audio::DECODE_EXTENSIONS;
/// The file extensions offered when picking a recording in the browser (what browsers
/// decode; Safari plays no Ogg Vorbis before 17).
#[cfg(target_arch = "wasm32")]
pub const RECORDING_EXTENSIONS: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "oga", "opus", "webm",
];
/// Largest recording file read.
pub const MAX_RECORDING_BYTES: u64 = 1 << 30;
/// Longest recording kept: 30 minutes.
pub const MAX_RECORDING_SECONDS: u64 = 30 * 60;
/// Highest sample rate accepted.
pub const MAX_RECORDING_RATE: u32 = 192_000;
/// Frames per waveform-overview entry.
pub const PEAK_FRAMES: usize = 512;

/// Why a recording cannot be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingError {
    /// The file's format or codec is not one that can be decoded.
    Unsupported(String),
    /// The file is damaged or not audio.
    Malformed(String),
    /// The file is longer, larger or faster than the limits.
    TooLarge(String),
    /// The file could not be read.
    Io(String),
    /// Decoding was given up because another file was picked.
    Cancelled,
}

impl std::fmt::Display for RecordingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordingError::Unsupported(why) => write!(
                f,
                "This recording's format cannot be played ({why}). Convert it to WAV, FLAC, \
                 MP3, Ogg or M4A."
            ),
            RecordingError::Malformed(why) => {
                write!(f, "The recording is damaged or not audio ({why}).")
            }
            RecordingError::TooLarge(why) => write!(f, "The recording is too large: {why}."),
            RecordingError::Io(why) => write!(f, "The recording could not be read: {why}."),
            RecordingError::Cancelled => f.write_str("Reading the recording was cancelled."),
        }
    }
}

impl std::error::Error for RecordingError {}

#[cfg(not(target_arch = "wasm32"))]
impl From<AudioError> for RecordingError {
    fn from(error: AudioError) -> Self {
        match error {
            AudioError::Unsupported(why) => RecordingError::Unsupported(why),
            AudioError::Malformed(why) | AudioError::Encode(why) => RecordingError::Malformed(why),
            AudioError::TooLarge(why) => RecordingError::TooLarge(why),
            AudioError::Io(error) => RecordingError::Io(error.to_string()),
            // The enum is non-exhaustive: a newer error kind reads as damage.
            other => RecordingError::Malformed(other.to_string()),
        }
    }
}

/// A decoded recording: one or two channels of 16-bit samples, interleaved.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    sample_rate: u32,
    channels: usize,
    samples: Arc<[i16]>,
    peaks: Arc<[(i16, i16)]>,
    damaged: u64,
}

impl Recording {
    /// The recording's sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// 1 (mono) or 2 (stereo).
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Its length in frames.
    pub fn frames(&self) -> usize {
        self.samples.len().checked_div(self.channels).unwrap_or(0)
    }

    /// Its length in microseconds.
    pub fn duration_micros(&self) -> u64 {
        let frames = u64::try_from(self.frames()).unwrap_or(u64::MAX);
        frames
            .saturating_mul(1_000_000)
            .checked_div(u64::from(self.sample_rate))
            .unwrap_or(0)
    }

    /// The samples, interleaved when stereo, full scale ±32767.
    pub fn samples(&self) -> &Arc<[i16]> {
        &self.samples
    }

    /// The waveform overview: the lowest and highest sample of each [`PEAK_FRAMES`] frames
    /// (both channels together).
    pub fn peaks(&self) -> &[(i16, i16)] {
        &self.peaks
    }

    /// Packets the decoder found damaged and replaced by silence.
    pub fn damaged(&self) -> u64 {
        self.damaged
    }

    /// The samples as a clip for the synth engine (shares them, copies nothing).
    pub fn clip(&self) -> Option<crate::Clip> {
        crate::Clip::new(self.sample_rate, self.channels, Arc::clone(&self.samples))
    }
}

/// A recording of channels already decoded (planar, full scale ±1, WAV channel order) at
/// `sample_rate`: the browser's decoder hands them over this way. The same limits as a
/// decoded file.
pub fn recording_from_channels(
    sample_rate: u32,
    planar: &[Vec<f32>],
) -> Result<Recording, RecordingError> {
    if sample_rate == 0 || sample_rate > MAX_RECORDING_RATE {
        return Err(RecordingError::Unsupported(format!(
            "a sample rate of {sample_rate} Hz"
        )));
    }
    let channels = match planar.len() {
        0 => return Err(RecordingError::Malformed("no audio channels".to_owned())),
        1 => 1,
        _ => 2,
    };
    let frames = planar.iter().map(Vec::len).min().unwrap_or(0);
    let max_frames = MAX_RECORDING_SECONDS.saturating_mul(u64::from(sample_rate));
    if u64::try_from(frames).unwrap_or(u64::MAX) > max_frames {
        return Err(RecordingError::TooLarge(format!(
            "longer than {} minutes",
            MAX_RECORDING_SECONDS / 60
        )));
    }
    let mut collector = Collector::new(channels, frames.saturating_mul(channels));
    collector.add(planar);
    Ok(collector.finish(sample_rate, 0))
}

/// Decodes the recording at `path`. `cancel` is asked between blocks.
#[cfg(not(target_arch = "wasm32"))]
pub fn decode_recording(
    path: &Path,
    cancel: &dyn Fn() -> bool,
) -> Result<Recording, RecordingError> {
    let file = std::fs::File::open(path).map_err(|error| RecordingError::Io(error.to_string()))?;
    let bytes = file
        .metadata()
        .map_err(|error| RecordingError::Io(error.to_string()))?
        .len();
    check_size(bytes)?;
    let extension = path.extension().and_then(|extension| extension.to_str());
    let decoder = Decoder::open(file, extension, &DecodeOptions::default())?;
    decode_all(decoder, cancel, MAX_RECORDING_SECONDS)
}

/// Decodes a recording held in memory (a GP8 file's backing track); `extension` is a hint
/// of its format.
#[cfg(not(target_arch = "wasm32"))]
pub fn decode_recording_bytes(
    bytes: &[u8],
    extension: Option<&str>,
    cancel: &dyn Fn() -> bool,
) -> Result<Recording, RecordingError> {
    check_size(u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
    let decoder = Decoder::from_bytes(bytes, extension, &DecodeOptions::default())?;
    decode_all(decoder, cancel, MAX_RECORDING_SECONDS)
}

/// Whether a file of `bytes` is small enough to read as a recording.
pub fn check_size(bytes: u64) -> Result<(), RecordingError> {
    if bytes > MAX_RECORDING_BYTES {
        return Err(RecordingError::TooLarge(format!(
            "{} MB (at most {} MB)",
            bytes / 1_000_000,
            MAX_RECORDING_BYTES / 1_000_000
        )));
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn decode_all(
    mut decoder: Decoder<'_>,
    cancel: &dyn Fn() -> bool,
    max_seconds: u64,
) -> Result<Recording, RecordingError> {
    let info = decoder.info().clone();
    let sample_rate = info.sample_rate;
    if sample_rate == 0 || sample_rate > MAX_RECORDING_RATE {
        return Err(RecordingError::Unsupported(format!(
            "a sample rate of {sample_rate} Hz"
        )));
    }
    let channels = match info.channels {
        0 => return Err(RecordingError::Malformed("no audio channels".to_owned())),
        1 => 1,
        _ => 2,
    };
    let max_frames = max_seconds.saturating_mul(u64::from(sample_rate));
    let too_long = || RecordingError::TooLarge(format!("longer than {} minutes", max_seconds / 60));
    if decoder.length_known() && info.frames > max_frames {
        return Err(too_long());
    }
    let capacity = if decoder.length_known() {
        usize::try_from(info.frames.saturating_mul(channels as u64)).unwrap_or(0)
    } else {
        0
    };
    let mut collector = Collector::new(channels, capacity);
    while let Some(block) = decoder.next_block()? {
        if cancel() {
            return Err(RecordingError::Cancelled);
        }
        collector.add(&block.channels);
        if collector.frames > max_frames {
            return Err(too_long());
        }
    }
    let damaged = decoder.info().damaged;
    Ok(collector.finish(sample_rate, damaged))
}

/// Gathers decoded blocks as 16-bit samples and their waveform overview.
struct Collector {
    channels: usize,
    samples: Vec<i16>,
    peaks: Vec<(i16, i16)>,
    /// The overview entry being gathered and how many frames it has.
    low: i16,
    high: i16,
    in_peak: usize,
    frames: u64,
}

impl Collector {
    fn new(channels: usize, capacity: usize) -> Self {
        Collector {
            channels,
            samples: Vec::with_capacity(capacity),
            peaks: Vec::with_capacity(capacity / channels.max(1) / PEAK_FRAMES + 1),
            low: 0,
            high: 0,
            in_peak: 0,
            frames: 0,
        }
    }

    /// Adds one block (planar, WAV channel order): the first two channels are kept, a
    /// centre channel is mixed into both at -6 dB, the others (LFE, surrounds) are left out.
    fn add(&mut self, planar: &[Vec<f32>]) {
        let frames = planar.iter().map(Vec::len).min().unwrap_or(0);
        let centre = planar.get(2);
        for frame in 0..frames {
            let at = |channel: usize| {
                planar
                    .get(channel)
                    .and_then(|samples| samples.get(frame))
                    .copied()
                    .unwrap_or(0.0)
            };
            let middle = centre.map_or(0.0, |_| at(2) * 0.5);
            let left = quantize(at(0) + middle);
            self.samples.push(left);
            let (low, high) = if self.channels == 2 {
                let right = quantize(at(1) + middle);
                self.samples.push(right);
                (left.min(right), left.max(right))
            } else {
                (left, left)
            };
            self.peak(low, high);
        }
        self.frames = self
            .frames
            .saturating_add(u64::try_from(frames).unwrap_or(u64::MAX));
    }

    fn peak(&mut self, low: i16, high: i16) {
        if self.in_peak == 0 {
            self.low = low;
            self.high = high;
        } else {
            self.low = self.low.min(low);
            self.high = self.high.max(high);
        }
        self.in_peak += 1;
        if self.in_peak == PEAK_FRAMES {
            self.peaks.push((self.low, self.high));
            self.in_peak = 0;
        }
    }

    fn finish(mut self, sample_rate: u32, damaged: u64) -> Recording {
        if self.in_peak > 0 {
            self.peaks.push((self.low, self.high));
        }
        Recording {
            sample_rate,
            channels: self.channels,
            samples: self.samples.into(),
            peaks: self.peaks.into(),
            damaged,
        }
    }
}

/// A sample at full scale ±1 as 16 bits; out-of-range and non-finite values are clipped
/// (NaN to silence).
fn quantize(sample: f32) -> i16 {
    if sample.is_nan() {
        return 0;
    }
    let scaled = (sample.clamp(-1.0, 1.0) * 32767.0).round();
    // In range after the clamp.
    scaled as i16
}

#[cfg(test)]
#[path = "recording_tests.rs"]
mod tests;
