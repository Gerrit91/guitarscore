//! Browser audio input preferences: the input, its channel, the reference A and a level
//! test, as on the desktop without its rates, buffers and monitoring. Listing the inputs
//! never opens the microphone; the browser names them only once the site may use it.

use super::super::live_input::RECONNECT_EVERY;
use super::Ui;
use crate::AudioInputSettings;
use egui::{ComboBox, DragValue, RichText};
use gscore_audio::{BrowserInputs, Microphone, MicrophoneList, capture::MAX_CHANNELS};

/// Seconds between listings (an input plugged in shows up without a button).
const LIST_EVERY: f64 = 2.0;

#[derive(Debug, Default)]
pub(super) struct InputPicker {
    /// The listing the browser is answering.
    listing: Option<MicrophoneList>,
    found: BrowserInputs,
    /// A listing answered at least once.
    listed: bool,
    list_error: Option<String>,
    next_list: f64,
    test: Option<Microphone>,
    /// The test's input went away: when, and why. It is opened again every two seconds,
    /// as the tuner's is, until Stop test.
    waiting: Option<(f64, String)>,
    error: Option<String>,
    peak: Option<f32>,
    /// The test heard the microphone: the browser allows it.
    heard: bool,
}

impl InputPicker {
    pub(super) fn stop(&mut self) {
        self.test = None;
        self.waiting = None;
        self.peak = None;
        self.error = None;
    }

    /// Whether a level test heard the microphone (the browser allowed it).
    pub(super) fn heard(&self) -> bool {
        self.heard
    }

    fn testing(&self) -> bool {
        self.test.is_some() || self.waiting.is_some()
    }

    /// Lists the inputs every [`LIST_EVERY`] seconds and takes in the answers.
    fn list(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        if let Some(answer) = self.listing.as_ref().and_then(MicrophoneList::poll) {
            self.listing = None;
            self.listed = true;
            match answer {
                Ok(found) => {
                    self.found = found;
                    self.list_error = None;
                }
                Err(error) => self.list_error = Some(error),
            }
        }
        if self.listing.is_none() && now >= self.next_list {
            self.next_list = now + LIST_EVERY;
            match MicrophoneList::start() {
                Ok(listing) => self.listing = Some(listing),
                Err(error) => {
                    self.listed = true;
                    self.list_error = Some(error);
                }
            }
        }
        ui.ctx()
            .request_repaint_after_secs(if self.listing.is_some() {
                0.1
            } else {
                LIST_EVERY as f32
            });
    }

    fn test_level(&mut self, ui: &mut Ui, input: &AudioInputSettings) {
        let now = ui.input(|i| i.time);
        if self.test.is_none()
            && let Some((since, _)) = &self.waiting
        {
            if now - since >= RECONNECT_EVERY {
                match start(input) {
                    // The message stays until the input delivers again.
                    Ok(test) => self.test = Some(test),
                    Err(error) => {
                        self.waiting = None;
                        self.error = Some(error.message);
                    }
                }
            } else {
                ui.ctx().request_repaint_after_secs(RECONNECT_EVERY as f32);
            }
        }
        if let Some(test) = &mut self.test {
            ui.ctx().request_repaint_after_secs(0.033);
            match test.poll() {
                Ok(Some(meter)) => {
                    self.waiting = None;
                    self.peak = Some(meter.peak);
                    if !self.heard {
                        self.heard = true;
                        // Allowed now: the names come with the next listing.
                        self.next_list = now;
                    }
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
            if ui.button(label).clicked() {
                let running = self.testing();
                self.stop();
                if !running {
                    match start(input) {
                        Ok(test) => self.test = Some(test),
                        Err(error) => self.error = Some(error.message),
                    }
                }
                ui.ctx().request_repaint();
            }
            crate::app::input_level::show(ui, self.peak);
        });
        let info = self.test.as_ref().and_then(Microphone::info);
        let warn = ui.visuals().warn_fg_color;
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if let Some((_, why)) = &self.waiting {
            ui.colored_label(warn, format!("{why} The test resumes when it is back."));
        } else if let Some(info) = info {
            let channels = if info.channels == 1 {
                "1 channel".to_owned()
            } else {
                format!("{} channels", info.channels)
            };
            ui.label(
                RichText::new(format!(
                    "Hearing \u{201c}{}\u{201d}: {channels}, {} kHz",
                    info.label,
                    f64::from(info.rate) / 1000.0
                ))
                .weak(),
            );
            // The same name under a new id is the chosen input (the page finds it again).
            if info.fell_back && input.name.as_ref() != Some(&info.label) {
                ui.colored_label(
                    warn,
                    "The chosen input is not available: this is the browser\u{2019}s default.",
                );
            }
            if info.mixed {
                ui.colored_label(
                    warn,
                    format!("The browser gives {channels} for this input: all are mixed."),
                );
            }
            if self.peak == Some(0.0) {
                ui.label(
                    "If the level stays silent, check the system microphone mute and input gain.",
                );
            }
        }
    }
}

/// The level test's microphone, as the settings choose it.
fn start(input: &AudioInputSettings) -> Result<Microphone, gscore_audio::input_reading::Stopped> {
    Microphone::start(input.reference_a, input.device.as_deref(), input.channel)
}

/// The input page; returns whether a setting changed.
pub(super) fn preferences(
    ui: &mut Ui,
    input: &mut AudioInputSettings,
    picker: &mut InputPicker,
) -> bool {
    let before = input.clone();
    ui.heading("Audio input");
    ui.label(
        RichText::new(
            "The tuner listens to this input. Test input measures its level; nothing is \
             recorded.",
        )
        .weak(),
    );
    picker.list(ui);
    // The browser may give an input a new id (a site's data cleared): the same name is
    // the same input.
    if let Some(id) = &input.device
        && !picker.found.inputs.iter().any(|found| &found.id == id)
        && let Some(same) = picker
            .found
            .inputs
            .iter()
            .find(|found| Some(&found.name) == input.name.as_ref())
    {
        input.device = Some(same.id.clone());
    }
    let renamed = input.device.clone();
    device_picker(ui, input, picker);
    // Another input: its channels are others.
    if renamed != input.device {
        input.channel = 0;
    }
    egui::Grid::new("audio_input_preferences")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Channel");
            let text = |n: u16| {
                if n == 0 {
                    "Mix all channels".to_owned()
                } else {
                    format!("Channel {n}")
                }
            };
            let response = ComboBox::from_id_salt("Audio input channel")
                .width(160.0)
                .selected_text(text(input.channel))
                .show_ui(ui, |ui| {
                    for n in 0..=MAX_CHANNELS {
                        ui.selectable_value(&mut input.channel, n, text(n));
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("Audio input channel");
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
        });
    let changed = *input != before;
    if !input.same_stream(&before) {
        picker.stop();
    }
    picker.test_level(ui, input);
    changed
}

fn device_picker(ui: &mut Ui, input: &mut AudioInputSettings, picker: &InputPicker) {
    let found = &picker.found.inputs;
    let selected = found
        .iter()
        .find(|d| Some(&d.id) == input.device.as_ref())
        .map(|d| d.name.as_str())
        .or(input.name.as_deref())
        .unwrap_or("Browser default")
        .to_owned();
    ui.horizontal_wrapped(|ui| {
        ui.label("Input device");
        let response = ComboBox::from_id_salt("audio_input_device")
            .width(280.0)
            .truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(input.device.is_none(), "Browser default")
                    .clicked()
                {
                    input.device = None;
                    input.name = None;
                }
                for device in found {
                    if ui
                        .selectable_label(input.device.as_ref() == Some(&device.id), &device.name)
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
    });
    let message = if let Some(error) = &picker.list_error {
        error.as_str()
    } else if !picker.listed {
        "Looking for audio inputs…"
    } else if picker.found.hidden && found.is_empty() {
        "The browser names its inputs once this site may use the microphone: click Test \
         input, or Use microphone in the tuner."
    } else if let Some(id) = &input.device {
        if found.iter().any(|d| &d.id == id) {
            return;
        }
        "Saved input unavailable: the browser\u{2019}s default input is used until it is back."
    } else if found.is_empty() {
        "No audio inputs found. Connect a device to see it here."
    } else {
        return;
    };
    ui.label(RichText::new(message).weak());
}
