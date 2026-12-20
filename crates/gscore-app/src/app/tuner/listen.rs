//! Desktop tuner listening controls and pitch display. Only Start opens an input.

use egui::{Align, Layout, RichText, Sense, Stroke, Ui, pos2, vec2};
use gscore_audio::tuner_input::{Listener, Meter, Request};

use super::{GuitarScoreApp, note_name, style};
use crate::AudioInputSettings;
use crate::app::settings_window::InputPicker;

#[derive(Debug, Default)]
pub(super) struct Listening {
    picker: InputPicker,
    session: Option<(Listener, AudioInputSettings)>,
    meter: Option<Meter>,
    target: Option<(u8, u8)>,
    error: Option<String>,
}

impl Listening {
    fn stop(&mut self) {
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
        let Some(device) = input.device.clone() else {
            return;
        };
        self.error = None;
        match Listener::start(Request {
            device,
            channel: input.channel,
            rate: input.sample_rate,
            output_rate,
            frames: input.buffer_frames,
            reference: input.reference_a,
        }) {
            Ok(listener) => self.session = Some((listener, input.clone())),
            Err(error) => self.error = Some(error),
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
        let input = &mut app.settings.audio_input;
        let before = input.device.clone();
        ui.add_enabled_ui(!active, |ui| self.picker.show(ui, input, true));
        if input.device != before {
            self.error = None;
            app.save_settings();
        }
        let input = &app.settings.audio_input;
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
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if let Some(meter) = self.meter {
            let mut text = format!("Listening at {} Hz", meter.rate);
            if meter.dropped != 0 {
                text.push_str(&format!(" · {} dropped blocks", meter.dropped));
            }
            ui.label(RichText::new(text).weak());
        } else if input.device.is_none() {
            ui.label(RichText::new("Choose an input to start listening.").weak());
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
    ui.horizontal(|ui| {
        ui.label("Level");
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
        let peak = meter.map_or(0.0, |m| m.peak);
        ui.painter().rect_filled(bar, 3.0, tokens.control);
        if peak > 0.001 {
            let mut fill = bar;
            fill.max.x = bar.left() + bar.width() * (1.0 + peak.log10() / 3.0).clamp(0.0, 1.0);
            ui.painter().rect_filled(fill, 3.0, tokens.accent);
        }
    });
}
