//! Marks by a notation chord's heads: accents and staccato opposite the stem, tremolo
//! strokes through the stem, an arrow before a brushed chord, slurs for hammer-ons, pull-offs
//! and beat-level legato, and lines for slides. Ghost-note parentheses are drawn with the
//! heads (`draw::draw_heads`), since they move the accidentals.

use crate::movable;
use gscore_model::MarkKind;
use gscore_model::{AccentKind, SlideKind, StrokeDirection};

use super::draw::{Stem, draw_slur_arc, draw_tie_curve, y_of};
use super::{BeamPlan, Chord, Head, NotationItem};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::glyph::Glyph;
use crate::ornaments::{
    CIRCLE_RADIUS, NUMBER_RADIUS, draw_arrowhead, draw_circled_symbol, draw_vertical_wiggle,
};

/// Distance from a notehead's middle to an accent beside it: half the head and a gap.
const HEAD_CLEARANCE: f32 = 0.9;
/// Gap between two stacked marks.
const MARK_GAP: f32 = 0.25;
/// How far accents keep off the staff.
const STAFF_CLEARANCE: f32 = 0.5;
/// How far an accent under the staff reaches below its bottom line: it is one space high.
pub(crate) const ACCENT_BELOW_STAFF: f32 = STAFF_CLEARANCE + 1.02;
/// Thickness of slide lines and the brush arrow.
const LINE_THICKNESS: f32 = 0.13;
/// Brush arrow: gap to the chord, how far it reaches past the outer heads, its shortest
/// length, and the arrowhead's length and half width.
const BRUSH_GAP: f32 = 0.5;
const BRUSH_OVERHANG: f32 = 0.6;
const BRUSH_MIN: f32 = 2.0;
const ARROW: (f32, f32) = (0.7, 0.3);
/// Room the brush arrow takes left of the chord.
pub(super) const BRUSH_ROOM: f32 = BRUSH_GAP + ARROW.1 + 0.2;
/// Arpeggio arrow: gap to the chord, how far it reaches past the outer heads, its shortest
/// length, and the wiggle's amplitude and step.
const ARPEGGIO_GAP: f32 = 0.45;
const ARPEGGIO_OVERHANG: f32 = 0.6;
const ARPEGGIO_MIN: f32 = 2.0;
const ARPEGGIO_AMPLITUDE: f32 = 0.16;
const ARPEGGIO_STEP: f32 = 0.45;
/// Room the arpeggio arrow takes left of the chord.
pub(super) const ARPEGGIO_ROOM: f32 = ARPEGGIO_GAP + ARPEGGIO_AMPLITUDE + 0.3;
/// Baseline of the `tr` and the circled T above a chord.
const UPPER_LANE: f32 = 2.2;
/// Gap between a chord's highest ink and a trill or tap above it.
const ORNAMENT_GAP: f32 = 0.3;
/// Slides into and out of a note: length and drop of the line, and its gap to the head.
const SLIDE_REACH: f32 = 0.9;
const SLIDE_DROP: f32 = 0.5;
const SLIDE_GAP: f32 = 0.2;
/// How far a slide fragment at a system break rises or falls on each side, so it is seen
/// against a staff line.
const SLIDE_FRAGMENT_RISE: f32 = 0.25;
/// Room a slide into or out of a note takes beside the head.
pub(super) const SLIDE_ROOM: f32 = SLIDE_REACH + SLIDE_GAP;
/// A beat-level legato slur: distance from the outer heads and extra arch over the run.
const LEGATO_CLEARANCE: f32 = 0.8;
const LEGATO_ARCH: f32 = 0.8;

/// Draws the chord's accent and staccato opposite its stem (above a stemless chord) and its
/// tremolo strokes. Returns the highest point drawn, for the lanes above the staff.
pub(super) fn draw_articulations(
    chord: &Chord,
    x: f32,
    stem: Option<Stem>,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> f32 {
    let font = &ctx.fonts.music;
    let mut highest = f32::MAX;
    let below = stem.is_some_and(|stem| stem.up);
    let (Some(lowest), Some(high)) = (chord.heads.first(), chord.heads.last()) else {
        return highest;
    };
    let staff_bottom = top + 4.0;
    let mut put = |kind: MarkKind, glyph: Glyph, y: f32, ops: &mut Vec<DrawOp>| {
        let bbox = font.bbox(glyph);
        let from = ops.len();
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(x - (bbox.x_min + bbox.x_max) / 2.0, y),
            scale: 1.0,
            color: ColorToken::Notation,
        });
        movable::tag(ops, from, kind, None, x, top);
        // Glyph boxes have y up; the drawing has y down.
        highest = highest.min(y - bbox.y_max);
    };
    if below {
        let mut cursor = y_of(top, lowest.position) + HEAD_CLEARANCE;
        if chord.marks.staccato {
            let glyph = Glyph::StaccatoBelow;
            let height = font.bbox(glyph).y_max - font.bbox(glyph).y_min;
            let middle = y_of(top, lowest.position) + 1.0;
            let y = in_space(middle, top, true) - height / 2.0;
            put(MarkKind::Staccato, glyph, y, ops);
            cursor = y + height + MARK_GAP;
        }
        if let Some(accent) = chord.marks.accent {
            let glyph = match accent {
                AccentKind::Normal => Glyph::AccentBelow,
                AccentKind::Heavy => Glyph::MarcatoBelow,
            };
            put(
                MarkKind::Accent,
                glyph,
                cursor.max(staff_bottom + STAFF_CLEARANCE),
                ops,
            );
        }
    } else {
        let mut cursor = y_of(top, high.position) - HEAD_CLEARANCE;
        if chord.marks.staccato {
            let glyph = Glyph::StaccatoAbove;
            let height = font.bbox(glyph).y_max - font.bbox(glyph).y_min;
            let middle = y_of(top, high.position) - 1.0;
            let y = in_space(middle, top, false) + height / 2.0;
            put(MarkKind::Staccato, glyph, y, ops);
            cursor = y - height - MARK_GAP;
        }
        if let Some(accent) = chord.marks.accent {
            let glyph = match accent {
                AccentKind::Normal => Glyph::AccentAbove,
                AccentKind::Heavy => Glyph::MarcatoAbove,
            };
            put(
                MarkKind::Accent,
                glyph,
                cursor.min(top - STAFF_CLEARANCE),
                ops,
            );
        }
    }
    if let Some(speed) = chord.marks.tremolo {
        let glyph = match speed.strokes() {
            1 => Glyph::Tremolo1,
            2 => Glyph::Tremolo2,
            _ => Glyph::Tremolo3,
        };
        let bbox = font.bbox(glyph);
        // On the stem between the heads and the beam (from the head nearest the stem's
        // end: a spread chord's stem runs past its other heads), or above a stemless head.
        let (stem_x, middle) = match stem {
            Some(stem) => {
                // Half a head's height.
                const HEAD_HALF: f32 = 0.5;
                let near = if stem.up { high } else { lowest };
                let head = y_of(top, near.position) + if stem.up { -HEAD_HALF } else { HEAD_HALF };
                // The inside of the beams (or the flag) at the stem's end.
                let engraving = font.engraving();
                let levels = chord.beams();
                let stack = f32::from(levels) * engraving.beam_thickness
                    + f32::from(levels.saturating_sub(1)) * engraving.beam_spacing;
                let inner = if stem.up {
                    stem.to + stack
                } else {
                    stem.to - stack
                };
                (stem.x, head + (inner - head) * 0.5)
            }
            None => (x, y_of(top, high.position) - 1.6),
        };
        let y = middle + (bbox.y_min + bbox.y_max) / 2.0;
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(stem_x - (bbox.x_min + bbox.x_max) / 2.0, y),
            scale: 1.0,
            color: ColorToken::Notation,
        });
        highest = highest.min(y - bbox.y_max);
    }
    // The trill and the tap's circled T go in the lane above the staff, or higher, above
    // the chord's highest head, its up stem and the marks above it; a mordent or turn above
    // a trill, and a tap above both.
    let mut ceiling = highest.min(y_of(top, high.position) - 0.5);
    if let Some(stem) = stem.filter(|stem| stem.up) {
        ceiling = ceiling.min(stem.to.min(stem.from));
    }
    // A sharp or flat reaches higher than its head; circled string numbers stand above
    // low notes.
    for head in &chord.heads {
        if let Some(accidental) = head.accidental {
            ceiling = ceiling.min(y_of(top, head.position) - font.bbox(accidental).y_max);
        }
    }
    for (_, y) in super::draw::string_number_spots(chord) {
        ceiling = ceiling.min(top + y - NUMBER_RADIUS);
    }
    let trill = chord.marks.trill.then_some((Glyph::Trill, 1.0));
    let ornament = chord.marks.ornament.map(crate::ornaments::ornament_sign);
    let signs = [
        (trill, MarkKind::TrillStaff),
        (ornament, MarkKind::OrnamentStaff),
    ];
    for (sign, kind) in signs {
        let Some((glyph, scale)) = sign else { continue };
        let from = ops.len();
        let bbox = font.bbox(glyph);
        let bottom = (top - UPPER_LANE).min(ceiling - ORNAMENT_GAP);
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(
                x - (bbox.x_min + bbox.x_max) / 2.0 * scale,
                bottom + bbox.y_min * scale,
            ),
            scale,
            color: ColorToken::Notation,
        });
        movable::tag(ops, from, kind, None, x, top);
        ceiling = bottom - (bbox.y_max - bbox.y_min) * scale;
        highest = highest.min(ceiling);
    }
    if chord.marks.tap {
        let center = (top - UPPER_LANE).min(ceiling - ORNAMENT_GAP - CIRCLE_RADIUS);
        let from = ops.len();
        draw_circled_symbol("T", x, center, CIRCLE_RADIUS, ctx, ops);
        movable::tag(ops, from, MarkKind::TapStaff, None, x, top);
        highest = highest.min(center - CIRCLE_RADIUS);
    }
    highest
}

/// How far above the staff's top line a chord's trill, mordent or turn and tap reach, when the chord's own
/// ink (heads, an up stem, the marks above it) reaches `notes` above it; 0 without them.
pub(crate) fn ornaments_reach(chord: &Chord, notes: f32) -> f32 {
    // Bravura's trill and mordent glyphs are 1.6 spaces tall.
    const TRILL_HEIGHT: f32 = 1.6;
    let mut reach = notes;
    let mut any = false;
    if chord.marks.trill {
        reach = (reach + ORNAMENT_GAP).max(UPPER_LANE) + TRILL_HEIGHT;
        any = true;
    }
    if chord.marks.ornament.is_some() {
        reach = (reach + ORNAMENT_GAP).max(UPPER_LANE) + TRILL_HEIGHT;
        any = true;
    }
    if chord.marks.tap {
        reach = (reach + ORNAMENT_GAP).max(UPPER_LANE - CIRCLE_RADIUS) + 2.0 * CIRCLE_RADIUS;
        any = true;
    }
    if any { reach } else { 0.0 }
}

/// `y` (a staccato dot's middle, a staff space from its head) moved on to the middle of a
/// staff space when it falls on a line inside the staff, away from the head (`down` when
/// the dot is below it), so it never sits on a line.
fn in_space(y: f32, top: f32, down: bool) -> f32 {
    if y < top - 0.25 || y > top + 4.25 {
        return y;
    }
    // Space middles are at top + 0.5, 1.5, 2.5, 3.5.
    let offset = y - top - 0.5;
    let index = if down { offset.ceil() } else { offset.floor() };
    let snapped = top + 0.5 + index;
    if (top..=top + 4.0).contains(&snapped) {
        snapped
    } else {
        // Just outside the staff: half a space past the outer line.
        if down { top + 4.5 } else { top - 0.5 }
    }
}

/// How far a chord's accidentals reach left of its heads.
fn accidental_room(chord: &Chord, ctx: &Context<'_>) -> f32 {
    chord
        .heads
        .iter()
        .filter_map(|head| head.accidental)
        .map(|glyph| ctx.fonts.music.advance(glyph) + 0.25)
        .fold(0.0, f32::max)
}

/// How far a chord's fingering signs reach left of its middle; 0 without any. A beam may
/// turn its stem, and a second's head with it, so both ways count.
pub(super) fn finger_reach(chord: &Chord, ctx: &Context<'_>) -> f32 {
    [true, false]
        .into_iter()
        .flat_map(|up| super::draw::finger_spots(chord, up, ctx))
        .map(|spot| -spot.left)
        .fold(0.0, f32::max)
}

fn head_width(chord: &Chord, head: &Head, ctx: &Context<'_>) -> f32 {
    ctx.fonts.music.advance(chord.head_glyph(head))
}

/// The brush arrow before a chord: a vertical line over its heads. Guitar Pro writes a
/// brush down as an arrow pointing up, so the arrowhead is at the top for `Down`.
pub(super) fn draw_brush(
    chord: &Chord,
    x: f32,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let Some(direction) = chord.marks.brush else {
        return;
    };
    let (Some(lowest), Some(highest)) = (chord.heads.first(), chord.heads.last()) else {
        return;
    };
    let width = head_width(chord, lowest, ctx);
    let line_x = x - width / 2.0 - accidental_room(chord, ctx) - BRUSH_GAP;
    let bottom = y_of(top, lowest.position) + BRUSH_OVERHANG;
    let high = y_of(top, highest.position) - BRUSH_OVERHANG;
    let high = high.min(bottom - BRUSH_MIN);
    let from = ops.len();
    draw_arrow(line_x, high, bottom, direction == StrokeDirection::Up, ops);
    movable::tag(ops, from, MarkKind::BrushStaff, None, x, top);
}

/// The arpeggio's wavy arrow before a chord. A roll down is drawn as an arrow pointing up,
/// as Guitar Pro does for both the brush and the arpeggio.
pub(super) fn draw_arpeggio(
    chord: &Chord,
    x: f32,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let Some(direction) = chord.marks.arpeggio else {
        return;
    };
    let (Some(lowest), Some(highest)) = (chord.heads.first(), chord.heads.last()) else {
        return;
    };
    let width = head_width(chord, lowest, ctx);
    let line_x = x - width / 2.0 - accidental_room(chord, ctx) - ARPEGGIO_GAP;
    let bottom = y_of(top, lowest.position) + ARPEGGIO_OVERHANG;
    let high = y_of(top, highest.position) - ARPEGGIO_OVERHANG;
    let middle = (high + bottom) / 2.0;
    let half_length = ((bottom - high) / 2.0).max(ARPEGGIO_MIN / 2.0);
    let (high, bottom) = (middle - half_length, middle + half_length);
    let up = direction == StrokeDirection::Down;
    let head = if up { high } else { bottom };
    // Leave the arrowhead's length free at the pointing end.
    let (from, to) = if up {
        (head + ARROW.0, bottom)
    } else {
        (high, head - ARROW.0)
    };
    let drawn = ops.len();
    draw_vertical_wiggle(line_x, from, to, ARPEGGIO_AMPLITUDE, ARPEGGIO_STEP, ops);
    draw_arrowhead(Point::new(line_x, head), up, ops);
    movable::tag(ops, drawn, MarkKind::BrushStaff, None, x, top);
}

/// A vertical arrow from `high` to `low` at `x`, its head at the bottom when `down`.
pub(crate) fn draw_arrow(x: f32, high: f32, low: f32, down: bool, ops: &mut Vec<DrawOp>) {
    let (tip, base) = if down {
        (low, low - ARROW.0)
    } else {
        (high, high + ARROW.0)
    };
    let (from, to) = if down { (high, base) } else { (base, low) };
    ops.push(DrawOp::Line {
        from: Point::new(x, from),
        to: Point::new(x, to),
        thickness: LINE_THICKNESS,
        color: ColorToken::Notation,
    });
    ops.push(DrawOp::Polygon {
        points: vec![
            Point::new(x, tip),
            Point::new(x + ARROW.1, base),
            Point::new(x - ARROW.1, base),
        ],
        color: ColorToken::Notation,
    });
}

/// Slurs and slide lines from each head to the same string's head in the voice's next
/// chord, slides into and out of single heads, and one slur over each beat-level legato run.
/// A run of hammer-ons and pull-offs on one string is one slur, as Guitar Pro writes it,
/// with an H or a P over the middle of each step.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_links(
    placed: &[BeamPlan<'_>],
    stems: &[Option<Stem>],
    top: f32,
    right: f32,
    bend_to_next: u32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let chords: Vec<(usize, f32, &Chord)> = placed
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p.item {
            NotationItem::Chord(chord) => Some((i, p.x, chord)),
            NotationItem::Rest { .. } => None,
        })
        .collect();
    // The next head on `string` after chord `n`: its chord's index, x, chord and head.
    let next_on = |n: usize, string: u8| {
        chords
            .iter()
            .enumerate()
            .skip(n.saturating_add(1))
            .find_map(|(m, &(_, tx, tc))| {
                tc.heads
                    .iter()
                    .find(|h| h.string == Some(string))
                    .map(|h| (m, tx, tc, h))
            })
    };
    // Whether the head on `string` before chord `n` hammers on to it (so a run started
    // there already covers it).
    let continued = |n: usize, string: u8| {
        chords
            .get(..n)
            .unwrap_or_default()
            .iter()
            .rev()
            .find_map(|&(_, _, before)| before.heads.iter().find(|h| h.string == Some(string)))
            .is_some_and(|h| h.hammer)
    };
    for (n, &(i, x, chord)) in chords.iter().enumerate() {
        let up = stems.get(i).copied().flatten().is_none_or(|s| s.up);
        for head in &chord.heads {
            draw_slides_in_out(chord, head, x, top, ctx, ops);
            let Some(string) = head.string else { continue };
            if head.hammer && !continued(n, string) {
                // The run: this head and each next one it hammers or pulls on to.
                let mut run = vec![(x, head)];
                // The highest up-stem end (or beam) over the run: its letters stand above it.
                let stem_end = |placed_index: usize| {
                    stems
                        .get(placed_index)
                        .copied()
                        .flatten()
                        .filter(|stem| stem.up)
                        .map_or(f32::MAX, |stem| stem.to)
                };
                let mut stem_top = stem_end(i);
                let mut at = n;
                let mut current = head;
                while current.hammer {
                    let Some((m, tx, _, next)) = next_on(at, string) else {
                        break;
                    };
                    run.push((tx, next));
                    if let Some(&(placed_index, _, _)) = chords.get(m) {
                        stem_top = stem_top.min(stem_end(placed_index));
                    }
                    at = m;
                    current = next;
                }
                draw_hammer_run(&run, up, top, stem_top, ops);
            }
            let slide = head
                .slides
                .iter()
                .copied()
                .find(|s| matches!(s, SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo));
            let Some(slide) = slide else { continue };
            let Some((_, target_x, target_chord, target_head)) = next_on(n, string) else {
                continue;
            };
            let from_y = y_of(top, head.position);
            let to_y = y_of(top, target_head.position);
            if slide == SlideKind::LegatoSlideTo && !head.hammer {
                let _ = draw_slur_arc(&[(x, from_y), (target_x, to_y)], &[], up, ops);
                movable::tag_slur(ops, MarkKind::SlurStaff, Some(string), x, top);
            }
            let from_x = x + head_width(chord, head, ctx) / 2.0 + SLIDE_GAP;
            let to_x = target_x
                - (head_width(target_chord, target_head, ctx) / 2.0
                    + accidental_room(target_chord, ctx))
                .max(finger_reach(target_chord, ctx))
                - SLIDE_GAP;
            if to_x > from_x {
                let rise = (to_y - from_y).clamp(-0.4, 0.4);
                line(from_x, from_y - rise / 2.0, to_x, to_y + rise / 2.0, ops);
            }
        }
    }
    draw_legato_runs(&chords, stems, top, ops);
    let graces: Vec<f32> = chords
        .iter()
        .map(|&(i, _, _)| placed.get(i).map_or(0.0, |p| p.grace_left))
        .collect();
    draw_bends(&chords, &graces, top, right, bend_to_next, ctx, ops);
}

/// Size of the H and P letters over a slur, and their gap to it.
const HAMMER_LETTER_SIZE: f32 = crate::ornaments::LETTER_SIZE;
const HAMMER_LETTER_GAP: f32 = 0.4;
/// Half a letter's width, with a little air.
const HAMMER_LETTER_HALF: f32 = 0.5;
/// How far above the staff (or the higher note, or the stems' ends) the letter of a slur
/// under the notes stands.
const HAMMER_LETTER_ABOVE: f32 = 0.8;
/// How far that letter reaches above what it stands over: its gap and its height.
pub(crate) const HAMMER_LETTER_REACH: f32 = HAMMER_LETTER_ABOVE + HAMMER_LETTER_SIZE * 0.75;
/// How far a run's slur usually reaches beyond its outermost head: its offset and its arch.
pub(crate) const HAMMER_SLUR_REACH: f32 = 1.0 + 1.4;
/// The same with its letters: their gap and their height.
pub(crate) const HAMMER_REACH: f32 =
    HAMMER_SLUR_REACH + HAMMER_LETTER_GAP + HAMMER_LETTER_SIZE * 0.75;

/// One slur over a run of hammer-ons and pull-offs (each head at its x, in order), with an
/// H (up) or a P (down) over the middle of each step: beyond a slur above the notes, and
/// above the notes, the staff and the stems' ends (`stem_top`, the highest up-stem end or
/// beam over the run) when the slur is under them, as Guitar Pro writes it.
fn draw_hammer_run(run: &[(f32, &Head)], up: bool, top: f32, stem_top: f32, ops: &mut Vec<DrawOp>) {
    let heads: Vec<(f32, f32)> = run
        .iter()
        .map(|&(x, head)| (x, y_of(top, head.position)))
        .collect();
    // The accidentals' outer tips, so the slur passes clear of them (left of their heads).
    let direction = if up { 1.0 } else { -1.0 };
    let accidentals: Vec<(f32, f32)> = run
        .iter()
        .filter_map(|&(x, head)| {
            let glyph = head.accidental?;
            let (above, below) = match glyph {
                Glyph::Flat => (1.75, 0.5),
                _ => (1.4, 1.4),
            };
            let reach = if up { below } else { above };
            let y = y_of(top, head.position) + direction * reach;
            // Its right and left edge.
            Some([(x - 0.8, y), (x - 1.6, y)])
        })
        .flatten()
        .collect();
    let Some(arc) = draw_slur_arc(&heads, &accidentals, up, ops) else {
        return;
    };
    if let Some(&(x, first)) = run.first() {
        movable::tag_slur(ops, MarkKind::SlurStaff, first.string, x, top);
    }
    for pair in run.windows(2) {
        let [(from_x, from), (to_x, to)] = pair else {
            continue;
        };
        let x = (from_x + to_x) / 2.0;
        // Over the slur; with the slur under the notes, over the notes and the staff, as
        // Guitar Pro writes it.
        let baseline = if arc.direction() < 0.0 {
            // Clear of the slur over the letter's whole width.
            arc.outermost(x - HAMMER_LETTER_HALF, x + HAMMER_LETTER_HALF) - HAMMER_LETTER_GAP
        } else {
            let highest = y_of(top, from.position.max(to.position)) - 0.5;
            highest.min(top).min(stem_top) - HAMMER_LETTER_ABOVE
        };
        let letter = if to.pitch < from.pitch { "P" } else { "H" };
        let start = ops.len();
        ops.push(DrawOp::Text {
            text: letter.to_owned(),
            at: Point::new(x, baseline),
            size: HAMMER_LETTER_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        });
        movable::tag(ops, start, MarkKind::HammerStaff, from.string, *from_x, top);
    }
}

/// The least distance from a bent note to its bend's small note.
const BEND_REACH: f32 = 3.0;
/// How far before the next note (or the end of the note's room) a bend's small note goes.
const BEND_TARGET_LEAD: f32 = 1.2;
/// How far a bend line keeps from the heads it joins.
const BEND_LINE_GAP: f32 = 0.3;
/// A bend's small note: its size against a normal head.
const BEND_TARGET_SCALE: f32 = 0.7;
/// A bend line: how far its peak rises above the higher of its ends, and where the peak
/// lies, as a share of the way from the lower end.
const BEND_PEAK_RISE: f32 = 1.3;
const BEND_PEAK_AT: f32 = 0.25;
/// Room a bend takes right of its head, up to the next note (its small note before that,
/// with the line); a bend released within its note writes two small notes.
pub(super) const BEND_ROOM: f32 = 3.8;
pub(super) const BEND_RELEASE_ROOM: f32 = 5.0;
/// How far a bend line and its peak reach above the bent pitch.
pub(crate) const BEND_LINE_REACH: f32 = BEND_PEAK_RISE + 0.5;

/// Bends as Guitar Pro writes them on the notation staff: a line from the head over a peak
/// to a small note at the bent pitch just before the next note; a bend held into a tied note
/// goes to that note (written at the bent pitch, in parentheses, see `Head::bent_tie`), and
/// its release goes from there to a small note at the note's own pitch; a bend released
/// within one note goes up to the bent pitch and down to its own pitch again.
fn draw_bends(
    chords: &[(usize, f32, &Chord)],
    graces: &[f32],
    top: f32,
    right: f32,
    bend_to_next: u32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let font = &ctx.fonts.music;
    let half = |chord: &Chord, head: &Head| font.advance(chord.head_glyph(head)) / 2.0;
    let small_half = font.advance(Glyph::NoteheadBlack) / 2.0 * BEND_TARGET_SCALE;
    for (n, &(_, x, chord)) in chords.iter().enumerate() {
        // The small notes at the bent pitches, drawn once the chord's are all known.
        let mut targets: Vec<(f32, i32, Option<Glyph>)> = Vec::new();
        for head in &chord.heads {
            let Some(bend) = head.bend else { continue };
            let y = y_of(top, head.position);
            let next = chords
                .iter()
                .skip(n.saturating_add(1))
                .find_map(|&(_, next_x, next)| {
                    let found = next
                        .heads
                        .iter()
                        .find(|h| h.string.is_some() && h.string == head.string)?;
                    Some((next_x, next, found))
                });
            // Just before the next beat (a note on another string too: the bend lasts as
            // long as its own note), else before the measure's end.
            // Clear of the next beat's accidentals and parentheses too.
            let next_beat = chords.get(n.saturating_add(1)).map(|&(_, next_x, next)| {
                let paren = if next.heads.iter().any(|h| h.ghost || h.written_bent()) {
                    super::draw::paren_room(font)
                } else {
                    0.0
                };
                // A head moved left of a down stem (in a second) stands before the others.
                let width = next
                    .heads
                    .iter()
                    .map(|h| font.advance(next.head_glyph(h)))
                    .fold(0.0, f32::max);
                let (moved, _) = next.second_reach(next.second_shift(width, font), next.stem_up());
                let before = accidental_room(next, ctx) + paren + moved;
                // Marks before the next head start left of the head itself.
                let head = if before > 0.0 {
                    next.heads.first().map_or(0.0, |h| half(next, h)) + 0.2
                } else {
                    0.0
                };
                // Its grace notes start further left still.
                let grace = graces.get(n.saturating_add(1)).copied().unwrap_or(0.0);
                let fingers = finger_reach(next, ctx);
                let fingers = if fingers > 0.0 { fingers + 0.2 } else { 0.0 };
                next_x - (before + head).max(grace).max(fingers)
            });
            let end_x = (next_beat.unwrap_or(right) - BEND_TARGET_LEAD).max(x + BEND_REACH);
            // Where a line leaves a head (its upper right) and reaches one (its upper left).
            // Clear of the heads, with air, so the line never touches them.
            let leave = |x: f32, y: f32, half: f32| (x + half + BEND_LINE_GAP, y - 0.4);
            let reach = |x: f32, y: f32, half: f32| (x - half - BEND_LINE_GAP, y - 0.55);
            // Clear of the parentheses of a note written bent, and of the dots.
            let here = leave(
                x,
                y,
                half(chord, head)
                    + if head.written_bent() { 0.4 } else { 0.0 }
                    + f32::from(chord.dots) * 0.6,
            );
            // A slide out of a note whose bend has no small note of its own leaves from the
            // head (past its parentheses and dots).
            let paren = if head.ghost || head.written_bent() {
                super::draw::paren_room(font)
            } else {
                0.0
            };
            let head_out = x + half(chord, head) + paren + f32::from(chord.dots) * 0.6 + SLIDE_GAP;
            if head.written_bent() && !bend.from_own {
                // A tied note written where its bend starts, in parentheses: its line goes
                // to where the bend ends, over its peak if it goes further; to the next
                // note when that is written there, else to a small note.
                let end_y = y_of(top, bend.end);
                if bend.end_pitch == head.pitch && bend.peak_pitch == head.pitch {
                    draw_slides_out_from(head, head_out, y, ops);
                    continue;
                }
                let mut from = here;
                if bend.peak_pitch != head.pitch && bend.peak_pitch != bend.end_pitch {
                    let peak_x = x + (end_x - x) / 2.0;
                    let peak_y = y_of(top, bend.peak);
                    targets.push((peak_x, bend.peak, bend.peak_accidental));
                    draw_bend_line(from, reach(peak_x, peak_y, small_half), ops);
                    from = leave(peak_x, peak_y, small_half);
                }
                let goes_on = next.is_none()
                    && head.string.is_some_and(|string| {
                        bend_to_next & crate::measure::string_bit(string) != 0
                    });
                if goes_on {
                    // Over the barline to the tied note (see `draw_bend_over_barline`).
                    draw_slides_out_from(head, head_out, y, ops);
                    continue;
                }
                match next.filter(|(_, _, h)| h.bent_tie && h.pitch == bend.end_pitch) {
                    Some((next_x, next_chord, next_head)) => {
                        let there = reach(
                            next_x - accidental_room(next_chord, ctx),
                            end_y,
                            half(next_chord, next_head) + 0.4,
                        );
                        draw_bend_line(from, there, ops);
                        draw_slides_out_from(head, head_out, y, ops);
                    }
                    None => {
                        targets.push((end_x, bend.end, bend.end_accidental));
                        draw_bend_line(from, reach(end_x, end_y, small_half), ops);
                        draw_slides_out_from(head, end_x + small_half + SLIDE_GAP, end_y, ops);
                    }
                }
                continue;
            }
            match (bend.from_own, bend.ends_own, head.bent_tie) {
                // A bend up held to the end of the note.
                (true, false, _) => {
                    let goes_on = next.is_none()
                        && head.string.is_some_and(|string| {
                            bend_to_next & crate::measure::string_bit(string) != 0
                        });
                    if let Some((next_x, next_chord, next_head)) =
                        next.filter(|(_, _, h)| h.bent_tie)
                    {
                        let there = reach(
                            next_x - accidental_room(next_chord, ctx),
                            y_of(top, next_head.position),
                            half(next_chord, next_head) + 0.4,
                        );
                        draw_bend_line(here, there, ops);
                        draw_slides_out_from(head, head_out, y, ops);
                    } else if goes_on {
                        // Over the barline to the tied note it holds into (see
                        // `draw_bend_over_barline`).
                        draw_slides_out_from(head, head_out, y, ops);
                    } else {
                        let peak_y = y_of(top, bend.peak);
                        targets.push((end_x, bend.peak, bend.peak_accidental));
                        draw_bend_line(here, reach(end_x, peak_y, small_half), ops);
                        draw_slides_out_from(head, end_x + small_half + SLIDE_GAP, peak_y, ops);
                    }
                }
                // Up and down again within the note.
                (true, true, _) => {
                    let peak_x = x + (end_x - x) / 2.0;
                    let peak_y = y_of(top, bend.peak);
                    targets.push((peak_x, bend.peak, bend.peak_accidental));
                    draw_bend_line(here, reach(peak_x, peak_y, small_half), ops);
                    targets.push((end_x, bend.own, None));
                    draw_bend_line(
                        leave(peak_x, peak_y, small_half),
                        reach(end_x, y_of(top, bend.own), small_half),
                        ops,
                    );
                    let own_y = y_of(top, bend.own);
                    draw_slides_out_from(head, end_x + small_half + SLIDE_GAP, own_y, ops);
                }
                // The release of a bend held into this tied note.
                (false, true, true) => {
                    targets.push((end_x, bend.own, None));
                    draw_bend_line(here, reach(end_x, y_of(top, bend.own), small_half), ops);
                    let own_y = y_of(top, bend.own);
                    draw_slides_out_from(head, end_x + small_half + SLIDE_GAP, own_y, ops);
                }
                // Not reached: a note that starts bent is written bent (see above).
                (false, _, _) => draw_slides_out_from(head, head_out, y, ops),
            }
        }
        draw_bend_targets(&targets, top, ctx, ops);
    }
}

/// Draws a chord's small notes at its bent pitches (x, staff position, accidental): two
/// a second apart at one place stand side by side, the upper one right of the lower.
fn draw_bend_targets(
    targets: &[(f32, i32, Option<Glyph>)],
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let width = ctx.fonts.music.advance(Glyph::NoteheadBlack) * BEND_TARGET_SCALE;
    let mut sorted: Vec<(f32, i32, Option<Glyph>)> = targets.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    sorted.dedup_by(|a, b| (a.0 - b.0).abs() < 0.01 && a.1 == b.1);
    let mut moved: Vec<(f32, i32)> = Vec::new();
    for pair in sorted.windows(2) {
        if let [low, high] = pair
            && (low.0 - high.0).abs() < 0.01
            && high.1.saturating_sub(low.1) <= 1
            && !moved.contains(&(low.0, low.1))
        {
            moved.push((high.0, high.1));
        }
    }
    for &(x, position, accidental) in &sorted {
        let shift = if moved.contains(&(x, position)) {
            width
        } else {
            0.0
        };
        draw_bend_target(x + shift, position, accidental, top, ctx, ops);
    }
}

/// Draws a note's slides out from `x` (just right of its bent pitch's small note) at `y`:
/// a bend's slide out leaves from the pitch it is bent to.
fn draw_slides_out_from(head: &Head, x: f32, y: f32, ops: &mut Vec<DrawOp>) {
    for slide in &head.slides {
        match slide {
            SlideKind::OutDownwards => line(x, y, x + SLIDE_REACH, y + SLIDE_DROP, ops),
            SlideKind::OutUpwards => line(x, y, x + SLIDE_REACH, y - SLIDE_DROP, ops),
            _ => {}
        }
    }
}

/// Draws the line of a bend held into the next measure's first note on one system: from
/// the bent note over the barline to the tied note, written bent in parentheses.
pub(crate) fn draw_bend_over_barline(
    origin: BarlineEnd<'_>,
    target: BarlineEnd<'_>,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let font = &ctx.fonts.music;
    let half = |chord: &Chord, head: &Head| font.advance(chord.head_glyph(head)) / 2.0;
    let paren = |head: &Head| if head.written_bent() { 0.4 } else { 0.0 };
    let from_y = y_of(origin.top, origin.head.position);
    let to_y = y_of(target.top, target.head.position);
    let here = (
        origin.x
            + half(origin.chord, origin.head)
            + paren(origin.head)
            + f32::from(origin.chord.dots) * 0.6
            + BEND_LINE_GAP,
        from_y - 0.4,
    );
    let there = (
        target.x
            - half(target.chord, target.head)
            - 0.4
            - accidental_room(target.chord, ctx)
            - BEND_LINE_GAP,
        to_y - 0.55,
    );
    draw_bend_line(here, there, ops);
}

/// A bend's line from `from` to `to` over a peak above both: steep at the lower end,
/// gentle towards the higher one, as Guitar Pro draws it.
fn draw_bend_line(from: (f32, f32), to: (f32, f32), ops: &mut Vec<DrawOp>) {
    if to.0 <= from.0 {
        return;
    }
    let peak_y = from.1.min(to.1) - BEND_PEAK_RISE;
    let peak_x = if from.1 >= to.1 {
        from.0 + (to.0 - from.0) * BEND_PEAK_AT
    } else {
        to.0 - (to.0 - from.0) * BEND_PEAK_AT
    };
    line(from.0, from.1, peak_x, peak_y, ops);
    line(peak_x, peak_y, to.0, to.1, ops);
}

/// A bend's small note at staff position `position`, centered on `x`, with its ledger
/// lines and no stem.
fn draw_bend_target(
    x: f32,
    position: i32,
    accidental: Option<Glyph>,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let font = &ctx.fonts.music;
    let engraving = font.engraving();
    let glyph = Glyph::NoteheadBlack;
    let width = font.advance(glyph) * BEND_TARGET_SCALE;
    let left = x - width / 2.0;
    if let Some(accidental) = accidental {
        let room = font.advance(accidental) * BEND_TARGET_SCALE + 0.08;
        ops.push(DrawOp::Glyph {
            glyph: accidental,
            at: Point::new(left - room, y_of(top, position)),
            scale: BEND_TARGET_SCALE,
            color: ColorToken::Notation,
        });
    }
    for ledger in super::ledger_positions(position) {
        let ly = y_of(top, ledger);
        let reach = engraving.leger_line_extension * BEND_TARGET_SCALE;
        ops.push(DrawOp::Line {
            from: Point::new(left - reach, ly),
            to: Point::new(left + width + reach, ly),
            thickness: engraving.leger_line_thickness,
            color: ColorToken::Staff,
        });
    }
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(left, y_of(top, position)),
        scale: BEND_TARGET_SCALE,
        color: ColorToken::Notation,
    });
}

/// One end of a link that crosses a barline: a notehead in a measure.
pub(crate) struct BarlineEnd<'a> {
    /// The head's x (its chord's center).
    pub(crate) x: f32,
    /// The notation staff's top line.
    pub(crate) top: f32,
    pub(crate) chord: &'a Chord,
    pub(crate) head: &'a Head,
}

/// Draws the slur or slide line of a note that reaches into the next measure, as
/// [`draw_links`] does within one measure. On one system the link runs from head to head
/// across the barline; across a system break each side gets a short fragment instead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_barline_link(
    origin: BarlineEnd<'_>,
    target: BarlineEnd<'_>,
    same_system: bool,
    next_beat: bool,
    origin_right: f32,
    target_room: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let from_y = y_of(origin.top, origin.head.position);
    let to_y = y_of(target.top, target.head.position);
    let up = origin.chord.stem_up();
    let slide = origin
        .head
        .slides
        .iter()
        .copied()
        .find(|kind| matches!(kind, SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo));
    let slur = origin.head.hammer || slide == Some(SlideKind::LegatoSlideTo);
    let half = head_width(origin.chord, origin.head, ctx) / 2.0;
    let target_half =
        head_width(target.chord, target.head, ctx) / 2.0 + accidental_room(target.chord, ctx);
    if same_system && next_beat {
        if slur {
            let _ = draw_slur_arc(&[(origin.x, from_y), (target.x, to_y)], &[], up, ops);
            let string = origin.head.string;
            movable::tag_slur(ops, MarkKind::SlurStaff, string, origin.x, origin.top);
        }
        if slide.is_some() {
            let from_x = origin.x + half + SLIDE_GAP;
            let to_x = target.x - target_half - SLIDE_GAP;
            if to_x > from_x {
                let rise = (to_y - from_y).clamp(-0.4, 0.4);
                line(from_x, from_y - rise / 2.0, to_x, to_y + rise / 2.0, ops);
            }
        }
        return;
    }
    // At a system break, a fragment points out at the end of a line and in at the start of
    // the next; nothing runs across the gap between them. A target further on than the
    // next measure's first beat is not where the link goes: only the fragment out.
    let out = (origin.x + half + 1.2).min(origin_right - 0.2);
    let into = (target.x - target_half - 1.2).max(target_room);
    if slur {
        draw_tie_curve(origin.x + 0.15, from_y, out, from_y, up, ops);
        if next_beat {
            draw_tie_curve(into, to_y, target.x - 0.15, to_y, up, ops);
        }
    }
    if slide.is_some() {
        let rise = if to_y >= from_y {
            SLIDE_FRAGMENT_RISE
        } else {
            -SLIDE_FRAGMENT_RISE
        };
        let from_x = origin.x + half + SLIDE_GAP;
        if out > from_x {
            line(from_x, from_y - rise, out, from_y + rise, ops);
        }
        let to_x = target.x - target_half - SLIDE_GAP;
        if next_beat && to_x > into {
            line(into, to_y - rise, to_x, to_y + rise, ops);
        }
    }
}

/// The short lines of slides into and out of a note.
fn draw_slides_in_out(
    chord: &Chord,
    head: &Head,
    x: f32,
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let y = y_of(top, head.position);
    // Clear of the head's parentheses (a ghost note, or a tied note written bent).
    let paren = if head.ghost || head.written_bent() {
        super::draw::paren_room(&ctx.fonts.music)
    } else {
        0.0
    };
    let half = head_width(chord, head, ctx) / 2.0 + paren;
    let left = x - (half + accidental_room(chord, ctx)).max(finger_reach(chord, ctx)) - SLIDE_GAP;
    let dots = f32::from(chord.dots) * 0.6;
    let right = x + half + dots + SLIDE_GAP;
    // A bend's slide out goes from the bent pitch (see `draw_bends`).
    let bent_out = head.bend.is_some();
    for slide in &head.slides {
        match slide {
            SlideKind::IntoFromBelow => line(left - SLIDE_REACH, y + SLIDE_DROP, left, y, ops),
            SlideKind::IntoFromAbove => line(left - SLIDE_REACH, y - SLIDE_DROP, left, y, ops),
            SlideKind::OutDownwards | SlideKind::OutUpwards if bent_out => {}
            SlideKind::OutDownwards => line(right, y, right + SLIDE_REACH, y + SLIDE_DROP, ops),
            SlideKind::OutUpwards => line(right, y, right + SLIDE_REACH, y - SLIDE_DROP, ops),
            SlideKind::ShiftSlideTo
            | SlideKind::LegatoSlideTo
            | SlideKind::PickSlideDown
            | SlideKind::PickSlideUp => {}
        }
    }
}

fn line(from_x: f32, from_y: f32, to_x: f32, to_y: f32, ops: &mut Vec<DrawOp>) {
    ops.push(DrawOp::Line {
        from: Point::new(from_x, from_y),
        to: Point::new(to_x, to_y),
        thickness: LINE_THICKNESS,
        color: ColorToken::Notation,
    });
}

/// One slur over each run of chords in a beat-level legato, opposite the first chord's
/// stem. A run whose last chord starts a legato reaches on to the next chord.
fn draw_legato_runs(
    chords: &[(usize, f32, &Chord)],
    stems: &[Option<Stem>],
    top: f32,
    ops: &mut Vec<DrawOp>,
) {
    let active = |chord: &Chord| chord.marks.legato_origin || chord.marks.legato_destination;
    let mut n = 0;
    while let Some(&(i, _, chord)) = chords.get(n) {
        if !active(chord) {
            n = n.saturating_add(1);
            continue;
        }
        let start = n;
        let mut end = n;
        while chords
            .get(end.saturating_add(1))
            .is_some_and(|&(_, _, c)| active(c))
        {
            end = end.saturating_add(1);
        }
        let reach = match chords.get(end) {
            Some(&(_, _, last)) if last.marks.legato_origin => {
                end.saturating_add(1).min(chords.len().saturating_sub(1))
            }
            _ => end,
        };
        if reach > start {
            let below = stems.get(i).copied().flatten().is_some_and(|s| s.up);
            let run = chords.get(start..=reach).unwrap_or_default();
            let edge = |chord: &Chord| {
                let head = if below {
                    chord.heads.first()
                } else {
                    chord.heads.last()
                };
                let y = head.map_or(top + 2.0, |h| y_of(top, h.position));
                if below {
                    y + LEGATO_CLEARANCE
                } else {
                    y - LEGATO_CLEARANCE
                }
            };
            let outer = run.iter().map(|&(_, _, c)| edge(c)).fold(
                if below { f32::MIN } else { f32::MAX },
                |a, b| {
                    if below { a.max(b) } else { a.min(b) }
                },
            );
            if let (Some(&(_, from_x, first)), Some(&(_, to_x, last))) = (run.first(), run.last()) {
                let arch = if below { LEGATO_ARCH } else { -LEGATO_ARCH };
                let handle = (to_x - from_x) / 3.0;
                ops.push(DrawOp::Slur {
                    from: Point::new(from_x, edge(first)),
                    to: Point::new(to_x, edge(last)),
                    control1: Point::new(from_x + handle, outer + arch),
                    control2: Point::new(to_x - handle, outer + arch),
                    thickness: 0.2,
                    end_thickness: 0.05,
                    color: ColorToken::Notation,
                });
                movable::tag_slur(ops, MarkKind::LegatoStaff, None, from_x, top);
            }
        }
        n = end.saturating_add(1);
    }
}
