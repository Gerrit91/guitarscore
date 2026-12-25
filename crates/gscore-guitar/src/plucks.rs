//! Recorded plucks: how real strings were set going, taken from reference DI recordings
//! (commuted synthesis, `docs/milestones/m22-design-guitar-modelling.md`, "Recorded plucks").
//!
//! A real note divided by the string model's own response leaves the pluck that set the
//! real string going. It is kept in two parts: the **loop part**, which the string rings
//! with (only below [`LOOP_TOP`]·2 Hz, where the model's overtones sit where the real
//! ones do), and the **direct part**, the rest of the real attack (the pick's own sound,
//! the transient, the build-up before the note), heard once beside the string. Both start
//! [`PRE_SECONDS`] before the note: the pick or finger loading the string.
//!
//! A set holds, for each string of the instrument, plucks at a few frets and strengths. A
//! note takes the pluck of the nearest string (by open pitch), the nearest fret and the
//! nearest strength, scaled to its own strength.
//!
//! The sets are made by the `plucks` example from the recordings (outside the repo) and
//! embedded in the program; the format is little endian:
//!
//! ```text
//! "GSPK" u16 version (3) u32 direct rate u32 loop rate f32 loop top Hz
//! u8 strings, each: f32 open Hz, u8 entries, each:
//!   u8 fret, f32 velocity (0-1), loop snippet, direct snippet
//! ```
//!
//! A snippet is coded losslessly (`sample_code`). Version 2 kept each as f32 scale,
//! u32 length, i16 * length; version 1 also has no loop top: its sets were cut at
//! [`LOOP_TOP`].

use std::sync::{Arc, Mutex};

use crate::filters::Biquad;
use crate::sample_code;

/// How long before the note a recorded pluck starts, in seconds.
pub const PRE_SECONDS: f32 = 0.04;
/// Where a pluck's attack is looked for: from this long before its nominal place, and its
/// peak within this long after (seconds).
const ONSET_SEARCH: (f32, f32) = (0.010, 0.080);
/// How many times a pluck's attack is measured (lined up on the last measure each time).
const ONSET_PASSES: usize = 4;
/// A pluck's attack is where its sound first reaches this share of its peak.
const ONSET_SHARE: f32 = 0.2;
/// The loop part is the recording's own below this frequency (Hz) and fades out by twice
/// it: the bass's and the electric's sets (a set keeps its own, [`PluckFile::loop_top`]).
pub const LOOP_TOP: f32 = 1_200.0;
/// The string's output filters while it plays a recorded pluck (the pluck carries the
/// colour the model's tone and low cut would give): low cut and tone (Hz), and the tone's
/// resonance. The plucks are taken with these.
pub const NEUTRAL_LOW_CUT: f32 = 25.0;
pub const NEUTRAL_TONE: f32 = 12_000.0;
pub const NEUTRAL_RESONANCE: f32 = 0.5;

const MAGIC: &[u8; 4] = b"GSPK";
const VERSION: u16 = 4;

/// The recorded pluck sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluckSet {
    /// The bass played with the fingers.
    BassFinger,
    /// The bass played with a pick.
    BassPick,
    /// The electric guitar played with a pick.
    ElectricPick,
    /// The steel-string acoustic played with the fingers.
    SteelFinger,
    /// The steel-string acoustic played with a pick.
    SteelPick,
    /// The nylon-string classical guitar played with the fingers.
    NylonFinger,
    /// The nylon-string classical guitar played with a pick.
    NylonPick,
    /// The electric's palm mutes, played lightly (the palm-mute knob's light end): what a
    /// palm-muted note on [`PluckSet::ElectricPick`] plays (see [`PluckSet::palm`]).
    ElectricPalmLight,
    /// The electric's palm mutes, played heavily (the knob's heavy end).
    ElectricPalmHeavy,
}

impl PluckSet {
    /// Every set.
    pub const ALL: [PluckSet; 9] = [
        PluckSet::BassFinger,
        PluckSet::BassPick,
        PluckSet::ElectricPick,
        PluckSet::SteelFinger,
        PluckSet::SteelPick,
        PluckSet::NylonFinger,
        PluckSet::NylonPick,
        PluckSet::ElectricPalmLight,
        PluckSet::ElectricPalmHeavy,
    ];

    /// The file it is made into and embedded from (in `data/plucks`).
    pub fn file_name(self) -> &'static str {
        match self {
            PluckSet::BassFinger => "bass-finger.gspk",
            PluckSet::BassPick => "bass-pick.gspk",
            PluckSet::ElectricPick => "electric-pick.gspk",
            PluckSet::SteelFinger => "steel-finger.gspk",
            PluckSet::SteelPick => "steel-pick.gspk",
            PluckSet::NylonFinger => "nylon-finger.gspk",
            PluckSet::NylonPick => "nylon-pick.gspk",
            PluckSet::ElectricPalmLight => "electric-palm-light.gspk",
            PluckSet::ElectricPalmHeavy => "electric-palm-heavy.gspk",
        }
    }

    /// The sets a palm-muted note of this set plays, light and heavy, if it has them.
    pub fn palm(self) -> Option<(PluckSet, PluckSet)> {
        match self {
            PluckSet::ElectricPick => {
                Some((PluckSet::ElectricPalmLight, PluckSet::ElectricPalmHeavy))
            }
            _ => None,
        }
    }

    /// How hard a palm-mute set was muted, as the string model's palm-mute knob counts it
    /// (0 light to 1 heavy); `None` for a set of ringing notes. Its takes were cut from a
    /// string damped so, and play on one.
    pub fn palm_weight(self) -> Option<f32> {
        match self {
            PluckSet::ElectricPalmLight => Some(0.0),
            PluckSet::ElectricPalmHeavy => Some(1.0),
            _ => None,
        }
    }

    /// The instrument the set was recorded on.
    pub fn instrument(self) -> crate::GuitarModel {
        match self {
            PluckSet::BassFinger | PluckSet::BassPick => crate::GuitarModel::Bass,
            PluckSet::ElectricPick | PluckSet::ElectricPalmLight | PluckSet::ElectricPalmHeavy => {
                crate::GuitarModel::Electric
            }
            PluckSet::SteelFinger | PluckSet::SteelPick => crate::GuitarModel::Steel,
            PluckSet::NylonFinger | PluckSet::NylonPick => crate::GuitarModel::Nylon,
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            PluckSet::BassFinger => include_bytes!("../data/plucks/bass-finger.gspk"),
            PluckSet::BassPick => include_bytes!("../data/plucks/bass-pick.gspk"),
            PluckSet::ElectricPick => include_bytes!("../data/plucks/electric-pick.gspk"),
            PluckSet::SteelFinger => include_bytes!("../data/plucks/steel-finger.gspk"),
            PluckSet::SteelPick => include_bytes!("../data/plucks/steel-pick.gspk"),
            PluckSet::NylonFinger => include_bytes!("../data/plucks/nylon-finger.gspk"),
            PluckSet::NylonPick => include_bytes!("../data/plucks/nylon-pick.gspk"),
            PluckSet::ElectricPalmLight => {
                include_bytes!("../data/plucks/electric-palm-light.gspk")
            }
            PluckSet::ElectricPalmHeavy => {
                include_bytes!("../data/plucks/electric-palm-heavy.gspk")
            }
        }
    }
}

/// One recorded pluck at the rate it plays at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecordedPluck {
    /// What goes into the string (see [`crate::StringVoice::pluck_recorded`]).
    pub excitation: Vec<f32>,
    /// What is heard beside it, once.
    pub direct: Vec<f32>,
    /// Where its note's attack is, in samples from its start: [`PRE_SECONDS`] as it was
    /// cut, or where it was measured to be (see [`PluckBank::load`]). Playback lines the
    /// pluck up on it.
    pub onset: f32,
    /// How loud it plays on its instrument's strings (the level of its first
    /// [`LOUDNESS_SECONDS`] after its attack; 0 until measured, see [`PluckBank::load`]).
    pub loudness: f32,
    /// How bright its direct part is: its top (3-12 kHz) against its middle (0.2-1.5
    /// kHz), dB (0 until measured). A take far brighter than the set's others rattled or
    /// clicked as it was played (a hard open high E's was 19 dB above the set's middle).
    pub attack_top: f32,
    /// How bright it rings on its instrument's strings at its own fret: the top (from
    /// [`crate::TONE_CORNER`] to 6 kHz) over [`TONE_WINDOW`] after the attack against its
    /// middle, dB (0 until measured, see [`PluckBank::tone`]).
    pub brightness: f32,
    /// How much brighter than at its own speed it rings played [`TONE_SHIFTS`] semitones
    /// faster (dB; see [`PluckBank::tone`]).
    pub brightening: [f32; TONE_SHIFTS.len()],
    /// How much of what it rings with lies between its note's harmonics against what lies
    /// on them (dB, 1.5-7 kHz, over [`rough_window`] after the attack; 0 until measured).
    pub roughness: f32,
    /// How much of a tone's gain its brightness shows (see [`PluckBank::tone`]; 1 until
    /// measured).
    pub tone_reach: f32,
    /// Far rougher than its string's other takes (see [`ROUGH_DB`]): not played while a
    /// clean take is there.
    pub rough: bool,
    /// How high (Hz) its loop part may reach played faster than recorded: twice its set's
    /// loop top ([`PluckFile::loop_top`]), a bass's the loop top itself (see
    /// [`PluckBank::load_from`]).
    pub sped_top: f32,
    /// How bright its recording rang ([`PluckEntry::recorded_brightness`]).
    pub recorded_brightness: Option<f32>,
    /// The brightness playback evens it to at its own fret (dB, as
    /// [`RecordedPluck::brightness`]; see [`PluckBank::tone`]): its own, brought to within
    /// [`AIM_TOLERANCE_DB`] of how bright it rang in its recording, by as much as its set's
    /// takes ring brighter on the string than they were recorded (the median: the set's
    /// own colour on the string model stays). As its own where its recording was not
    /// measured.
    pub aim: f32,
}

/// One pluck of a set, as the file keeps it (at its own rates).
#[derive(Debug, Clone, PartialEq)]
pub struct PluckEntry {
    /// The fret it was played on.
    pub fret: u8,
    /// How hard it was played (0 to 1, as a note's velocity).
    pub velocity: f32,
    /// The loop part at [`PluckFile::loop_rate`], the direct part at
    /// [`PluckFile::direct_rate`].
    pub excitation: Vec<f32>,
    pub direct: Vec<f32>,
    /// How bright the note rang in its recording, measured as [`ring_brightness`] measures
    /// it on a string (dB; `None` in a file of version 3 or before). Played on the string
    /// model, a take may ring far brighter than it was recorded (2026-12-18: the steel's
    /// G string at fret 12, mf, 11 dB, heard as a buzz on a B string at frets 14 and 15);
    /// playback evens it to this (see [`PluckBank::tone`]).
    pub recorded_brightness: Option<f32>,
}

/// One string of a set: its open pitch and its plucks.
#[derive(Debug, Clone, PartialEq)]
pub struct PluckString {
    pub open: f32,
    pub entries: Vec<PluckEntry>,
}

/// A set as the file keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct PluckFile {
    pub direct_rate: u32,
    pub loop_rate: u32,
    /// The loop parts are the recording's own below this frequency (Hz), fading out by
    /// twice it ([`LOOP_TOP`] for the bass and the electric: a humbucker hears little
    /// above it; higher for an acoustic, whose ringing highs are the recording's too).
    pub loop_top: f32,
    pub strings: Vec<PluckString>,
}

impl PluckFile {
    /// The file's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.direct_rate.to_le_bytes());
        out.extend_from_slice(&self.loop_rate.to_le_bytes());
        out.extend_from_slice(&self.loop_top.to_le_bytes());
        out.push(u8::try_from(self.strings.len()).unwrap_or(u8::MAX));
        for string in self.strings.iter().take(usize::from(u8::MAX)) {
            out.extend_from_slice(&string.open.to_le_bytes());
            out.push(u8::try_from(string.entries.len()).unwrap_or(u8::MAX));
            for entry in string.entries.iter().take(usize::from(u8::MAX)) {
                out.push(entry.fret);
                out.extend_from_slice(&entry.velocity.to_le_bytes());
                encode_samples(&mut out, &entry.excitation);
                encode_samples(&mut out, &entry.direct);
                out.extend_from_slice(&entry.recorded_brightness.unwrap_or(f32::NAN).to_le_bytes());
            }
        }
        out
    }

    /// Reads a file; `None` if it is not one (or of an unknown version).
    pub fn decode(bytes: &[u8]) -> Option<PluckFile> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4)? != MAGIC {
            return None;
        }
        let version = reader.u16()?;
        if !(1..=VERSION).contains(&version) {
            return None;
        }
        let direct_rate = reader.u32()?;
        let loop_rate = reader.u32()?;
        let loop_top = if version >= 2 {
            reader.f32()?
        } else {
            LOOP_TOP
        };
        let string_count = reader.u8()?;
        let mut strings = Vec::with_capacity(usize::from(string_count));
        for _ in 0..string_count {
            let open = reader.f32()?;
            let entry_count = reader.u8()?;
            let mut entries = Vec::with_capacity(usize::from(entry_count));
            for _ in 0..entry_count {
                let fret = reader.u8()?;
                let velocity = reader.f32()?;
                let excitation = reader.snippet(version >= 3)?;
                let direct = reader.snippet(version >= 3)?;
                // Not measured: NaN.
                let recorded_brightness = if version >= 4 {
                    let bytes = reader.take(4)?.try_into().ok()?;
                    Some(f32::from_le_bytes(bytes)).filter(|value| value.is_finite())
                } else {
                    None
                };
                entries.push(PluckEntry {
                    fret,
                    velocity,
                    excitation,
                    direct,
                    recorded_brightness,
                });
            }
            strings.push(PluckString { open, entries });
        }
        (direct_rate > 0 && loop_rate > 0 && loop_top.is_finite() && loop_top > 0.0).then_some(
            PluckFile {
                direct_rate,
                loop_rate,
                loop_top,
                strings,
            },
        )
    }
}

/// Appends `samples`, coded losslessly as 16-bit values and a scale.
pub(crate) fn encode_samples(out: &mut Vec<u8>, samples: &[f32]) {
    let (scale, values) = sample_code::quantize(samples);
    sample_code::encode(out, scale, &values);
}

pub(crate) struct Reader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    pub(crate) fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub(crate) fn f32(&mut self) -> Option<f32> {
        let value = f32::from_le_bytes(self.take(4)?.try_into().ok()?);
        value.is_finite().then_some(value)
    }

    /// A snippet: coded losslessly, or (`coded` false: older files) as 16-bit values.
    pub(crate) fn snippet(&mut self, coded: bool) -> Option<Vec<f32>> {
        if !coded {
            return self.samples();
        }
        let scale = self.f32()?;
        let count = usize::try_from(self.u32()?).ok()?;
        let length = usize::try_from(self.u32()?).ok()?;
        let values = sample_code::decode(self.take(length)?, count)?;
        Some(values.iter().map(|&x| f32::from(x) * scale).collect())
    }

    pub(crate) fn samples(&mut self) -> Option<Vec<f32>> {
        let scale = self.f32()?;
        let count = usize::try_from(self.u32()?).ok()?;
        let raw = self.take(count.checked_mul(2)?)?;
        Some(
            raw.as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f32::from(i16::from_le_bytes(*pair)) * scale)
                .collect(),
        )
    }
}

/// `samples` at `from` Hz resampled to `to` Hz: a windowed sinc, low-passed below the lower
/// rate's half. Done once when a set is loaded (it allocates).
pub fn resample(samples: &[f32], from: u32, to: u32) -> Vec<f32> {
    Resampler::new(from, to).run(samples)
}

/// Half the kernel's width, in samples of the lower rate.
const HALF: f64 = 16.0;

/// A resampler from one rate to another by an exact ratio: one kernel per output phase,
/// made once (a set resamples about a hundred plucks).
struct Resampler {
    /// Output sample `n` is centred on input position `n * step / phases`.
    step: u64,
    phases: u64,
    /// Taps each way of the centre.
    reach: i64,
    /// Each phase's taps, `2 * reach + 1` each.
    kernels: Vec<f32>,
}

fn gcd(a: u64, b: u64) -> u64 {
    match a.checked_rem(b) {
        Some(rest) => gcd(b, rest),
        None => a,
    }
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        let (from, to) = (u64::from(from.max(1)), u64::from(to.max(1)));
        let common = gcd(from, to).max(1);
        let (step, phases) = (
            from.checked_div(common).unwrap_or(from),
            to.checked_div(common).unwrap_or(to),
        );
        let ratio = from as f64 / to as f64;
        // The cutoff as a share of the input's rate: below both rates' halves.
        let cutoff = 0.5 * 1.0_f64.min(1.0 / ratio) * 0.95;
        let reach_f = HALF / (2.0 * cutoff);
        let reach = reach_f.ceil() as i64;
        let width = reach.saturating_mul(2).saturating_add(1) as usize;
        let mut kernels = Vec::with_capacity(width.saturating_mul(phases as usize));
        for phase in 0..phases {
            let offset = phase as f64 / phases as f64;
            for j in reach.saturating_neg()..=reach {
                let t = j as f64 - offset;
                let value = if t.abs() >= reach_f {
                    0.0
                } else {
                    let arg = 2.0 * cutoff * t;
                    let sinc = if arg.abs() < 1e-9 {
                        1.0
                    } else {
                        (std::f64::consts::PI * arg).sin() / (std::f64::consts::PI * arg)
                    };
                    let window = 0.5 + 0.5 * (std::f64::consts::PI * t / reach_f).cos();
                    2.0 * cutoff * sinc * window
                };
                kernels.push(value as f32);
            }
        }
        Resampler {
            step,
            phases,
            reach,
            kernels,
        }
    }

    fn run(&self, samples: &[f32]) -> Vec<f32> {
        if self.step == self.phases || samples.is_empty() {
            return samples.to_vec();
        }
        let length = (samples.len() as u64)
            .saturating_mul(self.phases)
            .div_ceil(self.step.max(1)) as usize;
        let width = self.reach.saturating_mul(2).saturating_add(1) as usize;
        let last = (samples.len() as i64).saturating_sub(1);
        (0..length as u64)
            .map(|n| {
                let position = n.saturating_mul(self.step);
                let base = position.checked_div(self.phases).unwrap_or(0) as i64;
                let phase = position.checked_rem(self.phases).unwrap_or(0) as usize;
                let from = phase.saturating_mul(width);
                let kernel = self
                    .kernels
                    .get(from..from.saturating_add(width))
                    .unwrap_or_default();
                let first = base.saturating_sub(self.reach);
                if first >= 0 && base.saturating_add(self.reach) <= last {
                    // Inside: one straight multiply-add over the taps.
                    let first = first as usize;
                    let input = samples
                        .get(first..first.saturating_add(width))
                        .unwrap_or_default();
                    input.iter().zip(kernel).map(|(x, k)| x * k).sum()
                } else {
                    kernel
                        .iter()
                        .enumerate()
                        .filter_map(|(j, k)| {
                            let at = first.saturating_add(j as i64);
                            (0..=last)
                                .contains(&at)
                                .then(|| samples.get(at as usize).map_or(0.0, |x| x * k))
                        })
                        .sum()
                }
            })
            .collect()
    }
}

/// A set ready to play at one sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct PluckBank {
    strings: Vec<BankString>,
    /// Each recorded strength's median loudness (see [`RecordedPluck::loudness`]).
    medians: Vec<(f32, f32)>,
    /// The set's median [`RecordedPluck::attack_top`].
    median_top: f32,
    /// A palm-mute set (see [`PluckSet::palm_weight`]): its takes are measured, and play,
    /// on a palm-muted string.
    palm: bool,
    /// The fret whose takes play every note of a string (each strength its own), moved to
    /// the note's pitch, instead of the take of the nearest recorded fret: the acoustics'
    /// ([`HOME_FRET`]). Two recordings of one string differ where the pick sat on it (the
    /// pick stays put, the string shortens: at fret 12 the dull partials lie an octave
    /// lower in the series than at fret 5), so the take changing at fret 9 sounded like
    /// another guitar (2026-12-18, the steel's A string). One take per string keeps a
    /// string, and a chord across the strings, alike up the neck. `None`: the nearest
    /// fret's take (the electric's and the bass's).
    home: Option<u8>,
    /// Whether [`PluckBank::tone`] may brighten a take, not only dim it: not a bass's.
    brightens: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct BankString {
    open: f32,
    entries: Vec<(u8, f32, RecordedPluck)>,
}

impl PluckBank {
    /// The embedded `set` at `sample_rate` (`None` if its data does not read). Allocates
    /// and resamples: made once, never on the audio thread.
    /// Each pluck's attack is measured on its instrument's strings (see
    /// [`PluckBank::measure_onsets`]).
    pub fn load(set: PluckSet, sample_rate: u32) -> Option<PluckBank> {
        PluckBank::load_from(&PluckFile::decode(set.bytes())?, set, sample_rate)
    }

    /// `file`, as `set`, at `sample_rate`, measured as [`PluckBank::load`] measures the
    /// embedded set (the pluck tool, on a set it has just cut).
    pub fn load_from(file: &PluckFile, set: PluckSet, sample_rate: u32) -> Option<PluckBank> {
        let mut bank = PluckBank::from_file(file, sample_rate)?;
        if matches!(
            set.instrument(),
            crate::GuitarModel::Steel | crate::GuitarModel::Nylon
        ) {
            bank.home = Some(HOME_FRET);
        }
        // A bass's takes reach fret 5 (pick) or 12 (fingers), so its high notes play them up
        // to an octave and a half faster. The loop part then rang an octave higher too, 25 dB
        // too strong at 1.5-3 kHz; and nothing of a bass's ring is left where the tone is
        // measured (above 3 kHz), so evening it raised the pick's own sound by up to 24 dB.
        // (2026-12-25: a picked bass at frets 16 to 19, heard harsh and bright.)
        if set.instrument() == crate::GuitarModel::Bass {
            bank.brightens = false;
            for string in &mut bank.strings {
                for (_, _, pluck) in &mut string.entries {
                    pluck.sped_top = file.loop_top;
                }
            }
        }
        let mut model = set.instrument().strings();
        if let Some(weight) = set.palm_weight() {
            model.palm_mute = weight;
            bank.palm = true;
        }
        bank.measure_onsets(model, sample_rate);
        bank.measure_loudness(model, sample_rate);
        Some(bank)
    }

    /// Whether this is a palm-mute set (see [`PluckSet::palm_weight`]).
    pub fn is_palm(&self) -> bool {
        self.palm
    }

    /// Each take of the set as it plays on strings of `model` at its own note: its string's
    /// open pitch, its fret, its strength and the levels of its first [`PLAYED_PARTIALS`]
    /// partials ([`partial_levels`]). The pluck tool writes them as it cuts a set
    /// (`data/plucks/played.txt`); a test holds playback to them, so a set left cut on an
    /// older string model is found. (2026-12-18: the steel's takes, cut before five
    /// changes of the string model, played up to 29 dB off their recordings in the 7th and
    /// 8th partials: the A string sounded broken from fret 9 up.) Renders every take.
    pub fn played_partials(
        &self,
        model: crate::StringModel,
        sample_rate: u32,
    ) -> Vec<(f32, u8, f32, [f32; PLAYED_PARTIALS])> {
        let rate = sample_rate as f32;
        let pre = (PRE_SECONDS * rate) as usize;
        let length = pre.saturating_add((PARTIALS_WINDOW.1 * rate) as usize);
        let mut played = Vec::new();
        for string in &self.strings {
            for (fret, velocity, pluck) in &string.entries {
                let frequency = string.open * (f32::from(*fret) / 12.0).exp2();
                let mut voice = crate::StringVoice::new(rate, 25.0, model);
                voice.set_open(string.open);
                strike(&mut voice, self.palm, frequency, pluck);
                let mut out = vec![0.0_f32; length];
                for block in out.chunks_mut(64) {
                    voice.render(block);
                }
                let heard = out.get(pre..).unwrap_or_default();
                played.push((
                    string.open,
                    *fret,
                    *velocity,
                    partial_levels(heard, frequency, rate),
                ));
            }
        }
        played
    }

    /// Measures where each pluck's attack really is, played on strings of `model`: the
    /// first point from [`ONSET_SEARCH`] before its nominal one where its sound reaches
    /// [`ONSET_SHARE`] of its peak in the time after. (2026-11-28: cut from the recordings
    /// by a plain threshold, many plucks came 5 to 40 ms after their nominal attack, soft
    /// ones most: straight sixteenths sounded uneven.) Renders every
    /// pluck once: done with the loading, never on the audio thread.
    pub fn measure_onsets(&mut self, model: crate::StringModel, sample_rate: u32) {
        let rate = sample_rate as f32;
        let nominal = PRE_SECONDS * rate;
        let from = (nominal - ONSET_SEARCH.0 * rate).max(0.0) as usize;
        let until = (nominal + ONSET_SEARCH.1 * rate) as usize;
        let smooth = ((0.001 * rate) as usize).max(1);
        let palm = self.palm;
        // The attack where the pluck is lined up on `onset`, from `nominal` on.
        let attack = |frequency: f32, open: f32, pluck: &RecordedPluck, onset: f32| {
            let mut voice = crate::StringVoice::new(rate, 25.0, model);
            voice.set_open(open);
            strike(
                &mut voice,
                palm,
                frequency,
                &RecordedPluck {
                    onset,
                    ..pluck.clone()
                },
            );
            let mut out = vec![0.0_f32; until.saturating_add(smooth)];
            for block in out.chunks_mut(64) {
                voice.render(block);
            }
            // Its envelope: the largest swing within a millisecond.
            let envelope: Vec<f32> = (from..until)
                .map(|at| {
                    out.get(at..at.saturating_add(smooth))
                        .unwrap_or_default()
                        .iter()
                        .fold(0.0_f32, |peak, x| peak.max(x.abs()))
                })
                .collect();
            let peak = envelope.iter().fold(0.0_f32, |peak, x| peak.max(*x));
            (peak > 0.0)
                .then(|| envelope.iter().position(|x| *x >= ONSET_SHARE * peak))
                .flatten()
                .map(|at| from.saturating_add(at) as f32)
        };
        for string in &mut self.strings {
            let open = string.open;
            for (fret, _, pluck) in &mut string.entries {
                let frequency = open * (f32::from(*fret) / 12.0).exp2();
                // Measured as cut, then lined up and measured again: lined up on a later
                // attack, the pluck loses some of its build-up, which moves the attack a
                // little (a soft pluck's most).
                // A soft pluck that swells slowly may jump about: the pass that came
                // out nearest its note is kept.
                let mut onset = nominal;
                let mut best = (f32::INFINITY, nominal);
                for _ in 0..ONSET_PASSES {
                    let Some(heard) = attack(frequency, open, pluck, onset) else {
                        break;
                    };
                    let off = (heard - nominal).abs();
                    if off < best.0 {
                        best = (off, onset);
                    }
                    onset += heard - nominal;
                }
                let onset = best.1;
                pluck.onset = onset.clamp(0.0, until as f32);
            }
        }
    }

    /// Measures how loud each pluck plays on strings of `model` (see
    /// [`RecordedPluck::loudness`]), and each strength's median. Renders every pluck once:
    /// done with the loading, never on the audio thread.
    pub fn measure_loudness(&mut self, model: crate::StringModel, sample_rate: u32) {
        let rate = sample_rate as f32;
        let length = ((PRE_SECONDS + LOUDNESS_SECONDS) * rate) as usize;
        let palm = self.palm;
        for string in &mut self.strings {
            let open = string.open;
            for (fret, _, pluck) in &mut string.entries {
                let frequency = open * (f32::from(*fret) / 12.0).exp2();
                let mut voice = crate::StringVoice::new(rate, 25.0, model);
                voice.set_open(open);
                strike(&mut voice, palm, frequency, pluck);
                let mut out = vec![0.0_f32; length];
                for block in out.chunks_mut(64) {
                    voice.render(block);
                }
                let heard = out.get((PRE_SECONDS * rate) as usize..).unwrap_or_default();
                let power = heard.iter().map(|x| x * x).sum::<f32>() / heard.len().max(1) as f32;
                pluck.loudness = power.sqrt();
                pluck.attack_top = attack_top(&pluck.direct, rate);
            }
        }
        let mut tops: Vec<f32> = self
            .strings
            .iter()
            .flat_map(|string| &string.entries)
            .map(|(_, _, pluck)| pluck.attack_top)
            .collect();
        tops.sort_by(f32::total_cmp);
        self.median_top = tops.get(tops.len() / 2).copied().unwrap_or(0.0);
        let mut strengths: Vec<f32> = Vec::new();
        for (_, velocity, _) in self.strings.iter().flat_map(|string| &string.entries) {
            if !strengths
                .iter()
                .any(|known| (known - velocity).abs() < 1e-3)
            {
                strengths.push(*velocity);
            }
        }
        self.medians = strengths
            .into_iter()
            .filter_map(|strength| {
                let mut levels: Vec<f32> = self
                    .strings
                    .iter()
                    .flat_map(|string| &string.entries)
                    .filter(|(_, velocity, pluck)| {
                        (velocity - strength).abs() < 1e-3 && pluck.loudness > 0.0
                    })
                    .map(|(_, _, pluck)| pluck.loudness)
                    .collect();
                levels.sort_by(f32::total_cmp);
                levels
                    .get(levels.len() / 2)
                    .map(|median| (strength, *median))
            })
            .collect();
        // A palm mute is mostly its direct part: lowering that alone would leave a raised
        // take's chug quieter than its string. Its brightness along the string is not
        // evened either (the measures are of ringing notes).
        if self.palm {
            return;
        }
        self.quiet_direct();
        self.measure_tone(model, sample_rate);
    }

    /// Measures how bright each pluck plays at its own fret ([`RecordedPluck::brightness`])
    /// and how its brightness moves sped up and slowed down
    /// ([`RecordedPluck::brightening`]): every pluck rendered at its own pitch and at each
    /// of [`TONE_SHIFTS`]; and how much of a tone the measure shows. With
    /// the loading, never on the audio thread.
    fn measure_tone(&mut self, model: crate::StringModel, sample_rate: u32) {
        let rate = sample_rate as f32;
        let whole_neck = self.home.is_some();
        let length = ((PRE_SECONDS + TONE_WINDOW.1.max(ROUGH_LONGEST)) * rate) as usize;
        let render = |pluck: &RecordedPluck, open: f32, frequency: f32, speed: f32, tone: f32| {
            let mut voice = crate::StringVoice::new(rate, 25.0, model);
            voice.set_open(open);
            let colour = crate::PluckColour {
                tone,
                ..crate::PluckColour::default()
            };
            voice.pluck_recorded_onset(frequency, 1.0, speed, pluck, colour);
            let mut out = vec![0.0_f32; length];
            for block in out.chunks_mut(64) {
                voice.render(block);
            }
            out
        };
        let attack = (PRE_SECONDS * rate) as usize;
        let brightness_of = |out: &[f32]| ring_brightness(out, rate);
        let played = |pluck: &RecordedPluck, open: f32, frequency: f32, speed: f32, tone: f32| {
            brightness_of(&render(pluck, open, frequency, speed, tone))
        };
        // Where a note's partials ring on these strings, found once per string and fret on
        // the computed pluck (clean, the same loop): see [`ring_partials`].
        let mut partials: Vec<(f32, u8, Vec<f32>)> = Vec::new();
        for string in &mut self.strings {
            let open = string.open;
            for (fret, _, pluck) in &mut string.entries {
                let frequency = open * (f32::from(*fret) / 12.0).exp2();
                let own = render(pluck, open, frequency, 1.0, 0.0);
                pluck.brightness = brightness_of(&own);
                let (from, to) = rough_window(frequency);
                let span = |start: usize| {
                    let at = |seconds: f32| start.saturating_add((seconds * rate) as usize);
                    at(from)..at(to)
                };
                if !partials.iter().any(|(o, f, _)| *o == open && f == fret) {
                    let found = ring_partials(model, open, frequency, span(0), rate);
                    partials.push((open, *fret, found));
                }
                let ringing = partials
                    .iter()
                    .find(|(o, f, _)| *o == open && f == fret)
                    .map(|(_, _, found)| found.as_slice())
                    .unwrap_or_default();
                pluck.roughness = roughness(
                    own.get(span(attack)).unwrap_or_default(),
                    ringing,
                    frequency,
                    rate,
                );
                let lifted = played(pluck, open, frequency, 1.0, -TONE_PROBE_DB);
                let reach = (pluck.brightness - lifted) / TONE_PROBE_DB;
                pluck.tone_reach = if reach.is_finite() {
                    reach.clamp(0.3, 1.0)
                } else {
                    1.0
                };
            }
        }
        // A take far rougher than its string's others was not played cleanly or did not
        // come out of the recording cleanly (2026-12-02: the steel's high E at fret 5,
        // soft, its partials beating with a tone at 11.4 times the note, heard harsh at
        // fret 3 in a riff; the electric's high E fret 5 soft and the
        // nylon's open high E medium the same).
        for string in &mut self.strings {
            let mut values: Vec<f32> = string
                .entries
                .iter()
                .map(|(_, _, pluck)| pluck.roughness)
                .collect();
            values.sort_by(f32::total_cmp);
            let median = values.get(values.len() / 2).copied().unwrap_or(0.0);
            for (_, _, pluck) in &mut string.entries {
                pluck.rough = pluck.roughness > median + ROUGH_DB;
            }
        }
        self.mark_rattles();
        self.aim_at_recordings();
        // How the takes that play move in brightness sped up and slowed down, once the
        // rough ones are known: a set playing one take per string ([`PluckBank::home`])
        // plays few of its takes, moved anywhere along the neck; a set playing the nearest
        // fret's take plays each moved at most 5 semitones (where its own string's next take
        // is farther, that is rough). What is never played is not measured (each shift a
        // render of every take: most of the set's loading).
        let mut playing: Vec<(usize, u8)> = Vec::new();
        for (index, string) in self.strings.iter().enumerate() {
            for (at, velocity, _) in &string.entries {
                let fret = match self.home {
                    Some(home) => Self::take_for(string, home, *velocity).map(|(fret, ..)| fret),
                    None => Some(*at),
                };
                if let Some(fret) = fret.filter(|fret| !playing.contains(&(index, *fret))) {
                    playing.push((index, fret));
                }
            }
        }
        for (index, string) in self.strings.iter_mut().enumerate() {
            let open = string.open;
            for (fret, _, pluck) in &mut string.entries {
                if !playing.contains(&(index, *fret)) {
                    continue;
                }
                let frequency = open * (f32::from(*fret) / 12.0).exp2();
                let own = pluck.brightness;
                pluck.brightening = TONE_SHIFTS.map(|semitones| {
                    if !whole_neck && semitones.abs() > NEAREST_SHIFTS {
                        return f32::NAN;
                    }
                    let speed = (semitones / 12.0).exp2();
                    played(pluck, open, frequency * speed, speed, 0.0) - own
                });
            }
        }
    }

    /// Marks rough each take whose attack's top ([`RecordedPluck::attack_top`]) stands more
    /// than [`RATTLE_DB`] over its neighbours' of the same strength: the same fret on the
    /// strings either side and the frets either side on its own string (the median). Its
    /// string rattled or the pick scraped as it was played. The set's own middle cannot
    /// tell: a low string's attack has far more top against its middle than a high one's
    /// (2026-12-18: the steel's G-string fret-12 mf take, 15 dB over its neighbours, heard
    /// "plucked with teeth"; the low E's fret-12 ff 19).
    fn mark_rattles(&mut self) {
        let mut order: Vec<usize> = (0..self.strings.len()).collect();
        order.sort_by(|a, b| {
            let open = |i: &usize| self.strings.get(*i).map_or(0.0, |s| s.open);
            open(a).total_cmp(&open(b))
        });
        let mut marks = Vec::new();
        for (place, index) in order.iter().enumerate() {
            let Some(string) = self.strings.get(*index) else {
                continue;
            };
            let mut frets: Vec<u8> = string.entries.iter().map(|(at, ..)| *at).collect();
            frets.sort_unstable();
            frets.dedup();
            for (entry, (fret, velocity, pluck)) in string.entries.iter().enumerate() {
                let top_of = |s: &BankString, at: u8| {
                    s.entries
                        .iter()
                        .find(|(f, v, _)| *f == at && (v - velocity).abs() < 1e-3)
                        .map(|(_, _, each)| each.attack_top)
                };
                let mut around: Vec<f32> = Vec::new();
                for side in [place.checked_sub(1), place.checked_add(1)]
                    .into_iter()
                    .flatten()
                {
                    if let Some(other) = order.get(side).and_then(|i| self.strings.get(*i)) {
                        around.extend(top_of(other, *fret));
                    }
                }
                if let Some(at) = frets.iter().position(|each| each == fret) {
                    for side in [at.checked_sub(1), at.checked_add(1)].into_iter().flatten() {
                        if let Some(next) = frets.get(side) {
                            around.extend(top_of(string, *next));
                        }
                    }
                }
                if around.len() < 2 {
                    continue;
                }
                around.sort_by(f32::total_cmp);
                let middle = around.len() / 2;
                let median = if around.len().is_multiple_of(2) {
                    0.5 * (around.get(middle.saturating_sub(1)).copied().unwrap_or(0.0)
                        + around.get(middle).copied().unwrap_or(0.0))
                } else {
                    around.get(middle).copied().unwrap_or(0.0)
                };
                if pluck.attack_top > median + RATTLE_DB {
                    marks.push((*index, entry));
                }
            }
        }
        for (index, entry) in marks {
            if let Some((_, _, pluck)) = self
                .strings
                .get_mut(index)
                .and_then(|string| string.entries.get_mut(entry))
            {
                pluck.rough = true;
            }
        }
    }

    /// Sets each take's [`RecordedPluck::aim`]. Played on the string model, the steel's
    /// pick takes rang from 31 dB darker to 24 dB brighter than they were recorded, 11 dB
    /// apart between the middle half of them (2026-12-18: the G string's fret-12 mf take
    /// 9 dB brighter than the set's, heard as a buzz on a B string at frets 14 and 15);
    /// the nylon's finger takes within 2.3 dB.
    fn aim_at_recordings(&mut self) {
        let mut offsets: Vec<f32> = self
            .strings
            .iter()
            .flat_map(|string| &string.entries)
            .filter(|(_, _, pluck)| !pluck.rough)
            .filter_map(|(_, _, pluck)| Some(pluck.brightness - pluck.recorded_brightness?))
            .collect();
        offsets.sort_by(f32::total_cmp);
        let offset = offsets.get(offsets.len() / 2).copied();
        for (_, _, pluck) in self
            .strings
            .iter_mut()
            .flat_map(|string| &mut string.entries)
        {
            pluck.aim = match (pluck.recorded_brightness, offset) {
                (Some(recorded), Some(offset)) => {
                    let heard = recorded + offset;
                    pluck
                        .brightness
                        .clamp(heard - AIM_TOLERANCE_DB, heard + AIM_TOLERANCE_DB)
                }
                _ => pluck.brightness,
            };
        }
    }

    /// The tone (dB above [`crate::TONE_CORNER`], [`crate::PluckColour::tone`]) that brings
    /// `pluck`, chosen for a note at `fret` played at `velocity` and played at `speed` (as
    /// [`PluckBank::choose`] gave them), to the brightness that fret should have. The set has takes at
    /// a few frets only (0, 5, 12), each as bright as it was played, and a take borrowed
    /// for a fret above its own plays brighter (sped up, its spectrum moves up): along a
    /// string the tone jumped by up to 19 dB where one take handed over to the next, and
    /// rose by about 1 dB a fret between (2026-12-02, after a riff's high E at fret 3
    /// was heard harsh on every model). The brightness wanted runs in a
    /// straight line between the takes on either side of the fret (the same strength's),
    /// each at its [`RecordedPluck::aim`], so every recorded fret keeps its own sound as it
    /// was recorded and the frets between move evenly.
    pub fn tone(&self, fret: u8, velocity: f32, pluck: &RecordedPluck, speed: f32) -> f32 {
        let Some(string) = self.strings.iter().find(|string| {
            string
                .entries
                .iter()
                .any(|(_, _, each)| std::ptr::eq(each, pluck))
        }) else {
            return 0.0;
        };
        let Some(own) = string
            .entries
            .iter()
            .find(|(_, _, each)| std::ptr::eq(each, pluck))
            .map(|(own, ..)| *own)
        else {
            return 0.0;
        };
        // The take at `at` of the strength nearest the note's, as `choose` takes it.
        // The brightness a fret's take of the note's strength has; none where that take is
        // rough (a take of another strength standing in for it is as bright as its own
        // strength, not the note's).
        let anchor = |at: u8| {
            string
                .entries
                .iter()
                .filter(|(entry_fret, ..)| *entry_fret == at)
                .min_by(|a, b| (a.1 - velocity).abs().total_cmp(&(b.1 - velocity).abs()))
                .filter(|(_, _, each)| !each.rough)
                .map(|(_, _, each)| each.aim)
        };
        let take = anchor;
        let frets = string
            .entries
            .iter()
            .map(|(entry_fret, ..)| *entry_fret)
            .filter(|at| anchor(*at).is_some());
        let below = frets.clone().filter(|at| *at <= fret).max();
        let above = frets.filter(|at| *at >= fret).min();
        let wanted = match (below, above) {
            (Some(low), Some(high)) if high > low => match (take(low), take(high)) {
                (Some(a), Some(b)) => {
                    a + (b - a) * (f32::from(fret) - f32::from(low))
                        / (f32::from(high) - f32::from(low))
                }
                _ => return 0.0,
            },
            (Some(at), _) | (None, Some(at)) => match take(at) {
                Some(value) => value,
                None => return 0.0,
            },
            (None, None) => return 0.0,
        };
        let shifted = if speed.is_finite() && speed > 0.0 {
            12.0 * speed.log2()
        } else {
            f32::from(fret) - f32::from(own)
        };
        let played = pluck.brightness + brightening_at(&pluck.brightening, shifted);
        let tone = (wanted - played) / pluck.tone_reach;
        if tone.is_finite() {
            let most = if self.brightens { MAX_TONE_DB } else { 0.0 };
            tone.clamp(-MAX_TONE_DB, most)
        } else {
            0.0
        }
    }

    /// A take that played quieter than its strength's median is raised to it (see
    /// [`PluckBank::amplitude`]): its string, which the model plays, but not the pick's
    /// own sound (its direct part), which then stood far above the string. The raise does
    /// not depend on the velocity played, so the direct part is lowered by it once here.
    /// (2026-12-02, a riff: a high E at fret 3 took the steel's
    /// quiet fret-5 take raised by 12 dB; 45 ms after the note its 4-8 kHz stood 12-18 dB
    /// over the pickup's recording of the same note, measured against 500 Hz. The
    /// electric's take, raised by 9 dB, the same from 2 kHz up.) A take lowered keeps its
    /// direct part as it is.
    fn quiet_direct(&mut self) {
        let Some(&(strength, median)) = self.reference() else {
            return;
        };
        for (_, recorded, pluck) in self
            .strings
            .iter_mut()
            .flat_map(|string| &mut string.entries)
        {
            let raise = raise(pluck.loudness, median, *recorded, strength);
            if raise > 1.0 {
                for x in &mut pluck.direct {
                    *x /= raise;
                }
            }
        }
    }

    /// The set's reference strength and its median loudness (see [`REFERENCE_STRENGTH`]).
    fn reference(&self) -> Option<&(f32, f32)> {
        self.medians.iter().min_by(|a, b| {
            (a.0 - REFERENCE_STRENGTH)
                .abs()
                .total_cmp(&(b.0 - REFERENCE_STRENGTH).abs())
        })
    }

    /// The embedded `set` at `sample_rate`, shared: made the first time it is asked for at
    /// that rate, then the same for every engine (a lock and maybe the loading: never on
    /// the audio thread).
    pub fn shared(set: PluckSet, sample_rate: u32) -> Option<Arc<PluckBank>> {
        type Cache = Vec<((PluckSet, u32), Option<Arc<PluckBank>>)>;
        static CACHE: Mutex<Cache> = Mutex::new(Vec::new());
        let mut cache = CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, bank)) = cache.iter().find(|(key, _)| *key == (set, sample_rate)) {
            return bank.clone();
        }
        let bank = PluckBank::load(set, sample_rate).map(Arc::new);
        cache.push(((set, sample_rate), bank.clone()));
        bank
    }

    /// `file` at `sample_rate`.
    pub fn from_file(file: &PluckFile, sample_rate: u32) -> Option<PluckBank> {
        let loop_part = Resampler::new(file.loop_rate, sample_rate);
        let direct_part = Resampler::new(file.direct_rate, sample_rate);
        let strings: Vec<BankString> = file
            .strings
            .iter()
            .filter(|string| string.open.is_finite() && string.open > 0.0)
            .map(|string| BankString {
                open: string.open,
                entries: string
                    .entries
                    .iter()
                    .map(|entry| {
                        (
                            entry.fret,
                            entry.velocity.clamp(0.01, 1.0),
                            RecordedPluck {
                                excitation: loop_part.run(&entry.excitation),
                                direct: direct_part.run(&entry.direct),
                                onset: PRE_SECONDS * sample_rate as f32,
                                loudness: 0.0,
                                attack_top: 0.0,
                                brightness: 0.0,
                                brightening: [0.0; TONE_SHIFTS.len()],
                                roughness: 0.0,
                                tone_reach: 1.0,
                                rough: false,
                                sped_top: 2.0 * file.loop_top,
                                recorded_brightness: entry.recorded_brightness,
                                aim: 0.0,
                            },
                        )
                    })
                    .collect(),
            })
            .filter(|string| !string.entries.is_empty())
            .collect();
        (!strings.is_empty()).then_some(PluckBank {
            strings,
            medians: Vec::new(),
            median_top: 0.0,
            palm: false,
            home: None,
            brightens: true,
        })
    }

    /// The pluck for a note on the string whose open pitch is `open` (Hz), at `fret`,
    /// played at `velocity` (0 to 1): the nearest string, fret (the acoustics': the
    /// string's [`PluckBank::home`] fret, whatever the note's) and strength the set has,
    /// the amplitude that scales it to the note's strength, and the speed that brings it
    /// from the note it was recorded on to this one (see
    /// [`crate::StringVoice::pluck_recorded_at`]).
    pub fn choose(&self, open: f32, fret: u8, velocity: f32) -> Option<(&RecordedPluck, f32, f32)> {
        let open = if open.is_finite() && open > 0.0 {
            open
        } else {
            return None;
        };
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (string, on_string) = self.source(open, fret, velocity)?;
        let home = self.home.unwrap_or(on_string);
        let (nearest_fret, recorded_velocity, pluck) = Self::take_for(string, home, velocity)?;

        let semitones = f32::from(fret) - f32::from(nearest_fret);
        let speed = open / string.open * (semitones / 12.0).exp2();
        Some((
            pluck,
            self.amplitude(pluck, *recorded_velocity, velocity),
            speed,
        ))
    }

    /// The set's string nearest (by open pitch) to a string open at `open` Hz.
    fn nearest_string(&self, open: f32) -> Option<&BankString> {
        self.strings.iter().min_by(|a, b| {
            let distance = |s: &BankString| (s.open / open).ln().abs();
            distance(a).total_cmp(&distance(b))
        })
    }

    /// The fret of `string` that plays the pitch of `fret` on a string open at `open` Hz:
    /// the fret itself on one of the set's own strings, and on a string the set does not
    /// have (a drop tuning's low A or B, a bass's low A) the fret of the same pitch, at
    /// least the open string. Taken by its fret number, a drop A's 10th fret (G2) took the
    /// low E's 12th-fret take (E3) slowed down 9 semitones, and its attack (the pick's
    /// sound and the take's own pitch glide, stretched to 1.7 times its length) lay up to
    /// 34 cents sharp of the note (2026-12-02, the tuning audit).
    fn fret_on(string: &BankString, open: f32, fret: u8) -> u8 {
        let shift = 12.0 * (open / string.open).log2();
        let at = (f32::from(fret) + shift).round();
        if at.is_finite() {
            at.clamp(0.0, f32::from(u8::MAX)) as u8
        } else {
            fret
        }
    }

    /// [`PluckBank::tone`]'s fret for a note at `fret` on a string open at `open` Hz played
    /// at `velocity`: the fret of the set's string whose takes [`PluckBank::choose`]
    /// chooses from.
    pub fn fret_for(&self, open: f32, fret: u8, velocity: f32) -> u8 {
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.source(open, fret, velocity)
            .map_or(fret, |(_, on_string)| on_string)
    }

    /// The set's string whose takes play a note at `fret` on a string open at `open` Hz
    /// played at `velocity`, and the fret on it of the note's pitch: the string nearest
    /// by open pitch (always, where the set plays one take per string, [`PluckBank::home`]);
    /// but where its take for the note is rough, the neighbouring string
    /// (within [`NEIGHBOUR_SEMITONES`]) when a clean take of the note's strength lies
    /// nearer the note there than on its own string (2026-12-18: a string tuned to G#
    /// took the steel's G-string fret-12 mf take for its frets 12-15, which rattled as
    /// it was picked, "plucked with teeth"; its own string's next mf take was at fret 5,
    /// the B string's at fret 12, one semitone off).
    fn source(&self, open: f32, fret: u8, velocity: f32) -> Option<(&BankString, u8)> {
        let string = self.nearest_string(open)?;
        let on_string = Self::fret_on(string, open, fret);
        if self.home.is_some() {
            return Some((string, on_string));
        }
        let regular = Self::nearest_frets(string, on_string)
            .next()
            .and_then(|at| Self::strength_at(string, at, velocity, false));
        if !regular.is_some_and(|(_, _, pluck)| pluck.rough) {
            return Some((string, on_string));
        }
        let own = Self::stand_in(string, on_string, velocity).map(|at| at.abs_diff(on_string));
        let distance = |s: &BankString| (s.open / open).ln().abs();
        let neighbour = self
            .strings
            .iter()
            .filter(|other| !std::ptr::eq(*other, string))
            .filter(|other| 12.0 * distance(other) / std::f32::consts::LN_2 <= NEIGHBOUR_SEMITONES)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .and_then(|other| {
                let at = Self::fret_on(other, open, fret);
                Self::stand_in(other, at, velocity).map(|found| (other, at, found.abs_diff(at)))
            });
        match (own, neighbour) {
            (Some(own), Some((other, at, there))) if there < own => Some((other, at)),
            (None, Some((other, at, _))) => Some((other, at)),
            _ => Some((string, on_string)),
        }
    }

    /// The frets of `string` with takes, nearest `fret` first (the lower of two as near),
    /// walked outward without collecting them: this runs on the audio thread at every
    /// note.
    fn nearest_frets(string: &BankString, fret: u8) -> impl Iterator<Item = u8> + '_ {
        let farthest = string
            .entries
            .iter()
            .map(|(at, ..)| at.abs_diff(fret))
            .max()
            .unwrap_or(0);
        (0..=farthest)
            .flat_map(move |distance| {
                let lower = fret.checked_sub(distance);
                let upper = (distance > 0).then(|| fret.checked_add(distance)).flatten();
                lower.into_iter().chain(upper)
            })
            .filter(|at| string.entries.iter().any(|(entry, ..)| entry == at))
    }

    /// Of `string`'s takes at fret `at`, the strength nearest `velocity` (of the clean
    /// ones when `clean`).
    fn strength_at(
        string: &BankString,
        at: u8,
        velocity: f32,
        clean: bool,
    ) -> Option<(u8, &f32, &RecordedPluck)> {
        string
            .entries
            .iter()
            .filter(|(entry_fret, _, pluck)| *entry_fret == at && (!clean || !pluck.rough))
            .min_by(|a, b| (a.1 - velocity).abs().total_cmp(&(b.1 - velocity).abs()))
            .map(|(at, recorded, pluck)| (*at, recorded, pluck))
    }

    /// The nearest fret of `string` (within [`STAND_IN_FRETS`] of `fret`) whose take of
    /// the strength nearest `velocity` is clean.
    fn stand_in(string: &BankString, fret: u8, velocity: f32) -> Option<u8> {
        Self::nearest_frets(string, fret)
            .take_while(|at| at.abs_diff(fret) <= STAND_IN_FRETS)
            .find(|at| {
                Self::strength_at(string, *at, velocity, false).is_some_and(|(_, _, p)| !p.rough)
            })
    }

    /// The take of `string` for a note at `fret` played at `velocity`: of the nearest fret
    /// the set has, the strength nearest the note's. A rough take (see
    /// [`RecordedPluck::rough`]) gives way to the note's strength at the next nearest fret
    /// (within [`STAND_IN_FRETS`]): a take of another strength rings as bright as it was
    /// played (2026-12-02, the steel's high E: its fret-5 ff take standing in at mf rang
    /// 14 dB brighter than the mf takes around it). Then to any clean take, nearest fret
    /// first; only where every take is rough is one played.
    fn take_for(
        string: &BankString,
        fret: u8,
        velocity: f32,
    ) -> Option<(u8, &f32, &RecordedPluck)> {
        let frets = || Self::nearest_frets(string, fret);
        let nearest = |at: u8, clean: bool| Self::strength_at(string, at, velocity, clean);
        Self::stand_in(string, fret, velocity)
            .and_then(|at| nearest(at, false))
            .or_else(|| frets().find_map(|at| nearest(at, true)))
            .or_else(|| nearest(frets().next()?, false))
    }

    /// The amplitude that plays `pluck` (recorded at strength `recorded`) at `velocity`:
    /// as loud as the set's reference strength scaled by the velocity, whatever the take
    /// itself measured, so the dynamics follow one smooth curve (2026-11-29: the takes'
    /// labels did not match their loudness; the electric's hard takes played softer than
    /// its medium ones, f under mf, and the acoustic's and the bass's jumped by up to 10 dB
    /// from one dynamic to the next). A take not measured yet scales by its label; the
    /// evening out is held within [`EVEN_OUT_DB`] of that.
    ///
    /// A palm-mute set plays each take as loud as it was recorded: its takes were all played
    /// at one strength, and evened out, its low E's chug (the loudest, as on the guitar)
    /// came out up to 7 dB weaker (2026-12-10).
    fn amplitude(&self, pluck: &RecordedPluck, recorded: f32, velocity: f32) -> f32 {
        let by_label = velocity / recorded.max(0.01);
        if self.palm {
            return by_label;
        }
        match self.reference() {
            Some(&(strength, median)) => {
                by_label * raise(pluck.loudness, median, recorded, strength)
            }
            None => by_label,
        }
    }

    /// Like [`PluckBank::choose`] for a strummed note: the nearest string and fret, but of
    /// its plucks played at least about as hard as the note (strumming puts more into the
    /// strings than an aimed note) the `turn`th, so a strum's strings and repeated strums
    /// do not all take the same take (one odd take was heard on every stroke of a chord,
    /// 2026-11-28). Scaled to the note's strength.
    pub fn choose_strong(
        &self,
        open: f32,
        fret: u8,
        velocity: f32,
        turn: usize,
    ) -> Option<(&RecordedPluck, f32, f32)> {
        let (nearest, _, speed) = self.choose(open, fret, velocity)?;
        let velocity = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        // The same string and fret as `choose` took: the entries beside its pluck.
        let string = self.strings.iter().find(|string| {
            string
                .entries
                .iter()
                .any(|(_, _, pluck)| std::ptr::eq(pluck, nearest))
        })?;
        let fret = string
            .entries
            .iter()
            .find(|(_, _, pluck)| std::ptr::eq(pluck, nearest))
            .map(|(fret, ..)| *fret)?;
        let clean = |pluck: &RecordedPluck| {
            !pluck.rough && pluck.attack_top <= self.median_top + NOISY_TOP_DB
        };
        let any_clean = string.entries.iter().any(|(entry_fret, recorded, pluck)| {
            *entry_fret == fret && *recorded >= velocity - STRONG_MARGIN && clean(pluck)
        });
        // Strong enough, and not a take that rattled (unless every one did).
        let strong = |(entry_fret, recorded, pluck): &&(u8, f32, RecordedPluck)| {
            *entry_fret == fret
                && *recorded >= velocity - STRONG_MARGIN
                && (clean(pluck) || !any_clean)
        };
        let count = string.entries.iter().filter(strong).count();
        let (_, recorded, pluck) = string
            .entries
            .iter()
            .filter(strong)
            .nth(turn.checked_rem(count)?)?;
        // As loud as every other pluck at its strength (a strum strikes every string about
        // alike; the recordings' single notes were not: the high E's soft, an open G's
        // medium take odd), see [`PluckBank::amplitude`].
        Some((pluck, self.amplitude(pluck, *recorded, velocity), speed))
    }
}

/// How much a take recorded at strength `recorded` that plays at `loudness` is evened out
/// to the set's curve (`median` at strength `strength`), within [`EVEN_OUT_DB`] (1 for a
/// take not measured yet). The same at every velocity.
/// Strikes `voice` with `pluck` at its own speed and full strength, as a palm mute when
/// `palm` (for the measures of a set's takes).
fn strike(voice: &mut crate::StringVoice, palm: bool, frequency: f32, pluck: &RecordedPluck) {
    let colour = crate::PluckColour::default();
    if palm {
        voice.pluck_recorded_onset_palm(frequency, 1.0, 1.0, pluck, colour);
    } else {
        voice.pluck_recorded_onset(frequency, 1.0, 1.0, pluck, colour);
    }
}

fn raise(loudness: f32, median: f32, recorded: f32, strength: f32) -> f32 {
    if loudness > 0.0 && median > 0.0 {
        let limit = 10.0_f32.powf(EVEN_OUT_DB / 20.0);
        (median * recorded.max(0.01) / (strength.max(0.01) * loudness)).clamp(1.0 / limit, limit)
    } else {
        1.0
    }
}

/// How much brighter than the set's middle a take's attack may be and still be strummed
/// (dB, see [`RecordedPluck::attack_top`]): a rattling take on every other stroke sounded
/// like a strip of paper between the strings (2026-11-28).
const NOISY_TOP_DB: f32 = 8.0;

/// `direct`'s top (3-12 kHz) against its middle (0.2-1.5 kHz), dB.
fn attack_top(direct: &[f32], rate: f32) -> f32 {
    let band = |low: f32, high: f32| band_energy(direct, rate, low, high);
    10.0 * (band(3_000.0, 12_000.0).max(1e-20) / band(200.0, 1_500.0).max(1e-20)).log10()
}

/// The energy of `samples` between `low` and `high` Hz (two second-order sections each
/// side).
fn band_energy(samples: &[f32], rate: f32, low: f32, high: f32) -> f32 {
    let mut filters = [
        Biquad::highpass(rate, low, 0.707),
        Biquad::highpass(rate, low, 0.707),
        Biquad::lowpass(rate, high, 0.707),
        Biquad::lowpass(rate, high, 0.707),
    ];
    samples
        .iter()
        .map(|x| {
            let y = filters
                .iter_mut()
                .fold(*x, |value, filter| filter.process(value));
            y * y
        })
        .sum::<f32>()
}

/// When after its attack a pluck's brightness is measured (seconds): what rings on once
/// the attack has passed, where a borrowed take was heard harsh (as the
/// second note starts ringing).
const TONE_WINDOW: (f32, f32) = (0.03, 0.10);
/// How far a take is sped up (or, below 0, slowed down) to measure how its brightness moves
/// (semitones): a take one semitone off its own speed already rang up to 10 dB apart from
/// it, so the near shifts are measured, not only a slope. Every whole semitone (a borrowed
/// fret is one): measured every second one, a straight line between -3 and -1 missed the
/// steel's A-string fret-12 take at -2 by about 10 dB, and its fret 10 rang that much
/// brighter than frets 9 and 11 (2026-12-02, after the stretch tuning moved the note 2
/// cents).
pub(crate) const TONE_SHIFTS: [f32; 22] = [
    -7.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0,
    11.0, 12.0, 13.0, 14.0, 15.0,
];

/// How much brighter than at its own speed a take rings `shifted` semitones faster, from
/// its measured `brightening` (0 at its own speed, straight between the shifts measured,
/// held beyond them).
fn brightening_at(brightening: &[f32; TONE_SHIFTS.len()], shifted: f32) -> f32 {
    if !shifted.is_finite() {
        return 0.0;
    }
    let mut points: Vec<(f32, f32)> = TONE_SHIFTS
        .iter()
        .copied()
        .zip(brightening.iter().copied())
        .filter(|(_, value)| value.is_finite())
        .collect();
    points.push((0.0, 0.0));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
        return 0.0;
    };
    if shifted <= first.0 {
        return first.1;
    }
    if shifted >= last.0 {
        return last.1;
    }
    points
        .windows(2)
        .find_map(|pair| match pair {
            [(x0, y0), (x1, y1)] if shifted >= *x0 && shifted <= *x1 && x1 > x0 => {
                Some(y0 + (y1 - y0) * (shifted - x0) / (x1 - x0))
            }
            _ => None,
        })
        .unwrap_or(0.0)
}
/// How far a take's attack's top may stand over its neighbours' before it counts as
/// rattling (dB, see [`PluckBank::mark_rattles`]): the rattling takes of the acoustics'
/// sets stand 14-19 over theirs; at 12 the steel's open high E ff (11.2 over, a click at
/// the top in its first 15 ms) still played (2026-12-18).
const RATTLE_DB: f32 = 11.0;
/// How far (semitones, open pitch) a neighbouring string of the set may be to stand in
/// for a rough take (see [`PluckBank::source`]): the next string up or down.
const NEIGHBOUR_SEMITONES: f32 = 5.0;
/// How far (semitones) the tone of a set playing the nearest fret's take is measured
/// moved (see [`TONE_SHIFTS`]).
const NEAREST_SHIFTS: f32 = 5.0;
/// The fret whose takes an acoustic set plays all along each string (see
/// [`PluckBank::home`]).
const HOME_FRET: u8 = 5;
/// How far from a note's fret a take of its own strength may stand in for a rough one
/// (frets).
const STAND_IN_FRETS: u8 = 7;
/// Where a take's roughness is measured: seconds after its attack (what rings on once the
/// attack's own noise has passed).
const ROUGH_START: f32 = 0.03;
/// How many periods of its note a take's roughness is measured over (at least 80 ms, at
/// most to [`ROUGH_LONGEST`] after the attack): fewer could not tell a low string's
/// harmonics from what lies between them.
const ROUGH_PERIODS: f32 = 30.0;
const ROUGH_LONGEST: f32 = 0.4;

/// When after its attack a take of a note at `frequency` is measured for roughness
/// (seconds).
fn rough_window(frequency: f32) -> (f32, f32) {
    let periods = if frequency.is_finite() && frequency > 0.0 {
        ROUGH_PERIODS / frequency
    } else {
        0.0
    };
    (
        ROUGH_START,
        (ROUGH_START + periods.max(0.08)).min(ROUGH_LONGEST),
    )
}
/// How much rougher than its string's median a take may be and still be played (dB):
/// measured where the partials ring (see [`ring_partials`]), the clean takes lie at most
/// 17 dB above their string's median, the three found rough 23-47 dB above.
const ROUGH_DB: f32 = 20.0;

/// The band a take's roughness is measured in, Hz.
const ROUGH_BAND: (f32, f32) = (1_500.0, 7_000.0);
/// How far from where the spacing so far puts it a partial is looked for, as a share of
/// the spacing, and how far the spacing may change from one partial to the next.
const PARTIAL_REACH: f32 = 0.3;
const SPACING_CHANGE: (f32, f32) = (0.8, 1.25);

/// The power spectrum of `samples` (Hann window, zero-padded to at least four times their
/// length) and how many Hz its bins lie apart.
fn power_spectrum(samples: &[f32], rate: f32) -> (Vec<f32>, f32) {
    let fft = crate::fft::Fft::new(samples.len().saturating_mul(4));
    let size = samples.len().saturating_mul(4).max(2).next_power_of_two();
    let length = samples.len().max(1) as f32;
    let mut data: Vec<crate::fft::Complex> = (0..size)
        .map(|index| {
            samples
                .get(index)
                .map_or_else(crate::fft::Complex::default, |x| {
                    let window = 0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / length).cos();
                    crate::fft::Complex::new(x * window, 0.0)
                })
        })
        .collect();
    fft.forward(&mut data);
    let power = data
        .iter()
        .take(size / 2)
        .map(|bin| bin.re * bin.re + bin.im * bin.im)
        .collect();
    (power, rate / size as f32)
}

/// The power of `power` (bins `step` Hz apart) at `hz`, the nearest bin.
fn power_at(power: &[f32], step: f32, hz: f32) -> f32 {
    let bin = (hz / step).round();
    if bin.is_finite() && bin >= 0.0 {
        power.get(bin as usize).copied().unwrap_or(0.0)
    } else {
        0.0
    }
}

/// Where the partials of a note at `frequency` on a string of `model` open at `open` ring,
/// Hz, up to the top of [`ROUGH_BAND`]: found on the computed pluck over `span` (samples
/// after its strike), clean and in the same loop as every take. Partial 1 is looked for
/// near `frequency`, each next one where the spacing so far puts it (a stiff string's
/// spacing grows). The model's high partials do not sit where the textbook's
/// `n f sqrt(1 + B n^2)` puts them (its stiffness is fitted up to the 16th; the 40th of
/// an open low E sat three spacings off), and a take measured at those places read rough
/// or clean by chance (2026-12-02: a change of the stiffness fit turned the electric's
/// and the steel's open low E takes rough, and a slowed fret-5 take played the open E).
fn ring_partials(
    model: crate::StringModel,
    open: f32,
    frequency: f32,
    span: std::ops::Range<usize>,
    rate: f32,
) -> Vec<f32> {
    if !(frequency.is_finite() && frequency > 0.0) {
        return Vec::new();
    }
    let mut voice = crate::StringVoice::new(rate, 25.0, model);
    voice.set_open(open);
    voice.pluck(crate::Pluck {
        frequency,
        velocity: 0.8,
        attack: crate::Attack::Pick,
        palm_mute: false,
        dead: false,
        harmonic: false,
    });
    let mut out = vec![0.0_f32; span.end.div_ceil(64).saturating_mul(64)];
    for block in out.chunks_mut(64) {
        voice.render(block);
    }
    let (power, step) = power_spectrum(out.get(span).unwrap_or_default(), rate);
    let peak_near = |at: f32, reach: f32| {
        let first = ((at - reach) / step).max(1.0) as usize;
        let last = ((at + reach) / step) as usize;
        let best = (first..=last)
            .filter_map(|bin| power.get(bin).map(|p| (bin, *p)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        best.map_or(at, |(bin, here)| {
            // Between the bins: the parabola through the peak and its neighbours.
            let before = power.get(bin.saturating_sub(1)).copied().unwrap_or(here);
            let after = power.get(bin.saturating_add(1)).copied().unwrap_or(here);
            let curve = before - 2.0 * here + after;
            let offset = if curve.abs() > f32::MIN_POSITIVE {
                (0.5 * (before - after) / curve).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            (bin as f32 + offset) * step
        })
    };
    let mut found: Vec<f32> = Vec::new();
    let mut spacing = frequency;
    let mut expected = frequency;
    while expected < ROUGH_BAND.1 + spacing && found.len() < 400 {
        let at = peak_near(expected, PARTIAL_REACH * spacing);
        if let Some(last) = found.last() {
            let (low, high) = SPACING_CHANGE;
            spacing = (at - last).clamp(low * spacing, high * spacing);
        }
        found.push(at);
        expected = at + spacing;
    }
    found
}

/// What of `samples` (a note at `frequency` whose partials ring at `partials`, Hz, see
/// [`ring_partials`]) lies between its partials against what lies on them, in
/// [`ROUGH_BAND`], dB (Hann window).
fn roughness(samples: &[f32], partials: &[f32], frequency: f32, rate: f32) -> f32 {
    if samples.is_empty() || !(frequency.is_finite() && frequency > 0.0) {
        return 0.0;
    }
    let (power, step) = power_spectrum(samples, rate);
    let at = |hz: f32| power_at(&power, step, hz);
    let (mut on, mut between) = (0.0_f32, 0.0_f32);
    for pair in partials.windows(2) {
        let [here, next] = pair else { continue };
        if *here >= ROUGH_BAND.0 && *next < ROUGH_BAND.1 {
            // Its peak (a little either side, as the window smears it), and what lies a
            // third and two thirds of the way to the next.
            let near = 0.03 * frequency;
            on += at(*here).max(at(here - near)).max(at(here + near));
            for share in [1.0 / 3.0, 2.0 / 3.0] {
                between += at(here + (next - here) * share);
            }
        }
    }
    10.0 * (between.max(1e-30) / on.max(1e-30)).log10()
}

/// The tone a take is played with to see how much of it the brightness measured shows (dB).
const TONE_PROBE_DB: f32 = 6.0;
/// How far a take may ring from its recording's brightness (with its set's colour on the
/// string, see [`RecordedPluck::aim`]) before it is evened to it (dB either way): the
/// nylon's finger takes, cut alike, lie within about this of theirs.
const AIM_TOLERANCE_DB: f32 = 2.0;
/// The most a take's tone is evened along the fretboard (dB either way). At 12 the
/// steel's D-string fret-5 mf take (12 dB brighter on the string than recorded), played a
/// fret up, stayed 10 dB brighter than the frets around it once evened to its recording;
/// at 18 still 10 once the string's highs died alike at every pitch (2026-12-18).
const MAX_TONE_DB: f32 = 24.0;

/// The brightness of a pluck rendered from its start (its attack [`PRE_SECONDS`] in) over
/// [`TONE_WINDOW`]: its top (from [`crate::TONE_CORNER`] to 6 kHz, where a borrowed take's ring was heard
/// harsh) against its middle (0.2-1.5 kHz), dB, from the spectrum of the window
/// (Hann-windowed): the middle stands up to 60 dB over the top, more than band filters
/// keep apart (their leak hid the top, 2026-12-02).
pub fn ring_brightness(out: &[f32], rate: f32) -> f32 {
    let at = |seconds: f32| ((PRE_SECONDS + seconds) * rate) as usize;
    let window = out
        .get(at(TONE_WINDOW.0)..at(TONE_WINDOW.1))
        .unwrap_or_default();
    if window.is_empty() {
        return 0.0;
    }
    // The transform's size, as `Fft::new` rounds it.
    let size = window.len().max(2).next_power_of_two();
    let fft = crate::fft::Fft::new(size);
    let length = window.len() as f32;
    let mut data: Vec<crate::fft::Complex> = (0..size)
        .map(|index| {
            let value = window.get(index).map_or(0.0, |x| {
                x * (0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / length).cos())
            });
            crate::fft::Complex::new(value, 0.0)
        })
        .collect();
    fft.forward(&mut data);
    let band = |low: f32, high: f32| {
        let bin = |hz: f32| ((hz / rate * size as f32) as usize).min(size / 2);
        data.get(bin(low)..bin(high))
            .unwrap_or_default()
            .iter()
            .map(|value| value.re * value.re + value.im * value.im)
            .sum::<f32>()
    };
    let (top, middle) = (band(crate::TONE_CORNER, 6_000.0), band(200.0, 1_500.0));
    10.0 * (top.max(1e-30) / middle.max(1e-30)).log10()
}

/// How many partials [`PluckBank::played_partials`] measures.
pub const PLAYED_PARTIALS: usize = 8;
/// The part of a note [`partial_levels`] measures (seconds after its attack): the ring,
/// past the attack.
const PARTIALS_WINDOW: (f32, f32) = (0.1, 0.6);

/// The levels (dB, the loudest 0) of the first [`PLAYED_PARTIALS`] partials of `note`
/// (from its attack, at `frequency`) over [`PARTIALS_WINDOW`], from its spectrum
/// (Hann-windowed): each the strongest bin within 20 cents of its harmonic (a stiff
/// string's partials lie a little sharp).
pub fn partial_levels(note: &[f32], frequency: f32, rate: f32) -> [f32; PLAYED_PARTIALS] {
    let at = |seconds: f32| (seconds * rate) as usize;
    let window = note
        .get(at(PARTIALS_WINDOW.0)..at(PARTIALS_WINDOW.1).min(note.len()))
        .unwrap_or_default();
    let size = window.len().max(2).next_power_of_two();
    let fft = crate::fft::Fft::new(size);
    let length = window.len().max(1) as f32;
    let mut data: Vec<crate::fft::Complex> = (0..size)
        .map(|index| {
            let value = window.get(index).map_or(0.0, |x| {
                x * (0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / length).cos())
            });
            crate::fft::Complex::new(value, 0.0)
        })
        .collect();
    fft.forward(&mut data);
    let bin = |hz: f32| hz / rate * size as f32;
    let mut levels = [0.0_f32; PLAYED_PARTIALS];
    for (k, level) in levels.iter_mut().enumerate() {
        let harmonic = frequency * (k as f32 + 1.0);
        let low = bin(harmonic * (-20.0_f32 / 1200.0).exp2()).floor() as usize;
        let high = (bin(harmonic * (20.0_f32 / 1200.0).exp2()).ceil() as usize).min(size / 2);
        let power = data
            .get(low..=high.max(low))
            .unwrap_or_default()
            .iter()
            .map(|value| value.re * value.re + value.im * value.im)
            .fold(0.0_f32, f32::max);
        *level = 10.0 * power.max(1e-30).log10();
    }
    let top = levels.iter().copied().fold(f32::MIN, f32::max);
    levels.map(|level| level - top)
}

/// How long after its attack a pluck's loudness is measured (seconds).
const LOUDNESS_SECONDS: f32 = 0.3;
/// How far a pluck is evened out to the set's loudness curve, at most (dB), against
/// scaling it by its strength's label.
const EVEN_OUT_DB: f32 = 12.0;
/// The recorded strength whose median loudness is the set's reference (the medium takes,
/// about mezzoforte).
const REFERENCE_STRENGTH: f32 = 0.62;

/// How much softer than a strummed note a pluck it takes may have been played (see
/// [`PluckBank::choose_strong`]).
const STRONG_MARGIN: f32 = 0.1;

/// The string's output filters for a recorded pluck at `sample_rate`: low cut and tone.
pub(crate) fn neutral_filters(sample_rate: f32, low_cut_q: f32) -> (Biquad, Biquad) {
    (
        Biquad::highpass(sample_rate, NEUTRAL_LOW_CUT, low_cut_q),
        Biquad::lowpass(sample_rate, NEUTRAL_TONE, NEUTRAL_RESONANCE),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use super::*;

    fn entry(fret: u8, velocity: f32, value: f32) -> PluckEntry {
        PluckEntry {
            fret,
            velocity,
            excitation: vec![value; 4],
            direct: vec![-value; 8],
            recorded_brightness: Some(value - 20.0),
        }
    }

    fn file() -> PluckFile {
        PluckFile {
            direct_rate: 48_000,
            loop_rate: 12_000,
            loop_top: LOOP_TOP,
            strings: vec![
                PluckString {
                    open: 41.2,
                    entries: vec![entry(0, 0.4, 0.1), entry(0, 0.9, 0.2), entry(12, 0.6, 0.3)],
                },
                PluckString {
                    open: 55.0,
                    entries: vec![entry(5, 0.6, 0.4)],
                },
            ],
        }
    }

    #[test]
    fn a_set_reads_back_as_written() {
        let file = file();
        let back = PluckFile::decode(&file.encode()).unwrap();
        assert_eq!(back.strings.len(), 2);
        assert_eq!(back.loop_rate, 12_000);
        let first = &back.strings[0].entries[2];
        assert_eq!((first.fret, first.velocity), (12, 0.6));
        assert!((first.excitation[0] - 0.3).abs() < 1e-4);
        assert!((first.direct[7] + 0.3).abs() < 1e-4);
        assert_eq!(first.recorded_brightness, Some(0.3 - 20.0));
        // A take whose recording was not measured reads back so.
        let mut unmeasured = file.clone();
        unmeasured.strings[1].entries[0].recorded_brightness = None;
        let back = PluckFile::decode(&unmeasured.encode()).unwrap();
        assert_eq!(back.strings[1].entries[0].recorded_brightness, None);
        assert!(PluckFile::decode(b"GSPK").is_none());
        assert!(PluckFile::decode(&[]).is_none());
        let mut truncated = file.encode();
        truncated.truncate(truncated.len() - 3);
        assert!(PluckFile::decode(&truncated).is_none());
    }

    #[test]
    fn a_drop_string_takes_the_take_nearest_its_pitch() {
        // 2026-12-02 (the tuning audit): a drop A's 10th fret (G2) took the low E's
        // 12th-fret take (E3) slowed down 9 semitones, its attack 34 cents sharp of the
        // string. Taken by pitch, every note of a drop A or B from the low E's pitch up
        // is at most a few semitones from its take (the set's takes lie at frets 0, 5 and
        // 12, and its open low E's are rough at this strength, so fret 5 stands in; the
        // notes below the low E can only take one slowed down).
        let bank = PluckBank::load(PluckSet::SteelPick, 48_000).unwrap();
        let low_e = 440.0 * ((40.0 - 69.0) / 12.0_f32).exp2();
        for key in [33_u8, 35] {
            let open = 440.0 * ((f32::from(key) - 69.0) / 12.0_f32).exp2();
            let below = 12.0 * (low_e / open).log2();
            for fret in (below.round() as u8)..=15 {
                let (_, _, speed) = bank.choose(open, fret, 0.8).unwrap();
                let semitones = (12.0 * speed.log2()).abs();
                let most = 5.1;
                assert!(
                    semitones <= most,
                    "key {key} fret {fret}: the take is {semitones:.1} semitones away"
                );
            }
            // On its own strings, a note keeps its fret's takes.
            assert_eq!(bank.fret_for(low_e, 7, 0.8), 7);
            assert_eq!(bank.fret_for(open, 10, 0.8), 10 - below.round() as u8);
        }
    }

    #[test]
    fn a_strum_leaves_out_the_takes_that_rattled() {
        // The acoustic's hard open high E rattled (its attack's top 19 dB above the set's
        // middle): strummed, the string takes its clean takes only.
        let bank = PluckBank::load(PluckSet::SteelPick, 48_000).unwrap();
        for open in [82.41, 110.0, 146.83, 196.0, 246.94, 329.63] {
            for fret in [0_u8, 2, 3] {
                for turn in 0..4 {
                    let (pluck, ..) = bank.choose_strong(open, fret, 0.62, turn).unwrap();
                    // A clean take of the same string and fret, as the strum chooses from
                    // (when every one of them is bright, all of them are played).
                    let (string, take_fret) = bank
                        .strings
                        .iter()
                        .find_map(|string| {
                            string
                                .entries
                                .iter()
                                .find(|(_, _, other)| std::ptr::eq(other, pluck))
                                .map(|(fret, ..)| (string, *fret))
                        })
                        .unwrap();
                    let clean = string.entries.iter().any(|(other_fret, recorded, other)| {
                        *other_fret == take_fret
                            && *recorded >= 0.62 - STRONG_MARGIN
                            && other.attack_top <= bank.median_top + NOISY_TOP_DB
                    });
                    assert!(
                        pluck.attack_top <= bank.median_top + NOISY_TOP_DB || !clean,
                        "{open} Hz fret {fret} turn {turn}: {:.1} dB over the middle",
                        pluck.attack_top - bank.median_top
                    );
                }
            }
        }
    }

    #[test]
    fn a_strummed_note_takes_the_strong_plucks_in_turn() {
        let bank = PluckBank::from_file(&file(), 48_000).unwrap();
        let level = |pluck: &RecordedPluck| pluck.direct[0];
        // The open low E at 0.4: its plucks at 0.4 and 0.9 by turns, each scaled to 0.4.
        let (a, amplitude_a, _) = bank.choose_strong(41.2, 0, 0.4, 0).unwrap();
        let (b, amplitude_b, _) = bank.choose_strong(41.2, 0, 0.4, 1).unwrap();
        assert!((level(a) - level(b)).abs() > 0.05);
        assert!((amplitude_a * 0.4 - 0.4).abs() < 1e-3 || (amplitude_a * 0.9 - 0.4).abs() < 1e-3);
        assert!((amplitude_b * 0.4 - 0.4).abs() < 1e-3 || (amplitude_b * 0.9 - 0.4).abs() < 1e-3);
        let (c, ..) = bank.choose_strong(41.2, 0, 0.4, 2).unwrap();
        assert!((level(a) - level(c)).abs() < 1e-6, "round again");
        // Hard: only the hard pluck is strong enough.
        for turn in 0..3 {
            let (pluck, amplitude, _) = bank.choose_strong(41.2, 0, 0.9, turn).unwrap();
            assert!((level(pluck) + 0.2).abs() < 1e-3 && (amplitude - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_note_takes_the_nearest_string_fret_and_strength() {
        let bank = PluckBank::from_file(&file(), 48_000).unwrap();
        let level = |pluck: &RecordedPluck| pluck.direct[0];
        // The low E, open, hard: the hard open pluck, scaled to the note.
        let (pluck, amplitude, speed) = bank.choose(41.2, 0, 0.9).unwrap();
        assert!((level(pluck) + 0.2).abs() < 1e-3);
        assert!((amplitude - 1.0).abs() < 1e-6);
        assert!((speed - 1.0).abs() < 1e-6);
        // Fret 9 on the E is nearer the 12th than the open string: played three semitones
        // slower.
        let (pluck, amplitude, speed) = bank.choose(41.2, 9, 0.3).unwrap();
        assert!((level(pluck) + 0.3).abs() < 1e-3);
        assert!((amplitude - 0.5).abs() < 1e-6);
        assert!((speed - (-3.0_f32 / 12.0).exp2()).abs() < 1e-5);
        // A low B (no string of its own) takes the E, slower; a D takes the A, faster.
        let (_, _, speed) = bank.choose(30.9, 0, 0.4).unwrap();
        assert!((speed - 30.9 / 41.2).abs() < 1e-5);
        let (pluck, _, speed) = bank.choose(73.4, 3, 0.6).unwrap();
        assert!((level(pluck) + 0.4).abs() < 1e-3);
        assert!((speed - 73.4 / 55.0 * (-2.0_f32 / 12.0).exp2()).abs() < 1e-5);
        assert!(bank.choose(f32::NAN, 0, 0.5).is_none());
    }

    #[test]
    fn resampling_keeps_a_low_tone_and_its_length() {
        let tone: Vec<f32> = (0..1_200)
            .map(|i| (std::f32::consts::TAU * 200.0 * i as f32 / 12_000.0).sin())
            .collect();
        let up = resample(&tone, 12_000, 48_000);
        assert_eq!(up.len(), 4_800);
        // Away from the edges it is the same tone at the new rate.
        for (n, value) in up.iter().enumerate().take(3_800).skip(1_000) {
            let expected = (std::f32::consts::TAU * 200.0 * n as f32 / 48_000.0).sin();
            assert!((value - expected).abs() < 0.01, "{n}: {value} {expected}");
        }
        let down = resample(&up, 48_000, 44_100);
        assert_eq!(down.len(), 4_410);
    }

    #[test]
    fn every_embedded_set_loads() {
        for set in PluckSet::ALL {
            let bank = PluckBank::load(set, 48_000).unwrap_or_else(|| panic!("{set:?}"));
            assert!(bank.choose(82.4, 0, 0.6).is_some(), "{set:?}");
        }
    }
}

#[cfg(test)]
mod dynamics_tests {
    #![allow(clippy::unwrap_used)]

    use super::{
        AIM_TOLERANCE_DB, MAX_TONE_DB, PLAYED_PARTIALS, PRE_SECONDS, PluckBank, PluckFile,
        PluckSet, TONE_WINDOW, ring_brightness,
    };

    /// Each acoustic take plays at its own note as it did when its set was cut
    /// (`data/plucks/played.txt`, see [`PluckBank::played_partials`]): a take is cut by
    /// dividing its recording by the string model's response, so a change of the string
    /// model leaves the takes off their recordings until they are cut again. (2026-12-18:
    /// cut before five changes of the model, the steel's fret-12 takes rang their 7th and 8th
    /// partials up to 29 dB above the recording, and the A string sounded broken from fret 9
    /// up.) The partials far down (below -40 dB) may move further.
    #[test]
    fn the_acoustic_takes_play_as_they_were_cut() {
        let listed = include_str!("../data/plucks/played.txt");
        let mut sets = 0;
        for set in PluckSet::ALL {
            let name = set.file_name().trim_end_matches(".gspk");
            let rows: Vec<Vec<f32>> = listed
                .lines()
                .filter(|line| line.split_whitespace().next() == Some(name))
                .map(|line| {
                    line.split_whitespace()
                        .skip(1)
                        .map(|value| value.parse().unwrap())
                        .collect()
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            sets += 1;
            let bank = PluckBank::load(set, 48_000).unwrap();
            let played = bank.played_partials(set.instrument().strings(), 48_000);
            assert_eq!(played.len(), rows.len(), "{set:?}: takes listed");
            for (open, fret, velocity, levels) in played {
                let row = rows
                    .iter()
                    .find(|row| {
                        row.len() == 3 + PLAYED_PARTIALS
                            && (row[0] - open).abs() < 0.01
                            && row[1] == f32::from(fret)
                            && (row[2] - velocity).abs() < 0.01
                    })
                    .unwrap_or_else(|| {
                        panic!("{set:?} {open} Hz fret {fret} at {velocity}: not listed")
                    });
                for (k, (now, cut)) in levels.iter().zip(&row[3..]).enumerate() {
                    let tolerance = if cut.min(*now) < -40.0 { 6.0 } else { 2.0 };
                    assert!(
                        (now - cut).abs() < tolerance,
                        "{set:?} {open} Hz fret {fret} at {velocity}: partial {} plays at {now:.1} dB, \
                         {cut:.1} dB as cut; has the string model changed? Then cut the acoustic \
                         sets again (examples/plucks.rs) and listen",
                        k + 1
                    );
                }
            }
        }
        assert_eq!(sets, 4, "the four acoustic sets are listed");
    }

    /// Each dynamic from mp to ff is louder than the one below it, by a step a listener
    /// takes for one dynamic, on every string of every set (2026-11-29: f played softer
    /// than mf on the electric, and the bass and the acoustic jumped by up to 10 dB). The
    /// softest ones are left out: the acoustic's softest high takes are held at the most
    /// the evening out may lift them.
    #[test]
    fn every_dynamic_is_a_little_louder_than_the_one_below() {
        let dynamics = [31_u8, 47, 63, 79, 95, 111];
        for set in PluckSet::ALL {
            let bank = PluckBank::load(set, 48_000).unwrap();
            for string in &bank.strings {
                let levels: Vec<f32> = dynamics
                    .iter()
                    .map(|&velocity| {
                        let velocity = f32::from(velocity) / 127.0;
                        let (pluck, amplitude, _) = bank.choose(string.open, 0, velocity).unwrap();
                        20.0 * (amplitude * pluck.loudness).log10()
                    })
                    .collect();
                for (step, pair) in levels.windows(2).enumerate().skip(2) {
                    let rise = pair[1] - pair[0];
                    assert!(
                        (0.5..4.0).contains(&rise),
                        "{set:?}, open {} Hz: dynamic {} to {} rises {rise:.1} dB ({levels:?})",
                        string.open,
                        step,
                        step + 1
                    );
                }
            }
        }
    }

    #[test]
    fn a_take_raised_to_the_set_keeps_its_pick_sound_at_its_strength() {
        // A riff (2026-12-02): a steel high E at fret 3 took the quiet
        // fret-5 take raised by 12 dB, its pick sound with it, harsh on every model. A
        // raised take's string comes up, its direct part stays where its label puts it.
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
        for set in [PluckSet::SteelPick, PluckSet::ElectricPick] {
            let raw =
                PluckBank::from_file(&PluckFile::decode(set.bytes()).unwrap(), 48_000).unwrap();
            let bank = PluckBank::load(set, 48_000).unwrap();
            let mut raised = 0;
            for (string, raw_string) in bank.strings.iter().zip(&raw.strings) {
                for ((fret, recorded, pluck), (_, _, raw_pluck)) in
                    string.entries.iter().zip(&raw_string.entries)
                {
                    let velocity = *recorded;
                    let by_label = 1.0;
                    let amplitude = bank.amplitude(pluck, *recorded, velocity);
                    let played = rms(&pluck.direct) * amplitude;
                    let as_labelled = rms(&raw_pluck.direct) * by_label;
                    assert!(
                        played <= as_labelled * 1.001,
                        "{set:?} {} Hz fret {fret} at {recorded}: direct {played} over {as_labelled}",
                        string.open
                    );
                    raised += usize::from(amplitude > 1.5);
                }
            }
            assert!(raised > 0, "{set:?}: the set has raised takes to check");
        }
    }

    /// The brightness each fret rings with along each string of `set` (at mf, frets 0-15),
    /// as playback plays it: the take `choose` gives, its tone from `tone`.
    fn along(set: PluckSet) -> Vec<(f32, Vec<f32>)> {
        let rate = 48_000.0_f32;
        let model = set.instrument().strings();
        let bank = PluckBank::load(set, 48_000).unwrap();
        [82.41_f32, 110.0, 146.83, 196.0, 246.94, 329.63]
            .into_iter()
            .map(|open| {
                let values = (0..=15_u8)
                    .map(|fret| {
                        let (pluck, _, speed) = bank.choose(open, fret, 0.62).unwrap();
                        let tone = bank.tone(fret, 0.62, pluck, speed);
                        let frequency = open * (f32::from(fret) / 12.0).exp2();
                        let mut voice = crate::StringVoice::new(rate, 25.0, model);
                        voice.set_open(open);
                        let colour = crate::PluckColour {
                            tone,
                            ..crate::PluckColour::default()
                        };
                        voice.pluck_recorded_onset(frequency, 1.0, speed, pluck, colour);
                        let mut out =
                            vec![0.0_f32; ((PRE_SECONDS + TONE_WINDOW.1) * rate) as usize];
                        for block in out.chunks_mut(64) {
                            voice.render(block);
                        }
                        ring_brightness(&out, rate)
                    })
                    .collect();
                (open, values)
            })
            .collect()
    }

    /// Along the acoustics' strings the ring's brightness moves evenly from fret to fret,
    /// with no step where one recorded take hands over to the next (2026-12-02: a high E
    /// at fret 3 was heard harsh on every model; on the steel the ring stepped by up
    /// to 24 dB between neighbouring frets). The string heard, the steel's high E,
    /// within 6 dB a fret; every other string within 10.
    #[test]
    fn the_ring_moves_evenly_along_the_acoustics_strings() {
        for set in [PluckSet::SteelPick, PluckSet::NylonFinger] {
            for (open, values) in along(set) {
                let limit = if set == PluckSet::SteelPick && open > 300.0 {
                    6.0
                } else {
                    10.0
                };
                for (fret, pair) in values.windows(2).enumerate() {
                    assert!(
                        (pair[1] - pair[0]).abs() <= limit,
                        "{set:?} {open} Hz: fret {fret} to {} goes {:.1} dB ({values:.1?})",
                        fret + 1,
                        pair[1] - pair[0]
                    );
                }
            }
        }
    }

    /// A take far rougher than its string's others (the steel's high E at fret 5, soft,
    /// whose partials beat with a tone at 11.4 times the note) is never played while a
    /// clean one is there: not at any fret, strength or strum turn.
    #[test]
    fn a_rough_take_is_not_played() {
        let mut found = 0;
        for set in PluckSet::ALL {
            let bank = PluckBank::load(set, 48_000).unwrap();
            found += bank
                .strings
                .iter()
                .flat_map(|string| &string.entries)
                .filter(|(_, _, pluck)| pluck.rough)
                .count();
            for string in &bank.strings {
                let clean = string.entries.iter().any(|(_, _, pluck)| !pluck.rough);
                for fret in 0..=15_u8 {
                    for velocity in [0.3_f32, 0.62, 0.87] {
                        let (pluck, ..) = bank.choose(string.open, fret, velocity).unwrap();
                        assert!(
                            !clean || !pluck.rough,
                            "{set:?} {} Hz fret {fret} at {velocity}: a rough take",
                            string.open
                        );
                        // (A set with no take as strong as the note has no strong one.)
                        for turn in 0..4 {
                            if let Some((pluck, ..)) =
                                bank.choose_strong(string.open, fret, velocity, turn)
                            {
                                assert!(!clean || !pluck.rough, "{set:?} strum turn {turn}");
                            }
                        }
                    }
                }
            }
        }
        assert!(
            found >= 1,
            "the steel's soft high E at fret 5 is found rough"
        );
    }

    /// An acoustic string plays one take up the whole neck, each strength its own (see
    /// [`PluckBank::home`]); the electric's takes change with the nearest recorded fret.
    #[test]
    fn an_acoustic_string_plays_one_take_up_the_neck() {
        for set in [PluckSet::SteelPick, PluckSet::NylonFinger] {
            let bank = PluckBank::load(set, 48_000).unwrap();
            for open in [
                82.41_f32, 110.0, 146.83, 196.0, 246.94, 329.63, 69.3, 123.47,
            ] {
                for velocity in [0.37, 0.62, 0.87] {
                    let (first, ..) = bank.choose(open, 0, velocity).unwrap();
                    for fret in 1..=20 {
                        let (pluck, ..) = bank.choose(open, fret, velocity).unwrap();
                        assert!(
                            std::ptr::eq(first, pluck),
                            "{set:?} {open} Hz at {velocity}: fret {fret} plays another take"
                        );
                    }
                }
            }
        }
        let electric = PluckBank::load(PluckSet::ElectricPick, 48_000).unwrap();
        let (low, ..) = electric.choose(110.0, 3, 0.62).unwrap();
        let (high, ..) = electric.choose(110.0, 12, 0.62).unwrap();
        assert!(!std::ptr::eq(low, high));
    }

    /// Exactly the takes heard rough are passed over; every other take plays at its own
    /// fret. (2026-12-02: a change of the stiffness fit made the rough check pass over the
    /// electric's and the steel's open low E takes, and a fret-5 take slowed down played
    /// the open E and the drop strings, its sharp high overtones heard as a wrong note
    /// under distortion. The tuning test, measuring the low partials, passed.)
    #[test]
    fn only_the_takes_heard_rough_are_passed_over() {
        let mut rough = Vec::new();
        for set in PluckSet::ALL {
            let bank = PluckBank::load(set, 48_000).unwrap();
            for string in &bank.strings {
                for (fret, velocity, pluck) in &string.entries {
                    if pluck.rough {
                        rough.push(format!(
                            "{set:?} {:.0} Hz fret {fret} at {velocity:.2}",
                            string.open
                        ));
                    }
                }
            }
        }
        assert_eq!(
            rough,
            [
                "ElectricPick 330 Hz fret 5 at 0.37",
                // Rattled as they were picked (see `PluckBank::mark_rattles`).
                "SteelPick 82 Hz fret 12 at 0.87",
                "SteelPick 196 Hz fret 12 at 0.62",
                "SteelPick 330 Hz fret 0 at 0.87",
                "SteelPick 330 Hz fret 5 at 0.62",
                "NylonFinger 82 Hz fret 12 at 0.62",
                "NylonFinger 110 Hz fret 5 at 0.62",
                "NylonFinger 196 Hz fret 5 at 0.62",
                "NylonFinger 247 Hz fret 5 at 0.87",
                "NylonFinger 330 Hz fret 0 at 0.62",
            ]
        );
    }

    /// Played at its own fret, each take of the acoustics' sets rings as bright as it
    /// was recorded, by as much as its set's takes ring brighter on the string than they
    /// were recorded (2026-12-18: the steel's G string at fret 12, mf, rang 9 dB above
    /// that, heard as a buzz on a B string at frets 14 and 15).
    #[test]
    fn a_take_rings_as_bright_as_it_was_recorded() {
        let rate = 48_000.0_f32;
        for set in [
            PluckSet::SteelPick,
            PluckSet::SteelFinger,
            PluckSet::NylonPick,
            PluckSet::NylonFinger,
        ] {
            let model = set.instrument().strings();
            let bank = PluckBank::load(set, 48_000).unwrap();
            let heard = |open: f32, fret: u8, velocity: f32| {
                let (pluck, _, speed) = bank.choose(open, fret, velocity).unwrap();
                let tone = bank.tone(fret, velocity, pluck, speed);
                let mut voice = crate::StringVoice::new(rate, 25.0, model);
                voice.set_open(open);
                let colour = crate::PluckColour {
                    tone,
                    ..crate::PluckColour::default()
                };
                let frequency = open * (f32::from(fret) / 12.0).exp2();
                voice.pluck_recorded_onset(frequency, 1.0, speed, pluck, colour);
                let mut out = vec![0.0_f32; ((PRE_SECONDS + TONE_WINDOW.1) * rate) as usize];
                for block in out.chunks_mut(64) {
                    voice.render(block);
                }
                (ring_brightness(&out, rate), tone)
            };
            let mut offsets = Vec::new();
            for string in &bank.strings {
                for (fret, velocity, pluck) in &string.entries {
                    if pluck.rough {
                        continue;
                    }
                    let recorded = pluck.recorded_brightness.unwrap();
                    let (played, tone) = heard(string.open, *fret, *velocity);
                    // A take recorded darker than the tone can bring it is evened as far
                    // as it goes (the steel's A string at fret 12, soft, 24 dB darker in its
                    // recording than on the string).
                    if tone.abs() < MAX_TONE_DB - 0.01 {
                        offsets.push((played - recorded, string.open, *fret, *velocity));
                    }
                }
            }
            let mut sorted: Vec<f32> = offsets.iter().map(|(off, ..)| *off).collect();
            sorted.sort_by(f32::total_cmp);
            let median = sorted[sorted.len() / 2];
            let far: Vec<String> = offsets
                .iter()
                // 2 dB more: a take's tone reach is measured with a 6 dB tone, and a take
                // evened by far more lands up to that short of its aim.
                .filter(|(off, ..)| (off - median).abs() > AIM_TOLERANCE_DB + 2.0)
                .map(|(off, open, fret, velocity)| {
                    format!(
                        "{open} Hz fret {fret} at {velocity}: {:+.1} dB",
                        off - median
                    )
                })
                .collect();
            assert!(far.is_empty(), "{set:?} from their recordings: {far:#?}");
        }
    }
}
