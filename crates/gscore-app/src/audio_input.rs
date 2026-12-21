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
    /// Fraction of the maximum monitor gain, from silence to 1.
    pub monitor_level: f32,
    /// Tuner reference frequency for A4 in Hz.
    pub reference_a: f32,
}

impl Default for AudioInputSettings {
    fn default() -> Self {
        Self {
            device: None,
            name: None,
            channel: 0,
            sample_rate: None,
            buffer_frames: None,
            monitor_level: 1.0,
            reference_a: 440.0,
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
        if !(0.0..=1.0).contains(&self.monitor_level) {
            self.monitor_level = Self::default().monitor_level;
        }
        if !(415.0..=466.0).contains(&self.reference_a) {
            self.reference_a = Self::default().reference_a;
        }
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
    fn unsafe_preferences_reset() {
        let mut settings = AudioInputSettings {
            device: Some(" ".into()),
            name: Some("Old interface".into()),
            channel: u16::MAX,
            sample_rate: Some(u32::MAX),
            buffer_frames: Some(0),
            monitor_level: f32::NAN,
            reference_a: f32::INFINITY,
        };
        settings.sanitize();
        assert_eq!(settings, AudioInputSettings::default());
    }
}
