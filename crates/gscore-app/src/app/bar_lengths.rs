//! Tools › Fill bars with rests…: the bars that are too short or too long for their time
//! signature, and what would be done to each. A click on one goes there; one button makes those
//! right that rests can make right (one `fix_bars` edit, one undo step).

use egui::{Align, Color32, Layout, Margin, Pos2, Rect, RichText, Sense, Vec2, vec2};
use gscore_edit::{Command, Selection, wrong_bars};
use gscore_model::{BeatPosition, MeasureIndex, Song, WrongBar};

use super::GuitarScoreApp;
use super::palm_mutes::{count, selection_text, track_name, whole_track};
use super::shape_editor::Outcome;
use super::style;
use super::toolbar::beats_text;

/// The window's content width and the height of the list and of one row.
const WIDTH: f32 = 520.0;
const LIST: f32 = 184.0;
const ROW: f32 = 26.0;

/// A bar rests can make right, and one whose notes are too long.
const FIXABLE: Color32 = Color32::from_rgb(0xE6, 0x7E, 0x14);
const TOO_LONG: Color32 = Color32::from_rgb(0xD8, 0x2C, 0x3A);

/// Which bars are looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Selection,
    Track,
    Song,
}

/// The open window.
#[derive(Debug)]
pub(super) struct BarLengthsWindow {
    /// Where the window is; `None` until its first frame.
    pos: Option<Pos2>,
    scope: Scope,
    error: Option<String>,
    /// The wrong bars, found once per change of the song or the range.
    found: Option<((u64, Selection), Vec<WrongBar>)>,
}

/// Every bar of every track.
fn whole_song(song: &Song) -> Selection {
    Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(song.measure_count().saturating_sub(1)),
        track: None,
    }
}

/// The right edge under the toolbar, so the bars gone to stay in sight.
fn at_the_side(ctx: &egui::Context, size: Vec2) -> Pos2 {
    let screen = ctx.content_rect();
    let left = (screen.right() - size.x - 12.0).max(screen.left());
    Pos2::new(left, screen.top() + 80.0)
}

/// What is wrong with a bar: "0.5 beats missing", "1 beat too many".
fn problem_text(bar: &WrongBar) -> String {
    let parts = u128::from(bar.actual.denominator()).max(1);
    let has = u128::from(bar.actual.numerator()) * u128::from(bar.signature.denominator());
    let wants = u128::from(bar.signature.numerator()) * parts;
    let beats = beats_text(has.abs_diff(wants), parts);
    let noun = if beats == "1" { "beat" } else { "beats" };
    let what = if bar.is_too_long() {
        "too many"
    } else {
        "missing"
    };
    format!("{beats} {noun} {what}")
}

/// What the button does to a bar, or what is left to do by hand.
fn remedy_text(bar: &WrongBar) -> &'static str {
    match (bar.is_too_long(), bar.can_fix()) {
        (false, true) => "adds rests",
        (true, true) => "removes rests",
        (true, false) => "shorten the notes yourself",
        (false, false) => "fill it yourself",
    }
}

/// "Lead guitar, voice 2", as far as it takes to tell where the bar is.
fn place_text(song: &Song, at: BeatPosition) -> String {
    let mut text = track_name(song, at.track);
    let staves = song.track(at.track).map_or(1, |track| track.staff_count());
    if staves > 1 {
        text.push_str(&format!(", staff {}", at.staff.get() + 1));
    }
    if at.voice.get() > 0 {
        text.push_str(&format!(", voice {}", at.voice.get() + 1));
    }
    text
}

/// One wrong bar; whether it was clicked.
fn row(ui: &mut egui::Ui, song: &Song, bar: &WrongBar, here: bool) -> bool {
    let tokens = style::tokens(ui);
    let size = Vec2::new(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let place = place_text(song, bar.at);
    let (problem, remedy) = (problem_text(bar), remedy_text(bar));
    let number = format!("Bar {}", bar.at.measure.get() + 1);
    response.widget_info(|| {
        let text = format!("{number}, {place}. {problem}: {remedy}");
        egui::WidgetInfo::selected(egui::Role::Button, true, here, text)
    });
    if here || response.hovered() {
        let ink = tokens.accent.gamma_multiply(if here { 0.22 } else { 0.10 });
        ui.painter().rect_filled(rect, 4.0, ink);
    }
    let color = if bar.can_fix() { FIXABLE } else { TOO_LONG };
    let dot = Pos2::new(rect.left() + 12.0, rect.center().y);
    ui.painter().circle_filled(dot, 4.0, color);
    let font = egui::FontId::proportional(13.0);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let text = |left: f32, right: f32, text: String, ink: Color32| {
        let area = Rect::from_x_y_ranges(left..=right, rect.y_range());
        painter
            .with_clip_rect(area.intersect(painter.clip_rect()))
            .text(
                Pos2::new(left, rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                font.clone(),
                ink,
            );
    };
    let remedies = rect.right() - 168.0;
    let problems = remedies - 128.0;
    text(rect.left() + 24.0, rect.left() + 84.0, number, tokens.text);
    text(rect.left() + 84.0, problems - 8.0, place, tokens.text);
    text(problems, remedies - 8.0, problem, tokens.text);
    text(remedies, rect.right(), remedy.to_owned(), tokens.text_weak);
    response.clicked()
}

impl GuitarScoreApp {
    /// Opens the window to fill bars with rests (or brings it up again).
    pub(super) fn open_bar_lengths(&mut self) {
        if self.bar_lengths.is_some() {
            return;
        }
        let selected = self
            .document()
            .is_some_and(|document| document.editor().selection().is_some());
        self.bar_lengths = Some(BarLengthsWindow {
            pos: None,
            scope: if selected {
                Scope::Selection
            } else {
                Scope::Song
            },
            error: None,
            found: None,
        });
    }

    /// Moves the cursor to the first beat of `at`'s bar, in its voice.
    fn go_to_voice(&mut self, at: BeatPosition) {
        self.place_cursor_at(at.track.get(), at.measure.get());
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let editor = tab.document.editor_mut();
            let cursor = gscore_edit::Cursor {
                staff: at.staff,
                voice: at.voice,
                ..editor.cursor()
            };
            editor.set_cursor(cursor);
        }
    }

    /// The window to fill bars with rests, while it is open.
    pub(super) fn show_bar_lengths(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.bar_lengths.take() else {
            return;
        };
        let Some(document) = self.document() else {
            // The song was closed: the window goes with it.
            return;
        };
        let song = document.song();
        let editor = document.editor();
        let selection = editor.selection();
        let cursor = editor.cursor();
        if selection.is_none() && window.scope == Scope::Selection {
            window.scope = Scope::Song;
        }
        let range = match (window.scope, selection) {
            (Scope::Selection, Some(selection)) => selection,
            (Scope::Track, _) => whole_track(song, cursor.track),
            _ => whole_song(song),
        };
        let key = (editor.revision(), range);
        if window.found.as_ref().is_none_or(|(old, _)| *old != key) {
            window.found = Some((key, wrong_bars(song, range)));
        }
        let bars = window.found.as_ref().map_or(&[][..], |(_, bars)| bars);
        let fixable = bars.iter().filter(|bar| bar.can_fix()).count();
        let track = track_name(song, cursor.track);

        // Bars are only filled, or also lose rests.
        let shortens = bars.iter().any(|bar| bar.can_fix() && bar.is_too_long());
        let title = "Fill bars with rests";
        let size = vec2(WIDTH + 34.0, 446.0);
        let pos = *window.pos.get_or_insert_with(|| at_the_side(ctx, size));
        let mut scope = window.scope;
        let mut outcome = Outcome::Open;
        let mut goal = None;
        let mut fix = false;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    outcome = Outcome::Cancel;
                }
                style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    let tokens = style::tokens(ui);
                    let weak =
                        |text: String| RichText::new(text).color(tokens.text_weak).size(12.0);
                    ui.label(
                        "Finds bars with too few or too many beats for their time signature. \
                         Missing rests are added at the end of the bar, extra ones there are \
                         removed. Your notes are not changed.",
                    );
                    ui.add_space(8.0);
                    ui.label(weak("Bars in".to_owned()));
                    ui.add_enabled_ui(selection.is_some(), |ui| {
                        let text = selection.map_or_else(
                            || "The selection (nothing selected)".to_owned(),
                            selection_text,
                        );
                        ui.radio_value(&mut scope, Scope::Selection, text);
                    });
                    ui.radio_value(&mut scope, Scope::Track, format!("The whole of {track}"));
                    ui.radio_value(&mut scope, Scope::Song, "The whole song");
                    ui.add_space(8.0);
                    let summary = if bars.is_empty() {
                        "Every bar has the beats its time signature asks for.".to_owned()
                    } else {
                        let wrong = count(
                            bars.len(),
                            "bar has too few or too many beats",
                            "bars have too few or too many beats",
                        );
                        format!("{wrong}. Click one to go there.")
                    };
                    ui.label(RichText::new(summary).strong());
                    ui.add_space(4.0);
                    // Always as high, so the window keeps its size.
                    egui::ScrollArea::vertical()
                        .max_height(LIST)
                        .min_scrolled_height(LIST)
                        .auto_shrink([false, false])
                        .show_rows(ui, ROW, bars.len(), |ui, rows| {
                            for bar in bars.get(rows).unwrap_or_default() {
                                let at = bar.at;
                                let here = (at.track, at.staff, at.measure, at.voice)
                                    == (cursor.track, cursor.staff, cursor.measure, cursor.voice);
                                if row(ui, song, bar, here) {
                                    goal = Some(at);
                                }
                            }
                        });
                    if let Some(error) = &window.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.add_space(4.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let close = egui::Button::new("Close").min_size(vec2(96.0, 28.0));
                            if ui.add(close).clicked() {
                                outcome = Outcome::Cancel;
                            }
                            let verb = if shortens { "Fix" } else { "Fill" };
                            let text = if fixable == 0 {
                                "Fill with rests".to_owned()
                            } else {
                                format!("{verb} {}", count(fixable, "bar", "bars"))
                            };
                            let button =
                                egui::Button::new(RichText::new(text).color(tokens.on_accent))
                                    .fill(tokens.accent)
                                    .min_size(vec2(96.0, 28.0));
                            fix = ui
                                .add_enabled(fixable > 0, button)
                                .on_disabled_hover_text("No bar that rests can make right")
                                .clicked();
                        },
                    );
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        outcome = Outcome::Cancel;
                    }
                });
            });
        if scope != window.scope {
            window.scope = scope;
            window.error = None;
            ctx.request_repaint();
        }
        if let Some(at) = goal {
            self.go_to_voice(at);
            ctx.request_repaint();
        }
        if fix {
            match self.run_command_from_window(Command::FixBars { range }) {
                Ok(()) => {
                    window.error = None;
                    let done = if shortens { "Fixed" } else { "Filled" };
                    self.status = Some(format!(
                        "{done} {} with rests",
                        count(fixable, "bar", "bars")
                    ));
                }
                Err(error) => window.error = Some(error),
            }
            ctx.request_repaint();
        }
        if outcome == Outcome::Open {
            self.bar_lengths = Some(window);
        }
    }
}
