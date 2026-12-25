//! Registers the bundled fonts with egui: Noto Sans for text (the UI and fret numbers),
//! Noto Sans Bold as its own family (egui has no font weights), and the music fonts for
//! score glyphs. Every music font this build bundles gets its own family (named after it),
//! so the score can switch between them and the settings can show them side by side. The
//! fonts are compiled into the binary (see `THIRD_PARTY.md`).

use std::sync::Arc;

use egui::epaint::text::{
    FontPriority, GlyphBitmap, GlyphRasterizer, GlyphRasterizerRequest, RasterizedGlyph,
};
use egui::{Color32, ColorImage, FontData, FontDefinitions, FontFamily, Pos2, Rect, pos2, vec2};
use gscore_layout::MusicFontChoice;

/// Family name for bold text.
pub(crate) const BOLD: &str = "Noto Sans Bold";
/// Family name of the music font the interface's own glyphs (palette tiles, clef pickers)
/// use; the score follows the chosen font.
pub(crate) const MUSIC: &str = "Bravura";

/// The egui family of `music`.
pub(crate) fn music_family(music: MusicFontChoice) -> FontFamily {
    FontFamily::Name(music.name().into())
}

/// The bundled fonts on top of egui's defaults: Noto Sans first for proportional text
/// (egui's own fonts stay as fallbacks, e.g. for emoji), and a family per music font.
pub(crate) fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let bundled = gscore_layout::PdfFonts::bundled();
    for (name, bytes) in [
        ("Noto Sans", bundled.text),
        (BOLD, bundled.bold),
        (MUSIC, bundled.music),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    // Every music font the build bundles, under its own name. Bravura stays the interface's
    // family (`MUSIC`) as well.
    for &choice in MusicFontChoice::available() {
        let name = choice.name();
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(FontData::from_static(choice.file())),
        );
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.to_owned()]);
    }
    if let Some(proportional) = fonts.families.get_mut(&FontFamily::Proportional) {
        proportional.insert(0, "Noto Sans".to_owned());
    }
    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut bold = vec![BOLD.to_owned()];
    bold.extend(fallbacks);
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
    fonts
}

/// Installs the bundled fonts in `ctx`.
pub(crate) fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
    ctx.add_glyph_rasterizer(
        GlyphRasterizer::new("gscore_app::copy_icon", copy_icon)
            .with_priority(FontPriority::Highest),
    );
}

/// egui's color picker has a button with this sign to copy the color; no bundled font has
/// it, so it is drawn here: two sheets, one over the other.
const COPY: &str = "\u{1F4CB}";

fn copy_icon(request: &GlyphRasterizerRequest<'_>) -> Option<RasterizedGlyph> {
    if request.cluster != COPY {
        return None;
    }
    let side = (1..=u8::MAX)
        .take_while(|&side| f32::from(side) <= request.font_size_px)
        .last()?;
    let sheet = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(0.56, 0.68));
    let (front, back) = (sheet(0.06, 0.26), sheet(0.32, 0.06));
    let line = 0.09;
    let inked = |at: Pos2| {
        let outline = |sheet: Rect| sheet.contains(at) && !sheet.shrink(line).contains(at);
        outline(front) || (outline(back) && !front.contains(at))
    };
    let pixels = (0..side)
        .flat_map(|y| (0..side).map(move |x| (x, y)))
        .map(|(x, y)| {
            let samples = (0..16_u8).filter(|sample| {
                let part = |sample: u8| (f32::from(sample) + 0.5) / 4.0;
                let x = f32::from(x) + part(sample % 4);
                let y = f32::from(y) + part(sample / 4);
                inked(pos2(x / f32::from(side), y / f32::from(side)))
            });
            let alpha = samples.fold(0_u8, |alpha, _| alpha.saturating_add(16));
            Color32::from_white_alpha(alpha)
        })
        .collect();
    let size = usize::from(side);
    Some(RasterizedGlyph {
        bitmap: GlyphBitmap {
            image: ColorImage::new([size, size], pixels),
            // A little below the line the letters stand on.
            offset_px: vec2(0.0, -0.85 * f32::from(side)),
            is_color: false,
        },
        advance_px: f32::from(side),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn the_color_pickers_copy_button_has_its_icon() {
        // A letter without a glyph fails the test harness.
        let mut color = [200, 40, 40];
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(300.0, 300.0))
            .build_ui(move |ui| {
                install(ui.ctx());
                let _ = ui.color_edit_button_srgb(&mut color);
            });
        harness.run();
        let at = pos2(20.0, 16.0);
        harness.event(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run();
        assert!(egui_kittest::kittest::Queryable::query_by_label(&harness, COPY).is_some());
    }
}
