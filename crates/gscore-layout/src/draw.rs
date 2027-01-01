//! The output of layout: positioned drawing operations with semantic colors.
//!
//! Coordinates are in **staff spaces** (the distance between two lines of a five-line staff
//! in the music font, a quarter of its em), x to the right and y **down**, with the origin
//! at the top-left corner of the page. Renderers scale them (see
//! [`crate::LayoutOptions::staff_space_mm`]).

use crate::glyph::Glyph;

/// A point in staff spaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Distance from the left edge.
    pub x: f32,
    /// Distance from the top edge (y grows downwards).
    pub y: f32,
}

impl Point {
    /// The point at `x`, `y`.
    pub const fn new(x: f32, y: f32) -> Self {
        Point { x, y }
    }
}

/// An axis-aligned rectangle in staff spaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// The top-left corner.
    pub origin: Point,
    /// Width (not negative).
    pub width: f32,
    /// Height (not negative).
    pub height: f32,
}

/// What a drawn element is, so the renderer can pick its color from a theme. Layout never
/// chooses colors itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorToken {
    /// The page background. Also used to mask staff lines behind fret numbers.
    Paper,
    /// Staff (string) lines.
    Staff,
    /// Barlines.
    Barline,
    /// Fret numbers and other note text on the staff.
    FretNumber,
    /// Music symbols: clefs, time signatures, rests.
    Notation,
    /// Title and other song information.
    Title,
    /// Small annotations: measure numbers, tuning, tempo.
    Annotation,
    /// A sound change badge behind its waveform and name.
    SoundChange,
    /// The color behind a highlighted beat or note.
    Highlight(gscore_model::Highlight),
    /// The border around that color.
    HighlightEdge(gscore_model::Highlight),
    /// The edit cursor.
    Cursor,
    /// Fret numbers of one voice (0 for the first), with
    /// [`crate::LayoutOptions::mark_voices`].
    VoiceFret(u8),
    /// Music symbols of one voice, with [`crate::LayoutOptions::mark_voices`].
    VoiceNotation(u8),
}

impl ColorToken {
    /// The same ink as `voice`'s own; lines, texts and paper belong to no voice.
    fn of_voice(self, voice: u8) -> Self {
        match self {
            ColorToken::FretNumber => ColorToken::VoiceFret(voice),
            ColorToken::Notation => ColorToken::VoiceNotation(voice),
            other => other,
        }
    }

    /// Whether this is the ink of fret numbers.
    pub(crate) fn is_fret(self) -> bool {
        matches!(self, ColorToken::FretNumber | ColorToken::VoiceFret(_))
    }
}

/// Gives the operations drawn since `from` to `voice`, where the layout marks voices; with
/// no voice they stay everyone's.
pub(crate) fn mark_voice(
    ops: &mut [DrawOp],
    from: usize,
    voice: Option<usize>,
    ctx: &crate::Context<'_>,
) {
    if let Some(voice) = voice {
        crate::movable::tags_of_voice(ops, from, voice);
    }
    let Some(voice) = voice.filter(|_| ctx.options.mark_voices) else {
        return;
    };
    let voice = u8::try_from(voice).unwrap_or(u8::MAX);
    for op in ops.iter_mut().skip(from) {
        if let Some(color) = op.color_mut() {
            *color = color.of_voice(voice);
        }
    }
}

/// Which text font a [`DrawOp::Text`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextFont {
    /// The regular text face.
    Regular,
    /// The bold text face.
    Bold,
}

/// Where a text's position is, horizontally.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAnchor {
    /// The position is the start (left end) of the text.
    Start,
    /// The position is the middle of the text.
    Middle,
    /// The position is the end (right end) of the text.
    End,
}

/// One drawing operation.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawOp {
    /// A straight line.
    Line {
        /// Start point.
        from: Point,
        /// End point.
        to: Point,
        /// Line thickness in staff spaces.
        thickness: f32,
        /// What the line is.
        color: ColorToken,
    },
    /// A filled rectangle.
    Rect {
        /// The rectangle.
        rect: Rect,
        /// What the rectangle is.
        color: ColorToken,
    },
    /// A filled polygon (convex), for solid arrowheads.
    Polygon {
        /// The corners, in order.
        points: Vec<Point>,
        /// What the polygon is.
        color: ColorToken,
    },
    /// A cubic Bézier curve, for slurs, ties and bends.
    Curve {
        /// Start point.
        from: Point,
        /// End point.
        to: Point,
        /// First control point, next to `from`.
        control1: Point,
        /// Second control point, next to `to`.
        control2: Point,
        /// Line thickness in staff spaces.
        thickness: f32,
        /// What the curve is.
        color: ColorToken,
    },
    /// A slur or a tie: a cubic Bézier center line drawn thickest in its middle and thinning
    /// towards its ends, as engravers draw them. [`DrawOp::slur_outline`] gives its outline
    /// and [`DrawOp::slur_pieces`] short straight pieces of it, for renderers that cannot
    /// fill it.
    Slur {
        /// Start point (of the center line).
        from: Point,
        /// End point.
        to: Point,
        /// First control point.
        control1: Point,
        /// Second control point.
        control2: Point,
        /// Thickness in its middle, in staff spaces.
        thickness: f32,
        /// Thickness at its ends.
        end_thickness: f32,
        /// What the slur is.
        color: ColorToken,
    },
    /// A music-font glyph, by SMuFL name. The renderer resolves the code point.
    Glyph {
        /// The glyph.
        glyph: Glyph,
        /// The glyph's origin (on its baseline).
        at: Point,
        /// Scale relative to the normal size (1.0: one em is four staff spaces).
        scale: f32,
        /// What the glyph is.
        color: ColorToken,
    },
    /// A run of text in the text font.
    Text {
        /// The text.
        text: String,
        /// Position of the baseline; see `anchor` for the horizontal meaning.
        at: Point,
        /// Font size (em) in staff spaces.
        size: f32,
        /// Regular or bold.
        font: TextFont,
        /// Horizontal anchoring of `at`.
        anchor: TextAnchor,
        /// What the text is.
        color: ColorToken,
    },
    /// Text turned 90° anticlockwise, reading upwards (a track's name before its staves):
    /// centered on `at` along its length, its baseline on the vertical line through `at`
    /// (the letters stand to its left).
    VerticalText {
        /// The text.
        text: String,
        /// The middle of the baseline.
        at: Point,
        /// Font size (em) in staff spaces.
        size: f32,
        /// Regular or bold.
        font: TextFont,
        /// What the text is.
        color: ColorToken,
    },
    /// Whose mark the operations before this are, while a layout is made: it draws nothing,
    /// and no finished layout has one.
    Mark(crate::movable::MarkTag),
}

/// How many pieces a slur's outline is made of.
const SLUR_PIECES: usize = 24;

/// A point of a cubic Bézier curve and its direction there, at `t` (0 to 1).
fn bezier(points: [Point; 4], t: f32) -> (Point, Point) {
    let [p0, p1, p2, p3] = points;
    let u = 1.0 - t;
    let at = |a: f32, b: f32, c: f32, d: f32| {
        u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
    };
    let slope = |a: f32, b: f32, c: f32, d: f32| {
        3.0 * u * u * (b - a) + 6.0 * u * t * (c - b) + 3.0 * t * t * (d - c)
    };
    (
        Point::new(at(p0.x, p1.x, p2.x, p3.x), at(p0.y, p1.y, p2.y, p3.y)),
        Point::new(slope(p0.x, p1.x, p2.x, p3.x), slope(p0.y, p1.y, p2.y, p3.y)),
    )
}

/// A slur's center line as points along it, with its thickness at each: the middle's
/// thickness, thinning smoothly to the ends'.
fn slur_samples(
    points: [Point; 4],
    thickness: f32,
    end_thickness: f32,
) -> Vec<(Point, Point, f32)> {
    (0..=SLUR_PIECES)
        .map(|i| {
            let t = i as f32 / SLUR_PIECES as f32;
            let (at, slope) = bezier(points, t);
            let length = (slope.x * slope.x + slope.y * slope.y).sqrt().max(1e-6);
            let normal = Point::new(-slope.y / length, slope.x / length);
            let width = end_thickness + (thickness - end_thickness) * 4.0 * t * (1.0 - t);
            (at, normal, width)
        })
        .collect()
}

impl DrawOp {
    fn color_mut(&mut self) -> Option<&mut ColorToken> {
        match self {
            DrawOp::Line { color, .. }
            | DrawOp::Rect { color, .. }
            | DrawOp::Polygon { color, .. }
            | DrawOp::Curve { color, .. }
            | DrawOp::Slur { color, .. }
            | DrawOp::Glyph { color, .. }
            | DrawOp::Text { color, .. }
            | DrawOp::VerticalText { color, .. } => Some(color),
            DrawOp::Mark(_) => None,
        }
    }

    /// Points along a curve or a slur, its ends among them; `None` for any other operation.
    pub(crate) fn course(&self) -> Option<impl Iterator<Item = Point> + use<>> {
        let (DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            ..
        }
        | DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            ..
        }) = self
        else {
            return None;
        };
        let ends = [*from, *control1, *control2, *to];
        Some((0..=16_u8).map(move |step| {
            let t = f32::from(step) / 16.0;
            let u = 1.0 - t;
            let shares = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let zero = Point::new(0.0, 0.0);
            ends.iter().zip(shares).fold(zero, |sum, (point, share)| {
                Point::new(sum.x + point.x * share, sum.y + point.y * share)
            })
        }))
    }

    /// The outline of a [`DrawOp::Slur`] as a closed polygon (one side out, the other
    /// back); empty for any other operation.
    pub fn slur_outline(&self) -> Vec<Point> {
        let DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            thickness,
            end_thickness,
            ..
        } = self
        else {
            return Vec::new();
        };
        let samples = slur_samples(
            [*from, *control1, *control2, *to],
            *thickness,
            *end_thickness,
        );
        let side = |(at, normal, width): &(Point, Point, f32), sign: f32| {
            Point::new(
                at.x + normal.x * width / 2.0 * sign,
                at.y + normal.y * width / 2.0 * sign,
            )
        };
        samples
            .iter()
            .map(|sample| side(sample, 1.0))
            .chain(samples.iter().rev().map(|sample| side(sample, -1.0)))
            .collect()
    }

    /// A [`DrawOp::Slur`] as short straight pieces along its center line, each with its
    /// thickness, for a renderer to stroke; empty for any other operation.
    pub fn slur_pieces(&self) -> Vec<(Point, Point, f32)> {
        let DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            thickness,
            end_thickness,
            ..
        } = self
        else {
            return Vec::new();
        };
        let samples = slur_samples(
            [*from, *control1, *control2, *to],
            *thickness,
            *end_thickness,
        );
        samples
            .windows(2)
            .filter_map(|pair| match pair {
                [(a, _, wa), (b, _, wb)] => Some((*a, *b, (wa + wb) / 2.0)),
                _ => None,
            })
            .collect()
    }
}

/// How far up and down `ops` draw anything (top, bottom), glyphs by their font boxes in
/// `music`; `None` when they draw nothing. Curves are bounded by their control points.
pub fn ops_span(ops: &[DrawOp], music: &crate::MusicFont) -> Option<(f32, f32)> {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    let mut take = |low: f32, high: f32| {
        if low.is_finite() && high.is_finite() {
            top = top.min(low);
            bottom = bottom.max(high);
        }
    };
    for op in ops {
        match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                ..
            } => take(
                from.y.min(to.y) - thickness / 2.0,
                from.y.max(to.y) + thickness / 2.0,
            ),
            DrawOp::Rect { rect, .. } => take(rect.origin.y, rect.origin.y + rect.height),
            DrawOp::Polygon { points, .. } => {
                for point in points {
                    take(point.y, point.y);
                }
            }
            DrawOp::Curve {
                from,
                to,
                control1,
                control2,
                ..
            }
            | DrawOp::Slur {
                from,
                to,
                control1,
                control2,
                ..
            } => {
                for point in [from, to, control1, control2] {
                    take(point.y, point.y);
                }
            }
            DrawOp::Glyph {
                glyph, at, scale, ..
            } => {
                // Font boxes are in staff spaces with y up; the page's y goes down.
                let bbox = music.bbox(*glyph);
                take(at.y - bbox.y_max * scale, at.y - bbox.y_min * scale);
            }
            DrawOp::Text { at, size, .. } => take(at.y - size, at.y + size * 0.3),
            DrawOp::VerticalText { at, size, .. } => take(at.y - size, at.y + size),
            DrawOp::Mark(_) => {}
        }
    }
    (top.is_finite() && bottom >= top).then_some((top, bottom))
}
