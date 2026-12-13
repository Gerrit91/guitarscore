//! The "New track" popup: asks for a name, an instrument symbol, a sound (a General MIDI
//! program or drum kit) and a color before the track exists, and creates all of it as one
//! undo step. Nothing is chosen when it opens. As in Guitar Pro, a symbol brings its sound
//! along and a sound names the track, until the user types a name or picks a sound of
//! their own.

use egui::{Margin, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_model::{InstrumentSymbol, TrackColor, TrackIndex};

use super::GuitarScoreApp;
use super::instrument;
use super::style;
use super::swatches;

/// The popup's default size.
const DIALOG_SIZE: egui::Vec2 = vec2(450.0, 380.0);

/// The instruments a new track can start with.
const SYMBOLS: [InstrumentSymbol; 8] = [
    InstrumentSymbol::ElectricGuitar,
    InstrumentSymbol::AcousticGuitar,
    InstrumentSymbol::Bass,
    InstrumentSymbol::Drums,
    InstrumentSymbol::Piano,
    InstrumentSymbol::Voice,
    InstrumentSymbol::Violin,
    InstrumentSymbol::Other,
];

/// The open new-track dialog.
#[derive(Debug)]
pub(super) struct NewTrackDialog {
    /// Where the track is inserted.
    pub(super) at: usize,
    name: String,
    color: TrackColor,
    /// The chosen symbol; `None` until one is clicked (the app then derives one).
    instrument: Option<InstrumentSymbol>,
    /// The General MIDI program, or the drum kit for drums; `None` until one is chosen
    /// (the track keeps a new track's sound).
    program: Option<u8>,
    /// Whether the user typed in the name field: then no symbol or sound renames it.
    name_typed: bool,
    /// Whether the user picked the sound: then a symbol of the same family keeps it.
    sound_picked: bool,
    /// Scroll the sound list to the chosen sound when it opens next.
    reveal_sound: bool,
    /// Whether the name field has been focused yet.
    focused: bool,
    /// Where the popup is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
}

impl GuitarScoreApp {
    /// Opens the new-track popup for a track appended at the end (also used by the
    /// snapshot example).
    pub fn open_new_track(&mut self) {
        let at = self
            .tabs
            .get(self.active)
            .map_or(0, |tab| tab.document.song().track_count());
        self.begin_new_track(at);
    }

    /// Opens the popup for a track inserted before `at`.
    pub(super) fn begin_new_track(&mut self, at: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let at = at.min(tab.document.song().track_count());
        tab.new_track = Some(NewTrackDialog::new(at));
    }

    /// The new-track popup, if it is open.
    pub(super) fn show_new_track_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self
            .tabs
            .get_mut(self.active)
            .and_then(|tab| tab.new_track.take())
        else {
            return;
        };
        if dialog.pos.is_none() {
            dialog.pos = Some(style::centered_window_pos(ctx, DIALOG_SIZE));
        }
        let pos = dialog
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, DIALOG_SIZE));
        let mut close = false;
        let mut create = false;
        egui::Window::new("New track")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_size(DIALOG_SIZE)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, "New track", &mut dialog.pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.label(RichText::new("Symbol").weak());
                        ui.horizontal_wrapped(|ui| {
                            for instrument in SYMBOLS {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(44.0, 34.0), Sense::click());
                                ui.ctx().accesskit_node_builder(response.id, |node| {
                                    node.set_label(instrument.name());
                                    node.set_role(egui::Role::Button);
                                });
                                let chosen = dialog.instrument == Some(instrument);
                                if chosen || response.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        4.0,
                                        if chosen {
                                            ui.visuals().selection.bg_fill.gamma_multiply(0.35)
                                        } else {
                                            ui.visuals().widgets.hovered.weak_bg_fill
                                        },
                                    );
                                }
                                instrument::paint(
                                    ui.painter(),
                                    rect.shrink2(vec2(12.0, 8.0)),
                                    instrument,
                                    ui.visuals().text_color(),
                                );
                                if response.on_hover_text(instrument.name()).clicked() {
                                    dialog.choose_symbol(instrument);
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.label(RichText::new("Sound").weak());
                        if let Some(program) = sound_list(ui, &mut dialog) {
                            dialog.choose_sound(program);
                        }

                        ui.add_space(8.0);
                        ui.label(RichText::new("Name").weak());
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut dialog.name)
                                .hint_text("Track name")
                                .desired_width(f32::INFINITY),
                        );
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label("Track name")
                        });
                        if !dialog.focused {
                            response.request_focus();
                            dialog.focused = true;
                        }
                        if response.changed() {
                            dialog.name_typed = true;
                        }
                        if response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            create = !dialog.name.trim().is_empty();
                        }
                        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }

                        ui.add_space(8.0);
                        ui.label(RichText::new("Color").weak());
                        if let Some(preset) = swatches::presets(ui, dialog.color) {
                            dialog.color = preset;
                        }
                        // Any other color.
                        let (red, green, blue) = dialog.color.parts();
                        let mut rgb = [red, green, blue];
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Custom").weak());
                            let response = ui.color_edit_button_srgb(&mut rgb);
                            ui.ctx().accesskit_node_builder(response.id, |node| {
                                node.set_label("Custom track color");
                            });
                            if response.changed() {
                                let [red, green, blue] = rgb;
                                dialog.color = TrackColor::from_parts(red, green, blue);
                            }
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !dialog.name.trim().is_empty(),
                                    egui::Button::new("Create track"),
                                )
                                .clicked()
                            {
                                create = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if create {
            self.create_track(&dialog);
            return;
        }
        if close {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.new_track = None;
            }
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.new_track = Some(dialog);
        }
    }

    /// Inserts the track from `dialog` with its name, color and symbol, as one undo step.
    fn create_track(&mut self, dialog: &NewTrackDialog) {
        let name = dialog.name.trim();
        if name.is_empty() {
            return;
        }
        let track = TrackIndex::new(dialog.at);
        let mut commands = vec![
            Command::InsertTrack { at: track },
            Command::RenameTrack {
                track,
                name: name.to_owned(),
            },
            Command::SetTrackColor {
                track,
                color: dialog.color,
            },
        ];
        if let Some(symbol) = dialog.instrument {
            commands.push(Command::SetTrackSymbol { track, symbol });
            commands.push(Command::SetTrackDrums {
                track,
                drums: symbol == InstrumentSymbol::Drums,
            });
        }
        // The program, or the drum kit in the percussion bank.
        if let Some(program) = dialog.program {
            commands.push(Command::SetTrackProgram { track, program });
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.new_track = None;
        }
        let revision = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.editor().revision());
        self.apply_command(Command::Batch { commands }, false);
        if self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.editor().revision())
            != revision
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.track = dialog.at;
        }
    }
}

impl NewTrackDialog {
    /// A dialog for a track inserted before `at`, with nothing chosen yet.
    fn new(at: usize) -> Self {
        NewTrackDialog {
            at,
            name: String::new(),
            color: TrackColor::DEFAULT,
            instrument: None,
            program: None,
            name_typed: false,
            sound_picked: false,
            reveal_sound: false,
            focused: false,
            pos: None,
        }
    }

    /// The user clicked `symbol`: it brings its sound (unless the user picked one of the
    /// same family, an overdriven guitar staying one on the electric guitar) and, until a
    /// name is typed, its name.
    fn choose_symbol(&mut self, symbol: InstrumentSymbol) {
        let was_drums = self.instrument == Some(InstrumentSymbol::Drums);
        let drums = symbol == InstrumentSymbol::Drums;
        let default = program_for(symbol);
        let keeps = self.sound_picked
            && !was_drums
            && !drums
            && self.program.and_then(super::tone_picker::program_family)
                == super::tone_picker::program_family(default);
        self.instrument = Some(symbol);
        if !keeps {
            self.program = Some(default);
            self.sound_picked = false;
        }
        if !self.name_typed
            && let Some(name) = symbol_track_name(symbol)
        {
            self.name = name.to_owned();
        }
    }

    /// The user picked `program` (a drum kit for drums): until a name is typed, the track
    /// is named after it ("Distortion Guitar"); a drum track stays "Drums".
    fn choose_sound(&mut self, program: u8) {
        self.program = Some(program);
        self.sound_picked = true;
        if !self.name_typed && self.instrument != Some(InstrumentSymbol::Drums) {
            self.name = gscore_model::program_name(program).to_owned();
        }
    }
}

/// The name a track gets from its symbol, or `None` for "other" (the name stays).
fn symbol_track_name(symbol: InstrumentSymbol) -> Option<&'static str> {
    Some(match symbol {
        InstrumentSymbol::ElectricGuitar => "Electric Guitar",
        InstrumentSymbol::AcousticGuitar => "Acoustic Guitar",
        InstrumentSymbol::Bass => "Bass",
        InstrumentSymbol::Drums => "Drums",
        InstrumentSymbol::Piano => "Piano",
        InstrumentSymbol::Organ => "Organ",
        InstrumentSymbol::Synth => "Synthesizer",
        InstrumentSymbol::Voice => "Voice",
        InstrumentSymbol::Violin => "Violin",
        InstrumentSymbol::Trumpet => "Trumpet",
        InstrumentSymbol::Saxophone => "Saxophone",
        InstrumentSymbol::Flute => "Flute",
        InstrumentSymbol::Banjo => "Banjo",
        InstrumentSymbol::Ukulele => "Ukulele",
        InstrumentSymbol::Other => return None,
    })
}

/// The sound drop-down: the General MIDI programs by family, or the drum kits for drums.
/// Returns the sound picked this frame.
fn sound_list(ui: &mut egui::Ui, dialog: &mut NewTrackDialog) -> Option<u8> {
    let drums = dialog.instrument == Some(InstrumentSymbol::Drums);
    // No row is marked while no sound is chosen (no program or kit is 255).
    let rows = super::tone_picker::general_midi_rows(dialog.program.unwrap_or(u8::MAX), drums);
    let shown = match dialog.program {
        None => "Choose a sound".to_owned(),
        Some(program) => rows
            .iter()
            .find(|row| row.selected)
            .map_or_else(|| program.to_string(), |row| row.label.clone()),
    };
    let reveal = std::mem::take(&mut dialog.reveal_sound);
    let mut picked = None;
    let combo = egui::ComboBox::from_id_salt("new_track_sound")
        .selected_text(shown)
        .width(ui.available_width())
        .height(320.0)
        .show_ui(ui, |ui| {
            let mut group = None;
            for row in &rows {
                if row.group != group {
                    group = row.group;
                    if let Some(name) = group {
                        ui.label(RichText::new(name).weak().small());
                    }
                }
                let response = ui
                    .selectable_label(row.selected, &row.label)
                    .on_hover_text(&row.hint);
                if row.selected && reveal {
                    response.scroll_to_me(Some(egui::Align::Center));
                }
                if response.clicked() {
                    picked = super::tone_picker::choice_program(&row.choice);
                }
            }
        });
    ui.ctx()
        .accesskit_node_builder(combo.response.id, |node| node.set_label("Sound"));
    if combo.response.clicked() {
        dialog.reveal_sound = true;
    }
    picked
}

/// The General MIDI program (or, for drums, the drum kit) that goes with `symbol`.
fn program_for(symbol: InstrumentSymbol) -> u8 {
    match symbol {
        InstrumentSymbol::ElectricGuitar => 27,
        InstrumentSymbol::AcousticGuitar => 25,
        InstrumentSymbol::Bass => 33,
        InstrumentSymbol::Drums => 0,
        InstrumentSymbol::Piano => 0,
        InstrumentSymbol::Organ => 16,
        InstrumentSymbol::Synth => 80,
        InstrumentSymbol::Voice => 52,
        InstrumentSymbol::Violin => 40,
        InstrumentSymbol::Trumpet => 56,
        InstrumentSymbol::Saxophone => 65,
        InstrumentSymbol::Flute => 73,
        InstrumentSymbol::Banjo => 105,
        InstrumentSymbol::Ukulele => 24,
        InstrumentSymbol::Other => 40,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog() -> NewTrackDialog {
        let mut dialog = NewTrackDialog::new(1);
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        dialog
    }

    #[test]
    fn nothing_is_chosen_when_the_dialog_opens() {
        let dialog = NewTrackDialog::new(1);
        assert_eq!(dialog.instrument, None);
        assert_eq!(dialog.program, None);
        assert!(dialog.name.is_empty());
    }

    #[test]
    fn a_symbol_brings_its_sound_and_its_name() {
        let mut dialog = dialog();
        assert_eq!(dialog.program, Some(27), "an electric guitar starts clean");
        assert_eq!(dialog.name, "Electric Guitar");
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!((dialog.program, dialog.name.as_str()), (Some(33), "Bass"));
        dialog.choose_symbol(InstrumentSymbol::Drums);
        assert_eq!((dialog.program, dialog.name.as_str()), (Some(0), "Drums"));
        // "Other" keeps the name it has.
        dialog.choose_symbol(InstrumentSymbol::Other);
        assert_eq!(dialog.name, "Drums");
    }

    #[test]
    fn a_sound_names_the_track_until_a_name_is_typed() {
        let mut dialog = dialog();
        dialog.choose_sound(30);
        assert_eq!(dialog.name, "Distortion Guitar");
        dialog.name_typed = true;
        dialog.name = "Lead".to_owned();
        dialog.choose_sound(29);
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!(dialog.name, "Lead", "a typed name stays");
        assert_eq!(dialog.program, Some(33), "the bass still brings its sound");
    }

    #[test]
    fn a_picked_sound_stays_for_a_symbol_of_its_family() {
        let mut dialog = dialog();
        dialog.choose_sound(30);
        // The acoustic guitar is a guitar too: the distorted sound stays.
        dialog.choose_symbol(InstrumentSymbol::AcousticGuitar);
        assert_eq!(dialog.program, Some(30));
        // A bass is not.
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!(dialog.program, Some(33));
        // A drum kit never carries over to a pitched instrument, nor the other way.
        dialog.choose_symbol(InstrumentSymbol::Drums);
        dialog.choose_sound(25);
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        assert_eq!(dialog.program, Some(27));
        assert_eq!(dialog.name, "Electric Guitar");
    }

    #[test]
    fn a_sound_chosen_first_stays_for_a_symbol_of_its_family() {
        let mut dialog = NewTrackDialog::new(1);
        dialog.choose_sound(30);
        assert_eq!(dialog.name, "Distortion Guitar");
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        assert_eq!(dialog.program, Some(30));
        assert_eq!(dialog.name, "Electric Guitar", "the symbol names it again");
    }
}
