//! The tab strip: one tab per open song, with a dot marking unsaved changes and a close
//! icon inside the tab. Clicking a tab switches to it; clicking its close icon asks before
//! closing a tab with unsaved changes. A "+" after the last tab, or a double click on the
//! empty part of the strip, opens a new empty workspace (open a song, the recent files or a
//! dropped file) without closing the open tabs.
//!
//! A right click on a tab offers Save, Save As and Close; a right click on the empty strip
//! offers New song and Open. Tabs can be dragged into another order.

use egui::{FontId, Rect, Sense, Stroke, pos2, vec2};
use gscore_edit::{ActionId, Keymap, Request};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;

/// Height of a tab (the strip adds a little padding around them).
const TAB_HEIGHT: f32 = 26.0;
/// Horizontal padding inside a tab, on each side.
const TAB_PADDING: f32 = 10.0;
/// Space between the title and the close icon.
const TITLE_GAP: f32 = 8.0;
/// The close icon's clickable square, inside the tab.
const CLOSE_SIZE: f32 = 18.0;
/// The unsaved-changes dot, and the gap after it.
const DOT: f32 = 6.0;
const DOT_GAP: f32 = 6.0;
/// Tab corner rounding.
const RADIUS: f32 = 4.0;

/// The tab being dragged, between frames.
fn drag_id() -> egui::Id {
    egui::Id::unique("gscore_tab_drag")
}

/// The insertion slot the dragged tab would go to, between frames.
fn drop_id() -> egui::Id {
    egui::Id::unique("gscore_tab_drop")
}

/// A tab's context menu entry.
#[derive(Debug, Clone, Copy)]
enum TabMenu {
    Save,
    SaveAs,
    SaveAll,
    Close,
    CloseOthers,
    CloseRight,
    CloseAll,
}

/// What clicking one tab did this frame.
struct TabOutcome {
    switch: bool,
    close: bool,
    rect: Rect,
    menu: Option<TabMenu>,
}

/// The empty strip's context menu entry.
#[derive(Debug, Clone, Copy)]
enum EmptyMenu {
    NewSong,
    Open,
    SaveAll,
    CloseAll,
}

impl GuitarScoreApp {
    /// The strip of open tabs, shown below the toolbar between the side panels.
    pub(super) fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut switch_to = None;
        let mut close = None;
        let mut new_workspace = false;
        let mut menu = None;
        let mut empty_menu = None;
        let mut rects: Vec<(usize, Rect)> = Vec::new();
        let has_tabs = !self.tabs.is_empty();
        let any_dirty = self.tabs.iter().any(|tab| tab.document.is_dirty());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (index, tab) in self.tabs.iter().enumerate() {
                let title = tab.document.display_title();
                let path = tab.document.path().display().to_string();
                let outcome = tab_widget(
                    ui,
                    index,
                    &title,
                    tab.document.is_dirty(),
                    &path,
                    index == self.active,
                    self.tabs.len(),
                    &self.keymap,
                );
                rects.push((index, outcome.rect));
                if let Some(entry) = outcome.menu {
                    menu = Some((index, entry));
                }
                if outcome.close {
                    close = Some(index);
                } else if outcome.switch {
                    switch_to = Some(index);
                }
            }
            if plus_button(ui) {
                new_workspace = true;
            }
            // The rest of the strip, where there are no tabs: a double click starts a new
            // empty workspace too, and a right click offers New song and Open.
            let width = ui.available_width();
            if width > 1.0 {
                let (_, empty) =
                    ui.allocate_exact_size(vec2(width, TAB_HEIGHT), Sense::click());
                empty.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Group,
                        true,
                        "Empty tab strip: double-click for a new empty workspace",
                    )
                });
                if empty.double_clicked() {
                    new_workspace = true;
                }
                empty.clone().context_menu(|ui| {
                    let key = |action| super::toolbar::menu_shortcut(&self.keymap, action);
                    if ui
                        .add(
                            egui::Button::new("New song…")
                                .shortcut_text(key(ActionId::NewSong)),
                        )
                        .clicked()
                    {
                        empty_menu = Some(EmptyMenu::NewSong);
                        ui.close();
                    }
                    if ui
                        .add(
                            egui::Button::new("Open…")
                                .shortcut_text(key(ActionId::OpenFile)),
                        )
                        .clicked()
                    {
                        empty_menu = Some(EmptyMenu::Open);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            any_dirty,
                            egui::Button::new("Save All")
                                .shortcut_text(key(ActionId::SaveAll)),
                        )
                        .clicked()
                    {
                        empty_menu = Some(EmptyMenu::SaveAll);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            has_tabs,
                            egui::Button::new("Close All")
                                .shortcut_text(key(ActionId::CloseAll)),
                        )
                        .clicked()
                    {
                        empty_menu = Some(EmptyMenu::CloseAll);
                        ui.close();
                    }
                });
                empty.on_hover_text(
                    "Double-click here to open a new empty workspace (a song, a recent file or a dropped file)",
                );
            }
            // The drag's target this frame, and the marker where it would land.
            if let Some(from) = ui.ctx().data(|data| data.get_temp::<usize>(drag_id())) {
                if ui.input(|input| input.pointer.any_down()) {
                    if let Some(pos) = ui.input(|input| input.pointer.interact_pos()) {
                        let slot = insertion_slot(&rects, pos.x);
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(drop_id(), slot));
                        if let Some((_, first)) = rects.first() {
                            let x = slot_x(&rects, slot);
                            ui.painter().line_segment(
                                [pos2(x, first.top()), pos2(x, first.bottom())],
                                Stroke::new(2.0, style::tokens(ui).accent),
                            );
                        }
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        ui.ctx().request_repaint();
                    }
                } else {
                    let slot = ui.ctx().data(|data| data.get_temp::<usize>(drop_id()));
                    ui.ctx().data_mut(|data| {
                        data.remove_temp::<usize>(drag_id());
                        data.remove_temp::<usize>(drop_id());
                    });
                    if let Some(slot) = slot {
                        // The slot is where the tab's left edge would go; when it moves
                        // right, removing it first shifts the slot back by one.
                        let to = if from < slot {
                            slot.saturating_sub(1)
                        } else {
                            slot
                        };
                        if to != from {
                            self.move_tab(from, to);
                        }
                    }
                }
            }
        });
        if let Some(index) = switch_to {
            self.switch_tab(index);
        }
        if let Some(index) = close {
            self.close_tab(index);
        }
        if let Some((index, entry)) = menu {
            let id = self.tabs.get(index).map(|tab| tab.id);
            match entry {
                TabMenu::Save => {
                    self.switch_tab(index);
                    self.request(Request::Save, ui.ctx());
                }
                TabMenu::SaveAs => {
                    self.switch_tab(index);
                    self.save_as_active(ui.ctx());
                }
                TabMenu::SaveAll => self.save_all(ui.ctx()),
                TabMenu::Close => self.close_tab(index),
                TabMenu::CloseOthers => {
                    if let Some(id) = id {
                        self.close_others(id, ui.ctx());
                    }
                }
                TabMenu::CloseRight => {
                    if let Some(id) = id {
                        self.close_right(id, ui.ctx());
                    }
                }
                TabMenu::CloseAll => self.close_all(ui.ctx()),
            }
        }
        if new_workspace {
            self.new_empty_workspace();
        }
        match empty_menu {
            Some(EmptyMenu::NewSong) => self.new_song(ui.ctx()),
            Some(EmptyMenu::Open) => self.ask_open(ui.ctx()),
            Some(EmptyMenu::SaveAll) => self.save_all(ui.ctx()),
            Some(EmptyMenu::CloseAll) => self.close_all(ui.ctx()),
            None => {}
        }
    }

    /// Shows the empty workspace - open a song, the recent files, or drop a file - without
    /// closing any tab: no tab is active until one is clicked again.
    pub(super) fn new_empty_workspace(&mut self) {
        self.active = self.tabs.len();
        self.playback.song_changed();
        self.status = None;
    }

    /// Makes `index` the active tab. Playback follows the active tab: the previous song
    /// stops, and the new one's synthesizer starts loading.
    pub(super) fn switch_tab(&mut self, index: usize) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        self.active = index;
        self.playback.song_changed();
        self.playback.preload_synth();
        self.status = None;
    }

    /// Moves the tab at `from` to `to` (both indices after the move's removal), keeping the
    /// active tab active.
    pub(super) fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || from == to {
            return;
        }
        let active = self.tabs.get(self.active).map(|tab| tab.id);
        let tab = self.tabs.remove(from);
        let to = to.min(self.tabs.len());
        self.tabs.insert(to, tab);
        if let Some(id) = active
            && let Some(index) = self.tabs.iter().position(|tab| tab.id == id)
        {
            self.active = index;
        }
        self.status = None;
    }
}

/// The slot at `x` where a dragged tab's left edge would go, between 0 and the tab count.
fn insertion_slot(rects: &[(usize, Rect)], x: f32) -> usize {
    rects
        .iter()
        .position(|(_, rect)| x < rect.center().x)
        .unwrap_or(rects.len())
}

/// The x of the insertion marker at `slot`.
fn slot_x(rects: &[(usize, Rect)], slot: usize) -> f32 {
    rects.get(slot).map_or_else(
        || rects.last().map_or(0.0, |(_, rect)| rect.right()),
        |(_, rect)| rect.left(),
    )
}

/// One tab: its title, an unsaved-changes dot before it, and a close icon inside on the
/// right. Returns what clicking it asked for and where it was drawn.
#[allow(clippy::too_many_arguments)]
fn tab_widget(
    ui: &mut egui::Ui,
    index: usize,
    title: &str,
    dirty: bool,
    path: &str,
    selected: bool,
    tab_count: usize,
    keymap: &Keymap,
) -> TabOutcome {
    let tokens = style::tokens(ui);
    let galley =
        ui.painter()
            .layout_no_wrap(title.to_owned(), FontId::proportional(12.5), tokens.text);
    let dot_room = if dirty { DOT + DOT_GAP } else { 0.0 };
    let width = TAB_PADDING * 2.0 + dot_room + galley.size().x + TITLE_GAP + CLOSE_SIZE;
    let (rect, response) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), Sense::click_and_drag());
    let response = response.on_hover_text(path);

    // The tab's background: raised when selected or hovered, flat otherwise.
    let background = if selected {
        tokens.control
    } else if response.hovered() {
        tokens.control_hover
    } else {
        tokens.panel
    };
    ui.painter().rect_filled(rect, RADIUS, background);

    // The unsaved-changes dot, then the title.
    let mut x = rect.left() + TAB_PADDING;
    if dirty {
        let center = pos2(x + DOT / 2.0, rect.center().y);
        ui.painter().circle_filled(center, DOT / 2.0, tokens.accent);
        x += DOT + DOT_GAP;
    }
    let ink = if selected {
        tokens.text
    } else {
        tokens.text_weak
    };
    ui.painter().galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );

    // The close icon, inside the tab on the right: its own clickable square.
    let close_center = pos2(
        rect.right() - TAB_PADDING - CLOSE_SIZE / 2.0,
        rect.center().y,
    );
    let close_rect = Rect::from_center_size(close_center, vec2(CLOSE_SIZE, CLOSE_SIZE));
    let close_response = ui
        .interact(
            close_rect,
            ui.scope_id().with(("tab_close", index)),
            Sense::click(),
        )
        .on_hover_text("Close tab");
    let close_hover = close_response.hovered();
    if close_hover {
        // The same red background as the window's close button, not a circle.
        ui.painter().rect_filled(close_rect, 3.0, style::CLOSE_RED);
    }
    let close_ink = if close_hover {
        egui::Color32::WHITE
    } else {
        tokens.text_weak
    };
    icons::paint(
        ui.painter(),
        close_rect.shrink(3.5),
        close_ink,
        Icon::WindowClose,
    );

    // What assistive technology announces, and what tests can find.
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            selected,
            format!("Tab {}: {title}", index.saturating_add(1)),
        )
    });
    close_response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            format!("Close tab {}", index.saturating_add(1)),
        )
    });

    let mut menu = None;
    response.context_menu(|ui| {
        let key = |action| super::toolbar::menu_shortcut(keymap, action);
        if ui
            .add_enabled(
                dirty,
                egui::Button::new("Save").shortcut_text(key(ActionId::Save)),
            )
            .on_hover_text("Save this tab")
            .clicked()
        {
            menu = Some(TabMenu::Save);
            ui.close();
        }
        if ui
            .add(egui::Button::new("Save As…").shortcut_text(key(ActionId::SaveAs)))
            .clicked()
        {
            menu = Some(TabMenu::SaveAs);
            ui.close();
        }
        if ui
            .add(egui::Button::new("Save All").shortcut_text(key(ActionId::SaveAll)))
            .clicked()
        {
            menu = Some(TabMenu::SaveAll);
            ui.close();
        }
        ui.separator();
        if ui
            .add(egui::Button::new("Close").shortcut_text(key(ActionId::CloseTab)))
            .clicked()
        {
            menu = Some(TabMenu::Close);
            ui.close();
        }
        if ui
            .add_enabled(tab_count > 1, egui::Button::new("Close Others"))
            .clicked()
        {
            menu = Some(TabMenu::CloseOthers);
            ui.close();
        }
        if ui
            .add_enabled(
                index.saturating_add(1) < tab_count,
                egui::Button::new("Close to the Right"),
            )
            .clicked()
        {
            menu = Some(TabMenu::CloseRight);
            ui.close();
        }
        if ui
            .add(egui::Button::new("Close All").shortcut_text(key(ActionId::CloseAll)))
            .clicked()
        {
            menu = Some(TabMenu::CloseAll);
            ui.close();
        }
    });
    if response.drag_started() {
        ui.ctx().data_mut(|data| {
            data.insert_temp(drag_id(), index);
            data.remove_temp::<usize>(drop_id());
        });
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        ui.ctx().request_repaint();
    }

    let shut = close_response.clicked();
    let switch = response.clicked() && !shut;
    TabOutcome {
        switch,
        close: shut,
        rect,
        menu,
    }
}

/// A small "+" after the last tab: opens a new empty workspace.
fn plus_button(ui: &mut egui::Ui) -> bool {
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(TAB_HEIGHT, TAB_HEIGHT), Sense::click());
    let response =
        response.on_hover_text("New empty workspace: open a song, a recent file, or drop one here");
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label("New workspace"));
    if response.hovered() {
        ui.painter().rect_filled(rect, RADIUS, tokens.control_hover);
    }
    let ink = if response.hovered() {
        tokens.text
    } else {
        tokens.text_weak
    };
    let plus = Rect::from_center_size(rect.center(), vec2(10.0, 10.0));
    let stroke = Stroke::new(1.6, ink);
    ui.painter()
        .line_segment([plus.left_center(), plus.right_center()], stroke);
    ui.painter()
        .line_segment([plus.center_top(), plus.center_bottom()], stroke);
    response.clicked()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::document::Document;

    use super::*;

    fn app_with_tabs(titles: &[&str]) -> GuitarScoreApp {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        for title in titles {
            let song =
                gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
            app.push_tab(Document::new(
                PathBuf::from(format!("{title}.gp")),
                song,
                gscore_session::FileFormat::Gp,
            ));
        }
        app
    }

    fn titles(app: &GuitarScoreApp) -> Vec<String> {
        app.tabs
            .iter()
            .map(|tab| tab.document.display_title())
            .collect()
    }

    #[test]
    fn tabs_move_and_the_active_tab_stays_active() {
        let mut app = app_with_tabs(&["one", "two", "three"]);
        assert_eq!(app.active, 2);
        // The last tab moves to the front; its id stays active.
        app.move_tab(2, 0);
        assert_eq!(titles(&app), ["three.gp", "one.gp", "two.gp"]);
        assert_eq!(app.active, 0);
        // A tab before the active one moves after it: the active index follows its id.
        app.move_tab(0, 2);
        assert_eq!(titles(&app), ["one.gp", "two.gp", "three.gp"]);
        assert_eq!(app.active, 2);
        // No-op moves, and an index out of range, change nothing.
        app.move_tab(1, 1);
        assert_eq!(titles(&app), ["one.gp", "two.gp", "three.gp"]);
        app.move_tab(9, 0);
        assert_eq!(titles(&app), ["one.gp", "two.gp", "three.gp"]);
    }

    #[test]
    fn close_others_right_and_all_keep_the_expected_tabs() {
        let ctx = egui::Context::default();
        let mut app = app_with_tabs(&["one", "two", "three"]);
        let second = app.tabs[1].id;
        app.close_right(second, &ctx);
        assert_eq!(titles(&app), ["one.gp", "two.gp"]);
        assert_eq!(app.active, 1);

        let first = app.tabs[0].id;
        app.close_others(first, &ctx);
        assert_eq!(titles(&app), ["one.gp"]);
        assert_eq!(app.active, 0);

        app.close_all(&ctx);
        assert!(app.tabs.is_empty());
        assert_eq!(app.active, 0);
    }

    #[test]
    fn tab_drag_slots_are_between_tabs() {
        let rect = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(100.0, 26.0));
        let rects = vec![(0, rect(0.0)), (1, rect(100.0)), (2, rect(200.0))];
        assert_eq!(insertion_slot(&rects, 10.0), 0);
        assert_eq!(insertion_slot(&rects, 60.0), 1);
        assert_eq!(insertion_slot(&rects, 160.0), 2);
        assert_eq!(insertion_slot(&rects, 260.0), 3);
        assert_eq!(slot_x(&rects, 0), 0.0);
        assert_eq!(slot_x(&rects, 2), 200.0);
        assert_eq!(slot_x(&rects, 3), 300.0);
    }
}
