//! The import window. A MIDI file does not say which instrument, how many strings or which
//! tuning was used, so opening one shows the tracks found with a proposal for each, and how
//! well the notes fit it. The user changes what is wrong, then imports. A MusicXML score with
//! parts that have no tablature is asked about in the same window: only those parts can be
//! changed.

use std::path::{Path, PathBuf};

use egui::{Margin, RichText, vec2};
use gscore_io::{
    FileFormat, MAX_MIDI_STRINGS, MidiChoices, MidiFit, MidiGrid, MidiInstrument, MidiTrackChoice,
};
use gscore_model::{COMMON_TUNINGS, Pitch};

use super::GuitarScoreApp;
use super::style;
use super::track_panel::tuning_note_name as note_name;
use crate::settings::SavedTuning;
use crate::tasks::MidiRead;

/// The window's size at first; it opens centered and fits its tracks.
const SIZE: egui::Vec2 = vec2(1090.0, 360.0);
const INSTRUMENTS: [(MidiInstrument, &str); 4] = [
    (MidiInstrument::Guitar, "Guitar"),
    (MidiInstrument::Bass, "Bass"),
    (MidiInstrument::Drums, "Drums"),
    (MidiInstrument::Notation, "Notation only"),
];
/// Parts of the neck a track can be played in.
const FRETS: [(u8, u8); 6] = [(0, 4), (3, 7), (5, 9), (7, 11), (9, 13), (12, 16)];
const GRIDS: [(MidiGrid, &str, &str); 3] = [
    (
        MidiGrid::Automatic,
        "Automatic",
        "Sixteenths, triplets or finer, whatever the notes of each beat fit",
    ),
    (
        MidiGrid::Sixteenths,
        "Sixteenths only",
        "Every note goes to the nearest sixteenth",
    ),
    (
        MidiGrid::Triplets,
        "Sixteenths and triplets",
        "Triplets where the notes are nearer to them, nothing finer",
    ),
];

/// A MIDI or MusicXML file being asked about.
#[derive(Debug)]
pub(super) struct MidiImportWindow {
    path: PathBuf,
    read: Box<MidiRead>,
    choices: MidiChoices,
    /// How well each track fits its choice.
    fits: Vec<MidiFit>,
    /// The tunings each track can be given, worked out when its list first opens.
    tunings: Vec<Option<Vec<TuningRow>>>,
    /// The user's saved tunings, as they were when the window opened.
    own: Vec<SavedTuning>,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
}

/// A tuning in a track's list.
#[derive(Debug, Clone)]
struct TuningRow {
    pitches: Vec<u8>,
    /// The user's name for it, when it is one of their own saved tunings.
    name: Option<String>,
    fit: MidiFit,
}

impl TuningRow {
    /// What the list shows for this tuning.
    fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| tuning_text(&self.pitches))
    }
}

/// What the user did in the window.
enum Answer {
    Import,
    Cancel,
}

impl GuitarScoreApp {
    /// Asks how to import the MIDI or MusicXML file `path`: as last time, or as the import proposes.
    pub(super) fn ask_midi_import(&mut self, path: PathBuf, read: Box<MidiRead>) {
        let last = self.settings.midi_choices(&path);
        let choices = last.filter(|choices| read.import.takes(choices)).cloned();
        let choices = choices.unwrap_or_else(|| read.import.proposed().clone());
        let own = self.settings.tunings.clone();
        self.midi_imports
            .push_back(MidiImportWindow::new(path, read, choices, own));
    }

    /// The import window of the first file waiting for one.
    pub(super) fn show_midi_import(&mut self, ctx: &egui::Context) {
        let Some(window) = self.midi_imports.front_mut() else {
            return;
        };
        let Some(answer) = window.show(ctx) else {
            return;
        };
        ctx.request_repaint();
        let Some(window) = self.midi_imports.pop_front() else {
            return;
        };
        if matches!(answer, Answer::Cancel) {
            return;
        }
        let MidiImportWindow {
            path,
            read,
            choices,
            ..
        } = window;
        self.settings
            .remember_midi_choices(path.clone(), choices.clone());
        self.save_settings();
        let options = self.settings.recovery_options();
        let recovery = self.recovery_dir.clone();
        if let Err(error) = self
            .tasks
            .open_midi(path, *read, choices, recovery, options, ctx)
        {
            self.notice = Some(error);
        }
    }
}

impl MidiImportWindow {
    fn new(
        path: PathBuf,
        read: Box<MidiRead>,
        choices: MidiChoices,
        own: Vec<SavedTuning>,
    ) -> Self {
        let mut window = MidiImportWindow {
            path,
            fits: Vec::new(),
            tunings: vec![None; choices.tracks.len()],
            own,
            read,
            choices,
            pos: None,
        };
        window.fit_all();
        window
    }

    /// The file asked about.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    fn fit_all(&mut self) {
        self.fits = vec![MidiFit::default(); self.choices.tracks.len()];
        for track in 0..self.fits.len() {
            self.fit(track);
        }
    }

    /// Works out how well `track` fits its choice.
    fn fit(&mut self, track: usize) {
        let Some(choice) = self.choices.tracks.get(track) else {
            return;
        };
        let choice = std::slice::from_ref(choice);
        let fits = self.read.import.fits(track, choice, self.choices.grid);
        if let (Some(own), Some(fit)) = (self.fits.get_mut(track), fits.first()) {
            *own = *fit;
        }
    }

    /// The tunings for `track` on its instrument: the proposed one, then the user's own
    /// that fit, then the common ones; those that fit first.
    fn tuning_rows(&self, track: usize) -> Vec<TuningRow> {
        let Some(choice) = self.choices.tracks.get(track) else {
            return Vec::new();
        };
        let bass = choice.instrument == MidiInstrument::Bass;
        let proposed = self.read.import.tuning_for(track, choice.instrument);
        let own_name = |pitches: &[u8]| {
            self.own
                .iter()
                .find(|saved| saved_fits(saved, bass) && saved.pitches.as_slice() == pitches)
                .map(|saved| saved.name.clone())
        };
        let mut tunings: Vec<(Vec<u8>, Option<String>)> = Vec::new();
        let name = own_name(&proposed);
        push_unique(&mut tunings, proposed, name);
        if !tunings.iter().any(|(known, _)| *known == choice.tuning) {
            let name = own_name(&choice.tuning);
            push_unique(&mut tunings, choice.tuning.clone(), name);
        }
        for saved in self.own.iter().filter(|saved| saved_fits(saved, bass)) {
            push_unique(
                &mut tunings,
                saved.pitches.clone(),
                Some(saved.name.clone()),
            );
        }
        for tuning in COMMON_TUNINGS.iter().filter(|own| own.is_bass() == bass) {
            let name = own_name(tuning.pitches);
            push_unique(&mut tunings, tuning.pitches.to_vec(), name);
        }
        let choices: Vec<MidiTrackChoice> = tunings
            .iter()
            .map(|(tuning, _)| MidiTrackChoice {
                tuning: tuning.clone(),
                ..choice.clone()
            })
            .collect();
        let fits = self.read.import.fits(track, &choices, self.choices.grid);
        let mut rows: Vec<TuningRow> = tunings
            .into_iter()
            .zip(fits)
            .map(|((pitches, name), fit)| TuningRow { pitches, name, fit })
            .collect();
        // Stable: the proposed one stays before others that fit as well, and the user's
        // own before the common ones.
        rows.sort_by_key(|row| row.fit);
        rows
    }

    /// Puts `track` on `instrument`, with the sound and tuning that go with it.
    fn set_instrument(&mut self, track: usize, instrument: MidiInstrument) {
        let tuning = self.read.import.tuning_for(track, instrument);
        let found = self.read.import.proposed().tracks.get(track);
        let program = found.map_or(0, |found| found.program_on(instrument));
        if let Some(choice) = self.choices.tracks.get_mut(track) {
            choice.instrument = instrument;
            choice.program = program;
            choice.tuning = tuning;
        }
        if let Some(tunings) = self.tunings.get_mut(track) {
            *tunings = None;
        }
        self.fit(track);
    }

    fn show(&mut self, ctx: &egui::Context) -> Option<Answer> {
        let mut answer = None;
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, SIZE));
        // Before the window's own lists and buttons take the key.
        let idle = !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.focused()).is_none();
        let (title, hint) = match self.read.import.format() {
            FileFormat::MusicXml => (
                "Import MusicXML",
                "Parts without tablature get an instrument and a tuning. \
                 The others stay as they are written.",
            ),
            _ => (
                "Import MIDI",
                "A MIDI file does not name its strings and tunings. \
                 Change what was guessed wrong.",
            ),
        };
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                // As wide as its table, which is known from the last frame.
                let width_id = ui.scope_id().with("table_width");
                let room = ctx.content_rect().size() - vec2(48.0, 230.0);
                let width = ui.data(|data| data.get_temp(width_id));
                ui.set_width(width.unwrap_or(SIZE.x).min(room.x) + 32.0);
                if style::window_title_bar(ui, title, &mut self.pos) {
                    answer = Some(Answer::Cancel);
                }
                let popup = egui::Popup::is_any_open(ctx);
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    let name = self.path.file_name().map(|name| name.to_string_lossy());
                    ui.label(RichText::new(name.unwrap_or_default()).strong());
                    ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
                    ui.add_space(8.0);
                    let table = egui::ScrollArea::both()
                        .max_height(room.y.max(80.0))
                        .show(ui, |ui| self.table(ui));
                    ui.data_mut(|data| data.insert_temp(width_id, table.content_size.x));
                    if !self.read.import.has_rhythm() {
                        ui.add_space(8.0);
                        self.rhythm(ui);
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        let any = self.choices.tracks.iter().any(|track| track.import);
                        let import = ui
                            .add_enabled(any, egui::Button::new("Import"))
                            .on_disabled_hover_text("Tick a track first");
                        let enter = idle && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if import.clicked() || (enter && any) {
                            answer = Some(Answer::Import);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(Answer::Cancel);
                        }
                    });
                });
                // Escape in an open list closes the list only.
                if escape && !popup {
                    answer = Some(Answer::Cancel);
                }
            });
        answer
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let grid = egui::Grid::new("midi_tracks").spacing(vec2(14.0, 6.0));
        grid.show(ui, |ui| {
            for title in [
                "Track",
                "Notes",
                "Range",
                "Instrument",
                "Sound",
                "Tuning",
                "Frets",
                "Fit",
            ] {
                ui.label(RichText::new(title).weak());
            }
            ui.end_row();
            for track in 0..self.choices.tracks.len() {
                self.row(ui, track);
                ui.end_row();
            }
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, track: usize) {
        let (Some(found), Some(choice)) = (
            self.read.import.tracks().get(track),
            self.choices.tracks.get_mut(track),
        ) else {
            return;
        };
        let (name, notes) = (found.name.clone(), found.notes);
        let range = format!("{}–{}", note_name(found.lowest), note_name(found.highest));
        ui.scope(|ui| {
            ui.set_max_width(190.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            style::check_box(ui, &mut choice.import, RichText::new(&name)).on_hover_text(&name);
        });
        let (import, instrument) = (choice.import, choice.instrument);
        ui.add_enabled(import, egui::Label::new(notes.to_string()));
        // A drum's note is no pitch.
        let drums = instrument == MidiInstrument::Drums;
        let range = if drums { "–" } else { &range };
        ui.add_enabled(import, egui::Label::new(range));
        if self.read.import.is_fixed(track) {
            self.written(ui, track);
            return;
        }
        ui.add_enabled_ui(import, |ui| self.instrument_list(ui, track, instrument));
        ui.add_enabled_ui(import, |ui| self.sound_list(ui, track));
        ui.add_enabled_ui(import, |ui| self.tuning_list(ui, track));
        ui.add_enabled_ui(import, |ui| self.fret_list(ui, track));
        let fit = self.fits.get(track).copied().unwrap_or_default();
        if import {
            let text = RichText::new(fit_text(fit));
            ui.label(if fit.is_whole() {
                text
            } else {
                text.color(ui.visuals().warn_fg_color)
            });
        } else {
            ui.label(RichText::new("not imported").weak());
        }
    }

    /// The rest of the row of a track that the file says everything about.
    fn written(&self, ui: &mut egui::Ui, track: usize) {
        let Some(choice) = self.choices.tracks.get(track) else {
            return;
        };
        let mut instruments = INSTRUMENTS.iter();
        let instrument = instruments.find(|(own, _)| *own == choice.instrument);
        let tuning = if choice.tuning.is_empty() {
            "–".to_owned()
        } else {
            tuning_text(&choice.tuning)
        };
        for text in [
            instrument.map_or("", |(_, name)| *name),
            sound_name(choice),
            &tuning,
            "–",
        ] {
            ui.add_enabled(choice.import, egui::Label::new(text));
        }
        ui.label(
            RichText::new(if choice.import {
                "as written"
            } else {
                "not imported"
            })
            .weak(),
        );
    }

    fn instrument_list(&mut self, ui: &mut egui::Ui, track: usize, current: MidiInstrument) {
        let shown = INSTRUMENTS.iter().find(|(own, _)| *own == current);
        let mut picked = None;
        let combo = egui::ComboBox::from_id_salt(("midi_instrument", track))
            .selected_text(shown.map_or("", |(_, name)| name))
            .width(110.0)
            .show_ui(ui, |ui| {
                for (instrument, name) in INSTRUMENTS {
                    if ui.selectable_label(instrument == current, name).clicked() {
                        picked = Some(instrument);
                    }
                }
            });
        name_list(ui, &combo.response, "Instrument", track);
        if let Some(instrument) = picked.filter(|picked| *picked != current) {
            self.set_instrument(track, instrument);
        }
    }

    fn sound_list(&mut self, ui: &mut egui::Ui, track: usize) {
        let Some(choice) = self.choices.tracks.get_mut(track) else {
            return;
        };
        let drums = choice.instrument == MidiInstrument::Drums;
        let combo = egui::ComboBox::from_id_salt(("midi_sound", track))
            .selected_text(sound_name(choice))
            .width(170.0)
            .truncate()
            .height(320.0)
            .show_ui(ui, |ui| {
                let mut group = None;
                for row in super::tone_picker::general_midi_rows(choice.program, drums) {
                    if row.group != group {
                        group = row.group;
                        if let Some(name) = group {
                            ui.label(RichText::new(name).weak().small());
                        }
                    }
                    let response = ui.selectable_label(row.selected, &row.label);
                    if response.on_hover_text(&row.hint).clicked()
                        && let Some(program) = super::tone_picker::choice_program(&row.choice)
                    {
                        choice.program = program;
                    }
                }
            });
        name_list(ui, &combo.response, "Sound", track);
    }

    fn tuning_list(&mut self, ui: &mut egui::Ui, track: usize) {
        let Some(current) = self.choices.tracks.get(track).map(|own| own.tuning.clone()) else {
            return;
        };
        if current.is_empty() {
            ui.label(RichText::new("–").weak());
            return;
        }
        let mut picked = None;
        let shown = self
            .own
            .iter()
            .find(|saved| saved.pitches.as_slice() == current.as_slice())
            .map_or_else(|| tuning_text(&current), |saved| saved.name.clone());
        let combo = egui::ComboBox::from_id_salt(("midi_tuning", track))
            .selected_text(shown)
            .width(190.0)
            .truncate()
            .height(320.0)
            .show_ui(ui, |ui| {
                if self.tunings.get(track).is_some_and(Option::is_none) {
                    let rows = self.tuning_rows(track);
                    if let Some(own) = self.tunings.get_mut(track) {
                        *own = Some(rows);
                    }
                }
                for row in self.tunings.get(track).into_iter().flatten().flatten() {
                    let mut text = row.label();
                    if !row.fit.is_whole() {
                        text = format!("{text}  ({})", fit_text(row.fit));
                    }
                    let response = ui.selectable_label(row.pitches == current, text);
                    if response.on_hover_text(notes_text(&row.pitches)).clicked() {
                        picked = Some(row.pitches.clone());
                    }
                }
            });
        let response = combo.response.on_hover_text(notes_text(&current));
        name_list(ui, &response, "Tuning", track);
        if let Some(tuning) = picked
            && let Some(choice) = self.choices.tracks.get_mut(track)
        {
            choice.tuning = tuning;
            self.fit(track);
        }
    }

    /// Where on the neck a track is played.
    fn fret_list(&mut self, ui: &mut egui::Ui, track: usize) {
        let Some(choice) = self.choices.tracks.get_mut(track) else {
            return;
        };
        if choice.tuning.is_empty() {
            ui.label(RichText::new("–").weak());
            return;
        }
        let combo = egui::ComboBox::from_id_salt(("midi_frets", track))
            .selected_text(frets_text(choice.frets))
            .width(90.0)
            .show_ui(ui, |ui| {
                for frets in std::iter::once(None).chain(FRETS.map(Some)) {
                    ui.selectable_value(&mut choice.frets, frets, frets_text(frets));
                }
            });
        let response = combo.response.on_hover_text(
            "Where on the neck it is played. Automatic stays in one position where it can; \
             Tools › Fingering changes it later.",
        );
        name_list(ui, &response, "Frets", track);
    }

    /// The rhythm grid of the whole file.
    fn rhythm(&mut self, ui: &mut egui::Ui) {
        let current = self.choices.grid;
        let shown = GRIDS.iter().find(|(grid, ..)| *grid == current);
        let mut picked = current;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Rhythm").weak());
            let combo = egui::ComboBox::from_id_salt("midi_grid")
                .selected_text(shown.map_or("", |(_, name, _)| name))
                .width(190.0)
                .show_ui(ui, |ui| {
                    for (grid, name, hint) in GRIDS {
                        ui.selectable_value(&mut picked, grid, name)
                            .on_hover_text(hint);
                    }
                });
            ui.ctx()
                .accesskit_node_builder(combo.response.id, |node| node.set_label("Rhythm"));
        });
        if picked != current {
            self.choices.grid = picked;
            // Notes that now start together share the strings.
            self.tunings.fill(None);
            self.fit_all();
        }
    }
}

/// The sound chosen for a track, by name.
fn sound_name(choice: &MidiTrackChoice) -> &'static str {
    if choice.instrument == MidiInstrument::Drums {
        super::tone_picker::drum_kit_name(choice.program)
    } else {
        gscore_model::program_name(choice.program)
    }
}

fn frets_text(frets: Option<(u8, u8)>) -> String {
    frets.map_or_else(
        || "Automatic".to_owned(),
        |(low, high)| format!("{low} to {high}"),
    )
}

/// Names a track's list for assistive technology.
fn name_list(ui: &egui::Ui, response: &egui::Response, what: &str, track: usize) {
    let label = format!("{what} of track {}", track.saturating_add(1));
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(label));
}

fn fit_text(fit: MidiFit) -> String {
    let mut parts = Vec::new();
    if fit.dropped > 0 {
        parts.push(format!("{} left out", fit.dropped));
    }
    if fit.moved > 0 {
        parts.push(format!("{} moved by an octave", fit.moved));
    }
    if parts.is_empty() {
        "all notes fit".to_owned()
    } else {
        parts.join(", ")
    }
}

/// The lowest pitch (G3) the highest string of a guitar's tuning has. A bass's is well under
/// it (G2 or C3), whatever its number of strings.
const GUITAR_TOP: u8 = 55;

/// Whether a saved tuning is one the instrument can use: a bass gets bass tunings, a guitar
/// the others. Only string counts the MIDI import window allows are offered.
fn saved_fits(saved: &SavedTuning, bass: bool) -> bool {
    let is_bass = saved.pitches.iter().all(|&pitch| pitch < GUITAR_TOP);
    (1..=MAX_MIDI_STRINGS).contains(&saved.pitches.len()) && is_bass == bass
}

/// Adds a tuning to a track's list unless the same notes are already there.
fn push_unique(
    tunings: &mut Vec<(Vec<u8>, Option<String>)>,
    pitches: Vec<u8>,
    name: Option<String>,
) {
    if !tunings.iter().any(|(known, _)| *known == pitches) {
        tunings.push((pitches, name));
    }
}

/// A tuning's name, or its notes.
pub(super) fn tuning_text(tuning: &[u8]) -> String {
    let mut common = COMMON_TUNINGS.iter();
    if let Some(common) = common.find(|common| common.pitches == tuning) {
        return common.name.to_owned();
    }
    let pitches: Result<Vec<Pitch>, _> = tuning.iter().map(|pitch| Pitch::new(*pitch)).collect();
    let name = pitches.ok().and_then(|p| gscore_model::tuning_name(&p));
    name.map_or_else(
        || notes_text(tuning),
        |name| format!("{name} ({} strings)", tuning.len()),
    )
}

/// A tuning's open strings, from the lowest up.
pub(super) fn notes_text(tuning: &[u8]) -> String {
    let notes: Vec<String> = tuning.iter().map(|pitch| note_name(*pitch)).collect();
    notes.join(" ")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::{Keymap, Settings};

    fn app(ctx: &egui::Context, dir: &Path) -> GuitarScoreApp {
        let settings = Settings::default();
        let mut app =
            GuitarScoreApp::with_settings(ctx, None, Keymap::default(), None, settings, None);
        app.recovery_dir = Some(dir.join("recovery"));
        app
    }

    fn settle(app: &mut GuitarScoreApp, ctx: &egui::Context) {
        let started = crate::Instant::now();
        app.handle_events(ctx);
        while app.is_busy() {
            assert!(started.elapsed().as_secs() < 60, "timed out");
            std::thread::sleep(std::time::Duration::from_millis(2));
            app.handle_events(ctx);
        }
    }

    /// A folder with a MIDI file whose name does not say it is one.
    fn folder(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("gscore-midi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = dir.join("song");
        std::fs::copy(root.join("../../testdata/basic/multi_staff.mid"), &file).unwrap();
        (dir, file)
    }

    /// Imports the file asked about with its first track as a bass and no other track.
    fn import_a_bass(app: &mut GuitarScoreApp, ctx: &egui::Context) {
        let mut window = app.midi_imports.pop_front().unwrap();
        window.set_instrument(0, MidiInstrument::Bass);
        for track in window.choices.tracks.iter_mut().skip(1) {
            track.import = false;
        }
        app.settings
            .remember_midi_choices(window.path.clone(), window.choices.clone());
        let options = app.settings.recovery_options();
        let recovery = app.recovery_dir.clone();
        app.tasks
            .open_midi(
                window.path,
                *window.read,
                window.choices,
                recovery,
                options,
                ctx,
            )
            .unwrap();
        settle(app, ctx);
    }

    #[test]
    fn a_crash_brings_the_chosen_song_back_and_never_saves_it_over_the_midi_file() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("crash");
        let mut app = app(&ctx, &dir);
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);
        assert!(app.tabs.is_empty());
        import_a_bass(&mut app, &ctx);
        let document = &mut app.tabs[0].document;
        assert_eq!(document.song().track_count(), 1);
        document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        assert!(document.record_changes().is_none());
        let edited = document.song().clone();
        drop(app);

        let sessions = gscore_session::find_sessions(&dir.join("recovery"));
        assert_eq!(sessions.len(), 1);
        let restored = gscore_session::recover(&sessions[0]).unwrap();
        assert!(!restored.file_changed());
        assert_eq!((restored.replayed, restored.lost), (1, 0));
        assert_eq!(restored.source.as_deref(), Some(file.as_path()));
        assert_eq!(restored.format, FileFormat::Midi);
        let differences = gscore_model::differences(&edited, restored.editor.song());
        assert!(differences.is_empty(), "{differences:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_tab_from_last_time_comes_back_as_it_was_chosen_without_a_question() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("restore");
        let mut first = app(&ctx, &dir);
        first.open(file.clone(), &ctx);
        settle(&mut first, &ctx);
        import_a_bass(&mut first, &ctx);
        let mut next = app(&ctx, &dir);
        next.settings.midi_imports = first.settings.midi_imports.clone();
        next.restore_tabs(vec![file.clone()], None, &ctx);
        settle(&mut next, &ctx);
        assert!(next.midi_imports.is_empty());
        assert_eq!(next.tabs[0].document.song().track_count(), 1);

        // Opened by the user, it asks, with the last choice filled in.
        next.close_tab(0);
        next.open(file.clone(), &ctx);
        settle(&mut next, &ctx);
        assert_eq!(next.midi_imports.len(), 1);
        let chosen = &next.midi_imports[0].choices.tracks;
        assert_eq!(chosen[0].instrument, MidiInstrument::Bass);
        assert!(!chosen[1].import);
        // Once more: the same file is asked about once.
        next.open(file, &ctx);
        settle(&mut next, &ctx);
        assert_eq!(next.midi_imports.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_closed_tab_does_not_come_back_when_the_program_is_stopped() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("closed");
        let mut app = app(&ctx, &dir);
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);
        import_a_bass(&mut app, &ctx);
        assert_eq!(app.settings_store.get().open_files, [file]);
        // What the store has is written soon, whether the program exits normally or not.
        app.close_tab(0);
        let stored = app.settings_store.get();
        assert!(stored.open_files.is_empty());
        assert_eq!((&stored.active_file, &stored.last_file), (&None, &None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A MusicXML score with a guitar, with its tablature or without, and a violin's part
    /// without if `violin`.
    fn score(tab: bool, violin: bool) -> String {
        let note = |more: &str| {
            format!(
                "<measure number=\"1\"><attributes><divisions>1</divisions><time><beats>4</beats>\
                 <beat-type>4</beat-type></time></attributes><note><pitch><step>C</step>\
                 <octave>4</octave></pitch><duration>4</duration><type>whole</type>{more}</note>\
                 </measure>"
            )
        };
        let place =
            "<notations><technical><string>3</string><fret>5</fret></technical></notations>";
        let mut list = "<score-part id=\"G\"><part-name>Guitar</part-name></score-part>".to_owned();
        let mut parts = format!(
            "<part id=\"G\">{}</part>",
            note(if tab { place } else { "" })
        );
        if violin {
            list.push_str("<score-part id=\"V\"><part-name>Violin</part-name></score-part>");
            parts.push_str(&format!("<part id=\"V\">{}</part>", note("")));
        }
        format!(
            "<?xml version=\"1.0\"?><score-partwise version=\"4.0\"><part-list>{list}\
             </part-list>{parts}</score-partwise>"
        )
    }

    #[test]
    fn a_score_is_asked_about_only_for_its_parts_without_tablature() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("musicxml");
        std::fs::write(&file, score(true, false)).unwrap();
        let mut app = app(&ctx, &dir);
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);
        assert!(app.midi_imports.is_empty());
        assert_eq!(app.tabs[0].document.song().track_count(), 1);

        app.close_tab(0);
        std::fs::write(&file, score(true, true)).unwrap();
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);
        assert!(app.tabs.is_empty());
        let import = &app.midi_imports[0].read.import;
        assert!(import.is_fixed(0) && !import.is_fixed(1));
        let mut window = app.midi_imports.pop_front().unwrap();
        window.set_instrument(1, MidiInstrument::Bass);
        let options = app.settings.recovery_options();
        let recovery = app.recovery_dir.clone();
        let (path, read, choices) = (window.path, *window.read, window.choices);
        app.tasks
            .open_midi(path, read, choices, recovery, options, &ctx)
            .unwrap();
        settle(&mut app, &ctx);
        let document = &mut app.tabs[0].document;
        let violin = document.song().tracks().nth(1).unwrap();
        // It never goes below the E: a bass with four strings.
        assert_eq!(violin.string_count(), 4);
        document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(7), 0)
            .unwrap();
        assert!(document.record_changes().is_none());
        let edited = document.song().clone();
        drop(app);

        // A crash: the song comes back, and is not saved over the score.
        let sessions = gscore_session::find_sessions(&dir.join("recovery"));
        let restored = gscore_session::recover(&sessions[0]).unwrap();
        assert_eq!(restored.format, FileFormat::MusicXml);
        assert!(!restored.file_changed());
        let differences = gscore_model::differences(&edited, restored.editor.song());
        assert!(differences.is_empty(), "{differences:?}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), score(true, true));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_own_tuning_is_in_the_list_and_used_by_the_import() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("own-tuning");
        let mut app = app(&ctx, &dir);
        let own = vec![38, 45, 50, 55, 58, 63];
        let other = vec![28, 33, 38, 43];
        app.settings.tunings = vec![
            SavedTuning {
                name: "Half step down".to_owned(),
                pitches: own.clone(),
            },
            SavedTuning {
                name: "Four string bass".to_owned(),
                pitches: other.clone(),
            },
        ];
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);

        let mut window = app.midi_imports.pop_front().unwrap();
        window.set_instrument(0, MidiInstrument::Guitar);
        let proposed = window.read.import.tuning_for(0, MidiInstrument::Guitar);
        assert_eq!(window.choices.tracks[0].tuning, proposed);
        let rows = window.tuning_rows(0);
        let row = rows
            .iter()
            .find(|row| row.pitches == own)
            .expect("the user's guitar tuning is in the list");
        assert_eq!(row.name.as_deref(), Some("Half step down"));
        assert_eq!(row.label(), "Half step down");
        assert!(
            !rows.iter().any(|row| row.pitches == other),
            "a bass tuning is not offered for a guitar"
        );

        window.set_instrument(0, MidiInstrument::Bass);
        let rows = window.tuning_rows(0);
        assert!(rows.iter().any(|row| row.pitches == other));
        assert!(!rows.iter().any(|row| row.pitches == own));

        // Choosing the own tuning makes the imported song use it.
        window.set_instrument(0, MidiInstrument::Guitar);
        for track in window.choices.tracks.iter_mut().skip(1) {
            track.import = false;
        }
        window.choices.tracks[0].tuning = own.clone();
        app.settings
            .remember_midi_choices(window.path.clone(), window.choices.clone());
        let options = app.settings.recovery_options();
        let recovery = app.recovery_dir.clone();
        app.tasks
            .open_midi(
                window.path,
                *window.read,
                window.choices,
                recovery,
                options,
                &ctx,
            )
            .unwrap();
        settle(&mut app, &ctx);
        let song = app.tabs[0].document.song();
        let track = song.tracks().next().unwrap();
        let tuning: Vec<u8> = track
            .tuning()
            .unwrap()
            .unwrap()
            .iter()
            .map(|string| string.pitch.get())
            .rev()
            .collect();
        assert_eq!(tuning, own);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_tuning_is_a_basss_by_its_pitch_not_its_strings() {
        let saved = |pitches: &[u8]| SavedTuning {
            name: "Own".to_owned(),
            pitches: pitches.to_vec(),
        };
        for tuning in COMMON_TUNINGS {
            let own = saved(tuning.pitches);
            assert_eq!(saved_fits(&own, true), tuning.is_bass(), "{tuning:?}");
            assert_eq!(saved_fits(&own, false), !tuning.is_bass(), "{tuning:?}");
        }
        let banjo = saved(&[50, 55, 59, 62]);
        assert!(saved_fits(&banjo, false) && !saved_fits(&banjo, true));
        let six_string_bass = saved(&[23, 28, 33, 38, 43, 48]);
        assert!(saved_fits(&six_string_bass, true) && !saved_fits(&six_string_bass, false));
    }

    #[test]
    fn an_own_tuning_equal_to_a_common_one_is_listed_once_with_the_users_name() {
        let ctx = egui::Context::default();
        let (dir, file) = folder("own-common");
        let mut app = app(&ctx, &dir);
        let common = COMMON_TUNINGS
            .iter()
            .find(|common| !common.is_bass() && common.pitches.len() == 6)
            .unwrap();
        app.settings.tunings = vec![SavedTuning {
            name: "My own standard".to_owned(),
            pitches: common.pitches.to_vec(),
        }];
        app.open(file.clone(), &ctx);
        settle(&mut app, &ctx);
        let mut window = app.midi_imports.pop_front().unwrap();
        window.set_instrument(0, MidiInstrument::Guitar);
        let rows = window.tuning_rows(0);
        let matching: Vec<&TuningRow> = rows
            .iter()
            .filter(|row| row.pitches == common.pitches)
            .collect();
        assert_eq!(matching.len(), 1, "the tuning appears once");
        assert_eq!(matching[0].name.as_deref(), Some("My own standard"));
        assert_eq!(matching[0].label(), "My own standard");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_choices_survive_the_settings_file() {
        let mut settings = Settings::default();
        let choices = MidiChoices {
            grid: MidiGrid::Triplets,
            tracks: vec![MidiTrackChoice {
                import: true,
                instrument: MidiInstrument::Bass,
                program: 34,
                tuning: vec![28, 33, 38, 43],
                frets: Some((5, 9)),
            }],
        };
        settings.remember_midi_choices(PathBuf::from("/tabs/a.mid"), choices.clone());
        let text = toml_edit::ser::to_string(&settings).unwrap();
        let back: Settings = toml_edit::de::from_str(&text).unwrap();
        assert_eq!(back.midi_choices(Path::new("/tabs/a.mid")), Some(&choices));
    }
}
