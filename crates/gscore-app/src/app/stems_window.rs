//! File › Export › Stems (WAV)…: the window for handing a song over to a DAW. It says which
//! tracks and shared effects become a file, how the files are called and what is in them, and
//! then asks for the folder.

use egui::{Margin, Pos2, RichText, vec2};
use gscore_audio::{BUS_STEM_NAMES, SAMPLE_RATES, STEM_PATTERN, STEM_PATTERN_WORDS, WavDepth};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;
use super::tab::TabId;
use crate::settings::StemSettings;
use crate::stem_plan::{StemFile, StemPlan, StemSource, file_names};

/// The window's content width, and those of the track and the name column.
const WIDTH: f32 = 640.0;
const TRACK: f32 = 190.0;
const NAME: f32 = 270.0;
/// The highest the list gets before it scrolls.
const LIST: f32 = 250.0;

/// One file that can be written.
#[derive(Debug)]
struct Row {
    source: StemSource,
    /// The track's or bus's name.
    label: String,
    on: bool,
    /// The name the user typed; `None` follows the pattern.
    typed: Option<String>,
    mono: bool,
}

/// The open window.
#[derive(Debug)]
pub(super) struct StemsWindow {
    /// Where the window is; `None` until its first frame.
    pos: Option<Pos2>,
    /// The song it is about.
    tab: TabId,
    /// The song's file name, for the pattern.
    song: String,
    /// The tracks, then the mixer's buses in use.
    rows: Vec<Row>,
}

/// What the user did in the window.
enum Answer {
    Export,
    Cancel,
}

fn depth_text(depth: WavDepth) -> &'static str {
    match depth {
        WavDepth::Int16 => "16 bit",
        WavDepth::Int24 => "24 bit",
        WavDepth::Float32 => "32 bit float",
    }
}

fn rate_text(rate: u32) -> String {
    format!("{} kHz", f64::from(rate) / 1000.0)
}

/// Whether some sound of `song` goes into the reverb, and into the chorus.
fn sent_into(song: &gscore_model::Song) -> (bool, bool) {
    let Ok(sequence) = gscore_play::Sequence::new(song, None) else {
        return (true, true);
    };
    let performed = &sequence.performance;
    let tracks = performed.tracks.iter().chain(&performed.silent);
    let sounds = tracks.flat_map(|track| track.lanes.iter().map(|lane| lane.sound));
    sounds.fold((false, false), |(reverb, chorus), sound| {
        (reverb || sound.reverb > 0, chorus || sound.chorus > 0)
    })
}

impl StemsWindow {
    /// Whether `row` can be written with `settings`: in a wet export the buses are in the
    /// tracks' files.
    fn offered(row: &Row, settings: &StemSettings) -> bool {
        !(settings.wet && matches!(row.source, StemSource::Bus(_)))
    }

    /// The rows that become files, each with its name. Those left out take no name.
    fn files(&self, settings: &StemSettings) -> Vec<(usize, String)> {
        let chosen: Vec<(usize, &Row)> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.on && Self::offered(row, settings))
            .collect();
        let labels: Vec<(String, usize)> = chosen
            .iter()
            .map(|(index, row)| (row.label.clone(), index.saturating_add(1)))
            .collect();
        let typed: Vec<Option<String>> = chosen.iter().map(|(_, row)| row.typed.clone()).collect();
        let names = file_names(&self.song, settings.pattern(), &labels, &typed);
        chosen.iter().map(|(index, _)| *index).zip(names).collect()
    }

    /// The export as it is set.
    fn plan(&self, settings: &StemSettings) -> StemPlan {
        let files = self.files(settings).into_iter();
        StemPlan {
            files: files
                .filter_map(|(index, name)| {
                    let row = self.rows.get(index)?;
                    Some(StemFile {
                        source: row.source,
                        name,
                        mono: row.mono,
                    })
                })
                .collect(),
            sample_rate: settings.sample_rate,
            depth: settings.depth(),
            wet: settings.wet,
            mixer: settings.mixer,
        }
    }

    fn show(&mut self, ctx: &egui::Context, settings: &mut StemSettings) -> Option<Answer> {
        let mut answer = None;
        let title = "Export Stems";
        let size = vec2(WIDTH + 34.0, 560.0);
        let pos = *self
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        // Before the window's own fields and lists take the key.
        let idle = !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.focused()).is_none();
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut self.pos) {
                    answer = Some(Answer::Cancel);
                }
                let popup = egui::Popup::is_any_open(ctx);
                let escape = style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    ui.label(
                        RichText::new(
                            "One WAV file per track, for another program. All start together, so they line up.",
                        )
                        .weak(),
                    );
                    ui.add_space(8.0);
                    self.all_buttons(ui, settings);
                    ui.add_space(4.0);
                    let files = self.files(settings);
                    egui::ScrollArea::vertical()
                        .max_height(LIST)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.table(ui, settings, &files));
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    options(ui, settings);
                    ui.add_space(8.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        let any = !files.is_empty();
                        let export = ui
                            .add_enabled(any, egui::Button::new("Export…"))
                            .on_hover_text(
                                "Asks for the folder. Files of the same name are replaced.",
                            )
                            .on_disabled_hover_text("Tick a track first");
                        let enter = idle && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if export.clicked() || (enter && any) {
                            answer = Some(Answer::Export);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(Answer::Cancel);
                        }
                        let count = files.len();
                        let noun = if count == 1 { "file" } else { "files" };
                        ui.label(RichText::new(format!("{count} {noun}")).weak());
                    });
                });
                // Escape in an open list closes the list only.
                if escape && !popup {
                    answer = Some(Answer::Cancel);
                }
            });
        answer
    }

    /// The buttons that set every row at once.
    fn all_buttons(&mut self, ui: &mut egui::Ui, settings: &StemSettings) {
        ui.horizontal(|ui| {
            let rows = || self.rows.iter().filter(|row| Self::offered(row, settings));
            let every = rows().all(|row| row.on);
            let (all_mono, all_stereo) = (rows().all(|row| row.mono), rows().all(|row| !row.mono));
            let text = if every { "Untick all" } else { "Tick all" };
            if ui.button(text).clicked() {
                self.rows.iter_mut().for_each(|row| row.on = !every);
            }
            ui.add_space(8.0);
            let tokens = style::tokens(ui);
            for (chosen, label, mono, hint) in [
                (
                    all_stereo,
                    "All stereo",
                    false,
                    "Every file with a left and a right channel",
                ),
                (all_mono, "All mono", true, "Every file with one channel"),
            ] {
                let button = style::choice_button(chosen, label, tokens);
                if ui.add(button).on_hover_text(hint).clicked() {
                    self.rows.iter_mut().for_each(|row| row.mono = mono);
                }
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, settings: &StemSettings, files: &[(usize, String)]) {
        egui::Grid::new("stems")
            .num_columns(4)
            .spacing(vec2(14.0, 6.0))
            .show(ui, |ui| {
                for title in ["Track", "File name", "", "Channels"] {
                    ui.label(RichText::new(title).weak());
                }
                ui.end_row();
                for (index, row) in self.rows.iter_mut().enumerate() {
                    if !Self::offered(row, settings) {
                        continue;
                    }
                    let name = files.iter().find(|(of, _)| *of == index);
                    row.show(ui, index, name.map(|(_, name)| name.as_str()));
                    ui.end_row();
                }
            });
    }
}

impl Row {
    /// The row of file number `index`, called `name` (`None`: it is not written).
    fn show(&mut self, ui: &mut egui::Ui, index: usize, name: Option<&str>) {
        ui.scope(|ui| {
            ui.set_min_width(TRACK);
            ui.set_max_width(TRACK);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let tip = match self.source {
                StemSource::Track(_) => self.label.clone(),
                StemSource::Bus(_) => format!(
                    "What the ticked tracks send into the mixer's {}, without the tracks",
                    self.label.to_lowercase()
                ),
            };
            style::check_box(ui, &mut self.on, RichText::new(&self.label)).on_hover_text(tip);
        });
        ui.add_enabled_ui(self.on, |ui| {
            // A name being typed is shown as it is typed, the others as they will be.
            let mut text = self
                .typed
                .clone()
                .or_else(|| name.map(str::to_owned))
                .unwrap_or_default();
            ui.set_min_width(NAME);
            let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(NAME));
            ui.ctx().accesskit_node_builder(field.id, |node| {
                node.set_label(format!("File name of {}", self.label));
            });
            style::select_when_tabbed_into(ui, &field, &text);
            if field.changed() {
                self.typed = Some(text);
            } else if !field.has_focus() && self.typed.as_ref().is_some_and(|t| t.trim().is_empty())
            {
                self.typed = None;
            }
            field.on_hover_text("Type a name of its own");
        });
        // Always in its place, so the columns stay where they are.
        let typed = self.on && self.typed.is_some();
        ui.scope(|ui| {
            if !typed {
                ui.set_invisible();
            }
            let label = format!("Name {} by the pattern again", self.label);
            let tip = "Back to the name by the pattern";
            if icons::compact_button(ui, (Icon::Revert, Icon::Revert), &label, tip).clicked() {
                self.typed = None;
            }
        });
        ui.add_enabled_ui(self.on, |ui| {
            let text = |mono| if mono { "Mono" } else { "Stereo" };
            let list = egui::ComboBox::from_id_salt(("stem_channels", index))
                .selected_text(text(self.mono))
                .width(80.0)
                .show_ui(ui, |ui| {
                    for mono in [false, true] {
                        ui.selectable_value(&mut self.mono, mono, text(mono));
                    }
                });
            ui.ctx().accesskit_node_builder(list.response.id, |node| {
                node.set_label(format!("Channels of {}", self.label));
            });
            list.response.on_hover_text(
                "Mono puts left and right together in one channel. The track's pan is left out.",
            );
        });
    }
}

/// The settings every file shares.
fn options(ui: &mut egui::Ui, settings: &mut StemSettings) {
    let tokens = style::tokens(ui);
    egui::Grid::new("stem_options")
        .num_columns(2)
        .spacing(vec2(14.0, 8.0))
        .show(ui, |ui| {
            ui.label("File names");
            ui.horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut settings.pattern)
                        .hint_text(STEM_PATTERN)
                        .desired_width(220.0),
                );
                ui.ctx().accesskit_node_builder(field.id, |node| {
                    node.set_label("Pattern of the file names");
                });
                for (word, meaning) in STEM_PATTERN_WORDS {
                    let add = ui
                        .small_button(word)
                        .on_hover_text(format!("Adds {meaning}"));
                    if add.clicked() {
                        if settings.pattern.is_empty() {
                            settings.pattern = STEM_PATTERN.to_owned();
                        }
                        settings.pattern.push_str(word);
                    }
                }
            });
            ui.end_row();

            ui.label("Sample rate");
            ui.horizontal(|ui| {
                let list = egui::ComboBox::from_id_salt("stem_rate")
                    .selected_text(rate_text(settings.sample_rate))
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for rate in SAMPLE_RATES {
                            ui.selectable_value(&mut settings.sample_rate, rate, rate_text(rate));
                        }
                    });
                ui.ctx().accesskit_node_builder(list.response.id, |node| {
                    node.set_label("Sample rate of the stems");
                });
                ui.add_space(12.0);
                ui.label("Bit depth");
                let mut depth = settings.depth();
                let list = egui::ComboBox::from_id_salt("stem_depth")
                    .selected_text(depth_text(depth))
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for each in WavDepth::ALL {
                            ui.selectable_value(&mut depth, each, depth_text(each));
                        }
                    });
                ui.ctx().accesskit_node_builder(list.response.id, |node| {
                    node.set_label("Bit depth of the stems");
                });
                settings.bits = depth.bits();
            });
            ui.end_row();

            ui.label("Shared effects");
            ui.horizontal(|ui| {
                for (wet, label, hint) in [
                    (
                        false,
                        "Dry",
                        "The tracks without the mixer's reverb, chorus and compressor. Those \
                         become files of their own. Each track keeps its own sound chain.",
                    ),
                    (
                        true,
                        "Wet",
                        "Each track with its share of the mixer's reverb, chorus and compressor \
                         in its file.",
                    ),
                ] {
                    let button = style::choice_button(settings.wet == wet, label, tokens);
                    if ui.add(button).on_hover_text(hint).clicked() {
                        settings.wet = wet;
                    }
                }
                let note = if settings.wet {
                    "in each track's file"
                } else {
                    "in files of their own"
                };
                ui.label(RichText::new(note).weak());
            });
            ui.end_row();

            ui.label("Mixer");
            ui.add(style::switch(
                &mut settings.mixer,
                "Volume and pan as in the mixer",
            ))
            .on_hover_text(
                "On, the files together have the balance you hear here. Off, every track \
                     comes at full level from the middle, without volume and pan automation.",
            );
            ui.end_row();
        });
}

impl GuitarScoreApp {
    /// Opens the stem export window for the active song (or brings it up again).
    pub(super) fn open_stems_window(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.stems.as_ref().is_some_and(|open| open.tab == tab.id) {
            return;
        }
        let id = tab.id;
        let song = tab.document.path().file_stem().map_or_else(
            || "Untitled".to_owned(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        let tracks = tab.document.song().tracks();
        let mut rows: Vec<Row> = tracks
            .enumerate()
            .map(|(index, track)| {
                let name = track.name().trim();
                Row {
                    source: StemSource::Track(index),
                    label: if name.is_empty() {
                        format!("Track {}", index.saturating_add(1))
                    } else {
                        name.to_owned()
                    },
                    on: true,
                    typed: None,
                    mono: false,
                }
            })
            .collect();
        let sent = sent_into(tab.document.song());
        let buses = self.playback.export_buses();
        // Asking for the buses may have made plugins for them, which no export takes now.
        let _ = self.playback.plugins().take_exported();
        let used = [&buses.reverb, &buses.compressor, &buses.chorus].map(Option::is_some);
        // The compressor's sends are not in the song's own mix.
        let compressed = buses.comp_sends.iter().any(|(_, send)| *send > 0);
        let heard = [sent.0, compressed, sent.1];
        let names = BUS_STEM_NAMES.into_iter().zip(used).enumerate();
        rows.extend(
            names
                .filter(|(_, (_, used))| *used)
                .map(|(bus, (name, _))| Row {
                    source: StemSource::Bus(bus),
                    label: name.to_owned(),
                    // Without a send its file would be silent.
                    on: heard.get(bus).copied().unwrap_or(true),
                    typed: None,
                    mono: false,
                }),
        );
        self.stems = Some(StemsWindow {
            pos: None,
            tab: id,
            song,
            rows,
        });
    }

    /// The stem export window, while it is open. It goes with its song.
    pub(super) fn show_stems_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.stems.take() else {
            return;
        };
        let tab = self.tabs.get(self.active);
        let tracks = window.rows.iter();
        let tracks = tracks.filter(|row| matches!(row.source, StemSource::Track(_)));
        let count = tracks.count();
        if !tab
            .is_some_and(|tab| tab.id == window.tab && tab.document.song().track_count() == count)
        {
            return;
        }
        let mut settings = self.settings.stems.clone();
        let answer = window.show(ctx, &mut settings);
        if settings != self.settings.stems {
            self.settings.stems = settings;
            self.save_settings();
        }
        match answer {
            Some(Answer::Cancel) => return,
            // It stays until a folder is chosen: a cancelled dialog comes back to it.
            Some(Answer::Export) => {
                if let Err(error) = self.tasks.pick_stems_folder(ctx) {
                    self.notice = Some(error);
                }
            }
            None => {}
        }
        self.stems = Some(window);
    }

    /// Starts the export the window is set to, into `folder`.
    pub(super) fn start_stems_export(&mut self, folder: std::path::PathBuf, ctx: &egui::Context) {
        let Some(window) = self.stems.take() else {
            return;
        };
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.id == window.tab)
        else {
            return;
        };
        let song = tab.document.song().clone();
        let plan = window.plan(&self.settings.stems);
        let audio = self.audio_export();
        let started = self
            .tasks
            .export_stems(song, window.song, folder, plan, audio, ctx);
        match started {
            // The list opens, so the progress and its Cancel are seen.
            Ok(()) => self.inbox.open = true,
            Err(error) => self.notice = Some(error),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;

    fn band(name: &str) -> crate::document::Document {
        use gscore_model::testing::{TestNote, song_with_notes_on_tracks};
        let song = song_with_notes_on_tracks(3, &[(4, &[TestNote::new(1, 5)])]).unwrap();
        let mut document =
            crate::document::Document::new(name.into(), song, gscore_session::FileFormat::Gp);
        for (track, name) in ["Guitar", "Bass", "Guitar"].into_iter().enumerate() {
            let rename = gscore_edit::Command::RenameTrack {
                track: gscore_model::TrackIndex::new(track),
                name: name.to_owned(),
            };
            document.editor_mut().execute_command(rename).unwrap();
        }
        document
    }

    /// The app with a song of three tracks, two of one name, and the window open.
    fn open() -> Harness<'static, GuitarScoreApp> {
        let mut harness = Harness::builder()
            .with_size(vec2(1100.0, 760.0))
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.playback.use_test_player();
                app.push_tab(band("Song.gp"));
                app
            });
        harness.run_steps(3);
        harness.state_mut().open_stems_window();
        harness.run_steps(5);
        harness
    }

    fn plan(harness: &Harness<'static, GuitarScoreApp>) -> StemPlan {
        let app = harness.state();
        app.stems.as_ref().unwrap().plan(&app.settings.stems)
    }

    fn click(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
        harness.get_by_label(label).click();
        harness.run_steps(4);
    }

    #[test]
    fn the_window_sets_which_files_are_written_and_how() {
        let mut harness = open();
        let tracks = |plan: &StemPlan| -> Vec<(usize, String, bool)> {
            let files = plan.tracks().into_iter();
            files
                .map(|(track, file)| (track, file.name.clone(), file.mono))
                .collect()
        };
        let names: Vec<String> = tracks(&plan(&harness)).into_iter().map(|t| t.1).collect();
        assert_eq!(names, ["Song - Guitar", "Song - Bass", "Song - Guitar (2)"]);

        // A name of its own, the others by the pattern, one track left out, all mono.
        let app = harness.state_mut();
        app.settings.stems.pattern = "{number} {track}".to_owned();
        let rows = &mut app.stems.as_mut().unwrap().rows;
        rows[1].typed = Some("Low: end".to_owned());
        rows[2].on = false;
        harness.run_steps(3);
        click(&mut harness, "All mono");
        assert_eq!(
            tracks(&plan(&harness)),
            [
                (0, "01 Guitar".to_owned(), true),
                (1, "Low_ end".to_owned(), true),
            ]
        );

        // The button beside a typed name brings the pattern's back, and so does emptying it.
        let bass = |harness: &Harness<'static, GuitarScoreApp>| tracks(&plan(harness))[1].1.clone();
        let back = "Name Bass by the pattern again";
        click(&mut harness, back);
        assert_eq!(bass(&harness), "02 Bass");
        assert!(harness.query_by_label(back).is_none());
        let field = "File name of Bass";
        click(&mut harness, field);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.run_steps(2);
        harness.get_by_label(field).type_text("Low");
        harness.run_steps(3);
        assert_eq!(bass(&harness), "Low");
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.key_press(egui::Key::Backspace);
        harness.run_steps(2);
        harness.key_press(egui::Key::Tab);
        harness.run_steps(3);
        assert_eq!(bass(&harness), "02 Bass");

        // Wet takes the buses' files away; the settings are kept for the next export.
        click(&mut harness, "Wet");
        click(&mut harness, "Volume and pan as in the mixer");
        let plan = plan(&harness);
        assert!(plan.wet && !plan.mixer && plan.buses().is_empty());
        assert_eq!((plan.sample_rate, plan.depth), (48_000, WavDepth::Int24));
        assert!(harness.state().settings.stems.wet);

        // With nothing ticked there is nothing to export; Escape closes the window.
        click(&mut harness, "Tick all");
        click(&mut harness, "Untick all");
        assert!(self::plan(&harness).files.is_empty());
        harness.key_press(egui::Key::Escape);
        harness.run_steps(3);
        assert!(harness.state().stems.is_none());
    }

    #[test]
    fn the_window_goes_with_its_song() {
        let mut harness = open();
        harness.state_mut().push_tab(band("Other.gp"));
        harness.run_steps(3);
        assert!(harness.state().stems.is_none());
    }
}
