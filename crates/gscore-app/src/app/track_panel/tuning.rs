//! The tuning: the panel's "Tuning…" button and the dialog it opens. The dialog shows the
//! instrument's strings (the highest string at the top), lets the user pick a common tuning
//! (or one saved before) or set each string's open note, and changes the string count and the
//! capo. A tuning can be saved under a name of its own.
//!
//! OK turns all of it into one [`Command::Batch`], so the whole change is one undo step.

use egui::{Align, Layout, Margin, Pos2, RichText, vec2};
use gscore_edit::Command;
use gscore_model::{
    COMMON_TUNINGS, CommonTuning, MAX_STRINGS, MAX_TUNING_NAME, Pitch, StringNumber, TrackIndex,
};

use super::TrackPanel;
use crate::app::harmonic_editor::keys;
use crate::app::icons::{self, Icon};
pub(super) use crate::app::shape_editor::Outcome;
use crate::app::style;
use crate::settings::{MAX_TUNINGS, SavedTuning};

/// The notes a string can be tuned to in the list: C0 to B7 (MIDI 12 to 107), which covers
/// every string instrument. A tuning outside it is still shown and can be stepped.
const LOWEST: u8 = 12;
const HIGHEST: u8 = 107;

/// Width of the dialog's content.
const WIDTH: f32 = 430.0;

/// The open dialog.
#[derive(Debug)]
pub(super) struct TuningDialog {
    /// The track the tuning belongs to.
    track: usize,
    /// Where the window sits.
    pos: Option<Pos2>,
    /// The draft: string count, capo and each string's pitch (string 1 first).
    strings: usize,
    capo: u8,
    pitches: Vec<u8>,
    /// The values the dialog opened with, so OK only changes what differs.
    original_strings: usize,
    original_capo: u8,
    original_pitches: Vec<u8>,
    /// The tuning's name before, as the song has it or by its notes.
    original_name: Option<String>,
    /// The tuning last picked or saved here: its pitches, and its name if it is one of the
    /// user's own, which the song then takes over.
    picked: Option<(Vec<u8>, Option<String>)>,
    /// The name being typed for a tuning to save, and whether its field got the keyboard.
    naming: Option<(String, bool)>,
    /// Why OK is disabled, if the draft cannot become a command.
    error: Option<String>,
    /// A reference tone, for the play button beside each string.
    tone: super::super::tuner::Tone,
    /// The string whose tone is sounding, while one is: its play button then stops it.
    playing: Option<usize>,
    /// Why the reference tone does not sound, if it does not.
    tone_error: Option<String>,
    /// The string whose note list is open, so it scrolls to the note once, as it opens.
    open_list: Option<usize>,
    /// The audio output the reference tone plays through (the settings'; `None`: the
    /// default), set before each frame.
    pub(super) output_device: Option<String>,
}

impl TuningDialog {
    /// A dialog on `index`'s current tuning.
    pub(super) fn of(index: usize, snapshot: &TrackPanel) -> Self {
        let mut pitches: Vec<u8> = snapshot.tuning.iter().map(|s| s.pitch.get()).collect();
        if pitches.len() != snapshot.string_count {
            pitches = default_tuning(snapshot.string_count);
        }
        TuningDialog {
            track: index,
            pos: None,
            strings: snapshot.string_count.max(1),
            capo: snapshot.capo,
            original_strings: snapshot.string_count.max(1),
            original_capo: snapshot.capo,
            original_pitches: pitches.clone(),
            original_name: snapshot.tuning_name.clone(),
            picked: None,
            naming: None,
            pitches,
            error: None,
            tone: super::super::tuner::Tone::default(),
            playing: None,
            tone_error: None,
            open_list: None,
            output_device: None,
        }
    }

    /// Draws the window while it is open.
    /// `own` are the user's saved tunings, changed by saving and deleting one.
    pub(super) fn show(&mut self, ctx: &egui::Context, own: &mut Vec<SavedTuning>) -> Outcome {
        let title = "Tuning";
        let size = vec2(WIDTH + 32.0, 430.0);
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut outcome = Outcome::Open;
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut self.pos) {
                    outcome = Outcome::Cancel;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH);
                        self.body(ui, own);
                        if let Some(error) = &self.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        if let Some(error) = &self.tone_error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let mut reset = false;
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 30.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                let button =
                                    |text: &str| egui::Button::new(text).min_size(vec2(84.0, 28.0));
                                if ui.add(button("Cancel")).clicked() {
                                    outcome = Outcome::Cancel;
                                }
                                let tokens = style::tokens(ui);
                                let ok =
                                    egui::Button::new(RichText::new("OK").color(tokens.on_accent))
                                        .fill(tokens.accent)
                                        .min_size(vec2(84.0, 28.0));
                                if ui.add(ok).clicked() {
                                    outcome = Outcome::Apply;
                                }
                                if ui
                                    .add(button("Reset"))
                                    .on_hover_text("Back to standard tuning for these strings")
                                    .clicked()
                                {
                                    reset = true;
                                }
                            },
                        );
                        if reset {
                            self.pitches = default_tuning(self.strings);
                            self.error = None;
                        }
                        keys(ui, &mut outcome);
                    });
            });
        outcome
    }

    fn body(&mut self, ui: &mut egui::Ui, own: &mut Vec<SavedTuning>) {
        ui.label(
            RichText::new(
                "String 1 is the highest. Pick a tuning, or set each string's open note and save \
                 it as your own; the capo and the string count are below.",
            )
            .weak(),
        );
        ui.add_space(6.0);

        self.tunings(ui, own);

        ui.add_space(8.0);
        // The strings, and beside them a bracket over all of them that tunes every string a
        // semitone down or up at once (the whole instrument down to Eb, say); a step that
        // would take a string out of range is not taken.
        let mut centers = Vec::new();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| self.strings_visual(ui, &mut centers));
            ui.add_space(14.0);
            let (down, up) = all_strings(ui, &centers);
            let shift = |pitches: &[u8], up: bool| -> Option<Vec<u8>> {
                pitches
                    .iter()
                    .map(|&pitch| {
                        if up {
                            pitch.checked_add(1).filter(|pitch| *pitch <= 127)
                        } else {
                            pitch.checked_sub(1)
                        }
                    })
                    .collect()
            };
            if let Some(shifted) = (down || up).then(|| shift(&self.pitches, up)).flatten() {
                self.pitches = shifted;
                self.error = None;
            }
        });
        ui.add_space(8.0);

        // String count and capo.
        ui.horizontal(|ui| {
            ui.label("Strings");
            let response = ui.add(
                egui::DragValue::new(&mut self.strings)
                    .range(1..=MAX_STRINGS)
                    .speed(1)
                    .update_while_editing(false),
            );
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label("Strings"));
            ui.add_space(12.0);
            ui.label("Capo");
            let response = ui.add(
                egui::DragValue::new(&mut self.capo)
                    .range(0..=127)
                    .speed(1)
                    .update_while_editing(false),
            );
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label("Capo"));
            if self.capo == 0 {
                ui.label(RichText::new("none").weak());
            }
        });
        // Keep the drafts in step with the string count: a new string starts in fourths
        // below the lowest, as the model adds it.
        if self.pitches.len() != self.strings {
            if self.strings > self.pitches.len() {
                let mut pitch = self
                    .pitches
                    .last()
                    .copied()
                    .unwrap_or_else(|| default_tuning(1).first().copied().unwrap_or(64));
                while self.pitches.len() < self.strings {
                    pitch = pitch.saturating_sub(5);
                    self.pitches.push(pitch);
                }
            } else {
                self.pitches.truncate(self.strings);
            }
        }
    }

    /// The saved tuning the draft is: the one picked, or the first with its notes.
    fn own_tuning(&self, own: &[SavedTuning]) -> Option<usize> {
        let is_draft = |saved: &SavedTuning| saved.pitches.iter().rev().eq(self.pitches.iter());
        let picked = self.picked.as_ref().and_then(|(_, name)| name.as_ref());
        let by_name = |saved: &SavedTuning| is_draft(saved) && Some(&saved.name) == picked;
        let found = own.iter().position(by_name);
        found.or_else(|| own.iter().position(is_draft))
    }

    /// The list of the user's own and the common tunings, and the buttons that save the draft
    /// and delete a saved one.
    fn tunings(&mut self, ui: &mut egui::Ui, own: &mut Vec<SavedTuning>) {
        let mine = self.own_tuning(own);
        let matching = COMMON_TUNINGS.iter().find(|preset| {
            preset
                .pitches
                .iter()
                .rev()
                .copied()
                .eq(self.pitches.iter().copied())
        });
        // As the track's button names it: by the song's own name while nothing changed, and by
        // its notes where neither list has it.
        let untouched = self.picked.is_none() && self.pitches == self.original_pitches;
        let label = self.original_name.as_ref().filter(|_| untouched);
        let by_song = label.filter(|name| Some(*name) != by_notes(&self.pitches).as_ref());
        let shown = by_song
            .cloned()
            .or_else(|| {
                let saved = mine.and_then(|index| own.get(index));
                saved.map(|saved| saved.name.clone())
            })
            .or_else(|| matching.map(|preset| preset.name.to_owned()))
            .or_else(|| by_notes(&self.pitches))
            .unwrap_or_else(|| "Custom".to_owned());
        let mut picked: Option<(Vec<u8>, Option<String>)> = None;
        let mut delete = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tuning").color(style::tokens(ui).text_weak));
            // Only tunings for as many strings as the draft has: picking one never turns a
            // 4-string bass into a 6-string (the string count is set below).
            let strings = self.strings;
            let combo = egui::ComboBox::from_id_salt("common_tuning")
                .selected_text(shown)
                .width(WIDTH - 130.0)
                .show_ui(ui, |ui| {
                    let heading = |ui: &mut egui::Ui, text: &str| {
                        ui.label(RichText::new(text).weak().small());
                    };
                    let fitting: Vec<(usize, &SavedTuning)> = own
                        .iter()
                        .enumerate()
                        .filter(|(_, saved)| saved.pitches.len() == strings)
                        .collect();
                    if !fitting.is_empty() {
                        heading(ui, "Your tunings");
                    }
                    for (index, saved) in &fitting {
                        let label = ui.selectable_label(mine == Some(*index), &saved.name);
                        if label.clicked() {
                            let pitches = saved.pitches.iter().rev().copied().collect();
                            picked = Some((pitches, Some(saved.name.clone())));
                            ui.close();
                        }
                    }
                    let common: Vec<&CommonTuning> = COMMON_TUNINGS
                        .iter()
                        .filter(|preset| preset.pitches.len() == strings)
                        .collect();
                    if common.is_empty() {
                        heading(ui, &format!("No common tuning for {strings} strings"));
                    } else if !fitting.is_empty() {
                        ui.separator();
                        heading(ui, "Common tunings");
                    }
                    for preset in common {
                        let label = format!("{} ({} strings)", preset.name, preset.pitches.len());
                        let on = mine.is_none() && matching == Some(preset);
                        if ui.selectable_label(on, label).clicked() {
                            picked = Some((preset.pitches.iter().rev().copied().collect(), None));
                            ui.close();
                        }
                    }
                });
            ui.ctx().accesskit_node_builder(combo.response.id, |node| {
                node.set_label("Tunings");
            });
            let room = own.len() < MAX_TUNINGS;
            let save = ui.add_enabled_ui(room, |ui| {
                let tip = "Save this tuning under a name, to use it in any song";
                icons::button(ui, Icon::Save, "Save this tuning", tip).on_disabled_hover_text(
                    format!(
                        "{tip}\nThere is room for {MAX_TUNINGS} saved tunings: delete one first"
                    ),
                )
            });
            if save.inner.clicked() {
                let name = mine.and_then(|index| own.get(index));
                let name = name.map(|saved| saved.name.clone()).unwrap_or_default();
                self.naming = match self.naming {
                    Some(_) => None,
                    None => Some((name, false)),
                };
            }
            let remove = ui.add_enabled_ui(mine.is_some(), |ui| {
                let tip = "Delete this saved tuning (songs keep it)";
                icons::button(ui, Icon::Delete, "Delete this tuning", tip).on_disabled_hover_text(
                    "Delete this saved tuning\nThe tuning chosen is not one of your saved ones",
                )
            });
            delete = remove.inner.clicked();
        });
        if let Some(picked) = picked {
            self.pitches.clone_from(&picked.0);
            self.picked = Some(picked);
            self.naming = None;
            self.error = None;
        }
        if delete
            && let Some(index) = mine
            && index < own.len()
        {
            own.remove(index);
            self.picked = None;
        }
        self.name_field(ui, own);
    }

    /// The field that names the tuning to save, while it is open: Enter saves, Escape closes
    /// it and leaves the window open.
    fn name_field(&mut self, ui: &mut egui::Ui, own: &mut Vec<SavedTuning>) {
        let Some((mut name, focused)) = self.naming.take() else {
            return;
        };
        let pressed = |key| ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
        let (enter, escape) = (pressed(egui::Key::Enter), pressed(egui::Key::Escape));
        if escape {
            return;
        }
        let mut save_it = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Save as").color(style::tokens(ui).text_weak));
            let field = egui::TextEdit::singleline(&mut name)
                .hint_text("Name of the tuning")
                .char_limit(MAX_TUNING_NAME)
                .desired_width(WIDTH - 150.0);
            let response = ui.add(field);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label("Name of the tuning");
            });
            if !focused {
                response.request_focus();
            }
            let trimmed = !name.trim().is_empty();
            save_it =
                ui.add_enabled(trimmed, egui::Button::new("Save")).clicked() || (enter && trimmed);
        });
        if save_it {
            let name = name.trim();
            save(own, name, &self.pitches);
            self.picked = Some((self.pitches.clone(), Some(name.to_owned())));
        } else {
            self.naming = Some((name, true));
        }
    }

    /// The strings as a headstock: a nut at the left and one line per string, thickest for
    /// the lowest, with its note beside it.
    /// `centers` gets each string's line height, for the bracket beside them.
    fn strings_visual(&mut self, ui: &mut egui::Ui, centers: &mut Vec<f32>) {
        let tokens = style::tokens(ui);
        let count = self.strings;
        for index in 0..count {
            let number = index.saturating_add(1);
            ui.horizontal(|ui| {
                let (line, _) = ui.allocate_exact_size(vec2(90.0, 16.0), egui::Sense::hover());
                let thickness = 1.0 + (index as f32 / count.max(1) as f32) * 2.4;
                let y = line.center().y;
                centers.push(y);
                // The nut.
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(line.left(), y - 6.0),
                        egui::pos2(line.left() + 4.0, y + 6.0),
                    ),
                    1.0,
                    tokens.text_weak,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(line.left() + 4.0, y),
                        egui::pos2(line.right(), y),
                    ],
                    egui::Stroke::new(thickness, tokens.text),
                );
                ui.label(
                    RichText::new(format!("String {number}"))
                        .small()
                        .color(tokens.text_weak),
                );
                let current = self.pitches.get(index).copied().unwrap_or(LOWEST);
                let mut pitch = current;
                let down_label = format!("String {number} a semitone lower");
                let up_label = format!("String {number} a semitone higher");
                let (down, up) = icons::step_pair(
                    ui,
                    (&down_label, "A semitone lower", true),
                    (&up_label, "A semitone higher", true),
                );
                if down {
                    pitch = pitch.saturating_sub(1);
                }
                // The list opens at the string's note (it runs from B7 down to C0).
                let just_opened = self.open_list != Some(index);
                let combo = egui::ComboBox::from_id_salt(("tuning_note", index))
                    .selected_text(note_name(current))
                    .width(58.0)
                    .show_ui(ui, |ui| {
                        for candidate in (LOWEST..=HIGHEST).rev() {
                            let response =
                                ui.selectable_value(&mut pitch, candidate, note_name(candidate));
                            if just_opened && candidate == current {
                                response.scroll_to_me(Some(Align::Center));
                            }
                        }
                    });
                if combo.inner.is_some() {
                    self.open_list = Some(index);
                } else if self.open_list == Some(index) {
                    self.open_list = None;
                }
                ui.ctx().accesskit_node_builder(combo.response.id, |node| {
                    node.set_label(format!("String {number} note"));
                });
                if up {
                    pitch = pitch.saturating_add(1).min(127);
                }
                // Hear the string: a reference tone of its open note, which the same
                // button stops again (the tone rings until it is stopped).
                let sounding = self.playing == Some(index) && self.tone.playing();
                let (icon, label, tip) = if sounding {
                    (
                        Icon::Stop,
                        format!("Stop string {number}"),
                        "Stop the reference tone",
                    )
                } else {
                    (
                        Icon::Play,
                        format!("Play string {number}"),
                        "Sound this string's open note",
                    )
                };
                if icons::accent_button(ui, icon, &label, tip, sounding).clicked() {
                    if sounding {
                        self.tone.stop();
                        self.playing = None;
                    } else {
                        let note = pitch.saturating_add(self.capo).min(127);
                        self.tone
                            .play_and_remember(note, self.output_device.as_deref());
                        self.tone_error = self.tone.error();
                        self.playing = if self.tone.playing() {
                            Some(index)
                        } else {
                            None
                        };
                    }
                }
                if pitch != current
                    && let Some(slot) = self.pitches.get_mut(index)
                {
                    *slot = pitch;
                }
            });
        }
    }

    /// Silences the reference tone the play buttons started.
    pub(super) fn stop_tone(&mut self) {
        self.tone.stop();
    }

    /// The change the draft describes: one batch, so it is one undo step.
    pub(super) fn commands(&self) -> Vec<Command> {
        let track = TrackIndex::new(self.track);
        let mut commands = Vec::new();
        if self.strings != self.original_strings {
            commands.push(Command::SetTrackStrings {
                track,
                strings: self.strings,
            });
        }
        if self.capo != self.original_capo {
            commands.push(Command::SetTrackCapo {
                track,
                capo: self.capo,
            });
        }
        for (index, &pitch) in self.pitches.iter().enumerate() {
            if self.original_pitches.get(index).copied() == Some(pitch) {
                continue;
            }
            let Ok(number) = u8::try_from(index.saturating_add(1)) else {
                continue;
            };
            let (Ok(string), Ok(pitch)) = (StringNumber::new(number), Pitch::new(pitch)) else {
                continue;
            };
            commands.push(Command::SetTrackStringPitch {
                track,
                string,
                pitch,
            });
        }
        // A tuning of the user's own brings its name; a common one takes such a name away.
        if let Some((_, name)) = self.picked.as_ref().filter(|(of, _)| *of == self.pitches) {
            let retuned =
                self.pitches != self.original_pitches || self.strings != self.original_strings;
            let known = if retuned {
                None
            } else {
                self.original_name.as_ref()
            };
            let by_notes = if retuned {
                None
            } else {
                by_notes(&self.pitches)
            };
            let wanted = name.as_ref().or(by_notes.as_ref());
            if wanted != known {
                commands.push(Command::SetTrackTuningName {
                    track,
                    name: name.clone().unwrap_or_default(),
                });
            }
        }
        match commands.len() {
            0 => Vec::new(),
            1 => commands,
            _ => vec![Command::Batch { commands }],
        }
    }

    /// The string count the draft asks for (for checking against the song).
    pub(super) fn strings(&self) -> usize {
        self.strings
    }

    /// The track the dialog changes.
    pub(super) fn track(&self) -> usize {
        self.track
    }

    /// Shows why OK cannot apply the draft.
    pub(super) fn set_error(&mut self, error: Option<String>) {
        self.error = error;
    }
}

/// The panel's button: the current tuning's name, or its notes where it has none, opening
/// the dialog.
pub(super) fn button(ui: &mut egui::Ui, snapshot: &TrackPanel, open: &mut bool) {
    let enabled = snapshot.kind == gscore_model::InstrumentKind::Strings && !snapshot.percussion;
    let notes = snapshot
        .tuning
        .iter()
        .rev()
        .map(|own| own.pitch.note_name());
    let name = match &snapshot.tuning_name {
        Some(name) => name.clone(),
        None if snapshot.tuning.is_empty() => "none".to_owned(),
        None => notes.collect::<Vec<_>>().join(" "),
    };
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(format!("Tuning: {name}…"))
            .truncate()
            .min_size(vec2(ui.available_width(), 24.0)),
    );
    if !enabled {
        response
            .clone()
            .on_disabled_hover_text("This track is not a string instrument, so it has no tuning");
    }
    if response
        .on_hover_text("Choose a common tuning or set each string's open note")
        .clicked()
    {
        *open = true;
    }
}

/// Beside the strings: a thin bracket over all of them, with a button above to tune every
/// string a semitone higher and one below to tune them a semitone lower. `centers` are the
/// strings' heights. Returns whether the lower and the higher button were clicked.
fn all_strings(ui: &mut egui::Ui, centers: &[f32]) -> (bool, bool) {
    const WIDTH: f32 = 92.0;
    const BUTTON: egui::Vec2 = vec2(44.0, 24.0);
    let (Some(&first), Some(&last)) = (centers.first(), centers.last()) else {
        return (false, false);
    };
    let tokens = style::tokens(ui);
    let left = ui.cursor().left();
    // At least room for both buttons and the caption between them.
    let height = (last - first + 16.0).max(BUTTON.y * 2.0 + 30.0);
    let rect = egui::Rect::from_min_size(egui::pos2(left, first - 8.0), vec2(WIDTH, height));
    ui.allocate_rect(rect, egui::Sense::hover());
    let painter = ui.painter_at(rect.expand(2.0));
    let stroke = egui::Stroke::new(1.0, tokens.text_weak);
    // The bracket: a line down the strings with a short tick at each, and a stem to the
    // buttons from its middle.
    let x = rect.left() + 5.0;
    painter.line_segment([egui::pos2(x, first), egui::pos2(x, last)], stroke);
    for &y in centers {
        painter.line_segment([egui::pos2(x - 5.0, y), egui::pos2(x, y)], stroke);
    }
    let middle = rect.center().y;
    let column = egui::Rect::from_min_max(egui::pos2(x + 10.0, rect.top()), rect.max);
    painter.line_segment(
        [
            egui::pos2(x, (first + last) / 2.0),
            egui::pos2(column.left(), middle),
        ],
        stroke,
    );
    let cx = column.center().x;
    painter.text(
        egui::pos2(cx, middle - 7.0),
        egui::Align2::CENTER_CENTER,
        "All strings",
        egui::FontId::proportional(11.0),
        tokens.text,
    );
    painter.text(
        egui::pos2(cx, middle + 7.0),
        egui::Align2::CENTER_CENTER,
        "a semitone",
        egui::FontId::proportional(10.0),
        tokens.text_weak,
    );
    // One button: a chevron pointing the way the strings go.
    let button = |center: Pos2, up: bool| -> bool {
        let area = egui::Rect::from_center_size(center, BUTTON);
        let (label, tip) = if up {
            (
                "All strings a semitone higher",
                "Tune every string a semitone higher",
            )
        } else {
            (
                "All strings a semitone lower",
                "Tune every string a semitone lower",
            )
        };
        let response = ui.interact(
            area,
            ui.scope_id().with(("all_strings", up)),
            egui::Sense::click(),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(label);
            node.set_role(egui::Role::Button);
        });
        let visuals = ui.style().interact(&response);
        ui.painter().rect_stroke(
            area,
            6.0,
            egui::Stroke::new(1.0, tokens.line),
            egui::StrokeKind::Inside,
        );
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(area.shrink(1.0), 5.0, visuals.weak_bg_fill);
        }
        let (dx, dy) = (6.0, if up { -3.0 } else { 3.0 });
        let c = area.center();
        ui.painter().line(
            vec![
                egui::pos2(c.x - dx, c.y - dy),
                egui::pos2(c.x, c.y + dy),
                egui::pos2(c.x + dx, c.y - dy),
            ],
            egui::Stroke::new(1.6, visuals.fg_stroke.color),
        );
        response.on_hover_text(tip).clicked()
    };
    let up = button(egui::pos2(cx, column.top() + BUTTON.y / 2.0), true);
    let down = button(egui::pos2(cx, column.bottom() - BUTTON.y / 2.0), false);
    (down, up)
}

/// The name the notes of a tuning give it (string 1 first), if it is a known one.
fn by_notes(pitches: &[u8]) -> Option<String> {
    let low_to_high: Option<Vec<Pitch>> = pitches
        .iter()
        .rev()
        .map(|&pitch| Pitch::new(pitch).ok())
        .collect();
    gscore_model::tuning_name(&low_to_high?)
}

/// Keeps `pitches` (string 1 first) under `name`; one of that name with as many strings is
/// changed instead.
fn save(own: &mut Vec<SavedTuning>, name: &str, pitches: &[u8]) {
    let pitches: Vec<u8> = pitches.iter().rev().copied().collect();
    let same = |saved: &&mut SavedTuning| {
        saved.pitches.len() == pitches.len() && saved.name.to_lowercase() == name.to_lowercase()
    };
    if let Some(saved) = own.iter_mut().find(same) {
        name.clone_into(&mut saved.name);
        saved.pitches = pitches;
    } else {
        own.push(SavedTuning {
            name: name.to_owned(),
            pitches,
        });
    }
    own.sort_by_key(|saved| saved.name.to_lowercase());
}

/// The note name of a MIDI pitch ("E2", "F#3").
pub(in crate::app) fn note_name(pitch: u8) -> String {
    Pitch::new(pitch).map_or_else(|_| "?".to_owned(), |pitch| pitch.to_string())
}

/// A standard tuning for `count` strings, from string 1 down.
fn default_tuning(count: usize) -> Vec<u8> {
    let low_to_high: Vec<u8> = match count {
        0 | 1 => vec![64],
        2 => vec![55, 60],
        3 => vec![48, 55, 60],
        4 => vec![28, 33, 38, 43],
        5 => vec![33, 38, 43, 48, 53],
        6 => vec![40, 45, 50, 55, 59, 64],
        7 => vec![35, 40, 45, 50, 55, 59, 64],
        8 => vec![30, 35, 40, 45, 50, 55, 59, 64],
        // Beyond eight strings, all fourths below the eight-string tuning.
        _ => {
            let mut pitches = vec![30, 35, 40, 45, 50, 55, 59, 64];
            while pitches.len() < count && pitches.len() < MAX_STRINGS {
                let low = pitches.first().copied().unwrap_or(30_u8).saturating_sub(5);
                pitches.insert(0, low);
            }
            pitches
        }
    };
    low_to_high.into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_tunings_have_the_right_number_of_strings() {
        for preset in COMMON_TUNINGS {
            assert!(
                (4..=8).contains(&preset.pitches.len()),
                "{}: {} strings",
                preset.name,
                preset.pitches.len()
            );
        }
    }

    #[test]
    fn a_standard_tuning_is_six_strings_low_to_high() {
        assert_eq!(default_tuning(6), vec![64, 59, 55, 50, 45, 40]);
        assert_eq!(default_tuning(4), vec![43, 38, 33, 28]);
    }

    #[test]
    fn a_saved_tuning_is_changed_under_its_name() {
        let mut own = Vec::new();
        save(&mut own, "Slack", &[62, 57, 53, 48, 43, 36]);
        save(&mut own, "Airy", &[64, 59, 52, 50, 45, 40]);
        assert_eq!(own[0].name, "Airy", "by name");
        save(&mut own, "slack", &[62, 57, 53, 48, 43, 38]);
        assert_eq!(own.len(), 2);
        assert_eq!(own[1].pitches, [38, 43, 48, 53, 57, 62], "lowest first");
        // A bass may have one of the same name.
        save(&mut own, "Slack", &[43, 38, 33, 24]);
        assert_eq!(own.len(), 3);
    }
}
