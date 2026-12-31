//! Guitar Pro song data: note.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::model::*;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Note {
    pub value: i16,
    pub velocity: i16,
    pub string: i8,
    pub effect: NoteEffect,
    pub duration_percent: f32,
    pub swap_accidentals: bool,
    pub kind: NoteType,
    pub duration: Option<i8>,
    pub tuplet: Option<i8>,
    /// GuitarScore addition: whether the file marks this note as a tie's origin
    /// (`<Tie origin="true" />`). The model otherwise keeps only the tied end; the file's
    /// own marker is kept too, so a tie GuitarScore cannot pair up (another voice, a grace
    /// note) still gets its origin written.
    pub tie_origin: bool,
    /// GuitarScore addition: the next note is tied to this one, but the file does not mark
    /// this one as the tie's origin (see [`UnmarkedEnd`]).
    #[serde(default)]
    pub tie_unmarked: Option<UnmarkedEnd>,
    /// GuitarScore addition: whether the file marks this note as where a hammer-on or
    /// pull-off lands (`HopoDestination`). Only used while a file is read: the model keeps
    /// the exceptions ([`NoteEffect::hammer_unmarked`]).
    #[serde(skip)]
    pub hopo_destination: bool,
    /// GuitarScore addition: this note was made by tying, to hold a note through the rests
    /// between it and the beat the user tied to (or to create the tied note itself at an
    /// empty beat). Untying removes such notes again, so the rests come back exactly as
    /// they were. Never written to a file: a saved tie is an ordinary tie when it is read.
    pub tie_filled: bool,
    /// GuitarScore addition: the tie action that marked this note, so untying removes the
    /// notes of that action alone and leaves ties from an earlier action in place. 0 for a
    /// note no current tie action touched; never written to a file.
    pub tie_chain: u64,
    /// GuitarScore addition: Guitar Pro's opaque properties for this note, kept verbatim
    /// (the run of a trill, a design-mode value).
    pub x_properties: Vec<XProperty>,
    /// GuitarScore addition: the GP7 articulation the file gave this note (an index into
    /// its track's instrument set; for a drum, which sound of the kit). Written back while
    /// it still names the note's drum; otherwise the writer picks one.
    pub gpif_articulation: Option<i32>,
    /// GuitarScore addition: the GP7 pitch the file wrote for this note, written back
    /// while the note is where it was read (otherwise the writer computes the pitch).
    pub gpif_pitch: Option<Box<KeptPitch>>,
}

/// GuitarScore addition: a note's written pitch, as Guitar Pro spells it (`C`, `#`, 4).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SpelledPitch {
    pub step: String,
    pub accidental: String,
    pub octave: i32,
}

impl SpelledPitch {
    /// MIDI note `pitch` as a bar in `key` (sharps, or flats below 0) spells it; `swapped`:
    /// with a flat where the key takes a sharp, and the other way round.
    pub fn in_key(pitch: i32, key: i8, swapped: bool) -> SpelledPitch {
        crate::io::gpif_export::instrument::spell_for(pitch, key, swapped)
    }

    /// The MIDI note it names (Guitar Pro's octave is the MIDI note divided by 12).
    pub fn midi(&self) -> i32 {
        crate::io::gpif_export::instrument::spelled_midi(self)
    }
}

/// GuitarScore addition: a GP7 note's concert and transposed pitch as read, with what
/// they were read against. Guitar Pro 7 shows a bar without them as empty, so every note
/// is written with a pitch; the file's own spelling is kept while the note's string,
/// fret, open-string pitch and the track's transposition are unchanged.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct KeptPitch {
    /// The note's string, counted as GPIF counts it (1 is the lowest string).
    pub string: i8,
    pub fret: i16,
    /// The open string's MIDI pitch when read (`None`: the staff had no such string).
    pub open: Option<i16>,
    /// The track's transposition in semitones when read.
    pub transpose: i32,
    /// The bar's key when read (`None`: not known, from an older save). In another key the
    /// note is spelled anew.
    #[serde(default)]
    pub key: Option<i8>,
    pub concert: SpelledPitch,
    pub transposed: SpelledPitch,
}

/// GuitarScore addition: a tie, hammer-on or pull-off from one note to the next of which the
/// file marks one end only. A save marks both ends, except where the file did not and the
/// two notes are still the ones it had: this holds what they were read as, so a link the
/// user changes or makes is marked in full.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnmarkedEnd {
    /// The fret of the note the link starts from.
    pub fret: i16,
    /// The fret of the note it goes to.
    pub next: i16,
}

impl UnmarkedEnd {
    pub(crate) fn between(from: &Note, to: &Note) -> Self {
        UnmarkedEnd {
            fret: from.value,
            next: to.value,
        }
    }
}

impl Note {
    /// Whether the tie from this note to `next` is still the one the file left without its
    /// origin mark. A tie the user made (it has a chain) is not.
    pub(crate) fn leaves_tie_unmarked(&self, next: &Note) -> bool {
        next.tie_chain == 0 && self.tie_unmarked == Some(UnmarkedEnd::between(self, next))
    }

    /// Whether the hammer-on or pull-off from this note to `next` is still the one the file
    /// left without its destination mark.
    pub(crate) fn leaves_hammer_unmarked(&self, next: &Note) -> bool {
        self.effect.hammer_unmarked == Some(UnmarkedEnd::between(self, next))
    }

    /// Whether it is written with the other kind of accidental than a bar in `key` takes.
    /// Not where the bar had another key when the note's spelling was read or chosen.
    pub fn swaps_accidental(&self, key: i8) -> bool {
        let stale = |kept: &KeptPitch| kept.key.is_some_and(|read| read != key);
        self.swap_accidentals && !self.gpif_pitch.as_deref().is_some_and(stale)
    }
}

impl Default for Note {
    fn default() -> Self {
        Note {
            value: 0,
            velocity: DEFAULT_VELOCITY,
            string: 0,
            effect: NoteEffect::default(),
            duration_percent: 1.0,
            swap_accidentals: false,
            kind: NoteType::Rest,
            duration: None,
            tuplet: None,
            tie_origin: false,
            tie_unmarked: None,
            hopo_destination: false,
            tie_filled: false,
            tie_chain: 0,
            x_properties: Vec::new(),
            gpif_articulation: None,
            gpif_pitch: None,
        }
    }
}

/// Contains all effects which can be applied to one note.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NoteEffect {
    pub accentuated_note: bool,
    pub bend: Option<BendEffect>,
    pub ghost_note: bool,
    pub grace: Option<GraceEffect>,
    pub hammer: bool,
    /// GuitarScore addition: the file marks no note this hammer-on or pull-off goes to (see
    /// [`UnmarkedEnd`]). Setting or clearing the hammer-on forgets it.
    #[serde(default)]
    pub hammer_unmarked: Option<UnmarkedEnd>,
    pub harmonic: Option<HarmonicEffect>,
    pub heavy_accentuated_note: bool,
    pub left_hand_finger: Fingering,
    pub let_ring: bool,
    pub palm_mute: bool,
    pub right_hand_finger: Fingering,
    pub slides: Vec<SlideType>,
    pub staccato: bool,
    pub tremolo_picking: Option<TremoloPickingEffect>,
    pub trill: Option<TrillEffect>,
    pub vibrato: bool,
    /// Wide (as opposed to slight) vibrato. GuitarScore addition: GPIF stores the kind in
    /// `<Vibrato>`; the legacy flag alone lost the distinction.
    pub wide_vibrato: bool,
    /// Ornament type from GPIF (GP6/GP7)
    pub ornament: Option<String>,
    /// GuitarScore addition: GPIF's `LeftHandTapped` (a left-hand tap, no pick).
    pub left_hand_tapped: bool,
    /// GuitarScore addition: GPIF's `ShowStringNumber` (the string's circled number).
    pub show_string_number: bool,
}

impl Default for NoteEffect {
    fn default() -> Self {
        NoteEffect {
            accentuated_note: false,
            bend: None,
            ghost_note: false,
            grace: None,
            hammer: false,
            hammer_unmarked: None,
            harmonic: None,
            heavy_accentuated_note: false,
            left_hand_finger: Fingering::Open,
            let_ring: false,
            palm_mute: false,
            right_hand_finger: Fingering::Open,
            slides: Vec::new(),
            staccato: false,
            tremolo_picking: None,
            trill: None,
            vibrato: false,
            wide_vibrato: false,
            ornament: None,
            left_hand_tapped: false,
            show_string_number: false,
        }
    }
}

impl NoteEffect {
    pub fn is_bend(&self) -> bool {
        self.bend.is_some()
    }
    pub fn is_harmonic(&self) -> bool {
        self.harmonic.is_some()
    }
    pub fn is_grace(&self) -> bool {
        self.grace.is_some()
    }
    pub fn is_trill(&self) -> bool {
        self.trill.is_some()
    }
    pub fn is_tremollo_picking(&self) -> bool {
        self.tremolo_picking.is_some()
    }
    pub fn is_default(&self) -> bool {
        let d = NoteEffect::default();
        self.left_hand_finger == d.left_hand_finger
            && self.right_hand_finger == d.right_hand_finger
            && self.bend == d.bend
            && self.harmonic == d.harmonic
            && self.grace == d.grace
            && self.trill == d.trill
            && self.tremolo_picking == d.tremolo_picking
            && self.vibrato == d.vibrato
            && self.wide_vibrato == d.wide_vibrato
            && self.slides == d.slides
            && self.hammer == d.hammer
            && self.palm_mute == d.palm_mute
            && self.staccato == d.staccato
            && self.let_ring == d.let_ring
            && self.left_hand_tapped == d.left_hand_tapped
            && self.show_string_number == d.show_string_number
    }
    pub fn is_fingering(&self) -> bool {
        self.left_hand_finger != Fingering::Open || self.right_hand_finger != Fingering::Open
    }
}
