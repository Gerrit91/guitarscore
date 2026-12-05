//! The Share Link window (File › Export › Share Link… and File › Import › Share Link…).
//!
//! Made, the link is shown in a field (selectable, for a clipboard that refuses) with a
//! Copy button; opened, a pasted link's song opens in a new unsaved tab. Only the link's
//! `#s=` payload is read: the address in front of it may be any copy of the browser
//! version, or none.

use egui::{Margin, RichText, vec2};

use super::GuitarScoreApp;
use super::style;

/// A link longer than this is cut by some messengers.
const LONG_LINK: usize = 32_000;

/// What the window shows.
#[derive(Debug)]
pub(super) enum ShareDialog {
    /// A link made from the open song.
    Made {
        url: String,
        /// Copy was pressed.
        copied: bool,
    },
    /// A link to open, as pasted.
    Open {
        text: String,
        problem: Option<String>,
        /// The field was given the keys (once).
        focused: bool,
    },
}

/// The payload of a share link: the URL-safe base64 after `#s=` (or `s=` alone), up to
/// the next `&` or whitespace. `None` if the text holds none or it is not base64.
pub(super) fn link_payload(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    let start = text
        .find("#s=")
        .map(|at| at + 3)
        .or_else(|| text.starts_with("s=").then_some(2))?;
    let encoded = text.get(start..)?;
    let encoded = encoded
        .split(|c: char| c == '&' || c.is_whitespace())
        .next()
        .unwrap_or_default();
    // A URL cannot hold much more than this; do not decode an absurd text.
    if encoded.is_empty()
        || encoded.len() > gscore_io::MAX_SHARE_BYTES.saturating_mul(4).div_ceil(3)
    {
        return None;
    }
    crate::base64::decode_url(encoded)
}

/// The tab's file name for a shared song: its title, made safe for a file name.
pub(super) fn shared_name(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        return "Shared song.gp".to_owned();
    }
    let safe: String = title
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' => '-',
            other => other,
        })
        .collect();
    format!("{safe}.gp")
}

impl GuitarScoreApp {
    /// Opens the window to paste a link into (File › Import › Share Link…).
    pub(super) fn ask_open_share_link(&mut self) {
        self.share_dialog = Some(ShareDialog::Open {
            text: String::new(),
            problem: None,
            focused: false,
        });
    }

    /// Opens the song of a share link's payload in a new unsaved tab.
    pub(super) fn open_share_payload(
        &mut self,
        payload: &[u8],
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let imported = gscore_io::import_shared_bytes(payload)
            .map_err(|error| format!("The link's song could not be read: {error}"))?;
        let path = std::path::PathBuf::from(shared_name(imported.song.title()));
        self.open_shared(path, imported, ctx);
        Ok(())
    }

    /// The Share Link window, once a frame while it is open.
    pub(super) fn show_share_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.share_dialog.take() else {
            return;
        };
        let title = "Share Link";
        let mut close = false;
        let mut open = false;
        let mut pos = Some(style::centered_window_pos(ctx, vec2(460.0, 170.0)));
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(pos.unwrap_or_default())
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        match &mut dialog {
                            ShareDialog::Made { url, copied } => {
                                let characters = url.chars().count();
                                ui.label(
                                    "This link opens the song in GuitarScore in the browser \
                                     (or File › Import › Share Link… in the app), with its \
                                     video and sync points. The song is in the link itself; \
                                     nothing is uploaded.",
                                );
                                ui.add_space(6.0);
                                let mut shown = url.as_str();
                                ui.add(
                                    egui::TextEdit::singleline(&mut shown)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(4.0);
                                let note = if characters > LONG_LINK {
                                    format!(
                                        "{characters} characters: some messengers cut long \
                                         links. Send the song as a file instead."
                                    )
                                } else {
                                    format!("{characters} characters")
                                };
                                ui.label(RichText::new(note).weak().small());
                                ui.add_space(8.0);
                                let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
                                let buttons = egui::Layout::right_to_left(egui::Align::Center);
                                ui.allocate_ui_with_layout(row, buttons, |ui| {
                                    if ui.button("Close").clicked() {
                                        close = true;
                                    }
                                    let label = if *copied { "Copied" } else { "Copy" };
                                    if ui.button(label).clicked() {
                                        #[cfg(target_arch = "wasm32")]
                                        if let Err(error) = crate::share_link::copy(url) {
                                            log::warn!(target: "gscore_app::share", "{error}");
                                        }
                                        #[cfg(not(target_arch = "wasm32"))]
                                        super::copy_text(ui.ctx(), url.clone());
                                        *copied = true;
                                    }
                                });
                            }
                            ShareDialog::Open {
                                text,
                                problem,
                                focused,
                            } => {
                                ui.label("Paste a GuitarScore share link to open its song.");
                                ui.add_space(6.0);
                                let field = ui.add(
                                    egui::TextEdit::singleline(text)
                                        .hint_text("https://…/guitarscore/#s=…")
                                        .desired_width(f32::INFINITY),
                                );
                                if !*focused {
                                    field.request_focus();
                                    *focused = true;
                                }
                                if (field.has_focus() || field.lost_focus())
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                {
                                    open = true;
                                }
                                if let Some(problem) = problem {
                                    ui.add_space(4.0);
                                    ui.colored_label(ui.visuals().error_fg_color, problem.as_str());
                                }
                                ui.add_space(8.0);
                                let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
                                let buttons = egui::Layout::right_to_left(egui::Align::Center);
                                ui.allocate_ui_with_layout(row, buttons, |ui| {
                                    if ui
                                        .add_enabled(
                                            !text.trim().is_empty(),
                                            egui::Button::new("Open"),
                                        )
                                        .clicked()
                                    {
                                        open = true;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        close = true;
                                    }
                                });
                            }
                        }
                    });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if open && let ShareDialog::Open { text, problem, .. } = &mut dialog {
            let opened = match link_payload(text) {
                None => {
                    Err("That is not a GuitarScore share link (it has no #s= part).".to_owned())
                }
                Some(payload) => self.open_share_payload(&payload, ctx),
            };
            match opened {
                Ok(()) => return,
                Err(error) => *problem = Some(error),
            }
        }
        if !close {
            self.share_dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_links_payload_is_read() {
        let payload = b"song bytes";
        let encoded = crate::base64::encode_url(payload);
        for text in [
            format!("https://example.org/guitarscore/#s={encoded}"),
            format!("  http://localhost:8080/?x=1#s={encoded}&other=2 "),
            format!("#s={encoded}"),
            format!("s={encoded}"),
        ] {
            assert_eq!(link_payload(&text).as_deref(), Some(&payload[..]), "{text}");
        }
        assert_eq!(link_payload("https://example.org/guitarscore/"), None);
        assert_eq!(link_payload("https://example.org/#s="), None);
        assert_eq!(link_payload("#s=!!!"), None);
    }

    #[test]
    fn a_shared_song_is_named_after_its_title() {
        assert_eq!(shared_name("  "), "Shared song.gp");
        assert_eq!(shared_name("AC/DC: Thunder"), "AC-DC- Thunder.gp");
    }
}
