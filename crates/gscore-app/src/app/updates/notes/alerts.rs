//! GitHub's alerts in a release's notes: a block quote that starts with `[!NOTE]`, `[!TIP]`,
//! `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]` has a colored bar, a sign and a title.

use craft_flow::{FBlock, Inline, Kind, Para};
use egui::{Color32, Painter, Rect, RichText, Shape, Stroke, pos2, vec2};

use crate::app::style;

/// Width of the bar at the left.
const BAR: f32 = 3.0;
/// From the bar to the text.
const BAR_GAP: f32 = 10.0;
/// The sign's size beside the title.
const SIGN: f32 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    const ALL: [Alert; 5] = [
        Alert::Note,
        Alert::Tip,
        Alert::Important,
        Alert::Warning,
        Alert::Caution,
    ];

    fn title(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }

    fn color(self, tokens: &style::Tokens) -> Color32 {
        match self {
            Alert::Note => tokens.accent,
            Alert::Tip => Color32::from_rgb(0x54, 0xC9, 0x8A),
            Alert::Important => Color32::from_rgb(0xAB, 0x7D, 0xF8),
            Alert::Warning => tokens.solo,
            Alert::Caution => tokens.mute,
        }
    }

    /// The alert whose marker `text` starts with (in any case, as on GitHub), and the text
    /// after it.
    fn read(text: &str) -> Option<(Alert, &str)> {
        let (name, rest) = text.trim_start().strip_prefix("[!")?.split_once(']')?;
        let alert = Alert::ALL
            .into_iter()
            .find(|own| own.title().eq_ignore_ascii_case(name))?;
        Some((alert, rest.trim_start()))
    }
}

/// The alert that starts at `block`, and its first paragraph without the marker (empty if
/// the marker stood alone).
pub(super) fn start(block: &FBlock) -> Option<(Alert, Para)> {
    let FBlock::Para(para) = block else {
        return None;
    };
    if para.kind != Kind::Quote || para.list.is_some() {
        return None;
    }
    let Some(Inline::Text(text, fmt)) = para.inlines.first() else {
        return None;
    };
    if fmt.code || fmt.link.is_some() {
        return None;
    }
    let (alert, rest) = Alert::read(text)?;
    let first = Inline::Text(rest.into(), fmt.clone());
    let mut para = para.clone();
    if let Some(own) = para.inlines.first_mut() {
        *own = first;
    }
    Some((alert, para))
}

/// Whether `block` goes on with the alert before it. A plain quote right after an alert does
/// too: the reader does not tell where one quote ends and the next starts.
pub(super) fn goes_on(block: &FBlock) -> bool {
    matches!(block, FBlock::Para(para) if para.kind == Kind::Quote) && start(block).is_none()
}

/// Draws the bar, the sign and the title of `alert`, and `body` below the title.
pub(super) fn show(ui: &mut egui::Ui, alert: Alert, body: impl FnOnce(&mut egui::Ui)) {
    let color = alert.color(style::tokens(ui));
    ui.add_space(2.0);
    let drawn = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(BAR + BAR_GAP);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(SIGN, SIGN), egui::Sense::hover());
                paint_sign(ui.painter(), rect, color, alert);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(alert.title())
                        .family(super::bold())
                        .color(color),
                );
            });
            body(ui);
        });
    });
    let rect = drawn.response.rect;
    let bar = Rect::from_min_max(rect.min, pos2(rect.left() + BAR, rect.bottom()));
    ui.painter().rect_filled(bar, 1.0, color);
    ui.add_space(2.0);
}

fn paint_sign(painter: &Painter, rect: Rect, color: Color32, alert: Alert) {
    let stroke = Stroke::new(1.4, color);
    let at = |x: f32, y: f32| rect.lerp_inside(vec2(x, y));
    let outline = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(x, y)).collect();
        painter.add(Shape::closed_line(points, stroke));
    };
    // An exclamation mark from `top` to `bottom`, with its dot at `dot`.
    let mark = |top: f32, bottom: f32, dot: f32| {
        painter.line_segment([at(0.5, top), at(0.5, bottom)], stroke);
        painter.circle_filled(at(0.5, dot), 0.9, color);
    };
    match alert {
        Alert::Note => {
            painter.circle_stroke(rect.center(), rect.width() * 0.46, stroke);
            painter.line_segment([at(0.5, 0.46), at(0.5, 0.74)], stroke);
            painter.circle_filled(at(0.5, 0.28), 0.9, color);
        }
        Alert::Tip => {
            // A light bulb: the glass open at the bottom, and two lines of its socket.
            let glass = (0..=20)
                .map(|step| {
                    let angle = (125.0 + 290.0 * step as f32 / 20.0).to_radians();
                    at(0.5 + 0.36 * angle.cos(), 0.38 + 0.36 * angle.sin())
                })
                .collect();
            painter.add(Shape::line(glass, stroke));
            painter.line_segment([at(0.32, 0.82), at(0.68, 0.82)], stroke);
            painter.line_segment([at(0.4, 0.98), at(0.6, 0.98)], stroke);
        }
        Alert::Important => {
            outline(&[
                (0.04, 0.06),
                (0.96, 0.06),
                (0.96, 0.76),
                (0.5, 0.76),
                (0.26, 1.0),
                (0.26, 0.76),
                (0.04, 0.76),
            ]);
            mark(0.18, 0.44, 0.6);
        }
        Alert::Warning => {
            outline(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]);
            mark(0.38, 0.66, 0.83);
        }
        Alert::Caution => {
            outline(&[
                (0.3, 0.02),
                (0.7, 0.02),
                (0.98, 0.3),
                (0.98, 0.7),
                (0.7, 0.98),
                (0.3, 0.98),
                (0.02, 0.7),
                (0.02, 0.3),
            ]);
            mark(0.24, 0.56, 0.75);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn an_alert_is_a_quote_that_starts_with_its_marker() {
        let blocks = |text: &str| craft_markdown::parse(text).blocks;
        for (marker, alert) in [("NOTE", Alert::Note), ("warning", Alert::Warning)] {
            let own = blocks(&format!(
                "> [!{marker}]\n> Back up **first**.\n>\n> - one\n\nAfter"
            ));
            let (found, para) = start(&own[0]).unwrap();
            assert_eq!((found, para.text().as_str()), (alert, "Back up first."));
            assert!(goes_on(&own[1]), "the list in the quote");
            assert!(!goes_on(&own[2]), "the text after it");
        }
        // Two in a row are two.
        let own = blocks("> [!TIP]\n> A\n\n> [!CAUTION]\n> B");
        assert_eq!(start(&own[1]).unwrap().0, Alert::Caution);
        assert!(!goes_on(&own[1]));
        // A plain quote, a name GitHub does not know, and a marker outside a quote.
        for text in ["> Quoted", "> [!DANGER]\n> A", "[!NOTE] A", "> `[!NOTE]` A"] {
            assert!(start(&blocks(text)[0]).is_none(), "{text}");
        }
    }
}
