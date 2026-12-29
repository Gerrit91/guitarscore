//! Signs and letters as outlines in an SVG document, each defined once and placed where it is
//! drawn.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::LayoutError;
use crate::draw::{DrawOp, Point, TextAnchor, TextFont};
use crate::pdf::PdfFonts;
use crate::theme::Theme;

/// The size outlines are defined at, for whole numbers with enough detail.
const EM: f32 = 1000.0;

/// A font by the letter its outlines' names start with.
struct Face<'a> {
    name: char,
    font: FontRef<'a>,
}

impl<'a> Face<'a> {
    fn new(name: char, bytes: &'a [u8]) -> Result<Self, LayoutError> {
        let font = FontRef::new(bytes).map_err(|e| LayoutError::Font(e.to_string()))?;
        Ok(Face { name, font })
    }

    fn has(&self, character: char) -> bool {
        self.font.charmap().map(character).is_some()
    }

    /// The glyphs of `text` with their places from 0 on, and how wide they are together, in
    /// [`EM`]s.
    fn glyphs(&self, text: &str) -> (Vec<(GlyphId, f32)>, f32) {
        let map = self.font.charmap();
        let metrics = self
            .font
            .glyph_metrics(Size::new(EM), LocationRef::default());
        let mut x = 0.0;
        let glyphs = text
            .chars()
            .map(|character| {
                let id = map.map(character).unwrap_or_default();
                let at = x;
                x += metrics.advance_width(id).unwrap_or(0.0);
                (id, at)
            })
            .collect();
        (glyphs, x)
    }

    /// The outline of `glyph` as an SVG path; empty for a space.
    fn path(&self, glyph: GlyphId) -> String {
        let mut pen = Pen(String::new());
        if let Some(outline) = self.font.outline_glyphs().get(glyph) {
            let settings = DrawSettings::unhinted(Size::new(EM), LocationRef::default());
            // A glyph that cannot be read is left out, as in the image and the PDF.
            let _ = outline.draw(settings, &mut pen);
        }
        pen.0
    }
}

/// Writes an outline as path data, turned over: fonts count upwards.
struct Pen(String);

impl Pen {
    fn add(&mut self, letter: char, numbers: &[f32]) {
        self.0.push(letter);
        for (index, pair) in numbers.chunks(2).enumerate() {
            if let [x, y] = pair {
                let space = if index == 0 { "" } else { " " };
                let _ = write!(self.0, "{space}{} {}", round(*x), round(-y));
            }
        }
    }
}

/// `value` with one decimal, or none where it is whole.
fn round(value: f32) -> f32 {
    // Adding 0 takes away the sign of a negative zero.
    (value * 10.0).round() / 10.0 + 0.0
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add('M', &[x, y]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add('L', &[x, y]);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.add('Q', &[cx, cy, x, y]);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.add('C', &[cx0, cy0, cx1, cy1, x, y]);
    }

    fn close(&mut self) {
        self.0.push('Z');
    }
}

/// The outlines used on a page.
pub(crate) struct Outlines<'a> {
    music: Face<'a>,
    /// For the signs `music` does not have.
    fallback: Option<Face<'a>>,
    text: Face<'a>,
    bold: Face<'a>,
    /// Each one used, by its font and glyph.
    used: BTreeMap<(char, u32), String>,
}

impl<'a> Outlines<'a> {
    pub(crate) fn new(fonts: &PdfFonts<'a>) -> Result<Self, LayoutError> {
        let fallback = fonts.fallback_music.map(|font| Face::new('f', font));
        Ok(Outlines {
            music: Face::new('m', fonts.music)?,
            fallback: fallback.transpose()?,
            text: Face::new('t', fonts.text)?,
            bold: Face::new('b', fonts.bold)?,
            used: BTreeMap::new(),
        })
    }

    /// The definitions of all outlines used, for `<defs>`.
    pub(crate) fn defs(&self) -> String {
        let mut out = String::new();
        for ((font, glyph), path) in &self.used {
            let _ = writeln!(out, "<path id=\"{font}{glyph}\" d=\"{path}\"/>");
        }
        out
    }

    /// Writes `op` if it is a sign or letters; false for anything else.
    pub(crate) fn write(&mut self, out: &mut String, op: &DrawOp, theme: &Theme) -> bool {
        let (text, at, size, anchor, turned, color) = match op {
            DrawOp::Glyph {
                glyph,
                at,
                scale,
                color,
            } => {
                // One em of a SMuFL font is four staff spaces.
                let text = glyph.codepoint().to_string();
                (text, *at, 4.0 * scale, TextAnchor::Start, false, *color)
            }
            DrawOp::Text {
                text,
                at,
                size,
                anchor,
                color,
                ..
            } => (text.clone(), *at, *size, *anchor, false, *color),
            // Reading upwards, centered on its place.
            DrawOp::VerticalText {
                text,
                at,
                size,
                color,
                ..
            } => (text.clone(), *at, *size, TextAnchor::Middle, true, *color),
            _ => return false,
        };
        let face = match op {
            DrawOp::Text { font, .. } | DrawOp::VerticalText { font, .. } => match font {
                TextFont::Regular => &self.text,
                TextFont::Bold => &self.bold,
            },
            _ => match &self.fallback {
                Some(fallback) if !text.chars().all(|sign| self.music.has(sign)) => fallback,
                _ => &self.music,
            },
        };
        let (glyphs, wide) = face.glyphs(&text);
        let start = match anchor {
            TextAnchor::Start => 0.0,
            TextAnchor::Middle => -wide / 2.0,
            TextAnchor::End => -wide,
        };
        let Point { x, y } = at;
        let turn = if turned { " rotate(-90)" } else { "" };
        let mut placed = String::new();
        for (glyph, offset) in glyphs {
            let key = (face.name, glyph.to_u32());
            let path = self.used.entry(key).or_insert_with(|| face.path(glyph));
            if !path.is_empty() {
                let (font, glyph) = key;
                let offset = round(start + offset);
                let _ = write!(
                    placed,
                    "<use xlink:href=\"#{font}{glyph}\" x=\"{offset}\"/>"
                );
            }
        }
        if !placed.is_empty() {
            let _ = writeln!(
                out,
                "<g fill=\"{}\" transform=\"translate({x:.3} {y:.3}){turn} scale({:.6})\">{placed}</g>",
                theme.color(color),
                size / EM,
            );
        }
        // A space has no outline to define.
        self.used.retain(|_, path| !path.is_empty());
        true
    }
}
