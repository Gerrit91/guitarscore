//! The small window an automation point is typed into: its bar, its beat (2.5 is halfway
//! from beat 2 to 3), its value and how it goes on. So a point can be anywhere, and a tempo
//! or volume exact.

use egui::{Align, Layout, Margin, RichText, vec2};

use super::lane::{LaneData, LaneKind, OpenLane, Point, TempoText};
use super::mixer;
use crate::app::{GuitarScoreApp, style};

/// What is typed of a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Bar,
    Beat,
    Value,
    /// What the score writes at a tempo.
    Label,
}

/// A point being typed.
#[derive(Debug, Clone)]
pub(in crate::app) struct PointForm {
    lane: OpenLane,
    /// The point that is changed; none for a new one.
    from: Option<Point>,
    bar: String,
    beat: String,
    value: String,
    /// The value the window opened with: the text rounds it, so it stays while the text does.
    known: u16,
    gradual: bool,
    /// What the score writes at a tempo.
    text: TempoText,
    /// Whether the first field has been focused yet.
    focused: bool,
    pos: Option<egui::Pos2>,
}

impl PointForm {
    /// The window for the point `from` of `lane`, or for a new one with the values of `at`.
    pub(super) fn new(lane: &LaneData, from: Option<Point>, at: Point) -> Self {
        // The first point of a jump is on the jump's beat, and only there not written.
        let jump = from.and_then(|from| lane.jumps_to(from));
        let on = jump.unwrap_or(at);
        let mut text = lane.text(from.unwrap_or(at));
        text.hidden &= jump.is_none();
        PointForm {
            lane: lane.open,
            from,
            bar: on.measure.saturating_add(1).to_string(),
            beat: lane.beat_text(on),
            value: value_field(lane.open, at.value),
            known: at.value,
            gradual: at.gradual,
            text,
            focused: false,
            pos: None,
        }
    }

    /// What typing `text` into one cell of the table's row for `from` makes of the point.
    pub(super) fn typed(
        lane: &LaneData,
        from: Point,
        field: Field,
        text: &str,
    ) -> Result<(Point, TempoText), String> {
        let mut form = PointForm::new(lane, Some(from), from);
        let cell = match field {
            Field::Bar => &mut form.bar,
            Field::Beat => &mut form.beat,
            Field::Value => &mut form.value,
            Field::Label => &mut form.text.label,
        };
        text.trim().clone_into(cell);
        Ok((form.point(lane)?, form.text))
    }

    /// What the cells of the table's row for `point` hold.
    pub(super) fn cell(lane: &LaneData, point: Point, field: Field) -> String {
        let form = PointForm::new(lane, Some(point), point);
        match field {
            Field::Bar => form.bar,
            Field::Beat => form.beat,
            Field::Value => form.value,
            Field::Label => form.text.label,
        }
    }

    /// The point as typed, or what is wrong with it.
    fn point(&self, lane: &LaneData) -> Result<Point, String> {
        let bars = lane.bar_count();
        let bar = self.bar.trim().parse::<usize>().ok();
        let measure = bar
            .filter(|bar| (1..=bars).contains(bar))
            .and_then(|bar| bar.checked_sub(1))
            .ok_or_else(|| format!("The bar is a number from 1 to {bars}"))?;
        let beats = lane.beats(measure);
        let beat = number(&self.beat).filter(|beat| (1.0..beats + 1.0).contains(beat));
        let beat = beat.ok_or_else(|| {
            format!(
                "The beat goes from 1 to just before {} (2.5 is between 2 and 3)",
                beats + 1.0
            )
        })?;
        Ok(Point {
            measure,
            place: ((beat - 1.0) / beats * 1000.0).round().clamp(0.0, 999.0) as u16,
            value: if self.value == value_field(self.lane, self.known) {
                self.known
            } else {
                parse_value(self.lane, &self.value)?
            },
            gradual: self.gradual,
        })
    }
}

/// A number as typed, also with a decimal comma or the app's own minus sign.
fn number(text: &str) -> Option<f32> {
    let text = text.trim().replace(',', ".").replace('\u{2212}', "-");
    text.parse().ok().filter(|number: &f32| number.is_finite())
}

fn value_field(lane: OpenLane, value: u16) -> String {
    let text = lane.value_text(value);
    text.trim_end_matches(" dB")
        .trim_end_matches(" BPM")
        .to_owned()
}

fn parse_value(lane: OpenLane, text: &str) -> Result<u16, String> {
    let text = text.trim();
    match lane.kind {
        LaneKind::Volume => {
            let silent = text.trim_start_matches(['-', '\u{2212}']) == "∞";
            let db = if silent {
                Some(f32::NEG_INFINITY)
            } else {
                number(text)
            };
            let db = db.ok_or("The volume is in dB, such as −4.0")?;
            Ok(u16::from(mixer::volume_from_db(db, lane.unity())))
        }
        LaneKind::Pan => {
            let upper = text.to_uppercase();
            let side = |prefix: char| upper.strip_prefix(prefix).and_then(number);
            let offset = if upper == "C" {
                Some(0.0)
            } else {
                side('L')
                    .map(|left| -left)
                    .or_else(|| side('R'))
                    .or_else(|| number(&upper))
            };
            offset
                .filter(|offset| (-64.0..=63.0).contains(offset))
                .map(|offset| (offset + 64.0).round() as u16)
                .ok_or_else(|| "The pan is L64 to R63, or C for the middle".to_owned())
        }
        LaneKind::Tempo => number(text)
            .map(f32::round)
            .filter(|tempo| (1.0..=gscore_model::MAX_TEMPO as f32).contains(tempo))
            .map(|tempo| tempo as u16)
            .ok_or_else(|| format!("The tempo is 1 to {} BPM", gscore_model::MAX_TEMPO)),
    }
}

impl GuitarScoreApp {
    /// The window for the point being typed, if there is one.
    pub(in crate::app) fn show_lane_point_window(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(mut form) = tab.lane_point.take() else {
            return;
        };
        let tempos = tab.document.grid().tempos.clone();
        // The track may have gone meanwhile (an undo).
        let Some(lane) = LaneData::read(tab.document.song(), &tempos, form.lane) else {
            return;
        };
        let what = lane.name().to_lowercase();
        let title = match form.from {
            Some(_) => format!("Edit {what} point"),
            None => format!("New {what} point"),
        };
        let width = 300.0;
        let pos = *form
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, vec2(width + 32.0, 250.0)));
        let typed = form.point(&lane);
        let (mut apply, mut cancel) = (false, false);
        egui::Window::new(&title)
            .id(egui::Id::unique("lane_point_window"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                cancel |= style::window_title_bar(ui, &title, &mut form.pos);
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        // The song's start stays where it is.
                        let fixed = form.from.is_some_and(Point::is_start);
                        let unit = match form.lane.kind {
                            LaneKind::Volume => "dB",
                            LaneKind::Pan => "L64 to R63",
                            LaneKind::Tempo => "BPM",
                        };
                        let first = if fixed { 2 } else { 0 };
                        egui::Grid::new("lane_point_fields")
                            .num_columns(3)
                            .spacing(vec2(12.0, 8.0))
                            .show(ui, |ui| {
                                let fields = [
                                    ("Bar", &mut form.bar, "", !fixed),
                                    ("Beat", &mut form.beat, "2.5 is between 2 and 3", !fixed),
                                    (lane.name(), &mut form.value, unit, true),
                                ];
                                for (index, (name, text, hint, enabled)) in
                                    fields.into_iter().enumerate()
                                {
                                    ui.label(name);
                                    let field = egui::TextEdit::singleline(text)
                                        .desired_width(70.0)
                                        .min_size(vec2(78.0, 24.0));
                                    let field = ui.add_enabled(enabled, field);
                                    ui.ctx().accesskit_node_builder(field.id, |node| {
                                        node.set_label(format!("Point {}", name.to_lowercase()));
                                    });
                                    if index == first && !form.focused {
                                        field.request_focus();
                                    }
                                    ui.label(RichText::new(hint).weak());
                                    ui.end_row();
                                }
                                if form.lane.kind == LaneKind::Tempo {
                                    ui.label("Label");
                                    let field = egui::TextEdit::singleline(&mut form.text.label)
                                        .desired_width(70.0)
                                        .min_size(vec2(78.0, 24.0));
                                    let field = ui.add(field);
                                    ui.ctx().accesskit_node_builder(field.id, |node| {
                                        node.set_label("Point label");
                                    });
                                    let hint = "in the score, such as rit.";
                                    ui.label(RichText::new(hint).weak());
                                    ui.end_row();
                                }
                            });
                        form.focused = true;
                        ui.add_space(6.0);
                        ui.radio_value(&mut form.gradual, false, STAYS);
                        ui.radio_value(&mut form.gradual, true, MOVES);
                        if form.lane.kind == LaneKind::Tempo {
                            ui.add_space(4.0);
                            ui.checkbox(&mut form.text.hidden, "Hidden in the score");
                        }
                        ui.add_space(4.0);
                        let problem = typed.as_ref().err().map(String::as_str);
                        let new = typed.as_ref().ok().filter(|_| form.from.is_none());
                        let known = new.and_then(|new| Some((new, lane.known_at(*new)?)));
                        let jumps = known.is_some_and(|(new, known)| new.value != known.value);
                        let note = RichText::new(match problem {
                            Some(problem) => problem,
                            None if jumps => "Jumps here from the point on this beat",
                            None => "",
                        });
                        ui.label(match problem {
                            Some(_) => note.small().color(ui.visuals().warn_fg_color),
                            None => note.small().weak(),
                        });
                        ui.separator();
                        ui.add_space(4.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 30.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let size = vec2(84.0, 28.0);
                                let button = egui::Button::new("Cancel").min_size(size);
                                cancel |= ui.add(button).clicked();
                                let tokens = style::tokens(ui);
                                let name = if form.from.is_some() { "Change" } else { "Add" };
                                let name = RichText::new(name).color(tokens.on_accent);
                                let ok = egui::Button::new(name).fill(tokens.accent).min_size(size);
                                apply |= ui.add_enabled(typed.is_ok(), ok).clicked();
                            },
                        );
                        ui.input(|input| {
                            cancel |= input.key_pressed(egui::Key::Escape);
                            apply |= input.key_pressed(egui::Key::Enter);
                        });
                    });
            });
        if cancel {
            return;
        }
        match typed {
            Ok(point) if apply => {
                let mut text = form.text.clone();
                text.label = text.label.trim().to_owned();
                self.apply_command(lane.put_with(form.from, point, text), false);
            }
            _ => tab.lane_point = Some(form),
        }
    }
}

pub(super) const STAYS: &str = "Stays until the next point";
pub(super) const MOVES: &str = "Moves gradually to the next point";

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::super::lane::LaneOwner;
    use super::*;

    #[test]
    fn values_are_typed_as_they_are_shown() {
        let lane = |owner, kind| OpenLane { owner, kind };
        let volume = lane(LaneOwner::Track(0), LaneKind::Volume);
        for owner in [LaneOwner::Track(0), LaneOwner::Master] {
            for value in 0..=127 {
                let pan = lane(owner, LaneKind::Pan);
                assert_eq!(parse_value(pan, &value_field(pan, value)), Ok(value));
                // The dB shown is rounded: the value may be another one shown alike.
                let volume = lane(owner, LaneKind::Volume);
                let back = parse_value(volume, &value_field(volume, value)).unwrap();
                let shown = [value, back].map(|value| value_field(volume, value));
                assert_eq!(shown[0], shown[1], "{value} became {back}");
            }
        }
        assert_eq!(parse_value(volume, "-4,0"), parse_value(volume, "−4.0"));
        assert_eq!(
            parse_value(lane(LaneOwner::Track(0), LaneKind::Pan), "-20"),
            Ok(44)
        );
        let tempo = lane(LaneOwner::Master, LaneKind::Tempo);
        assert_eq!(parse_value(tempo, &value_field(tempo, 137)), Ok(137));
        for wrong in ["0", "fast", "1001", ""] {
            assert!(parse_value(tempo, wrong).is_err(), "{wrong}");
        }
        assert!(parse_value(volume, "loud").is_err());
    }
}
