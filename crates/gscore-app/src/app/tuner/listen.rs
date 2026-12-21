//! Desktop tuner listening controls. Entering Listen opens the configured input. An
//! input that goes away (unplugged, busy, silent) is opened again every two seconds
//! until it is back; a refused permission or unusable settings wait for Retry. The same
//! input only: another device would change the level and the sound.

use egui::{Align, Layout, RichText, Sense, Stroke, Ui, pos2, vec2};
use gscore_audio::tuner_input::{Listener, Meter, Monitor};

use super::{GuitarScoreApp, note_name, offsets, style};
use crate::AudioInputSettings;

mod readout;

/// Seconds between attempts to open a lost input again.
const RECONNECT_EVERY: f64 = 2.0;

const MONITOR_HELP: &str = "Unmute to hear your instrument through the selected output. Muting keeps the tuner and level meter active.\n\nStart at low volume. If you’re using a microphone, consider headphones to avoid loud feedback from speakers.";

#[derive(Debug, Default)]
pub(super) struct Listening {
    monitor: Option<Monitor>,
    confirm_monitor: bool,
    session: Option<(Listener, AudioInputSettings)>,
    readout: readout::Readout,
    target: Option<(u8, u8)>,
    error: Option<String>,
    /// The input went away: when the last attempt failed and why.
    lost: Option<(f64, String)>,
    /// Tune with the shown track's capo in place: string targets are raised by its fret.
    with_capo: bool,
}

impl Listening {
    fn stop(&mut self) {
        self.monitor = None;
        self.confirm_monitor = false;
        self.session = None;
        self.readout = readout::Readout::default();
    }

    fn poll(&mut self, ui: &Ui, input: &AudioInputSettings) {
        let now = ui.input(|i| i.time);
        let Some((listener, active)) = &self.session else {
            if self.lost.is_some() {
                ui.ctx().request_repaint_after_secs(RECONNECT_EVERY as f32);
            }
            return;
        };
        if active != input {
            self.stop();
            self.lost = None;
            self.error = Some("Input settings changed.".into());
            return;
        }
        ui.ctx().request_repaint_after_secs(0.033);
        match listener.poll() {
            Ok(meter) => {
                if meter.is_some() {
                    self.lost = None;
                }
                self.readout.update(now, meter);
            }
            Err(stopped) => {
                self.stop();
                if stopped.lost {
                    self.lost = Some((now, stopped.message));
                } else {
                    self.lost = None;
                    self.error = Some(stopped.message);
                }
            }
        }
    }

    /// Whether the input should be opened now: on entering Listen, and every
    /// [`RECONNECT_EVERY`] seconds while it is lost. Errors wait for Retry.
    fn due(&self, now: f64) -> bool {
        self.session.is_none()
            && self.error.is_none()
            && self
                .lost
                .as_ref()
                .is_none_or(|(at, _)| now - at >= RECONNECT_EVERY)
    }

    fn start(&mut self, input: &AudioInputSettings, output_rate: Option<u32>) {
        self.error = None;
        match input.listen(output_rate) {
            Ok(listener) => self.session = Some((listener, input.clone())),
            Err(error) => {
                self.lost = None;
                self.error = Some(error);
            }
        }
    }

    fn monitor_controls(&mut self, ui: &mut Ui, output: Option<&str>) {
        if let Some(error) = self.monitor.as_ref().and_then(Monitor::error) {
            self.error = Some(error.to_owned());
            self.monitor = None;
        }
        let loopback = self
            .session
            .as_ref()
            .and_then(|(_, input)| input.device.as_deref())
            .is_some_and(|id| id.ends_with(".monitor"));
        let mut muted = self.monitor.is_none();
        if ui
            .add_enabled(
                self.readout.meter.is_some() && !loopback,
                style::switch(&mut muted, "Mute monitor"),
            )
            .on_hover_text(MONITOR_HELP)
            .on_disabled_hover_text(MONITOR_HELP)
            .changed()
        {
            self.monitor = None;
            self.error = None;
            self.confirm_monitor = !muted && !self.confirm_monitor;
        }
        let Some((listener, input)) = &self.session else {
            return;
        };
        if loopback {
            ui.label(
                "Speaker loopback selected. Choose a microphone or instrument input in Audio I/O.",
            );
        } else if self.confirm_monitor {
            ui.label("Start at low volume. If you’re using a microphone, consider headphones to avoid loud feedback from speakers.");
            ui.horizontal(|ui| {
                if ui.button("Unmute monitor").clicked() {
                    self.confirm_monitor = false;
                    match listener.monitor(output.map(str::to_owned), input.monitor_level) {
                        Ok(monitor) => self.monitor = Some(monitor),
                        Err(error) => self.error = Some(error),
                    }
                }
                if ui.button("Keep muted").clicked() {
                    self.confirm_monitor = false;
                }
            });
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut GuitarScoreApp,
        strings: &[(u8, u8)],
        capo: u8,
    ) -> bool {
        let input = &app.settings.audio_input;
        let output_rate = app
            .playback
            .device_sample_rate()
            .or(app.playback.sample_rate());
        if input.device.is_some() && self.due(ui.input(|i| i.time)) {
            self.start(input, output_rate);
        }
        self.poll(ui, input);
        // While a lost input is opened again it is not listening yet.
        let active = self.session.is_some() && self.lost.is_none();
        ui.label(
            input
                .name
                .as_deref()
                .or(input.device.as_deref())
                .unwrap_or("No input selected"),
        );
        let mut settings = false;
        ui.horizontal(|ui| {
            let channel = if input.channel == 0 {
                "Mono mix".to_owned()
            } else {
                format!("Channel {}", input.channel)
            };
            ui.label(format!("{channel}   ·   A4 = {} Hz", input.reference_a));
            settings = ui.button("Audio I/O…").clicked();
        });
        if settings {
            self.stop();
            app.open_input_settings();
            return true;
        }
        if self.target.is_some_and(|target| !strings.contains(&target)) {
            self.target = None;
        }
        ui.add_space(5.0);
        let corrections = offsets::values(app, strings);
        let raise = if self.with_capo { capo } else { 0 };
        let target = self.target.and_then(|string| {
            let i = strings.iter().position(|&s| s == string)?;
            Some((
                capoed(string.1, raise),
                corrections.get(i).copied().unwrap_or_default(),
            ))
        });
        display(ui, self.readout.meter, target, active, self.lost.is_some());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.spacing_mut().button_padding.x = 4.0;
            if ui
                .add(egui::Button::new("Chromatic").selected(self.target.is_none()))
                .clicked()
            {
                self.target = None;
            }
            for (i, &(number, pitch)) in strings.iter().enumerate() {
                let target = Some((number, pitch));
                let label = offsets::label(
                    number,
                    capoed(pitch, raise),
                    corrections.get(i).copied().unwrap_or_default(),
                );
                if ui
                    .add(egui::Button::new(label).selected(self.target == target))
                    .clicked()
                {
                    self.target = target;
                }
            }
        });
        if capo > 0 && !strings.is_empty() {
            ui.checkbox(&mut self.with_capo, format!("Capo on fret {capo}"))
                .on_hover_text(format!(
                    "Tune with the capo in place: each string’s target is {capo} \
                     semitones higher. Off: tune the open strings without it."
                ));
        }
        offsets::editor(ui, app, strings);
        let input = &app.settings.audio_input;
        self.monitor_controls(ui, app.playback.output_device());
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if let Some((_, why)) = &self.lost {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{why} Listening resumes when it is back."),
            );
        } else if let Some(meter) = self.readout.meter {
            let mut text = format!("Listening at {} Hz", meter.rate);
            if meter.peak == 0.0 && meter.reading.is_none() {
                text.push_str(" · Check system mic mute and gain");
            }
            if meter.dropped != 0 {
                text.push_str(&format!(" · {} dropped blocks", meter.dropped));
            }
            ui.label(RichText::new(text).weak());
        } else {
            ui.label(RichText::new("Audio stays on this device and is never saved.").weak());
        }
        ui.separator();
        let mut close = false;
        // A full-height footer would retain the space of the expanded offsets.
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), ui.spacing().interact_size.y),
            Layout::right_to_left(Align::Center),
            |ui| {
                close = ui.button("Close").clicked();
                if self.session.is_none() && input.device.is_some() && ui.button("Retry").clicked()
                {
                    ui.ctx().request_repaint();
                    self.lost = None;
                    self.start(input, output_rate);
                }
            },
        );
        close
    }
}

/// An open string's note with a capo on fret `capo`.
fn capoed(pitch: u8, capo: u8) -> u8 {
    pitch.saturating_add(capo).min(127)
}

fn offset(reading: gscore_audio::pitch_detector::Reading, target: Option<(u8, f32)>) -> f32 {
    let (note, cents) = target.unwrap_or((reading.note, 0.0));
    reading.cents + 100.0 * (f32::from(reading.note) - f32::from(note)) - cents
}

#[cfg(test)]
#[path = "listen_tests.rs"]
mod tests;

fn display(ui: &mut Ui, meter: Option<Meter>, target: Option<(u8, f32)>, active: bool, lost: bool) {
    let tokens = style::tokens(ui);
    let reading = meter.and_then(|m| m.reading);
    let cents = reading.map(|r| offset(r, target));
    let title = match reading {
        Some(r) => format!("{}   {:.2} Hz", note_name(r.note), r.frequency),
        None if lost => "Waiting for the input".into(),
        None if !active => "Not listening".into(),
        None if meter.is_none() => "Opening input…".into(),
        None if meter.is_some_and(|m| m.peak > 0.0) => "No clear pitch".into(),
        None => "No signal".into(),
    };
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).size(26.0).strong());
        let detail = match cents {
            Some(c) => {
                let state = if c.abs() <= 3.0 {
                    "In tune"
                } else if c < 0.0 {
                    "Flat"
                } else {
                    "Sharp"
                };
                let goal = target
                    .map(|(p, _)| format!(" for {}", note_name(p)))
                    .unwrap_or_default();
                format!("{state}{goal}   {c:+.1} cents")
            }
            None if lost => "Plug it back in or choose another input in Audio I/O".into(),
            None if !active => "Check your input in Audio I/O or play a reference tone".into(),
            None => "Play one string at a time".into(),
        };
        ui.label(detail);
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, tokens.control);
    let scale = rect.shrink2(vec2(14.0, 5.0));
    for i in 0..=20 {
        let x = scale.left() + scale.width() * (i as f32 / 20.0);
        let height = if i == 10 {
            16.0
        } else if i % 5 == 0 {
            11.0
        } else {
            5.0
        };
        let color = if i == 10 {
            tokens.accent
        } else {
            tokens.text_weak
        };
        painter.line_segment(
            [
                pos2(x, scale.center().y - height),
                pos2(x, scale.center().y + height),
            ],
            Stroke::new(1.5, color),
        );
    }
    if let Some(c) = cents {
        let x = scale.center().x + scale.width() * c.clamp(-50.0, 50.0) / 100.0;
        painter.circle_filled(pos2(x, scale.center().y), 7.0, tokens.accent);
    }
    ui.horizontal(|ui| crate::app::input_level::show(ui, meter.map(|m| m.peak)));
}
