//! What a live input reports, on the desktop (`tuner_input`, a cpal stream) and in a
//! browser (`Microphone`, `getUserMedia`): the newest analysis, or why it stopped.

use crate::pitch_detector::Reading;

/// Most recent analysis of the mono input.
#[derive(Debug, Clone, Copy)]
pub struct Meter {
    /// Stream sample rate in Hz.
    pub rate: u32,
    /// Peak amplitude, 0 to 1.
    pub peak: f32,
    /// Detected pitch, absent for silence or unclear input.
    pub reading: Option<Reading>,
    /// Blocks overwritten since opening the device.
    pub dropped: usize,
}

/// Why a tuner session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// One line for the user.
    pub message: String,
    /// The device went away, stopped sending or is busy: opening the same input
    /// again may succeed. Permission, settings and format problems are not lost.
    pub lost: bool,
}

impl Stopped {
    pub(crate) fn lost(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: true,
        }
    }

    pub(crate) fn fatal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: false,
        }
    }
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for Stopped {
    fn from(message: String) -> Self {
        Self::fatal(message)
    }
}

impl From<&str> for Stopped {
    fn from(message: &str) -> Self {
        Self::fatal(message)
    }
}
