//! The table of the diff's Changes panel and the merge's Conflicts panel: a header line,
//! then striped rows of a kind, a description and a few coloured words on the right; the
//! chosen row as in the app's other tables (an accent fill with an accent bar at its left).

use egui::{Align2, Color32, FontId, Sense, Stroke, pos2, vec2};

use crate::app::style;
use crate::app::value_marks;

/// A row's height.
pub(in crate::app) const ROW: f32 = 24.0;
/// The room before the kind (a fold arrow's).
pub(in crate::app) const INDENT: f32 = 18.0;
/// The kind column's width.
pub(in crate::app) const KIND: f32 = 52.0;

/// The column titles over a line: the kind, the description and the right column.
pub(in crate::app) fn header(ui: &mut egui::Ui, (kind, what, right): (&str, &str, &str)) {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let painter = ui.painter();
    let font = FontId::proportional(11.0);
    let y = rect.center().y;
    painter.text(
        pos2(rect.left() + INDENT, y),
        Align2::LEFT_CENTER,
        kind,
        font.clone(),
        tokens.text_weak,
    );
    painter.text(
        pos2(rect.left() + INDENT + KIND, y),
        Align2::LEFT_CENTER,
        what,
        font.clone(),
        tokens.text_weak,
    );
    painter.text(
        pos2(rect.right() - 4.0, y),
        Align2::RIGHT_CENTER,
        right,
        font,
        tokens.text_weak,
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, tokens.line),
    );
}

/// The fold arrow around `centre`: down when `open`, else to the right.
pub(in crate::app) fn arrow(centre: egui::Pos2, open: bool, color: Color32) -> egui::Shape {
    let points = if open {
        [(-4.0, -2.0), (4.0, -2.0), (0.0, 3.0)]
    } else {
        [(-2.0, -4.0), (3.0, 0.0), (-2.0, 4.0)]
    };
    let points = points.map(|(x, y)| centre + vec2(x, y)).to_vec();
    egui::Shape::convex_polygon(points, color, Stroke::NONE)
}

/// The title of a group of `count` rows, which a click opens and closes.
pub(in crate::app) fn group(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    open: bool,
) -> egui::Response {
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    response.widget_info(|| {
        let label = format!("{title} ({count})");
        egui::WidgetInfo::selected(egui::Role::Button, true, open, label)
    });
    let painter = ui.painter_at(rect);
    let fill = if response.hovered() {
        tokens.control_hover
    } else {
        tokens.control
    };
    painter.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 3.0, fill);
    let y = rect.center().y;
    painter.add(arrow(
        pos2(rect.left() + INDENT / 2.0, y),
        open,
        tokens.text_weak,
    ));
    let drawn = painter.text(
        pos2(rect.left() + INDENT, y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        tokens.text,
    );
    painter.text(
        pos2(drawn.right() + 6.0, y),
        Align2::LEFT_CENTER,
        count,
        FontId::proportional(12.0),
        tokens.text_weak,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if open {
            "Close the group"
        } else {
            "Open the group"
        })
}

/// One row: number `index` (odd rows striped), chosen or not, its `kind`, its `what`
/// (shortened to fit) and the `right` words (right to left, the last first). `label` is
/// what screen readers read. The caller handles its clicks.
pub(in crate::app) fn row(
    ui: &mut egui::Ui,
    index: usize,
    selected: bool,
    (kind, what): (&str, &str),
    right: &[(String, Color32)],
    label: &str,
) -> egui::Response {
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Row);
    });
    let painter = ui.painter_at(rect);
    // Stripes, then the chosen row's wash (or a fainter one under the pointer).
    if index % 2 == 1 {
        painter.rect_filled(rect, 0.0, tokens.control.gamma_multiply(0.35));
    }
    if selected {
        painter.rect_filled(rect, 3.0, tokens.accent.gamma_multiply(0.35));
        painter.rect_filled(
            egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            1.0,
            tokens.accent,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, 3.0, tokens.control_hover);
    }
    let y = rect.center().y;
    let small = FontId::proportional(12.0);
    let mut right_edge = rect.right() - 4.0;
    for (text, color) in right {
        let drawn = painter.text(
            pos2(right_edge, y),
            Align2::RIGHT_CENTER,
            text,
            small.clone(),
            *color,
        );
        right_edge = drawn.left() - 6.0;
    }
    painter.text(
        pos2(rect.left() + INDENT, y),
        Align2::LEFT_CENTER,
        kind,
        small,
        tokens.text_weak,
    );
    let what_left = rect.left() + INDENT + KIND;
    let what_font = FontId::proportional(13.0);
    let fitted = crate::app::sound_chain::fitted(
        &painter,
        what,
        &what_font,
        (right_edge - what_left - 4.0).max(0.0),
    );
    painter.text(
        pos2(what_left, y),
        Align2::LEFT_CENTER,
        fitted,
        what_font,
        tokens.text,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// A detail row under a main row: `kind` in the kind column, `what` wrapped in the
/// description column, on the table's stripes. Not clickable; `label` is what screen
/// readers read.
pub(in crate::app) fn detail_row(
    ui: &mut egui::Ui,
    index: usize,
    kind: &str,
    what: &str,
    what_color: Color32,
    label: &str,
) -> egui::Response {
    let tokens = style::tokens(ui);
    let width = ui.available_width();
    // A color stands before its text.
    let color = value_marks::color_in(what);
    let what_left = INDENT + KIND + if color.is_some() { 18.0 } else { 0.0 };
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout(
        what.to_owned(),
        font,
        what_color,
        (width - what_left - 4.0).max(40.0),
    );
    let height = (galley.size().y + 4.0).max(ROW);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Row);
    });
    let painter = ui.painter_at(rect);
    if index % 2 == 1 {
        painter.rect_filled(rect, 0.0, tokens.control.gamma_multiply(0.35));
    }
    painter.text(
        pos2(rect.left() + INDENT, rect.top() + 4.0),
        Align2::LEFT_TOP,
        kind,
        FontId::proportional(11.0),
        tokens.text_weak,
    );
    if let Some(color) = color {
        let field = egui::Rect::from_min_size(
            pos2(rect.left() + INDENT + KIND, rect.top() + 3.0),
            vec2(12.0, 12.0),
        );
        value_marks::paint_color(&painter, field, color, tokens.text_weak.gamma_multiply(0.6));
    }
    painter.galley(
        pos2(rect.left() + what_left, rect.top() + 2.0),
        galley,
        what_color,
    );
    response
}
