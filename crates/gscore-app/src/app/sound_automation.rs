//! The Sound automation window (key A): the places in the song where a track switches
//! between its sounds, as Guitar Pro's Sound automation.
//!
//! One table, as the plugin and tone tables look: the changes in song order with their
//! number, bar, beat, sound and MIDI messages, and a trash can. A bar or beat is changed by
//! clicking it, the sound and the messages in their drop-downs; the last row adds a change.
//! Each change of sound is shown in the score above the staff; one that only sends messages
//! to the player's MIDI device ("MIDI only") is not.

use super::page_menu::MenuChoice;
use egui::{Align2, FontId, Margin, Rect, RichText, Sense, Stroke, pos2, vec2};
use gscore_edit::Command;
use gscore_model::{BeatPosition, MeasureIndex, MidiMessage, Song, TrackIndex};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::midi_messages::{self, MessagesAction};
use super::style;
use super::table;

/// Width of the window's content.
const WIDTH: f32 = 580.0;
/// The window's size, to center it (its frame adds room around the content).
const DIALOG_SIZE: egui::Vec2 = vec2(WIDTH + 32.0, 420.0);
/// The window's [`egui::Id`].
const WINDOW_ID: &str = "gscore_sound_automation";
/// How many rows the table shows before it scrolls.
const VISIBLE_ROWS: usize = 10;
/// The widths of the number, bar, beat, MIDI and trash can columns; the sound takes the rest.
const NUMBER: f32 = 30.0;
const BAR: f32 = 64.0;
const BEAT: f32 = 64.0;
const MIDI: f32 = 180.0;
const TRASH: f32 = 30.0;
/// The choice beside the sounds for a change that leaves the sound as it is.
const MIDI_ONLY: &str = "MIDI only";

/// The open Sound automation window.
#[derive(Debug)]
pub(super) struct SoundAutomationWindow {
    /// The track it edits.
    pub(super) track: usize,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The cell being typed in, if any.
    editing: Option<Editing>,
    /// The row whose MIDI messages are open: its number and whether it is the song's start.
    messages: Option<(usize, bool)>,
}

/// A bar or beat cell being typed in.
#[derive(Debug)]
struct Editing {
    /// The change's bar (0-based) and place in it (thousandths) when the typing started.
    measure: usize,
    place: u16,
    /// Whether it only sends MIDI messages.
    midi_only: bool,
    /// Which cell.
    field: Field,
    /// What is typed so far.
    text: String,
}

/// The cells that are typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Bar,
    Beat,
}

/// What a change does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    /// It switches to the sound, 0-based.
    Sound(usize),
    /// It only sends MIDI messages.
    MidiOnly,
}

/// One change, as the table shows it.
#[derive(Debug, Clone)]
struct Switch {
    /// Its bar, 0-based.
    measure: usize,
    /// Its place in the bar, in thousandths.
    place: u16,
    what: What,
    /// What it sends: its sound's messages, or its own.
    messages: Vec<MidiMessage>,
    /// The beats of its bar.
    beats: f32,
    /// The song's start, where no change is written: the track's own sound.
    opening: bool,
    /// A change beside it, at the same place, only sends MIDI messages.
    beside_midi: bool,
}

impl Switch {
    fn midi_only(&self) -> bool {
        self.what == What::MidiOnly
    }

    /// The command that takes it out of the song.
    fn remove(&self, track: TrackIndex) -> Command {
        let measure = MeasureIndex::new(self.measure);
        let position = self.place;
        match self.what {
            What::Sound(_) => Command::RemoveSoundSwitch {
                track,
                measure,
                position,
            },
            What::MidiOnly => Command::RemoveMidiPoint {
                track,
                measure,
                position,
            },
        }
    }

    /// The command that puts it at `place` (thousandths) of `bar`, doing `what`.
    fn put(&self, track: TrackIndex, (bar, place): (usize, u16), what: What) -> Command {
        let measure = MeasureIndex::new(bar);
        match what {
            What::Sound(sound) => Command::SetSoundSwitch {
                track,
                measure,
                position: place,
                sound: sound.saturating_add(1),
                value: None,
            },
            What::MidiOnly => Command::SetMidiPoint {
                track,
                measure,
                position: place,
                // A sound's messages stay the sound's.
                messages: if self.midi_only() {
                    self.messages.clone()
                } else {
                    Vec::new()
                },
            },
        }
    }
}

impl SoundAutomationWindow {
    fn new(track: usize) -> Self {
        SoundAutomationWindow {
            track,
            pos: None,
            editing: None,
            messages: None,
        }
    }
}

impl GuitarScoreApp {
    /// Opens the Sound automation window on `track`.
    pub(super) fn open_sound_automation(&mut self, track: usize) {
        match &mut self.sound_automation {
            Some(window) => window.track = track,
            None => self.sound_automation = Some(SoundAutomationWindow::new(track)),
        }
    }

    /// Adds a further sound, a copy of the selected one, named `name` (else "Sound N"), and
    /// makes it the one edited.
    pub(super) fn add_track_sound(&mut self, track: usize, name: Option<&str>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let count = tab.track_sounds(track).sound_count();
        let name = name
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Sound {}", count.saturating_add(1)));
        let commands = add_sound_commands(tab, track, &name);
        self.apply_commands(commands);
        let selected = count;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.set_selected_sound(track, selected);
        }
        if let Some(window) = &mut self.sound_automation {
            window.track = track;
        }
    }

    /// The bar and place (in thousandths) of the cursor, when it is in `track`.
    pub(super) fn cursor_switch(&self, track: usize) -> Option<(usize, u16)> {
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor().cursor().position();
        if cursor.track.get() != track {
            return None;
        }
        Some((
            cursor.measure.get(),
            beat_place(tab.document.song(), cursor).unwrap_or(0),
        ))
    }

    /// Draws the window, if it is open: what it is for, and the table of the track's
    /// changes with the row that adds one.
    pub(super) fn show_sound_automation(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.sound_automation.take() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            self.sound_automation = Some(window);
            return;
        };
        let track = window.track;
        let song = tab.document.song();
        if track >= song.track_count() {
            return;
        }
        let at = TrackIndex::new(track);
        let names = sound_names(song, at);
        let beats_in = |measure: usize| -> f32 {
            song.staff(at, gscore_model::StaffIndex::new(0))
                .and_then(|staff| staff.measure(MeasureIndex::new(measure)))
                .and_then(|view| view.time_signature().ok())
                .map_or(4.0, |signature| f32::from(signature.numerator().max(1)))
        };
        let sound_messages = self.sound_messages(track);
        let device = self.midi_device_name();
        let messages_of = |sound: usize| sound_messages.get(sound).cloned().unwrap_or_default();
        let mut switches: Vec<Switch> = Vec::new();
        for measure in 0..song.measure_count() {
            let beats = beats_in(measure);
            let bar = MeasureIndex::new(measure);
            let sounds = song.sound_switches(at, bar).into_iter();
            switches.extend(sounds.map(|switch| {
                Switch {
                    measure,
                    place: place_of(switch.position),
                    what: What::Sound(switch.sound),
                    messages: messages_of(switch.sound),
                    beats,
                    opening: false,
                    beside_midi: song
                        .midi_points(at, bar)
                        .iter()
                        .any(|point| place_of(point.position) == place_of(switch.position)),
                }
            }));
            switches.extend(song.midi_points(at, bar).iter().map(|point| Switch {
                measure,
                place: place_of(point.position),
                what: What::MidiOnly,
                messages: point.messages.clone(),
                beats,
                opening: false,
                beside_midi: false,
            }));
        }
        switches.sort_by_key(|switch| (switch.measure, switch.place, switch.midi_only()));
        let start = |switch: &Switch| (switch.measure, switch.place) == (0, 0);
        let opens = |switch: &Switch| start(switch) && !switch.midi_only();
        if !switches.iter().any(opens) {
            let opening = Switch {
                measure: 0,
                place: 0,
                what: What::Sound(0),
                messages: messages_of(0),
                beats: beats_in(0),
                opening: true,
                beside_midi: false,
            };
            switches.insert(0, opening);
        }
        let measures = song.measure_count();
        // A bar selection explicitly targets its first bar. Otherwise use the
        // cursor even when the song already has later changes.
        let selected = tab.document.editor().selection().and_then(|selection| {
            matches!(selection, gscore_edit::Selection::Measures { .. })
                .then(|| selection.first_measure().get())
        });
        let new_switch = {
            let mut target = selected
                .map(|measure| (measure.min(measures.saturating_sub(1)), 0))
                .or_else(|| self.cursor_switch(track))
                .unwrap_or_else(|| (tab.document.editor().cursor().measure.get(), 0));
            // The rows are in bar order. Avoid overwriting an existing change
            // and stop at the first free bar start if the target is occupied.
            for switch in switches.iter().filter(|switch| !switch.opening) {
                if switch.measure > target.0 {
                    break;
                }
                if (switch.measure, switch.place) == target {
                    target = (target.0.saturating_add(1), 0);
                }
            }
            (target.0 < measures).then(|| {
                // With one sound there is nothing to switch to.
                if names.len() < 2 {
                    return (target, What::MidiOnly);
                }
                let before = song.sound_at(
                    at,
                    MeasureIndex::new(target.0),
                    f32::from(target.1) / 1000.0,
                );
                let sound = before.saturating_add(1) % names.len().max(1);
                (target, What::Sound(sound))
            })
        };
        let title = match song.track(at).map(|view| view.name().trim().to_owned()) {
            Some(name) if !name.is_empty() => format!("Sound automation – {name}"),
            _ => "Sound automation".to_owned(),
        };
        let title = title.as_str();
        if window.pos.is_none() {
            window.pos = Some(style::centered_window_pos(ctx, DIALOG_SIZE));
        }
        let pos = window
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, DIALOG_SIZE));
        // Asked before the fields are drawn: Escape in one of them only leaves that field.
        // Escape closes the messages first, then the window.
        let escape = |input: &mut egui::InputState| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        };
        if window.messages.is_some() && !egui::Popup::is_any_open(ctx) && ctx.input_mut(escape) {
            window.messages = None;
        }
        let mut close = style::escape_closes(ctx, egui::Id::unique(WINDOW_ID));
        let mut commands: Vec<Command> = Vec::new();
        let mut go_to: Option<usize> = None;
        let mut messages: Option<(Switch, MessagesAction)> = None;
        egui::Window::new(title)
            .id(egui::Id::unique(WINDOW_ID))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH);
                        ui.label(
                            RichText::new(
                                "Switch this track to another of its sounds during the \
                                 song: a clean verse and a distorted chorus, say. Each change \
                                 plays from its bar and beat until the next one. MIDI \
                                 messages switch your own amp or pedalboard along with it.",
                            )
                            .weak(),
                        );
                        ui.add_space(8.0);
                        let tokens = style::tokens(ui);
                        let row_height = table::row_height(ui);
                        header(ui, row_height, tokens);
                        table::surface(ui, "sound_automation", VISIBLE_ROWS, |ui| {
                            let opening = switches.iter().filter(|one| one.opening).count();
                            for (row, switch) in switches.iter().enumerate() {
                                let action = switch_row(
                                    ui,
                                    at,
                                    // The song's start has no number.
                                    row.saturating_add(1).saturating_sub(opening),
                                    switch,
                                    &names,
                                    measures,
                                    device.as_deref(),
                                    &mut window.editing,
                                    &mut window.messages,
                                    &mut commands,
                                    &mut go_to,
                                );
                                if let Some(action) = action {
                                    messages = Some((switch.clone(), action));
                                }
                            }
                            if add_row(
                                ui,
                                &names,
                                new_switch.map(|((bar, place), _)| {
                                    (bar, beat_text(f32::from(place) / 1000.0, beats_in(bar)))
                                }),
                                tokens,
                            ) && let Some((place, what)) = new_switch
                            {
                                let new = Switch {
                                    measure: place.0,
                                    place: place.1,
                                    what,
                                    messages: Vec::new(),
                                    beats: 0.0,
                                    opening: false,
                                    beside_midi: false,
                                };
                                commands.push(new.put(at, place, what));
                            }
                        });
                    });
            });
        self.apply_commands(commands);
        match messages {
            Some((switch, MessagesAction::Set(list))) => match switch.what {
                What::Sound(sound) => self.set_sound_messages(track, sound, list),
                What::MidiOnly => {
                    self.set_point_messages(track, (switch.measure, switch.place), list);
                }
            },
            Some((_, MessagesAction::Send(list))) => self.send_messages(&list),
            Some((_, MessagesAction::Settings)) => self.open_midi_settings(),
            None => {}
        }
        if let Some(measure) = go_to {
            self.move_cursor_to(track, measure);
        }
        if close {
            return;
        }
        self.sound_automation = Some(window);
    }
}

/// Written position within this bar, independent of repeats and playback feel.
fn beat_place(song: &Song, at: BeatPosition) -> Option<u16> {
    let length = song
        .staff(at.track, at.staff)?
        .measure(at.measure)?
        .time_signature()
        .ok()?
        .measure_length();
    let onset = song.beat_onset(at).ok()??;
    if onset >= length {
        return None;
    }
    let fraction = (onset.numerator() as f64 * length.denominator() as f64)
        / (onset.denominator() as f64 * length.numerator() as f64);
    Some(place_of(fraction as f32))
}

/// Where the beat at `at` is in its bar (a fraction), 0 for a place past its beats.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn beat_share(song: &Song, at: BeatPosition) -> f32 {
    beat_place(song, at).map_or(0.0, |place| f32::from(place) / 1000.0)
}

fn sound_names(song: &Song, at: TrackIndex) -> Vec<String> {
    song.sound_entries(at)
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let number = index.saturating_add(1);
            if entry.name.trim().is_empty() {
                format!("{number}. Sound {number}")
            } else {
                format!("{number}. {}", entry.name)
            }
        })
        .collect()
}

/// Choose the sound directly at the beat where the score menu opened.
pub(super) fn point_menu(
    ui: &mut egui::Ui,
    song: &Song,
    at: BeatPosition,
    keymap: &gscore_edit::Keymap,
    choices: &mut Vec<MenuChoice>,
) {
    let Some(position) = beat_place(song, at) else {
        ui.add_enabled(false, egui::Button::new("Add automation point"))
            .on_disabled_hover_text("Choose a beat within the bar");
        return;
    };
    let track = at.track;
    let measure = at.measure;
    let switches = song.sound_switches(track, measure).into_iter();
    let points = song.midi_points(track, measure).iter();
    let mut places = switches
        .map(|switch| switch.position)
        .chain(points.map(|point| point.position));
    if places.any(|place| place_of(place) == position) {
        let key = super::toolbar::menu_shortcut(keymap, gscore_edit::ActionId::SoundAutomation);
        if ui
            .add(egui::Button::new("Edit sound automation…").shortcut_text(key))
            .clicked()
        {
            choices.push(MenuChoice::EditAutomation(track));
            ui.close();
        }
    } else {
        super::paged_menu::submenu(ui, "Add automation point", |ui| {
            for (index, label) in sound_names(song, track).into_iter().enumerate() {
                if ui.button(label).clicked() {
                    choices.push(MenuChoice::SoundSwitch {
                        track,
                        measure,
                        position,
                        sound: index.saturating_add(1),
                    });
                    ui.close();
                }
            }
            if ui
                .button(MIDI_ONLY)
                .on_hover_text("Send your MIDI device something here; the sound stays")
                .clicked()
            {
                choices.push(MenuChoice::MidiPoint {
                    track,
                    measure,
                    position,
                });
                ui.close();
            }
        });
    }
}

/// A place in a bar (a fraction) in thousandths.
fn place_of(position: f32) -> u16 {
    (f64::from(position.clamp(0.0, 1.0)) * 1000.0)
        .round()
        .clamp(0.0, 1000.0) as u16
}

/// The cells of a row (or the header) in `rect`: number, bar, beat, sound, MIDI
/// messages and trash can.
fn columns(rect: Rect) -> [Rect; 6] {
    let inner = rect.shrink2(vec2(7.0, 0.0));
    let sound = (inner.width() - NUMBER - BAR - BEAT - MIDI - TRASH).max(40.0);
    let mut left = inner.left();
    [NUMBER, BAR, BEAT, sound, MIDI, TRASH].map(|width| {
        let cell = Rect::from_min_max(
            pos2(left, inner.top()),
            pos2((left + width).min(inner.right()), inner.bottom()),
        );
        left += width;
        cell
    })
}

/// The columns' names above the table, in the weak color.
fn header(ui: &mut egui::Ui, row_height: f32, tokens: &style::Tokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::hover());
    // The surface's margin, so the names stand over their columns.
    let [number, bar, beat, sound, midi, _] = columns(rect.shrink2(vec2(2.0, 0.0)));
    for (cell, title) in [
        (number, "#"),
        (bar, "Bar"),
        (beat, "Beat"),
        (sound, "Sound"),
        (midi, "MIDI messages"),
    ] {
        ui.painter().text(
            pos2(cell.left(), cell.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.5),
            tokens.text_weak,
        );
    }
}

/// One change: its number, its bar and beat (a click types a new one), its sound (a
/// drop-down) and a trash can.
#[allow(clippy::too_many_arguments)]
fn switch_row(
    ui: &mut egui::Ui,
    track: TrackIndex,
    number: usize,
    switch: &Switch,
    names: &[String],
    measures: usize,
    device: Option<&str>,
    editing: &mut Option<Editing>,
    open: &mut Option<(usize, bool)>,
    commands: &mut Vec<Command>,
    go_to: &mut Option<usize>,
) -> Option<MessagesAction> {
    let tokens = style::tokens(ui);
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), table::row_height(ui)),
        Sense::hover(),
    );
    if response.contains_pointer() {
        ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
    }
    let [
        number_cell,
        bar_cell,
        beat_cell,
        sound_cell,
        midi_cell,
        trash_cell,
    ] = columns(rect);
    let row = (number, switch.opening);
    let text = |ui: &egui::Ui, cell: Rect, content: &str, color| {
        ui.painter().with_clip_rect(cell).text(
            pos2(cell.left(), cell.center().y),
            Align2::LEFT_CENTER,
            content,
            FontId::proportional(12.0),
            color,
        );
    };
    let bar_text = switch.measure.saturating_add(1).to_string();
    let beat_text = beat_text(f32::from(switch.place) / 1000.0, switch.beats);
    if switch.opening {
        // What the track starts with cannot be moved or deleted.
        text(ui, bar_cell, &bar_text, tokens.text_weak);
        text(ui, beat_cell, &beat_text, tokens.text_weak);
        let name = names.first().map_or("", String::as_str);
        text(ui, sound_cell, name, tokens.text);
    } else {
        // The number takes the score to the change's bar.
        let jump = ui.interact(
            number_cell,
            ui.scope_id().with(("sound_switch_number", row)),
            Sense::click(),
        );
        ui.ctx().accesskit_node_builder(jump.id, |node| {
            node.set_role(egui::Role::Button);
            node.set_label(format!("Go to change {number}"));
        });
        let number_color = if jump.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            tokens.text
        } else {
            tokens.text_weak
        };
        if jump
            .on_hover_text(format!(
                "Show bar {} in the score",
                switch.measure.saturating_add(1)
            ))
            .clicked()
        {
            *go_to = Some(switch.measure);
        }
        text(ui, number_cell, &number.to_string(), number_color);
        for (cell, field, shown) in [
            (bar_cell, Field::Bar, &bar_text),
            (beat_cell, Field::Beat, &beat_text),
        ] {
            let typing = editing.as_mut().filter(|edit| {
                (edit.measure, edit.place) == (switch.measure, switch.place)
                    && edit.midi_only == switch.midi_only()
                    && edit.field == field
            });
            if let Some(edit) = typing {
                let field_rect = cell.shrink2(vec2(0.0, 2.0)).with_max_x(cell.right() - 8.0);
                let input = ui.put(field_rect, egui::TextEdit::singleline(&mut edit.text));
                ui.ctx().accesskit_node_builder(input.id, |node| {
                    node.set_label(match field {
                        Field::Bar => format!("Bar of change {number}"),
                        Field::Beat => format!("Beat of change {number}"),
                    });
                });
                if input.lost_focus() {
                    if !ui.input(|input| input.key_pressed(egui::Key::Escape))
                        && let Some((measure, place)) = moved_to(edit, switch, measures)
                        && (measure, place) != (switch.measure, switch.place)
                    {
                        commands.push(switch.remove(track));
                        commands.push(switch.put(track, (measure, place), switch.what));
                    }
                    *editing = None;
                } else if !input.has_focus() {
                    input.request_focus();
                }
                continue;
            }
            let id = ui
                .scope_id()
                .with(("sound_change_cell", row, field == Field::Bar));
            let click = ui
                .interact(cell, id, Sense::click())
                .on_hover_text(match field {
                    Field::Bar => "Click to type the bar this change is in",
                    Field::Beat => {
                        "Click to type the beat it starts on (2.5: halfway through beat 2)"
                    }
                });
            ui.ctx().accesskit_node_builder(click.id, |node| {
                node.set_role(egui::Role::Button);
                node.set_label(match field {
                    Field::Bar => format!("Bar of change {number}: {shown}"),
                    Field::Beat => format!("Beat of change {number}: {shown}"),
                });
            });
            let color = if click.hovered() {
                tokens.accent
            } else {
                tokens.text
            };
            text(ui, cell, shown, color);
            if click.clicked() {
                *editing = Some(Editing {
                    measure: switch.measure,
                    place: switch.place,
                    midi_only: switch.midi_only(),
                    field,
                    text: shown.clone(),
                });
            }
        }
        // The sound: its name and a small arrow; a click lists the track's sounds.
        let id = ui.scope_id().with(("sound_change_sound", row));
        let click = ui
            .interact(sound_cell, id, Sense::click())
            .on_hover_text("Choose the sound this change switches to");
        ui.ctx().accesskit_node_builder(click.id, |node| {
            node.set_role(egui::Role::ComboBox);
            node.set_label(format!("Sound of change {number}"));
        });
        let name = match switch.what {
            What::Sound(sound) => names.get(sound).map_or("", String::as_str),
            What::MidiOnly => MIDI_ONLY,
        };
        drop_down(ui, sound_cell, name, click.hovered(), tokens.text, tokens);
        egui::Popup::menu(&click).show(|ui| {
            ui.set_min_width(sound_cell.width());
            let sounds = names.iter().enumerate();
            let sounds = sounds.map(|(index, name)| (What::Sound(index), name.as_str()));
            for (what, name) in sounds.chain([(What::MidiOnly, MIDI_ONLY)]) {
                let choice = ui.selectable_label(what == switch.what, name);
                let choice = match what {
                    What::Sound(_) => choice,
                    What::MidiOnly => {
                        choice.on_hover_text("The sound stays; only your MIDI device is switched")
                    }
                };
                if choice.clicked() {
                    if what != switch.what {
                        let place = (switch.measure, switch.place);
                        commands.push(switch.remove(track));
                        if what != What::MidiOnly || !switch.beside_midi {
                            commands.push(switch.put(track, place, what));
                        }
                    }
                    ui.close();
                }
            }
        });
    }
    let action = messages_cell(ui, midi_cell, row, switch, device, open, tokens);
    if !switch.opening {
        let trash = ui.put(
            Rect::from_center_size(trash_cell.center(), icons::BUTTON),
            |ui: &mut egui::Ui| {
                icons::button(
                    ui,
                    Icon::Delete,
                    &format!("Delete change {number}"),
                    "Delete this change",
                )
            },
        );
        if trash.clicked() {
            commands.push(switch.remove(track));
        }
    }
    let line = rect.bottom() - 0.5;
    ui.painter().line_segment(
        [
            pos2(rect.left() + 7.0, line),
            pos2(rect.right() - 7.0, line),
        ],
        Stroke::new(1.0, tokens.line.gamma_multiply(0.55)),
    );
    action
}

/// A cell that opens a list: `shown` and a small arrow.
fn drop_down(
    ui: &egui::Ui,
    cell: Rect,
    shown: &str,
    hovered: bool,
    color: egui::Color32,
    tokens: &style::Tokens,
) {
    let arrow_x = cell.right() - 10.0;
    let text = cell.with_max_x(arrow_x - 6.0);
    let color = if hovered { tokens.accent } else { color };
    let font = FontId::proportional(12.0);
    let at = pos2(text.left(), text.center().y);
    let painter = ui.painter().with_clip_rect(text);
    painter.text(at, Align2::LEFT_CENTER, shown, font, color);
    let c = pos2(arrow_x, cell.center().y);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-3.5, -1.5),
            c + vec2(3.5, -1.5),
            c + vec2(0.0, 2.5),
        ],
        tokens.text_weak,
        Stroke::NONE,
    ));
}

/// The messages of a change: a click opens their editor.
fn messages_cell(
    ui: &mut egui::Ui,
    cell: Rect,
    row: (usize, bool),
    switch: &Switch,
    device: Option<&str>,
    open: &mut Option<(usize, bool)>,
    tokens: &style::Tokens,
) -> Option<MessagesAction> {
    let id = ui.scope_id().with(("sound_change_midi", row));
    let click = ui
        .interact(cell, id, Sense::click())
        .on_hover_text("What your own MIDI device (an amp, a pedalboard) is sent here");
    ui.ctx().accesskit_node_builder(click.id, |node| {
        node.set_role(egui::Role::ComboBox);
        node.set_label(match row {
            (_, true) => "MIDI messages at the start".to_owned(),
            (number, false) => format!("MIDI messages of change {number}"),
        });
    });
    let (shown, color) = if switch.messages.is_empty() {
        ("None".to_owned(), tokens.text_weak)
    } else {
        (MidiMessage::list_text(&switch.messages), tokens.text)
    };
    drop_down(ui, cell, &shown, click.hovered(), color, tokens);
    let note = match switch.what {
        What::Sound(_) => "Sent whenever the song changes to this sound.",
        What::MidiOnly => "Sent here. The sound stays as it is.",
    };
    let mut shown = *open == Some(row);
    if click.clicked() {
        shown = !shown;
    }
    // egui keeps one popup open of itself; the lists in the editor are that one. A click in a
    // list is outside the editor, but meant for it.
    let close = if egui::Popup::is_any_open(ui.ctx()) {
        egui::PopupCloseBehavior::IgnoreClicks
    } else {
        egui::PopupCloseBehavior::CloseOnClickOutside
    };
    let popup = egui::Popup::menu(&click)
        // Its fields look like fields, not like a menu's entries.
        .style(egui::style::StyleModifier::default())
        .open_bool(&mut shown)
        .close_behavior(close)
        .show(|ui| midi_messages::editor(ui, &switch.messages, device, note));
    if shown {
        *open = Some(row);
    } else if *open == Some(row) {
        *open = None;
    }
    popup.and_then(|popup| popup.inner)
}

/// Where a change moves to after its bar or beat was typed: `None` for a bar outside the
/// song or a beat outside the bar.
fn moved_to(edit: &Editing, switch: &Switch, measures: usize) -> Option<(usize, u16)> {
    match edit.field {
        Field::Bar => {
            let bar: usize = edit.text.trim().parse().ok()?;
            (1..=measures)
                .contains(&bar)
                .then(|| (bar.saturating_sub(1), switch.place))
        }
        Field::Beat => {
            let beat: f32 = edit.text.trim().replace(',', ".").parse().ok()?;
            Some((switch.measure, place_of_beat(beat, switch.beats)?))
        }
    }
}

/// The last row adds a change at the proposed position. A track with one sound has nothing to
/// switch to: its change only sends MIDI messages. Returns whether it was clicked.
fn add_row(
    ui: &mut egui::Ui,
    names: &[String],
    target: Option<(usize, String)>,
    tokens: &style::Tokens,
) -> bool {
    let enabled = target.is_some();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), table::row_height(ui)), sense);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::Button);
        node.set_label("Add a sound change");
    });
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 3.0, tokens.control_hover);
    }
    let single = names.len() < 2;
    let (label, color) = if enabled && single {
        ("+ Add a MIDI change", tokens.accent)
    } else if enabled {
        ("+ Add a sound change", tokens.accent)
    } else {
        ("No free position from here", tokens.text_weak)
    };
    ui.painter().text(
        pos2(rect.left() + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        color,
    );
    if let Some((bar, beat)) = target {
        let place = format!("bar {}, beat {beat}", bar.saturating_add(1));
        let tip = if single {
            format!(
                "Send your MIDI device something at {place}. To switch sounds, add a second \
                 one in the track panel's Sounds section"
            )
        } else {
            format!("Add a change at {place}")
        };
        return response.on_hover_text(tip).clicked();
    }
    false
}

/// A place in a bar (a fraction) as its beat, 1-based, with up to two decimals ("2",
/// "2.5"), for a bar of `beats` beats.
fn beat_text(position: f32, beats: f32) -> String {
    let beat = position.clamp(0.0, 1.0) * beats + 1.0;
    let text = format!("{beat:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A 1-based beat of a bar of `beats` beats as a place in it, in thousandths; `None` for a
/// beat outside the bar.
fn place_of_beat(beat: f32, beats: f32) -> Option<u16> {
    if !beat.is_finite() || beat < 1.0 || beat >= beats + 1.0 {
        return None;
    }
    let place = ((beat - 1.0) / beats * 1000.0).round().clamp(0.0, 1000.0);
    Some(place as u16)
}

/// The commands that add `name` as a copy of the current sound, as one undo step.
pub(super) fn add_sound_commands(tab: &super::tab::Tab, track: usize, name: &str) -> Vec<Command> {
    let song = tab.document.song();
    let program = song
        .sound_entries(TrackIndex::new(track))
        .get(tab.selected_sound(track))
        .and_then(|entry| entry.program);
    let mut all = tab.track_sounds(track);
    let current = all.sound(tab.selected_sound(track)).unwrap_or_default();
    let mut new = crate::app::song_state::SoundSettings::of(&current);
    // The device's preset is the copied sound's.
    new.midi.clear();
    all.sounds.push(new);
    vec![
        Command::AddTrackSound {
            track: TrackIndex::new(track),
            name: name.trim().to_owned(),
            program,
            path: None,
        },
        Command::SetTrackSound {
            track: TrackIndex::new(track),
            state: all.json(),
        },
    ]
}

/// Where sound `old` is after sound `from` moved to place `to`.
fn moved_sound(old: usize, from: usize, to: usize) -> usize {
    if old == from {
        to
    } else if from < to && old > from && old <= to {
        old.saturating_sub(1)
    } else if to < from && old >= to && old < from {
        old.saturating_add(1)
    } else {
        old
    }
}

impl super::tab::Tab {
    /// Keeps the selected, pinned and shown sounds of a track on the same sounds after
    /// `command` ran, which may have deleted or moved some.
    pub(super) fn follow_sound_list(&mut self, command: &Command) {
        let (track, place): (usize, Box<dyn Fn(usize) -> Option<usize>>) = match *command {
            Command::Batch { ref commands } => {
                for command in commands {
                    self.follow_sound_list(command);
                }
                return;
            }
            Command::DeleteTrackSound { track, sound } => {
                let gone = sound.saturating_sub(1);
                let place = move |old: usize| match old.cmp(&gone) {
                    std::cmp::Ordering::Less => Some(old),
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some(old.saturating_sub(1)),
                };
                (track.get(), Box::new(place))
            }
            Command::MoveTrackSound { track, sound, to } => {
                let (from, to) = (sound.saturating_sub(1), to.saturating_sub(1));
                (
                    track.get(),
                    Box::new(move |old| Some(moved_sound(old, from, to))),
                )
            }
            _ => return,
        };
        // With the selected sound gone, the one in its place is selected.
        if let Some(selected) = self.sound_selection.get_mut(&track) {
            *selected = place(*selected).unwrap_or(*selected);
        }
        if let Some(pin) = self.sound_pins.remove(&track).and_then(&place) {
            let _ = self.sound_pins.insert(track, pin);
        }
        self.track_panel.follow_sound_list(track, &place);
    }
}

#[cfg(test)]
mod tests {
    use super::{beat_text, place_of_beat};

    #[test]
    fn a_beat_and_its_place_in_the_bar_turn_into_each_other() {
        assert_eq!(beat_text(0.0, 4.0), "1");
        assert_eq!(beat_text(0.25, 4.0), "2");
        assert_eq!(beat_text(0.375, 4.0), "2.5");
        assert_eq!(place_of_beat(2.0, 4.0), Some(250));
        assert_eq!(place_of_beat(2.5, 4.0), Some(375));
        assert_eq!(place_of_beat(1.0, 3.0), Some(0));
        // Outside the bar.
        assert_eq!(place_of_beat(0.5, 4.0), None);
        assert_eq!(place_of_beat(5.0, 4.0), None);
    }
}
