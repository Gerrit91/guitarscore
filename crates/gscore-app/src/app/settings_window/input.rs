//! Desktop audio input preferences. Discovery never starts capture.

use super::{Scan, Ui, style};
use crate::AudioInputSettings;
use egui::{ComboBox, DragValue, RichText};
use gscore_audio::{InputDevice, SAMPLE_RATES, capture::MAX_CHANNELS};

#[derive(Debug)]
pub(in crate::app) struct InputPicker(Scan<InputDevice>);

impl Default for InputPicker {
    fn default() -> Self {
        Self(Scan::new("gscore-input-search", || {
            gscore_audio::input_devices().map_err(|error| error.to_string())
        }))
    }
}

impl InputPicker {
    pub(in crate::app) fn show(
        &mut self,
        ui: &mut Ui,
        input: &mut AudioInputSettings,
        compact: bool,
    ) {
        self.0.poll(ui.ctx());
        device_picker(ui, input, &mut self.0, compact);
    }
}

pub(super) fn preferences(
    ui: &mut Ui,
    input: &mut AudioInputSettings,
    devices: &mut InputPicker,
) -> bool {
    let before = input.clone();
    ui.heading("Audio input");
    ui.label(
        RichText::new("Start listening in the tuner. Audio monitoring is not available yet.")
            .weak(),
    );
    devices.show(ui, input, false);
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
            ui.label("Sample rate");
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
            ui.end_row();
            ui.label("Buffer size");
            choice(
                ui,
                "Input buffer size",
                &mut input.buffer_frames,
                std::iter::once(None)
                    .chain([32, 64, 128, 256, 512, 1024, 2048, 4096, 8192].map(Some)),
                |frames| {
                    frames.map_or_else(|| "Device default".to_owned(), |n| format!("{n} frames"))
                },
            );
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
                ui.add(style::switch(&mut input.monitor_muted, "Mute monitor"));
            });
            ui.end_row();
        });
    *input != before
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

fn device_picker(
    ui: &mut Ui,
    input: &mut AudioInputSettings,
    devices: &mut Scan<InputDevice>,
    compact: bool,
) {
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
        ui.label(if compact { "Input" } else { "Input device" });
        let response = ComboBox::from_id_salt("audio_input_device")
            .width(if compact { 232.0 } else { 280.0 })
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
        if ui
            .add_enabled(
                !devices.searching(),
                egui::Button::new(if compact {
                    "Refresh"
                } else {
                    "Refresh audio inputs"
                }),
            )
            .clicked()
        {
            devices.start(ui.ctx());
        }
    });
    let message = if devices.searching() {
        "Searching for audio inputs…"
    } else if let Some(error) = &devices.error {
        error.as_str()
    } else if let Some(id) = &input.device {
        if devices.found.iter().any(|d| &d.id == id) {
            return;
        }
        "Saved device unavailable. Reconnect it and refresh audio inputs."
    } else if devices.found.is_empty() {
        "No audio inputs found. Connect a device and refresh audio inputs."
    } else {
        return;
    };
    ui.label(RichText::new(message).weak());
}
