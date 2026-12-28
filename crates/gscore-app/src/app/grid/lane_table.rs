//! The table of an automation lane's points: one row each, whose bar, beat and value are typed.
//! Enter takes what is typed, Tab goes on to the next cell.

use egui::{Align2, FontId, Margin, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::lane::{LaneData, LaneKind, OpenLane, Point};
use super::lane_point::{Field, MOVES, PointForm, STAYS};
use crate::app::icons::{self, Icon};
use crate::app::{GuitarScoreApp, style, table};

const WINDOW_ID: &str = "gscore_point_table";
const WIDTH: f32 = 430.0;
const TEMPO_WIDTH: f32 = 540.0;
/// How many rows the table shows before it scrolls.
const VISIBLE_ROWS: usize = 12;
/// The widths of the columns; "Until the next point" takes the rest.
const NUMBER: f32 = 34.0;
const BAR: f32 = 60.0;
const BEAT: f32 = 60.0;
const VALUE: f32 = 86.0;
const LABEL: f32 = 110.0;
const BUTTON: f32 = 28.0;

/// The open table.
#[derive(Debug)]
pub(in crate::app) struct PointTable {
    lane: OpenLane,
    pos: Option<egui::Pos2>,
    editing: Option<Editing>,
}

/// The cell being typed in.
#[derive(Debug)]
struct Editing {
    /// The bar and place of its point.
    spot: (usize, u16),
    field: Field,
    /// `None` until the cell is drawn: then what it holds, all of it selected.
    text: Option<String>,
}

/// What a frame of the table asks for.
#[derive(Default)]
struct Outcome {
    command: Option<gscore_edit::Command>,
    /// The bar to show in the score.
    go_to: Option<usize>,
    /// What is wrong with what is typed.
    problem: Option<String>,
}

impl PointTable {
    pub(super) fn new(lane: OpenLane) -> Self {
        PointTable {
            lane,
            pos: None,
            editing: None,
        }
    }

    /// The table after an edit, which may have moved its track or taken it out.
    pub(in crate::app) fn after(self, lane: impl Fn(OpenLane) -> Option<OpenLane>) -> Option<Self> {
        let lane = lane(self.lane)?;
        Some(PointTable { lane, ..self })
    }

    /// The cells of a row, left to right.
    fn fields(&self) -> &'static [Field] {
        match self.lane.kind {
            LaneKind::Tempo => &[Field::Bar, Field::Beat, Field::Value, Field::Label],
            LaneKind::Volume | LaneKind::Pan => &[Field::Bar, Field::Beat, Field::Value],
        }
    }

    /// The cell after (or before) `field` of the point at `spot`, over the rows' ends.
    fn beside(
        &self,
        lane: &LaneData,
        spot: (usize, u16),
        field: Field,
        back: bool,
    ) -> Option<Editing> {
        let rows = lane.points.iter();
        let cells: Vec<_> = rows
            .flat_map(|point| {
                let fields = self.fields().iter();
                // The song's start stays where it is.
                let fields = fields.filter(|field| can_type(*point, **field));
                fields.map(|field| (point.spot(), *field))
            })
            .collect();
        let here = cells.iter().position(|cell| *cell == (spot, field))?;
        let next = if back {
            here.checked_sub(1)
        } else {
            here.checked_add(1)
        };
        let (spot, field) = *cells.get(next?)?;
        Some(Editing {
            spot,
            field,
            text: None,
        })
    }

    /// The columns of a row in `rect`: the number, the cells, how it goes on, the eye of a
    /// tempo and the trash can.
    fn columns(&self, rect: Rect) -> Columns {
        let inner = rect.shrink2(vec2(7.0, 0.0));
        let tempo = self.lane.kind == LaneKind::Tempo;
        let (label, eye) = if tempo { (LABEL, BUTTON) } else { (0.0, 0.0) };
        let fixed = NUMBER + BAR + BEAT + VALUE + label + eye + BUTTON;
        let then = (inner.width() - fixed).max(40.0);
        let mut left = inner.left();
        let mut cell = |width: f32| {
            let cell = Rect::from_min_size(pos2(left, inner.top()), vec2(width, inner.height()));
            left += width;
            cell
        };
        let number = cell(NUMBER);
        let [bar, beat, value] = [BAR, BEAT, VALUE].map(&mut cell);
        let then = cell(then);
        let label = cell(label);
        let eye = cell(eye);
        let trash = cell(BUTTON);
        Columns {
            number,
            bar,
            beat,
            value,
            then,
            label,
            eye,
            trash,
        }
    }

    fn header(&self, ui: &mut egui::Ui, lane: &LaneData) {
        let size = vec2(ui.available_width(), table::row_height(ui));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let cells = self.columns(rect.shrink2(vec2(2.0, 0.0)));
        let color = style::tokens(ui).text_weak;
        let mut titles = vec![
            (cells.number, "#"),
            (cells.bar, "Bar"),
            (cells.beat, "Beat"),
            (cells.value, lane.name()),
            (cells.then, "Until the next point"),
        ];
        if lane.open.kind == LaneKind::Tempo {
            titles.push((cells.label, "Label"));
        }
        for (cell, title) in titles {
            paint_text(ui, cell, title, 11.5, color);
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, lane: &LaneData, row: usize, outcome: &mut Outcome) {
        let Some(point) = lane.points.get(row).copied() else {
            return;
        };
        let number = row.saturating_add(1);
        let tokens = style::tokens(ui);
        let size = vec2(ui.available_width(), table::row_height(ui));
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        if response.contains_pointer() {
            ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
        }
        let cells = self.columns(rect);
        let on = lane.jumps_to(point).unwrap_or(point);
        let bar = on.measure.saturating_add(1);
        let click = cell_button(
            ui,
            cells.number,
            ("point_number", row),
            &number.to_string(),
            tokens.text_weak,
            &format!("Go to point {number}"),
        );
        if click
            .on_hover_text(format!("Show bar {bar} in the score"))
            .clicked()
        {
            outcome.go_to = Some(on.measure);
        }
        for &field in self.fields() {
            let (cell, name, hint) = match field {
                Field::Bar => (cells.bar, "Bar", "Click to type the bar"),
                Field::Beat => (
                    cells.beat,
                    "Beat",
                    "Click to type the beat (2.5: halfway through beat 2)",
                ),
                Field::Value => (cells.value, lane.name(), "Click to type the value"),
                Field::Label => (
                    cells.label,
                    "Label",
                    "Click to type what the score writes, such as rit.",
                ),
            };
            let name = format!("{name} of point {number}");
            let shown = match field {
                Field::Value => lane.open.value_text(point.value),
                _ => PointForm::cell(lane, point, field),
            };
            if !can_type(point, field) {
                paint_text(ui, cell, &shown, 12.0, tokens.text_weak);
                continue;
            }
            let here = |edit: &&mut Editing| edit.spot == point.spot() && edit.field == field;
            if self.editing.as_mut().filter(here).is_some() {
                self.type_in(ui, cell, lane, point, field, &name, outcome);
                continue;
            }
            let (text, color) = if shown.is_empty() {
                ("\u{2013}", tokens.text_weak)
            } else {
                (shown.as_str(), tokens.text)
            };
            let id = ("point_cell", row, name.as_str());
            let click = cell_button(ui, cell, id, text, color, &format!("{name}: {shown}"));
            if click.on_hover_text(hint).clicked() {
                self.editing = Some(Editing {
                    spot: point.spot(),
                    field,
                    text: None,
                });
            }
        }
        let then = if point.gradual { MOVES } else { STAYS };
        let short = if point.gradual {
            "Moves gradually"
        } else {
            "Stays"
        };
        let name = format!("Point {number}: {then}");
        let id = ("point_then", row);
        let click = cell_button(ui, cells.then, id, short, tokens.text, &name);
        if click
            .on_hover_text("Click to change between staying and moving gradually")
            .clicked()
        {
            let gradual = !point.gradual;
            outcome.command = Some(lane.set(Point { gradual, ..point }));
        }
        // The first point of a jump is never written.
        if self.lane.kind == LaneKind::Tempo && lane.jumps_to(point).is_none() {
            let mut text = lane.text(point);
            let (icon, tip) = if text.hidden {
                (Icon::EyeOff, "Hidden in the score: click to write it")
            } else {
                (Icon::Eye, "Written in the score: click to hide it")
            };
            let name = format!("Point {number} is written in the score");
            if button(ui, cells.eye, icon, &name, tip).clicked() {
                text.hidden = !text.hidden;
                outcome.command = Some(lane.put_with(Some(point), point, text));
            }
        }
        if !point.is_start() {
            let name = format!("Delete point {number}");
            if button(ui, cells.trash, Icon::Delete, &name, "Delete this point").clicked() {
                outcome.command = Some(lane.take(point));
            }
        }
        let line = rect.bottom() - 0.5;
        ui.painter().hline(
            rect.x_range().shrink(7.0),
            line,
            Stroke::new(1.0, tokens.line.gamma_multiply(0.55)),
        );
    }

    /// The cell being typed in.
    #[allow(clippy::too_many_arguments)]
    fn type_in(
        &mut self,
        ui: &mut egui::Ui,
        cell: Rect,
        lane: &LaneData,
        point: Point,
        field: Field,
        name: &str,
        outcome: &mut Outcome,
    ) {
        let Some(edit) = self.editing.as_mut() else {
            return;
        };
        let fresh = edit.text.is_none();
        let known = PointForm::cell(lane, point, field);
        let text = edit.text.get_or_insert_with(|| known.clone());
        let typed = PointForm::typed(lane, point, field, text);
        let mut input = egui::TextEdit::singleline(text);
        if typed.is_err() {
            input = input.text_color(ui.visuals().warn_fg_color);
        }
        let place = cell.shrink2(vec2(0.0, 2.0)).with_max_x(cell.right() - 8.0);
        let input = ui.put(place, input);
        ui.ctx()
            .accesskit_node_builder(input.id, |node| node.set_label(name));
        if fresh {
            input.request_focus();
            input.scroll_to_me(None);
            style::select_all_text(ui.ctx(), &input, text);
            return;
        }
        // Typed in this frame too.
        let typed = PointForm::typed(lane, point, field, text);
        outcome.problem = typed.as_ref().err().cloned();
        if !input.lost_focus() {
            if !input.has_focus() {
                input.request_focus();
            }
            return;
        }
        let changed = *text != known;
        let (escape, tab, back) = ui.input(|input| {
            let tab = input.key_pressed(egui::Key::Tab);
            let escape = input.key_pressed(egui::Key::Escape);
            (escape, tab, input.modifiers.shift)
        });
        let mut spot = point.spot();
        self.editing = None;
        if let Ok((to, written)) = typed
            && changed
            && !escape
        {
            spot = lane.lands(Some(point), to);
            outcome.command = Some(lane.put_with(Some(point), to, written));
        }
        if tab {
            // On from the row it was in, which may be another one now.
            self.editing = self.beside(lane, point.spot(), field, back).map(|next| {
                let same = next.spot == point.spot();
                Editing {
                    spot: if same { spot } else { next.spot },
                    ..next
                }
            });
        }
    }
}

struct Columns {
    number: Rect,
    bar: Rect,
    beat: Rect,
    value: Rect,
    then: Rect,
    label: Rect,
    eye: Rect,
    trash: Rect,
}

/// Whether `field` of `point` can be changed: the song's start stays where it is.
fn can_type(point: Point, field: Field) -> bool {
    !point.is_start() || matches!(field, Field::Value | Field::Label)
}

fn paint_text(ui: &egui::Ui, cell: Rect, text: &str, size: f32, color: egui::Color32) {
    ui.painter()
        .with_clip_rect(cell.intersect(ui.clip_rect()))
        .text(
            pos2(cell.left(), cell.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(size),
            color,
        );
}

/// A cell that is clicked; `name` is for screen readers.
fn cell_button(
    ui: &egui::Ui,
    cell: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    text: &str,
    color: egui::Color32,
    name: &str,
) -> egui::Response {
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

fn button(ui: &mut egui::Ui, cell: Rect, icon: Icon, name: &str, tip: &str) -> egui::Response {
    ui.put(
        Rect::from_center_size(cell.center(), icons::BUTTON),
        |ui: &mut egui::Ui| icons::button(ui, icon, name, tip),
    )
}

/// The first place from `at` on without a point: `at` itself, or a later bar's start.
fn free_from(lane: &LaneData, at: (usize, u16)) -> Option<(usize, u16)> {
    let taken = |spot: &(usize, u16)| lane.points.iter().any(|point| point.spot() == *spot);
    let later = (at.0.saturating_add(1)..lane.bar_count()).map(|bar| (bar, 0));
    std::iter::once(at).chain(later).find(|spot| !taken(spot))
}

impl GuitarScoreApp {
    /// Draws the table of a lane's points, if it is open.
    pub(in crate::app) fn show_point_table(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(mut window) = tab.point_table.take() else {
            return;
        };
        let cursor = tab.document.editor().cursor();
        let tempos = tab.document.grid().tempos.clone();
        let song = tab.document.song();
        let Some(lane) = LaneData::read(song, &tempos, window.lane) else {
            return;
        };
        let owner = window
            .lane
            .track()
            .and_then(|track| song.track(gscore_model::TrackIndex::new(track)))
            .map(|track| track.name().trim().to_owned())
            .filter(|name| !name.is_empty());
        let owner = owner.unwrap_or_else(|| match window.lane.track() {
            Some(track) => format!("Track {}", track.saturating_add(1)),
            None => "Master".to_owned(),
        });
        let title = format!("{} automation \u{2013} {owner}", lane.name());
        let (cursor_track, cursor_bar) = (cursor.track.get(), cursor.measure.get());
        let at = self.cursor_switch(cursor_track).unwrap_or((cursor_bar, 0));
        let new = free_from(&lane, at);
        let width = if window.lane.kind == LaneKind::Tempo {
            TEMPO_WIDTH
        } else {
            WIDTH
        };
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, vec2(width + 32.0, 400.0)));
        // Asked before the cells are drawn: Escape in one of them only leaves that cell.
        let mut close = style::escape_closes(ctx, egui::Id::unique(WINDOW_ID));
        let mut outcome = Outcome::default();
        egui::Window::new(&title)
            .id(egui::Id::unique(WINDOW_ID))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                close |= style::window_title_bar(ui, &title, &mut window.pos);
                let frame = egui::Frame::new().inner_margin(Margin::symmetric(16, 12));
                frame.show(ui, |ui| {
                    ui.set_width(width);
                    window.header(ui, &lane);
                    table::surface(ui, "point_table", VISIBLE_ROWS, |ui| {
                        for row in 0..lane.points.len() {
                            window.row(ui, &lane, row, &mut outcome);
                        }
                        let Some(spot) = new else {
                            return;
                        };
                        let size = vec2(ui.available_width(), table::row_height(ui));
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        let cell = rect.shrink2(vec2(7.0, 0.0));
                        let color = style::tokens(ui).accent;
                        let id = "add_point";
                        let add = cell_button(ui, cell, id, "+ Add a point", color, "Add a point");
                        let mut point = Point {
                            measure: spot.0,
                            place: spot.1,
                            ..Point::default()
                        };
                        point.value = lane.value_at(point.at());
                        let hint = format!(
                            "At the cursor: bar {}, beat {}",
                            spot.0.saturating_add(1),
                            lane.beat_text(point)
                        );
                        if add.on_hover_text(hint).clicked() {
                            outcome.command = Some(lane.put(None, point));
                            window.editing = Some(Editing {
                                spot,
                                field: Field::Bar,
                                text: None,
                            });
                        }
                    });
                    ui.add_space(6.0);
                    let note = match &outcome.problem {
                        Some(problem) => RichText::new(problem).color(ui.visuals().warn_fg_color),
                        None => RichText::new(
                            "Tab goes to the next cell. Two points on one beat make a jump.",
                        )
                        .weak(),
                    };
                    ui.label(note.small());
                });
            });
        if let Some(tab) = self.tabs.get_mut(self.active)
            && !close
        {
            tab.point_table = Some(window);
        }
        if let Some(command) = outcome.command {
            self.apply_command(command, false);
        }
        if let Some(measure) = outcome.go_to {
            self.move_cursor_to(cursor_track, measure);
        }
    }
}
