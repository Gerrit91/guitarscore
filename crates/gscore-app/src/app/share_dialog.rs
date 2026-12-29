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
    /// The YouTube videos the song links, named as the video lists name them (none: the
    /// link has no video to offer).
    pub(super) videos: Vec<String>,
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
    /// Shows `url` as the link that was made: a picture test shows the window, not the
    /// encoding, whose characters change with every field the model gains.
    #[doc(hidden)]
    pub fn show_made_link(&mut self, url: &str) {
        if let Some(ShareDialog::Make(make)) = &mut self.share_dialog {
            make.build = ShareBuild::Ready {
                url: url.to_owned(),
                characters: url.chars().count(),
            };
        }
    }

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
                let videos = video_names(tab.document.song());
                if videos != make.videos {
                    make.options.videos = vec![true; videos.len()];
                    make.videos = videos;
                }
                changed = true;
            }
        }
        // As wide as it is meant to be, or as the screen leaves (a phone): 8 points to each
        // side of the window, 16 inside it.
        let width = CONTENT_WIDTH.min(ctx.content_rect().width() - 2.0 * 8.0 - 2.0 * 16.0 - 2.0);
        let mut pos = Some(style::centered_window_pos(ctx, vec2(width + 32.0, 420.0)));
        // In the practice view a sheet over the screen, down to its bottom (the drawer
        // floats over it); its content stays clear of the drawer.
        let sheet = self.practice_sheet();
        let (width, side, hidden) = sheet.map_or((width, 16, 0.0), |(cover, hidden)| {
            let (width, side) = style::sheet_content(cover, CONTENT_WIDTH);
            (width, side, hidden.max(0.0))
        });
        let window = egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(style::window_frame(ctx));
        let window = match sheet {
            Some((cover, _)) => style::sheet_window(window, cover),
            None => window.fixed_pos(pos.unwrap_or_default()),
        };
        window.show(ctx, |ui| {
            if style::window_title_bar(ui, title, &mut pos) {
                close = true;
            }
            egui::Frame::new()
                .inner_margin(Margin::symmetric(side, 12))
                .show(ui, |ui| {
                    ui.set_width(width);
                    // A sheet's content stops above the floating drawer; the sheet still
                    // reaches the screen's bottom (what the drawer covers is left empty).
                    let bottom = ui.max_rect().bottom();
                    ui.set_max_height((ui.available_height() - hidden).max(0.0));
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
                                    .add_enabled(!text.trim().is_empty(), egui::Button::new("Open"))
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
                    if sheet.is_some() {
                        ui.add_space((bottom - ui.min_rect().bottom()).max(0.0));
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

/// The names of the YouTube videos `song` links, as the Share Link window lists them.
pub(super) fn video_names(song: &gscore_model::Song) -> Vec<String> {
    super::media::MediaState::of_song(song).map_or_else(Vec::new, |media| {
        media
            .videos
            .iter()
            .enumerate()
            .map(|(index, video)| super::media_video::video_name(index, video))
            .collect()
    })
}

/// The video checkboxes: one when the song links one video, one per video under a heading
/// when it links several; `true` when a choice changed.
fn videos_choice(ui: &mut egui::Ui, make: &mut ShareMake) -> bool {
    const HINT: &str = "A YouTube video linked to the song, so the score follows it in the browser";
    let mut changed = false;
    match make.videos.len() {
        0 => {}
        1 => {
            if let Some(on) = make.options.videos.first_mut() {
                changed |= ui
                    .checkbox(on, "Include the video and its sync points")
                    .on_hover_text(HINT)
                    .changed();
            }
        }
        _ => {
            ui.label("Include the videos (the sync points come with any of them):");
            ui.indent("share_videos", |ui| {
                for (name, on) in make.videos.iter().zip(make.options.videos.iter_mut()) {
                    changed |= ui
                        .checkbox(on, name.as_str())
                        .on_hover_text(
                            "In the link, the recipient can switch to this video. The video \
                             played now plays first; when it is left out, the first one \
                             chosen does.",
                        )
                        .changed();
                }
            });
        }
    }
    changed
}

/// The width of the window's content.
const CONTENT_WIDTH: f32 = 600.0;

/// The body of the "make a link" window; `true` when its options changed.
fn make_body(ui: &mut egui::Ui, make: &mut ShareMake, close: &mut bool) -> bool {
    let mut changed = false;
    ui.label(
        "The song travels in the link itself; nothing is uploaded. It opens in GuitarScore \
         in the browser (or File › Import › Share Link… in the app). Leave tracks out to \
         make it shorter.",
    );
    ui.add_space(8.0);
    changed |= tracks_table(ui, make);
    ui.add_space(6.0);
    changed |= videos_choice(ui, make);
    if ui
        .checkbox(
            &mut make.options.sound,
            "Include GuitarScore's sound settings (tones, effects, mixer)",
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
    if ui
        .checkbox(
            &mut make.options.gp_sound,
            "Include Guitar Pro's sound data",
        )
        .on_hover_text(
            "What Guitar Pro keeps for each track to play it: its RSE sound and effects, \
             its mixer strip, playback settings such as palm-mute strength and auto-brush, \
             and its articulation table. GuitarScore does not play from it.\n\n\
             Left out, the link is a little shorter. The notes, drums, instruments, tuning, \
             volume and pan stay; saved as a Guitar Pro file, every track then has Guitar \
             Pro's standard sound for its instrument, and sound changes during the song \
             are gone.",
        )
        .changed()
    {
        changed = true;
    }
    ui.add_space(8.0);
    let copy = link_box(ui, make);
    if copy && let ShareBuild::Ready { url, .. } = &make.build {
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = crate::share_link::copy(url) {
            log::warn!(target: "gscore_app::share", "{error}");
        }
        #[cfg(not(target_arch = "wasm32"))]
        super::copy_text(ui.ctx(), url.clone());
        make.copied = true;
    }
    ui.add_space(10.0);
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let buttons = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(row, buttons, |ui| {
        if ui.button("Close").clicked() {
            *close = true;
        }
    });
    changed
}

/// The tracks the link carries, as a table of rows to tick (with the quick choices above
/// it); `true` when the choice changed.
fn tracks_table(ui: &mut egui::Ui, make: &mut ShareMake) -> bool {
    let mut changed = false;
    let total = make.tracks.len();
    let included = make.options.track_count();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Tracks ({included} of {total})")).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                .small_button("All")
                .on_hover_text("Every track")
                .clicked()
            {
                make.options.tracks.fill(true);
                changed = true;
            }
        });
    });
    if make.tracks_changed {
        ui.label(
            RichText::new("The song's tracks changed: every track is chosen again.")
                .weak()
                .small(),
        );
    }
    ui.add_space(2.0);
    let visible = total.clamp(1, 6);
    super::table::surface(ui, "share_tracks", visible, |ui| {
        // Rows touch (each has its line under it), so `visible` rows fit without a scroll.
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, track) in make.tracks.iter().enumerate() {
            let on = make.options.tracks.get(index).copied().unwrap_or(true);
            let accessible = format!(
                "{} track {}",
                if on { "Leave out" } else { "Include" },
                track.name
            );
            let (_, response) = super::table::row(
                ui,
                &super::table::Row {
                    label: &track.name,
                    detail: track.drums.then_some("drums"),
                    swatch: None,
                    symbol: None,
                    selected: false,
                    draggable: false,
                    accessible: &accessible,
                    hint: if on {
                        "In the link: click to leave it out"
                    } else {
                        "Not in the link: click to include it"
                    },
                    reserve_right: 0.0,
                    check: Some(on),
                },
            );
            if response.clicked()
                && let Some(keep) = make.options.tracks.get_mut(index)
            {
                *keep = !on;
                changed = true;
            }
        }
    });
    changed
}

/// The link in a dark box with a copy button, its size and the messengers it fits;
/// `true` when Copy was pressed.
fn link_box(ui: &mut egui::Ui, make: &ShareMake) -> bool {
    let tokens = style::tokens(ui);
    let mut copy = false;
    let ready = matches!(make.build, ShareBuild::Ready { .. });
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let button = vec2(26.0, 26.0);
                let text_width = ui.available_width() - button.x - 8.0;
                ui.allocate_ui_with_layout(
                    vec2(text_width, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(text_width);
                        match &make.build {
                            ShareBuild::Making => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Making the link…").weak());
                                });
                            }
                            ShareBuild::Problem(problem) => {
                                ui.colored_label(ui.visuals().error_fg_color, problem.as_str());
                            }
                            ShareBuild::Ready { url, .. } => {
                                // The start of the link, three lines at most: the whole
                                // link is what Copy takes.
                                egui::ScrollArea::vertical()
                                    .id_salt("share_link_text")
                                    .max_height(3.0 * 14.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(url.as_str())
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(tokens.text_weak),
                                            )
                                            .wrap_mode(egui::TextWrapMode::Wrap)
                                            .selectable(true),
                                        );
                                    });
                            }
                        }
                    },
                );
                let (rect, response) = ui.allocate_exact_size(button, egui::Sense::click());
                let response = response.on_hover_text(if make.copied {
                    "Copied to the clipboard"
                } else {
                    "Copy the link"
                });
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_role(egui::Role::Button);
                    node.set_label("Copy the link");
                    if !ready {
                        node.set_disabled();
                    }
                });
                if ready && (response.hovered() || response.has_focus()) {
                    ui.painter().rect_filled(rect, 4.0, tokens.control_hover);
                }
                let color = if !ready {
                    tokens.text_weak.gamma_multiply(0.5)
                } else if make.copied {
                    share_targets::FITS
                } else if response.hovered() {
                    tokens.text
                } else {
                    tokens.text_weak
                };
                super::icons::paint(
                    ui.painter(),
                    rect.shrink(4.0),
                    color,
                    super::icons::Icon::Copy,
                );
                copy = ready && response.clicked();
            });
        });
    if let ShareBuild::Ready { characters, .. } = &make.build {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(share_targets::human_size(*characters)).strong());
            ui.label(
                RichText::new(format!(
                    "{} characters",
                    share_targets::thousands(*characters)
                ))
                .weak()
                .small(),
            );
            if make.copied {
                ui.label(RichText::new("Copied").small().color(share_targets::FITS));
            }
        });
        ui.add_space(2.0);
        share_targets::marks(ui, *characters);
        if *characters > LONG_LINK {
            ui.label(
                RichText::new("Send the song as a file below this length: Export › Guitar Pro 7.")
                    .weak()
                    .small(),
            );
        }
    }
    copy
}
