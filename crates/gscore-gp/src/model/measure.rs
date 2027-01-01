//! Guitar Pro song data: measure.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::model::*;

pub const MAX_VOICES: usize = 2;

/// A measure header contains metadata for measures over multiple tracks.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Measure {
    pub number: usize,
    pub start: i64,
    pub has_double_bar: bool,
    pub key_signature: KeySignature,
    pub time_signature: TimeSignature,
    pub track_index: usize,
    pub header_index: usize,
    pub clef: MeasureClef,
    /// GuitarScore addition: whether the file stored a clef for this measure (GP6/GP7 do;
    /// GP3-5 store none, so the clef is derived from the instrument there).
    pub has_clef: bool,
    /// GuitarScore addition: the bar's octave sign written next to the clef (`8va`,
    /// `8vb`, `15ma`, `15mb`), which Guitar Pro uses to transpose the whole bar's display.
    /// Kept as written so a save does not lose it; the layout does not draw it yet.
    pub clef_ottava: Option<String>,
    /// Max voice count is 2
    pub voices: Vec<Voice>,
    pub line_break: LineBreak,
    /// Simile mark from GPIF (GP6/GP7)
    pub simile_mark: Option<String>,
    /// GuitarScore addition: Guitar Pro's opaque layout properties for this bar (its
    /// design mode's width scale, and whatever else the file wrote), kept verbatim.
    pub x_properties: Vec<XProperty>,
    /// GuitarScore addition: the sound changes written in this bar (Guitar Pro's `Sound`
    /// automations), kept so a save does not lose a track's RSE sound changing during the
    /// song. They sit on the bar, so inserting, moving or deleting bars carries them
    /// along instead of leaving them pointing at the wrong bar.
    pub sound_changes: Vec<SoundChange>,
    /// GuitarScore addition: the track's sounds this bar switches between (the edited form
    /// of `sound_changes`): each names one of the track's sounds by its place in
    /// [`crate::Track::sound_entries`]. Stored on the bar so inserting, moving or deleting
    /// bars carries a switch along.
    pub sound_switches: Vec<SoundSwitch>,
    /// GuitarScore addition: where the track's volume and pan change in this bar, in the
    /// order of [`MixPoint::order`]. Stored on the bar like the sound switches.
    pub mix_points: Vec<MixPoint>,
    /// GuitarScore addition: where the sustain pedal goes down and up in this bar, in bar
    /// order (Guitar Pro's `SustainPedal` automations). Stored on the bar like the rest.
    pub pedals: Vec<PedalMark>,
    /// GuitarScore addition: where messages go to the player's MIDI device, in bar order. No
    /// Guitar Pro format has them; GuitarScore keeps them in the song's notes.
    pub midi_points: Vec<MidiPoint>,
}

/// GuitarScore addition: the sustain pedal goes down or up.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct PedalMark {
    /// Where in the bar (0.0 to 1.0, the bar's end).
    pub position: f32,
    /// Down, or else up.
    pub down: bool,
}

/// GuitarScore addition: a mixer value that changes within the song.
#[derive(
    serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum MixTarget {
    Volume,
    Pan,
}

/// GuitarScore addition: the track's volume or pan has this value from this point on
/// (Guitar Pro 7's channel strip automation, a mix table change in GP3-5). A point at the
/// song's very start is there only when it is gradual; its value is the mixer's.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct MixPoint {
    /// Where in the bar it is: Guitar Pro's fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    pub target: MixTarget,
    /// The value, from 0 (silent, left) to 1 (loudest, right).
    pub value: f32,
    /// Whether the value moves evenly from here to the next point.
    pub gradual: bool,
}

impl MixPoint {
    /// The order of a bar's points: by position, the volume first.
    pub fn order(&self, other: &Self) -> std::cmp::Ordering {
        let positions = self.position.total_cmp(&other.position);
        positions.then(self.target.cmp(&other.target))
    }

    /// The point with its position and value in their range, 0.0 to 1.0.
    pub(crate) fn clamped(self) -> Self {
        MixPoint {
            position: self.position.clamp(0.0, 1.0),
            value: self.value.clamp(0.0, 1.0),
            ..self
        }
    }
}

/// GuitarScore addition: a track's sound change at some point in a bar (Guitar Pro's
/// `Sound` automation): the RSE sound it switches to, as written
/// (`Stringed/Electric Guitars/Overdrive Guitar;Blues;Factory`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct SoundChange {
    /// Where in the bar it happens: a fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    /// The sound, exactly as the file wrote it.
    pub value: String,
}

/// GuitarScore addition: the track plays one of its sounds from this point in the bar.
/// Unlike [`SoundChange`] (the file's raw RSE path) this names a sound by its place in
/// [`crate::Track::sound_entries`], so renaming a sound keeps its switches.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct SoundSwitch {
    /// Where in the bar it happens: a fraction of the bar (`0.0` to `1.0`).
    pub position: f32,
    /// The sound's index in the track's sounds (0 is the track's own sound).
    pub sound: usize,
    /// The sound as written to a GP7 file (its RSE path), so a save can keep the switch
    /// even when the app did not copy it from an existing `Sound` automation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl Default for Measure {
    fn default() -> Self {
        Measure {
            number: 1,
            start: DURATION_QUARTER_TIME,
            has_double_bar: false,
            key_signature: KeySignature::default(), //Cmajor
            time_signature: TimeSignature::default(),
            track_index: 0,
            header_index: 0,
            clef: MeasureClef::Treble,
            has_clef: false,
            clef_ottava: None,
            voices: Vec::with_capacity(2),
            line_break: LineBreak::None,
            simile_mark: None,
            x_properties: Vec::new(),
            sound_changes: Vec::new(),
            sound_switches: Vec::new(),
            mix_points: Vec::new(),
            pedals: Vec::new(),
            midi_points: Vec::new(),
        }
    }
}

impl Measure {
    /// This bar's own width scale (Guitar Pro's design mode), `None` when it has none.
    pub fn display_scale(&self) -> Option<f32> {
        property_scale(&self.x_properties, BAR_SCALE)
    }

    /// Sets this bar's own width scale, or removes it with `None`.
    pub fn set_display_scale(&mut self, scale: Option<f32>) {
        set_property_scale(&mut self.x_properties, BAR_SCALE, scale);
    }
}
