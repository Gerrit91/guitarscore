//! The window listing every plugin found on this computer (M24): its maker, version,
//! format, where it is and its id. A plugin can be hidden from the plugin chooser here
//! (the eye); "Rescan folders" looks again. The Sound chain window's Plugin view and
//! Settings › Audio I/O open it.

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
                style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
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
                            plugin_table(ui, installed, &hidden, &mut toggle);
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
    }
}

/// The found plugins as a table: an eye, name, maker, version, kind and where it is.
fn plugin_table(
    ui: &mut egui::Ui,
    installed: &Installed,
    hidden: &[String],
    toggle: &mut Option<(String, bool)>,
) {
    if installed.plugins.is_empty() {
        ui.label(RichText::new("No plugins were found in these folders.").weak());
    } else {
        egui::ScrollArea::vertical()
            .id_salt("plugin list table")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("plugin_list_grid")
                    .num_columns(6)
                    .striped(true)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        for heading in ["", "Name", "Maker", "Version", "Kind", "Where"] {
                            ui.label(RichText::new(heading).strong());
                        }
                        ui.end_row();
                        for listed in &installed.plugins {
                            let key = listed.key();
                            let is_hidden = hidden.iter().any(|hidden| hidden == &key);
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
                            if icons::button(ui, icon, &label, tip).clicked() {
                                *toggle = Some((key, !is_hidden));
                            }
                            ui.label(RichText::new(&listed.name).strong())
                                .on_hover_text(&listed.id);
                            ui.label(text_or_dash(&listed.vendor));
                            ui.label(text_or_dash(&listed.version));
                            ui.label(kind_of(listed));
                            ui.add(
                                egui::Label::new(RichText::new(where_of(listed)).small().weak())
                                    .truncate(),
                            )
                            .on_hover_text(listed.library.display().to_string());
                            ui.end_row();
                        }
                    });
            });
    }
    if !installed.problems.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Could not open").strong());
        for problem in &installed.problems {
            ui.label(RichText::new(problem).small().weak());
        }
    }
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
