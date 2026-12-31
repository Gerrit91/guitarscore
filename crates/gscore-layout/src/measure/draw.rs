//! Drawing a laid-out measure: its notes and the ornaments that connect them.
//!
//! Kept apart from the column layout in the parent module: this file only positions and
//! paints, while `measure/mod.rs` decides the widths.

use gscore_model::{BeatIndex, Dynamic, MarkKind, SlideKind, TabRhythm};

use super::effects::LANE_CLEARANCE;
use super::{
    Column, DEAD_SLAP_HALF, Item, MEASURE_NUMBER_RISE, MIN_COLUMN_GAP, MeasureLayout, Tops,
};

use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont, mark_voice};
use crate::movable;
use crate::notation::{self, BeamPlan, Chord, Head, NotationItem};
use crate::ornaments::{self, Fret};
use crate::place::{BeatPlace, MeasurePlace};

/// Extra room before the first measure of a line when a tie arrives there from the line
/// before: its incoming arc starts in it, left of the notehead or fret number.
pub(crate) const TIE_IN_ROOM: f32 = 1.5;

/// Draws the links that continue a note across a barline: ties, and the slurs and slide
/// lines of a note that reaches into the next measure. From `origin` to `target` (the next
/// measure); within a system a link runs from note to note, across a system break short
/// fragments point out at the end of the line and in at the start of the next.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_barline_links(
    origin: &MeasureLayout,
    origin_x: f32,
    origin_stretch: f32,
    origin_tops: Tops,
    target: &MeasureLayout,
    target_x: f32,
    target_stretch: f32,
    target_tops: Tops,
    same_system: bool,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let Some(first) = target.columns.first() else {
        return;
    };
    let (origin_xs, origin_right) = origin.column_positions(origin_x, origin_stretch);
    let (target_xs, target_right) = target.column_positions(target_x, target_stretch);
    let Some(&target_first_x) = target_xs.first() else {
        return;
    };
    let font = &ctx.fonts.music;
    let thickness = font.engraving().stem_thickness;

    if let (Some(origin_top), Some(target_top)) = (origin_tops.notation, target_tops.notation) {
        for voice in 0..first.notation.len() {
            let Some(NotationItem::Chord(dest)) =
                first.notation.get(voice).and_then(Option::as_ref)
            else {
                continue;
            };
            // A tied note written at a bent pitch is reached by the bend's line instead.
            let start = ops.len();
            for head in dest.heads.iter().filter(|head| head.tied && !head.bent_tie) {
                let Some((origin_index, origin_chord, origin_head)) =
                    last_head(origin, voice, head.position)
                else {
                    continue;
                };
                let Some(&ox) = origin_xs.get(origin_index) else {
                    continue;
                };
                let up = dest.stem_up();
                let width = font.advance(origin_chord.head_glyph(origin_head));
                let from_x = ox + width / 2.0 + 0.1;
                let to_x = target_first_x - font.advance(dest.head_glyph(head)) / 2.0 - 0.1;
                let from_y = notation::y_of(origin_top, origin_head.position);
                let to_y = notation::y_of(target_top, head.position);
                if same_system {
                    notation::draw_tie_curve(from_x, from_y, to_x, to_y, up, ops);
                } else {
                    let out = (from_x + 1.2).min(origin_right - 0.2);
                    notation::draw_tie_curve(from_x, from_y, out, from_y, up, ops);
                    let into = (to_x - 1.2).max(target_x - TIE_IN_ROOM);
                    notation::draw_tie_curve(into, to_y, to_x, to_y, up, ops);
                }
            }
            mark_voice(ops, start, Some(voice), ctx);
        }
    }

    // The rhythm slash of the first beat carries the tie in slash notation too, from the
    // last slash of the measure before.
    if let (Some(origin_top), Some(target_top)) = (origin_tops.slash, target_tops.slash) {
        for voice in 0..first.slash.len() {
            let Some(NotationItem::Chord(dest)) = first.slash.get(voice).and_then(Option::as_ref)
            else {
                continue;
            };
            if !dest.heads.iter().any(|head| head.tied) {
                continue;
            }
            let Some((origin_index, _origin_chord, origin_head)) = last_slash_head(origin, voice)
            else {
                continue;
            };
            let Some(&ox) = origin_xs.get(origin_index) else {
                continue;
            };
            let start = ops.len();
            let up = dest.stem_up();
            let half = notation::SLASH_HALF;
            let from_x = ox + half + 0.1;
            let to_x = target_first_x - half - 0.1;
            let from_y = notation::y_of(origin_top, origin_head.position);
            let to_y = notation::y_of(target_top, notation::MIDDLE);
            if same_system {
                notation::draw_tie_curve(from_x, from_y, to_x, to_y, up, ops);
            } else {
                let out = (from_x + 1.2).min(origin_right - 0.2);
                notation::draw_tie_curve(from_x, from_y, out, from_y, up, ops);
                let into = (to_x - 1.2).max(target_x - TIE_IN_ROOM);
                notation::draw_tie_curve(into, to_y, to_x, to_y, up, ops);
            }
            mark_voice(ops, start, Some(voice), ctx);
        }
    }

    if origin_tops.show_tab && target_tops.show_tab {
        for item in &first.items {
            let Item::Fret(dest) = item else {
                continue;
            };
            if !dest.tie_destination {
                continue;
            }
            let Some((origin_index, source)) = last_fret(origin, dest.line) else {
                continue;
            };
            let Some(&ox) = origin_xs.get(origin_index) else {
                continue;
            };
            let start = ops.len();
            if same_system {
                ornaments::draw_tie(ox, target_first_x, origin_tops.tab, source, dest, ctx, ops);
            } else {
                let from_x = ox + source.half_width() + 0.05;
                let y = origin_tops.tab + ctx.staff.line_y(source.line);
                ornaments::draw_tie_fragment(from_x, from_x + 1.2, y, thickness, ops);
                // Up to the fret number, not through it.
                let to_x = target_first_x - dest.half_width() - 0.05;
                let target_y = target_tops.tab + ctx.staff.line_y(dest.line);
                let into = (to_x - 1.2).max(target_x - TIE_IN_ROOM);
                ornaments::draw_tie_fragment(into, to_x, target_y, thickness, ops);
            }
            mark_voice(ops, start, Some(dest.voice), ctx);
        }
    }

    // On the notation staff, a bend held into the next measure's first note (written bent,
    // in parentheses): its line runs over the barline to that note.
    if same_system
        && let (Some(origin_top), Some(target_top)) = (origin_tops.notation, target_tops.notation)
    {
        for (index, chord, head, tied_chord, tied) in
            super::held_bends::notation_bends_over_barline(origin, target)
        {
            let Some(&ox) = origin_xs.get(index) else {
                continue;
            };
            notation::draw_bend_over_barline(
                notation::BarlineEnd {
                    x: ox,
                    top: origin_top,
                    chord,
                    head,
                },
                notation::BarlineEnd {
                    x: target_first_x,
                    top: target_top,
                    chord: tied_chord,
                    head: tied,
                },
                ctx,
                ops,
            );
        }
    }

    // A bend arrow over a held note that goes on into the next measure: one arrow from the
    // bent note to where the held note's bend ends.
    if same_system && origin_tops.show_tab && target_tops.show_tab {
        for line in 0..ctx.staff.lines() {
            let Some((before, after)) = super::held_bends::bend_over_barline(origin, target, line)
            else {
                continue;
            };
            let (Some(&x), Some(fret)) = (
                origin_xs.get(before.start),
                origin.fret_at(before.start, line),
            ) else {
                continue;
            };
            use super::held_bends::{at_share, span_end};
            // The bend tops out in the note that bends furthest; the hold line runs on to
            // the end of the held note in the next measure.
            let peak_x = if after.reach > before.reach {
                at_share(&target_xs, target_right, after.peak, after.peak_share)
            } else {
                at_share(&origin_xs, origin_right, before.peak, before.peak_share)
            };
            let hold_end = span_end(&target_xs, target_right, after.last);
            let reach = before.reach.max(after.reach);
            // A release goes on from where it starts (in either measure) to its end.
            let release = after.release.map(|next| {
                let mut span = next.span(&target_xs, target_right, peak_x);
                span.to_x = target.before_next_number(&target_xs, next.last, line, span.to_x);
                if let Some(first) = before.release {
                    span.from_x = first.span(&origin_xs, origin_right, peak_x).from_x;
                }
                span
            });
            let start = ops.len();
            fret.draw_held_bend(
                x,
                peak_x,
                hold_end,
                reach,
                before.begins(),
                release,
                origin_tops.tab,
                ctx,
                ops,
            );
            mark_voice(ops, start, Some(fret.voice), ctx);
        }
    }

    // A slide, hammer-on or pick slide from the last note of a bar to the first note on the
    // same string in the next: Guitar Pro draws the link across the barline too.
    if origin_tops.show_tab && target_tops.show_tab {
        draw_tab_barline_links(
            origin,
            &origin_xs,
            origin_tops,
            origin_right,
            target,
            &target_xs,
            target_tops,
            target_x,
            same_system,
            ctx,
            ops,
        );
    }
    if let (Some(origin_top), Some(target_top)) = (origin_tops.notation, target_tops.notation) {
        let voices = target
            .columns
            .iter()
            .map(|column| column.notation.len())
            .max()
            .unwrap_or(0);
        for voice in 0..voices {
            let start = ops.len();
            draw_notation_barline_links(
                origin,
                &origin_xs,
                origin_top,
                origin_right,
                target,
                &target_xs,
                target_top,
                target_x,
                voice,
                same_system,
                ctx,
                ops,
            );
            mark_voice(ops, start, Some(voice), ctx);
        }
    }
}

/// The tab's links from the last note of each string in `origin` to the first note on that
/// string in `target`: a slide line, a hammer's slur or a pick slide's wiggle, over the
/// barline (or with a fragment at each side of a system break).
#[allow(clippy::too_many_arguments)]
fn draw_tab_barline_links(
    origin: &MeasureLayout,
    origin_xs: &[f32],
    origin_tops: Tops,
    origin_right: f32,
    target: &MeasureLayout,
    target_xs: &[f32],
    target_tops: Tops,
    target_x: f32,
    same_system: bool,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let thickness = ctx.fonts.music.engraving().stem_thickness;
    for line in 0..ctx.staff.lines() {
        // The last note on the string in this measure is the one that can reach the next
        // measure: a note with a note after it on the string slides to that one instead.
        let Some((origin_index, source)) = last_fret(origin, line) else {
            continue;
        };
        if source.tie_destination {
            continue;
        }
        let pick = source.marks.pick_slide.is_some();
        let slide = source.marks.direct_slide();
        if !pick && !source.marks.hammer && slide.is_none() {
            continue;
        }
        let Some((target_index, dest)) = first_fret(target, line) else {
            continue;
        };
        // A tie into the measure is drawn by the ties above, not as a slide.
        if dest.tie_destination {
            continue;
        }
        let (Some(&ox), Some(&tx)) = (origin_xs.get(origin_index), target_xs.get(target_index))
        else {
            continue;
        };
        // The link reaches the next measure only when its note is there at once (the
        // first beat); a note on the string further on is not where the slide goes, so the
        // line just leaves the note, as at a system break.
        let next_beat = target_index == 0;
        let start = ops.len();
        if same_system && next_beat {
            if pick {
                ornaments::draw_pick_slide(ox, tx, origin_tops.tab, source, dest, ctx, ops);
            } else {
                let below = slur_below(origin, origin_index, line, ctx);
                let after = origin_xs.get(origin_index.saturating_add(1));
                let next_x = after.copied().unwrap_or(tx);
                ornaments::draw_link(
                    ox,
                    tx,
                    next_x,
                    origin_tops.tab,
                    source,
                    dest,
                    below,
                    ctx,
                    ops,
                );
            }
            mark_voice(ops, start, Some(source.voice), ctx);
            continue;
        }
        let from_x = ox + source.half_width() + 0.05;
        let y = origin_tops.tab + ctx.staff.line_y(source.line);
        let to_x = tx - dest.half_width() - 0.05;
        let target_y = target_tops.tab + ctx.staff.line_y(dest.line);
        let out = (from_x + 1.2).min(origin_right - 0.2);
        let into = (to_x - 1.2).max(target_x - TIE_IN_ROOM);
        let slur = source.marks.hammer || slide == Some(SlideKind::LegatoSlideTo);
        if slur {
            ornaments::draw_tie_fragment(from_x, out, y, thickness, ops);
            if next_beat {
                ornaments::draw_tie_fragment(into, to_x, target_y, thickness, ops);
            }
        } else {
            let descending = matches!((source.fret, dest.fret), (Some(a), Some(b)) if b < a);
            ornaments::draw_slide_fragment(from_x, out, y, descending, ops);
            if next_beat {
                ornaments::draw_slide_fragment(into, to_x, target_y, descending, ops);
            }
        }
        mark_voice(ops, start, Some(source.voice), ctx);
    }
}

/// The notation staff's slurs and slide lines from the last note of a bar to the first
/// note on the same string in the next, across the barline.
#[allow(clippy::too_many_arguments)]
fn draw_notation_barline_links(
    origin: &MeasureLayout,
    origin_xs: &[f32],
    origin_top: f32,
    origin_right: f32,
    target: &MeasureLayout,
    target_xs: &[f32],
    target_top: f32,
    target_x: f32,
    voice: usize,
    same_system: bool,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    // The first head on each string in the next measure (a tied head is the tie's).
    let mut seen: Vec<u8> = Vec::new();
    for (target_index, column) in target.columns.iter().enumerate() {
        let Some(NotationItem::Chord(dest)) = column.notation.get(voice).and_then(Option::as_ref)
        else {
            continue;
        };
        let Some(&tx) = target_xs.get(target_index) else {
            continue;
        };
        for head in &dest.heads {
            let Some(string) = head.string else {
                continue;
            };
            if seen.contains(&string) {
                continue;
            }
            seen.push(string);
            if head.tied {
                continue;
            }
            let Some((origin_index, source_chord, source_head)) =
                last_head_on_string(origin, voice, string)
            else {
                continue;
            };
            let linked = source_head.hammer
                || source_head
                    .slides
                    .iter()
                    .any(|kind| matches!(kind, SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo));
            if !linked {
                continue;
            }
            let Some(&ox) = origin_xs.get(origin_index) else {
                continue;
            };
            notation::draw_barline_link(
                notation::BarlineEnd {
                    x: ox,
                    top: origin_top,
                    chord: source_chord,
                    head: source_head,
                },
                notation::BarlineEnd {
                    x: tx,
                    top: target_top,
                    chord: dest,
                    head,
                },
                same_system,
                target_index == 0,
                origin_right,
                target_x - TIE_IN_ROOM,
                ctx,
                ops,
            );
        }
    }
}

/// The last rhythm slash of `voice` in `measure` (its single middle-line head).
fn last_slash_head(measure: &MeasureLayout, voice: usize) -> Option<(usize, &Chord, &Head)> {
    measure
        .columns
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, column)| {
            let NotationItem::Chord(chord) = column.slash.get(voice)?.as_ref()? else {
                return None;
            };
            chord.heads.first().map(|head| (index, chord, head))
        })
}

/// The last chord of `voice` in `measure` with a notehead at `position`.
fn last_head(
    measure: &MeasureLayout,
    voice: usize,
    position: i32,
) -> Option<(usize, &Chord, &Head)> {
    measure
        .columns
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, column)| {
            let item = column.notation.get(voice)?.as_ref()?;
            let NotationItem::Chord(chord) = item else {
                return None;
            };
            chord
                .heads
                .iter()
                .find(|head| head.position == position)
                .map(|head| (index, chord, head))
        })
}

/// The last fret number on `line` in `measure`, ignoring hidden tie continuations.
/// Whether a slur from the note on tab line `line` of column `index` bows below the notes:
/// on the notation staff it bows away from the stems, and the tab's follows it, as in
/// Guitar Pro. `None` without a notation staff.
fn slur_below(
    measure: &MeasureLayout,
    index: usize,
    line: usize,
    ctx: &Context<'_>,
) -> Option<bool> {
    // Under the staff's lowest string it would run through the P.M. and let ring rows.
    if line.saturating_add(1) == ctx.staff.lines() && measure.under_staff_lanes(false) > 0 {
        return Some(false);
    }
    let string = u8::try_from(line.saturating_add(1)).ok()?;
    measure
        .columns
        .get(index)?
        .notation
        .iter()
        .flatten()
        .find_map(|item| match item {
            NotationItem::Chord(chord)
                if chord.heads.iter().any(|head| head.string == Some(string)) =>
            {
                Some(chord.stem_up())
            }
            _ => None,
        })
}

fn last_fret(measure: &MeasureLayout, line: usize) -> Option<(usize, &Fret)> {
    measure
        .columns
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, column)| {
            column.items.iter().find_map(|item| match item {
                Item::Fret(fret) if fret.line == line && !fret.tie_destination => {
                    Some((index, fret))
                }
                _ => None,
            })
        })
}

/// The first fret number on `line` in `measure` (a tie's continuation counts).
fn first_fret(measure: &MeasureLayout, line: usize) -> Option<(usize, &Fret)> {
    measure
        .columns
        .iter()
        .enumerate()
        .find_map(|(index, column)| {
            column.items.iter().find_map(|item| match item {
                Item::Fret(fret) if fret.line == line => Some((index, fret)),
                _ => None,
            })
        })
}

/// The last chord of `voice` in `measure` with a notehead on `string`.
fn last_head_on_string(
    measure: &MeasureLayout,
    voice: usize,
    string: u8,
) -> Option<(usize, &Chord, &Head)> {
    measure
        .columns
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, column)| {
            let NotationItem::Chord(chord) = column.notation.get(voice)?.as_ref()? else {
                return None;
            };
            chord
                .heads
                .iter()
                .find(|head| head.string == Some(string))
                .map(|head| (index, chord, head))
        })
}

impl MeasureLayout {
    /// Where each column's center lies when the measure starts at `x` and its columns are
    /// stretched by `stretch`, and where the measure ends.
    ///
    /// A column moved in Guitar Pro's design mode keeps its offset here, so everything that
    /// follows it (and the barline) moves with it. A hostile offset cannot move a column
    /// back over its neighbour or the signature at the bar's start.
    pub(crate) fn column_positions(&self, x: f32, stretch: f32) -> (Vec<f32>, f32) {
        let mut xs = Vec::with_capacity(self.columns.len());
        let end = self.walk(x, stretch, |at| xs.push(at));
        (xs, end)
    }

    /// Where notes stand too close together to read well, as `(left, right)`, in the measure
    /// drawn from `x`. Only a line without the room its notes need has any.
    pub(crate) fn crowded_places(&self, x: f32, stretch: f32) -> Vec<(f32, f32)> {
        // Less than this is not seen.
        const SLACK: f32 = 0.01;
        if stretch >= 0.0 {
            return Vec::new();
        }
        let (xs, end) = self.column_positions(x, stretch);
        let next = xs.iter().copied().skip(1).chain([end]);
        let close: Vec<bool> = self
            .columns
            .iter()
            .zip(xs.iter().zip(next))
            .map(|(column, (at, next))| next - at < column.readable - SLACK)
            .collect();
        let mut places: Vec<(f32, f32)> = Vec::new();
        let mut before = false;
        for ((column, at), close) in self.columns.iter().zip(&xs).zip(close) {
            let (left, right) = (at - column.ink.0, at + column.ink.1);
            match places.last_mut() {
                // Too close to the one before it: one place with it.
                Some(place) if before => place.1 = place.1.max(right),
                _ if close => places.push((left, right)),
                _ => {}
            }
            before = close;
        }
        places
    }

    /// Walks the columns from `x`, giving each column's start to `visit` and returning where
    /// the measure ends: no allocation, for the widths a line is broken from.
    pub(crate) fn walk(&self, x: f32, stretch: f32, mut visit: impl FnMut(f32)) -> f32 {
        let first = x + self.fixed_width();
        let mut cursor = first;
        let mut previous: Option<f32> = None;
        for column in &self.columns {
            let mut at = cursor + column.spacing;
            at = match previous {
                Some(previous) => at.max(previous + MIN_COLUMN_GAP),
                None => at.max(first),
            };
            visit(at);
            previous = Some(at);
            cursor = at + column.advance(stretch);
        }
        cursor + self.tail_spacing
    }

    /// Where the first voice's beats are, for lyrics: `(beat, x)`.
    pub(crate) fn lyric_columns(&self, x: f32, stretch: f32) -> Vec<(BeatIndex, f32)> {
        let (xs, _) = self.column_positions(x, stretch);
        self.columns
            .iter()
            .zip(xs)
            .flat_map(|(column, x)| {
                column
                    .beats
                    .iter()
                    .filter(|(voice, _)| voice.get() == 0)
                    .map(move |&(_, beat)| (beat, x))
            })
            .collect()
    }

    /// Where the measure's beats are, for the cursor and clicks.
    pub(crate) fn place(&self, x: f32, stretch: f32, system: usize) -> MeasurePlace {
        let (xs, right) = self.column_positions(x, stretch);
        let beats = self
            .columns
            .iter()
            .zip(&xs)
            .flat_map(|(column, &x)| {
                column
                    .beats
                    .iter()
                    .map(move |&(voice, beat)| BeatPlace { voice, beat, x })
            })
            .collect();
        MeasurePlace {
            measure: self.index,
            system,
            left: x,
            right,
            content: xs.first().copied().unwrap_or(right),
            beats,
            in_rest_run: self.rest_run() != super::RestRun::None,
            bottom_line: (self.clef != notation::Clef::Percussion)
                .then(|| self.clef.bottom_line_step()),
        }
    }

    /// Where [`Self::draw`] writes the measure's key signature and its time signature when
    /// the measure starts at `x`: each one's left and right edge and the top and bottom
    /// line of the staff that carries it (`None` for a signature the measure does not show).
    pub(crate) fn signature_boxes(
        &self,
        x: f32,
        tops: Tops,
        first_in_system: bool,
        ctx: &Context<'_>,
    ) -> [Option<(f32, f32, f32, f32)>; 2] {
        let notation_height = notation::staff().height();
        let mut signature_x = x;
        if self.clef_change && !first_in_system && tops.notation.is_some() {
            signature_x += self.clef_width;
        }
        let slash_only = tops.notation.is_none() && !tops.show_tab;
        let key = self
            .key_signature
            .as_ref()
            .filter(|_| !slash_only)
            .map(|_| {
                let (top, height) = match tops.notation {
                    Some(top) => (top, notation_height),
                    None => (tops.tab, ctx.staff.height()),
                };
                (
                    signature_x,
                    top,
                    signature_x + self.key_width(),
                    top + height,
                )
            });
        signature_x += self.key_width();
        signature_x += self.signature_pad;
        let time = self.time_signature.as_ref().map(|time| {
            let (top, height) = match tops.notation.or(tops.slash.filter(|_| slash_only)) {
                Some(top) => (top, notation_height),
                None => (tops.tab, ctx.staff.height()),
            };
            (signature_x, top, signature_x + time.width, top + height)
        });
        [key, time]
    }

    /// Draws the measure's content (not the staff lines or barline) starting at `x`, on
    /// the notation staff and the tab staff below it, each if shown.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        x: f32,
        tops: Tops,
        stretch: f32,
        first_in_system: bool,
        joins: super::UnderJoins,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        let _ = self.draw_settled(x, tops, stretch, first_in_system, joins, ctx, ops);
    }

    /// [`Self::draw`], giving the tops of the marks lifted clear of others.
    #[allow(clippy::too_many_arguments)]
    fn draw_settled(
        &self,
        x: f32,
        tops: Tops,
        stretch: f32,
        first_in_system: bool,
        joins: super::UnderJoins,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) -> Vec<f32> {
        let start = ops.len();
        let mut stacks = Vec::new();
        self.draw_in_place(
            x,
            tops,
            stretch,
            first_in_system,
            joins,
            &mut stacks,
            ctx,
            ops,
        );
        let notation = tops.notation.map(|top| top + notation::staff().height());
        super::settle::settle(ops, start, &stacks, notation, ctx)
    }

    /// How far the marks lifted clear of others reach above the notation staff's top line
    /// and above the tab's (or the rhythm over it), drawn at the natural spacing (0 where none is lifted).
    pub(crate) fn settled_reach(&self, show_tab: bool, ctx: &Context<'_>) -> (f32, f32) {
        /// Where the tab is drawn under the notation staff: far from it.
        const APART: f32 = 1000.0;
        let marked = self.columns.iter().any(|column| {
            !column.graces.is_empty()
                || column.frets().any(|fret| {
                    let marks = &fret.marks;
                    is_hammer(fret)
                        || marks.bend.is_some()
                        || marks.trill.is_some()
                        || marks.ornament.is_some()
                        || marks.left_hand_tap
                })
        });
        if !marked {
            return (0.0, 0.0);
        }
        let notation = ctx.notation.is_some();
        let tab = if notation { APART } else { 0.0 };
        let tops = Tops {
            tab,
            notation: notation.then_some(0.0),
            slash: None,
            show_tab,
            numbers: false,
            beat_bottom: if notation {
                -APART
            } else {
                -ornaments::TAB_BEAT_LANE
            },
            lanes: tab,
            under_drop: 0.0,
            rise: self.rhythm_rise,
        };
        let mut scratch = Vec::new();
        let joins = super::UnderJoins::default();
        let lifted = self.draw_settled(0.0, tops, 1.0, false, joins, ctx, &mut scratch);
        lifted.into_iter().fold((0.0, 0.0), |(over, tabs), top| {
            if notation && (top < APART / 2.0) {
                (f32::max(over, -top), tabs)
            } else {
                (over, f32::max(tabs, tab - self.rhythm_rise - top))
            }
        })
    }

    /// Draws everything at its usual place; `stacks` takes the operations of each
    /// column's stacked marks.
    #[allow(clippy::too_many_arguments)]
    fn draw_in_place(
        &self,
        x: f32,
        tops: Tops,
        stretch: f32,
        first_in_system: bool,
        joins: super::UnderJoins,
        stacks_drawn: &mut Vec<std::ops::Range<usize>>,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        // A bar folded into a multi-bar rest shows nothing of its own.
        if self.rest_run() == super::RestRun::Folded {
            return;
        }
        let top = tops.tab;
        // The measure number goes above the topmost staff, as in Guitar Pro.
        let numbered = match ctx.options.bar_numbers {
            gscore_model::BarNumbers::All => true,
            gscore_model::BarNumbers::EachLine => first_in_system,
            gscore_model::BarNumbers::None => false,
        };
        if tops.numbers && numbered {
            ops.push(DrawOp::Text {
                text: ctx
                    .options
                    .measure_number_offset
                    .saturating_add(self.index.get())
                    .saturating_add(1)
                    .to_string(),
                at: Point::new(x, self.measure_number_baseline(tops)),
                size: ctx.options.measure_number_size,
                font: TextFont::Regular,
                anchor: TextAnchor::Start,
                color: ColorToken::Annotation,
            });
        }
        let mut signature_x = x;
        // A clef change is written before the key signature. On a system's first measure
        // the system-start clef already shows it.
        if self.clef_change
            && !first_in_system
            && let Some(notation_top) = tops.notation
        {
            notation::draw_clef_change(signature_x, notation_top, self.clef, ctx, ops);
            signature_x += self.clef_width;
        }
        // A slash staff alone has no key signature: its slashes have no pitch.
        let slash_only = tops.notation.is_none() && !tops.show_tab;
        if let Some(key_signature) = &self.key_signature
            && !slash_only
        {
            // Clear of the barline before it (a thick one, after an end repeat).
            let at = signature_x + notation::KEY_GAPS.0;
            key_signature.draw_at(at, tops.notation.unwrap_or(top), ctx, ops);
        }
        signature_x += self.key_width();
        signature_x += self.signature_pad;
        if let Some(time_signature) = &self.time_signature {
            // With notation, the signature is written there only, as in Guitar Pro.
            // Alone, the slash staff carries it, centered on its line.
            let staff_top = tops.notation.or(tops.slash.filter(|_| slash_only));
            match staff_top {
                Some(staff_top) => {
                    let middle = staff_top + notation::staff().middle();
                    time_signature.draw_at(signature_x, middle, 1.0, ctx, ops, self.free_time);
                }
                None => time_signature.draw(signature_x, top, self.free_time, ctx, ops),
            }
        }
        // Positions first: ornaments connect neighbouring columns.
        let (xs, right) = self.column_positions(x, stretch);
        // A bar-repetition sign stands for the bar's music: its own notes are not written
        // (the score draws the sign, which can sit on the barline between two bars).
        if self.simile.is_some() {
            return;
        }
        // Where each column's space ends: the next column, or the end of the measure.
        let span_end = |index: usize| xs.get(index.saturating_add(1)).copied().unwrap_or(right);
        // A dead slapped beat is a large cross across each staff instead of its notes.
        for (index, column) in self.columns.iter().enumerate() {
            if !column.marks.dead_slapped {
                continue;
            }
            let Some(&at) = xs.get(index) else {
                continue;
            };
            if tops.show_tab {
                draw_dead_slap(at, top, ctx.staff.height(), ops);
            }
            if let Some(notation_top) = tops.notation {
                draw_dead_slap(at, notation_top, notation::staff().height(), ops);
            }
        }
        // A slashed beat is one slash in the middle of the tab, too.
        if tops.show_tab {
            for (column, &at) in self.columns.iter().zip(&xs) {
                if let Some(value) = column.marks.slash {
                    let middle = top + ctx.staff.height() / 2.0;
                    notation::draw_rhythm_slash(at, middle, value <= 2, ops);
                }
            }
        }
        // Everything the tab has over it goes above the rhythm there.
        let over_rhythm = |ops: &mut Vec<DrawOp>, from: usize| {
            super::raise(ops, from, top, tops.rise, f32::MIN..f32::MAX);
        };
        if tops.show_tab {
            let own = ops.len();
            for (index, column) in self.columns.iter().enumerate() {
                let at = xs.get(index).copied().unwrap_or(right);
                for item in &column.items {
                    let from = ops.len();
                    let voice = match item {
                        Item::Fret(fret) => fret.voice,
                        Item::Rest { voice, .. } => *voice,
                    };
                    match item {
                        Item::Fret(fret) => {
                            fret.draw(at, top, ctx, ops);
                            // A chord let down alike: the top string draws the release.
                            let shares_release = fret.marks.bend.is_some()
                                && column.items.iter().any(|other| {
                                    matches!(other, Item::Fret(other) if other.line < fret.line
                                        && !other.tie_destination
                                        && other.marks.bend == fret.marks.bend)
                                });
                            fret.draw_above(at, span_end(index), top, shares_release, ctx, ops);
                        }
                        Item::Rest { .. } => item.draw(at, top, ctx, ops),
                    }
                    mark_voice(ops, from, Some(voice), ctx);
                }
                let marks = self.tab_lane_marks(index, ctx);
                let from = ops.len();
                ornaments::draw_lane_stack(at, top, &marks, ctx, ops);
                mark_voice(ops, from, column.only_voice(), ctx);
                stacks_drawn.push(from..ops.len());
            }
            self.draw_bend_arrows(&xs, right, top, joins, ctx, ops);
            over_rhythm(ops, own);
            // The rhythm, where the tab carries it: one voice's on each side.
            for (side, room, edge) in [
                (
                    TabRhythm::Below,
                    self.rhythm_depth,
                    top + ctx.staff.height(),
                ),
                (TabRhythm::Above, self.rhythm_rise, top),
            ] {
                let Some(voice) = self.rhythm_voice(side).filter(|_| room > 0.0) else {
                    continue;
                };
                let up = side == TabRhythm::Above;
                let (placed, reach) = self.rhythm_plan(voice, up, &xs, top, ctx);
                let from = ops.len();
                notation::draw_tab_rhythm(&placed, &reach, edge, up, ctx, ops);
                if up && self.tuplet_side() == side {
                    /// The numbers' gap to the beams under them.
                    const OVER_BEAMS: f32 = 0.2;
                    let row = top - room + super::TUPLETS_OVER_TAB;
                    self.draw_tab_tuplets(&xs, right, row - OVER_BEAMS, ctx, ops);
                }
                mark_voice(ops, from, Some(voice), ctx);
            }
        }
        // Octave signs go over or under the staff that carries the notes.
        let octave_top = tops.notation.unwrap_or(top);
        let octave_height = if tops.notation.is_some() {
            notation::staff().height()
        } else {
            ctx.staff.height()
        };
        let octaves = ops.len();
        for (index, column) in self.columns.iter().enumerate() {
            let Some(octave) = column.octave else {
                continue;
            };
            let Some(&at) = xs.get(index) else {
                continue;
            };
            draw_octave(
                at,
                span_end(index),
                octave_top,
                octave_height,
                octave,
                tops.notation
                    .and_then(|_| self.octave_reach(index))
                    .map(|(_, reach)| reach),
                ctx,
                ops,
            );
        }
        if tops.notation.is_none() {
            over_rhythm(ops, octaves);
        }
        // The slash-notation staff: the same rhythm, written as slashes.
        if let Some(slash_top) = tops.slash {
            let voices = self
                .columns
                .iter()
                .map(|column| column.slash.len())
                .max()
                .unwrap_or(0);
            for voice in 0..voices {
                let placed: Vec<BeamPlan<'_>> = self
                    .columns
                    .iter()
                    .zip(&xs)
                    .filter_map(|(column, &x)| {
                        Some(BeamPlan {
                            x,
                            item: column.slash.get(voice)?.as_ref()?,
                            beat: column.beat,
                            grace_top: None,
                            grace_left: 0.0,
                        })
                    })
                    .collect();
                let from = ops.len();
                notation::draw_measure(&placed, slash_top, right, true, 0, ctx, ops);
                // Their places are for the notation and the tab.
                let drawn = ops.split_off(from);
                let mark = |op: &DrawOp| matches!(op, DrawOp::Mark(_));
                ops.extend(drawn.into_iter().filter(|op| !mark(op)));
                mark_voice(ops, from, Some(voice), ctx);
            }
        }
        // The highest point of each column's notation, so marks above the staff clear it.
        let ceilings = match tops.notation {
            Some(notation_top) => self.draw_notation(
                &xs,
                notation_top,
                right,
                !tops.show_tab,
                joins.notation_bend_to_next,
                ctx,
                ops,
            ),
            // Over a tab alone, a column's beat effects rise over its stacked lane marks.
            None if tops.show_tab => (0..self.columns.len())
                .map(|index| {
                    let marks = self.tab_lane_marks(index, ctx);
                    if marks.is_empty() {
                        f32::MAX
                    } else {
                        top - tops.rise - ornaments::lane_stack_reach(&marks, ctx)
                    }
                })
                .collect(),
            None => vec![f32::MAX; self.columns.len()],
        };
        // Grace notes sit just left of their column's main note, on both staves.
        let graces = ops.len();
        for (index, column) in self.columns.iter().enumerate() {
            if let Some(&at) = xs.get(index) {
                let from = ops.len();
                super::graces::draw(at, column, tops, ctx, ops);
                mark_voice(ops, from, column.only_voice(), ctx);
            }
        }
        if tops.show_tab {
            super::raise(ops, graces, top, tops.rise, tops.above_tab()..f32::MAX);
        }
        // Without a tab, the ornaments that live above and below it go above and below
        // the notation staff instead (the notation draws its own slurs and slides).
        self.draw_beat_effects(&xs, right, &ceilings, tops, ctx, ops);
        if !tops.show_tab {
            if let Some(notation_top) = tops.notation {
                // Each column's lanes rise over its high notes.
                let lanes: Vec<f32> = ceilings
                    .iter()
                    .map(|&ceiling| tops.lanes.min(ceiling + LANE_CLEARANCE))
                    .collect();
                let mut stacks = Vec::with_capacity(self.columns.len());
                for (index, column) in self.columns.iter().enumerate() {
                    let marks = ornaments::lane_marks(column.frets(), false, true);
                    stacks.push(ornaments::lane_stack_reach(&marks, ctx));
                    let (Some(&at), Some(&lane)) = (xs.get(index), lanes.get(index)) else {
                        continue;
                    };
                    let from = ops.len();
                    ornaments::draw_lane_stack(at, lane, &marks, ctx, ops);
                    mark_voice(ops, from, column.only_voice(), ctx);
                    stacks_drawn.push(from..ops.len());
                }
                self.draw_column_ornaments(&xs, x, right, &lanes, &stacks, ctx, ops);
                // The rows below go under the notation staff's bottom line, lower where
                // notes, ledger lines or stems reach down there.
                // Moved down by the system's drop, so a run keeps one height across bars.
                let under = notation_top + notation::staff().height() - ctx.staff.height()
                    + tops.under_drop;
                self.draw_under_staff(&xs, x, right, under, false, joins, ctx, ops);
            }
            // A multi-bar rest is drawn on the notation and slash staves too.
            if let super::RestRun::Leads { .. } = self.rest_run() {
                self.draw_rest_run(self.rest_run(), x, stretch, tops, ctx, ops);
            }
            return;
        }
        let own = ops.len();
        self.draw_links(&xs, top, ctx, ops);
        for (index, column) in self.columns.iter().enumerate() {
            let Some(&at) = xs.get(index) else {
                continue;
            };
            let from = ops.len();
            if let Some(direction) = column.marks.brush {
                let frets = column.items.iter().filter_map(|item| match item {
                    Item::Fret(fret) => Some(fret),
                    Item::Rest { .. } => None,
                });
                ornaments::draw_tab_brush(at, frets, top, direction, ctx, ops);
            }
            if let Some(direction) = column.marks.arpeggio {
                let frets = column.items.iter().filter_map(|item| match item {
                    Item::Fret(fret) => Some(fret),
                    Item::Rest { .. } => None,
                });
                ornaments::draw_tab_arpeggio(at, frets, top, direction, ctx, ops);
            }
            mark_voice(ops, from, column.only_voice(), ctx);
        }
        let stacks: Vec<f32> = (0..self.columns.len())
            .map(|index| ornaments::lane_stack_reach(&self.tab_lane_marks(index, ctx), ctx))
            .collect();
        self.draw_column_ornaments(&xs, x, right, &vec![top; xs.len()], &stacks, ctx, ops);
        self.draw_legato(&xs, top, ops);
        over_rhythm(ops, own);
        // Without a notation staff, or with its own rhythm, the tab carries the tuplets
        // itself, right under it (under its rhythm).
        self.draw_under_staff(
            &xs,
            x,
            right,
            top + self.rhythm_depth(),
            self.tuplets_below(ctx),
            joins,
            ctx,
            ops,
        );
        if let super::RestRun::Leads { .. } = self.rest_run() {
            self.draw_rest_run(self.rest_run(), x, stretch, tops, ctx, ops);
        }
    }

    /// Tuplet brackets under a tab staff that has no notation staff to carry them, in the
    /// row at `baseline`: one per tuplet group (as the notation staff groups them, whatever
    /// the beats: quarter triplets cross beats; a run ends when its tuplet is whole), over the
    /// columns it spans, the number in a gap in the middle and the hooks pointing up to
    /// the notes.
    pub(super) fn draw_tab_tuplets(
        &self,
        xs: &[f32],
        right: f32,
        baseline: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        /// The number's size, the bracket's line and how far its hooks rise.
        const SIZE: f32 = 1.25;
        const THICKNESS: f32 = 0.16;
        const HOOK: f32 = 0.45;
        // Each column's written length: its time scaled back by its tuplet's ratio.
        let items: Vec<(Option<(u8, u8)>, f64)> = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                let next = self
                    .columns
                    .get(index.saturating_add(1))
                    .map_or(self.end, |next| next.onset);
                let time = next
                    .checked_sub(column.onset)
                    .map_or(0.0, super::columns::as_f64);
                let written = column.tuplet.map_or(time, |(enters, times)| {
                    time * f64::from(enters) / f64::from(times.max(1))
                });
                (column.tuplet, written)
            })
            .collect();
        for (indices, (enters, _)) in notation::tuplet_groups(&items) {
            let (Some(&index), Some(&end)) = (indices.first(), indices.last()) else {
                continue;
            };
            let start = xs.get(index).copied().unwrap_or(right);
            let last = xs.get(end).copied().unwrap_or(start);
            let middle = (start + last) / 2.0;
            let label = enters.to_string();
            let gap = ctx.fonts.text.width(&label, SIZE) / 2.0 + 0.25;
            // A group of one column still gets a bracket wider than its number.
            let half = ((last - start) / 2.0 + 0.5).max(gap + 0.4);
            let (left, right_end) = (middle - half, middle + half);
            // The line runs through the middle of the number's digits.
            let y = baseline - 0.42;
            let from = ops.len();
            let mut line = |from: (f32, f32), to: (f32, f32)| {
                ops.push(DrawOp::Line {
                    from: Point::new(from.0, from.1),
                    to: Point::new(to.0, to.1),
                    thickness: THICKNESS,
                    color: ColorToken::Notation,
                });
            };
            line((left, y - HOOK), (left, y));
            line((right_end, y), (right_end, y - HOOK));
            line((left, y), (middle - gap, y));
            line((middle + gap, y), (right_end, y));
            ops.push(DrawOp::Text {
                text: label,
                at: Point::new(middle, baseline),
                size: SIZE,
                font: TextFont::Bold,
                anchor: TextAnchor::Middle,
                color: ColorToken::Notation,
            });
            movable::tag(ops, from, MarkKind::TupletTab, None, start, baseline);
        }
    }

    /// Slurs and lines between one note and the next one on the same string.
    fn draw_links(&self, xs: &[f32], top: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        for (index, column) in self.columns.iter().enumerate() {
            let Some(&at) = xs.get(index) else {
                continue;
            };
            for item in &column.items {
                let Item::Fret(origin) = item else {
                    continue;
                };
                let Some((target_index, target)) = next_on_line(&self.columns, index, origin.line)
                else {
                    continue;
                };
                let Some(&target_x) = xs.get(target_index) else {
                    continue;
                };
                let start = ops.len();
                if origin.tie_destination {
                    // A written tied note tied on to the next written one.
                    if !origin.text.is_empty() && target.tie_destination && !target.text.is_empty()
                    {
                        ornaments::draw_tie(at, target_x, top, origin, target, ctx, ops);
                        mark_voice(ops, start, Some(origin.voice), ctx);
                    }
                    continue;
                }
                if target.tie_destination {
                    // With a notation staff, the tie is written there and the hidden number
                    // gets no curve, as in Guitar Pro.
                    if ctx.notation.is_none() || !target.text.is_empty() {
                        ornaments::draw_tie(at, target_x, top, origin, target, ctx, ops);
                    }
                } else if origin.marks.pick_slide.is_some() {
                    ornaments::draw_pick_slide(at, target_x, top, origin, target, ctx, ops);
                } else if is_hammer(origin) {
                    // A run of hammer-ons and pull-offs on the string is one slur, as on the
                    // notation staff; the note that starts it draws it.
                    let continued = previous_on_line(&self.columns, index, origin.line)
                        .is_some_and(|(_, before)| is_hammer(before));
                    if !continued {
                        let mut run = vec![(at, origin)];
                        let (mut from, mut current) = (index, origin);
                        while is_hammer(current) {
                            let Some((next_index, next)) =
                                next_on_line(&self.columns, from, origin.line)
                            else {
                                break;
                            };
                            let Some(&next_x) = xs.get(next_index) else {
                                break;
                            };
                            if next.tie_destination {
                                break;
                            }
                            run.push((next_x, next));
                            (from, current) = (next_index, next);
                        }
                        let below = slur_below(self, index, origin.line, ctx);
                        ornaments::draw_hammer_run(&run, top, below, ctx, ops);
                    }
                } else if origin.marks.direct_slide().is_some() {
                    let below = slur_below(self, index, origin.line, ctx);
                    let next_x = xs.get(index.saturating_add(1)).copied().unwrap_or(target_x);
                    ornaments::draw_link(
                        at, target_x, next_x, top, origin, target, below, ctx, ops,
                    );
                }
                mark_voice(ops, start, Some(origin.voice), ctx);
            }
        }
    }

    /// The column starting at `onset` (whole notes into the measure), or else the last one
    /// before it; `None` without columns.
    pub(crate) fn column_at(&self, onset: gscore_model::Duration) -> Option<usize> {
        if let Some(exact) = self.columns.iter().position(|column| column.onset == onset) {
            return Some(exact);
        }
        self.columns
            .iter()
            .rposition(|column| column.onset < onset)
            .or_else(|| (!self.columns.is_empty()).then_some(0))
    }

    /// Each column's dynamic, in order.
    pub(crate) fn column_dynamics(&self) -> impl Iterator<Item = Option<Dynamic>> {
        self.columns.iter().map(|column| column.dynamic)
    }

    /// The crescendo or decrescendo each column is under, in order.
    pub(crate) fn column_hairpins(&self) -> impl Iterator<Item = Option<gscore_model::Hairpin>> {
        self.columns.iter().map(|column| column.hairpin)
    }

    /// The barre held on each column, in order.
    pub(crate) fn column_barres(&self) -> impl Iterator<Item = Option<gscore_model::Barre>> {
        self.columns.iter().map(|column| column.barre)
    }

    /// Whether each column is played as a rasgueado, in order.
    pub(crate) fn column_rasgueados(&self) -> impl Iterator<Item = bool> {
        self.columns.iter().map(|column| column.marks.rasgueado)
    }

    /// How far the tuplet brackets of the notation staff reach above its top line and below
    /// its bottom line, in staff spaces (0 within the staff): each is on its stems' side,
    /// beyond their ends (see `notation::tuplets`).
    pub(crate) fn tuplet_reach(&self) -> (f32, f32) {
        let brackets = self.brackets();
        let reach = |up| {
            let own = brackets.iter().filter(move |bracket| bracket.up == up);
            own.map(|bracket| bracket.reach).fold(0.0, f32::max)
        };
        (reach(true), reach(false))
    }

    /// The tuplet brackets of the notation staff.
    fn brackets(&self) -> Vec<Bracket> {
        const TOP_LINE: i32 = 8;
        const STEM: f32 = 3.5;
        const HEAD: f32 = 0.5;
        let voices = self
            .columns
            .iter()
            .map(|column| column.notation.len())
            .max()
            .unwrap_or(0);
        let mut brackets = Vec::new();
        for voice in 0..voices {
            let items: Vec<Option<&NotationItem>> = self
                .columns
                .iter()
                .map(|column| column.notation.get(voice).and_then(Option::as_ref))
                .collect();
            let tuplets: Vec<(Option<(u8, u8)>, f64)> = items
                .iter()
                .map(|item| match item {
                    Some(item) => (
                        tuplet_of(item).map(|t| (t.enters, t.times)),
                        notation::written_length(item),
                    ),
                    None => (None, 0.0),
                })
                .collect();
            for (indices, _) in notation::tuplet_groups(&tuplets) {
                let chords: Vec<&Chord> = indices
                    .iter()
                    .filter_map(|&index| match items.get(index)? {
                        Some(NotationItem::Chord(chord)) => Some(chord),
                        _ => None,
                    })
                    .collect();
                let up = chords
                    .iter()
                    .filter(|chord| chord.stem_up())
                    .count()
                    .saturating_mul(2)
                    >= chords.len();
                // The bracket goes beyond the stems' ends on their side, clear of the staff.
                let reach = if up {
                    chords
                        .iter()
                        .filter_map(|chord| {
                            let high = chord.heads.last()?;
                            let stem = chord.stem_up() && chord.value >= 2;
                            Some(
                                high.position.saturating_sub(TOP_LINE) as f32 / 2.0
                                    + if stem { STEM } else { HEAD },
                            )
                        })
                        .fold(0.0_f32, f32::max)
                } else {
                    chords
                        .iter()
                        .filter_map(|chord| {
                            let low = chord.heads.first()?;
                            let stem = !chord.stem_up() && chord.value >= 2;
                            Some(-(low.position as f32) / 2.0 + if stem { STEM } else { HEAD })
                        })
                        .fold(0.0_f32, f32::max)
                };
                brackets.push(Bracket {
                    first: indices.first().copied().unwrap_or(0),
                    up,
                    reach: (reach + notation::BRACKET_REACH).max(notation::BRACKET_FLOOR),
                });
            }
        }
        brackets
    }

    /// How far above the top line the measure number's baseline must stand to clear the
    /// key signature's accidentals or a clef change, when they stand out over the staff.
    fn key_number_rise(&self) -> Option<f32> {
        const GAP: f32 = 0.3;
        let key = self.key_signature.as_ref().map_or(0.0, |key| key.reach);
        Some(key.max(self.clef_reach) + GAP).filter(|rise| *rise > MEASURE_NUMBER_RISE)
    }

    /// The baseline of the measure number: just above the top staff, above a key
    /// signature's accidentals that stand out over it, and above the heads of the first
    /// column (its grace notes too) where they stand over the staff, so the number never
    /// runs into a sharp or a high note at the bar's start.
    fn measure_number_baseline(&self, tops: Tops) -> f32 {
        // The key signature stands on the notation staff, or on a tab shown alone; a
        // slash staff above it keeps the number clear of it.
        let key_on_top = tops.slash.is_none();
        let rise = self
            .key_number_rise()
            .filter(|_| key_on_top)
            .map_or(MEASURE_NUMBER_RISE, |rise| rise.max(MEASURE_NUMBER_RISE));
        if tops.notation.is_some() && tops.slash.is_none() {
            tops.top_line() - rise.max(self.number_over_notes())
        } else {
            tops.top_line() - rise - tops.tab_only_rise()
        }
    }

    /// How far above the notation staff the measure number's baseline must stand to clear
    /// the first column's heads and grace notes, and the bracket of a tuplet that starts
    /// there when the number reaches that far.
    fn number_over_notes(&self) -> f32 {
        const GAP: f32 = 0.3;
        const HEAD: f32 = 0.5;
        // A tie coming in from the bar before arcs over its head.
        const TIE: f32 = 0.9;
        let Some(first) = self.columns.first() else {
            return 0.0;
        };
        let heads = first
            .notation
            .iter()
            .flatten()
            .filter_map(|item| match item {
                NotationItem::Chord(chord) => chord.heads.last(),
                NotationItem::Rest { .. } => None,
            })
            .map(|head| (head.position, if head.tied { TIE } else { 0.0 }));
        let digits = self.number_digits() * self.number_digit;
        let bracket = self.fixed_width() - notation::BRACKET_OVERHANG;
        let brackets = if digits + GAP > bracket {
            self.brackets()
        } else {
            Vec::new()
        };
        let brackets = brackets
            .into_iter()
            .filter(|bracket| bracket.up && bracket.first == 0)
            .map(|bracket| bracket.reach + GAP);
        let graces = first
            .graces
            .iter()
            .filter_map(|grace| grace.position)
            .map(|position| (position, 0.0));
        heads
            .chain(graces)
            .map(|(position, extra)| position as f32 / 2.0 - 4.0 + HEAD + extra + GAP)
            .chain(brackets)
            .fold(0.0, f32::max)
    }

    /// The room of a hammer-on's or pull-off's letter over the beams (0 without one).
    pub(crate) fn letter_over_beams(&self) -> f32 {
        let items = self.columns.iter().flat_map(|column| &column.notation);
        let hammered = items.flatten().any(|item| {
            matches!(item, NotationItem::Chord(chord)
                if chord.stem_up() && chord.value >= 8 && chord.heads.iter().any(|h| h.hammer))
        });
        if hammered {
            notation::HAMMER_LETTER_REACH
        } else {
            0.0
        }
    }

    /// How far the measure number over the notation staff reaches, where the first notes
    /// lift it from its usual place (0 where they do not).
    pub(crate) fn lifted_number_reach(&self) -> f32 {
        let rise = self.number_over_notes();
        if rise > MEASURE_NUMBER_RISE {
            rise + self.number_height
        } else {
            0.0
        }
    }

    /// Draws every voice of the notation staff at `notation_top` with the columns at `xs`
    /// (`beamed_alone`: no tab under it), returning each column's highest point.
    #[allow(clippy::too_many_arguments)]
    fn draw_notation(
        &self,
        xs: &[f32],
        notation_top: f32,
        right: f32,
        beamed_alone: bool,
        bend_to_next: u32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) -> Vec<f32> {
        let mut ceilings = vec![f32::MAX; self.columns.len()];
        let voices = self
            .columns
            .iter()
            .map(|column| column.notation.len())
            .max()
            .unwrap_or(0);
        for voice in 0..voices {
            let (indices, placed): (Vec<usize>, Vec<BeamPlan<'_>>) = self
                .columns
                .iter()
                .zip(xs)
                .enumerate()
                .filter_map(|(index, (column, &x))| {
                    let item = column.notation.get(voice)?.as_ref()?;
                    let shift = if voice > 0 {
                        column.notation_offset
                    } else {
                        0.0
                    };
                    Some((
                        index,
                        BeamPlan {
                            x: x + shift,
                            item,
                            beat: column.beat,
                            grace_top: (voice == 0).then(|| column.grace_top()).flatten(),
                            grace_left: if voice == 0 && !column.graces.is_empty() {
                                column.main_left + column.grace_width
                            } else {
                                0.0
                            },
                        },
                    ))
                })
                .unzip();
            let from = ops.len();
            let highest = notation::draw_measure(
                &placed,
                notation_top,
                right,
                beamed_alone,
                bend_to_next,
                ctx,
                ops,
            );
            mark_voice(ops, from, Some(voice), ctx);
            for (index, y) in indices.into_iter().zip(highest) {
                if let Some(slot) = ceilings.get_mut(index) {
                    *slot = slot.min(y);
                }
            }
        }
        ceilings
    }

    /// How far this measure's notation reaches below its staff's bottom line as drawn at
    /// its natural spacing, beams included (0 within the staff).
    pub(crate) fn notation_ink_depth(&self, show_tab: bool, ctx: &Context<'_>) -> f32 {
        let (xs, right) = self.column_positions(0.0, 1.0);
        let mut scratch = Vec::new();
        let _ = self.draw_notation(&xs, 0.0, right, !show_tab, 0, ctx, &mut scratch);
        // String numbers under the staff hang lower where a beam or a slur is in their way.
        super::settle::settle(&mut scratch, 0, &[], Some(notation::staff().height()), ctx);
        let drawn = crate::draw::ops_span(&scratch, &ctx.fonts.music)
            .map_or(0.0, |(_, lowest)| lowest - notation::staff().height());
        drawn.max(self.notation_reach(true).1).max(0.0)
    }

    /// How far this measure's beams, and the tuplet numbers on them, reach above the
    /// notation staff's top line as drawn at its natural spacing (0 within the staff). A
    /// beam turns its notes' stems to one side, so it may stand over a note whose own stem
    /// would point down, where [`Self::notation_reach`] (each note by itself) sees nothing.
    pub(crate) fn beams_height(&self, show_tab: bool, ctx: &Context<'_>) -> f32 {
        /// The digits' height, as `notation::tuplets` centers them on their line.
        const DIGITS: f32 = 0.7;
        /// From this many beams on, the stems grow with them.
        const STACKED: u8 = 3;
        // Only a group of notes whose own stems would point both ways, or of very short
        // ones, can differ from the notes' own reach: the others need no drawing.
        let (mut ups, mut downs, mut stacked) = (false, false, false);
        for item in self
            .columns
            .iter()
            .flat_map(|c| c.notation.iter().flatten())
        {
            if let NotationItem::Chord(chord) = item
                && chord.beams() > 0
            {
                ups |= chord.stem_up();
                downs |= !chord.stem_up();
                stacked |= chord.beams() >= STACKED;
            }
        }
        if !(ups && downs) && !stacked {
            return 0.0;
        }
        let (xs, right) = self.column_positions(0.0, 1.0);
        let mut scratch = Vec::new();
        let _ = self.draw_notation(&xs, 0.0, right, !show_tab, 0, ctx, &mut scratch);
        scratch
            .iter()
            .filter_map(|op| match op {
                DrawOp::Rect { rect, .. } => Some(-rect.origin.y),
                DrawOp::Text { text, at, size, .. }
                    if text.starts_with(|c: char| c.is_ascii_digit()) =>
                {
                    Some(size * DIGITS - at.y)
                }
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    /// The beams drawn under this measure's notation staff with its columns at `xs`:
    /// their left and right ends and how far below the staff's bottom line they reach.
    pub(crate) fn beams_below(
        &self,
        xs: &[f32],
        show_tab: bool,
        ctx: &Context<'_>,
    ) -> Vec<(f32, f32, f32)> {
        let right = xs.last().map_or(0.0, |last| last + 10.0);
        let mut scratch = Vec::new();
        let _ = self.draw_notation(xs, 0.0, right, !show_tab, 0, ctx, &mut scratch);
        let bottom_line = notation::staff().height();
        scratch
            .iter()
            .filter_map(|op| match op {
                DrawOp::Rect { rect, .. } if rect.origin.y + rect.height > bottom_line => Some((
                    rect.origin.x,
                    rect.origin.x + rect.width,
                    rect.origin.y + rect.height - bottom_line,
                )),
                _ => None,
            })
            .collect()
    }

    /// How far the P.M. and let ring rows move down under a notation staff that has no tab
    /// below it, so their labels and dashes clear the notes, ledger lines and stems under
    /// the staff (0 without such rows, or when the notes stay clear of the first row).
    pub(crate) fn notation_lanes_drop(&self, ctx: &Context<'_>) -> f32 {
        if self.under_staff_lanes(false) == 0 {
            return 0.0;
        }
        self.notation_lanes_drop_below(self.notation_ink_depth(false, ctx))
    }

    /// [`Self::notation_lanes_drop`] for ink reaching `depth` below the bottom line.
    fn notation_lanes_drop_below(&self, depth: f32) -> f32 {
        /// From the lowest ink to the first row's baseline: its letters' height and a gap.
        const CLEARANCE: f32 = 1.6;
        if self.under_staff_lanes(false) == 0 {
            return 0.0;
        }
        (depth + CLEARANCE - ornaments::ANNOTATION_LANE).max(0.0)
    }

    /// How far below its notation staff's bottom line this measure's P.M. and let ring
    /// rows reach when there is no tab and they are moved down by `drop` (0 without them).
    pub(crate) fn notation_lanes_depth(&self, drop: f32) -> f32 {
        /// The rows' letters and dashes hang a little below their baseline.
        const DESCENT: f32 = 0.4;
        let lanes = self.under_staff_lanes(false);
        if lanes == 0 {
            return 0.0;
        }
        drop + ornaments::ANNOTATION_LANE
            + (lanes as f32 - 1.0) * ornaments::ANNOTATION_ROW_GAP
            + DESCENT
    }

    /// How far the notation reaches above its staff's top line and below its bottom line
    /// (noteheads, ledger lines and stems), in staff spaces; 0 within the staff. Without a
    /// tab, a whammy line stands over its notes too.
    pub(crate) fn notation_reach(&self, show_tab: bool) -> (f32, f32) {
        // Staff positions: 0 the bottom line, 8 the top line; a stem is 3.5 spaces long.
        const TOP_LINE: i32 = 8;
        const STEM: f32 = 3.5;
        const HEAD: f32 = 0.5;
        // A grace note's H/P: its gap over the stem and its letters' height.
        const GRACE_LETTER: f32 = 0.4 + 0.75;
        // How far a sharp or natural, and a flat, reach above their head's middle
        // (Bravura's boxes).
        const ACCIDENTAL_ABOVE: f32 = 1.4;
        const FLAT_ABOVE: f32 = 1.76;
        // A key signature standing out over the staff lifts the measure number over it.
        let mut above = self
            .key_number_rise()
            .map_or(0.0, |rise| rise + self.number_height);
        let mut below = 0.0_f32;
        let items = || {
            let columns = self.columns.iter();
            columns.flat_map(|column| column.notation.iter().flatten())
        };
        // A rest out of another voice's way.
        for (low, high) in items().filter_map(moved_rest) {
            above = above.max(high.saturating_sub(TOP_LINE) as f32 / 2.0);
            below = below.max(-(low as f32) / 2.0);
        }
        let columns = self.columns.iter();
        let chords = columns.flat_map(|column| {
            let whammy = !show_tab && column.marks.whammy.is_some();
            let items = column.notation.iter().flatten();
            items.filter_map(move |item| match item {
                NotationItem::Chord(chord) => Some((chord, whammy)),
                NotationItem::Rest { .. } => None,
            })
        });
        for (chord, whammy) in chords {
            let (Some(low), Some(high)) = (chord.heads.first(), chord.heads.last()) else {
                continue;
            };
            let stem_up = chord.stem_up() && chord.value >= 2;
            let stem_down = !chord.stem_up() && chord.value >= 2;
            // A bend's bent pitch stands beside the head, higher.
            let highest = chord
                .heads
                .iter()
                .filter_map(|head| head.bend.map(|bend| bend.peak))
                .fold(high.position, i32::max);
            let mut top = highest.saturating_sub(TOP_LINE) as f32 / 2.0
                + HEAD
                + if stem_up { STEM } else { 0.0 };
            // A bend's line rises over a peak above its bent pitch.
            if chord.heads.iter().any(|head| head.bend.is_some()) {
                top = top
                    .max(highest.saturating_sub(TOP_LINE) as f32 / 2.0 + notation::BEND_LINE_REACH);
            }
            // Circled string numbers above the staff.
            let numbers = notation::string_number_spots(chord)
                .into_iter()
                .map(|(_, y)| -y + ornaments::CIRCLE_RADIUS)
                .fold(f32::MIN, f32::max);
            top = top.max(numbers);
            // A hammer-on's slur and its letter stand above a chord whose stem points down;
            // with the stem up, the slur is under the notes and the letter above the stem.
            if chord.heads.iter().any(|head| head.hammer) {
                top = top.max(if chord.stem_up() {
                    top.max(0.0) + notation::HAMMER_LETTER_REACH
                } else {
                    high.position.saturating_sub(TOP_LINE) as f32 / 2.0 + notation::HAMMER_REACH
                });
            }
            // An accidental reaches higher than its head (a sharp on a high note).
            let accidentals = chord
                .heads
                .iter()
                .filter_map(|head| {
                    let above = match head.accidental? {
                        crate::glyph::Glyph::Flat => FLAT_ABOVE,
                        _ => ACCIDENTAL_ABOVE,
                    };
                    Some(head.position.saturating_sub(TOP_LINE) as f32 / 2.0 + above)
                })
                .fold(f32::MIN, f32::max);
            top = top.max(accidentals);
            // A trill or tap stands above the chord (and above an accent over it, its
            // accidentals and its string numbers).
            let marks_above =
                !chord.stem_up() && (chord.marks.accent.is_some() || chord.marks.staccato);
            let ink = (high.position.saturating_sub(TOP_LINE) as f32 / 2.0
                + HEAD
                + if stem_up { STEM } else { 0.0 }
                + if marks_above { 1.4 } else { 0.0 })
            .max(accidentals)
            .max(numbers);
            top = top.max(notation::ornaments_reach(chord, ink));
            // A tie bows away from the stem (where a whole note's would be), over its notes.
            if !chord.stem_up() && chord.heads.iter().any(|head| head.tied) {
                top = top
                    .max(high.position.saturating_sub(TOP_LINE) as f32 / 2.0 + notation::TIE_REACH);
            }
            if whammy {
                top += (ornaments::WHAMMY_REACH - LANE_CLEARANCE).max(0.0);
            }
            let bottom = -(low.position as f32) / 2.0 + HEAD + if stem_down { STEM } else { 0.0 };
            let signs = chord.heads.iter().filter(|head| head.accidental.is_some());
            let bottom = signs
                .map(|head| -(head.position as f32) / 2.0 + ACCIDENTAL_ABOVE)
                .fold(bottom, f32::max);
            // A tie or a slur bows under the notes when their stems point up.
            let mut bottom = bottom;
            if chord.stem_up() {
                let under = -(low.position as f32) / 2.0;
                if chord.heads.iter().any(|head| head.tied) {
                    bottom = bottom.max(under + notation::TIE_REACH);
                }
                if chord.heads.iter().any(|head| head.hammer) {
                    bottom = bottom.max(under + notation::HAMMER_SLUR_REACH);
                }
            }
            above = above.max(top);
            below = below.max(bottom);
        }
        // Grace notes: their up stems and flags, and the H/P of a hammered one above them
        // (see `grace_marks::draw_hammer`), so the marks above stand clear of them.
        for column in &self.columns {
            let Some(high) = column
                .graces
                .iter()
                .filter_map(|grace| grace.position)
                .max()
            else {
                continue;
            };
            let stem = high.saturating_sub(TOP_LINE) as f32 / 2.0
                + super::graces::STEM_LENGTH * super::graces::GRACE_SCALE;
            above = above.max(stem);
            if column.graces.iter().any(|grace| grace.hammer) {
                above = above.max(stem.max(2.2 - super::grace_marks::LETTER_GAP) + GRACE_LETTER);
            }
        }
        for index in 0..self.columns.len() {
            // An accent, a staccato dot or a string number under the notes reaches lower.
            below = below.max(self.column_depth(index).unwrap_or(0.0));
            match self.octave_reach(index) {
                Some((true, reach)) => below = below.max(reach),
                Some((false, reach)) => above = above.max(reach),
                None => {}
            }
        }
        (above, below)
    }

    /// Whether the octave sign of column `index` goes below the notation staff, and how far
    /// out of the staff its outer edge is, clear of the column's notes.
    fn octave_reach(&self, index: usize) -> Option<(bool, f32)> {
        /// The usual distance, and the sign's height with the gap to a note.
        const USUAL: (f32, f32) = (1.3, 2.15);
        const ROOM: f32 = 0.95;
        const STEM: f32 = 3.5;
        let column = self.columns.get(index)?;
        if column.octave?.below() {
            let notes = self.column_depth(index).unwrap_or(0.0);
            return Some((true, USUAL.0.max(notes + ROOM)));
        }
        let notes = column.notation.iter().flatten().filter_map(|item| {
            let NotationItem::Chord(chord) = item else {
                return None;
            };
            let high = chord.heads.last()?;
            let stem = chord.stem_up() && chord.value >= 2;
            let reach = match (stem, high.accidental) {
                (true, _) => STEM,
                (false, Some(_)) => 1.76,
                (false, None) => 0.5,
            };
            Some(high.position.saturating_sub(8) as f32 / 2.0 + reach)
        });
        Some((false, USUAL.1.max(notes.fold(0.0, f32::max) + ROOM)))
    }

    /// How far below the notation staff's bottom line the lowest ink of column `index`
    /// goes, in staff spaces (negative inside the staff): its lowest notehead (with an
    /// accent or staccato dot below it) or the end of a stem pointing down. `None` for a
    /// column without notes.
    pub(crate) fn column_depth(&self, index: usize) -> Option<f32> {
        const STEM: f32 = 3.5;
        const HEAD: f32 = 0.5;
        const ACCIDENTAL: f32 = 1.4;
        let head = self
            .lowest_head(index)
            .map(|position| -(position as f32) / 2.0 + HEAD);
        let stem = self
            .columns
            .get(index)?
            .notation
            .iter()
            .flatten()
            .filter_map(|item| match item {
                NotationItem::Chord(chord) if !chord.stem_up() && chord.value >= 2 => chord
                    .heads
                    .first()
                    .map(|low| -(low.position as f32) / 2.0 + STEM),
                _ => None,
            })
            .reduce(f32::max);
        // A sharp or natural hangs well below its note's head.
        let accidental = self
            .columns
            .get(index)?
            .notation
            .iter()
            .flatten()
            .filter_map(|item| match item {
                NotationItem::Chord(chord) => chord
                    .heads
                    .iter()
                    .filter(|head| head.accidental.is_some())
                    .map(|head| -(head.position as f32) / 2.0 + ACCIDENTAL)
                    .reduce(f32::max),
                NotationItem::Rest { .. } => None,
            })
            .reduce(f32::max);
        // Circled string numbers below the staff.
        let numbers = self
            .columns
            .get(index)?
            .notation
            .iter()
            .flatten()
            .filter_map(|item| match item {
                NotationItem::Chord(chord) => notation::string_number_spots(chord)
                    .into_iter()
                    .map(|(_, y)| y - notation::staff().height() + ornaments::CIRCLE_RADIUS)
                    .reduce(f32::max),
                NotationItem::Rest { .. } => None,
            })
            .reduce(f32::max);
        // An accent below a note goes outside the staff, however high the note is.
        let mut accent = self.columns.get(index)?.notation.iter().flatten();
        let accent = accent
            .any(|item| {
                matches!(item, NotationItem::Chord(chord)
                    if chord.stem_up() && chord.marks.accent.is_some())
            })
            .then_some(notation::ACCENT_BELOW_STAFF);
        let rest = self.columns.get(index)?.notation.iter().flatten();
        let rest = rest
            .filter_map(moved_rest)
            .map(|(low, _)| -(low as f32) / 2.0)
            .reduce(f32::max);
        [head, stem, accidental, numbers, accent, rest]
            .into_iter()
            .flatten()
            .reduce(f32::max)
    }

    /// The lowest notehead's staff position in column `index` of the notation staff, lower
    /// by the room an accent or staccato dot below it takes.
    pub(crate) fn lowest_head(&self, index: usize) -> Option<i32> {
        self.columns
            .get(index)?
            .notation
            .iter()
            .flatten()
            .filter_map(|item| match item {
                NotationItem::Chord(chord) => chord.heads.first().map(|head| {
                    // Marks go below a chord whose stem points up.
                    let below = chord.stem_up();
                    let accent = if below && chord.marks.accent.is_some() {
                        4
                    } else {
                        0
                    };
                    let dot = if below && chord.marks.staccato { 2 } else { 0 };
                    head.position.saturating_sub(accent).saturating_sub(dot)
                }),
                NotationItem::Rest { .. } => None,
            })
            .min()
    }
}

/// The staff positions a rest covers that was moved out of another voice's way.
fn moved_rest(item: &NotationItem) -> Option<(i32, i32)> {
    let NotationItem::Rest { glyph, shift, .. } = item else {
        return None;
    };
    let (low, high) = notation::rest_span(*glyph);
    (*shift != 0).then(|| (low.saturating_add(*shift), high.saturating_add(*shift)))
}

/// An octave sign over or under the staff: "8va", "8vb", "15ma" or "15mb" and a line to the
/// end of the column's space; its outer edge is `reach` out of the staff.
#[allow(clippy::too_many_arguments)]
fn draw_octave(
    x: f32,
    end: f32,
    top: f32,
    staff_height: f32,
    octave: gscore_model::OctaveSign,
    reach: Option<f32>,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let below = octave.below();
    let y = if below {
        top + staff_height + reach.unwrap_or(1.4)
    } else {
        top - reach.map_or(1.5, |reach| reach - 0.65)
    };
    let label = octave.label();
    let drawn = ops.len();
    ops.push(DrawOp::Text {
        text: label.to_owned(),
        at: Point::new(x, y),
        size: 0.9,
        font: TextFont::Regular,
        anchor: TextAnchor::Start,
        color: ColorToken::Annotation,
    });
    let width = ctx.fonts.text.width(label, 0.9);
    let line_y = if below { y - 0.9 } else { y + 0.35 };
    let from = x + width + 0.25;
    let to = end.max(from);
    if to > from {
        ops.push(DrawOp::Line {
            from: Point::new(from, line_y),
            to: Point::new(to, line_y),
            thickness: 0.08,
            color: ColorToken::Annotation,
        });
    }
    movable::tag(ops, drawn, MarkKind::Octave, None, x, top);
}

/// A large cross across a staff for a dead slapped beat, centered on `x`.
fn draw_dead_slap(x: f32, top: f32, height: f32, ops: &mut Vec<DrawOp>) {
    let (left, right) = (x - DEAD_SLAP_HALF, x + DEAD_SLAP_HALF);
    let (high, low) = (top - 0.3, top + height + 0.3);
    for (from, to) in [
        (Point::new(left, high), Point::new(right, low)),
        (Point::new(left, low), Point::new(right, high)),
    ] {
        ops.push(DrawOp::Line {
            from,
            to,
            thickness: 0.22,
            color: ColorToken::Notation,
        });
    }
}

/// The next fret on `line` after column `from`, if there is one in this measure.
/// A hammer-on or pull-off to the next note on the string (not a slide).
fn is_hammer(fret: &Fret) -> bool {
    fret.marks.hammer && fret.marks.direct_slide().is_none() && !fret.tie_destination
}

/// The fret on `line` in the nearest column before `from`, if any.
fn previous_on_line(columns: &[Column], from: usize, line: usize) -> Option<(usize, &Fret)> {
    columns
        .get(..from)?
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, column)| {
            column.items.iter().find_map(|item| match item {
                Item::Fret(fret) if fret.line == line => Some((index, fret)),
                _ => None,
            })
        })
}

fn next_on_line(columns: &[Column], from: usize, line: usize) -> Option<(usize, &Fret)> {
    let mut index = from.saturating_add(1);
    while let Some(column) = columns.get(index) {
        for item in &column.items {
            if let Item::Fret(fret) = item
                && fret.line == line
            {
                return Some((index, fret));
            }
        }
        index = index.saturating_add(1);
    }
    None
}

/// A tuplet's bracket: the column it starts at, its side, and how far it reaches beyond the
/// staff there.
struct Bracket {
    first: usize,
    up: bool,
    reach: f32,
}

/// The tuplet of a notation item, if it has one.
fn tuplet_of(item: &NotationItem) -> Option<notation::Tuplet> {
    match item {
        NotationItem::Chord(chord) => chord.tuplet,
        NotationItem::Rest { tuplet, .. } => *tuplet,
    }
}
