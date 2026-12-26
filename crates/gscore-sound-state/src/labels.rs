//! The names the Sound chain window shows for knobs and string models, shared by the app
//! UI and the diff so a label is written once.

use gscore_play::StringKind;

pub const GAIN: &str = "Gain";
pub const BASS: &str = "Bass";
pub const MID: &str = "Mid";
pub const TREBLE: &str = "Treble";
pub const LEVEL: &str = "Level";
pub const DRIVE: &str = "Drive";
pub const BLEND: &str = "Blend";
pub const TIGHT: &str = "Tight";
pub const TONE: &str = "Tone";
pub const MIX: &str = "Mix";
pub const INPUT: &str = "Input";
pub const OUTPUT: &str = "Output";
pub const ATTACK: &str = "Attack";
pub const RELEASE: &str = "Release";
pub const PEAK_RED: &str = "Peak Red.";
pub const THRESHOLD: &str = "Threshold";
pub const MAKE_UP: &str = "Make-up";
pub const LENGTH: &str = "Length";
pub const LOW_CUT: &str = "Low cut";
pub const HIGH_CUT: &str = "High cut";
pub const WIDTH: &str = "Width";
pub const SIZE: &str = "Size";
pub const DECAY: &str = "Decay";
pub const PRE_DELAY: &str = "Pre-delay";
pub const DAMPING: &str = "Damping";
pub const MODULATION: &str = "Modulation";
pub const TIME: &str = "Time";
/// A delay's times in stereo.
pub const TIME_LEFT: &str = "Time left";
pub const TIME_RIGHT: &str = "Time right";
pub const FEEDBACK: &str = "Feedback";
pub const PING_PONG: &str = "Ping-pong";
pub const DUCKING: &str = "Ducking";
pub const DIRT: &str = "Dirt";
pub const RATE: &str = "Rate";
pub const DEPTH: &str = "Depth";
pub const POSITION: &str = "Pedal";
pub const SEMITONES: &str = "Semitones";
pub const CENTS: &str = "Cents";
pub const RANGE: &str = "Range";
pub const SENSITIVITY: &str = "Sensitivity";
pub const BYPASS: &str = "Bypass";
pub const SYNC: &str = "Sync";
pub const TYPE: &str = "Type";
pub const MODE: &str = "Mode";
pub const RATIO: &str = "Ratio";
pub const SHAPE: &str = "Shape";
pub const FILE: &str = "File";
pub const CAB: &str = "Cab";
pub const PLUGIN: &str = "Plugin";
pub const INPUT_TRIM: &str = "Input trim";
pub const CHAIN_OUTPUT: &str = "Chain output";

pub const SUSTAIN: &str = "Sustain";
pub const SHORTER_WHEN_HIGH: &str = "Shorter when high";
pub const BRILLIANCE: &str = "Brilliance";
pub const TREBLE_CORNER: &str = "Treble corner";
pub const STIFFNESS: &str = "Stiffness";
pub const INHARMONICITY: &str = "Inharmonicity";
pub const FRETTED_SUSTAIN: &str = "Fretted sustain";
pub const STIFFNESS_STRENGTH: &str = "Stiffness strength";
pub const SECOND_VIBRATION: &str = "Second vibration";
pub const DETUNE: &str = "Detune";
pub const PICK_POSITION: &str = "Pick position";
pub const HARDNESS: &str = "Hardness";
pub const ROUNDNESS: &str = "Roundness";
pub const PICK_NOISE: &str = "Pick noise";
pub const ATTACK_PITCH: &str = "Attack pitch";
pub const PALM_MUTE: &str = "Palm mute";
pub const BRIDGE: &str = "Bridge";
pub const PALM_BRIDGE: &str = "Palm bridge";
pub const RESONANCE: &str = "Resonance";
pub const PICKUP: &str = "Pickup";
pub const PICKUP_POSITION: &str = "Position";
pub const PICKUP_BLEND: &str = "Blend";
pub const SECOND_PICKUP: &str = "Second";
pub const FIXED_SPOTS: &str = "Fixed spots";
pub const MOVING_SPOTS: &str = "Moving spots";
pub const PLUCK: &str = "Strike";

/// The name of `kind` as the sound windows show it.
pub fn kind_name(kind: StringKind) -> &'static str {
    match kind {
        StringKind::Nylon => "Nylon guitar",
        StringKind::Steel => "Steel guitar",
        StringKind::Electric => "Electric guitar",
        StringKind::Bass => "Bass",
    }
}

/// The EQ knob label for band `band` (zero-based), frequency.
pub fn eq_freq_label(band: usize) -> &'static str {
    match band {
        0 => "1 Freq",
        1 => "2 Freq",
        2 => "3 Freq",
        _ => "4 Freq",
    }
}

/// The EQ knob label for band `band` (zero-based), gain.
pub fn eq_gain_label(band: usize) -> &'static str {
    match band {
        0 => "1 Gain",
        1 => "2 Gain",
        2 => "3 Gain",
        _ => "4 Gain",
    }
}

/// The EQ knob label for band `band` (zero-based), width.
pub fn eq_q_label(band: usize) -> &'static str {
    match band {
        0 => "1 Q",
        1 => "2 Q",
        2 => "3 Q",
        _ => "4 Q",
    }
}

/// The label for an EQ band's shape choice.
pub fn eq_shape_label(band: usize) -> &'static str {
    match band {
        0 => "Band 1 shape",
        1 => "Band 2 shape",
        2 => "Band 3 shape",
        _ => "Band 4 shape",
    }
}

/// The label of a drum part attribute in the diff, static for `FieldChange::what`.
pub fn drum_part_field(part: &str, field: &'static str) -> &'static str {
    match (part, field) {
        ("kick", "level") => "kick level",
        ("kick", "pan") => "kick pan",
        ("kick", "muted") => "kick muted",
        ("kick", "soloed") => "kick soloed",
        ("kick", "room") => "kick room",
        ("kick", "chain") => "kick chain",
        ("kick", _) => "kick",
        ("snare", "level") => "snare level",
        ("snare", "pan") => "snare pan",
        ("snare", "muted") => "snare muted",
        ("snare", "soloed") => "snare soloed",
        ("snare", "room") => "snare room",
        ("snare", "chain") => "snare chain",
        ("snare", _) => "snare",
        ("hi_hat", "level") => "hi-hat level",
        ("hi_hat", "pan") => "hi-hat pan",
        ("hi_hat", "muted") => "hi-hat muted",
        ("hi_hat", "soloed") => "hi-hat soloed",
        ("hi_hat", "room") => "hi-hat room",
        ("hi_hat", "chain") => "hi-hat chain",
        ("hi_hat", _) => "hi-hat",
        ("toms", "level") => "toms level",
        ("toms", "pan") => "toms pan",
        ("toms", "muted") => "toms muted",
        ("toms", "soloed") => "toms soloed",
        ("toms", "room") => "toms room",
        ("toms", "chain") => "toms chain",
        ("toms", _) => "toms",
        ("cymbals", "level") => "cymbals level",
        ("cymbals", "pan") => "cymbals pan",
        ("cymbals", "muted") => "cymbals muted",
        ("cymbals", "soloed") => "cymbals soloed",
        ("cymbals", "room") => "cymbals room",
        ("cymbals", "chain") => "cymbals chain",
        ("cymbals", _) => "cymbals",
        ("percussion", "level") => "percussion level",
        ("percussion", "pan") => "percussion pan",
        ("percussion", "muted") => "percussion muted",
        ("percussion", "soloed") => "percussion soloed",
        ("percussion", "room") => "percussion room",
        ("percussion", "chain") => "percussion chain",
        ("percussion", _) => "percussion",
        _ => "drum part",
    }
}
