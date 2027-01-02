//! The techniques beyond the basic effects: trills with their fret and speed, tremolo
//! picking speeds, fingering, left-hand taps, string numbers, pick slides, rolled chords
//! (arpeggios), rasgueado, dead slapped beats, fades and beat text.
//!
//! The types are this crate's own; the accessors extend [`BeatView`] and [`NoteView`], and
//! [`NoteEffect`](crate::NoteEffect) and [`BeatEffect`](crate::BeatEffect) set them.

use gscore_gp::{BeatStrokeDirection, Duration as GpDuration, Fingering, TremoloPickingEffect};

use crate::effects::StrokeDirection;
use crate::error::ModelError;
use crate::views::{BeatView, NoteView};

/// How fast a trill alternates between its two notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrillSpeed {
    /// Sixteenth notes.
    #[default]
    Sixteenth,
    /// 32nd notes.
    ThirtySecond,
    /// 64th notes.
    SixtyFourth,
}

impl TrillSpeed {
    /// Every speed, slowest first.
    pub const ALL: [TrillSpeed; 3] = [
        TrillSpeed::Sixteenth,
        TrillSpeed::ThirtySecond,
        TrillSpeed::SixtyFourth,
    ];

    /// The note value of one trill note (16, 32 or 64).
    pub fn note_value(self) -> u16 {
        match self {
            TrillSpeed::Sixteenth => 16,
            TrillSpeed::ThirtySecond => 32,
            TrillSpeed::SixtyFourth => 64,
        }
    }

    fn from_value(value: u16) -> Self {
        match value {
            0..=16 => TrillSpeed::Sixteenth,
            17..=32 => TrillSpeed::ThirtySecond,
            _ => TrillSpeed::SixtyFourth,
        }
    }
}

/// A trill: the note alternates quickly with another fret on its string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trill {
    /// The other fret. In an edit, `None` means two frets above the note (a whole step).
    /// Read from a note, `None` is a pitch below the open string, which no fret plays
    /// ([`crate::TrackView::sounding_trill_pitch`] has it).
    pub fret: Option<u8>,
    /// How fast the two notes alternate.
    pub speed: TrillSpeed,
}

/// How fast tremolo picking repeats the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TremoloSpeed {
    /// Eighth notes (one stroke through the stem).
    Eighth,
    /// Sixteenth notes (two strokes).
    #[default]
    Sixteenth,
    /// 32nd notes (three strokes).
    ThirtySecond,
}

impl TremoloSpeed {
    /// Every speed, slowest first.
    pub const ALL: [TremoloSpeed; 3] = [
        TremoloSpeed::Eighth,
        TremoloSpeed::Sixteenth,
        TremoloSpeed::ThirtySecond,
    ];

    /// The note value of one repeated note (8, 16 or 32).
    pub fn note_value(self) -> u16 {
        match self {
            TremoloSpeed::Eighth => 8,
            TremoloSpeed::Sixteenth => 16,
            TremoloSpeed::ThirtySecond => 32,
        }
    }

    /// The strokes written through the stem (1 to 3).
    pub fn strokes(self) -> u8 {
        match self {
            TremoloSpeed::Eighth => 1,
            TremoloSpeed::Sixteenth => 2,
            TremoloSpeed::ThirtySecond => 3,
        }
    }

    fn from_value(value: u16) -> Self {
        match value {
            0..=8 => TremoloSpeed::Eighth,
            9..=16 => TremoloSpeed::Sixteenth,
            _ => TremoloSpeed::ThirtySecond,
        }
    }
}

/// Which hand a fingering is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// The fretting hand: 0 (open), 1 to 4, and t (thumb).
    Left,
    /// The picking hand: p, i, m, a, c.
    Right,
}

/// A finger of a fingering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finger {
    /// The open string (left hand only), written `0`.
    Open,
    /// Thumb: `t` for the left hand, `p` for the right.
    Thumb,
    /// Index: `1` or `i`.
    Index,
    /// Middle: `2` or `m`.
    Middle,
    /// Ring: `3` or `a`.
    Ring,
    /// Little: `4` or `c`.
    Little,
}

impl Finger {
    /// Every finger, in the order a dialog offers them.
    pub const ALL: [Finger; 6] = [
        Finger::Open,
        Finger::Index,
        Finger::Middle,
        Finger::Ring,
        Finger::Little,
        Finger::Thumb,
    ];

    /// How the finger is written for `hand`: `0`-`4` and `t` (left), `p i m a c` (right;
    /// the open string has no right-hand sign and is written `0`).
    pub fn sign(self, hand: Hand) -> &'static str {
        match (hand, self) {
            (_, Finger::Open) => "0",
            (Hand::Left, Finger::Thumb) => "t",
            (Hand::Left, Finger::Index) => "1",
            (Hand::Left, Finger::Middle) => "2",
            (Hand::Left, Finger::Ring) => "3",
            (Hand::Left, Finger::Little) => "4",
            (Hand::Right, Finger::Thumb) => "p",
            (Hand::Right, Finger::Index) => "i",
            (Hand::Right, Finger::Middle) => "m",
            (Hand::Right, Finger::Ring) => "a",
            (Hand::Right, Finger::Little) => "c",
        }
    }

    /// How the finger is written on an instrument of `kind`: without strings, as pianists
    /// number both hands' fingers, from the thumb (`1`) to the little finger (`5`).
    pub fn sign_on(self, kind: crate::InstrumentKind, hand: Hand) -> &'static str {
        match (kind, self) {
            (crate::InstrumentKind::Other, Finger::Thumb) => "1",
            (crate::InstrumentKind::Other, Finger::Index) => "2",
            (crate::InstrumentKind::Other, Finger::Middle) => "3",
            (crate::InstrumentKind::Other, Finger::Ring) => "4",
            (crate::InstrumentKind::Other, Finger::Little) => "5",
            _ => self.sign(hand),
        }
    }

    /// The finger's name.
    pub fn name(self) -> &'static str {
        match self {
            Finger::Open => "Open string",
            Finger::Thumb => "Thumb",
            Finger::Index => "Index",
            Finger::Middle => "Middle",
            Finger::Ring => "Ring",
            Finger::Little => "Little",
        }
    }
}

/// A fade on a beat: its volume swells in, out, or in and out again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    /// From silence up to full.
    In,
    /// From full down to silence.
    Out,
    /// Up and back down.
    Swell,
}

/// A crescendo or decrescendo (a hairpin) a beat is under. The hairpin runs over all the
/// neighbouring beats of the voice with the same mark, across any number of bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hairpin {
    /// Growing louder.
    Crescendo,
    /// Growing softer.
    Decrescendo,
}

impl Hairpin {
    /// The name Guitar Pro stores, and the one shown.
    pub fn name(self) -> &'static str {
        match self {
            Hairpin::Crescendo => "Crescendo",
            Hairpin::Decrescendo => "Decrescendo",
        }
    }

    /// The hairpin called `name` (case-insensitive), if there is one.
    pub fn from_name(name: &str) -> Option<Hairpin> {
        [Hairpin::Crescendo, Hairpin::Decrescendo]
            .into_iter()
            .find(|hairpin| hairpin.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// The wah pedal's position written over a beat: a sign to read, it is not heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wah {
    /// Open (`o`).
    Open,
    /// Closed (`+`).
    Closed,
}

impl Wah {
    /// The name Guitar Pro stores, and the one shown.
    pub fn name(self) -> &'static str {
        match self {
            Wah::Open => "Open",
            Wah::Closed => "Closed",
        }
    }

    /// The position called `name` (case-insensitive), if there is one.
    pub fn from_name(name: &str) -> Option<Wah> {
        [Wah::Open, Wah::Closed]
            .into_iter()
            .find(|wah| wah.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// Most characters a beat's text may have.
pub const MAX_BEAT_TEXT_CHARS: usize = 255;

pub(crate) fn finger_to_gp(finger: Option<Finger>) -> Fingering {
    match finger {
        None => Fingering::Open,
        Some(Finger::Open) => Fingering::OpenString,
        Some(Finger::Thumb) => Fingering::Thumb,
        Some(Finger::Index) => Fingering::Index,
        Some(Finger::Middle) => Fingering::Middle,
        Some(Finger::Ring) => Fingering::Annular,
        Some(Finger::Little) => Fingering::Little,
    }
}

fn finger_from_gp(finger: &Fingering) -> Option<Finger> {
    match finger {
        Fingering::Open | Fingering::Unknown(_) => None,
        Fingering::OpenString => Some(Finger::Open),
        Fingering::Thumb => Some(Finger::Thumb),
        Fingering::Index => Some(Finger::Index),
        Fingering::Middle => Some(Finger::Middle),
        Fingering::Annular => Some(Finger::Ring),
        Fingering::Little => Some(Finger::Little),
    }
}

/// The trill as Guitar Pro stores it, on a note on fret `fret`.
pub(crate) fn trill_to_gp(trill: Trill, fret: i16) -> Result<gscore_gp::TrillEffect, ModelError> {
    let other = match trill.fret {
        Some(other) => i16::from(other),
        None => fret.saturating_add(2),
    };
    let other = i8::try_from(other).map_err(|_| {
        ModelError::Invalid(format!("the trill fret {other} of a note does not fit"))
    })?;
    Ok(gscore_gp::TrillEffect {
        fret: other,
        duration: GpDuration {
            value: trill.speed.note_value(),
            ..GpDuration::default()
        },
    })
}

/// Tremolo picking as Guitar Pro stores it.
pub(crate) fn tremolo_to_gp(speed: TremoloSpeed) -> TremoloPickingEffect {
    TremoloPickingEffect {
        duration: GpDuration {
            value: speed.note_value(),
            ..GpDuration::default()
        },
    }
}

/// The stroke direction as Guitar Pro stores it.
pub(crate) fn direction_from_gp(direction: &BeatStrokeDirection) -> Option<StrokeDirection> {
    match direction {
        BeatStrokeDirection::Up => Some(StrokeDirection::Up),
        BeatStrokeDirection::Down => Some(StrokeDirection::Down),
        BeatStrokeDirection::None => None,
    }
}

/// Sets the beat's fade, clearing the others (a beat has at most one).
pub(crate) fn set_fade(effects: &mut gscore_gp::BeatEffects, fade: Fade, on: bool) {
    if on {
        effects.fade_in = false;
        effects.fade_out = false;
        effects.volume_swell = false;
    }
    match fade {
        Fade::In => effects.fade_in = on,
        Fade::Out => effects.fade_out = on,
        Fade::Swell => effects.volume_swell = on,
    }
}

impl BeatView<'_> {
    /// The rolled chord (arpeggio) on this beat and its direction, if any. A brush stroke
    /// ([`BeatView::brush_stroke`]) is the quicker strum.
    pub fn arpeggio(&self) -> Option<StrokeDirection> {
        direction_from_gp(&self.inner.effect.arpeggio)
    }

    /// True if the beat is dead slapped: a percussive slap on muted strings, written as a
    /// large cross instead of its notes.
    pub fn is_dead_slapped(&self) -> bool {
        self.inner.effect.dead_slapped
    }

    /// True if the chord is played as a rasgueado (a flamenco roll of the fingers).
    pub fn has_rasgueado(&self) -> bool {
        self.inner.effect.has_rasgueado
    }

    /// The beat's fade, if it has one.
    pub fn fade(&self) -> Option<Fade> {
        let effects = &self.inner.effect;
        if effects.fade_in {
            Some(Fade::In)
        } else if effects.fade_out {
            Some(Fade::Out)
        } else if effects.volume_swell {
            Some(Fade::Swell)
        } else {
            None
        }
    }

    /// The crescendo or decrescendo the beat is under, if any.
    pub fn hairpin(&self) -> Option<Hairpin> {
        Hairpin::from_name(self.inner.kept.hairpin.as_deref()?)
    }

    /// The wah pedal's position written over the beat, if any.
    pub fn wah(&self) -> Option<Wah> {
        Wah::from_name(self.inner.kept.wah.as_deref()?)
    }

    /// The text written above the beat (Guitar Pro's beat text); empty if none.
    pub fn text(&self) -> &str {
        &self.inner.text
    }

    /// The lyric syllables on this beat, one per line (GP6/GP7 store lyrics here).
    pub fn lyrics(&self) -> &[String] {
        &self.inner.lyrics
    }
}

impl NoteView<'_> {
    /// The note's trill: the other fret and the speed.
    pub fn trill(&self) -> Option<Trill> {
        let trill = self.inner.effect.trill.as_ref()?;
        Some(Trill {
            fret: u8::try_from(trill.fret).ok(),
            speed: TrillSpeed::from_value(trill.duration.value),
        })
    }

    /// How fast the note is tremolo picked, if it is.
    pub fn tremolo_speed(&self) -> Option<TremoloSpeed> {
        let tremolo = self.inner.effect.tremolo_picking.as_ref()?;
        Some(TremoloSpeed::from_value(tremolo.duration.value))
    }

    /// The finger that plays the note with `hand`, if the score says.
    pub fn finger(&self, hand: Hand) -> Option<Finger> {
        match hand {
            Hand::Left => finger_from_gp(&self.inner.effect.left_hand_finger),
            Hand::Right => finger_from_gp(&self.inner.effect.right_hand_finger),
        }
    }

    /// True if the note is tapped with the fretting hand (no pick).
    pub fn is_left_hand_tapped(&self) -> bool {
        self.inner.effect.left_hand_tapped
    }

    /// True if the note's string number is written (a circled number).
    pub fn shows_string_number(&self) -> bool {
        self.inner.effect.show_string_number
    }
}

/// A chord diagram (a chord shape with its frets) shown at a beat, as Guitar Pro stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordDiagram {
    /// The chord's name ("Gb7/#11").
    pub name: String,
    /// Number of strings the diagram shows.
    pub string_count: u8,
    /// Number of frets the diagram shows.
    pub fret_count: u8,
    /// The first fret the diagram shows (0 and 1: it starts at the nut).
    pub base_fret: u8,
    /// A fret per string, counted from the nut: `(string, fret)`; string 0 is the lowest
    /// string.
    pub frets: Vec<(u8, i8)>,
    /// The finger on a string: `(string, finger)`, for those that have one.
    pub fingers: Vec<(u8, Finger)>,
    /// The fingers are written under the diagram.
    pub show_fingers: bool,
    /// The score shows the name alone, without the grid.
    pub hide_grid: bool,
    /// The score shows the grid alone, without the name.
    pub hide_name: bool,
}

impl ChordDiagram {
    /// The diagram as the file stores it.
    pub(crate) fn from_gp(diagram: &gscore_gp::ChordDiagram) -> Self {
        ChordDiagram {
            name: diagram.name.clone(),
            string_count: diagram.string_count,
            fret_count: diagram.fret_count,
            base_fret: diagram.base_fret,
            frets: diagram.frets.clone(),
            fingers: diagram
                .fingers
                .iter()
                .filter_map(|(string, finger)| Some((*string, finger_from_gp(finger)?)))
                .collect(),
            show_fingers: diagram.show_fingers,
            hide_grid: diagram.hide_grid,
            hide_name: diagram.hide_name,
        }
    }

    /// The diagram as a Guitar Pro file stores it.
    pub(crate) fn to_gp(&self) -> gscore_gp::ChordDiagram {
        gscore_gp::ChordDiagram {
            name: self.name.clone(),
            string_count: self.string_count,
            fret_count: self.fret_count,
            base_fret: self.base_fret,
            frets: self.frets.clone(),
            fingers: self
                .fingers
                .iter()
                .map(|(string, finger)| (*string, finger_to_gp(Some(*finger))))
                .collect(),
            show_fingers: self.show_fingers,
            hide_grid: self.hide_grid,
            hide_name: self.hide_name,
        }
    }

    /// Checks that the diagram is usable: a short name, one to twelve strings and frets
    /// and a fret on every shown string.
    pub fn validate(&self) -> Result<(), ModelError> {
        const MAX_NAME: usize = 64;
        const MAX_STRINGS: u8 = 12;
        const MAX_FRETS: u8 = 12;
        const MAX_FRET: i8 = 24;
        const MAX_BASE_FRET: u8 = 24;
        if self.name.chars().count() > MAX_NAME {
            return Err(ModelError::Invalid(format!(
                "the chord name is longer than {MAX_NAME} characters"
            )));
        }
        if !(1..=MAX_STRINGS).contains(&self.string_count) {
            return Err(ModelError::Invalid(format!(
                "a chord diagram shows 1 to {MAX_STRINGS} strings"
            )));
        }
        if !(1..=MAX_FRETS).contains(&self.fret_count) {
            return Err(ModelError::Invalid(format!(
                "a chord diagram shows 1 to {MAX_FRETS} frets"
            )));
        }
        if self.base_fret > MAX_BASE_FRET {
            return Err(ModelError::Invalid(format!(
                "a chord diagram cannot start above fret {MAX_FRET}"
            )));
        }
        for &(string, fret) in &self.frets {
            if string >= self.string_count || !(-1..=MAX_FRET).contains(&fret) {
                return Err(ModelError::Invalid(
                    "a chord diagram has a fret outside its grid".to_owned(),
                ));
            }
        }
        let known =
            |&(string, finger): &(u8, Finger)| string < self.string_count && finger != Finger::Open;
        if !self.fingers.iter().all(known) {
            return Err(ModelError::Invalid(
                "a chord diagram has a finger outside its grid".to_owned(),
            ));
        }
        Ok(())
    }

    /// The fret of each string from the lowest, 0 open, -1 not played.
    pub fn shape(&self) -> Vec<i8> {
        let own = |string: u8| self.frets.iter().find(|(own, _)| *own == string);
        let strings = 0..self.string_count;
        strings
            .map(|string| own(string).map_or(-1, |(_, fret)| *fret))
            .collect()
    }

    /// The finger on `string` (0 the lowest).
    pub fn finger(&self, string: u8) -> Option<Finger> {
        let mut fingers = self.fingers.iter();
        fingers
            .find(|(own, _)| *own == string)
            .map(|(_, finger)| *finger)
    }

    /// Gives the strings the fingers of `hand`, one for each from the lowest.
    pub fn set_fingers(&mut self, hand: &[Option<Finger>]) {
        let strings = (0..self.string_count).zip(hand);
        self.fingers = strings
            .filter_map(|(string, finger)| Some((string, (*finger)?)))
            .collect();
    }

    /// Where one finger lies over several strings, as [`crate::chord_barres`] finds it.
    pub fn barres(&self) -> Vec<(usize, usize, i8)> {
        let fingers: Vec<_> = (0..self.string_count)
            .map(|string| self.finger(string))
            .collect();
        crate::chord_barres(&self.shape(), &fingers)
    }

    /// The diagram of `shape`: a fret for each string from the lowest, 0 open, -1 not played.
    /// One that goes beyond the first five frets starts at its lowest. It has the fingers a
    /// hand would take, and shows them.
    pub fn of_shape(name: impl Into<String>, shape: &[i8]) -> Self {
        let mut diagram = Self::new(name);
        let first = shape.iter().copied().filter(|fret| *fret > 0).min();
        let highest = shape.iter().copied().max().unwrap_or(0);
        let beyond = i8::try_from(diagram.fret_count).is_ok_and(|shown| highest > shown);
        let first = first.filter(|_| beyond);
        diagram.base_fret = first
            .and_then(|first| u8::try_from(first).ok())
            .unwrap_or(0);
        diagram.string_count = u8::try_from(shape.len()).unwrap_or(u8::MAX);
        diagram.frets = (0..).zip(shape.iter().copied()).collect();
        diagram.set_fingers(&crate::chord_fingers(shape));
        diagram.show_fingers = !diagram.fingers.is_empty();
        diagram
    }

    /// A new six-string diagram with no fingerings yet.
    pub fn new(name: impl Into<String>) -> Self {
        ChordDiagram {
            name: name.into(),
            string_count: 6,
            fret_count: 5,
            base_fret: 0,
            frets: (0..6).map(|string| (string, -1)).collect(),
            fingers: Vec::new(),
            show_fingers: false,
            hide_grid: false,
            hide_name: false,
        }
    }
}
