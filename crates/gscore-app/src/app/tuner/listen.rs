//! Tuner listening controls (desktop; in a browser the microphone, see
//! [`super::super::live_input`], without the monitor switch). The tuner reads the app's live input
//! ([`super::super::live_input`]): it opens while the tuner listens, and a lost input is
//! opened again every two seconds. The tuner sits in front of the sound chains: its
//! switch decides whether the input goes on into the monitored track's chain while it
//! listens (off each time the tuner opens).

use egui::{Align, Layout, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::super::live_input::InputState;
use super::{GuitarScoreApp, note_name, offsets, style};

mod readout;

#[cfg(not(target_arch = "wasm32"))]
const PASSTHROUGH_HELP: &str = "Unmute to hear your input through the monitored track’s sound chain while tuning. Choose the track with the loudspeaker in the track grid.\n\nStart at low volume. If you’re using a microphone, consider headphones to avoid loud feedback from speakers.";

#[derive(Debug, Default)]
pub(super) struct Listening {
    readout: readout::Readout,
    target: Option<(u8, u8)>,
    /// Tune with the shown track's capo in place: string targets are raised by its fret.
    with_capo: bool,
    /// The input goes on into the monitored chain while the tuner listens.
    passthrough: bool,
}

impl Listening {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut GuitarScoreApp,
        strings: &[(u8, u8)],
        capo: u8,
        window: bool,
    ) -> bool {
        app.live_input.tuner_listening(self.passthrough);
        let state = app.live_input.state(&app.settings.audio_input);
        if app.live_input.listening() {
            self.readout
                .update(ui.input(|i| i.time), app.live_input.fresh());
        } else {
            self.readout = readout::Readout::default();
        }
        if input_line(ui, app, window) {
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
        let level = if window {
            style::tokens(ui).control
        } else {
            style::tokens(ui).control_hover
        };
        display(ui, &mut self.readout, target, state, level);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(if window { 4.0 } else { 3.0 }, 4.0);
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
                    "Tune with the capo in place: each string\u{2019}s target is {capo} \
                     semitones higher. Off: tune the open strings without it."
                ));
        }
        offsets::editor(ui, app, strings);
        // A browser does not monitor: nothing to pass on.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut muted = !self.passthrough;
            let switch = if window {
                ui.add(style::switch(&mut muted, "Mute monitor"))
            } else {
                crate::app::practice::switch_row(ui, &mut muted, "Mute monitor")
            };
            if switch.on_hover_text(PASSTHROUGH_HELP).changed() || muted == self.passthrough {
                self.passthrough = !muted;
            }
        }
        let problem = app.live_input.problem().map(str::to_owned);
        match state {
            InputState::Failed => {
                ui.colored_label(ui.visuals().error_fg_color, problem.unwrap_or_default());
            }
            InputState::Lost => {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{} Listening resumes when it is back.",
                        problem.unwrap_or_default()
                    ),
                );
            }
            _ => {
                if let Some(error) = &app.live_input.monitor_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else if !window {
                    // The practice drawer keeps to what helps to tune: only the hint for a
                    // silent input.
                    if (self.readout.meter)
                        .is_some_and(|meter| meter.peak == 0.0 && meter.reading.is_none())
                    {
                        ui.label(RichText::new("Check system mic mute and gain").weak());
                    }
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
                    ui.label(
                        RichText::new("Audio stays on this device and is never saved.").weak(),
                    );
                }
            }
        }
        let retry = matches!(state, InputState::Failed | InputState::Lost);
        // The drawer's page has no Close (its back arrow leaves it): only Retry, when
        // there is something to retry.
        if !window && !retry {
            return false;
        }
        ui.separator();
        let mut close = false;
        // A full-height footer would retain the space of the expanded offsets.
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), ui.spacing().interact_size.y),
            Layout::right_to_left(Align::Center),
            |ui| {
                if window {
                    close = ui.button("Close").clicked();
                }
                if retry && ui.button("Retry").clicked() {
                    ui.ctx().request_repaint();
                    app.live_input.retry();
                }
            },
        );
        close
    }
}

/// The chosen input, its channel and A4, with the way to Audio I/O (in a browser the
/// input it opened, and why that is not the one chosen). Returns whether Audio I/O… was
/// clicked. The practice drawer's page (not the `window`) leaves the channel out.
fn input_line(ui: &mut Ui, app: &GuitarScoreApp, window: bool) -> bool {
    let input = &app.settings.audio_input;
    // The drawer's page is low: one line there, its name cut before the button.
    #[cfg(not(target_arch = "wasm32"))]
    if !window {
        let name = input.name.as_deref().or(input.device.as_deref());
        let name = name.unwrap_or("No input selected");
        let line = vec2(ui.available_width(), ui.spacing().interact_size.y);
        return ui
            .allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
                let settings = ui.button("Audio I/O…").clicked();
                ui.label(RichText::new(format!("A4 = {} Hz", input.reference_a)).weak());
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(name).truncate());
                });
                settings
            })
            .inner;
    }
    #[cfg(not(target_arch = "wasm32"))]
    ui.label(
        input
            .name
            .as_deref()
            .or(input.device.as_deref())
            .unwrap_or("No input selected"),
    );
    #[cfg(target_arch = "wasm32")]
    {
        let info = app.live_input.info();
        let name = info.as_ref().map_or_else(
            || {
                input
                    .name
                    .clone()
                    .unwrap_or_else(|| "Browser default microphone".to_owned())
            },
            |info| info.label.clone(),
        );
        ui.label(name);
        if let Some(info) = info {
            let warn = ui.visuals().warn_fg_color;
            // The same name is the chosen input (under a new id the tuner finds again).
            if info.fell_back && input.name.as_ref() != Some(&info.label) {
                let chosen = input.name.as_deref().unwrap_or("The chosen input");
                ui.colored_label(
                    warn,
                    format!("\u{201c}{chosen}\u{201d} is not available: listening to the browser\u{2019}s default input."),
                );
            }
            if info.mixed {
                let channels = if info.channels == 1 {
                    "1 channel".to_owned()
                } else {
                    format!("{} channels", info.channels)
                };
                ui.colored_label(
                    warn,
                    format!("The browser gives {channels} for this input: all are mixed."),
                );
            }
        }
    }
    let mut settings = false;
    ui.horizontal(|ui| {
        let mut text = format!("A4 = {} Hz", input.reference_a);
        if window {
            let channel = if input.channel == 0 {
                "Mono mix".to_owned()
            } else {
                format!("Channel {}", input.channel)
            };
            text = format!("{channel}   ·   {text}");
        }
        ui.label(text);
        settings = ui.button("Audio I/O…").clicked();
    });
    settings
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

fn display(
    ui: &mut Ui,
    readout: &mut readout::Readout,
    target: Option<(u8, f32)>,
    state: InputState,
    level: egui::Color32,
) {
    let meter = readout.meter;
    let tokens = style::tokens(ui);
    let reading = meter.and_then(|m| m.reading);
    let cents = reading.map(|r| offset(r, target));
    let title = match reading {
        Some(r) => format!("{}   {:.2} Hz", note_name(r.note), r.frequency),
        None => match state {
            InputState::Lost => "Waiting for the input".into(),
            InputState::Muted => "Input muted".into(),
            InputState::NoDevice => "No input selected".into(),
            InputState::Failed => "Not listening".into(),
            InputState::Open if meter.is_none() => "Opening input…".into(),
            InputState::Open if meter.is_some_and(|m| m.peak > 0.0) => "No clear pitch".into(),
            InputState::Open => "No signal".into(),
        },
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
            None => match state {
                InputState::Lost if cfg!(target_arch = "wasm32") => {
                    "Connect the microphone again".into()
                }
                InputState::Failed if cfg!(target_arch = "wasm32") => {
                    "Retry or play a reference tone".into()
                }
                InputState::Open if cfg!(target_arch = "wasm32") && meter.is_none() => {
                    "Allow the microphone if the browser asks".into()
                }
                InputState::Lost => "Plug it back in or choose another input in Audio I/O".into(),
                InputState::Muted => "Unmute the Input strip in the Mixer to tune".into(),
                InputState::NoDevice => {
                    "Choose an input in Audio I/O or play a reference tone".into()
                }
                InputState::Failed => {
                    "Check your input in Audio I/O or play a reference tone".into()
                }
                InputState::Open => "Play one string at a time".into(),
            },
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
    if let (Some(r), Some(c)) = (reading, cents) {
        let (position, moving) = readout::Dot::sample(
            &mut readout.dot,
            ui.input(|i| i.time),
            target.unwrap_or((r.note, 0.0)),
            c,
        );
        if moving {
            ui.ctx().request_repaint();
        }
        let x = scale.center().x + scale.width() * position / 100.0;
        painter.circle_filled(pos2(x, scale.center().y), 7.0, tokens.accent);
    } else {
        readout.dot = None;
    }
    ui.horizontal(|ui| crate::app::input_level::show_on(ui, meter.map(|m| m.peak), level));
}
