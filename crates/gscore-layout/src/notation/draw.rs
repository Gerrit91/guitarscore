//! Painting a measure of standard notation: noteheads, ledger lines, accidentals, stems,
//! flags, beams, dots, rests, ties and tuplet numbers, and the marks by the heads
//! ([`super::marks`]).

use gscore_model::MarkKind;

use super::beams::{BeatSpot, beam_groups, draw_beams, draw_ties};
use super::marks;
use super::pitch::key_alters;
use super::{Alter, Chord, Clef, DOT_GAP, MIDDLE, NotationItem};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::glyph::{Flag, Glyph};
use crate::movable::tag;
use crate::ornaments::{NUMBER_RADIUS, draw_circled_symbol, draw_slanted_wiggle};
use crate::staff::Staff;

/// Normal stem length (one octave).
const STEM_LENGTH: f32 = 3.5;
/// Half a notehead's height, and the gap between a flag and a head moved under it.
const HEAD_HALF: f32 = 0.5;
const FLAG_GAP: f32 = 0.2;
/// Gap above and below a tremolo's strokes on a beamed stem.
const TREMOLO_GAP: f32 = 0.25;
/// Gap between a beam and the stems of grace notes under it.
const GRACE_BEAM_GAP: f32 = 0.3;
/// Between a rest and the beam over or under it.
const REST_BEAM_GAP: f32 = 0.3;
/// Gap between an accidental and its notehead.
const ACCIDENTAL_GAP: f32 = 0.25;
/// Ledger lines start two positions outside the staff.
const LEDGER_BELOW: i32 = -2;
const LEDGER_ABOVE: i32 = 10;
/// Space between the system start and the clef, and after the clef.
const CLEF_GAPS: (f32, f32) = (0.6, 1.0);
/// Room before the first measure of a slash staff on its own (it has no clef).
pub(crate) const SLASH_PREFIX: f32 = 1.5;
/// Half the length of a rhythm slash along its stroke, and the stroke's thickness.
pub(crate) const SLASH_HALF: f32 = 0.55;
const SLASH_THICKNESS: f32 = 0.24;
/// The line of a hollow (half or whole) rhythm slash's outline.
const SLASH_OUTLINE: f32 = 0.1;
/// Space between a clef and a key signature, and between a key signature and the first
/// measure.
pub(crate) const KEY_GAPS: (f32, f32) = (0.3, 0.6);

/// A key signature as accidentals on staff positions, with the room it takes. Signatures
/// follow the clef when the notation staff is shown; a tab-only score draws them centered
/// on the tab staff.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeySigLayout {
    glyphs: Vec<(Glyph, i32)>,
    /// Whether the positions are drawn on a tab staff (no pitch lines) instead of notation.
    on_tab: bool,
    /// Room from its left edge to its right edge.
    pub(crate) width: f32,
    /// How far its accidentals reach above the top line of the staff they stand on (a
    /// sharp on the top line or above it stands out over the staff), negative when they
    /// stay inside it.
    pub(crate) reach: f32,
}

impl KeySigLayout {
    /// The key signature that changes the key from `previous` to `key`: naturals cancel
    /// what the old signature altered and the new one does not, then the new accidentals.
    /// `on_tab` centers the accidentals on a tab staff; otherwise `clef` places them.
    pub(crate) fn change(
        clef: Clef,
        previous: i8,
        key: i8,
        on_tab: bool,
        ctx: &Context<'_>,
    ) -> Option<Self> {
        let new_alters = key_alters(key);
        let mut glyphs = Vec::new();
        for (letter, position) in clef.key_signature_marks(previous) {
            let natural_now = new_alters
                .get(letter)
                .is_none_or(|alter| *alter == Alter::Natural);
            if natural_now {
                glyphs.push((Glyph::Natural, position));
            }
        }
        for (letter, position) in clef.key_signature_marks(key) {
            let alter = new_alters.get(letter).copied().unwrap_or(Alter::Natural);
            glyphs.push((alter.glyph(), position));
        }
        Self::from_glyphs(glyphs, on_tab, ctx)
    }

    /// The plain key signature of `key` (no cancellations).
    pub(crate) fn plain(clef: Clef, key: i8, on_tab: bool, ctx: &Context<'_>) -> Option<Self> {
        if key == 0 {
            return None;
        }
        let alters = key_alters(key);
        let glyphs = clef
            .key_signature_marks(key)
            .into_iter()
            .map(|(letter, position)| {
                let alter = alters.get(letter).copied().unwrap_or(Alter::Natural);
                (alter.glyph(), position)
            })
            .collect();
        Self::from_glyphs(glyphs, on_tab, ctx)
    }

    fn from_glyphs(glyphs: Vec<(Glyph, i32)>, on_tab: bool, ctx: &Context<'_>) -> Option<Self> {
        if glyphs.is_empty() {
            return None;
        }
        let width = glyphs
            .iter()
            .map(|(glyph, _)| ctx.fonts.music.advance(*glyph))
            .sum();
        let reach = glyphs
            .iter()
            .map(|(glyph, position)| {
                let y = if on_tab {
                    tab_key_y(0.0, *position, &ctx.staff)
                } else {
                    y_of(0.0, *position)
                };
                ctx.fonts.music.bbox(*glyph).y_max - y
            })
            .fold(f32::NEG_INFINITY, f32::max);
        Some(KeySigLayout {
            glyphs,
            on_tab,
            width,
            reach,
        })
    }

    /// Draws the signature with its left edge at `x`, on the staff whose top line is `top`.
    pub(crate) fn draw_at(&self, x: f32, top: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        let mut at = x;
        for (glyph, position) in &self.glyphs {
            let y = if self.on_tab {
                tab_key_y(top, *position, &ctx.staff)
            } else {
                y_of(top, *position)
            };
            ops.push(DrawOp::Glyph {
                glyph: *glyph,
                at: Point::new(at, y),
                scale: 1.0,
                color: ColorToken::Notation,
            });
            at += ctx.fonts.music.advance(*glyph);
        }
    }
}

/// The y of staff position `position` on a tab staff: a five-line frame centered on the
/// staff, since tablature has no pitch lines of its own.
fn tab_key_y(top: f32, position: i32, tab: &Staff) -> f32 {
    let frame_top = top + (tab.height() - 4.0) / 2.0;
    y_of(frame_top, position)
}

/// A notation item at its column's center `x`; `beat` is where it starts (beams join
/// notes by it).
#[derive(Debug, Clone, Copy)]
pub(crate) struct BeamPlan<'m> {
    pub(crate) x: f32,
    pub(crate) item: &'m NotationItem,
    pub(crate) beat: BeatSpot,
    /// The top of the grace notes before the item, below the staff's top line (negative
    /// above it): a beam running over them rises clear of their stems.
    pub(crate) grace_top: Option<f32>,
    /// How far left of `x` the grace notes before the item start (0 without them): a
    /// bend from the chord before ends ahead of them.
    pub(crate) grace_left: f32,
}

/// The staff positions of the ledger lines a head at `position` needs (lines between the
/// staff and the head).
pub(crate) fn ledger_positions(position: i32) -> Vec<i32> {
    if position <= LEDGER_BELOW {
        (position..=LEDGER_BELOW).filter(|p| p % 2 == 0).collect()
    } else if position >= LEDGER_ABOVE {
        (LEDGER_ABOVE..=position).filter(|p| p % 2 == 0).collect()
    } else {
        Vec::new()
    }
}

/// The y of staff position `position` on a notation staff whose top line is at `top`.
pub(crate) fn y_of(top: f32, position: i32) -> f32 {
    top + 4.0 - position as f32 * 0.5
}

/// Tie curves: distance from the notehead, and how deep they dip against their length, at
/// least and at most.
const TIE_OFFSET: f32 = 0.6;
const TIE_DEPTH: (f32, f32, f32) = (0.12, 0.25, 1.0);
/// How far a tie's top may stand over the middle of its heads.
pub(crate) const TIE_REACH: f32 = TIE_OFFSET + TIE_DEPTH.2 + CURVE_MIDDLE / 2.0;
/// Ties and slurs are drawn thickest in their middle and thin towards their ends, as
/// Guitar Pro and engravers draw them.
const CURVE_MIDDLE: f32 = 0.2;
const CURVE_END: f32 = 0.05;

/// Draws a tie between two noteheads, curving away from the stems (`up` for an up-stem):
/// part of a circle, like a slur.
pub(crate) fn draw_tie_curve(
    from_x: f32,
    from_y: f32,
    to_x: f32,
    to_y: f32,
    up: bool,
    ops: &mut Vec<DrawOp>,
) {
    if to_x <= from_x {
        return;
    }
    let direction = if up { 1.0 } else { -1.0 };
    let depth = ((to_x - from_x) * TIE_DEPTH.0).clamp(TIE_DEPTH.1, TIE_DEPTH.2);
    let _ = draw_round_slur(
        Point::new(from_x, from_y + direction * TIE_OFFSET),
        Point::new(to_x, to_y + direction * TIE_OFFSET),
        depth,
        direction,
        ColorToken::Notation,
        ops,
    );
}

/// Slurs on the notation staff: how far their ends stand from the noteheads' centers (just
/// beyond the heads, over their middles, as Guitar Pro writes them), how far they keep from the heads under them (well clear, as
/// Guitar Pro writes them) and from accidentals, and how far one end may lag behind the
/// other (the lower end of a slur above rises towards the higher one).
const SLUR_OFFSET: f32 = 1.0;
const SLUR_CLEARANCE: f32 = 1.6;
const SLUR_ACCIDENTAL_CLEARANCE: f32 = 0.4;
const SLUR_LEVEL: f32 = 0.3;
/// How deep a notation slur dips (arches) against its length, and at least and at most.
const SLUR_DEPTH: (f32, f32, f32) = (0.15, 0.3, 2.0);

/// A slur as drawn: part of a circle, as Guitar Pro draws its slurs, to find where it
/// passes over a note.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SlurArc {
    center: Point,
    radius: f32,
    /// -1 above the notes, 1 below.
    direction: f32,
}

impl SlurArc {
    /// The circle through `from` and `to` that stands out by `depth` from the line between
    /// them, on the side `direction` (-1 up, 1 down) points to.
    fn new(from: Point, to: Point, depth: f32, direction: f32) -> SlurArc {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let chord = (dx * dx + dy * dy).sqrt().max(1e-6);
        // The normal to the chord on the slur's side.
        let (mut nx, mut ny) = (-dy / chord, dx / chord);
        if ny * direction < 0.0 {
            (nx, ny) = (-nx, -ny);
        }
        let depth = depth.clamp(1e-3, chord / 2.0);
        let radius = (chord * chord / 4.0 + depth * depth) / (2.0 * depth);
        let middle = Point::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
        SlurArc {
            center: Point::new(
                middle.x + nx * (depth - radius),
                middle.y + ny * (depth - radius),
            ),
            radius,
            direction,
        }
    }

    /// The y of the slur's center line at `x` (between its ends).
    pub(crate) fn y_at(&self, x: f32) -> f32 {
        let dx = (x - self.center.x).clamp(-self.radius, self.radius);
        self.center.y + self.direction * (self.radius * self.radius - dx * dx).sqrt()
    }

    /// Which way it bows: -1 above the notes, 1 below.
    pub(crate) fn direction(&self) -> f32 {
        self.direction
    }

    /// The y of its outermost point between `left` and `right` (the most negative for a
    /// slur above): what a letter over that stretch must clear.
    pub(crate) fn outermost(&self, left: f32, right: f32) -> f32 {
        let mut at = [left, right, self.center.x.clamp(left, right)]
            .map(|x| self.y_at(x))
            .into_iter();
        let first = at.next().unwrap_or(self.center.y);
        at.fold(first, |a, b| {
            if self.direction < 0.0 {
                a.min(b)
            } else {
                a.max(b)
            }
        })
    }
}

/// Draws a slur from `from` to `to` as part of a circle standing out by `depth` from the
/// line between them (`direction` -1 up, 1 down), thickest in its middle; returns it.
/// The tab and the notation staff draw their slurs alike, as Guitar Pro does.
pub(crate) fn draw_round_slur(
    from: Point,
    to: Point,
    depth: f32,
    direction: f32,
    color: ColorToken,
    ops: &mut Vec<DrawOp>,
) -> SlurArc {
    let arc = SlurArc::new(from, to, depth, direction);
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let chord = (dx * dx + dy * dy).sqrt().max(1e-6);
    // Half the angle the arc spans, and the handle length of one cubic curve along it.
    let half_angle = (chord / 2.0).atan2(arc.radius - depth.clamp(1e-3, chord / 2.0));
    let handle = 4.0 / 3.0 * (half_angle / 2.0).tan() * arc.radius;
    // The tangent at an end, pointing along the arc towards `towards`.
    let tangent = |end: Point, towards: Point| {
        let (vx, vy) = (end.x - arc.center.x, end.y - arc.center.y);
        let length = (vx * vx + vy * vy).sqrt().max(1e-6);
        let (mut tx, mut ty) = (-vy / length, vx / length);
        if tx * (towards.x - end.x) + ty * (towards.y - end.y) < 0.0 {
            (tx, ty) = (-tx, -ty);
        }
        Point::new(end.x + tx * handle, end.y + ty * handle)
    };
    ops.push(DrawOp::Slur {
        from,
        to,
        control1: tangent(from, to),
        control2: tangent(to, from),
        thickness: CURVE_MIDDLE,
        end_thickness: CURVE_END,
        color,
    });
    arc
}

/// Draws a slur over the noteheads `heads` (each its x and its y; the first and the last
/// are its ends, the others lie under it), away from the stems (`up` for an up-stem): part
/// of a circle, as Guitar Pro draws it. Its ends stand just beyond the end heads' middles, the one
/// nearer the notes raised so it lags little behind the other; it dips deeper for longer
/// slurs, and where heads under it or `accidentals` (the outer tips of their signs, each
/// its x and y) are in the way, its ends move out and it dips deeper until it is clear.
/// Returns the arc, or `None` when the heads are not in order.
pub(crate) fn draw_slur_arc(
    heads: &[(f32, f32)],
    accidentals: &[(f32, f32)],
    up: bool,
    ops: &mut Vec<DrawOp>,
) -> Option<SlurArc> {
    let (&(first_x, first_y), &(last_x, last_y)) = (heads.first()?, heads.last()?);
    if last_x <= first_x {
        return None;
    }
    let direction = if up { 1.0 } else { -1.0 };
    let mut from = Point::new(first_x, first_y + direction * SLUR_OFFSET);
    let mut to = Point::new(last_x, last_y + direction * SLUR_OFFSET);
    // How far `end` lies nearer the notes than `other`; it may lag at most SLUR_LEVEL.
    let level = |end: &mut Point, other: Point| {
        if (other.y - end.y) * direction > SLUR_LEVEL {
            end.y = other.y - direction * SLUR_LEVEL;
        }
    };
    level(&mut from, to);
    level(&mut to, from);
    let length = to.x - from.x;
    let mut depth = (SLUR_DEPTH.0 * length).clamp(SLUR_DEPTH.1, SLUR_DEPTH.2);
    let clears = |from: Point, to: Point, depth: f32| {
        let arc = SlurArc::new(from, to, depth, direction);
        let within = |x: f32| x > from.x && x < to.x;
        let middle = heads.iter().skip(1).take(heads.len().saturating_sub(2));
        middle
            .filter(|&&(x, _)| within(x))
            .all(|&(x, y)| (arc.y_at(x) - y) * direction >= SLUR_CLEARANCE)
            && accidentals
                .iter()
                .filter(|&&(x, _)| within(x))
                .all(|&(x, y)| (arc.y_at(x) - y) * direction >= SLUR_ACCIDENTAL_CLEARANCE)
    };
    // Out of the way: the ends move out a little, and it dips a little deeper, each step.
    for _ in 0..60 {
        if clears(from, to, depth) {
            break;
        }
        from.y += direction * 0.1;
        to.y += direction * 0.1;
        depth = (depth + 0.015).min(length / 2.0);
    }
    Some(draw_round_slur(
        from,
        to,
        depth,
        direction,
        ColorToken::Notation,
        ops,
    ))
}

/// The glyph of `clef` on this staff, and the staff position it sits on.
fn glyph_of(clef: Clef, ctx: &Context<'_>) -> (Glyph, i32) {
    let octave_lower = ctx
        .notation
        .is_some_and(|notation| notation.track.sounds_an_octave_lower());
    clef.glyph(octave_lower)
}

/// Room a clef change takes at a measure start: the clef and the gap after it.
pub(crate) fn clef_change_width(clef: Clef, ctx: &Context<'_>) -> f32 {
    let (glyph, _) = glyph_of(clef, ctx);
    CLEF_GAPS.0 + ctx.fonts.music.advance(glyph) + CLEF_GAPS.1
}

/// How far a clef stands out over the staff's top line.
pub(crate) fn clef_reach(clef: Clef, ctx: &Context<'_>) -> f32 {
    let (glyph, position) = glyph_of(clef, ctx);
    (ctx.fonts.music.bbox(glyph).y_max - y_of(0.0, position)).max(0.0)
}

/// Draws a clef change at a measure start whose left edge is `x`.
pub(crate) fn draw_clef_change(
    x: f32,
    top: f32,
    clef: Clef,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let (glyph, position) = glyph_of(clef, ctx);
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(x + CLEF_GAPS.0, y_of(top, position)),
        scale: 1.0,
        color: ColorToken::Notation,
    });
}

/// Room from a system start to where its first measure draws a key signature: the clef
/// (the measure keeps the gap before the signature itself).
pub(crate) fn key_start_width(clef: Clef, ctx: &Context<'_>) -> f32 {
    let (glyph, _) = glyph_of(clef, ctx);
    CLEF_GAPS.0 + ctx.fonts.music.advance(glyph)
}

/// The room the clef takes at the start of a system; with a key signature that starts the
/// system, the signature follows after [`KEY_GAPS`].
pub(crate) fn prefix_width(clef: Clef, key: i8, on_tab: bool, ctx: &Context<'_>) -> f32 {
    let (glyph, _) = glyph_of(clef, ctx);
    let clef_width = CLEF_GAPS.0 + ctx.fonts.music.advance(glyph);
    match KeySigLayout::plain(clef, key, on_tab, ctx) {
        Some(key_signature) => clef_width + KEY_GAPS.0 + key_signature.width + KEY_GAPS.1,
        None => clef_width + CLEF_GAPS.1,
    }
}

/// Draws the clef at the start of a system whose left edge is `x`, then the key signature
/// unless the first measure draws its own (a key change) at the measure start.
pub(crate) fn draw_staff_start(
    x: f32,
    top: f32,
    clef: Clef,
    key: i8,
    key_drawn_by_measure: bool,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let (glyph, position) = glyph_of(clef, ctx);
    let clef_width = CLEF_GAPS.0 + ctx.fonts.music.advance(glyph);
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(x + CLEF_GAPS.0, y_of(top, position)),
        scale: 1.0,
        color: ColorToken::Notation,
    });
    if key_drawn_by_measure {
        return;
    }
    if let Some(key_signature) = KeySigLayout::plain(clef, key, false, ctx) {
        key_signature.draw_at(x + clef_width + KEY_GAPS.0, top, ctx, ops);
    }
}

/// Room a tab staff's system start takes: the TAB clef, then the key signature unless the
/// first measure draws it (a key change).
pub(crate) fn tab_prefix_width(key: i8, key_drawn_by_measure: bool, ctx: &Context<'_>) -> f32 {
    let clef = ctx.staff.clef_width(&ctx.fonts.music);
    if key_drawn_by_measure {
        // The measure keeps the gap before its key signature itself.
        return clef;
    }
    match KeySigLayout::plain(Clef::Treble, key, true, ctx) {
        Some(key_signature) => clef + KEY_GAPS.0 + key_signature.width + KEY_GAPS.1,
        None => ctx.staff.prefix_width(&ctx.fonts.music),
    }
}

/// Draws the TAB clef and, unless the first tab-only measure draws its own, the key
/// signature, at the start of a system whose left edge is `x`.
pub(crate) fn draw_tab_staff_start(
    x: f32,
    top: f32,
    key: i8,
    key_drawn_by_measure: bool,
    show_key: bool,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    ctx.staff.draw_clef(x, top, &ctx.fonts.music, ops);
    if !show_key || key_drawn_by_measure {
        return;
    }
    if let Some(key_signature) = KeySigLayout::plain(Clef::Treble, key, true, ctx) {
        let at = x + ctx.staff.clef_width(&ctx.fonts.music) + KEY_GAPS.0;
        key_signature.draw_at(at, top, ctx, ops);
    }
}

/// Where a chord's stem goes.
#[derive(Debug, Clone, Copy)]
pub(super) struct Stem {
    pub(super) up: bool,
    pub(super) x: f32,
    /// The end at the noteheads.
    pub(super) from: f32,
    /// The free end (at the beam or flag).
    pub(super) to: f32,
}

/// Draws one measure of notation on the staff whose top line is at `top`. Returns the
/// highest point of each item (heads, stems and marks), in the order of `placed`, so the
/// marks above the staff can clear high notes. `show_brush` draws the brush arrow here;
/// with a tab below it is drawn there instead (Guitar Pro draws it on the tab only).
/// `right` is where the measure ends (a bend on its last note reaches towards it), unless
/// its string is in `bend_to_next`: then the line goes on to the next measure's first note,
/// drawn with the barline's links.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_measure(
    placed: &[BeamPlan<'_>],
    top: f32,
    right: f32,
    show_brush: bool,
    bend_to_next: u32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> Vec<f32> {
    let mut ceilings = vec![f32::MAX; placed.len()];
    let groups = beam_groups(placed);
    let mut stems: Vec<Option<Stem>> = vec![None; placed.len()];
    let mut beamed = vec![false; placed.len()];

    // Beamed groups share a direction and a (horizontal) beam line.
    for group in &groups {
        let chords: Vec<(usize, &Chord)> = group
            .iter()
            .filter_map(|&i| chord_at(placed, i).map(|c| (i, c)))
            .collect();
        let up = chords
            .iter()
            .find_map(|(_, c)| c.stem_up)
            .unwrap_or_else(|| mean_position(chords.iter().map(|(_, c)| *c)) < MIDDLE as f32);
        let beam_y = chords.iter().map(|(_, c)| free_end(c, up, top)).fold(
            if up { f32::MAX } else { f32::MIN },
            |a, b| {
                if up { a.min(b) } else { a.max(b) }
            },
        );
        // Beyond two beams the stems grow by the room each further beam takes, so a stack
        // of 64ths' beams stays clear of the heads.
        let levels = chords.iter().map(|(_, c)| c.beams()).max().unwrap_or(0);
        let engraving = ctx.fonts.music.engraving();
        let extra = f32::from(levels.saturating_sub(2))
            * (engraving.beam_thickness + engraving.beam_spacing);
        let beam_y = if up { beam_y - extra } else { beam_y + extra };
        // Grace notes before a chord inside the group sit under the beam: it rises over
        // their stems (those before the first chord stand left of it).
        let stack = f32::from(levels) * engraving.beam_thickness
            + f32::from(levels.saturating_sub(1)) * engraving.beam_spacing;
        // A tremolo's strokes fit between the head nearest the beam and the beams.
        let tremolo = Glyph::Tremolo3;
        let room = {
            let bbox = ctx.fonts.music.bbox(tremolo);
            bbox.y_max - bbox.y_min + 2.0 * TREMOLO_GAP
        };
        let beam_y = chords
            .iter()
            .filter(|(_, chord)| chord.marks.tremolo.is_some())
            .filter_map(|(_, chord)| {
                let near = if up {
                    chord.heads.last()
                } else {
                    chord.heads.first()
                }?;
                let head = y_of(top, near.position);
                Some(if up {
                    head - HEAD_HALF - room - stack
                } else {
                    head + HEAD_HALF + room + stack
                })
            })
            .fold(beam_y, |a, b| if up { a.min(b) } else { a.max(b) });
        // Rests between the chords stay clear of the beam over or under them.
        let beam_y = rests_under(group, placed)
            .map(|(glyph, shift)| {
                let (rest_top, rest_bottom) = rest_ink(glyph, shift, top, ctx);
                if up {
                    rest_top - REST_BEAM_GAP - stack
                } else {
                    rest_bottom + REST_BEAM_GAP + stack
                }
            })
            .fold(beam_y, |a, b| if up { a.min(b) } else { a.max(b) });
        let beam_y = if up {
            chords
                .iter()
                .skip(1)
                .filter_map(|&(i, _)| placed.get(i)?.grace_top)
                .map(|grace| top + grace - GRACE_BEAM_GAP - stack)
                .fold(beam_y, f32::min)
        } else {
            beam_y
        };
        for &(i, chord) in &chords {
            if let Some(p) = placed.get(i) {
                let mut stem = stem_for(chord, p.x, up, top, ctx);
                stem.to = beam_y;
                if let Some(slot) = stems.get_mut(i) {
                    *slot = Some(stem);
                }
                if let Some(flag) = beamed.get_mut(i) {
                    *flag = true;
                }
            }
        }
    }
    // The other chords get their own stem (halves and shorter).
    for (i, p) in placed.iter().enumerate() {
        if let NotationItem::Chord(chord) = p.item
            && chord.value >= 2
            && stems.get(i).is_some_and(Option::is_none)
        {
            let up = chord
                .stem_up
                .unwrap_or_else(|| mean_position(std::iter::once(chord)) < MIDDLE as f32);
            let mut stem = stem_for(chord, p.x, up, top, ctx);
            stem.to = free_end(chord, up, top);
            // A flag hangs down the right of an up stem: it clears a head moved there
            // (the upper head of a second), and the parenthesis after a head.
            if up && let Some(flag) = Flag::new(chord.beams(), true) {
                let hang = -ctx.fonts.music.bbox(Glyph::Flag(flag)).y_min;
                let moved = chord
                    .heads
                    .iter()
                    .zip(chord.shifted(true))
                    .filter(|&(_, shifted)| shifted)
                    .map(|(head, _)| y_of(top, head.position) - HEAD_HALF - FLAG_GAP - hang)
                    .fold(stem.to, f32::min);
                let paren = ctx.fonts.music.bbox(Glyph::ParenthesisRight).y_max;
                let ghosts = chord
                    .heads
                    .iter()
                    .filter(|head| head.ghost || head.written_bent());
                stem.to = ghosts
                    .map(|head| y_of(top, head.position) - paren - FLAG_GAP - hang)
                    .fold(moved, f32::min);
            }
            if let Some(slot) = stems.get_mut(i) {
                *slot = Some(stem);
            }
        }
    }

    for (i, p) in placed.iter().enumerate() {
        let stem = stems.get(i).copied().flatten();
        match p.item {
            NotationItem::Rest {
                glyph,
                dots,
                on_line,
                shift,
                ..
            } => {
                // Its place on the staff moves; the staff's lines do not.
                let moved = top - *shift as f32 * 0.5;
                draw_rest(p.x, *glyph, *dots, *on_line, moved, ctx, ops);
                if *shift != 0 {
                    draw_rest_line(p.x, *glyph, *shift, top, ctx, ops);
                    if let Some(slot) = ceilings.get_mut(i) {
                        *slot = rest_ink(*glyph, *shift, top, ctx).0;
                    }
                }
            }
            NotationItem::Chord(chord) => {
                let up = stem.is_none_or(|s| s.up);
                let flagged = !beamed.get(i).copied().unwrap_or(false);
                let flag = stem
                    .filter(|stem| stem.up && flagged)
                    .and_then(|stem| Some((stem, Flag::new(chord.beams(), true)?)))
                    .map(|(stem, flag)| {
                        let flag = ctx.fonts.music.bbox(Glyph::Flag(flag));
                        Point::new(stem.x + flag.x_max, stem.to - flag.y_min)
                    });
                draw_heads(p.x, chord, up, flag, top, ctx, ops);
                let mut highest = marks::draw_articulations(chord, p.x, stem, top, ctx, ops);
                if let Some(head) = chord.heads.last() {
                    highest = highest.min(y_of(top, head.position) - 0.5);
                }
                if let Some(stem) = stem {
                    highest = highest.min(stem.to.min(stem.from));
                }
                if let Some(slot) = ceilings.get_mut(i) {
                    *slot = highest;
                }
                if show_brush {
                    marks::draw_brush(chord, p.x, top, ctx, ops);
                }
                marks::draw_arpeggio(chord, p.x, top, ctx, ops);
                if let Some(stem) = stem {
                    ops.push(DrawOp::Line {
                        from: Point::new(stem.x, stem.from),
                        to: Point::new(stem.x, stem.to),
                        thickness: ctx.fonts.music.engraving().stem_thickness,
                        color: ColorToken::Notation,
                    });
                    let unbeamed = !beamed.get(i).copied().unwrap_or(false);
                    if unbeamed && let Some(flag) = Flag::new(chord.beams(), stem.up) {
                        let half = ctx.fonts.music.engraving().stem_thickness / 2.0;
                        ops.push(DrawOp::Glyph {
                            glyph: Glyph::Flag(flag),
                            at: Point::new(stem.x - half, stem.to),
                            scale: 1.0,
                            color: ColorToken::Notation,
                        });
                    }
                }
            }
        }
    }
    for group in &groups {
        draw_beams(group, placed, &stems, ctx, ops);
    }
    super::tuplets::draw_tuplets(placed, &stems, top, ops);
    draw_ties(placed, &stems, top, ctx, ops);
    marks::draw_links(placed, &stems, top, right, bend_to_next, ctx, ops);
    draw_string_numbers(placed, top, ctx, ops);
    draw_pick_slides(placed, top, ctx, ops);
    ceilings
}

/// Circled string numbers above or below the staff: low notes take them above the staff,
/// high notes below, as Guitar Pro writes them.
fn draw_string_numbers(
    placed: &[BeamPlan<'_>],
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    for p in placed {
        let NotationItem::Chord(chord) = p.item else {
            continue;
        };
        for (number, y) in string_number_spots(chord) {
            let from = ops.len();
            draw_circled_symbol(&number.to_string(), p.x, top + y, NUMBER_RADIUS, ctx, ops);
            tag(ops, from, MarkKind::StringNumber, Some(number), p.x, top);
        }
    }
}

/// Where a chord's circled string numbers go, as (number, middle below the staff's top
/// line): all in one stack beyond the chord's outermost head, above the staff for a low chord
/// and below it for a high one, in the strings' order with the highest string on top.
pub(crate) fn string_number_spots(chord: &Chord) -> Vec<(u8, f32)> {
    /// The first circle's middle above the top line, and below the bottom line.
    const ABOVE: f32 = 2.4;
    const BELOW: f32 = 1.5;
    /// From a head's middle to the middle of a circle beyond it.
    const FROM_HEAD: f32 = 1.35;
    /// From one circle's middle to the next one's.
    const STEP: f32 = 2.0 * NUMBER_RADIUS + 0.2;
    let height = super::staff().height();
    let mut numbers: Vec<u8> = chord
        .heads
        .iter()
        .filter_map(|head| head.string_number)
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    let numbered = chord
        .heads
        .iter()
        .filter(|head| head.string_number.is_some());
    // The middle of the numbered heads decides the side.
    let up = numbered.fold(0_i32, |sum, head| {
        sum.saturating_add(head.position).saturating_sub(MIDDLE)
    }) <= 0;
    let highest = chord
        .heads
        .last()
        .map_or(0.0, |head| y_of(0.0, head.position));
    let lowest = chord
        .heads
        .first()
        .map_or(height, |head| y_of(0.0, head.position));
    // The highest string's circle; the others follow under it.
    let first = if up {
        (-ABOVE).min(highest - FROM_HEAD) - STEP * numbers.len().saturating_sub(1) as f32
    } else {
        (height + BELOW).max(lowest + FROM_HEAD)
    };
    numbers
        .into_iter()
        .enumerate()
        .map(|(index, number)| (number, first + STEP * index as f32))
        .collect()
}

/// A wavy line from a pick-slide note's head to the next chord's head on the same staff.
fn draw_pick_slides(placed: &[BeamPlan<'_>], top: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
    let font = &ctx.fonts.music;
    for (index, p) in placed.iter().enumerate() {
        let NotationItem::Chord(chord) = p.item else {
            continue;
        };
        let Some(head) = chord.heads.iter().find(|head| head.pick_slide) else {
            continue;
        };
        let width = font.advance(chord.head_glyph(head));
        let start = p.x + width / 2.0 + 0.15;
        let (end, target) = match placed.get(index.saturating_add(1)) {
            Some(next) => match next.item {
                NotationItem::Chord(next_chord) => {
                    let next_head = next_chord
                        .heads
                        .iter()
                        .find(|next_head| next_head.string == head.string)
                        .or_else(|| next_chord.heads.first());
                    let Some(next_head) = next_head else {
                        continue;
                    };
                    (
                        next.x - font.advance(next_chord.head_glyph(next_head)) / 2.0 - 0.15,
                        y_of(top, next_head.position),
                    )
                }
                NotationItem::Rest { .. } => (next.x - 1.0, y_of(top, head.position)),
            },
            None => (start + 2.0, y_of(top, head.position)),
        };
        if end > start {
            // The scrape follows the pitch change, so it slants like the reference.
            let from = Point::new(start, y_of(top, head.position));
            draw_slanted_wiggle(from, Point::new(end, target), 0.16, 0.45, ops);
        }
    }
}

pub(super) fn chord_at<'m>(placed: &[BeamPlan<'m>], index: usize) -> Option<&'m Chord> {
    match placed.get(index)?.item {
        NotationItem::Chord(chord) => Some(chord),
        NotationItem::Rest { .. } => None,
    }
}

/// The average staff position of the chords' noteheads.
fn mean_position<'c>(chords: impl Iterator<Item = &'c Chord>) -> f32 {
    let (sum, count) = chords
        .flat_map(|c| c.heads.iter())
        .fold((0.0_f32, 0.0_f32), |(sum, count), h| {
            (sum + h.position as f32, count + 1.0)
        });
    if count > 0.0 {
        sum / count
    } else {
        MIDDLE as f32
    }
}

/// Where a chord's stem would end on its own: an octave beyond the outermost head, but at
/// least at the middle line.
fn free_end(chord: &Chord, up: bool, top: f32) -> f32 {
    let middle = y_of(top, MIDDLE);
    if up {
        let highest = chord.heads.last().map_or(MIDDLE, |h| h.position);
        (y_of(top, highest) - STEM_LENGTH).min(middle)
    } else {
        let lowest = chord.heads.first().map_or(MIDDLE, |h| h.position);
        (y_of(top, lowest) + STEM_LENGTH).max(middle)
    }
}

/// The stem's x and its end at the noteheads, from the notehead's stem anchors.
fn stem_for(chord: &Chord, x: f32, up: bool, top: f32, ctx: &Context<'_>) -> Stem {
    if chord.slash {
        // The stem leaves the slash at its end on the stem's side: the upper right end
        // for a stem up, the lower left end for a stem down.
        let y = y_of(top, MIDDLE);
        let half = SLASH_HALF;
        return if up {
            Stem {
                up,
                x: x + half,
                from: y - half,
                to: 0.0,
            }
        } else {
            Stem {
                up,
                x: x - half,
                from: y + half,
                to: 0.0,
            }
        };
    }
    let font = &ctx.fonts.music;
    let glyph = chord
        .heads
        .first()
        .map_or(Glyph::NoteheadBlack, |h| chord.head_glyph(h));
    let width = font.advance(glyph);
    let left = x - width / 2.0;
    let half = font.engraving().stem_thickness / 2.0;
    if up {
        let (ax, ay) = font.anchor(glyph, "stemUpSE").unwrap_or((width, 0.168));
        let lowest = chord.heads.first().map_or(MIDDLE, |h| h.position);
        Stem {
            up,
            x: left + ax - half,
            from: y_of(top, lowest) - ay,
            to: 0.0,
        }
    } else {
        let (ax, ay) = font.anchor(glyph, "stemDownNW").unwrap_or((0.0, -0.168));
        let highest = chord.heads.last().map_or(MIDDLE, |h| h.position);
        Stem {
            up,
            x: left + ax + half,
            from: y_of(top, highest) - ay,
            to: 0.0,
        }
    }
}

/// A rhythm slash centered on (`x`, `y`), rising to the right: a thick stroke, or for a
/// half or whole note (`hollow`) its outline, as Guitar Pro writes them.
pub(crate) fn draw_rhythm_slash(x: f32, y: f32, hollow: bool, ops: &mut Vec<DrawOp>) {
    let (low, high) = (
        Point::new(x - SLASH_HALF, y + SLASH_HALF),
        Point::new(x + SLASH_HALF, y - SLASH_HALF),
    );
    if !hollow {
        ops.push(DrawOp::Line {
            from: low,
            to: high,
            thickness: SLASH_THICKNESS,
            color: ColorToken::Notation,
        });
        return;
    }
    // The outline of the same stroke: its two long sides and its flat ends.
    let side = SLASH_THICKNESS * 0.75;
    let shift = |point: Point, dx: f32| Point::new(point.x + dx, point.y);
    let corners = [
        shift(low, -side),
        shift(high, -side),
        shift(high, side),
        shift(low, side),
    ];
    for (&from, &to) in corners.iter().zip(corners.iter().cycle().skip(1)) {
        ops.push(DrawOp::Line {
            from,
            to,
            thickness: SLASH_OUTLINE,
            color: ColorToken::Notation,
        });
    }
}

/// A fingering sign beside a chord: its left and right end from the chord's middle, and
/// its baseline below the staff's top line.
pub(super) struct FingerSpot {
    sign: &'static str,
    /// Whose finger it is, and the note's string.
    kind: MarkKind,
    string: Option<u8>,
    pub(super) left: f32,
    right: f32,
    baseline: f32,
}

/// Where a chord's fingering signs go: each just left of its head and accidental, and
/// further left where another head, accidental or sign of the chord is in the way.
pub(super) fn finger_spots(chord: &Chord, up: bool, ctx: &Context<'_>) -> Vec<FingerSpot> {
    let fingered = |head: &super::Head| head.finger_left.is_some() || head.finger_right.is_some();
    if !chord.heads.iter().any(fingered) {
        return Vec::new();
    }
    let font = &ctx.fonts.music;
    let head_width = chord
        .heads
        .iter()
        .map(|head| font.advance(chord.head_glyph(head)))
        .fold(0.0, f32::max);
    let shift = chord.second_shift(head_width, font);
    let (second_left, _) = chord.second_reach(shift, up);
    let paren = |head: &super::Head| {
        if head.ghost || head.written_bent() {
            paren_room(font)
        } else {
            0.0
        }
    };
    let chord_paren = chord.heads.iter().map(paren).fold(0.0, f32::max);
    let chord_left = -head_width / 2.0 - second_left - chord_paren - chord.tremolo_room(up);
    let shifted = chord.shifted(up);
    let (offsets, _) = chord.accidental_columns(font);
    // What the signs keep clear of: left, right, top, bottom.
    let mut taken: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut edges = Vec::with_capacity(chord.heads.len());
    for (index, head) in chord.heads.iter().enumerate() {
        const HEAD_HALF: f32 = 0.5;
        let y = y_of(0.0, head.position);
        let width = font.advance(chord.head_glyph(head));
        let moved = match shifted.get(index) {
            Some(true) if up => shift,
            Some(true) => -shift,
            _ => 0.0,
        };
        let left = moved - width / 2.0 - paren(head);
        taken.push((left, moved + width / 2.0, y - HEAD_HALF, y + HEAD_HALF));
        let mut edge = left.min(chord_left);
        if let Some(accidental) = head.accidental {
            let gap = offsets.get(index).copied().flatten();
            let right = chord_left - gap.unwrap_or(ACCIDENTAL_GAP);
            edge = right - font.advance(accidental);
            let bbox = font.bbox(accidental);
            taken.push((edge, right, y - bbox.y_max, y - bbox.y_min));
        }
        edges.push(edge);
    }
    let cap = ctx.fonts.text.cap_height * super::FINGER_SIZE;
    let mut spots = Vec::new();
    for (head, edge) in chord.heads.iter().zip(edges) {
        let y = y_of(0.0, head.position);
        let (high, low) = (y - cap / 2.0, y + cap / 2.0);
        let mut right = edge - super::FINGER_GAP;
        let signs = [
            (head.finger_left, MarkKind::FingerLeft),
            (head.finger_right, MarkKind::FingerRight),
        ];
        for (sign, kind) in signs {
            let Some(sign) = sign else { continue };
            let width = ctx.fonts.text.width(sign, super::FINGER_SIZE);
            while let Some(&(left, _, _, _)) = taken.iter().find(|&&(left, end, top, bottom)| {
                left < right && end > right - width && top < low && bottom > high
            }) {
                right = left - super::FINGER_GAP;
            }
            let left = right - width;
            taken.push((left, right, high, low));
            spots.push(FingerSpot {
                sign,
                kind,
                string: head.string,
                left,
                right,
                baseline: low,
            });
            right = left - super::FINGER_GAP;
        }
    }
    spots
}

/// Noteheads (seconds side by side), ledger lines, accidentals and dots, these clear of a
/// `flag` whose lower right end is given.
fn draw_heads(
    x: f32,
    chord: &Chord,
    up: bool,
    flag: Option<Point>,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    if chord.slash {
        draw_rhythm_slash(x, y_of(top, MIDDLE), chord.value <= 2, ops);
        return;
    }
    let font = &ctx.fonts.music;
    let engraving = font.engraving();
    let shifted = chord.shifted(up);
    // Accidentals stand left of the whole chord (also of a head moved left of a
    // down-stem), in columns when they are close.
    let head_width = chord
        .heads
        .iter()
        .map(|head| font.advance(chord.head_glyph(head)))
        .fold(0.0, f32::max);
    let (second_left, _) = chord.second_reach(chord.second_shift(head_width, font), up);
    let chord_paren = if chord
        .heads
        .iter()
        .any(|head| head.ghost || head.written_bent())
    {
        paren_room(font)
    } else {
        0.0
    };
    let chord_left = x - head_width / 2.0 - second_left - chord_paren - chord.tremolo_room(up);
    let (accidental_offsets, _) = chord.accidental_columns(font);
    for (index, head) in chord.heads.iter().enumerate() {
        let glyph = chord.head_glyph(head);
        let width = font.advance(glyph);
        let shift = if shifted.get(index).copied().unwrap_or(false) {
            let by = chord.second_shift(head_width, font);
            if up { by } else { -by }
        } else {
            0.0
        };
        let left = x - width / 2.0 + shift;
        let y = y_of(top, head.position);
        // Ledger lines between the staff and the note.
        for position in ledger_positions(head.position) {
            let ly = y_of(top, position);
            ops.push(DrawOp::Line {
                from: Point::new(left - engraving.leger_line_extension, ly),
                to: Point::new(left + width + engraving.leger_line_extension, ly),
                thickness: engraving.leger_line_thickness,
                color: ColorToken::Staff,
            });
        }
        if let Some(color) = head.highlight {
            let (beside, above) = crate::highlights::NOTE_PAD;
            ops.push(DrawOp::Rect {
                rect: crate::Rect {
                    origin: Point::new(left - beside, y - HEAD_HALF - above),
                    width: width + 2.0 * beside,
                    height: 2.0 * (HEAD_HALF + above),
                },
                color: ColorToken::Highlight(color),
            });
        }
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(left, y),
            scale: 1.0,
            color: ColorToken::Notation,
        });
        // A ghost note's head in parentheses (and a tied note bent into, as Guitar Pro writes
        // it); its accidental and dots move out of the way.
        if head.ghost || head.written_bent() {
            let (open, close) = (Glyph::ParenthesisLeft, Glyph::ParenthesisRight);
            ops.push(DrawOp::Glyph {
                glyph: open,
                // By its outline, as the closing one: the glyph may reach past its advance.
                at: Point::new(left - PAREN_GAP - font.bbox(open).x_max, y),
                scale: 1.0,
                color: ColorToken::Notation,
            });
            ops.push(DrawOp::Glyph {
                glyph: close,
                at: Point::new(left + width + PAREN_GAP - font.bbox(close).x_min, y),
                scale: 1.0,
                color: ColorToken::Notation,
            });
        }
        if let Some(accidental) = head.accidental {
            let right = accidental_offsets
                .get(index)
                .copied()
                .flatten()
                .unwrap_or(ACCIDENTAL_GAP);
            let accidental_x = chord_left - right - font.advance(accidental);
            ops.push(DrawOp::Glyph {
                glyph: accidental,
                at: Point::new(accidental_x, y),
                scale: 1.0,
                color: ColorToken::Notation,
            });
        }
    }
    for finger in finger_spots(chord, up, ctx) {
        let from = ops.len();
        ops.push(DrawOp::Text {
            text: finger.sign.to_owned(),
            at: Point::new(x + finger.right, top + finger.baseline),
            size: super::FINGER_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::End,
            color: ColorToken::Notation,
        });
        tag(ops, from, finger.kind, finger.string, x, top);
    }
    // The dots: one column right of the whole chord (also of a head moved right of an
    // up-stem), one dot per space (see `Chord::dot_positions`).
    if chord.dots > 0 {
        let (_, second_right) = chord.second_reach(chord.second_shift(head_width, font), up);
        let start = x + head_width / 2.0 + second_right + chord_paren + DOT_GAP;
        let half = font.bbox(Glyph::AugmentationDot).y_max;
        let start = flag
            .filter(|flag| {
                let mut dots = chord.dot_positions().into_iter();
                dots.any(|position| y_of(top, position) - half < flag.y)
            })
            .map_or(start, |flag| start.max(flag.x + 0.1));
        for position in chord.dot_positions() {
            let mut dot_x = start;
            for _ in 0..chord.dots {
                draw_dot(dot_x, y_of(top, position), ctx, ops);
                dot_x += font.advance(Glyph::AugmentationDot) + DOT_GAP;
            }
        }
    }
}

/// Gap between a ghost note's head and its parentheses.
const PAREN_GAP: f32 = 0.2;

/// Room one parenthesis of a ghost note takes beside the head.
pub(crate) fn paren_room(font: &crate::metrics::MusicFont) -> f32 {
    let bbox = font.bbox(Glyph::ParenthesisLeft);
    font.advance(Glyph::ParenthesisLeft)
        .max(bbox.x_max - bbox.x_min.min(0.0))
        + PAREN_GAP
}

fn draw_dot(x: f32, y: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
    let dot = Glyph::AugmentationDot;
    ops.push(DrawOp::Glyph {
        glyph: dot,
        at: Point::new(x, y + ctx.fonts.music.bbox(dot).middle_above_origin()),
        scale: 1.0,
        color: ColorToken::Notation,
    });
}

/// A rest: the whole rest hangs from the fourth line, the half rest sits on the middle
/// line, the others are centered on the staff.
fn draw_rest(
    x: f32,
    glyph: Glyph,
    dots: u8,
    on_line: bool,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let font = &ctx.fonts.music;
    let bbox = font.bbox(glyph);
    let y = match glyph {
        Glyph::RestWhole if on_line => y_of(top, MIDDLE),
        Glyph::RestWhole => y_of(top, MIDDLE + 2),
        Glyph::RestHalf => y_of(top, MIDDLE),
        _ => y_of(top, MIDDLE) + bbox.middle_above_origin(),
    };
    let left = x - (bbox.x_min + bbox.x_max) / 2.0;
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(left, y),
        scale: 1.0,
        color: ColorToken::Notation,
    });
    let mut dot_x = left + font.advance(glyph) + DOT_GAP;
    for _ in 0..dots {
        draw_dot(dot_x, y_of(top, MIDDLE + 1), ctx, ops);
        dot_x += font.advance(Glyph::AugmentationDot) + DOT_GAP;
    }
}

/// The line a whole or half rest hangs from or stands on, when `shift` takes it off the staff.
fn draw_rest_line(
    x: f32,
    glyph: Glyph,
    shift: i32,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let position = match glyph {
        Glyph::RestWhole => (MIDDLE + 2).saturating_add(shift),
        Glyph::RestHalf => MIDDLE.saturating_add(shift),
        _ => return,
    };
    if (0..=8).contains(&position) {
        return;
    }
    let engraving = ctx.fonts.music.engraving();
    let half = ctx.fonts.music.advance(glyph) / 2.0 + engraving.leger_line_extension;
    let y = y_of(top, position);
    ops.push(DrawOp::Line {
        from: Point::new(x - half, y),
        to: Point::new(x + half, y),
        thickness: engraving.leger_line_thickness,
        color: ColorToken::Staff,
    });
}

/// The rests between the first and the last chord of a beamed `group`, and how far each is
/// moved.
fn rests_under<'p>(
    group: &[usize],
    placed: &'p [BeamPlan<'_>],
) -> impl Iterator<Item = (Glyph, i32)> + 'p {
    let first = group.first().copied().unwrap_or(0);
    let last = group.last().copied().unwrap_or(0);
    placed
        .iter()
        .take(last)
        .skip(first)
        .filter_map(|p| match p.item {
            NotationItem::Rest { glyph, shift, .. } => Some((*glyph, *shift)),
            NotationItem::Chord(_) => None,
        })
}

/// The top and the bottom of a rest's ink, `shift` staff positions above its usual place.
fn rest_ink(glyph: Glyph, shift: i32, top: f32, ctx: &Context<'_>) -> (f32, f32) {
    let bbox = ctx.fonts.music.bbox(glyph);
    let half = (bbox.y_max - bbox.y_min) / 2.0;
    let (low, high) = super::rest_span(glyph);
    let center = low.saturating_add(high) as f32 / 2.0 + shift as f32;
    let middle = top + 4.0 - center * 0.5;
    (middle - half, middle + half)
}
