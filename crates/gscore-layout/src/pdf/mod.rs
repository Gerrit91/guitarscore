//! Renders a [`Layout`] on pages to PDF: one PDF page per layout page, vector drawing, and
//! the fonts embedded as subsets (Bravura and Noto Sans are SIL OFL, which allows it). Text
//! carries a Unicode map, so it can be searched and copied.
//!
//! The draw operations are the same the screen and SVG get; each lands on the page its
//! anchor lies on. Coordinates turn from staff spaces (y down, origin at the top of the
//! stack of pages) into points (y up, origin at each page's bottom-left corner).

mod font;
pub(crate) use font::FontInfo;

use std::collections::BTreeMap;

use pdf_writer::types::{CidFontType, FontFlags, LineCapStyle, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Name, Pdf, Rect as PdfRect, Ref, Str, TextStr};
use subsetter::GlyphRemapper;

use crate::draw::{DrawOp, Point, Rect, TextAnchor, TextFont};
use crate::theme::{Rgb, Theme};
use crate::{Layout, LayoutError, PagesPerSheet, Sheet};

/// Points per millimetre.
const POINTS_PER_MM: f32 = 72.0 / 25.4;
/// More pages than this is not a score any PDF viewer should be handed.
const MAX_PAGES: usize = 10_000;

/// The font files a PDF embeds: music glyphs, regular and bold text.
#[derive(Debug, Clone, Copy)]
pub struct PdfFonts<'a> {
    /// The SMuFL music font (OpenType).
    pub music: &'a [u8],
    /// The music font's name, for the PDF's font dictionaries.
    pub music_name: &'static [u8],
    /// Bravura, for the glyphs the music font does not have (see
    /// [`crate::MusicFontChoice::fallbacks`]); `None` when the music font is Bravura.
    pub fallback_music: Option<&'a [u8]>,
    /// The text font.
    pub text: &'a [u8],
    /// The bold text font.
    pub bold: &'a [u8],
}

// Statics, not constants: a constant's bytes are copied into every crate that uses them
// (the app and this crate each had their own 2.4 MiB), a static exists once.
static NOTO_SANS: &[u8] = include_bytes!("../../../../assets/fonts/noto-sans/NotoSans-Regular.ttf");
static NOTO_SANS_BOLD: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans/NotoSans-Bold.ttf");

/// The width of `text` set in the bundled Noto Sans Bold at `size`.
pub(crate) fn bold_text_width(text: &str, size: f32) -> f32 {
    text_width(text, size, TextFont::Bold)
}

/// The width of `text` set in the bundled Noto Sans at `size`, from the font's own advances (a
/// character the font lacks counts with the regular estimate).
pub fn text_width(text: &str, size: f32, font: TextFont) -> f32 {
    type Parsed = std::sync::OnceLock<Option<FontInfo<'static>>>;
    static REGULAR: Parsed = Parsed::new();
    static BOLD: Parsed = Parsed::new();
    let (parsed, file) = match font {
        TextFont::Bold => (&BOLD, NOTO_SANS_BOLD),
        TextFont::Regular => (&REGULAR, NOTO_SANS),
    };
    let Some(font) = parsed.get_or_init(|| FontInfo::parse(file).ok()).as_ref() else {
        return crate::TextMetrics::NOTO_SANS.width(text, size);
    };
    let em = f32::from(font.units_per_em.max(1));
    text.chars()
        .map(|c| match font.glyph(c) {
            Some(glyph) => f32::from(font.advance(glyph)) / em * size,
            None => crate::TextMetrics::NOTO_SANS.width(c.encode_utf8(&mut [0; 4]), size),
        })
        .sum()
}

impl PdfFonts<'static> {
    /// The bundled fonts: Bravura, Noto Sans and Noto Sans Bold. The app draws with the
    /// same bytes (`gscore-app/src/fonts.rs`), so the files are compiled in once.
    pub fn bundled() -> Self {
        Self::with_music(crate::MusicFontChoice::Bravura)
    }

    /// The bundled fonts with the music font `music`.
    pub fn with_music(music: crate::MusicFontChoice) -> Self {
        PdfFonts {
            music: music.file(),
            music_name: music.name().as_bytes(),
            fallback_music: (music != crate::MusicFontChoice::Bravura)
                .then(|| crate::MusicFontChoice::Bravura.file()),
            text: NOTO_SANS,
            bold: NOTO_SANS_BOLD,
        }
    }
}

/// One embedded font: its file, the glyphs used (renumbered for the subset) and the
/// characters they show, for the Unicode map.
struct UsedFont<'a> {
    info: FontInfo<'a>,
    /// The PDF resource name (`/M`, `/T`, `/B`) and the PostScript name.
    resource: &'static [u8],
    base_name: &'static [u8],
    remapper: GlyphRemapper,
    /// The original glyph of every subset glyph, by subset glyph id.
    originals: Vec<u16>,
    /// Which character each subset glyph shows.
    unicode: BTreeMap<u16, char>,
}

impl<'a> UsedFont<'a> {
    fn new(
        data: &'a [u8],
        resource: &'static [u8],
        base_name: &'static [u8],
    ) -> Result<Self, LayoutError> {
        Ok(UsedFont {
            info: FontInfo::parse(data)?,
            resource,
            base_name,
            remapper: GlyphRemapper::new(),
            // The subset always keeps .notdef as glyph 0.
            originals: vec![0],
            unicode: BTreeMap::new(),
        })
    }

    /// Whether the font has a glyph for `c`.
    fn has_glyph(&self, c: char) -> bool {
        self.info.glyph(c).is_some()
    }

    /// `text` as two-byte subset glyph ids (the font's Identity-H encoding), and its width
    /// in ems.
    fn encode(&mut self, text: &str) -> (Vec<u8>, f32) {
        let mut out = Vec::with_capacity(text.len().saturating_mul(2));
        let mut width = 0.0_f32;
        for c in text.chars() {
            let original = self.info.glyph(c).unwrap_or(0);
            let glyph = self.remapper.remap(original);
            if usize::from(glyph) == self.originals.len() {
                self.originals.push(original);
            }
            if original != 0 {
                self.unicode.entry(glyph).or_insert(c);
            }
            out.extend_from_slice(&glyph.to_be_bytes());
            width += self.info.per_mille(f32::from(self.info.advance(original))) / 1000.0;
        }
        (out, width)
    }

    /// Writes the font's objects: the Type 0 font at `ids.font`, its CID font, descriptor,
    /// subset file and Unicode map.
    fn write(&self, pdf: &mut Pdf, ids: FontIds) -> Result<(), LayoutError> {
        let subset = subsetter::subset(self.info.data, 0, &self.remapper)
            .map_err(|error| LayoutError::Font(format!("cannot subset a font: {error:?}")))?;
        let info = &self.info;
        let mut name = b"GSCORE+".to_vec();
        name.extend_from_slice(self.base_name);

        pdf.type0_font(ids.font)
            .base_font(Name(&name))
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(ids.cid_font)
            .to_unicode(ids.unicode);

        let system = SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        };
        let mut cid = pdf.cid_font(ids.cid_font);
        cid.subtype(if info.cff {
            CidFontType::Type0
        } else {
            CidFontType::Type2
        })
        .base_font(Name(&name))
        .system_info(system)
        .font_descriptor(ids.descriptor)
        .default_width(0.0);
        if !info.cff {
            cid.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        cid.widths().consecutive(
            0,
            self.originals
                .iter()
                .map(|glyph| info.per_mille(f32::from(info.advance(*glyph)))),
        );
        drop(cid);

        let [x_min, y_min, x_max, y_max] = info.bbox.map(|value| info.per_mille(f32::from(value)));
        let mut descriptor = pdf.font_descriptor(ids.descriptor);
        descriptor
            .name(Name(&name))
            .flags(if self.resource == b"M" || self.resource == b"F" {
                FontFlags::SYMBOLIC
            } else {
                FontFlags::NON_SYMBOLIC
            })
            .bbox(PdfRect::new(x_min, y_min, x_max, y_max))
            .italic_angle(0.0)
            .ascent(info.per_mille(f32::from(info.ascender)))
            .descent(info.per_mille(f32::from(info.descender)))
            .cap_height(info.per_mille(f32::from(info.ascender)) * 0.7)
            .stem_v(80.0);
        if info.cff {
            descriptor.font_file3(ids.file);
        } else {
            descriptor.font_file2(ids.file);
        }
        drop(descriptor);

        let mut file = pdf.stream(ids.file, &subset);
        if info.cff {
            file.pair(Name(b"Subtype"), Name(b"OpenType"));
        }
        drop(file);

        let mut cmap = UnicodeCmap::new(Name(b"Custom"), system);
        for (glyph, c) in &self.unicode {
            cmap.pair(*glyph, *c);
        }
        pdf.cmap(ids.unicode, &cmap.finish());
        Ok(())
    }
}

/// The object ids of one font.
#[derive(Debug, Clone, Copy)]
struct FontIds {
    font: Ref,
    cid_font: Ref,
    descriptor: Ref,
    file: Ref,
    unicode: Ref,
}

/// Hands out object ids in order.
struct Ids(i32);

impl Ids {
    fn next(&mut self) -> Ref {
        self.0 = self.0.saturating_add(1);
        Ref::new(self.0)
    }

    fn font(&mut self) -> FontIds {
        FontIds {
            font: self.next(),
            cid_font: self.next(),
            descriptor: self.next(),
            file: self.next(),
            unicode: self.next(),
        }
    }
}

/// The page an operation belongs to: the one its anchor lies on (or the nearest).
pub(crate) fn page_of(pages: &[Rect], op: &DrawOp) -> usize {
    let y = match op {
        DrawOp::Line { from, .. } | DrawOp::Curve { from, .. } | DrawOp::Slur { from, .. } => {
            from.y
        }
        DrawOp::Rect { rect, .. } => rect.origin.y,
        DrawOp::Polygon { points, .. } => points.first().map_or(0.0, |point| point.y),
        DrawOp::Glyph { at, .. } | DrawOp::Text { at, .. } | DrawOp::VerticalText { at, .. } => {
            at.y
        }
        DrawOp::Mark(_) => 0.0,
    };
    pages
        .iter()
        .rposition(|page| page.origin.y <= y)
        .unwrap_or(0)
}

fn fill(content: &mut Content, rgb: Rgb) {
    let Rgb(r, g, b) = rgb;
    content.set_fill_rgb(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
}

fn stroke(content: &mut Content, rgb: Rgb) {
    let Rgb(r, g, b) = rgb;
    content.set_stroke_rgb(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
}

/// What `sheet` shows: its page as it is, or its pages made smaller, each in its place. A
/// page's drawing is taken out of `contents` (a page is on one sheet only).
fn sheet_content(
    sheet: &Sheet,
    pages: &[Rect],
    contents: &mut [Option<Content>],
    scale: f32,
) -> Vec<u8> {
    let mut take = |page: usize| {
        contents
            .get_mut(page)
            .and_then(Option::take)
            .map(Content::finish)
    };
    if let [only] = sheet.pages.as_slice()
        && only.scale == 1.0
        && only.origin == Point::new(0.0, 0.0)
    {
        return take(only.page).map_or_else(Vec::new, |drawing| drawing.to_vec());
    }
    let mut all = Vec::new();
    for on_sheet in &sheet.pages {
        let (Some(page), Some(drawing)) = (pages.get(on_sheet.page), take(on_sheet.page)) else {
            continue;
        };
        // PDF's y grows upwards, from the sheet's bottom to the page's.
        let bottom = sheet.height - on_sheet.origin.y - page.height * on_sheet.scale;
        let mut place = Content::new();
        place.save_state();
        place.transform([
            on_sheet.scale,
            0.0,
            0.0,
            on_sheet.scale,
            on_sheet.origin.x * scale,
            bottom * scale,
        ]);
        place
            .rect(0.0, 0.0, page.width * scale, page.height * scale)
            .clip_nonzero()
            .end_path();
        all.extend_from_slice(&place.finish());
        all.push(b'\n');
        all.extend_from_slice(&drawing);
        all.extend_from_slice(b"\nQ\n");
    }
    all
}

/// The layout's pages as a PDF document titled `title`. `staff_space_mm` sets the physical
/// size, like for SVG; `theme` the colors (the light one prints best).
pub fn to_pdf(
    layout: &Layout,
    theme: &Theme,
    staff_space_mm: f32,
    fonts: &PdfFonts<'_>,
    title: &str,
) -> Result<Vec<u8>, LayoutError> {
    let pages = 0..layout.pages.len();
    let sheets = crate::sheets(&layout.pages, pages, PagesPerSheet::One);
    to_pdf_sheets(layout, theme, staff_space_mm, fonts, title, &sheets)
}

/// Like [`to_pdf`], with the layout's pages as `sheets` arranges them ([`crate::sheets`]): a
/// range of the pages, or several on a sheet. A page keeps the number printed on it; only
/// the fonts and glyphs these pages use are embedded.
pub fn to_pdf_sheets(
    layout: &Layout,
    theme: &Theme,
    staff_space_mm: f32,
    fonts: &PdfFonts<'_>,
    title: &str,
    sheets: &[Sheet],
) -> Result<Vec<u8>, LayoutError> {
    let scale = staff_space_mm * POINTS_PER_MM;
    if !(scale.is_finite() && scale > 0.0) {
        return Err(LayoutError::Unsupported(format!(
            "a staff space of {staff_space_mm} mm"
        )));
    }
    if sheets.is_empty() || sheets.len() > MAX_PAGES {
        return Err(LayoutError::Unsupported(format!("{} pages", sheets.len())));
    }
    let mut music = UsedFont::new(fonts.music, b"M", fonts.music_name)?;
    // Glyphs the chosen font does not have are drawn with Bravura; it is embedded only if
    // the score uses one of them.
    let mut fallback = fonts
        .fallback_music
        .map(|data| UsedFont::new(data, b"F", b"Bravura"))
        .transpose()?;
    let mut text = UsedFont::new(fonts.text, b"T", b"NotoSans-Regular")?;
    let mut bold = UsedFont::new(fonts.bold, b"B", b"NotoSans-Bold")?;

    // One content stream per page that is on a sheet, the paper first.
    let mut contents: Vec<Option<Content>> = layout
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            sheets
                .iter()
                .flat_map(|sheet| &sheet.pages)
                .any(|on_sheet| on_sheet.page == index)
                .then_some(page)
        })
        .map(|page| {
            let page = page?;
            let mut content = Content::new();
            fill(&mut content, theme.paper);
            content.rect(0.0, 0.0, page.width * scale, page.height * scale);
            content.fill_nonzero();
            Some(content)
        })
        .collect();
    for op in &layout.ops {
        let index = page_of(&layout.pages, op);
        let (Some(page), Some(Some(content))) = (layout.pages.get(index), contents.get_mut(index))
        else {
            continue;
        };
        let at = |point: Point| {
            (
                (point.x - page.origin.x) * scale,
                (page.origin.y + page.height - point.y) * scale,
            )
        };
        match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                color,
            } => {
                stroke(content, theme.color(*color));
                content.set_line_width(thickness * scale);
                content.set_line_cap(LineCapStyle::ButtCap);
                let (x1, y1) = at(*from);
                let (x2, y2) = at(*to);
                content.move_to(x1, y1).line_to(x2, y2).stroke();
            }
            DrawOp::Rect { rect, color } => {
                fill(content, theme.color(*color));
                let (x, y) = at(Point::new(rect.origin.x, rect.origin.y + rect.height));
                content
                    .rect(x, y, rect.width * scale, rect.height * scale)
                    .fill_nonzero();
            }
            DrawOp::Polygon { points, color } => {
                let mut corners = points.iter().map(|point| at(*point));
                if let Some((x, y)) = corners.next() {
                    fill(content, theme.color(*color));
                    content.move_to(x, y);
                    for (x, y) in corners {
                        content.line_to(x, y);
                    }
                    content.close_path().fill_nonzero();
                }
            }
            DrawOp::Slur { color, .. } => {
                let outline = op.slur_outline();
                let mut corners = outline.iter().map(|point| at(*point));
                if let Some((x, y)) = corners.next() {
                    fill(content, theme.color(*color));
                    content.move_to(x, y);
                    for (x, y) in corners {
                        content.line_to(x, y);
                    }
                    content.close_path().fill_nonzero();
                }
            }
            DrawOp::Curve {
                from,
                to,
                control1,
                control2,
                thickness,
                color,
            } => {
                stroke(content, theme.color(*color));
                content.set_line_width(thickness * scale);
                content.set_line_cap(LineCapStyle::RoundCap);
                let (x0, y0) = at(*from);
                let (x1, y1) = at(*control1);
                let (x2, y2) = at(*control2);
                let (x3, y3) = at(*to);
                content
                    .move_to(x0, y0)
                    .cubic_to(x1, y1, x2, y2, x3, y3)
                    .stroke();
            }
            DrawOp::Glyph {
                glyph,
                at: anchor,
                scale: glyph_scale,
                color,
            } => {
                let character = glyph.codepoint();
                // A glyph the chosen font lacks is drawn with Bravura.
                let used = if music.has_glyph(character) {
                    &mut music
                } else if let Some(fallback) = fallback.as_mut() {
                    fallback
                } else {
                    &mut music
                };
                let (bytes, _) = used.encode(&character.to_string());
                // One em of a SMuFL font is four staff spaces.
                let size = 4.0 * glyph_scale * scale;
                let (x, y) = at(*anchor);
                show(
                    content,
                    used.resource,
                    size,
                    [1.0, 0.0, 0.0, 1.0, x, y],
                    theme.color(*color),
                    &bytes,
                );
            }
            DrawOp::Text {
                text: words,
                at: anchor,
                size,
                font,
                anchor: alignment,
                color,
            } => {
                let used = match font {
                    TextFont::Regular => &mut text,
                    TextFont::Bold => &mut bold,
                };
                let (bytes, ems) = used.encode(words);
                let size = size * scale;
                let (x, y) = at(*anchor);
                let x = match alignment {
                    TextAnchor::Start => x,
                    TextAnchor::Middle => x - ems * size / 2.0,
                    TextAnchor::End => x - ems * size,
                };
                show(
                    content,
                    used.resource,
                    size,
                    [1.0, 0.0, 0.0, 1.0, x, y],
                    theme.color(*color),
                    &bytes,
                );
            }
            DrawOp::VerticalText {
                text: words,
                at: anchor,
                size,
                font,
                color,
            } => {
                let used = match font {
                    TextFont::Regular => &mut text,
                    TextFont::Bold => &mut bold,
                };
                let (bytes, ems) = used.encode(words);
                let size = size * scale;
                let (x, y) = at(*anchor);
                // Reading upwards (PDF's y grows upwards), centered on the anchor.
                show(
                    content,
                    used.resource,
                    size,
                    [0.0, 1.0, -1.0, 0.0, x, y - ems * size / 2.0],
                    theme.color(*color),
                    &bytes,
                );
            }
            DrawOp::Mark(_) => {}
        }
    }

    let mut pdf = Pdf::new();
    let mut ids = Ids(0);
    let catalog = ids.next();
    let tree = ids.next();
    let info = ids.next();
    let page_ids: Vec<(Ref, Ref)> = sheets.iter().map(|_| (ids.next(), ids.next())).collect();
    let mut all_music = vec![&music];
    all_music.extend(fallback.as_ref());
    let used: Vec<(&UsedFont<'_>, FontIds)> = all_music
        .into_iter()
        .chain([&text, &bold])
        .filter(|font| font.originals.len() > 1)
        .map(|font| (font, ids.font()))
        .collect();

    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(page_ids.iter().map(|(page, _)| *page))
        .count(i32::try_from(page_ids.len()).unwrap_or(i32::MAX));
    let mut document = pdf.document_info(info);
    if !title.trim().is_empty() {
        document.title(TextStr(title));
    }
    document.producer(TextStr("GuitarScore"));
    drop(document);
    for ((page_id, content_id), sheet) in page_ids.iter().zip(sheets) {
        let mut writer = pdf.page(*page_id);
        writer
            .media_box(PdfRect::new(
                0.0,
                0.0,
                sheet.width * scale,
                sheet.height * scale,
            ))
            .parent(tree)
            .contents(*content_id);
        let mut resources = writer.resources();
        let mut fonts = resources.fonts();
        for (font, font_ids) in &used {
            fonts.pair(Name(font.resource), font_ids.font);
        }
        drop(fonts);
        drop(resources);
        drop(writer);
        pdf.stream(
            *content_id,
            &sheet_content(sheet, &layout.pages, &mut contents, scale),
        );
    }
    for (font, font_ids) in used {
        font.write(&mut pdf, font_ids)?;
    }
    Ok(pdf.finish())
}

/// Shows encoded text in font `resource` at `x`, `y` (the baseline's start).
fn show(
    content: &mut Content,
    resource: &[u8],
    size: f32,
    matrix: [f32; 6],
    color: Rgb,
    bytes: &[u8],
) {
    fill(content, color);
    content
        .begin_text()
        .set_font(Name(resource), size)
        .set_text_matrix(matrix)
        .show(Str(bytes))
        .end_text();
}
