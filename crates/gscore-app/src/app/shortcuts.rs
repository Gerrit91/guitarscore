//! The shortcut editor: a window with one row per action, its keys and buttons to change
//! or restore them. Clicking Change listens for the next key combination; a conflict asks
//! whether the other action's shortcut should be replaced. Shortcuts live in the app
//! settings (`shortcuts` in `config.toml`).

use egui::Margin;
use gscore_edit::{ACTIONS, ActionId, Chord, ChordKey, Mods};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;
use crate::keys::KeyReader;

/// The shortcut window's default size.
const SHORTCUT_SIZE: egui::Vec2 = egui::vec2(700.0, 580.0);

/// The room between the table's columns.
const COLUMN_GAP: f32 = 14.0;

/// The room the last column keeps for a row's Change, Add key and Revert buttons.
const BUTTONS_WIDTH: f32 = 180.0;

/// The widths of the table's three columns (command, keys, buttons) for a table `full`
/// wide: the buttons keep their room at the right and the text columns share the rest, so
/// the table always fills the window, however wide it is dragged.
fn column_widths(full: f32) -> [f32; 3] {
    let text = (full - BUTTONS_WIDTH - 2.0 * COLUMN_GAP).max(0.0);
    let keys = (text * 0.4).floor();
    let buttons = (full - text - 2.0 * COLUMN_GAP).max(0.0);
    [text - keys, keys, buttons]
}

/// The action the next key combination is for.
#[derive(Debug, Clone, Copy)]
struct Capture {
    action: ActionId,
    /// Whether it joins the keys the action has, instead of replacing them.
    add: bool,
}

impl Capture {
    fn bind(self, keymap: &mut gscore_edit::Keymap, combo: Chord) -> Result<(), String> {
        if self.add {
            keymap.add_key(self.action, combo)
        } else {
            keymap.bind(self.action, combo)
        }
    }
}

/// A captured shortcut waiting for the user to allow replacing another action's binding.
#[derive(Debug, Clone, Copy)]
struct PendingShortcut {
    capture: Capture,
    combo: Chord,
    other: ActionId,
}

/// The open shortcut editor.
#[derive(Debug, Default)]
pub(super) struct ShortcutPanel {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The table's filter text.
    filter: String,
    /// The row whose next key combination is being captured.
    capturing: Option<Capture>,
    /// A captured key that another action already uses.
    conflict: Option<PendingShortcut>,
    /// Why the last typed shortcut was not accepted.
    error: Option<String>,
    /// Turns key events into chords on the user's keyboard layout.
    reader: KeyReader,
}

impl GuitarScoreApp {
    /// Opens (or focuses) the shortcut editor.
    pub(super) fn open_shortcuts(&mut self) {
        self.shortcuts.get_or_insert_with(ShortcutPanel::default);
    }

    /// The shortcut editor, if it is open.
    pub(super) fn show_shortcuts(&mut self, ctx: &egui::Context) {
        let Some(mut panel) = self.shortcuts.take() else {
            return;
        };
        if panel.pos.is_none() {
            panel.pos = Some(style::centered_window_pos(ctx, SHORTCUT_SIZE));
        }
        let pos = panel
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, SHORTCUT_SIZE));
        let mut close = false;
        let mut changed = false;
        let mut reset = false;
        let mut revert = None;
        let mut replace = false;
        egui::Window::new("Shortcuts")
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_size(SHORTCUT_SIZE)
            .min_size([500.0, 340.0])
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "Shortcuts", &mut panel.pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Filter");
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut panel.filter)
                                    .hint_text("command or key")
                                    .desired_width(200.0),
                            );
                            ui.ctx().accesskit_node_builder(response.id, |node| {
                                node.set_label("Filter shortcuts");
                            });
                            if ui.button("Reset all shortcuts").clicked() {
                                reset = true;
                            }
                        });
                        if let Some(Capture { action, add }) = panel.capturing {
                            let which = if add { "another" } else { "the new" };
                            ui.label(
                                egui::RichText::new(format!(
                                    "Press {which} shortcut for “{}” (Escape cancels)…",
                                    action.label()
                                ))
                                .strong(),
                            );
                        }
                        if let Some(conflict) = panel.conflict {
                            ui.horizontal(|ui| {
                                ui.colored_label(
                                    egui::Color32::from_rgb(0xF2, 0x55, 0x4D),
                                    format!(
                                        "“{combo}” is already used by “{other}”.",
                                        combo = self.keymap.label(&conflict.combo),
                                        other = conflict.other.label()
                                    ),
                                );
                                if ui.button("Replace it").clicked() {
                                    replace = true;
                                }
                                if ui.button("Cancel").clicked() {
                                    panel.conflict = None;
                                }
                            });
                        }
                        if let Some(error) = &panel.error {
                            ui.colored_label(egui::Color32::from_rgb(0xF2, 0x55, 0x4D), error);
                        }
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(440.0)
                            .show(ui, |ui| {
                                let widths = column_widths(ui.available_width());
                                egui::Grid::new("shortcut_table")
                                    .num_columns(3)
                                    .spacing([COLUMN_GAP, 4.0])
                                    .striped(true)
                                    .show(ui, |ui| {
                                        // The header's cells set the columns' widths, so
                                        // the table (and its stripes) spans the window.
                                        for (title, width) in
                                            ["Command", "Shortcut", ""].into_iter().zip(widths)
                                        {
                                            ui.horizontal(|ui| {
                                                ui.set_min_width(width);
                                                ui.strong(title);
                                            });
                                        }
                                        ui.end_row();
                                        let filter = panel.filter.to_lowercase();
                                        for info in ACTIONS {
                                            let action = info.action;
                                            let key_text = self.keymap.keys_text(action);
                                            let haystack =
                                                format!("{} {} {}", info.label, info.id, key_text)
                                                    .to_lowercase();
                                            if !filter.is_empty() && !haystack.contains(&filter) {
                                                continue;
                                            }
                                            ui.label(info.label).on_hover_text(info.id);
                                            let capturing = panel
                                                .capturing
                                                .filter(|capture| capture.action == action);
                                            let keys = self.keymap.keys_for(action);
                                            let keys = keys.iter();
                                            let keys = keys.map(|key| self.keymap.label(key));
                                            show_keys(
                                                ui,
                                                action,
                                                &keys.collect::<Vec<_>>(),
                                                capturing,
                                                widths[1],
                                            );
                                            ui.horizontal(|ui| {
                                                if capturing.is_some() {
                                                    if ui.button("Cancel").clicked() {
                                                        panel.capturing = None;
                                                    }
                                                } else if !action.has_fixed_keys() {
                                                    let change = ui
                                                        .button("Change")
                                                        .on_hover_text(
                                                            "Replace its keys with a new one",
                                                        )
                                                        .clicked();
                                                    let add = !key_text.is_empty()
                                                        && ui
                                                            .button("Add key")
                                                            .on_hover_text(
                                                                "Another key besides the ones \
                                                                 it has",
                                                            )
                                                            .clicked();
                                                    if change || add {
                                                        panel.capturing =
                                                            Some(Capture { action, add });
                                                        panel.conflict = None;
                                                        panel.error = None;
                                                    }
                                                }
                                                if self.keymap.is_changed(action)
                                                    && icons::button(
                                                        ui,
                                                        Icon::Revert,
                                                        "Revert shortcut",
                                                        "Restore the built-in shortcut",
                                                    )
                                                    .clicked()
                                                {
                                                    revert = Some(action);
                                                }
                                            });
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
            });
        if reset {
            self.keymap.reset_all();
            panel.capturing = None;
            panel.conflict = None;
            changed = true;
        }
        if let Some(action) = revert {
            self.keymap.revert_action(action);
            panel.capturing = None;
            panel.conflict = None;
            changed = true;
        }
        if replace && let Some(conflict) = panel.conflict.take() {
            match conflict.capture.bind(&mut self.keymap, conflict.combo) {
                Ok(()) => {
                    panel.error = None;
                    changed = true;
                }
                Err(error) => panel.error = Some(error),
            }
        }
        let was_capturing = panel.capturing.is_some();
        if !was_capturing && !close && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if let Some(capture) = panel.capturing {
            let (events, shift) = ctx.input(|input| (input.events.clone(), input.modifiers.shift));
            for index in 0..events.len() {
                let Some(combo) = panel
                    .reader
                    .press(&events, index, shift)
                    .and_then(|press| panel.reader.chord(&press))
                else {
                    continue;
                };
                if combo == Chord::new(Mods::NONE, ChordKey::Escape) {
                    panel.capturing = None;
                    break;
                }
                let other = self.keymap.conflict(capture.action, &combo);
                if let Some(other) = other {
                    panel.conflict = Some(PendingShortcut {
                        capture,
                        combo,
                        other,
                    });
                    panel.capturing = None;
                } else {
                    match capture.bind(&mut self.keymap, combo) {
                        Ok(()) => {
                            panel.capturing = None;
                            panel.error = None;
                            changed = true;
                        }
                        Err(error) => {
                            panel.capturing = None;
                            panel.error = Some(error);
                        }
                    }
                }
                break;
            }
        }
        if changed {
            self.save_settings();
        }
        if close {
            self.shortcuts = None;
            return;
        }
        self.shortcuts = Some(panel);
    }
}

/// A row's keys, each in its box, and what it waits for.
fn show_keys(
    ui: &mut egui::Ui,
    action: ActionId,
    keys: &[String],
    capturing: Option<Capture>,
    width: f32,
) {
    let mut caps: Vec<&str> = Vec::new();
    let mut note = "";
    if let Some((keys, when)) = fixed_keys(action) {
        caps.push(keys);
        note = when;
    } else {
        // A new key takes the place of the others, or joins them.
        if capturing.is_none_or(|capture| capture.add) {
            caps.extend(keys.iter().map(String::as_str));
        }
        if capturing.is_some() {
            note = "Press a key…";
        } else if keys.is_empty() {
            note = "—";
        }
    }
    let gap = egui::vec2(5.0, 4.0);
    let mut sizes: Vec<egui::Vec2> = caps
        .iter()
        .map(|cap| style::key_cap_size(ui, cap))
        .collect();
    let note = (!note.is_empty()).then(|| egui::RichText::new(note).weak());
    if let Some(note) = &note {
        let text = egui::WidgetText::from(note.clone());
        let text = text.into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        sizes.push(text.size());
    }
    // One block for the table, which centers it in a row of its height: a wrapping layout
    // would run into the next row.
    let (places, size) = flow(&sizes, width, gap);
    let (block, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    for (index, place) in places.into_iter().enumerate() {
        let rect = place.translate(block.min.to_vec2());
        let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        match (caps.get(index), &note) {
            (Some(cap), _) => style::key_cap(&mut cell, cap),
            (None, Some(note)) => {
                cell.add(egui::Label::new(note.clone()).extend());
            }
            (None, None) => {}
        }
    }
}

/// Where things of `sizes` go one after the other in lines of `width`, each centered in its
/// line, and the size of it all.
fn flow(sizes: &[egui::Vec2], width: f32, gap: egui::Vec2) -> (Vec<egui::Rect>, egui::Vec2) {
    let mut lines: Vec<(egui::Vec2, Vec<egui::Vec2>)> = Vec::new();
    for size in sizes {
        match lines.last_mut() {
            Some((line, things)) if line.x + gap.x + size.x <= width => {
                line.x += gap.x + size.x;
                line.y = line.y.max(size.y);
                things.push(*size);
            }
            _ => lines.push((*size, vec![*size])),
        }
    }
    let mut places = Vec::with_capacity(sizes.len());
    let mut all = egui::Vec2::ZERO;
    for (index, (line, things)) in lines.into_iter().enumerate() {
        if index > 0 {
            all.y += gap.y;
        }
        let mut left = 0.0;
        for size in things {
            let at = egui::pos2(left, all.y + (line.y - size.y) / 2.0);
            places.push(egui::Rect::from_min_size(at, size));
            left += size.x + gap.x;
        }
        all = egui::vec2(all.x.max(line.x), all.y + line.y);
    }
    (places, all)
}

/// How the shortcut table shows the keys of an action whose keys are its parameter, and
/// when they work.
fn fixed_keys(action: ActionId) -> Option<(&'static str, &'static str)> {
    Some(match action {
        ActionId::EnterFret => ("0–9", ""),
        ActionId::EnterChordFret => ("Alt+0–9", "step entry"),
        ActionId::StepNote => ("A–G", "step entry"),
        ActionId::StepChordNote => ("Shift+A–G", "step entry"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_wrap_into_lines_below_each_other() {
        let size = egui::vec2(40.0, 20.0);
        let (places, all) = flow(&[size; 3], 100.0, egui::vec2(5.0, 4.0));
        let corners: Vec<(f32, f32)> = places.iter().map(|at| (at.left(), at.top())).collect();
        assert_eq!(corners, [(0.0, 0.0), (45.0, 0.0), (0.0, 24.0)]);
        assert_eq!(all, egui::vec2(85.0, 44.0));
        // Wider than the column: a line of its own, not an empty one before it.
        assert_eq!(flow(&[size], 10.0, egui::Vec2::ZERO).1, size);
    }

    #[test]
    fn the_columns_fill_the_table() {
        for full in [300.0_f32, 500.0, 700.0, 1400.0] {
            let [command, keys, buttons] = column_widths(full);
            assert!((command + keys + buttons + 2.0 * COLUMN_GAP - full).abs() < 0.01);
            assert!(command >= keys);
            assert!((buttons - BUTTONS_WIDTH).abs() < 0.01);
        }
        // Narrower than the buttons and gaps: nothing negative.
        assert!(column_widths(50.0).iter().all(|width| *width >= 0.0));
    }
}
