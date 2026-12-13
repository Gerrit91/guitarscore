//! The Sound automation window (key A): a track's sounds and the places in the song where
//! it switches between them, as Guitar Pro's Sound automation.
//!
//! Two lists: the sounds (add one, rename it, delete it, choose the one the Sound section
//! edits) and the switches (bar, place and sound, with Delete). Switching between sounds is
//! shown in the score above the staff.

use egui::{Margin, RichText, vec2};
use gscore_edit::Command;
use gscore_model::TrackIndex;

use super::GuitarScoreApp;
use super::style;

/// Width of the window's content.
const WIDTH: f32 = 520.0;
/// Height of the scrolling content.
const HEIGHT: f32 = 360.0;
/// The window's size (its frame adds room around the content).
const DIALOG_SIZE: egui::Vec2 = vec2(WIDTH + 32.0, HEIGHT + 140.0);
/// The window's [`egui::Id`].
const WINDOW_ID: &str = "gscore_sound_automation";

/// The open Sound automation window.
#[derive(Debug)]
pub(super) struct SoundAutomationWindow {
    /// The track it edits.
    pub(super) track: usize,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The sound the sound list marks and the track panel edits.
    pub(super) selected: usize,
    /// The name being typed for a rename or a new sound.
    name: String,
    /// The bar a switch is added at, 1-based.
    bar: String,
    /// The place in the bar, in thousandths.
    position: String,
    /// The sound a new switch uses, 1-based.
    sound: usize,
}

impl SoundAutomationWindow {
    fn new(track: usize) -> Self {
        SoundAutomationWindow {
            track,
            pos: None,
            selected: 0,
            name: String::new(),
            bar: "1".to_owned(),
            position: "0".to_owned(),
            sound: 1,
        }
    }
}

impl GuitarScoreApp {
    /// Opens the Sound automation window on `track`.
    pub(super) fn open_sound_automation(&mut self, track: usize) {
        let selected = self
            .tabs
            .get(self.active)
            .map_or(0, |tab| tab.selected_sound(track));
        match &mut self.sound_automation {
            Some(window) => {
                window.track = track;
                window.selected = selected;
            }
            None => {
                let mut window = SoundAutomationWindow::new(track);
                window.selected = selected;
                self.sound_automation = Some(window);
            }
        }
    }

    /// Adds a further sound, a copy of the selected one, named "Sound N".
    pub(super) fn add_track_sound(&mut self, track: usize) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let count = tab.track_sounds(track).sound_count();
        let name = format!("Sound {}", count.saturating_add(1));
        let commands = add_sound_commands(tab, track, &name);
        self.apply_commands(commands);
        let selected = count;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.set_selected_sound(track, selected);
        }
        if let Some(window) = &mut self.sound_automation {
            window.track = track;
            window.selected = selected;
        }
    }

    /// The bar and place (in thousandths) of the cursor, when it is in `track`.
    fn cursor_switch(&self, track: usize) -> Option<(usize, u16)> {
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor().cursor().position();
        if cursor.track.get() != track {
            return None;
        }
        let song = tab.document.song();
        let tick = gscore_play::Timeline::new(song).ok().and_then(|timeline| {
            let at = timeline.tick_of(song, cursor)?;
            let (start, end) =
                timeline.measure_range(cursor.measure.get(), cursor.measure.get())?;
            let length = end.saturating_sub(start);
            if length == 0 {
                return Some(0);
            }
            Some(
                u16::try_from(
                    u128::from(at.saturating_sub(start))
                        .saturating_mul(1000)
                        .checked_div(u128::from(length))
                        .unwrap_or(0),
                )
                .unwrap_or(1000),
            )
        });
        Some((cursor.measure.get(), tick.unwrap_or(0).min(1000)))
    }

    /// Draws the window, if it is open.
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
        let entries = song.sound_entries(TrackIndex::new(track));
        let count = entries.len().max(1);
        // The names, by sound index, as the window shows them.
        let names: Vec<String> = (0..count)
            .map(|index| {
                entries.get(index).map_or_else(String::new, |entry| {
                    if entry.name.trim().is_empty() {
                        format!("Sound {}", index.saturating_add(1))
                    } else {
                        entry.name.clone()
                    }
                })
            })
            .collect();
        window.sound = window.sound.clamp(1, count);
        window.selected = window.selected.min(count.saturating_sub(1));
        let switches: Vec<(usize, f32, usize)> = (0..song.measure_count())
            .flat_map(|measure| {
                song.sound_switches(
                    TrackIndex::new(track),
                    gscore_model::MeasureIndex::new(measure),
                )
                .into_iter()
                .map(move |switch| (measure, switch.position, switch.sound))
            })
            .collect();
        let track_name = song
            .track(TrackIndex::new(track))
            .map_or("", |view| view.name())
            .to_owned();
        let title = "Sound automation";
        if window.pos.is_none() {
            window.pos = Some(style::centered_window_pos(ctx, DIALOG_SIZE));
        }
        let pos = window
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, DIALOG_SIZE));
        let mut close = false;
        let mut commands: Vec<Command> = Vec::new();
        let mut chosen: Option<usize> = None;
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
                        ui.label(RichText::new(format!("Track: {track_name}")).strong());
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .max_height(HEIGHT)
                            .show(ui, |ui| {
                                ui.label(RichText::new("Sounds").strong());
                                for (index, entry) in entries.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let label = match entry.program {
                                            Some(program) if !entry.name.trim().is_empty() => {
                                                format!(
                                                    "{}  ({})",
                                                    names.get(index).cloned().unwrap_or_default(),
                                                    gscore_model::program_name(program)
                                                )
                                            }
                                            Some(program) => {
                                                gscore_model::program_name(program).to_owned()
                                            }
                                            None => names.get(index).cloned().unwrap_or_default(),
                                        };
                                        if ui
                                            .selectable_label(window.selected == index, label)
                                            .clicked()
                                        {
                                            window.selected = index;
                                            chosen = Some(index);
                                        }
                                        if index > 0 && ui.small_button("Delete").clicked() {
                                            commands
                                                .extend(delete_sound_commands(tab, track, index));
                                        }
                                    });
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Name");
                                    let name = ui.add(
                                        egui::TextEdit::singleline(&mut window.name)
                                            .desired_width(180.0)
                                            .hint_text("sound name"),
                                    );
                                    ui.ctx().accesskit_node_builder(name.id, |node| {
                                        node.set_label("Sound name");
                                    });
                                    if ui.button("Add").clicked() && !window.name.trim().is_empty()
                                    {
                                        commands.extend(add_sound_commands(
                                            tab,
                                            track,
                                            &window.name,
                                        ));
                                        window.name.clear();
                                    }
                                    if ui.button("Rename").clicked()
                                        && !window.name.trim().is_empty()
                                    {
                                        commands.push(Command::RenameTrackSound {
                                            track: TrackIndex::new(track),
                                            sound: window.selected.saturating_add(1),
                                            name: window.name.clone(),
                                        });
                                        window.name.clear();
                                    }
                                });
                                ui.separator();
                                ui.label(RichText::new("Switches").strong());
                                if switches.is_empty() {
                                    ui.label(RichText::new("This track keeps one sound.").weak());
                                }
                                for &(measure, position, sound) in &switches {
                                    ui.horizontal(|ui| {
                                        let name = names.get(sound).cloned().unwrap_or_else(|| {
                                            format!("Sound {}", sound.saturating_add(1))
                                        });
                                        ui.label(format!(
                                            "Bar {}, place {}, {name}",
                                            measure.saturating_add(1),
                                            (position * 1000.0).round()
                                        ));
                                        if ui.small_button("Delete").clicked() {
                                            commands.push(Command::RemoveSoundSwitch {
                                                track: TrackIndex::new(track),
                                                measure: gscore_model::MeasureIndex::new(measure),
                                                position: (f64::from(position.clamp(0.0, 1.0))
                                                    * 1000.0)
                                                    .round()
                                                    .clamp(0.0, 1000.0)
                                                    as u16,
                                            });
                                        }
                                    });
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Bar");
                                    let bar = ui.add(
                                        egui::TextEdit::singleline(&mut window.bar)
                                            .desired_width(42.0),
                                    );
                                    ui.ctx().accesskit_node_builder(bar.id, |node| {
                                        node.set_label("Bar");
                                    });
                                    ui.label("Place");
                                    let place = ui.add(
                                        egui::TextEdit::singleline(&mut window.position)
                                            .desired_width(52.0),
                                    );
                                    ui.ctx().accesskit_node_builder(place.id, |node| {
                                        node.set_label("Place in the bar");
                                    });
                                    let combo =
                                        egui::ComboBox::from_id_salt("sound_automation_sound")
                                            .selected_text(
                                                names
                                                    .get(window.sound.saturating_sub(1))
                                                    .cloned()
                                                    .unwrap_or_default(),
                                            )
                                            .show_ui(ui, |ui| {
                                                for (index, name) in names.iter().enumerate() {
                                                    ui.selectable_value(
                                                        &mut window.sound,
                                                        index.saturating_add(1),
                                                        name,
                                                    );
                                                }
                                            });
                                    ui.ctx().accesskit_node_builder(combo.response.id, |node| {
                                        node.set_label("Sound to switch to");
                                        node.set_role(egui::Role::ComboBox);
                                    });
                                    let add = ui.button("Add switch").clicked();
                                    if ui.button("At the cursor").clicked()
                                        && let Some((measure, position)) = self.cursor_switch(track)
                                    {
                                        window.bar = measure.saturating_add(1).to_string();
                                        window.position = position.to_string();
                                    }
                                    if add {
                                        let bar: usize = window.bar.trim().parse().unwrap_or(0);
                                        let position: u16 =
                                            window.position.trim().parse().unwrap_or(0);
                                        if bar >= 1
                                            && bar <= song.measure_count()
                                            && position <= 1000
                                        {
                                            let sound = window.sound.saturating_sub(1);
                                            let value = entries
                                                .get(sound)
                                                .map(|entry| entry.path.clone())
                                                .filter(|path| !path.is_empty());
                                            commands.push(Command::SetSoundSwitch {
                                                track: TrackIndex::new(track),
                                                measure: gscore_model::MeasureIndex::new(
                                                    bar.saturating_sub(1),
                                                ),
                                                position,
                                                sound: window.sound,
                                                value,
                                            });
                                        }
                                    }
                                });
                            });
                    });
            });
        self.apply_commands(commands);
        if close {
            return;
        }
        let selected = chosen.unwrap_or(window.selected);
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let count = tab.track_sounds(track).sound_count();
            tab.set_selected_sound(track, selected.min(count.saturating_sub(1)));
        }
        self.sound_automation = Some(window);
    }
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
    all.sounds
        .push(crate::app::song_state::SoundSettings::of(&current));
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

/// The commands that delete sound `index` and its settings, as one undo step.
fn delete_sound_commands(tab: &super::tab::Tab, track: usize, index: usize) -> Vec<Command> {
    if index == 0 {
        return Vec::new();
    }
    let mut all = tab.track_sounds(track);
    let at = index.saturating_sub(1);
    if at < all.sounds.len() {
        let _ = all.sounds.remove(at);
    }
    vec![
        Command::DeleteTrackSound {
            track: TrackIndex::new(track),
            sound: index.saturating_add(1),
        },
        Command::SetTrackSound {
            track: TrackIndex::new(track),
            state: all.json(),
        },
    ]
}
