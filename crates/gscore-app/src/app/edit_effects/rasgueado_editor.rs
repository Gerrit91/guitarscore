//! The rasgueado window: Guitar Pro's 18 patterns, each drawn with its rhythm, the way every
//! finger goes over the strings, and the fingers' letters.

use egui::{Align2, Color32, FontId, Margin, Painter, Pos2, Rect, Sense, Stroke, pos2, vec2};
use gscore_model::{Rasgueado, StrokeDirection};

use super::super::harmonic_editor::{buttons, keys};
use super::super::shape_editor::Outcome;
use super::super::style;
use super::super::tile_faces::{lettering, music_glyph};

/// Size of a pattern's cell, the gap between cells, and how many stand in a row.
const CELL: egui::Vec2 = vec2(104.0, 98.0);
const GAP: f32 = 4.0;
const PER_ROW: usize = 6;
/// Width of the window's content.
const WIDTH: f32 = 6.0 * CELL.x + 5.0 * GAP;
/// From one stroke to the next.
const STEP: f32 = 14.0;
/// Heights in a cell: the bracket's number, the beams, the stems' ends, the arrows and the
/// fingers' letters, the name.
const NUMBER: f32 = 11.0;
const BEAM: f32 = 18.0;
const STEM_END: f32 = 32.0;
const ARROW: (f32, f32) = (35.0, 47.0);
const FINGER: f32 = 57.0;
const NAME: f32 = 82.0;

/// The open rasgueado window.
#[derive(Debug, Clone)]
pub(super) struct RasgueadoEditor {
    pos: Option<Pos2>,
    pattern: Rasgueado,
}

impl RasgueadoEditor {
    /// A window on `current`, or on the most common pattern.
    pub(super) fn new(current: Option<Rasgueado>) -> Self {
        RasgueadoEditor {
            pos: None,
            pattern: current.unwrap_or(Rasgueado::AmiTriplet),
        }
    }

    /// The pattern as chosen.
    pub(super) fn pattern(&self) -> Rasgueado {
        self.pattern
    }

    /// Shows the window. A double click on a pattern takes it at once.
    pub(super) fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let title = "Rasgueado";
        let size = vec2(WIDTH + 32.0, 420.0);
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut outcome = Outcome::Open;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut self.pos) {
                    outcome = Outcome::Cancel;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH);
                        if self.patterns(ui) {
                            outcome = Outcome::Apply;
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        buttons(
                            ui,
                            &mut outcome,
                            "No rasgueado",
                            Some("Play the beat with this pattern"),
                        );
                        keys(ui, &mut outcome);
                    });
            });
        outcome
    }

    /// The grid of patterns; whether one was double-clicked.
    fn patterns(&mut self, ui: &mut egui::Ui) -> bool {
        let mut taken = false;
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        for row in Rasgueado::PATTERNS.chunks(PER_ROW) {
            ui.horizontal(|ui| {
                for &pattern in row {
                    let response = cell(ui, pattern, self.pattern == pattern);
                    if response.clicked() {
                        self.pattern = pattern;
                    }
                    taken |= response.double_clicked();
                }
            });
        }
        taken
    }
}

/// One pattern: its drawing over its name.
fn cell(ui: &mut egui::Ui, pattern: Rasgueado, chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(CELL, Sense::click());
    let label = pattern.label();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &label));
    let tokens = style::tokens(ui);
    let (fill, ink) = if chosen {
        (tokens.accent, tokens.on_accent)
    } else if response.hovered() {
        (tokens.control_hover, tokens.text)
    } else {
        (tokens.control, tokens.text)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 5.0, fill);
    draw(painter, rect, pattern, ink);
    painter.text(
        pos2(rect.center().x, rect.top() + NAME),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        ink,
    );
    response
}

/// The pattern as notes without heads: beams and stems, an arrow the way each finger goes
/// (up the page is towards the high strings), and the fingers.
fn draw(painter: &Painter, rect: Rect, pattern: Rasgueado, ink: Color32) {
    let strokes = pattern.strokes();
    let y = |offset: f32| rect.top() + offset;
    let left = rect.center().x - STEP * (strokes.len().saturating_sub(1)) as f32 / 2.0;
    let x = |index: usize| left + STEP * index as f32;
    let thin = Stroke::new(1.3, ink);
    let shares: u32 = strokes.iter().map(|stroke| u32::from(stroke.share)).sum();
    let line = |from: Pos2, to: Pos2, stroke: Stroke| {
        painter.line_segment([from, to], stroke);
    };
    for (index, stroke) in strokes.iter().enumerate() {
        let at = x(index);
        let next = strokes.get(index.saturating_add(1));
        // A share of three beside sixteenths is an eighth of its own, with a flag.
        let alone = stroke.share == 3;
        // A stem reaches down to its note, where there is one.
        let end = if stroke.direction.is_none() {
            ARROW.0 + 2.0
        } else {
            STEM_END
        };
        line(pos2(at, y(BEAM)), pos2(at, y(end)), thin);
        if alone {
            music_glyph(painter, pos2(at + 2.6, y(BEAM)), "\u{E240}", 15.0, ink);
        }
        if let Some(next) = next.filter(|next| next.share != 3) {
            let to = x(index.saturating_add(1));
            // Two beams between sixteenths; a beam's ends cover its stems.
            let beams = if shares > 3 && stroke.share == 1 && next.share == 1 {
                2
            } else {
                1
            };
            for beam in 0..beams {
                let height = y(BEAM + 4.0 * beam as f32);
                let (from, to) = (pos2(at - 0.6, height), pos2(to + 0.6, height));
                line(from, to, Stroke::new(2.4, ink));
            }
        }
        match stroke.direction {
            Some(direction) => {
                let (tip, tail, back) = match direction {
                    StrokeDirection::Down => (ARROW.0, ARROW.1, 4.0),
                    StrokeDirection::Up => (ARROW.1, ARROW.0, -4.0),
                };
                line(pos2(at, y(tail)), pos2(at, y(tip + back)), thin);
                let head = vec![
                    pos2(at, y(tip)),
                    pos2(at - 2.8, y(tip + back)),
                    pos2(at + 2.8, y(tip + back)),
                ];
                painter.add(egui::Shape::convex_polygon(head, ink, Stroke::NONE));
            }
            // The lowest string alone: a note, struck by the thumb.
            None => music_glyph(
                painter,
                pos2(at - 2.5, y(ARROW.0 + 2.0)),
                "\u{E0A4}",
                17.0,
                ink,
            ),
        }
        let finger = pos2(at, y(FINGER));
        lettering(painter, finger, &stroke.finger.to_string(), 13.0, true, ink);
    }
    if let Some((number, over)) = pattern.bracket() {
        let (from, to) = (x(0), x(over.saturating_sub(1)));
        let middle = f32::midpoint(from, to);
        let at = pos2(middle, y(NUMBER));
        lettering(painter, at, &number.to_string(), 10.0, true, ink);
        for (end, inner) in [(from, middle - 5.0), (to, middle + 5.0)] {
            line(
                pos2(end, y(NUMBER)),
                pos2(inner, y(NUMBER)),
                Stroke::new(1.0, ink),
            );
            line(
                pos2(end, y(NUMBER)),
                pos2(end, y(NUMBER + 3.5)),
                Stroke::new(1.0, ink),
            );
        }
    }
}
