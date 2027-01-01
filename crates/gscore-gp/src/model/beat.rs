//! Guitar Pro song data: beat.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::model::*;

/// Parameters of beat display
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BeatDisplay {
    pub break_beam: bool,
    pub force_beam: bool,
    pub beam_direction: VoiceDirection,
    pub tuplet_bracket: TupletBracket,
    pub break_secondary: u8,
    pub break_secondary_tuplet: bool,
    pub force_bracket: bool,
}

impl Default for BeatDisplay {
    fn default() -> Self {
        BeatDisplay {
            break_beam: false,
            force_beam: false,
            beam_direction: VoiceDirection::None,
            tuplet_bracket: TupletBracket::None,
            break_secondary: 0,
            break_secondary_tuplet: false,
            force_bracket: false,
        }
    }
}

/// A stroke effect for beats.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BeatStroke {
    pub direction: BeatStrokeDirection,
    pub value: u16,
    pub swap: bool,
    /// GuitarScore addition: the strum starts on the beat (`true`) or its last note lands
    /// on it (`false`). GPIF keeps it in a GuitarScore property; GP3-5 have no place for
    /// it and read back the default (`true`).
    pub on_beat: bool,
}

impl Default for BeatStroke {
    fn default() -> Self {
        BeatStroke {
            direction: BeatStrokeDirection::None,
            value: 0,
            swap: false,
            on_beat: true,
        }
    }
}

impl BeatStroke {
    pub fn swap_direction(&mut self) {
        if self.direction == BeatStrokeDirection::Up {
            self.direction = BeatStrokeDirection::Down
        } else if self.direction == BeatStrokeDirection::Down {
            self.direction = BeatStrokeDirection::Up
        }
    }
}

/// A voice contains multiple beats
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Voice {
    pub measure_index: i16,
    pub beats: Vec<Beat>,
    pub directions: VoiceDirection,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            measure_index: 0,
            beats: Vec::new(),
            directions: VoiceDirection::None,
        }
    }
}

/// A legato run written over a whole beat (GP6/GP7 `<Legato>`).
///
/// The origin and destination flags overlap in the middle of a run: every beat between
/// the first and the last one carries both.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LegatoEffect {
    /// This beat starts a legato group.
    pub origin: bool,
    /// This beat continues a legato group.
    pub destination: bool,
}

/// This class contains all beat effects
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BeatEffects {
    pub stroke: BeatStroke,
    pub has_rasgueado: bool,
    pub pick_stroke: BeatStrokeDirection,
    pub chord: Option<Chord>,
    pub fade_in: bool,
    pub tremolo_bar: Option<BendEffect>,
    pub mix_table_change: Option<MixTableChange>,
    pub slap_effect: SlapEffect,
    pub vibrato: bool,
    /// Wide (as opposed to slight) beat vibrato. GuitarScore addition: GPIF's
    /// `VibratoWTremBar` names the strength; the legacy flag alone lost it.
    pub wide_vibrato: bool,
    /// GuitarScore addition: GPIF's beat-level legato (not a slide or a hammer).
    pub legato: LegatoEffect,
    /// GuitarScore addition: GPIF's `Arpeggio` direction (a rolled chord, apart from the
    /// brush stroke). GP3-5 have none.
    pub arpeggio: BeatStrokeDirection,
    /// GuitarScore addition: how long an arpeggio is spread, as a note-value denominator
    /// (8 = over an eighth note); 0 uses the app's default.
    pub arpeggio_speed: u16,
    /// GuitarScore addition: the arpeggio starts on the beat (`true`) or its last note
    /// lands on it (`false`).
    pub arpeggio_on_beat: bool,
    /// GuitarScore addition: GPIF's `DeadSlapped` (a percussive slap on muted strings,
    /// a beat without notes). GP3-5 have none.
    pub dead_slapped: bool,
    /// GuitarScore addition: GPIF's `Fadding` `FadeOut` and `VolumeSwell`. GP3-5 know the
    /// fade-in only.
    pub fade_out: bool,
    pub volume_swell: bool,
}

impl Default for BeatEffects {
    fn default() -> Self {
        BeatEffects {
            stroke: BeatStroke::default(),
            has_rasgueado: false,
            pick_stroke: BeatStrokeDirection::None,
            chord: None,
            fade_in: false,
            tremolo_bar: None,
            mix_table_change: None,
            slap_effect: SlapEffect::None,
            vibrato: false,
            wide_vibrato: false,
            legato: LegatoEffect::default(),
            arpeggio: BeatStrokeDirection::None,
            arpeggio_speed: 0,
            arpeggio_on_beat: true,
            dead_slapped: false,
            fade_out: false,
            volume_swell: false,
        }
    }
}

impl BeatEffects {
    pub fn is_chord(&self) -> bool {
        self.chord.is_some()
    }
    pub fn is_tremolo_bar(&self) -> bool {
        self.tremolo_bar.is_some()
    }
    pub fn is_slap_effect(&self) -> bool {
        self.slap_effect != SlapEffect::None
    }
    pub fn has_pick_stroke(&self) -> bool {
        self.pick_stroke != BeatStrokeDirection::None
    }
    pub fn is_default(&self) -> bool {
        let d = BeatEffects::default();
        self.stroke == d.stroke
            && self.has_rasgueado == d.has_rasgueado
            && self.pick_stroke == d.pick_stroke
            && self.fade_in == d.fade_in
            && self.vibrato == d.vibrato
            && self.wide_vibrato == d.wide_vibrato
            && self.tremolo_bar == d.tremolo_bar
            && self.slap_effect == d.slap_effect
            && self.legato == d.legato
            && self.arpeggio == d.arpeggio
            && self.arpeggio_speed == d.arpeggio_speed
            && self.arpeggio_on_beat == d.arpeggio_on_beat
            && self.dead_slapped == d.dead_slapped
            && self.fade_out == d.fade_out
            && self.volume_swell == d.volume_swell
    }
}

/// GuitarScore addition: a color laid behind a beat or a note, to mark it for the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Highlight {
    Yellow,
    Orange,
    Red,
    Green,
    Blue,
    Purple,
}

impl Highlight {
    pub const ALL: [Highlight; 6] = [
        Highlight::Yellow,
        Highlight::Orange,
        Highlight::Red,
        Highlight::Green,
        Highlight::Blue,
        Highlight::Purple,
    ];

    /// Its name, also in the saved song and in commands.
    pub fn id(self) -> &'static str {
        match self {
            Highlight::Yellow => "yellow",
            Highlight::Orange => "orange",
            Highlight::Red => "red",
            Highlight::Green => "green",
            Highlight::Blue => "blue",
            Highlight::Purple => "purple",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|own| own.id().eq_ignore_ascii_case(id.trim()))
    }
}

/// A beat contains multiple notes
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Beat {
    pub notes: Vec<Note>,
    pub duration: Duration,
    pub text: String,
    pub start: Option<i64>,
    pub effect: BeatEffects,
    pub octave: Octave,
    pub display: BeatDisplay,
    pub status: BeatStatus,
    /// A GP6/GP7 grace-note beat (`<GraceNotes>`): its notes are ornaments for the next
    /// beat and take no time of their own.
    pub grace: bool,
    /// The chord diagram shown at this beat (GuitarScore addition; GP7's `<Chord>`).
    pub chord_diagram: Option<ChordDiagram>,
    /// GuitarScore addition: the lyric syllables written on this beat, one per lyric line
    /// (GP6/GP7's repeated `<Lyrics>`; GP3-5 keep them per measure instead).
    pub lyrics: Vec<String>,
    /// GuitarScore addition: extra room before this beat's column, in staff spaces
    /// (negative moves it left). Guitar Pro's design mode moves beats; the GPIF format has
    /// no field this code knows for it, so it is kept in a GuitarScore property.
    pub spacing: Option<f32>,
    /// GuitarScore addition: the beat's marks moved by hand (the app keeps them in the song's
    /// notes, not in the beat, and a share link carries them there too).
    #[serde(skip)]
    pub moved: Vec<MovedMark>,
    /// GuitarScore addition: the color behind the whole beat (kept in the song's notes, as
    /// [`Self::moved`] is).
    #[serde(skip)]
    pub highlight: Option<Highlight>,
    /// GuitarScore addition: Guitar Pro's opaque layout properties for this beat
    /// (`<XProperties>`), kept verbatim: beam overrides, and whatever Guitar Pro 8 writes
    /// where this code does not yet know a field (a design-mode beat offset, perhaps).
    pub x_properties: Vec<XProperty>,
    /// GuitarScore addition: what a GP6/GP7 beat holds that nothing here uses yet, kept as
    /// Guitar Pro wrote it so a save does not lose it.
    pub kept: GpifBeatKept,
}

/// GuitarScore addition: a GP6/GP7 beat's elements that are kept as written (see
/// [`Beat::kept`]); each is `None` (or `false`) when the beat had none.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct GpifBeatKept {
    /// `<Hairpin>`: `Crescendo` or `Decrescendo`.
    pub hairpin: Option<String>,
    /// `<Wah>`: the wah pedal, `Open` or `Closed`.
    pub wah: Option<String>,
    /// `<Variation>`, written beside the wah.
    pub variation: Option<String>,
    /// `<WhammyExtend />`: the whammy bar held on from the beat before.
    pub whammy_extend: bool,
    /// A `<Whammy>` that does not move (every value 0), which the model has no effect for.
    pub flat_whammy: bool,
    /// The pattern of a `Rasgueado` property (`amii_1`).
    pub rasgueado: Option<String>,
    /// A rest's `<Dynamic>` (a rest has no notes to carry one).
    pub rest_dynamic: Option<String>,
    /// `<PlaceHolder />`: a beat that only holds its place (no note, no rest).
    pub placeholder: bool,
    /// A `<Chord>` reference whose diagram is not in the track's collection, kept as
    /// written so a save does not drop it.
    pub chord_reference: Option<String>,
    /// `<TransposedPitchStemOrientation>` (`Upward`/`Downward`).
    pub stem_orientation: Option<String>,
    /// `<TransposedPitchStemOrientationUserDefined />`: the direction is the user's.
    pub stem_orientation_user_defined: bool,
    /// `<UserTransposedPitchStemOrientation>` (`Upward`/`Downward`), GP8's own copy.
    pub user_stem_orientation: Option<String>,
    /// `<ConcertPitchStemOrientation>`.
    pub concert_stem_orientation: Option<String>,
    /// `<Timer>`: a timer effect, as written.
    pub timer: Option<String>,
    /// `<Golpe>`: a tap on the guitar's body, `Finger` or `Thumb`.
    pub golpe: Option<String>,
    /// `<Slashed />`: the beat is written as a slash, its notes kept.
    pub slashed: bool,
    /// The `BarreFret` property: the fret of a barre written over the beat.
    pub barre_fret: Option<i32>,
    /// The `BarreString` property: whether it is a whole barre or a half one, as written.
    pub barre_string: Option<i32>,
    /// A grace beat the user made, which reading must not fold into the next beat. Set for
    /// writing ([`Song::with_grace_beats`]).
    pub own_grace: bool,
}

impl Beat {
    /// GuitarScore addition: how the user set this beat's beam to go on to the next.
    pub fn beam_join(&self) -> BeamJoin {
        beam_join(&self.x_properties)
    }

    /// GuitarScore addition: sets [`Self::beam_join`].
    pub fn set_beam_join(&mut self, join: BeamJoin) {
        set_beam_join(&mut self.x_properties, join);
    }
}

impl GpifBeatKept {
    /// The stem direction the user chose, `None` when Guitar Pro decides.
    pub fn user_stem_up(&self) -> Option<bool> {
        let marked = self.stem_orientation.as_ref();
        let marked = marked.filter(|_| self.stem_orientation_user_defined);
        match self.user_stem_orientation.as_ref().or(marked)?.as_str() {
            "Upward" => Some(true),
            "Downward" => Some(false),
            _ => None,
        }
    }

    /// Whether nothing is kept that a folded (attached) grace note cannot say, so the beat
    /// may fold into the next one. Stem directions are layout only (the editor and Guitar
    /// Pro compute them again), so they do not stop a fold.
    pub fn is_plain_for_grace(&self) -> bool {
        self.hairpin.is_none()
            && !self.own_grace
            && self.wah.is_none()
            && self.variation.is_none()
            && !self.whammy_extend
            && !self.flat_whammy
            && self.rasgueado.is_none()
            && self.rest_dynamic.is_none()
            && !self.placeholder
            && self.chord_reference.is_none()
            && self.timer.is_none()
            && self.golpe.is_none()
            && !self.slashed
            && self.barre_fret.is_none()
            && self.barre_string.is_none()
    }
}

impl Default for Beat {
    fn default() -> Self {
        Beat {
            notes: Vec::with_capacity(12),
            duration: Duration::default(),
            text: String::new(),
            start: None,
            effect: BeatEffects::default(),
            octave: Octave::None,
            display: BeatDisplay::default(),
            status: BeatStatus::Normal,
            grace: false,
            chord_diagram: None,
            lyrics: Vec::new(),
            spacing: None,
            moved: Vec::new(),
            highlight: None,
            x_properties: Vec::new(),
            kept: GpifBeatKept::default(),
        }
    }
}

impl Beat {
    /// Whether a note of this beat has vibrato.
    pub fn has_vibrato(&self) -> bool {
        self.notes.iter().any(|note| note.effect.vibrato)
    }

    /// Whether a note of this beat is a harmonic.
    pub fn has_harmonic(&self) -> bool {
        self.notes.iter().any(|note| note.effect.is_harmonic())
    }
}
