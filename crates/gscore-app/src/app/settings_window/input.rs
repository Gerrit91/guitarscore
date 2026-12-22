//! Desktop audio input preferences. Discovery never starts capture.

use super::super::live_input::RECONNECT_EVERY;
use super::{Scan, Ui};
use crate::AudioInputSettings;
use egui::{ComboBox, DragValue, RichText};
use gscore_audio::{InputDevice, SAMPLE_RATES, capture::MAX_CHANNELS, tuner_input::MonitorLatency};

mod buffer;

#[derive(Debug)]
pub(super) struct InputPicker {
    devices: Scan<InputDevice>,
    next_scan: f64,
    test: Option<gscore_audio::tuner_input::Listener>,
    /// The test's input went away: when, and why. It is opened again every two seconds,
    /// as the tuner's is, until Stop test.
    waiting: Option<(f64, String)>,
    error: Option<String>,
    peak: Option<f32>,
    shown_buffer: Option<(u32, u32, f64)>,
    output_dial: Option<u8>,
}

impl Default for InputPicker {
    fn default() -> Self {
        Self {
            devices: Scan::new("gscore-input-search", || {
                gscore_audio::input_devices().map_err(|error| error.to_string())
            }),
            next_scan: 0.0,
            test: None,
            waiting: None,
            error: None,
            peak: None,
            shown_buffer: None,
            output_dial: None,
        }
    }
}

impl InputPicker {
    pub(super) fn stop(&mut self) {
        self.shown_buffer = None;
        self.test = None;
        self.waiting = None;
        self.peak = None;
        self.error = None;
    }

    /// Whether the test runs (or waits for its input to come back).
    fn testing(&self) -> bool {
        self.test.is_some() || self.waiting.is_some()
    }

    // Keep an actual callback size visible long enough to read, even when it varies.
    fn buffer(&mut self, now: f64, used: Option<(u32, Option<u32>)>) -> Option<String> {
        let Some((rate, Some(frames))) = used else {
            self.shown_buffer = None;
            return None;
        };
        let shown = match self.shown_buffer {
            Some((hz, n, until)) if hz == rate && now < until => n,
            _ => {
                self.shown_buffer = Some((rate, frames, now + 0.5));
                frames
            }
        };
        Some(frames_text(shown, Some(rate)))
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
        let now = ui.input(|i| i.time);
        if self.test.is_none()
            && let Some((since, _)) = &self.waiting
        {
            if now - since >= RECONNECT_EVERY {
                match input.listen(output_rate) {
                    // The message stays until the input delivers again.
                    Ok(test) => self.test = Some(test),
                    Err(error) => {
                        self.waiting = None;
                        self.error = Some(error);
                    }
                }
            } else {
                ui.ctx().request_repaint_after_secs(RECONNECT_EVERY as f32);
            }
        }
        if let Some(test) = &self.test {
            ui.ctx().request_repaint_after_secs(0.033);
            match test.poll() {
                Ok(Some(meter)) => {
                    self.waiting = None;
                    self.peak = Some(meter.peak);
                }
                Ok(None) => {}
                Err(stopped) => {
                    self.test = None;
                    self.peak = None;
                    if stopped.lost {
                        self.waiting = Some((now, stopped.message));
                    } else {
                        self.waiting = None;
                        self.error = Some(stopped.message);
                    }
                }
            }
        }
        ui.horizontal(|ui| {
            let label = if self.testing() {
                "Stop test"
            } else {
                "Test input"
            };
            if ui
                .add_enabled(input.device.is_some(), egui::Button::new(label))
                .clicked()
            {
                let running = self.testing();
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
        } else if let Some((_, why)) = &self.waiting {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{why} The test resumes when it is back."),
            );
        } else if self.peak == Some(0.0) {
            ui.label("If the level stays silent, check the system microphone mute and input gain.");
        }
    }
}

/// "48 kHz", "44.1 kHz".
fn rate_text(rate: u32) -> String {
    format!("{} kHz", f64::from(rate) / 1000.0)
}

fn frames_text(frames: u32, rate: Option<u32>) -> String {
    let Some(rate) = rate.filter(|&hz| hz > 0) else {
        return format!("{frames} frames");
    };
    let ms = f64::from(frames) * 1000.0 / f64::from(rate);
    format!("{frames} frames · {ms:.2} ms")
}

fn latency_text(latency: MonitorLatency, rate: u32) -> String {
    let total = latency.total().as_secs_f64() * 1000.0;
    let input = latency.input.as_secs_f64() * 1000.0;
    let plugins = f64::from(latency.chain_frames) * 1000.0 / f64::from(rate);
    let rest = (total - input - plugins).max(0.0);
    format!(
        "≈ {total:.1} ms  ·  Input {input:.1}  ·  Plugins {plugins:.1}  ·  Buffering and output {rest:.1}"
    )
}

/// What the open input actually uses, which may differ from the request.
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
    latency: Option<MonitorLatency>,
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
            let rate = input.sample_rate.or(used.map(|(rate, _)| rate)).or(output_rate);
            ui.label("Input buffer").on_hover_text(
                "Duration of one input buffer. The audio driver may use a different size. Monitoring also includes processing and output buffering.",
            );
            ui.horizontal(|ui| {
                buffer::picker(ui, "Input buffer size", &mut input.buffer_frames, rate);
                if input.buffer_frames.is_none() || used.is_some() {
                    in_use(ui, devices.buffer(ui.input(|i| i.time), used));
                }
            });
            ui.end_row();
            ui.label("Monitor output buffer").on_hover_text(
                "Only affects track monitoring. Smaller buffers reduce delay but may cause clicks. Try 128 frames first, then 64 if stable. Changing this briefly restarts monitoring.",
            );
            ui.horizontal(|ui| {
                buffer::output(ui, &mut input.monitor_buffer_frames, &mut devices.output_dial, rate);
                if let (Some(latency), Some((hz, _))) = (latency, live)
                    && latency.output_frames > 0
                {
                    in_use(ui, Some(frames_text(latency.output_frames, Some(hz))));
                }
            });
            ui.end_row();
            ui.label("Monitor latency");
            if let (Some(latency), Some((rate, _))) = (latency, live.filter(|(rate, _)| *rate > 0)) {
                ui.label(latency_text(latency, rate)).on_hover_text(
                    "Estimated from driver timestamps, queued audio and active external plugins. Built-in effects can change the attack without adding reported delay. Hardware may add further delay.",
                );
            } else {
                ui.weak("Shown while monitoring a track");
            }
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
                let response = ui.add(DragValue::new(&mut percent).range(0.0..=400.0).suffix("%"))
                    .on_hover_text("Adjust your live sound after effects. 100% is unchanged, 200% adds 6 dB and 400% adds 12 dB. Song playback stays at its own level.");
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
                "Remind me to start at low volume. If I’m using a microphone, headphones \
                 can help prevent feedback.",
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
    use super::{InputPicker, MonitorLatency, frames_text, latency_text, rate_text};
    use std::time::Duration;

    #[test]
    fn a_level_test_whose_input_goes_away_waits_for_it_and_tries_again() {
        let input = crate::AudioInputSettings {
            device: Some("alsa:gscore-no-such-device".into()),
            ..crate::AudioInputSettings::default()
        };
        let mut picker = InputPicker {
            test: Some(input.listen(None).unwrap()),
            ..InputPicker::default()
        };
        let ctx = egui::Context::default();
        let frame = |picker: &mut InputPicker, time: f64| {
            let raw = egui::RawInput {
                time: Some(time),
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(raw, |ui| picker.test_level(ui, &input, None));
            output.textures_delta.clear();
        };
        let started = crate::Instant::now();
        let mut time = 0.0;
        while picker.waiting.is_none() {
            assert!(started.elapsed() < Duration::from_secs(20), "never lost");
            assert!(picker.error.is_none(), "{:?}", picker.error);
            time += 0.01;
            frame(&mut picker, time);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            picker.test.is_none() && picker.testing(),
            "still a test, waiting"
        );
        frame(&mut picker, time + 1.0);
        assert!(picker.test.is_none(), "not before two seconds");
        // Past two seconds: `time` is a sum of hundredths, and (time + 2) - time can round
        // to just under 2.
        frame(&mut picker, time + 2.1);
        assert!(picker.test.is_some(), "opened again");
        assert!(
            picker.waiting.is_some(),
            "the reason stays until it delivers"
        );
        picker.stop();
        assert!(!picker.testing());
    }

    #[test]
    fn automatic_choices_read_as_the_rate_and_buffer_in_use() {
        assert_eq!(rate_text(48_000), "48 kHz");
        assert_eq!(rate_text(44_100), "44.1 kHz");
        assert_eq!(frames_text(480, Some(48_000)), "480 frames · 10.00 ms");
        assert_eq!(frames_text(32, Some(48_000)), "32 frames · 0.67 ms");
        assert_eq!(frames_text(32, Some(44_100)), "32 frames · 0.73 ms");
        assert_eq!(frames_text(256, Some(0)), "256 frames");
        assert_eq!(frames_text(32, None), "32 frames");
    }

    #[test]
    fn monitor_estimate_counts_plugins_only_once() {
        let latency = MonitorLatency {
            input: Duration::from_millis(4),
            after: Duration::from_millis(12),
            chain_frames: 96,
            output_frames: 128,
        };
        assert_eq!(
            latency_text(latency, 48_000),
            "≈ 16.0 ms  ·  Input 4.0  ·  Plugins 2.0  ·  Buffering and output 10.0"
        );
    }
}
