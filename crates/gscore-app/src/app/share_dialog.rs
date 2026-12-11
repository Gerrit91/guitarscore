//! The Share Link window (File › Export › Share Link… and File › Import › Share Link…).
//!
//! Export asks what the link carries — which tracks, the linked video and its sync points,
//! and GuitarScore's sound settings — and shows the link with the messengers whose message
//! limits it fits. A link longer than a messenger's limit is cut there, so the window says
//! which ones it works in instead of leaving it to the recipient. Opened, a pasted link's
//! song opens in a new unsaved tab. Only the link's `#s=` payload is read: the address in
//! front of it may be any copy of the browser version, or none.

use egui::{Margin, RichText, vec2};

use super::GuitarScoreApp;
use super::share_song::{ShareOptions, ShareTrack};
use super::share_targets;
use super::style;
use super::tab::TabId;

/// A link longer than this is cut by some messengers.
const LONG_LINK: usize = 32_000;

/// What the window shows.
#[derive(Debug)]
pub(super) enum ShareDialog {
    /// The link being made from the open song, with what it carries.
    Make(ShareMake),
    /// A link to open, as pasted.
    Open {
        text: String,
        problem: Option<String>,
        /// The field was given the keys (once).
        focused: bool,
    },
}

/// Making a link: the song it comes from, what it carries, and the link (or why there is
/// none).
#[derive(Debug)]
pub(super) struct ShareMake {
    /// The tab the link is made from. Its song is read again for every build.
    pub(super) tab: TabId,
    /// Every track of the song, as the list shows them.
    pub(super) tracks: Vec<ShareTrack>,
    /// What the link carries.
    pub(super) options: ShareOptions,
    /// The song links a video (so the video checkbox means something).
    pub(super) has_video: bool,
    /// The link as built, being built, or the problem that stopped it.
    pub(super) build: ShareBuild,
    /// Which build the result belongs to: an older build's result is ignored.
    pub(super) generation: u64,
    /// The song's revision the link was last built from: an edit to the song (typing,
    /// undo, a track added) builds the link again.
    pub(super) revision: u64,
    /// The track list was read again because the song's tracks changed.
    pub(super) tracks_changed: bool,
    /// The options changed while a build ran: build again when it reports.
    pub(super) dirty: bool,
    /// Copy was pressed for the link shown.
    pub(super) copied: bool,
    /// The track shown in the score, for "Shown track".
    pub(super) shown: usize,
}

/// The state of the link being made.
#[derive(Debug)]
pub(super) enum ShareBuild {
    /// A background build is running.
    Making,
    /// The link, and how many characters it has.
    Ready { url: String, characters: usize },
    /// There is no link (no track chosen, or the song was closed).
    Problem(String),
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
        let mut changed = false;
        // The track shown in the score, which "Shown track" asks for (it may have moved
        // since the window opened), and whether the song changed since the link was built.
        let mut shown = None;
        if let ShareDialog::Make(make) = &mut dialog
            && let Some(tab) = self
                .tab_index(make.tab)
                .and_then(|index| self.tabs.get(index))
        {
            shown = Some(tab.track);
            let revision = tab.document.editor().revision();
            if revision != make.revision {
                make.revision = revision;
                let tracks = super::share_song::tracks_of(tab.document.song());
                if tracks != make.tracks {
                    // The checkboxes would name other tracks now: choose every track
                    // again rather than guess which is which.
                    make.options.tracks = vec![true; tracks.len()];
                    make.tracks = tracks;
                    make.tracks_changed = true;
                }
                changed = true;
            }
        }
        let mut pos = Some(style::centered_window_pos(ctx, vec2(520.0, 380.0)));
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
                        ui.set_width(488.0);
                        match &mut dialog {
                            ShareDialog::Make(make) => {
                                if let Some(shown) = shown {
                                    make.shown = shown.min(make.tracks.len().saturating_sub(1));
                                }
                                changed |= make_body(ui, make, &mut close);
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
            if changed {
                self.share_options_changed(ctx);
            }
        }
    }
}

/// The body of the "make a link" window; `true` when its options changed.
fn make_body(ui: &mut egui::Ui, make: &mut ShareMake, close: &mut bool) -> bool {
    let mut changed = false;
    ui.label(
        "The song travels in the link itself; nothing is uploaded. It opens in GuitarScore \
         in the browser (or File › Import › Share Link… in the app). Leave tracks out to \
         make it shorter.",
    );
    ui.add_space(6.0);

    let total = make.tracks.len();
    let included = make.options.track_count();
    ui.label(RichText::new(format!("Tracks ({included} of {total})")).strong());
    if make.tracks_changed {
        ui.label(
            RichText::new("The song's tracks changed: every track is chosen again.")
                .weak()
                .small(),
        );
    }
    let quick = ui.horizontal(|ui| {
        let mut changed = false;
        if ui
            .small_button("All")
            .on_hover_text("Every track")
            .clicked()
        {
            make.options.tracks.fill(true);
            changed = true;
        }
        if ui
            .small_button("No drums")
            .on_hover_text("Every track but the drum kits")
            .clicked()
        {
            for (index, track) in make.tracks.iter().enumerate() {
                if let Some(keep) = make.options.tracks.get_mut(index) {
                    *keep = !track.drums;
                }
            }
            changed = true;
        }
        if ui
            .small_button("Shown track")
            .on_hover_text("Only the track shown in the score")
            .clicked()
        {
            for (index, keep) in make.options.tracks.iter_mut().enumerate() {
                *keep = index == make.shown;
            }
            changed = true;
        }
        changed
    });
    changed |= quick.inner;
    egui::ScrollArea::vertical()
        .max_height(180.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, track) in make.tracks.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = make.options.tracks.get(index).copied().unwrap_or(true);
                    if ui.checkbox(&mut on, track.name.as_str()).changed() {
                        if let Some(keep) = make.options.tracks.get_mut(index) {
                            *keep = on;
                        }
                        changed = true;
                    }
                    if track.drums {
                        ui.label(RichText::new("drums").weak().small());
                    }
                });
            }
        });
    if make.has_video
        && ui
            .checkbox(
                &mut make.options.video,
                "Include the video and its sync points",
            )
            .on_hover_text(
                "A YouTube video linked to the song, so the score follows it in the browser",
            )
            .changed()
    {
        changed = true;
    }
    if ui
        .checkbox(
            &mut make.options.sound,
            "Include the sound settings (tones, effects, mixer)",
        )
        .on_hover_text(
            "GuitarScore's own tones, effects and mixer travel with the song. Plugins, \
             impulse-response files and MIDI ports never do: they belong to this computer, \
             and the recipient hears the built-in sound in their place.",
        )
        .changed()
    {
        changed = true;
    }
    ui.add_space(6.0);
    ui.separator();
    match &make.build {
        ShareBuild::Making => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Making the link…");
            });
        }
        ShareBuild::Problem(problem) => {
            ui.colored_label(ui.visuals().error_fg_color, problem.as_str());
        }
        ShareBuild::Ready { url, characters } => {
            let mut shown = url.as_str();
            ui.add(egui::TextEdit::singleline(&mut shown).desired_width(f32::INFINITY));
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "{} characters",
                    share_targets::thousands(*characters)
                ))
                .weak()
                .small(),
            );
            share_targets::marks(ui, *characters);
            if *characters > LONG_LINK {
                ui.label(
                    RichText::new(
                        "Send the song as a file below this length: Export › Guitar Pro 7.",
                    )
                    .weak()
                    .small(),
                );
            }
        }
    }
    ui.add_space(8.0);
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let buttons = egui::Layout::right_to_left(egui::Align::Center);
    let mut copy = false;
    ui.allocate_ui_with_layout(row, buttons, |ui| {
        if ui.button("Close").clicked() {
            *close = true;
        }
        let ready = matches!(make.build, ShareBuild::Ready { .. });
        let label = if make.copied { "Copied" } else { "Copy" };
        if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
            copy = true;
        }
    });
    if copy && let ShareBuild::Ready { url, .. } = &make.build {
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = crate::share_link::copy(url) {
            log::warn!(target: "gscore_app::share", "{error}");
        }
        #[cfg(not(target_arch = "wasm32"))]
        super::copy_text(ui.ctx(), url.clone());
        make.copied = true;
    }
    changed
}
