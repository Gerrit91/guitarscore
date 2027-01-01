//! Shared peak meter for input setup and live tuning, independent of pitch confidence.

use super::style;
use egui::{Sense, Ui, vec2};

pub(super) fn show(ui: &mut Ui, peak: Option<f32>) {
    let track = style::tokens(ui).control;
    show_on(ui, peak, track);
}

/// [`show`] with its empty part in `track`, for a card of the usual one's colour.
pub(super) fn show_on(ui: &mut Ui, peak: Option<f32>, track: egui::Color32) {
    let tokens = style::tokens(ui);
    let db = peak
        .filter(|p| p.is_finite() && *p > 0.0)
        .map(|p| 20.0 * p.log10());
    ui.label("Level");
    let (bar, _) = ui.allocate_exact_size(
        vec2((ui.available_width() - 90.0).max(10.0), 8.0),
        Sense::hover(),
    );
    ui.painter().rect_filled(bar, 3.0, track);
    if let Some(db) = db {
        let mut fill = bar;
        fill.max.x = bar.left() + bar.width() * (1.0 + db / 96.0).clamp(0.01, 1.0);
        ui.painter().rect_filled(fill, 3.0, tokens.accent);
        ui.label(format!("{db:.0} dBFS"));
    } else {
        ui.label(if peak.is_some() { "Silence" } else { "—" });
    }
}
