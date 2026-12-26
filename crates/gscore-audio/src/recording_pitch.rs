//! The transposition of a recording played along with: a phase vocoder (craft-audio-dsp's
//! pitch shifter) behind the recording's voice. It hands its sound back a frame late, so
//! the voice reads the recording that much ahead ([`RecordingPitch::latency`]).

use craft_audio_dsp::AudioEffect;
use craft_audio_dsp::effects::PitchShifter;

/// How far a recording can be transposed either way, in semitones.
pub const MAX_RECORDING_PITCH: f32 = 12.0;

/// The shifter and how far it shifts.
pub(crate) struct RecordingPitch {
    shifter: PitchShifter,
    semitones: f32,
}

impl std::fmt::Debug for RecordingPitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingPitch")
            .field("semitones", &self.semitones)
            .finish_non_exhaustive()
    }
}

impl RecordingPitch {
    /// Allocates all it needs.
    pub(crate) fn new(sample_rate: u32) -> Self {
        RecordingPitch {
            shifter: PitchShifter::new(sample_rate as f32, 2),
            semitones: 0.0,
        }
    }

    /// Whether it shifts at all; without, the recording is not run through it.
    pub(crate) fn active(&self) -> bool {
        self.semitones != 0.0
    }

    /// How far to shift, in semitones (parts of one too). It glides there while it runs.
    /// Returns whether it was switched on or off.
    pub(crate) fn set(&mut self, semitones: f32) -> bool {
        let before = self.active();
        self.semitones = if semitones.is_finite() && semitones.abs() > 1e-3 {
            semitones.clamp(-MAX_RECORDING_PITCH, MAX_RECORDING_PITCH)
        } else {
            0.0
        };
        let _ = self.shifter.set_param("semitones", self.semitones);
        before != self.active()
    }

    /// How many frames late the sound comes back; 0 while it does not shift.
    pub(crate) fn latency(&self) -> usize {
        if self.active() {
            self.shifter.latency()
        } else {
            0
        }
    }

    /// Forgets what it heard (a jump in the recording).
    pub(crate) fn reset(&mut self) {
        self.shifter.reset();
    }

    /// Shifts the block in place. No allocation.
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.shifter.process(&mut [left, right]);
    }
}
