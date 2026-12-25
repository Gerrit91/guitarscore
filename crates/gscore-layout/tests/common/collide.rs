//! A generic collision check: the ink boxes of every glyph and text a layout draws, and
//! the pairs of them that overlap.
//!
//! Filled rectangles (beams) count; lines, polygons and curves are left out (stems,
//! staff lines and slurs touch notes by design), and so do the paper masks behind fret
//! numbers. Glyphs are boxed by the music font's bounding boxes and texts by the text
//! metrics (cap height above the baseline, a descent below it only where a letter
//! reaches down).

use gscore_layout::{ColorToken, DrawOp, Fonts, Glyph, Layout, TextAnchor};

/// How far two boxes must reach into each other, both ways, to count as a collision (in
/// staff spaces): font boxes are a little generous, and stacked glyphs (time signature
/// digits) touch.
const EPSILON: f32 = 0.08;

/// What an ink box is, for reports and for telling expected overlaps apart.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ink {
    Glyph(Glyph),
    Text {
        text: String,
        color: ColorToken,
    },
    VerticalText(String),
    /// A filled rectangle: a beam, a multi-bar rest's bar.
    Rect(ColorToken),
}

/// One drawn thing's box, in page coordinates (y down).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InkBox {
    pub(crate) ink: Ink,
    /// Index of the draw operation in [`Layout::ops`].
    pub(crate) op: usize,
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl InkBox {
    fn overlap(&self, other: &InkBox) -> Option<(f32, f32)> {
        let x = self.right.min(other.right) - self.left.max(other.left);
        let y = self.bottom.min(other.bottom) - self.top.max(other.top);
        (x > EPSILON && y > EPSILON).then_some((x, y))
    }
}

/// Characters of the text font that reach below the baseline.
fn descends(text: &str) -> bool {
    text.chars().any(|c| "gjpqy(),;[]{}|".contains(c))
}

/// Characters that reach above the cap height.
fn ascends_high(text: &str) -> bool {
    text.chars().any(|c| "()[]{}|".contains(c))
}

/// The ink boxes of every glyph and text in `layout`, Paper-colored ones (masks) left out.
pub(crate) fn ink_boxes(layout: &Layout, fonts: &Fonts) -> Vec<InkBox> {
    let mut boxes = Vec::new();
    for (op, draw) in layout.ops.iter().enumerate() {
        match draw {
            DrawOp::Glyph {
                glyph,
                at,
                scale,
                color,
            } if *color != ColorToken::Paper => {
                let b = fonts.music.bbox(*glyph);
                boxes.push(InkBox {
                    ink: Ink::Glyph(*glyph),
                    op,
                    left: at.x + b.x_min * scale,
                    top: at.y - b.y_max * scale,
                    right: at.x + b.x_max * scale,
                    bottom: at.y - b.y_min * scale,
                });
            }
            DrawOp::Text {
                text,
                at,
                size,
                anchor,
                color,
                ..
            } if *color != ColorToken::Paper && !text.trim().is_empty() => {
                let width = fonts.text.width(text, *size);
                let left = match anchor {
                    TextAnchor::Start => at.x,
                    TextAnchor::Middle => at.x - width / 2.0,
                    TextAnchor::End => at.x - width,
                };
                let cap = fonts.text.cap_height * size;
                let top = if ascends_high(text) {
                    at.y - cap - 0.1 * size
                } else {
                    at.y - cap
                };
                let bottom = if descends(text) {
                    at.y + 0.22 * size
                } else {
                    at.y
                };
                boxes.push(InkBox {
                    ink: Ink::Text {
                        text: text.clone(),
                        color: *color,
                    },
                    op,
                    left,
                    top,
                    right: left + width,
                    bottom,
                });
            }
            DrawOp::Rect { rect, color }
                if !matches!(color, ColorToken::Paper | ColorToken::Cursor) =>
            {
                boxes.push(InkBox {
                    ink: Ink::Rect(*color),
                    op,
                    left: rect.origin.x,
                    top: rect.origin.y,
                    right: rect.origin.x + rect.width,
                    bottom: rect.origin.y + rect.height,
                });
            }
            DrawOp::VerticalText { text, at, size, .. } => {
                let length = fonts.text.width(text, *size);
                boxes.push(InkBox {
                    ink: Ink::VerticalText(text.clone()),
                    op,
                    left: at.x - fonts.text.cap_height * size,
                    top: at.y - length / 2.0,
                    right: at.x,
                    bottom: at.y + length / 2.0,
                });
            }
            _ => {}
        }
    }
    boxes
}

/// Whether `a` and `b` overlapping is part of the design rather than a collision.
fn expected(a: &InkBox, b: &InkBox) -> bool {
    use Glyph::*;
    match (&a.ink, &b.ink) {
        // The same mark at the same place, drawn once per note of a chord (a chord's
        // "P.M." or trill), or a unison of two voices sharing its notehead: one ink.
        (x, y) if x == y && (a.left - b.left).abs() < 0.01 && (a.top - b.top).abs() < 0.01 => true,
        // The parentheses of a chord's ghost notes in thirds, one column of them: they
        // read as one tall parenthesis.
        (Ink::Glyph(x), Ink::Glyph(y))
            if x == y
                && matches!(x, ParenthesisLeft | ParenthesisRight)
                && (a.left - b.left).abs() < 0.01 =>
        {
            true
        }
        // Diamond heads a third apart touch at their tips, as engraved.
        (Ink::Glyph(NoteheadHarmonic), Ink::Glyph(NoteheadHarmonic))
            if (a.left - b.left).abs() < 0.01
                && a.bottom.min(b.bottom) - a.top.max(b.top) < 0.2 =>
        {
            true
        }
        // Beam pieces meet at their stems, and stack.
        (Ink::Rect(_), Ink::Rect(_)) => true,
        // A metronome mark's note and its dot.
        (
            Ink::Glyph(
                MetronomeHalf | MetronomeQuarter | Metronome8th | Metronome16th | Metronome32nd,
            ),
            Ink::Glyph(MetronomeDot),
        ) => true,
        // The system's bracket or brace hooks over the clef's top: the font boxes touch,
        // the ink does not.
        (Ink::Glyph(BracketTop | BracketBottom | Brace), Ink::Glyph(GClef | FClef | CClef)) => true,
        // A flag meets its own notehead at the stem: an up stem's flag starts at the
        // notehead's right edge, a down stem's at its left edge.
        (Ink::Glyph(Flag(flag)), Ink::Glyph(head)) if is_notehead(*head) => {
            let glyph = Flag(*flag);
            if glyph.name().ends_with("Up") {
                a.left >= b.right - 0.25
            } else {
                (a.left - b.left).abs() < 0.15 && b.bottom - a.top < 0.35
            }
        }
        _ => false,
    }
}

fn is_notehead(glyph: Glyph) -> bool {
    use Glyph::*;
    matches!(
        glyph,
        NoteheadWhole
            | NoteheadHalf
            | NoteheadBlack
            | NoteheadX
            | NoteheadCircleX
            | NoteheadDiamond
            | NoteheadTriangle
            | NoteheadHarmonic
    )
}

/// Whether the pair is expected in either order.
fn expected_either(a: &InkBox, b: &InkBox) -> bool {
    expected(a, b) || expected(b, a)
}

/// A collision: two ink boxes that overlap, and by how much.
#[derive(Debug, Clone)]
pub(crate) struct Collision {
    pub(crate) a: InkBox,
    pub(crate) b: InkBox,
    pub(crate) overlap: (f32, f32),
}

impl std::fmt::Display for Collision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?} [{:.2},{:.2}..{:.2},{:.2}] overlaps {:?} [{:.2},{:.2}..{:.2},{:.2}] by {:.2}x{:.2}",
            self.a.ink,
            self.a.left,
            self.a.top,
            self.a.right,
            self.a.bottom,
            self.b.ink,
            self.b.left,
            self.b.top,
            self.b.right,
            self.b.bottom,
            self.overlap.0,
            self.overlap.1
        )
    }
}

/// Every pair of ink boxes in `layout` that collide.
pub(crate) fn collisions(layout: &Layout, fonts: &Fonts) -> Vec<Collision> {
    let mut boxes = ink_boxes(layout, fonts);
    boxes.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut found = Vec::new();
    for (i, a) in boxes.iter().enumerate() {
        for b in boxes.iter().skip(i + 1) {
            if b.left >= a.right {
                break;
            }
            if let Some(overlap) = a.overlap(b)
                && !expected_either(a, b)
            {
                found.push(Collision {
                    a: a.clone(),
                    b: b.clone(),
                    overlap,
                });
            }
        }
    }
    found
}

/// The 1-based measure number at `x` on the system around `y` of `layout`'s primary
/// track, for reports.
pub(crate) fn measure_at(layout: &Layout, x: f32, y: f32) -> Option<usize> {
    let places = &layout.places;
    let system = places
        .systems
        .iter()
        .enumerate()
        .filter(|(_, s)| s.top <= y + 12.0)
        .map(|(i, _)| i)
        .next_back()?;
    places
        .measures
        .iter()
        .find(|m| m.system == system && m.left <= x && x <= m.right)
        .map(|m| m.measure.get() + 1)
}

/// Panics with every collision in `layout`, each with its measure.
pub(crate) fn assert_no_collisions(layout: &Layout, what: &str) {
    let fonts = Fonts::bundled().unwrap();
    let found = collisions(layout, &fonts);
    if !found.is_empty() {
        let lines: Vec<String> = found
            .iter()
            .map(|c| {
                let bar = measure_at(layout, c.a.left.max(c.b.left), c.a.top.max(c.b.top));
                format!("  bar {bar:?}: {c}")
            })
            .collect();
        panic!("{what}: {} collisions\n{}", found.len(), lines.join("\n"));
    }
}

/// The page as SVG cropped to the area around `collision`, both boxes outlined in red,
/// for looking at a collision (`COLLIDE_SPOTS=<dir>` in the tests).
pub(crate) fn spot_svg(layout: &Layout, collision: &Collision) -> String {
    let svg = gscore_layout::to_svg(layout, &gscore_layout::Theme::LIGHT, 1.5);
    let left = collision.a.left.min(collision.b.left) - 10.0;
    let top = collision.a.top.min(collision.b.top) - 8.0;
    let width = collision.a.right.max(collision.b.right) - left + 10.0;
    let height = collision.a.bottom.max(collision.b.bottom) - top + 8.0;
    let mut svg = svg.replacen("viewBox=\"0 0 ", "data-page=\"0 0 ", 1);
    let header_end = svg.find('>').unwrap();
    svg.insert_str(
        header_end,
        &format!(" viewBox=\"{left} {top} {width} {height}\""),
    );
    // Physical size: 10 px per staff space.
    let size_start = svg.find("width=\"").unwrap();
    let size_end = svg[size_start..].find("data-page").unwrap() + size_start;
    svg.replace_range(
        size_start..size_end,
        &format!("width=\"{}\" height=\"{}\" ", width * 20.0, height * 20.0),
    );
    let outlines: String = [&collision.a, &collision.b]
        .iter()
        .map(|b| {
            format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"red\" stroke-width=\"0.05\"/>\n",
                b.left,
                b.top,
                b.right - b.left,
                b.bottom - b.top
            )
        })
        .collect();
    svg.replace("</svg>", &format!("{outlines}</svg>"))
}
