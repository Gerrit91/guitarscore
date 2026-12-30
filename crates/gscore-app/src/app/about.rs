//! The About window: the icon, the version, the build it came from and the license.

use egui::{Margin, RichText};

use super::GuitarScoreApp;
use super::style;

/// The About window's size; it opens centered and is not resizable.
const ABOUT_SIZE: egui::Vec2 = egui::vec2(440.0, 340.0);

/// How large the icon is drawn beside the text, in points.
const ICON_SIZE: f32 = 96.0;

/// The open About window.
#[derive(Default)]
pub(super) struct AboutWindow {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The icon's texture, made on the first frame the window shows; `None` if the
    /// embedded PNG could not be read (the window then shows the text alone).
    icon: Option<Option<egui::TextureHandle>>,
}

impl std::fmt::Debug for AboutWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AboutWindow")
            .field("pos", &self.pos)
            .finish_non_exhaustive()
    }
}

/// An embedded PNG as the texture `name`, or `None` if it cannot be read.
pub(super) fn png_texture(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<egui::TextureHandle> {
    #[cfg(not(target_arch = "wasm32"))]
    let icon = Some(eframe::icon_data::from_png_bytes(bytes).ok()?);
    // eframe's PNG icon reader is native only: the browser reads it with png itself.
    #[cfg(target_arch = "wasm32")]
    let icon = Some(decode_png(bytes)?);
    let icon = icon?;
    let size = [
        usize::try_from(icon.width).ok()?,
        usize::try_from(icon.height).ok()?,
    ];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture(name, image, egui::TextureOptions::LINEAR))
}

/// An 8-bit RGBA PNG as icon data; `None` for anything else.
#[cfg(target_arch = "wasm32")]
fn decode_png(bytes: &[u8]) -> Option<egui::IconData> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    rgba.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

impl GuitarScoreApp {
    /// Opens (or focuses) the About window.
    pub(super) fn open_about(&mut self) {
        self.about.get_or_insert_with(AboutWindow::default);
    }

    /// The About window, if it is open.
    pub(super) fn show_about(&mut self, ctx: &egui::Context) {
        let Some(mut about) = self.about.take() else {
            return;
        };
        if about.pos.is_none() {
            about.pos = Some(style::centered_window_pos(ctx, ABOUT_SIZE));
        }
        let pos = about
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, ABOUT_SIZE));
        let icon = about
            .icon
            .get_or_insert_with(|| png_texture(ctx, "app-icon", crate::APP_ICON))
            .clone();
        let soundfont = self.playback.soundfont_name();
        let mut close = false;
        egui::Window::new("About GuitarScore")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_size(ABOUT_SIZE)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "About GuitarScore", &mut about.pos) {
                    close = true;
                }
                close |= style::dialog_body(ui, Margin::symmetric(18, 14), |ui| {
                    ui.horizontal_top(|ui| {
                        if let Some(icon) = &icon {
                            ui.add(
                                egui::Image::new((icon.id(), egui::vec2(ICON_SIZE, ICON_SIZE)))
                                    .alt_text("GuitarScore icon"),
                            );
                            ui.add_space(14.0);
                        }
                        ui.vertical(|ui| about_text(ui, soundfont.as_deref()));
                    });
                });
            });
        if !close {
            self.about = Some(about);
        }
    }
}

/// The name, version, build, links, license and (in the browser) the bundled SoundFont.
fn about_text(ui: &mut egui::Ui, soundfont: Option<&str>) {
    ui.heading("GuitarScore");
    ui.label(RichText::new(format!("Version {}", gscore_version::VERSION)).weak());
    #[cfg(target_arch = "wasm32")]
    {
        match build_stamp_text() {
            Some(stamp) => ui.label(RichText::new(format!("Build {stamp}")).weak()),
            None => ui.label(RichText::new(format!("Build {}", gscore_version::SHA)).weak()),
        };
    }
    #[cfg(not(target_arch = "wasm32"))]
    ui.label(RichText::new(format!("Build {}", gscore_version::SHA)).weak());
    ui.add_space(8.0);
    ui.label("A fast, keyboard-first guitar tablature editor.");
    ui.add_space(8.0);
    ui.hyperlink_to(
        "github.com/Gerrit91/guitarscore",
        "https://github.com/Gerrit91/guitarscore",
    );
    ui.label(RichText::new("MIT license").weak());
    // The bundled font's license; a font a site brings itself is only named.
    #[cfg(target_arch = "wasm32")]
    if let Some(name) = soundfont {
        let text = if name.starts_with("GeneralUser GS") {
            format!("{name} — GeneralUser GS License v2.0")
        } else {
            format!("SoundFont: {name}")
        };
        ui.label(RichText::new(text).weak());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = soundfont;
    // DrumGizmo asks for this sentence wherever others are credited.
    ui.label(
        RichText::new("Drum samples provided by DrumGizmo.org (MuldjordKit, CC BY 4.0)").weak(),
    );
    ui.label(
        RichText::new("Virtuosity Drums by Versilian Studios and Karoryfer Samples (CC0)").weak(),
    );
    ui.add_space(10.0);
    ui.hyperlink_to(
        "Third-party licenses",
        "https://github.com/Gerrit91/guitarscore/blob/main/THIRD_PARTY.md",
    );
    // The way out when the browser keeps serving an old build to this site.
    #[cfg(target_arch = "wasm32")]
    {
        ui.add_space(10.0);
        if ui
            .button("Clear cached app files")
            .on_hover_text(
                "Removes this site's cached copy of the app and its service worker, then \
                 reloads from the network. Songs and settings are kept.",
            )
            .clicked()
        {
            clear_cached_app_files();
        }
    }
}

/// The build stamp the page carries (`web/index.html`, stamped by `cargo xtask web`), as
/// "version · built time"; `None` on a page served without one.
#[cfg(target_arch = "wasm32")]
fn build_stamp_text() -> Option<String> {
    let stamp = js_sys::Reflect::get(&js_sys::global(), &"guitarscoreBuildStamp".into()).ok()?;
    let text = js_sys::Reflect::get(&stamp, &"text".into()).ok()?;
    text.as_string().filter(|text| !text.is_empty())
}

/// Help › Clear cached app files: drops the service worker and every cache for this site,
/// then reloads (the page's `guitarscoreClearCaches`). The last resort when a browser is
/// stuck on an old build.
#[cfg(target_arch = "wasm32")]
pub(super) fn clear_cached_app_files() {
    use wasm_bindgen::JsCast as _;

    let clear = js_sys::Reflect::get(&js_sys::global(), &"guitarscoreClearCaches".into());
    if let Ok(function) = clear.and_then(|value| value.dyn_into::<js_sys::Function>()) {
        let _ = function.call0(&wasm_bindgen::JsValue::NULL);
    }
}
