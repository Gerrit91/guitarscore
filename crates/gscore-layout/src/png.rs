//! Draws one page of a layout as a PNG image, with the same drawing operations as the PDF
//! and the SVG.

use skrifa::{FontRef, MetadataProvider};
use vello_cpu::color::AlphaColor;
use vello_cpu::kurbo::{Affine, BezPath, Cap, Line, Rect as Box, Shape, Stroke};
use vello_cpu::peniko::{BlendMode, Blob, Compose, FontData, Mix};
use vello_cpu::{Glyph as PlacedGlyph, Pixmap, RenderContext, Resources};

use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::pdf::{PdfFonts, page_of};
use crate::theme::{Rgb, Theme};
use crate::{Layout, LayoutError};

/// Dots per inch of an exported page: what printers want.
pub const PNG_DPI: f32 = 300.0;

/// The most pixels a side of an image may have.
const MAX_SIDE: f32 = 16_000.0;

/// A font to draw with: its data for the renderer, and its tables.
struct Face<'a> {
    data: FontData,
    font: FontRef<'a>,
}

impl<'a> Face<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, LayoutError> {
        let font = FontRef::new(bytes).map_err(|e| LayoutError::Font(e.to_string()))?;
        Ok(Face {
            data: FontData::new(Blob::from(bytes.to_vec()), 0),
            font,
        })
    }

    /// The glyphs of `text` from 0 on at `size`, and how wide they are together.
    fn glyphs(&self, text: &str, size: f32) -> (Vec<PlacedGlyph>, f32) {
        let map = self.font.charmap();
        let metrics = self.font.glyph_metrics(
            skrifa::instance::Size::new(size),
            skrifa::instance::LocationRef::default(),
        );
        let mut x = 0.0;
        let glyphs = text
            .chars()
            .map(|character| {
                let id = map.map(character).unwrap_or_default();
                let glyph = PlacedGlyph {
                    id: id.to_u32(),
                    x,
                    y: 0.0,
                };
                x += metrics.advance_width(id).unwrap_or(0.0);
                glyph
            })
            .collect();
        (glyphs, x)
    }

    fn has(&self, character: char) -> bool {
        self.font.charmap().map(character).is_some()
    }
}

/// The image being drawn.
struct Canvas {
    context: RenderContext,
    resources: Resources,
}

impl Canvas {
    fn color(&mut self, Rgb(r, g, b): Rgb) {
        self.context.set_paint(AlphaColor::from_rgb8(r, g, b));
    }

    fn stroke(&mut self, path: &BezPath, width: f32, cap: Cap) {
        self.context
            .set_stroke(Stroke::new(f64::from(width)).with_caps(cap));
        self.context.stroke_path(path);
    }

    fn polygon(&mut self, corners: impl Iterator<Item = (f64, f64)>) {
        let mut path = BezPath::new();
        for corner in corners {
            if path.elements().is_empty() {
                path.move_to(corner);
            } else {
                path.line_to(corner);
            }
        }
        if !path.elements().is_empty() {
            path.close_path();
            self.context.fill_path(&path);
        }
    }

    /// `glyphs` of `face` with their origin where `place` puts it.
    fn text(&mut self, face: &Face<'_>, size: f32, place: Affine, glyphs: Vec<PlacedGlyph>) {
        self.context.set_transform(place);
        self.context
            .glyph_run(&mut self.resources, &face.data)
            .font_size(size)
            .hint(false)
            .fill_glyphs(glyphs.into_iter());
        self.context.reset_transform();
    }
}

/// Page `index` (0-based) of `layout` as a PNG image at `dpi` dots per inch (see
/// [`PNG_DPI`]). `staff_space_mm` sets the physical size, as in the PDF. With
/// `transparent`, there is no paper behind the drawing.
pub fn page_to_png(
    layout: &Layout,
    index: usize,
    theme: &Theme,
    staff_space_mm: f32,
    dpi: f32,
    transparent: bool,
    fonts: &PdfFonts<'_>,
) -> Result<Vec<u8>, LayoutError> {
    let page = layout
        .pages
        .get(index)
        .ok_or_else(|| LayoutError::Unsupported(format!("page {}", index.saturating_add(1))))?;
    let scale = staff_space_mm / 25.4 * dpi;
    let (width, height) = ((page.width * scale).ceil(), (page.height * scale).ceil());
    let fits = |side: f32| (1.0..=MAX_SIDE).contains(&side);
    if !fits(width) || !fits(height) {
        return Err(LayoutError::Unsupported(format!(
            "an image of {width} by {height} pixels"
        )));
    }
    // In range, checked above.
    let (width, height) = (width as u16, height as u16);

    let music = Face::new(fonts.music)?;
    let fallback = fonts.fallback_music.map(Face::new).transpose()?;
    let text_face = Face::new(fonts.text)?;
    let bold = Face::new(fonts.bold)?;
    let face = |font: TextFont| match font {
        TextFont::Regular => &text_face,
        TextFont::Bold => &bold,
    };
    let at = |point: Point| {
        (
            f64::from((point.x - page.origin.x) * scale),
            f64::from((point.y - page.origin.y) * scale),
        )
    };

    let mut canvas = Canvas {
        context: RenderContext::new(width, height),
        resources: Resources::new(),
    };
    if !transparent {
        canvas.color(theme.paper);
        canvas
            .context
            .fill_rect(&Box::new(0.0, 0.0, f64::from(width), f64::from(height)));
    }
    for op in &layout.ops {
        if page_of(&layout.pages, op) != index {
            continue;
        }
        match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                color,
            } => {
                canvas.color(theme.color(*color));
                let line = Line::new(at(*from), at(*to)).to_path(0.1);
                canvas.stroke(&line, thickness * scale, Cap::Butt);
            }
            DrawOp::Rect { rect, color } => {
                let far = Point::new(rect.origin.x + rect.width, rect.origin.y + rect.height);
                let bounds = Box::from_points(at(rect.origin), at(far));
                if transparent && *color == ColorToken::Paper {
                    // On a transparent page the paper-colored masks behind fret numbers
                    // take away what is under them, so the background shows through.
                    canvas
                        .context
                        .set_blend_mode(BlendMode::new(Mix::Normal, Compose::Clear));
                    canvas.context.fill_rect(&bounds);
                    canvas.context.set_blend_mode(BlendMode::default());
                } else {
                    canvas.color(theme.color(*color));
                    canvas.context.fill_rect(&bounds);
                }
            }
            DrawOp::Polygon { points, color } => {
                canvas.color(theme.color(*color));
                canvas.polygon(points.iter().map(|point| at(*point)));
            }
            DrawOp::Slur { color, .. } => {
                canvas.color(theme.color(*color));
                canvas.polygon(op.slur_outline().iter().map(|point| at(*point)));
            }
            DrawOp::Curve {
                from,
                to,
                control1,
                control2,
                thickness,
                color,
            } => {
                canvas.color(theme.color(*color));
                let mut path = BezPath::new();
                path.move_to(at(*from));
                path.curve_to(at(*control1), at(*control2), at(*to));
                canvas.stroke(&path, thickness * scale, Cap::Round);
            }
            DrawOp::Glyph {
                glyph,
                at: anchor,
                scale: glyph_scale,
                color,
            } => {
                let character = glyph.codepoint();
                let used = match &fallback {
                    Some(fallback) if !music.has(character) => fallback,
                    _ => &music,
                };
                // One em of a SMuFL font is four staff spaces.
                let size = 4.0 * glyph_scale * scale;
                let (glyphs, _) = used.glyphs(&character.to_string(), size);
                canvas.color(theme.color(*color));
                canvas.text(used, size, Affine::translate(at(*anchor)), glyphs);
            }
            DrawOp::Text {
                text,
                at: anchor,
                size,
                font,
                anchor: alignment,
                color,
            } => {
                let size = size * scale;
                let (glyphs, wide) = face(*font).glyphs(text, size);
                let (x, y) = at(*anchor);
                let x = match alignment {
                    TextAnchor::Start => x,
                    TextAnchor::Middle => x - f64::from(wide) / 2.0,
                    TextAnchor::End => x - f64::from(wide),
                };
                canvas.color(theme.color(*color));
                canvas.text(face(*font), size, Affine::translate((x, y)), glyphs);
            }
            DrawOp::VerticalText {
                text,
                at: anchor,
                size,
                font,
                color,
            } => {
                let size = size * scale;
                let (glyphs, wide) = face(*font).glyphs(text, size);
                let (x, y) = at(*anchor);
                // Reading upwards, centered on the anchor.
                let place = Affine::translate((x, y + f64::from(wide) / 2.0))
                    .pre_rotate(-std::f64::consts::FRAC_PI_2);
                canvas.color(theme.color(*color));
                canvas.text(face(*font), size, place, glyphs);
            }
            DrawOp::Mark(_) => {}
        }
    }
    let mut image = Pixmap::new(width, height);
    canvas.context.flush();
    canvas.context.render(&mut image, &mut canvas.resources);
    image
        .into_png()
        .map_err(|e| LayoutError::Unsupported(format!("writing the image: {e}")))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{Fonts, LayoutOptions, layout_tracks};

    #[test]
    fn a_page_becomes_an_image_of_its_paper_with_ink_on_it() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).unwrap();
        let options = LayoutOptions::default()
            .with_page_setup(&song.page_setup())
            .on_pages();
        let track = gscore_model::TrackIndex::new(0);
        let fonts = Fonts::bundled().unwrap();
        let layout = layout_tracks(&song, &[track], track, &options, &fonts).unwrap();
        let png = |page, dpi, transparent| {
            page_to_png(
                &layout,
                page,
                &Theme::LIGHT,
                options.staff_space_mm,
                dpi,
                transparent,
                &PdfFonts::bundled(),
            )
        };
        let image = Pixmap::from_png(std::io::Cursor::new(png(0, 72.0, false).unwrap())).unwrap();
        // A4 is 595 by 842 points.
        assert!((594..=597).contains(&image.width()), "{}", image.width());
        assert!((841..=844).contains(&image.height()), "{}", image.height());
        let dark = image.data().iter().filter(|dot| dot.r < 100).count();
        assert!(dark > 500, "{dark} dark dots");
        assert_eq!(image.sample(1, 1).r, 255, "the paper's corner");
        assert_eq!(image.sample(1, 1).a, 255, "the paper is opaque");
        let clear = Pixmap::from_png(std::io::Cursor::new(png(0, 72.0, true).unwrap())).unwrap();
        assert_eq!(clear.sample(1, 1).a, 0, "no paper behind the drawing");
        assert!(
            clear.data().iter().filter(|dot| dot.a > 0).count() > 500,
            "the ink is still drawn"
        );
        assert!(png(9, 72.0, false).is_err(), "no such page");
        assert!(png(0, 1.0e6, false).is_err(), "too large");
    }

    #[test]
    fn a_transparent_page_erases_the_paper_masks_behind_fret_numbers() {
        let song = gscore_model::testing::song_with_grace_beat().unwrap();
        let options = LayoutOptions::default()
            .with_page_setup(&song.page_setup())
            .on_pages();
        let track = gscore_model::TrackIndex::new(0);
        let fonts = Fonts::bundled().unwrap();
        let layout = layout_tracks(&song, &[track], track, &options, &fonts).unwrap();
        let dpi = 300.0;
        let scale = options.staff_space_mm / 25.4 * dpi;
        let page = layout.pages.first().unwrap();
        let image = |transparent| {
            let bytes = page_to_png(
                &layout,
                0,
                &Theme::LIGHT,
                options.staff_space_mm,
                dpi,
                transparent,
                &PdfFonts::bundled(),
            )
            .unwrap();
            Pixmap::from_png(std::io::Cursor::new(bytes)).unwrap()
        };
        let clear = image(true);
        let paper = image(false);
        let background = paper.sample(1, 1);
        assert_eq!(
            (background.r, background.g, background.b, background.a),
            (255, 255, 255, 255),
            "the paper's colour"
        );
        let pixel = |point: Point| {
            let side = |value: f32| {
                value
                    .clamp(0.0, f32::from(u16::MAX))
                    .floor()
                    .to_string()
                    .parse::<u16>()
                    .unwrap()
            };
            (
                side((point.x - page.origin.x) * scale),
                side((point.y - page.origin.y) * scale),
            )
        };
        let masks: Vec<_> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Rect { rect, color } if *color == ColorToken::Paper => Some(*rect),
                _ => None,
            })
            .collect();
        assert!(masks.len() >= 2, "the grace and main fret masks");
        for rect in masks {
            let middle = rect.origin.y + rect.height / 2.0;
            // In the pad at the left of the number, on the string's line.
            let (x, y) = pixel(Point::new(rect.origin.x + 0.075, middle));
            let dot = clear.sample(x, y);
            assert_eq!(dot.a, 0, "the mask leaves no paper at ({x}, {y})");
            let with_paper = paper.sample(x, y);
            assert_eq!(
                (with_paper.r, with_paper.g, with_paper.b, with_paper.a),
                (background.r, background.g, background.b, background.a),
                "with paper the mask covers the line as before"
            );
            // On the same string line, just left of the mask.
            let (x, y) = pixel(Point::new(rect.origin.x - 0.3, middle));
            assert!(
                clear.sample(x, y).a > 0,
                "the string's line beside the mask at ({x}, {y}) is still drawn"
            );
        }
    }
}
