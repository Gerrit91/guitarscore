//! The window listing every plugin found on this computer (M24): its maker, version,
//! format, where it is and its id. A plugin can be hidden from the plugin chooser here
//! (the eye); "Rescan folders" looks again. The Sound chain window's Plugin view and
//! Settings › Audio I/O open it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Margin, RichText};

use crate::plugins::{Found, Installed, Listed};

use super::{GuitarScoreApp, icons, style};

/// The window's usual width.
const WIDTH: f32 = 760.0;
/// The height of the list of plugins.
const LIST_HEIGHT: f32 = 340.0;

impl GuitarScoreApp {
    /// Opens the window with every found plugin (or brings it forward).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn open_plugin_list(&mut self) {
        self.plugin_list = true;
    }

    /// Hides `plugin` from the chooser or shows it again, keeping the choice.
    pub(super) fn set_plugin_hidden(&mut self, plugin: &str, hidden: bool) {
        if hidden {
            if !self.settings.hidden_plugins.iter().any(|key| key == plugin) {
                self.settings.hidden_plugins.push(plugin.to_owned());
            }
        } else {
            self.settings.hidden_plugins.retain(|key| key != plugin);
        }
        self.settings.sanitize();
        self.save_settings();
    }

    /// The window while it is open.
    pub(super) fn show_plugin_list(&mut self, ctx: &egui::Context) {
        if !self.plugin_list {
            return;
        }
        // What the plugin thread knows is read now: drawing never waits for it.
        let found = match self.playback.plugins().installed() {
            Found::Waiting => Found::Waiting,
            Found::Ready(installed) => Found::Ready(installed.clone()),
            Found::Failed(why) => Found::Failed(why.clone()),
        };
        if matches!(found, Found::Waiting) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let folders = self.playback.plugins().search_dirs();
        let hidden = self.settings.hidden_plugins.clone();
        // Placed every frame from this (centered at first), so dragging its title bar moves it.
        let mut pos = Some(
            self.plugin_list_pos
                .unwrap_or_else(|| style::centered_window_pos(ctx, egui::vec2(WIDTH, 460.0))),
        );
        let mut close = false;
        let mut rescan = false;
        let mut settings = false;
        let mut toggle: Option<(String, bool)> = None;
        let mut unblock: Option<PathBuf> = None;
        egui::Window::new("Plugins")
            .id(egui::Id::unique("gscore-plugin-list"))
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_width(WIDTH)
            .default_height(460.0)
            .current_pos(pos.unwrap_or_default())
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "Plugins", &mut pos) {
                    close = true;
                }
                close |= style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.horizontal(|ui| {
                        let count = match &found {
                            Found::Ready(installed) => installed.plugins.len(),
                            _ => 0,
                        };
                        ui.label(RichText::new(format!("Installed plugins ({count})")).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button("Rescan folders")
                                .on_hover_text(
                                    "Look for plugins in every folder again (after \
                                         installing one)",
                                )
                                .clicked()
                            {
                                rescan = true;
                            }
                            if ui
                                .button("Plugin folders…")
                                .on_hover_text("Add or remove plugin folders (Settings)")
                                .clicked()
                            {
                                settings = true;
                            }
                        });
                    });
                    let named = folders
                        .iter()
                        .map(|folder| folder.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.label(
                        RichText::new(format!("Searched in: {named}"))
                            .small()
                            .weak(),
                    );
                    ui.add_space(4.0);
                    match &found {
                        Found::Waiting => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Looking for plugins…").weak());
                            });
                        }
                        Found::Failed(why) => {
                            ui.label(
                                RichText::new(format!("Plugins could not be looked for: {why}"))
                                    .color(style::tokens(ui).mute),
                            );
                        }
                        Found::Ready(installed) => {
                            let filter_id = egui::Id::unique("gscore-plugin-list-filter");
                            let mut filter: String =
                                ui.data(|data| data.get_temp(filter_id)).unwrap_or_default();
                            ui.add(
                                egui::TextEdit::singleline(&mut filter)
                                    .hint_text("Filter plugins")
                                    .desired_width(260.0),
                            );
                            ui.data_mut(|data| data.insert_temp(filter_id, filter.clone()));
                            ui.add_space(4.0);
                            let out =
                                plugin_table(ui, installed, &hidden, &filter, TableMode::Manage);
                            toggle = out.toggle;
                            unblock = out.unblock;
                        }
                    }
                });
            });
        self.plugin_list_pos = pos;
        if close {
            self.plugin_list = false;
        }
        if rescan {
            self.playback.plugins().rescan();
        }
        if settings {
            self.open_settings_plugin_folders();
        }
        if let Some((plugin, hide)) = toggle {
            self.set_plugin_hidden(&plugin, hide);
        }
        if let Some(library) = unblock {
            self.allow_plugin_again(&library);
        }
    }

    /// Takes a library off the blocklist and looks for plugins again, so a plugin that
    /// once crashed while scanned can be tried once more.
    fn allow_plugin_again(&mut self, library: &Path) {
        self.settings
            .blocked_plugin_libraries
            .retain(|blocked| blocked != library);
        self.settings.sanitize();
        self.save_settings();
        self.playback
            .plugins()
            .set_blocked(self.settings.blocked_plugin_libraries.clone());
    }
}

/// The plugin categories, in the order the table shows them, each with the CLAP feature
/// words that put a plugin in it (the first category with one of its words wins).
const CATEGORIES: [(&str, &[&str]); 11] = [
    (
        "Instruments",
        &[
            "instrument",
            "synthesizer",
            "sampler",
            "drum",
            "drum-machine",
        ],
    ),
    ("Amps and distortion", &["distortion"]),
    ("Reverb", &["reverb"]),
    ("Delay", &["delay"]),
    (
        "Modulation",
        &[
            "chorus",
            "flanger",
            "phaser",
            "tremolo",
            "frequency-shifter",
            "ring-modulator",
            "rotary-speaker",
        ],
    ),
    ("EQ and filters", &["equalizer", "filter", "de-esser"]),
    (
        "Dynamics",
        &[
            "compressor",
            "limiter",
            "expander",
            "gate",
            "transient-enhancer",
        ],
    ),
    (
        "Pitch",
        &["pitch-shifter", "pitch-correction", "phase-vocoder"],
    ),
    ("Multi-effects", &["multi-effects"]),
    (
        "Utility",
        &["utility", "mixing", "mastering", "analyzer", "restoration"],
    ),
    ("Other effects", &["audio-effect"]),
];

/// The category a plugin with CLAP `features` is listed under.
fn category(features: &[String]) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(_, words)| {
            features
                .iter()
                .any(|feature| words.contains(&feature.as_str()))
        })
        .map_or("Other", |(name, _)| name)
}

/// Where a category comes in the table (unknown ones last).
fn category_rank(name: &str) -> usize {
    CATEGORIES
        .iter()
        .position(|(category, _)| *category == name)
        .unwrap_or(CATEGORIES.len())
}

/// A column of the plugin table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Maker,
    Version,
    Format,
    Kind,
    Where,
}

impl Column {
    fn title(self) -> &'static str {
        match self {
            Column::Name => "Name",
            Column::Maker => "Maker",
            Column::Version => "Version",
            Column::Format => "Format",
            Column::Kind => "Kind",
            Column::Where => "Where",
        }
    }

    /// The column's text for `listed`.
    fn text(self, listed: &Listed) -> String {
        match self {
            Column::Name => listed.name.clone(),
            Column::Maker => text_or_dash(&listed.vendor).to_owned(),
            Column::Version => text_or_dash(&listed.version).to_owned(),
            Column::Format => listed.format.label().to_owned(),
            Column::Kind => kind_of(listed).to_owned(),
            Column::Where => where_of(listed),
        }
    }
}

/// What the table is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TableMode {
    /// The Found plugins window: every plugin, with the eye that hides one.
    Manage,
    /// A chooser: the plugins not hidden, effects or instruments only, a click chooses one.
    Choose { instruments: bool },
}

impl TableMode {
    /// The columns shown, each with its starting share of the row's width.
    fn columns(self) -> &'static [(Column, f32)] {
        match self {
            TableMode::Manage => &[
                (Column::Name, 0.27),
                (Column::Maker, 0.20),
                (Column::Version, 0.10),
                (Column::Format, 0.09),
                (Column::Kind, 0.11),
                (Column::Where, 0.23),
            ],
            TableMode::Choose { .. } => &[
                (Column::Name, 0.42),
                (Column::Maker, 0.30),
                (Column::Format, 0.12),
                (Column::Version, 0.16),
            ],
        }
    }

    /// The room taken at a row's left (the eye).
    fn lead(self) -> f32 {
        match self {
            TableMode::Manage => EYE_WIDTH,
            TableMode::Choose { .. } => 0.0,
        }
    }
}

/// How the table is sorted and how wide its columns are, kept per table while the app runs.
#[derive(Debug, Clone, Default, PartialEq)]
struct TableState {
    /// The column sorted by and whether downwards (Z to A); none: grouped by category.
    sort: Option<(Column, bool)>,
    /// Each column's share of the row's width (the mode's own until one is dragged).
    shares: Vec<f32>,
}

/// What the user did in the table.
#[derive(Debug, Default)]
pub(super) struct TableOutput {
    /// A plugin to hide (true) or show again (false), by its key.
    pub(super) toggle: Option<(String, bool)>,
    /// A blocked library to allow again.
    pub(super) unblock: Option<PathBuf>,
    /// The plugin chosen (a chooser).
    pub(super) chosen: Option<Listed>,
}

/// The narrowest a column gets when another is dragged wider.
const MIN_SHARE: f32 = 0.05;

/// The room the eye takes at a row's left.
const EYE_WIDTH: f32 = 26.0;

/// Whether `listed` matches every word of `filter` in one of its columns (case ignored).
pub(super) fn filter_matches(filter: &str, listed: &Listed) -> bool {
    let text = format!(
        "{} {} {} {} {} {} {}",
        listed.name,
        listed.vendor,
        listed.version,
        listed.format.label(),
        kind_of(listed),
        listed.library.display(),
        listed.features.join(" ")
    )
    .to_lowercase();
    filter
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

/// The rows in the order shown: by category, then name; or by the sorted column (then
/// name), with no groups.
fn ordered<'a>(
    plugins: impl Iterator<Item = &'a Listed>,
    sort: Option<(Column, bool)>,
) -> Vec<(&'static str, &'a Listed)> {
    let mut rows: Vec<(&'static str, &Listed)> = plugins
        .map(|listed| (category(&listed.features), listed))
        .collect();
    let name = |listed: &Listed| listed.name.to_lowercase();
    match sort {
        None => rows.sort_by(|(a, first), (b, second)| {
            category_rank(a)
                .cmp(&category_rank(b))
                .then_with(|| name(first).cmp(&name(second)))
        }),
        Some((column, down)) => rows.sort_by(|(_, first), (_, second)| {
            let order = column
                .text(first)
                .to_lowercase()
                .cmp(&column.text(second).to_lowercase())
                .then_with(|| name(first).cmp(&name(second)));
            if down { order.reverse() } else { order }
        }),
    }
    rows
}

/// The plugins as a table in the side panels' style (one dark surface, soft lines between
/// the rows): grouped by category under headers that fold, or sorted by the column whose
/// header was clicked (again: the other way, a third time: the groups again). Header edges
/// drag to resize the columns; a right-click on a row copies where the plugin is or its id.
/// In the Found plugins window (`Manage`) each row has the eye that hides it from the
/// choosers; a chooser lists only the plugins of its kind not hidden, and a click chooses.
/// `filter` keeps the rows that match every word typed.
pub(super) fn plugin_table(
    ui: &mut egui::Ui,
    installed: &Installed,
    hidden: &[String],
    filter: &str,
    mode: TableMode,
) -> TableOutput {
    let mut out = TableOutput::default();
    let shown: Vec<&Listed> = installed
        .plugins
        .iter()
        .filter(|listed| match mode {
            TableMode::Manage => true,
            TableMode::Choose { instruments } => {
                let kind = if instruments {
                    listed.is_instrument()
                } else {
                    listed.is_effect()
                };
                kind && !hidden.contains(&listed.key())
            }
        })
        .filter(|listed| filter_matches(filter, listed))
        .collect();
    let salt = match mode {
        TableMode::Manage => "gscore-plugin-table-manage",
        TableMode::Choose { .. } => "gscore-plugin-table-choose",
    };
    let state_id = egui::Id::unique(salt);
    let mut state: TableState = ui.data(|data| data.get_temp(state_id)).unwrap_or_default();
    if state.shares.len() != mode.columns().len() {
        state.shares = mode.columns().iter().map(|(_, share)| *share).collect();
    }
    if installed.plugins.is_empty() && mode == TableMode::Manage {
        ui.label(RichText::new("No plugins were found in these folders.").weak());
    } else {
        let tokens = style::tokens(ui);
        let row_height = super::table::row_height(ui);
        // The folded groups, kept while the app runs.
        let closed_id = egui::Id::unique(salt).with("closed");
        let mut closed: std::collections::BTreeSet<&'static str> =
            ui.data(|data| data.get_temp(closed_id)).unwrap_or_default();
        header_row(ui, mode, &mut state, row_height, tokens);
        let rows = ordered(shown.iter().copied(), state.sort);
        let visible = (LIST_HEIGHT / row_height).floor().max(1.0) as usize;
        let shares = state.shares.clone();
        super::table::surface(ui, salt, visible, |ui| {
            let width = ui.available_width();
            if rows.is_empty() {
                ui.label(RichText::new("No plugin matches.").weak());
            }
            let mut index = 0;
            while let Some((group, _)) = rows.get(index) {
                let group = *group;
                let end = if state.sort.is_some() {
                    rows.len()
                } else {
                    rows.iter()
                        .skip(index)
                        .position(|(other, _)| *other != group)
                        .map_or(rows.len(), |offset| index.saturating_add(offset))
                };
                // Folding only while grouped; a filter shows every match.
                let open =
                    state.sort.is_some() || !filter.trim().is_empty() || !closed.contains(group);
                if state.sort.is_none()
                    && super::tone_picker::group_header(ui, group, open, width, row_height, tokens)
                {
                    if open {
                        closed.insert(group);
                    } else {
                        closed.remove(group);
                    }
                }
                if open {
                    for (_, listed) in rows.get(index..end).unwrap_or_default() {
                        plugin_row(
                            ui, listed, hidden, mode, &shares, &mut out, row_height, tokens,
                        );
                    }
                }
                index = end.max(index.saturating_add(1));
            }
        });
        ui.data_mut(|data| data.insert_temp(closed_id, closed));
    }
    ui.data_mut(|data| data.insert_temp(state_id, state));
    if mode != TableMode::Manage {
        return out;
    }
    if !installed.problems.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Could not open").strong());
        for problem in &installed.problems {
            ui.label(RichText::new(problem).small().weak());
        }
    }
    if !installed.blocked.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Blocked after crashing while scanning").strong());
        for library in &installed.blocked {
            ui.horizontal(|ui| {
                let name = library.file_name().map_or_else(
                    || library.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                ui.label(RichText::new(name).small().weak())
                    .on_hover_text(library.display().to_string());
                if ui
                    .small_button("Allow")
                    .on_hover_text(
                        "Open this library again on the next scan (it crashed or stopped \
                         answering before)",
                    )
                    .clicked()
                {
                    out.unblock = Some(library.clone());
                }
            });
        }
    }
    out
}

/// The columns' names above the table, in the weak color: a click sorts by the column (the
/// sorted one shows an arrow), dragging the edge between two columns resizes them.
fn header_row(
    ui: &mut egui::Ui,
    mode: TableMode,
    state: &mut TableState,
    row_height: f32,
    tokens: &style::Tokens,
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_height),
        egui::Sense::hover(),
    );
    // The surface's margin and the rows' own inset, so the names stand over their columns.
    let inner = rect.shrink2(egui::vec2(2.0, 0.0));
    let columns = mode.columns();
    let rects: Vec<egui::Rect> = column_rects(inner, mode.lead(), &state.shares).collect();
    let total = (inner.right() - 7.0 - (inner.left() + mode.lead() + 4.0)).max(1.0);
    for (index, ((column, _), cell)) in columns.iter().zip(&rects).enumerate() {
        let sorted = state.sort.filter(|(by, _)| by == column);
        let id = ui.scope_id().with(("plugin header", column.title()));
        let click = ui.interact(cell.expand2(egui::vec2(4.0, 0.0)), id, egui::Sense::click());
        ui.ctx().accesskit_node_builder(click.id, |node| {
            node.set_role(egui::Role::Button);
            node.set_label(format!("Sort by {}", column.title()));
        });
        let color = if sorted.is_some() || click.hovered() {
            tokens.text
        } else {
            tokens.text_weak
        };
        let text = ui.painter().with_clip_rect(*cell).text(
            egui::pos2(cell.left(), cell.center().y),
            egui::Align2::LEFT_CENTER,
            column.title(),
            egui::FontId::proportional(11.0),
            color,
        );
        // The sorted column's arrow: up from A, down from Z.
        if let Some((_, down)) = sorted {
            let x = text.right() + 7.0;
            let y = text.center().y;
            let (tip, base) = if down { (3.0, -2.0) } else { (-3.0, 2.0) };
            ui.painter()
                .with_clip_rect(*cell)
                .add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(x - 3.5, y + base),
                        egui::pos2(x + 3.5, y + base),
                        egui::pos2(x, y + tip),
                    ],
                    color,
                    egui::Stroke::NONE,
                ));
        }
        if click.clicked() {
            state.sort = match sorted {
                None => Some((*column, false)),
                Some((_, false)) => Some((*column, true)),
                Some((_, true)) => None,
            };
        }
        let _ = click.on_hover_text("Sort by this column; again: the other way, then by category");
        // The edge after this column (not after the last) drags.
        if index + 1 < columns.len() {
            let edge = egui::Rect::from_center_size(
                egui::pos2(cell.right() + 4.0, rect.center().y),
                egui::vec2(8.0, row_height),
            );
            let drag = ui
                .interact(edge, id.with("edge"), egui::Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if drag.hovered() || drag.dragged() {
                ui.painter().line_segment(
                    [
                        egui::pos2(edge.center().x, rect.top() + 3.0),
                        egui::pos2(edge.center().x, rect.bottom() - 3.0),
                    ],
                    egui::Stroke::new(1.0, tokens.line),
                );
            }
            if drag.dragged() {
                let delta = drag.drag_delta().x / total;
                resize(&mut state.shares, index, delta);
            }
        }
    }
}

/// Moves the edge after column `index` by `delta` (a share of the width): it grows and its
/// right neighbour shrinks, neither below [`MIN_SHARE`].
fn resize(shares: &mut [f32], index: usize, delta: f32) {
    let (Some(&left), Some(&right)) = (shares.get(index), shares.get(index.saturating_add(1)))
    else {
        return;
    };
    let delta = delta.clamp(MIN_SHARE - left, right - MIN_SHARE);
    if let Some(share) = shares.get_mut(index) {
        *share = left + delta;
    }
    if let Some(share) = shares.get_mut(index.saturating_add(1)) {
        *share = right - delta;
    }
}

/// Where each column's text goes in a row `rect`, after `lead` (the eye).
fn column_rects(
    rect: egui::Rect,
    lead: f32,
    shares: &[f32],
) -> impl Iterator<Item = egui::Rect> + '_ {
    let left = rect.left() + lead + 4.0;
    let width = (rect.right() - 7.0 - left).max(0.0);
    let mut x = left;
    shares.iter().copied().map(move |share| {
        let column = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2((x + width * share - 8.0).max(x), rect.bottom()),
        );
        x += width * share;
        column
    })
}

/// One plugin's row: in the Found plugins window the eye to hide it from the chooser (or
/// show it again), then its columns, clipped each to its own; hovered, the row lights up and
/// names the plugin's id and file; right-clicked, it offers to copy them. A hidden plugin's
/// row is drawn weaker. In a chooser the row is a button.
#[allow(clippy::too_many_arguments)]
fn plugin_row(
    ui: &mut egui::Ui,
    listed: &Listed,
    hidden: &[String],
    mode: TableMode,
    shares: &[f32],
    out: &mut TableOutput,
    row_height: f32,
    tokens: &style::Tokens,
) {
    let key = listed.key();
    let is_hidden = hidden.iter().any(|hidden| hidden == &key);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_height),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
    }
    if mode == TableMode::Manage {
        let eye_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 4.0 + EYE_WIDTH / 2.0, rect.center().y),
            egui::vec2(EYE_WIDTH - 4.0, row_height - 2.0),
        );
        let (label, tip) = if is_hidden {
            (
                format!("Show {}", listed.name),
                "Hidden from the plugin chooser: click to show it there again",
            )
        } else {
            (
                format!("Hide {}", listed.name),
                "Hide it from the plugin chooser (a block already holding it keeps playing)",
            )
        };
        let icon = if is_hidden {
            icons::Icon::EyeOff
        } else {
            icons::Icon::Eye
        };
        let eye = ui.put(eye_rect, |ui: &mut egui::Ui| {
            icons::button(ui, icon, &label, tip)
        });
        if eye.clicked() {
            out.toggle = Some((key.clone(), !is_hidden));
        }
    } else if response.clicked() {
        out.chosen = Some(listed.clone());
    }
    let ink = if is_hidden {
        tokens.text_weak
    } else {
        tokens.text
    };
    for ((column, _), cell) in mode
        .columns()
        .iter()
        .zip(column_rects(rect, mode.lead(), shares))
    {
        let (size, color) = match column {
            Column::Name => (12.0, ink),
            _ => (11.5, tokens.text_weak),
        };
        ui.painter().with_clip_rect(cell).text(
            egui::pos2(cell.left(), cell.center().y),
            egui::Align2::LEFT_CENTER,
            column.text(listed),
            egui::FontId::proportional(size),
            color,
        );
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        match mode {
            TableMode::Manage => node.set_role(egui::Role::Row),
            TableMode::Choose { .. } => node.set_role(egui::Role::Button),
        }
        node.set_label(format!(
            "{}, {}, {}",
            listed.name,
            text_or_dash(&listed.vendor),
            kind_of(listed)
        ));
    });
    // A soft line under the row, as in the side panels' tables.
    let line = rect.bottom() - 0.5;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 7.0, line),
            egui::pos2(rect.right() - 7.0, line),
        ],
        egui::Stroke::new(1.0, tokens.line.gamma_multiply(0.55)),
    );
    let response = response.on_hover_text(format!("{}\n{}", listed.id, listed.library.display()));
    response.context_menu(|ui| {
        if ui
            .button("Copy location")
            .on_hover_text(listed.library.display().to_string())
            .clicked()
        {
            super::copy_text(ui.ctx(), listed.library.display().to_string());
            ui.close();
        }
        if ui
            .button("Copy id")
            .on_hover_text(listed.id.clone())
            .clicked()
        {
            super::copy_text(ui.ctx(), listed.id.clone());
            ui.close();
        }
    });
}

/// `text`, or a dash when the plugin leaves it empty.
fn text_or_dash(text: &str) -> &str {
    if text.trim().is_empty() { "—" } else { text }
}

/// What a plugin offers: an instrument, an effect, or something else.
fn kind_of(listed: &Listed) -> &'static str {
    if listed.is_instrument() {
        "Instrument"
    } else if listed.is_effect() {
        "Effect"
    } else {
        "Other"
    }
}

/// Where the plugin is, shortened to the library's file or bundle name.
fn where_of(listed: &Listed) -> String {
    listed.library.file_name().map_or_else(
        || listed.library.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, features: &[&str]) -> Listed {
        Listed {
            library: PathBuf::from(format!("/plugins/{name}.clap")),
            format: crate::plugins::PluginFormat::Clap,
            id: format!("org.example.{}", name.to_lowercase().replace(' ', "-")),
            name: name.to_owned(),
            vendor: "Example".to_owned(),
            version: "1.0".to_owned(),
            features: features.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    #[test]
    fn plugins_are_grouped_by_their_clap_features() {
        let words = |features: &[&str]| -> Vec<String> {
            features.iter().map(|f| (*f).to_owned()).collect()
        };
        assert_eq!(
            category(&words(&["audio-effect", "reverb", "stereo"])),
            "Reverb"
        );
        assert_eq!(
            category(&words(&["instrument", "synthesizer"])),
            "Instruments"
        );
        assert_eq!(
            category(&words(&["audio-effect", "distortion"])),
            "Amps and distortion"
        );
        assert_eq!(
            category(&words(&["audio-effect", "equalizer"])),
            "EQ and filters"
        );
        assert_eq!(
            category(&words(&["audio-effect", "compressor"])),
            "Dynamics"
        );
        assert_eq!(
            category(&words(&["audio-effect", "stereo"])),
            "Other effects"
        );
        assert_eq!(category(&words(&["note-effect"])), "Other");
        // The categories' order is the table's.
        assert!(category_rank("Instruments") < category_rank("Reverb"));
        assert!(category_rank("Other effects") < category_rank("Other"));
    }

    #[test]
    fn the_found_plugins_table_matches_its_snapshot() {
        let _gpu = crate::test_support::lock_gpu();
        let installed = Installed {
            plugins: vec![
                listed("Hall Reverb", &["audio-effect", "reverb", "stereo"]),
                listed("Room Reverb", &["audio-effect", "reverb"]),
                listed("Tape Echo", &["audio-effect", "delay"]),
                listed("Bus Compressor", &["audio-effect", "compressor"]),
                listed("Keys", &["instrument", "synthesizer"]),
                listed("Stereo Tool", &["audio-effect"]),
            ],
            problems: Vec::new(),
            blocked: Vec::new(),
            crashed: Vec::new(),
        };
        let hidden = vec![
            installed
                .plugins
                .get(1)
                .map(Listed::key)
                .unwrap_or_default(),
        ];
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(760.0, 330.0))
            .wgpu()
            .build_ui_state(
                move |ui, toggled: &mut Option<(String, bool)>| {
                    style::install(ui.ctx());
                    let out = plugin_table(ui, &installed, &hidden, "", TableMode::Manage);
                    if out.toggle.is_some() {
                        *toggled = out.toggle;
                    }
                },
                None,
            );
        harness.run();
        harness.snapshot("plugin_list_table");
        // The groups in their order, under headers that fold.
        use egui_kittest::kittest::Queryable as _;
        for group in [
            "Instruments",
            "Reverb",
            "Delay",
            "Dynamics",
            "Other effects",
        ] {
            harness.get_by_label(&format!("Group: {group}"));
        }
        harness.get_by_label("Hide Tape Echo").click();
        harness.run();
        assert_eq!(
            harness.state().as_ref().map(|(_, hide)| *hide),
            Some(true),
            "the eye hides the plugin"
        );
        harness.get_by_label("Group: Reverb").click();
        harness.run();
        assert!(
            harness.query_by_label("Hide Hall Reverb").is_none(),
            "folded"
        );
    }

    #[test]
    fn a_clicked_column_sorts_the_rows_both_ways_then_the_groups_return() {
        let plugins = [
            listed("Tape Echo", &["audio-effect", "delay"]),
            listed("Hall Reverb", &["audio-effect", "reverb"]),
            listed("Amp", &["audio-effect", "distortion"]),
        ];
        let names = |sort| -> Vec<String> {
            ordered(plugins.iter(), sort)
                .into_iter()
                .map(|(_, listed)| listed.name.clone())
                .collect()
        };
        // Grouped: amps, reverb, delay (the categories' order).
        assert_eq!(names(None), ["Amp", "Hall Reverb", "Tape Echo"]);
        assert_eq!(
            names(Some((Column::Name, true))),
            ["Tape Echo", "Hall Reverb", "Amp"]
        );
        assert_eq!(
            names(Some((Column::Kind, false))),
            ["Amp", "Hall Reverb", "Tape Echo"],
            "equal texts fall back to the name"
        );
    }

    #[test]
    fn the_filter_needs_every_word_in_any_column() {
        let echo = listed("Tape Echo", &["audio-effect", "delay"]);
        assert!(filter_matches("", &echo));
        assert!(filter_matches("tape EXAMPLE", &echo));
        assert!(filter_matches("delay clap", &echo));
        assert!(!filter_matches("tape reverb", &echo));
    }

    #[test]
    fn a_dragged_edge_moves_width_between_two_columns_only() {
        let mut shares = vec![0.3, 0.3, 0.4];
        resize(&mut shares, 0, 0.1);
        assert!((shares[0] - 0.4).abs() < 1e-6 && (shares[1] - 0.2).abs() < 1e-6);
        assert!((shares[2] - 0.4).abs() < 1e-6);
        // Never below the narrowest share.
        resize(&mut shares, 0, 1.0);
        assert!((shares[1] - MIN_SHARE).abs() < 1e-6);
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        // The last column has no edge after it.
        resize(&mut shares, 2, 0.2);
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_chooser_lists_its_kind_not_hidden_and_a_click_chooses() {
        use egui_kittest::kittest::Queryable as _;
        let _gpu = crate::test_support::lock_gpu();
        let installed = Installed {
            plugins: vec![
                listed("Hall Reverb", &["audio-effect", "reverb"]),
                listed("Keys", &["instrument", "synthesizer"]),
                listed("Strings", &["instrument", "synthesizer"]),
            ],
            ..Installed::default()
        };
        let hidden = vec![
            installed
                .plugins
                .get(2)
                .map(Listed::key)
                .unwrap_or_default(),
        ];
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(520.0, 300.0))
            .wgpu()
            .build_ui_state(
                move |ui, chosen: &mut Option<String>| {
                    style::install(ui.ctx());
                    let out = plugin_table(
                        ui,
                        &installed,
                        &hidden,
                        "",
                        TableMode::Choose { instruments: true },
                    );
                    if let Some(listed) = out.chosen {
                        *chosen = Some(listed.name);
                    }
                },
                None,
            );
        harness.run();
        harness.snapshot("plugin_chooser_table");
        assert!(harness.query_by_label_contains("Hall Reverb").is_none());
        assert!(
            harness.query_by_label_contains("Strings").is_none(),
            "hidden"
        );
        harness.get_by_label("Keys, Example, Instrument").click();
        harness.run();
        assert_eq!(harness.state().as_deref(), Some("Keys"));
        // A header sorts: the arrow shows on it.
        harness.get_by_label("Sort by Name").click();
        harness.run();
        assert!(
            harness.query_by_label("Group: Instruments").is_none(),
            "no groups while sorted"
        );
        harness.get_by_label("Sort by Name").click();
        harness.run();
        harness.snapshot("plugin_chooser_sorted");
    }

    #[test]
    fn a_blocked_library_says_why_and_can_be_allowed_again() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let library = PathBuf::from("/plugins/Crashy.clap");
        let installed = Installed {
            blocked: vec![library.clone()],
            ..Installed::default()
        };
        let hidden: Vec<String> = Vec::new();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(760.0, 330.0))
            .wgpu()
            .build_ui_state(
                move |ui, chosen: &mut Option<PathBuf>| {
                    style::install(ui.ctx());
                    let out = plugin_table(ui, &installed, &hidden, "", TableMode::Manage);
                    if out.unblock.is_some() {
                        *chosen = out.unblock;
                    }
                },
                None,
            );
        harness.run();
        harness.get_by_label("Blocked after crashing while scanning");
        harness.get_by_label("Allow").click();
        harness.run();
        assert_eq!(
            harness.state().clone(),
            Some(library),
            "Allow asks for the library to be opened again"
        );
    }
}
