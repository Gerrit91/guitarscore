//! Desktop audio input preferences. Discovery never starts capture.

use super::{Scan, Ui};
use crate::AudioInputSettings;
use egui::{ComboBox, DragValue, RichText};
use gscore_audio::{InputDevice, SAMPLE_RATES, capture::MAX_CHANNELS};

#[derive(Debug)]
pub(super) struct InputPicker {
    devices: Scan<InputDevice>,
    next_scan: f64,
    test: Option<gscore_audio::tuner_input::Listener>,
    error: Option<String>,
    peak: Option<f32>,
}

impl Default for InputPicker {
    fn default() -> Self {
        Self {
            devices: Scan::new("gscore-input-search", || {
                gscore_audio::input_devices().map_err(|error| error.to_string())
            }),
            next_scan: 0.0,
            test: None,
            error: None,
            peak: None,
        }
    }
}

impl InputPicker {
    pub(super) fn stop(&mut self) {
        self.test = None;
        self.peak = None;
        self.error = None;
    }

    fn show(&mut self, ui: &mut Ui, input: &mut AudioInputSettings) {
        let now = ui.input(|i| i.time);
        if now >= self.next_scan && !self.devices.searching() && self.devices.error.is_none() {
            self.devices.start(ui.ctx());
            self.next_scan = now + 2.0;
        }
        self.devices.poll(ui.ctx());
        ui.ctx().request_repaint_after_secs(2.0);
        let previous = input.device.clone();
        device_picker(ui, input, &mut self.devices);
        if previous != input.device {
            input.channel = 0;
        }
    }

    fn test_level(&mut self, ui: &mut Ui, input: &AudioInputSettings, output_rate: Option<u32>) {
        if let Some(test) = &self.test {
            ui.ctx().request_repaint_after_secs(0.033);
            match test.poll() {
                Ok(Some(meter)) => self.peak = Some(meter.peak),
                Ok(None) => {}
                Err(stopped) => {
                    self.stop();
                    self.error = Some(stopped.message);
                }
            }
        }
        ui.horizontal(|ui| {
            let label = if self.test.is_some() {
                "Stop test"
            } else {
                "Test input"
            };
            if ui
                .add_enabled(input.device.is_some(), egui::Button::new(label))
                .clicked()
            {
                let running = self.test.is_some();
                self.stop();
                if !running {
                    match input.listen(output_rate) {
                        Ok(test) => self.test = Some(test),
                        Err(error) => self.error = Some(error),
                    }
                }
                ui.ctx().request_repaint();
            }
            crate::app::input_level::show(ui, self.peak);
        });
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if self.peak == Some(0.0) {
            ui.label("If the level stays silent, check the system microphone mute and input gain.");
        }
    }
}

/// "48 kHz", "44.1 kHz".
fn rate_text(rate: u32) -> String {
    format!("{} kHz", f64::from(rate) / 1000.0)
}

/// "480 frames · 10.0 ms".
fn frames_text(frames: u32, rate: u32) -> String {
    format!(
        "{frames} frames · {:.1} ms",
        f64::from(frames) * 1000.0 / f64::from(rate.max(1))
    )
}

/// What an automatic choice turned out to be, beside it: "now …" while the input is open.
fn in_use(ui: &mut Ui, now: Option<String>) {
    match now {
        Some(text) => {
            ui.label(RichText::new(format!("now {text}")).weak());
        }
        None => {
            ui.label(RichText::new("now —").weak()).on_hover_text(
                "Shown while the input is open: Test input, the tuner or monitoring",
            );
        }
    }
}

/// `live`: the rate and frames per callback of the input the tuner or the monitor has
/// open, if it is.
pub(super) fn preferences(
    ui: &mut Ui,
    input: &mut AudioInputSettings,
    devices: &mut InputPicker,
    output_rate: Option<u32>,
    live: Option<(u32, Option<u32>)>,
) -> bool {
    let before = input.clone();
    ui.heading("Audio input");
    ui.label(
        RichText::new("Test input measures the level without playback. The tuner starts muted.")
            .weak(),
    );
    devices.show(ui, input);
    if input
        .device
        .as_deref()
        .is_some_and(|id| id.ends_with(".monitor"))
    {
        ui.label("This source captures speaker output. Choose a microphone or interface to hear an instrument.");
    }
    egui::Grid::new("audio_input_preferences")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Channel");
            let channel = |n: u16| {
                if n == 0 {
                    "Mix all channels".to_owned()
                } else {
                    format!("Channel {n}")
                }
            };
            choice(
                ui,
                "Audio input channel",
                &mut input.channel,
                0..=MAX_CHANNELS,
                channel,
            );
            ui.end_row();
            // What the open input uses: its own test's, else the tuner's or the monitor's.
            let used = devices
                .test
                .as_ref()
                .and_then(gscore_audio::tuner_input::Listener::stream_info)
                .or(live);
            ui.label("Sample rate");
            ui.horizontal(|ui| {
                choice(
                    ui,
                    "Input sample rate",
                    &mut input.sample_rate,
                    std::iter::once(None).chain(SAMPLE_RATES.map(Some)),
                    |rate| {
                        rate.map_or_else(
                            || "Match output".to_owned(),
                            |hz| format!("{} kHz", f64::from(hz) / 1000.0),
                        )
                    },
                );
                if input.sample_rate.is_none() {
                    in_use(ui, used.map(|(rate, _)| rate_text(rate)));
                }
            });
            ui.end_row();
            ui.label("Buffer size");
            ui.horizontal(|ui| {
                choice(
                    ui,
                    "Input buffer size",
                    &mut input.buffer_frames,
                    std::iter::once(None)
                        .chain([32, 64, 128, 256, 512, 1024, 2048, 4096, 8192].map(Some)),
                    |frames| {
                        frames.map_or_else(|| "Automatic".to_owned(), |n| format!("{n} frames"))
                    },
                );
                if input.buffer_frames.is_none() {
                    in_use(
                        ui,
                        used.and_then(|(rate, frames)| frames.map(|n| frames_text(n, rate))),
                    );
                }
            });
            ui.end_row();
            ui.label("Reference A");
            let response = ui.add(
                DragValue::new(&mut input.reference_a)
                    .range(415.0..=466.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" Hz"),
            );
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label("Input reference A"));
            ui.end_row();
            ui.label("Monitor level");
            ui.horizontal(|ui| {
                let mut percent = input.monitor_level * 100.0;
                let response = ui.add(DragValue::new(&mut percent).range(0.0..=100.0).suffix("%"));
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label("Input monitor level")
                });
                if response.changed() {
                    input.monitor_level = percent / 100.0;
                }
            });
            ui.end_row();
            ui.label("Feedback warning");
            ui.checkbox(
                &mut input.warn_feedback,
                "Ask once per session before monitoring",
            )
            .on_hover_text(
                "Before you first hear your input through a track\u{2019}s sound chain, \
                     remind you to start at low volume and use headphones. Turn off in a \
                     studio where feedback is under control.",
            );
            ui.end_row();
        });
    let changed = *input != before;
    if !input.same_stream(&before) {
        devices.stop();
    }
    devices.test_level(ui, input, output_rate);
    changed
}

fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &'static str,
    current: &mut T,
    choices: impl Iterator<Item = T>,
    text: impl Fn(T) -> String,
) {
    let response = ComboBox::from_id_salt(label)
        .width(160.0)
        .selected_text(text(*current))
        .show_ui(ui, |ui| {
            for value in choices {
                ui.selectable_value(current, value, text(value));
            }
        });
    ui.ctx()
        .accesskit_node_builder(response.response.id, |node| node.set_label(label));
}

fn device_picker(ui: &mut Ui, input: &mut AudioInputSettings, devices: &mut Scan<InputDevice>) {
    let current = devices
        .found
        .iter()
        .find(|d| Some(&d.id) == input.device.as_ref());
    let selected = current
        .map(|d| d.name.as_str())
        .or(input.name.as_deref())
        .or(input.device.as_deref())
        .unwrap_or("None")
        .to_owned();
    ui.horizontal_wrapped(|ui| {
        ui.label("Input device");
        let response = ComboBox::from_id_salt("audio_input_device")
            .width(280.0)
            .truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(input.device.is_none(), "None")
                    .clicked()
                {
                    input.device = None;
                    input.name = None;
                }
                for device in &devices.found {
                    if ui
                        .selectable_label(input.device.as_ref() == Some(&device.id), &device.name)
                        .on_hover_text(&device.id)
                        .clicked()
                    {
                        input.device = Some(device.id.clone());
                        input.name = Some(device.name.clone());
                    }
                }
            });
        ui.ctx()
            .accesskit_node_builder(response.response.id, |node| {
                node.set_label("Audio input device")
            });
        if devices.error.is_some() && ui.button("Retry search").clicked() {
            devices.start(ui.ctx());
        }
    });
    let message = if devices.searching() && devices.found.is_empty() {
        "Searching for audio inputs…"
    } else if let Some(error) = &devices.error {
        error.as_str()
    } else if let Some(id) = &input.device {
        if devices.found.iter().any(|d| &d.id == id) {
            return;
        }
        "Saved device unavailable. Reconnect it or choose another input."
    } else if devices.found.is_empty() {
        "No audio inputs found. Connect a device to see it here."
    } else {
        return;
    };
    ui.label(RichText::new(message).weak());
}

#[cfg(test)]
mod tests {
    use super::{frames_text, rate_text};

    #[test]
    fn automatic_choices_read_as_the_rate_and_buffer_in_use() {
        assert_eq!(rate_text(48_000), "48 kHz");
        assert_eq!(rate_text(44_100), "44.1 kHz");
        assert_eq!(frames_text(480, 48_000), "480 frames · 10.0 ms");
        assert_eq!(frames_text(256, 0), "256 frames · 256000.0 ms");
    }
}
