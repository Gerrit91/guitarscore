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
                            plugin_table(ui, installed, &hidden, &mut toggle, &mut unblock);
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

/// The table's columns after the eye: name, maker, version, kind, where; each a share of
/// the row's width.
const COLUMNS: [(&str, f32); 6] = [
    ("Name", 0.27),
    ("Maker", 0.20),
    ("Version", 0.10),
    ("Format", 0.09),
    ("Kind", 0.11),
    ("Where", 0.23),
];

/// The room the eye takes at a row's left.
const EYE_WIDTH: f32 = 26.0;

/// The found plugins as a table in the side panels' style (one dark surface, soft lines
/// between the rows), grouped by category under headers that fold: an eye, then name,
/// maker, version, kind and where it is.
fn plugin_table(
    ui: &mut egui::Ui,
    installed: &Installed,
    hidden: &[String],
    toggle: &mut Option<(String, bool)>,
    unblock: &mut Option<PathBuf>,
) {
    if installed.plugins.is_empty() {
        ui.label(RichText::new("No plugins were found in these folders.").weak());
    } else {
        let mut sorted: Vec<(&'static str, &Listed)> = installed
            .plugins
            .iter()
            .map(|listed| (category(&listed.features), listed))
            .collect();
        sorted.sort_by(|(a, first), (b, second)| {
            category_rank(a)
                .cmp(&category_rank(b))
                .then_with(|| first.name.to_lowercase().cmp(&second.name.to_lowercase()))
        });
        let tokens = style::tokens(ui);
        let row_height = super::table::row_height(ui);
        // The folded groups, kept with the window's id while the app runs.
        let closed_id = egui::Id::unique("gscore-plugin-list-closed");
        let mut closed: std::collections::BTreeSet<&'static str> =
            ui.data(|data| data.get_temp(closed_id)).unwrap_or_default();
        header_row(ui, row_height, tokens);
        let visible = (LIST_HEIGHT / row_height).floor().max(1.0) as usize;
        super::table::surface(ui, "plugin list table", visible, |ui| {
            let width = ui.available_width();
            let mut index = 0;
            while let Some((group, _)) = sorted.get(index) {
                let group = *group;
                let open = !closed.contains(group);
                if super::tone_picker::group_header(ui, group, open, width, row_height, tokens) {
                    if open {
                        closed.insert(group);
                    } else {
                        closed.remove(group);
                    }
                }
                let end = sorted
                    .iter()
                    .skip(index)
                    .position(|(other, _)| *other != group)
                    .map_or(sorted.len(), |offset| index.saturating_add(offset));
                if open {
                    for (_, listed) in sorted.get(index..end).unwrap_or_default() {
                        plugin_row(ui, listed, hidden, toggle, row_height, tokens);
                    }
                }
                index = end.max(index.saturating_add(1));
            }
        });
        ui.data_mut(|data| data.insert_temp(closed_id, closed));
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
                    *unblock = Some(library.clone());
                }
            });
        }
    }
}

/// The columns' names above the table, in the weak color.
fn header_row(ui: &mut egui::Ui, row_height: f32, tokens: &style::Tokens) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_height),
        egui::Sense::hover(),
    );
    // The surface's margin and the rows' own inset, so the names stand over their columns.
    let inner = rect.shrink2(egui::vec2(2.0, 0.0));
    for (name, rect) in COLUMNS
        .iter()
        .map(|(name, _)| *name)
        .zip(column_rects(inner))
    {
        ui.painter().text(
            egui::pos2(rect.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(11.0),
            tokens.text_weak,
        );
    }
}

/// Where each column's text goes in a row `rect`, after the eye.
fn column_rects(rect: egui::Rect) -> impl Iterator<Item = egui::Rect> {
    let left = rect.left() + EYE_WIDTH + 4.0;
    let width = (rect.right() - 7.0 - left).max(0.0);
    let mut x = left;
    COLUMNS.iter().map(move |(_, share)| {
        let column = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(x + width * share - 8.0, rect.bottom()),
        );
        x += width * share;
        column
    })
}

/// One plugin's row: the eye to hide it from the chooser (or show it again), then its
/// columns, clipped each to its own; hovered, the row lights up and names the plugin's id
/// and file. A hidden plugin's row is drawn weaker.
fn plugin_row(
    ui: &mut egui::Ui,
    listed: &Listed,
    hidden: &[String],
    toggle: &mut Option<(String, bool)>,
    row_height: f32,
    tokens: &style::Tokens,
) {
    let key = listed.key();
    let is_hidden = hidden.iter().any(|hidden| hidden == &key);
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_height),
        egui::Sense::hover(),
    );
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
    }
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
        *toggle = Some((key, !is_hidden));
    }
    let ink = if is_hidden {
        tokens.text_weak
    } else {
        tokens.text
    };
    let texts = [
        listed.name.clone(),
        text_or_dash(&listed.vendor).to_owned(),
        text_or_dash(&listed.version).to_owned(),
        listed.format.label().to_owned(),
        kind_of(listed).to_owned(),
        where_of(listed),
    ];
    for (index, (text, column)) in texts.iter().zip(column_rects(rect)).enumerate() {
        let (size, color) = match index {
            0 => (12.0, ink),
            _ => (11.5, tokens.text_weak),
        };
        ui.painter().with_clip_rect(column).text(
            egui::pos2(column.left(), column.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(size),
            color,
        );
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::Row);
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
    response.on_hover_text(format!("{}\n{}", listed.id, listed.library.display()));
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
            format: gscore_plugin::Format::Clap,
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
                    let mut toggle = None;
                    let mut unblock = None;
                    plugin_table(ui, &installed, &hidden, &mut toggle, &mut unblock);
                    if toggle.is_some() {
                        *toggled = toggle;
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
                    let mut toggle = None;
                    let mut unblock = None;
                    plugin_table(ui, &installed, &hidden, &mut toggle, &mut unblock);
                    if unblock.is_some() {
                        *chosen = unblock;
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
