//! Guitar Pro song data: headers.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::model::*;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub data: String,
    pub number: (u8, u8, u8),
    pub clipboard: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Clipboard {
    pub start_measure: i32,
    pub stop_measure: i32,
    pub start_track: i32,
    pub stop_track: i32,
    pub start_beat: i32,
    pub stop_beat: i32,
    pub sub_bar_copy: bool,
}

impl Default for Clipboard {
    fn default() -> Self {
        Clipboard {
            start_measure: 1,
            stop_measure: 1,
            start_track: 1,
            stop_track: 1,
            start_beat: 1,
            stop_beat: 1,
            sub_bar_copy: false,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct MeasureHeader {
    pub number: u16,
    pub start: i64,
    pub time_signature: TimeSignature,
    /// The tempo that starts here, 0 for none.
    pub tempo: i32,
    /// GuitarScore addition: how the tempo is written, if not in whole quarters.
    pub tempo_mark: TempoMark,
    /// GuitarScore addition: what is written at this bar's tempo ("rit.").
    pub tempo_name: String,
    /// GuitarScore addition: this bar's tempo is played and not shown.
    pub hide_tempo: bool,
    /// GuitarScore addition: the tempo moves gradually from this bar's start to the next
    /// change.
    pub gradual_tempo: bool,
    pub marker: Option<Marker>,
    pub repeat_open: bool,
    pub repeat_alternative: u8,
    pub repeat_close: i8,
    pub triplet_feel: TripletFeel,
    /// GuitarScore fix: every navigation sign of the measure (a GP7 bar can hold a segno and
    /// a "to coda", say), targets first; was one sign, the others were lost.
    pub directions: Vec<DirectionSign>,
    /// Tonality of the measure
    pub key_signature: KeySignature,
    /// GuitarScore addition: GP7's `TransposeAs`, whether a transposed key is written with
    /// sharps, and the key it was read with (another key has none). Kept for a save; not in
    /// share links.
    #[serde(skip_serializing, default)]
    pub key_as_sharps: Option<(i8, bool)>,
    pub double_bar: bool,
    /// Fermatas from GPIF (GP6/GP7)
    /// Fermatas on this bar, as `(type, offset, length)`; each as written (the type
    /// `Short`..`VeryLong`, the offset such as `0/1`, the length such as `0.5`, empty when
    /// the file gave none).
    pub fermatas: Vec<(String, String, String)>,
    /// GuitarScore addition: tempo automations at the very end of this bar (position 1),
    /// kept as written so a save does not lose them; the next bar's tempo is the one heard.
    pub end_tempos: Vec<(f32, i16)>,
    /// GuitarScore addition: tempo automations inside this bar (position between 0 and 1),
    /// where no beat starts: the position, the tempo, and whether it moves gradually to the
    /// next change. One where a beat starts is on that beat's mix table.
    pub mid_tempos: Vec<(f32, i16, bool)>,
    /// GuitarScore addition: how those of `mid_tempos` are written that are not plain: the
    /// position, the note they count, whether they are hidden, and their label ("rit.").
    pub mid_tempo_signs: Vec<(f32, TempoMark, bool, String)>,
    /// Free time (no metronome) from GPIF (GP6/GP7)
    pub free_time: bool,
    /// GuitarScore addition: Guitar Pro's opaque layout properties for the whole song's
    /// bars at this measure (its design mode's song-wide width scale), kept verbatim.
    pub x_properties: Vec<XProperty>,
}

impl MeasureHeader {
    /// The song-wide width scale of this measure (Guitar Pro's design mode), `None` when it
    /// has none; a track's own bar scale takes precedence over it.
    pub fn display_scale(&self) -> Option<f32> {
        property_scale(&self.x_properties, MASTER_BAR_SCALE)
    }

    /// Sets the song-wide width scale of this measure, or removes it with `None`.
    pub fn set_display_scale(&mut self, scale: Option<f32>) {
        set_property_scale(&mut self.x_properties, MASTER_BAR_SCALE, scale);
    }
}

impl Default for MeasureHeader {
    fn default() -> Self {
        MeasureHeader {
            number: 1,
            start: DURATION_QUARTER_TIME,
            tempo: 0,
            tempo_mark: TempoMark::default(),
            tempo_name: String::new(),
            hide_tempo: false,
            gradual_tempo: false,
            repeat_open: false,
            repeat_alternative: 0,
            repeat_close: -1,
            triplet_feel: TripletFeel::None,
            directions: Vec::new(),
            key_as_sharps: None,
            key_signature: KeySignature::default(),
            double_bar: false,
            marker: None,
            time_signature: TimeSignature {
                numerator: 4,
                denominator: Duration::default(),
                beams: vec![2, 2, 2, 2],
            },
            fermatas: Vec::new(),
            end_tempos: Vec::new(),
            mid_tempos: Vec::new(),
            mid_tempo_signs: Vec::new(),
            free_time: false,
            x_properties: Vec::new(),
        }
    }
}

/// A marker annotation for beats.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Marker {
    pub title: String,
    pub color: i32,
    /// GuitarScore addition: the section's letter in a GP6/GP7 file (`A`, `B`, ...), shown
    /// in Guitar Pro beside the title; `None` when it had none.
    pub letter: Option<String>,
    /// GuitarScore addition: the rules the section's lines follow (kept as the song's are).
    #[serde(skip)]
    pub line_rules: LineRules,
    /// GuitarScore addition: what single views have instead.
    #[serde(skip)]
    pub view_line_rules: Vec<(LineView, LineRules)>,
    /// GuitarScore addition: its lines with a number of bars of their own.
    #[serde(skip)]
    pub hand_lines: Vec<HandLine>,
}

impl Marker {
    /// The color a marker gets when the file has none: GP6/GP7 store no marker color. A
    /// light grey stays calm on the app's dark song grid, unlike Guitar Pro's red.
    pub const DEFAULT_COLOR: i32 = 0x00_B0_B0_B0;
}

impl Default for Marker {
    fn default() -> Self {
        Marker {
            title: "Section".to_owned(),
            color: Self::DEFAULT_COLOR,
            letter: None,
            line_rules: LineRules::default(),
            view_line_rules: Vec::new(),
            hand_lines: Vec::new(),
        }
    }
}

/// This class can store the information about a group of measures which are repeated.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct RepeatGroup {
    pub measure_headers: Vec<usize>,
    pub closings: Vec<usize>,
    pub openings: Vec<usize>,
    pub is_closed: bool,
}

impl MeasureHeader {
    /// Adds a tempo change inside the bar where no beat starts, with how it is written.
    pub(crate) fn push_mid_tempo(
        &mut self,
        (position, tempo, gradual): (f32, i16, bool),
        (mark, hidden, name): (TempoMark, bool, String),
    ) {
        self.mid_tempos.push((position, tempo, gradual));
        self.set_mid_sign(position, (mark, hidden, name));
    }

    /// Says how the tempo change at `position` is written.
    pub(crate) fn set_mid_sign(
        &mut self,
        position: f32,
        (mark, hidden, name): (TempoMark, bool, String),
    ) {
        self.mid_tempo_signs.retain(|sign| sign.0 != position);
        if mark != TempoMark::default() || hidden || !name.is_empty() {
            self.mid_tempo_signs.push((position, mark, hidden, name));
        }
    }

    /// How the tempo change at `position` is written: the note, hidden, the label.
    pub(crate) fn mid_sign(&self, position: f32) -> (TempoMark, bool, &str) {
        let sign = self.mid_tempo_signs.iter().find(|sign| sign.0 == position);
        sign.map_or((TempoMark::default(), false, ""), |sign| {
            (sign.1, sign.2, sign.3.as_str())
        })
    }

    /// Forgets how changes were written that are gone.
    pub(crate) fn drop_mid_signs(&mut self) {
        let kept = &self.mid_tempos;
        self.mid_tempo_signs
            .retain(|sign| kept.iter().any(|kept| kept.0 == sign.0));
    }
}
