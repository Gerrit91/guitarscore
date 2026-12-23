//! Track labels in the fixed space of a mixer row, strip or track selector.

use egui::{Align2, Color32, FontId, Rect, Ui, pos2};

/// Keep the score name first and clip both pieces to the same bounds.
pub(super) fn paint(ui: &Ui, room: Rect, name: &str, performer: &str, font: FontId, ink: Color32) {
    let painter = ui.painter().with_clip_rect(room);
    let at = pos2(room.left(), room.center().y);
    let title = painter.text(at, Align2::LEFT_CENTER, name, font.clone(), ink);
    if !performer.is_empty() && title.right() + 5.0 < room.right() {
        painter.text(
            pos2(title.right() + 5.0, at.y),
            Align2::LEFT_CENTER,
            performer,
            font,
            ui.visuals().weak_text_color(),
        );
    }
}

pub(super) fn full(name: &str, performer: &str) -> String {
    if performer.is_empty() {
        name.to_owned()
    } else {
        format!("{name} — {performer}")
    }
}
