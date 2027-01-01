//! What the song sends to the player's own MIDI device (an amp, a modeller, a pedalboard):
//! the editor of a sound's or a point's messages, and the device's choice in the settings.

use egui::RichText;
use gscore_edit::Command;
use gscore_model::{MeasureIndex, MidiAction, MidiMessage, TrackIndex};

use super::GuitarScoreApp;
use super::icons::{self, Icon};

/// What the editor of a message list asks for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum MessagesAction {
    /// The list is now this one.
    Set(Vec<MidiMessage>),
    /// Send the list to the device now.
    Send(Vec<MidiMessage>),
    /// Choose the device.
    Settings,
}

/// A field called `name`: a MIDI value, 0 to 127, to drag or type.
fn value(ui: &mut egui::Ui, name: &str, value: &mut u8, label: String, tip: &str) -> bool {
    ui.label(name);
    let field = egui::DragValue::new(value).range(0..=127).speed(0.3);
    let response = ui.add_sized(FIELD, field).on_hover_text(tip);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    response.changed()
}

/// The size of a field.
const FIELD: egui::Vec2 = egui::vec2(62.0, 22.0);

/// A field called `name` that chooses one of `choices`.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &str,
    chosen: &mut T,
    choices: &[(T, String)],
    label: String,
    tip: &str,
) -> bool {
    ui.label(name);
    let before = *chosen;
    let shown = choices.iter().find(|(value, _)| *value == before);
    // The short form: what stands before a bracket.
    let shown = shown.and_then(|(_, text)| text.split(" (").next());
    let list = egui::ComboBox::from_id_salt(&label)
        .selected_text(shown.unwrap_or_default())
        .width(FIELD.x)
        .show_ui(ui, |ui| {
            for (value, text) in choices {
                let _ = ui.selectable_value(chosen, *value, text);
            }
        });
    let response = list.response.on_hover_text(tip);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    *chosen != before
}

/// The name the MIDI standard gives a controller, if it gives one.
fn standard_name(controller: u8) -> Option<&'static str> {
    Some(match controller {
        0 => "Bank select",
        1 => "Modulation",
        2 => "Breath",
        4 => "Foot controller",
        5 => "Portamento time",
        6 => "Data entry",
        7 => "Volume",
        8 => "Balance",
        10 => "Pan",
        11 => "Expression",
        12 => "Effect control 1",
        13 => "Effect control 2",
        16..=19 => "General purpose",
        32 => "Bank select, fine",
        64 => "Sustain pedal",
        65 => "Portamento on/off",
        66 => "Sostenuto pedal",
        67 => "Soft pedal",
        68 => "Legato",
        69 => "Hold 2",
        70 => "Sound variation",
        71 => "Timbre",
        72 => "Release time",
        73 => "Attack time",
        74 => "Brightness",
        75 => "Decay time",
        76 => "Vibrato rate",
        77 => "Vibrato depth",
        78 => "Vibrato delay",
        80..=83 => "General purpose",
        84 => "Portamento control",
        91 => "Reverb",
        92 => "Tremolo",
        93 => "Chorus",
        94 => "Detune",
        95 => "Phaser",
        96 => "Data increment",
        97 => "Data decrement",
        98 | 99 => "Non-registered parameter",
        100 | 101 => "Registered parameter",
        120 => "All sound off",
        121 => "Reset all controllers",
        122 => "Local control",
        123 => "All notes off",
        124 => "Omni off",
        125 => "Omni on",
        126 => "Mono",
        127 => "Poly",
        _ => return None,
    })
}

/// What the CC# field says about the number in it.
fn controller_tip(controller: u8) -> String {
    let name = standard_name(controller).map_or_else(
        || format!("{controller}: no standard name"),
        |name| format!("{controller}: {name} in the MIDI standard"),
    );
    format!("{name}\nDevices often use the numbers their own way: see your device's manual")
}

/// The two rows of message `number`: its type and channel, then its values. Returns whether
/// it changed and whether it is to be deleted.
fn message_rows(ui: &mut egui::Ui, number: usize, message: &mut MidiMessage) -> (bool, bool) {
    let mut control = matches!(message.action, MidiAction::Control(..));
    let types = [
        (true, "CC (control change)".to_owned()),
        (false, "PC (program change)".to_owned()),
    ];
    let mut changed = choice(
        ui,
        "Type",
        &mut control,
        &types,
        format!("Type of message {number}"),
        "CC sets one value of the device, such as a switch; PC chooses a preset",
    );
    if changed {
        message.action = match message.action {
            MidiAction::Program(program) => MidiAction::Control(program, 127),
            MidiAction::Control(controller, _) => MidiAction::Program(controller),
        };
    }
    let all = (MidiMessage::ALL, "All".to_owned());
    let channels: Vec<(u8, String)> = std::iter::once(all)
        .chain((1..=16).map(|channel| (channel, channel.to_string())))
        .collect();
    changed |= choice(
        ui,
        "Channel",
        &mut message.channel,
        &channels,
        format!("Channel of message {number}"),
        "The MIDI channel the device listens on; All sends the message on every one",
    );
    let label = format!("Delete message {number}");
    let gone = icons::button(ui, Icon::Delete, &label, "Delete this message").clicked();
    ui.end_row();
    match &mut message.action {
        MidiAction::Control(controller, amount) => {
            let number_now = *controller;
            changed |= value(
                ui,
                "CC#",
                controller,
                format!("Controller of message {number}"),
                &controller_tip(number_now),
            );
            changed |= value(
                ui,
                "Value",
                amount,
                format!("Value of message {number}"),
                "The value it is set to, 0 to 127",
            );
        }
        MidiAction::Program(program) => {
            changed |= value(
                ui,
                "PC#",
                program,
                format!("Program of message {number}"),
                "The program (preset), 0 to 127. Many devices show it one higher",
            );
        }
    }
    ui.end_row();
    (changed, gone)
}

/// The editor of `messages`: two rows for each, a button that adds one, and **Send now**.
/// `device` names the chosen MIDI device, `note` says when the messages are sent.
pub(super) fn editor(
    ui: &mut egui::Ui,
    messages: &[MidiMessage],
    device: Option<&str>,
    note: &str,
) -> Option<MessagesAction> {
    ui.set_min_width(280.0);
    let mut action = None;
    let mut edited = messages.to_vec();
    let mut changed = false;
    let mut gone = None;
    ui.label(RichText::new(note).weak());
    for (index, message) in edited.iter_mut().enumerate() {
        if index > 0 {
            ui.separator();
        }
        egui::Grid::new(("midi_message", index))
            .num_columns(5)
            .min_col_width(0.0)
            .spacing(egui::vec2(10.0, 6.0))
            .show(ui, |ui| {
                let number = index.saturating_add(1);
                let (edited, delete) = message_rows(ui, number, message);
                changed |= edited;
                if delete {
                    gone = Some(index);
                }
            });
    }
    if let Some(index) = gone {
        let _ = edited.remove(index);
        changed = true;
    }
    let add = ui
        .add_enabled(
            edited.len() < MidiMessage::MOST,
            egui::Button::new("+ Add a message"),
        )
        .on_disabled_hover_text(format!("At most {} messages", MidiMessage::MOST));
    if add.clicked() {
        // One more for the same device, usually.
        let channel = edited.last().map_or(1, |last| last.channel);
        edited.push(MidiMessage::new(channel, MidiAction::Control(0, 127)));
        changed = true;
    }
    ui.separator();
    ui.horizontal(|ui| {
        let why = match device {
            None if cfg!(target_arch = "wasm32") => "Only the desktop app sends MIDI",
            None => "Choose your MIDI device first",
            Some(_) => "Add a message first",
        };
        let send = ui
            .add_enabled(
                device.is_some() && !messages.is_empty(),
                egui::Button::new("Send now"),
            )
            .on_hover_text("Send these messages to your device to try them")
            .on_disabled_hover_text(why);
        if send.clicked() {
            action = Some(MessagesAction::Send(messages.to_vec()));
        }
        if !cfg!(target_arch = "wasm32") {
            let name = device.unwrap_or("Choose a device…");
            if ui
                .add(egui::Button::new(name).truncate())
                .on_hover_text("The MIDI device the messages go to (settings)")
                .clicked()
            {
                action = Some(MessagesAction::Settings);
                ui.close();
            }
        }
    });
    if changed {
        action = Some(MessagesAction::Set(edited));
    }
    action
}

impl GuitarScoreApp {
    /// The name of the chosen MIDI device.
    pub(super) fn midi_device_name(&self) -> Option<String> {
        let port = self.settings.midi_device_port.clone();
        port.filter(|_| !cfg!(target_arch = "wasm32"))
    }

    /// The messages each sound of `track` sends, in the order of its sounds.
    pub(super) fn sound_messages(&self, track: usize) -> Vec<Vec<MidiMessage>> {
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        let sounds = tab.track_sounds(track);
        (0..sounds.sound_count())
            .map(|index| sounds.sound(index).map_or_else(Vec::new, |own| own.midi))
            .collect()
    }

    /// Lets `sound` of `track` send `messages`.
    pub(super) fn set_sound_messages(
        &mut self,
        track: usize,
        sound: usize,
        messages: Vec<MidiMessage>,
    ) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut all = tab.track_sounds(track);
        let Some(mut own) = all.sound(sound) else {
            return;
        };
        own.midi = messages;
        all.set_sound(sound, &own);
        let state = all.json();
        // One drag of a value is one undo step.
        let merge = self.sound_merge(true);
        let track = TrackIndex::new(track);
        self.apply_command(Command::SetTrackSound { track, state }, merge);
    }

    /// Lets the point at `place` (thousandths) of bar `measure` send `messages`.
    pub(super) fn set_point_messages(
        &mut self,
        track: usize,
        (measure, place): (usize, u16),
        messages: Vec<MidiMessage>,
    ) {
        let merge = self.sound_merge(true);
        let command = Command::SetMidiPoint {
            track: TrackIndex::new(track),
            measure: MeasureIndex::new(measure),
            position: place,
            messages,
        };
        self.apply_command(command, merge);
    }

    /// Sends `messages` to the device now.
    pub(super) fn send_messages(&mut self, messages: &[MidiMessage]) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.playback.send_to_device(messages) {
            self.notice = Some(error);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = messages;
    }

    /// Hands the chosen device and every sound's messages to playback.
    pub(super) fn sync_midi_device(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let device = self.midi_device_name();
        let messages = (0..song.track_count()).flat_map(|track| {
            let sounds = tab.track_sounds(track);
            (0..sounds.sound_count()).filter_map(move |index| {
                let messages = sounds.sound(index)?.midi;
                (!messages.is_empty()).then_some((track, index, messages))
            })
        });
        let messages: Vec<_> = messages.collect();
        if let Err(error) = self.playback.set_device(song, device, messages) {
            self.notice = Some(error);
        }
    }

    /// The settings' choice of the device.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn midi_device_settings(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ui.heading("Your MIDI device");
        ui.label(
            RichText::new(
                "An amp, a modeller or a pedalboard that the song switches while you play \
                 along. What it is sent, and on which channel, is set in the sound automation.",
            )
            .weak(),
        );
        ui.horizontal(|ui| {
            ui.label("Device");
            let chosen = self.settings.midi_device_port.clone();
            let mut pick = None;
            let response = egui::ComboBox::from_id_salt("settings_midi_device")
                .selected_text(chosen.clone().unwrap_or_else(|| "Off".to_owned()))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(chosen.is_none(), "Off").clicked() {
                        pick = Some(None);
                    }
                    for port in self.playback.ports() {
                        let own = chosen.as_deref() == Some(port.as_str());
                        if ui.selectable_label(own, port).clicked() {
                            pick = Some(Some(port.clone()));
                        }
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("MIDI device");
                });
            if let Some(port) = pick {
                self.settings.midi_device_port = port;
                changed = true;
            }
            if ui
                .button("Refresh devices")
                .on_hover_text("List the MIDI outputs again (a device plugged in just now)")
                .clicked()
                && let Err(error) = self.playback.refresh_ports()
            {
                self.notice = Some(error);
            }
        });
        if let Some(port) = &self.settings.midi_device_port
            && !self.playback.ports().contains(port)
        {
            ui.label(RichText::new(format!("{port} is not connected")).weak());
        }
        if changed {
            self.save_settings();
            self.sync_midi_device();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controllers_tip_names_it_where_the_standard_does() {
        assert!(controller_tip(7).starts_with("7: Volume"));
        assert!(controller_tip(69).starts_with("69: Hold 2"));
        assert!(controller_tip(3).starts_with("3: no standard name"));
        assert!(controller_tip(127).starts_with("127: Poly"));
    }
}
