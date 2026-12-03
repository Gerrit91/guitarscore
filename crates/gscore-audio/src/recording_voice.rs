//! The recording played along with (M27), as one more voice of the synth engine.
//!
//! The voice does not keep time of its own: every block it is told where the piece is
//! (the scheduler's piece time, which is the recording's time once the sequence is
//! synchronized to it) and how fast it plays. Between those looks it plays on at that
//! speed; when it is further off than [`RESYNC_MICROS`] (a seek, a loop, a start) it jumps
//! there and fades in. Practice speed keeps the pitch: two grains of twice
//! [`GRAIN_SECONDS`] read the recording at its own rate, the newer one started a
//! grain-half later where the piece has got to, crossfaded with triangular windows
//! (overlap-add). The newer grain may start up to [`SEARCH_SECONDS`] off, where its
//! waveform best matches what the older one goes on to play (WSOLA), so the two do not
//! cancel in the crossfade. At speed 1 both read the same samples, so the recording comes
//! out as it is.
//!
//! Rendering never allocates, locks or frees: a clip handed over is an `Arc` whose last
//! reference the engine hands back to be dropped elsewhere.

use std::sync::Arc;

/// How far the voice may drift from the piece before it jumps (a seek, not rounding).
const RESYNC_MICROS: u64 = 40_000;
/// Length of a grain-half (a hop) of the time stretch.
const GRAIN_SECONDS: f64 = 0.03;
/// Fade in after a jump and out at a stop.
const FADE_SECONDS: f64 = 0.005;
/// How far a new grain may move from where the piece is to line up with the old one.
const SEARCH_SECONDS: f64 = 0.010;
/// Every how many frames the line-up is compared (enough for the waveform's shape).
const SEARCH_STEP: usize = 4;

/// Decoded audio the engine can play: one or two channels of 16-bit samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    sample_rate: u32,
    channels: usize,
    samples: Arc<[i16]>,
}

impl Clip {
    /// A clip of `samples` (interleaved when `channels` is 2) at `sample_rate`; `None` for
    /// another channel count, a rate of 0 or a sample count that is not whole frames.
    pub fn new(sample_rate: u32, channels: usize, samples: Arc<[i16]>) -> Option<Self> {
        (sample_rate > 0 && matches!(channels, 1 | 2) && samples.len().is_multiple_of(channels))
            .then_some(Clip {
                sample_rate,
                channels,
                samples,
            })
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// 1 or 2.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Length in frames.
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    /// The samples, interleaved when stereo.
    pub fn samples(&self) -> &Arc<[i16]> {
        &self.samples
    }

    /// Left and right at fractional `frame` (linear interpolation; silence outside).
    fn frame_at(&self, frame: f64) -> (f32, f32) {
        if frame.is_nan() || frame < 0.0 {
            return (0.0, 0.0);
        }
        let index = frame.floor();
        let fraction = (frame - index) as f32;
        // Positive and finite here; past the end is silence below.
        let index = index as usize;
        let (l0, r0) = self.sample(index);
        let (l1, r1) = self.sample(index.saturating_add(1));
        (l0 + (l1 - l0) * fraction, r0 + (r1 - r0) * fraction)
    }

    fn sample(&self, frame: usize) -> (f32, f32) {
        const SCALE: f32 = 1.0 / 32768.0;
        let at = |index: usize| {
            self.samples
                .get(index)
                .map_or(0.0, |&sample| f32::from(sample) * SCALE)
        };
        if self.channels == 2 {
            let base = frame.saturating_mul(2);
            (at(base), at(base.saturating_add(1)))
        } else {
            let mono = at(frame);
            (mono, mono)
        }
    }
}

/// Plays a [`Clip`] where the piece is, at the piece's speed, with its pitch kept.
#[derive(Debug)]
pub(crate) struct RecordingVoice {
    clip: Option<Arc<Clip>>,
    /// Output frames a second.
    out_rate: f64,
    /// Clip frames per output frame at speed 1.
    ratio: f64,
    /// The level asked for (0 when muted) and the level now (it glides there).
    gain: f32,
    level: f32,
    /// How far into the piece the clip starts, in microseconds (a pickup bar before it).
    lead_micros: u64,
    /// Where the piece is in the clip, in clip frames, as the voice keeps it.
    nominal: f64,
    /// Clip frame where the newer and the older grain started.
    newer: f64,
    older: f64,
    /// Output frames since the newer grain started (0 to `hop`).
    phase: usize,
    /// Output frames in a grain-half.
    hop: usize,
    /// Clip frames a new grain may move (at the clip's rate; set with the clip).
    search: usize,
    /// Whether the voice plays (it has been placed since the last stop).
    playing: bool,
    /// The fade's gain now, and its step per frame (positive in, negative out).
    fade: f32,
    fade_step: f32,
}

impl RecordingVoice {
    pub(crate) fn new(sample_rate: u32) -> Self {
        let out_rate = f64::from(sample_rate.max(1));
        RecordingVoice {
            clip: None,
            out_rate,
            ratio: 1.0,
            gain: 1.0,
            level: 1.0,
            lead_micros: 0,
            nominal: 0.0,
            newer: 0.0,
            older: 0.0,
            phase: 0,
            hop: ((GRAIN_SECONDS * out_rate) as usize).max(1),
            search: 0,
            playing: false,
            fade: 0.0,
            fade_step: (1.0 / (FADE_SECONDS * out_rate)) as f32,
        }
    }

    /// Plays `clip` from now on (`None`: nothing); returns the one it replaces, to be
    /// freed off the audio thread.
    pub(crate) fn set_clip(&mut self, clip: Option<Arc<Clip>>) -> Option<Arc<Clip>> {
        self.ratio = clip
            .as_ref()
            .map_or(1.0, |clip| f64::from(clip.sample_rate) / self.out_rate);
        self.search = clip.as_ref().map_or(0, |clip| {
            (SEARCH_SECONDS * f64::from(clip.sample_rate)) as usize
        });
        self.playing = false;
        std::mem::replace(&mut self.clip, clip)
    }

    /// How far into the piece the clip starts: before that the voice is silent.
    pub(crate) fn set_lead(&mut self, micros: u64) {
        self.lead_micros = micros;
    }

    /// The recording's level, 0 to 1 (0: muted).
    pub(crate) fn set_gain(&mut self, gain: f32) {
        self.gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Whether a clip is set.
    pub(crate) fn has_clip(&self) -> bool {
        self.clip.is_some()
    }

    /// Adds the next `left.len()` frames into `left` and `right`. `piece_micros` is where
    /// the piece is at the block's start (`None`: it does not play) and `speed` how fast.
    pub(crate) fn render(
        &mut self,
        piece_micros: Option<u64>,
        speed: f32,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let Some(clip) = self.clip.as_deref() else {
            return;
        };
        let clip_rate = f64::from(clip.sample_rate);
        match piece_micros {
            Some(micros) => {
                // Before the clip's start this is negative: silence until it comes.
                let wanted = (micros as f64 - self.lead_micros as f64) * clip_rate / 1_000_000.0;
                let allowed = RESYNC_MICROS as f64 * clip_rate / 1_000_000.0;
                if !self.playing || (self.nominal - wanted).abs() > allowed {
                    // The older grain as if it had started a hop earlier at speed 1: both
                    // read the same samples until the next hop.
                    self.nominal = wanted;
                    self.newer = wanted;
                    self.older = wanted - self.hop as f64 * self.ratio;
                    self.phase = 0;
                    self.fade = 0.0;
                    self.fade_step = self.fade_step.abs();
                    self.playing = true;
                }
            }
            None => {
                if !self.playing {
                    return;
                }
                // Fade out where it is, then rest.
                self.fade_step = -self.fade_step.abs();
            }
        }
        let speed = if speed.is_finite() {
            f64::from(speed.clamp(0.1, 4.0))
        } else {
            1.0
        };
        let advance = self.ratio * speed;
        let hop = self.hop;
        let hop_f = hop as f32;
        let level_step = 1.0 / (0.02 * self.out_rate as f32);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.fade = (self.fade + self.fade_step).clamp(0.0, 1.0);
            if self.fade_step < 0.0 && self.fade <= 0.0 {
                self.playing = false;
                return;
            }
            self.level += (self.gain - self.level).clamp(-level_step, level_step);
            let into = self.phase as f32 / hop_f;
            let newer_at = self.newer + self.phase as f64 * self.ratio;
            let older_at = self.older + (self.phase + hop) as f64 * self.ratio;
            let (nl, nr) = clip.frame_at(newer_at);
            let (ol, or) = clip.frame_at(older_at);
            let gain = self.level * self.fade;
            *l += (nl * into + ol * (1.0 - into)) * gain;
            *r += (nr * into + or * (1.0 - into)) * gain;
            self.nominal += advance;
            self.phase += 1;
            if self.phase >= hop {
                self.phase = 0;
                // What the grain playing now goes on to read, and where the piece is.
                let going_on = self.newer + hop as f64 * self.ratio;
                self.older = self.newer;
                // At speed 1 the grain continues exactly: nothing to line up.
                self.newer = if (advance - self.ratio).abs() < 1e-9 {
                    self.nominal
                } else {
                    best_start(clip, self.nominal, going_on, self.ratio, hop, self.search)
                };
            }
        }
    }
}

/// Where near `wanted` (within `search` clip frames) a grain best continues the waveform
/// that starts at `going_on`, compared over a hop (normalized cross-correlation, every
/// [`SEARCH_STEP`]th frame and offset). `wanted` itself wins a tie, so a grain that
/// continues exactly (speed 1) stays where it is.
fn best_start(
    clip: &Clip,
    wanted: f64,
    going_on: f64,
    ratio: f64,
    hop: usize,
    search: usize,
) -> f64 {
    let mono = |frame: f64| {
        let (l, r) = clip.frame_at(frame);
        (l + r) * 0.5
    };
    let score = |start: f64| {
        let mut product = 0.0_f32;
        let mut energy = 0.0_f32;
        for k in (0..hop).step_by(SEARCH_STEP) {
            let at = k as f64 * ratio;
            let candidate = mono(start + at);
            product += candidate * mono(going_on + at);
            energy += candidate * candidate;
        }
        if energy > 1e-12 {
            product / energy.sqrt()
        } else {
            0.0
        }
    };
    let mut best = wanted;
    let mut best_score = score(wanted);
    let reach = search as f64;
    let mut offset = -(search as isize);
    while offset <= search as isize {
        let start = wanted + offset as f64;
        if offset != 0 && (start - wanted).abs() <= reach {
            let candidate = score(start);
            if candidate > best_score {
                best = start;
                best_score = candidate;
            }
        }
        offset += SEARCH_STEP as isize;
    }
    best
}

#[cfg(test)]
#[path = "recording_voice_tests.rs"]
mod tests;
