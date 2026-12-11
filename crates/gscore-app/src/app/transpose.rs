//! The transpose window: transposes the whole song or only the shown track. It can change
//! the instruments' tunings (the fret numbers and the tablature stay, so the same
//! fingerings sound lower or higher), move the notes themselves on the fretboard ("change
//! the fingerings"), or only move the sound like the toolbar's tuning fork.

use egui::{
    Align, Align2, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, pos2, vec2,
};
use gscore_edit::{Command, pitch_name};
use gscore_model::{MAX_TRANSPOSE, TrackIndex};

use super::GuitarScoreApp;
use super::shape_editor::Outcome;
use super::style;

/// The window's content width and height.
const WIDTH: f32 = 420.0;
const HEIGHT: f32 = 450.0;

/// What the window transposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// The whole song.
    Song,
    /// Only the track the panels show.
    Track,
}

/// What moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The instruments' open strings: the same fret numbers sound higher or lower.
    Tunings,
    /// The notes themselves, re-fingered onto the strings.
    Fingerings,
    /// Only what it sounds like (the tuning fork): nothing written changes.
    Sound,
}

/// The open transpose window.
#[derive(Debug)]
pub(super) struct TransposeWindow {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<Pos2>,
    /// How far to transpose, in semitones.
    semitones: i32,
    scope: Scope,
    mode: Mode,
    /// Why the last Transpose click did nothing, if it did nothing.
    error: Option<String>,
}

impl Default for TransposeWindow {
    fn default() -> Self {
        TransposeWindow {
            pos: None,
            semitones: 0,
            scope: Scope::Song,
            mode: Mode::Tunings,
            error: None,
        }
    }
}

impl GuitarScoreApp {
    /// Opens the transpose window (or brings it up again).
    pub(super) fn open_transpose(&mut self) {
        if self.transpose.is_none() {
            self.transpose = Some(TransposeWindow::default());
        }
    }

    /// The transpose window, while it is open.
    pub(super) fn show_transpose(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.transpose.take() else {
            return;
        };
        // The shown track, for the track scope.
        let track = self.tabs.get(self.active).map(|tab| tab.track);
        let track_name = self
            .tabs
            .get(self.active)
            .and_then(|tab| {
                let name = tab
                    .document
                    .song()
                    .track(TrackIndex::new(tab.track))
                    .map(|track| track.name().trim().to_owned())
                    .unwrap_or_default();
                (!name.is_empty()).then_some(name)
            })
            .unwrap_or_else(|| "the shown track".to_owned());
        // The shown track's open strings, lowest first, for the picture.
        let tuning: Vec<u8> = self
            .tabs
            .get(self.active)
            .and_then(|tab| {
                let view = tab.document.song().track(TrackIndex::new(tab.track))?;
                if view.is_percussion() {
                    return None;
                }
                let mut strings = view.note_tuning().ok().flatten()?;
                strings.sort_by_key(|string| std::cmp::Reverse(string.string.get()));
                Some(strings.iter().map(|string| string.pitch.get()).collect())
            })
            .unwrap_or_default();
        let title = "Transpose";
        let size = vec2(WIDTH + 32.0, HEIGHT);
        let pos = *window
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
                if style::window_title_bar(ui, title, &mut window.pos) {
                    outcome = Outcome::Cancel;
                }
                style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    let tokens = style::tokens(ui);
                    ui.label(
                        RichText::new("Transpose by")
                            .color(tokens.text_weak)
                            .size(12.0),
                    );
                    ui.horizontal(|ui| {
                        let lower = ui.add_enabled(
                            window.semitones > -MAX_TRANSPOSE,
                            egui::Button::new("−").min_size(vec2(28.0, 24.0)),
                        );
                        ui.ctx().accesskit_node_builder(lower.id, |node| {
                            node.set_label("A semitone lower");
                        });
                        if lower.on_hover_text("A semitone lower").clicked() {
                            window.semitones = window.semitones.saturating_sub(1);
                        }
                        let value = ui.add_sized(
                            vec2(56.0, 24.0),
                            egui::Label::new(
                                RichText::new(step_value(window.semitones))
                                    .size(16.0)
                                    .strong(),
                            ),
                        );
                        ui.ctx().accesskit_node_builder(value.id, |node| {
                            node.set_label(format!(
                                "Transposition: {}",
                                step_text(window.semitones)
                            ));
                        });
                        let higher = ui.add_enabled(
                            window.semitones < MAX_TRANSPOSE,
                            egui::Button::new("+").min_size(vec2(28.0, 24.0)),
                        );
                        ui.ctx().accesskit_node_builder(higher.id, |node| {
                            node.set_label("A semitone higher");
                        });
                        if higher.on_hover_text("A semitone higher").clicked() {
                            window.semitones = window.semitones.saturating_add(1);
                        }
                        ui.label(
                            RichText::new(match window.semitones {
                                0 => "no change yet".to_owned(),
                                1 => "a semitone up".to_owned(),
                                -1 => "a semitone down".to_owned(),
                                12 => "an octave up".to_owned(),
                                -12 => "an octave down".to_owned(),
                                step if step > 0 => format!("{step} semitones up"),
                                step => format!("{} semitones down", step.saturating_neg()),
                            })
                            .color(tokens.text_weak)
                            .size(12.0),
                        );
                    });
                    ui.add_space(8.0);
                    picture(ui, &tuning, window.semitones, window.mode);
                    ui.add_space(6.0);
                    ui.radio_value(&mut window.scope, Scope::Song, "The whole song");
                    ui.radio_value(
                        &mut window.scope,
                        Scope::Track,
                        format!("Only {track_name}"),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("What to transpose")
                            .color(tokens.text_weak)
                            .size(12.0),
                    );
                    ui.radio_value(&mut window.mode, Mode::Tunings, "Change the tunings")
                        .on_hover_text(
                            "Changes every instrument's open strings: the fret numbers and \
                             the tablature stay, so the same fingerings sound lower or higher \
                             (E standard to Eb standard, say). Voice, piano and synth tracks \
                             have their notes moved instead; the whole song's key signatures \
                             move too.",
                        );
                    ui.radio_value(&mut window.mode, Mode::Fingerings, "Change the fingerings")
                        .on_hover_text(
                            "Moves the notes themselves on the fretboard, re-fingered onto the \
                             strings, so the tablature shows the new pitches.",
                        );
                    ui.radio_value(&mut window.mode, Mode::Sound, "Only the sound")
                        .on_hover_text(
                            "Plays the song higher or lower without changing anything written: \
                             the notes, the tablature and the score stay as they are. It moves \
                             no instrument and is not saved to the file.",
                        );
                    if let Some(error) = &window.error {
                        ui.add_space(4.0);
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    ui.add_space(8.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let button =
                                |text: &str| egui::Button::new(text).min_size(vec2(96.0, 28.0));
                            if ui.add(button("Cancel")).clicked() {
                                outcome = Outcome::Cancel;
                            }
                            let ready = window.semitones != 0;
                            let tokens = style::tokens(ui);
                            let apply = egui::Button::new(
                                RichText::new("Transpose").color(tokens.on_accent),
                            )
                            .fill(tokens.accent)
                            .min_size(vec2(96.0, 28.0));
                            let apply = ui
                                .add_enabled(ready, apply)
                                .on_disabled_hover_text("Choose how far to transpose first");
                            ui.ctx().accesskit_node_builder(apply.id, |node| {
                                node.set_label("Apply the transposition");
                            });
                            let clicked = apply.clicked();
                            if clicked
                                && apply_transpose(
                                    self,
                                    window.scope,
                                    track,
                                    window.semitones,
                                    window.mode,
                                    &mut window.error,
                                )
                            {
                                outcome = Outcome::Apply;
                            }
                        },
                    );
                    if outcome == Outcome::Open {
                        ui.input(|input| {
                            if input.key_pressed(egui::Key::Escape) {
                                outcome = Outcome::Cancel;
                            }
                        });
                    }
                });
            });
        if outcome == Outcome::Open {
            self.transpose = Some(window);
        }
    }
}

/// Runs the transposition the window asks for; `true` when it was applied (the window then
/// closes), `false` with the reason in `error` when it could not be.
fn apply_transpose(
    app: &mut GuitarScoreApp,
    scope: Scope,
    track: Option<usize>,
    semitones: i32,
    mode: Mode,
    error: &mut Option<String>,
) -> bool {
    let Some(tab) = app.tabs.get_mut(app.active) else {
        *error = Some("no song is open".to_owned());
        return false;
    };
    let at = TrackIndex::new(track.unwrap_or(tab.track));
    let command = match (mode, scope) {
        (Mode::Tunings, Scope::Track) => Command::TransposeTunings {
            track: Some(at),
            semitones,
        },
        (Mode::Tunings, Scope::Song) => Command::TransposeTunings {
            track: None,
            semitones,
        },
        (Mode::Fingerings, Scope::Track) => Command::TransposeNotes {
            track: Some(at),
            semitones,
        },
        (Mode::Fingerings, Scope::Song) => Command::TransposeNotes {
            track: None,
            semitones,
        },
        (Mode::Sound, Scope::Track) => Command::TransposeTrack {
            track: at,
            semitones,
        },
        (Mode::Sound, Scope::Song) => Command::TransposeSong { semitones },
    };
    let _ = tab;
    match app.run_command_from_window(command) {
        Ok(()) => {
            let what = match (mode, scope) {
                (Mode::Tunings, Scope::Song) => "Changed the song's tunings",
                (Mode::Tunings, Scope::Track) => "Changed the track's tuning",
                (Mode::Fingerings, Scope::Song) => "Moved every track's notes",
                (Mode::Fingerings, Scope::Track) => "Moved the track's notes",
                (Mode::Sound, Scope::Song) => "Transposed the song",
                (Mode::Sound, Scope::Track) => "Transposed the track",
            };
            app.status = Some(format!("{what} {}", step_text(semitones)));
            true
        }
        Err(failure) => {
            *error = Some(failure);
            false
        }
    }
}

/// The value in the middle of the window: "0", "+3", "−12".
fn step_value(semitones: i32) -> String {
    match semitones {
        0 => "0".to_owned(),
        step if step > 0 => format!("+{step}"),
        step => format!("-{}", step.saturating_neg()),
    }
}

/// "up 3 semitones", "down an octave".
fn step_text(semitones: i32) -> String {
    match semitones {
        12 => "up an octave".to_owned(),
        -12 => "down an octave".to_owned(),
        1 => "up a semitone".to_owned(),
        -1 => "down a semitone".to_owned(),
        step if step > 0 => format!("up {step} semitones"),
        step => format!("down {} semitones", step.saturating_neg()),
    }
}

/// Whether a pitch is a black key.
fn black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// A pitch's name without its octave: "D#".
fn letter(pitch: u8) -> String {
    pitch_name(pitch)
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '-')
        .to_owned()
}

/// The transposition drawn: a keyboard from an octave below the shown track's lowest open
/// string to an octave above, with that note and the note it becomes joined by an arrow;
/// under it, for new tunings, the open strings before and after.
fn picture(ui: &mut egui::Ui, tuning: &[u8], semitones: i32, mode: Mode) {
    let tokens = style::tokens(ui);
    // The lowest open string, E2 on a track with none (drums, piano).
    let from = tuning.first().copied().unwrap_or(40);
    let to = u8::try_from(i32::from(from).saturating_add(semitones)).unwrap_or(from);
    // C an octave below to B an octave above: every transposition fits, and the keyboard
    // never moves while the value changes.
    let low = from.saturating_sub(12) / 12 * 12;
    let high = (from.saturating_add(12) / 12 * 12).saturating_add(11);
    let whites: Vec<u8> = (low..=high).filter(|pitch| !black(*pitch)).collect();
    let arc_room = 26.0;
    let keys_height = 54.0;
    let names = 14.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), arc_room + keys_height + names),
        Sense::hover(),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!(
            "Keyboard: {} becomes {}",
            pitch_name(from),
            pitch_name(to)
        ));
    });
    let painter = ui.painter_at(rect);
    let key_w = rect.width() / whites.len() as f32;
    let top = rect.top() + arc_room;
    let bottom = top + keys_height;
    // A pitch's key: its rect and whether it is black.
    let key = |pitch: u8| -> Option<Rect> {
        if black(pitch) {
            let below = whites
                .iter()
                .position(|white| *white == pitch.saturating_sub(1))?;
            let x = rect.left() + key_w * (below as f32 + 1.0);
            Some(Rect::from_min_max(
                pos2(x - key_w * 0.32, top),
                pos2(x + key_w * 0.32, top + keys_height * 0.6),
            ))
        } else {
            let index = whites.iter().position(|white| *white == pitch)?;
            let x = rect.left() + key_w * index as f32;
            Some(Rect::from_min_max(pos2(x, top), pos2(x + key_w, bottom)))
        }
    };
    let fill_of = |pitch: u8, base: egui::Color32| {
        if semitones != 0 && pitch == to {
            tokens.accent
        } else if pitch == from {
            tokens.text_weak
        } else {
            base
        }
    };
    let white_key = egui::Color32::from_gray(0xd8);
    let black_key = egui::Color32::from_gray(0x2a);
    for pitch in whites.iter().copied() {
        if let Some(r) = key(pitch) {
            painter.rect(
                r.shrink2(vec2(0.5, 0.0)),
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 2,
                    se: 2,
                },
                fill_of(pitch, white_key),
                Stroke::new(1.0, tokens.line),
                StrokeKind::Inside,
            );
        }
    }
    for pitch in (low..=high).filter(|pitch| black(*pitch)) {
        if let Some(r) = key(pitch) {
            painter.rect_filled(
                r,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: 2,
                    se: 2,
                },
                fill_of(pitch, black_key),
            );
        }
    }
    // The note names under the two keys (one, while there is no change), pushed apart
    // when the keys are close.
    if let Some(a) = key(from) {
        let mut from_x = a.center().x;
        let mut to_x = key(to).map_or(from_x, |b| b.center().x);
        let gap = 34.0;
        if semitones != 0 && (to_x - from_x).abs() < gap {
            let middle = (from_x + to_x) / 2.0;
            let sign = if to_x >= from_x { 1.0 } else { -1.0 };
            from_x = middle - sign * gap / 2.0;
            to_x = middle + sign * gap / 2.0;
        }
        let name = |x: f32, pitch: u8, color: egui::Color32| {
            painter.text(
                pos2(x, bottom + 2.0),
                Align2::CENTER_TOP,
                pitch_name(pitch),
                FontId::proportional(11.0),
                color,
            );
        };
        name(from_x, from, tokens.text_weak);
        if semitones != 0 {
            name(to_x, to, tokens.accent);
        }
    }
    // The arrow from the note to the one it becomes, arching over the keys.
    if semitones != 0
        && let (Some(a), Some(b)) = (key(from), key(to))
    {
        let start = pos2(a.center().x, top - 3.0);
        let end = pos2(b.center().x, top - 3.0);
        // Higher for a longer way, never so flat or so steep it curls.
        let distance = (end.x - start.x).abs();
        let lift = (6.0 + distance * 0.12)
            .min(arc_room - 6.0)
            .min(distance * 0.6);
        let control = pos2((start.x + end.x) / 2.0, top - 3.0 - lift * 2.0);
        let stroke = Stroke::new(1.5, tokens.accent);
        painter.add(Shape::QuadraticBezier(
            egui::epaint::QuadraticBezierShape::from_points_stroke(
                [start, control, end],
                false,
                egui::Color32::TRANSPARENT,
                stroke,
            ),
        ));
        // The head points along the curve's end.
        let direction = (end - control).normalized();
        let side = vec2(-direction.y, direction.x);
        painter.add(Shape::convex_polygon(
            vec![
                end,
                end - direction * 6.0 + side * 3.0,
                end - direction * 6.0 - side * 3.0,
            ],
            tokens.accent,
            Stroke::NONE,
        ));
    }

    // What becomes of the open strings.
    if tuning.is_empty() {
        return;
    }
    let before: Vec<String> = tuning.iter().map(|pitch| letter(*pitch)).collect();
    let before = before.join(" ");
    let after = (mode == Mode::Tunings && semitones != 0).then(|| {
        let after: Vec<String> = tuning
            .iter()
            .map(|pitch| {
                u8::try_from(i32::from(*pitch).saturating_add(semitones))
                    .map_or_else(|_| "?".to_owned(), letter)
            })
            .collect();
        after.join(" ")
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Tuning").color(tokens.text_weak).size(12.0));
        ui.label(RichText::new(before).monospace());
        match (after, mode) {
            (Some(after), _) => {
                // The font has no arrow glyph: drawn.
                let (arrow, _) = ui.allocate_exact_size(vec2(18.0, 12.0), Sense::hover());
                let (left, right) = (arrow.left_center(), arrow.right_center());
                ui.painter().line_segment(
                    [left, right - vec2(2.0, 0.0)],
                    Stroke::new(1.5, tokens.accent),
                );
                ui.painter().add(Shape::convex_polygon(
                    vec![right, right - vec2(6.0, 3.5), right - vec2(6.0, -3.5)],
                    tokens.accent,
                    Stroke::NONE,
                ));
                ui.label(RichText::new(after).monospace().color(tokens.accent));
            }
            (None, Mode::Fingerings) if semitones != 0 => {
                ui.label(
                    RichText::new("stays; the notes move to other frets")
                        .color(tokens.text_weak)
                        .size(12.0),
                );
            }
            (None, Mode::Sound) if semitones != 0 => {
                ui.label(
                    RichText::new("stays; only the sound moves")
                        .color(tokens.text_weak)
                        .size(12.0),
                );
            }
            _ => {}
        }
    });
}
