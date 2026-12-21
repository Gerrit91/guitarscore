//! Local capture preferences. No saved setting grants permission to start a stream.

use gscore_audio::capture::{self, MAX_CHANNELS, MAX_FRAMES};
use serde::{Deserialize, Serialize};

/// Input preferences for the tuner and the monitor, independent of the song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioInputSettings {
    /// Host-qualified device ID. No selection means no device.
    pub device: Option<String>,
    /// Last known name to display if the device disappears.
    pub name: Option<String>,
    /// One-based channel, or zero to mix all channels.
    pub channel: u16,
    /// Requested Hz. Prefer the output rate when omitted.
    pub sample_rate: Option<u32>,
    /// Requested frames per callback. None uses the backend's automatic size.
    pub buffer_frames: Option<u32>,
    /// Requested frames per monitor output callback. None uses the backend default.
    pub monitor_buffer_frames: Option<u32>,
    /// Linear gain after the monitored chain, 0 to 4 (1 is unity).
    pub monitor_level: f32,
    /// Tuner reference frequency for A4 in Hz.
    pub reference_a: f32,
    /// Gain before the monitored track's chain, in dB (−24 to +24).
    pub trim_db: f32,
    /// Ask once per session before monitoring starts (feedback, loud speakers).
    pub warn_feedback: bool,
}

impl Default for AudioInputSettings {
    fn default() -> Self {
        Self {
            device: None,
            name: None,
            channel: 0,
            sample_rate: None,
            buffer_frames: None,
            monitor_buffer_frames: None,
            monitor_level: 1.0,
            reference_a: 440.0,
            trim_db: 0.0,
            warn_feedback: true,
        }
    }
}

impl AudioInputSettings {
    pub(crate) fn sanitize(&mut self) {
        let valid = |s: &String| !s.trim().is_empty() && s.len() <= 4096 && !s.contains('\0');
        self.device = self.device.take().filter(valid);
        self.name = self
            .name
            .take()
            .filter(|s| self.device.is_some() && valid(s));
        if self.channel > MAX_CHANNELS {
            self.channel = 0;
        }
        self.sample_rate = self
            .sample_rate
            .filter(|r| gscore_audio::SAMPLE_RATES.contains(r));
        self.buffer_frames = self.buffer_frames.filter(|n| (1..=MAX_FRAMES).contains(n));
        self.monitor_buffer_frames = self
            .monitor_buffer_frames
            .filter(|n| (32..=MAX_FRAMES).contains(n) && n.is_power_of_two());
        if !(0.0..=4.0).contains(&self.monitor_level) {
            self.monitor_level = Self::default().monitor_level;
        }
        if !(415.0..=466.0).contains(&self.reference_a) {
            self.reference_a = Self::default().reference_a;
        }
        if !(-24.0..=24.0).contains(&self.trim_db) {
            self.trim_db = Self::default().trim_db;
        }
    }

    /// Whether `other` opens the same stream: device, channel, rate, buffer and reference
    /// A. The monitor's trim and level, and the warning, are changed while it runs.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn same_stream(&self, other: &Self) -> bool {
        self.device == other.device
            && self.channel == other.channel
            && self.sample_rate == other.sample_rate
            && self.buffer_frames == other.buffer_frames
            && self.reference_a == other.reference_a
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn listen(
        &self,
        output_rate: Option<u32>,
    ) -> Result<gscore_audio::tuner_input::Listener, String> {
        use gscore_audio::tuner_input::{Listener, Request};
        Listener::start(Request {
            device: self.device.clone().ok_or("Choose an audio input first.")?,
            channel: self.channel,
            rate: self.sample_rate,
            output_rate,
            frames: self.buffer_frames,
            reference: self.reference_a,
        })
    }

    /// Prepare a buffer for the actual channel count, without opening any device.
    pub fn prepare_capture(
        &self,
        channels: u16,
    ) -> Result<(capture::Capture, capture::CaptureReader), gscore_play::PlayError> {
        capture::prepare(channels, self.channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_level_and_warning_do_not_reopen_the_stream() {
        let open = AudioInputSettings {
            device: Some("alsa:x".into()),
            ..AudioInputSettings::default()
        };
        let mut changed = AudioInputSettings {
            trim_db: 6.0,
            monitor_level: 0.3,
            monitor_buffer_frames: Some(128),
            warn_feedback: false,
            ..open.clone()
        };
        assert!(open.same_stream(&changed));
        changed.channel = 2;
        assert!(!open.same_stream(&changed));
    }

    #[test]
    fn unsafe_preferences_reset() {
        let mut settings = AudioInputSettings {
            device: Some(" ".into()),
            name: Some("Old interface".into()),
            channel: u16::MAX,
            sample_rate: Some(u32::MAX),
            buffer_frames: Some(0),
            monitor_buffer_frames: Some(u32::MAX),
            monitor_level: f32::NAN,
            reference_a: f32::INFINITY,
            trim_db: f32::NAN,
            warn_feedback: true,
        };
        settings.sanitize();
        assert_eq!(settings, AudioInputSettings::default());
    }
}
