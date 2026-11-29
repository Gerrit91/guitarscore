//! The compressor block, in three types, all computed (nothing captured from a real unit):
//!
//! - **CA-76**, after the classic FET studio compressors of the late 1960s (the "1176"
//!   family): very fast, punchy, a little colored.
//! - **OC-3**, after the optical levelling amplifiers (the "LA-3A" family): a light cell
//!   that is slow to charge and slower to let go, so it evens a part out without being
//!   heard working. Two knobs, as on the original: Peak Reduction and Gain, plus a
//!   Compress/Limit switch.
//! - **GB-4**, after the VCA bus compressors of the large consoles (the "G Master Buss"
//!   family): clean, stepped controls, the glue on a mix or a drum kit.
//!
//! ```text
//!  in ─► input gain ─┬──────────────────────► × gain ─► color ─► output gain ─┬─► mix
//!                    └─► level ─► gain computer ─► attack / release ─┘            │
//!  in (dry) ──────────────────────────────────────────────────────────────────────┘
//! ```
//!
//! The CA-76:
//! - **Input** drives the signal into a fixed threshold, as on the original: more input,
//!   more compression. **Output** is the make-up gain.
//! - **Attack** 20 µs to 0.8 ms and **release** 50 ms to 1.1 s, in real time units. The
//!   release is program dependent: after compressing for a while it slows down (up to
//!   three times), so a sustained part breathes instead of pumping.
//! - **Ratio** 4, 8, 12 or 20 (each with its own threshold and knee: 4 soft and early, 20
//!   a hard limiter), or **All**: every ratio button pressed at once, the famous trick that
//!   pushes it into an aggressive, gritty over-compression.
//! - **Color:** the FET adds a little second harmonic, more the harder it works.
//!
//! The OC-3:
//! - **Peak Reduction** (the input gain) drives the signal into a fixed threshold, about
//!   3:1 with a wide knee; **Limit** makes it about 10:1 and harder, at the same
//!   threshold.
//! - The cell's timing is fixed: about 10 ms to clamp down, and a release in two stages:
//!   the first half of the reduction comes back in about 60 ms, the rest over a second or
//!   more, longer the longer it worked.
//!
//! The GB-4:
//! - **Threshold** (dBFS) and **Make-up**; **ratio** 2, 4 or 10, with a narrow knee.
//! - **Attack** 0.1 to 30 ms and **release** 0.1 to 1.2 s in the console's steps, or
//!   **Auto**: a fast release for short peaks and a slow one after a long squeeze.
//! - No color: a VCA stays clean.
//!
//! **Mix** blends the dry signal back in on every type (parallel compression inside one
//! chain). Stereo is linked: both sides are compressed by the louder one, so the image
//! stays.

use crate::filters::{DcBlocker, flushed};

/// The compressor's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompModel {
    /// The FET compressor (CA-76).
    #[default]
    Fet,
    /// The optical levelling amplifier (OC-3).
    Opto,
    /// The console's bus compressor (GB-4).
    Bus,
}

impl CompModel {
    /// Every type, in the order the chain window shows them.
    pub const ALL_MODELS: [CompModel; 3] = [CompModel::Fet, CompModel::Opto, CompModel::Bus];

    /// The type's name.
    pub fn label(self) -> &'static str {
        match self {
            CompModel::Fet => "CA-76",
            CompModel::Opto => "OC-3",
            CompModel::Bus => "GB-4",
        }
    }
}

/// The compressor's ratio buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompRatio {
    #[default]
    Four,
    Eight,
    Twelve,
    Twenty,
    /// All buttons in: harder than 20, its gain reduction overshooting, more color.
    All,
}

impl CompRatio {
    /// Every ratio, in the order the buttons sit.
    pub const ALL_RATIOS: [CompRatio; 5] = [
        CompRatio::Four,
        CompRatio::Eight,
        CompRatio::Twelve,
        CompRatio::Twenty,
        CompRatio::All,
    ];

    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            CompRatio::Four => "4",
            CompRatio::Eight => "8",
            CompRatio::Twelve => "12",
            CompRatio::Twenty => "20",
            CompRatio::All => "All",
        }
    }

    /// Ratio, threshold (dBFS), knee width (dB), how far the gain reduction overshoots,
    /// and how strongly the FET colors.
    fn curve(self) -> (f32, f32, f32, f32, f32) {
        match self {
            CompRatio::Four => (4.0, -20.0, 8.0, 1.0, 1.0),
            CompRatio::Eight => (8.0, -18.0, 6.0, 1.0, 1.0),
            CompRatio::Twelve => (12.0, -17.0, 4.0, 1.0, 1.1),
            CompRatio::Twenty => (20.0, -16.0, 2.0, 1.0, 1.2),
            CompRatio::All => (30.0, -18.0, 3.0, 1.35, 2.5),
        }
    }
}

/// The bus compressor's ratio switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BusRatio {
    Two,
    #[default]
    Four,
    Ten,
}

impl BusRatio {
    /// Every ratio, in the order the switch has them.
    pub const ALL_RATIOS: [BusRatio; 3] = [BusRatio::Two, BusRatio::Four, BusRatio::Ten];

    /// The switch position's label.
    pub fn label(self) -> &'static str {
        match self {
            BusRatio::Two => "2",
            BusRatio::Four => "4",
            BusRatio::Ten => "10",
        }
    }

    fn ratio(self) -> f32 {
        match self {
            BusRatio::Two => 2.0,
            BusRatio::Four => 4.0,
            BusRatio::Ten => 10.0,
        }
    }
}

/// The bus compressor's attack switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BusAttack {
    Ms0_1,
    Ms0_3,
    Ms1,
    Ms3,
    #[default]
    Ms10,
    Ms30,
}

impl BusAttack {
    /// Every step, fastest first.
    pub const ALL_STEPS: [BusAttack; 6] = [
        BusAttack::Ms0_1,
        BusAttack::Ms0_3,
        BusAttack::Ms1,
        BusAttack::Ms3,
        BusAttack::Ms10,
        BusAttack::Ms30,
    ];

    /// The step's label.
    pub fn label(self) -> &'static str {
        match self {
            BusAttack::Ms0_1 => ".1",
            BusAttack::Ms0_3 => ".3",
            BusAttack::Ms1 => "1",
            BusAttack::Ms3 => "3",
            BusAttack::Ms10 => "10",
            BusAttack::Ms30 => "30",
        }
    }

    /// The attack time, ms.
    pub fn ms(self) -> f32 {
        match self {
            BusAttack::Ms0_1 => 0.1,
            BusAttack::Ms0_3 => 0.3,
            BusAttack::Ms1 => 1.0,
            BusAttack::Ms3 => 3.0,
            BusAttack::Ms10 => 10.0,
            BusAttack::Ms30 => 30.0,
        }
    }
}

/// The bus compressor's release switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BusRelease {
    S0_1,
    S0_3,
    S0_6,
    S1_2,
    /// Program dependent: fast after short peaks, slow after a long squeeze.
    #[default]
    Auto,
}

impl BusRelease {
    /// Every step, fastest first, then Auto.
    pub const ALL_STEPS: [BusRelease; 5] = [
        BusRelease::S0_1,
        BusRelease::S0_3,
        BusRelease::S0_6,
        BusRelease::S1_2,
        BusRelease::Auto,
    ];

    /// The step's label.
    pub fn label(self) -> &'static str {
        match self {
            BusRelease::S0_1 => ".1",
            BusRelease::S0_3 => ".3",
            BusRelease::S0_6 => ".6",
            BusRelease::S1_2 => "1.2",
            BusRelease::Auto => "Auto",
        }
    }

    /// The release time, ms (`None`: Auto).
    pub fn ms(self) -> Option<f32> {
        match self {
            BusRelease::S0_1 => Some(100.0),
            BusRelease::S0_3 => Some(300.0),
            BusRelease::S0_6 => Some(600.0),
            BusRelease::S1_2 => Some(1_200.0),
            BusRelease::Auto => None,
        }
    }
}

/// The knobs of a compressor block. Which ones apply depends on its `model`: the CA-76
/// reads input, output, attack, release and ratio; the OC-3 input (its Peak Reduction),
/// output (its Gain) and `limit`; the GB-4 the threshold, output (its Make-up) and the
/// bus switches. Every type reads `mix`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorKnobs {
    pub model: CompModel,
    /// The input gain in dB: how hard the signal is driven into the threshold.
    pub input_db: f32,
    /// The output (make-up) gain in dB.
    pub output_db: f32,
    /// Attack in ms (0.02 to 0.8).
    pub attack_ms: f32,
    /// Release in ms (50 to 1100).
    pub release_ms: f32,
    pub ratio: CompRatio,
    /// The share of the compressed signal, 0 dry to 1 only compressed.
    pub mix: f32,
    /// The OC-3's Limit switch (off: Compress).
    pub limit: bool,
    /// The GB-4's threshold, dBFS.
    pub threshold_db: f32,
    pub bus_ratio: BusRatio,
    pub bus_attack: BusAttack,
    pub bus_release: BusRelease,
}

impl Default for CompressorKnobs {
    fn default() -> Self {
        CompressorKnobs {
            model: CompModel::Fet,
            input_db: 0.0,
            output_db: 0.0,
            attack_ms: 0.3,
            release_ms: 300.0,
            ratio: CompRatio::Four,
            mix: 1.0,
            limit: false,
            threshold_db: -12.0,
            bus_ratio: BusRatio::Four,
            bus_attack: BusAttack::Ms10,
            bus_release: BusRelease::Auto,
        }
    }
}

/// How long compression must last (time constant, seconds) before the release slows.
const SUSTAIN_SECONDS: f32 = 0.8;
/// How much the release slows after long compression.
const RELEASE_SLOWDOWN: f32 = 2.0;
/// The FET's second harmonic at 20 dB of gain reduction (a share of the signal).
const COLOR: f32 = 0.04;
/// The opto cell: how fast it clamps down, how fast the first half of its reduction comes
/// back, how slowly its memory charges, and how long the rest takes (ms; longer after a
/// long squeeze, by `RELEASE_SLOWDOWN`).
const OPTO_ATTACK_MS: f32 = 10.0;
const OPTO_FAST_RELEASE_MS: f32 = 60.0;
const OPTO_CHARGE_MS: f32 = 400.0;
const OPTO_SLOW_RELEASE_MS: f32 = 1_000.0;
/// The bus compressor's Auto release: its fast stage, and how slowly its slow stage
/// charges and lets go (ms).
const AUTO_FAST_RELEASE_MS: f32 = 100.0;
const AUTO_CHARGE_MS: f32 = 300.0;
const AUTO_SLOW_RELEASE_MS: f32 = 1_200.0;
/// The share of the reduction a two-stage release holds in its slow stage.
const SLOW_SHARE: f32 = 0.5;
/// The opto's color: a trace of second harmonic (a share of the FET's).
const OPTO_COLOR: f32 = 0.25;

/// One compressor (both sides, linked).
#[derive(Debug, Clone)]
pub(crate) struct Compressor {
    rate: f32,
    knobs: CompressorKnobs,
    input: f32,
    output: f32,
    attack: f32,
    release: f32,
    /// A two-stage release's slow stage: how fast it charges and lets go.
    charge: f32,
    slow_release: f32,
    sustain_rate: f32,
    /// The gain reduction now, in dB (0 or below), and how long it has lasted (0 to 1).
    reduction: f32,
    sustain: f32,
    /// A two-stage release: its fast stage (which follows the curve) and its slow one
    /// (which holds part of the reduction); the deeper of the two applies.
    fast: f32,
    slow: f32,
    /// The deepest reduction since it was last read, in dB (for a meter).
    deepest: f32,
    dc: [DcBlocker; 2],
}

impl Compressor {
    /// A compressor for `sample_rate` with `knobs`. Allocates nothing.
    pub(crate) fn new(sample_rate: f32, knobs: CompressorKnobs) -> Self {
        let rate = sample_rate.max(1.0);
        let mut compressor = Compressor {
            rate,
            knobs,
            input: 1.0,
            output: 1.0,
            attack: 0.0,
            release: 0.0,
            charge: 0.0,
            slow_release: 0.0,
            sustain_rate: 1.0 - (-1.0 / (SUSTAIN_SECONDS * rate)).exp(),
            reduction: 0.0,
            sustain: 0.0,
            fast: 0.0,
            slow: 0.0,
            deepest: 0.0,
            dc: [DcBlocker::new(rate), DcBlocker::new(rate)],
        };
        compressor.set_knobs(knobs);
        compressor
    }

    /// New knob values (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: CompressorKnobs) {
        let db = |db: f32| 10.0_f32.powf(db / 20.0);
        self.input = match knobs.model {
            CompModel::Fet | CompModel::Opto => db(knobs.input_db),
            CompModel::Bus => 1.0,
        };
        self.output = db(knobs.output_db);
        let coefficient = |ms: f32| (-1.0 / (ms.max(0.001) * 0.001 * self.rate)).exp();
        let (attack, release, charge, slow_release) = match knobs.model {
            CompModel::Fet => (knobs.attack_ms, knobs.release_ms, 1.0, 1.0),
            CompModel::Opto => (
                OPTO_ATTACK_MS,
                OPTO_FAST_RELEASE_MS,
                OPTO_CHARGE_MS,
                OPTO_SLOW_RELEASE_MS,
            ),
            CompModel::Bus => match knobs.bus_release.ms() {
                Some(release) => (knobs.bus_attack.ms(), release, 1.0, 1.0),
                None => (
                    knobs.bus_attack.ms(),
                    AUTO_FAST_RELEASE_MS,
                    AUTO_CHARGE_MS,
                    AUTO_SLOW_RELEASE_MS,
                ),
            },
        };
        self.attack = coefficient(attack);
        self.release = coefficient(release);
        self.charge = coefficient(charge);
        self.slow_release = coefficient(slow_release);
        if knobs.model != self.knobs.model {
            self.reset();
        }
        self.knobs = knobs;
    }

    /// Silence in its detector and filters.
    pub(crate) fn reset(&mut self) {
        self.reduction = 0.0;
        self.sustain = 0.0;
        self.fast = 0.0;
        self.slow = 0.0;
        for dc in &mut self.dc {
            dc.reset();
        }
    }

    /// The deepest gain reduction (dB, 0 or below) since the last call.
    pub(crate) fn take_deepest(&mut self) -> f32 {
        std::mem::take(&mut self.deepest)
    }

    /// Ratio, threshold (dBFS), knee width (dB) and how far the reduction overshoots.
    fn shape(&self) -> (f32, f32, f32, f32) {
        match self.knobs.model {
            CompModel::Fet => {
                let (ratio, threshold, knee, overshoot, _) = self.knobs.ratio.curve();
                (ratio, threshold, knee, overshoot)
            }
            CompModel::Opto if self.knobs.limit => (10.0, -20.0, 6.0, 1.0),
            CompModel::Opto => (3.0, -20.0, 12.0, 1.0),
            CompModel::Bus => (
                self.knobs.bus_ratio.ratio(),
                self.knobs.threshold_db,
                3.0,
                1.0,
            ),
        }
    }

    /// The static curve: the gain reduction (dB, 0 or below) for a level of `level_db`.
    fn target(&self, level_db: f32) -> f32 {
        let (ratio, threshold, knee, overshoot) = self.shape();
        let over = level_db - threshold;
        let slope = 1.0 / ratio - 1.0;
        let reduction = if 2.0 * over < -knee {
            0.0
        } else if 2.0 * over <= knee {
            slope * (over + knee / 2.0).powi(2) / (2.0 * knee.max(1e-3))
        } else {
            slope * over
        };
        reduction * overshoot
    }

    /// Whether the release comes back in two stages (the opto cell, the bus's Auto).
    fn two_stage(&self) -> bool {
        match self.knobs.model {
            CompModel::Fet => false,
            CompModel::Opto => true,
            CompModel::Bus => self.knobs.bus_release == BusRelease::Auto,
        }
    }

    /// The gain reduction moved one sample toward `target`.
    fn follow(&mut self, target: f32) {
        if self.two_stage() {
            // The fast stage follows the curve; the slow one charges slowly toward part of
            // it and lets go slowly, slower still after a long squeeze.
            let fast = if target < self.fast {
                self.attack
            } else {
                self.release
            };
            self.fast = flushed(target + (self.fast - target) * fast);
            let held = target * SLOW_SHARE;
            let slow = if held < self.slow {
                self.charge
            } else {
                let slower = 1.0 + RELEASE_SLOWDOWN * self.sustain;
                self.slow_release.powf(1.0 / slower)
            };
            self.slow = flushed(held + (self.slow - held) * slow);
            self.reduction = self.fast.min(self.slow);
        } else {
            // Toward more reduction at the attack's speed, back at the release's, slower
            // after compressing for a while.
            let coefficient = if target < self.reduction {
                self.attack
            } else {
                let slower = 1.0 + RELEASE_SLOWDOWN * self.sustain;
                self.release.powf(1.0 / slower)
            };
            self.reduction = flushed(target + (self.reduction - target) * coefficient);
        }
    }

    /// How much second harmonic the type adds per dB of reduction (a share of `COLOR`).
    fn color(&self) -> f32 {
        match self.knobs.model {
            CompModel::Fet => self.knobs.ratio.curve().4,
            CompModel::Opto => OPTO_COLOR,
            CompModel::Bus => 0.0,
        }
    }

    /// One stereo sample through the compressor (`right` is ignored and copied when the
    /// signal is still mono).
    pub(crate) fn process(&mut self, left: f32, right: f32, stereo: bool) -> (f32, f32) {
        let right = if stereo { right } else { left };
        let (in_left, in_right) = (left * self.input, right * self.input);
        let level = in_left.abs().max(in_right.abs());
        let level_db = 20.0 * level.max(1e-9).log10();
        let target = self.target(level_db);
        self.follow(target);
        let working = if self.reduction < -3.0 { 1.0 } else { 0.0 };
        self.sustain += (working - self.sustain) * self.sustain_rate;
        self.deepest = self.deepest.min(self.reduction);
        let gain = 10.0_f32.powf(self.reduction / 20.0);
        let amount = COLOR * self.color() * (-self.reduction / 20.0).min(2.0);
        let mix = self.knobs.mix.clamp(0.0, 1.0);
        let [dc_left, dc_right] = &mut self.dc;
        let shape = |x: f32, dc: &mut DcBlocker| dc.process(x + amount * x * x);
        let wet_left = shape(in_left * gain, dc_left) * self.output;
        let wet_right = shape(in_right * gain, dc_right) * self.output;
        let out_left = left * (1.0 - mix) + wet_left * mix;
        let out_right = right * (1.0 - mix) + wet_right * mix;
        (out_left, out_right)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| level * (TAU * 220.0 * i as f32 / RATE).sin())
            .collect()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0_f32, |p, x| p.max(x.abs()))
    }

    fn run(knobs: CompressorKnobs, input: &[f32]) -> (Vec<f32>, Compressor) {
        let mut compressor = Compressor::new(RATE, knobs);
        let out = input
            .iter()
            .map(|&x| compressor.process(x, x, false).0)
            .collect();
        (out, compressor)
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn quiet_signals_pass_and_loud_ones_are_held_down_by_the_ratio() {
        // Well below the threshold: unchanged (but for the color, which needs reduction).
        let (quiet, _) = run(CompressorKnobs::default(), &sine(0.01, 24_000));
        assert!((peak(&quiet[12_000..]) - 0.01).abs() < 0.0005);
        // 20 dB over the threshold at 4:1 comes out about 15 dB down; at 20:1 about 19.
        for (ratio, expected) in [(CompRatio::Four, 15.0), (CompRatio::Twenty, 19.0)] {
            let (_, threshold, ..) = ratio.curve();
            let level = 10.0_f32.powf((threshold + 20.0) / 20.0);
            let knobs = CompressorKnobs {
                ratio,
                ..CompressorKnobs::default()
            };
            let (out, _) = run(knobs, &sine(level, 48_000));
            let reduction = db(level) - db(peak(&out[36_000..]));
            assert!(
                (reduction - expected).abs() < 2.0,
                "{ratio:?}: {reduction} dB, expected about {expected}"
            );
        }
    }

    #[test]
    fn more_input_more_compression_and_all_buttons_hit_hardest() {
        let input = sine(0.3, 48_000);
        let reduction = |knobs: CompressorKnobs| {
            let (_, mut compressor) = run(knobs, &input);
            -compressor.take_deepest()
        };
        let base = CompressorKnobs::default();
        let gentle = reduction(base);
        let driven = reduction(CompressorKnobs {
            input_db: 12.0,
            ..base
        });
        assert!(driven > gentle + 6.0, "{gentle} then {driven}");
        let all = reduction(CompressorKnobs {
            input_db: 12.0,
            ratio: CompRatio::All,
            ..base
        });
        let twenty = reduction(CompressorKnobs {
            input_db: 12.0,
            ratio: CompRatio::Twenty,
            ..base
        });
        assert!(all > twenty, "all buttons {all} against 20:1 {twenty}");
    }

    #[test]
    fn the_attack_lets_a_transient_through_and_the_release_recovers() {
        // A loud burst after silence: with a slow attack its first samples pass louder
        // than with a fast one.
        let mut burst = vec![0.0_f32; 4_800];
        burst.extend(sine(0.8, 4_800));
        let first = |attack_ms: f32| {
            let (out, _) = run(
                CompressorKnobs {
                    attack_ms,
                    ratio: CompRatio::Twenty,
                    ..CompressorKnobs::default()
                },
                &burst,
            );
            peak(&out[4_800..4_900])
        };
        assert!(
            first(0.8) > 1.3 * first(0.02),
            "{} {}",
            first(0.8),
            first(0.02)
        );
        // After the burst, the gain comes back: faster with a fast release.
        let recovered = |release_ms: f32| {
            let mut compressor = Compressor::new(
                RATE,
                CompressorKnobs {
                    release_ms,
                    ..CompressorKnobs::default()
                },
            );
            for x in sine(0.8, 9_600) {
                compressor.process(x, x, false);
            }
            for _ in 0..4_800 {
                compressor.process(0.0, 0.0, false);
            }
            compressor.reduction
        };
        assert!(recovered(50.0) > recovered(1_100.0), "fast recovers more");
    }

    #[test]
    fn mix_blends_the_dry_signal_back_and_stereo_stays_linked() {
        let input = sine(0.5, 24_000);
        let wet = |mix: f32| {
            let (out, _) = run(
                CompressorKnobs {
                    mix,
                    ratio: CompRatio::Twenty,
                    ..CompressorKnobs::default()
                },
                &input,
            );
            peak(&out[12_000..])
        };
        assert!(wet(0.0) > 0.49, "dry");
        assert!(wet(0.5) > wet(1.0) && wet(0.5) < wet(0.0));
        // A loud left and a quiet right: both are turned down alike.
        let mut compressor = Compressor::new(RATE, CompressorKnobs::default());
        let mut last = (0.0, 0.0);
        for x in sine(0.8, 24_000) {
            last = compressor.process(x, x * 0.1, true);
        }
        let _ = last;
        let (l, r) = compressor.process(0.8, 0.08, true);
        assert!((r / l - 0.1).abs() < 0.01, "linked: {l} {r}");
    }

    fn opto(limit: bool, input_db: f32) -> CompressorKnobs {
        CompressorKnobs {
            model: CompModel::Opto,
            limit,
            input_db,
            ..CompressorKnobs::default()
        }
    }

    fn bus(threshold_db: f32, bus_ratio: BusRatio, bus_release: BusRelease) -> CompressorKnobs {
        CompressorKnobs {
            model: CompModel::Bus,
            threshold_db,
            bus_ratio,
            bus_release,
            ..CompressorKnobs::default()
        }
    }

    /// The reduction (dB, 0 or below) after `loud` samples of a loud sine and then
    /// `quiet` of silence.
    fn reduction_after(knobs: CompressorKnobs, loud: usize, quiet: usize) -> f32 {
        let mut compressor = Compressor::new(RATE, knobs);
        for x in sine(0.8, loud) {
            compressor.process(x, x, false);
        }
        for _ in 0..quiet {
            compressor.process(0.0, 0.0, false);
        }
        compressor.reduction
    }

    #[test]
    fn the_opto_clamps_slowly_and_limit_holds_harder_than_compress() {
        // Its attack is about 10 ms: a millisecond into a loud burst it has barely
        // started, after 100 ms it is down.
        let early = reduction_after(opto(false, 6.0), 48, 0);
        let settled = reduction_after(opto(false, 6.0), 4_800, 0);
        assert!(early > 0.3 * settled, "{early} then {settled}");
        assert!(settled < -6.0, "{settled}");
        // Limit is harder than Compress on the same signal; more Peak Reduction is more.
        let limit = reduction_after(opto(true, 6.0), 24_000, 0);
        let compress = reduction_after(opto(false, 6.0), 24_000, 0);
        assert!(limit < compress - 3.0, "limit {limit}, compress {compress}");
        let more = reduction_after(opto(false, 12.0), 24_000, 0);
        assert!(more < compress - 2.0, "{more} against {compress}");
    }

    #[test]
    fn the_opto_lets_go_in_two_stages_and_slower_after_a_long_squeeze() {
        let knobs = opto(false, 12.0);
        let held = reduction_after(knobs, 48_000, 0);
        // A quarter of a second after the signal stops, about half is still held (the
        // slow stage); a FET at its slowest has let go of nearly all of it.
        let after = reduction_after(knobs, 48_000, 12_000);
        assert!(
            after < 0.3 * held && after > 0.7 * held,
            "{held} then {after}"
        );
        // After a long squeeze the slow stage lasts longer than after a short one.
        let short = reduction_after(knobs, 4_800, 48_000) / reduction_after(knobs, 4_800, 0);
        let long = reduction_after(knobs, 144_000, 48_000) / reduction_after(knobs, 144_000, 0);
        assert!(long > short, "short {short}, long {long}");
    }

    #[test]
    fn the_bus_compressor_follows_its_threshold_and_ratio() {
        // 12 dB over the threshold: 2:1 takes about 6 dB off, 4:1 about 9, 10:1 about 11.
        let level = 0.5_f32;
        let threshold = db(level) - 12.0;
        for (ratio, expected) in [
            (BusRatio::Two, 6.0),
            (BusRatio::Four, 9.0),
            (BusRatio::Ten, 10.8),
        ] {
            let (out, _) = run(
                bus(threshold, ratio, BusRelease::S0_1),
                &sine(level, 48_000),
            );
            let reduction = db(level) - db(peak(&out[36_000..]));
            assert!(
                (reduction - expected).abs() < 1.0,
                "{ratio:?}: {reduction} dB, expected about {expected}"
            );
        }
        // Below its threshold it leaves the signal alone, and it adds no color.
        let (out, _) = run(
            bus(-6.0, BusRatio::Four, BusRelease::Auto),
            &sine(0.1, 24_000),
        );
        assert!((peak(&out[12_000..]) - 0.1).abs() < 0.001);
    }

    #[test]
    fn the_bus_compressors_auto_release_is_fast_after_a_peak_and_slow_after_a_squeeze() {
        let auto = bus(-30.0, BusRatio::Four, BusRelease::Auto);
        // A short peak (20 ms) comes back faster than a long squeeze (3 s).
        let peak_back = reduction_after(auto, 960, 9_600) / reduction_after(auto, 960, 0);
        let squeeze_back =
            reduction_after(auto, 144_000, 9_600) / reduction_after(auto, 144_000, 0);
        assert!(peak_back < squeeze_back, "{peak_back} {squeeze_back}");
        // The fixed steps: 0.1 s recovers faster than 1.2 s.
        let fast = reduction_after(bus(-30.0, BusRatio::Four, BusRelease::S0_1), 24_000, 9_600);
        let slow = reduction_after(bus(-30.0, BusRatio::Four, BusRelease::S1_2), 24_000, 9_600);
        assert!(fast > slow, "{fast} {slow}");
    }

    #[test]
    fn switching_the_type_starts_from_silence_and_no_type_runs_away() {
        let mut compressor = Compressor::new(RATE, CompressorKnobs::default());
        for x in sine(0.8, 4_800) {
            compressor.process(x, x, false);
        }
        assert!(compressor.reduction < -3.0);
        compressor.set_knobs(opto(false, 0.0));
        assert_eq!(compressor.reduction, 0.0);
        for model in CompModel::ALL_MODELS {
            let knobs = CompressorKnobs {
                model,
                input_db: 24.0,
                output_db: 24.0,
                threshold_db: -40.0,
                ..CompressorKnobs::default()
            };
            let (out, _) = run(knobs, &sine(1.0, 24_000));
            assert!(out.iter().all(|x| x.is_finite()), "{model:?}");
            // 48 dB of gain in and out; once it has clamped down, far less comes out.
            assert!(
                peak(&out[12_000..]) < 40.0,
                "{model:?}: {}",
                peak(&out[12_000..])
            );
        }
    }
}
