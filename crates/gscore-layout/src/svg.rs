//! Renders draw operations to SVG, for golden tests and `gscore-cli render`.
//!
//! The SVG names the fonts (Bravura for glyphs, Noto Sans for text) instead of embedding
//! them; a viewer needs them installed (they are in `assets/fonts/`). Numbers are written
//! with two decimals so the output is stable across platforms.
//!
//! [`page_to_svg`], the export of one page, needs no fonts: its signs and letters are outlines.

use std::fmt::Write as _;

use crate::draw::{DrawOp, TextAnchor, TextFont};
use crate::error::LayoutError;
use crate::music_font::MusicFontChoice;
use crate::outlines::Outlines;
use crate::theme::Theme;
use crate::{
    Layout,
    pdf::{PdfFonts, page_of},
};

/// Font family of text.
const TEXT_FAMILY: &str = "Noto Sans";

/// The layout as an SVG document, drawn with Bravura. `staff_space_mm` sets the physical
/// size.
pub fn to_svg(layout: &Layout, theme: &Theme, staff_space_mm: f32) -> String {
    to_svg_with_music(layout, theme, staff_space_mm, MusicFontChoice::Bravura)
}

/// The layout as an SVG document, drawn with `music`. `staff_space_mm` sets the physical
/// size.
pub fn to_svg_with_music(
    layout: &Layout,
    theme: &Theme,
    staff_space_mm: f32,
    music: MusicFontChoice,
) -> String {
    let mut out = String::new();
    // Writing to a `String` cannot fail; the results are ignored on purpose.
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}mm\" height=\"{}mm\" \
         viewBox=\"0 0 {} {}\">",
        num(layout.width * staff_space_mm),
        num(layout.height * staff_space_mm),
        num(layout.width),
        num(layout.height)
    );
    let _ = writeln!(
        out,
        "<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>",
        theme.paper
    );
    for op in &layout.ops {
        write_op(&mut out, op, theme, music);
    }
    out.push_str("</svg>\n");
    out
}

/// Page `index` (0-based) of `layout` as an SVG document of that page's physical size
/// (`staff_space_mm`). Every sign and letter is an outline taken from `fonts`, so it looks the
/// same where the fonts are not installed.
pub fn page_to_svg(
    layout: &Layout,
    index: usize,
    theme: &Theme,
    staff_space_mm: f32,
    fonts: &PdfFonts<'_>,
) -> Result<String, LayoutError> {
    let page = layout
        .pages
        .get(index)
        .ok_or_else(|| LayoutError::Unsupported(format!("page {}", index.saturating_add(1))))?;
    let mut outlines = Outlines::new(fonts)?;
    let mut body = String::new();
    for op in &layout.ops {
        if page_of(&layout.pages, op) == index && !outlines.write(&mut body, op, theme) {
            // Neither a sign nor letters: the music font does not matter.
            write_op(&mut body, op, theme, MusicFontChoice::Bravura);
        }
    }
    let (width, height) = (num(page.width), num(page.height));
    let mut out = String::new();
    // Writing to a `String` cannot fail; the results are ignored on purpose.
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{}mm\" height=\"{}mm\" \
         viewBox=\"0 0 {width} {height}\">",
        num(page.width * staff_space_mm),
        num(page.height * staff_space_mm),
    );
    let _ = writeln!(out, "<defs>\n{}</defs>", outlines.defs());
    let _ = writeln!(
        out,
        "<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>",
        theme.paper
    );
    let _ = writeln!(
        out,
        "<g transform=\"translate({} {})\">",
        num(-page.origin.x),
        num(-page.origin.y)
    );
    out.push_str(&body);
    out.push_str("</g>\n</svg>\n");
    Ok(out)
}

fn write_op(out: &mut String, op: &DrawOp, theme: &Theme, music: MusicFontChoice) {
    let _ = match op {
        DrawOp::Line {
            from,
            to,
            thickness,
            color,
        } => writeln!(
            out,
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>",
            num(from.x),
            num(from.y),
            num(to.x),
            num(to.y),
            theme.color(*color),
            num(*thickness)
        ),
        DrawOp::Rect { rect, color } => writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            num(rect.origin.x),
            num(rect.origin.y),
            num(rect.width),
            num(rect.height),
            theme.color(*color)
        ),
        DrawOp::Polygon { points, color } => {
            let corners: Vec<String> = points
                .iter()
                .map(|point| format!("{},{}", num(point.x), num(point.y)))
                .collect();
            writeln!(
                out,
                "<polygon points=\"{}\" fill=\"{}\"/>",
                corners.join(" "),
                theme.color(*color)
            )
        }
        DrawOp::Slur { color, .. } => {
            let corners: Vec<String> = op
                .slur_outline()
                .iter()
                .map(|point| format!("{},{}", num(point.x), num(point.y)))
                .collect();
            writeln!(
                out,
                "<polygon points=\"{}\" fill=\"{}\"/>",
                corners.join(" "),
                theme.color(*color)
            )
        }
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            thickness,
            color,
        } => writeln!(
            out,
            "<path d=\"M {} {} C {} {} {} {} {} {}\" fill=\"none\" stroke=\"{}\" \
             stroke-width=\"{}\" stroke-linecap=\"round\"/>",
            num(from.x),
            num(from.y),
            num(control1.x),
            num(control1.y),
            num(control2.x),
            num(control2.y),
            num(to.x),
            num(to.y),
            theme.color(*color),
            num(*thickness)
        ),
        DrawOp::Glyph {
            glyph,
            at,
            scale,
            color,
        } => {
            // A glyph the chosen font lacks is written with Bravura's.
            let family = if music.falls_back(*glyph) {
                MusicFontChoice::Bravura.name()
            } else {
                music.name()
            };
            writeln!(
                out,
                "<text x=\"{}\" y=\"{}\" font-family=\"{family}\" font-size=\"{}\" \
                 fill=\"{}\" data-glyph=\"{}\">&#x{:X};</text>",
                num(at.x),
                num(at.y),
                // One em of a SMuFL font is four staff spaces.
                num(4.0 * scale),
                theme.color(*color),
                glyph.name(),
                u32::from(glyph.codepoint())
            )
        }
        DrawOp::Text {
            text,
            at,
            size,
            font,
            anchor,
            color,
        } => {
            let weight = match font {
                TextFont::Regular => "",
                TextFont::Bold => " font-weight=\"bold\"",
            };
            let anchor = match anchor {
                TextAnchor::Start => "",
                TextAnchor::Middle => " text-anchor=\"middle\"",
                TextAnchor::End => " text-anchor=\"end\"",
            };
            writeln!(
                out,
                "<text x=\"{}\" y=\"{}\" font-family=\"{TEXT_FAMILY}\" font-size=\"{}\"{weight}{anchor} \
                 fill=\"{}\">{}</text>",
                num(at.x),
                num(at.y),
                num(*size),
                theme.color(*color),
                escape(text)
            )
        }
        DrawOp::VerticalText {
            text,
            at,
            size,
            font,
            color,
        } => {
            let weight = match font {
                TextFont::Regular => "",
                TextFont::Bold => " font-weight=\"bold\"",
            };
            writeln!(
                out,
                "<text x=\"{x}\" y=\"{y}\" transform=\"rotate(-90 {x} {y})\" \
                 font-family=\"{TEXT_FAMILY}\" font-size=\"{}\"{weight} text-anchor=\"middle\" \
                 fill=\"{}\">{}</text>",
                num(*size),
                theme.color(*color),
                escape(text),
                x = num(at.x),
                y = num(at.y),
            )
        }
        DrawOp::Mark(_) => Ok(()),
    };
}

/// A number with at most two decimals, without trailing zeros (`1.5`, `2`, `-0.25`).
fn num(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "-0" | "" => "0".to_owned(),
        other => other.to_owned(),
    }
}

/// Escapes text for XML.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Control characters are not allowed in XML 1.0 text.
            c if c.is_control() && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short_and_stable() {
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(2.0), "2");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(0.126), "0.13");
        assert_eq!(num(f32::NAN), "0");
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(
            escape("<A & B> \"x\"\u{0}"),
            "&lt;A &amp; B&gt; &quot;x&quot;"
        );
        assert_eq!(escape("Sérénade ♩"), "Sérénade ♩");
    }

    #[test]
    fn glyphs_name_the_chosen_font_and_bravura_for_what_it_lacks() {
        let glyph = |glyph| DrawOp::Glyph {
            glyph,
            at: crate::Point::new(0.0, 0.0),
            scale: 1.0,
            color: crate::ColorToken::Staff,
        };
        let mut out = String::new();
        write_op(
            &mut out,
            &glyph(crate::Glyph::GClef),
            &Theme::LIGHT,
            MusicFontChoice::Leland,
        );
        assert!(out.contains("font-family=\"Leland\""), "{out}");
        let mut out = String::new();
        write_op(
            &mut out,
            &glyph(crate::Glyph::Fermata(gscore_model::Fermata::VeryShort)),
            &Theme::LIGHT,
            MusicFontChoice::Leland,
        );
        assert!(out.contains("font-family=\"Bravura\""), "{out}");
    }

    #[test]
    fn a_page_has_its_own_size_and_drawing_and_needs_no_fonts() {
        use crate::{Fonts, LayoutOptions, layout_tracks};
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 200).unwrap();
        let options = LayoutOptions::default()
            .with_page_setup(&song.page_setup())
            .on_pages();
        let track = gscore_model::TrackIndex::new(0);
        let fonts = Fonts::bundled().unwrap();
        let layout = layout_tracks(&song, &[track], track, &options, &fonts).unwrap();
        assert!(layout.pages.len() > 1, "{} pages", layout.pages.len());
        for music in [MusicFontChoice::Bravura, MusicFontChoice::Petaluma] {
            let fonts = PdfFonts::with_music(music);
            let page = |index| {
                page_to_svg(
                    &layout,
                    index,
                    &Theme::LIGHT,
                    options.staff_space_mm,
                    &fonts,
                )
            };
            for (index, page_rect) in layout.pages.iter().enumerate() {
                let svg = page(index).unwrap();
                let side = |side: f32| num(side * options.staff_space_mm);
                let (width, height) = (side(page_rect.width), side(page_rect.height));
                assert!(svg.contains(&format!("width=\"{width}mm\" height=\"{height}mm\"")));
                assert!(!svg.contains("<text") && !svg.contains("font-family"));
                // Every sign and letter of this page is drawn, none of another.
                let drawn = layout
                    .ops
                    .iter()
                    .filter(|op| page_of(&layout.pages, op) == index)
                    .map(|op| match op {
                        DrawOp::Glyph { .. } => 1,
                        DrawOp::Text { text, .. } | DrawOp::VerticalText { text, .. } => {
                            text.chars().filter(|c| !c.is_whitespace()).count()
                        }
                        _ => 0,
                    });
                assert_eq!(svg.matches("<use ").count(), drawn.sum::<usize>());
                for part in svg.split("<use ").skip(1) {
                    let id = part.split('#').nth(1).unwrap().split('"').next().unwrap();
                    assert!(svg.contains(&format!("<path id=\"{id}\" d=\"M")), "{id}");
                }
            }
            assert!(page(99).is_err(), "no such page");
        }
    }
}
