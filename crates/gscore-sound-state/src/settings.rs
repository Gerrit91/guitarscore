//! The serialized settings types of GuitarScore's tones, strings and mixer buses.
//!
//! Moved out of `gscore-app` so the app, the sound block's decoder and the diff use the
//! same stored types (task B2). The JSON stays byte-for-byte identical.

use gscore_guitar::GuitarModel;
use serde::{Deserialize, Serialize};

/// The preset string model of `kind`, before the user turns any knob. The same value as
/// `gscore_audio::default_string_model`, without depending on the audio crate.
pub(crate) fn default_string_model(kind: gscore_play::StringKind) -> gscore_guitar::StringModel {
    match kind {
        gscore_play::StringKind::Nylon => GuitarModel::Nylon,
        gscore_play::StringKind::Steel => GuitarModel::Steel,
        gscore_play::StringKind::Electric => GuitarModel::Electric,
        gscore_play::StringKind::Bass => GuitarModel::Bass,
    }
    .strings()
}

/// The pickup of a string sound as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PickupSetting {
    /// Not set (a sound saved before pickups existed): its kind's preset decides, see
    /// [`StringSound::for_kind`].
    #[default]
    Unset,
    None,
    SingleCoil,
    Humbucker,
}

impl PickupSetting {
    /// The pickups a user can choose, in the order the window shows them, with a label.
    pub const CHOICES: [(PickupSetting, &'static str); 3] = [
        (PickupSetting::None, "None"),
        (PickupSetting::SingleCoil, "Single coil"),
        (PickupSetting::Humbucker, "Humbucker"),
    ];

    fn pickup(self) -> gscore_guitar::Pickup {
        match self {
            PickupSetting::Unset | PickupSetting::None => gscore_guitar::Pickup::None,
            PickupSetting::SingleCoil => gscore_guitar::Pickup::SingleCoil,
            PickupSetting::Humbucker => gscore_guitar::Pickup::Humbucker,
        }
    }
}

impl From<gscore_guitar::Pickup> for PickupSetting {
    fn from(pickup: gscore_guitar::Pickup) -> Self {
        match pickup {
            gscore_guitar::Pickup::None => PickupSetting::None,
            gscore_guitar::Pickup::SingleCoil => PickupSetting::SingleCoil,
            gscore_guitar::Pickup::Humbucker => PickupSetting::Humbucker,
        }
    }
}

/// One kind of modelled string as the user dialed it in: the knobs of
/// [`gscore_guitar::StringModel`], kept as plain numbers in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StringSound {
    pub sustain: f32,
    pub sustain_exponent: f32,
    pub brilliance: f32,
    pub stiffness: f32,
    pub stiffness_stages: u8,
    pub pick_position: f32,
    pub hardness: f32,
    pub softness: f32,
    pub tone: f32,
    pub resonance: f32,
    pub level: f32,
    pub bridge: f32,
    pub low_cut: f32,
    pub second: f32,
    pub detune: f32,
    /// A magnetic pickup and where it sits (a share of the string from the bridge). A
    /// sound saved before pickups existed has none set (not the struct's default, an
    /// electric's humbucker): its kind decides.
    #[serde(default)]
    pub pickup: PickupSetting,
    #[serde(default)]
    pub pickup_position: f32,
    /// How hard a palm mutes, light (0) to heavy (1); a sound saved before the knob
    /// existed gets the middle (the struct's default, as every preset).
    pub palm_mute: f32,
    /// The pick's click and the sharp start of a hard pluck; a sound saved before these
    /// knobs gets the presets' values (the struct's default).
    pub pick_noise: f32,
    pub attack_pitch: f32,
    /// The strings' inharmonicity and a fretted note's share of the sustain; a sound saved
    /// before these knobs has none set: its kind's preset decides (see
    /// [`StringSound::for_kind`]), and without one the model leaves them out.
    #[serde(default)]
    pub inharmonicity: Option<f32>,
    #[serde(default)]
    pub fretted_sustain: Option<f32>,
    /// Where the losses stop growing with the pitch (Hz); the same for a sound saved before
    /// the knob.
    #[serde(default)]
    pub treble_corner: Option<f32>,
    /// The open pitch of the instrument's lowest standard string (Hz, not a knob: the
    /// kind's); a sound saved before it takes its kind's.
    #[serde(default)]
    pub lowest_string: Option<f32>,
    /// The bridge mix of a palm-muted or dead note; a sound saved before the knob keeps
    /// its own `bridge` for them, as it played then.
    #[serde(default)]
    pub palm_bridge: Option<f32>,
    /// A second pickup (where it sits, and how much of it is heard) and whether the pick
    /// and pickups stay put on the instrument as frets shorten the string; a sound saved
    /// before these knobs has none set: its kind's preset decides.
    #[serde(default)]
    pub second_pickup: Option<f32>,
    #[serde(default)]
    pub pickup_blend: Option<f32>,
    #[serde(default)]
    pub fixed_spots: Option<bool>,
    /// Recorded plucks (the fingers or a pick) or the computed strike; a sound saved before
    /// recorded plucks has none set: its kind's preset decides (a bass, an electric and a
    /// steel-string acoustic play recorded plucks).
    #[serde(default)]
    pub pluck: Option<PluckSetting>,
}

/// [`gscore_guitar::PluckStyle`] as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluckSetting {
    Computed,
    Finger,
    Pick,
}

impl PluckSetting {
    /// The engine's style.
    pub fn style(self) -> gscore_guitar::PluckStyle {
        match self {
            PluckSetting::Computed => gscore_guitar::PluckStyle::Computed,
            PluckSetting::Finger => gscore_guitar::PluckStyle::Finger,
            PluckSetting::Pick => gscore_guitar::PluckStyle::Pick,
        }
    }
}

impl From<gscore_guitar::PluckStyle> for PluckSetting {
    fn from(style: gscore_guitar::PluckStyle) -> Self {
        match style {
            gscore_guitar::PluckStyle::Computed => PluckSetting::Computed,
            gscore_guitar::PluckStyle::Finger => PluckSetting::Finger,
            gscore_guitar::PluckStyle::Pick => PluckSetting::Pick,
        }
    }
}

impl Default for StringSound {
    fn default() -> Self {
        StringSound::from(default_string_model(gscore_play::StringKind::Electric))
    }
}

impl From<gscore_guitar::StringModel> for StringSound {
    fn from(model: gscore_guitar::StringModel) -> Self {
        StringSound {
            sustain: model.sustain,
            sustain_exponent: model.sustain_exponent,
            brilliance: model.brilliance,
            stiffness: model.stiffness,
            stiffness_stages: u8::try_from(model.stiffness_stages).unwrap_or(0),
            pick_position: model.pick_position,
            hardness: model.hardness,
            softness: model.softness,
            tone: model.tone,
            resonance: model.resonance,
            level: model.level,
            bridge: model.bridge,
            low_cut: model.low_cut,
            second: model.second,
            detune: model.detune,
            pickup: model.pickup.into(),
            pickup_position: model.pickup_position,
            palm_mute: model.palm_mute,
            pick_noise: model.pick_noise,
            attack_pitch: model.attack_pitch,
            inharmonicity: Some(model.inharmonicity),
            fretted_sustain: Some(model.fretted_sustain),
            treble_corner: Some(model.treble_corner),
            lowest_string: Some(model.lowest_string),
            palm_bridge: Some(model.palm_bridge),
            second_pickup: Some(model.second_pickup),
            pickup_blend: Some(model.pickup_blend),
            fixed_spots: Some(model.fixed_spots),
            pluck: Some(model.pluck.into()),
        }
    }
}

impl StringSound {
    /// The model these knobs make, every value in its range.
    pub fn model(&self) -> gscore_guitar::StringModel {
        gscore_guitar::StringModel {
            sustain: self.sustain,
            sustain_exponent: self.sustain_exponent,
            brilliance: self.brilliance,
            stiffness: self.stiffness,
            stiffness_stages: usize::from(self.stiffness_stages),
            pick_position: self.pick_position,
            hardness: self.hardness,
            softness: self.softness,
            tone: self.tone,
            resonance: self.resonance,
            level: self.level,
            bridge: self.bridge,
            low_cut: self.low_cut,
            second: self.second,
            detune: self.detune,
            pickup: self.pickup.pickup(),
            pickup_position: self.pickup_position,
            palm_mute: self.palm_mute,
            pick_noise: self.pick_noise,
            attack_pitch: self.attack_pitch,
            inharmonicity: self.inharmonicity.unwrap_or(0.0),
            fretted_sustain: self.fretted_sustain.unwrap_or(1.0),
            treble_corner: self.treble_corner.unwrap_or(0.0),
            lowest_string: self.lowest_string.unwrap_or(gscore_guitar::GUITAR_LOW_E),
            palm_bridge: self.palm_bridge.unwrap_or(self.bridge),
            second_pickup: self
                .second_pickup
                .unwrap_or(gscore_guitar::pickup_positions::NECK),
            pickup_blend: self.pickup_blend.unwrap_or(0.0),
            fixed_spots: self.fixed_spots.unwrap_or(false),
            pluck: self
                .pluck
                .map_or(gscore_guitar::PluckStyle::Computed, PluckSetting::style),
        }
        .sanitized()
    }

    /// This sound for strings of `kind`: a pickup not set comes from the kind's preset (an
    /// electric's humbucker; none for an acoustic or the bass). (A body is a Cab block's
    /// now; a sound saved with one keeps it in the file, unread.)
    pub fn for_kind(mut self, kind: gscore_play::StringKind) -> Self {
        let preset = default_string_model(kind);
        if self.pickup == PickupSetting::Unset {
            self.pickup = preset.pickup.into();
            self.pickup_position = preset.pickup_position;
        }
        if self.inharmonicity.is_none() {
            self.inharmonicity = Some(preset.inharmonicity);
        }
        if self.fretted_sustain.is_none() {
            self.fretted_sustain = Some(preset.fretted_sustain);
        }
        if self.treble_corner.is_none() {
            self.treble_corner = Some(preset.treble_corner);
        }
        // Never the saved one: it is the kind's (a bass sound saved before 2026-12-02 kept a
        // guitar's).
        self.lowest_string = Some(preset.lowest_string);
        // Not the kind's: a sound from before the knob plays its palm mutes as it did.
        if self.palm_bridge.is_none() {
            self.palm_bridge = Some(self.bridge);
        }
        if self.second_pickup.is_none() {
            self.second_pickup = Some(preset.second_pickup);
        }
        if self.pickup_blend.is_none() {
            self.pickup_blend = Some(preset.pickup_blend);
        }
        if self.fixed_spots.is_none() {
            self.fixed_spots = Some(preset.fixed_spots);
        }
        if self.pluck.is_none() {
            self.pluck = Some(preset.pluck.into());
        }
        self
    }
}

/// A chain the user saved under a name (the Sound chain window's presets): the whole effect
/// chain of a kind of string, and the string sound it was saved with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChainPreset {
    /// The name shown in the preset list.
    pub name: String,
    /// The kind of string it is for: `nylon`, `steel`, `electric` or `bass`.
    pub kind: String,
    pub sound: StringSound,
    /// The five places after the strings (a preset written before the chain was part of it
    /// has an empty one).
    #[serde(default)]
    pub chain: crate::chain_settings::ChainSetting,
    /// What plays the strings: `soundfont` for the internal synth, or the kind of modelled
    /// string (`nylon`, `steel`, `electric`, `bass`); empty leaves the track's choice.
    #[serde(default)]
    pub engine: String,
}

/// A track's own tone as the song keeps it: what its strings sound like and the chain
/// after them, with the General MIDI program the track had when it was set. (The settings
/// once kept one per program too; a `preset_tones` list in an older settings file is
/// ignored and gone at the next save.)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetTone {
    /// The preset's General MIDI program (0 to 127).
    pub program: u8,
    /// The kind of string it is for: `nylon`, `steel`, `electric` or `bass`.
    pub kind: String,
    pub sound: StringSound,
    /// The five places after the strings (a tone written before the chain was part of it
    /// has an empty one).
    #[serde(default)]
    pub chain: crate::chain_settings::ChainSetting,
}

impl PresetTone {
    /// `tone` as the settings keep it, for the preset `program`.
    pub fn of(program: u8, tone: &crate::chain_settings::Tone) -> Self {
        PresetTone {
            program,
            kind: kind_id(tone.kind).to_owned(),
            sound: tone.sound,
            chain: tone.chain.clone(),
        }
    }

    /// The tone it stands for, if its kind is one we know.
    pub fn tone(&self) -> Option<crate::chain_settings::Tone> {
        let kind = kind_from_id(&self.kind)?;
        Some(crate::chain_settings::Tone {
            kind,
            sound: self.sound.for_kind(kind),
            chain: self.chain.clone(),
        })
    }
}

/// The settings name of what plays a track.
pub fn engine_id(engine: gscore_play::TrackEngine) -> &'static str {
    match engine {
        gscore_play::TrackEngine::SoundFont => "soundfont",
        gscore_play::TrackEngine::Modelled(kind) => kind_id(kind),
        gscore_play::TrackEngine::MidiOut => "midi_out",
        gscore_play::TrackEngine::Plugin => "plugin",
    }
}

/// The engine an `id` names, if it names one.
pub fn engine_from_id(id: &str) -> Option<gscore_play::TrackEngine> {
    match id {
        "soundfont" => Some(gscore_play::TrackEngine::SoundFont),
        "midi_out" => Some(gscore_play::TrackEngine::MidiOut),
        "plugin" => Some(gscore_play::TrackEngine::Plugin),
        "nylon" => Some(gscore_play::TrackEngine::Modelled(
            gscore_play::StringKind::Nylon,
        )),
        "steel" => Some(gscore_play::TrackEngine::Modelled(
            gscore_play::StringKind::Steel,
        )),
        "electric" => Some(gscore_play::TrackEngine::Modelled(
            gscore_play::StringKind::Electric,
        )),
        "bass" => Some(gscore_play::TrackEngine::Modelled(
            gscore_play::StringKind::Bass,
        )),
        _ => None,
    }
}

/// The settings name of `kind`.
pub fn kind_id(kind: gscore_play::StringKind) -> &'static str {
    match kind {
        gscore_play::StringKind::Nylon => "nylon",
        gscore_play::StringKind::Steel => "steel",
        gscore_play::StringKind::Electric => "electric",
        gscore_play::StringKind::Bass => "bass",
    }
}

/// The kind of string an `id` names, if it names one.
pub fn kind_from_id(id: &str) -> Option<gscore_play::StringKind> {
    match engine_from_id(id) {
        Some(gscore_play::TrackEngine::Modelled(kind)) => Some(kind),
        _ => None,
    }
}

/// The mixer's reverb bus: the reverb every modelled track sends into with its mixer reverb
/// amount. Kept in the settings (it is the mixer's, not the song's).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReverbBus {
    /// The bus's level, 0-127 (127 plays it as it comes; the track volumes are the sends).
    pub level: u8,
    pub muted: bool,
    /// What the bus runs: the computed reverb, or a room's impulse response (or nothing).
    /// Its knobs apply; the mix is always 1 (the bus runs all wet).
    pub block: crate::chain_settings::BlockSetting,
}

impl Default for ReverbBus {
    fn default() -> Self {
        // A large hall: the bus is where the big, shared reverb lives.
        let mut block =
            crate::chain_settings::BlockSetting::of(crate::chain_settings::BlockChoice::Reverb);
        block.size = 0.9;
        block.decay = 5.0;
        block.pre_delay = 30.0;
        ReverbBus {
            level: 127,
            muted: false,
            block,
        }
    }
}

impl ReverbBus {
    /// Every value in its range; a bus is a reverb or a room, never a cabinet or a place
    /// that holds nothing (empty means it does not run at all).
    pub fn sanitized(mut self) -> Self {
        self.level = self.level.min(127);
        if !matches!(
            self.block.choice,
            crate::chain_settings::BlockChoice::Empty
                | crate::chain_settings::BlockChoice::Room
                | crate::chain_settings::BlockChoice::Reverb
                | crate::chain_settings::BlockChoice::Plugin
        ) {
            self.block =
                crate::chain_settings::BlockSetting::of(crate::chain_settings::BlockChoice::Reverb);
        }
        self.block.mix = 1.0;
        self
    }
}

/// The mixer's compressor bus: a compressor every track can send into with its Comp knob
/// (parallel, "New York" compression: the compressed sum blended in under the dry tracks).
/// Kept in the settings (it is the mixer's, not the song's).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompressorBus {
    /// The bus's level, 0-127 (127 plays it as it comes; the Comp sends decide how much
    /// each track gives it).
    pub level: u8,
    pub muted: bool,
    /// What the bus runs: a compressor, or nothing. Its knobs apply; the mix is the dry
    /// share of the compressed sum (0.5 blends it in under the tracks).
    pub block: crate::chain_settings::BlockSetting,
}

impl Default for CompressorBus {
    fn default() -> Self {
        // A CA-76 at 4:1 for a whole drum kit and a few instruments: about 7 dB of gain
        // reduction on a kit peaking at -14 dBFS, the slowest attack so the hits keep their
        // front, and a release long enough that it breathes rather than pumps (the gain
        // swings about 6 dB between hits; "All" at +18 dB swung 20 dB). The output puts the
        // compressed sum about 6 dB under what feeds it, blended in under the dry tracks.
        let mut block =
            crate::chain_settings::BlockSetting::of(crate::chain_settings::BlockChoice::Compressor);
        block.input_db = 9.0;
        block.gain_db = -7.0;
        block.attack_ms = 0.8;
        block.release_ms = 400.0;
        block.comp_ratio = crate::chain_settings::CompRatioSetting::Four;
        block.mix = 1.0;
        CompressorBus {
            level: 127,
            muted: false,
            block,
        }
    }
}

impl CompressorBus {
    /// Every value in its range; a compressor bus runs a compressor or nothing, never a
    /// reverb or a cabinet.
    pub fn sanitized(mut self) -> Self {
        self.level = self.level.min(127);
        if !matches!(
            self.block.choice,
            crate::chain_settings::BlockChoice::Empty
                | crate::chain_settings::BlockChoice::Compressor
                | crate::chain_settings::BlockChoice::Plugin
        ) {
            self.block = crate::chain_settings::BlockSetting::of(
                crate::chain_settings::BlockChoice::Compressor,
            );
        }
        self
    }
}

/// The mixer's chorus bus: the shared chorus every track sends into with its Chorus knob
/// (MIDI CC 93), after its fader. It runs all wet, so the sends alone set how much each
/// track gives it and the dry signal stays as it is. Kept in the settings (it is the
/// mixer's, not the song's, unless the song brings its own).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChorusBus {
    /// The bus's level, 0-127 (127 plays it as it comes; the Chorus knobs are the sends).
    pub level: u8,
    pub muted: bool,
    /// What the bus runs: a chorus, or nothing. Its knobs apply; the mix is always 1 (the
    /// bus runs all wet and returns only the chorused signal).
    pub block: crate::chain_settings::BlockSetting,
}

impl Default for ChorusBus {
    fn default() -> Self {
        // A classic General MIDI chorus: a slow, wide drift around 14 ms.
        let mut block =
            crate::chain_settings::BlockSetting::of(crate::chain_settings::BlockChoice::Chorus);
        block.chorus_rate = 0.6;
        block.chorus_depth = 3.0;
        block.mix = 1.0;
        ChorusBus {
            level: 127,
            muted: false,
            block,
        }
    }
}

impl ChorusBus {
    /// Every value in its range; a chorus bus runs a chorus or nothing, never a reverb or
    /// a cabinet.
    pub fn sanitized(mut self) -> Self {
        self.level = self.level.min(127);
        if !matches!(
            self.block.choice,
            crate::chain_settings::BlockChoice::Empty
                | crate::chain_settings::BlockChoice::Chorus
                | crate::chain_settings::BlockChoice::Plugin
        ) {
            self.block =
                crate::chain_settings::BlockSetting::of(crate::chain_settings::BlockChoice::Chorus);
        }
        self.block.mix = 1.0;
        self
    }
}

/// A drum part's tone the user dialed in (a kick's EQ and compressor, say), kept in the
/// settings: every drum track's kit plays it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumPartTone {
    /// The part's id (`kick`, `snare`, `hi_hat`, `toms`, `cymbals`, `percussion`).
    pub part: String,
    /// Its blocks and knobs.
    #[serde(default)]
    pub chain: crate::chain_settings::ChainSetting,
}

impl DrumPartTone {
    /// The tone of `part`, as the settings keep it.
    pub fn of(
        part: crate::chain_settings::DrumPart,
        chain: &crate::chain_settings::ChainSetting,
    ) -> Self {
        DrumPartTone {
            part: part.id().to_owned(),
            chain: chain.clone(),
        }
    }

    /// The part it is for.
    pub fn part(&self) -> Option<crate::chain_settings::DrumPart> {
        crate::chain_settings::DrumPart::from_id(&self.part)
    }
}
