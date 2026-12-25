//! One vibrating string as digital waveguides: a loop per direction of vibration (see
//! `string_loop`), the second slightly detuned and decaying faster, as a real string's
//! vertical vibration does: together they give the beating and two-stage decay that keep
//! a long note from sounding like a synthesizer.
//!
//! ```text
//!              ┌──► [ loop: across the top ]  ──┐
//! excitation ──┤                                ├──► bridge ──► pickup ──► low cut ──► tone ──► out
//!              └──► [ loop: toward the top ]  ──┘
//! ```
//!
//! Each loop is tuned exactly, so the note is in tune whatever its filters do. Every
//! technique changes parameters of the running loops: a bend, slide or vibrato changes
//! the delay while the string vibrates, a hammer-on changes it without a new pluck,
//! damping lowers the loop gain, and a new pluck adds to what is still vibrating. The
//! output is a blend of the string's swing and the force it puts on the bridge (its
//! velocity, which a bridge and a magnetic pickup pass): the force carries far less of the
//! fundamental, as a real guitar's low notes do. An electric guitar's magnetic pickup then
//! hears the string where it sits (`pickup`), and the tone filter is its coil's resonance.
//!
//! `render` neither allocates nor blocks: the delay lines are made once, long enough for
//! the lowest pitch the voice is set up for.

use std::f32::consts::{PI, TAU};

use crate::filters::{Biquad, DcBlocker, Noise};
use crate::model::StringModel;
use crate::pick::{PickNoise, Tension};
use crate::pickup::{Pickup, PickupComb};
use crate::string_loop::{CONTACT_SECONDS, Loop, MAX_STIFFNESS_STAGES, Tuning, dispersion};

/// A hammer-on or pull-off reaches its new pitch within this long, in seconds.
const LEGATO_GLIDE: f32 = 0.002;
/// How much of the highs a finger sliding up the string rubs off, dB an octave climbed
/// (see [`StringVoice::set_slide`]).
const SLIDE_RUB_DB: f32 = 24.0;
/// How long damping changes take to settle (time constant, seconds).
const DAMPING_SETTLE: f32 = 0.004;
/// `source` played `speed` times as fast into `out` (scaled by `scale`), lined up so its
/// sample `onset` comes at `out`'s sample `onset_out` (a pluck's note starts
/// [`crate::PRE_SECONDS`] in, whatever its speed: played faster it starts later, slower it
/// starts into its build-up; a pluck that waits starts later into it), and how many
/// samples that is. Faster, it is first low-passed so nothing above `top` (Hz,
/// after the speed-up) is left; at its own speed or slower it is only interpolated.
/// Allocates nothing: it runs as a note starts, on the audio thread.
/// Adds to the first `existing` samples of `out` instead of writing over them (a second
/// take played with the first; the samples after them are written).
fn carry(
    out: &mut [f32],
    source: &[f32],
    speed: f32,
    (onset, onset_out): (f32, f32),
    (top, sample_rate): (f32, f32),
    scale: f32,
    existing: usize,
) -> usize {
    if source.is_empty() {
        return existing.min(out.len());
    }
    // Output sample `n` plays source position `n * speed + offset`.
    let offset = onset - onset_out * speed;
    let last = (source.len().saturating_sub(1)) as f32;
    let count = (((last - offset) / speed).floor() + 1.0).max(0.0) as usize;
    let count = count.min(out.len());
    let mut low = (speed > 1.0).then(|| {
        // A fourth-order Butterworth low pass, at the source's own speed.
        let cutoff = top / speed;
        [
            Biquad::lowpass(sample_rate, cutoff, 0.541_196_1),
            Biquad::lowpass(sample_rate, cutoff, 1.306_563),
        ]
    });
    // The (filtered) source at `ready - 2` and `ready - 1`.
    let mut pair = [0.0_f32; 2];
    let mut ready = 0_usize;
    for (position, to) in out.iter_mut().enumerate().take(count) {
        let at = position as f32 * speed + offset;
        if at < 0.0 {
            if position >= existing {
                *to = 0.0;
            }
            continue;
        }
        let index = at as usize;
        while ready < index.saturating_add(2) {
            let x = source.get(ready).copied().unwrap_or(0.0);
            let y = match &mut low {
                Some(low) => low.iter_mut().fold(x, |value, stage| stage.process(value)),
                None => x,
            };
            pair = [pair[1], y];
            ready = ready.saturating_add(1);
        }
        let [a, b] = pair;
        let value = (a + (b - a) * (at - index as f32)) * scale;
        if position < existing {
            *to += value;
        } else {
            *to = value;
        }
    }
    count.max(existing.min(out.len()))
}

/// A recorded pluck waiting while the old note on its string fades out: a new pitch on a
/// vibrating string. Retuned under the wave it holds, the string either steps (a click)
/// or reads its old wave back too fast for a moment (a squeak, 2026-11-28: a picked bass
/// note changing fret); a fretting hand stops the old note anyway.
#[derive(Debug, Clone, Copy)]
struct Pending {
    frequency: f32,
    amplitude: f32,
    /// How the string is damped as it is struck (ringing, palm-muted or dead).
    damping: Damping,
    excitation_len: usize,
    direct_len: usize,
    /// How long it waits, and how long it has waited (whole blocks: it starts with the
    /// first block after the wait, that much further into it).
    wait: usize,
    elapsed: usize,
    /// When the old note starts fading out (a new pitch), and when it did.
    fade_from: usize,
    fading: Option<usize>,
}

/// How long before its attack a pluck starts on a vibrating string (seconds): the end of
/// its build-up, while the old note rings on until then.
const RESTRIKE_LEAD: f32 = 0.008;
/// How long before its attack a live note's recorded pluck starts (seconds): the attack's
/// first moment, without the build-up a song's note gets from the look-ahead.
const LIVE_LEAD: f32 = 0.003;

/// What is left of the old note when a waiting pluck starts.
const FADED: f32 = 1e-3;
/// A pitch this much apart (a share) from the one sounding is a new pitch.
const PITCH_CHANGE: f32 = 0.002;

/// How long a recorded pluck's loop part takes to fade in, in seconds.
const PLUCK_FADE_IN: f32 = 0.002;
/// Where a recorded pluck's highs are lifted from (Hz, the corner of the high shelf; see
/// [`PluckColour`]).
pub const LIFT_CORNER: f32 = 5_000.0;
/// Where a recorded pluck's presence is taken down or raised (Hz, a bell of this quality;
/// see [`PluckColour`]).
pub const PRESENCE_AT: f32 = 4_200.0;
const PRESENCE_Q: f32 = 1.2;
/// Where a recorded pluck's tone is evened along the fretboard from (Hz, the corner of a
/// high shelf; see [`PluckColour::tone`] and [`crate::PluckBank::tone`]).
pub const TONE_CORNER: f32 = 3_000.0;

/// How a recorded pluck's highs are coloured as it goes in, loop and direct part alike
/// (see [`StringVoice::pluck_recorded_onset`]). The default plays it as recorded.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PluckColour {
    /// dB above [`LIFT_CORNER`] (a high shelf): a strummed string leaves the pick brighter
    /// than a single aimed pluck.
    pub lift: f32,
    /// dB at [`PRESENCE_AT`] (a bell).
    pub presence: f32,
    /// dB above [`TONE_CORNER`] (a high shelf): a take borrowed for another fret brought
    /// to the brightness its fret should have (see [`crate::PluckBank::tone`]).
    pub tone: f32,
}

/// Above this share of the sample rate a sped-up direct part is cut (anti-aliasing).
const ANTI_ALIAS: f32 = 0.45;

/// How long a recorded pluck may be, seconds: its build-up and loop part (about 0.115 s)
/// played at half speed (a low B or a drop A string takes the E string's pluck at about
/// 0.7; 2026-11-28 a room of 0.125 s cut those plucks off, a click at every such note).
/// A palm mute's direct part is most of its chug (about 0.24 s with its build-up): room
/// for it played at 0.7 too.
const RECORDED_ROOM: f32 = 0.36;
/// Below this level the string counts as silent and is no longer computed.
const SILENCE: f32 = 1e-5;
/// What is left of a vibrating string when the pick strikes it again.
const PICK_CONTACT: f32 = 0.35;
/// The strike's brightness: hardness 0 rounds it above this many Hz, hardness 1 above
/// [`HARDEST`].
const SOFTEST: f32 = 400.0;
const HARDEST: f32 = 12_000.0;
/// The second vibration's decay against the first's: its fundamental and its highs.
const SECOND_DECAY: f32 = 0.45;
const SECOND_HIGH_DECAY: f32 = 0.6;
/// The same for the highs of a string heard at its bridge (an acoustic: no magnetic
/// pickup), whose bridge on a soundboard takes the second vibration's highs much sooner.
/// The two vibrations' loss filters delay each partial a little differently, so their
/// partials sit a little apart and beat; on the acoustic's long, bright top that lasted
/// the whole note, the partials swelling and dipping by 8-17 dB as it rang out: a
/// resonance like a rattle (2026-11-29). Dying this soon, the beating stays in
/// the attack, as a real string's shimmer. (Heard a bit better; a rattle on two
/// harmonics let ring is still open.)
const SECOND_HIGH_DECAY_AT_BRIDGE: f32 = 0.15;
/// The bridge force is scaled to the swing's level at this frequency, Hz.
const BRIDGE_AT: f32 = 1_000.0;
/// A palm-muted note's bridge mix is levelled to the ringing one's at this frequency, Hz.
const PALM_BRIDGE_LEVEL_AT: f32 = 500.0;
/// Quality of the low cut (Butterworth).
const LOW_CUT_Q: f32 = 0.707;
/// A palm-muted string's 60 dB decay times and how far up it keeps the harmonics, at the
/// light and the heavy end of the model's palm-mute knob (the middle is their geometric
/// mean). The fundamental's time is for a low E
/// (82.4 Hz): lower notes ring longer, higher ones shorter (by the square root of the
/// pitch, within [`PALM_DECAY_RANGE`]). The hand at the bridge takes the highs (around
/// 2 kHz) much sooner, and above the kept harmonics (the loss filter's corner) everything,
/// so the pitch and the low mids stay heard while the brightness is gone.
const PALM_DECAY: (f32, f32) = (3.53, 2.91);
const PALM_DECAY_AT: f32 = 82.4;
const PALM_DECAY_RANGE: (f32, f32) = (0.1, 6.0);
const PALM_HIGH_DECAY: (f32, f32) = (0.1, 0.117);
/// Fitted (2026-11-22) at the knob's middle, where a tab's palm mutes play, to how the
/// reference chugs fade after the hit (03, bar 27: low E eighths, per band): the fundamental
/// holds, the 2nd to 7th harmonics fade one after the other. The ends keep the spread of
/// the reference single palm-muted notes: a heavy mute keeps fewer harmonics and loses its
/// body sooner, but its highs are no darker than a light one's.
const PALM_KEEPS: (f32, f32) = (6.4, 4.4);
/// The palm's shelf: first order (1) or the steep second order (2). The steep one, flat up
/// to the kept harmonics, fitted the chugs' fades much worse (its harmonics all ring as
/// long as the fundamental, then nothing): a hand at the bridge damps each harmonic a
/// little more than the one below (see `docs/milestones/m22-design-guitar-modelling.md`).
const PALM_SECTIONS: usize = 1;
/// A palm-muted pick on a string a magnetic pickup hears (the reference electric; an
/// acoustic's recorded pluck gets the palm's damping instead): its strike this much as
/// bright and its click this much as loud (the hand on the strings takes the edge off the
/// hit at once).
const PALM_HARDNESS: f32 = 0.1;
const PALM_CLICK: f32 = 0.19;
/// And its thud, the pick shoving the damped string at the pickup: one push of this level
/// (against the strike's amplitude) and width (seconds), most of it at 100-600 Hz. Fitted
/// with the strike's brightness to the first 80 ms of the reference chugs (2026-11-22): a
/// chug's hit is a low-mid thud (some 8 dB over the note's body at 100-600 Hz within
/// 15 ms), gone within about 40 ms.
const PALM_THUD: (f32, f32) = (0.46, 0.0017);
/// A chug is played hard, and the hand takes energy out of the string from the start:
/// the strike of a palm-muted note is this much stronger, so its low end is as full as an
/// open note's.
const PALM_STRIKE: f32 = 1.4;
/// Strings whose highs ring at least this long (s, their brilliance) are muted with the
/// palm's shelf; darker ones with their own loss filter, at the palm's decay times.
const PALM_SHELF_BRILLIANCE: f32 = 0.5;
/// How the strike's level follows the velocity (0 to 1): `velocity ^ this`. 1.3 made fff
/// 3.3 dB louder than f, too far apart (2026-11-13); at 1.0 it is 2.5 dB, and ppp to
/// fff spans about 18.5 dB.
const VELOCITY_LEVEL_EXPONENT: f32 = 1.0;

/// A natural harmonic's strike against a plucked note's, and the share of the pick's
/// click it makes: the finger at the node lets only the harmonic's few partials ring, so a
/// harmonic sounds far quieter and purer than the note at its fret. Struck at full
/// strength, with the full click, the harmonics of a fingerpicked acoustic part stood out
/// far too loud with a scratch (2026-11-29: within 9 dB of the loudest chords,
/// their top 6 dB under their body).
const HARMONIC_LEVEL: f32 = 0.35;
const HARMONIC_CLICK: f32 = 0.25;
/// How bright the softest and the hardest strike are, as shares of the pick's hardness:
/// a soft one rounds the edge of the pluck (was 0.4 to 1.0).
const VELOCITY_HARDNESS: (f32, f32) = (0.55, 1.0);
/// The decay times (fundamental, around 2 kHz) once the fretting finger lets go.
const RELEASED: (f32, f32) = (0.3, 0.06);

/// How a note is set going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Attack {
    /// Picked: a fresh strike.
    #[default]
    Pick,
    /// Hammered on, pulled off or slid: the string keeps vibrating at a new length.
    Legato,
    /// Tapped (either hand): a strike at the fret, softer and rounder.
    Tap,
    /// Slapped with the thumb: hard and bright.
    Slap,
    /// Popped: pulled away and snapped back, very bright.
    Pop,
    /// The pick scraping along the string: noise, quickly damped.
    Scrape,
}

/// A note to start on the string.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pluck {
    /// The note's frequency in Hz.
    pub frequency: f32,
    /// How hard, 0 to 1.
    pub velocity: f32,
    /// How it is set going.
    pub attack: Attack,
    /// Palm muted: the hand at the bridge damps the highs at once and the note sooner, but
    /// the pick's attack, the pitch and the low end stay.
    pub palm_mute: bool,
    /// A dead note: only the strike, no pitch.
    pub dead: bool,
    /// A harmonic (the frequency is the harmonic's): a purer tone.
    pub harmonic: bool,
}

/// How a note ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// The fretting finger lets go: the string fades within a fraction of a second.
    Natural,
    /// Stopped dead (staccato, the end of a dead note or a scrape).
    Damped,
}

/// How strongly the string is damped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Damping {
    Ringing,
    PalmMuted,
    Released,
    /// Released while the palm still mutes: whichever of the two damps more.
    PalmReleased,
    Damped,
    Dead,
}

/// One string.
#[derive(Debug, Clone)]
pub struct StringVoice {
    sample_rate: f32,
    model: StringModel,
    /// The two directions of vibration.
    loops: [Loop; 2],
    dc: DcBlocker,
    /// The bridge's last input, for its force (the swing's change), and the force's scale.
    last: f32,
    bridge_scale: f32,
    /// The bridge mix the note is heard through and its gain (set at each pick: a
    /// palm-muted or dead note's own, levelled, on a string with a pickup).
    mix: f32,
    mix_gain: f32,
    /// Where a magnetic pickup hears the string.
    pickup: PickupComb,
    /// The body's or pickup's low cut and tone on the output.
    low_cut: Biquad,
    tone: Biquad,
    noise: Noise,
    /// The pick's click and scrape, and the sharp start of a hard pluck.
    pick: PickNoise,
    tension: Tension,
    /// The note's frequency and the bend on top of it (cents).
    frequency: f32,
    bend: f32,
    /// How high a finger has slid on this note (cents; `None` before a slide), how far of
    /// that since the last block, and the highs it rubs off in this one (dB a second).
    slid: Option<f32>,
    climbed: f32,
    rub: f32,
    /// Damping now and where it is going: the 60 dB decay times of the fundamental and of
    /// the harmonics around 2 kHz.
    damping: Damping,
    decay: f32,
    high_decay: f32,
    /// The output gain (a fade) now and where it goes.
    level: f32,
    level_target: f32,
    /// The loudest recent output, to stop computing a silent string.
    peak: f32,
    sounding: bool,
    /// The open string's pitch (Hz; 0 unknown: every note counts as an open string), and
    /// the stiffness allpasses' coefficient made for the note (see `dispersion`).
    open: f32,
    dispersion: f32,
    /// How far (cents, 0 or below) the note is tuned below its pitch so that its strong
    /// partials, stretched by the stiffness, lie on the note (see [`STRETCH_CENTRE`]).
    stretch_tuning: f32,
    /// A recorded pluck's direct sound (heard once, never through the loop: the pick's
    /// noise and the attack's transient), and how far it has played.
    direct: Vec<f32>,
    /// A recorded pluck's loop part as it goes in (sped up and band-limited), made as the
    /// note starts.
    carried: Vec<f32>,
    /// A waiting pluck's direct part, and the pluck (see [`Pending`]).
    pending_direct: Vec<f32>,
    pending: Option<Pending>,
    /// The direct part's gain, and how much it falls a sample (an old note fading out).
    direct_gain: f32,
    direct_fade: f32,
    direct_at: usize,
    direct_len: usize,
    /// How much of a recorded pluck's build-up the last pluck skipped (it waited on a
    /// ringing string): stroke air added to it skips as much (see
    /// [`StringVoice::add_air`]).
    air_skip: usize,
    /// The output filters are the neutral ones a recorded pluck plays through (the pluck
    /// carries the colour); a computed pluck gives the model's back.
    neutral: bool,
}

impl StringVoice {
    /// A string at `sample_rate` that can sound down to `lowest` Hz (bends and slides
    /// below it are held at it).
    pub fn new(sample_rate: f32, lowest: f32, model: StringModel) -> Self {
        let sample_rate = if sample_rate.is_finite() {
            sample_rate.clamp(8_000.0, 384_000.0)
        } else {
            48_000.0
        };
        let lowest = if lowest.is_finite() {
            lowest.clamp(8.0, 2_000.0)
        } else {
            20.0
        };
        let model = model.sanitized();
        // The second vibration may be tuned a little lower than the note.
        let samples = (sample_rate / lowest * 1.01).ceil() as usize;
        // Room for a strike: two periods of the lowest pitch (a computed one is one period),
        // and at least a recorded pluck with its build-up ([`RECORDED_ROOM`]).
        let recorded = (RECORDED_ROOM * sample_rate).ceil() as usize;
        let strike = samples.saturating_mul(2).max(recorded);
        let direct = recorded.max(4);
        StringVoice {
            sample_rate,
            model,
            loops: [Loop::new(samples, strike), Loop::new(samples, strike)],
            dc: DcBlocker::new(sample_rate),
            last: 0.0,
            bridge_scale: 1.0 / (2.0 * (PI * BRIDGE_AT / sample_rate).sin()).max(1e-6),
            mix: model.bridge,
            mix_gain: 1.0,
            pickup: PickupComb::new(samples),
            low_cut: Biquad::highpass(sample_rate, model.low_cut, LOW_CUT_Q),
            tone: Biquad::lowpass(sample_rate, model.tone, model.resonance),
            noise: Noise::new(0x9E37_79B9),
            pick: PickNoise::new(sample_rate),
            tension: Tension::default(),
            frequency: 110.0,
            bend: 0.0,
            slid: None,
            climbed: 0.0,
            rub: 0.0,
            damping: Damping::Released,
            decay: model.sustain_at(110.0),
            high_decay: model.brilliance,
            level: 1.0,
            level_target: 1.0,
            peak: 0.0,
            sounding: false,
            open: 0.0,
            dispersion: 0.0,
            stretch_tuning: 0.0,
            direct: crate::convolver::touched(direct, 0.0, 1.0),
            carried: crate::convolver::touched(strike, 0.0, 1.0),
            pending_direct: crate::convolver::touched(direct, 0.0, 1.0),
            pending: None,
            direct_gain: 1.0,
            direct_fade: 0.0,
            direct_at: 0,
            direct_len: 0,
            air_skip: 0,
            neutral: false,
        }
    }

    /// Tells the string its open pitch (Hz), for the notes plucked from now on: how much
    /// shorter a fretted note's string is decides its inharmonicity and its sustain. 0 (or
    /// never told): every note counts as an open string.
    pub fn set_open(&mut self, frequency: f32) {
        self.open = if frequency.is_finite() {
            frequency.clamp(0.0, 20_000.0)
        } else {
            0.0
        };
    }

    /// The open string's pitch for a note at `frequency` (the note's own when not known or
    /// above it).
    fn open_for(&self, frequency: f32) -> f32 {
        if self.open > 0.0 && self.open <= frequency * 1.001 {
            self.open
        } else {
            frequency
        }
    }

    /// Where a spot `position` (a share of the open string from the bridge: the pick, a
    /// pickup) is on the string now: the same share, or with fixed spots
    /// ([`StringModel::fixed_spots`]) a larger one of a fretted, shorter string. Past the
    /// middle it is taken from the nut's end, which sounds the same.
    fn spot(&self, position: f32, frequency: f32) -> f32 {
        if !self.model.fixed_spots {
            return position;
        }
        let share = position * frequency / self.open_for(frequency);
        let share = share - share.floor();
        share.min(1.0 - share).max(0.02)
    }

    /// Whether a palm mutes the string now.
    fn palm_muted(&self) -> bool {
        matches!(self.damping, Damping::PalmMuted | Damping::PalmReleased)
    }

    /// Whether the note is fretted (not an open string).
    fn fretted(&self) -> bool {
        self.open > 0.0 && self.frequency > self.open * 1.03
    }

    /// Designs the stiffness for the note now set (once per note: a bend keeps it).
    fn design_dispersion(&mut self) {
        let b = self
            .model
            .inharmonicity_at(self.open_for(self.frequency), self.frequency);
        self.dispersion = dispersion(self.sample_rate, self.frequency, b);
        self.stretch_tuning = self.model.stretch_tuning(b);
    }

    /// Changes the string model (the vibration goes on).
    pub fn set_model(&mut self, model: StringModel) {
        self.model = model.sanitized();
        self.choose_mix();
        // A recorded pluck sounding keeps its neutral filters; the next computed pluck
        // takes the model's.
        if !self.neutral {
            self.model_filters();
        }
        // The loss filters follow on the next block.
        for string in &mut self.loops {
            string.redesign();
        }
    }

    /// Whether the string still sounds.
    pub fn is_sounding(&self) -> bool {
        self.sounding
    }

    /// Starts a note. A legato attack on a sounding string only changes its length (with
    /// a light tap of the finger); otherwise the string is struck, and what still vibrates
    /// is mostly stopped by the pick.
    pub fn pluck(&mut self, pluck: Pluck) {
        let frequency = if pluck.frequency.is_finite() {
            pluck.frequency.clamp(8.0, self.sample_rate * 0.45)
        } else {
            return;
        };
        let velocity = if pluck.velocity.is_finite() {
            pluck.velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let slid = self.slid.is_some();
        self.bend = 0.0;
        self.slid = None;
        self.climbed = 0.0;
        let damping = if pluck.dead {
            Damping::Dead
        } else if pluck.palm_mute {
            Damping::PalmMuted
        } else {
            Damping::Ringing
        };
        if pluck.attack == Attack::Legato && self.sounding {
            self.frequency = frequency;
            self.design_dispersion();
            self.set_damping(damping, false);
            self.update(self.glide_samples());
            // The finger hitting the fret (or leaving it) adds a little energy. One that slid
            // there is on the string already: no tap, only a push.
            if slid {
                self.push(0.15 * velocity);
            } else {
                self.excite(0.15 * velocity, 0.35, 1.0, 0.0);
            }
            return;
        }
        self.frequency = frequency;
        self.design_dispersion();
        self.set_damping(damping, true);
        self.choose_mix();
        // A recorded pluck's direct sound still playing stops: this note has its own strike
        // (and a recorded pluck still waiting never starts).
        self.direct_len = 0;
        self.pending = None;
        if self.neutral {
            self.model_filters();
        }
        self.level = self.level_target;
        self.tension = Tension::default();
        let (amplitude, hardness, noise) = match pluck.attack {
            Attack::Pick => (1.0, self.model.hardness, 0.08),
            Attack::Legato => (0.7, self.model.hardness * 0.5, 0.02),
            Attack::Tap => (0.8, self.model.hardness * 0.6, 0.03),
            Attack::Slap => (1.2, 1.0, 0.15),
            Attack::Pop => (1.3, 1.0, 0.1),
            Attack::Scrape => (0.6, 1.0, 1.0),
        };
        // How much of a pick's click the attack makes: a finger on the fret only a
        // little, a scrape is all noise already.
        let click = match pluck.attack {
            Attack::Pick | Attack::Slap | Attack::Pop => 1.0,
            Attack::Tap => 0.3,
            Attack::Legato | Attack::Scrape => 0.0,
        };
        let (hardness, click) = if pluck.harmonic {
            (hardness * 0.3, click * HARMONIC_CLICK)
        } else if pluck.dead {
            (hardness * 0.5, click)
        } else if pluck.palm_mute && self.model.pickup != Pickup::None {
            (hardness * PALM_HARDNESS, click * PALM_CLICK)
        } else {
            (hardness, click)
        };
        // Harder strikes are brighter; a soft one rounds the edge of the pluck.
        let (soft, hard) = VELOCITY_HARDNESS;
        let hardness = (hardness * (soft + (hard - soft) * velocity)).clamp(0.02, 1.0);
        let amplitude = amplitude * velocity.powf(VELOCITY_LEVEL_EXPONENT);
        let amplitude = if pluck.harmonic {
            amplitude * HARMONIC_LEVEL
        } else {
            amplitude
        };
        self.pick
            .start(amplitude * click * self.model.pick_noise, hardness);
        if pluck.palm_mute && !pluck.dead && self.model.pickup != Pickup::None {
            self.pick.thud(amplitude * PALM_THUD.0, PALM_THUD.1);
        }
        if !pluck.dead && !pluck.harmonic {
            self.tension.strike(amplitude, self.model.attack_pitch);
        }
        let amplitude = if pluck.palm_mute && !pluck.dead {
            amplitude * PALM_STRIKE
        } else {
            amplitude
        };
        // Tuned after the strike, so a hard pluck starts sharp.
        self.update(self.strike_glide());
        // On a vibrating string the pickup glides to the new note's spot (fixed spots move
        // it with the fret): a jump of its comb under the ringing note is a click.
        self.retune_pickup(!self.sounding);
        self.excite(amplitude, hardness, self.contact(), noise);
    }

    /// The model's own output filters (tone and low cut), after a recorded pluck's neutral
    /// ones.
    fn model_filters(&mut self) {
        self.tone = self.tone.retuned(Biquad::lowpass(
            self.sample_rate,
            self.model.tone,
            self.model.resonance,
        ));
        self.low_cut = self.low_cut.retuned(Biquad::highpass(
            self.sample_rate,
            self.model.low_cut,
            LOW_CUT_Q,
        ));
        self.neutral = false;
    }

    /// Starts a note struck with a recorded pluck: `excitation` goes into the string as it
    /// is (both vibrations their share, scaled by `amplitude`), instead of the computed
    /// strike and the pick's click; `direct` is heard as it is, once, beside the string
    /// (the pick's own sound and the attack's transient, which the string must not ring
    /// with). At most four periods of the lowest pitch the string was made for are used.
    pub fn pluck_recorded(
        &mut self,
        frequency: f32,
        amplitude: f32,
        excitation: &[f32],
        direct: &[f32],
    ) {
        self.pluck_recorded_at(frequency, amplitude, 1.0, excitation, direct);
    }

    /// Like [`StringVoice::pluck_recorded`], the pluck played `speed` times as fast: a pluck
    /// recorded on another note, played by the ratio of this note's pitch to that one's,
    /// as a shorter string's pluck happens faster (its overtones then fall on this note's;
    /// at its own speed they would fall between them and be heard too loud). Between its
    /// samples it is interpolated linearly (it is far below the sample rate's half).
    pub fn pluck_recorded_at(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        excitation: &[f32],
        direct: &[f32],
    ) {
        let onset = crate::PRE_SECONDS * self.sample_rate;
        self.strike_recorded(
            frequency,
            amplitude,
            speed,
            (
                onset,
                crate::plucks::LOOP_TOP,
                PluckColour::default(),
                Damping::Ringing,
            ),
            (excitation, direct),
            (crate::PRE_SECONDS, None),
        );
    }

    /// Like [`StringVoice::pluck_recorded_at`] with a pluck of a set: lined up on its
    /// note's attack, [`crate::RecordedPluck::onset`] samples in (not
    /// [`crate::PRE_SECONDS`]), so the attack still comes [`crate::PRE_SECONDS`] after it
    /// starts; its loop part rings as high as its set was cut
    /// ([`crate::RecordedPluck::sped_top`]), coloured by `colour`.
    pub fn pluck_recorded_onset(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        pluck: &crate::RecordedPluck,
        colour: PluckColour,
    ) {
        self.strike_recorded(
            frequency,
            amplitude,
            speed,
            (pluck.onset, pluck.sped_top, colour, Damping::Ringing),
            (&pluck.excitation, &pluck.direct),
            (crate::PRE_SECONDS, None),
        );
    }

    /// Like [`StringVoice::pluck_recorded_onset`], but palm-muted: the recorded strike is
    /// kept and the hand at the bridge damps the string. On an acoustic this avoids the
    /// computed strike's full-scale click; a magnetic pickup's fitted palm strike remains
    /// available through [`StringVoice::pluck`].
    pub fn pluck_recorded_onset_palm(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        pluck: &crate::RecordedPluck,
        colour: PluckColour,
    ) {
        self.strike_recorded(
            frequency,
            amplitude,
            speed,
            (pluck.onset, pluck.sped_top, colour, Damping::PalmMuted),
            (&pluck.excitation, &pluck.direct),
            (crate::PRE_SECONDS, None),
        );
    }

    /// Like [`StringVoice::pluck_recorded_onset_palm`] with two takes at once, each with
    /// its amplitude, both at `speed`: a palm mute between a set's light and heavy takes
    /// (see [`crate::PluckSet::palm`]), as hard as the palm-mute knob says.
    pub fn pluck_recorded_onset_palm_pair(
        &mut self,
        frequency: f32,
        speed: f32,
        [(first, first_amplitude), (second, second_amplitude)]: [(&crate::RecordedPluck, f32); 2],
        colour: PluckColour,
    ) {
        // The louder take leads; the other plays at its share of it.
        let ((lead, lead_amplitude), (other, other_amplitude)) =
            if second_amplitude > first_amplitude {
                ((second, second_amplitude), (first, first_amplitude))
            } else {
                ((first, first_amplitude), (second, second_amplitude))
            };
        let share = if lead_amplitude > 0.0 {
            other_amplitude / lead_amplitude
        } else {
            0.0
        };
        self.strike_recorded(
            frequency,
            lead_amplitude,
            speed,
            (lead.onset, lead.sped_top, colour, Damping::PalmMuted),
            (&lead.excitation, &lead.direct),
            (crate::PRE_SECONDS, (share > 0.0).then_some((other, share))),
        );
    }

    /// Like [`StringVoice::pluck_recorded_onset`], but a dead note: the recorded strike is
    /// kept and the fretting hand lying on the string stops it at once (only the strike's
    /// knock is heard). On an acoustic this avoids the computed strike's click, which a
    /// muted strum stacks on every string; a magnetic pickup's dead notes keep the
    /// computed strike through [`StringVoice::pluck`].
    pub fn pluck_recorded_onset_dead(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        pluck: &crate::RecordedPluck,
        colour: PluckColour,
    ) {
        self.strike_recorded(
            frequency,
            amplitude,
            speed,
            (pluck.onset, pluck.sped_top, colour, Damping::Dead),
            (&pluck.excitation, &pluck.direct),
            (crate::PRE_SECONDS, None),
        );
    }

    /// Like [`StringVoice::pluck_recorded_onset`] for a note played live (a monitored MIDI
    /// input), which no look-ahead can start early: the pluck starts [`LIVE_LEAD`] before
    /// its attack (the attack's first moment kept), not [`crate::PRE_SECONDS`], so it is
    /// heard at once.
    pub fn pluck_recorded_live(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        pluck: &crate::RecordedPluck,
        colour: PluckColour,
    ) {
        self.strike_recorded(
            frequency,
            amplitude,
            speed,
            (pluck.onset, pluck.sped_top, colour, Damping::Ringing),
            (&pluck.excitation, &pluck.direct),
            (LIVE_LEAD, None),
        );
    }

    /// Adds `air` (a stroke's air, lined up as a recorded pluck is: [`crate::PRE_SECONDS`]
    /// of build-up before the stroke) times `gain` to the direct part of the pluck just
    /// started, heard once beside the string (see [`crate::StrokeAir`]). As much as fits
    /// the room a direct part has (a quarter second); nothing without a recorded pluck.
    pub fn add_air(&mut self, air: &[f32], gain: f32) {
        if !(gain.is_finite() && gain > 0.0) {
            return;
        }
        let skip = self.air_skip;
        let (buffer, length) = match &mut self.pending {
            Some(pending) => (&mut self.pending_direct, &mut pending.direct_len),
            None => (&mut self.direct, &mut self.direct_len),
        };
        let count = air.len().saturating_sub(skip).min(buffer.len());
        // Past the direct part's end the buffer holds an older one: cleared first.
        if count > *length {
            if let Some(stale) = buffer.get_mut(*length..count) {
                stale.fill(0.0);
            }
            *length = count;
        }
        for (to, x) in buffer.iter_mut().zip(air.iter().skip(skip)).take(count) {
            if x.is_finite() {
                *to += x * gain;
            }
        }
    }

    /// Starts a recorded pluck whose attack is `onset` samples in, its loop part cut above
    /// `sped_top` Hz when played faster, coloured by `colour`, the string damped as `damping`
    /// says (ringing, the palm's or a dead note's). With a `second` take, that one plays
    /// with it, lined up on its own attack and scaled by its share against the first.
    fn strike_recorded(
        &mut self,
        frequency: f32,
        amplitude: f32,
        speed: f32,
        (onset, sped_top, colour, damping): (f32, f32, PluckColour, Damping),
        (excitation, direct): (&[f32], &[f32]),
        (lead_seconds, second): (f32, Option<(&crate::RecordedPluck, f32)>),
    ) {
        let frequency = if frequency.is_finite() {
            frequency.clamp(8.0, self.sample_rate * 0.45)
        } else {
            return;
        };
        let amplitude = if amplitude.is_finite() {
            amplitude.clamp(0.0, 4.0)
        } else {
            0.0
        };
        // Never slower than fits the room made for it: a pluck cut off is a step.
        let room = self.direct.len().max(1) as f32;
        let longest = second.map_or(0, |(take, _)| take.excitation.len().max(take.direct.len()));
        let slowest = (excitation.len().max(direct.len()).max(longest) as f32 / room).max(0.25);
        let speed = if speed.is_finite() {
            speed.clamp(slowest, 4.0)
        } else {
            1.0
        };
        let rate = self.sample_rate;
        // A new pitch on a vibrating string waits while the old note fades out, then
        // starts on a still string (see [`Pending`]); the pluck is lined up so its note
        // still comes on time, the wait taken from its build-up.
        // On a vibrating string the old note rings on until shortly before the new one: the
        // pluck starts [`RESTRIKE_LEAD`] before its attack, not the whole build-up before
        // (from then on, the old note was cut short: choppy fast runs,
        // 2026-11-28). A new pitch fades the old note out over the contact before that.
        let lead = lead_seconds.clamp(0.0, crate::PRE_SECONDS) * rate;
        let wait = if self.sounding || self.pending.is_some() {
            (lead - RESTRIKE_LEAD * rate).max(0.0) as usize
        } else {
            0
        };
        let fade = (CONTACT_SECONDS * rate).ceil() as usize;
        let onset = if onset.is_finite() {
            onset.max(0.0)
        } else {
            crate::PRE_SECONDS * rate
        };
        let onset_out = (lead - wait as f32).max(0.0);
        // Played faster, the loop part keeps to its own band (the string rings only below
        // twice its loop top, where the model's overtones sit where the real ones do); the
        // direct part is band-limited before it is sped up, or its top would fold down.
        // (2026-11-28: a picked low E at fret 12, its fret-5 pluck 1.5 times as fast, rang
        // with 15-20 dB more above 3 kHz than its neighbours: a crackle inside the note.)
        let loop_band = if sped_top.is_finite() && sped_top > 0.0 {
            sped_top
        } else {
            2.0 * crate::plucks::LOOP_TOP
        };
        let mut excitation_len = carry(
            &mut self.carried,
            excitation,
            speed,
            (onset, onset_out),
            (loop_band, rate),
            1.0,
            0,
        );
        let direct_out = if wait > 0 {
            &mut self.pending_direct
        } else {
            &mut self.direct
        };
        let mut direct_len = carry(
            direct_out,
            direct,
            speed,
            (onset, onset_out),
            (ANTI_ALIAS * rate, rate),
            amplitude,
            0,
        );
        if let Some((take, share)) = second {
            let share = if share.is_finite() {
                share.clamp(0.0, 16.0)
            } else {
                0.0
            };
            let take_onset = if take.onset.is_finite() {
                take.onset.max(0.0)
            } else {
                crate::PRE_SECONDS * rate
            };
            excitation_len = carry(
                &mut self.carried,
                &take.excitation,
                speed,
                (take_onset, onset_out),
                (loop_band, rate),
                share,
                excitation_len,
            );
            direct_len = carry(
                direct_out,
                &take.direct,
                speed,
                (take_onset, onset_out),
                (ANTI_ALIAS * rate, rate),
                amplitude * share,
                direct_len,
            );
        }
        let db = |value: f32| {
            if value.is_finite() {
                value.clamp(-24.0, 24.0)
            } else {
                0.0
            }
        };
        let (lift, presence, tone) = (db(colour.lift), db(colour.presence), db(colour.tone));
        if lift.abs() > 0.01 || presence.abs() > 0.01 || tone.abs() > 0.01 {
            let direct = if wait > 0 {
                &mut self.pending_direct
            } else {
                &mut self.direct
            };
            for part in [
                self.carried.get_mut(..excitation_len),
                direct.get_mut(..direct_len),
            ]
            .into_iter()
            .flatten()
            {
                let mut shelf = Biquad::shelf(rate, LIFT_CORNER, lift, true);
                let mut bell = Biquad::peaking(rate, PRESENCE_AT, PRESENCE_Q, presence);
                let mut even = Biquad::shelf(rate, TONE_CORNER, tone, true);
                for x in part.iter_mut() {
                    *x = even.process(bell.process(shelf.process(*x)));
                }
            }
        }
        self.air_skip = wait;
        let start = Pending {
            frequency,
            amplitude,
            damping,
            excitation_len,
            direct_len,
            wait,
            fade_from: wait.saturating_sub(fade),
            fading: None,
            elapsed: 0,
        };
        // (A pluck already waiting gives way to this one, which waits from now.)
        if wait == 0 {
            self.pending = None;
            self.start_recorded(start);
        } else {
            self.pending = Some(start);
        }
    }

    /// The waiting pluck, if any, once `self.pending`'s time has come: the old note fades
    /// out (a new pitch) from `fade_from` on, and the pluck starts at `wait` (and once the
    /// fade is through).
    fn advance_pending(&mut self) {
        let Some(mut pending) = self.pending else {
            return;
        };
        let fade = (CONTACT_SECONDS * self.sample_rate).ceil() as usize;
        let new_pitch = (pending.frequency / self.frequency.max(1.0) - 1.0).abs() > PITCH_CHANGE;
        if pending.fading.is_none() && pending.elapsed >= pending.fade_from {
            if new_pitch && self.sounding {
                for string in &mut self.loops {
                    string.strike(FADED, 0, |_| 0.0);
                }
                self.direct_fade = 1.0 / fade.max(1) as f32;
            }
            pending.fading = Some(pending.elapsed);
        }
        let faded = pending
            .fading
            .is_some_and(|from| pending.elapsed >= from.saturating_add(fade));
        if pending.elapsed >= pending.wait && (faded || !new_pitch || !self.sounding) {
            self.pending = None;
            self.start_recorded(pending);
        } else {
            self.pending = Some(pending);
        }
    }

    /// Starts a recorded pluck (in `carried`, its direct part in `direct`, or in
    /// `pending_direct` after a wait): `start.elapsed - start.wait` samples of it have
    /// gone by already.
    fn start_recorded(&mut self, start: Pending) {
        let skip = start.elapsed.saturating_sub(start.wait);
        if start.wait > 0 {
            // A new pitch: the old note has faded out and the string starts still. Only the
            // string: the filters after it run on (reset, their settling tail would step).
            // The same pitch strikes the vibrating string (see `contact`).
            if (start.frequency / self.frequency.max(1.0) - 1.0).abs() > PITCH_CHANGE {
                for string in &mut self.loops {
                    string.clear();
                }
                self.sounding = false;
            }
            std::mem::swap(&mut self.direct, &mut self.pending_direct);
        }
        self.bend = 0.0;
        self.slid = None;
        self.climbed = 0.0;
        self.frequency = start.frequency;
        self.design_dispersion();
        self.set_damping(start.damping, true);
        self.choose_mix();
        self.level = self.level_target;
        self.tension = Tension::default();
        self.pick.clear();
        let (low_cut, tone) = crate::plucks::neutral_filters(self.sample_rate, LOW_CUT_Q);
        self.low_cut = self.low_cut.retuned(low_cut);
        self.tone = self.tone.retuned(tone);
        self.neutral = true;
        self.update(self.strike_glide());
        // On a vibrating string the pickup glides to the new note's spot (fixed spots move
        // it with the fret): a jump of its comb under the ringing note is a click.
        self.retune_pickup(!self.sounding);
        let shares = [1.0 - 0.5 * self.model.second, self.model.second];
        let contact = self.contact();
        // The pluck fades in where it starts: it was cut from a longer signal (and after a
        // wait it starts further in), so it may start away from zero, a step at every
        // pluck (inside the build-up before the note, so unheard otherwise).
        let fade_in = ((PLUCK_FADE_IN * self.sample_rate) as usize).max(1);
        let faded = |position: usize| {
            if position >= fade_in {
                1.0
            } else {
                (0.5 * PI * position as f32 / fade_in as f32).sin().powi(2)
            }
        };
        let carried = &self.carried;
        let count = start.excitation_len.saturating_sub(skip);
        for (string, share) in self.loops.iter_mut().zip(shares) {
            let strength = start.amplitude * share;
            string.strike_recorded(contact, count, |position| {
                carried
                    .get(position.saturating_add(skip))
                    .copied()
                    .unwrap_or(0.0)
                    * strength
                    * faded(position)
            });
        }
        self.direct_at = skip;
        self.direct_len = start.direct_len;
        // Started further in, the direct part fades in too (it starts from zero otherwise).
        (self.direct_gain, self.direct_fade) = if skip > 0 {
            (0.0, -1.0 / fade_in as f32)
        } else {
            (1.0, 0.0)
        };
        self.peak = self.peak.max(start.amplitude);
        self.sounding = start.amplitude > 0.0 || self.sounding;
    }

    /// Bends the sounding note by `cents` (bends, slides, vibrato, whammy). The pitch
    /// glides there over the next rendered block.
    pub fn set_bend(&mut self, cents: f32) {
        if cents.is_finite() {
            self.bend = cents.clamp(-4_800.0, 4_800.0);
        }
    }

    /// Like [`StringVoice::set_bend`], the pitch moved by a finger sliding on the string: as
    /// it climbs, it rubs off highs. Without that every overtone the string holds goes up
    /// with the pitch at its full strength: a bass's slide from the open string to fret 16
    /// (2.5 times the pitch) turned its middle into treble, 30 dB more at 1.5-3 kHz, and
    /// the note it reached rang on with it (2026-12-25). Only a new highest point rubs, so a
    /// vibrato on a slid note does not wear it down.
    pub fn set_slide(&mut self, cents: f32) {
        self.set_bend(cents);
        let highest = self.slid.unwrap_or(self.bend);
        self.climbed += (self.bend - highest).max(0.0);
        self.slid = Some(highest.max(self.bend));
    }

    /// Ends the note.
    pub fn release(&mut self, release: Release) {
        let damping = match release {
            Release::Natural if self.damping == Damping::PalmMuted => Damping::PalmReleased,
            Release::Natural => Damping::Released,
            Release::Damped => Damping::Damped,
        };
        // A dead note stays dead.
        if self.damping != Damping::Dead {
            self.set_damping(damping, false);
        }
    }

    /// Stops the string quickly (playback stopped or jumped).
    pub fn silence(&mut self) {
        self.pending = None;
        self.set_damping(Damping::Damped, false);
    }

    /// Sets the output gain (a fade); it glides there over the next block.
    pub fn set_level(&mut self, level: f32) {
        if level.is_finite() {
            self.level_target = level.clamp(0.0, 4.0);
        }
    }

    /// Adds the next `out.len()` samples of the string to `out`.
    pub fn render(&mut self, out: &mut [f32]) {
        self.advance_pending();
        if let Some(pending) = &mut self.pending {
            pending.elapsed = pending.elapsed.saturating_add(out.len());
        }
        if !self.sounding || out.is_empty() {
            return;
        }
        self.tension.settle(out.len(), self.sample_rate);
        self.settle(out.len());
        self.rub = SLIDE_RUB_DB * self.climbed / 1_200.0 * self.sample_rate / out.len() as f32;
        self.climbed = 0.0;
        self.update(out.len());
        self.rub = 0.0;
        self.retune_pickup(false);
        let pickup = self.model.pickup;
        let blend = self.model.pickup_blend;
        let level_step = (self.level_target - self.level) / out.len() as f32;
        let second = self.model.second > 0.0;
        let (bridge, mix_gain) = (self.mix, self.mix_gain);
        let picking = self.pick.is_active();
        let mut peak = 0.0_f32;
        for sample in out.iter_mut() {
            let [first_loop, second_loop] = &mut self.loops;
            let Some(mut swing) = first_loop.step() else {
                // A broken value mutes the string instead of breaking playback.
                self.mute();
                return;
            };
            if second {
                let Some(other) = second_loop.step() else {
                    self.mute();
                    return;
                };
                swing += other;
            }
            let force = (swing - self.last) * self.bridge_scale;
            self.last = swing;
            let click = if picking { self.pick.next() } else { 0.0 };
            let heard = self.pickup.process(
                pickup,
                blend,
                swing * (1.0 - bridge) + force * bridge + click,
            );
            self.level += level_step;
            let out_sample = self
                .tone
                .process(self.low_cut.process(self.dc.process(heard)))
                * self.level
                * self.model.level
                * mix_gain;
            let out_sample = if self.direct_at < self.direct_len {
                let direct = self.direct.get(self.direct_at).copied().unwrap_or(0.0);
                self.direct_at = self.direct_at.saturating_add(1);
                let gain = self.direct_gain;
                self.direct_gain = (gain - self.direct_fade).clamp(0.0, 1.0);
                out_sample + direct * gain * self.level
            } else {
                out_sample
            };
            peak = peak.max(out_sample.abs());
            *sample += out_sample;
        }
        self.level = self.level_target;
        self.peak = peak.max(self.peak * 0.5);
        // Never silent while a strike is still going in (a recorded pluck may start quiet).
        if self.peak < SILENCE
            && !self.loops.iter().any(Loop::striking)
            && self.direct_at >= self.direct_len
        {
            self.mute();
        }
    }

    /// Silence at once, nothing left in the loops.
    fn mute(&mut self) {
        for string in &mut self.loops {
            string.clear();
        }
        self.dc.reset();
        self.pick.clear();
        self.tension = Tension::default();
        self.pickup.clear();
        self.low_cut.reset();
        self.tone.reset();
        self.direct_len = 0;
        self.last = 0.0;
        self.peak = 0.0;
        self.sounding = false;
    }

    /// The pitch's offset from the note, in cents: the bend and the sharp start of a pluck.
    fn cents(&self) -> f32 {
        self.bend + self.tension.cents()
    }

    /// Chooses the bridge mix for the damping now: a palm-muted or dead note on a string
    /// with a pickup is heard through the palm's, levelled to sound as loud as the ringing
    /// mix around [`PALM_BRIDGE_LEVEL_AT`].
    fn choose_mix(&mut self) {
        let muted = matches!(
            self.damping,
            Damping::PalmMuted | Damping::PalmReleased | Damping::Dead
        );
        let (ringing, palm) = (self.model.bridge, self.model.palm_bridge);
        (self.mix, self.mix_gain) = if muted && self.model.pickup != Pickup::None && palm != ringing
        {
            let level = |bridge: f32| self.mix_level(bridge);
            (palm, level(ringing) / level(palm).max(1e-6))
        } else {
            (ringing, 1.0)
        };
    }

    /// How loud the mix `bridge` is at [`PALM_BRIDGE_LEVEL_AT`]: the swing's share and the
    /// force's (a quarter period later, scaled to the swing at [`BRIDGE_AT`]) added.
    fn mix_level(&self, bridge: f32) -> f32 {
        let force = (PI * PALM_BRIDGE_LEVEL_AT / self.sample_rate).sin()
            / (PI * BRIDGE_AT / self.sample_rate).sin().max(1e-6);
        (1.0 - bridge).hypot(bridge * force)
    }

    /// What a strike leaves of the vibration: [`PICK_CONTACT`] of a vibrating string, all
    /// of a still one (nothing to take down, and its strike goes in exactly as it is).
    fn contact(&self) -> f32 {
        if self.sounding { PICK_CONTACT } else { 1.0 }
    }

    /// How long a strike's new pitch takes to arrive: at once on a still string, over the
    /// pick's contact on a vibrating one (the loop's length jumping under the wave it holds
    /// is a step in it, heard as a click every period).
    fn strike_glide(&self) -> usize {
        if self.sounding {
            (CONTACT_SECONDS * self.sample_rate) as usize
        } else {
            0
        }
    }

    fn glide_samples(&self) -> usize {
        (LEGATO_GLIDE * self.sample_rate) as usize
    }

    /// The 60 dB decay times (fundamental, harmonics around 2 kHz) of `damping` at the
    /// current pitch.
    fn damping_values(&self, damping: Damping) -> (f32, f32) {
        match damping {
            Damping::Ringing => (self.ringing_sustain(), self.model.brilliance),
            Damping::PalmMuted => self.palm_values(),
            Damping::Released => RELEASED,
            Damping::PalmReleased => {
                let (decay, high_decay) = self.palm_values();
                (decay.min(RELEASED.0), high_decay.min(RELEASED.1))
            }
            Damping::Damped => (0.04, 0.01),
            Damping::Dead => (0.015, 0.005),
        }
    }

    /// How long the note rings (60 dB, its fundamental): shorter on a fretted string.
    fn ringing_sustain(&self) -> f32 {
        let sustain = self.model.sustain_at(self.frequency);
        if self.fretted() {
            sustain * self.model.fretted_sustain
        } else {
            sustain
        }
    }

    /// The palm mute's decay times at the current pitch (never longer than the string rings
    /// open).
    fn palm_values(&self) -> (f32, f32) {
        let (low, high) = PALM_DECAY_RANGE;
        let decay = (self.palm(PALM_DECAY) * (PALM_DECAY_AT / self.frequency.max(8.0)).sqrt())
            .clamp(low, high)
            .min(self.ringing_sustain());
        (decay, self.palm(PALM_HIGH_DECAY).min(self.model.brilliance))
    }

    /// The value between `(light, heavy)` that the palm-mute knob sets (on a log scale).
    fn palm(&self, (light, heavy): (f32, f32)) -> f32 {
        let amount = self.model.palm_mute.clamp(0.0, 1.0);
        light * (heavy / light).powf(amount)
    }

    /// Sets how the string is damped, at once or settling over a few milliseconds.
    fn set_damping(&mut self, damping: Damping, now: bool) {
        self.damping = damping;
        if now {
            let (decay, high_decay) = self.damping_values(damping);
            self.decay = decay;
            self.high_decay = high_decay;
        }
    }

    /// Moves the damping toward its target over `samples`.
    fn settle(&mut self, samples: usize) {
        let (decay, high_decay) = self.damping_values(self.damping);
        let share = 1.0 - (-(samples as f32) / (DAMPING_SETTLE * self.sample_rate)).exp();
        // Decay times move on a log scale, so long and short meet evenly; they snap to
        // the target once close, so the loss filter is not designed again and again.
        let glide = |now: f32, target: f32| {
            let next = (now.ln() + (target.ln() - now.ln()) * share).exp();
            if (next / target - 1.0).abs() < 0.01 {
                target
            } else {
                next
            }
        };
        self.decay = glide(self.decay.max(1e-4), decay);
        self.high_decay = glide(self.high_decay.max(1e-4), high_decay);
    }

    /// Points the pickup's comb at the current pitch (bend included): at once for a new
    /// note, gliding for a bend.
    fn retune_pickup(&mut self, jump: bool) {
        let frequency = (self.frequency * (self.cents() / 1200.0).exp2()).max(8.0);
        // A bend raises the tension of the same length of string; a sliding finger shortens
        // it, so the pickup is a larger share of it all the way, not only from the landing
        // on (where the comb jumped: a click, 2026-12-25).
        let fretted = if self.slid.is_some() {
            self.frequency * (self.bend / 1200.0).exp2()
        } else {
            self.frequency
        };
        self.pickup.retune(
            self.sample_rate / frequency,
            [self.model.pickup_position, self.model.second_pickup].map(|at| self.spot(at, fretted)),
            jump,
        );
    }

    /// Retunes both loops for the current pitch and damping; their delays glide to the new
    /// values over `glide` samples (at once if 0).
    fn update(&mut self, glide: usize) {
        let cents = self.cents() + self.stretch_tuning;
        let frequency = (self.frequency * (cents / 1200.0).exp2()).max(8.0);
        // A sliding finger takes the highs down faster (see [`StringVoice::set_slide`]).
        let rub = self.rub;
        let rubbed = |decay: f32| {
            if rub > 0.0 {
                60.0 / (60.0 / decay.max(1e-4) + rub)
            } else {
                decay
            }
        };
        let first = Tuning {
            frequency,
            decay: self.decay,
            high_decay: rubbed(self.high_decay),
            // The inharmonicity's allpasses, or (without one) the plain stiffness knobs.
            stiffness: if self.model.inharmonicity > 0.0 {
                self.dispersion
            } else {
                self.model.stiffness
            },
            stages: if self.model.inharmonicity > 0.0 {
                MAX_STIFFNESS_STAGES
            } else {
                self.model.stiffness_stages
            },
            // The palm's shelf (flat up to the kept harmonics) on bright strings; a dark
            // string's own loss already takes its top harder than the shelf would. A
            // ringing string's treble shelf, if the model has one.
            corner: if self.palm_muted() {
                if self.model.brilliance > PALM_SHELF_BRILLIANCE {
                    frequency * self.palm(PALM_KEEPS)
                } else {
                    0.0
                }
            } else {
                self.model.treble_corner
            },
            sections: if self.palm_muted() { PALM_SECTIONS } else { 1 },
        };
        // The second vibration: a little detuned (half each way would move the heard
        // pitch; the first stays exact), and it gives its energy to the bridge sooner.
        let second = Tuning {
            frequency: frequency * (self.model.detune / 1200.0).exp2(),
            decay: self.decay * SECOND_DECAY,
            high_decay: rubbed(
                self.high_decay
                    * if self.model.pickup == Pickup::None {
                        SECOND_HIGH_DECAY_AT_BRIDGE
                    } else {
                        SECOND_HIGH_DECAY
                    },
            ),
            ..first
        };
        let [first_loop, second_loop] = &mut self.loops;
        first_loop.update(self.sample_rate, first, glide);
        second_loop.update(self.sample_rate, second, glide);
    }

    /// Adds one period of the fundamental alone to the vibrating string. It starts and ends
    /// at zero: a tap's one period (see [`StringVoice::excite`]) starts and ends in a step,
    /// which goes round the loop as a click every period.
    fn push(&mut self, amplitude: f32) {
        let shares = [1.0 - 0.5 * self.model.second, self.model.second];
        for (string, share) in self.loops.iter_mut().zip(shares) {
            let period = (string.full_period().round() as usize).max(2);
            string.strike(1.0, period, |position| {
                amplitude * share * (TAU * position as f32 / period as f32).sin()
            });
        }
        self.peak = self.peak.max(amplitude);
    }

    /// Adds one period of excitation to the string, after scaling what vibrates by
    /// `contact`: the picking hand's strike at the pick position, a blend of a sharp pulse
    /// and a rounded triangle (the model's softness), rounded above a frequency set by
    /// `hardness` (0 to 1), with `noise` mixed in. The second vibration gets its share.
    fn excite(&mut self, amplitude: f32, hardness: f32, contact: f32, noise: f32) {
        let split = self.spot(self.model.pick_position, self.frequency);
        let after = -split / (1.0 - split);
        let softness = self.model.softness;
        let cutoff = SOFTEST * (HARDEST / SOFTEST).powf(hardness.clamp(0.0, 1.0));
        let rounding = 1.0 - (-TAU * cutoff / self.sample_rate).exp();
        let shares = [1.0 - 0.5 * self.model.second, self.model.second];
        let mut source = self.noise;
        for (string, share) in self.loops.iter_mut().zip(shares) {
            // One whole period of the loop (its line and its filters), not only the line's
            // delay: the stiffness allpasses hold part of a low string's period (2026-11-28:
            // the strike squeezed into the line alone lost its pick position's notches).
            let period = (string.full_period().round() as usize).max(2);
            let mut smooth = 0.0_f32;
            let strength = amplitude * share;
            string.strike(contact, period, |position| {
                let x = position as f32 / period as f32;
                // Both shapes have no offset: the pulse's two levels balance, the triangle
                // (the string's shape when the pick lets go) is centred.
                let pulse = if x < split { 1.0 } else { after };
                let triangle = if x < split {
                    x / split
                } else {
                    (1.0 - x) / (1.0 - split)
                };
                let shape = pulse * (1.0 - softness) + (2.0 * triangle - 1.0) * softness;
                let raw = shape * (1.0 - noise) + source.next() * noise;
                smooth += (raw - smooth) * rounding;
                smooth * strength
            });
        }
        self.noise = source;
        self.peak = self.peak.max(amplitude);
        self.sounding = amplitude > 0.0 || self.sounding;
    }
}
