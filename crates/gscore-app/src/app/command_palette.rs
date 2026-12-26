//! Search the keymap's action catalogue and run a choice through normal dispatch.

use egui::{Key, Modifiers};
use gscore_edit::{ACTIONS, Action, ActionId};
use gscore_model::Dynamic;

use super::command_values::{self, Offer};
use super::edit_palette::{PaletteSnapshot, palette_position};
use super::{GuitarScoreApp, edit_effects, editing, style};

#[derive(Debug, Default)]
pub(super) struct Palette {
    query: String,
    selected: usize,
    shown: bool,
    /// The commands chosen that ask for a value, each with what stood in the field before
    /// (the last one asks now).
    steps: Vec<(String, String)>,
}

impl Palette {
    /// Lets the command that `line` starts ask for its value.
    fn ask(&mut self, line: String) {
        let before = std::mem::take(&mut self.query);
        self.steps.push((line, before));
        self.selected = 0;
        self.shown = false;
    }

    /// Goes back to where the last command was chosen.
    fn back(&mut self) {
        if let Some((_, before)) = self.steps.pop() {
            self.query = before;
            self.selected = 0;
            self.shown = false;
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Action(ActionId),
    Dynamic(Dynamic),
    /// A command with its value, as typed ("bend 1/4"): it runs at the cursor.
    Line(String),
    /// A command that still needs a value: choosing it asks for that.
    Start(String),
    /// A line to read: what is wrong with the value typed so far, or what a command takes.
    Problem,
}

struct Row {
    choice: Choice,
    label: String,
    keys: String,
    rank: u8,
}

impl Row {
    fn offered(offer: Offer, rank: u8) -> Self {
        let (choice, label, keys) = match offer {
            Offer::Ready {
                line,
                label,
                detail,
            } => (Choice::Line(line), label, detail),
            Offer::Start {
                text,
                label,
                example,
            } => (Choice::Start(text), label, example),
            Offer::Problem(problem) => (Choice::Problem, problem, String::new()),
        };
        Row {
            choice,
            label,
            keys,
            rank,
        }
    }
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

/// Puts the text cursor of the search field behind its `text`.
fn cursor_to_end(ctx: &egui::Context, field: egui::Id, text: &str) {
    let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let end = egui::text::CCursor::new(text.chars().count());
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(end)));
    state.store(ctx, field);
}

impl GuitarScoreApp {
    fn choices(&self, query: &str, snapshot: Option<&PaletteSnapshot>) -> Vec<Row> {
        let tab = self.tabs.get(self.active);
        let typed = query;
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
        if let (Some(tab), Some(snapshot)) = (tab, snapshot) {
            let place = command_values::Place {
                song: tab.document.song(),
                snapshot,
                selection: palette_position(&self.playback, tab).1,
            };
            let recent = self
                .recent_commands
                .iter()
                .filter_map(|choice| match choice {
                    Choice::Line(line) if query.is_empty() => Some(line.as_str()),
                    _ => None,
                });
            for (offer, rank) in recent
                .filter_map(|line| Some((command_values::ready(line, &place)?, 1)))
                .chain(command_values::offers(typed, &place))
            {
                rows.push(Row::offered(offer, rank));
            }
        }
        // By name, but values and what a command takes keep their own order, below.
        rows.sort_by(|a, b| {
            let key = |row: &Row| match row.choice {
                Choice::Line(_) | Choice::Problem => (row.rank, true, String::new()),
                _ => (row.rank, false, row.label.clone()),
            };
            key(a).cmp(&key(b))
        });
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

    /// What the chosen command `line` asks for, with the rows for what is `typed`.
    fn ask_for_value(
        &self,
        line: &str,
        typed: &str,
        snapshot: &PaletteSnapshot,
    ) -> Option<(String, String, Vec<Row>)> {
        let tab = self.tabs.get(self.active)?;
        let place = command_values::Place {
            song: tab.document.song(),
            snapshot,
            selection: palette_position(&self.playback, tab).1,
        };
        let step = command_values::step(line, typed, &place);
        let rows = step
            .offers
            .into_iter()
            .map(|offer| Row::offered(offer, 0))
            .collect();
        Some((step.title, step.ask, rows))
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
        // Backspace in the empty field goes back to the list of commands.
        if palette.query.is_empty()
            && !palette.steps.is_empty()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Backspace))
        {
            palette.back();
            cursor_to_end(ctx, field, &palette.query);
        }
        let mut chosen = None;
        let mut close = cancel;
        let modal = egui::Modal::new(egui::Id::unique("command-palette"))
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 32.0).clamp(180.0, 510.0));
                let step = palette.steps.last().and_then(|(line, _)| {
                    self.ask_for_value(line, &palette.query, snapshot.as_ref()?)
                });
                let title = step.as_ref().map_or("Command palette", |step| &step.0);
                close |= style::window_title_bar(ui, title, &mut None);
                egui::Frame::new().inner_margin(12).show(ui, |ui| {
                    ctx.memory_mut(|m| m.request_focus(field));
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut palette.query)
                            .id(field)
                            .char_limit(1000)
                            .desired_width(f32::INFINITY)
                            .hint_text(if step.is_some() {
                                "Type a value or choose one (Backspace goes back)"
                            } else {
                                "Search, or type a command: bar 12, bend 1/4, repeat 10"
                            }),
                    );
                    if search.changed() {
                        palette.selected = 0;
                    }
                    let asked = palette.steps.last().and_then(|(line, _)| {
                        self.ask_for_value(line, &palette.query, snapshot.as_ref()?)
                    });
                    let (ask, rows) = match asked {
                        Some((_, ask, rows)) => (Some(ask), rows),
                        None => (None, self.choices(&palette.query, snapshot.as_ref())),
                    };
                    let last = rows
                        .iter()
                        .filter(|row| row.choice != Choice::Problem)
                        .count()
                        .saturating_sub(1);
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
                        if enter && row.choice != Choice::Problem {
                            chosen = Some(row.choice.clone());
                        } else if complete {
                            match &row.choice {
                                Choice::Action(id) => {
                                    palette.query = id.label().trim_end_matches('…').to_owned();
                                }
                                Choice::Dynamic(value) => {
                                    palette.query = format!("dynamic {}", value.id());
                                }
                                Choice::Line(line) => {
                                    let asked = palette.steps.last();
                                    let own = asked
                                        .and_then(|(start, _)| line.strip_prefix(start.as_str()))
                                        .unwrap_or(line);
                                    palette.query = own.to_owned();
                                }
                                Choice::Start(_) => chosen = Some(row.choice.clone()),
                                Choice::Problem => {}
                            }
                            cursor_to_end(ctx, field, &palette.query);
                            palette.selected = 0;
                            ctx.request_repaint();
                        }
                    }
                    ui.add_space(6.0);
                    if let Some(ask) = &ask {
                        ui.weak(ask);
                        ui.add_space(4.0);
                    }
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 140.0).clamp(60.0, 310.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if rows.is_empty() && ask.is_none() {
                                ui.weak("No matching commands here");
                            }
                            for (index, row) in rows.iter().enumerate() {
                                let selected = index == palette.selected;
                                if row.choice == Choice::Problem {
                                    ui.weak(&row.label);
                                    continue;
                                }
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
                                    chosen = Some(row.choice.clone());
                                }
                            }
                        });
                    palette.shown = true;
                });
            });
        // A command that needs a value asks for it next.
        if let Some(Choice::Start(line)) = &chosen {
            palette.ask(line.clone());
            cursor_to_end(ctx, field, "");
            ctx.request_repaint();
            chosen = None;
        }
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
            self.recent_commands.insert(0, chosen.clone());
            self.recent_commands.truncate(8);
            match chosen {
                Choice::Action(id) => self.perform_action(Action::Plain(id), ctx),
                Choice::Dynamic(value) => {
                    if let Some(snapshot) = snapshot {
                        self.apply_commands(snapshot.dynamics.commands(value));
                    }
                }
                Choice::Line(line) => {
                    if let Some(snapshot) = snapshot {
                        self.run_command_line(&line, &snapshot);
                    }
                }
                Choice::Start(_) | Choice::Problem => {}
            }
        }
    }
}
