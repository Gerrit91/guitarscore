//! A small table for the side panels: one dark, rounded surface with rows on it, each row
//! a name at the left and optionally a detail at its right, as the track's tone presets and
//! the song's sections show them. Rows highlight under the pointer, the chosen one stays
//! highlighted with an accent bar at its left edge, and a soft line separates every row.

use egui::{Align2, Color32, FontId, Rect, Response, ScrollArea, Sense, Stroke, pos2, vec2};

use super::style;

/// How many rows a table shows at once before it scrolls.
pub(super) const VISIBLE_ROWS: usize = 8;

/// One row of a table.
pub(super) struct Row<'a> {
    /// The row's name, at the left.
    pub label: &'a str,
    /// More text at the right, in the weak color (a section's bars).
    pub detail: Option<&'a str>,
    /// A strip of this color at the row's left (a section's color).
    pub swatch: Option<Color32>,
    /// An instrument's symbol before the name (a track).
    pub symbol: Option<gscore_model::InstrumentSymbol>,
    /// Whether this is the current choice.
    pub selected: bool,
    /// Whether a row can be dragged (the song's sections, which swap when one is dropped
    /// on another).
    pub draggable: bool,
    /// The accessible name, when the text alone does not say what a click does.
    pub accessible: &'a str,
    /// The hover text.
    pub hint: &'a str,
    /// Room kept free at the right (a row's own button, as a saved tone's trash can).
    pub reserve_right: f32,
    /// A checkbox at the row's left, ticked or not (a track a share link carries); a click
    /// on the row is meant to toggle it.
    pub check: Option<bool>,
}

/// The height of a table's rows.
pub(super) fn row_height(ui: &egui::Ui) -> f32 {
    ui.spacing().interact_size.y.max(18.0)
}

/// The table's surface: one dark, rounded box whose rows scroll inside, about `visible` rows
/// tall. `id_salt` keeps its scroll position apart from other tables'. Returns what
/// `add_rows` returns.
pub(super) fn surface<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    visible: usize,
    add_rows: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    surface_with_foot(ui, id_salt, visible, add_rows, |_| {})
}

/// A [`surface`] whose last row, drawn by `add_foot`, stays in sight below the others while
/// they scroll (the one that adds something).
pub(super) fn surface_with_foot<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    visible: usize,
    add_rows: impl FnOnce(&mut egui::Ui) -> R,
    add_foot: impl FnOnce(&mut egui::Ui),
) -> R {
    let height = row_height(ui) * visible.max(1) as f32;
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(3.0)
        .inner_margin(2)
        .show(ui, |ui| {
            let rows = ScrollArea::vertical()
                .id_salt(id_salt)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, add_rows)
                .inner;
            add_foot(ui);
            rows
        })
        .inner
}

/// The strip of a section's or a track's color at the left of the row at `rect`.
pub(super) fn paint_swatch(painter: &egui::Painter, rect: Rect, color: Color32) {
    let size = vec2(3.0, (rect.height() - 6.0).max(1.0));
    let strip = Rect::from_min_size(rect.min + vec2(2.0, 3.0), size);
    painter.rect_filled(strip, 1.0, color);
}

/// One row of the table: its background (when chosen or hovered), an accent bar when it is
/// chosen, its color strip, its name at the left (clipped before the detail) and the detail
/// at the right in the weak color, with a soft line under it. Returns its rect (to scroll it
/// into view) and its response.
pub(super) fn row(ui: &mut egui::Ui, row: &Row<'_>) -> (Rect, Response) {
    let tokens = style::tokens(ui);
    let sense = if row.draggable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), row_height(ui)), sense);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label(row.accessible);
    });
    let fill = if row.selected {
        tokens.accent.gamma_multiply(0.35)
    } else if response.hovered() {
        tokens.control_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 3.0, fill);
    }
    paint_row(ui, ui.painter(), rect, row);
    // An empty hint would show as an empty box.
    if row.hint.is_empty() {
        return (rect, response);
    }
    (rect, response.on_hover_text(row.hint))
}

/// What is on the row at `rect`, over its background: also a row that hangs on the mouse.
pub(super) fn paint_row(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, row: &Row<'_>) {
    let tokens = style::tokens(ui);
    if row.selected {
        painter.rect_filled(
            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            1.0,
            tokens.accent,
        );
    }
    let mut left = rect.left() + 7.0;
    if let Some(color) = row.swatch {
        paint_swatch(painter, rect, color);
        left = rect.left() + 9.0;
    }
    if let Some(ticked) = row.check {
        let side = (rect.height() - 8.0).clamp(10.0, 14.0);
        let boxed = Rect::from_min_size(pos2(left, rect.center().y - side / 2.0), vec2(side, side));
        paint_check(painter, boxed, ticked, tokens);
        left = boxed.right() + 7.0;
    }
    if let Some(symbol) = row.symbol {
        let center = pos2(left + 10.0, rect.center().y);
        let place = Rect::from_center_size(center, vec2(18.0, 18.0));
        super::instrument::paint(painter, place, symbol, tokens.text);
        left = place.right() + 7.0;
    }
    let mut right = rect.right() - 7.0 - row.reserve_right;
    if let Some(detail) = row.detail {
        let font = egui::TextStyle::Small.resolve(ui.style());
        let galley = painter.layout_no_wrap(detail.to_owned(), font, tokens.text_weak);
        let width = galley.rect.width();
        painter.galley(
            pos2(right - width, rect.center().y - galley.rect.height() / 2.0),
            galley,
            tokens.text_weak,
        );
        right = (right - width - 6.0).max(left + 1.0);
    }
    painter
        .with_clip_rect(Rect::from_min_max(
            pos2(left, rect.top()),
            pos2(right, rect.bottom()),
        ))
        .text(
            pos2(left, rect.center().y),
            Align2::LEFT_CENTER,
            row.label,
            FontId::proportional(12.0),
            tokens.text,
        );
    // A soft line under the row, as between the tone presets.
    let line = rect.bottom() - 0.5;
    painter.line_segment(
        [
            pos2(rect.left() + 7.0, line),
            pos2(rect.right() - 7.0, line),
        ],
        Stroke::new(1.0, tokens.line.gamma_multiply(0.55)),
    );
}

/// A small checkbox in `rect`: an accent box with a white tick when ticked, an empty
/// outlined box when not.
pub(super) fn paint_check(
    painter: &egui::Painter,
    rect: Rect,
    ticked: bool,
    tokens: &style::Tokens,
) {
    if ticked {
        painter.rect_filled(rect, 2.5, tokens.accent);
        let tick = Stroke::new(1.8, Color32::WHITE);
        let at = |x: f32, y: f32| {
            pos2(
                rect.left() + rect.width() * x,
                rect.top() + rect.height() * y,
            )
        };
        painter.line_segment([at(0.22, 0.52), at(0.43, 0.72)], tick);
        painter.line_segment([at(0.43, 0.72), at(0.78, 0.3)], tick);
    } else {
        painter.rect_stroke(
            rect,
            2.5,
            Stroke::new(1.2, tokens.text_weak),
            egui::StrokeKind::Inside,
        );
    }
}

/// Text in a cell, with "…" at its end where it is longer than the cell.
pub(super) fn paint_text(ui: &egui::Ui, cell: Rect, text: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(cell.width());
    let galley = ui.painter().layout_job(job);
    let place = Align2::LEFT_CENTER.anchor_size(cell.left_center(), galley.size());
    ui.painter()
        .with_clip_rect(cell.intersect(ui.clip_rect()))
        .galley(place.min, galley, color);
}

/// A cell that is clicked; `name` is for screen readers.
pub(super) fn cell_button(
    ui: &egui::Ui,
    cell: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    text: &str,
    color: Color32,
    name: &str,
) -> Response {
    let click = ui.interact(cell, ui.scope_id().with(id), Sense::click());
    ui.ctx().accesskit_node_builder(click.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label(name);
    });
    let color = if click.hovered() {
        style::tokens(ui).accent
    } else {
        color
    };
    paint_text(ui, cell, text, 12.0, color);
    click
}

/// A cell with a list to choose from, opened with a click. `name` is for screen readers.
pub(super) fn cell_list(
    ui: &egui::Ui,
    cell: Rect,
    text: &str,
    color: Color32,
    name: &str,
    add_entries: impl FnOnce(&mut egui::Ui),
) {
    let click = cell_button(ui, cell, name, text, color, name);
    let width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(12.0), color)
        .size()
        .x;
    // The small arrow of the other lists.
    let left = (cell.left() + width + 6.0).min(cell.right() - 8.0);
    let (top, bottom) = (cell.center().y - 1.5, cell.center().y + 2.5);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(left, top),
            pos2(left + 7.0, top),
            pos2(left + 3.5, bottom),
        ],
        style::tokens(ui).text_weak,
        Stroke::NONE,
    ));
    egui::Popup::menu(&click).show(|ui| {
        ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, add_entries);
    });
}

/// The titles above a table's columns.
pub(super) fn titles(ui: &egui::Ui, cells: &[(Rect, &str)]) {
    let color = style::tokens(ui).text_weak;
    for (cell, title) in cells {
        paint_text(ui, *cell, title, 11.5, color);
    }
}

/// The soft line under a row.
pub(super) fn line_under(ui: &egui::Ui, rect: Rect) {
    let color = style::tokens(ui).line.gamma_multiply(0.55);
    ui.painter().hline(
        rect.x_range().shrink(7.0),
        rect.bottom() - 0.5,
        Stroke::new(1.0, color),
    );
}

/// A row's place, lighter under the pointer, for a table with cells of its own.
pub(super) fn cells_row(ui: &mut egui::Ui) -> Rect {
    let size = vec2(ui.available_width(), row_height(ui));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if response.contains_pointer() {
        let color = style::tokens(ui).control_hover;
        ui.painter().rect_filled(rect, 3.0, color);
    }
    rect
}

/// `row` cut into cells: the first takes what `widths` leave.
pub(super) fn cut<const N: usize>(row: Rect, least: f32, widths: [f32; N]) -> (Rect, [Rect; N]) {
    let inner = row.shrink2(vec2(9.0, 0.0));
    let first = (inner.width() - widths.iter().sum::<f32>()).max(least);
    let mut left = inner.left();
    let mut cell = |width: f32| {
        let cell = Rect::from_min_size(pos2(left, inner.top()), vec2(width, inner.height()));
        left += width;
        cell
    };
    (cell(first), widths.map(cell))
}
