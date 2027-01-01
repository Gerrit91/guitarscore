//! Note and beat ornaments drawn on the tab staff.
//!
//! Guitar Pro writes most ornaments in standard notation above the tab. A tab-only layout
//! keeps their meaning with the usual tab conventions: curved slurs for hammer-ons and
//! legato slides, a slanted line for a shift slide, slashes at the fret for slides in and
//! out, wiggles above the staff for vibrato, frames for harmonics, and `P.M.` /
//! `let ring` rows below the staff. Bend arrows and the whammy-bar line rise above the staff.
//! Beat effects ([`beat`]) have a lane of their own above those: pick strokes, tapping,
//! slapping and popping, and fade-ins; a brushed chord gets an arrow beside its numbers.
//!
//! This module holds what a note remembers about its ornaments; [`draw`] paints it.

mod beat;
mod lines;
mod notes;
mod symbols;

pub(crate) use beat::{
    ARPEGGIO_ROOM, BRUSH_ROOM, TAB_BEAT_LANE, UPPER_SIGN_ROW, draw_beat_marks, draw_tab_arpeggio,
    draw_tab_brush, draw_upper_signs,
};

pub(crate) use lines::{
    ANNOTATION_LANE, ANNOTATION_LINE_RISE, ANNOTATION_ROW_GAP, ANNOTATION_THICKNESS, WHAMMY_REACH,
    draw_dashes, draw_golpe_below, draw_hammer_run, draw_legato_run, draw_link, draw_pick_slide,
    draw_slide_fragment, draw_tie, draw_tie_fragment, draw_under_line, draw_under_staff_run,
    draw_whammy, under_staff_baseline,
};
pub(crate) use notes::{
    BEND_END_GAP, BEND_REACH, BENT_VIBRATO_REACH, BendStart, LANE_REACH, LaneMark,
    VIBRATO_OVER_BEND, WIGGLE_INSET, draw_lane_stack, draw_vibrato_span, harmonic_label,
    lane_marks, lane_stack_reach, ornament_sign, vibrato_lift,
};
pub(crate) use symbols::{
    CIRCLE_RADIUS, NUMBER_RADIUS, draw_arrowhead, draw_circled_symbol, draw_slanted_wiggle,
    draw_vertical_wiggle,
};

use std::fmt::Write as _;

use gscore_model::{
    AccentKind, Bend, Fade, Harmonic, SlapKind, SlideKind, StrokeDirection, TremoloSpeed, Trill,
    Vibrato, WhammyShape,
};

/// The size of a bend's or the whammy bar's amount ("full"): what the player must read while
/// playing is larger than a measure number.
pub(crate) const AMOUNT_SIZE: f32 = 1.15;
/// The size of the letters over slurs: H, P and "sl.".
pub(crate) const LETTER_SIZE: f32 = 1.1;

/// Thickness of slurs, slides and arrows.
const LINE_THICKNESS: f32 = 0.15;

/// The effects attached to one fret number.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NoteMarks {
    /// Hammer-on or pull-off origin.
    pub(crate) hammer: bool,
    /// The note's bend, if any.
    pub(crate) bend: Option<Bend>,
    /// How far the bend is already bent when the note starts, in quarter tones: above 0
    /// for a pre-bend (picked bent) or a held bend.
    pub(crate) bend_from: i16,
    /// Where the bend ends, in quarter tones (the last point's value).
    pub(crate) bend_to: i16,
    /// A tied note whose bend goes on from where the note before it ended (a bend over
    /// a held note, stored in pieces): its arrow is the held note's arrow.
    pub(crate) bend_continues: bool,
    /// Where the note's bend first reaches its highest value, as a share of its length
    /// (1 without a bend): where a held note's arrow tops out and its hold line starts.
    pub(crate) bend_top_at: f32,
    /// All slides, in file order.
    pub(crate) slides: Vec<SlideKind>,
    /// The harmonic and its node.
    pub(crate) harmonic: Option<Harmonic>,
    /// A normal or heavy accent.
    pub(crate) accent: Option<AccentKind>,
    /// A staccato dot.
    pub(crate) staccato: bool,
    /// A trill with its other fret and speed.
    pub(crate) trill: Option<Trill>,
    /// A mordent or a turn.
    pub(crate) ornament: Option<gscore_model::Ornament>,
    /// Tremolo picking and how fast it repeats.
    pub(crate) tremolo: Option<TremoloSpeed>,
    /// A pick slide along the string (the note is usually muted).
    pub(crate) pick_slide: Option<SlideKind>,
    /// The note is tapped with the fretting hand.
    pub(crate) left_hand_tap: bool,
    /// The string number is written as a circled digit.
    pub(crate) string_number: Option<u8>,
    /// Left-hand and right-hand fingering signs.
    pub(crate) finger_left: Option<&'static str>,
    pub(crate) finger_right: Option<&'static str>,
    /// Palm mute (an under-staff row).
    pub(crate) palm_mute: bool,
    /// Let ring (an under-staff row).
    pub(crate) let_ring: bool,
}

impl NoteMarks {
    /// Marks with nothing set; the note only carries a fret.
    pub(crate) fn new() -> Self {
        NoteMarks {
            hammer: false,
            bend: None,
            bend_from: 0,
            bend_to: 0,
            bend_continues: false,
            bend_top_at: 1.0,
            slides: Vec::new(),
            harmonic: None,
            accent: None,
            staccato: false,
            trill: None,
            ornament: None,
            tremolo: None,
            pick_slide: None,
            left_hand_tap: false,
            string_number: None,
            finger_left: None,
            finger_right: None,
            palm_mute: false,
            let_ring: false,
        }
    }

    /// The slide that continues on the next note, if there is one.
    pub(crate) fn direct_slide(&self) -> Option<SlideKind> {
        self.slides
            .iter()
            .copied()
            .find(|slide| matches!(slide, SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo))
    }

    fn slides_in_from_above(&self) -> bool {
        self.slides.contains(&SlideKind::IntoFromAbove)
    }

    fn slides_in_from_below(&self) -> bool {
        self.slides.contains(&SlideKind::IntoFromBelow)
    }

    fn slides_out_downwards(&self) -> bool {
        self.slides.contains(&SlideKind::OutDownwards)
    }

    fn slides_out_upwards(&self) -> bool {
        self.slides.contains(&SlideKind::OutUpwards)
    }

    /// Extra room the slashes before and after the number need, and the arc of a
    /// left-hand tap before it.
    fn extra_width(&self) -> f32 {
        let left = self.slides_in_from_above() || self.slides_in_from_below();
        let right = self.slides_out_downwards() || self.slides_out_upwards();
        let mut left = if left { SLASH_REACH + SLASH_GAP } else { 0.0 };
        if self.left_hand_tap {
            left += TAP_ARC_ROOM;
        }
        let right = if right { SLASH_REACH + SLASH_GAP } else { 0.0 };
        left + right
    }
}

/// Width of one slash beside a fret number.
const SLASH_REACH: f32 = 0.45;
/// Gap between a fret number and its slide slash.
const SLASH_GAP: f32 = 0.2;
/// Room the small arc left of a left-hand-tapped fret number takes.
const TAP_ARC_ROOM: f32 = 0.4;
/// Extra room around a fret number's mask, horizontally and vertically.
pub(crate) const MASK_PAD: (f32, f32) = (0.15, 0.2);

/// One fret number and its ornaments.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fret {
    /// The staff line (0 = top).
    pub(crate) line: usize,
    /// The voice it belongs to (0 is the first).
    pub(crate) voice: usize,
    /// What is shown (ghost notes in parentheses, harmonics in frames, ...).
    pub(crate) text: FretText,
    /// Text width in staff spaces.
    pub(crate) width: f32,
    /// Effects attached to the note.
    pub(crate) marks: NoteMarks,
    /// The fret number, when the model can read one; used to tell a hammer-on from a
    /// pull-off.
    pub(crate) fret: Option<u8>,
    /// A tie continuation: it reserves its column for the tie curve. In a measure's first
    /// column Guitar Pro writes the tied fret in parentheses (`(7)`); elsewhere it is empty.
    pub(crate) tie_destination: bool,
    /// The color behind the note.
    pub(crate) highlight: Option<gscore_model::Highlight>,
}

impl Fret {
    /// Half the space the note needs, including its mask and slide slashes. A note without
    /// a number (a hidden tie, or under a slash) needs none.
    pub(crate) fn half_width(&self) -> f32 {
        if self.text.is_empty() {
            return 0.0;
        }
        self.width / 2.0 + MASK_PAD.0 + self.marks.extra_width() / 2.0
    }
}

/// Beat-level marks on a column.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ColumnMarks {
    /// This column starts a beat-level legato run.
    pub(crate) legato_origin: bool,
    /// This column continues a beat-level legato run.
    pub(crate) legato_destination: bool,
    /// The whammy-bar shape on this column.
    pub(crate) whammy: Option<WhammyShape>,
    /// The widest vibrato of the beat or its notes; drawn once per column.
    pub(crate) vibrato: Option<Vibrato>,
    /// A pick stroke.
    pub(crate) pick: Option<StrokeDirection>,
    /// A brush stroke over the chord.
    pub(crate) brush: Option<StrokeDirection>,
    /// Tapping, slapping or popping.
    pub(crate) slap: Option<SlapKind>,
    /// A fade in, out or swell.
    pub(crate) fade: Option<Fade>,
    /// A rasgueado (a flamenco roll of the fingers).
    pub(crate) rasgueado: bool,
    /// The wah pedal's position.
    pub(crate) wah: Option<gscore_model::Wah>,
    /// A golpe with a finger (over the staff) and one with the thumb (under it).
    pub(crate) golpe_finger: bool,
    pub(crate) golpe_thumb: bool,
    /// A rolled chord (arpeggio) and its direction.
    pub(crate) arpeggio: Option<StrokeDirection>,
    /// A dead slapped beat: a large cross instead of its notes.
    pub(crate) dead_slapped: bool,
    /// The note value of a beat written as a slash instead of its notes.
    pub(crate) slash: Option<u16>,
}

impl ColumnMarks {
    /// Whether the column has a mark in the beat lane.
    pub(crate) fn has_beat_lane(&self) -> bool {
        self.has_upper_sign() || self.has_lower_beat_mark()
    }

    /// Whether it has a sign that goes over the bar's other beat marks: a wah or a golpe.
    pub(crate) fn has_upper_sign(&self) -> bool {
        self.wah.is_some() || self.golpe_finger
    }

    /// Whether it has another mark in the beat lane than those.
    pub(crate) fn has_lower_beat_mark(&self) -> bool {
        self.pick.is_some() || self.slap.is_some() || self.fade.is_some()
    }
}

impl ColumnMarks {
    /// Adds a vibrato from a beat or a note; wide wins over slight.
    pub(crate) fn add_vibrato(&mut self, vibrato: Option<Vibrato>) {
        let Some(vibrato) = vibrato else {
            return;
        };
        self.vibrato = match (self.vibrato, vibrato) {
            (Some(Vibrato::Wide), _) | (_, Vibrato::Wide) => Some(Vibrato::Wide),
            _ => Some(Vibrato::Slight),
        };
    }
}

/// What a harmonic's number stands in on the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Frame {
    /// Where the string is touched.
    Diamond,
    /// The fretted note of a pinched harmonic.
    Triangle,
}

/// A number in a frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Framed {
    pub(crate) frame: Frame,
    pub(crate) number: String,
    /// A plain number stands on the next string, in the way of a frame of the usual height:
    /// this one is flatter, and wider for it.
    pub(crate) flat: bool,
    /// Whether the string above and the one below it have a number too.
    pub(crate) next_to: (bool, bool),
}

/// What is written for a note on the tab: text, or with a harmonic a number in a frame
/// between what stands before and after it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct FretText {
    pub(crate) before: String,
    pub(crate) framed: Option<Framed>,
    pub(crate) after: String,
}

impl FretText {
    /// Just `number` in `frame`.
    fn framed(frame: Frame, number: &str) -> Self {
        FretText {
            framed: Some(Framed {
                frame,
                number: number.to_owned(),
                flat: false,
                next_to: (false, false),
            }),
            ..FretText::default()
        }
    }

    /// Just `text`.
    pub(crate) fn plain(text: String) -> Self {
        FretText {
            before: text,
            ..FretText::default()
        }
    }

    /// In the parentheses of a ghost note.
    pub(crate) fn in_parentheses(mut self) -> Self {
        self.before.insert(0, '(');
        self.after.push(')');
        self
    }

    /// Whether nothing is written.
    pub(crate) fn is_empty(&self) -> bool {
        self.before.is_empty() && self.framed.is_none() && self.after.is_empty()
    }
}

/// The text of a fret number with its harmonic and its trilled fret.
pub(crate) fn fret_text(base: &str, marks: &NoteMarks) -> FretText {
    let mut text = match marks.harmonic.map(|harmonic| harmonic.kind) {
        None => FretText::plain(base.to_owned()),
        // The thumb grazes the string near the pickups.
        Some(kind) if kind.is_pinched() => FretText::framed(Frame::Triangle, base),
        // A natural one is touched where the number says. For an artificial or a tapped one
        // the number is the fretted note, and the label above names the fret touched (see
        // [`harmonic_label`]).
        Some(_) => FretText::framed(Frame::Diamond, base),
    };
    // Guitar Pro writes the trilled fret small in parentheses after the tab number.
    if let Some(fret) = marks.trill.and_then(|trill| trill.fret) {
        let _ = write!(text.after, " ({fret})");
    }
    text
}

#[cfg(test)]
mod tests {
    use gscore_model::{Harmonic, HarmonicKind};

    use super::{Frame, Framed, NoteMarks, fret_text};

    /// What is written, a diamond in angle brackets, a triangle in slashes.
    fn with(kind: HarmonicKind, node: Option<u8>) -> String {
        let mut marks = NoteMarks::new();
        marks.harmonic = Some(Harmonic { kind, node });
        let text = fret_text("14", &marks);
        let framed = text.framed.map(|Framed { frame, number, .. }| match frame {
            Frame::Diamond => format!("<{number}>"),
            Frame::Triangle => format!("/{number}|"),
        });
        [text.before, framed.unwrap_or_default(), text.after].concat()
    }

    #[test]
    fn a_harmonic_writes_its_number_in_a_frame() {
        assert_eq!(with(HarmonicKind::Natural, None), "<14>");
        assert_eq!(with(HarmonicKind::Artificial, Some(26)), "<14>");
        assert_eq!(with(HarmonicKind::Pinch, Some(26)), "/14|");
        assert_eq!(with(HarmonicKind::Tapped, Some(26)), "<14>");
        assert_eq!(with(HarmonicKind::Pinch, None), "/14|");
        assert_eq!(with(HarmonicKind::Semi, Some(26)), "/14|");
    }
}
