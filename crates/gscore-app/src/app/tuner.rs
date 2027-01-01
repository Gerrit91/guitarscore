//! The tuner: desktop listening and a reference tone for tuning by ear.
//!
//! The window shows the tone as a wave (denser for higher notes, moving while it sounds),
//! the chosen note and its frequency,
//! a note picker, the shown track's open strings as quick choices, and Play/Stop. The tone
//! comes from `gscore_audio::TunerPlayer` on the default output device; the rest of the app
//! keeps working while it sounds.

use egui::{Align, Layout, Margin, Pos2, RichText, Sense, Stroke, vec2};
use gscore_model::{Pitch, TrackIndex};

use super::GuitarScoreApp;
use super::shape_editor::Outcome;
use super::style;

mod listen;
mod offsets;

/// The dialog's content width and height.
const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 430.0;
/// The lowest and highest note the picker offers (C1 to C8).
const LOWEST_NOTE: u8 = 24;
const HIGHEST_NOTE: u8 = 108;
/// A4 (MIDI 69) is 440 Hz.
const CONCERT_A: f32 = 440.0;
const CONCERT_A_NOTE: u8 = 69;

/// What the window asks the tone player to do after it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToneRequest {
    /// Play (or retune to) this note.
    Play(u8),
    /// Silence the tone.
    Stop,
}

/// A reference tone (a sine wave) for tuning by ear: the tuner window's note, and the
/// tuning dialog's play buttons (one per string).
#[derive(Debug, Default)]
pub(super) struct Tone {
    reference: Option<f32>,
    cents: f32,
    /// The tone generator, once it was started.
    player: Option<gscore_audio::TunerPlayer>,
    /// The audio output the generator plays through (`None`: the default).
    device: Option<String>,
    /// Why the tone does not sound, if it does not.
    error: Option<String>,
}

impl Tone {
    fn hz(&self, note: u8) -> f32 {
        self.adjusted_hz(note, self.cents)
    }

    fn adjusted_hz(&self, note: u8, cents: f32) -> f32 {
        frequency(note)
            * (self.reference.unwrap_or(CONCERT_A) / CONCERT_A)
            * 2.0_f32.powf(cents / 1200.0)
    }

    /// Plays `note` (a MIDI note number), starting the output the first time and retuning
    /// it afterwards. Returns the reason when it cannot sound.
    pub(super) fn play(&mut self, note: u8, device: Option<&str>) -> Option<String> {
        // A device that failed (unplugged, busy) is opened again on the next Play, and so
        // is one the user has since replaced in the settings.
        if self
            .player
            .as_ref()
            .is_some_and(|player| player.error().is_some())
            || self.device.as_deref() != device
        {
            self.player = None;
        }
        if self.player.is_none() {
            self.device = device.map(str::to_owned);
            match gscore_audio::TunerPlayer::start_on(self.device.clone()) {
                Ok(player) => self.player = Some(player),
                Err(error) => return Some(error.to_string()),
            }
        }
        let Some(player) = &self.player else {
            return Some("the tone did not start".to_owned());
        };
        match player.play(self.hz(note)) {
            Ok(()) => None,
            Err(error) => Some(error.to_string()),
        }
    }

    /// Silences the tone.
    pub(super) fn stop(&mut self) {
        if let Some(player) = &self.player {
            player.stop();
        }
    }

    /// Whether it is sounding.
    pub(super) fn playing(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.is_playing())
    }

    /// Why it does not sound, if it does not.
    pub(super) fn error(&self) -> Option<String> {
        self.error
            .clone()
            .or_else(|| self.player.as_ref().and_then(|player| player.error()))
    }

    /// Plays `note` through `device` and keeps its error, if it could not sound.
    pub(super) fn play_and_remember(&mut self, note: u8, device: Option<&str>) {
        let error = self.play(note, device);
        self.error = error;
    }

    /// Takes a failure the player reports on its own (the device went away) into `error`.
    pub(super) fn remember_error(&mut self) {
        if let Some(error) = self.player.as_ref().and_then(|player| player.error()) {
            self.error = Some(error);
        }
    }
}

/// The open tuner.
#[derive(Debug)]
pub(super) struct TunerState {
    /// Where the window sits.
    pos: Option<Pos2>,
    /// The note whose frequency is played (a MIDI note number).
    note: u8,
    string: Option<u8>,
    /// The tone it plays.
    tone: Tone,
    listen: Option<listen::Listening>,
}

impl Default for TunerState {
    fn default() -> Self {
        TunerState {
            pos: None,
            // A4: the usual reference.
            note: CONCERT_A_NOTE,
            string: None,
            tone: Tone::default(),
            // Listening makes a browser ask for the microphone: it opens on the tone until
            // one was heard ([`GuitarScoreApp::open_tuner`]).
            listen: (!cfg!(target_arch = "wasm32")).then(listen::Listening::default),
        }
    }
}

/// The frequency of a MIDI note, in hertz.
pub(super) fn frequency(note: u8) -> f32 {
    let semitones = f32::from(note) - f32::from(CONCERT_A_NOTE);
    CONCERT_A * 2.0_f32.powf(semitones / 12.0)
}

/// The note name of a MIDI note ("A4", "E2").
fn note_name(note: u8) -> String {
    Pitch::new(note).map_or_else(|_| "?".to_owned(), |pitch| pitch.to_string())
}

/// `note` moved by `step` semitones, clamped to the picker's range.
fn semitone(note: u8, step: i8) -> u8 {
    let moved = i16::from(note).saturating_add(i16::from(step));
    let low = i16::from(LOWEST_NOTE);
    let high = i16::from(HIGHEST_NOTE);
    u8::try_from(moved.clamp(low, high)).unwrap_or(note)
}

impl GuitarScoreApp {
    /// Opens the tuner window (or brings it up again).
    pub(super) fn open_tuner(&mut self) {
        if self.tuner.is_none() {
            #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
            let mut tuner = TunerState::default();
            #[cfg(target_arch = "wasm32")]
            if self.live_input.allowed() {
                tuner.listen = Some(listen::Listening::default());
            }
            self.tuner = Some(tuner);
        }
    }

    /// Closes the tuner window, silencing its tone.
    pub(super) fn close_tuner(&mut self) {
        if let Some(mut tuner) = self.tuner.take() {
            tuner.tone.stop();
        }
    }

    /// The tuner window, while it is open.
    pub(super) fn show_tuner(&mut self, ctx: &egui::Context) {
        // The practice view shows the tuner as a page in its drawer, not as a window.
        if self.practice.shown {
            return;
        }
        let strings = self.shown_open_strings();
        let capo = self.shown_capo();
        let Some(mut tuner) = self.tuner.take() else {
            return;
        };
        // A device that failed after it was opened.
        tuner.tone.remember_error();
        tuner.tone.reference = Some(self.settings.audio_input.reference_a);

        let title = "Tuner";
        let size = vec2(WIDTH + 32.0, HEIGHT);
        let pos = *tuner
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut outcome = Outcome::Open;
        let mut request = None;
        let (width, side) = (WIDTH, 16);
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .frame(style::window_frame(ctx))
            .current_pos(pos)
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut tuner.pos) {
                    outcome = Outcome::Cancel;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(side, 12))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        modes(ui, &mut tuner);
                        if let Some(listen) = &mut tuner.listen {
                            if listen.show(ui, self, &strings, capo, true)
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                outcome = Outcome::Cancel;
                            }
                            return;
                        }
                        let playing = tuner.tone.playing();
                        let (asked, close) = body(ui, &mut tuner, width, &strings, self, true);
                        request = asked;
                        if close {
                            outcome = Outcome::Cancel;
                        }
                        if outcome == Outcome::Open {
                            // A focused button already takes Space as its click.
                            let focused = ui.memory(|memory| memory.focused().is_some());
                            ui.input(|input| {
                                if input.key_pressed(egui::Key::Escape) {
                                    outcome = Outcome::Cancel;
                                } else if input.key_pressed(egui::Key::Space) && !focused {
                                    request = Some(if playing {
                                        ToneRequest::Stop
                                    } else {
                                        ToneRequest::Play(tuner.note)
                                    });
                                }
                            });
                        }
                    });
            });
        match request {
            Some(ToneRequest::Play(note)) => tuner
                .tone
                .play_and_remember(note, self.playback.output_device()),
            Some(ToneRequest::Stop) => tuner.tone.stop(),
            None => {}
        }
        match outcome {
            Outcome::Cancel | Outcome::Apply | Outcome::Remove | Outcome::Listen => {
                tuner.tone.stop();
            }
            Outcome::Open => self.tuner = Some(tuner),
        }
    }
}

/// The row that switches between the reference tone and listening, with the space under it.
impl TunerState {
    /// Listens, or plays a tone.
    fn choose(&mut self, listens: bool) {
        if !listens {
            self.listen = None;
        } else if self.listen.is_none() {
            self.tone = Tone::default();
            self.listen = Some(listen::Listening::default());
        }
    }
}

fn modes(ui: &mut egui::Ui, tuner: &mut TunerState) {
    ui.horizontal(|ui| {
        let tokens = style::tokens(ui);
        let tone = style::choice_button(tuner.listen.is_none(), "Play a tone", tokens);
        let listen = style::choice_button(tuner.listen.is_some(), "Listen", tokens);
        if ui.add(tone).clicked() {
            tuner.choose(false);
        }
        if ui.add(listen).clicked() {
            tuner.choose(true);
        }
    });
    ui.add_space(6.0);
}

/// The tuner's controls across `width`: the wave, the note and its frequency, the note's
/// stepper, the shown track's open strings and Play or Stop; in the `window` also Close.
/// Returns the tone asked for and whether Close was pressed.
fn body(
    ui: &mut egui::Ui,
    tuner: &mut TunerState,
    width: f32,
    strings: &[(u8, u8)],
    app: &mut GuitarScoreApp,
    window: bool,
) -> (Option<ToneRequest>, bool) {
    let mut request = None;
    let mut close = false;
    let playing = tuner.tone.playing();
    let active = tuner
        .string
        .and_then(|number| strings.iter().position(|&s| s == (number, tuner.note)));
    let cents = match active {
        Some(i) => offsets::values(app, strings)
            .get(i)
            .copied()
            .unwrap_or_default(),
        None => offsets::reference(app, strings, tuner.note),
    };
    if tuner.tone.cents != cents {
        tuner.tone.cents = cents;
        if playing {
            request = Some(ToneRequest::Play(tuner.note));
        }
    }
    picture(ui, tuner.note, playing, if window { 104.0 } else { 64.0 });
    ui.add_space(8.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(note_name(tuner.note))
                .size(34.0)
                .strong()
                .color(style::tokens(ui).text),
        );
        ui.label(
            RichText::new(format!("{:.2} Hz", tuner.tone.hz(tuner.note)))
                .size(14.0)
                .color(style::tokens(ui).text_weak),
        );
    });
    ui.add_space(8.0);
    let mut note = tuner.note;
    let mut picked = false;
    // In the drawer a finger steps the note.
    let step = |sign| {
        let wide = if window { 0.0 } else { 40.0 };
        egui::Button::new(sign).min_size(vec2(wide, 0.0))
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Note").color(style::tokens(ui).text_weak));
        if ui
            .add_enabled(note > LOWEST_NOTE, step("−"))
            .on_hover_text("A semitone lower")
            .clicked()
        {
            note = semitone(note, -1);
        }
        let combo = egui::ComboBox::from_id_salt("tuner_note")
            .selected_text(note_name(note))
            .width((width - 140.0).max(80.0))
            .show_ui(ui, |ui| {
                for candidate in (LOWEST_NOTE..=HIGHEST_NOTE).rev() {
                    picked |= ui
                        .selectable_value(
                            &mut note,
                            candidate,
                            format!(
                                "{} — {:.2} Hz",
                                note_name(candidate),
                                tuner.tone.adjusted_hz(
                                    candidate,
                                    offsets::reference(app, strings, candidate)
                                )
                            ),
                        )
                        .clicked();
                }
            });
        ui.ctx().accesskit_node_builder(combo.response.id, |node| {
            node.set_label("Note to play");
        });
        if ui
            .add_enabled(note < HIGHEST_NOTE, step("+"))
            .on_hover_text("A semitone higher")
            .clicked()
        {
            note = semitone(note, 1);
        }
    });
    if note != tuner.note || (picked && tuner.string.is_some()) {
        tuner.string = None;
        tuner.tone.cents = offsets::reference(app, strings, note);
        tuner.note = note;
        request = Some(ToneRequest::Play(note));
    }
    if window {
        offsets::reference_editor(ui, app, strings, note, active);
    }
    let corrections = offsets::values(app, strings);
    if !strings.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new("Open string of the shown track")
                .small()
                .color(style::tokens(ui).text_weak),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (i, &(number, pitch)) in strings.iter().enumerate() {
                let cents = corrections.get(i).copied().unwrap_or_default();
                let label = offsets::label(number, pitch, cents);
                let sounding = active == Some(i) && playing;
                if ui
                    .add(egui::Button::new(label).selected(active == Some(i)))
                    .on_hover_text(format!(
                        "{} — {:.2} Hz",
                        note_name(pitch),
                        tuner.tone.adjusted_hz(pitch, cents)
                    ))
                    .clicked()
                {
                    if sounding {
                        request = Some(ToneRequest::Stop);
                    } else {
                        tuner.note = pitch;
                        tuner.string = Some(number);
                        tuner.tone.cents = cents;
                        request = Some(ToneRequest::Play(pitch));
                    }
                }
            }
        });
    }
    if let Some(error) = tuner.tone.error() {
        ui.add_space(4.0);
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 30.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            let button = |text: &str| egui::Button::new(text).min_size(vec2(96.0, 28.0));
            if window && ui.add(button("Close")).clicked() {
                close = true;
            }
            let tokens = style::tokens(ui);
            let text = if playing { "Stop" } else { "Play" };
            let tone = egui::Button::new(RichText::new(text).color(tokens.on_accent))
                .fill(tokens.accent)
                .min_size(vec2(96.0, 28.0));
            if ui.add(tone).clicked() {
                request = Some(if playing {
                    ToneRequest::Stop
                } else {
                    ToneRequest::Play(tuner.note)
                });
            }
        },
    );
    (request, close)
}

impl GuitarScoreApp {
    /// The tuner as the practice view's drawer page, across `width`, listening or playing
    /// a tone as the window does but without its Close: it starts with the page, and stops
    /// when the page is left (see [`Self::practice_tuner_kept`]).
    pub(super) fn tuner_page(&mut self, ui: &mut egui::Ui, width: f32) {
        self.open_tuner();
        let strings = self.shown_open_strings();
        let capo = self.shown_capo();
        let Some(mut tuner) = self.tuner.take() else {
            return;
        };
        let listens = tuner.listen.is_some();
        let choices = [
            super::practice::Segment::new("Listen", listens),
            super::practice::Segment::new("Play a tone", !listens),
        ];
        match super::practice::segment_row(ui, &choices) {
            Some(0) => tuner.choose(true),
            Some(_) => tuner.choose(false),
            None => {}
        }
        ui.add_space(10.0);
        if let Some(listen) = &mut tuner.listen {
            // Audio I/O… opens the settings as a sheet over the page, which stays.
            super::practice::panel(ui, |ui| listen.show(ui, self, &strings, capo, false));
            self.tuner = Some(tuner);
            return;
        }
        tuner.tone.remember_error();
        tuner.tone.reference = Some(self.settings.audio_input.reference_a);
        // The note's row keeps to what the card and its larger buttons leave.
        let (request, _) = super::practice::panel(ui, |ui| {
            body(ui, &mut tuner, width - 30.0, &strings, self, false)
        });
        match request {
            Some(ToneRequest::Play(note)) => tuner
                .tone
                .play_and_remember(note, self.playback.output_device()),
            Some(ToneRequest::Stop) => tuner.tone.stop(),
            None => {}
        }
        self.tuner = Some(tuner);
    }

    /// The shown track's capo fret (0 without one).
    fn shown_capo(&self) -> u8 {
        self.tabs
            .get(self.active)
            .and_then(|tab| {
                tab.document
                    .song()
                    .track(TrackIndex::new(tab.track))
                    .and_then(|track| track.capo().ok())
            })
            .unwrap_or_default()
    }

    /// The shown track's open strings, for quick choices (empty without a tuning).
    fn shown_open_strings(&self) -> Vec<(u8, u8)> {
        self.tabs
            .get(self.active)
            .and_then(|tab| {
                tab.document
                    .song()
                    .track(TrackIndex::new(tab.track))
                    .and_then(|track| track.tuning().ok().flatten())
            })
            .unwrap_or_default()
            .into_iter()
            .map(|string| (string.string.get(), string.pitch.get()))
            .collect()
    }
}

/// How many cycles of the wave the picture shows for `note`: one and a half at the
/// lowest note up to nine at the highest, evenly per octave, so a higher note reads as a
/// denser wave.
fn cycles(note: u8) -> f32 {
    let span = f32::from(HIGHEST_NOTE - LOWEST_NOTE);
    let t = (f32::from(note.clamp(LOWEST_NOTE, HIGHEST_NOTE) - LOWEST_NOTE) / span).clamp(0.0, 1.0);
    1.5 + t * 7.5
}

/// The picture: the reference tone as a sine wave across the panel. Its density follows
/// the pitch; while the tone sounds it is drawn in the accent color and moves, silent it
/// rests in a muted gray. It fades out at both ends.
fn picture(ui: &mut egui::Ui, note: u8, playing: bool, height: f32) {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, tokens.control);
    let inner = rect.shrink2(vec2(18.0, 16.0));
    let mid = inner.center().y;
    painter.line_segment(
        [
            egui::pos2(inner.left(), mid),
            egui::pos2(inner.right(), mid),
        ],
        Stroke::new(1.0, tokens.line),
    );

    let (color, amplitude, phase) = if playing {
        // A slow drift, the same for every pitch: it says "sounding", it is not the tone.
        let time = ui.input(|input| input.time) as f32;
        ui.ctx().request_repaint();
        (tokens.accent, inner.height() / 2.0, time * 0.8)
    } else {
        (tokens.text_weak, inner.height() * 0.32, 0.0)
    };
    let cycles = cycles(note);
    let steps = 240;
    let point = |step: usize| {
        let t = step as f32 / steps as f32;
        let angle = std::f32::consts::TAU * (t * cycles - phase);
        egui::pos2(
            inner.left() + t * inner.width(),
            mid - angle.sin() * amplitude,
        )
    };
    let points: Vec<_> = (0..=steps).map(point).collect();
    // Fade in and out over the outer fifth on each side.
    let (left, width) = (inner.left(), inner.width().max(1.0));
    let stroke = egui::epaint::PathStroke::new_uv(2.0, move |_, pos| {
        let t = ((pos.x - left) / width).clamp(0.0, 1.0);
        let edge = (t.min(1.0 - t) / 0.2).clamp(0.0, 1.0);
        color.gamma_multiply(edge * edge * (3.0 - 2.0 * edge))
    });
    painter.add(egui::epaint::PathShape::line(points, stroke));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrected_string_tones_respect_reference_a() {
        let tone = Tone {
            reference: Some(442.0),
            cents: -2.5,
            ..Tone::default()
        };
        assert!((1200.0 * (tone.hz(69) / 442.0).log2() + 2.5).abs() < 0.001);
        assert!((tone.adjusted_hz(69, 0.0) - 442.0).abs() < 0.001);
    }

    #[test]
    fn concert_a_is_440_hertz_and_the_octave_doubles_it() {
        assert!((frequency(69) - 440.0).abs() < 0.001);
        assert!((frequency(81) - 880.0).abs() < 0.001);
        assert!((frequency(57) - 220.0).abs() < 0.001);
        // The guitar's open low E.
        assert!((frequency(40) - 82.41).abs() < 0.02);
    }

    #[test]
    fn the_wave_gets_denser_with_the_pitch() {
        assert!((cycles(LOWEST_NOTE) - 1.5).abs() < 0.001);
        assert!((cycles(HIGHEST_NOTE) - 9.0).abs() < 0.001);
        assert!(cycles(40) < cycles(64) && cycles(64) < cycles(CONCERT_A_NOTE + 12));
    }

    #[test]
    fn the_semitone_buttons_stop_at_the_picker_ends() {
        assert_eq!(semitone(69, 1), 70);
        assert_eq!(semitone(69, -1), 68);
        assert_eq!(semitone(LOWEST_NOTE, -1), LOWEST_NOTE);
        assert_eq!(semitone(HIGHEST_NOTE, 1), HIGHEST_NOTE);
    }
}
