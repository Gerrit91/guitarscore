//! The two small MIDI lights in the status bar beside the audio load: one blinks when a
//! message comes in, the other when one goes out.

use std::time::Duration;

use super::GuitarScoreApp;
use crate::Instant;

/// How long a light is on.
const ON: Duration = Duration::from_millis(90);
/// How long it is off at least before it is on again: a stream of messages blinks.
const OFF: Duration = Duration::from_millis(60);
/// How often the lights look for messages while nothing else draws the window.
const LOOK: Duration = Duration::from_millis(250);

/// One light.
#[derive(Debug, Default)]
struct Light {
    /// The messages it has shown.
    seen: u64,
    /// When it last went on.
    began: Option<Instant>,
}

impl Light {
    /// Whether it is on, with `count` messages so far.
    fn lit(&mut self, count: u64, now: Instant) -> bool {
        let since = self.began.map(|began| now.saturating_duration_since(began));
        match since {
            // What comes while it is on is shown by it.
            Some(since) if since < ON => {
                self.seen = count;
                true
            }
            Some(since) if since < ON.saturating_add(OFF) => false,
            _ => {
                // Fewer than before: another connection, which counts from 0.
                let new = count > self.seen;
                self.seen = count;
                self.began = new.then_some(now);
                new
            }
        }
    }
}

/// Both lights.
#[derive(Debug, Default)]
pub(super) struct MidiLights {
    input: Light,
    output: Light,
}

/// What a light shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Nothing is chosen or connected that way.
    Unused,
    Idle,
    Lit,
    /// A port could not be opened or sent to.
    Failed,
}

/// A light, called `name` for a screen reader; `tip` says what it is for. Returns whether it
/// was clicked.
fn light(ui: &mut egui::Ui, name: &str, shown: Shown, tip: &str) -> bool {
    // Yellow as on many audio interfaces; on a light bar a darker one is seen better.
    let yellow = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(0xFF, 0xD0, 0x28)
    } else {
        egui::Color32::from_rgb(0xE0, 0xA8, 0x00)
    };
    let color = match shown {
        Shown::Lit => yellow,
        Shown::Failed => ui.visuals().error_fg_color,
        Shown::Idle => yellow.gamma_multiply(0.4),
        Shown::Unused => yellow.gamma_multiply(super::bars::UNUSED),
    };
    let (rect, response) = ui.allocate_exact_size(super::bars::METER, egui::Sense::click());
    ui.painter().rect_filled(rect, 1.0, color);
    let response = response.on_hover_text(tip);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label(format!("{name} light"));
    });
    response.clicked()
}

impl GuitarScoreApp {
    /// The lights, dimmed while there is no MIDI that way.
    pub(super) fn show_midi_lights(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let (output, tip) = self.midi_output_light(now);
        if light(ui, "MIDI out", output, &tip) {
            self.open_midi_settings();
        }
        let (input, tip) = self.midi_input_light(now);
        if light(ui, "MIDI in", input, &tip) {
            self.open_midi_settings();
        }
        if input == Shown::Unused && output == Shown::Unused {
            return;
        }
        let began = [&self.midi_lights.input, &self.midi_lights.output];
        let busy = began
            .iter()
            .filter_map(|light| light.began)
            .any(|began| now.saturating_duration_since(began) < ON.saturating_add(OFF));
        ui.ctx().request_repaint_after(if busy {
            Duration::from_millis(30)
        } else {
            LOOK
        });
    }

    fn midi_output_light(&mut self, now: Instant) -> (Shown, String) {
        let device = self.midi_device_name();
        let ports = self.playback.midi_out_ports();
        if device.is_none() && ports.is_empty() {
            let tip = "MIDI going out: no device is chosen\nClick for the settings";
            return (Shown::Unused, tip.to_owned());
        }
        let (sent, last) = self.playback.midi_sent();
        let mut lines = vec!["MIDI going out".to_owned()];
        if !ports.is_empty() {
            lines.push(format!("Connected: {}", ports.join(", ")));
        }
        if let Some(device) = device {
            let last = last.map_or_else(
                || "nothing sent yet".to_owned(),
                |message| format!("last sent {message}"),
            );
            lines.push(format!("Your device ({device}): {last}"));
        }
        let error = self.playback.midi_out_error();
        lines.extend(error.clone());
        lines.push("Click for the settings".to_owned());
        let shown = if self.midi_lights.output.lit(sent, now) {
            Shown::Lit
        } else if error.is_some() {
            Shown::Failed
        } else {
            Shown::Idle
        };
        (shown, lines.join("\n"))
    }

    fn midi_input_light(&mut self, now: Instant) -> (Shown, String) {
        let lit = self.midi_lights.input.lit(self.midi_inputs.received(), now);
        let connected = self.midi_inputs.connected().is_some();
        let state = match &self.settings.midi_input_port {
            None => "MIDI coming in: no instrument is chosen".to_owned(),
            Some(port) if connected => format!("MIDI coming in\n{port}"),
            Some(port) => format!("MIDI coming in\n{port} is not connected"),
        };
        let shown = match (connected, lit) {
            (false, _) => Shown::Unused,
            (true, true) => Shown::Lit,
            (true, false) => Shown::Idle,
        };
        (shown, format!("{state}\nClick for the settings"))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]
    use super::*;

    #[test]
    fn a_light_goes_on_for_each_message_and_blinks_in_a_stream() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut light = Light::default();
        assert!(!light.lit(0, at(0)));
        assert!(light.lit(1, at(10)));
        assert!(
            light.lit(2, at(50)),
            "the second one is shown by the same light"
        );
        assert!(!light.lit(2, at(110)));
        assert!(!light.lit(2, at(500)));
        // A stream: on, off, on.
        let stream: Vec<bool> = (0..6).map(|n| light.lit(3 + n, at(600 + n * 50))).collect();
        assert_eq!(stream, [true, true, false, true, true, false]);
        // Connected again, it counts from 0 and stays dark.
        assert!(!light.lit(0, at(2_000)));
        assert!(light.lit(1, at(2_100)));
    }
}
