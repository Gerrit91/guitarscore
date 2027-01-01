//! The right panel, in two tabs like Guitar Pro's inspector: the song's information and
//! sections, or the shown track's name, instrument, sound, color, staves, tuning, capo and
//! string count. Every change is a [`Command`] with undo, and sound changes are heard at
//! once (the sound commands go to the player while it plays).

pub(super) mod look;
mod song;
mod sound_cards;
mod tuning;
pub(super) use tuning::note_name as tuning_note_name;

use egui::RichText;
use gscore_edit::Command;
use gscore_model::{
    InstrumentKind, InstrumentSymbol, Song, StringTuning, TrackColor, TrackIndex, TrackStaves,
    TrackView,
};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::instrument;
use super::style;
use super::written_pitch::WrittenPitch;
use crate::chain_settings::{BlockChoice, BlockSetting, Tone};
use crate::plugins::Owner;

/// The panel's two tabs, as Guitar Pro's inspector has them: the song's information and
/// its sections, or the shown track's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PanelTab {
    /// The song: its text information and its section list.
    Song,
    /// The shown track's settings.
    #[default]
    Track,
}

/// What the track panel keeps between frames: which tab it shows, which track it showed,
/// and the name being typed (so a rename is one undo step, not one per keystroke).
#[derive(Debug, Default)]
pub(super) struct TrackPanelState {
    /// The tab the panel shows.
    pub(super) tab: PanelTab,
    /// The track the draft belongs to.
    track: Option<usize>,
    /// The name in the text field.
    name: String,
    /// Whether the name is being edited in place.
    editing: bool,
    /// The tuning dialog, while it is open.
    tuning: Option<tuning::TuningDialog>,
    /// The Tone presets table's picker (its filter and scroll position).
    pub(super) tone_picker: super::tone_picker::TonePickerState,
    /// The Song tab's text fields as typed.
    pub(super) song: song::SongPanelState,
    /// Whether the edited sound's card is folded.
    sound_folded: bool,
    /// The sound being renamed and the name typed so far.
    renaming_sound: Option<(usize, String)>,
    /// The track and the sound in force at the cursor when last looked: when the cursor
    /// moves to where another sound plays, that sound becomes the one edited.
    cursor_sound: Option<(usize, usize)>,
}

impl TrackPanelState {
    /// Whether a section is being dragged in the Song tab's list.
    pub(super) fn carries_section(&self) -> bool {
        self.song.carries_section()
    }

    /// Whether the tuning dialog is open.
    pub(super) fn tuning_open(&self) -> bool {
        self.tuning.is_some()
    }

    /// Keeps the sound known to be in force at the cursor after the sounds of `track`
    /// changed places (`None`: deleted).
    pub(super) fn follow_sound_list(
        &mut self,
        track: usize,
        place: &dyn Fn(usize) -> Option<usize>,
    ) {
        if let Some((at, sound)) = self.cursor_sound
            && at == track
        {
            self.cursor_sound = place(sound).map(|sound| (at, sound));
        }
    }
}

/// A snapshot of the shown track, taken before drawing so the song is not borrowed while
/// the widgets run.
struct TrackPanel {
    name: String,
    color: TrackColor,
    kind: InstrumentKind,
    instrument_name: Option<String>,
    tuning: Vec<StringTuning>,
    /// Whether the notes have pitches to write as standard notation (also a voice's).
    has_pitches: bool,
    /// Whether it is on more than one staff.
    grand: bool,
    tuning_name: Option<String>,
    /// Each staff's tuning, for a track with several staves (a piano's treble and bass):
    /// its name, or its notes, with the staff's number. Empty for one-staff tracks.
    staff_tunings: Vec<(usize, String)>,
    capo: u8,
    string_count: usize,
    percussion: bool,
    staves: TrackStaves,
    written: Option<WrittenPitch>,
    instrument: InstrumentSymbol,
}

impl TrackPanel {
    fn of(song: &Song, track: &TrackView<'_>) -> Self {
        TrackPanel {
            name: track.name().to_owned(),
            color: track.color(),
            kind: track.instrument_kind(),
            instrument_name: track.instrument_name().map(str::to_owned),
            tuning: track.tuning().ok().flatten().unwrap_or_default(),
            has_pitches: track.note_tuning().ok().flatten().is_some(),
            grand: track.staff_count() > 1,
            tuning_name: track.tuning_name().ok().flatten(),
            staff_tunings: if track.staff_count() > 1 {
                track
                    .all_staves()
                    .filter_map(|staff| Some((staff.index().get(), staff_tuning(&staff)?)))
                    .collect()
            } else {
                Vec::new()
            },
            capo: track.capo().unwrap_or(0),
            string_count: track.string_count(),
            percussion: track.is_percussion(),
            staves: track.staves(),
            written: WrittenPitch::of(track),
            instrument: instrument::derived(track, song.track_sound(track.index())),
        }
    }
}

/// A staff's tuning, from its lowest string up: its name ("E standard") or its notes
/// ("E2 A2 D3 G3 B3 E4"); `None` for a staff without a tuning (drums).
fn staff_tuning(staff: &gscore_model::StaffView<'_>) -> Option<String> {
    let strings = staff.note_tuning().ok().flatten()?;
    let notes: Vec<&str> = strings.iter().rev().map(|s| s.pitch.note_name()).collect();
    let name = staff
        .view()
        .tuning_name()
        .ok()
        .flatten()
        .unwrap_or_else(|| notes.join(" "));
    Some(name)
}

/// The panel's two tabs across its top ("Song", "Track"), a line under them like the track
/// header's. Returns the chosen tab in `chosen`.
fn panel_tabs(ui: &mut egui::Ui, chosen: &mut PanelTab) {
    let tokens = style::tokens(ui);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            // One row, cut in two exact halves, so both tabs are the same box (laid out one
            // after the other, the two ended a pixel apart in height).
            let gap = 4.0;
            let (row, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
            let width = ((row.width() - gap) / 2.0).max(1.0);
            for (index, (tab, label)) in [(PanelTab::Song, "Song"), (PanelTab::Track, "Track")]
                .into_iter()
                .enumerate()
            {
                let left = row.left() + index as f32 * (width + gap);
                let rect = egui::Rect::from_min_size(
                    egui::pos2(left, row.top()),
                    egui::vec2(width, row.height()),
                );
                let button = style::choice_button(*chosen == tab, label, tokens);
                let response = ui.put(rect, button);
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label(format!("{label} tab"));
                });
                if response.clicked() {
                    *chosen = tab;
                }
            }
        });
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        ui.cursor().top(),
        egui::Stroke::new(1.0, tokens.line),
    );
}

impl GuitarScoreApp {
    /// The right panel: the Song tab or the Track tab.
    pub(super) fn track_panel(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut chosen = tab.track_panel.tab;
        panel_tabs(ui, &mut chosen);
        tab.track_panel.tab = chosen;
        match chosen {
            PanelTab::Song => self.song_tab(ui),
            PanelTab::Track => self.track_tab(ui),
        }
    }

    /// The Track tab: the shown track's settings.
    fn track_tab(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.tabs.get(self.active).map(|tab| tab.track) else {
            return;
        };
        // The sound's player, tone and picker rows are app state: read them before the
        // document is borrowed for the widgets.
        let plugin_offer = self.plugin_offer();
        self.follow_cursor_sound(index);
        let sound_panel = self.sound_panel(index);
        let automation_keys = self.key_hint(gscore_edit::ActionId::SoundAutomation);
        let (sound_cards, selected_sound, pinned_sound) = self
            .tabs
            .get(self.active)
            .map(|tab| {
                let selected = tab.selected_sound(index);
                let cards: Vec<sound_cards::SoundCard> = tab
                    .document
                    .song()
                    .sound_entries(TrackIndex::new(index))
                    .into_iter()
                    .enumerate()
                    .map(|(number, entry)| {
                        let player = self.track_player_for(tab, index, number);
                        // The edited sound's chain is the one its rows show; the others'
                        // are what playback runs for them.
                        let chain = if number == selected {
                            sound_panel.as_ref().map(|panel| panel.chain.clone())
                        } else {
                            player
                                .as_ref()
                                .map(|player| self.sound_chain_in(tab, index, number, player))
                        };
                        let current = (number == selected)
                            .then(|| {
                                sound_panel
                                    .as_ref()
                                    .and_then(|panel| panel.current.as_ref())
                            })
                            .flatten();
                        let default_tone = (number == selected)
                            .then(|| {
                                sound_panel
                                    .as_ref()
                                    .and_then(|panel| panel.default_tone.as_deref())
                            })
                            .flatten();
                        let tones = match player.as_ref().map(|player| player.engine) {
                            Some(gscore_play::TrackEngine::Modelled(_)) => {
                                super::tone_picker::tone_rows(
                                    current,
                                    default_tone,
                                    &self.settings.string_presets,
                                )
                            }
                            Some(
                                gscore_play::TrackEngine::SoundFont
                                | gscore_play::TrackEngine::MidiOut,
                            ) => player.as_ref().map_or_else(Vec::new, |player| {
                                super::tone_picker::program_rows(
                                    player,
                                    current,
                                    &self.settings.drum_presets,
                                )
                            }),
                            Some(gscore_play::TrackEngine::Plugin) | None => Vec::new(),
                        };
                        sound_cards::SoundCard {
                            name: if entry.name.trim().is_empty() {
                                format!("Sound {}", number.saturating_add(1))
                            } else {
                                entry.name
                            },
                            source: player.as_ref().map_or(
                                (super::sound_chain::SourceSymbol::Keys, String::new()),
                                |player| {
                                    (
                                        super::sound_chain::SourceSymbol::of(player),
                                        source_label(player),
                                    )
                                },
                            ),
                            blocks: chain
                                .filter(|_| {
                                    player.as_ref().is_some_and(|player| {
                                        player.engine != gscore_play::TrackEngine::MidiOut
                                    })
                                })
                                .map(|chain| {
                                    chain
                                        .blocks
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, block)| block.choice != BlockChoice::Empty)
                                        .map(|(place, block)| (place, block.choice, block.bypass))
                                        .collect()
                                })
                                .unwrap_or_default(),
                            tones,
                        }
                    })
                    .collect();
                (cards, selected, tab.pinned_sound(index))
            })
            .unwrap_or_default();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let document = &tab.document;
        let Some(track) = document.song().track(TrackIndex::new(index)) else {
            return;
        };
        let snapshot = TrackPanel::of(document.song(), &track);
        if tab.track_panel.track != Some(index) {
            tab.track_panel.track = Some(index);
            tab.track_panel.name.clone_from(&snapshot.name);
            tab.track_panel.editing = false;
        }
        // Taken out so the widgets (which borrow the app for their commands) do not hold
        // the tab; it goes back below.
        let mut tone_picker = std::mem::take(&mut tab.track_panel.tone_picker);
        let mut renaming_sound = tab.track_panel.renaming_sound.take();
        let folded = tab.track_panel.sound_folded;
        let mut card_actions: Vec<sound_cards::CardAction> = Vec::new();

        let mut commands: Vec<(Command, bool)> = Vec::new();
        let mut open_tuning = false;
        let mut properties = false;
        let chain_open = self
            .open_chains()
            .track
            .is_some_and(|(open, _)| open == index);
        let mut open_sound = false;
        let mut sound_actions = SoundActions::default();
        // Every track with sound settings has a Tone presets table: the modelled tones,
        // or the General MIDI programs (or drum kits) the MIDI synth plays.
        let tone_picker_section = sound_panel.is_some();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.header_row(ui, index, &snapshot, &mut commands);
                style::section(ui, "track_instrument", "Instrument", |ui| {
                    instrument(ui, index, &snapshot, &mut commands);
                    tuning::button(ui, &snapshot, &mut open_tuning);
                    // A track with several staves (a piano's treble and bass) has a tuning
                    // per staff.
                    for (staff, tuning) in &snapshot.staff_tunings {
                        ui.label(
                            RichText::new(format!("Staff {}: {tuning}", staff.saturating_add(1)))
                                .small()
                                .weak(),
                        );
                    }
                });
                style::section(ui, "track_look", "Appearance", |ui| {
                    properties |= look::staves(ui, index, &snapshot, &mut commands);
                });
                if tone_picker_section {
                    style::section(ui, "track_tone_presets", "Tone presets", |ui| {
                        tone_presets_section(
                            ui,
                            index,
                            selected_sound,
                            sound_panel.as_ref(),
                            &mut commands,
                            &mut tone_picker,
                            &mut sound_actions,
                        );
                    });
                }
                let mut header_actions = Vec::new();
                style::section_with_actions(
                    ui,
                    "track_sound",
                    "Sounds",
                    |ui| {
                        // A new sound starts on a tone of the kind the edited one plays.
                        let tones = sound_cards
                            .get(selected_sound)
                            .map_or(&[][..], |card| card.tones.as_slice());
                        sound_cards::header_actions(
                            ui,
                            &automation_keys,
                            tones,
                            &mut header_actions,
                        );
                    },
                    |ui| {
                        card_actions = sound_cards::cards(
                            ui,
                            &sound_cards,
                            sound_cards::CardsState {
                                selected: selected_sound,
                                unfolded: !folded,
                                pinned: pinned_sound,
                                renaming: &mut renaming_sound,
                                count: sound_cards.len(),
                            },
                            |ui| {
                                sound(
                                    ui,
                                    sound_panel.as_ref(),
                                    &plugin_offer,
                                    (chain_open, &mut open_sound),
                                    &mut sound_actions,
                                );
                            },
                        );
                    },
                );
                card_actions.extend(header_actions);
                if let Some(player) = sound_panel.as_ref().map(|panel| &panel.player)
                    && player.can_humanize()
                {
                    style::section(ui, "track_humanize", "Humanize", |ui| {
                        sound_actions.humanize =
                            super::sound_chain::humanize_knobs(ui, player.humanize);
                    });
                }
            });
        for (command, merge) in commands {
            self.apply_command(command, merge);
        }
        if let Some(source) = sound_actions.source {
            self.choose_sound_source(index, source);
            // Another table (programs or tones) is shown now: a filter typed for the old
            // one would hide everything.
            tone_picker = super::tone_picker::TonePickerState::new();
        }
        if let Some(route) = sound_actions.midi_out {
            self.set_midi_out(index, route);
        }
        if let Some(humanize) = sound_actions.humanize {
            self.set_humanize(index, humanize);
        }
        if let Some(kit) = sound_actions.kit {
            self.choose_drum_preset(index, &kit);
        }
        if let Some((choice, tone)) = sound_actions.tone {
            self.choose_track_tone(index, choice, tone);
        }
        // The blocks of the chain, as the Sound section's rows edit them: the same tone
        // the Sound chain window edits, so an undo takes each change back.
        let player = self.track_player(index);
        let kind = player
            .as_ref()
            .map_or(gscore_play::StringKind::Steel, |player| {
                match player.engine {
                    gscore_play::TrackEngine::Modelled(kind) => kind,
                    gscore_play::TrackEngine::SoundFont
                    | gscore_play::TrackEngine::MidiOut
                    | gscore_play::TrackEngine::Plugin => {
                        player.preset_kind.unwrap_or(gscore_play::StringKind::Steel)
                    }
                }
            });
        // The chain the rows show: empty on the MIDI synth until the song gives the track a
        // tone, so a block added there does not bring the program's default chain along.
        let chain_tone = |app: &Self| match &player {
            Some(player) => app.track_chain_tone(index, player, kind),
            None => app.track_tone(index, kind),
        };
        if let Some(place) = sound_actions.open_at {
            self.open_sound_chain_at(index, place);
        }
        if let Some(place) = sound_actions.bypass {
            let mut tone = chain_tone(self);
            if let Some(block) = tone.chain.blocks.get_mut(place) {
                block.bypass = !block.bypass;
            }
            self.set_track_tone(index, tone);
        }
        if let Some(place) = sound_actions.remove {
            let mut tone = chain_tone(self);
            if let Some(slot) = tone.chain.blocks.get_mut(place) {
                *slot = BlockSetting::default();
            }
            self.set_track_tone(index, tone);
        }
        if let Some(place) = sound_actions.plugin_editor {
            let tone = chain_tone(self);
            let name = tone
                .chain
                .blocks
                .get(place)
                .and_then(|block| block.plugin.as_ref())
                .map_or_else(|| "Plugin".to_owned(), |plugin| plugin.name.clone());
            let where_ = self.track_name(index);
            self.open_plugin_editor(Owner::track(index, place), &name, &where_, ui.ctx());
        }
        if let Some((preset_kind, name)) = sound_actions.delete_preset {
            self.delete_saved_tone(&preset_kind, &name);
        }
        if let Some((place, choice)) = sound_actions.add {
            let mut tone = chain_tone(self);
            if let Some(slot) = tone.chain.blocks.get_mut(place) {
                *slot = self.new_block(index, choice);
            }
            self.set_track_tone(index, tone);
            self.open_sound_chain_at(index, place);
        }
        if let Some(place) = sound_actions.load
            && let Err(error) = self.tasks.pick_impulse(index, kind, place, None, ui.ctx())
        {
            self.notice = Some(error);
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.track_panel.tone_picker = tone_picker;
            tab.track_panel.renaming_sound = renaming_sound;
        }
        self.take_hovered_tone(ui.ctx(), index);
        self.sound_card_actions(index, card_actions);
        if open_sound {
            self.toggle_sound_chain(index);
        }
        if properties {
            self.open_track_properties(index);
        }
        if open_tuning && let Some(tab) = self.tabs.get_mut(self.active) {
            tab.track_panel.tuning = Some(tuning::TuningDialog::of(index, &snapshot));
        }
    }

    /// Opens the tuning dialog of `index` (a click on its tuning in the score's header) and
    /// shows that track, as the panel's tuning button does. Nothing for a track without a
    /// tuning (a drum kit, a piano).
    pub(super) fn open_tuning_dialog(&mut self, index: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let song = tab.document.song();
        let Some(track) = song.track(TrackIndex::new(index)) else {
            return;
        };
        let snapshot = TrackPanel::of(song, &track);
        if snapshot.kind != InstrumentKind::Strings || snapshot.percussion {
            return;
        }
        tab.track = index;
        tab.track_panel.tuning = Some(tuning::TuningDialog::of(index, &snapshot));
    }

    /// The tuning dialog, while it is open.
    pub(super) fn show_tuning_dialog(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(mut dialog) = tab.track_panel.tuning.take() else {
            return;
        };
        dialog.output_device = self.playback.output_device().map(str::to_owned);
        let mut tunings = self.settings.tunings.clone();
        let mut outcome = dialog.show(ctx, &mut tunings);
        let saved = (tunings != self.settings.tunings).then_some(tunings);
        if outcome == tuning::Outcome::Apply {
            let track = TrackIndex::new(dialog.track());
            let song = &tab.document.song();
            // The strings that would go must carry no notes; the model says whether.
            if dialog.strings() != song.track(track).map_or(0, |track| track.string_count())
                && let Err(error) = song.check_track_strings(track, dialog.strings())
            {
                dialog.set_error(Some(error.to_string()));
                outcome = tuning::Outcome::Open;
            } else {
                dialog.set_error(None);
            }
        }
        match outcome {
            tuning::Outcome::Apply => {
                let commands = dialog.commands();
                // The reference tone stops with the dialog that played it.
                dialog.stop_tone();
                self.apply_commands(commands);
            }
            tuning::Outcome::Cancel => dialog.stop_tone(),
            tuning::Outcome::Remove | tuning::Outcome::Listen => {
                tab.track_panel.tuning = Some(dialog);
            }
            tuning::Outcome::Open => {
                tab.track_panel.tuning = Some(dialog);
            }
        }
        if let Some(tunings) = saved {
            self.settings.tunings = tunings;
            self.save_settings();
        }
    }

    /// The first line: the track's color, its instrument and its name. A click on the
    /// name edits it in place; Enter (or clicking elsewhere) renames, Escape cancels.
    fn header_row(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        snapshot: &TrackPanel,
        commands: &mut Vec<(Command, bool)>,
    ) {
        let tokens = style::tokens(ui);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let sound = tab.sound();
        let performer = sound.performer(index);
        let state = &mut tab.track_panel;
        let mut rename_requested = false;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (swatch, swatch_response) =
                        ui.allocate_exact_size(egui::vec2(8.0, 22.0), egui::Sense::click());
                    let (red, green, blue) = snapshot.color.parts();
                    ui.painter().rect_filled(
                        swatch,
                        2.0,
                        egui::Color32::from_rgb(red, green, blue),
                    );
                    ui.ctx().accesskit_node_builder(swatch_response.id, |node| {
                        node.set_label("Track color");
                        node.set_role(egui::Role::Button);
                    });
                    swatch_response
                        .clone()
                        .on_hover_text("Track color — click to change")
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    egui::Popup::menu(&swatch_response)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            ui.set_width(super::swatches::CHOOSER_WIDTH);
                            if look::color(ui, index, snapshot, commands) {
                                ui.close();
                            }
                        });

                    let (icon, icon_response) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    instrument::paint(
                        ui.painter(),
                        icon.shrink(2.0),
                        snapshot.instrument,
                        tokens.text,
                    );
                    ui.ctx().accesskit_node_builder(icon_response.id, |node| {
                        node.set_label("Instrument symbol");
                        node.set_role(egui::Role::Button);
                    });
                    icon_response
                        .clone()
                        .on_hover_text(format!(
                            "{} — click to choose the symbol",
                            snapshot.instrument.name()
                        ))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let mut chosen = None;
                    egui::Popup::menu(&icon_response).show(|ui| {
                        chosen = symbol_grid(ui, Some(snapshot.instrument), egui::vec2(32.0, 30.0));
                        if chosen.is_some() {
                            ui.close();
                        }
                    });
                    if let Some(symbol) = chosen {
                        commands.push((
                            Command::SetTrackSymbol {
                                track: TrackIndex::new(index),
                                symbol,
                            },
                            false,
                        ));
                    }
                    if state.editing {
                        // The field fills the room left in the header, its own margin
                        // included: a wider field would widen the whole panel.
                        let margin = egui::Margin::symmetric(4, 2);
                        let width = (ui.available_width() - margin.sum().x).max(40.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut state.name)
                                .hint_text("Track name")
                                .font(egui::TextStyle::Heading)
                                .margin(margin)
                                .desired_width(width),
                        );
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label("Name field");
                        });
                        if !response.has_focus() && !response.lost_focus() {
                            response.request_focus();
                        }
                        let cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
                        if cancel {
                            state.name.clone_from(&snapshot.name);
                            state.editing = false;
                        } else if response.lost_focus() {
                            state.editing = false;
                            if state.name != snapshot.name && !state.name.trim().is_empty() {
                                commands.push((
                                    Command::RenameTrack {
                                        track: TrackIndex::new(index),
                                        name: state.name.trim().to_owned(),
                                    },
                                    false,
                                ));
                            } else {
                                state.name.clone_from(&snapshot.name);
                            }
                        }
                    } else {
                        // The rename button takes its place at the right first, so a long
                        // name is shortened to the room left instead of widening the panel.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icons::toolbar_button(
                                ui,
                                Icon::Rename,
                                "Track properties",
                                "Track properties: names, symbol, color, written pitch",
                            )
                            .clicked()
                            {
                                rename_requested = true;
                            }
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let response = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new(&snapshot.name)
                                                    .text_style(egui::TextStyle::Heading)
                                                    .color(tokens.text),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_text("Click to rename")
                                        .on_hover_cursor(egui::CursorIcon::Text);
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            "Edit track name",
                                        )
                                    });
                                    if !performer.is_empty() {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(performer).heading().weak(),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(performer);
                                    }
                                    if response.clicked() {
                                        state.name.clone_from(&snapshot.name);
                                        state.editing = true;
                                    }
                                },
                            );
                        });
                    }
                });
            });
        if rename_requested {
            self.open_track_properties(index);
        }
        let rect = ui.max_rect();
        ui.painter().hline(
            rect.x_range(),
            ui.cursor().top(),
            egui::Stroke::new(1.0, tokens.line),
        );
    }
}

/// The instrument symbols in cells of the size `cell`, for the picker under the header's
/// instrument icon and for the track window. Returns the one clicked.
pub(super) fn symbol_grid(
    ui: &mut egui::Ui,
    current: Option<InstrumentSymbol>,
    cell: egui::Vec2,
) -> Option<InstrumentSymbol> {
    let gap = egui::vec2(2.0, 3.0);
    ui.set_width(8.0 * (cell.x + gap.x) + 12.0);
    // The picker opens with the track's own symbol in sight.
    let frame = ui.ctx().cumulative_frame_nr();
    let seen_id = ui.scope_id().with("symbol_grid_seen");
    let seen = ui.data_mut(|data| data.get_temp::<(u64, u64)>(seen_id));
    // The first frame only measures the popup, so the second one scrolls as well.
    let opened = match seen {
        Some((opened, last)) if last + 1 >= frame => opened,
        _ => frame,
    };
    ui.data_mut(|data| data.insert_temp(seen_id, (opened, frame)));
    let opening = frame <= opened + 1;
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .max_height(9.0 * (cell.y + gap.y))
        .show(ui, |ui| {
            let groups = super::instruments::GROUPS.iter().map(|group| {
                let symbols = group.instruments.iter().map(|own| own.symbol);
                (group.name, symbols.collect::<Vec<_>>())
            });
            let general = super::instruments::GENERAL_SYMBOLS.to_vec();
            for (name, symbols) in groups.chain([("General", general)]) {
                let tokens = style::tokens(ui);
                ui.label(RichText::new(name).small().color(tokens.text_weak));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = gap;
                    for candidate in symbols {
                        let on = Some(candidate) == current;
                        let response = symbol_cell(ui, candidate, on, cell);
                        if on && opening {
                            response.scroll_to_me(Some(egui::Align::Center));
                        }
                        if response.clicked() {
                            chosen = Some(candidate);
                        }
                    }
                });
                ui.add_space(4.0);
            }
        });
    chosen
}

/// One symbol of the picker, with its name as the tooltip.
fn symbol_cell(
    ui: &mut egui::Ui,
    symbol: InstrumentSymbol,
    on: bool,
    cell: egui::Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(cell, egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, symbol.name()));
    let tokens = style::tokens(ui);
    if on {
        ui.painter().rect_filled(rect, 4.0, tokens.accent);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 4.0, tokens.control_hover);
    }
    let ink = if on { tokens.on_accent } else { tokens.text };
    let picture = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 22.0));
    instrument::paint(ui.painter(), picture, symbol, ink);
    response.on_hover_text(symbol.name())
}

/// The instrument: what kind of track it is, and whether it is a drum kit.
fn instrument(
    ui: &mut egui::Ui,
    index: usize,
    snapshot: &TrackPanel,
    commands: &mut Vec<(Command, bool)>,
) {
    let kind = match snapshot.kind {
        InstrumentKind::Strings => "String instrument (tablature)",
        InstrumentKind::Drums => "Drum kit",
        InstrumentKind::Other => "Other instrument",
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new("Instrument").color(style::tokens(ui).text_weak));
        let label = ui.label(kind);
        if let Some(name) = &snapshot.instrument_name {
            label.on_hover_text(name);
        }
    });
    let mut drums = snapshot.percussion;
    if ui.checkbox(&mut drums, "Drum kit").changed() && drums != snapshot.percussion {
        commands.push((
            Command::SetTrackDrums {
                track: TrackIndex::new(index),
                drums,
            },
            false,
        ));
    }
}

/// What the Sound section asked for (applied after the panel's widgets ran).
#[derive(Debug, Default)]
struct SoundActions {
    source: Option<super::tone_picker::SoundSource>,
    midi_out: Option<crate::playback::MidiOutRoute>,
    /// A tone chosen in the library (the row and its tone), for this track alone.
    tone: Option<(super::tone_picker::PickerChoice, Tone)>,
    /// A drum kit chosen in the list.
    kit: Option<super::tone_picker::PickerChoice>,
    /// A drum track's Humanize knobs turned.
    humanize: Option<gscore_play::Humanize>,
    /// A block row's mute: flip that block's bypass (its place).
    bypass: Option<usize>,
    /// A block row's trash can: empty that block's place.
    remove: Option<usize>,
    /// The "+" row's menu: put this block in the first free place.
    add: Option<(usize, BlockChoice)>,
    /// A block row was clicked: open the Sound chain window at its place.
    open_at: Option<usize>,
    /// A Plugin block row's editor button: open its own window.
    plugin_editor: Option<usize>,
    /// A block that needs an impulse response was added: open the file dialog for its
    /// place.
    load: Option<usize>,
    /// A saved tone deleted from the tone table (its kind and name).
    delete_preset: Option<(String, String)>,
}

/// The sound: what plays the track (one setting, shared with the Sound chain window) and,
/// for the sources whose sound runs through the chain, the blocks it passes (with a mute
/// each, a click that opens the Sound chain at the block, and a trash can; a "+" row adds
/// one) and the stomp box that opens the window. A hardware synthesizer's track has only
/// its port and channel here: its sound never runs through the chain. The presets are in
/// their own section (see [`tone_presets_section`]).
fn sound(
    ui: &mut egui::Ui,
    panel: Option<&super::track_engine::SoundPanel>,
    plugins: &super::sound_chain::PluginOffer,
    (is_open, clicked): (bool, &mut bool),
    actions: &mut SoundActions,
) {
    let Some(panel) = panel else {
        ui.label(RichText::new("This track has no sound settings").weak());
        return;
    };
    let player = &panel.player;
    ui.horizontal(|ui| {
        if let Some(source) = super::tone_picker::source_switch(ui, player) {
            actions.source = Some(source);
        }
        // A hardware synthesizer's sound does not come back through the chain: there is
        // nothing to open.
        if player.engine != gscore_play::TrackEngine::MidiOut {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = icons::large_window_button(
                    ui,
                    Icon::StompBox,
                    "Sound chain",
                    "Sound chain: what plays this track, the strings' sound and the effects \
                     after them",
                    is_open,
                );
                if button.clicked() {
                    *clicked = true;
                }
            });
        }
    });
    match player.engine {
        gscore_play::TrackEngine::MidiOut => {
            if let Some(route) = super::sound_chain::midi_out_controls(ui, player, &panel.ports) {
                actions.midi_out = Some(route);
            }
        }
        gscore_play::TrackEngine::Modelled(_)
        | gscore_play::TrackEngine::SoundFont
        | gscore_play::TrackEngine::Plugin => {
            if matches!(player.engine, gscore_play::TrackEngine::Modelled(_)) && !player.strings {
                ui.label(
                    RichText::new("Only string instruments can be played by modelled strings.")
                        .weak(),
                );
                return;
            }
            // A drum kit's own chain is its parts (in the Sound chain window, or on the
            // mixer's part strips); every other track shows its chain, empty at first,
            // and modelled strings the name of their tone (the tones are theirs).
            if player.drums {
                if player.kit.is_some() {
                    tone_name_row(ui, &panel.tone_name);
                }
            } else {
                if matches!(player.engine, gscore_play::TrackEngine::Modelled(_)) {
                    tone_name_row(ui, &panel.tone_name);
                }
                if player.engine == gscore_play::TrackEngine::Plugin {
                    instrument_row(ui, player.instrument.as_ref());
                }
                chain_rows(ui, &panel.chain, player.can_send, plugins, actions);
            }
        }
    }
}

/// The plugin instrument that plays the track (chosen in the Sound chain window).
fn instrument_row(ui: &mut egui::Ui, plugin: Option<&crate::chain_settings::PluginBlock>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Instrument").color(style::tokens(ui).text_weak));
        match plugin {
            Some(plugin) => {
                ui.add(egui::Label::new(RichText::new(&plugin.name).strong()).truncate())
                    .on_hover_text(format!("{}\n{}", plugin.vendor, plugin.library.display()));
            }
            None => {
                ui.label(RichText::new("none chosen yet: open the Sound chain").weak());
            }
        }
    });
}

/// The tone's name, as the Sound chain window's dropdown shows it ("Lead (changed)").
fn tone_name_row(ui: &mut egui::Ui, name: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Tone").color(style::tokens(ui).text_weak));
        let response = ui
            .add(egui::Label::new(RichText::new(name).strong()).truncate())
            .on_hover_text(
                "The tone this track plays: a built-in or saved tone, or the one it was \
                 changed from",
            );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Track tone");
            node.set_value(name.to_owned());
        });
    });
}

/// The track's chain as rows: a block's name (a click opens the Sound chain at it), its
/// mute and a trash can that empties its place, plus a "+" row that adds a block at the
/// end. The board in the Sound chain window is the full view; this is the quick one.
fn chain_rows(
    ui: &mut egui::Ui,
    chain: &crate::chain_settings::ChainSetting,
    can_send: bool,
    plugins: &super::sound_chain::PluginOffer,
    actions: &mut SoundActions,
) {
    for (place, block) in chain.blocks.iter().enumerate() {
        if block.choice == BlockChoice::Empty {
            continue;
        }
        chain_row(ui, place, block, actions);
    }
    // A block can go into the first free place; with none left, the row is not offered.
    let Some(place) = super::sound_chain::first_empty(chain) else {
        return;
    };
    let response = ui.add_sized(
        egui::vec2(ui.available_width(), 22.0),
        egui::Button::new(
            RichText::new("+ Add a block")
                .color(style::tokens(ui).text_weak)
                .small(),
        )
        .frame_when_inactive(false),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Add a sound chain block")
    });
    let response = response.on_hover_text("Add a block to this track's sound chain");
    egui::Popup::menu(&response).show(|ui| {
        for (choice, label, tip) in super::sound_chain::block_choices(chain, can_send) {
            if super::sound_chain::block_menu_item(ui, choice, label, tip).clicked() {
                actions.add = Some((place, choice));
                ui.close();
            }
        }
        // Always listed, so plugins can be found; greyed out while they are off or
        // nothing is installed, with what to do about it.
        let plugin = ui
            .add_enabled_ui(plugins.usable, |ui| {
                super::sound_chain::block_menu_item(
                    ui,
                    BlockChoice::Plugin,
                    "Plugin",
                    plugins.tip(),
                )
            })
            .inner;
        let plugin = if plugins.usable {
            plugin
        } else {
            plugin.on_disabled_hover_text(plugins.tip())
        };
        if plugin.clicked() {
            actions.add = Some((place, BlockChoice::Plugin));
            ui.close();
        }
    });
}

/// One block of the chain: its name, and on the right its mute and its trash can.
fn chain_row(ui: &mut egui::Ui, place: usize, block: &BlockSetting, actions: &mut SoundActions) {
    let tokens = style::tokens(ui);
    let title = block.choice.label();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::toolbar_button(
                ui,
                Icon::Delete,
                &format!("Remove block {}", place.saturating_add(1)),
                "Remove this block from the chain (undoable)",
            )
            .clicked()
            {
                actions.remove = Some(place);
            }
            let mute = ui
                // As tall as the block's own button and the icons beside it.
                .add_sized(icons::BUTTON, style::mute_button(block.bypass))
                .on_hover_text(if block.bypass {
                    "This block is bypassed: click to hear it again"
                } else {
                    "Bypass this block (let the sound pass it unchanged)"
                });
            ui.ctx().accesskit_node_builder(mute.id, |node| {
                node.set_label(format!("Mute block {}", place.saturating_add(1)));
            });
            if mute.clicked() {
                actions.bypass = Some(place);
            }
            // A plugin's own window, one click from its row (the same window the Sound
            // chain window and the board's menu open).
            if block.choice == BlockChoice::Plugin
                && block.plugin.is_some()
                && icons::toolbar_button(
                    ui,
                    Icon::WindowRestore,
                    &format!(
                        "Open the plugin editor of block {}",
                        place.saturating_add(1)
                    ),
                    "Open the plugin's own window (or bring it to the front)",
                )
                .clicked()
            {
                actions.plugin_editor = Some(place);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                // An ordinary button at rest; under the pointer the whole row turns blue.
                let response = ui
                    .scope(|ui| {
                        let widgets = &mut ui.visuals_mut().widgets;
                        let blue = tokens.accent.gamma_multiply(0.5);
                        widgets.hovered.weak_bg_fill = blue;
                        widgets.hovered.bg_fill = blue;
                        widgets.hovered.fg_stroke = egui::Stroke::new(1.0, tokens.on_accent);
                        if block.bypass {
                            widgets.inactive.fg_stroke = egui::Stroke::new(1.0, tokens.text_weak);
                        }
                        ui.add_sized(
                            egui::vec2(ui.available_width().max(1.0), 22.0),
                            egui::Button::new(title),
                        )
                    })
                    .inner;
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label(format!("Chain block {}: {title}", place.saturating_add(1)));
                });
                if response
                    .on_hover_text(format!(
                        "{title}: click to open this block in the Sound chain"
                    ))
                    .clicked()
                {
                    actions.open_at = Some(place);
                }
            });
        });
    });
}

/// The presets of the source that plays the track: the modelled tones (the built-in
/// library and the saved ones) for PM, or the General MIDI programs (the percussion bank's
/// kits for a drum track) for the MIDI synth and a hardware synthesizer. Switching the
/// source keeps the section and swaps the table.
fn tone_presets_section(
    ui: &mut egui::Ui,
    index: usize,
    sound: usize,
    panel: Option<&super::track_engine::SoundPanel>,
    commands: &mut Vec<(Command, bool)>,
    picker: &mut super::tone_picker::TonePickerState,
    actions: &mut SoundActions,
) {
    let Some(panel) = panel else {
        return;
    };
    let player = &panel.player;
    match player.engine {
        gscore_play::TrackEngine::Modelled(_) => {
            let rows = super::tone_picker::tone_rows(
                panel.current.as_ref(),
                panel.default_tone.as_deref(),
                &panel.saved,
            );
            let picked =
                super::tone_picker::picker(ui, "track_tone_picker", "tone presets", &rows, picker);
            if let Some(delete) = picked.delete {
                actions.delete_preset = Some(delete);
            }
            if let Some(choice) = picked.choice
                && let Some(tone) = tone_of_choice(&choice, &panel.saved)
            {
                actions.tone = Some((choice, tone));
            }
        }
        gscore_play::TrackEngine::SoundFont
        | gscore_play::TrackEngine::MidiOut
        | gscore_play::TrackEngine::Plugin => {
            let rows = super::tone_picker::program_rows(
                player,
                panel.current.as_ref(),
                &panel.saved_drums,
            );
            let picked =
                super::tone_picker::picker(ui, "track_program_picker", "programs", &rows, picker);
            if let Some(delete) = picked.delete {
                actions.delete_preset = Some(delete);
            }
            if player.drums {
                actions.kit = picked.choice;
            } else if let Some(choice) = picked.choice
                && let Some(program) = super::tone_picker::choice_program(&choice)
            {
                let command = if sound == 0 {
                    Command::SetTrackProgram {
                        track: TrackIndex::new(index),
                        program,
                    }
                } else {
                    Command::SetTrackSoundProgram {
                        track: TrackIndex::new(index),
                        sound: sound.saturating_add(1),
                        program,
                    }
                };
                commands.push((command, false));
            }
        }
    }
}

impl GuitarScoreApp {
    /// The practice view's Sound page for `index`, the shown track: what plays it (the
    /// MIDI synth or modelled strings) and its tone presets (or General MIDI programs),
    /// `visible` rows at once, as the track panel's Sound and Tone presets sections choose
    /// them; the chain's blocks are the Sound chain window's.
    pub(super) fn sound_choice(&mut self, ui: &mut egui::Ui, index: usize, visible: usize) {
        let Some(panel) = self.sound_panel(index) else {
            ui.label(RichText::new("This track has no sound settings").weak());
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut picker = std::mem::take(&mut tab.track_panel.tone_picker);
        let mut actions = SoundActions::default();
        let mut chosen = None;
        let player = &panel.player;
        if let Some(source) = super::tone_picker::practice_source_switch(ui, player) {
            actions.source = Some(source);
        }
        ui.add_space(6.0);
        if player.engine == gscore_play::TrackEngine::MidiOut {
            ui.label(RichText::new("A hardware synthesizer plays this track").weak());
        } else {
            ui.label(RichText::new(&panel.tone_name).strong());
            let (rows, what, salt) = match player.engine {
                gscore_play::TrackEngine::Modelled(_) => (
                    super::tone_picker::tone_rows(
                        panel.current.as_ref(),
                        panel.default_tone.as_deref(),
                        &panel.saved,
                    ),
                    "tone presets",
                    "practice_tone_picker",
                ),
                _ => (
                    super::tone_picker::program_rows(
                        player,
                        panel.current.as_ref(),
                        &panel.saved_drums,
                    ),
                    "programs",
                    "practice_program_picker",
                ),
            };
            let picked =
                super::tone_picker::picker_rows(ui, salt, what, &rows, &mut picker, visible, None);
            if let Some(delete) = picked.delete {
                actions.delete_preset = Some(delete);
            }
            if let Some(choice) = picked.choice {
                chosen = Some(choice);
            }
        }
        self.take_hovered_tone(ui.ctx(), index);
        if let Some(choice) = chosen {
            self.choose_sound(index, choice);
        }
        if let Some(source) = actions.source {
            self.choose_sound_source(index, source);
            // Another table is shown now: a filter typed for the old one would hide all.
            picker = super::tone_picker::TonePickerState::new();
        }
        if let Some((kind, name)) = actions.delete_preset {
            self.delete_saved_tone(&kind, &name);
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.track_panel.tone_picker = picker;
        }
    }

    /// The tone presets for what plays track `index`: the modelled tones, or the General
    /// MIDI programs.
    pub(super) fn sound_rows(&self, index: usize) -> Vec<super::tone_picker::PickerRow> {
        let Some(panel) = self.sound_panel(index) else {
            return Vec::new();
        };
        match panel.player.engine {
            gscore_play::TrackEngine::Modelled(_) => super::tone_picker::tone_rows(
                panel.current.as_ref(),
                panel.default_tone.as_deref(),
                &panel.saved,
            ),
            _ => super::tone_picker::program_rows(
                &panel.player,
                panel.current.as_ref(),
                &panel.saved_drums,
            ),
        }
    }

    /// Plays track `index`'s edited sound with a tone preset or program.
    pub(super) fn choose_sound(&mut self, index: usize, choice: super::tone_picker::PickerChoice) {
        if self.choose_drum_preset(index, &choice) {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(program) = super::tone_picker::choice_program(&choice) {
            let track = TrackIndex::new(index);
            let command = match tab.selected_sound(index) {
                0 => Command::SetTrackProgram { track, program },
                sound => Command::SetTrackSoundProgram {
                    track,
                    sound: sound.saturating_add(1),
                    program,
                },
            };
            self.apply_command(command, false);
        } else if let Some(tone) = tone_of_choice(&choice, &self.settings.string_presets) {
            self.choose_track_tone(index, choice, tone);
        }
    }
}

/// The tone a picker row chooses, from the built-in library or the user's saved tones.
fn tone_of_choice(
    choice: &super::tone_picker::PickerChoice,
    saved: &[crate::settings::ChainPreset],
) -> Option<Tone> {
    use super::tone_picker::PickerChoice;
    match choice {
        PickerChoice::BuiltIn(name) => {
            crate::tone_library::find(name).map(|tone| tone.tone.clone())
        }
        PickerChoice::Saved { kind, name } => saved
            .iter()
            .find(|preset| preset.kind == *kind && preset.name == *name)
            .and_then(super::tone_picker::saved_tone),
        PickerChoice::Program(_) | PickerChoice::DrumKit(_) => None,
    }
}

/// What plays a sound, for its folded card: the kind of modelled string, the General MIDI
/// program on the MIDI synth, a plugin's name or the MIDI output.
fn source_label(player: &super::track_engine::TrackPlayer) -> String {
    match player.engine {
        gscore_play::TrackEngine::Modelled(kind) => match kind {
            gscore_play::StringKind::Nylon => "Nylon strings",
            gscore_play::StringKind::Steel => "Steel strings",
            gscore_play::StringKind::Electric => "Electric strings",
            gscore_play::StringKind::Bass => "Bass strings",
        }
        .to_owned(),
        gscore_play::TrackEngine::SoundFont if player.drums => player
            .kit
            .map_or("Drum kit", gscore_play::RecordedKit::name)
            .to_owned(),
        gscore_play::TrackEngine::SoundFont => {
            gscore_model::program_name(player.program).to_owned()
        }
        gscore_play::TrackEngine::MidiOut => "MIDI output".to_owned(),
        gscore_play::TrackEngine::Plugin => player
            .instrument
            .as_ref()
            .map_or_else(|| "Plugin".to_owned(), |plugin| plugin.name.clone()),
    }
}

impl GuitarScoreApp {
    /// The sound in force at the cursor, when the cursor is in `track`: the Tone presets
    /// list and the Sounds section edit it, so a tone chosen changes what plays there.
    fn cursor_sound(&self, track: usize) -> Option<usize> {
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor().cursor();
        if cursor.track.get() != track {
            return None;
        }
        let song = tab.document.song();
        let measure = song
            .staff(cursor.track, cursor.staff)?
            .measure(cursor.measure)?;
        let length = measure.time_signature().ok()?.measure_length();
        let mut onset = 0.0_f64;
        if let Some(voice) = measure.voice(cursor.voice) {
            for beat in voice.beats().take(cursor.beat.get()) {
                if beat.is_grace() {
                    continue;
                }
                if let Ok(duration) = beat.duration() {
                    onset += duration.numerator() as f64 / duration.denominator().max(1) as f64;
                }
            }
        }
        let whole = length.numerator() as f64 / length.denominator().max(1) as f64;
        let place = if whole > 0.0 { onset / whole } else { 0.0 };
        Some(song.sound_at(cursor.track, cursor.measure, place as f32))
    }

    /// Makes the sound in force at the cursor the one edited when the cursor has moved to
    /// where another sound plays (a sound chosen by hand stays until then).
    fn follow_cursor_sound(&mut self, track: usize) {
        let Some(sound) = self.cursor_sound(track) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.track_panel.cursor_sound == Some((track, sound)) {
            return;
        }
        tab.track_panel.cursor_sound = Some((track, sound));
        if tab.selected_sound(track) != sound {
            tab.set_selected_sound(track, sound);
            tab.track_panel.sound_folded = false;
        }
    }

    /// Gives sound `sound` of `track` (the one edited now) the tone or program chosen in its
    /// card's drop-down, as the Tone presets list would.
    fn choose_sound_tone(
        &mut self,
        track: usize,
        sound: usize,
        choice: super::tone_picker::PickerChoice,
    ) {
        if self.choose_drum_preset(track, &choice) {
            return;
        }
        if let Some(program) = super::tone_picker::choice_program(&choice) {
            let command = if sound == 0 {
                Command::SetTrackProgram {
                    track: TrackIndex::new(track),
                    program,
                }
            } else {
                Command::SetTrackSoundProgram {
                    track: TrackIndex::new(track),
                    sound: sound.saturating_add(1),
                    program,
                }
            };
            self.apply_command(command, false);
            return;
        }
        if let Some(tone) = tone_of_choice(&choice, &self.settings.string_presets) {
            self.choose_track_tone(track, choice, tone);
        }
    }

    /// Carries out what the sound cards asked for.
    fn sound_card_actions(&mut self, track: usize, actions: Vec<sound_cards::CardAction>) {
        use sound_cards::CardAction;
        for action in actions {
            match action {
                CardAction::Select(sound) => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.set_selected_sound(track, sound);
                        tab.track_panel.sound_folded = false;
                    }
                }
                CardAction::ToggleFold => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.track_panel.sound_folded = !tab.track_panel.sound_folded;
                    }
                }
                CardAction::ChooseTone(sound, choice) => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.set_selected_sound(track, sound);
                    }
                    self.choose_sound_tone(track, sound, choice);
                }
                CardAction::Pin(sound) => self.toggle_sound_pin(track, sound),
                CardAction::OpenChain(sound, place) => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.set_selected_sound(track, sound);
                    }
                    match place {
                        Some(place) => self.open_sound_chain_at(track, place),
                        None => self.open_sound_chain(track),
                    }
                }
                CardAction::Delete(sound) => self.apply_command(
                    Command::DeleteTrackSound {
                        track: TrackIndex::new(track),
                        sound: sound.saturating_add(1),
                    },
                    false,
                ),
                CardAction::Move(from, to) => {
                    if from != to {
                        self.apply_command(
                            Command::MoveTrackSound {
                                track: TrackIndex::new(track),
                                sound: from.saturating_add(1),
                                to: to.saturating_add(1),
                            },
                            false,
                        );
                    }
                }
                CardAction::StartRename(sound) => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        let name = tab
                            .document
                            .song()
                            .sound_entries(TrackIndex::new(track))
                            .get(sound)
                            .map(|entry| entry.name.clone())
                            .unwrap_or_default();
                        tab.track_panel.renaming_sound = Some((sound, name));
                    }
                }
                CardAction::Rename(sound, name) => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.track_panel.renaming_sound = None;
                    }
                    self.apply_command(
                        Command::RenameTrackSound {
                            track: TrackIndex::new(track),
                            sound: sound.saturating_add(1),
                            name,
                        },
                        false,
                    );
                }
                CardAction::CancelRename => {
                    if let Some(tab) = self.tabs.get_mut(self.active) {
                        tab.track_panel.renaming_sound = None;
                    }
                }
                CardAction::Add(None) => self.add_track_sound(track, None),
                CardAction::Add(Some((choice, name))) => {
                    self.add_track_sound(track, Some(&name));
                    let added = self
                        .tabs
                        .get(self.active)
                        .map_or(0, |tab| tab.selected_sound(track));
                    self.choose_sound_tone(track, added, choice);
                }
                CardAction::OpenAutomation => self.open_sound_automation(track),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picker is longer than its window, so it opens where the track's symbol is.
    #[test]
    fn the_symbol_picker_opens_at_the_tracks_own_symbol() {
        use egui_kittest::kittest::Queryable as _;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(320.0, 400.0))
            .build_ui(|ui| {
                let _ = symbol_grid(ui, Some(InstrumentSymbol::Gunshot), egui::vec2(32.0, 30.0));
            });
        harness.run();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 330.0));
        assert!(screen.contains_rect(harness.get_by_label("Gunshot").rect()));
        assert!(!screen.contains_rect(harness.get_by_label("Jazz guitar").rect()));
    }
}
