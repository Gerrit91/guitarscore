//! The text-like marks above a system: tempo marks, framed section names and ending
//! brackets.

use super::Ending;
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::glyph::Glyph;
use gscore_model::TempoMark;

/// Font size of section names.
const SECTION_SIZE: f32 = 1.5;
/// Space between a section name and its frame.
const SECTION_PAD: f32 = 0.35;
/// Thickness of the section frame and the ending brackets.
const FRAME_THICKNESS: f32 = 0.12;
/// Font size of tempo marks ("= 120") and ending numbers.
const TEMPO_SIZE: f32 = 1.3;
const ENDING_SIZE: f32 = 1.4;
/// Scale of the note in a tempo mark, and the gap before "= 120".
const TEMPO_NOTE_SCALE: f32 = 0.8;
const TEMPO_NOTE_GAP: f32 = 0.4;
/// Between the note and its dot.
const TEMPO_DOT_GAP: f32 = 0.12;
/// How far an ending bracket's hooks reach down.
const ENDING_HOOK: f32 = 1.2;

/// Room after a tempo's label, in its own size.
const LABEL_GAP: f32 = 0.5;

/// A tempo as it is written: the note it counts and how many a minute.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TempoSign {
    note: Glyph,
    dotted: bool,
    count: String,
    /// What is written before it, such as "rit.".
    label: String,
}

impl TempoSign {
    /// The sign of `quarters` a minute, or of the `mark` that says it otherwise, after
    /// `label`.
    pub(crate) fn new(quarters: u32, mark: Option<TempoMark>, label: &str) -> Self {
        let (note, dotted) = match mark.map(|mark| mark.unit) {
            Some(1) => (Glyph::Metronome8th, false),
            Some(3) => (Glyph::MetronomeQuarter, true),
            Some(4) => (Glyph::MetronomeHalf, false),
            Some(5) => (Glyph::MetronomeHalf, true),
            _ => (Glyph::MetronomeQuarter, false),
        };
        let count = mark.map_or_else(|| quarters.to_string(), TempoMark::count);
        TempoSign {
            note,
            dotted,
            count,
            label: label.trim().to_owned(),
        }
    }

    /// Draws the note, `scale` times its size, and returns where "= 120" starts.
    pub(crate) fn draw_note(
        &self,
        at: Point,
        scale: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) -> f32 {
        let music = &ctx.fonts.music;
        let mut x = at.x;
        for glyph in std::iter::once(self.note).chain(self.dotted.then_some(Glyph::MetronomeDot)) {
            if x > at.x {
                x += TEMPO_DOT_GAP;
            }
            ops.push(DrawOp::Glyph {
                glyph,
                at: Point::new(x, at.y),
                scale,
                color: ColorToken::Annotation,
            });
            x += music.advance(glyph) * scale;
        }
        x + TEMPO_NOTE_GAP
    }

    /// Writes the label in bold from `x` on and returns where the note goes.
    pub(crate) fn draw_label(
        &self,
        x: f32,
        baseline: f32,
        (size, color): (f32, ColorToken),
        ops: &mut Vec<DrawOp>,
    ) -> f32 {
        if self.label.is_empty() {
            return x;
        }
        ops.push(DrawOp::Text {
            text: self.label.clone(),
            at: Point::new(x, baseline),
            size,
            font: TextFont::Bold,
            anchor: TextAnchor::Start,
            color,
        });
        x + crate::pdf::bold_text_width(&self.label, size) + LABEL_GAP * size
    }

    /// "= 120".
    pub(crate) fn text(&self) -> String {
        format!("= {}", self.count)
    }
}

/// A tempo sign with its left edge at `x`; returns its width.
pub(super) fn draw_tempo(
    x: f32,
    baseline: f32,
    tempo: &TempoSign,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> f32 {
    let style = (TEMPO_SIZE, ColorToken::Annotation);
    let note_x = tempo.draw_label(x, baseline, style, ops);
    let text_x = tempo.draw_note(Point::new(note_x, baseline), TEMPO_NOTE_SCALE, ctx, ops);
    let text = tempo.text();
    // Bold runs a little wider than the regular face the metrics are for.
    let text_width = ctx.fonts.text.width(&text, TEMPO_SIZE) * 1.08;
    ops.push(DrawOp::Text {
        text,
        at: Point::new(text_x, baseline),
        size: TEMPO_SIZE,
        font: TextFont::Bold,
        anchor: TextAnchor::Start,
        color: ColorToken::Annotation,
    });
    text_x + text_width - x
}

/// A section name in bold, framed, starting at `x`; returns the frame's left, top, right
/// and bottom.
pub(super) fn draw_section(
    x: f32,
    baseline: f32,
    title: &str,
    ops: &mut Vec<DrawOp>,
) -> (f32, f32, f32, f32) {
    // Measured with the bold face's own advances, so the frame hugs the name.
    let width = crate::pdf::bold_text_width(title, SECTION_SIZE) + 2.0 * SECTION_PAD;
    let frame_top = baseline - SECTION_SIZE * 0.72 - SECTION_PAD;
    let frame_bottom = baseline + SECTION_PAD;
    let right = x + width;
    for (from, to) in [
        ((x, frame_top), (right, frame_top)),
        ((x, frame_bottom), (right, frame_bottom)),
        ((x, frame_top), (x, frame_bottom)),
        ((right, frame_top), (right, frame_bottom)),
    ] {
        ops.push(DrawOp::Line {
            from: Point::new(from.0, from.1),
            to: Point::new(to.0, to.1),
            thickness: FRAME_THICKNESS,
            color: ColorToken::Title,
        });
    }
    ops.push(DrawOp::Text {
        text: title.to_owned(),
        at: Point::new(x + SECTION_PAD, baseline),
        size: SECTION_SIZE,
        font: TextFont::Bold,
        anchor: TextAnchor::Start,
        color: ColorToken::Title,
    });
    (x, frame_top, right, frame_bottom)
}

/// How far a tempo mark's quarter note reaches above its baseline.
pub(super) fn tempo_height(ctx: &Context<'_>) -> f32 {
    (ctx.fonts.music.bbox(Glyph::MetronomeQuarter).y_max * TEMPO_NOTE_SCALE).max(TEMPO_SIZE)
}

/// An ending bracket from `left` to `right`, its line at the top of the row. The line runs
/// from measure to measure; only the bracket's own ends keep clear of the barline.
pub(super) fn draw_ending(
    left: f32,
    right: f32,
    ending: &Ending,
    baseline: f32,
    ops: &mut Vec<DrawOp>,
) {
    let y = baseline - ENDING_HOOK;
    let open = ending.label.is_some();
    let start = if open { left + 0.2 } else { left };
    let end = if ending.closed { right - 0.2 } else { right };
    let mut line = |from: Point, to: Point| {
        ops.push(DrawOp::Line {
            from,
            to,
            thickness: FRAME_THICKNESS,
            color: ColorToken::Annotation,
        });
    };
    line(Point::new(start, y), Point::new(end, y));
    if open {
        line(Point::new(start, y), Point::new(start, y + ENDING_HOOK));
    }
    if ending.closed {
        line(Point::new(end, y), Point::new(end, y + ENDING_HOOK));
    }
    if let Some(label) = &ending.label {
        ops.push(DrawOp::Text {
            text: label.clone(),
            at: Point::new(start + 0.4, y + ENDING_SIZE),
            size: ENDING_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Start,
            color: ColorToken::Annotation,
        });
    }
}
