//! A value drawn as what it is, for the diff's tables and the merge's two sides: a color as
//! its color, a volume or pan as a small meter, Guitar Pro's stored numbers as bars.

use egui::{Color32, Rect, RichText, Sense, Stroke, pos2, vec2};

use crate::app::grid::mixer::{TRACK_UNITY, db_text, pan_label};
use crate::app::style;

/// The size of a color's field.
const FIELD: f32 = 14.0;
/// The size of a meter.
const METER: egui::Vec2 = vec2(96.0, 8.0);

/// How a value is drawn beside its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// A color.
    Color(Color32),
    /// An amount from 0 to 127, filled from the left.
    Level(u8),
    /// A place between left and right (0 to 127), filled from the middle.
    Pan(u8),
}

/// The color `text` ends with, as `#rrggbb`.
pub(super) fn color_in(text: &str) -> Option<Color32> {
    let (_, digits) = text.trim_end().rsplit_once('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(Color32::from_rgb(red, green, blue))
}

/// How the value `text` of the field `what` is drawn, and its words (a volume in dB and a
/// pan as the mixer has them); `None` for a value that is only text.
pub(super) fn mark(what: &str, text: &str) -> Option<(Mark, String)> {
    if let Some(color) = color_in(text) {
        return Some((Mark::Color(color), text.to_owned()));
    }
    let value = || text.trim().parse::<u8>().ok().filter(|value| *value <= 127);
    match what {
        "volume" => value().map(|value| (Mark::Level(value), db_text(value, TRACK_UNITY))),
        "pan" => value().map(|value| (Mark::Pan(value), pan_label(value))),
        "reverb" | "chorus" => value().map(|value| (Mark::Level(value), value.to_string())),
        _ => None,
    }
}

/// Paints a color's field in `rect`, with an edge so a color like the background shows.
pub(super) fn paint_color(painter: &egui::Painter, rect: Rect, color: Color32, edge: Color32) {
    painter.rect_filled(rect, 2.0, color);
    let stroke = Stroke::new(1.0, edge);
    painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
}

/// The value `text` of the field `what`, drawn where it can be, in the look `rich` gives
/// its words.
pub(super) fn show(ui: &mut egui::Ui, what: &str, text: &str, rich: impl Fn(&str) -> RichText) {
    let Some((mark, words)) = mark(what, text) else {
        ui.add(egui::Label::new(rich(text)).wrap());
        return;
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let edge = style::tokens(ui).text_weak;
        match mark {
            Mark::Color(color) => {
                let (rect, _) = ui.allocate_exact_size(vec2(FIELD, FIELD), Sense::hover());
                paint_color(ui.painter(), rect, color, edge.gamma_multiply(0.6));
            }
            Mark::Level(value) => meter(ui, 0.0, value),
            Mark::Pan(value) => meter(ui, 0.5, value),
        }
        ui.label(rich(&words));
    });
}

/// A meter from `from` (a share of its width) to `value`, with a line at the value.
fn meter(ui: &mut egui::Ui, from: f32, value: u8) {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(METER, Sense::hover());
    let at = |share: f32| rect.left() + rect.width() * share;
    // The middle of a pan is 64, not 63.5.
    let share = if value == 64 && from > 0.0 {
        0.5
    } else {
        f32::from(value) / 127.0
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, tokens.text_weak.gamma_multiply(0.25));
    let (left, right) = (at(from.min(share)), at(from.max(share)));
    let filled = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
    painter.rect_filled(filled, 2.0, tokens.accent.gamma_multiply(0.6));
    let line = Stroke::new(2.0, tokens.text);
    let x = at(share).clamp(rect.left() + 1.0, rect.right() - 1.0);
    painter.vline(x, rect.y_range().expand(2.0), line);
}

/// The numbers of a stored `Parameters:` line of Guitar Pro (each a share from 0 to 1).
pub(super) fn parameters(line: &str) -> Option<Vec<f32>> {
    let numbers = line.trim().strip_prefix("Parameters:")?;
    let numbers: Option<Vec<f32>> = numbers
        .split_whitespace()
        .map(|number| number.parse().ok())
        .collect();
    numbers.filter(|numbers| {
        !numbers.is_empty() && numbers.iter().all(|number| (0.0..=1.0).contains(number))
    })
}

/// `values` as a row of bars, the ones that differ from `other` in `color`; each says its
/// number on hover.
pub(super) fn bars(ui: &mut egui::Ui, values: &[f32], other: Option<&[f32]>, color: Color32) {
    const BAR: egui::Vec2 = vec2(9.0, 34.0);
    let tokens = style::tokens(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (index, value) in values.iter().enumerate() {
            let differs = other.is_some_and(|other| other.get(index) != Some(value));
            let (rect, response) = ui.allocate_exact_size(BAR, Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 1.0, tokens.text_weak.gamma_multiply(0.2));
            let top = rect.bottom() - (rect.height() * value).max(1.0);
            let filled = Rect::from_min_max(pos2(rect.left(), top), rect.max);
            let fill = if differs { color } else { tokens.text_weak };
            painter.rect_filled(filled, 1.0, fill);
            let _ = response.on_hover_text(format!("Value {}: {value}", index.saturating_add(1)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Mark, color_in, mark, parameters};
    use egui::Color32;

    #[test]
    fn a_value_is_drawn_as_what_it_is() {
        let red = Color32::from_rgb(255, 0, 16);
        assert_eq!(color_in("#ff0010"), Some(red));
        assert_eq!(color_in("color: #ff0010"), Some(red));
        for text in ["#ff00", "F#", "#12345g", "Take #100000 more", ""] {
            assert_eq!(color_in(text), None, "{text}");
        }
        let words = |what, text| mark(what, text);
        assert_eq!(words("pan", "8"), Some((Mark::Pan(8), "L56".to_owned())));
        assert_eq!(words("pan", "64"), Some((Mark::Pan(64), "C".to_owned())));
        let volume = words("volume", "83").unwrap_or((Mark::Level(0), String::new()));
        assert!(
            volume.0 == Mark::Level(83) && volume.1.ends_with("dB"),
            "{volume:?}"
        );
        assert_eq!(words("reverb", "nothing"), None);
        assert_eq!(words("name", "83"), None);
        assert_eq!(
            parameters("  Parameters: 0.5 0 1"),
            Some(vec![0.5, 0.0, 1.0])
        );
        assert_eq!(parameters("Parameters: 12 0"), None);
        assert_eq!(parameters("Volumes: 1 1"), None);
    }
}
