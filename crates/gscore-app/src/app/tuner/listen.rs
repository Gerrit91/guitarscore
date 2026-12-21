//! Desktop tuner listening controls and pitch display. Only Start opens an input.

use egui::{Align, Layout, RichText, Sense, Stroke, Ui, pos2, vec2};
use gscore_audio::tuner_input::{Listener, Meter, Monitor};

use super::{GuitarScoreApp, note_name, style};
use crate::AudioInputSettings;

#[derive(Debug, Default)]
pub(super) struct Listening {
    monitor: Option<Monitor>,
    confirm_monitor: bool,
    session: Option<(Listener, AudioInputSettings)>,
    meter: Option<Meter>,
    target: Option<(u8, u8)>,
    error: Option<String>,
}

impl Listening {
    fn stop(&mut self) {
        self.monitor = None;
        self.confirm_monitor = false;
        self.session = None;
        self.meter = None;
    }

    fn poll(&mut self, ui: &Ui, input: &AudioInputSettings) {
        let Some((listener, active)) = &self.session else {
            return;
        };
        if active != input {
            self.stop();
            return;
        }
        ui.ctx().request_repaint_after_secs(0.033);
        match listener.poll() {
            Ok(Some(meter)) => self.meter = Some(meter),
            Ok(None) => {}
            Err(error) => {
                self.stop();
                self.error = Some(error);
            }
        }
    }

    fn start(&mut self, input: &AudioInputSettings, output_rate: Option<u32>) {
        self.error = None;
        match input.listen(output_rate) {
            Ok(listener) => self.session = Some((listener, input.clone())),
            Err(error) => self.error = Some(error),
        }
    }

    fn monitor_controls(&mut self, ui: &mut Ui, output: Option<&str>) {
        if let Some(error) = self.monitor.as_ref().and_then(Monitor::error) {
            self.error = Some(error.to_owned());
            self.monitor = None;
        }
        let Some((listener, input)) = &self.session else {
            let mut muted = true;
            ui.add_enabled(false, style::switch(&mut muted, "Mute monitor"));
            return;
        };
        let loopback = input
            .device
            .as_deref()
            .is_some_and(|id| id.ends_with(".monitor"));
        let mut muted = self.monitor.is_none();
        if ui
            .add_enabled(
                self.meter.is_some() && !loopback,
                style::switch(&mut muted, "Mute monitor"),
            )
            .changed()
        {
            self.monitor = None;
            self.error = None;
            self.confirm_monitor = !muted && !self.confirm_monitor;
        }
        if loopback {
            ui.label("Speaker loopback selected. Choose a microphone in Audio I/O.");
        } else if self.confirm_monitor {
            ui.label("Speakers can feed back into the microphone. Use headphones and start at low volume.");
            ui.horizontal(|ui| {
                if ui.button("Unmute with headphones").clicked() {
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
    ) -> bool {
        self.poll(ui, &app.settings.audio_input);
        let active = self.session.is_some();
        let input = &app.settings.audio_input;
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
            settings = ui.small_button("Audio I/O…").clicked();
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
        display(ui, self.meter, self.target.map(|(_, pitch)| pitch), active);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.spacing_mut().button_padding.x = 4.0;
            if ui
                .add(
                    egui::Button::new("Chromatic")
                        .small()
                        .selected(self.target.is_none()),
                )
                .clicked()
            {
                self.target = None;
            }
            for &(number, pitch) in strings {
                let target = Some((number, pitch));
                let label = format!("{number}: {}", note_name(pitch));
                if ui
                    .add(
                        egui::Button::new(label)
                            .small()
                            .selected(self.target == target),
                    )
                    .clicked()
                {
                    self.target = target;
                }
            }
        });
        self.monitor_controls(ui, app.playback.output_device());
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if let Some(meter) = self.meter {
            let mut text = format!("Listening at {} Hz", meter.rate);
            if meter.peak == 0.0 {
                text.push_str(" · Check system mic mute and gain");
            }
            if meter.dropped != 0 {
                text.push_str(&format!(" · {} dropped blocks", meter.dropped));
            }
            ui.label(RichText::new(text).weak());
        } else if input.device.is_none() {
            ui.label(RichText::new("Choose an input in Audio I/O settings.").weak());
        } else {
            ui.label(RichText::new("Audio stays on this device and is never saved.").weak());
        }
        ui.separator();
        let mut close = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = ui.button("Close").clicked();
            let label = if active {
                "Stop listening"
            } else {
                "Start listening"
            };
            let tokens = style::tokens(ui);
            let button = egui::Button::new(RichText::new(label).color(tokens.on_accent))
                .fill(tokens.accent)
                .min_size(vec2(120.0, 28.0));
            if ui.add_enabled(input.device.is_some(), button).clicked() {
                ui.ctx().request_repaint();
                if active {
                    self.stop();
                } else {
                    self.start(
                        input,
                        app.playback
                            .device_sample_rate()
                            .or(app.playback.sample_rate()),
                    );
                }
            }
        });
        close
    }
}

fn offset(reading: gscore_audio::pitch_detector::Reading, target: Option<u8>) -> f32 {
    reading.cents + 100.0 * (f32::from(reading.note) - f32::from(target.unwrap_or(reading.note)))
}

#[cfg(test)]
#[path = "listen_tests.rs"]
mod tests;

fn display(ui: &mut Ui, meter: Option<Meter>, target: Option<u8>, active: bool) {
    let tokens = style::tokens(ui);
    let reading = meter.and_then(|m| m.reading);
    let cents = reading.map(|r| offset(r, target));
    let title = match reading {
        Some(r) => format!("{}   {:.2} Hz", note_name(r.note), r.frequency),
        None if !active => "Ready".into(),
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
                    .map(|p| format!(" for {}", note_name(p)))
                    .unwrap_or_default();
                format!("{state}{goal}   {c:+.1} cents")
            }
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
