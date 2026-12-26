//! Search the keymap's action catalogue and run a choice through normal dispatch.

use egui::{Key, Modifiers};
use gscore_edit::{ACTIONS, Action, ActionId};
use gscore_model::Dynamic;

use super::edit_palette::{PaletteSnapshot, palette_position};
use super::{GuitarScoreApp, edit_effects, editing, style};

#[derive(Debug, Default)]
pub(super) struct Palette {
    query: String,
    selected: usize,
    shown: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Action(ActionId),
    Dynamic(Dynamic),
}

struct Row {
    choice: Choice,
    label: String,
    keys: String,
    rank: u8,
}

fn normalize(text: &str) -> String {
    let text = text.trim().to_lowercase();
    if text.contains('+') || text.chars().count() == 1 {
        return text;
    }
    text.replace(['_', '-'], " ")
}

/// Exact names and marks win over prefixes, then words anywhere in the row.
fn rank(query: &str, label: &str, id: &str, keys: &str) -> Option<u8> {
    let label = normalize(label.trim_end_matches('…'));
    let id = normalize(id);
    let keys = keys.to_lowercase();
    if query.is_empty()
        || query == "?"
        || label == query
        || id == query
        || keys.split(", ").any(|key| key == query)
    {
        return Some(0);
    }
    if label.starts_with(query) || id.starts_with(query) {
        return Some(1);
    }
    let text = format!("{label} {id} {keys}");
    query
        .split_whitespace()
        .all(|word| text.contains(word))
        .then_some(2)
}

impl GuitarScoreApp {
    fn choices(&self, query: &str, snapshot: Option<&PaletteSnapshot>) -> Vec<Row> {
        let tab = self.tabs.get(self.active);
        let query = normalize(query);
        let mut rows = Vec::new();
        for info in ACTIONS {
            let id = info.action;
            if id == ActionId::CommandPalette || id.has_fixed_keys() {
                continue;
            }
            let available = match tab {
                None => id != ActionId::CloseTab && editing::needs_no_song(Action::Plain(id)),
                Some(tab) if tab.is_diff() || tab.is_merge() => {
                    editing::comparison_action(id, tab.is_merge())
                }
                Some(tab) => {
                    let editor = tab.document.editor();
                    match id {
                        ActionId::PreviousChange | ActionId::NextChange => false,
                        ActionId::Undo => editor.can_undo(),
                        ActionId::Redo => editor.can_redo(),
                        _ if id.step_entry_only() => editor.step_entry(),
                        _ => true,
                    }
                }
            };
            if !available {
                continue;
            }
            if let Some(snapshot) = snapshot
                && let Some(item) = edit_effects::fx_item(id)
                && if item.fx.on_note() {
                    snapshot.note_targets.is_empty()
                } else {
                    snapshot.beats.is_empty()
                }
            {
                continue;
            }
            let keys = self.keymap.keys_text(id);
            if let Some(rank) = rank(&query, info.label, info.id, &keys) {
                let mut label = info.label.to_owned();
                if snapshot.and_then(|s| edit_effects::action_is_on(id, s)) == Some(true) {
                    label.push_str("  (on)");
                }
                rows.push(Row {
                    choice: Choice::Action(id),
                    label,
                    keys,
                    rank,
                });
            }
        }
        if snapshot.is_some_and(|s| s.dynamics.available()) {
            for value in Dynamic::ALL {
                let label = format!("Dynamic {} ({})", value.id(), value.name());
                if let Some(rank) = rank(&query, &label, value.id(), "") {
                    rows.push(Row {
                        choice: Choice::Dynamic(value),
                        label,
                        keys: String::new(),
                        rank,
                    });
                }
            }
        }
        rows.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| a.label.cmp(&b.label)));
        // Only promote actions that are still available. '?' always browses A–Z.
        if query.is_empty() && !self.recent_commands.is_empty() {
            rows.sort_by_key(|row| {
                self.recent_commands
                    .iter()
                    .position(|choice| *choice == row.choice)
                    .unwrap_or(usize::MAX)
            });
        }
        rows
    }

    pub(super) fn show_command_palette(&mut self, ctx: &egui::Context) {
        let Some(mut palette) = self.command_palette.take() else {
            return;
        };
        // A close request or a file dialog can arrive while searching.
        if self.dialog.is_some() || self.tasks.dialog_open() {
            return;
        }
        let snapshot = self
            .tabs
            .get(self.active)
            .filter(|tab| !tab.is_diff() && !tab.is_merge())
            .map(|tab| {
                let (cursor, selection) = palette_position(&self.playback, tab);
                PaletteSnapshot::of(tab.document.song(), cursor, selection)
            });
        let field = egui::Id::unique("command-search");
        let (up, down, complete, enter, cancel) = ctx.input_mut(|input| {
            let mut take = |key| input.consume_key(Modifiers::NONE, key);
            (
                take(Key::ArrowUp),
                take(Key::ArrowDown),
                take(Key::Tab),
                take(Key::Enter),
                take(Key::Escape),
            )
        });
        let mut chosen = None;
        let mut close = cancel;
        let modal = egui::Modal::new(egui::Id::unique("command-palette"))
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 32.0).clamp(180.0, 510.0));
                close |= style::window_title_bar(ui, "Command palette", &mut None);
                egui::Frame::new().inner_margin(12).show(ui, |ui| {
                    ctx.memory_mut(|m| m.request_focus(field));
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut palette.query)
                            .id(field)
                            .char_limit(100)
                            .desired_width(f32::INFINITY)
                            .hint_text("Search actions or shortcuts, or type ? for all"),
                    );
                    if search.changed() {
                        palette.selected = 0;
                    }
                    let rows = self.choices(&palette.query, snapshot.as_ref());
                    let last = rows.len().saturating_sub(1);
                    palette.selected = palette.selected.min(last);
                    if down {
                        palette.selected = if palette.selected == last {
                            0
                        } else {
                            palette.selected.saturating_add(1)
                        };
                    } else if up {
                        palette.selected = palette.selected.checked_sub(1).unwrap_or(last);
                    }
                    if let Some(row) = rows.get(palette.selected) {
                        if enter {
                            chosen = Some(row.choice);
                        } else if complete {
                            palette.query = match row.choice {
                                Choice::Action(id) => id.label().trim_end_matches('…').to_owned(),
                                Choice::Dynamic(value) => format!("dynamic {}", value.id()),
                            };
                            palette.selected = 0;
                            ctx.request_repaint();
                        }
                    }
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 140.0).clamp(60.0, 310.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if rows.is_empty() {
                                ui.weak("No matching commands here");
                            }
                            for (index, row) in rows.iter().enumerate() {
                                let selected = index == palette.selected;
                                let response = ui.add(
                                    egui::Button::new(&row.label)
                                        .shortcut_text(&row.keys)
                                        .selected(selected)
                                        .frame_when_inactive(selected)
                                        .min_size(egui::vec2(ui.available_width(), 26.0))
                                        .truncate(),
                                );
                                if selected
                                    && (!palette.shown
                                        || up
                                        || down
                                        || search.changed()
                                        || complete)
                                {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    chosen = Some(row.choice);
                                }
                            }
                        });
                    palette.shown = true;
                });
            });
        close |= modal.should_close();
        if close || chosen.is_some() {
            ctx.memory_mut(|m| m.surrender_focus(field));
            ctx.request_repaint();
        } else {
            self.command_palette = Some(palette);
            return;
        }
        if !close && let Some(chosen) = chosen {
            self.recent_commands.retain(|entry| *entry != chosen);
            self.recent_commands.insert(0, chosen);
            self.recent_commands.truncate(8);
            match chosen {
                Choice::Action(id) => self.perform_action(Action::Plain(id), ctx),
                Choice::Dynamic(value) => {
                    if let Some(snapshot) = snapshot {
                        self.apply_commands(snapshot.dynamics.commands(value));
                    }
                }
            }
        }
    }
}
