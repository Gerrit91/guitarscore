//! Signs with a line over all the beats they are held for, across barlines and from line to
//! line, up to the last note: a bold `B V` for a barre, `rasg.` with dashes for rasgueados, as
//! Guitar Pro draws them.

use std::sync::Arc;

use gscore_model::{Barre, MarkKind};

use super::{MeasureMarks, Placed};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::measure::MeasureLayout;
use crate::movable::tag_run;
use crate::ornaments::draw_dashes;

/// Gap between the sign and its line, and between a line's end and the next sign.
const GAP: f32 = 0.45;
/// How far past the middle of its last note the line ends: at the notehead's edge.
const TAIL: f32 = 0.6;
/// How far a barre's hook comes down, and how far the end of the dashes reaches each way.
const HOOK: f32 = 0.6;
const TICK: f32 = 0.4;
const THICKNESS: f32 = 0.14;
/// The shortest line drawn.
const SHORTEST: f32 = 0.5;

/// What is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Barre(Barre),
    Rasgueado,
}

impl Sign {
    /// The sign's size.
    fn size(self) -> f32 {
        match self {
            Sign::Barre(_) => 1.7,
            Sign::Rasgueado => 1.4,
        }
    }

    /// How far its line is above its baseline.
    fn rise(self) -> f32 {
        match self {
            Sign::Barre(_) => 0.6,
            Sign::Rasgueado => 0.35,
        }
    }

    /// The text, its face and its width.
    fn text(self, ctx: &Context<'_>) -> (String, TextFont, f32) {
        match self {
            Sign::Barre(barre) => {
                let label = barre.label();
                let width = crate::pdf::bold_text_width(&label, self.size());
                (label, TextFont::Bold, width)
            }
            Sign::Rasgueado => {
                let label = "rasg.".to_owned();
                let width = ctx.fonts.text.width(&label, self.size());
                (label, TextFont::Regular, width)
            }
        }
    }
}

/// The part of a held sign in one measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Part {
    sign: Sign,
    /// The first and last column under it.
    from: usize,
    to: usize,
    /// Whether it starts and ends in this measure.
    starts: bool,
    ends: bool,
}

/// Finds the barres and rasgueados of a track's `measures` and gives each measure its parts:
/// beats one after the other with the same sign are one.
pub(super) fn plan(measures: &[Arc<MeasureLayout>], marks: &mut [MeasureMarks]) {
    let barres = |measure: &MeasureLayout| -> Vec<Option<Sign>> {
        let barres = measure.column_barres();
        barres.map(|barre| barre.map(Sign::Barre)).collect()
    };
    plan_row(measures, marks, barres, |marks| &mut marks.barres);
    let rasgueados = |measure: &MeasureLayout| -> Vec<Option<Sign>> {
        let rasgueados = measure.column_rasgueados();
        rasgueados.map(|on| on.then_some(Sign::Rasgueado)).collect()
    };
    plan_row(measures, marks, rasgueados, |marks| &mut marks.rasgueados);
}

/// [`plan`] for one kind of sign: the one on each column of a measure, and where its parts go.
fn plan_row(
    measures: &[Arc<MeasureLayout>],
    marks: &mut [MeasureMarks],
    signs: impl Fn(&MeasureLayout) -> Vec<Option<Sign>>,
    row: fn(&mut MeasureMarks) -> &mut Vec<Part>,
) {
    let last_part = |marks: &mut [MeasureMarks], measure: usize, change: &dyn Fn(&mut Part)| {
        if let Some(part) = marks
            .get_mut(measure)
            .and_then(|marks| row(marks).last_mut())
        {
            change(part);
        }
    };
    let mut held: Option<Sign> = None;
    // The measure of the part before.
    let mut before: Option<usize> = None;
    for (index, measure) in measures.iter().enumerate() {
        for (column, sign) in signs(measure).into_iter().enumerate() {
            let goes_on = sign.is_some() && sign == held;
            if held.is_some()
                && !goes_on
                && let Some(at) = before
            {
                last_part(marks, at, &|part| part.ends = true);
            }
            held = sign;
            let Some(sign) = sign else {
                continue;
            };
            if goes_on && before == Some(index) {
                last_part(marks, index, &|part| part.to = column);
                continue;
            }
            if let Some(marks) = marks.get_mut(index) {
                row(marks).push(Part {
                    sign,
                    from: column,
                    to: column,
                    starts: !goes_on,
                    ends: false,
                });
                before = Some(index);
            }
        }
    }
    if held.is_some()
        && let Some(at) = before
    {
        last_part(marks, at, &|part| part.ends = true);
    }
}

/// Draws a measure's `parts` on `baseline`. One that goes on from the line before is named
/// again at the start of its line.
pub(super) fn draw(
    parts: &[Part],
    kind: MarkKind,
    placed: &Placed<'_>,
    xs: &[f32],
    baseline: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    // Where the sign before ends: the next one never runs into it.
    let mut free = f32::NEG_INFINITY;
    for part in parts {
        let Some(&first) = xs.get(part.from) else {
            continue;
        };
        let from = ops.len();
        let goes_on = (!part.starts, !part.ends);
        let mut line = placed.left;
        if part.starts || placed.first {
            let (text, font, width) = part.sign.text(ctx);
            // Over the middle of its first note.
            let x = (first - width / 2.0).max(placed.left).max(free);
            line = x + width + GAP;
            free = line;
            ops.push(DrawOp::Text {
                text,
                at: Point::new(x, baseline),
                size: part.sign.size(),
                font,
                anchor: TextAnchor::Start,
                color: ColorToken::Notation,
            });
        }
        let y = baseline - part.sign.rise();
        let end = match xs.get(part.to) {
            Some(&last) if part.ends => last + TAIL,
            _ => placed.right,
        };
        if end - line < SHORTEST {
            tag_run(ops, from, kind, first, baseline, goes_on);
            continue;
        }
        let stroke = |from, to| DrawOp::Line {
            from,
            to,
            thickness: THICKNESS,
            color: ColorToken::Notation,
        };
        let (above, below) = match part.sign {
            Sign::Barre(_) => {
                ops.push(stroke(Point::new(line, y), Point::new(end, y)));
                (0.0, HOOK)
            }
            Sign::Rasgueado => {
                draw_dashes(line, end, y, ColorToken::Notation, ops);
                (TICK, TICK)
            }
        };
        if part.ends {
            ops.push(stroke(
                Point::new(end, y - above),
                Point::new(end, y + below),
            ));
        }
        tag_run(ops, from, kind, first, baseline, goes_on);
        free = free.max(end + GAP);
    }
}
