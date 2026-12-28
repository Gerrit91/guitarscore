//! The track window: everything that says what a track is, in one place. "New track" asks for
//! it before the track exists, "Track properties" shows it for a track of the song; both have
//! the same fields and apply as one undo step. Only a new track chooses its sound here: the
//! sounds of a track that exists are in the track panel.
//!
//! In a new track nothing is chosen at first. As in Guitar Pro, a symbol brings its sound
//! along and a sound names the track, until the user types a name or picks a sound of their
//! own.

use egui::{Align, Layout, Margin, RichText, vec2};
use gscore_edit::Command;
use gscore_model::{InstrumentSymbol, TrackColor, TrackIndex};
use gscore_sound_state::state::TrackSound;

use super::GuitarScoreApp;
use super::instrument;
use super::shape_editor::Outcome;
use super::style;
use super::swatches;
use super::written_pitch::WrittenPitch;

/// The width of the fields.
const WIDTH: f32 = 420.0;
/// About the window's height, to center it; a new track has its sound, too.
const HEIGHT: f32 = 460.0;
const NEW_HEIGHT: f32 = 525.0;
/// One symbol: eight in a row.
const SYMBOL_CELL: egui::Vec2 = vec2(50.0, 30.0);

/// The open track window.
#[derive(Debug)]
pub(super) struct TrackWindow {
    /// The track, or where the new one is inserted.
    track: usize,
    /// What only a new track has; `None` for a track of the song.
    new: Option<NewTrack>,
    name: String,
    /// The short name, written before the track's staves.
    short_name: String,
    /// The musician who plays this part.
    performer: String,
    color: TrackColor,
    /// The symbol; `None` until one is clicked for a new track (the app then derives one).
    instrument: Option<InstrumentSymbol>,
    /// How the instrument is written, for a track with pitches.
    written: Option<WrittenPitch>,
    /// Whether the name field has been focused yet.
    focused: bool,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
}

/// The choices of a track that does not exist yet.
#[derive(Debug, Default)]
struct NewTrack {
    /// The General MIDI program, or the drum kit for drums; `None` until one is chosen
    /// (the track keeps a new track's sound).
    program: Option<u8>,
    /// Whether the user typed in the name field: then no symbol or sound renames it.
    name_typed: bool,
    /// Whether the user picked the sound: then a symbol of the same family keeps it.
    sound_picked: bool,
    /// Scroll the sound list to the chosen sound when it opens next.
    reveal_sound: bool,
    /// Whether it becomes a drum track while no symbol is chosen, as the track beside it.
    beside_drums: bool,
}

impl GuitarScoreApp {
    /// Opens the window for a new track at the end (also used by the snapshot example).
    pub fn open_new_track(&mut self) {
        let at = self
            .tabs
            .get(self.active)
            .map_or(0, |tab| tab.document.song().track_count());
        self.begin_new_track(at);
    }

    /// Opens the window for a new track before `at`.
    pub(super) fn begin_new_track(&mut self, at: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let song = tab.document.song();
        let at = at.min(song.track_count());
        // The model takes the kind of the track before it, else of the one pushed aside.
        let beside_drums = song
            .track(TrackIndex::new(at.saturating_sub(1)))
            .is_some_and(|track| track.is_percussion());
        tab.track_window = Some(TrackWindow::new(at, beside_drums));
    }

    /// Opens the window with the properties of `track`.
    pub(super) fn open_track_properties(&mut self, track: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(view) = tab.document.song().track(TrackIndex::new(track)) else {
            return;
        };
        tab.track_window = Some(TrackWindow {
            track,
            new: None,
            name: view.name().to_owned(),
            short_name: view.short_name().to_owned(),
            performer: tab.sound().performer(track).to_owned(),
            color: view.color(),
            instrument: Some(instrument::derived(
                &view,
                tab.document.song().track_sound(view.index()),
            )),
            written: WrittenPitch::of(&view),
            focused: false,
            pos: None,
        });
    }

    /// The track window, if it is open.
    pub(super) fn show_track_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self
            .tabs
            .get_mut(self.active)
            .and_then(|tab| tab.track_window.take())
        else {
            return;
        };
        match window.show(ctx) {
            Outcome::Apply if window.new.is_some() => self.create_track(&window),
            Outcome::Apply => self.apply_track_properties(&window),
            Outcome::Cancel => {}
            Outcome::Open | Outcome::Remove | Outcome::Listen => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.track_window = Some(window);
                }
            }
        }
    }

    /// Inserts the track from `window`, as one undo step, and shows it.
    fn create_track(&mut self, window: &TrackWindow) {
        let revision = |app: &Self| {
            app.tabs
                .get(app.active)
                .map(|tab| tab.document.editor().revision())
        };
        let before = revision(self);
        self.apply_command(
            Command::Batch {
                commands: window.new_track_commands(),
            },
            false,
        );
        if revision(self) != before
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.track = window.track;
        }
    }

    /// Applies what changed in `window`, as one undo step.
    fn apply_track_properties(&mut self, window: &TrackWindow) {
        let track = TrackIndex::new(window.track);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(view) = tab.document.song().track(track) else {
            return;
        };
        let (name, short_name) = (window.name.trim(), window.short_name.trim());
        let mut commands = Vec::new();
        if name != view.name() {
            commands.push(Command::RenameTrack {
                track,
                name: name.to_owned(),
            });
        }
        if short_name != view.short_name() {
            commands.push(Command::SetTrackShortName {
                track,
                short_name: short_name.to_owned(),
            });
        }
        if let Some(symbol) = window.instrument
            && symbol != instrument::derived(&view, tab.document.song().track_sound(track))
        {
            commands.push(Command::SetTrackSymbol { track, symbol });
        }
        if window.color != view.color() {
            commands.push(Command::SetTrackColor {
                track,
                color: window.color,
            });
        }
        let mut state = tab.track_sounds(window.track);
        if window.performer.trim() != state.performer {
            state.performer = window.performer.trim().to_owned();
            commands.push(Command::SetTrackSound {
                track,
                state: state.json(),
            });
        }
        if let Some(written) = window.written
            && WrittenPitch::of(&view) != Some(written)
        {
            commands.push(written.command(track));
        }
        self.apply_commands(commands);
    }
}

impl TrackWindow {
    /// The window for a track inserted before `at`, with nothing chosen yet.
    fn new(at: usize, beside_drums: bool) -> Self {
        TrackWindow {
            track: at,
            new: Some(NewTrack {
                beside_drums,
                ..NewTrack::default()
            }),
            name: String::new(),
            short_name: String::new(),
            performer: String::new(),
            color: TrackColor::DEFAULT,
            instrument: None,
            written: Some(WrittenPitch::GUITAR),
            focused: false,
            pos: None,
        }
    }

    /// Whether a new track becomes a drum track.
    fn new_drums(&self) -> bool {
        self.new.as_ref().is_some_and(|new| {
            self.instrument
                .map_or(new.beside_drums, |symbol| symbol == InstrumentSymbol::Drums)
        })
    }

    /// Draws the window.
    fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let (title, height) = if self.new.is_some() {
            ("New track", NEW_HEIGHT)
        } else {
            ("Track properties", HEIGHT)
        };
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, vec2(WIDTH + 32.0, height)));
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
                        self.names(ui);
                        self.look(ui);
                        if !self.new_drums()
                            && let Some(written) = &mut self.written
                        {
                            caption(ui, "Written pitch");
                            written.line(ui);
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        self.buttons(ui, &mut outcome);
                    });
            });
        outcome
    }

    /// The name, the short name and the performer.
    fn names(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Name");
        let name = field(
            ui,
            &mut self.name,
            ("Track name", "Track name"),
            None,
            WIDTH,
        );
        if !self.focused {
            name.request_focus();
            self.focused = true;
        }
        if name.changed()
            && let Some(new) = &mut self.new
        {
            new.name_typed = true;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let half = (WIDTH - ui.spacing().item_spacing.x) / 2.0;
            ui.vertical(|ui| {
                heading(ui, "Short name");
                field(
                    ui,
                    &mut self.short_name,
                    ("Short name", "Optional, such as el.guit."),
                    Some(gscore_model::MAX_SHORT_NAME_CHARS),
                    half,
                )
                .on_hover_text(
                    "Written before the track's staves when several tracks are shown \
                     (empty: the name)",
                );
            });
            ui.vertical(|ui| {
                heading(ui, "Played by");
                field(
                    ui,
                    &mut self.performer,
                    ("Played by", "Optional performer name"),
                    Some(TrackSound::MAX_PERFORMER_CHARS),
                    half,
                );
            });
        });
    }

    /// The symbol, a new track's sound, and the color.
    fn look(&mut self, ui: &mut egui::Ui) {
        caption(ui, "Symbol");
        ui.scope(|ui| {
            if let Some(symbol) = super::track_panel::symbol_grid(ui, self.instrument, SYMBOL_CELL)
            {
                self.choose_symbol(symbol);
            }
        });
        let drums = self.new_drums();
        if let Some(new) = &mut self.new {
            caption(ui, "Sound");
            if let Some(program) = sound_list(ui, new, drums) {
                self.choose_sound(program);
            }
        }
        caption(ui, "Color");
        ui.horizontal(|ui| {
            if let Some(preset) = swatches::presets(ui, self.color) {
                self.color = preset;
            }
            // Any other color.
            let (red, green, blue) = self.color.parts();
            let mut rgb = [red, green, blue];
            let response = ui.color_edit_button_srgb(&mut rgb);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label("Custom track color");
            });
            if response.changed() {
                let [red, green, blue] = rgb;
                self.color = TrackColor::from_parts(red, green, blue);
            }
            response.on_hover_text("Any other color");
        });
    }

    /// OK and Cancel, also as Enter and Escape.
    fn buttons(&self, ui: &mut egui::Ui, outcome: &mut Outcome) {
        let named = !self.name.trim().is_empty();
        let apply = if self.new.is_some() {
            "Create track"
        } else {
            "OK"
        };
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                let size = vec2(84.0, 28.0);
                if ui.add(egui::Button::new("Cancel").min_size(size)).clicked() {
                    *outcome = Outcome::Cancel;
                }
                let tokens = style::tokens(ui);
                let button = egui::Button::new(RichText::new(apply).color(tokens.on_accent))
                    .fill(tokens.accent)
                    .min_size(size);
                if ui.add_enabled(named, button).clicked() {
                    *outcome = Outcome::Apply;
                }
            },
        );
        if *outcome == Outcome::Open {
            ui.input(|input| {
                if input.key_pressed(egui::Key::Escape) {
                    *outcome = Outcome::Cancel;
                } else if input.key_pressed(egui::Key::Enter) && named {
                    *outcome = Outcome::Apply;
                }
            });
        }
    }

    /// The commands that insert the new track with all that is chosen here.
    fn new_track_commands(&self) -> Vec<Command> {
        let track = TrackIndex::new(self.track);
        let mut commands = vec![
            Command::InsertTrack { at: track },
            Command::RenameTrack {
                track,
                name: self.name.trim().to_owned(),
            },
            Command::SetTrackColor {
                track,
                color: self.color,
            },
        ];
        let short_name = self.short_name.trim();
        if !short_name.is_empty() {
            commands.push(Command::SetTrackShortName {
                track,
                short_name: short_name.to_owned(),
            });
        }
        if let Some(symbol) = self.instrument {
            commands.push(Command::SetTrackSymbol { track, symbol });
            commands.push(Command::SetTrackDrums {
                track,
                drums: symbol == InstrumentSymbol::Drums,
            });
        }
        // The model lends the new track its neighbour's written pitch: the window's counts.
        if !self.new_drums()
            && let Some(written) = self.written
        {
            commands.push(written.command(track));
        }
        // The program, or the drum kit in the percussion bank.
        if let Some(program) = self.new.as_ref().and_then(|new| new.program) {
            commands.push(Command::SetTrackProgram { track, program });
        }
        let performer = self.performer.trim();
        if !performer.is_empty() {
            let state = TrackSound {
                performer: performer.to_owned(),
                ..TrackSound::default()
            };
            commands.push(Command::SetTrackSound {
                track,
                state: state.json(),
            });
        }
        commands
    }

    /// The user clicked `symbol`. In a new track it brings its sound (unless the user picked
    /// one of the same family, an overdriven guitar staying one on the electric guitar) and,
    /// until a name is typed, its name.
    fn choose_symbol(&mut self, symbol: InstrumentSymbol) {
        let was_drums = self.new_drums();
        self.instrument = Some(symbol);
        let Some(new) = &mut self.new else {
            return;
        };
        let drums = symbol == InstrumentSymbol::Drums;
        let default = program_for(symbol);
        let keeps = new.sound_picked
            && !was_drums
            && !drums
            && new.program.and_then(super::tone_picker::program_family)
                == super::tone_picker::program_family(default);
        if !keeps {
            new.program = Some(default);
            new.sound_picked = false;
        }
        if !new.name_typed
            && let Some(name) = symbol_track_name(symbol)
        {
            self.name = name.to_owned();
        }
    }

    /// The user picked `program` (a drum kit for drums) for a new track: until a name is
    /// typed, the track is named after it ("Distortion Guitar"); a drum track is "Drums".
    fn choose_sound(&mut self, program: u8) {
        let drums = self.new_drums();
        let Some(new) = &mut self.new else {
            return;
        };
        new.program = Some(program);
        new.sound_picked = true;
        if !new.name_typed {
            self.name = if drums {
                "Drums".to_owned()
            } else {
                gscore_model::program_name(program).to_owned()
            };
        }
    }
}

/// The small heading of a part of the window.
fn caption(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    heading(ui, text);
}

/// The words over a control. The control has the same name for a screen reader, so they are
/// painted, not a label of their own.
fn heading(ui: &mut egui::Ui, text: &str) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().weak_text_color();
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// A text field `width` wide, with its label for screen readers and its hint.
fn field(
    ui: &mut egui::Ui,
    text: &mut String,
    (label, hint): (&str, &str),
    limit: Option<usize>,
    width: f32,
) -> egui::Response {
    let margin = Margin::symmetric(4, 2);
    let response = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .char_limit(limit.unwrap_or(usize::MAX))
            .margin(margin)
            .desired_width(width),
    );
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
    response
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
fn sound_list(ui: &mut egui::Ui, new: &mut NewTrack, drums: bool) -> Option<u8> {
    // No row is marked while no sound is chosen (no program or kit is 255).
    let rows = super::tone_picker::general_midi_rows(new.program.unwrap_or(u8::MAX), drums);
    let shown = match new.program {
        None => "Choose a sound".to_owned(),
        Some(program) => rows
            .iter()
            .find(|row| row.selected)
            .map_or_else(|| program.to_string(), |row| row.label.clone()),
    };
    let reveal = std::mem::take(&mut new.reveal_sound);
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
                    response.scroll_to_me(Some(Align::Center));
                }
                if response.clicked() {
                    picked = super::tone_picker::choice_program(&row.choice);
                }
            }
        });
    ui.ctx()
        .accesskit_node_builder(combo.response.id, |node| node.set_label("Sound"));
    if combo.response.clicked() {
        new.reveal_sound = true;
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

    fn dialog() -> TrackWindow {
        let mut dialog = TrackWindow::new(1, false);
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        dialog
    }

    fn program(window: &TrackWindow) -> Option<u8> {
        window.new.as_ref().and_then(|new| new.program)
    }

    fn typed(window: &mut TrackWindow) {
        window.new.as_mut().expect("a new track").name_typed = true;
    }

    #[test]
    fn nothing_is_chosen_when_the_dialog_opens() {
        let dialog = TrackWindow::new(1, false);
        assert_eq!(dialog.instrument, None);
        assert_eq!(program(&dialog), None);
        assert!(dialog.name.is_empty());
    }

    #[test]
    fn a_symbol_brings_its_sound_and_its_name() {
        let mut dialog = dialog();
        assert_eq!(
            program(&dialog),
            Some(27),
            "an electric guitar starts clean"
        );
        assert_eq!(dialog.name, "Electric Guitar");
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!((program(&dialog), dialog.name.as_str()), (Some(33), "Bass"));
        dialog.choose_symbol(InstrumentSymbol::Drums);
        assert_eq!((program(&dialog), dialog.name.as_str()), (Some(0), "Drums"));
        // "Other" keeps the name it has.
        dialog.choose_symbol(InstrumentSymbol::Other);
        assert_eq!(dialog.name, "Drums");
    }

    #[test]
    fn a_sound_names_the_track_until_a_name_is_typed() {
        let mut dialog = dialog();
        dialog.choose_sound(30);
        assert_eq!(dialog.name, "Distortion Guitar");
        typed(&mut dialog);
        dialog.name = "Lead".to_owned();
        dialog.choose_sound(29);
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!(dialog.name, "Lead", "a typed name stays");
        assert_eq!(
            program(&dialog),
            Some(33),
            "the bass still brings its sound"
        );
    }

    #[test]
    fn a_picked_sound_stays_for_a_symbol_of_its_family() {
        let mut dialog = dialog();
        dialog.choose_sound(30);
        // The acoustic guitar is a guitar too: the distorted sound stays.
        dialog.choose_symbol(InstrumentSymbol::AcousticGuitar);
        assert_eq!(program(&dialog), Some(30));
        // A bass is not.
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!(program(&dialog), Some(33));
        // A drum kit never carries over to a pitched instrument, nor the other way.
        dialog.choose_symbol(InstrumentSymbol::Drums);
        dialog.choose_sound(25);
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        assert_eq!(program(&dialog), Some(27));
        assert_eq!(dialog.name, "Electric Guitar");
    }

    #[test]
    fn a_sound_chosen_first_stays_for_a_symbol_of_its_family() {
        let mut dialog = TrackWindow::new(1, false);
        dialog.choose_sound(30);
        assert_eq!(dialog.name, "Distortion Guitar");
        dialog.choose_symbol(InstrumentSymbol::ElectricGuitar);
        assert_eq!(program(&dialog), Some(30));
        assert_eq!(dialog.name, "Electric Guitar", "the symbol names it again");
    }

    #[test]
    fn a_track_beside_the_drums_is_one_until_a_symbol_says_otherwise() {
        let mut dialog = TrackWindow::new(1, true);
        assert!(dialog.new_drums());
        dialog.choose_sound(16);
        assert_eq!(dialog.name, "Drums", "16 is a kit, not an organ");
        dialog.choose_symbol(InstrumentSymbol::Organ);
        assert!(!dialog.new_drums());
        assert_eq!(dialog.name, "Organ");
    }

    #[test]
    fn a_track_of_the_song_keeps_its_name_with_another_symbol() {
        let mut dialog = dialog();
        dialog.new = None;
        dialog.name = "Solo".to_owned();
        dialog.choose_symbol(InstrumentSymbol::Bass);
        assert_eq!(dialog.instrument, Some(InstrumentSymbol::Bass));
        assert_eq!(dialog.name, "Solo");
    }
}
