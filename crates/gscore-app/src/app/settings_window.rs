//! The settings window: the song's information and page layout, editor settings and audio
//! I/O. Everything applies at once: song changes go through commands, so they are undoable
//! (also from inside the window); the other settings are remembered between runs.

use std::panic::catch_unwind;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use egui::{Margin, RichText, Ui};
use gscore_edit::Command;
use gscore_model::{MAX_TEMPO, SONG_TEXT_FIELDS, SongInfo, SongTextField};

use super::GuitarScoreApp;
use super::settings_page::{PageDraft, PagePart, PagePreview, page_tab};
use super::style;
#[cfg(not(target_arch = "wasm32"))]
use crate::playback::Output;
use crate::state::ThemeChoice;

#[cfg_attr(target_arch = "wasm32", path = "settings_window/input_web.rs")]
mod input;

/// The settings window's default size; it opens centered.
const SETTINGS_SIZE: egui::Vec2 = egui::vec2(780.0, 580.0);
/// Smallest size the user may drag it to.
const SETTINGS_MIN_SIZE: egui::Vec2 = egui::vec2(560.0, 400.0);
/// The song notes' field at its smallest; it takes the room the fields leave.
const NOTES_MIN_HEIGHT: f32 = 80.0;
/// The Song tab's field labels' column, and its fields' narrowest and widest.
const FIELD_LABEL: f32 = 84.0;
const FIELD_MIN: f32 = 200.0;
const FIELD_MAX: f32 = 320.0;

/// The window's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    /// Title, artist, notes, tempo, ...
    #[default]
    Song,
    /// Paper, margins, score size, header and footer.
    Page,
    /// Theme, shortcuts, startup, autosave.
    Editor,
    /// The metronome's click and the count-in.
    Metronome,
    /// Output, SoundFont and MIDI ports.
    Audio,
}

/// The parts of the Audio I/O tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AudioPart {
    /// Where the sound goes, and what makes it.
    #[default]
    Output,
    /// The instrument or microphone played into the app.
    Input,
    /// The MIDI instrument notes come from, and the device the song switches.
    Midi,
}

/// The open settings window: which tab, and the song fields being edited.
#[derive(Debug)]
pub(super) struct SettingsWindow {
    pub(super) tab: SettingsTab,
    /// The song tab whose information and page setup the drafts hold; another tab coming
    /// to the front takes them over, so no song's draft is ever written to another.
    song_tab: Option<super::tab::TabId>,
    /// The fields as shown. Texts go to the song as they are typed, the tempo when its
    /// field is left or let go.
    draft: SongInfo,
    /// Whether the song starts with a pickup bar; `None` without a bar.
    pickup: Option<bool>,
    /// The document's fields when the draft was last synced, to notice outside edits.
    base: SongInfo,
    /// The page setup being edited.
    page: PageDraft,
    /// The part of the Page layout tab shown.
    page_part: PagePart,
    /// The lines of its header and footer.
    lines: super::page_lines::PageLines,
    /// Its preview's layout.
    preview: PagePreview,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// The SoundFonts found on disk, for the Audio I/O tab.
    soundfonts: SoundFontScan,
    /// The audio outputs, for the Audio I/O tab.
    #[cfg(not(target_arch = "wasm32"))]
    outputs: OutputScan,
    inputs: input::InputPicker,
    /// The part of the Audio I/O tab shown.
    pub(super) audio_part: AudioPart,
}

impl SettingsWindow {
    fn new(
        song_tab: Option<super::tab::TabId>,
        info: SongInfo,
        page: gscore_model::PageSetup,
    ) -> Self {
        SettingsWindow {
            tab: SettingsTab::default(),
            song_tab,
            base: info.clone(),
            draft: info,
            pickup: None,
            page: PageDraft::new(page),
            page_part: PagePart::default(),
            lines: super::page_lines::PageLines::default(),
            preview: PagePreview::default(),
            pos: None,
            soundfonts: SoundFontScan::default(),
            #[cfg(not(target_arch = "wasm32"))]
            outputs: OutputScan::default(),
            inputs: input::InputPicker::default(),
            audio_part: AudioPart::default(),
        }
    }
}

/// A list found on a background thread (never on the UI thread): the SoundFonts in the
/// usual folders (reading directories) or the audio devices (asking the sound system can
/// take a while). Searched once when the Audio I/O tab is first shown, and again on
/// "Search again".
#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct Scan<T> {
    /// What the last search found.
    found: Vec<T>,
    /// The search that is running.
    pending: Option<Receiver<Result<Vec<T>, String>>>,
    error: Option<String>,
    /// Whether a search was started yet.
    started: bool,
    /// The thread's name.
    name: &'static str,
    /// The search.
    search: fn() -> Result<Vec<T>, String>,
}

/// The SoundFonts on disk.
type SoundFontScan = Scan<PathBuf>;

impl Default for SoundFontScan {
    fn default() -> Self {
        Scan::new("gscore-soundfont-search", || {
            Ok(gscore_audio::available_soundfonts())
        })
    }
}

/// The first entry of the output device list: whatever the system plays through.
#[cfg(not(target_arch = "wasm32"))]
const DEFAULT_OUTPUT: &str = "System default";

/// This machine's audio outputs.
#[cfg(not(target_arch = "wasm32"))]
type OutputScan = Scan<gscore_audio::OutputDevice>;

#[cfg(not(target_arch = "wasm32"))]
impl Default for OutputScan {
    fn default() -> Self {
        Scan::new(
            "gscore-output-search",
            || Ok(gscore_audio::output_devices()),
        )
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl<T: Send + 'static> Scan<T> {
    fn new(name: &'static str, search: fn() -> Result<Vec<T>, String>) -> Self {
        Scan {
            error: None,
            found: Vec::new(),
            pending: None,
            started: false,
            name,
            search,
        }
    }

    /// Starts the first search, and takes in a finished one.
    fn poll(&mut self, ctx: &egui::Context) {
        if !self.started {
            self.start(ctx);
        }
        let Some(receiver) = &self.pending else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("Search interrupted. Try again.".to_owned()),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        match result {
            Ok(found) => self.found = found,
            Err(error) => self.error = Some(error),
        }
    }

    /// Searches again in the background.
    fn start(&mut self, ctx: &egui::Context) {
        self.started = true;
        self.error = None;
        let (sender, receiver) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        let search = self.search;
        let spawned = std::thread::Builder::new()
            .name(self.name.to_owned())
            .spawn(move || {
                let found = catch_unwind(search)
                    .unwrap_or_else(|_| Err("Search failed. Try again.".to_owned()));
                let _ = sender.send(found);
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.error = Some(format!("Cannot start search: {error}")),
        }
    }

    fn searching(&self) -> bool {
        self.pending.is_some()
    }
}

impl GuitarScoreApp {
    /// Opens the settings window (or focuses it), reading the song's current fields.
    pub(super) fn open_settings_window(&mut self) {
        // The browser's smoke test reads the preview from this global; it is only fresh
        // while the Page layout tab has drawn it.
        #[cfg(target_arch = "wasm32")]
        {
            let _ = js_sys::Reflect::set(
                &js_sys::global(),
                &"guitarscorePagePreview".into(),
                &wasm_bindgen::JsValue::NULL,
            );
        }
        let info = self
            .document()
            .map_or_else(SongInfo::default, |document| document.song().info());
        let page = self
            .document()
            .map_or_else(gscore_model::PageSetup::default, |document| {
                document.song().page_setup()
            });
        let song_tab = self.tabs.get(self.active).map(|tab| tab.id);
        self.settings_window = Some(SettingsWindow::new(song_tab, info, page));
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.forget_file_association();
            // For the list of MIDI devices.
            let _ = self.playback.refresh_ports();
        }
    }

    /// Opens the settings window at the Page layout tab.
    pub(super) fn open_page_settings(&mut self) {
        self.open_settings_window();
        if let Some(window) = &mut self.settings_window {
            window.tab = SettingsTab::Page;
        }
    }

    /// Opens the settings window at the Audio I/O tab (the plugin folders).
    pub(super) fn open_settings_plugin_folders(&mut self) {
        self.open_settings_window();
        if let Some(window) = &mut self.settings_window {
            window.tab = SettingsTab::Audio;
        }
    }

    /// Opens the settings window at the MIDI devices.
    pub(super) fn open_midi_settings(&mut self) {
        self.open_audio_settings(AudioPart::Midi);
    }

    /// Opens the settings window at the audio input.
    pub(super) fn open_input_settings(&mut self) {
        self.open_audio_settings(AudioPart::Input);
    }

    fn open_audio_settings(&mut self, part: AudioPart) {
        if self.settings_window.is_none() {
            self.open_settings_window();
        }
        if let Some(window) = &mut self.settings_window {
            window.tab = SettingsTab::Audio;
            window.audio_part = part;
        }
    }

    /// What the settings window covers where its usual size does not fit the screen (the
    /// whole of it), and always in the practice view (the screen down to its bottom, as
    /// the Sound chain does), with how much of its bottom the floating drawer hides.
    /// `None`: a window of its own size.
    pub(super) fn settings_sheet(&self, ctx: &egui::Context) -> Option<(egui::Rect, f32)> {
        if let Some(sheet) = self.practice_sheet() {
            return Some(sheet);
        }
        // Outside the practice view, below the window's own title bar (on the desktop), so
        // the window can still be moved and closed.
        let screen = ctx.content_rect();
        let below_bar = if super::title_bar::WINDOW_CONTROLS {
            screen.with_min_y(screen.top() + super::title_bar::TITLE_BAR_HEIGHT)
        } else {
            screen
        };
        let cover = below_bar;
        let room = SETTINGS_SIZE + egui::vec2(2.0 * 8.0, 2.0 * 8.0);
        (cover.width() < room.x || cover.height() < room.y).then_some((cover, 0.0))
    }

    /// The settings window, if it is open.
    pub(super) fn show_settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.settings_window.take() else {
            return;
        };
        // Another song came to the front: the drafts are its now.
        let front = self.tabs.get(self.active).map(|tab| tab.id);
        if front != window.song_tab {
            window.song_tab = front;
            let (info, page) = self.document().map_or_else(
                || (SongInfo::default(), gscore_model::PageSetup::default()),
                |document| (document.song().info(), document.song().page_setup()),
            );
            window.base = info.clone();
            window.draft = info;
            window.page = PageDraft::new(page);
            window.lines = super::page_lines::PageLines::default();
        }
        if let Some(document) = self.document() {
            let current = document.song().info();
            if current != window.base {
                window.draft = current.clone();
                window.base = current;
            }
            window.page.sync(document.song().page_setup());
        }
        window
            .lines
            .sync(self.document().map(|document| document.song()));
        window.pickup = self
            .document()
            .map(|document| document.song())
            .filter(|song| song.measure_count() > 0)
            .map(|song| song.pickup());
        if window.pos.is_none() {
            window.pos = Some(style::centered_window_pos(ctx, SETTINGS_SIZE));
        }
        let pos = window
            .pos
            .unwrap_or_else(|| style::centered_window_pos(ctx, SETTINGS_SIZE));
        // The preview is laid out only on the Page layout tab, and only for a valid draft.
        // It shows what the PDF export would print: the chosen view's tracks and staves,
        // multi-bar rests and empty staves as the score shows them.
        let preview = match (self.tabs.get(self.active), &self.fonts) {
            (Some(tab), Ok(fonts))
                if window.tab == SettingsTab::Page && window.page.draft.check().is_ok() =>
            {
                let (tracks, options) = self.print_options(tab, &window.page.draft);
                window.preview.layout(
                    tab.document.song(),
                    tab.document.editor().revision(),
                    tracks,
                    options,
                    fonts,
                    self.view.music_font,
                )
            }
            _ => None,
        };
        let editable = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| !tab.is_diff() && !tab.is_merge() && !tab.document.is_read_only());
        let mut close = false;
        let mut chosen = super::settings_page::PageAnswer::default();
        // Where its usual size does not fit (a phone), it covers the screen (in the
        // practice view always, the drawer floating over it) and is neither moved nor
        // resized. Its content keeps the window's width, centred, and its bottom stays
        // clear of the floating drawer.
        let sheet = self.settings_sheet(ctx);
        let (margin, hidden) = sheet.map_or((Margin::symmetric(16, 12), 0.0), |(cover, hidden)| {
            let (_, side) = style::sheet_content(cover, SETTINGS_SIZE.x);
            (Margin::symmetric(side, 12), hidden.max(0.0))
        });
        let shown = egui::Window::new("Settings")
            .title_bar(false)
            .collapsible(false)
            .frame(style::window_frame(ctx));
        let shown = match sheet {
            Some((cover, _)) => style::sheet_window(shown, cover),
            None => shown
                .resizable(true)
                .default_size(SETTINGS_SIZE)
                .min_size(SETTINGS_MIN_SIZE)
                .current_pos(pos),
        };
        shown.show(ctx, |ui| {
            if style::window_title_bar(ui, "Settings", &mut window.pos) {
                close = true;
            }
            let escape = style::dialog_body(ui, margin, |ui| {
                // A sheet's content stops above the floating drawer; the sheet still
                // reaches the screen's bottom (what the drawer covers is left empty).
                let bottom = ui.max_rect().bottom();
                ui.set_max_height((ui.available_height() - hidden).max(0.0));
                ui.horizontal_wrapped(|ui| {
                    for (tab, label) in [
                        (SettingsTab::Song, "Song"),
                        (SettingsTab::Page, "Page layout"),
                        (SettingsTab::Editor, "Editor"),
                        (SettingsTab::Metronome, "Metronome"),
                        (SettingsTab::Audio, "Audio I/O"),
                    ] {
                        let tokens = style::tokens(ui);
                        if ui
                            .add(style::choice_button(window.tab == tab, label, tokens))
                            .clicked()
                        {
                            window.tab = tab;
                        }
                    }
                });
                ui.separator();
                // Every tab scrolls inside the window, so the window keeps one size
                // whichever tab is shown.
                let tab = window.tab;
                if tab == SettingsTab::Page {
                    let has_song = self.document().is_some();
                    chosen = page_tab(
                        ui,
                        &mut window.page_part,
                        &mut window.page,
                        &mut window.lines,
                        preview.as_deref(),
                        has_song,
                        editable,
                        self.view.music_font,
                        self.view.note_spacing,
                    );
                } else if tab == SettingsTab::Song {
                    // Its notes take the room left.
                    song_tab(ui, &mut window, editable);
                } else {
                    let scroll_id = ("settings_tab", format!("{tab:?}"));
                    let scroll_id = if tab == SettingsTab::Audio {
                        let parts = [
                            (AudioPart::Output, "Output"),
                            (AudioPart::Input, "Input"),
                            (AudioPart::Midi, "MIDI"),
                        ];
                        style::sub_tabs(ui, &mut window.audio_part, &parts);
                        ui.add_space(4.0);
                        ("settings_audio", format!("{:?}", window.audio_part))
                    } else {
                        scroll_id
                    };
                    egui::ScrollArea::vertical()
                        .id_salt(scroll_id)
                        .auto_shrink([false, false])
                        .show(ui, |ui| match tab {
                            SettingsTab::Song | SettingsTab::Page => {}
                            SettingsTab::Editor => self.editor_tab(ui),
                            SettingsTab::Metronome => self.metronome_tab(ui),
                            #[cfg(not(target_arch = "wasm32"))]
                            SettingsTab::Audio => {
                                self.audio_tab(ui, &mut window);
                            }
                            #[cfg(target_arch = "wasm32")]
                            SettingsTab::Audio => self.audio_tab(ui, &mut window),
                        });
                }
                if sheet.is_some() {
                    ui.add_space((bottom - ui.min_rect().bottom()).max(0.0));
                }
            });
            close |= escape;
        });
        if window.tab != SettingsTab::Audio || window.audio_part != AudioPart::Input {
            window.inputs.stop();
        }
        if let Some(music) = chosen.music {
            self.set_music_font(music);
        }
        if let Some(spacing) = chosen.spacing {
            self.view.note_spacing = spacing;
            self.recent.forget_preview_keeping_selection();
        }
        // A number changes with every pixel of a drag and every digit typed: the song takes
        // it when it is let go or its field is left, as one undo step.
        close |= chosen.arrange;
        let settled = close || !(ctx.egui_is_using_pointer() || ctx.text_edit_focused());
        if editable {
            self.apply_song_settings(&mut window, settled);
        }
        if close {
            self.save_settings();
        } else {
            self.settings_window = Some(window);
        }
        if chosen.arrange {
            self.open_score_views();
        }
    }

    /// Hands what changed in the window's drafts to the song: texts at once (typing in one
    /// field is one undo step), the tempo and the page setup once they are `settled`.
    fn apply_song_settings(&mut self, window: &mut SettingsWindow, settled: bool) {
        let Some(document) = self.document() else {
            return;
        };
        let (current, page) = (document.song().info(), document.song().page_setup());
        let mut commands: Vec<Command> = SONG_TEXT_FIELDS
            .iter()
            .map(|field| (*field, field.get(&window.draft)))
            .filter(|(field, text)| *text != field.get(&current))
            .map(|(field, text)| Command::SetSongText { field, text })
            .collect();
        if let Some(pickup) = window.pickup.filter(|on| *on != document.song().pickup()) {
            commands.push(Command::SetPickup { pickup });
        }
        if settled {
            if window.draft.tempo != current.tempo {
                commands.push(Command::SetTempo {
                    tempo: window.draft.tempo,
                });
            }
            commands.extend(window.page.command(page));
        }
        // The texts at once, as the song's; the page setup first, which has their switches too.
        commands.extend(window.lines.commands());
        if commands.is_empty() {
            return;
        }
        for command in commands {
            let typing = matches!(
                command,
                Command::SetSongText { .. } | Command::SetPageLine { .. }
            );
            self.apply_command(command, typing);
        }
        // The fields show what the song says now, also where a command failed.
        if let Some(document) = self.document() {
            let tempo = window.draft.tempo;
            window.draft = document.song().info();
            window.base = window.draft.clone();
            if !settled {
                window.draft.tempo = tempo;
            }
        }
    }

    /// The audio I/O tab: the output, a SoundFont for the synthesizer, and MIDI ports.
    #[cfg(not(target_arch = "wasm32"))]
    fn audio_tab(&mut self, ui: &mut Ui, window: &mut SettingsWindow) {
        if window.audio_part == AudioPart::Midi {
            self.midi_settings(ui);
            return;
        }
        if window.audio_part == AudioPart::Input {
            let rate = self
                .playback
                .device_sample_rate()
                .or(self.playback.sample_rate());
            let live = self.live_input.stream_info();
            if input::preferences(
                ui,
                &mut self.settings.audio_input,
                &mut window.inputs,
                rate,
                live,
                self.live_input.latency(),
            ) {
                self.save_settings();
            }
            return;
        }
        let before = (self.playback.output().clone(), self.playback.is_connected());
        window.soundfonts.poll(ui.ctx());
        let current = self.playback.soundfont().map(std::path::Path::to_path_buf);
        let mut available = window.soundfonts.found.clone();
        if let Some(current) = &current
            && !available.contains(current)
        {
            available.insert(0, current.clone());
        }
        let synth = matches!(self.playback.output(), Output::Synth(_));
        let chosen = current.clone().or_else(|| available.first().cloned());
        if ui
            .add_enabled(
                chosen.is_some(),
                egui::RadioButton::new(synth, "Synthesizer"),
            )
            .clicked()
            && let Some(soundfont) = chosen.clone()
        {
            self.playback.use_soundfont(soundfont);
        }
        if ui.radio(!synth, "MIDI port").clicked() {
            self.playback.choose_output(Output::Midi(None));
        }
        if synth {
            ui.horizontal(|ui| {
                ui.label("SoundFont");
                let selected = current
                    .as_deref()
                    .and_then(std::path::Path::file_name)
                    .map_or_else(
                        || "Choose…".to_owned(),
                        |name| name.to_string_lossy().into_owned(),
                    );
                let mut pick = None;
                let response = egui::ComboBox::from_id_salt("settings_soundfont")
                    .selected_text(selected)
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for path in &available {
                            let name = path.file_name().map_or_else(
                                || path.display().to_string(),
                                |name| name.to_string_lossy().into_owned(),
                            );
                            let is_current = current.as_deref() == Some(path.as_path());
                            if ui
                                .selectable_label(is_current, name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                pick = Some(path.clone());
                                ui.close();
                            }
                        }
                        if window.soundfonts.searching() {
                            ui.label("Searching…");
                        } else if available.is_empty() {
                            ui.label("No SoundFont files found");
                        }
                    });
                ui.ctx()
                    .accesskit_node_builder(response.response.id, |node| {
                        node.set_label("SoundFont file");
                    });
                if ui.button("Choose SoundFont…").clicked()
                    && let Err(error) = self.tasks.pick_soundfont(ui.ctx())
                {
                    self.notice = Some(error);
                }
                if ui
                    .add_enabled(
                        !window.soundfonts.searching(),
                        egui::Button::new("Search again"),
                    )
                    .on_hover_text("Look for new SoundFont files in the usual folders")
                    .clicked()
                {
                    window.soundfonts.start(ui.ctx());
                }
                if let Some(path) = pick {
                    self.playback.use_soundfont(path);
                }
            });
            // The full path directly under the dropdown.
            if let Some(soundfont) = &current {
                ui.label(RichText::new(soundfont.display().to_string()).weak());
            } else {
                ui.label(RichText::new("No SoundFont chosen").weak());
            }
        } else {
            if chosen.is_none()
                && ui.button("Choose SoundFont…").clicked()
                && let Err(error) = self.tasks.pick_soundfont(ui.ctx())
            {
                self.notice = Some(error);
            }
            ui.horizontal(|ui| {
                let mut chosen_port = None;
                let response = egui::ComboBox::from_id_salt("settings_midi_port")
                    .selected_text(
                        self.playback
                            .port()
                            .map_or_else(|| "Automatic port".to_owned(), str::to_owned),
                    )
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(self.playback.port().is_none(), "Automatic port")
                            .clicked()
                        {
                            chosen_port = Some(None);
                        }
                        for port in self.playback.ports() {
                            if ui
                                .selectable_label(
                                    self.playback.port() == Some(port),
                                    format!("MIDI: {port}"),
                                )
                                .clicked()
                            {
                                chosen_port = Some(Some(port.clone()));
                            }
                        }
                    });
                ui.ctx()
                    .accesskit_node_builder(response.response.id, |node| {
                        node.set_label("MIDI port");
                    });
                if let Some(port) = chosen_port {
                    self.playback.choose_port(port);
                }
                if ui.button("Refresh ports").clicked()
                    && let Err(error) = self.playback.refresh_ports()
                {
                    self.notice = Some(error);
                }
            });
        }
        if let Some(error) = self.playback.new_error() {
            self.notice = Some(error);
        }
        // What the Synthesizer / MIDI choice switches ends here: the rest stays either way.
        ui.separator();
        self.output_device_choice(ui, &mut window.outputs);
        self.sample_rate_choice(ui);
        self.guitar_sound(ui);
        self.plugins_section(ui);
        self.song_loudness_setting(ui);
        // Another output, device or rate stops the synthesizer: it starts again at once, as
        // when a song is opened, and not only with the next play.
        let changed = before.1 || before.0 != *self.playback.output();
        if changed && !self.playback.is_connected() && self.document().is_some() {
            self.playback.preload_synth();
        }
    }

    /// The MIDI part: what comes in, then what goes out.
    #[cfg(not(target_arch = "wasm32"))]
    fn midi_settings(&mut self, ui: &mut Ui) {
        ui.heading("MIDI input");
        self.midi_input_settings(ui);
        ui.separator();
        self.midi_device_settings(ui);
    }

    /// The MIDI input (M23): which port, which channel, a MIDI guitar's strings, and
    /// whether the notes are heard as they are played.
    #[cfg(not(target_arch = "wasm32"))]
    fn midi_input_settings(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Instrument");
            let chosen = self.settings.midi_input_port.clone();
            let mut pick = None;
            let response = egui::ComboBox::from_id_salt("settings_midi_input")
                .selected_text(chosen.clone().unwrap_or_else(|| "Off".to_owned()))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(chosen.is_none(), "Off").clicked() {
                        pick = Some(None);
                    }
                    for port in self.midi_inputs.ports() {
                        if ui
                            .selectable_label(chosen.as_deref() == Some(port.as_str()), port)
                            .clicked()
                        {
                            pick = Some(Some(port.clone()));
                        }
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("MIDI input");
                });
            if let Some(port) = pick {
                self.settings.midi_input_port = port;
                self.midi_inputs.rescan();
                changed = true;
            }
            if ui
                .button("Refresh inputs")
                .on_hover_text("List the MIDI inputs again (a device plugged in just now)")
                .clicked()
            {
                self.midi_inputs.rescan();
            }
        });
        if self.midi_inputs.ports().is_empty() {
            // Listed once, so the dropdown offers something without a click.
            self.midi_inputs.rescan();
        }
        if let Some(port) = &self.settings.midi_input_port {
            let state = match self.midi_inputs.connected() {
                Some(_) => "connected".to_owned(),
                None => "not there: it connects when it is plugged in".to_owned(),
            };
            ui.label(RichText::new(format!("{port}: {state}")).weak());
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.settings.midi_guitar, |ui| {
                ui.label("Channel");
                let text = |channel: Option<u8>| {
                    channel.map_or_else(|| "All".to_owned(), |c| c.to_string())
                };
                let response = egui::ComboBox::from_id_salt("settings_midi_input_channel")
                    .selected_text(text(self.settings.midi_input_channel))
                    .show_ui(ui, |ui| {
                        for channel in std::iter::once(None).chain((1..=16).map(Some)) {
                            if ui
                                .selectable_label(
                                    self.settings.midi_input_channel == channel,
                                    text(channel),
                                )
                                .clicked()
                            {
                                self.settings.midi_input_channel = channel;
                                changed = true;
                            }
                        }
                    });
                ui.ctx()
                    .accesskit_node_builder(response.response.id, |node| {
                        node.set_label("MIDI input channel");
                    });
            });
        });
        ui.horizontal(|ui| {
            changed |= ui
                .add(style::switch(
                    &mut self.settings.midi_guitar,
                    "MIDI guitar, one channel per string",
                ))
                .on_hover_text(
                    "A guitar pickup in mono mode (Fishman TriplePlay, Roland GK, Jamstik): \
                     each note is entered on the string it was played on",
                )
                .changed();
            ui.add_enabled_ui(self.settings.midi_guitar, |ui| {
                ui.label("string 1 on channel");
                let response = ui.add(
                    egui::DragValue::new(&mut self.settings.midi_guitar_first_channel)
                        .range(1..=16),
                );
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label("MIDI guitar: channel of string 1");
                });
                changed |= response.changed();
            });
        });
        changed |= ui
            .add(style::switch(
                &mut self.settings.midi_monitor,
                "Hear the notes as they are played",
            ))
            .on_hover_text("Monitoring: incoming notes sound at once through the track's sound")
            .changed();
        ui.label(
            RichText::new(
                "In step entry, each note or chord played is entered at the cursor and the \
                 cursor moves on.",
            )
            .weak(),
        );
        if changed {
            self.save_settings();
        }
    }

    /// The browser has no MIDI input yet (Web MIDI comes later).
    #[cfg(target_arch = "wasm32")]
    fn midi_settings(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("MIDI devices need the desktop app.").weak());
    }

    /// The audio I/O tab in a browser: the synthesizer with the site's SoundFont is the
    /// only output (no MIDI ports, no folders to search).
    #[cfg(target_arch = "wasm32")]
    fn audio_tab(&mut self, ui: &mut Ui, window: &mut SettingsWindow) {
        let _ = &mut window.soundfonts;
        if window.audio_part == AudioPart::Midi {
            self.midi_settings(ui);
            return;
        }
        if window.audio_part == AudioPart::Input {
            if input::preferences(ui, &mut self.settings.audio_input, &mut window.inputs) {
                self.save_settings();
            }
            // The browser allowed the microphone: the tuner opens listening.
            if window.inputs.heard() {
                self.live_input.heard_in_settings();
            }
            return;
        }
        ui.heading("Output");
        ui.label("Synthesizer");
        ui.horizontal(|ui| {
            ui.label("SoundFont");
            // The name the site's manifest gives, once the font is loaded.
            let name = self
                .playback
                .soundfont_name()
                .unwrap_or_else(|| crate::BROWSER_SOUNDFONT_NAME.to_owned());
            ui.label(RichText::new(format!("{name} (bundled with this site)")).weak());
        });
        if let Some(error) = self.playback.new_error() {
            self.notice = Some(error);
        }
        self.guitar_sound(ui);
    }

    /// The audio output the built-in synthesizer and the tuner play through (desktop: the
    /// browser plays through the system's).
    #[cfg(not(target_arch = "wasm32"))]
    fn output_device_choice(&mut self, ui: &mut Ui, outputs: &mut OutputScan) {
        outputs.poll(ui.ctx());
        let current = self.playback.output_device().map(str::to_owned);
        let found = |id: &str| outputs.found.iter().find(|device| device.id == id);
        let selected = match &current {
            None => DEFAULT_OUTPUT.to_owned(),
            Some(id) => match found(id) {
                Some(device) => device.name.clone(),
                None => {
                    let name = self
                        .settings
                        .output_device_name
                        .clone()
                        .unwrap_or_else(|| "The chosen output".to_owned());
                    if outputs.searching() {
                        name
                    } else {
                        format!("{name} (not connected)")
                    }
                }
            },
        };
        ui.horizontal(|ui| {
            ui.label("Output device");
            let mut chosen = None;
            let response = egui::ComboBox::from_id_salt("settings_output_device")
                .selected_text(selected)
                .width(280.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(current.is_none(), DEFAULT_OUTPUT)
                        .clicked()
                    {
                        chosen = Some(None);
                    }
                    for device in &outputs.found {
                        if ui
                            .selectable_label(
                                current.as_deref() == Some(device.id.as_str()),
                                &device.name,
                            )
                            .on_hover_text(&device.id)
                            .clicked()
                        {
                            chosen = Some(Some(device.clone()));
                        }
                    }
                    if outputs.searching() {
                        ui.label("Searching…");
                    } else if outputs.found.is_empty() {
                        ui.label("No other outputs found");
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("Output device");
                });
            if ui
                .add_enabled(!outputs.searching(), egui::Button::new("Search again"))
                .on_hover_text("Look for audio outputs plugged in since")
                .clicked()
            {
                outputs.start(ui.ctx());
            }
            if let Some(device) = chosen {
                self.settings.output_device_name = device.as_ref().map(|d| d.name.clone());
                self.playback.set_output_device(device.map(|d| d.id));
            }
        });
        let now = self
            .playback
            .device_name()
            .map_or_else(String::new, |name| format!("Playing through {name}. "));
        ui.label(
            RichText::new(format!(
                "{now}For the built-in synthesizer and the tuner; MIDI output goes to its \
                 port. Takes effect at the next play."
            ))
            .weak(),
        );
    }

    /// The sample rate of the built-in synthesizer (desktop: the browser sets its own).
    #[cfg(not(target_arch = "wasm32"))]
    fn sample_rate_choice(&mut self, ui: &mut Ui) {
        let label = |rate: Option<u32>| match rate {
            None => "Automatic (the device's)".to_owned(),
            Some(rate) => format!("{} kHz", f64::from(rate) / 1000.0),
        };
        ui.horizontal(|ui| {
            ui.label("Sample rate");
            let current = self.playback.sample_rate();
            let mut chosen = current;
            let response = egui::ComboBox::from_id_salt("settings_sample_rate")
                .selected_text(label(current))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, label(None));
                    for rate in crate::playback::SAMPLE_RATES {
                        ui.selectable_value(&mut chosen, Some(rate), label(Some(rate)));
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("Sample rate");
                });
            if chosen != current {
                self.playback.set_sample_rate(chosen);
            }
            if let Some(rate) = self.playback.device_sample_rate() {
                ui.label(RichText::new(format!("now {}", label(Some(rate)))).weak());
            }
        });
        ui.label(
            RichText::new(
                "For the built-in synthesizer and audio export (automatic exports at \
                 44.1 kHz). Higher rates cost more CPU. Takes effect at the next play.",
            )
            .weak(),
        );
    }

    /// The choice between the SoundFont and the modelled strings for guitars and basses.
    fn guitar_sound(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        let mut modelled = self.playback.modelled_guitars();
        if ui
            .add(style::switch(
                &mut modelled,
                "Modelled guitars and basses (PM synthesis)",
            ))
            .changed()
        {
            self.set_modelled_guitars(modelled);
        }
        ui.label(
            RichText::new(
                "The built-in synthesizer plays guitar and bass tracks with physically \
                 modelled strings instead of the SoundFont; drums and other instruments keep \
                 the SoundFont. Each track can also choose its own source in the track panel \
                 or the Sound chain window. Also used for audio export. MIDI output is \
                 unchanged.",
            )
            .weak(),
        );
    }

    /// Plugins in the sound chains (M24, experimental; desktop only), and the folders
    /// they are looked for in.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugins_section(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        let mut enabled = self.playback.plugins_enabled();
        let mut changed = ui
            .add(style::switch(&mut enabled, "Plugins (CLAP, VST3)"))
            .changed();
        if changed {
            self.playback.set_plugins_enabled(enabled);
        }
        let mut add = false;
        let mut remove = None;
        ui.horizontal(|ui| {
            ui.label("Plugin folders");
            if ui
                .button("Add folder…")
                .on_hover_text("Look for plugins in this folder too")
                .clicked()
            {
                add = true;
            }
            if ui
                .button("Found plugins…")
                .on_hover_text(
                    "Every plugin found, where it is, and hiding the ones you do not use",
                )
                .clicked()
            {
                self.open_plugin_list();
            }
        });
        for (index, folder) in self.settings.plugin_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(folder.display().to_string())
                        .truncate()
                        .extend(),
                )
                .on_hover_text(folder.display().to_string());
                if ui
                    .small_button("Remove")
                    .on_hover_text("Stop looking for plugins in this folder")
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove
            && index < self.settings.plugin_folders.len()
        {
            self.settings.plugin_folders.remove(index);
            self.playback
                .plugins()
                .set_folders(self.settings.plugin_folders.clone());
            changed = true;
        }
        if add && let Err(error) = self.tasks.pick_plugin_folder(ui.ctx()) {
            self.notice = Some(error);
        }
        let standard = gscore_plugin::default_dirs()
            .iter()
            .map(|dir| dir.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        ui.label(
            RichText::new(format!(
                "These folders are searched first, then the standard ones ({standard}). \
                 A track's sound chain can hold CLAP effects installed there. Each runs in a \
                 process of its own: one that crashes or hangs falls silent with a message \
                 and can be restarted, GuitarScore keeps running. Off, their places pass the \
                 sound unchanged."
            ))
            .weak(),
        );
        if changed {
            self.save_settings();
        }
    }

    /// Adds `folder` to the plugin folders (Settings › Audio I/O) and looks for plugins
    /// there at the next scan.
    pub(super) fn add_plugin_folder(&mut self, folder: PathBuf) {
        if !self.settings.plugin_folders.contains(&folder) {
            self.settings.plugin_folders.push(folder);
            self.settings.sanitize();
            self.playback
                .plugins()
                .set_folders(self.settings.plugin_folders.clone());
            self.save_settings();
        }
    }

    /// The editor tab: theme, keymap file and autosave interval.
    /// The metronome's volume and sound, and the count-in.
    fn metronome_tab(&mut self, ui: &mut Ui) {
        ui.heading("Click");
        ui.horizontal(|ui| {
            ui.label("Volume");
            let mut percent = (self.playback.metronome_volume() * 100.0).round();
            let response = ui.add(
                super::grid::mixer::volume_slider(&mut percent, 0.0..=100.0)
                    .show_value(true)
                    .fixed_decimals(0)
                    .suffix(" %"),
            );
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_label("Click volume"));
            if response.changed() {
                self.set_metronome_volume(percent / 100.0);
            }
        });
        ui.add_space(4.0);
        ui.label("Sound");
        let chosen = self.playback.click_sound();
        for sound in gscore_play::ClickSound::ALL {
            ui.horizontal(|ui| {
                if ui.radio(chosen == sound, sound.label()).clicked() {
                    self.set_click_sound(sound);
                }
                let listen = ui
                    .small_button("Listen")
                    .on_hover_text("Play one bar of this click");
                ui.ctx().accesskit_node_builder(listen.id, |node| {
                    node.set_label(format!("Listen to {}", sound.label()));
                });
                if listen.clicked() {
                    self.set_click_sound(sound);
                    self.preview_click();
                }
            });
        }
        ui.label(
            RichText::new(
                "The built-in synthesizer plays this click; a MIDI output plays its own \
                 metronome sounds. The volume is also on the metronome's fader in the mixer.",
            )
            .weak(),
        );

        ui.separator();
        ui.heading("Count-in");
        let mut count_in = self.playback.count_in();
        if ui
            .add(style::switch(
                &mut count_in,
                "Count in before playback starts",
            ))
            .changed()
        {
            self.set_count_in(count_in);
        }
        ui.horizontal(|ui| {
            ui.label("Length");
            let mut bars = self.playback.count_in_bars();
            let response = egui::ComboBox::from_id_salt("settings_count_in_bars")
                .selected_text(bars_label(bars))
                .show_ui(ui, |ui| {
                    for choice in 1..=gscore_play::MAX_COUNT_IN_BARS {
                        ui.selectable_value(&mut bars, choice, bars_label(choice));
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("Count-in length");
                });
            if bars != self.playback.count_in_bars() {
                self.playback.set_count_in_bars(bars);
            }
        });
        let mut loops = self.playback.count_in_loops();
        if ui
            .add(style::switch(&mut loops, "Every time a loop starts"))
            .on_hover_text("Count in again each time a loop starts over")
            .changed()
        {
            self.playback.set_count_in_loops(loops);
        }
        ui.label(
            RichText::new(
                "The count-in clicks whether or not the metronome clicks during the song.",
            )
            .weak(),
        );
    }

    fn editor_tab(&mut self, ui: &mut Ui) {
        ui.heading("Score");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.view.theme, ThemeChoice::Light, "Light page");
            ui.radio_value(&mut self.view.theme, ThemeChoice::Dark, "Dark page");
            ui.radio_value(&mut self.view.theme, ThemeChoice::System, "Like the system")
                .on_hover_text("Dark when the desktop uses a dark appearance");
        });
        ui.add_space(6.0);
        ui.add(style::switch(
            &mut self.settings.audition_notes,
            "Play notes as they are entered",
        ))
        .on_hover_text(
            "A fret typed into the score sounds briefly with the track's instrument (not \
             while the song plays)",
        );
        ui.indent("wait_for_whole_frets", |ui| {
            ui.add_enabled(
                self.settings.audition_notes,
                style::switch(
                    &mut self.settings.wait_for_whole_frets,
                    "Wait for a second digit (frets 1 and 2)",
                ),
            )
            .on_hover_text(
                "A 1 or 2 may become 10 to 24: play it once the fret is complete (half a \
                 second later, or at the next key) instead of hearing 1, then 12",
            );
        });

        ui.add(style::switch(
            &mut self.settings.jazz_chords,
            "Jazz symbols for chords",
        ))
        .on_hover_text(
            "The chord window writes C\u{394} for Cmaj7, C-7 for Cm7 and C\u{f8} for Cm7b5. \
             Names already in the score stay",
        );

        ui.separator();
        ui.heading("Song grid");
        ui.add(style::switch(
            &mut self.settings.grid_stripes,
            "Stripe every other track row",
        ))
        .on_hover_text("A lighter background on every other row, to follow a track along");

        ui.separator();
        ui.heading("Playback");
        ui.add(style::switch(
            &mut self.settings.return_on_stop,
            "Return on Stop",
        ))
        .on_hover_text(
            "Return on Stop: Stop puts the cursor and selection back where playback \
             started. Off, the cursor stays on the last played beat. The song's end \
             always goes back there",
        );
        ui.add(style::switch(
            &mut self.settings.flowing_cursor,
            "Cursor glides between the notes while playing",
        ))
        .on_hover_text("Off, the playing cursor jumps from note to note");

        ui.separator();
        ui.heading("Shortcuts");
        ui.label(
            RichText::new(
                "Keys are typed characters or key names, so the same bindings work on \
                 QWERTY, QWERTZ and AZERTY. Changed shortcuts are stored with the app \
                 settings.",
            )
            .weak(),
        );
        if ui.button("Edit shortcuts…").clicked() {
            self.open_shortcut_editor();
        }

        // The browser saves by downloading: there is no file to save to automatically.
        #[cfg(not(target_arch = "wasm32"))]
        {
            ui.separator();
            ui.heading("Saving");
            ui.horizontal(|ui| {
                ui.add(style::switch(
                    &mut self.settings.save_automatically,
                    "Save songs automatically after",
                ));
                let minutes = ui.add_enabled(
                    self.settings.save_automatically,
                    egui::DragValue::new(&mut self.settings.save_automatically_minutes)
                        .range(super::autosave::MINUTES)
                        .suffix(" min"),
                );
                ui.ctx().accesskit_node_builder(minutes.id, |node| {
                    node.set_label("Minutes before saving automatically");
                });
            });
            ui.label(
                RichText::new(
                    "A song with a .gp file is saved to it once it has had unsaved changes \
                     this long. A song another program changed, or one with details Guitar \
                     Pro 7 cannot store, is skipped with a message (Save asks about it); a \
                     new song waits for Save.",
                )
                .weak(),
            );
        }

        ui.separator();
        ui.heading("Startup");
        ui.add(style::switch(
            &mut self.settings.reopen_last_file,
            "Reopen the tabs from last time at startup",
        ));
        ui.label(RichText::new("Files that are no longer there are skipped.").weak());
        #[cfg(not(target_arch = "wasm32"))]
        if self.offers_desktop_entry() {
            let mut in_menu = self.has_desktop_entry();
            if ui
                .add(style::switch(
                    &mut in_menu,
                    "Show GuitarScore in the applications menu",
                ))
                .changed()
            {
                self.set_desktop_entry(in_menu);
            }
            ui.label(
                RichText::new(
                    "Adds the menu entry and the icon for you only, so GuitarScore can be \
                     pinned to the dock. Kept pointing at this copy when it moves.",
                )
                .weak(),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.offers_file_association() {
            let mut associated = self.has_file_association();
            if ui
                .add(style::switch(
                    &mut associated,
                    "Open Guitar Pro files with GuitarScore",
                ))
                .changed()
            {
                self.set_file_association(associated);
            }
            let how = if cfg!(windows) {
                "GuitarScore is added to \"Open with\" for .gp, .gpx, .gp5, .gp4 and .gp3 \
                 files, for you only. To open them with a double click, choose GuitarScore \
                 there once with \"Always\": Windows lets only you set the default."
            } else {
                "A double click on a .gp, .gpx, .gp5, .gp4 or .gp3 file opens it in \
                 GuitarScore. For you only; kept pointing at this copy when it moves."
            };
            ui.label(RichText::new(how).weak());
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            ui.separator();
            ui.heading("Updates");
            let mut daily = self.settings.check_for_updates == Some(true);
            if ui
                .add(style::switch(
                    &mut daily,
                    "Check for a new version once a day",
                ))
                .changed()
            {
                self.settings.check_for_updates = Some(daily);
            }
            ui.label(
                RichText::new(
                    "Asks GitHub for the latest release; nothing about you or your songs is \
                     sent. A newer version is shown with a link to its download page.",
                )
                .weak(),
            );
            let mut install = self.settings.install_updates;
            if ui
                .add(style::switch(
                    &mut install,
                    "Offer to download and replace an update",
                ))
                .changed()
            {
                self.settings.install_updates = install;
            }
            let mut pre_releases = self.settings.update_pre_releases;
            if ui
                .add(style::switch(&mut pre_releases, "Also offer pre-releases"))
                .changed()
            {
                self.settings.update_pre_releases = pre_releases;
            }
            ui.label(
                RichText::new(
                    "The button appears only for a copy the app may replace itself (an \
                     AppImage, an extracted folder or a macOS app you own). It never \
                     downloads anything before you click, and says what it will replace.",
                )
                .weak(),
            );
        }

        ui.separator();
        ui.heading("Autosave");
        ui.horizontal(|ui| {
            ui.label("Recovery snapshot");
            let mut seconds = self.settings.autosave_seconds;
            let response = egui::ComboBox::from_id_salt("settings_autosave")
                .selected_text(autosave_label(seconds))
                .show_ui(ui, |ui| {
                    for choice in [30, 60, 120, 300, 0] {
                        ui.selectable_value(&mut seconds, choice, autosave_label(choice));
                    }
                });
            ui.ctx()
                .accesskit_node_builder(response.response.id, |node| {
                    node.set_label("Recovery snapshot");
                });
            if seconds != self.settings.autosave_seconds {
                self.settings.autosave_seconds = seconds;
            }
        });
        ui.label(
            RichText::new(
                "The journal records every edit; this is how often a full snapshot is added. \
                 Applies to documents opened afterwards.",
            )
            .weak(),
        );

        if ui.button("Save settings now").clicked() {
            self.save_settings();
        }
    }

    /// The keymap editor's window, if it is open.
    pub(super) fn open_shortcut_editor(&mut self) {
        self.open_shortcuts();
    }
}

/// The Song tab: the fields (in two columns where the window is wide enough) and the notes
/// in the room they leave. Long notes scroll in their field; where even the fields do not
/// fit (a phone on its side), the tab scrolls. Not `editable`: the fields only show.
fn song_tab(ui: &mut Ui, window: &mut SettingsWindow, editable: bool) {
    // Everything is inside one scroll area that fills the window, like the other tabs': a
    // window that can be resized grows to whatever its contents need, so contents sized
    // from its room must not stand outside a scroll area, or the window grows a little
    // every frame.
    let room = ui.available_height();
    let spacing = ui.spacing().item_spacing.y;
    egui::ScrollArea::vertical()
        .id_salt("song_tab")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                let top = ui.cursor().top();
                song_fields(ui, window);
                let mut pickup = window.pickup.unwrap_or(false);
                let switch = style::switch(&mut pickup, "First bar is a pickup (upbeat)");
                let switch = ui.add_enabled(window.pickup.is_some(), switch);
                if window.pickup.is_some() {
                    window.pickup = Some(pickup);
                }
                switch.on_hover_text(
                    "The first bar lasts only as long as its notes, and the next one follows at \
                     once. Take the rests that are left in it out",
                );
                ui.label(SongTextField::Notes.label());
                let used = ui.cursor().top() - top;
                let height = (room - used - 2.0 * spacing).max(NOTES_MIN_HEIGHT);
                song_notes(ui, window, height);
            });
        });
}

/// The song's fields and its tempo: two label and field pairs a row where there is room
/// for them, one on a narrow screen.
fn song_fields(ui: &mut Ui, window: &mut SettingsWindow) {
    if window.base == SongInfo::default() && window.draft == SongInfo::default() {
        ui.label(RichText::new("Open a song to edit its information.").weak());
    }
    let width = ui.available_width();
    let gap = 24.0;
    let spacing = 8.0;
    let columns = if width >= 2.0 * (FIELD_LABEL + FIELD_MIN + spacing) + gap {
        2
    } else {
        1
    };
    let field = ((width - (columns - 1) as f32 * gap) / columns as f32 - FIELD_LABEL - spacing)
        .clamp(FIELD_MIN.min(width / 2.0), FIELD_MAX);
    let fields: Vec<SongTextField> = SONG_TEXT_FIELDS
        .iter()
        .copied()
        .filter(|field| *field != SongTextField::Notes)
        .collect();
    // The text fields, then the tempo in the last place; each row of `columns` places
    // is a label of one width and its field, so the columns line up.
    let places = fields.len() + 1;
    let height = ui.spacing().interact_size.y;
    for row in (0..places).collect::<Vec<_>>().chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for &place in row {
                if place % columns != 0 {
                    ui.add_space(gap - spacing);
                }
                let label = fields.get(place).map_or("Tempo", |field| field.label());
                ui.allocate_ui_with_layout(
                    egui::vec2(FIELD_LABEL, height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(FIELD_LABEL);
                        ui.label(label);
                    },
                );
                match fields.get(place) {
                    Some(text_field) => {
                        let mut text = text_field.get(&window.draft);
                        let response = ui.add_sized(
                            egui::vec2(field, height),
                            egui::TextEdit::singleline(&mut text),
                        );
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label(format!("{} field", text_field.label()));
                        });
                        style::select_when_tabbed_into(ui, &response, &text);
                        if response.changed() {
                            text_field.set(&mut window.draft, &text);
                        }
                    }
                    None => {
                        let response = ui.add(
                            egui::DragValue::new(&mut window.draft.tempo)
                                .range(1..=MAX_TEMPO)
                                .suffix(" BPM"),
                        );
                        ui.ctx()
                            .accesskit_node_builder(response.id, |node| node.set_label("Tempo"));
                    }
                }
            }
        });
    }
}

/// The song's notes, `height` tall: longer notes scroll inside the field.
fn song_notes(ui: &mut Ui, window: &mut SettingsWindow, height: f32) {
    let mut notes = SongTextField::Notes.get(&window.draft);
    let response = egui::ScrollArea::vertical()
        .id_salt("song_notes")
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut notes)
                    .desired_width(f32::INFINITY)
                    .min_size(egui::vec2(0.0, height)),
            )
        })
        .inner;
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label("Notes field"));
    if response.changed() {
        SongTextField::Notes.set(&mut window.draft, &notes);
    }
}

/// The autosave choices, as the combo box shows them.
/// "1 bar", "2 bars", ...
pub(super) fn bars_label(bars: u8) -> String {
    if bars == 1 {
        "1 bar".to_owned()
    } else {
        format!("{bars} bars")
    }
}

fn autosave_label(seconds: u64) -> String {
    match seconds {
        0 => "only after many edits".to_owned(),
        seconds if seconds < 60 => format!("every {seconds} seconds"),
        seconds if seconds % 60 == 0 => format!("every {} minutes", seconds / 60),
        seconds => format!("every {seconds} seconds"),
    }
}
