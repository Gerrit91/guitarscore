//! Pitch bends for bends and slides: the shape over one note and the MIDI messages that
//! play it.
//!
//! A note that bends or slides borrows a free MIDI channel (AGENTS.md section 5, decision
//! 10), so the bend does not move the rest of the chord or track. The borrowed channel gets
//! a pitch bend range through RPN 0,0 before the note starts ([`BEND_RANGE_SEMITONES`], or
//! wider for a slide that needs it); without that, the range would depend on the
//! synthesizer's default.

use crate::curve::Curve;
use crate::event::{Channel, MidiEvent, PITCH_BEND_CENTER, controller};
use crate::tempo::PPQ;

/// Pitch bend range set on a borrowed channel with RPN 0,0, in semitones. Guitar Pro's own
/// MIDI export sets six semitones, so the same bend sounds the same in both.
pub(crate) const BEND_RANGE_SEMITONES: u8 = 6;
/// The widest range a slide may set, in semitones: two octaves, which General MIDI synths
/// such as FluidSynth accept. Wider slides are clamped.
const MAX_RANGE_SEMITONES: u8 = 24;
/// Quarter tones in a semitone.
const QUARTER_TONES_PER_SEMITONE: i32 = 2;
/// How far an "out" slide moves when no target note is known: a whole step.
const OUT_SLIDE_QUARTER_TONES: i32 = 4;
/// The longest a slide to the next note (or out of its note) takes: a 32nd note. It comes
/// at the end of the note, which is heard at its own pitch first, and arrives on the next
/// note's beat (spread over the whole note, a fast lick's slide was one smear with neither
/// end heard, 2026-11-28).
const SLIDE_RAMP_TICKS: u64 = PPQ as u64 / 8;
/// How many messages approximate a pitch ramp.
const RAMP_STEPS: u64 = 16;

/// How a note's pitch moves while it sounds: a bend or slide from one offset to another
/// (in quarter tones) over a ramp, then held until the note ends, with the note's drawn bend
/// curve, its beat's whammy curve and a vibrato on top. [`PitchShape::cents_at`] reads it
/// at any moment; the MIDI path turns it into pitch bend messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PitchShape {
    pub(crate) start: i32,
    pub(crate) target: i32,
    pub(crate) ramp: u64,
    /// How long the start is held before the ramp begins (ticks).
    pub(crate) hold: u64,
    /// A vibrato on top of the movement, if any.
    pub(crate) vibrato: Option<Wave>,
    /// The note's bend curve and its beat's whammy curve, added on top, and the note's
    /// length they are spread over (ticks).
    pub(crate) bend: Option<Curve>,
    pub(crate) whammy: Option<Curve>,
    pub(crate) length: u64,
    /// How much of the movement is over when the note starts, in ticks: of a note struck
    /// again for its rest.
    pub(crate) over: u64,
}

/// A vibrato: how far the pitch swings either way (cents), how long one swing takes and
/// how long the note lasts (ticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Wave {
    pub(crate) depth_cents: u16,
    pub(crate) period: u64,
    pub(crate) length: u64,
    /// When it shakes, in ticks after the note's start: `from` up to `until` (a vibrato
    /// on a tied note shakes from where that note starts; the whole note otherwise).
    pub(crate) from: u64,
    pub(crate) until: u64,
}

/// How long a vibrato takes to reach its depth once a bend has arrived, in periods.
const VIBRATO_SWELL: f64 = 0.5;
/// Messages per vibrato period.
const WAVE_STEPS: u64 = 12;
/// Messages over a note for a bend or whammy curve.
const CURVE_STEPS: u64 = 48;

impl PitchShape {
    /// A bend up to `quarter_tones` that reaches its target within `ramp_limit` ticks.
    pub(crate) fn up(quarter_tones: i16, length: u64, ramp_limit: u64) -> Self {
        PitchShape {
            start: 0,
            target: i32::from(quarter_tones),
            ramp: ramp_ticks(length, ramp_limit),
            hold: 0,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// A bend that starts at `quarter_tones` and releases back to the unbent pitch.
    pub(crate) fn release(quarter_tones: i16, length: u64) -> Self {
        PitchShape {
            start: i32::from(quarter_tones),
            target: 0,
            ramp: ramp_ticks(length, length),
            hold: 0,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// A slide from this note's pitch to a note `delta_semitones` away: held, then sliding
    /// over the end of the note (see [`SLIDE_RAMP_TICKS`]).
    pub(crate) fn slide_to(delta_semitones: i32, length: u64) -> Self {
        let (hold, ramp) = slide_at_end(length);
        PitchShape {
            start: 0,
            target: delta_semitones.saturating_mul(QUARTER_TONES_PER_SEMITONE),
            ramp,
            hold,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// A slide in from a note `delta_semitones` away.
    pub(crate) fn slide_in(delta_semitones: i32, length: u64, ramp_limit: u64) -> Self {
        PitchShape {
            start: delta_semitones.saturating_mul(QUARTER_TONES_PER_SEMITONE),
            target: 0,
            ramp: ramp_ticks(length, ramp_limit),
            hold: 0,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// A slide out with no target note, up or down by a whole step, over the end of the
    /// note (the note is heard first).
    pub(crate) fn slide_out(up: bool, length: u64) -> Self {
        let (hold, ramp) = slide_at_end(length);
        PitchShape {
            start: 0,
            target: if up {
                OUT_SLIDE_QUARTER_TONES
            } else {
                OUT_SLIDE_QUARTER_TONES.saturating_neg()
            },
            ramp,
            hold,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// No movement: the note's own pitch (a base for a vibrato).
    pub(crate) fn steady() -> Self {
        PitchShape {
            start: 0,
            target: 0,
            ramp: 0,
            hold: 0,
            vibrato: None,
            bend: None,
            whammy: None,
            length: 0,
            over: 0,
        }
    }

    /// This shape with the note's bend `curve` and its beat's `whammy` curve on top, over
    /// `length` ticks.
    pub(crate) fn with_curves(
        self,
        bend: Option<Curve>,
        whammy: Option<Curve>,
        length: u64,
    ) -> Self {
        PitchShape {
            bend: bend.or(self.bend),
            whammy: whammy.or(self.whammy),
            length,
            ..self
        }
    }

    /// Whether the shape has no ramp of its own (it only carries curves or a vibrato).
    pub(crate) fn is_steady(&self) -> bool {
        self.start == 0 && self.target == 0
    }

    /// Whether a finger slides up the string: to a higher note, out upwards or in from a
    /// lower one (a bend and its release move the pitch without sliding).
    pub fn slides_up(&self) -> bool {
        self.target > self.start && (self.hold > 0 || self.start < 0)
    }

    /// This shape with `wave` on top.
    pub(crate) fn with_vibrato(self, wave: Wave) -> Self {
        PitchShape {
            vibrato: Some(wave),
            ..self
        }
    }

    /// The bend range this shape needs, in semitones: [`BEND_RANGE_SEMITONES`], or more for
    /// a wide slide (at most [`MAX_RANGE_SEMITONES`]).
    pub(crate) fn range(&self) -> u8 {
        let curves = [self.bend, self.whammy]
            .iter()
            .flatten()
            .map(Curve::reach)
            .fold(0_u32, u32::saturating_add);
        let widest = self
            .start
            .unsigned_abs()
            .max(self.target.unsigned_abs())
            .saturating_add(curves);
        let semitones = widest.div_ceil(QUARTER_TONES_PER_SEMITONE.unsigned_abs());
        u8::try_from(semitones)
            .unwrap_or(MAX_RANGE_SEMITONES)
            .clamp(BEND_RANGE_SEMITONES, MAX_RANGE_SEMITONES)
    }

    /// The bend messages for this shape, as `(tick, message)`, including the initial value
    /// and the ramp but not the reset after the note.
    pub(crate) fn events(&self, channel: Channel, start_tick: u64) -> Vec<(u64, MidiEvent)> {
        let range = self.range();
        if self.vibrato.is_some() || self.bend.is_some() || self.whammy.is_some() {
            return self.sampled_events(channel, start_tick, range);
        }
        let mut events =
            Vec::with_capacity(usize::try_from(RAMP_STEPS.saturating_add(1)).unwrap_or(0));
        events.push((
            start_tick,
            MidiEvent::PitchBend {
                channel,
                value: pitch_bend_value(self.start, range),
            },
        ));
        if self.ramp == 0 || self.start == self.target {
            return events;
        }
        let steps = RAMP_STEPS.min(self.ramp).max(1);
        let ramp_start = start_tick.saturating_add(self.hold);
        for step in 1..=steps {
            let tick = ramp_start.saturating_add(
                self.ramp
                    .saturating_mul(step)
                    .checked_div(steps)
                    .unwrap_or(0),
            );
            let delta = i64::from(self.target).saturating_sub(i64::from(self.start));
            let offset = delta
                .saturating_mul(i64::try_from(step).unwrap_or(i64::MAX))
                .checked_div(i64::try_from(steps).unwrap_or(1))
                .unwrap_or(0);
            let value = i64::from(self.start).saturating_add(offset);
            events.push((
                tick,
                MidiEvent::PitchBend {
                    channel,
                    value: pitch_bend_value_i64(value, range),
                },
            ));
        }
        events
    }
}

impl PitchShape {
    /// The movement of a note struck again when `ticks` of it are over.
    pub(crate) fn rest_from(self, ticks: u64) -> Self {
        PitchShape {
            over: self.over.saturating_add(ticks),
            ..self
        }
    }

    /// The offset from the note's own pitch in cents, `offset` ticks after the note starts.
    /// It follows the same shape the pitch bend messages are taken from: the ramp from the
    /// start offset to the target, the bend and whammy curves spread over the note, and the
    /// vibrato's sine. With no curves and no vibrato it moves in a straight line (the MIDI
    /// path approximates that line in a few steps).
    pub fn cents_at(&self, offset: u64) -> f64 {
        let offset = offset.saturating_add(self.over);
        let cents_per_quarter_tone = 50.0_f64;
        let sampled = self.vibrato.is_some() || self.bend.is_some() || self.whammy.is_some();
        let progress = if self.ramp == 0 {
            // A shape without curves stays at its start; a sampled one is at its target.
            if sampled { 1.0 } else { 0.0 }
        } else {
            (offset.saturating_sub(self.hold) as f64 / self.ramp as f64).min(1.0)
        };
        let length = self.vibrato.map_or(self.length, |wave| wave.length).max(1);
        let share = (offset as f64 / length as f64).min(1.0);
        let curves: f64 = [self.bend, self.whammy]
            .iter()
            .flatten()
            .map(|curve| curve.at(share))
            .sum();
        let base = f64::from(self.start)
            + (f64::from(self.target) - f64::from(self.start)) * progress
            + curves;
        base * cents_per_quarter_tone + self.wobble(offset)
    }

    /// Since when (ticks after the note's start) the pitch has held still at `offset`, or
    /// `None` while a bend, slide or whammy is moving it there.
    fn resting_since(&self, offset: u64) -> Option<u64> {
        let mut since = 0_u64;
        let mut movement = |from: u64, to: u64| {
            if offset >= from && offset < to {
                return false;
            }
            if offset >= to {
                since = since.max(to);
            }
            true
        };
        if self.start != self.target
            && self.ramp > 0
            && !movement(self.hold, self.hold.saturating_add(self.ramp))
        {
            return None;
        }
        let length = self.vibrato.map_or(self.length, |wave| wave.length).max(1);
        let tick_at = |position: u8| {
            let ticks = u128::from(length)
                .saturating_mul(u128::from(position))
                .checked_div(u128::from(crate::curve::END_POSITION))
                .unwrap_or(0);
            u64::try_from(ticks).unwrap_or(length)
        };
        for curve in [self.bend, self.whammy].iter().flatten() {
            for pair in curve.points().windows(2) {
                let [(a_at, a), (b_at, b)] = pair else {
                    continue;
                };
                if a != b && !movement(tick_at(*a_at), tick_at(*b_at)) {
                    return None;
                }
            }
        }
        Some(since)
    }

    /// The vibrato's swing at `offset`, in cents. A guitarist shakes a bent note once the
    /// bend has arrived, not on the way up (2026-12-02: bending and shaking at once
    /// sounded wrong): while the pitch moves there is none, and from where it comes
    /// to rest the swing starts from the middle and grows to its depth over
    /// [`VIBRATO_SWELL`] of a period. A vibrato on a note that does not move swings from
    /// its start, as before.
    fn wobble(&self, offset: u64) -> f64 {
        let Some(wave) = self.vibrato else {
            return 0.0;
        };
        if offset < wave.from || offset >= wave.until {
            return 0.0;
        }
        let Some(since) = self.resting_since(offset) else {
            return 0.0;
        };
        // A vibrato that starts later (on a tied note) swells in from there.
        let since = since.max(wave.from);
        let period = wave.period.max(1) as f64;
        let elapsed = offset.saturating_sub(since) as f64;
        let swell = if since == 0 {
            1.0
        } else {
            (elapsed / (period * VIBRATO_SWELL)).min(1.0)
        };
        f64::from(wave.depth_cents) * (elapsed / period * std::f64::consts::TAU).sin() * swell
    }

    /// The farthest the pitch goes from the note's own, in cents (ignoring the vibrato's
    /// swing): how far a string must be able to bend or slide.
    pub fn reach_cents(&self) -> u32 {
        let curves = [self.bend, self.whammy]
            .iter()
            .flatten()
            .map(Curve::reach)
            .fold(0_u32, u32::saturating_add);
        self.start
            .unsigned_abs()
            .max(self.target.unsigned_abs())
            .saturating_add(curves)
            .saturating_mul(50)
    }

    /// The movement sampled through the note: the bend or slide ramp, the bend and whammy
    /// curves (in cents), and a sine of the vibrato's depth.
    fn sampled_events(
        &self,
        channel: Channel,
        start_tick: u64,
        range: u8,
    ) -> Vec<(u64, MidiEvent)> {
        let length = self.vibrato.map_or(self.length, |wave| wave.length).max(1);
        let step = match self.vibrato {
            Some(wave) => (wave.period / WAVE_STEPS).max(1),
            None => (length / CURVE_STEPS).max(1),
        };
        let cents_per_quarter_tone = 50.0_f64;
        let mut events = Vec::new();
        let mut offset = 0_u64;
        while offset < length {
            let progress = if self.ramp == 0 {
                1.0
            } else {
                (offset.saturating_sub(self.hold) as f64 / self.ramp as f64).min(1.0)
            };
            let share = offset as f64 / length as f64;
            let curves: f64 = [self.bend, self.whammy]
                .iter()
                .flatten()
                .map(|curve| curve.at(share))
                .sum();
            let base = f64::from(self.start)
                + (f64::from(self.target) - f64::from(self.start)) * progress
                + curves;
            events.push((
                start_tick.saturating_add(offset),
                MidiEvent::PitchBend {
                    channel,
                    value: pitch_bend_cents(
                        base * cents_per_quarter_tone + self.wobble(offset),
                        range,
                    ),
                },
            ));
            offset = offset.saturating_add(step);
        }
        events
    }
}

/// The pitch bend value for `cents` with a range of `range` semitones.
fn pitch_bend_cents(cents: f64, range: u8) -> u16 {
    let maximum = f64::from(range.max(1)) * 100.0;
    let offset = cents.clamp(-maximum, maximum);
    let value = f64::from(PITCH_BEND_CENTER) * (1.0 + offset / maximum);
    // Truncated toward the center, as the whole-quarter-tone values are.
    let offset_value = (value - f64::from(PITCH_BEND_CENTER)).trunc();
    ((f64::from(PITCH_BEND_CENTER) + offset_value) as i64).clamp(0, 0x3FFF) as u16
}

/// How long a slide at the end of a `length`-tick note holds and how long it ramps: the
/// last [`SLIDE_RAMP_TICKS`] (half the note at most), arriving a tick before it ends.
fn slide_at_end(length: u64) -> (u64, u64) {
    let room = length.saturating_sub(1);
    let ramp = room.min(SLIDE_RAMP_TICKS).min(length / 2).max(room.min(1));
    (room.saturating_sub(ramp), ramp)
}

/// How many ticks a ramp lasts: at most `limit`, and one tick before the note ends.
fn ramp_ticks(length: u64, limit: u64) -> u64 {
    length.saturating_sub(1).min(limit)
}

/// The 14-bit bend value for `quarter_tones`, clamped to a bend range of `range` semitones.
pub(crate) fn pitch_bend_value(quarter_tones: i32, range: u8) -> u16 {
    pitch_bend_value_i64(i64::from(quarter_tones), range)
}

/// [`pitch_bend_value`] for an intermediate value of a ramp.
fn pitch_bend_value_i64(quarter_tones: i64, range: u8) -> u16 {
    let maximum = i64::from(range.max(1)).saturating_mul(i64::from(QUARTER_TONES_PER_SEMITONE));
    let offset = quarter_tones.clamp(maximum.saturating_neg(), maximum);
    let value = i64::from(PITCH_BEND_CENTER).saturating_add(
        offset
            .saturating_mul(i64::from(PITCH_BEND_CENTER))
            .checked_div(maximum)
            .unwrap_or(0),
    );
    u16::try_from(value.clamp(0, 0x3FFF)).unwrap_or(PITCH_BEND_CENTER)
}

/// The RPN messages that set a borrowed channel's pitch bend range to `range` semitones,
/// and a center bend.
pub(crate) fn bend_range_setup(channel: Channel, range: u8) -> [MidiEvent; 7] {
    [
        MidiEvent::Control {
            channel,
            controller: controller::RPN_MSB,
            value: 0,
        },
        MidiEvent::Control {
            channel,
            controller: controller::RPN_LSB,
            value: 0,
        },
        MidiEvent::Control {
            channel,
            controller: controller::DATA_ENTRY_MSB,
            value: range.min(MAX_RANGE_SEMITONES),
        },
        MidiEvent::Control {
            channel,
            controller: controller::DATA_ENTRY_LSB,
            value: 0,
        },
        // Leave RPN selection so later controllers are not taken as RPN data.
        MidiEvent::Control {
            channel,
            controller: controller::RPN_MSB,
            value: 127,
        },
        MidiEvent::Control {
            channel,
            controller: controller::RPN_LSB,
            value: 127,
        },
        MidiEvent::PitchBend {
            channel,
            value: PITCH_BEND_CENTER,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> Channel {
        Channel::new(0).unwrap()
    }

    #[test]
    fn bend_values_span_the_configured_range() {
        let range = BEND_RANGE_SEMITONES;
        assert_eq!(pitch_bend_value(0, range), PITCH_BEND_CENTER);
        assert_eq!(pitch_bend_value(12, range), 0x3FFF);
        assert_eq!(pitch_bend_value(-12, range), 0);
        assert_eq!(pitch_bend_value(i32::MAX, range), 0x3FFF);
        assert_eq!(pitch_bend_value(i32::MIN, range), 0);
        // A whole step (4 quarter tones) is a third of the six-semitone range.
        assert_eq!(pitch_bend_value(4, range), 8192 + 2730);
        // ... and a sixth of a twelve-semitone range.
        assert_eq!(pitch_bend_value(4, 12), 8192 + 1365);
    }

    #[test]
    fn only_a_finger_moving_up_the_string_slides_up() {
        assert!(PitchShape::slide_to(16, 480).slides_up());
        assert!(PitchShape::slide_in(-2, 480, 120).slides_up());
        assert!(PitchShape::slide_out(true, 480).slides_up());
        assert!(!PitchShape::slide_to(-5, 480).slides_up());
        assert!(!PitchShape::slide_in(2, 480, 120).slides_up());
        assert!(!PitchShape::slide_out(false, 480).slides_up());
        assert!(!PitchShape::up(4, 480, 120).slides_up(), "a bend");
        assert!(!PitchShape::release(4, 480).slides_up(), "a bend's release");
        assert!(!PitchShape::steady().slides_up());
    }

    #[test]
    fn a_slide_holds_its_note_then_slides_over_its_end() {
        // A sixteenth (240 ticks) sliding up three semitones (300 cents): its own pitch for
        // most of it, the slide in the last 32nd, arriving a tick before the next note.
        let slide = PitchShape::slide_to(3, 240);
        assert_eq!(slide.cents_at(0), 0.0);
        assert_eq!(slide.cents_at(119), 0.0, "held");
        assert!(
            slide.cents_at(179) > 100.0 && slide.cents_at(179) < 200.0,
            "sliding"
        );
        assert_eq!(slide.cents_at(239), 300.0, "there");
        // A short note slides over its second half at most.
        let short = PitchShape::slide_to(3, 100);
        assert_eq!(short.cents_at(49), 0.0);
        assert_eq!(short.cents_at(99), 300.0);
        // The MIDI messages hold too, then step up within the last 32nd.
        let events = slide.events(channel(), 1_000);
        assert!(events.iter().skip(1).all(|(tick, _)| *tick > 1_119));
        assert_eq!(events.last().map(|(tick, _)| *tick), Some(1_239));
    }

    #[test]
    fn wide_slides_widen_the_range_and_bends_keep_six_semitones() {
        assert_eq!(PitchShape::up(12, 100, 10).range(), BEND_RANGE_SEMITONES);
        assert_eq!(PitchShape::slide_to(-3, 100).range(), BEND_RANGE_SEMITONES);
        // Fret 5 to fret 12: seven semitones, reached exactly.
        let wide = PitchShape::slide_to(7, 100);
        assert_eq!(wide.range(), 7);
        let last = wide.events(channel(), 0).last().copied().unwrap();
        assert_eq!(
            last.1,
            MidiEvent::PitchBend {
                channel: channel(),
                value: 0x3FFF
            }
        );
        assert_eq!(
            PitchShape::slide_in(-30, 100, 10).range(),
            MAX_RANGE_SEMITONES
        );
    }

    #[test]
    fn a_bend_ramps_up_to_its_target_and_holds() {
        let shape = PitchShape::up(4, 400, 100);
        let events = shape.events(channel(), 1000);
        assert_eq!(events.len(), usize::try_from(RAMP_STEPS).unwrap() + 1);
        assert_eq!(events[0].0, 1000);
        assert_eq!(
            events[0].1,
            MidiEvent::PitchBend {
                channel: channel(),
                value: PITCH_BEND_CENTER
            }
        );
        let last = events.last().unwrap();
        assert_eq!(last.0, 1100, "the ramp lasts at most 100 ticks");
        assert_eq!(
            last.1,
            MidiEvent::PitchBend {
                channel: channel(),
                value: pitch_bend_value(4, BEND_RANGE_SEMITONES)
            }
        );
        let values: Vec<u16> = events
            .iter()
            .filter_map(|(_, event)| match event {
                MidiEvent::PitchBend { value, .. } => Some(*value),
                _ => None,
            })
            .collect();
        assert!(values.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn a_release_starts_bent_and_returns_to_center() {
        let shape = PitchShape::release(4, 500);
        let events = shape.events(channel(), 0);
        assert_eq!(
            events[0].1,
            MidiEvent::PitchBend {
                channel: channel(),
                value: pitch_bend_value(4, BEND_RANGE_SEMITONES)
            }
        );
        let last = events.last().unwrap();
        assert_eq!(last.0, 499, "the ramp ends just before the note");
        assert_eq!(
            last.1,
            MidiEvent::PitchBend {
                channel: channel(),
                value: PITCH_BEND_CENTER
            }
        );
    }

    #[test]
    fn short_notes_and_equal_ends_produce_one_event() {
        let shape = PitchShape::up(4, 1, 100);
        assert_eq!(shape.events(channel(), 7).len(), 1);
        assert_eq!(PitchShape::slide_to(0, 100).events(channel(), 0).len(), 1);
    }

    #[test]
    fn the_range_setup_selects_rpn_zero_and_resets_it() {
        let setup = bend_range_setup(channel(), BEND_RANGE_SEMITONES);
        assert_eq!(setup.len(), 7);
        assert_eq!(
            setup[0],
            MidiEvent::Control {
                channel: channel(),
                controller: controller::RPN_MSB,
                value: 0
            }
        );
        assert_eq!(
            setup[2],
            MidiEvent::Control {
                channel: channel(),
                controller: controller::DATA_ENTRY_MSB,
                value: BEND_RANGE_SEMITONES
            }
        );
        assert_eq!(
            setup[6],
            MidiEvent::PitchBend {
                channel: channel(),
                value: PITCH_BEND_CENTER
            }
        );
    }
}
