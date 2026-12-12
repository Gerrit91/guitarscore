//! The Sync Video window: the linked video large, searched frame by frame, and pinned to a
//! bar and beat typed in. While it is open the video's picture is here (the Video window
//! and the dock make room); syncing sets the video's one offset, as Sync Video Here does.

use egui::{Align2, Color32, FontId, Margin, Pos2, Rect, RichText, vec2};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::media::MediaState;
use super::media_video::{
    FRAME_MICROS, SEEK_JUMP_MICROS, missing_web_view_text, offset_text, video_picker,
};
use super::style;

/// The window's content width, when the screen has room for it.
const CONTENT_WIDTH: f32 = 560.0;
/// One second, a medium step.
const SECOND_MICROS: i64 = 1_000_000;
/// How far the video moves per point the scrub bar is dragged: a frame per three points.
const SCRUB_MICROS_PER_POINT: f64 = FRAME_MICROS as f64 / 3.0;

/// The Sync Video window while it is open.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct VideoSync {
    /// The window's top left corner, once placed.
    pos: Option<Pos2>,
    /// The bar the video's frame is pinned to, zero-based (shown one-based).
    measure: usize,
    /// The beat of that bar (a beat of its time signature), zero-based.
    beat: usize,
    /// Which pass of the bar, zero for its first (a repeated bar).
    pass: usize,
    /// Where the video was when the window's Play started it: Pause returns there.
    played_from: Option<i64>,
    /// The video's time when the scrub bar's drag started.
    scrub_from: Option<i64>,
}

impl GuitarScoreApp {
    /// Opens the Sync Video window at the cursor's bar (it shows the video while open).
    pub(super) fn open_video_sync(&mut self) {
        let measure = self
            .document()
            .map_or(0, |document| document.editor().cursor().measure.get());
        self.video.sync = Some(VideoSync {
            pos: None,
            measure,
            beat: 0,
            pass: 0,
            played_from: None,
            scrub_from: None,
        });
    }

    /// The recording's time of `beat` of the `pass` of `measure` (zero-based), by the sync;
    /// `None` without one, or when the bar is not played that often.
    fn recording_micros_of(&mut self, measure: usize, beat: usize, pass: usize) -> Option<i64> {
        let sequence = self.strip_sequence()?;
        let state = self
            .document()
            .and_then(|d| MediaState::of_song(d.song()))?;
        let span = sequence
            .measures
            .iter()
            .filter(|span| span.measure.get() == measure)
            .nth(pass)?;
        let beat_ticks = u64::from(gscore_play::PPQ)
            .saturating_mul(4)
            .checked_div(u64::from(span.signature.denominator()))?;
        let beat = u64::try_from(beat).ok()?;
        let tick = span
            .start
            .saturating_add(beat.saturating_mul(beat_ticks))
            .min(span.end.saturating_sub(1).max(span.start));
        let lead = i64::try_from(state.lead()).ok()?;
        Some(i64::try_from(sequence.tempo.micros_at(tick)).ok()? - lead)
    }

    /// How many beats bar `measure` has, and how often it is played.
    fn bar_shape(&mut self, measure: usize) -> (usize, usize) {
        let Some(sequence) = self.strip_sequence() else {
            return (1, 1);
        };
        let spans = sequence
            .measures
            .iter()
            .filter(|span| span.measure.get() == measure);
        let beats = spans
            .clone()
            .next()
            .map_or(1, |span| usize::from(span.signature.numerator()).max(1));
        (beats, spans.count().max(1))
    }

    /// The Sync Video window, once a frame while it is open; the picture's place, for the
    /// native player.
    pub(super) fn video_sync_window(
        &mut self,
        ctx: &egui::Context,
        state: &MediaState,
    ) -> Option<Rect> {
        let mut sync = self.video.sync.take()?;
        let measures = self
            .document()
            .map_or(1, |d| d.song().measure_count().max(1));
        sync.measure = sync.measure.min(measures - 1);
        let (beats, passes) = self.bar_shape(sync.measure);
        sync.beat = sync.beat.min(beats - 1);
        sync.pass = sync.pass.min(passes - 1);
        let target = self.recording_micros_of(sync.measure, sync.beat, sync.pass);
        let player_available = self.video.available();
        let status = self
            .video
            .player
            .as_mut()
            .map(|player| player.status())
            .unwrap_or_default();
        let width = CONTENT_WIDTH.min(ctx.content_rect().width() - 2.0 * 8.0 - 2.0 * 16.0 - 2.0);
        let title = "Sync Video";
        let mut pos = Some(sync.pos.unwrap_or_else(|| {
            style::centered_window_pos(ctx, vec2(width + 32.0, width * 9.0 / 16.0 + 260.0))
        }));
        let mut close = false;
        let mut picture = None;
        let mut seek: Option<i64> = None;
        let mut seek_to: Option<i64> = None;
        let mut play = false;
        let mut choose = None;
        let mut moved_bar = false;
        let mut pin = false;
        let mut pin_at_cursor = false;
        let mut back_on_pause = self.video.sync_back_on_pause;
        let offset = state.active_video().map_or(0, |video| video.offset_micros);
        let shown = egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos.unwrap_or_default())
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        if let Some(index) = video_picker(ui, state, width) {
                            choose = Some(index);
                        }
                        // The picture, 16:9 across the window.
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(width, width * 9.0 / 16.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                        let message = if !player_available {
                            Some(missing_web_view_text().to_owned())
                        } else {
                            (!status.error.is_empty()).then(|| status.error.clone())
                        };
                        if let Some(message) = message {
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                message,
                                FontId::proportional(13.0),
                                Color32::LIGHT_GRAY,
                            );
                        }
                        picture = Some(rect);
                        ui.add_space(6.0);
                        // The scrub bar: dragged, the video follows a frame per three
                        // points, from where it was when the drag began.
                        let (bar, response) = ui
                            .allocate_exact_size(vec2(width, 18.0), egui::Sense::click_and_drag());
                        let visuals = ui.style().interact(&response);
                        ui.painter().rect(
                            bar,
                            4.0,
                            ui.visuals().extreme_bg_color,
                            visuals.bg_stroke,
                            egui::StrokeKind::Inside,
                        );
                        let ticks = (bar.width() / 12.0) as usize;
                        for tick in 0..=ticks {
                            let x = bar.left() + tick as f32 * 12.0;
                            let tall = if tick % 5 == 0 { 0.3 } else { 0.18 };
                            ui.painter().line_segment(
                                [
                                    egui::pos2(x, bar.center().y - bar.height() * tall),
                                    egui::pos2(x, bar.center().y + bar.height() * tall),
                                ],
                                visuals.fg_stroke,
                            );
                        }
                        let response = response
                            .on_hover_text("Drag to move the video slowly, a frame at a time");
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label("Scrub the video");
                        });
                        if response.drag_started() {
                            sync.scrub_from = Some(status.micros);
                        }
                        if response.dragged()
                            && let Some(from) = sync.scrub_from
                            && let Some(press) = ui.input(|input| input.pointer.press_origin())
                            && let Some(now) = ui.input(|input| input.pointer.interact_pos())
                        {
                            let moved = f64::from(now.x - press.x) * SCRUB_MICROS_PER_POINT;
                            let target = from.saturating_add(moved.round() as i64).max(0);
                            // A new frame only: the player is not asked for every point.
                            if (target - status.micros).abs() >= FRAME_MICROS / 2 {
                                seek_to = Some(target);
                            }
                        }
                        if response.drag_stopped() {
                            sync.scrub_from = None;
                        }
                        ui.add_space(4.0);
                        // The steps, and Play in the middle.
                        ui.horizontal(|ui| {
                            let steps = [
                                ("−10 s", "Back ten seconds", -SEEK_JUMP_MICROS),
                                ("−1 s", "Back one second", -SECOND_MICROS),
                                ("−5", "Back five frames", -5 * FRAME_MICROS),
                                ("−1", "Back one frame", -FRAME_MICROS),
                            ];
                            let after = [
                                ("+1", "Forward one frame", FRAME_MICROS),
                                ("+5", "Forward five frames", 5 * FRAME_MICROS),
                                ("+1 s", "Forward one second", SECOND_MICROS),
                                ("+10 s", "Forward ten seconds", SEEK_JUMP_MICROS),
                            ];
                            let button_width = 44.0;
                            let used = 8.0 * button_width
                                + icons::BUTTON.x
                                + 8.0 * ui.spacing().item_spacing.x;
                            ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
                            let mut step =
                                |ui: &mut egui::Ui, (text, tip, micros): (&str, &str, i64)| {
                                    let button = ui
                                        .add(
                                            egui::Button::new(text)
                                                .min_size(vec2(button_width, 0.0)),
                                        )
                                        .on_hover_text(tip);
                                    ui.ctx().accesskit_node_builder(button.id, |node| {
                                        node.set_label(tip);
                                    });
                                    if button.clicked() {
                                        seek = Some(micros);
                                    }
                                };
                            for entry in steps {
                                step(ui, entry);
                            }
                            let (icon, label) = if status.playing() {
                                (Icon::Pause, "Pause the video")
                            } else {
                                (Icon::Play, "Play the video")
                            };
                            let tip = if back_on_pause {
                                format!(
                                    "{label} (the score stays where it is); Pause returns \
                                         to where Play started"
                                )
                            } else {
                                format!("{label} (the score stays where it is)")
                            };
                            if icons::toolbar_button(ui, icon, label, &tip).clicked() {
                                play = true;
                            }
                            for entry in after {
                                step(ui, entry);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Video at {}", clock(status.micros)))
                                    .monospace(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.checkbox(&mut back_on_pause, "Back on pause")
                                        .on_hover_text(
                                            "Pause returns the video to where Play started it, to \
                                         hear the same moment again and again",
                                        );
                                },
                            );
                        });
                        ui.separator();
                        // The score's side: the bar and beat this frame is.
                        ui.horizontal(|ui| {
                            ui.label("This frame is bar");
                            let mut bar = sync.measure.saturating_add(1);
                            let field = ui.add(egui::DragValue::new(&mut bar).range(1..=measures));
                            ui.ctx().accesskit_node_builder(field.id, |node| {
                                node.set_label("Bar");
                            });
                            if field.changed() {
                                sync.measure = bar.saturating_sub(1);
                                moved_bar = true;
                            }
                            ui.label("beat");
                            let mut beat = sync.beat.saturating_add(1);
                            let field = ui.add(egui::DragValue::new(&mut beat).range(1..=beats));
                            ui.ctx().accesskit_node_builder(field.id, |node| {
                                node.set_label("Beat");
                            });
                            if field.changed() {
                                sync.beat = beat.saturating_sub(1);
                            }
                            if passes > 1 {
                                ui.label("pass");
                                let mut pass = sync.pass.saturating_add(1);
                                let field =
                                    ui.add(egui::DragValue::new(&mut pass).range(1..=passes));
                                ui.ctx().accesskit_node_builder(field.id, |node| {
                                    node.set_label("Pass");
                                });
                                field.on_hover_text("Which time the bar is played (a repeat)");
                                sync.pass = pass.saturating_sub(1);
                            }
                        });
                        ui.horizontal(|ui| {
                            let can_pin = status.usable() && target.is_some();
                            let button = ui
                                .add_enabled(
                                    can_pin,
                                    egui::Button::new("Sync").min_size(vec2(72.0, 0.0)),
                                )
                                .on_hover_text(
                                    "Put the video's current frame at this bar and beat, as one \
                                     offset (one undo step)",
                                )
                                .on_disabled_hover_text(if target.is_none() {
                                    "The song needs a sync first: its bars placed in the \
                                     recording"
                                } else {
                                    "The video is not ready yet"
                                });
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label("Sync the video to this bar and beat");
                            });
                            if button.clicked() {
                                pin = true;
                            }
                            if ui
                                .add_enabled(status.usable(), egui::Button::new("At the Cursor"))
                                .on_hover_text(
                                    "Put the video's current frame at the score's current place \
                                     instead (Sync Video Here)",
                                )
                                .clicked()
                            {
                                pin_at_cursor = true;
                            }
                            ui.label(RichText::new(offset_text(offset)).small().weak());
                        });
                        ui.label(
                            RichText::new(
                                "Find a moment in the video you can name (a bar's first beat \
                                 is easiest), set its bar and beat, then Sync.",
                            )
                            .small()
                            .weak(),
                        );
                    });
            });
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) && !ctx.text_edit_focused() {
            close = true;
        }
        self.video.sync_back_on_pause = back_on_pause;
        self.video.layer = shown.as_ref().map(|shown| shown.response.layer_id);
        self.video.window = shown.as_ref().map(|shown| shown.response.rect);
        sync.pos = pos;
        if let Some(index) = choose {
            self.choose_video(index);
        }
        if let Some(delta) = seek {
            self.seek_video(delta);
        }
        if let Some(micros) = seek_to
            && let Some(player) = self.video.player.as_mut()
        {
            player.seek(micros);
        }
        if play && let Some(player) = self.video.player.as_mut() {
            if self.playback.state() == gscore_play::PlayState::Playing {
                self.play_pause();
            } else if status.playing() {
                player.call("pause", &[]);
                if back_on_pause && let Some(from) = sync.played_from.take() {
                    player.seek(from);
                }
            } else {
                sync.played_from = Some(status.micros);
                player.call("play", &[]);
            }
        }
        if moved_bar {
            let track = self.tabs.get(self.active).map_or(0, |tab| tab.track);
            self.move_cursor_to(track, sync.measure);
        }
        if pin && let Some(target) = target {
            self.pin_video_at(target);
        }
        if pin_at_cursor {
            self.pin_video_here();
        }
        if close {
            self.video.window = None;
            self.video.layer = None;
            self.video.keys = false;
            return None;
        }
        self.video.sync = Some(sync);
        picture
    }
}

/// `micros` as minutes, seconds and milliseconds.
fn clock(micros: i64) -> String {
    let millis = micros.max(0) / 1000;
    format!(
        "{}:{:02}.{:03}",
        millis / 60_000,
        millis / 1000 % 60,
        millis % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_video_time_reads_to_the_millisecond() {
        assert_eq!(clock(83_456_789), "1:23.456");
        assert_eq!(clock(-5), "0:00.000");
    }
}
