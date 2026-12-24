//! A track's sounds and the switches between them, as Guitar Pro's RSE sounds and `Sound`
//! automations carry them.
//!
//! A track has at least one sound (sound 0, its own); a song may switch to another at a
//! point in a bar. The model keeps the sound's name, RSE path and General MIDI program;
//! what plays it (engine, tone, plugin) is GuitarScore's own state, kept beside the song.

/// One of a track's sounds: its name, RSE path and General MIDI program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SoundEntry {
    /// The name shown for it.
    pub name: String,
    /// The RSE path Guitar Pro writes in a `Sound` automation
    /// (`Stringed/Electric Guitars/Overdrive Guitar;Blues;Factory`), empty when unknown.
    pub path: String,
    /// Guitar Pro's `<Role>`, when the file has one.
    pub role: Option<String>,
    /// Its General MIDI program, when it names one.
    pub program: Option<u8>,
}

impl SoundEntry {
    /// The entry for a track that has no stored sounds: its own program, and `name` as the
    /// track's display name. (A track always has a sound 0.)
    pub fn of_track(name: &str, program: u8) -> Self {
        SoundEntry {
            name: name.to_owned(),
            path: String::new(),
            role: None,
            program: Some(program),
        }
    }

    /// The program as a MIDI value, or `None` when it is out of range.
    pub(crate) fn midi_program(program: Option<i32>) -> Option<u8> {
        program
            .and_then(|program| u8::try_from(program).ok())
            .filter(|program| *program <= 127)
    }
}

/// A point in a bar where the track switches to another of its sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundSwitch {
    /// Where in the bar it happens: Guitar Pro's fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    /// The sound's index in the track's sounds (0 is the track's own).
    pub sound: usize,
    /// The sound as written to a GP7 file (its RSE path), when known.
    pub value: Option<String>,
}

impl SoundSwitch {
    /// A switch at `position` to `sound`, with the RSE value `value`.
    pub fn new(position: f32, sound: usize, value: Option<String>) -> Self {
        SoundSwitch {
            position: clamp_position(position),
            sound,
            value,
        }
    }
}

/// A mixer value that can change within a song.
pub use gscore_gp::MixTarget;

/// A point in a bar where the track's volume or pan changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixPoint {
    /// Where in the bar it is: a fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    /// What changes.
    pub target: MixTarget,
    /// The value from here on, as the mixer has it (0 to 127; 64 is the middle of a pan).
    pub value: u8,
    /// Whether the value moves evenly from here to the next point.
    pub gradual: bool,
}

/// A switch's position clamped to a bar, so a hand-edited or hostile value cannot point
/// outside it.
pub(crate) fn clamp_position(position: f32) -> f32 {
    if position.is_finite() {
        position.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
