//! Painting ornaments that sit on or above one note: number, mask, slashes, accents,
//! vibrato, beats and bends.

use super::symbols::{
    CIRCLE_RADIUS, MAX_WIGGLES, QUARTER_ELLIPSE, arrow_base, draw_arrowhead, draw_circled_symbol,
    draw_horizontal_wiggle, draw_tap_arc, draw_tremolo_strokes,
};
use super::{Fret, LINE_THICKNESS, MASK_PAD, SLASH_GAP, SLASH_REACH};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, Rect, TextAnchor, TextFont};
use crate::glyph::Glyph;
use crate::measure::ReleaseSpan;
use gscore_model::{AccentKind, BendKind, HarmonicKind, MarkKind, Ornament, Vibrato};

// Rows above the staff, measured up from the top line. Measure numbers take the band up
// to about 1.6 staff spaces, so ornaments start above it and never collide with them.
/// Baseline of the lowest lane: accents, staccato, trill, tap, "PH" (stacked upwards from
/// here when a column has several, see [`LaneMark`]).
const ACCENT_LANE: f32 = 2.2;
/// Middle of a vibrato wiggle.
const WIGGLE_CENTER: f32 = 3.0;
/// Where a vibrato starts before its note and stops before the next one.
pub(crate) const WIGGLE_INSET: (f32, f32) = (0.3, 1.0);
/// Shortest vibrato line.
const WIGGLE_MIN: f32 = 1.2;
/// Length of one slight-vibrato half wave and one wide-vibrato stroke.
const WIGGLE_STEP: (f32, f32) = (0.45, 0.7);
/// A vibrato's stroke: bolder than the other lines, as engraved wiggles are (the SMuFL
/// wiggle glyphs are about a fifth of a space thick).
const WIGGLE_THICKNESS: f32 = 0.22;
/// How much higher a vibrato goes over a note bent up: above the bend's arrow and label.
pub(crate) const VIBRATO_OVER_BEND: f32 = 1.4;
/// How far above its lane line a vibrato, a trill or a whammy line reaches (its top).
pub(crate) const LANE_REACH: f32 = WIGGLE_CENTER + 0.5;
/// How far above the tab an up-bend's arrow and label reach.
pub(crate) const BEND_REACH: f32 = 2.2 + 0.5 + 0.85;
/// How far above its lane line a vibrato over a bend reaches (its top).
pub(crate) const BENT_VIBRATO_REACH: f32 = WIGGLE_CENTER + VIBRATO_OVER_BEND + 0.45;
/// Gap between a bend's arrow and the next note: room for half a two-digit fret and the
/// arrowhead, so the arrow rising past the strings above never runs through the next
/// beat's numbers there (a bend on the B string before a note on the high E).
pub(crate) const BEND_END_GAP: f32 = 1.5;
/// How far above the tab a bend's arrow tip stands.
const BEND_TIP_ABOVE: f32 = 2.2;
/// Gap between a number and where its bend's curve leaves it.
const BEND_LEAVE: f32 = 0.15;
/// Shortest bend, from the number to the arrow.
const BEND_MIN: f32 = 1.5;
/// Room between a bend's arrowhead and its dashed hold line.
const HOLD_GAP: f32 = 0.4;
/// Shortest hold line worth drawing.
const HOLD_MIN: f32 = 0.6;

/// How a bend arrow starts (see [`Fret::draw_held_bend`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BendStart {
    /// At a note struck at its own pitch, then bent up.
    Struck,
    /// At a note picked already bent: straight up from its number.
    PreBent,
    /// At a tied note already bent this far (quarter tones), going on from before it.
    GoesOn(i16),
}

impl Fret {
    /// Draws the number (with its mask and inline slide slashes). A note without a number
    /// (a hidden tie, or under a slash) shows nothing.
    pub(crate) fn draw(&self, x: f32, top: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        if self.text.is_empty() {
            return;
        }
        let size = ctx.options.fret_size;
        let line_y = top + ctx.staff.line_y(self.line);
        let cap = ctx.fonts.text.cap_height * size;
        // Hide the staff line behind the number.
        ops.push(DrawOp::Rect {
            rect: Rect {
                origin: Point::new(
                    x - self.width / 2.0 - MASK_PAD.0,
                    line_y - cap / 2.0 - MASK_PAD.1,
                ),
                width: self.width + 2.0 * MASK_PAD.0,
                height: cap + 2.0 * MASK_PAD.1,
            },
            color: ColorToken::Paper,
        });
        ops.push(DrawOp::Text {
            text: self.text.clone(),
            at: Point::new(x, line_y + cap / 2.0),
            size,
            font: ctx.options.fret_font(),
            anchor: TextAnchor::Middle,
            color: ColorToken::FretNumber,
        });
        self.draw_side_slashes(x, line_y, cap, ops);
        if self.marks.left_hand_tap {
            draw_tap_arc(x - self.width / 2.0 - MASK_PAD.0, line_y, cap, ops);
        }
        if let Some(speed) = self.marks.tremolo {
            draw_tremolo_strokes(x, line_y + cap / 2.0, speed.strokes(), ops);
        }
    }

    /// The steep slashes of slides in and out, just outside the number.
    fn draw_side_slashes(&self, x: f32, line_y: f32, cap: f32, ops: &mut Vec<DrawOp>) {
        let half = self.width / 2.0;
        let top = line_y - cap / 2.0;
        let bottom = line_y + cap / 2.0;
        let near = half + SLASH_GAP;
        let far = near + SLASH_REACH;
        let slash = |from: Point, to: Point, ops: &mut Vec<DrawOp>| {
            ops.push(DrawOp::Line {
                from,
                to,
                thickness: LINE_THICKNESS,
                color: ColorToken::Notation,
            });
        };
        if self.marks.slides_in_from_above() {
            slash(Point::new(x - far, top), Point::new(x - near, bottom), ops);
        }
        if self.marks.slides_in_from_below() {
            slash(Point::new(x - far, bottom), Point::new(x - near, top), ops);
        }
        if self.marks.slides_out_downwards() {
            slash(Point::new(x + near, top), Point::new(x + far, bottom), ops);
        }
        if self.marks.slides_out_upwards() {
            slash(Point::new(x + near, bottom), Point::new(x + far, top), ops);
        }
    }

    /// Draws the ornaments that sit above the staff (or above the note). `span_end` is
    /// where the note's space ends: the next column, or the end of the measure. With a
    /// notation staff, accents, staccato and tremolo picking are written by its heads
    /// instead, as in Guitar Pro.
    /// `shares_release`: a higher string of the chord is let down alike and draws the
    /// release for both.
    pub(crate) fn draw_above(
        &self,
        x: f32,
        span_end: f32,
        top: f32,
        shares_release: bool,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        if self.tie_destination {
            // A bend on a tied note (up or let down) is part of a bend arrow, which the
            // measure draws (see `MeasureLayout::bend_arrows`).
            return;
        }
        // The marks of the lowest lane (accents, staccato, trill, tap, ...) are drawn once
        // for the whole column, stacked (see `draw_lane_stack`).
        // A bend up or a pre-bend is a bend arrow, which the measure draws over
        // the whole held note (see `MeasureLayout::bend_arrows`).
        if let Some(bend) = self.marks.bend
            && bend.kind == BendKind::Release
            && !shares_release
        {
            // Let down from a bent pitch, as Guitar Pro writes a release: its amount
            // over the tab, and one line falling from there to just over the number.
            let tip = Point::new(x, top - BEND_TIP_ABOVE);
            self.bend_label(bend.quarter_tones, x, tip, top, ops);
            let release = ReleaseSpan {
                from_x: x,
                to_x: span_end,
                value: 0,
                hold_end: span_end,
            };
            self.draw_fall(x, tip, release, bend.quarter_tones, top, ctx, ops);
        }
    }

    /// Where a bend's curve leaves the number at `x`: right of it (past a slide's slash out
    /// of it, for a bend that slides out after it), a little above its middle.
    pub(crate) fn bend_start(&self, x: f32, top: f32, ctx: &Context<'_>) -> Point {
        let cap = ctx.fonts.text.cap_height * ctx.options.fret_size;
        let slash = if self.marks.slides_out_downwards() || self.marks.slides_out_upwards() {
            SLASH_GAP + SLASH_REACH
        } else {
            0.0
        };
        Point::new(
            x + self.width / 2.0 + BEND_LEAVE + slash,
            top + ctx.staff.line_y(self.line) - cap * 0.3,
        )
    }

    /// The line that joins a chord's numbers bent alike to the one bend drawn for them
    /// all, from the top one (this): straight down from where its curve leaves, at `x`
    /// past the widest of the numbers, to the level of the lowest one's (on `low_line`).
    pub(crate) fn draw_bend_joint(
        &self,
        x: f32,
        low_line: usize,
        top: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let start = self.bend_start(x, top, ctx);
        let cap = ctx.fonts.text.cap_height * ctx.options.fret_size;
        let low = top + ctx.staff.line_y(low_line) - cap * 0.3;
        ops.push(DrawOp::Line {
            from: Point::new(start.x, low),
            to: start,
            thickness: LINE_THICKNESS,
            color: ColorToken::Notation,
        });
    }

    /// Whether this note starts a bend arrow: a bend up, or a pre-bend.
    pub(crate) fn starts_bend_arrow(&self) -> bool {
        self.marks
            .bend
            .is_some_and(|bend| bend.kind == BendKind::Up)
    }

    /// Draws the bend arrow of a held note that starts or goes on at this note (at `x`):
    /// rising to just before `peak_x`, where the bend reaches its highest (`reach`, in
    /// quarter tones, the label), then a dashed hold line at the arrowhead's height to just
    /// before `hold_end`, where the held note ends. `start` is how it starts: a pre-bend
    /// rises straight up at its number, and a tied note that only holds the bent pitch
    /// (after a system break) draws just the hold line, labelled at its start. A `release`
    /// lets the bend down after the hold line: one line falls over the tied notes that
    /// release it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_held_bend(
        &self,
        x: f32,
        peak_x: f32,
        hold_end: f32,
        reach: i16,
        start: BendStart,
        release: Option<ReleaseSpan>,
        top: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let right = ctx.options.page_width - ctx.options.margin_right;
        let tip = match start {
            BendStart::Struck => draw_bend(x, peak_x, top, self, reach, ctx, ops),
            BendStart::PreBent => Some(draw_prebend(x, top, self, reach, ctx, ops)),
            BendStart::GoesOn(from) => {
                // Left of the number in parentheses (or of where the hidden one is).
                let start_x = if self.text.is_empty() {
                    x - BEND_END_GAP
                } else {
                    x - self.width / 2.0 - 0.2
                };
                if from < reach {
                    // Still rising: from low over the staff up into the arrowhead.
                    let tip_x = (peak_x - BEND_END_GAP).max(start_x + BEND_MIN).min(right);
                    let tip = Point::new(tip_x, top - 2.2);
                    let base = arrow_base(tip, true);
                    let start = Point::new(start_x, top - 0.6);
                    ops.push(DrawOp::Curve {
                        from: start,
                        to: base,
                        control1: Point::new(
                            start.x + (base.x - start.x) * QUARTER_ELLIPSE,
                            start.y,
                        ),
                        control2: Point::new(base.x, base.y + (start.y - base.y) * QUARTER_ELLIPSE),
                        thickness: LINE_THICKNESS,
                        color: ColorToken::Notation,
                    });
                    draw_arrowhead(tip, true, ops);
                    self.bend_label(reach, x, tip, top, ops);
                    Some(tip)
                } else {
                    // Held at the bent pitch: the hold line alone, its amount at its start.
                    let tip = Point::new(start_x, top - 2.2);
                    let from = ops.len();
                    ops.push(DrawOp::Text {
                        text: bend_label(reach),
                        at: Point::new(start_x, tip.y - 0.5),
                        size: super::AMOUNT_SIZE,
                        font: TextFont::Regular,
                        anchor: TextAnchor::Start,
                        color: ColorToken::Annotation,
                    });
                    self.tag(MarkKind::Bend, from, x, top, ops);
                    Some(Point::new(start_x - HOLD_GAP, tip.y))
                }
            }
        };
        let Some(tip) = tip else {
            return;
        };
        let Some(release) = release else {
            let end_x = (hold_end - BEND_END_GAP).min(right);
            if end_x > tip.x + HOLD_GAP + HOLD_MIN {
                super::lines::draw_dashes(
                    tip.x + HOLD_GAP,
                    end_x,
                    tip.y,
                    ColorToken::Notation,
                    ops,
                );
            }
            return;
        };
        // Held until the release starts, then one line falls over the notes releasing it:
        // to just over the number when it is let down all the way, else as far down as
        // it is let, its amount beside the arrow.
        // Right at the peak, the line falls from the arrow's tip.
        let fall_x = if release.from_x <= tip.x + BEND_END_GAP + 0.01 {
            tip.x
        } else {
            release.from_x.min(right)
        };
        if fall_x > tip.x + HOLD_GAP + HOLD_MIN {
            super::lines::draw_dashes(tip.x + HOLD_GAP, fall_x, tip.y, ColorToken::Notation, ops);
        }
        self.draw_fall(x, Point::new(fall_x, tip.y), release, reach, top, ctx, ops);
    }

    /// Draws the fall of a bend let down: from `start` (on the hold line, or the arrow's
    /// tip) down into an arrow just before `release.to_x`, to just over the number when let
    /// down all the way, else as far as it is let (of `reach`), its amount beside the arrow
    /// and a hold line on while tied notes hold that pitch.
    #[allow(clippy::too_many_arguments)]
    fn draw_fall(
        &self,
        x: f32,
        start: Point,
        release: ReleaseSpan,
        reach: i16,
        top: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let right = ctx.options.page_width - ctx.options.margin_right;
        let tip = start;
        let size = ctx.options.fret_size;
        let number_top =
            top + ctx.staff.line_y(self.line) - ctx.fonts.text.cap_height * size / 2.0 - 0.3;
        let share = if reach > 0 {
            f32::from(release.value.clamp(0, reach)) / f32::from(reach)
        } else {
            0.0
        };
        let end_x = (release.to_x - BEND_END_GAP)
            .max(start.x + BEND_MIN)
            .min(right);
        let low = number_top + (tip.y - number_top) * share;
        // Room for the arrowhead under the hold line, however little it is let down.
        let low = low.max(tip.y + 0.9);
        let end = Point::new(end_x, low);
        let base = arrow_base(end, false);
        ops.push(DrawOp::Curve {
            from: start,
            to: base,
            control1: Point::new(start.x + (base.x - start.x) * QUARTER_ELLIPSE, start.y),
            control2: Point::new(base.x, base.y + (start.y - base.y) * QUARTER_ELLIPSE),
            thickness: LINE_THICKNESS,
            color: ColorToken::Notation,
        });
        draw_arrowhead(end, false, ops);
        if release.value > 0 {
            // Its amount inside the curve, left of the arrow, clear of the next number.
            let from = ops.len();
            ops.push(DrawOp::Text {
                text: bend_label(release.value),
                at: Point::new(end.x - 0.35, end.y + 0.15),
                size: super::AMOUNT_SIZE,
                font: TextFont::Regular,
                anchor: TextAnchor::End,
                color: ColorToken::Annotation,
            });
            self.tag(MarkKind::Release, from, x, top, ops);
            // Held there while tied notes go on.
            let hold_x = (release.hold_end - BEND_END_GAP).min(right);
            let dash_from = end.x + HOLD_GAP;
            if hold_x > dash_from + HOLD_MIN {
                super::lines::draw_dashes(dash_from, hold_x, end.y, ColorToken::Notation, ops);
            }
        }
    }
}

/// A mark in the lowest lane above the tab (or above a notation staff shown without a
/// tab). A column carrying several stacks them upwards in this order, the staccato dot
/// nearest the staff, so none is drawn over another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LaneMark {
    Staccato,
    Accent,
    HeavyAccent,
    /// A pinch harmonic's "PH".
    Pinch,
    /// A pick slide's "P.S.".
    PickSlide,
    /// A left-hand tap's circled "T".
    Tap,
    Trill,
    /// A mordent or a turn.
    Ornament(Ornament),
}

/// Gap between two marks stacked in the lane.
const LANE_STACK_GAP: f32 = 0.3;
/// Gap between the top of the lane's marks and a vibrato over them.
const VIBRATO_OVER_MARKS: f32 = 0.25;
/// How far below its middle line a vibrato wiggle reaches.
const WIGGLE_HALF: f32 = 0.5;

impl LaneMark {
    fn kind(self) -> MarkKind {
        match self {
            LaneMark::Staccato => MarkKind::Staccato,
            LaneMark::Accent | LaneMark::HeavyAccent => MarkKind::Accent,
            LaneMark::Pinch => MarkKind::PinchHarmonic,
            LaneMark::PickSlide => MarkKind::PickSlide,
            LaneMark::Tap => MarkKind::TapTab,
            LaneMark::Trill => MarkKind::TrillTab,
            LaneMark::Ornament(_) => MarkKind::OrnamentTab,
        }
    }

    /// How far its ink reaches below and above its lane line.
    fn extent(self, ctx: &Context<'_>) -> (f32, f32) {
        let cap = ctx.fonts.text.cap_height;
        let height = |glyph: Glyph| {
            let bbox = ctx.fonts.music.bbox(glyph);
            bbox.y_max - bbox.y_min
        };
        match self {
            LaneMark::Staccato => {
                let half = height(Glyph::AugmentationDot) / 2.0;
                (half, half)
            }
            LaneMark::Accent => (0.0, height(Glyph::AccentAbove)),
            LaneMark::HeavyAccent => (0.0, height(Glyph::MarcatoBelow)),
            LaneMark::Pinch => (0.0, cap * PINCH_SIZE),
            LaneMark::PickSlide => (0.0, cap * PICK_SLIDE_SIZE),
            LaneMark::Tap => (CIRCLE_RADIUS, CIRCLE_RADIUS),
            LaneMark::Trill => (0.0, height(Glyph::Trill)),
            LaneMark::Ornament(ornament) => {
                let (glyph, scale) = ornament_sign(ornament);
                (0.0, height(glyph) * scale)
            }
        }
    }

    /// Draws the mark centered on `x` on its lane line `lane` (a page y).
    fn draw(self, x: f32, lane: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        let text = |text: &str, size: f32, font: TextFont, color: ColorToken| DrawOp::Text {
            text: text.to_owned(),
            at: Point::new(x, lane),
            size,
            font,
            anchor: TextAnchor::Middle,
            color,
        };
        match self {
            LaneMark::Staccato => {
                let glyph = Glyph::AugmentationDot;
                let bbox = ctx.fonts.music.bbox(glyph);
                // The dot's middle on the lane line.
                ops.push(DrawOp::Glyph {
                    glyph,
                    at: Point::new(
                        x - (bbox.x_min + bbox.x_max) / 2.0,
                        lane + bbox.middle_above_origin(),
                    ),
                    scale: 1.0,
                    color: ColorToken::Notation,
                });
            }
            // The music font's signs, as large as by the noteheads.
            LaneMark::Accent => {
                draw_glyph_centered(Glyph::AccentAbove, x, lane, 1.0, ctx, ops);
            }
            // Guitar Pro writes a heavy accent as a downward wedge.
            LaneMark::HeavyAccent => {
                draw_glyph_centered(Glyph::MarcatoBelow, x, lane, 1.0, ctx, ops);
            }
            // Guitar Pro labels a pinch harmonic "PH" above the staff.
            LaneMark::Pinch => ops.push(text(
                "PH",
                PINCH_SIZE,
                TextFont::Regular,
                ColorToken::Notation,
            )),
            LaneMark::PickSlide => ops.push(text(
                "P.S.",
                PICK_SLIDE_SIZE,
                TextFont::Regular,
                ColorToken::Annotation,
            )),
            LaneMark::Tap => draw_circled_symbol("T", x, lane, CIRCLE_RADIUS, ctx, ops),
            LaneMark::Trill => draw_glyph_centered(Glyph::Trill, x, lane, 1.0, ctx, ops),
            LaneMark::Ornament(ornament) => {
                let (glyph, scale) = ornament_sign(ornament);
                draw_glyph_centered(glyph, x, lane, scale, ctx, ops);
            }
        }
    }
}

/// The sign of a mordent or turn and its size: a mordent's is wide, and drawn smaller to
/// stay over its own note.
pub(crate) fn ornament_sign(ornament: Ornament) -> (Glyph, f32) {
    const MORDENT_SCALE: f32 = 0.8;
    match ornament {
        Ornament::UpperMordent => (Glyph::UpperMordent, MORDENT_SCALE),
        Ornament::LowerMordent => (Glyph::LowerMordent, MORDENT_SCALE),
        Ornament::Turn => (Glyph::Turn, 1.0),
        Ornament::InvertedTurn => (Glyph::InvertedTurn, 1.0),
    }
}

const PINCH_SIZE: f32 = 1.15;
const PICK_SLIDE_SIZE: f32 = 1.15;

/// The lane marks of a column's notes, lowest first, each once. `articulations`: whether
/// accents and staccato go in the lane (without a notation staff, which otherwise writes
/// them by its heads); `only_pinch`: just the pinch harmonic's label (above a notation
/// staff shown without a tab, whose notation writes the others).
pub(crate) fn lane_marks<'a>(
    frets: impl IntoIterator<Item = &'a Fret>,
    articulations: bool,
    only_pinch: bool,
) -> Vec<LaneMark> {
    let mut marks = Vec::new();
    for fret in frets {
        if fret.tie_destination {
            continue;
        }
        let note = &fret.marks;
        if note
            .harmonic
            .is_some_and(|harmonic| harmonic.kind == HarmonicKind::Pinch)
        {
            marks.push(LaneMark::Pinch);
        }
        if only_pinch {
            continue;
        }
        if articulations {
            match note.accent {
                Some(AccentKind::Normal) => marks.push(LaneMark::Accent),
                Some(AccentKind::Heavy) => marks.push(LaneMark::HeavyAccent),
                None => {}
            }
            if note.staccato {
                marks.push(LaneMark::Staccato);
            }
        }
        // Guitar Pro writes `tr` above the tab too (and above the notation staff, which
        // the notation draws itself).
        if note.trill.is_some() {
            marks.push(LaneMark::Trill);
        }
        if let Some(ornament) = note.ornament {
            marks.push(LaneMark::Ornament(ornament));
        }
        if note.left_hand_tap {
            marks.push(LaneMark::Tap);
        }
        if note.pick_slide.is_some() {
            marks.push(LaneMark::PickSlide);
        }
    }
    marks.sort();
    marks.dedup();
    marks
}

/// The lane line of each of `marks` above `top`, stacked from the lowest lane up: as far
/// above `top` as each line is.
fn lane_lines(marks: &[LaneMark], ctx: &Context<'_>) -> Vec<f32> {
    let mut lines = Vec::with_capacity(marks.len());
    let mut above_previous: Option<f32> = None;
    for mark in marks {
        let (below, above) = mark.extent(ctx);
        let line = match above_previous {
            None => ACCENT_LANE,
            Some(previous_top) => previous_top + LANE_STACK_GAP + below,
        };
        lines.push(line);
        above_previous = Some(line + above);
    }
    lines
}

/// Draws a column's lane marks at `x`, stacked above `top` (the tab's top line, or the
/// lane line of a notation staff without a tab).
pub(crate) fn draw_lane_stack(
    x: f32,
    top: f32,
    marks: &[LaneMark],
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    for (mark, line) in marks.iter().zip(lane_lines(marks, ctx)) {
        let from = ops.len();
        mark.draw(x, top - line, ctx, ops);
        crate::movable::tag(ops, from, mark.kind(), None, x, top);
    }
}

/// How far above `top` the stacked lane marks reach (their top); 0 without any.
pub(crate) fn lane_stack_reach(marks: &[LaneMark], ctx: &Context<'_>) -> f32 {
    marks
        .iter()
        .zip(lane_lines(marks, ctx))
        .map(|(mark, line)| line + mark.extent(ctx).1)
        .fold(0.0, f32::max)
}

/// How much higher a vibrato goes over lane marks reaching `reach` above the lane line,
/// so its wiggle passes over them.
pub(crate) fn vibrato_lift(reach: f32) -> f32 {
    if reach <= 0.0 {
        return 0.0;
    }
    (reach + VIBRATO_OVER_MARKS - (WIGGLE_CENTER - WIGGLE_HALF)).max(0.0)
}

/// Draws a vibrato above the notes from the one at `x` to the end of their space,
/// `span_end`: from just before the note, or from `from`, to just before the next note,
/// or to `to` (a barline it goes on over).
pub(crate) fn draw_vibrato_span(
    x: f32,
    from: Option<f32>,
    span_end: f32,
    to: Option<f32>,
    top: f32,
    vibrato: Vibrato,
    ops: &mut Vec<DrawOp>,
) {
    // Drawn as vector strokes rather than SMuFL wiggle glyphs, so the golden SVG shows
    // them even where the music font is not installed.
    let center_y = top - WIGGLE_CENTER;
    let start = from.unwrap_or(x - WIGGLE_INSET.0);
    let end = to.unwrap_or(span_end - WIGGLE_INSET.1);
    let width = (end - start).max(WIGGLE_MIN);
    let (step_length, amplitude) = match vibrato {
        Vibrato::Slight => (WIGGLE_STEP.0, 0.2),
        Vibrato::Wide => (WIGGLE_STEP.1, 0.42),
    };
    if vibrato == Vibrato::Slight {
        draw_horizontal_wiggle(
            start,
            start + width,
            center_y,
            (amplitude, step_length),
            WIGGLE_THICKNESS,
            ops,
        );
        return;
    }
    // An even number of segments, so the line ends where it started.
    let pairs = (width / step_length / 2.0)
        .round()
        .clamp(1.0, MAX_WIGGLES / 2.0);
    let segments = (pairs * 2.0) as u16;
    let step = width / f32::from(segments);
    for segment in 0..segments {
        let from_x = start + step * f32::from(segment);
        let to_x = from_x + step;
        let rising = segment % 2 == 0;
        let (from_y, to_y) = if rising {
            (center_y + amplitude, center_y - amplitude)
        } else {
            (center_y - amplitude, center_y + amplitude)
        };
        ops.push(DrawOp::Line {
            from: Point::new(from_x, from_y),
            to: Point::new(to_x, to_y),
            thickness: WIGGLE_THICKNESS,
            color: ColorToken::Notation,
        });
    }
}

impl Fret {
    /// A bend's amount over its arrowhead at `tip`, for the note at `x`.
    fn bend_label(&self, quarter_tones: i16, x: f32, tip: Point, top: f32, ops: &mut Vec<DrawOp>) {
        let from = ops.len();
        draw_bend_label(quarter_tones, tip, ops);
        self.tag(MarkKind::Bend, from, x, top, ops);
    }

    fn tag(&self, kind: MarkKind, from: usize, x: f32, top: f32, ops: &mut Vec<DrawOp>) {
        let string = crate::movable::string_of(self.line);
        crate::movable::tag(ops, from, kind, string, x, top);
    }
}

/// A bend's amount over its arrowhead at `tip`.
fn draw_bend_label(quarter_tones: i16, tip: Point, ops: &mut Vec<DrawOp>) {
    ops.push(DrawOp::Text {
        text: bend_label(quarter_tones),
        at: Point::new(tip.x, tip.y - 0.5),
        size: super::AMOUNT_SIZE,
        font: TextFont::Regular,
        anchor: TextAnchor::Middle,
        color: ColorToken::Annotation,
    });
}

/// Draws a bend up from the number at `x` to an arrow just before `span_end`, as Guitar
/// Pro does: the curve spans the note's length and the arrow rises above the staff, its
/// amount (`quarter_tones`) over it. Returns the arrow's tip, if it is drawn.
fn draw_bend(
    x: f32,
    span_end: f32,
    top: f32,
    fret: &Fret,
    quarter_tones: i16,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> Option<Point> {
    let start = fret.bend_start(x, top, ctx);
    let right = ctx.options.page_width - ctx.options.margin_right;
    let end_x = (span_end - BEND_END_GAP).max(start.x + BEND_MIN).min(right);
    if end_x <= start.x {
        return None;
    }
    let end = Point::new(end_x, top - BEND_TIP_ABOVE);
    // A quarter ellipse: it leaves the number level and enters the arrowhead's base
    // straight up, at a right angle to the base.
    let base = arrow_base(end, true);
    ops.push(DrawOp::Curve {
        from: start,
        to: base,
        control1: Point::new(start.x + (base.x - start.x) * QUARTER_ELLIPSE, start.y),
        control2: Point::new(base.x, base.y + (start.y - base.y) * QUARTER_ELLIPSE),
        thickness: LINE_THICKNESS,
        color: ColorToken::Notation,
    });
    draw_arrowhead(end, true, ops);
    fret.bend_label(quarter_tones, x, end, top, ops);
    Some(end)
}

/// Draws a pre-bend, as Guitar Pro does: the string is bent before it is picked, so the
/// arrow rises straight up from the number, with how far it is bent above it.
fn draw_prebend(
    x: f32,
    top: f32,
    fret: &Fret,
    quarter_tones: i16,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> Point {
    let size = ctx.options.fret_size;
    let line_y = top + ctx.staff.line_y(fret.line);
    let cap = ctx.fonts.text.cap_height * size;
    let tip = Point::new(x, top - 2.2);
    let base = arrow_base(tip, true);
    let from_y = line_y - cap / 2.0 - 0.3;
    if from_y > base.y {
        ops.push(DrawOp::Line {
            from: Point::new(x, from_y),
            to: base,
            thickness: LINE_THICKNESS,
            color: ColorToken::Notation,
        });
    }
    draw_arrowhead(tip, true, ops);
    fret.bend_label(quarter_tones, x, tip, top, ops);
    tip
}

/// A short human-readable name for how far a bend reaches, in steps: "1/4", "1/2",
/// "3/4", "full", "1 1/4" and so on (a quarter tone is a quarter step).
pub(crate) fn bend_label(quarter_tones: i16) -> String {
    if quarter_tones <= 0 {
        return "bend".to_owned();
    }
    if quarter_tones == 4 {
        return "full".to_owned();
    }
    let whole = quarter_tones.checked_div(4).unwrap_or(0);
    let part = match quarter_tones.checked_rem(4).unwrap_or(0) {
        1 => "1/4",
        2 => "1/2",
        3 => "3/4",
        _ => "",
    };
    match (whole, part) {
        (0, part) => part.to_owned(),
        (whole, "") => whole.to_string(),
        (whole, part) => format!("{whole} {part}"),
    }
}

/// Draws a music glyph horizontally centered on `x` with its bottom at `bottom`.
pub(super) fn draw_glyph_centered(
    glyph: Glyph,
    x: f32,
    bottom: f32,
    scale: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let bbox = ctx.fonts.music.bbox(glyph);
    let width = (bbox.x_max - bbox.x_min) * scale;
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(
            x - width / 2.0 - bbox.x_min * scale,
            bottom + bbox.y_min * scale,
        ),
        scale,
        color: ColorToken::Notation,
    });
}
