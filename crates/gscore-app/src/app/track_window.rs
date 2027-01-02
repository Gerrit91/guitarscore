//! The track window: everything that says what a track is, in one place. "New track" asks for
//! it before the track exists, "Track properties" shows it for a track of the song; both have
//! the same fields and apply as one undo step.
//!
//! As in Guitar Pro, a new track starts with its instrument: it brings the sound, the strings,
//! the staves and a name along, and each can be changed before the track is created. Another
//! instrument for a track of the song brings what it does not share with the one before: a
//! guitar tuned to drop D stays so with another guitar sound. The notes keep their pitch on its
//! strings. The sound is the track's first; its others are in the track panel.

use egui::{Align, Layout, Margin, RichText, vec2};
use gscore_edit::Command;
use gscore_model::{
    COMMON_TUNINGS, Clef, InstrumentKind, InstrumentSymbol, MAX_STRINGS, MeasureIndex, Pitch, Song,
    StringNumber, TrackColor, TrackIndex, TrackStaves,
};
use gscore_play::{RecordedKit, StringKind, TrackEngine};
use gscore_sound_state::drum_preset::DrumPreset;
use gscore_sound_state::state::{SoundEngine, TrackSound};

use super::GuitarScoreApp;
use super::icons;
use super::instrument;
use super::instruments;
use super::midi_import::{notes_text, tuning_text};
use super::shape_editor::Outcome;
use super::style;
use super::swatches;
use super::table;
use super::tiles;
use super::tone_picker::{PickerChoice, SoundSource, drum_preset_of};
use super::track_engine::TrackPlayer;
use super::track_panel::look::{StaffChoice, grand_staff_tiles, staff_tiles};
use super::written_pitch::WrittenPitch;
use crate::playback::MidiOutRoute;
use crate::settings::SavedTuning;

/// The width of the fields.
const WIDTH: f32 = 380.0;
/// Those of the lists: the groups and their instruments.
const GROUPS_WIDTH: f32 = 136.0;
const LIST_WIDTH: f32 = 176.0;
const GAP: f32 = 10.0;
/// The rows the lists show.
const LIST_ROWS: usize = 17;
/// About the window's height, to center it.
const HEIGHT: f32 = 450.0;
/// The color and the symbol beside the name.
const LOOK: egui::Vec2 = vec2(30.0, 24.0);
/// One symbol in the list.
const SYMBOL_CELL: egui::Vec2 = vec2(34.0, 30.0);
/// Why a piano has no strings, tuning and capo.
const NO_STRINGS: &str = "Only guitars, basses and other instruments read from a tablature";
/// Why it has no tablature yet.
const NO_TAB: &str =
    "This instrument is not read from a tablature. It can be shown once the track is created.";
/// The highest capo.
const MOST_CAPO: u8 = 12;
/// The colors new tracks get, the first no other track has.
const NEW_COLORS: [u32; 9] = [
    0xE5_3935, 0x1E_88E5, 0x43_A047, 0xFB_8C00, 0x8E_24AA, 0x00_ACC1, 0xFD_D835, 0xD8_1B60,
    0x6D_4C41,
];

/// The open track window.
#[derive(Debug)]
pub(super) struct TrackWindow {
    /// The track, or where the new one is inserted.
    track: usize,
    choices: Choices,
    /// What a track of the song was; `None` for a new one.
    was: Option<Box<Before>>,
    /// The group whose instruments are listed.
    group: usize,
    /// Why the song does not take the choices, and which ones were tried.
    problem: Option<String>,
    tried: Option<Choices>,
    name: String,
    /// The short name, written before the track's staves.
    short_name: String,
    /// The musician who plays this part.
    performer: String,
    color: TrackColor,
    symbol: InstrumentSymbol,
    /// Keep a deliberate icon choice when browsing MIDI sounds.
    symbol_chosen: bool,
    /// How the instrument is written, for a track with pitches.
    written: Option<WrittenPitch>,
    /// Whether the name field has been focused yet.
    focused: bool,
    /// For how many frames more the lists show the chosen instrument: the first frame of a
    /// window only measures it.
    reveal: u8,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
}

/// What the user's settings offer.
struct Offer<'a> {
    /// The tunings and the drum presets saved.
    tunings: &'a [SavedTuning],
    drums: &'a [DrumPreset],
    /// Whether guitars start on modelled strings.
    modelled: bool,
}

/// A track of the song as the window found it.
#[derive(Debug)]
struct Before {
    choices: Choices,
    symbol: InstrumentSymbol,
    written: Option<WrittenPitch>,
}

/// What the track is.
#[derive(Debug, Clone, PartialEq)]
struct Choices {
    /// The group and the instrument in it; `None` for a track that is none of them.
    place: Option<(usize, usize)>,
    /// Whether an instrument was chosen for a track of the song: its notes then keep their
    /// pitch on other strings.
    restring: bool,
    /// Whether it is a string instrument, which modelled strings can play.
    strung: bool,
    /// Whether standard notation can be written.
    has_pitches: bool,
    drums: bool,
    /// The General MIDI program, or the drum kit for drums.
    program: u8,
    /// What plays it, once that was chosen; else what its sound starts on.
    source: Option<SoundSource>,
    /// The drum preset chosen for the recorded kits, or a saved mix of the SoundFont's.
    drum_preset: Option<PickerChoice>,
    /// Whether the kit has a mix of the song's own, that is no preset.
    own_mix: bool,
    /// The open strings from the lowest up, and the tuning's name if it is one the user saved.
    strings: Vec<u8>,
    tuning_name: Option<String>,
    capo: u8,
    /// Every note rings on.
    let_ring: bool,
    staves: TrackStaves,
    /// The clef to write, unless it stays.
    clef: Option<Clef>,
    /// On a grand staff.
    grand: bool,
    /// Whether the user typed in the name field: then nothing else renames it.
    name_typed: bool,
    /// Scroll the sound list to the chosen sound when it opens next.
    reveal_sound: bool,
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
        let used: Vec<u32> = song.tracks().map(|track| track.color().rgb()).collect();
        let free = NEW_COLORS.iter().find(|color| !used.contains(color));
        let color = free.map_or(TrackColor::DEFAULT, |color| TrackColor::new(*color));
        tab.track_window = Some(TrackWindow::new(at, color));
    }

    /// Opens the window with the properties of `track`.
    pub(super) fn open_track_properties(&mut self, track: usize) {
        let drum_preset = self.first_drum_choice(track);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let Some(view) = song.track(TrackIndex::new(track)) else {
            return;
        };
        let Some(player) = self.track_player_for(tab, track, 0) else {
            return;
        };
        let symbol = instrument::derived(&view, song.track_sound(view.index()));
        let tuning = view.note_tuning().ok().flatten();
        let strings = tuning.iter().flatten().rev().map(|own| own.pitch.get());
        let choices = Choices {
            place: None,
            restring: false,
            strung: view.instrument_kind() == InstrumentKind::Strings,
            has_pitches: tuning.is_some(),
            drums: view.is_percussion(),
            program: player.program,
            source: Some(if player.kit.is_some() {
                SoundSource::Samples
            } else {
                SoundSource::Engine(player.engine)
            }),
            own_mix: player.drums && drum_preset.is_none(),
            drum_preset: drum_preset.filter(|own| !matches!(own, PickerChoice::DrumKit(_))),
            strings: strings.collect(),
            tuning_name: view.own_tuning_name().map(str::to_owned),
            capo: view.capo().unwrap_or(0),
            let_ring: view.lets_ring(),
            staves: view.staves(),
            clef: None,
            grand: view.staff_count() > 1,
            name_typed: true,
            reveal_sound: false,
        };
        let count = choices.strings.len();
        let place = instruments::place_of(symbol, choices.program, count);
        let choices = Choices { place, ..choices };
        let written = WrittenPitch::of(&view);
        let window = TrackWindow {
            track,
            group: place.map_or_else(|| instruments::group_of(symbol), |(group, _)| group),
            was: Some(Box::new(Before {
                choices: choices.clone(),
                symbol,
                written,
            })),
            choices,
            problem: None,
            tried: None,
            name: view.name().to_owned(),
            short_name: view.short_name().to_owned(),
            performer: tab.sound().performer(track).to_owned(),
            color: view.color(),
            symbol,
            symbol_chosen: view.symbol().is_some(),
            written,
            focused: false,
            reveal: 2,
            pos: None,
        };
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.track_window = Some(window);
        }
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
        let offer = Offer {
            tunings: &self.settings.tunings,
            drums: &self.settings.drum_presets,
            modelled: self.playback.modelled_guitars(),
        };
        let outcome = window.show(ctx, &offer);
        if window.was.is_some() && window.tried.as_ref() != Some(&window.choices) {
            window.problem = self.track_change_problem(&window);
            window.tried = Some(window.choices.clone());
        }
        match outcome {
            Outcome::Apply if window.was.is_none() => self.create_track(&window),
            // The key or the click came before the choices were tried.
            Outcome::Apply if window.problem.is_some() => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.track_window = Some(window);
                }
            }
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
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut sound = TrackSound::default();
        self.play_choices(&window.choices, &mut sound);
        window.performer.trim().clone_into(&mut sound.performer);
        let commands = window.new_track_commands(tab.document.song(), &sound);
        // The track panel offers the ports by name.
        if sound.midi_out.is_some() && self.playback.ports().is_empty() {
            let _ = self.playback.refresh_ports();
        }
        self.apply_command(Command::Batch { commands }, false);
        if revision(self) != before
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.track = window.track;
        }
    }

    /// Has `sound` play what `choices` say.
    fn play_choices(&self, choices: &Choices, sound: &mut TrackSound) {
        let modelled = self.playback.modelled_guitars();
        let tone = |program| {
            let kind = StringKind::Steel;
            let tone = self.playback.default_tone_for(program, kind);
            crate::settings::PresetTone::of(program, &tone)
        };
        choices.play(sound, modelled, &self.settings.drum_presets, tone);
    }

    /// Applies what changed in `window`, as one undo step.
    fn apply_track_properties(&mut self, window: &TrackWindow) {
        let commands = self.track_changes(window);
        // The track panel offers the ports by name.
        let source = window.choices.source.as_ref();
        if source == Some(&SoundSource::Engine(TrackEngine::MidiOut))
            && self.playback.ports().is_empty()
        {
            let _ = self.playback.refresh_ports();
        }
        self.apply_commands(commands);
    }

    /// Why the song does not take what changed in `window`, if it does not.
    fn track_change_problem(&self, window: &TrackWindow) -> Option<String> {
        let mut song = self.tabs.get(self.active)?.document.song().clone();
        let commands = self.track_changes(window);
        let mut commands = commands.iter();
        commands.find_map(|command| command.apply(&mut song).err().map(|why| why.to_string()))
    }

    /// The commands for what changed in `window`, in the order they work in.
    fn track_changes(&self, window: &TrackWindow) -> Vec<Command> {
        let track = TrackIndex::new(window.track);
        let Some(tab) = self.tabs.get(self.active) else {
            return Vec::new();
        };
        let (Some(view), Some(was)) = (tab.document.song().track(track), &window.was) else {
            return Vec::new();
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
        let symbol = window.symbol;
        if symbol != was.symbol {
            commands.push(Command::SetTrackSymbol { track, symbol });
        }
        if window.color != view.color() {
            commands.push(Command::SetTrackColor {
                track,
                color: window.color,
            });
        }
        let choices = &window.choices;
        let bars = tab.document.song().measure_count();
        commands.extend(choices.changes(track, &was.choices, bars));
        if !choices.drums
            && let Some(written) = window.written
            && (was.written != Some(written) || was.choices.drums || choices.restring)
        {
            commands.push(written.command(track));
        }
        let before = tab.track_sounds(window.track);
        let mut state = before.clone();
        window.performer.trim().clone_into(&mut state.performer);
        if choices.sound_differs(&was.choices)
            && let Some(mut first) = state.sound(0)
        {
            self.play_choices(choices, &mut first);
            state.set_sound(0, &first);
        }
        if state != before {
            commands.push(Command::SetTrackSound {
                track,
                state: state.json(),
            });
        }
        commands
    }
}

impl TrackWindow {
    /// The window for a track inserted before `at`: a clean electric guitar at first.
    fn new(at: usize, color: TrackColor) -> Self {
        let mut window = TrackWindow {
            track: at,
            choices: Choices {
                place: None,
                restring: false,
                strung: true,
                has_pitches: true,
                drums: false,
                program: 0,
                source: None,
                drum_preset: None,
                own_mix: false,
                strings: Vec::new(),
                tuning_name: None,
                capo: 0,
                let_ring: false,
                staves: TrackStaves::default(),
                clef: None,
                grand: false,
                name_typed: false,
                reveal_sound: false,
            },
            was: None,
            group: 0,
            problem: None,
            tried: None,
            name: String::new(),
            short_name: String::new(),
            performer: String::new(),
            color,
            symbol: InstrumentSymbol::ElectricGuitar,
            symbol_chosen: false,
            written: Some(WrittenPitch::GUITAR),
            focused: false,
            reveal: 2,
            pos: None,
        };
        window.choose_instrument((0, 0));
        window
    }

    /// Draws the window.
    fn show(&mut self, ctx: &egui::Context, offer: &Offer<'_>) -> Outcome {
        let title = if self.was.is_none() {
            "New track"
        } else {
            "Track properties"
        };
        let width = GROUPS_WIDTH + LIST_WIDTH + 2.0 * GAP + WIDTH;
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, vec2(width + 32.0, HEIGHT)));
        // Enter and Escape in an open list are the list's.
        let popup = egui::Popup::is_any_open(ctx);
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
                        ui.set_width(width);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            if self.lists(ui) {
                                outcome = Outcome::Apply;
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.set_width(WIDTH);
                                self.names(ui);
                                self.playing(ui, offer);
                                self.reading(ui);
                            });
                        });
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        self.buttons(ui, popup, &mut outcome);
                    });
            });
        outcome
    }

    /// The groups of instruments, and the instruments of the chosen one. Returns whether one was
    /// double-clicked: that is OK, too.
    fn lists(&mut self, ui: &mut egui::Ui) -> bool {
        let group = self.group;
        let place = self.choices.place;
        let mut chosen = None;
        let mut create = false;
        let reveal = self.reveal > 0;
        self.reveal = self.reveal.saturating_sub(1);
        let row = |ui: &mut egui::Ui, label, symbol, selected, accessible: &str| {
            let row = table::Row {
                label,
                detail: None,
                swatch: None,
                symbol,
                selected,
                draggable: false,
                accessible,
                hint: "",
                reserve_right: 0.0,
                check: None,
            };
            table::row(ui, &row).1
        };
        ui.vertical(|ui| {
            ui.set_width(GROUPS_WIDTH);
            table::surface(ui, "new_track_groups", LIST_ROWS, |ui| {
                for (index, own) in instruments::GROUPS.iter().enumerate() {
                    let symbol = own.instruments.first().map(|first| first.symbol);
                    let name = format!("Instruments: {}", own.name);
                    let click = row(ui, own.name, symbol, index == group, &name);
                    if reveal && index == group {
                        click.scroll_to_me(None);
                    }
                    if click.clicked() && index != group {
                        self.group = index;
                        // A track of the song stays what it is until an instrument is chosen.
                        if self.was.is_none() {
                            chosen = Some((index, 0));
                        }
                    }
                }
            });
        });
        ui.vertical(|ui| {
            ui.set_width(LIST_WIDTH);
            // Each group has a list of its own, so one that scrolled does not hide another's.
            let salt = format!("new_track_instruments_{group}");
            table::surface(ui, &salt, LIST_ROWS, |ui| {
                let own = instruments::GROUPS.get(group);
                for (index, own) in own.iter().flat_map(|own| own.instruments).enumerate() {
                    let selected = place == Some((group, index));
                    let click = row(ui, own.name, Some(own.symbol), selected, own.name);
                    if reveal && selected {
                        click.scroll_to_me(Some(Align::Center));
                    }
                    if click.clicked() {
                        chosen = Some((group, index));
                    }
                    create |= click.double_clicked();
                }
            });
        });
        if let Some(place) = chosen
            && Some(place) != self.choices.place
        {
            self.choose_instrument(place);
        }
        create && !self.name.trim().is_empty()
    }

    /// The name, the short name and the performer.
    fn names(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Name");
        let name = ui
            .horizontal(|ui| {
                let room = 2.0 * (LOOK.x + ui.spacing().item_spacing.x);
                let name = field(
                    ui,
                    &mut self.name,
                    ("Track name", "Track name"),
                    None,
                    WIDTH - room,
                );
                swatches::color_button(ui, &mut self.color, "Color", LOOK);
                self.symbol_button(ui);
                name
            })
            .inner;
        if !self.focused {
            name.request_focus();
            style::select_all_text(ui.ctx(), &name, &self.name);
            self.focused = true;
        }
        if name.changed() {
            self.choices.name_typed = true;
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

    /// The symbol; a click opens the others.
    fn symbol_button(&mut self, ui: &mut egui::Ui) {
        let (rect, response) = ui.allocate_exact_size(LOOK, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Symbol"));
        let tokens = style::tokens(ui);
        let fill = if response.hovered() || response.has_focus() {
            tokens.control_hover
        } else {
            tokens.control
        };
        ui.painter().rect_filled(rect, 4.0, fill);
        let picture = egui::Rect::from_center_size(rect.center(), vec2(20.0, 18.0));
        instrument::paint(ui.painter(), picture, self.symbol, tokens.text);
        egui::Popup::menu(&response).show(|ui| {
            let current = Some(self.symbol);
            if let Some(symbol) = super::track_panel::symbol_grid(ui, current, SYMBOL_CELL) {
                self.symbol = symbol;
                self.symbol_chosen = true;
                ui.close();
            }
        });
        response.on_hover_text(format!("Symbol: {}", self.symbol.name()));
    }

    /// The sound, the strings, the tuning and the capo.
    fn playing(&mut self, ui: &mut egui::Ui, offer: &Offer<'_>) {
        let new = &mut self.choices;
        caption(ui, if new.drums { "Drum kit" } else { "Sound" });
        let player = new.player(offer.modelled, offer.drums);
        if let Some(source) = super::tone_picker::source_switch(ui, &player) {
            new.source = Some(source);
            new.drum_preset = None;
            new.own_mix = false;
        }
        if player.engine == TrackEngine::Plugin {
            let hint = "Choose the plugin in the track's sound chain afterwards.";
            ui.label(RichText::new(hint).small().weak());
        }
        ui.add_space(4.0);
        let picked = sound_list(ui, new, &player, offer.drums);
        if !new.drums {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    heading(ui, "Strings");
                    let count = new.strings.len();
                    let (fewer, more) = ("Fewer strings", "More strings");
                    let (least, most) = (count <= 1, count >= MAX_STRINGS);
                    let shown = if new.strung {
                        count.to_string()
                    } else {
                        "–".to_owned()
                    };
                    let tip = |at_end: bool, end: &'static str, name: &'static str| match at_end {
                        _ if !new.strung => NO_STRINGS,
                        true => end,
                        false => name,
                    };
                    let (down, up) = icons::step_field(
                        ui,
                        &shown,
                        52.0,
                        (
                            fewer,
                            tip(least, "A track has at least one string", fewer),
                            new.strung && !least,
                        ),
                        (
                            more,
                            tip(most, "A track has no more strings", more),
                            new.strung && !most,
                        ),
                    );
                    if down || up {
                        let count = if up {
                            count.saturating_add(1)
                        } else {
                            count.saturating_sub(1)
                        };
                        new.strings = with_count(&new.strings, count);
                        new.tuning_name = None;
                    }
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    heading(ui, "Tuning");
                    ui.add_enabled_ui(new.strung, |ui| tuning_list(ui, new, offer.tunings));
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    heading(ui, "Capo");
                    let text = |fret: u8| match fret {
                        0 => "None".to_owned(),
                        fret => format!("Fret {fret}"),
                    };
                    ui.add_enabled_ui(new.strung, |ui| {
                        let list = egui::ComboBox::from_id_salt("track_capo")
                            .selected_text(text(if new.strung { new.capo } else { 0 }))
                            .width(76.0)
                            .show_ui(ui, |ui| {
                                for fret in 0..=MOST_CAPO {
                                    ui.selectable_value(&mut new.capo, fret, text(fret));
                                }
                            });
                        name_list(ui, &list.response, "Capo");
                        list.response.on_disabled_hover_text(NO_STRINGS);
                    });
                });
            });
        }
        ui.add_space(8.0);
        ui.add_enabled_ui(!new.drums, |ui| {
            let mut shown = new.let_ring && !new.drums;
            let response = ui
                .checkbox(&mut shown, "Let ring throughout")
                .on_hover_text("Every note rings on, without a let ring mark in the score")
                .on_disabled_hover_text("Drums ring out anyway");
            if response.changed() {
                new.let_ring = shown;
            }
        });
        if let Some(choice) = picked {
            self.choose_sound(choice, offer.drums);
        }
    }

    /// The staves, and how the instrument is written.
    fn reading(&mut self, ui: &mut egui::Ui) {
        // The track panel has the same tiles.
        let of = if self.was.is_none() {
            " of the new track"
        } else {
            " in the properties"
        };
        let not_yet = self.was.is_none() && !self.choices.strung;
        let new = &mut self.choices;
        caption(ui, "Staves");
        let choice = StaffChoice {
            staves: new.staves,
            percussion: new.drums,
            has_pitches: new.has_pitches,
            grand: new.grand,
            no_tab: (not_yet && !new.drums).then_some(NO_TAB),
        };
        ui.horizontal(|ui| {
            if let Some(staves) = staff_tiles(ui, tiles::tile, choice, of) {
                new.staves = staves;
            }
            if let Some(grand) = grand_staff_tiles(ui, choice, of) {
                new.grand = grand;
            }
        });
        if !new.drums
            && let Some(written) = &mut self.written
        {
            caption(ui, "Written pitch");
            written.line(ui);
        }
    }

    /// OK and Cancel, also as Enter and Escape.
    fn buttons(&self, ui: &mut egui::Ui, popup: bool, outcome: &mut Outcome) {
        let problem = if self.name.trim().is_empty() {
            Some("The track needs a name")
        } else {
            self.problem.as_deref()
        };
        let fine = problem.is_none();
        let apply = if self.was.is_none() {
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
                let button = ui.add_enabled(fine, button);
                let button = button.on_disabled_hover_text(problem.unwrap_or_default());
                if button.clicked() {
                    *outcome = Outcome::Apply;
                }
            },
        );
        if *outcome == Outcome::Open && !popup {
            ui.input(|input| {
                if input.key_pressed(egui::Key::Escape) {
                    *outcome = Outcome::Cancel;
                } else if input.key_pressed(egui::Key::Enter) && fine {
                    *outcome = Outcome::Apply;
                }
            });
        }
    }

    /// The commands that insert the new track into `song` with all that is chosen here.
    /// `sound` is how it is played, and by whom.
    fn new_track_commands(&self, song: &Song, sound: &TrackSound) -> Vec<Command> {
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
        let symbol = self.symbol;
        commands.push(Command::SetTrackSymbol { track, symbol });
        commands.extend(self.choices.commands(track, song));
        // The model lends the new track its neighbour's written pitch: the window's counts.
        if !self.choices.drums
            && let Some(written) = self.written
        {
            commands.push(written.command(track));
        }
        if !sound.is_default() {
            commands.push(Command::SetTrackSound {
                track,
                state: sound.json(),
            });
        }
        commands
    }

    /// The user chose the instrument at `place`: it brings its sound, strings and staves, and,
    /// for a new track until a name is typed, its name. A track of the song keeps what the
    /// instrument shares with its own.
    fn choose_instrument(&mut self, place: (usize, usize)) {
        let own = instruments::at(place);
        self.group = place.0;
        let mut choices = Choices {
            place: Some(place),
            restring: self.was.is_some(),
            strung: own.fretted(),
            has_pitches: true,
            drums: own.drums(),
            program: own.program,
            source: None,
            drum_preset: None,
            own_mix: false,
            strings: own.strings.to_vec(),
            tuning_name: None,
            capo: 0,
            let_ring: self.choices.let_ring,
            staves: own.staves,
            clef: Some(own.clef),
            grand: own.grand,
            name_typed: self.choices.name_typed,
            reveal_sound: false,
        };
        self.symbol = own.symbol;
        self.symbol_chosen = false;
        self.written = Some(own.written);
        if let Some(was) = &self.was {
            let before = &was.choices;
            if before.place == Some(place) {
                choices = before.clone();
                (self.symbol, self.written) = (was.symbol, was.written);
                self.symbol_chosen = true;
            } else if let Some(old) = before.place.map(instruments::at) {
                if !own.fretted() {
                    // Its strings only hold the notes. The ones there are do, so nothing moves.
                    if !own.drums() && before.strings.len() >= own.strings.len() {
                        choices.strings.clone_from(&before.strings);
                    }
                } else if old.fretted() && old.strings == own.strings {
                    choices.strings.clone_from(&before.strings);
                    choices.tuning_name.clone_from(&before.tuning_name);
                    choices.capo = before.capo;
                }
                if old.staves == own.staves {
                    choices.staves = before.staves;
                }
                if old.grand == own.grand && !choices.drums {
                    choices.grand = before.grand;
                }
                if old.clef == own.clef {
                    choices.clef = None;
                }
                if old.written == own.written && !before.drums {
                    self.written = was.written;
                }
                if old.symbol == own.symbol {
                    self.symbol = was.symbol;
                }
                let kind = StringKind::for_program;
                if !choices.drums && !before.drums && kind(old.program) == kind(own.program) {
                    choices.source.clone_from(&before.source);
                }
            }
        }
        self.choices = choices;
        if !self.choices.name_typed {
            self.name = if own.drums() { "Drums" } else { own.name }.to_owned();
        }
    }

    /// The user picked a program, a drum kit or a drum preset (of theirs, `saved`): until a
    /// name is typed, a new track is named after its program ("Distortion
    /// Guitar"); a drum track is "Drums".
    fn choose_sound(&mut self, choice: PickerChoice, saved: &[DrumPreset]) {
        let new = &mut self.choices;
        new.own_mix = false;
        let Some(program) = super::tone_picker::choice_program(&choice) else {
            if let Some(preset) = drum_preset_of(&choice, saved) {
                if preset.recorded().is_none() {
                    new.program = preset.program;
                }
                new.drum_preset = Some(choice);
            }
            return;
        };
        if !self.symbol_chosen
            && new.program != program
            && let Some(symbol) = choice.symbol()
        {
            self.symbol = symbol;
        }
        new.program = program;
        new.drum_preset = None;
        // Strings are modelled for guitars and basses alone.
        if matches!(
            new.source,
            Some(SoundSource::Engine(TrackEngine::Modelled(_)))
        ) {
            let kind = StringKind::for_program(program);
            new.source = kind.map(|kind| SoundSource::Engine(TrackEngine::Modelled(kind)));
        }
        if !new.name_typed && !new.drums {
            self.name = gscore_model::program_name(program).to_owned();
        }
    }
}

impl Choices {
    /// What plays it: `modelled` says whether guitars start on modelled strings, `saved` are
    /// the user's drum presets.
    fn player(&self, modelled: bool, saved: &[DrumPreset]) -> TrackPlayer {
        let preset_kind = StringKind::for_program(self.program);
        let preset_kind = preset_kind.filter(|_| !self.drums && self.strung);
        let default = match preset_kind {
            Some(kind) if modelled => TrackEngine::Modelled(kind),
            _ => TrackEngine::SoundFont,
        };
        let engine = match self.source {
            Some(SoundSource::Engine(engine)) => engine,
            Some(SoundSource::Samples) => TrackEngine::SoundFont,
            None => default,
        };
        let own = self.drum_preset.as_ref();
        let own = own.and_then(|choice| drum_preset_of(choice, saved));
        let usual = RecordedKit::for_program(self.program);
        let kit = match self.source {
            _ if !self.drums => None,
            Some(SoundSource::Engine(_)) => None,
            Some(SoundSource::Samples) => own
                .and_then(DrumPreset::recorded)
                .or(usual)
                .or(Some(RecordedKit::Muldjord)),
            None => own.map_or(usual, DrumPreset::recorded),
        };
        TrackPlayer {
            can_send: false,
            engine,
            default,
            strings: preset_kind.is_some(),
            drums: self.drums,
            kit,
            humanize: gscore_play::Humanize::default(),
            preset_kind,
            program: self.program,
            midi_out: MidiOutRoute::default(),
            instrument: None,
        }
    }

    /// Whether something else plays the track than `before`.
    fn sound_differs(&self, before: &Choices) -> bool {
        let sound = |own: &Choices| {
            let preset = own.drum_preset.clone();
            (own.drums, own.program, own.source, preset, own.own_mix)
        };
        sound(self) != sound(before)
    }

    /// Has `sound` play it. `tone` makes the tone that carries a drum kit's chain for a program.
    fn play(
        &self,
        sound: &mut TrackSound,
        modelled: bool,
        saved: &[DrumPreset],
        tone: impl Fn(u8) -> crate::settings::PresetTone,
    ) {
        let player = self.player(modelled, saved);
        sound.engine = (player.engine != player.default).then(|| SoundEngine::of(player.engine));
        // A port of its own is chosen later.
        if player.engine == TrackEngine::MidiOut {
            let _ = sound.midi_out.get_or_insert_with(MidiOutRoute::default);
        }
        // Another kit's mix, or a kit's for an instrument, does not fit.
        if self.drums || sound.drum_kit.is_some() || !sound.drum_parts.is_empty() {
            sound.play_soundfont_drums();
            sound.drum_kit = None;
        }
        if self.drums && player.engine == TrackEngine::SoundFont {
            let own = self.drum_preset.as_ref();
            let own = own.and_then(|choice| drum_preset_of(choice, saved));
            let usual = RecordedKit::for_program(self.program);
            let other = player.kit.filter(|kit| Some(*kit) != usual);
            if let Some(preset) = own.or_else(|| other.and_then(DrumPreset::default_of)) {
                sound.play_drum_preset(preset, tone(self.program));
            } else if player.kit.is_none() && usual.is_some() {
                sound.play_soundfont_drums();
            }
        }
    }

    /// The commands that make `track` of a song with `bars` bars, which was `before`, this
    /// instrument.
    fn changes(&self, track: TrackIndex, before: &Choices, bars: usize) -> Vec<Command> {
        let mut commands = Vec::new();
        // On one staff first, so that all notes get the new strings.
        if before.grand && !self.grand {
            commands.push(Command::SetGrandStaff { track, on: false });
        }
        let drums = self.drums;
        if drums != before.drums {
            commands.push(Command::SetTrackDrums { track, drums });
        }
        if !drums {
            commands.extend(self.tuning_changes(track, before));
            if let Some(instrument) = self.instrument().filter(|_| self.restring) {
                commands.push(Command::SetTrackInstrument { track, instrument });
            }
        }
        // A kit is written on its own staff, so it may have changed them.
        if self.staves != before.staves || drums != before.drums {
            let staves = self.staves;
            commands.push(Command::SetTrackStaves { track, staves });
        }
        if let Some(clef) = self.clef.filter(|_| !drums) {
            commands.push(clefs(track, clef, bars));
        }
        if self.let_ring != before.let_ring && !drums {
            let on = self.let_ring;
            commands.push(Command::SetTrackLetRing { track, on });
        }
        if self.grand && !before.grand && !drums {
            commands.push(Command::SetGrandStaff { track, on: true });
        }
        if self.program != before.program || drums != before.drums {
            let program = self.program;
            commands.push(Command::SetTrackProgram { track, program });
        }
        commands
    }

    /// What Guitar Pro is told the track is.
    fn instrument(&self) -> Option<InstrumentSymbol> {
        self.place.map(|place| instruments::at(place).symbol)
    }

    /// The commands for other strings: with another instrument the notes keep their pitch, else
    /// their frets, as in the tuning window.
    fn tuning_changes(&self, track: TrackIndex, before: &Choices) -> Vec<Command> {
        let mut commands = Vec::new();
        let retuned = self.strings != before.strings;
        let capo = self.capo;
        // Notes on a piano's strings can be below them.
        let refret = before.drums || (self.strung && !before.strung);
        if self.restring && (retuned || capo != before.capo || refret) {
            let strings = self.strings.iter();
            let strings = strings.filter_map(|pitch| Pitch::new(*pitch).ok());
            commands.push(Command::SetTrackTuning {
                track,
                strings: strings.collect(),
                capo,
            });
        } else {
            let strings = self.strings.len();
            if strings != before.strings.len() {
                commands.push(Command::SetTrackStrings { track, strings });
            }
            if retuned {
                commands.extend(string_pitches(track, &self.strings));
            }
            if capo != before.capo {
                commands.push(Command::SetTrackCapo { track, capo });
            }
        }
        if self.tuning_name != before.tuning_name || (retuned && self.tuning_name.is_some()) {
            commands.push(Command::SetTrackTuningName {
                track,
                name: self.tuning_name.clone().unwrap_or_default(),
            });
        }
        commands
    }

    /// The commands that make `track`, inserted into `song`, this instrument.
    fn commands(&self, track: TrackIndex, song: &Song) -> Vec<Command> {
        let mut commands = vec![Command::SetTrackDrums {
            track,
            drums: self.drums,
        }];
        if !self.drums {
            // As many strings as its neighbour lends it cannot be set again.
            let strings = self.strings.len();
            if lent_strings(song, track) != Some(strings) {
                commands.push(Command::SetTrackStrings { track, strings });
            }
            commands.extend(string_pitches(track, &self.strings));
            if let Some(name) = &self.tuning_name {
                commands.push(Command::SetTrackTuningName {
                    track,
                    name: name.clone(),
                });
            }
            commands.push(Command::SetTrackCapo {
                track,
                capo: self.capo,
            });
            if let Some(instrument) = self.instrument() {
                commands.push(Command::SetTrackInstrument { track, instrument });
            }
            if let Some(clef) = self.clef {
                commands.push(clefs(track, clef, song.measure_count()));
            }
        }
        commands.push(Command::SetTrackStaves {
            track,
            staves: self.staves,
        });
        if self.grand && !self.drums {
            commands.push(Command::SetGrandStaff { track, on: true });
        }
        if self.let_ring && !self.drums {
            commands.push(Command::SetTrackLetRing { track, on: true });
        }
        // The program, or the drum kit in the percussion bank.
        commands.push(Command::SetTrackProgram {
            track,
            program: self.program,
        });
        commands
    }
}

/// The command that writes `track` in `clef`, in all of its `bars`.
fn clefs(track: TrackIndex, clef: Clef, bars: usize) -> Command {
    Command::SetClef {
        track,
        measure: MeasureIndex::new(0),
        last: Some(MeasureIndex::new(bars.saturating_sub(1))),
        clef,
    }
}

/// The commands that tune the strings of `track` to `strings`, the lowest first.
fn string_pitches(track: TrackIndex, strings: &[u8]) -> impl Iterator<Item = Command> {
    // String 1 is the highest.
    let numbers = (1..).zip(strings.iter().rev());
    numbers.filter_map(move |(number, pitch)| {
        Some(Command::SetTrackStringPitch {
            track,
            string: StringNumber::new(number).ok()?,
            pitch: Pitch::new(*pitch).ok()?,
        })
    })
}

/// The number of strings a track inserted at `at` has at first.
fn lent_strings(song: &Song, at: TrackIndex) -> Option<usize> {
    let mut song = song.clone();
    let _ = Command::InsertTrack { at }.apply(&mut song).ok()?;
    let drums = Command::SetTrackDrums {
        track: at,
        drums: false,
    };
    let _ = drums.apply(&mut song).ok()?;
    let tuning = song.track(at)?.note_tuning().ok().flatten()?;
    Some(tuning.len())
}

/// Whether strings are a bass's.
fn is_bass(strings: &[u8]) -> bool {
    strings.last().is_some_and(|highest| *highest < 50)
}

/// `strings` with `count` of them: the usual tuning of so many, or the same with strings added
/// or taken away at the low end.
fn with_count(strings: &[u8], count: usize) -> Vec<u8> {
    let bass = is_bass(strings);
    let usual = COMMON_TUNINGS
        .iter()
        .find(|own| own.pitches.len() == count && own.is_bass() == bass);
    if let Some(usual) = usual {
        return usual.pitches.to_vec();
    }
    let mut strings = strings.to_vec();
    while strings.len() > count {
        strings.remove(0);
    }
    while strings.len() < count {
        let lowest = strings.first().copied().unwrap_or(69);
        strings.insert(0, lowest.saturating_sub(5));
    }
    strings
}

/// The tunings for a new track's number of strings: the user's own, then the common ones.
fn tuning_list(ui: &mut egui::Ui, new: &mut Choices, own: &[SavedTuning]) {
    let shown = if new.strung {
        let name = new.tuning_name.clone();
        name.unwrap_or_else(|| tuning_text(&new.strings))
    } else {
        "None".to_owned()
    };
    let list = egui::ComboBox::from_id_salt("track_tuning")
        .selected_text(shown)
        .width(186.0)
        .truncate()
        .show_ui(ui, |ui| {
            let count = new.strings.len();
            let bass = is_bass(&new.strings);
            let mut rows: Vec<(String, Vec<u8>, Option<String>)> = Vec::new();
            for saved in own {
                if saved.pitches.len() == count && is_bass(&saved.pitches) == bass {
                    let name = saved.name.clone();
                    rows.push((name.clone(), saved.pitches.clone(), Some(name)));
                }
            }
            for common in COMMON_TUNINGS {
                if common.pitches.len() == count && common.is_bass() == bass {
                    rows.push((common.name.to_owned(), common.pitches.to_vec(), None));
                }
            }
            // The instrument's own, such as a violin's.
            if !rows.iter().any(|row| row.1 == new.strings) {
                rows.insert(0, (tuning_text(&new.strings), new.strings.clone(), None));
            }
            for (text, strings, name) in rows {
                let on = strings == new.strings && name == new.tuning_name;
                let row = ui.selectable_label(on, text);
                if row.on_hover_text(notes_text(&strings)).clicked() {
                    new.strings = strings;
                    new.tuning_name = name;
                }
            }
        });
    name_list(ui, &list.response, "Tuning of the track");
    list.response
        .on_hover_text(notes_text(&new.strings))
        .on_disabled_hover_text(NO_STRINGS);
}

/// Names a list for assistive technology.
fn name_list(ui: &egui::Ui, response: &egui::Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(name));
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

/// The sound drop-down: the General MIDI programs by family, or for drums the kits or the
/// presets of what plays them. Returns the one picked this frame.
fn sound_list(
    ui: &mut egui::Ui,
    new: &mut Choices,
    player: &TrackPlayer,
    saved: &[DrumPreset],
) -> Option<PickerChoice> {
    let usual = player.kit.and_then(DrumPreset::default_of);
    let current = new.drum_preset.clone();
    let usual = usual.filter(|_| !new.own_mix);
    let current = current.or_else(|| Some(PickerChoice::BuiltIn(usual?.name.clone())));
    let rows = super::tone_picker::program_rows(player, current.as_ref(), saved);
    let chosen = rows.iter().find(|row| row.selected);
    let shown = match chosen {
        Some(row) => row.label.clone(),
        None if new.own_mix => "This song's own mix".to_owned(),
        None => new.program.to_string(),
    };
    let reveal = std::mem::take(&mut new.reveal_sound);
    let mut picked = None;
    let combo = egui::ComboBox::from_id_salt("track_sound")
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
                let response = if let Some(symbol) = row.choice.symbol() {
                    table::row(
                        ui,
                        &table::Row {
                            label: &row.label,
                            detail: None,
                            swatch: None,
                            symbol: Some(symbol),
                            selected: row.selected,
                            draggable: false,
                            accessible: &row.label,
                            hint: &row.hint,
                            reserve_right: 0.0,
                            check: None,
                        },
                    )
                    .1
                } else {
                    ui.selectable_label(row.selected, &row.label)
                        .on_hover_text(&row.hint)
                };
                if row.selected && reveal {
                    response.scroll_to_me(Some(Align::Center));
                }
                if response.clicked() {
                    picked = Some(row.choice.clone());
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    fn window() -> TrackWindow {
        TrackWindow::new(1, TrackColor::DEFAULT)
    }

    fn place(name: &str) -> (usize, usize) {
        let groups = instruments::GROUPS.iter().enumerate();
        let mut found = groups.filter_map(|(group, own)| {
            let index = own.instruments.iter().position(|own| own.name == name)?;
            Some((group, index))
        });
        found.next().unwrap()
    }

    #[test]
    fn an_instrument_brings_its_sound_strings_and_name() {
        let mut window = window();
        assert_eq!(window.name, "Clean guitar");
        window.choose_instrument(place("5-string bass"));
        let new = &window.choices;
        assert_eq!((new.program, new.strings.len()), (33, 5));
        assert_eq!(window.name, "5-string bass");
        window.choose_instrument(place("Jazz kit"));
        assert!(window.choices.drums);
        assert_eq!(window.name, "Drums");
        // A sound names the track, until a name is typed.
        window.choose_instrument(place("Clean guitar"));
        window.choose_sound(PickerChoice::Program(30), &[]);
        assert_eq!(window.name, "Distortion Guitar");
        assert_eq!(window.symbol, InstrumentSymbol::DistortionGuitar);
        window.choose_sound(PickerChoice::Program(9), &[]);
        assert_eq!(window.symbol, InstrumentSymbol::Glockenspiel);
        window.symbol_chosen = true;
        window.choose_sound(PickerChoice::Program(11), &[]);
        assert_eq!(window.symbol, InstrumentSymbol::Glockenspiel);
        window.choices.name_typed = true;
        window.name = "Lead".to_owned();
        window.choose_instrument(place("Violin"));
        assert_eq!(window.name, "Lead");
        assert_eq!(window.symbol, InstrumentSymbol::Violin);
    }

    #[test]
    fn what_plays_a_new_track_is_kept_with_it() {
        let tone = |program| {
            let kind = StringKind::Steel;
            let own = crate::tone_library::for_program(25, kind).unwrap();
            crate::settings::PresetTone::of(program, &own.tone)
        };
        let mut window = window();
        let sound = |window: &TrackWindow| {
            let mut sound = TrackSound::default();
            window.choices.play(&mut sound, true, &[], tone);
            sound
        };
        let source = |window: &mut TrackWindow, source| {
            window.choices.source = Some(source);
        };
        // Nothing to keep for what the instrument starts on.
        assert!(sound(&window).is_default());
        source(&mut window, SoundSource::Engine(TrackEngine::SoundFont));
        assert_eq!(sound(&window).engine, Some(SoundEngine::SoundFont));
        source(&mut window, SoundSource::Engine(TrackEngine::Plugin));
        assert_eq!(sound(&window).engine, Some(SoundEngine::Plugin));
        source(&mut window, SoundSource::Engine(TrackEngine::MidiOut));
        assert!(sound(&window).midi_out.is_some());
        // Modelled strings go with another guitar, not with a flute.
        let modelled = SoundSource::Engine(TrackEngine::Modelled(StringKind::Electric));
        source(&mut window, modelled);
        window.choose_sound(PickerChoice::Program(33), &[]);
        assert!(sound(&window).is_default(), "a modelled bass");
        window.choose_sound(PickerChoice::Program(73), &[]);
        assert!(sound(&window).is_default(), "the flute has the SoundFont");

        window.choose_instrument(place("Jazz kit"));
        let kit = |window: &TrackWindow| {
            let program = window.choices.program;
            sound(window).recorded_kit(program)
        };
        assert!(sound(&window).is_default());
        assert_eq!(kit(&window), Some(RecordedKit::Virtuosity));
        source(&mut window, SoundSource::Engine(TrackEngine::SoundFont));
        assert_eq!(kit(&window), None);
        // A kit without recordings gets the rock kit's.
        window.choose_sound(PickerChoice::DrumKit(25), &[]);
        source(&mut window, SoundSource::Samples);
        assert_eq!(kit(&window), Some(RecordedKit::Muldjord));
        let preset = PickerChoice::BuiltIn("Tight Metal Kit".to_owned());
        window.choose_sound(preset, &[]);
        assert_eq!(kit(&window), Some(RecordedKit::Muldjord));
        assert!(!sound(&window).drum_parts.is_empty(), "with its mix");
    }

    #[test]
    fn another_number_of_strings_gets_its_usual_tuning() {
        let guitar = [40, 45, 50, 55, 59, 64];
        assert_eq!(with_count(&guitar, 7), [35, 40, 45, 50, 55, 59, 64]);
        assert_eq!(with_count(&guitar, 4), [50, 55, 59, 64]);
        assert_eq!(with_count(&[28, 33, 38, 43], 5), [23, 28, 33, 38, 43]);
        assert_eq!(with_count(&with_count(&guitar, 9), 9).len(), 9);
        assert_eq!(with_count(&[28, 33, 38, 43], 3), [33, 38, 43]);
    }

    /// Every instrument makes a track that is what the list says, also beside drums.
    #[test]
    fn every_instrument_can_be_created() {
        let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
        let first = TrackIndex::new(0);
        for (group, own) in instruments::GROUPS.iter().enumerate() {
            for (index, own) in own.instruments.iter().enumerate() {
                let mut window = window();
                window.track = 0;
                window.choose_instrument((group, index));
                for command in window.new_track_commands(&song.clone(), &TrackSound::default()) {
                    let done = command.apply(&mut song);
                    assert!(done.is_ok(), "{}: {command:?}: {:?}", own.name, done.err());
                }
                let track = song.track(first).unwrap();
                assert_eq!(track.is_percussion(), own.drums(), "{}", own.name);
                assert_eq!(song.track_sound(first).unwrap().program, own.program);
                if !own.drums() {
                    assert_eq!(track.staves(), own.staves, "{}", own.name);
                    let kind = track.instrument_kind();
                    assert_eq!(
                        kind == InstrumentKind::Strings,
                        own.fretted(),
                        "{}",
                        own.name
                    );
                    assert_eq!(kind, own.symbol.kind(), "{}", own.name);
                    assert_eq!(track.tuning().unwrap().is_some(), own.fretted());
                    // Guitar Pro reads the same instrument back.
                    let file =
                        gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
                    let read = gscore_io::import_guitar_pro_from_bytes(&file).unwrap();
                    let read = read.song.track(first).unwrap();
                    assert_eq!(read.instrument_kind(), kind, "{}", own.name);
                    assert_eq!(read.instrument_name(), track.instrument_name());
                    let tuning = track.note_tuning().unwrap().unwrap();
                    let strings: Vec<u8> = tuning.iter().rev().map(|own| own.pitch.get()).collect();
                    assert_eq!(strings, own.strings, "{}", own.name);
                    assert_eq!(WrittenPitch::of(&track), Some(own.written), "{}", own.name);
                    // Every bar has its clef, not only the first.
                    for bar in track.measures() {
                        assert_eq!(bar.clef(), Some(own.clef), "{}", own.name);
                    }
                }
                if song.track_count() > 3 {
                    let _ = song.delete_track(TrackIndex::new(1)).unwrap();
                }
            }
        }
    }
}
