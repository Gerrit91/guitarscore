//! The empty workspace (with no song open): a new-song and an open button, the recent songs
//! in a searchable table, and a preview of the chosen song's first page.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{RichText, Sense};
use gscore_layout::{Layout as ScoreLayout, MusicFontChoice, Theme};

use super::icons::Icon;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE};
use gscore_edit::{ActionId, Keymap};

/// Width of the preview of the first page, in points.
const PREVIEW_WIDTH: f32 = 230.0;
/// The widest the empty workspace's content gets; a wider window centers it instead.
const CONTENT_WIDTH: f32 = 920.0;
/// How tall the recent songs list gets before it scrolls: about the height of the preview
/// page beside it, so the two columns end together.
const LIST_HEIGHT: f32 = 280.0;
/// Rows that fit the list without scrolling (a rough count: a row is some 27 points).
const LIST_ROWS: usize = 9;
/// Room kept above the content when the view is too short to center it.
const TOP_GAP: f32 = 12.0;
/// Room between the recent songs table's two columns.
const TABLE_GAP: f32 = 18.0;

/// The size of the logo above the content, in points: half its picture's, without the margin.
const LOGO_SIZE: egui::Vec2 = egui::vec2(182.0, 58.0);
/// The part of the logo's picture (376 by 128 pixels) inside its margin of 6 pixels, so the
/// icon's edge lines up with the text below.
const LOGO_PART: egui::Rect = egui::Rect {
    min: egui::pos2(6.0 / 376.0, 6.0 / 128.0),
    max: egui::pos2(370.0 / 376.0, 122.0 / 128.0),
};

/// The logo's texture; none if the embedded picture could not be read (the screen then
/// starts with its heading).
struct Logo(Option<egui::TextureHandle>);

impl std::fmt::Debug for Logo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Logo").finish_non_exhaustive()
    }
}

/// The empty workspace's state between frames.
#[derive(Debug, Default)]
pub(super) struct RecentFiles {
    /// What the search field holds.
    filter: String,
    /// The row chosen, whose first page the preview shows.
    selected: Option<PathBuf>,
    /// The song whose first page is being prepared (one preview runs at a time).
    running: Option<PathBuf>,
    /// The first page of the chosen song, once it is prepared.
    preview: Option<(PathBuf, Arc<ScoreLayout>)>,
    /// Why a song's preview could not be made.
    error: Option<(PathBuf, String)>,
    /// The height the content took last frame, to center it vertically; 0 before the first
    /// measurement.
    content_height: f32,
    /// The logo, made when the screen first shows.
    logo: Option<Logo>,
}

/// What the empty workspace asked the app to do this frame.
#[derive(Debug, Default)]
pub(super) struct RecentActions {
    /// Open the new-song dialog.
    pub(super) new_song: bool,
    /// Show the file dialog.
    pub(super) ask_open: bool,
    /// Open the window to paste a share link into.
    pub(super) open_link: bool,
    /// Open this recent song.
    pub(super) open: Option<PathBuf>,
    /// Pin or unpin this recent song (`true` pins it).
    pub(super) set_pinned: Option<(PathBuf, bool)>,
    /// Prepare the first page of this song (the row chosen, once).
    pub(super) preview: Option<PathBuf>,
}

impl RecentFiles {
    /// The preview task finished (or failed): keep the page for the row it belongs to.
    pub(super) fn previewed(&mut self, path: &Path, result: Result<Arc<ScoreLayout>, String>) {
        if self.running.as_deref() != Some(path) {
            // Another job's answer (it can only be a stale one): there is nothing to keep.
            return;
        }
        self.running = None;
        // The user may have chosen another row while this was being prepared.
        if self.selected.as_deref() != Some(path) {
            return;
        }
        match result {
            Ok(layout) => {
                self.error = None;
                self.preview = Some((path.to_path_buf(), layout));
            }
            Err(error) => {
                self.preview = None;
                self.error = Some((path.to_path_buf(), error));
            }
        }
    }

    /// A preview job could not be started.
    pub(super) fn failed(&mut self, path: PathBuf, error: String) {
        if self.running.as_deref() == Some(path.as_path()) {
            self.running = None;
        }
        self.error = Some((path, error));
    }

    /// A background job failed without saying which song it was for: the preview row stops
    /// waiting (the notice says what happened).
    pub(super) fn stop_waiting(&mut self) {
        self.running = None;
    }

    /// A song opened: the empty workspace's page and choice are not needed until it
    /// returns (a preview still being prepared is dropped when it arrives).
    pub(super) fn forget_preview(&mut self) {
        self.preview = None;
        self.error = None;
        self.selected = None;
        self.running = None;
    }

    /// The music font changed: the page is prepared again in it, for the same chosen song.
    pub(super) fn forget_preview_keeping_selection(&mut self) {
        self.preview = None;
        self.error = None;
        self.running = None;
    }
}

/// The recent songs as the workspace shows them: pinned first, then the rest.
struct RecentLists<'a> {
    songs: &'a [PathBuf],
    pinned: &'a [PathBuf],
}

/// The empty workspace: the way to start, the recent songs, and the preview. The caller
/// opens what the returned actions ask for.
pub(super) fn show(
    ui: &mut egui::Ui,
    state: &mut RecentFiles,
    recent: &[PathBuf],
    pinned: &[PathBuf],
    keymap: &Keymap,
    music: MusicFontChoice,
) -> RecentActions {
    let lists = RecentLists {
        songs: recent,
        pinned,
    };
    let mut actions = RecentActions::default();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width().min(CONTENT_WIDTH);
            let margin = ((ui.available_width() - width) / 2.0).max(0.0);
            // The content's height is known from the frame before, so the block can sit in
            // the middle of the view. The first frame (0) waits at the top and asks for the
            // frame that centers it.
            let top = if state.content_height > 0.0 {
                ((ui.available_height() - state.content_height) / 2.0).max(TOP_GAP)
            } else {
                TOP_GAP
            };
            ui.add_space(top);
            ui.horizontal_top(|ui| {
                ui.add_space(margin);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    content(ui, width, state, &lists, keymap, &mut actions, music);
                    let height = ui.min_rect().height();
                    if (height - state.content_height).abs() > 0.5 {
                        state.content_height = height;
                        ui.ctx().request_repaint();
                    }
                });
            });
        });
    // A chosen row whose page is not prepared asks for it once; a failed one is not asked
    // again (its error stays until another row is chosen). One preview runs at a time.
    if state.running.is_none()
        && let Some(selected) = state.selected.as_deref()
        && state
            .preview
            .as_ref()
            .is_none_or(|(path, _)| path != selected)
        && state
            .error
            .as_ref()
            .is_none_or(|(path, _)| path != selected)
    {
        state.running = Some(selected.to_path_buf());
        actions.preview = Some(selected.to_path_buf());
    }
    actions
}

/// The logo, this high.
pub(super) fn logo(ui: &mut egui::Ui, state: &mut RecentFiles, height: f32) {
    let logo = state
        .logo
        .get_or_insert_with(|| Logo(super::about::png_texture(ui.ctx(), "logo", crate::LOGO)));
    if let Some(texture) = &logo.0 {
        ui.add(
            egui::Image::new((texture.id(), LOGO_SIZE * (height / LOGO_SIZE.y)))
                .uv(LOGO_PART)
                .alt_text("GuitarScore logo"),
        );
    }
}

/// The empty workspace's content: the way to start, then the recent songs and the preview
/// side by side.
fn content(
    ui: &mut egui::Ui,
    width: f32,
    state: &mut RecentFiles,
    recent: &RecentLists<'_>,
    keymap: &Keymap,
    actions: &mut RecentActions,
    music: MusicFontChoice,
) {
    logo(ui, state, LOGO_SIZE.y);
    ui.add_space(24.0);
    ui.heading("Open a song");
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Start a new score, open a Guitar Pro file or a share link, or pick one of your \
             recent songs. You can also drop a file here.",
        )
        .weak(),
    );
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(RichText::new("New song…").strong())
                    .min_size(egui::vec2(130.0, 32.0))
                    .shortcut_text(super::toolbar::menu_shortcut(keymap, ActionId::NewSong)),
            )
            .on_hover_text("Start an empty score")
            .clicked()
        {
            actions.new_song = true;
        }
        if ui
            .add(
                egui::Button::new("Open song…")
                    .min_size(egui::vec2(130.0, 32.0))
                    .shortcut_text(super::toolbar::menu_shortcut(keymap, ActionId::OpenFile)),
            )
            .on_hover_text("Open a Guitar Pro file from disk")
            .clicked()
        {
            actions.ask_open = true;
        }
        if ui
            .add(egui::Button::new("Open a link…").min_size(egui::vec2(130.0, 32.0)))
            .on_hover_text(
                "Open the song of a GuitarScore share link: paste it in the window that opens",
            )
            .clicked()
        {
            actions.open_link = true;
        }
    });
    ui.add_space(20.0);
    ui.separator();
    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        let preview_width = PREVIEW_WIDTH + 16.0;
        ui.vertical(|ui| {
            ui.set_width((width - preview_width).max(280.0));
            recent_table(ui, state, recent, actions);
        });
        ui.add_space(16.0);
        ui.vertical(|ui| {
            if preview(ui, state, actions.open.is_some(), music)
                && let Some(path) = state.selected.clone()
            {
                actions.open = Some(path);
            }
        });
    });
}

/// The recent songs, the search field and the way to open the chosen one.
fn recent_table(
    ui: &mut egui::Ui,
    state: &mut RecentFiles,
    recent: &RecentLists<'_>,
    actions: &mut RecentActions,
) {
    let songs = recent.songs;
    ui.label(RichText::new("Recent songs").strong());
    ui.add_space(4.0);
    let search = ui.add(
        egui::TextEdit::singleline(&mut state.filter)
            .hint_text("Search recent songs")
            .desired_width(ui.available_width()),
    );
    ui.ctx()
        .accesskit_node_builder(search.id, |node| node.set_label("Search recent songs"));
    ui.add_space(6.0);
    if songs.is_empty() {
        ui.label(RichText::new("No recent songs yet.").weak());
        return;
    }
    let filter = state.filter.trim().to_lowercase();
    let matching: Vec<&PathBuf> = songs
        .iter()
        .filter(|path| filter.is_empty() || path.to_string_lossy().to_lowercase().contains(&filter))
        .collect();
    if matching.is_empty() {
        ui.label(
            RichText::new(format!(
                "No recent song matches \"{}\".",
                state.filter.trim()
            ))
            .weak(),
        );
        return;
    }
    ui.label(
        RichText::new("Most recent first; double-click a song to open it.")
            .small()
            .weak(),
    );
    ui.add_space(2.0);
    // The list has its own scroll bar when it is longer than the preview page beside it, so
    // a long list does not push the page around. Only a list too long for its room gets a
    // scroll area: a short one never shows a bar.
    if matching.len() > LIST_ROWS {
        // A solid bar (as on the song grid) so it is there to grab, not a floating one
        // that fades away.
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::solid();
        egui::ScrollArea::vertical()
            .id_salt("recent_songs_list")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                song_table(ui, state, &matching, recent.pinned, actions)
            });
    } else {
        song_table(ui, state, &matching, recent.pinned, actions);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let selected = state.selected.clone();
        if ui
            .add_enabled(
                selected.is_some(),
                egui::Button::new("Open selected song").min_size(egui::vec2(0.0, 24.0)),
            )
            .clicked()
            && let Some(path) = selected
        {
            actions.open = Some(path);
        }
        ui.label(RichText::new("or double-click a row").small().weak());
    });
}

/// The recent songs table: song and folder, filling the room up to the preview. A pinned
/// song has a pin at the end of its row; an unpinned one shows it on hover.
fn song_table(
    ui: &mut egui::Ui,
    state: &mut RecentFiles,
    matching: &[&PathBuf],
    pinned: &[PathBuf],
    actions: &mut RecentActions,
) {
    // The two columns split the table's width evenly; a longer name or folder is cut (its
    // full text is in the row's hover text).
    let full = pinned.len() >= crate::settings::MAX_PINNED_RECENT_FILES;
    let column = ((ui.available_width() - TABLE_GAP) / 2.0).max(120.0);
    let table_left = ui.cursor().left();
    let table_right = table_left + column * 2.0 + TABLE_GAP;
    egui::Grid::new("recent_songs_table")
        .num_columns(2)
        .striped(true)
        .min_col_width(column)
        .max_col_width(column)
        .spacing([TABLE_GAP, 3.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Song").strong());
            ui.label(RichText::new("Folder").strong());
            ui.end_row();
            for path in matching {
                let is_pinned = pinned.iter().any(|at| at == *path);
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                let folder = path
                    .parent()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let chosen = state.selected.as_deref() == Some(path.as_path());
                let row = ui
                    .add(egui::Button::selectable(chosen, name).truncate())
                    .on_hover_text(path.display().to_string());
                pin_menu(&row, path, is_pinned, full, actions);
                if row.clicked() {
                    state.selected = Some((*path).clone());
                }
                if row.double_clicked() {
                    actions.open = Some((*path).clone());
                }
                let pointer = ui.ctx().pointer_hover_pos();
                let row_hovered = pointer.is_some_and(|at| {
                    at.x >= table_left && at.x <= table_right && row.rect.y_range().contains(at.y)
                });
                let folder_label = RichText::new(folder).weak();
                if is_pinned || row_hovered {
                    ui.allocate_ui_with_layout(
                        egui::vec2(column, row.rect.height()),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let label = ui
                                .add(
                                    egui::Label::new(folder_label)
                                        .truncate()
                                        .halign(egui::Align::LEFT),
                                )
                                .on_hover_text(path.display().to_string());
                            pin_menu(&label, path, is_pinned, full, actions);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    pin_button(ui, path, is_pinned, full, actions);
                                },
                            );
                        },
                    );
                } else {
                    let label = ui.add(
                        egui::Label::new(folder_label)
                            .truncate()
                            .halign(egui::Align::LEFT),
                    );
                    pin_menu(&label, path, is_pinned, full, actions);
                }
                ui.end_row();
            }
        });
}

/// Why no other song can be pinned.
const PINS_FULL: &str = "No more songs can be pinned: unpin another one first";

/// The pin at the end of a row: crossed out under the pointer where a click lets it go.
fn pin_button(
    ui: &mut egui::Ui,
    path: &Path,
    is_pinned: bool,
    full: bool,
    actions: &mut RecentActions,
) {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let (verb, tip, does) = if is_pinned {
        ("Unpin", "Unpin from the top", Icon::Unpin)
    } else {
        ("Pin", "Pin to the top", Icon::Pin)
    };
    let label = format!("{verb} {}", name.to_string_lossy());
    let pin = ui
        .add_enabled_ui(is_pinned || !full, |ui| {
            // Paler while it only offers to pin.
            if !is_pinned {
                ui.multiply_opacity(0.6);
            }
            super::icons::compact_button(ui, (Icon::Pin, does), &label, tip)
        })
        .inner;
    if pin.on_disabled_hover_text(PINS_FULL).clicked() {
        actions.set_pinned = Some((path.to_path_buf(), !is_pinned));
    }
}

/// The row's right-click menu: pin it to the top, or let a pinned one go.
fn pin_menu(
    response: &egui::Response,
    path: &Path,
    is_pinned: bool,
    full: bool,
    actions: &mut RecentActions,
) {
    response.context_menu(|ui| {
        let label = if is_pinned { "Unpin" } else { "Pin" };
        let entry = ui.add_enabled(is_pinned || !full, egui::Button::new(label));
        if entry.on_disabled_hover_text(PINS_FULL).clicked() {
            actions.set_pinned = Some((path.to_path_buf(), !is_pinned));
            ui.close();
        }
    });
}

/// The chosen song's first page, as it prints, or what waits for it. True when the preview
/// was clicked (to open the song).
fn preview(ui: &mut egui::Ui, state: &RecentFiles, opening: bool, music: MusicFontChoice) -> bool {
    ui.label(RichText::new("Preview").strong());
    ui.add_space(4.0);
    let Some(selected) = state.selected.as_deref() else {
        placeholder(ui, "Choose a recent song to see its first page.");
        return false;
    };
    if let Some((path, layout)) = &state.preview
        && path == selected
    {
        if let Some(page) = layout.pages.first().copied() {
            let zoom = PREVIEW_WIDTH / (page.width * POINTS_PER_SPACE);
            let height = page.height * POINTS_PER_SPACE * zoom;
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(PREVIEW_WIDTH, height), Sense::click());
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_role(egui::Role::Button);
                node.set_label("Recent song preview");
            });
            let response = response
                .on_hover_text("Click to open this song")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            canvas::paint(
                &ui.painter_at(rect),
                rect.min,
                layout,
                &Arrangement::new(layout, 1),
                &Theme::LIGHT,
                zoom,
                rect,
                canvas::Surface::Pages,
                music,
            );
            ui.label(
                RichText::new(format!("Page 1 of {}", layout.pages.len()))
                    .small()
                    .weak(),
            );
            return response.clicked();
        }
        placeholder(ui, "This song has no pages to show.");
        return false;
    }
    if let Some((path, error)) = &state.error
        && path == selected
    {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        return false;
    }
    // The page is on its way; the empty workspace is still usable meanwhile.
    placeholder(
        ui,
        if opening {
            "Opening the song…"
        } else {
            "Preparing the preview…"
        },
    );
    ui.spinner();
    false
}

/// An empty page-shaped box with `text` in it, wrapped to the page's width and centered
/// on it.
fn placeholder(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(PREVIEW_WIDTH, PREVIEW_WIDTH * 297.0 / 210.0),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, 2.0, ui.visuals().faint_bg_color);
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(12.0),
        ui.visuals().weak_text_color(),
        rect.width() - 24.0,
    );
    // Each wrapped line is centered, not just the block of text. A centered layout puts the
    // galley's origin at its middle, not its left edge.
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let at = egui::pos2(rect.center().x, rect.center().y - galley.size().y / 2.0);
    ui.painter()
        .galley(at, galley, ui.visuals().weak_text_color());
}
