//! The effect chains of the modelled strings as the settings file keeps them: per kind of
//! string, five places after the strings, each empty or holding a block with its knobs
//! (and, for an impulse response, the WAV file it was loaded from).

pub use crate::external_send::{ExternalMode, ExternalSend, LEVEL_DB as EXTERNAL_LEVEL_DB};
use std::path::PathBuf;

use gscore_guitar::{
    AmpKind, AmpKnobs, AmpVoice, BANDS, BLOCKS, BandShape, BlockSettings, BusAttack, BusRatio,
    BusRelease, CompModel, CompRatio, CompressorKnobs, DelayKnobs, DelayNote, DriveKind,
    DriveKnobs, EqKnobs, ImpulseKnobs, LENGTH_RANGE, PitchKnobs, ReverbKnobs, RoomKnobs, WahKnobs,
    WahMode,
};
use gscore_play::StringKind;
use serde::{Deserialize, Serialize};

/// What a place holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockChoice {
    #[default]
    Empty,
    /// A cab: a built-in one (see [`CabinetSetting`]) or an impulse response from a file
    /// (a cabinet or a guitar body).
    Cabinet,
    /// A room (a convolution reverb): the built-in room, or an impulse response from a
    /// file.
    Room,
    /// The computed reverb.
    Reverb,
    /// The computed guitar amp.
    Amp,
    /// The computed overdrive pedal.
    Drive,
    /// The computed FET compressor (CA-76).
    Compressor,
    /// The 4-band parametric EQ.
    Eq,
    /// The stereo chorus.
    Chorus,
    /// The digital delay, free or synced to the tempo.
    Delay,
    /// A noise gate.
    Gate,
    /// A tremolo.
    Tremolo,
    /// A phaser.
    Phaser,
    /// A flanger.
    Flanger,
    /// A wah pedal ([`WahSetting`]).
    Wah,
    /// A pitch shifter ([`PitchSetting`]).
    Pitch,
    /// A display of the signal reaching this place: it passes the sound unchanged.
    Spectrum,
    /// Send the signal at this place to shared mixer buses, or out to a hardware effect
    /// ([`ExternalSend`]).
    Sends,
    /// A CLAP plugin (M24, experimental): see [`PluginBlock`].
    Plugin,
}

impl BlockChoice {
    /// The name the chain window shows.
    pub fn label(self) -> &'static str {
        match self {
            BlockChoice::Empty => "Empty",
            BlockChoice::Cabinet => "Cab",
            BlockChoice::Room => "Room",
            BlockChoice::Reverb => "Reverb",
            BlockChoice::Amp => "Amp",
            BlockChoice::Drive => "Drive",
            BlockChoice::Compressor => "Compressor",
            BlockChoice::Eq => "EQ",
            BlockChoice::Chorus => "Chorus",
            BlockChoice::Delay => "Delay",
            BlockChoice::Gate => "Gate",
            BlockChoice::Tremolo => "Tremolo",
            BlockChoice::Phaser => "Phaser",
            BlockChoice::Flanger => "Flanger",
            BlockChoice::Wah => "Wah",
            BlockChoice::Pitch => "Pitch",
            BlockChoice::Spectrum => "Spectrum",
            BlockChoice::Sends => "Send",
            BlockChoice::Plugin => "Plugin",
        }
    }

    /// Whether it plays an impulse response from a file.
    pub fn uses_file(self) -> bool {
        matches!(self, BlockChoice::Cabinet | BlockChoice::Room)
    }
}

/// What a Cab block without a file of its own plays: a built-in response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CabinetSetting {
    /// A 4×12 after a Marshall 1960A with G12M speakers (`gscore_guitar::cabinet`).
    #[default]
    Rock,
    /// A steel-string dreadnought's body.
    Acoustic,
    /// A classical guitar's body.
    Classical,
    /// A steel-string acoustic's body as a microphone hears it, measured
    /// (`gscore_guitar::measured_body_response`).
    Miked,
    /// A nylon-string classical guitar's body as a microphone hears it, measured
    /// (`gscore_guitar::measured_nylon_body_response`).
    MikedClassical,
}

impl CabinetSetting {
    /// Every built-in one, in the order the window offers them.
    pub const ALL: [CabinetSetting; 5] = [
        CabinetSetting::Rock,
        CabinetSetting::Acoustic,
        CabinetSetting::Miked,
        CabinetSetting::Classical,
        CabinetSetting::MikedClassical,
    ];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            CabinetSetting::Rock => "Rock",
            CabinetSetting::Acoustic => "Acoustic",
            CabinetSetting::Classical => "Classical",
            CabinetSetting::Miked => "Miked acoustic",
            CabinetSetting::MikedClassical => "Miked classical",
        }
    }

    /// What it is, for a tooltip.
    pub fn tip(self) -> &'static str {
        match self {
            CabinetSetting::Rock => {
                "A 4×12 cabinet after a Marshall 1960A with G12M speakers, miked at the cap: \
                 after an amp"
            }
            CabinetSetting::Acoustic => {
                "A steel-string dreadnought's body: the air, the top and the wood ringing along"
            }
            CabinetSetting::Classical => "A classical guitar's body: warmer and rounder",
            CabinetSetting::Miked => {
                "A steel-string acoustic's body as a microphone in front of it hears it, \
                 measured on a real guitar against its pickup: after acoustic strings"
            }
            CabinetSetting::MikedClassical => {
                "A nylon-string classical guitar's body as a microphone in front of it hears \
                 it, measured on a real guitar against its pickup: after nylon strings"
            }
        }
    }

    /// Its impulse response (made once, shared).
    pub fn response(self) -> std::sync::Arc<gscore_guitar::ImpulseResponse> {
        let body = |kind| {
            gscore_guitar::body_response(kind).unwrap_or_else(gscore_guitar::built_in_cabinet)
        };
        match self {
            CabinetSetting::Rock => gscore_guitar::built_in_cabinet(),
            CabinetSetting::Acoustic => body(gscore_guitar::BodyKind::Dreadnought),
            CabinetSetting::Classical => body(gscore_guitar::BodyKind::Classical),
            CabinetSetting::Miked => gscore_guitar::measured_body_response(),
            CabinetSetting::MikedClassical => gscore_guitar::measured_nylon_body_response(),
        }
    }
}

/// A delay's note value as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DelayNoteSetting {
    Half,
    DottedQuarter,
    Quarter,
    QuarterTriplet,
    DottedEighth,
    #[default]
    Eighth,
    EighthTriplet,
    DottedSixteenth,
    Sixteenth,
    SixteenthTriplet,
}

impl DelayNoteSetting {
    /// The engine's note value.
    pub fn note(self) -> DelayNote {
        match self {
            DelayNoteSetting::Half => DelayNote::Half,
            DelayNoteSetting::DottedQuarter => DelayNote::DottedQuarter,
            DelayNoteSetting::Quarter => DelayNote::Quarter,
            DelayNoteSetting::QuarterTriplet => DelayNote::QuarterTriplet,
            DelayNoteSetting::DottedEighth => DelayNote::DottedEighth,
            DelayNoteSetting::Eighth => DelayNote::Eighth,
            DelayNoteSetting::EighthTriplet => DelayNote::EighthTriplet,
            DelayNoteSetting::DottedSixteenth => DelayNote::DottedSixteenth,
            DelayNoteSetting::Sixteenth => DelayNote::Sixteenth,
            DelayNoteSetting::SixteenthTriplet => DelayNote::SixteenthTriplet,
        }
    }
}

impl From<DelayNote> for DelayNoteSetting {
    fn from(note: DelayNote) -> Self {
        match note {
            DelayNote::Half => DelayNoteSetting::Half,
            DelayNote::DottedQuarter => DelayNoteSetting::DottedQuarter,
            DelayNote::Quarter => DelayNoteSetting::Quarter,
            DelayNote::QuarterTriplet => DelayNoteSetting::QuarterTriplet,
            DelayNote::DottedEighth => DelayNoteSetting::DottedEighth,
            DelayNote::Eighth => DelayNoteSetting::Eighth,
            DelayNote::EighthTriplet => DelayNoteSetting::EighthTriplet,
            DelayNote::DottedSixteenth => DelayNoteSetting::DottedSixteenth,
            DelayNote::Sixteenth => DelayNoteSetting::Sixteenth,
            DelayNote::SixteenthTriplet => DelayNoteSetting::SixteenthTriplet,
        }
    }
}

/// An amp's voice as the settings file keeps it: one channel of one amp kind. The names
/// written before the amp kinds existed (`clean`, `crunch`, `lead`: the high-gain head's
/// channels; `bass`: the solid-state bass head) still mean the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AmpVoiceSetting {
    Clean,
    #[default]
    Crunch,
    Lead,
    Bass,
    British,
    American,
    TubeBass,
}

impl AmpVoiceSetting {
    /// Every voice.
    pub const ALL: [AmpVoiceSetting; 7] = [
        AmpVoiceSetting::Clean,
        AmpVoiceSetting::Crunch,
        AmpVoiceSetting::Lead,
        AmpVoiceSetting::Bass,
        AmpVoiceSetting::British,
        AmpVoiceSetting::American,
        AmpVoiceSetting::TubeBass,
    ];

    /// The engine's voice.
    pub fn voice(self) -> AmpVoice {
        match self {
            AmpVoiceSetting::Clean => AmpVoice::Clean,
            AmpVoiceSetting::Crunch => AmpVoice::Crunch,
            AmpVoiceSetting::Lead => AmpVoice::Lead,
            AmpVoiceSetting::Bass => AmpVoice::Bass,
            AmpVoiceSetting::British => AmpVoice::British,
            AmpVoiceSetting::American => AmpVoice::American,
            AmpVoiceSetting::TubeBass => AmpVoice::TubeBass,
        }
    }

    /// The setting of an engine's voice.
    pub fn of(voice: AmpVoice) -> Self {
        Self::ALL
            .into_iter()
            .find(|setting| setting.voice() == voice)
            .unwrap_or_default()
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        self.voice().label()
    }

    /// The amp it is a channel of.
    pub fn kind(self) -> AmpKind {
        self.voice().kind()
    }
}

/// A drive pedal's kind as the settings file keeps it (a setting saved before the kinds
/// existed is the overdrive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DriveKindSetting {
    #[default]
    Overdrive,
    Distortion,
    BassDrive,
}

impl DriveKindSetting {
    /// Every kind.
    pub const ALL: [DriveKindSetting; 3] = [
        DriveKindSetting::Overdrive,
        DriveKindSetting::Distortion,
        DriveKindSetting::BassDrive,
    ];

    /// The engine's kind.
    pub fn kind(self) -> DriveKind {
        match self {
            DriveKindSetting::Overdrive => DriveKind::Overdrive,
            DriveKindSetting::Distortion => DriveKind::Distortion,
            DriveKindSetting::BassDrive => DriveKind::BassDrive,
        }
    }

    /// The setting of an engine's kind.
    pub fn of(kind: DriveKind) -> Self {
        Self::ALL
            .into_iter()
            .find(|setting| setting.kind() == kind)
            .unwrap_or_default()
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        self.kind().label()
    }
}

/// A compressor's ratio as the settings file keeps it (the CA-76's buttons).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompRatioSetting {
    #[default]
    Four,
    Eight,
    Twelve,
    Twenty,
    /// Every button in: harder than 20, overshooting, more color.
    All,
}

impl CompRatioSetting {
    /// Every ratio, in the order the chain window shows them.
    pub const ALL: [CompRatioSetting; 5] = [
        CompRatioSetting::Four,
        CompRatioSetting::Eight,
        CompRatioSetting::Twelve,
        CompRatioSetting::Twenty,
        CompRatioSetting::All,
    ];

    /// The engine's ratio.
    pub fn ratio(self) -> CompRatio {
        match self {
            CompRatioSetting::Four => CompRatio::Four,
            CompRatioSetting::Eight => CompRatio::Eight,
            CompRatioSetting::Twelve => CompRatio::Twelve,
            CompRatioSetting::Twenty => CompRatio::Twenty,
            CompRatioSetting::All => CompRatio::All,
        }
    }

    /// Its button's label.
    pub fn label(self) -> &'static str {
        self.ratio().label()
    }
}

/// A compressor's type as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CompModelSetting {
    /// The FET compressor (CA-76): a setting saved before the types existed is one.
    #[default]
    Fet,
    /// The optical levelling amplifier (OC-3).
    Opto,
    /// The console's bus compressor (GB-4).
    Bus,
}

impl CompModelSetting {
    /// Every type, in the order the chain window shows them.
    pub const ALL: [CompModelSetting; 3] = [
        CompModelSetting::Fet,
        CompModelSetting::Opto,
        CompModelSetting::Bus,
    ];

    /// The engine's type.
    pub fn model(self) -> CompModel {
        match self {
            CompModelSetting::Fet => CompModel::Fet,
            CompModelSetting::Opto => CompModel::Opto,
            CompModelSetting::Bus => CompModel::Bus,
        }
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        self.model().label()
    }
}

/// The bus compressor's ratio as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BusRatioSetting {
    Two,
    #[default]
    Four,
    Ten,
}

impl BusRatioSetting {
    /// Every ratio, in the order the switch has them.
    pub const ALL: [BusRatioSetting; 3] = [
        BusRatioSetting::Two,
        BusRatioSetting::Four,
        BusRatioSetting::Ten,
    ];

    /// The engine's ratio.
    pub fn ratio(self) -> BusRatio {
        match self {
            BusRatioSetting::Two => BusRatio::Two,
            BusRatioSetting::Four => BusRatio::Four,
            BusRatioSetting::Ten => BusRatio::Ten,
        }
    }

    /// Its label.
    pub fn label(self) -> &'static str {
        self.ratio().label()
    }
}

/// The bus compressor's attack step as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BusAttackSetting {
    Ms0_1,
    Ms0_3,
    Ms1,
    Ms3,
    #[default]
    Ms10,
    Ms30,
}

impl BusAttackSetting {
    /// Every step, fastest first.
    pub const ALL: [BusAttackSetting; 6] = [
        BusAttackSetting::Ms0_1,
        BusAttackSetting::Ms0_3,
        BusAttackSetting::Ms1,
        BusAttackSetting::Ms3,
        BusAttackSetting::Ms10,
        BusAttackSetting::Ms30,
    ];

    /// The engine's step.
    pub fn attack(self) -> BusAttack {
        match self {
            BusAttackSetting::Ms0_1 => BusAttack::Ms0_1,
            BusAttackSetting::Ms0_3 => BusAttack::Ms0_3,
            BusAttackSetting::Ms1 => BusAttack::Ms1,
            BusAttackSetting::Ms3 => BusAttack::Ms3,
            BusAttackSetting::Ms10 => BusAttack::Ms10,
            BusAttackSetting::Ms30 => BusAttack::Ms30,
        }
    }

    /// Its label.
    pub fn label(self) -> &'static str {
        self.attack().label()
    }
}

/// The bus compressor's release step as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BusReleaseSetting {
    S0_1,
    S0_3,
    S0_6,
    S1_2,
    #[default]
    Auto,
}

impl BusReleaseSetting {
    /// Every step, fastest first, then Auto.
    pub const ALL: [BusReleaseSetting; 5] = [
        BusReleaseSetting::S0_1,
        BusReleaseSetting::S0_3,
        BusReleaseSetting::S0_6,
        BusReleaseSetting::S1_2,
        BusReleaseSetting::Auto,
    ];

    /// The engine's step.
    pub fn release(self) -> BusRelease {
        match self {
            BusReleaseSetting::S0_1 => BusRelease::S0_1,
            BusReleaseSetting::S0_3 => BusRelease::S0_3,
            BusReleaseSetting::S0_6 => BusRelease::S0_6,
            BusReleaseSetting::S1_2 => BusRelease::S1_2,
            BusReleaseSetting::Auto => BusRelease::Auto,
        }
    }

    /// Its label.
    pub fn label(self) -> &'static str {
        self.release().label()
    }
}

/// An EQ band's shape as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BandShapeSetting {
    LowShelf,
    Bell,
    HighShelf,
}

impl BandShapeSetting {
    /// The engine's shape.
    pub fn shape(self) -> BandShape {
        match self {
            BandShapeSetting::LowShelf => BandShape::LowShelf,
            BandShapeSetting::Bell => BandShape::Bell,
            BandShapeSetting::HighShelf => BandShape::HighShelf,
        }
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        self.shape().label()
    }
}

impl From<BandShape> for BandShapeSetting {
    fn from(shape: BandShape) -> Self {
        match shape {
            BandShape::LowShelf => BandShapeSetting::LowShelf,
            BandShape::Bell => BandShapeSetting::Bell,
            BandShape::HighShelf => BandShapeSetting::HighShelf,
        }
    }
}

/// The bands' usual shapes: band 1 a low shelf, the middle two bells, band 4 a high shelf.
/// Existing settings files that predate the shape get these.
fn default_eq_band_shape() -> [BandShapeSetting; BANDS] {
    std::array::from_fn(|band| BandShapeSetting::from(BandShape::of(band)))
}

/// Whether a knob is at zero, its state before it existed.
#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

/// The right side's time of a stereo delay: its note value and its free time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DelayRight {
    pub note: DelayNoteSetting,
    pub ms: f32,
}

impl Default for DelayRight {
    fn default() -> Self {
        let delay = DelayKnobs::default();
        DelayRight {
            note: delay.note.into(),
            ms: delay.time_ms,
        }
    }
}

/// What moves a wah's pedal, as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WahModeSetting {
    /// Nothing: it stands still.
    Fixed,
    /// How hard the strings are played.
    Touch,
    /// The song's tempo. A new wah starts so: it is heard to move at once.
    #[default]
    Tempo,
    /// The wah signs in the score.
    Signs,
}

impl WahModeSetting {
    /// Every mode, as the window offers them.
    pub const ALL: [WahModeSetting; 4] = [
        WahModeSetting::Fixed,
        WahModeSetting::Touch,
        WahModeSetting::Tempo,
        WahModeSetting::Signs,
    ];

    /// The engine's mode.
    pub fn mode(self) -> WahMode {
        match self {
            WahModeSetting::Fixed => WahMode::Fixed,
            WahModeSetting::Touch => WahMode::Touch,
            WahModeSetting::Tempo => WahMode::Tempo,
            WahModeSetting::Signs => WahMode::Signs,
        }
    }

    /// The name the window shows.
    pub fn label(self) -> &'static str {
        match self {
            WahModeSetting::Fixed => "Fixed",
            WahModeSetting::Touch => "Touch",
            WahModeSetting::Tempo => "Tempo",
            WahModeSetting::Signs => "Signs",
        }
    }
}

/// A wah block's knobs (its mix is the block's `mix`); see [`WahKnobs`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WahSetting {
    pub mode: WahModeSetting,
    pub position: f32,
    pub range: f32,
    pub sensitivity: f32,
    pub note: DelayNoteSetting,
    pub resonance: f32,
}

impl Default for WahSetting {
    fn default() -> Self {
        let wah = WahKnobs::default();
        WahSetting {
            mode: WahModeSetting::default(),
            position: wah.position,
            range: wah.range,
            sensitivity: wah.sensitivity,
            note: wah.note.into(),
            resonance: wah.resonance,
        }
    }
}

/// A pitch block's knobs (its mix is the block's `mix`); see [`PitchKnobs`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PitchSetting {
    pub semitones: f32,
    pub cents: f32,
    /// The quick shifter, to play through ([`PitchKnobs::live`]).
    pub live: bool,
}

impl PitchSetting {
    /// The two ways of shifting, as the window offers them: smooth, and live.
    pub const MODES: [&'static str; 2] = ["Smooth", "Live"];

    /// The chosen one's name.
    pub fn mode_label(self) -> &'static str {
        let [smooth, live] = Self::MODES;
        if self.live { live } else { smooth }
    }
}

impl Default for PitchSetting {
    fn default() -> Self {
        let pitch = PitchKnobs::default();
        PitchSetting {
            semitones: pitch.semitones,
            cents: pitch.cents,
            live: pitch.live,
        }
    }
}

/// One place of a chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockSetting {
    pub choice: BlockChoice,
    /// The impulse response's WAV file (a cabinet, body or room).
    pub file: Option<PathBuf>,
    pub bypass: bool,
    /// Reverb, compressor and chorus. None follows the track, Some(0) stays dry.
    #[serde(skip_serializing_if = "follows_track")]
    pub sends: [Option<u8>; 3],
    /// A Send block's External side, once it was chosen (boxed: most blocks are without).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external: Option<Box<ExternalSend>>,
    pub mix: f32,
    pub gain_db: f32,
    pub low_cut: f32,
    pub high_cut: f32,
    pub width: f32,
    pub size: f32,
    /// A reverb's decay time (s), pre-delay (ms) and modulation.
    pub decay: f32,
    pub pre_delay: f32,
    pub modulation: f32,
    pub damping: f32,
    /// A room's decay time relative to the recording's (`gscore_guitar::LENGTH_RANGE`).
    /// It changes the response itself, so the chain is prepared again when it is set,
    /// not on every step of a drag.
    pub length: f32,
    /// An amp's voice and knobs (its output level is `gain_db`).
    pub voice: AmpVoiceSetting,
    pub drive: f32,
    pub bass: f32,
    pub middle: f32,
    pub treble: f32,
    /// A drive pedal's tone and Tight (its Drive is `drive`, its level `gain_db`). A
    /// setting saved before Tight existed gets its default (the struct's default).
    pub tone: f32,
    pub drive_tight: f32,
    /// A drive pedal's kind, and the bass drive's Blend (a setting saved before them: the
    /// overdrive, the Blend at noon).
    pub drive_kind: DriveKindSetting,
    pub drive_blend: f32,
    /// A compressor's input drive and its attack and release times (ms); its output level
    /// is `gain_db`, its dry/compressed blend `mix`.
    pub input_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub comp_ratio: CompRatioSetting,
    /// The compressor's type; the OC-3's Limit switch; the GB-4's threshold (dBFS) and
    /// its ratio, attack and release switches. The OC-3's Peak Reduction is `input_db`,
    /// the GB-4's Make-up `gain_db`.
    pub comp_model: CompModelSetting,
    pub comp_limit: bool,
    pub comp_threshold_db: f32,
    pub bus_ratio: BusRatioSetting,
    pub bus_attack: BusAttackSetting,
    pub bus_release: BusReleaseSetting,
    /// An EQ's four bands: their frequencies, gains, widths (the shelves' width is their
    /// slope) and shapes. Its cuts are `low_cut` and `high_cut`.
    pub eq_band_freq: [f32; BANDS],
    pub eq_band_gain: [f32; BANDS],
    pub eq_band_q: [f32; BANDS],
    #[serde(default = "default_eq_band_shape")]
    pub eq_band_shape: [BandShapeSetting; BANDS],
    /// A chorus's speed and swing (its mix is `mix`).
    pub chorus_rate: f32,
    pub chorus_depth: f32,
    /// A delay's time: synced to the tempo (`delay_note`) or free (`delay_ms`), and its
    /// feedback. Its echo level is `mix`, its cuts `low_cut` and `high_cut`, its ping-pong
    /// `width`.
    pub delay_sync: bool,
    pub delay_note: DelayNoteSetting,
    pub delay_ms: f32,
    /// The right side's own time (`delay_note` and `delay_ms` are the left's then); none
    /// while both share one, as in every setting saved before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_right: Option<DelayRight>,
    pub delay_feedback: f32,
    /// How far a delay's echoes duck under the playing (not written while off).
    #[serde(skip_serializing_if = "is_zero")]
    pub delay_ducking: f32,
    /// How much a delay's echoes saturate (not written while off).
    #[serde(skip_serializing_if = "is_zero")]
    pub delay_dirt: f32,
    /// A gate's threshold (dBFS) and release (ms).
    pub gate_threshold_db: f32,
    pub gate_release_ms: f32,
    /// A tremolo's speed and depth.
    pub tremolo_rate: f32,
    pub tremolo_depth: f32,
    /// A phaser's speed, sweep and feedback (its mix is `mix`).
    pub phaser_rate: f32,
    pub phaser_depth: f32,
    pub phaser_feedback: f32,
    /// A flanger's speed, sweep (ms) and feedback (its mix is `mix`).
    pub flanger_rate: f32,
    pub flanger_depth: f32,
    pub flanger_feedback: f32,
    /// A wah's knobs (not written while they are the usual ones).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wah: Option<WahSetting>,
    /// A pitch block's knobs (not written while they are the usual ones).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pitch: Option<PitchSetting>,
    /// A Cab block's built-in response, played while no file is loaded.
    pub cabinet: CabinetSetting,
    /// A Plugin block's plugin and its settings (boxed: every other block is without).
    pub plugin: Option<Box<PluginBlock>>,
}

/// The plugin a Plugin block plays (M24): which one, its own saved settings, and the
/// parameters turned since in GuitarScore's parameter view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PluginBlock {
    /// The plugin library (`.clap`) it was chosen from.
    pub library: PathBuf,
    /// The plugin's id in it ("com.example.reverb").
    pub id: String,
    /// Its name and maker, shown while it is missing too.
    pub name: String,
    pub vendor: String,
    /// The plugin's own settings, as it saved them (base64); empty: its defaults.
    pub state: String,
    /// Parameters set in the parameter view: (parameter id, value), applied after the
    /// settings are loaded.
    pub values: Vec<(u32, f64)>,
}

impl PluginBlock {
    /// The settings blob (empty when there is none or it is damaged).
    pub fn state_bytes(&self) -> Vec<u8> {
        crate::base64::decode(&self.state).unwrap_or_default()
    }

    /// The value set for parameter `id`, if any.
    pub fn value(&self, id: u32) -> Option<f64> {
        self.values
            .iter()
            .find(|(param, _)| *param == id)
            .map(|&(_, value)| value)
    }

    /// Sets parameter `id` to `value` (kept finite; the list stays one entry per id).
    pub fn set_value(&mut self, id: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        match self.values.iter_mut().find(|(param, _)| *param == id) {
            Some(slot) => slot.1 = value,
            None => self.values.push((id, value)),
        }
    }

    /// Whether `other` is the same plugin with the same saved settings (its parameter
    /// values may differ: they change while it plays).
    pub fn same_plugin(&self, other: &PluginBlock) -> bool {
        self.library == other.library && self.id == other.id && self.state == other.state
    }
}

impl Default for BlockSetting {
    fn default() -> Self {
        BlockSetting::of(BlockChoice::Empty)
    }
}

impl BlockSetting {
    /// A fresh block of `choice` with its usual knob values.
    pub fn of(choice: BlockChoice) -> Self {
        let (mix, gain_db, low_cut, high_cut, width) = match choice {
            BlockChoice::Room => {
                let room = RoomKnobs::default();
                (
                    room.mix,
                    room.gain_db,
                    room.low_cut,
                    room.high_cut,
                    room.width,
                )
            }
            BlockChoice::Reverb => {
                let reverb = ReverbKnobs::default();
                (
                    reverb.mix,
                    0.0,
                    reverb.low_cut,
                    reverb.high_cut,
                    reverb.width,
                )
            }
            BlockChoice::Amp => (1.0, AmpKnobs::default().level_db, 0.0, 0.0, 1.0),
            BlockChoice::Drive => (1.0, DriveKnobs::default().level_db, 0.0, 0.0, 1.0),
            BlockChoice::Compressor => {
                let compressor = CompressorKnobs::default();
                (compressor.mix, compressor.output_db, 0.0, 0.0, 1.0)
            }
            BlockChoice::Eq => {
                let eq = EqKnobs::default();
                (1.0, 0.0, eq.low_cut, eq.high_cut, 1.0)
            }
            BlockChoice::Chorus => {
                let chorus = gscore_guitar::ChorusKnobs::default();
                (chorus.mix, 0.0, 0.0, 0.0, 1.0)
            }
            BlockChoice::Phaser => (
                gscore_guitar::PhaserKnobs::default().mix,
                0.0,
                0.0,
                0.0,
                1.0,
            ),
            BlockChoice::Flanger => (
                gscore_guitar::FlangerKnobs::default().mix,
                0.0,
                0.0,
                0.0,
                1.0,
            ),
            BlockChoice::Gate | BlockChoice::Tremolo => (1.0, 0.0, 0.0, 0.0, 1.0),
            BlockChoice::Wah => (WahKnobs::default().mix, 0.0, 0.0, 0.0, 1.0),
            BlockChoice::Pitch => (PitchKnobs::default().mix, 0.0, 0.0, 0.0, 1.0),
            BlockChoice::Delay => {
                let delay = DelayKnobs::default();
                (
                    delay.level,
                    0.0,
                    delay.low_cut,
                    delay.high_cut,
                    delay.ping_pong,
                )
            }
            BlockChoice::Cabinet
            | BlockChoice::Empty
            | BlockChoice::Spectrum
            | BlockChoice::Sends
            | BlockChoice::Plugin => {
                let impulse = ImpulseKnobs::default();
                (
                    impulse.mix,
                    impulse.gain_db,
                    impulse.low_cut,
                    impulse.high_cut,
                    1.0,
                )
            }
        };
        let reverb = ReverbKnobs::default();
        let amp = AmpKnobs::default();
        BlockSetting {
            choice,
            file: None,
            bypass: false,
            sends: [None; 3],
            external: None,
            mix,
            gain_db,
            low_cut,
            high_cut,
            width,
            size: reverb.size,
            decay: reverb.decay,
            pre_delay: reverb.pre_delay,
            modulation: reverb.modulation,
            damping: reverb.damping,
            length: 1.0,
            voice: AmpVoiceSetting::default(),
            // The amp's Gain, or a drive's Drive.
            drive: if choice == BlockChoice::Drive {
                DriveKnobs::default().drive
            } else {
                amp.gain
            },
            bass: amp.bass,
            middle: amp.mid,
            treble: amp.treble,
            tone: DriveKnobs::default().tone,
            drive_tight: DriveKnobs::default().tight,
            drive_kind: DriveKindSetting::default(),
            drive_blend: DriveKnobs::default().blend,
            input_db: CompressorKnobs::default().input_db,
            attack_ms: CompressorKnobs::default().attack_ms,
            release_ms: CompressorKnobs::default().release_ms,
            comp_ratio: CompRatioSetting::default(),
            comp_model: CompModelSetting::default(),
            comp_limit: false,
            comp_threshold_db: CompressorKnobs::default().threshold_db,
            bus_ratio: BusRatioSetting::default(),
            bus_attack: BusAttackSetting::default(),
            bus_release: BusReleaseSetting::default(),
            eq_band_freq: EqKnobs::default().band_freq,
            eq_band_gain: EqKnobs::default().band_gain,
            eq_band_q: EqKnobs::default().band_q,
            eq_band_shape: default_eq_band_shape(),
            chorus_rate: gscore_guitar::ChorusKnobs::default().rate_hz,
            chorus_depth: gscore_guitar::ChorusKnobs::default().depth_ms,
            delay_sync: DelayKnobs::default().sync,
            delay_note: DelayKnobs::default().note.into(),
            delay_ms: DelayKnobs::default().time_ms,
            delay_right: None,
            delay_feedback: DelayKnobs::default().feedback,
            delay_ducking: DelayKnobs::default().ducking,
            delay_dirt: DelayKnobs::default().dirt,
            gate_threshold_db: gscore_guitar::GateKnobs::default().threshold_db,
            gate_release_ms: gscore_guitar::GateKnobs::default().release_ms,
            tremolo_rate: gscore_guitar::TremoloKnobs::default().rate_hz,
            tremolo_depth: gscore_guitar::TremoloKnobs::default().depth,
            phaser_rate: gscore_guitar::PhaserKnobs::default().rate_hz,
            phaser_depth: gscore_guitar::PhaserKnobs::default().depth,
            phaser_feedback: gscore_guitar::PhaserKnobs::default().feedback,
            flanger_rate: gscore_guitar::FlangerKnobs::default().rate_hz,
            flanger_depth: gscore_guitar::FlangerKnobs::default().depth_ms,
            flanger_feedback: gscore_guitar::FlangerKnobs::default().feedback,
            wah: None,
            pitch: None,
            cabinet: CabinetSetting::default(),
            plugin: None,
        }
    }

    /// A room's decay time within its range, as the engine takes it: 1 is the recording's
    /// own. A settings file may hold anything, so the value is fitted here.
    pub fn room_length(&self) -> f32 {
        if self.length.is_finite() {
            self.length.clamp(LENGTH_RANGE.0, LENGTH_RANGE.1)
        } else {
            1.0
        }
    }

    /// A wah block's knob values.
    fn wah_knobs(&self) -> WahKnobs {
        let wah = self.wah.unwrap_or_default();
        WahKnobs {
            mode: wah.mode.mode(),
            position: wah.position,
            range: wah.range,
            sensitivity: wah.sensitivity,
            note: wah.note.note(),
            resonance: wah.resonance,
            mix: self.mix,
        }
    }

    /// A pitch block's knob values.
    fn pitch_knobs(&self) -> PitchKnobs {
        let pitch = self.pitch.unwrap_or_default();
        PitchKnobs {
            semitones: pitch.semitones,
            cents: pitch.cents,
            mix: self.mix,
            live: pitch.live,
            // The track's, which the chain knows.
            lowest: 0.0,
        }
    }

    /// The engine's knob values for this place.
    pub fn knobs(&self) -> BlockSettings {
        BlockSettings {
            bypass: self.bypass,
            sends: self.sends,
            impulse: ImpulseKnobs {
                mix: self.external_mix().unwrap_or(self.mix),
                gain_db: self.gain_db,
                low_cut: self.low_cut,
                high_cut: self.high_cut,
            },
            room: RoomKnobs {
                mix: self.mix,
                gain_db: self.gain_db,
                low_cut: self.low_cut,
                high_cut: self.high_cut,
                width: self.width,
            },
            reverb: ReverbKnobs {
                size: self.size,
                decay: self.decay,
                pre_delay: self.pre_delay,
                modulation: self.modulation,
                damping: self.damping,
                width: self.width,
                mix: self.mix,
                low_cut: self.low_cut,
                high_cut: self.high_cut,
            },
            amp: AmpKnobs {
                voice: self.voice.voice(),
                gain: self.drive,
                bass: self.bass,
                mid: self.middle,
                treble: self.treble,
                level_db: self.gain_db,
            },
            drive: DriveKnobs {
                drive: self.drive,
                tone: self.tone,
                level_db: self.gain_db,
                tight: self.drive_tight,
                kind: self.drive_kind.kind(),
                blend: self.drive_blend,
            },
            compressor: CompressorKnobs {
                input_db: self.input_db,
                output_db: self.gain_db,
                attack_ms: self.attack_ms,
                release_ms: self.release_ms,
                ratio: self.comp_ratio.ratio(),
                mix: self.mix,
                model: self.comp_model.model(),
                limit: self.comp_limit,
                threshold_db: self.comp_threshold_db,
                bus_ratio: self.bus_ratio.ratio(),
                bus_attack: self.bus_attack.attack(),
                bus_release: self.bus_release.release(),
            },
            eq: EqKnobs {
                low_cut: self.low_cut,
                high_cut: self.high_cut,
                band_freq: self.eq_band_freq,
                band_gain: self.eq_band_gain,
                band_q: self.eq_band_q,
                band_shape: self.eq_band_shape.map(BandShapeSetting::shape),
            },
            chorus: gscore_guitar::ChorusKnobs {
                rate_hz: self.chorus_rate,
                depth_ms: self.chorus_depth,
                mix: self.mix,
            },
            delay: DelayKnobs {
                sync: self.delay_sync,
                note: self.delay_note.note(),
                time_ms: self.delay_ms,
                right: self.delay_right.map(|right| gscore_guitar::DelayTime {
                    note: right.note.note(),
                    time_ms: right.ms,
                }),
                feedback: self.delay_feedback,
                level: self.mix,
                low_cut: self.low_cut,
                high_cut: self.high_cut,
                ping_pong: self.width,
                ducking: self.delay_ducking,
                dirt: self.delay_dirt,
            },
            gate: gscore_guitar::GateKnobs {
                threshold_db: self.gate_threshold_db,
                release_ms: self.gate_release_ms,
            },
            tremolo: gscore_guitar::TremoloKnobs {
                rate_hz: self.tremolo_rate,
                depth: self.tremolo_depth,
            },
            phaser: gscore_guitar::PhaserKnobs {
                rate_hz: self.phaser_rate,
                depth: self.phaser_depth,
                feedback: self.phaser_feedback,
                mix: self.mix,
            },
            flanger: gscore_guitar::FlangerKnobs {
                rate_hz: self.flanger_rate,
                depth_ms: self.flanger_depth,
                feedback: self.flanger_feedback,
                mix: self.mix,
            },
            wah: self.wah_knobs(),
            pitch: self.pitch_knobs(),
        }
        .sanitized()
    }

    /// Whether `other` needs the chain prepared again (another block or file), rather
    /// than only new knob values.
    ///
    /// A room's `length` is left out on purpose: it changes the prepared response, but is
    /// applied when the length knob is let go (`Playback::rebuild_chain`) instead of on
    /// every step of a drag, which would rebuild the room dozens of times.
    pub fn same_structure(&self, other: &BlockSetting) -> bool {
        self.choice == other.choice
            && self.is_external() == other.is_external()
            // A hardware effect sent to only is another block than one that comes back.
            && (!self.is_external() || self.external_returns() == other.external_returns())
            && (!self.choice.uses_file() || self.file == other.file)
            // Another built-in cab is another response.
            && (self.choice != BlockChoice::Cabinet
                || self.file.is_some()
                || self.cabinet == other.cabinet)
            // Another plugin, or other saved settings, is another block.
            && (self.choice != BlockChoice::Plugin
                || match (&self.plugin, &other.plugin) {
                    (Some(a), Some(b)) => a.same_plugin(b),
                    (a, b) => a.is_none() && b.is_none(),
                })
    }

    /// Whether an external Send goes on with what comes back.
    fn external_returns(&self) -> bool {
        self.external
            .as_ref()
            .is_some_and(|send| send.mode != ExternalMode::SendOnly)
    }

    /// How much of the return an external Send blends in; `None` for any other block.
    fn external_mix(&self) -> Option<f32> {
        let send = self.external.as_ref().filter(|_| self.is_external())?;
        Some(match send.mode {
            ExternalMode::Parallel => send.mix,
            ExternalMode::Insert | ExternalMode::SendOnly => 1.0,
        })
    }

    /// Whether it is a Send to a hardware effect rather than to the mixer's buses.
    pub fn is_external(&self) -> bool {
        self.choice == BlockChoice::Sends && self.external.as_ref().is_some_and(|send| send.on)
    }

    /// The built-in response a Cab block plays: its chosen one while it has no file.
    pub fn built_in_cabinet(&self) -> Option<std::sync::Arc<gscore_guitar::ImpulseResponse>> {
        (self.choice == BlockChoice::Cabinet && self.file.is_none())
            .then(|| self.cabinet.response())
    }

    /// What a Room block without a file plays: the built-in room (the kit room's computed
    /// room, as a response), stretched by its Length knob.
    pub fn built_in_room(&self) -> Option<gscore_guitar::BlockKind> {
        (self.choice == BlockChoice::Room && self.file.is_none()).then(|| {
            gscore_guitar::BlockKind::room(gscore_guitar::built_in_room(), self.room_length())
        })
    }
}

fn follows_track(sends: &[Option<u8>; 3]) -> bool {
    sends.iter().all(Option::is_none)
}

/// One kind's chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChainSetting {
    pub blocks: [BlockSetting; BLOCKS],
    /// The output level after every block and before the mixer's fader, in dB. It is the
    /// tone's own loudness: turning it does not change how hard an amp or a drive is fed.
    pub output_db: f32,
    /// The lowest open string of the track it plays on (MIDI note), as far as it is known:
    /// set for the engine only, never kept ([`gscore_guitar::ChainKnobs::tuned`]).
    #[serde(skip)]
    pub lowest: Option<u8>,
}

impl ChainSetting {
    /// The engine's knob values of every place.
    pub fn knobs(&self) -> [BlockSettings; BLOCKS] {
        std::array::from_fn(|index| {
            self.blocks
                .get(index)
                .map(BlockSetting::knobs)
                .unwrap_or_default()
        })
    }

    /// The knobs and the output level, as the engine takes them.
    pub fn chain_knobs(&self) -> gscore_guitar::ChainKnobs {
        gscore_guitar::ChainKnobs {
            settings: self.knobs(),
            output_db: self.output_db,
        }
        .tuned(
            self.lowest
                .map_or(0.0, |key| gscore_guitar::frequency(key, 0.0)),
        )
    }

    /// The output level in range, and not a value that is not a number.
    pub fn sanitized_output_db(&self) -> f32 {
        let (low, high) = gscore_guitar::knob_ranges::OUTPUT;
        if self.output_db.is_finite() {
            self.output_db.clamp(low, high)
        } else {
            0.0
        }
    }

    /// Keeps the output level in range (a hand-edited settings file may hold anything).
    pub fn sanitize(&mut self) {
        self.output_db = self.sanitized_output_db();
    }

    /// Whether `other` needs the chain prepared again.
    pub fn same_structure(&self, other: &ChainSetting) -> bool {
        self.blocks
            .iter()
            .zip(&other.blocks)
            .all(|(a, b)| a.same_structure(b))
    }
}

/// The four kinds' chains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StringChains {
    pub nylon: ChainSetting,
    pub steel: ChainSetting,
    pub electric: ChainSetting,
    pub bass: ChainSetting,
}

impl StringChains {
    /// The chain of `kind`.
    pub fn get(&self, kind: StringKind) -> &ChainSetting {
        match kind {
            StringKind::Nylon => &self.nylon,
            StringKind::Steel => &self.steel,
            StringKind::Electric => &self.electric,
            StringKind::Bass => &self.bass,
        }
    }

    /// Sets the chain of `kind`.
    pub fn set(&mut self, kind: StringKind, chain: ChainSetting) {
        match kind {
            StringKind::Nylon => self.nylon = chain,
            StringKind::Steel => self.steel = chain,
            StringKind::Electric => self.electric = chain,
            StringKind::Bass => self.bass = chain,
        }
    }
}

/// A track's own tone: the sound of its strings and its chain, dialed in on one kind of
/// string. On another kind (the track switched to other strings) that kind's default
/// tone plays instead, until one is dialed in there.
#[derive(Debug, Clone, PartialEq)]
pub struct Tone {
    pub kind: StringKind,
    pub sound: crate::settings::StringSound,
    pub chain: ChainSetting,
}

/// Every track's own tone, by track index (tracks without one play their kind's default).
pub type TrackTones = std::collections::BTreeMap<usize, Tone>;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_knob_change_keeps_the_structure_and_a_new_file_does_not() {
        let mut chain = ChainSetting::default();
        chain.blocks[0] = BlockSetting::of(BlockChoice::Cabinet);
        chain.blocks[0].file = Some(PathBuf::from("body.wav"));
        let mut knob = chain.clone();
        knob.blocks[0].mix = 0.3;
        assert!(chain.same_structure(&knob));
        // A room's length rebuilds the response, but is applied when the knob is let go,
        // so it does not count as a structural change either.
        let mut room = chain.clone();
        room.blocks[0] = BlockSetting::of(BlockChoice::Room);
        room.blocks[0].file = Some(PathBuf::from("hall.wav"));
        let mut longer = room.clone();
        longer.blocks[0].length = 2.5;
        assert!(room.same_structure(&longer));
        let mut file = chain.clone();
        file.blocks[0].file = Some(PathBuf::from("other.wav"));
        assert!(!chain.same_structure(&file));
        let mut moved = chain.clone();
        moved.blocks[1] = BlockSetting::of(BlockChoice::Reverb);
        assert!(!chain.same_structure(&moved));
    }

    #[test]
    fn older_chains_take_the_full_length_for_their_rooms() {
        let mut chains = StringChains::default();
        let mut room = BlockSetting::of(BlockChoice::Room);
        room.file = Some(PathBuf::from("/irs/hall.wav"));
        room.length = 2.5;
        chains.steel.blocks[0] = room;
        assert_eq!(chains.steel.blocks[0].length, 2.5, "kept");
        // Settings written before the knob existed have no `length`: the recording's own.
        let text = serde_json::to_string(&chains).unwrap();
        let older = text.replace(",\"length\":2.5", "");
        assert!(older.len() < text.len(), "the field was there: {text}");
        let back: StringChains = serde_json::from_str(&older).unwrap();
        assert_eq!(back.steel.blocks[0].length, 1.0);
        assert_eq!(back.steel.blocks[0].file, chains.steel.blocks[0].file);
    }

    #[test]
    fn an_amp_keeps_its_voice_and_knobs() {
        let mut amp = BlockSetting::of(BlockChoice::Amp);
        assert_eq!(amp.knobs().amp, AmpKnobs::default());
        amp.voice = AmpVoiceSetting::Lead;
        amp.drive = 0.8;
        amp.gain_db = -3.0;
        // A voice is chosen, not built: the chain is not prepared again.
        assert!(amp.same_structure(&BlockSetting::of(BlockChoice::Amp)));
        let knobs = amp.knobs().amp;
        assert_eq!(knobs.voice, AmpVoice::Lead);
        assert_eq!((knobs.gain, knobs.level_db), (0.8, -3.0));
        let mut chains = StringChains::default();
        chains.electric.blocks[0] = amp;
        let text = serde_json::to_string(&chains).unwrap();
        assert!(text.contains("\"voice\":\"lead\""), "{text}");
        let back: StringChains = serde_json::from_str(&text).unwrap();
        assert_eq!(back, chains);
    }

    #[test]
    fn amp_voices_saved_before_the_kinds_mean_the_same_and_new_ones_come_back() {
        let voice = |name: &str| -> AmpVoiceSetting {
            serde_json::from_value(serde_json::json!(name)).unwrap()
        };
        for (name, kind) in [
            ("clean", AmpKind::ModernHighGain),
            ("crunch", AmpKind::ModernHighGain),
            ("lead", AmpKind::ModernHighGain),
            ("bass", AmpKind::SolidStateBass),
        ] {
            assert_eq!(voice(name).kind(), kind, "{name}");
        }
        for setting in AmpVoiceSetting::ALL {
            assert_eq!(AmpVoiceSetting::of(setting.voice()), setting);
            let text = serde_json::to_value(setting).unwrap();
            assert_eq!(
                serde_json::from_value::<AmpVoiceSetting>(text).unwrap(),
                setting
            );
        }
        assert_eq!(voice("tube_bass").voice(), AmpVoice::TubeBass);
    }

    #[test]
    fn a_drive_saved_before_the_kinds_is_the_overdrive_and_a_bass_drive_keeps_its_blend() {
        let mut drive = BlockSetting::of(BlockChoice::Drive);
        drive.drive_kind = DriveKindSetting::BassDrive;
        drive.drive_blend = 0.7;
        let mut value = serde_json::to_value(&drive).unwrap();
        assert_eq!(value["drive_kind"], serde_json::json!("bass_drive"));
        let back: BlockSetting = serde_json::from_value(value.clone()).unwrap();
        let knobs = back.knobs().drive;
        assert_eq!((knobs.kind, knobs.blend), (DriveKind::BassDrive, 0.7));
        let object = value.as_object_mut().unwrap();
        let _ = object.remove("drive_kind");
        let _ = object.remove("drive_blend");
        let older: BlockSetting = serde_json::from_value(value).unwrap();
        let knobs = older.knobs().drive;
        assert_eq!(knobs.kind, DriveKind::Overdrive);
        assert_eq!(knobs.blend, DriveKnobs::default().blend);
    }

    #[test]
    fn sends_keep_inherited_silent_and_explicit_levels_separate() {
        let mut block = BlockSetting::of(BlockChoice::Sends);
        let initial = serde_json::to_string(&block).unwrap();
        assert_eq!(
            serde_json::from_str::<BlockSetting>(&initial)
                .unwrap()
                .sends,
            [None; 3]
        );
        block.sends = [Some(0), None, Some(32)];
        let text = serde_json::to_string(&block).unwrap();
        let back: BlockSetting = serde_json::from_str(&text).unwrap();
        assert_eq!(back.knobs().sends, block.sends);
        block.sends[0] = Some(255);
        assert_eq!(block.knobs().sanitized().sends[0], Some(127));
    }

    #[test]
    fn a_delay_keeps_its_knobs_through_the_settings_file() {
        let fresh = BlockSetting::of(BlockChoice::Delay);
        assert_eq!(fresh.knobs().delay, DelayKnobs::default());
        let mut delay = fresh;
        delay.delay_note = DelayNoteSetting::DottedEighth;
        delay.delay_feedback = 0.6;
        delay.width = 1.0;
        let text = serde_json::to_string(&delay).unwrap();
        assert!(text.contains("\"delay_note\":\"dotted_eighth\""), "{text}");
        let back: BlockSetting = serde_json::from_str(&text).unwrap();
        assert_eq!(back, delay);
        let knobs = back.knobs().delay;
        assert_eq!(knobs.note, DelayNote::DottedEighth);
        assert_eq!((knobs.feedback, knobs.ping_pong), (0.6, 1.0));
        // A mono delay leaves the file as it was; the right's own time is kept.
        assert!(!text.contains("delay_right"), "{text}");
        assert!(!text.contains("delay_ducking"), "{text}");
        assert!(!text.contains("delay_dirt"), "{text}");
        delay.delay_dirt = 0.4;
        delay.delay_ducking = 0.5;
        delay.delay_right = Some(DelayRight {
            note: DelayNoteSetting::Quarter,
            ms: 500.0,
        });
        let text = serde_json::to_string(&delay).unwrap();
        let back: BlockSetting = serde_json::from_str(&text).unwrap();
        assert_eq!(back, delay);
        assert_eq!(
            back.knobs().delay.right.map(|right| right.note),
            Some(DelayNote::Quarter)
        );
        // A hand-edited feedback above its range is held below runaway.
        delay.delay_feedback = 3.0;
        assert!(delay.knobs().delay.feedback < 1.0);
    }

    #[test]
    fn a_drive_saved_before_tight_gets_its_middle_and_keeps_a_chosen_one() {
        let mut drive = BlockSetting::of(BlockChoice::Drive);
        drive.drive_tight = 0.9;
        let mut value = serde_json::to_value(&drive).unwrap();
        assert_eq!(value["drive_tight"], serde_json::json!(0.9_f32));
        let _ = value.as_object_mut().unwrap().remove("drive_tight");
        let older: BlockSetting = serde_json::from_value(value).unwrap();
        assert_eq!(older.knobs().drive.tight, DriveKnobs::default().tight);
        assert_eq!(drive.knobs().drive.tight, 0.9);
    }

    #[test]
    fn a_drive_and_the_reverb_keep_their_knobs_and_old_reverbs_get_the_new_ones() {
        let drive = BlockSetting::of(BlockChoice::Drive);
        assert_eq!(drive.knobs().drive, DriveKnobs::default());
        let reverb = BlockSetting::of(BlockChoice::Reverb);
        assert_eq!(reverb.knobs().reverb, ReverbKnobs::default());
        // A reverb saved before decay, pre-delay and modulation existed.
        let mut chains = StringChains::default();
        chains.steel.blocks[0] = reverb;
        let text = serde_json::to_string(&chains).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let block = &mut value["steel"]["blocks"][0];
        for field in ["decay", "pre_delay", "modulation"] {
            assert!(
                block.as_object_mut().unwrap().remove(field).is_some(),
                "{field}"
            );
        }
        let back: StringChains = serde_json::from_value(value).unwrap();
        assert_eq!(back.steel.blocks[0].knobs().reverb, ReverbKnobs::default());
    }

    #[test]
    fn chains_round_trip_through_the_settings_file() {
        let mut chains = StringChains::default();
        let mut room = BlockSetting::of(BlockChoice::Room);
        room.file = Some(PathBuf::from("/irs/hall.wav"));
        chains.steel.blocks[2] = room;
        let text = serde_json::to_string(&chains).unwrap();
        let back: StringChains = serde_json::from_str(&text).unwrap();
        assert_eq!(back, chains);
        // Older settings without chains read as empty chains.
        let empty: StringChains = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, StringChains::default());
    }
}

/// The parts a drum track's sound is split into (the engine's `PARTS`, in its order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrumPart {
    Kick,
    Snare,
    HiHat,
    Toms,
    Cymbals,
    Percussion,
}

impl DrumPart {
    /// Every part, in the order the kit is mixed in.
    pub const ALL: [DrumPart; 6] = [
        DrumPart::Kick,
        DrumPart::Snare,
        DrumPart::HiHat,
        DrumPart::Toms,
        DrumPart::Cymbals,
        DrumPart::Percussion,
    ];

    /// Its name, for the window.
    pub fn label(self) -> &'static str {
        match self {
            DrumPart::Kick => "Kick",
            DrumPart::Snare => "Snare",
            DrumPart::HiHat => "Hi-hat",
            DrumPart::Toms => "Toms",
            DrumPart::Cymbals => "Cymbals",
            DrumPart::Percussion => "Percussion",
        }
    }

    /// Its id in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            DrumPart::Kick => "kick",
            DrumPart::Snare => "snare",
            DrumPart::HiHat => "hi_hat",
            DrumPart::Toms => "toms",
            DrumPart::Cymbals => "cymbals",
            DrumPart::Percussion => "percussion",
        }
    }

    /// The part an `id` names, if it names one.
    pub fn from_id(id: &str) -> Option<DrumPart> {
        DrumPart::ALL.into_iter().find(|part| part.id() == id)
    }

    /// Its place in the engine's parts.
    pub fn index(self) -> usize {
        DrumPart::ALL
            .iter()
            .position(|part| *part == self)
            .unwrap_or(0)
    }

    /// The part at `index` (0 to 5), if there is one.
    pub fn at(index: usize) -> Option<DrumPart> {
        DrumPart::ALL.get(index).copied()
    }
}

/// The built-in tone of one part of a drum kit: none. The kit's defaults are designed
/// later; until then every part plays exactly as the SoundFont renders it, and a
/// part can still be given a tone of its own.
pub fn default_drum_part_chain(_part: DrumPart) -> ChainSetting {
    ChainSetting::default()
}

/// The built-in chain of the drum track itself (the drum bus), for a kit without a tone of
/// its own: the console's bus compressor (GB-4) that glues the kit and holds its hits
/// (a slow attack, so the sticks still come through; Auto release, so a fill does not
/// pump), and the make-up that puts the kit a little above the built-in guitar and bass
/// tones in a song with every track at 0 dB. As the SoundFont renders it, a kit came out
/// 8 to 18 dB under them in a set of band songs (measured with `cargo xtask tones mix`,
/// 2026-11-29): its hits peaked high but carried little level.
pub fn default_drum_bus_chain() -> ChainSetting {
    let mut compressor = BlockSetting::of(BlockChoice::Compressor);
    compressor.comp_model = CompModelSetting::Bus;
    compressor.comp_threshold_db = DRUM_BUS_THRESHOLD_DB;
    compressor.bus_ratio = BusRatioSetting::Four;
    compressor.bus_attack = BusAttackSetting::Ms10;
    compressor.bus_release = BusReleaseSetting::Auto;
    compressor.gain_db = DRUM_BUS_MAKE_UP_DB;
    let mut chain = ChainSetting::default();
    if let Some(first) = chain.blocks.first_mut() {
        *first = compressor;
    }
    chain.output_db = DRUM_BUS_OUTPUT_DB;
    chain
}

/// The drum bus compressor's threshold (dBFS) and make-up (dB).
const DRUM_BUS_THRESHOLD_DB: f32 = -24.0;
const DRUM_BUS_MAKE_UP_DB: f32 = 3.0;
/// The drum bus's output level, dB.
const DRUM_BUS_OUTPUT_DB: f32 = 3.0;

/// The built-in chain on the master: the console's bus compressor (GB-4) set as on a mix
/// bus (2:1, the slowest attack, Auto release), taking a few dB off the loudest passages
/// so the mix holds together and the safety limiter after it has little left to do.
pub fn default_master_chain() -> ChainSetting {
    let mut compressor = BlockSetting::of(BlockChoice::Compressor);
    compressor.comp_model = CompModelSetting::Bus;
    compressor.comp_threshold_db = MASTER_THRESHOLD_DB;
    compressor.bus_ratio = BusRatioSetting::Two;
    compressor.bus_attack = BusAttackSetting::Ms30;
    compressor.bus_release = BusReleaseSetting::Auto;
    compressor.gain_db = MASTER_MAKE_UP_DB;
    let mut chain = ChainSetting::default();
    if let Some(first) = chain.blocks.first_mut() {
        *first = compressor;
    }
    chain
}

/// The master compressor's threshold (dBFS) and make-up (dB).
const MASTER_THRESHOLD_DB: f32 = -14.0;
const MASTER_MAKE_UP_DB: f32 = 2.0;

/// What a SoundFont program plays, for its built-in chain: a voice carries the melody
/// over the band, an instrument that plays a line a little less, keys and the rest sit in
/// the band, strings, ensembles and pads under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundFontFamily {
    /// Choir Aahs, Voice Oohs, Synth Voice and the voice lead (52-54, 85).
    Voice,
    /// Brass, reeds, pipes and the synth leads (56-84, 86-87): a melody.
    Lead,
    /// Pianos, chromatic percussion and organs (0-23).
    Keys,
    /// Strings, ensembles, pads and the synth effects (40-51, 55, 88-103): a bed.
    Bed,
    /// Everything else: guitars and basses the SoundFont plays, ethnic instruments,
    /// percussion and sound effects (24-39, 104-127).
    Other,
}

impl SoundFontFamily {
    /// The family of General MIDI `program`.
    pub fn of(program: u8) -> Self {
        match program {
            52..=54 | 85 => SoundFontFamily::Voice,
            56..=84 | 86..=87 => SoundFontFamily::Lead,
            0..=23 => SoundFontFamily::Keys,
            40..=51 | 55 | 88..=103 => SoundFontFamily::Bed,
            _ => SoundFontFamily::Other,
        }
    }

    /// The OC-3's Peak Reduction and the chain's output level, dB.
    fn levels(self) -> (f32, f32) {
        match self {
            SoundFontFamily::Voice => (SOUNDFONT_VOICE.0, SOUNDFONT_VOICE.1),
            SoundFontFamily::Lead => (SOUNDFONT_LEAD.0, SOUNDFONT_LEAD.1),
            SoundFontFamily::Keys => (SOUNDFONT_KEYS.0, SOUNDFONT_KEYS.1),
            SoundFontFamily::Bed => (SOUNDFONT_BED.0, SOUNDFONT_BED.1),
            SoundFontFamily::Other => (SOUNDFONT_OTHER.0, SOUNDFONT_OTHER.1),
        }
    }
}

/// The built-in chain of a track the SoundFont plays (not a drum kit), for one without a
/// tone of its own: an OC-3 that evens out its dynamics, and the level that sets it
/// against the levelled guitars, bass and drums: a voice clearly over them (a line in the
/// same range as distorted guitars is masked at the same loudness), a melody a little
/// over, keys with them, strings and pads under them. Measured with `cargo xtask tones
/// mix` on a set of band songs with every track at 0 dB (2026-11-29).
pub fn default_soundfont_chain(program: u8) -> ChainSetting {
    let (peak_reduction, output_db) = SoundFontFamily::of(program).levels();
    let mut compressor = BlockSetting::of(BlockChoice::Compressor);
    compressor.comp_model = CompModelSetting::Opto;
    compressor.input_db = peak_reduction;
    let mut chain = ChainSetting::default();
    if let Some(first) = chain.blocks.first_mut() {
        *first = compressor;
    }
    chain.output_db = output_db;
    chain
}

/// Each family's OC-3 Peak Reduction and output level, dB.
const SOUNDFONT_VOICE: (f32, f32) = (8.0, 4.0);
const SOUNDFONT_LEAD: (f32, f32) = (6.0, -1.0);
const SOUNDFONT_KEYS: (f32, f32) = (4.0, 0.0);
const SOUNDFONT_BED: (f32, f32) = (4.0, -3.0);
const SOUNDFONT_OTHER: (f32, f32) = (4.0, 0.0);

/// The input trim a track played by the modelled strings starts with, before its chain:
/// -6 dB, so their plucks do not pin the input meter at red and an amp or compressor is
/// driven the way its tone was measured.
pub const MODELLED_TRIM_DB: f32 = -6.0;

/// The input trim a track starts with, before its chain, when the song sets none: the
/// modelled strings' [`MODELLED_TRIM_DB`]; a SoundFont or MIDI-out track (a drum kit
/// among them) is already at its level and starts at 0 dB, so it is not quieter than
/// before. The trim is a per-song setting; this is only where it starts.
pub fn default_trim_db(engine: gscore_play::TrackEngine) -> f32 {
    match engine {
        gscore_play::TrackEngine::Modelled(_) => MODELLED_TRIM_DB,
        gscore_play::TrackEngine::SoundFont
        | gscore_play::TrackEngine::MidiOut
        | gscore_play::TrackEngine::Plugin => 0.0,
    }
}

/// The built-in room every drum kit's parts can send into: one short room behind the whole
/// kit (as a room's overheads glue a kit together), all wet. Its knobs are the kit's own to
/// change; the parts' Room knobs and the kit's own decide how much reaches it.
/// Its knobs are the engine's built-in room's ([`gscore_guitar::BUILT_IN_ROOM`]), the same
/// room a Room block without a file plays.
pub fn default_drum_room() -> BlockSetting {
    let room = gscore_guitar::BUILT_IN_ROOM;
    let mut block = BlockSetting::of(BlockChoice::Reverb);
    block.size = room.size;
    block.decay = room.decay;
    block.pre_delay = room.pre_delay;
    block.damping = room.damping;
    block.modulation = room.modulation;
    block.width = room.width;
    block.mix = room.mix;
    block.low_cut = room.low_cut;
    block.high_cut = room.high_cut;
    block
}

#[cfg(test)]
mod drum_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_soundfont_voice_carries_over_the_band_and_pads_sit_under_it() {
        // Every program gets an OC-3 and a level by what it plays (2026-11-29): a voice
        // over a melody, over keys, over strings and pads.
        assert_eq!(SoundFontFamily::of(53), SoundFontFamily::Voice);
        assert_eq!(SoundFontFamily::of(85), SoundFontFamily::Voice);
        assert_eq!(SoundFontFamily::of(56), SoundFontFamily::Lead);
        assert_eq!(SoundFontFamily::of(0), SoundFontFamily::Keys);
        assert_eq!(SoundFontFamily::of(48), SoundFontFamily::Bed);
        assert_eq!(SoundFontFamily::of(93), SoundFontFamily::Bed);
        assert_eq!(SoundFontFamily::of(120), SoundFontFamily::Other);
        let output = |program: u8| default_soundfont_chain(program).output_db;
        assert!(output(53) > output(56));
        assert!(output(56) >= output(0) - 1.0);
        assert!(output(0) > output(48));
        for program in 0..=127_u8 {
            let chain = default_soundfont_chain(program);
            let first = chain.blocks.first().unwrap();
            assert_eq!(first.choice, BlockChoice::Compressor, "{program}");
            assert_eq!(first.comp_model, CompModelSetting::Opto, "{program}");
            assert!(
                chain
                    .blocks
                    .iter()
                    .skip(1)
                    .all(|block| block.choice == BlockChoice::Empty)
            );
        }
    }

    #[test]
    fn a_drum_kits_parts_are_dry_and_its_bus_compresses_and_lifts_it() {
        // The parts play as the SoundFont renders them; the drum bus holds the kit's hits
        // and brings it up to the built-in string tones (2026-11-29).
        for part in DrumPart::ALL {
            let chain = default_drum_part_chain(part);
            assert!(
                chain
                    .blocks
                    .iter()
                    .all(|block| block.choice == BlockChoice::Empty),
                "{} is dry",
                part.label()
            );
            assert_eq!(
                part.index(),
                DrumPart::ALL
                    .iter()
                    .position(|other| *other == part)
                    .unwrap()
            );
            assert_eq!(DrumPart::at(part.index()), Some(part));
        }
        let bus = default_drum_bus_chain();
        assert_eq!(bus.blocks[0].choice, BlockChoice::Compressor);
        assert!(
            bus.blocks[1..]
                .iter()
                .all(|block| block.choice == BlockChoice::Empty)
        );
        assert!(bus.output_db > 0.0, "the kit is lifted");
        for (index, part) in DrumPart::ALL.into_iter().enumerate() {
            assert_eq!(part.index(), index);
        }
    }
}
