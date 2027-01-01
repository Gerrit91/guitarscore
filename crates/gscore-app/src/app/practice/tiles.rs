//! The drawer's touch-sized pieces: a tile (an icon, filled while it is on, a value in a
//! badge on its corner), the drawer button's chevron, the way back from a tile's page,
//! and the count-in's length as a row of choices.

use egui::{Align2, Color32, FontFamily, FontId, Pos2, Rect, Sense, Stroke, vec2};

use gscore_play::CountInLength;

use super::TARGET;
use crate::app::icons::{self, Icon};
use crate::app::style;

/// The round corners of the tiles and the player's buttons.
pub(super) const ROUND: f32 = 14.0;
/// Room above a row of tiles for the badges that stick out of their corners.
pub(super) const BADGE_ROOM: f32 = 8.0;

/// One tile's look: switched on (filled with its colour, the icon in `ink`), and the
/// value in its badge.
#[derive(Default)]
pub(super) struct Tile {
    pub(super) on: Option<(Color32, Color32)>,
    pub(super) badge: Option<String>,
}

impl Tile {
    /// A switch: filled with the accent while `on`.
    pub(super) fn switch(ui: &egui::Ui, on: bool) -> Tile {
        let tokens = style::tokens(ui);
        Tile {
            on: on.then_some((tokens.accent, tokens.on_accent)),
            badge: None,
        }
    }

    /// The same tile with `badge` on its corner.
    pub(super) fn badge(self, badge: Option<String>) -> Tile {
        Tile { badge, ..self }
    }
}

/// One tile: its icon in the middle, filled while it is on, and its badge on the top
/// right corner. `tip` is its tooltip: the label, with the action's keys from the keymap
/// when it has some.
pub(super) fn tile_button(
    ui: &mut egui::Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    tip: &str,
    look: &Tile,
) -> egui::Response {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("practice_tile", label)),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, look.on.is_some(), label)
    });
    let response = response.on_hover_text(tip);
    let tokens = style::tokens(ui);
    let ink = ui.style().interact(&response).fg_stroke.color;
    let (fill, ink) = match look.on {
        Some((fill, ink)) => (fill, ink),
        None if response.is_pointer_button_down_on() => (tokens.control_active, ink),
        None if response.hovered() => (tokens.control_hover, ink),
        None => (tokens.control, ink),
    };
    ui.painter().rect_filled(rect, ROUND, fill);
    let icon_rect = Rect::from_center_size(rect.center(), vec2(22.0, 22.0));
    icons::paint(ui.painter(), icon_rect, ink, icon);
    if let Some(badge) = &look.badge {
        let font = FontId::new(11.0, FontFamily::Name(crate::fonts::BOLD.into()));
        let text = ui
            .painter()
            .layout_no_wrap(badge.clone(), font, tokens.on_accent);
        let size = vec2((text.size().x + 10.0).max(18.0), 18.0);
        let pill = Rect::from_min_size(
            Pos2::new(rect.right() - size.x + 4.0, rect.top() - BADGE_ROOM),
            size,
        );
        ui.painter().rect_filled(pill, size.y / 2.0, tokens.accent);
        ui.painter()
            .galley(pill.center() - text.size() / 2.0, text, tokens.on_accent);
    }
    response
}

/// One choice of [`segments`]: its sign, if it has one, and word, its name for screen readers,
/// its tooltip, whether it is chosen and, when it cannot be, why.
pub(in crate::app) struct Segment {
    pub(in crate::app) icon: Option<Icon>,
    pub(in crate::app) label: &'static str,
    pub(in crate::app) name: &'static str,
    pub(in crate::app) tip: &'static str,
    pub(in crate::app) on: bool,
    pub(in crate::app) why_not: Option<&'static str>,
}

impl Segment {
    pub(in crate::app) fn new(label: &'static str, on: bool) -> Self {
        Segment {
            icon: None,
            label,
            name: label,
            tip: "",
            on,
            why_not: None,
        }
    }
}

/// [`segments`] as a row of its own, across the page.
pub(in crate::app) fn segment_row(ui: &mut egui::Ui, choices: &[Segment]) -> Option<usize> {
    let size = vec2(ui.available_width(), TARGET);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    segments(ui, rect, choices)
}

/// Choices side by side in one tile, the chosen one filled (what is heard). Returns the one
/// tapped.
pub(super) fn segments(ui: &mut egui::Ui, rect: Rect, choices: &[Segment]) -> Option<usize> {
    /// Between the tile's edge and a choice's filling.
    const INSET: f32 = 4.0;
    const SIGN: f32 = 16.0;
    let tokens = style::tokens(ui);
    ui.painter().rect_filled(rect, ROUND, tokens.control);
    let inner = rect.shrink(INSET);
    let width = inner.width() / choices.len().max(1) as f32;
    let mut tapped = None;
    for (at, choice) in choices.iter().enumerate() {
        let left = inner.left() + width * at as f32;
        let part = Rect::from_min_size(Pos2::new(left, inner.top()), vec2(width, inner.height()));
        let id = ui.scope_id().with(("practice_segment", choice.name));
        let enabled = choice.why_not.is_none();
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(part, id, sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, choice.on, choice.name)
        });
        let response = match choice.why_not {
            Some(why) => response.on_hover_text(why),
            None if choice.tip.is_empty() => response,
            None => response.on_hover_text(choice.tip),
        };
        let fill = if choice.on {
            Some(tokens.accent)
        } else if response.is_pointer_button_down_on() {
            Some(tokens.control_active)
        } else if enabled && response.hovered() {
            Some(tokens.control_hover)
        } else {
            None
        };
        if let Some(fill) = fill {
            ui.painter().rect_filled(part, ROUND - INSET, fill);
        }
        let ink = match (choice.on, enabled) {
            (true, _) => tokens.on_accent,
            (false, true) => tokens.text,
            (false, false) => tokens.text_weak.gamma_multiply(0.6),
        };
        let font = FontId::proportional(14.0);
        let text = ui
            .painter()
            .layout_no_wrap(choice.label.to_owned(), font, ink);
        let sign_room = choice.icon.map_or(0.0, |_| SIGN + 7.0);
        let used = sign_room + text.size().x;
        let start = part.center().x - used / 2.0;
        let sign = Rect::from_center_size(
            Pos2::new(start + SIGN / 2.0, part.center().y),
            vec2(SIGN, SIGN),
        );
        if let Some(icon) = choice.icon {
            icons::paint(ui.painter(), sign, ink, icon);
        }
        let corner = Pos2::new(start + sign_room, part.center().y - text.size().y / 2.0);
        ui.painter().galley(corner, text, ink);
        if response.clicked() {
            tapped = Some(at);
        }
    }
    tapped
}

/// The drawer's button in `rect`, at the end of the player's row: a chevron pointing up
/// while the drawer is shut (a tap or a swipe up opens it) and down while it is open (a
/// tap or a swipe down shuts it). Returns whether the drawer
/// should be open now.
pub(super) fn handle(ui: &mut egui::Ui, rect: Rect, open: bool) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with("practice_handle"),
        Sense::click_and_drag(),
    );
    let label = if open {
        "Fewer controls"
    } else {
        "More controls"
    };
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
    let response = response.on_hover_text(label);
    let mut now = open;
    if response.clicked() {
        now = !open;
    } else if response.dragged() {
        let moved = response.drag_delta().y;
        if moved < -2.0 {
            now = true;
        } else if moved > 2.0 {
            now = false;
        }
    }
    let visuals = ui.style().interact(&response);
    ui.painter().rect_filled(rect, ROUND, visuals.weak_bg_fill);
    let color = visuals.fg_stroke.color;
    let (half, rise) = (8.0, if open { 4.0 } else { -4.0 });
    let centre = rect.center();
    ui.painter().add(egui::Shape::line(
        vec![
            centre + vec2(-half, -rise),
            centre + vec2(0.0, rise),
            centre + vec2(half, -rise),
        ],
        Stroke::new(2.5, color),
    ));
    now
}

/// The way back from a tile's page to the tiles, in `rect`: a chevron pointing left.
pub(super) fn back_button(ui: &mut egui::Ui, rect: Rect) -> egui::Response {
    let response = ui.interact(rect, ui.scope_id().with("practice_back"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Back"));
    let response = response.on_hover_text("Back");
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 8.0, visuals.weak_bg_fill);
    }
    let centre = rect.center();
    ui.painter().add(egui::Shape::line(
        vec![
            centre + vec2(3.0, -8.0),
            centre + vec2(-4.0, 0.0),
            centre + vec2(3.0, 8.0),
        ],
        Stroke::new(2.5, visuals.fg_stroke.color),
    ));
    response
}

/// A count-in's length in short: "½", "1", "2", ...
pub(super) fn count_in_sign(length: CountInLength) -> String {
    match length {
        CountInLength::Half => "½".to_owned(),
        CountInLength::Bars(bars) => bars.to_string(),
    }
}

/// The count-in's length, half a bar to four bars, as a row of choices; returns the one
/// tapped. `no_half` says why half a bar cannot be chosen, if so.
pub(super) fn count_in_row(
    ui: &mut egui::Ui,
    length: CountInLength,
    no_half: Option<&str>,
) -> Option<CountInLength> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), TARGET), Sense::hover());
    let tokens = style::tokens(ui);
    let text = if ui.is_enabled() {
        tokens.text
    } else {
        tokens.text_weak
    };
    ui.painter().text(
        Pos2::new(row.left(), row.center().y),
        Align2::LEFT_CENTER,
        "Bars",
        FontId::proportional(14.0),
        text,
    );
    let mut chosen = None;
    for (from_right, choice) in CountInLength::all().rev().enumerate() {
        let from_right = from_right as f32;
        let why_not = no_half.filter(|_| choice == CountInLength::Half);
        let enabled = why_not.is_none();
        let rect = Rect::from_min_size(
            Pos2::new(row.right() - (from_right + 1.0) * TARGET, row.top()),
            vec2(TARGET, TARGET),
        );
        let response = ui.interact(
            rect,
            ui.scope_id()
                .with(("practice_count_in", count_in_sign(choice))),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                enabled,
                choice == length,
                match choice {
                    CountInLength::Half => "Half a bar of count-in".to_owned(),
                    CountInLength::Bars(bars) => format!("{bars} bars of count-in"),
                },
            )
        });
        let response = match why_not {
            Some(why_not) => response.on_hover_text(why_not),
            None => response,
        };
        let (fill, ink) = if !enabled {
            (tokens.control, tokens.text_weak.gamma_multiply(0.6))
        } else if choice == length {
            (tokens.accent, tokens.on_accent)
        } else {
            (ui.style().interact(&response).weak_bg_fill, text)
        };
        ui.painter().rect_filled(rect.shrink(2.0), 6.0, fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            count_in_sign(choice),
            FontId::proportional(15.0),
            ink,
        );
        if response.clicked() {
            chosen = Some(choice);
        }
    }
    chosen
}
