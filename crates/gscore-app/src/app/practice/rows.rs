//! Cards of rows, as a phone's own lists look: a symbol, a name, and on the right a word
//! and an arrow, or a switch. The start and the drawer are made of them.

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, vec2};

use super::widgets::{SWITCH, switch};
use crate::app::icons::{self, Icon};
use crate::app::style;
use crate::app::vector_icon::{self, Part};

/// The cards' round corners.
const ROUND: u8 = 16;
/// From a card's edge to a row's symbol, the symbol, and where the text starts.
pub(super) const INSET: f32 = 16.0;
const SYMBOL: f32 = 22.0;
const TEXT: f32 = INSET + SYMBOL + 14.0;

/// A row's symbol: solid shapes, larger and calmer than the toolbar's outlines.
#[derive(Debug, Clone, Copy)]
pub(super) enum Symbol {
    Song,
    Playing,
    Folder,
    Link,
    /// One of the app's own.
    Icon(Icon),
}

/// Two joined notes.
const SONG: &[Part] = &[
    Part::Fill(&["M 34 18 L 88 8 L 88 26 L 34 36 Z"]),
    Part::Line("M 38 26 L 38 76", 8.0),
    Part::Line("M 84 16 L 84 66", 8.0),
    Part::Fill(&[
        "M 42 77 C 42 85 34 91 25 91 C 16 91 10 87 10 80 C 10 72 18 66 27 66 C 36 66 42 70 42 77 Z",
    ]),
    Part::Fill(&[
        "M 88 67 C 88 75 80 81 71 81 C 62 81 56 77 56 70 C 56 62 64 56 73 56 C 82 56 88 60 88 67 Z",
    ]),
];
/// A disc with a play sign cut out.
const PLAYING: &[Part] = &[Part::Fill(&[
    "M 50 6 C 74.3 6 94 25.7 94 50 C 94 74.3 74.3 94 50 94 C 25.7 94 6 74.3 6 50 C 6 25.7 25.7 6 50 6 Z",
    "M 40 30 L 40 70 L 73 50 Z",
])];
const FOLDER: &[Part] = &[
    Part::Fill(&[
        "M 6 26 C 6 19 11 14 18 14 L 35 14 C 39 14 42 15 45 18 L 52 25 L 82 25 C 89 25 94 30 94 37 \
         L 94 74 C 94 81 89 86 82 86 L 18 86 C 11 86 6 81 6 74 Z",
    ]),
    Part::Gap("M 0 40 L 100 40", 5.0),
];
const LINK: &[Part] = &[
    Part::Line(
        "M 43 57 C 35 49 35 37 43 29 L 56 16 C 64 8 76 8 84 16 C 92 24 92 36 84 44 L 75 53",
        10.0,
    ),
    Part::Line(
        "M 57 43 C 65 51 65 63 57 71 L 44 84 C 36 92 24 92 16 84 C 8 76 8 64 16 56 L 25 47",
        10.0,
    ),
];

impl Symbol {
    fn paint(self, painter: &Painter, rect: Rect, ink: Color32) {
        let (name, parts) = match self {
            Symbol::Song => ("start-song", SONG),
            Symbol::Playing => ("start-playing", PLAYING),
            Symbol::Folder => ("start-folder", FOLDER),
            Symbol::Link => ("start-link", LINK),
            Symbol::Icon(icon) => return icons::paint(painter, rect.shrink(1.0), ink, icon),
        };
        vector_icon::paint(painter, rect, name, parts, ink);
    }
}

/// A row's right end.
#[derive(Debug, Clone)]
pub(super) enum End {
    /// It leads on: a word (what is chosen there), then an arrow.
    More(String),
    /// A switch, on or off.
    Switch(bool),
}

/// One row: its symbol, its text, its right end, its name for screen readers and, where it
/// says more than the text, its tooltip.
#[derive(Debug, Clone)]
pub(super) struct Row {
    pub(super) symbol: Symbol,
    pub(super) text: String,
    pub(super) end: End,
    pub(super) name: String,
    pub(super) tip: String,
}

impl Row {
    pub(super) fn new(symbol: Symbol, text: &str) -> Self {
        Row {
            symbol,
            text: text.to_owned(),
            end: End::More(String::new()),
            name: text.to_owned(),
            tip: String::new(),
        }
    }

    pub(super) fn end(self, end: End) -> Self {
        Row { end, ..self }
    }

    pub(super) fn tip(self, tip: impl Into<String>) -> Self {
        Row {
            tip: tip.into(),
            ..self
        }
    }

    /// A song by its file: the name, and the format in small.
    pub(super) fn song(symbol: Symbol, path: &std::path::Path) -> Self {
        let name = file_name(path);
        let part = |part: Option<&std::ffi::OsStr>| {
            part.map(|part| part.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let text = part(path.file_stem());
        Row {
            symbol,
            text: if text.is_empty() { name.clone() } else { text },
            end: End::More(part(path.extension()).to_uppercase()),
            name,
            tip: String::new(),
        }
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A card around a page's own controls, `inset` from its left and right edge. The buttons in
/// it are a finger's height, and stand out from the card.
pub(super) fn panel<R>(ui: &mut egui::Ui, inset: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let tokens = style::tokens(ui);
    egui::Frame::new()
        .fill(tokens.control)
        .corner_radius(ROUND)
        .inner_margin(egui::Margin::symmetric(inset as i8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().interact_size.y = 34.0;
            ui.spacing_mut().button_padding = vec2(10.0, 6.0);
            let widgets = &mut ui.visuals_mut().widgets;
            for (look, fill) in [
                (&mut widgets.inactive, tokens.control_hover),
                (&mut widgets.hovered, tokens.control_active),
                (&mut widgets.active, tokens.control_active),
                (&mut widgets.open, tokens.control_active),
            ] {
                look.weak_bg_fill = fill;
                // A slider's rail and handle.
                look.bg_fill = fill;
                look.corner_radius = CornerRadius::same(10);
            }
            add(ui)
        })
        .inner
}

/// A thin line between two rows of a [`panel`].
pub(super) fn line(ui: &mut egui::Ui) {
    let ink = style::tokens(ui).text_weak.gamma_multiply(0.35);
    let pixel = ui.ctx().pixels_per_point().recip();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), pixel), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, ink);
}

/// What the controls under it are for, small and weak, over a card.
pub(super) fn caption(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(INSET);
        ui.label(egui::RichText::new(text).size(13.0).weak());
    });
}

/// `rows`, each `high`, in one card, a thin line between them. Returns the one tapped.
pub(super) fn card(ui: &mut egui::Ui, high: f32, rows: &[Row]) -> Option<usize> {
    let tokens = style::tokens(ui);
    let height = high * rows.len() as f32;
    let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(card, ROUND, tokens.control);
    let pixel = ui.ctx().pixels_per_point().recip();
    let mut tapped = None;
    for (at, row) in rows.iter().enumerate() {
        let top = card.top() + high * at as f32;
        let rect = Rect::from_min_size(Pos2::new(card.left(), top), vec2(card.width(), high));
        let response = ui.interact(rect, ui.scope_id().with((&row.name, at)), Sense::click());
        response.widget_info(|| match row.end {
            End::More(_) => egui::WidgetInfo::labeled(egui::Role::Button, true, &row.name),
            End::Switch(on) => egui::WidgetInfo::selected(egui::Role::Switch, true, on, &row.name),
        });
        let response = if row.tip.is_empty() {
            response
        } else {
            response.on_hover_text(&row.tip)
        };
        let (first, last) = (at == 0, at.saturating_add(1) == rows.len());
        let fill = if response.is_pointer_button_down_on() {
            Some(tokens.control_active)
        } else if response.hovered() {
            Some(tokens.control_hover)
        } else {
            None
        };
        if let Some(fill) = fill {
            let (above, below) = (if first { ROUND } else { 0 }, if last { ROUND } else { 0 });
            let corners = CornerRadius {
                nw: above,
                ne: above,
                sw: below,
                se: below,
            };
            ui.painter().rect_filled(rect, corners, fill);
        }
        paint_row(ui, response.id, rect, row);
        if !last {
            let line = Rect::from_min_max(
                Pos2::new(rect.left() + TEXT, rect.bottom() - pixel),
                Pos2::new(rect.right() - INSET, rect.bottom()),
            );
            let ink = tokens.text_weak.gamma_multiply(0.35);
            ui.painter().rect_filled(line, 0.0, ink);
        }
        if response.clicked() {
            tapped = Some(at);
        }
    }
    tapped
}

fn paint_row(ui: &egui::Ui, id: egui::Id, rect: Rect, row: &Row) {
    let tokens = style::tokens(ui);
    let painter = ui.painter();
    let middle = rect.center().y;
    let symbol = Rect::from_center_size(
        Pos2::new(rect.left() + INSET + SYMBOL / 2.0, middle),
        vec2(SYMBOL, SYMBOL),
    );
    row.symbol.paint(painter, symbol, tokens.accent);
    let end = rect.right() - INSET;
    let left = rect.left() + TEXT;
    let line = |text: &str, size: f32, color: Color32, width: f32| {
        let font = FontId::proportional(size);
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        painter.layout_job(job)
    };
    let free = match &row.end {
        End::More(detail) => {
            let tip = Pos2::new(end, middle);
            painter.add(Shape::line(
                vec![tip + vec2(-5.0, -5.0), tip, tip + vec2(-5.0, 5.0)],
                Stroke::new(2.0, tokens.text_weak.gamma_multiply(0.7)),
            ));
            // The row's own name has more than half of it.
            let detail = line(detail, 13.0, tokens.text_weak, (end - left) * 0.45);
            let at = tip - vec2(16.0 + detail.size().x, detail.size().y / 2.0);
            painter.galley(at, detail, tokens.text_weak);
            at.x
        }
        End::Switch(on) => {
            let track = Rect::from_min_max(
                Pos2::new(end - SWITCH.x, middle - SWITCH.y / 2.0),
                Pos2::new(end, middle + SWITCH.y / 2.0),
            );
            switch(ui, id, track, *on);
            track.left()
        }
    };
    // A lower row has a little smaller text.
    let size = if rect.height() < 50.0 { 15.0 } else { 17.0 };
    let text = line(&row.text, size, tokens.text, free - 10.0 - left);
    let at = Pos2::new(left, middle - text.size().y / 2.0);
    painter.galley(at, text, tokens.text);
}
