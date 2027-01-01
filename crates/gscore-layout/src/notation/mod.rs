//! Standard notation on a five-line staff above the tab, as Guitar Pro shows it: the same
//! columns as the tab, so a note and its fret number line up.
//!
//! This module turns a column's beats into a [`NotationItem`] per voice (a chord or a rest)
//! and decides accidentals per measure; [`draw`] paints a measure's items (noteheads, ledger
//! lines, stems, flags, beams, dots, rests, ties, tuplet numbers). All voices are written:
//! when two share the staff the first points its stems up and the others down, and a voice
//! whose notehead would sit on the first voice's position moves right. Grace notes are small
//! heads with a slash before their main note. The notes' articulations sit by the heads
//! ([`marks`]): accents and staccato opposite the stem, ghost notes in parentheses, natural
//! harmonics as diamonds, tremolo picking as strokes through the stem, slurs for hammer-ons
//! and legato, lines for slides, and an arrow before a brushed chord. Drum tracks get a
//! percussion staff instead: each drum sound has its own place and notehead ([`drums`]) and
//! stems point up.

mod beams;
mod draw;
mod drums;
mod marks;
mod pitch;
mod rhythm;
mod tuplets;

use gscore_model::BeamJoin;
use std::collections::HashMap;

use gscore_model::{
    AccentKind, BeatKind, BeatView, Hand, HarmonicKind, InstrumentKind, NoteKind, SlideKind,
    StrokeDirection, TrackView, TremoloSpeed,
};

pub(crate) use beams::BeatSpot;
pub(crate) use draw::{
    BeamPlan, KEY_GAPS, KeySigLayout, SLASH_HALF, SLASH_PREFIX, TIE_REACH, clef_change_width,
    clef_reach, draw_clef_change, draw_measure, draw_rhythm_slash, draw_round_slur,
    draw_staff_start, draw_tab_staff_start, draw_tie_curve, key_start_width, ledger_positions,
    paren_room, prefix_width, string_number_spots, tab_prefix_width, y_of,
};
pub(crate) use marks::{
    ACCENT_BELOW_STAFF, BEND_LINE_REACH, BarlineEnd, HAMMER_LETTER_REACH, HAMMER_REACH,
    HAMMER_SLUR_REACH, draw_arrow, draw_barline_link, draw_bend_over_barline, ornaments_reach,
};
pub(crate) use pitch::{Alter, Clef};
pub(crate) use rhythm::{draw_tab_rhythm, rhythm_depth};
pub(crate) use tuplets::{
    BRACKET_FLOOR, BRACKET_OVERHANG, BRACKET_REACH, tuplet_groups, written_length,
};

use crate::Context;
use crate::error::LayoutError;
use crate::glyph::Glyph;
use crate::staff::Staff;

/// Lines of a notation staff.
pub(crate) const LINES: usize = 5;
/// Distance between the notation staff's lines: one staff space, by definition.
pub(crate) const LINE_SPACING: f32 = 1.0;
/// Staff position of the middle line (B4 in treble).
pub(crate) const MIDDLE: i32 = 4;
/// Space between an accidental and its notehead.
const ACCIDENTAL_GAP: f32 = 0.25;
/// Fingering signs left of a notehead: their size and the gap to the head.
pub(crate) const FINGER_SIZE: f32 = 0.9;
const FINGER_GAP: f32 = 0.12;
/// Space between a notehead and its first dot, and between dots.
pub(crate) const DOT_GAP: f32 = 0.3;
/// How many staff positions apart two accidentals must be to stand in one column (a
/// sixth: a sharp or flat is about three spaces tall).
const ACCIDENTAL_CLEARANCE: u32 = 6;

/// The notation staff's geometry.
pub(crate) fn staff() -> Staff {
    Staff::new(LINES, LINE_SPACING)
}

/// The layout clef for a model clef.
pub(crate) fn clef_of(clef: gscore_model::Clef) -> Clef {
    match clef {
        gscore_model::Clef::Treble => Clef::Treble,
        gscore_model::Clef::Bass => Clef::Bass,
        gscore_model::Clef::Alto => Clef::Alto,
        gscore_model::Clef::Tenor => Clef::Tenor,
    }
}

/// Notation settings of a track: its clef, how far its notes are written above where they
/// sound, and where its pitches come from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Notation<'a> {
    pub(crate) clef: Clef,
    /// How far the notes are written above their pitch, in semitones: 12 for a guitar or a
    /// bass, 2 for a B flat trumpet unless the score is in concert tone.
    pub(crate) shift: i32,
    /// The song's key in the bar laid out; the staff's own can be another (see
    /// [`TrackView::shown_key`]).
    pub(crate) song_key: i8,
    pub(crate) track: TrackView<'a>,
}

impl<'a> Notation<'a> {
    /// Notation for `track`: a percussion staff for drum kits, else a pitched staff, or
    /// `None` if the track has no tuning to work out pitches from (voice and keyboard
    /// tracks without strings).
    pub(crate) fn for_track(track: TrackView<'a>) -> Result<Option<Self>, LayoutError> {
        if track.is_percussion() {
            return Ok(Some(Notation {
                clef: Clef::Percussion,
                shift: 0,
                song_key: 0,
                track,
            }));
        }
        // Voices and keyboards too: their notes are written on Guitar Pro's stand-in
        // strings, which give their pitches.
        let Some(tuning) = track.note_tuning()? else {
            return Ok(None);
        };
        let lowest = tuning.iter().map(|s| s.pitch.get()).min().unwrap_or(40);
        Ok(Some(Notation {
            clef: Clef::for_lowest_string(lowest),
            shift: track.staff_shift(),
            song_key: 0,
            track,
        }))
    }
}

impl Notation<'_> {
    /// The settings for a beat under `octave`, whose notes are written that much lower or
    /// higher.
    pub(crate) fn under(self, octave: Option<gscore_model::OctaveSign>) -> Self {
        Notation {
            shift: self.track.staff_shift_under(octave),
            ..self
        }
    }
}

/// What the notation staff shows in one column.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NotationItem {
    /// Notes played together.
    Chord(Chord),
    /// A rest.
    Rest {
        /// The rest glyph.
        glyph: Glyph,
        /// Augmentation dots.
        dots: u8,
        /// The tuplet the rest belongs to, if any.
        tuplet: Option<Tuplet>,
        /// On the slash staff's one line: a whole rest hangs from it and a half rest sits
        /// on it (on five lines they take the lines around the middle).
        on_line: bool,
        /// How far it stands above its usual place, in staff positions, out of the way of
        /// another voice (below it when negative).
        shift: i32,
    },
}

/// A tuplet: `enters` notes in the time of `times`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tuplet {
    /// How many notes the group has.
    pub(crate) enters: u8,
    /// How many of the normal notes they take the time of.
    pub(crate) times: u8,
}

/// Notes of one beat, written on one stem.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Chord {
    /// Noteheads from the lowest to the highest.
    pub(crate) heads: Vec<Head>,
    /// Note value: 1 whole, 2 half, 4 quarter, ...
    pub(crate) value: u16,
    /// Augmentation dots.
    pub(crate) dots: u8,
    /// The tuplet this chord belongs to, if any.
    pub(crate) tuplet: Option<Tuplet>,
    /// A fixed stem direction (up for drums); `None` decides by the noteheads.
    pub(crate) stem_up: Option<bool>,
    /// The user chose the stem direction.
    pub(crate) stem_set: bool,
    /// How the user set its beam to go on to the next chord.
    pub(crate) join: BeamJoin,
    /// Slash notation: draw rhythm slashes instead of pitched noteheads.
    pub(crate) slash: bool,
    /// Articulations and beat effects written by the chord.
    pub(crate) marks: ChordMarks,
}

/// What a chord shows besides its heads.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ChordMarks {
    /// The strongest accent of its notes.
    pub(crate) accent: Option<AccentKind>,
    /// A staccato dot (any note staccato).
    pub(crate) staccato: bool,
    /// Tremolo picking (the fastest note's speed): strokes through the stem.
    pub(crate) tremolo: Option<TremoloSpeed>,
    /// A trill: `tr` above the chord.
    pub(crate) trill: bool,
    /// A mordent or turn above the chord.
    pub(crate) ornament: Option<gscore_model::Ornament>,
    /// A left-hand tap: a circled T above the chord.
    pub(crate) tap: bool,
    /// A brush stroke: an arrow before the chord.
    pub(crate) brush: Option<StrokeDirection>,
    /// A rolled chord: a wavy arrow before the chord.
    pub(crate) arpeggio: Option<StrokeDirection>,
    /// The beat starts or continues a beat-level legato slur.
    pub(crate) legato_origin: bool,
    pub(crate) legato_destination: bool,
}

/// One notehead.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Head {
    /// Staff position: 0 bottom line, 1 first space, ... (negative below the staff).
    pub(crate) position: i32,
    /// Diatonic step and alteration, for accidentals.
    step: i32,
    alter: Alter,
    /// The accidental shown before the head, if any (decided per measure).
    pub(crate) accidental: Option<Glyph>,
    /// Continues a tied note: no accidental, a tie curve from the previous chord.
    pub(crate) tied: bool,
    /// A dead note: cross notehead.
    pub(crate) dead: bool,
    /// A notehead other than the note value's (drum sounds).
    pub(crate) glyph: Option<Glyph>,
    /// The string the note is played on: slurs and slides join heads on one string.
    pub(crate) string: Option<u8>,
    /// A ghost note: the head in parentheses.
    pub(crate) ghost: bool,
    /// A natural harmonic: a diamond head, filled for a quarter and shorter.
    pub(crate) harmonic: bool,
    /// A pinch or semi-harmonic: a triangle head, filled likewise.
    pub(crate) pinched: bool,
    /// Not a note but where the string is touched for a harmonic above a fretted note: an
    /// open diamond, whatever the note's value.
    pub(crate) touch: bool,
    /// A hammer-on or pull-off to the next note on the string.
    pub(crate) hammer: bool,
    /// The note's slides.
    pub(crate) slides: Vec<SlideKind>,
    /// Left-hand and right-hand fingering signs, written left of the head.
    pub(crate) finger_left: Option<&'static str>,
    pub(crate) finger_right: Option<&'static str>,
    /// The string number, written as a circled digit, if the score asks for it.
    pub(crate) string_number: Option<u8>,
    /// The note starts a pick slide along the string.
    pub(crate) pick_slide: bool,
    /// The color behind the note.
    pub(crate) highlight: Option<gscore_model::Highlight>,
    /// The note's bend, written as Guitar Pro writes it (see `marks::draw_bends`).
    pub(crate) bend: Option<HeadBend>,
    /// A tied note that starts bent (a bend held into it): written at the bent pitch, in
    /// parentheses, as Guitar Pro writes it.
    pub(crate) bent_tie: bool,
    /// A struck note that starts bent (a pre-bend): written like a bent tied note, at the
    /// bent pitch in parentheses, its line down to where it is let.
    pub(crate) prebent: bool,
    /// The MIDI pitch it sounds at (0 when unknown): whether a slur's step goes up (a
    /// hammer-on) or down (a pull-off).
    pub(crate) pitch: u8,
}

/// A bend on the notation staff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeadBend {
    /// The staff position of the bent pitch (the bend's highest point).
    pub(crate) peak: i32,
    /// The staff position of the note's own (unbent) pitch.
    pub(crate) own: i32,
    /// The staff position of the pitch the bend ends at.
    pub(crate) end: i32,
    /// The pitches (MIDI) of its highest point and its end.
    pub(crate) peak_pitch: u8,
    pub(crate) end_pitch: u8,
    /// The accidental a small note at its highest point, or at its end, needs: one on the
    /// place of the pitch the bend starts at but altered otherwise (D bent to D sharp).
    pub(crate) peak_accidental: Option<Glyph>,
    pub(crate) end_accidental: Option<Glyph>,
    /// The alteration of the pitch it ends at.
    pub(crate) end_alter: Alter,
    /// The note starts at its own pitch (a bend up), else bent (a release or a held bend).
    pub(crate) from_own: bool,
    /// The note ends at its own pitch (a release, or a bend released within the note).
    pub(crate) ends_own: bool,
}

impl Head {
    /// Whether it is written where it sounds when it starts, bent, in parentheses: a bent
    /// tied note or a pre-bent struck note.
    pub(crate) fn written_bent(&self) -> bool {
        self.bent_tie || self.prebent
    }

    /// A head on the middle line with nothing else set, to fill in.
    fn plain() -> Self {
        Head {
            position: MIDDLE,
            step: 0,
            alter: Alter::Natural,
            accidental: None,
            tied: false,
            dead: false,
            glyph: None,
            string: None,
            ghost: false,
            harmonic: false,
            pinched: false,
            touch: false,
            hammer: false,
            slides: Vec::new(),
            finger_left: None,
            finger_right: None,
            string_number: None,
            pick_slide: false,
            highlight: None,
            bend: None,
            bent_tie: false,
            prebent: false,
            pitch: 0,
        }
    }
}

impl Chord {
    /// The notehead glyph for this chord's value.
    pub(crate) fn head_glyph(&self, head: &Head) -> Glyph {
        if let Some(glyph) = head.glyph {
            return glyph;
        }
        if head.dead {
            return Glyph::NoteheadX;
        }
        if head.pinched {
            return if self.value <= 2 {
                Glyph::NoteheadTriangleOpen
            } else {
                Glyph::NoteheadTriangle
            };
        }
        if head.touch || head.harmonic && self.value <= 2 {
            return Glyph::NoteheadHarmonic;
        }
        if head.harmonic {
            return Glyph::NoteheadDiamond;
        }
        match self.value {
            1 => Glyph::NoteheadWhole,
            2 => Glyph::NoteheadHalf,
            _ => Glyph::NoteheadBlack,
        }
    }

    /// How many beams or flag strokes the value needs (0 for quarters and longer).
    pub(crate) fn beams(&self) -> u8 {
        match self.value {
            8 => 1,
            16 => 2,
            32 => 3,
            64 => 4,
            128 => 5,
            _ => 0,
        }
    }

    /// Which heads move beside the stem (by one head's width): in a second, the upper one
    /// with an up-stem (to the right), the lower one with a down-stem (to the left). Two
    /// heads on one place (drum sounds with their own heads) stand apart the same way.
    pub(crate) fn shifted(&self, up: bool) -> Vec<bool> {
        let mut shifted = vec![false; self.heads.len()];
        let order: Vec<usize> = if up {
            (0..self.heads.len()).collect()
        } else {
            (0..self.heads.len()).rev().collect()
        };
        for pair in order.windows(2) {
            if let [a, b] = pair
                && let (Some(ha), Some(hb)) = (self.heads.get(*a), self.heads.get(*b))
                && ha.position.abs_diff(hb.position) <= 1
                && !shifted.get(*a).copied().unwrap_or(false)
                && let Some(flag) = shifted.get_mut(*b)
            {
                *flag = true;
            }
        }
        shifted
    }

    /// How far a head moves beside the stem in a second (see [`Chord::shifted`]): a head's
    /// width, and the room of two parentheses when the chord has heads in parentheses, so
    /// the moved head's never meet its neighbour's.
    pub(crate) fn second_shift(&self, head_width: f32, font: &crate::metrics::MusicFont) -> f32 {
        if self.heads.iter().any(|h| h.ghost || h.written_bent()) {
            head_width + 2.0 * paren_room(font)
        } else {
            head_width
        }
    }

    /// How much farther left than usual the accidentals stand: a tremolo's strokes across a
    /// down-stem reach out left of the heads.
    pub(crate) fn tremolo_room(&self, up: bool) -> f32 {
        let signs = self.heads.iter().any(|head| head.accidental.is_some());
        if self.marks.tremolo.is_some() && !up && signs {
            0.45
        } else {
            0.0
        }
    }

    /// How far a head moved beside the stem reaches past the column's heads on the left
    /// (a second with a down-stem) and on the right (with an up-stem); `up` is the stem's
    /// direction as drawn.
    pub(crate) fn second_reach(&self, head_width: f32, up: bool) -> (f32, f32) {
        if !self.shifted(up).contains(&true) {
            (0.0, 0.0)
        } else if up {
            (0.0, head_width)
        } else {
            (head_width, 0.0)
        }
    }

    /// The staff positions of the chord's augmentation dots, one per space: a note in a
    /// space has its dot there; a note on a line has its dot in the space above, or below
    /// when the space above already has one (a second: the upper note's). Two notes never
    /// share a dot, so a dense chord's dots do not run together.
    pub(crate) fn dot_positions(&self) -> Vec<i32> {
        let on_line = |position: i32| position.rem_euclid(2) == 0;
        let mut dots: Vec<i32> = self
            .heads
            .iter()
            .map(|head| head.position)
            .filter(|&position| !on_line(position))
            .collect();
        // Lines from the top down, so a note's dot goes below only when the note above it
        // took the space.
        let mut lines: Vec<i32> = self
            .heads
            .iter()
            .map(|head| head.position)
            .filter(|&position| on_line(position))
            .collect();
        lines.sort_unstable_by(|a, b| b.cmp(a));
        for line in lines {
            let above = line.saturating_add(1);
            let below = line.saturating_sub(1);
            if !dots.contains(&above) {
                dots.push(above);
            } else if !dots.contains(&below) {
                dots.push(below);
            }
        }
        dots.sort_unstable();
        dots.dedup();
        dots
    }

    /// Where the accidentals go: for each head, how far left of the chord's left edge (its
    /// leftmost head, with parentheses) its accidental's right side is, and the room all
    /// of them take. Accidentals closer than a sixth to one above stand in a further
    /// column, so none runs into another or into a head.
    pub(crate) fn accidental_columns(
        &self,
        font: &crate::metrics::MusicFont,
    ) -> (Vec<Option<f32>>, f32) {
        // Top to bottom: each accidental into the first column with room at its height.
        let mut order: Vec<usize> = (0..self.heads.len())
            .filter(|&index| {
                self.heads
                    .get(index)
                    .is_some_and(|h| h.accidental.is_some())
            })
            .collect();
        order.sort_by_key(|&index| {
            std::cmp::Reverse(self.heads.get(index).map_or(0, |h| h.position))
        });
        let mut columns: Vec<Vec<usize>> = Vec::new();
        let mut column_of = vec![None; self.heads.len()];
        for index in order {
            let Some(position) = self.heads.get(index).map(|h| h.position) else {
                continue;
            };
            let free = |column: &Vec<usize>| {
                column.iter().all(|&other| {
                    self.heads
                        .get(other)
                        .is_none_or(|h| h.position.abs_diff(position) >= ACCIDENTAL_CLEARANCE)
                })
            };
            let at = match columns.iter().position(free) {
                Some(at) => at,
                None => {
                    columns.push(Vec::new());
                    columns.len().saturating_sub(1)
                }
            };
            if let Some(column) = columns.get_mut(at) {
                column.push(index);
            }
            if let Some(slot) = column_of.get_mut(index) {
                *slot = Some(at);
            }
        }
        let widths: Vec<f32> = columns
            .iter()
            .map(|column| {
                column
                    .iter()
                    .filter_map(|&index| self.heads.get(index)?.accidental)
                    .map(|glyph| font.advance(glyph))
                    .fold(0.0, f32::max)
            })
            .collect();
        // Column `n`'s right side, measured leftwards from the chord's left edge.
        let mut rights = Vec::with_capacity(widths.len());
        let mut reach = 0.0;
        for width in &widths {
            rights.push(reach + ACCIDENTAL_GAP);
            reach += ACCIDENTAL_GAP + width;
        }
        let offsets = column_of
            .iter()
            .map(|column| column.and_then(|at| rights.get(at).copied()))
            .collect();
        (offsets, reach)
    }

    /// The stem's direction: the fixed one, or the one the noteheads choose (a chord above
    /// the middle line points down).
    pub(crate) fn stem_up(&self) -> bool {
        self.stem_up.unwrap_or_else(|| {
            let (sum, count) = self
                .heads
                .iter()
                .fold((0.0_f32, 0.0_f32), |(sum, count), head| {
                    (sum + head.position as f32, count + 1.0)
                });
            let mean = if count > 0.0 {
                sum / count
            } else {
                MIDDLE as f32
            };
            mean < MIDDLE as f32
        })
    }
}

/// The notation items of a column: one per voice that has a beat starting here, in voice
/// order. `beats` are `(voice, beat)` pairs; `held` is how far each tied note is bent at
/// its start (by voice and string).
pub(crate) fn column_items(
    beats: &[(usize, BeatView<'_>)],
    held: &crate::measure::HeldStarts,
    notation: &Notation<'_>,
    key: i8,
) -> Result<Vec<Option<NotationItem>>, LayoutError> {
    let voices = beats
        .iter()
        .map(|(voice, _)| voice.saturating_add(1))
        .max()
        .unwrap_or(0);
    let mut items: Vec<Option<NotationItem>> = vec![None; voices];
    for &(voice, beat) in beats {
        let item = beat_item(voice, beat, held, notation, key)?;
        if let Some(slot) = items.get_mut(voice) {
            *slot = item;
        }
    }
    clear_rests(&mut items);
    Ok(items)
}

/// The staff positions a rest's sign covers at its usual place, lowest and highest.
pub(crate) fn rest_span(glyph: Glyph) -> (i32, i32) {
    let half = match glyph {
        Glyph::RestWhole => return (MIDDLE + 1, MIDDLE + 2),
        Glyph::RestHalf => return (MIDDLE, MIDDLE + 1),
        Glyph::Rest8th => 2,
        Glyph::RestQuarter | Glyph::Rest16th => 3,
        Glyph::Rest32nd => 4,
        _ => 5,
    };
    (MIDDLE.saturating_sub(half), MIDDLE.saturating_add(half))
}

/// Moves the rests of a column out of the way of the other voices' notes and rests: the
/// first voice's up, another's down. The same rest in two voices stays one sign.
fn clear_rests(items: &mut [Option<NotationItem>]) {
    const STEM: i32 = 7;
    let mut taken: Vec<(i32, i32)> = items
        .iter()
        .flatten()
        .filter_map(|item| match item {
            NotationItem::Chord(chord) => {
                let (low, high) = (chord.heads.first()?.position, chord.heads.last()?.position);
                let (down, up) = match (chord.value >= 2, chord.stem_up()) {
                    (false, _) => (1, 1),
                    (true, true) => (1, STEM),
                    (true, false) => (STEM, 1),
                };
                let (mut low, mut high) = (low.saturating_sub(down), high.saturating_add(up));
                // On the heads' side: a staccato dot right beside them, an accent outside
                // the staff behind it (see `marks::draw_articulations`).
                let below = chord.value >= 2 && chord.stem_up();
                if chord.marks.accent.is_none() && chord.marks.staccato {
                    if below {
                        low = low.saturating_sub(2);
                    } else {
                        high = high.saturating_add(2);
                    }
                }
                if chord.marks.accent.is_some() {
                    let room = if chord.marks.staccato { 6 } else { 4 };
                    if below {
                        low = low.min(0).saturating_sub(room);
                    } else {
                        high = high.max(8).saturating_add(room);
                    }
                }
                Some((low, high))
            }
            NotationItem::Rest { .. } => None,
        })
        .collect();
    let mut signs: Vec<(Glyph, u8)> = Vec::new();
    for (voice, item) in items.iter_mut().enumerate() {
        let Some(NotationItem::Rest {
            glyph, dots, shift, ..
        }) = item
        else {
            continue;
        };
        if signs.contains(&(*glyph, *dots)) {
            continue;
        }
        signs.push((*glyph, *dots));
        let (low, high) = rest_span(*glyph);
        // By whole spaces, so that it keeps its place between the lines.
        let step = if voice == 0 { 2 } else { -2 };
        let covers = |shift: i32| {
            let (low, high) = (low.saturating_add(shift), high.saturating_add(shift));
            taken.iter().any(|&(from, to)| low <= to && from <= high)
        };
        while covers(*shift) && shift.abs() < 40 {
            *shift = shift.saturating_add(step);
        }
        taken.push((low.saturating_add(*shift), high.saturating_add(*shift)));
    }
}

/// The slash-notation items of one column: one rhythm slash per voice on the middle line,
/// or that voice's rest. Slash notation shows the rhythm, not the pitches.
pub(crate) fn slash_column_items(
    beats: &[(usize, BeatView<'_>)],
) -> Result<Vec<Option<NotationItem>>, LayoutError> {
    let voices = beats
        .iter()
        .map(|(voice, _)| voice.saturating_add(1))
        .max()
        .unwrap_or(0);
    let mut items: Vec<Option<NotationItem>> = vec![None; voices];
    for &(voice, beat) in beats {
        if beat.is_dead_slapped() {
            continue;
        }
        let value = beat.note_value()?;
        let tuplet = value
            .tuplet()
            .map(|(enters, times)| Tuplet { enters, times });
        let item = match beat.kind() {
            BeatKind::Rest => Glyph::rest(value.value()).map(|glyph| NotationItem::Rest {
                glyph,
                dots: value.dots(),
                tuplet,
                on_line: true,
                shift: 0,
            }),
            BeatKind::Empty => None,
            BeatKind::Normal => Some(NotationItem::Chord(Chord {
                heads: vec![Head {
                    position: MIDDLE,
                    // The rhythm slash carries the tie too: any tied note in the beat ties
                    // the slash to the one before it.
                    tied: beat.notes().any(|note| note.kind() == NoteKind::Tie),
                    ..Head::plain()
                }],
                value: value.value(),
                dots: value.dots(),
                tuplet,
                // Above the slash for the first voice, as Guitar Pro writes it; below it
                // for the others.
                stem_up: Some(voice == 0),
                stem_set: false,
                join: beat.beam_join(),
                slash: true,
                marks: ChordMarks::default(),
            })),
        };
        if let Some(slot) = items.get_mut(voice) {
            *slot = item;
        }
    }
    // On the one line, another voice's rest would stand on the first one's sign.
    for voice in 1..items.len() {
        let (before, rest) = items.split_at_mut(voice);
        if let Some(item) = rest.first_mut()
            && matches!(item, Some(NotationItem::Rest { .. }))
            && before.iter().any(Option::is_some)
        {
            *item = None;
        }
    }
    Ok(items)
}

/// The notation item of one voice's beat, if that voice has a beat starting here.
fn beat_item(
    voice: usize,
    beat: BeatView<'_>,
    held: &crate::measure::HeldStarts,
    notation: &Notation<'_>,
    key: i8,
) -> Result<Option<NotationItem>, LayoutError> {
    let notation = &notation.under(beat.octave());
    // A dead slapped beat writes a large cross across the staff instead of a rest or its
    // notes, whether the file calls the empty beat a rest or a normal beat.
    if beat.is_dead_slapped() {
        return Ok(None);
    }
    let value = beat.note_value()?;
    let tuplet = value
        .tuplet()
        .map(|(enters, times)| Tuplet { enters, times });
    match beat.kind() {
        BeatKind::Rest => Ok(Glyph::rest(value.value()).map(|glyph| NotationItem::Rest {
            glyph,
            dots: value.dots(),
            tuplet,
            on_line: false,
            shift: 0,
        })),
        BeatKind::Empty => Ok(None),
        BeatKind::Normal => {
            let mut heads: Vec<Head> = Vec::new();
            let mut touches: Vec<Head> = Vec::new();
            let mut marks = ChordMarks {
                brush: beat.brush_stroke(),
                arpeggio: beat.arpeggio(),
                legato_origin: beat.legato().is_some_and(|l| l.origin),
                legato_destination: beat.legato().is_some_and(|l| l.destination),
                ..ChordMarks::default()
            };
            for note in beat.notes() {
                let kind = note.kind();
                if !matches!(kind, NoteKind::Normal | NoteKind::Tie | NoteKind::Dead) {
                    continue;
                }
                // Unreadable notes are listed as issues by the model; leave them out here.
                let Ok(pitch) = notation.track.notated_pitch(&note) else {
                    continue;
                };
                let tie = kind == NoteKind::Tie;
                if !tie {
                    marks.accent = match (marks.accent, note.accent()) {
                        (Some(AccentKind::Heavy), _) | (_, Some(AccentKind::Heavy)) => {
                            Some(AccentKind::Heavy)
                        }
                        (accent, None) => accent,
                        (_, accent) => accent,
                    };
                    marks.staccato |= note.is_staccato();
                    marks.trill |= note.trill().is_some();
                    marks.ornament = marks.ornament.or(note.ornament());
                    marks.tap |= note.is_left_hand_tapped();
                    if let Some(speed) = note.tremolo_speed() {
                        marks.tremolo = Some(
                            marks
                                .tremolo
                                .map_or(speed, |current| max_speed(current, speed)),
                        );
                    }
                }
                let string = note.string().ok().map(|s| s.get());
                let pitched = notation.clef != Clef::Percussion;
                let link = |mut head: Head| {
                    head.string = string;
                    head.ghost = note.is_ghost();
                    let harmonic = note.harmonic().map(|own| own.kind).filter(|_| pitched);
                    head.harmonic = harmonic == Some(HarmonicKind::Natural);
                    head.pinched = harmonic.is_some_and(HarmonicKind::is_pinched);
                    head.hammer = pitched && note.is_hammer();
                    head.slides = if pitched {
                        note.slides().collect()
                    } else {
                        Vec::new()
                    };
                    if pitched {
                        let kind = notation.track.instrument_kind();
                        let signed = |hand| note.finger(hand).map(|own| own.sign_on(kind, hand));
                        head.finger_left = signed(Hand::Left);
                        head.finger_right = signed(Hand::Right);
                        // A harmonic says by itself on which string it is played.
                        let harmonic =
                            !tie && kind == InstrumentKind::Strings && note.harmonic().is_some();
                        let numbered = note.shows_string_number() || harmonic;
                        head.string_number = string.filter(|_| numbered);
                        head.pick_slide = note.slides().any(|slide| {
                            matches!(slide, SlideKind::PickSlideDown | SlideKind::PickSlideUp)
                        });
                    }
                    head
                };
                let head = if notation.clef == Clef::Percussion {
                    // A drum's "pitch" is the sound; it has a place, never an accidental.
                    let drum = gscore_model::drum_note(pitch.get());
                    Head {
                        position: drum.position,
                        step: drum.position,
                        alter: Alter::Natural,
                        accidental: None,
                        tied: kind == NoteKind::Tie,
                        dead: false,
                        glyph: drums::head_glyph(drum.head),
                        ..Head::plain()
                    }
                } else {
                    // The file, or the user, can have it on another line than the key.
                    let chosen = notation
                        .track
                        .spelling(&note, notation.song_key)
                        .filter(|spelling| spelling.chosen)
                        .and_then(|spelling| {
                            let alter = spelling.accidental.into();
                            let up = notation.shift;
                            notation.clef.place_with(pitch.get(), alter, up)
                        });
                    let (spelled, position) = chosen
                        .unwrap_or_else(|| notation.clef.place(pitch.get(), key, notation.shift));
                    Head {
                        position,
                        step: spelled.step,
                        alter: spelled.alter,
                        accidental: None,
                        tied: kind == NoteKind::Tie,
                        dead: kind == NoteKind::Dead,
                        ..Head::plain()
                    }
                };
                let mut head = link(head);
                head.pitch = pitch.get();
                head.highlight = note.highlight();
                // A tied note holds the note it is tied to, whatever fret the file gives it.
                let held = string
                    .and_then(|string| held.get(&(voice, string)))
                    .copied()
                    .unwrap_or_default();
                let pitch = match (tie, held.fret, note.fret()) {
                    (true, Some(origin), Ok(own)) if origin != own.get() => {
                        let moved = i32::from(pitch.get())
                            .saturating_add(i32::from(origin))
                            .saturating_sub(i32::from(own.get()));
                        match u8::try_from(moved)
                            .ok()
                            .and_then(|p| gscore_model::Pitch::new(p).ok())
                        {
                            Some(moved) => {
                                if pitched {
                                    let (spelled, position) =
                                        notation.clef.place(moved.get(), key, notation.shift);
                                    head.position = position;
                                    head.step = spelled.step;
                                    head.alter = spelled.alter;
                                    head.pitch = moved.get();
                                }
                                moved
                            }
                            None => pitch,
                        }
                    }
                    _ => pitch,
                };
                if pitched && let Some((bend, start)) = head_bend(&note, pitch.get(), notation, key)
                {
                    head.bend = Some(bend);
                    // A bend held into a tied note, or a pre-bend: the note is written where
                    // it sounds.
                    if !bend.from_own {
                        bend_tie(&mut head, start, notation, key);
                        if !tie {
                            head.bent_tie = false;
                            head.prebent = true;
                        }
                    }
                } else if pitched
                    && tie
                    && note.bend_shape().is_none()
                    && held.value != 0
                    && let Some(start) = bent_pitch(pitch.get(), held.value)
                {
                    // A tied note that holds the pitch a bend before it reached: written
                    // where it sounds, in parentheses, as one with a bend of its own.
                    bend_tie(&mut head, start, notation, key);
                }
                // Two sounds on one place share a head only when they look the same.
                if heads.iter().any(|h| {
                    h.position == head.position
                        && h.glyph == head.glyph
                        && h.harmonic == head.harmonic
                        && h.pinched == head.pinched
                }) {
                    continue;
                }
                heads.push(head);
                // The touch goes with the stroke: a tied note is only held.
                if pitched
                    && !tie
                    && let Some(touched) = notation.track.touched_pitch(&note)
                {
                    let (spelled, position) =
                        notation.clef.place(touched.get(), key, notation.shift);
                    touches.push(Head {
                        position,
                        step: spelled.step,
                        alter: spelled.alter,
                        touch: true,
                        pitch: touched.get(),
                        ..Head::plain()
                    });
                }
            }
            if heads.is_empty() {
                return Ok(None);
            }
            touches.dedup_by_key(|touch| touch.position);
            // Two heads on one place stand either side of the stem; there is no room for a
            // touch point there with a third next to them (the tab has its fret).
            touches.retain(|touch| {
                let near = |reach: u32| {
                    let heads = heads.iter();
                    heads.filter(move |h| h.position.abs_diff(touch.position) <= reach)
                };
                near(0).next().is_none() || near(1).count() == 1
            });
            heads.append(&mut touches);
            if beat.is_slashed() {
                // One slash on the middle line stands for the notes.
                heads = vec![Head {
                    position: MIDDLE,
                    tied: heads.iter().any(|head| head.tied),
                    ..Head::plain()
                }];
            }
            heads.sort_by_key(|h| h.position);
            Ok(Some(NotationItem::Chord(Chord {
                heads,
                value: value.value(),
                dots: value.dots(),
                tuplet,
                // A second (or further) voice points its stems down, as engravers do.
                stem_up: if let Some(up) = beat.user_stem_up() {
                    Some(up)
                } else if notation.clef == Clef::Percussion {
                    Some(true)
                } else if voice > 0 {
                    Some(false)
                } else {
                    None
                },
                stem_set: beat.user_stem_up().is_some(),
                join: beat.beam_join(),
                slash: beat.is_slashed(),
                marks,
            })))
        }
    }
}

/// Decides the accidentals of a measure's items, in time order: an accidental is shown when
/// a note differs from the key signature's alteration of the same step, or from what that
/// step was earlier in this measure. Tied notes keep the earlier accidental silently.
pub(crate) fn assign_accidentals<'i>(items: impl Iterator<Item = &'i mut NotationItem>, key: i8) {
    let alters = pitch::key_alters(key);
    // The alteration each step (octave and letter) last had in this measure.
    let mut alter_now: HashMap<i32, Alter> = HashMap::new();
    for item in items {
        let NotationItem::Chord(chord) = item else {
            continue;
        };
        // A slash has no pitch.
        if chord.slash {
            continue;
        }
        for head in &mut chord.heads {
            let letter = usize::try_from(head.step.rem_euclid(7)).unwrap_or(0);
            let key_alter = alters.get(letter).copied().unwrap_or(Alter::Natural);
            let current = alter_now.get(&head.step).copied().unwrap_or(key_alter);
            // A tied note written bent stands on its own pitch: it shows its accidental.
            if (!head.tied || head.written_bent()) && head.alter != current {
                head.accidental = Some(head.alter.glyph());
            }
            alter_now.insert(head.step, head.alter);
            // A bend's small note with an accidental changes its step on from there (A
            // sharp let down to A natural: the next A sharp needs its sharp again).
            if let Some(bend) = head.bend
                && bend.end_accidental.is_some()
            {
                let step = head
                    .step
                    .saturating_add(bend.end.saturating_sub(head.position));
                alter_now.insert(step, bend.end_alter);
            }
        }
    }
}

/// Which columns' chords are beamed (see [`beams::beam_runs`]), from each column's item
/// and where it starts. Beamed chords need no room for a flag.
pub(crate) fn beamed_columns<'i>(
    columns: impl Iterator<Item = (Option<&'i NotationItem>, BeatSpot)>,
) -> Vec<bool> {
    // A column where the voice has no beat (its note still sounds) is left out, as the
    // drawing leaves it out.
    let columns: Vec<(Option<&NotationItem>, BeatSpot)> = columns.collect();
    let (indices, items): (Vec<usize>, Vec<(&NotationItem, BeatSpot)>) = columns
        .iter()
        .enumerate()
        .filter_map(|(index, (item, spot))| Some((index, ((*item)?, *spot))))
        .unzip();
    let mut beamed = vec![false; columns.len()];
    for run in beams::beam_runs(&items) {
        for at in run {
            if let Some(slot) = indices.get(at).and_then(|&index| beamed.get_mut(index)) {
                *slot = true;
            }
        }
    }
    beamed
}

/// Writes a tied note that starts bent at the pitch it sounds (`start`), in parentheses.
fn bend_tie(head: &mut Head, start: u8, notation: &Notation<'_>, key: i8) {
    let (spelled, position) = notation.clef.place(start, key, notation.shift);
    head.position = position;
    head.step = spelled.step;
    head.alter = spelled.alter;
    head.bent_tie = true;
    head.pitch = start;
}

/// The pitch `midi` bent by `value` quarter tones, a quarter tone rounded away from the
/// note to a half step.
fn bent_pitch(midi: u8, value: i8) -> Option<u8> {
    let semitones = i32::from(value).saturating_add(i32::from(value.signum())) / 2;
    u8::try_from(i32::from(midi).saturating_add(semitones)).ok()
}

/// A note's bend on the notation staff: up (or down) to the bend's furthest point, a
/// quarter tone rounded up to the next half step; with the pitch it starts at. `None`
/// without a bend that moves the pitch.
fn head_bend(
    note: &gscore_model::NoteView<'_>,
    midi: u8,
    notation: &Notation<'_>,
    key: i8,
) -> Option<(HeadBend, u8)> {
    let shape = note.bend_shape()?;
    let first = shape.points.first()?.value;
    let last = shape.points.last()?.value;
    let peak = shape
        .points
        .iter()
        .map(|point| point.value)
        .max_by_key(|value| value.unsigned_abs())?;
    if peak == 0 {
        return None;
    }
    let bent = |value: i8| bent_pitch(midi, value);
    let place = |pitch: u8| notation.clef.place(pitch, key, notation.shift).1;
    let start = bent(first)?;
    let (peak_pitch, end_pitch) = (bent(peak)?, bent(last)?);
    let (from_spelled, from_place) = notation.clef.place(start, key, notation.shift);
    let accidental = |pitch: u8| {
        let (spelled, position) = notation.clef.place(pitch, key, notation.shift);
        (position == from_place && spelled.alter != from_spelled.alter)
            .then(|| spelled.alter.glyph())
    };
    Some((
        HeadBend {
            peak: place(peak_pitch),
            own: place(midi),
            end: place(end_pitch),
            peak_pitch,
            end_pitch,
            peak_accidental: accidental(peak_pitch),
            end_accidental: accidental(end_pitch),
            end_alter: notation.clef.place(end_pitch, key, notation.shift).0.alter,
            from_own: first == 0,
            ends_own: last == 0,
        },
        start,
    ))
}

/// The faster of two tremolo speeds.
fn max_speed(a: TremoloSpeed, b: TremoloSpeed) -> TremoloSpeed {
    if a.strokes() >= b.strokes() { a } else { b }
}

/// Room an item needs left and right of its column's center line; `beamed` chords have no
/// flag.
pub(crate) fn extent(item: &NotationItem, beamed: bool, ctx: &Context<'_>) -> (f32, f32) {
    let font = &ctx.fonts.music;
    match item {
        NotationItem::Rest { glyph, dots, .. } => {
            let bbox = font.bbox(*glyph);
            let half = (bbox.x_max - bbox.x_min) / 2.0;
            let dots = f32::from(*dots) * (font.advance(Glyph::AugmentationDot) + DOT_GAP);
            (half, half + dots)
        }
        NotationItem::Chord(chord) => {
            let head_width = chord
                .heads
                .iter()
                .map(|h| font.advance(chord.head_glyph(h)))
                .fold(0.0, f32::max);
            let half = head_width / 2.0;
            let up = chord.value < 2 || chord.stem_up();
            let (_, accidental) = chord.accidental_columns(font);
            let accidental = accidental + chord.tremolo_room(up);
            let (second_left, second) = // A whole note has no stem: its second's head goes right, as drawn.
            chord.second_reach(
                chord.second_shift(head_width, font),
                up,
            );
            // A beam may turn its stem up, and the second's head with it to the right.
            let turned = if beamed && !up {
                chord
                    .second_reach(chord.second_shift(head_width, font), true)
                    .1
            } else {
                0.0
            };
            let second = second.max(turned);
            let dots = f32::from(chord.dots) * (font.advance(Glyph::AugmentationDot) + DOT_GAP);
            // A flag sticks out to the right of an up-stem, its dots right of it.
            let flag = if chord.beams() > 0 && !beamed {
                1.0
            } else {
                0.0
            };
            let paren = if chord.heads.iter().any(|h| h.ghost || h.written_bent()) {
                paren_room(font)
            } else {
                0.0
            };
            let slides = |kinds: [SlideKind; 2]| {
                if chord
                    .heads
                    .iter()
                    .any(|h| h.slides.iter().any(|s| kinds.contains(s)))
                {
                    marks::SLIDE_ROOM
                } else {
                    0.0
                }
            };
            let slide_in = slides([SlideKind::IntoFromBelow, SlideKind::IntoFromAbove]);
            let slide_out = slides([SlideKind::OutDownwards, SlideKind::OutUpwards]);
            let brush = if chord.marks.brush.is_some() {
                marks::BRUSH_ROOM
            } else {
                0.0
            };
            let arpeggio = if chord.marks.arpeggio.is_some() {
                marks::ARPEGGIO_ROOM
            } else {
                0.0
            };
            let fingers = (marks::finger_reach(chord, ctx)
                - (half + second_left + paren + accidental))
                .max(0.0);
            // A bend writes its bent pitch beside the head (see `marks::draw_bends`).
            let bends = chord.heads.iter().filter_map(|head| head.bend);
            let (bend_left, bend_right) = bends.fold((0.0_f32, 0.0_f32), |(left, right), bend| {
                match (bend.from_own, bend.ends_own) {
                    (true, false) => (left, right.max(marks::BEND_ROOM)),
                    (true, true) => (left, right.max(marks::BEND_RELEASE_ROOM)),
                    // A release goes on from the note (written at the bent pitch, in
                    // parentheses) to its small note at the own pitch.
                    (false, true) => (left, right.max(marks::BEND_ROOM + 0.4)),
                    _ => (left, right),
                }
            });
            (
                half + second_left
                    + paren
                    + accidental
                    + (slide_in.max(brush).max(arpeggio) + fingers).max(bend_left),
                half + second + paren + (dots + flag + slide_out).max(bend_right),
            )
        }
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;

    fn head(step: i32, alter: Alter, tied: bool) -> Head {
        Head {
            position: step - 30,
            step,
            alter,
            tied,
            ..Head::plain()
        }
    }

    fn chord(heads: Vec<Head>) -> NotationItem {
        NotationItem::Chord(Chord {
            heads,
            value: 4,
            dots: 0,
            tuplet: None,
            stem_up: None,
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        })
    }

    fn accidentals(items: &[NotationItem]) -> Vec<Option<Glyph>> {
        items
            .iter()
            .flat_map(|item| match item {
                NotationItem::Chord(c) => c.heads.iter().map(|h| h.accidental).collect(),
                NotationItem::Rest { .. } => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn accidentals_last_until_the_barline() {
        // F#, F#, F, F#: sharp, nothing, natural, sharp again.
        let mut items = vec![
            chord(vec![head(31, Alter::Sharp, false)]),
            chord(vec![head(31, Alter::Sharp, false)]),
            chord(vec![head(31, Alter::Natural, false)]),
            chord(vec![head(31, Alter::Sharp, false)]),
        ];
        assign_accidentals(items.iter_mut(), 0);
        assert_eq!(
            accidentals(&items),
            [
                Some(Glyph::Sharp),
                None,
                Some(Glyph::Natural),
                Some(Glyph::Sharp)
            ]
        );
    }

    #[test]
    fn the_key_signature_sets_the_default_alteration() {
        // G major has F sharp: F# needs no accidental, F natural does.
        let mut items = vec![
            chord(vec![head(31, Alter::Sharp, false)]),
            chord(vec![head(31, Alter::Natural, false)]),
            chord(vec![head(31, Alter::Sharp, false)]),
        ];
        assign_accidentals(items.iter_mut(), 1);
        assert_eq!(
            accidentals(&items),
            [None, Some(Glyph::Natural), Some(Glyph::Sharp)]
        );
        // B flat in F major (one flat): no accidental; B natural needs one.
        let mut flat = vec![
            chord(vec![head(34, Alter::Flat, false)]),
            chord(vec![head(34, Alter::Natural, false)]),
        ];
        assign_accidentals(flat.iter_mut(), -1);
        assert_eq!(accidentals(&flat), [None, Some(Glyph::Natural)]);
    }

    #[test]
    fn tied_notes_do_not_repeat_their_accidental() {
        let mut items = vec![
            chord(vec![head(31, Alter::Sharp, false)]),
            chord(vec![head(31, Alter::Sharp, true)]),
        ];
        assign_accidentals(items.iter_mut(), 0);
        assert_eq!(accidentals(&items), [Some(Glyph::Sharp), None]);
    }

    #[test]
    fn two_drum_heads_on_one_place_stand_either_side_of_the_stem() {
        // A splash (circled cross) and a second crash (cross) share the space above the
        // staff: the second head moves beside the stem, as in a second.
        let drum = |glyph| Head {
            position: 11,
            glyph: Some(glyph),
            ..Head::plain()
        };
        let c = Chord {
            heads: vec![
                Head {
                    position: 0,
                    ..Head::plain()
                },
                drum(Glyph::NoteheadCircleX),
                drum(Glyph::NoteheadX),
            ],
            value: 4,
            dots: 0,
            tuplet: None,
            stem_up: Some(true),
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        };
        assert_eq!(c.shifted(true), vec![false, false, true]);
        assert_eq!(c.second_reach(1.2, true), (0.0, 1.2));
    }

    #[test]
    fn note_values_choose_heads_and_beams() {
        let mut c = Chord {
            heads: vec![head(30, Alter::Natural, false)],
            value: 1,
            dots: 0,
            tuplet: None,
            stem_up: None,
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        };
        let h = c.heads[0].clone();
        assert_eq!(c.head_glyph(&h), Glyph::NoteheadWhole);
        c.value = 16;
        assert_eq!((c.head_glyph(&h), c.beams()), (Glyph::NoteheadBlack, 2));
        c.heads.push(head(31, Alter::Natural, false));
        assert!(c.shifted(c.stem_up()).contains(&true));
    }

    /// A dotted chord has one dot per space: a second's line note takes the space below,
    /// a third's notes each the space above, a note in a space its own.
    #[test]
    fn a_dense_chords_dots_take_a_space_each() {
        let chord = |positions: &[i32]| Chord {
            heads: positions
                .iter()
                .map(|&position| Head {
                    position,
                    ..Head::plain()
                })
                .collect(),
            value: 4,
            dots: 1,
            tuplet: None,
            stem_up: None,
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        };
        // A second: the space note keeps its space, the line note goes below.
        assert_eq!(chord(&[4, 5]).dot_positions(), vec![3, 5]);
        // A third on two lines: each takes the space above.
        assert_eq!(chord(&[4, 6]).dot_positions(), vec![5, 7]);
        // A cluster of three: line, space, line.
        assert_eq!(chord(&[4, 5, 6]).dot_positions(), vec![3, 5, 7]);
        // Below the staff (negative positions) the same.
        assert_eq!(chord(&[-2, -1]).dot_positions(), vec![-3, -1]);
    }

    /// A dense chord's sharps: one a second or third from another stands in a column of
    /// its own, and every one stands left of the whole chord, also of the head a
    /// down-stem moves to the left.
    #[test]
    fn close_accidentals_stand_in_columns_left_of_the_chord() {
        let font = crate::metrics::MusicFont::bravura().unwrap();
        let sharp = |position: i32| Head {
            position,
            accidental: Some(Glyph::Sharp),
            ..Head::plain()
        };
        let chord = |positions: &[i32]| Chord {
            heads: positions.iter().map(|&p| sharp(p)).collect(),
            value: 2,
            dots: 0,
            tuplet: None,
            stem_up: Some(false),
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        };
        let advance = font.advance(Glyph::Sharp);
        // A second and a third: three columns, each further left.
        let dense = chord(&[4, 6, 7]);
        let (offsets, room) = dense.accidental_columns(&font);
        let mut rights: Vec<f32> = offsets.iter().map(|o| o.unwrap()).collect();
        rights.sort_by(f32::total_cmp);
        rights.dedup();
        assert_eq!(rights.len(), 3);
        assert!((room - 3.0 * (advance + ACCIDENTAL_GAP)).abs() < 1e-4);
        // A sixth apart: one column.
        let (offsets, room) = chord(&[0, 6]).accidental_columns(&font);
        assert_eq!(offsets[0], offsets[1]);
        assert!((room - (advance + ACCIDENTAL_GAP)).abs() < 1e-4);
        // The down-stem moves the second's lower head left; the room counts it.
        assert_eq!(dense.second_reach(1.2, false), (1.2, 0.0));
        assert_eq!(dense.second_reach(1.2, true), (0.0, 1.2));
        assert_eq!(chord(&[0, 6]).second_reach(1.2, false), (0.0, 0.0));
    }
}
