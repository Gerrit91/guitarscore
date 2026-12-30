//! Two versions of a sound next to each other, for the diff and the merge: each in a frame
//! of its color, what is in it drawn smaller where the column is narrow.

use egui::emath::TSTransform;
use egui::{Color32, Rect, Sense, Stroke, UiBuilder, vec2};

use crate::app::style;

/// The width boards and knobs are laid out in before they are made to fit a column: a
/// board's own (700), and a little so that rounding does not make it a narrow one.
const NATURAL: f32 = 701.0;

/// Both sides in columns: `heading` over the frame, `body` inside it (only to look at).
/// `colors` are the frames' colors; the side `taken` gets the accent's outline.
pub(super) fn show(
    ui: &mut egui::Ui,
    colors: [Color32; 2],
    taken: Option<usize>,
    mut heading: impl FnMut(&mut egui::Ui, usize),
    mut body: impl FnMut(&mut egui::Ui, usize),
) {
    let accent = style::tokens(ui).accent;
    ui.columns(2, |columns| {
        for (side, (column, color)) in columns.iter_mut().zip(colors).enumerate() {
            heading(column, side);
            column.add_space(2.0);
            let framed = egui::Frame::new()
                .inner_margin(egui::Margin::same(6))
                .corner_radius(6.0)
                .stroke(Stroke::new(1.5, color))
                .fill(color.gamma_multiply(0.07))
                .show(column, |ui| {
                    ui.set_width(ui.available_width());
                    scaled(ui, |ui| body(ui, side));
                });
            if taken == Some(side) {
                column.painter().rect_stroke(
                    framed.response.rect.expand(2.0),
                    8.0,
                    Stroke::new(2.0, accent),
                    egui::StrokeKind::Outside,
                );
            }
        }
    });
}

/// A line of text in a side's frame, as large as text elsewhere.
pub(super) fn note(ui: &mut egui::Ui, text: &str) {
    let scale = ui.ctx().data(|data| data.get_temp::<f32>(scale_id()));
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let size = size / scale.unwrap_or(1.0).max(0.2);
    ui.label(egui::RichText::new(text).weak().size(size));
}

/// Where the scale of what is being drawn is kept for [`note`].
fn scale_id() -> egui::Id {
    egui::Id::unique("side_by_side_scale")
}

/// Draws `contents` at their usual size where that fits, else smaller. They take no clicks:
/// they are drawn elsewhere than they are laid out.
fn scaled(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    let origin = ui.cursor().min;
    let scale = (ui.available_width() / NATURAL).clamp(0.2, 1.0);
    ui.ctx()
        .data_mut(|data| data.insert_temp(scale_id(), scale));
    let transform = TSTransform::from_translation(origin.to_vec2())
        * TSTransform::from_scaling(scale)
        * TSTransform::from_translation(-origin.to_vec2());
    let width = NATURAL.max(ui.available_width());
    let mut inside = ui.new_child(
        UiBuilder::new()
            .id_salt("side_by_side")
            .max_rect(Rect::from_min_size(origin, vec2(width, 4000.0))),
    );
    inside.set_clip_rect(transform.inverse() * ui.clip_rect());
    inside.visuals_mut().disabled_alpha = 1.0;
    inside.disable();
    let drawn = inside.with_visual_transform(transform, |ui| {
        contents(ui);
        ui.min_rect()
    });
    let height = drawn.inner.height() * scale;
    let _ = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
}
