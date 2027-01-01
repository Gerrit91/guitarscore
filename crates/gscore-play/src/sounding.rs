//! The notes of a performance while it is built, and the pitch shapes they need: bends
//! and slides.

use std::collections::HashMap;

use gscore_model::{
    Fade, HarmonicKind, Rasgueado, SlideKind, StrokeDirection, TremoloSpeed, TrillSpeed, Vibrato,
};

use crate::curve::Curve;
use crate::ornaments::Figure;
use crate::performance::{Attack, PlayedNote};
use crate::pitch::PitchShape;
use crate::tempo::PPQ;

/// An upward bend reaches its target within a quarter note (or the note's length): Guitar
/// Pro's own bends take about a beat.
pub(super) const BEND_RAMP_TICKS: u64 = PPQ as u64;
/// A slide into a note reaches its pitch within an eighth note (or the note's length).
pub(super) const SLIDE_IN_RAMP_TICKS: u64 = PPQ as u64 / 2;
/// How far an "into" slide starts from its note: a whole step. Guitar Pro's slide in from
/// below or above names no note to come from; taken from the string's previous note, a
/// chord's strings slid 4 to 9 semitones each, every string a different distance, a sweep
/// heard as aggressive and loud on every guitar model (a riff's chord slides,
/// 2026-12-02).
const SLIDE_IN_SEMITONES: i32 = 2;

/// A note while the sequence is built.
#[derive(Debug, Clone, Copy)]
pub(super) struct Sounding {
    /// The performance track it belongs to.
    pub(super) track: usize,
    pub(super) key: u8,
    /// The fret, if known.
    pub(super) fret: Option<u8>,
    pub(super) velocity: u8,
    pub(super) start: u64,
    pub(super) end: u64,
    /// Where its written length ends (see [`PlayedNote::written_end`]).
    pub(super) written_end: u64,
    /// The string, to find the next note of a slide. 0 when the note has no valid string.
    pub(super) string: u8,
    /// The selected slide, if any.
    pub(super) slide: Option<SlideMove>,
    /// The bend in quarter tones and whether it releases, if any.
    pub(super) bend: Option<(i16, bool)>,
    /// The pitch shape, once slide targets and channels are known.
    pub(super) shape: Option<PitchShape>,
    /// The note's (or its beat's) vibrato, if any.
    pub(super) vibrato: Option<Vibrato>,
    /// When the vibrato shakes, in ticks after the note's start, if not over the whole
    /// note: a vibrato on a tied note, from that note's start to its end.
    pub(super) vibrato_span: Option<(u64, u64)>,
    /// Whether the note rings on until the next note on its string.
    pub(super) let_ring: bool,
    /// How fast the note is played as repeated picks, if it is tremolo picked.
    pub(super) tremolo: Option<TremoloSpeed>,
    /// The note's trill: the other key and fret, and how fast it alternates.
    pub(super) trill: Option<(u8, Option<u8>, TrillSpeed)>,
    /// The note's mordent or turn, and the notes of the key it moves to.
    pub(super) ornament: Option<Figure>,
    /// A pick slide along the string and its direction.
    pub(super) pick_slide: Option<StrokeDirection>,
    /// The beat is played as this rasgueado, over so many ticks, by
    /// [`crate::rasgueado::play`].
    pub(super) rasgueado: Option<(Rasgueado, u64)>,
    /// Where its beat starts (a brush stroke may delay the note itself).
    pub(super) onset: u64,
    /// Whether the note stops dead at its end (staccato, palm mute) instead of fading
    /// with the SoundFont's release: in MIDI it plays on a borrowed channel whose
    /// expression drops to zero then.
    pub(super) damp: bool,
    /// The bend's drawn curve, and the beat's whammy curve, if any.
    pub(super) bend_curve: Option<Curve>,
    pub(super) whammy: Option<Curve>,
    /// A fade in, out or swell: it plays on a borrowed channel whose expression follows
    /// the fade over the note.
    pub(super) fade: Option<Fade>,
    /// How the note is set going, and the direction of its beat's stroke.
    pub(super) attack: Attack,
    pub(super) stroke: Option<StrokeDirection>,
    pub(super) palm_mute: bool,
    pub(super) dead: bool,
    pub(super) harmonic: Option<HarmonicKind>,
    pub(super) grace: bool,
    /// Struck by a brush stroke (see [`PlayedNote::brushed`]).
    pub(super) brushed: bool,
}

impl Sounding {
    /// A plain picked note of `track` on `string` from `start` to `end`, struck on its own
    /// beat; the builders fill in the rest.
    pub(super) fn new(
        track: usize,
        string: u8,
        key: u8,
        velocity: u8,
        start: u64,
        end: u64,
    ) -> Self {
        Sounding {
            track,
            key,
            fret: None,
            velocity,
            start,
            end,
            written_end: end,
            string,
            slide: None,
            bend: None,
            shape: None,
            vibrato: None,
            vibrato_span: None,
            let_ring: false,
            tremolo: None,
            trill: None,
            ornament: None,
            pick_slide: None,
            rasgueado: None,
            onset: start,
            damp: false,
            bend_curve: None,
            whammy: None,
            fade: None,
            attack: Attack::Picked,
            stroke: None,
            palm_mute: false,
            dead: false,
            harmonic: None,
            grace: false,
            brushed: false,
        }
    }

    /// The finished note, once every effect has been worked out.
    pub(super) fn played(&self) -> PlayedNote {
        PlayedNote {
            track: self.track,
            lane: 0,
            string: self.string,
            fret: self.fret,
            key: self.key,
            velocity: self.velocity,
            start: self.start,
            end: self.end,
            written_end: self.written_end.min(self.end),
            onset: self.onset,
            attack: self.attack,
            stroke: self.stroke,
            palm_mute: self.palm_mute,
            dead: self.dead,
            harmonic: self.harmonic,
            let_ring: self.let_ring,
            damped: self.damp,
            grace: self.grace,
            brushed: self.brushed,
            pitch: self.shape,
            fade: self.fade,
        }
    }
}

/// Which slide of a note the sequencer plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SlideMove {
    /// To the next note on the same string.
    To,
    /// In from a higher note.
    IntoAbove,
    /// In from a lower note.
    IntoBelow,
    /// Out upwards, to no particular note.
    OutUp,
    /// Out downwards, to no particular note.
    OutDown,
}

/// Picks the slide to play when a note has several (outgoing, then into, then out).
pub(super) fn choose_slide(slides: &[SlideKind]) -> Option<SlideMove> {
    let outgoing = || {
        slides.iter().find_map(|kind| match kind {
            SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo => Some(SlideMove::To),
            _ => None,
        })
    };
    let into = || {
        slides.iter().find_map(|kind| match kind {
            SlideKind::IntoFromAbove => Some(SlideMove::IntoAbove),
            SlideKind::IntoFromBelow => Some(SlideMove::IntoBelow),
            _ => None,
        })
    };
    let out = || {
        slides.iter().find_map(|kind| match kind {
            SlideKind::OutUpwards => Some(SlideMove::OutUp),
            SlideKind::OutDownwards => Some(SlideMove::OutDown),
            _ => None,
        })
    };
    outgoing().or_else(into).or_else(out)
}

/// Gives each slide its target pitch: the next note on the same string for an outgoing
/// slide, a whole step away for an incoming one.
pub(super) fn apply_slide_targets(notes: &mut [Sounding]) {
    let mut groups: HashMap<(usize, u8), Vec<usize>> = HashMap::new();
    for (index, note) in notes.iter().enumerate() {
        groups
            .entry((note.track, note.string))
            .or_default()
            .push(index);
    }
    for group in groups.values_mut() {
        group.sort_by_key(|&index| {
            notes
                .get(index)
                .map_or((0, 0), |note| (note.start, note.end))
        });
        for position in 0..group.len() {
            let Some(&index) = group.get(position) else {
                continue;
            };
            let Some(note) = notes.get(index) else {
                continue;
            };
            let Some(slide) = note.slide else {
                continue;
            };
            let length = note.end.saturating_sub(note.start);
            let next_index = group
                .get(position.saturating_add(1))
                .copied()
                .filter(|&i| notes.get(i).is_some_and(|next| next.start >= note.end));
            let next = next_index.and_then(|i| notes.get(i));
            let shape = match slide {
                SlideMove::To => next.map(|next| {
                    PitchShape::slide_to(
                        i32::from(next.key).saturating_sub(i32::from(note.key)),
                        length,
                    )
                }),
                SlideMove::IntoAbove => Some(PitchShape::slide_in(
                    SLIDE_IN_SEMITONES,
                    length,
                    SLIDE_IN_RAMP_TICKS,
                )),
                SlideMove::IntoBelow => Some(PitchShape::slide_in(
                    SLIDE_IN_SEMITONES.saturating_neg(),
                    length,
                    SLIDE_IN_RAMP_TICKS,
                )),
                SlideMove::OutUp => Some(PitchShape::slide_out(true, length)),
                SlideMove::OutDown => Some(PitchShape::slide_out(false, length)),
            };
            if let Some(shape) = shape
                && let Some(note) = notes.get_mut(index)
            {
                note.shape = Some(shape);
            }
            // The note slid to is reached by the sliding finger, not struck again: legato,
            // like a hammer-on (Guitar Pro picks a shift slide's target; heard as a
            // pick too many in a fast run, 2026-11-28).
            if slide == SlideMove::To
                && let Some(next) = next_index.and_then(|i| notes.get_mut(i))
                && next.attack == Attack::Picked
            {
                crate::strokes::legato(next, Attack::Legato);
            }
        }
    }
}

impl Sounding {
    /// Holds the note on through a tied note that ends at `end`, moved by its own `bend` and
    /// its beat's `whammy` from where the note's curves ended, or holding that pitch.
    pub(super) fn hold_into(&mut self, end: u64, bend: Option<Curve>, whammy: Option<Curve>) {
        let so_far = self.end.saturating_sub(self.start);
        let tied = end.saturating_sub(self.end);
        for (curve, piece) in [(&mut self.bend_curve, bend), (&mut self.whammy, whammy)] {
            if curve.is_some() || piece.is_some() {
                *curve = Curve::held(*curve, so_far, piece, tied);
            }
        }
        self.end = end;
    }
}

/// Notes without a slide keep their bend, if any (its drawn curve when it has one), and
/// every note of a beat with the whammy bar follows its curve.
pub(super) fn apply_bends(notes: &mut [Sounding]) {
    for note in notes {
        let length = note.end.saturating_sub(note.start);
        if note.whammy.is_some() {
            let base = note.shape.unwrap_or_else(PitchShape::steady);
            note.shape = Some(base.with_curves(None, note.whammy, length));
        }
        // A slide out goes from the bent pitch: the bend's curve stays under its ramp.
        let slides_out = matches!(note.slide, Some(SlideMove::OutUp | SlideMove::OutDown));
        if note.slide.is_some() && !slides_out && note.shape.is_some_and(|shape| !shape.is_steady())
        {
            continue;
        }
        if let Some(curve) = note.bend_curve {
            let base = note.shape.unwrap_or_else(PitchShape::steady);
            note.shape = Some(base.with_curves(Some(curve), None, length));
            continue;
        }
        if note.shape.is_some() {
            continue;
        }
        let Some((quarter_tones, release)) = note.bend else {
            continue;
        };
        let length = note.end.saturating_sub(note.start);
        note.shape = Some(if release {
            PitchShape::release(quarter_tones, length)
        } else {
            PitchShape::up(quarter_tones, length, BEND_RAMP_TICKS)
        });
    }
}
