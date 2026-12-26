//! Physically modelled guitar and bass strings (M22,
//! `docs/milestones/m22-design-guitar-modelling.md`).
//!
//! Each string is a digital waveguide ([`StringVoice`]): a delay line in a feedback loop
//! with a loss filter and stiffness allpasses, tuned exactly by a fractional delay. Nothing
//! is sampled; every technique is a change of the running model (bends and slides change
//! the delay, hammer-ons change it without a pluck, damping lowers the loop gain).
//!
//! Pure Rust with no dependencies, so it builds for wasm and runs in the browser's
//! AudioWorklet too. [`StringVoice::render`] never allocates or blocks; a broken parameter
//! mutes the string instead of failing.

#![warn(clippy::arithmetic_side_effects)]

mod air;
mod amp;
mod body;
mod cabinet;
mod chain;
mod chain_run;
mod send_tap;
pub use send_tap::SendTap;
mod chorus;
mod compressor;
mod convolver;
mod delay;
mod drive;
mod echo;
mod eq;
mod external;
mod fft;
mod filters;
mod flanger;
mod gate;
mod impulse;
mod knobs;
mod live_shift;
mod measured_body;
mod model;
mod oversample;
mod phaser;
mod pick;
mod pickup;
mod pitch;
mod plucks;
mod reverb;
mod sample_code;
mod string;
mod string_loop;
mod tail;
mod tremolo;
pub mod tuning;
mod wah;

pub use air::{AirClip, AirFile, AirKind, StrokeAir};
pub use amp::{AmpKind, AmpKnobs, AmpVoice};
pub use body::{Body, BodyKind, body_response};
pub use cabinet::built_in_cabinet;
pub use chain::{BLOCKS, BlockKind, Chain, ChainSpec, PreparedChain};
pub use chorus::{CENTRE_MS, ChorusKnobs};
pub use compressor::{BusAttack, BusRatio, BusRelease, CompModel, CompRatio, CompressorKnobs};
pub use drive::{DriveKind, DriveKnobs};
pub use echo::{DelayKnobs, DelayNote, DelayTime, MAX_DELAY_SECONDS};
pub use eq::{BANDS, BandShape, EqKnobs, EqResponse};
pub use external::{External, ExternalBlock, ExternalSource, Transport};
pub use flanger::{FLANGER_MIN_MS, FlangerKnobs};
pub use gate::GateKnobs;
pub use impulse::{ImpulseError, ImpulseResponse, MAX_SECONDS};
pub use knobs::{BlockSettings, ChainKnobs, ImpulseKnobs, ReverbKnobs, RoomKnobs, knob_ranges};
pub use measured_body::{measured_body_response, measured_nylon_body_response};
pub use model::{BASS_LOW_E, GUITAR_LOW_E, GuitarModel, PluckStyle, StringModel, ranges};
pub use phaser::PhaserKnobs;
pub use pickup::{Pickup, positions as pickup_positions};
pub use pitch::PitchKnobs;
pub use plucks::{
    LOOP_TOP, NEUTRAL_LOW_CUT, NEUTRAL_RESONANCE, NEUTRAL_TONE, PLAYED_PARTIALS, PRE_SECONDS,
    PluckBank, PluckEntry, PluckFile, PluckSet, PluckString, RecordedPluck, partial_levels,
    resample, ring_brightness,
};
pub use reverb::{BUILT_IN_ROOM, built_in_room};
pub use string::{
    Attack, LIFT_CORNER, PRESENCE_AT, Pluck, PluckColour, Release, StringVoice, TONE_CORNER,
};
pub use tail::{LENGTH_RANGE, MAX_LENGTHENED_SECONDS};
pub use tremolo::TremoloKnobs;
pub use wah::{WahKnobs, WahMode};

/// The frequency of MIDI note `key` plus `cents`, in Hz (A4 = note 69 = 440 Hz).
pub fn frequency(key: u8, cents: f32) -> f32 {
    440.0 * ((f32::from(key) - 69.0 + cents / 100.0) / 12.0).exp2()
}

// The no-allocation test counts allocations with `stats_alloc`; this marks the test-only
// dependency for the library test target's unused-dependency check.
#[cfg(test)]
use stats_alloc as _;
