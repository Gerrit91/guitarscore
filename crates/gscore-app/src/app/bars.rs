//! Menus and the status bar (the toolbar is in `toolbar.rs`; the messages in `messages.rs`).

use egui::{Align, Layout as UiLayout};
use gscore_edit::{ActionId, Request};

use super::GuitarScoreApp;
use super::page_menu::{self, Section};
use super::paged_menu;
use crate::state::ThemeChoice;

impl GuitarScoreApp {
    /// A fixed chord (`Cmd+Shift++`) as this platform writes it, for keys the keymap does
    /// not hold (the interface zoom).
    fn chord_label(&self, chord: &str) -> String {
        gscore_edit::Chord::parse(chord)
            .map(|chord| self.keymap.label(&chord))
            .unwrap_or_default()
    }

    /// A menu entry for `action`, with its keys from the keymap as the shortcut text.
    fn action_button(&self, ui: &mut egui::Ui, action: ActionId, enabled: bool) -> bool {
        let key = super::toolbar::menu_shortcut(&self.keymap, action);
        let button = egui::Button::new(action.label()).shortcut_text(key);
        ui.add_enabled(enabled, button).clicked()
    }

    /// The menu bar; returns where its last menu ends (the title is kept clear of it).
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) -> f32 {
        let mut choices = Vec::new();
        let mut end = ui.cursor().left();
        // egui's menu bar look (titles without a frame or fill until hovered), with a
        // little more room around each title so the hover background is not tight against
        // the text. A style of our own replaces egui's whole menu bar style, so it starts
        // from egui's.
        let menu_style = |style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            style.spacing.button_padding = egui::vec2(6.0, 2.0);
        };
        // Clicks inside a menu are the pages' to handle: a row with a chevron opens its page
        // in the same panel and leaves the menu open (see `paged_menu`).
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        egui::MenuBar::new()
            .style(menu_style)
            .config(config)
            .ui(ui, |ui| {
                top_menu(ui, "File", |ui| {
                    if self.action_button(ui, ActionId::NewSong, true) {
                        self.new_song(ui.ctx());
                        ui.close();
                    }
                    if self.action_button(ui, ActionId::OpenFile, true) {
                        self.ask_open(ui.ctx());
                    }
                    let mut chosen = None;
                    let mut clear = false;
                    let mut search = false;
                    paged_menu::submenu(ui, "Open Recent", |ui| {
                        if !self.settings.has_recent_files() {
                            ui.label("No recent files");
                        }
                        for path in &self.settings.pinned_recent_files {
                            let name = path.file_name().map_or_else(
                                || path.display().to_string(),
                                |name| name.to_string_lossy().into_owned(),
                            );
                            if ui
                                .button(name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                chosen = Some(path.clone());
                                ui.close();
                            }
                        }
                        if !self.settings.pinned_recent_files.is_empty()
                            && !self.settings.recent_files.is_empty()
                        {
                            ui.separator();
                        }
                        let listed = crate::settings::MENU_RECENT_FILES;
                        for path in self.settings.recent_files.iter().take(listed) {
                            if self.settings.is_recent_pinned(path) {
                                continue;
                            }
                            let name = path.file_name().map_or_else(
                                || path.display().to_string(),
                                |name| name.to_string_lossy().into_owned(),
                            );
                            if ui
                                .button(name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                chosen = Some(path.clone());
                                ui.close();
                            }
                        }
                        ui.separator();
                        // The older ones are found by name.
                        if self.settings.recent_files.len() > listed
                            && ui
                                .button("Search Recent Songs…")
                                .on_hover_text("Type a part of its name")
                                .clicked()
                        {
                            search = true;
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                !self.settings.recent_files.is_empty(),
                                egui::Button::new("Clear recent files"),
                            )
                            .clicked()
                        {
                            clear = true;
                            ui.close();
                        }
                    });
                    if clear {
                        self.settings.clear_recent_files();
                        self.save_settings();
                    }
                    if search {
                        self.command_palette = Some(super::command_palette::Palette::songs());
                    }
                    if let Some(path) = chosen {
                        self.open(path, ui.ctx());
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui
                        .add_enabled(self.can_compare(), egui::Button::new("Compare with…"))
                        .on_hover_text(
                            "Choose a Guitar Pro song and see how the open song differs from it",
                        )
                        .on_disabled_hover_text("Open a song first")
                        .clicked()
                    {
                        self.pick_song_to_compare(ui.ctx());
                        ui.close();
                    }
                    let has_document = self.document().is_some();
                    if self.action_button(ui, ActionId::Save, has_document) {
                        self.request(Request::Save, ui.ctx());
                    }
                    if self.action_button(ui, ActionId::SaveAs, has_document) {
                        self.save_as_active(ui.ctx());
                    }
                    if self.templates_folder.is_some()
                        && ui
                            .add_enabled(has_document, egui::Button::new("Save as template…"))
                            .on_hover_text(
                                "Keep this song's tracks, sounds and page for new songs",
                            )
                            .on_disabled_hover_text("Open a song first")
                            .clicked()
                    {
                        self.ask_save_template();
                        ui.close();
                    }
                    let any_dirty = self.tabs.iter().any(|tab| tab.document.is_dirty());
                    if self.action_button(ui, ActionId::SaveAll, any_dirty) {
                        self.save_all(ui.ctx());
                        ui.close();
                    }
                    if self.action_button(ui, ActionId::Print, has_document) {
                        self.print_active(ui.ctx());
                        ui.close();
                    }
                    paged_menu::submenu(ui, "Import", |ui| {
                        if ui.button("MIDI…").clicked() {
                            self.ask_import_midi(ui.ctx());
                            ui.close();
                        }
                        if ui.button("MusicXML…").clicked() {
                            self.ask_import_musicxml(ui.ctx());
                            ui.close();
                        }
                        if ui.button("TuxGuitar…").clicked() {
                            self.ask_import_tuxguitar(ui.ctx());
                            ui.close();
                        }
                        if ui
                            .button("Share Link…")
                            .on_hover_text("Open the song of a GuitarScore share link")
                            .clicked()
                        {
                            self.ask_open_share_link();
                            ui.close();
                        }
                    });
                    let mut export = None;
                    let has_selection = self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.editor().selection().is_some());
                    let mut stems = false;
                    let mut share = false;
                    let mut transparent = self.settings.transparent_images;
                    ui.add_enabled_ui(has_document, |ui| {
                        paged_menu::submenu(ui, "Export", |ui| {
                            use crate::export::ExportFormat;
                            let formats = ExportFormat::ALL.into_iter();
                            for format in formats.filter(|format| format.available()) {
                                // The audio formats are one submenu, where the first of them is.
                                if let ExportFormat::Audio(audio) = format {
                                    if audio == gscore_audio::AudioFileFormat::Wav {
                                        paged_menu::submenu(ui, "Audio", |ui| {
                                            for format in ExportFormat::ALL {
                                                if matches!(format, ExportFormat::Audio(_))
                                                    && ui.button(format.short_label()).clicked()
                                                {
                                                    export = Some(format);
                                                    ui.close();
                                                }
                                            }
                                        });
                                    }
                                    continue;
                                }
                                let on = format != ExportFormat::Selection || has_selection;
                                let button = egui::Button::new(format.label());
                                let mut entry = ui
                                    .add_enabled(on, button)
                                    .on_disabled_hover_text("Select some bars first");
                                if let Some(tip) = format.loses_details() {
                                    entry = entry.on_hover_text(tip);
                                }
                                if entry.clicked() {
                                    export = Some(format);
                                    ui.close();
                                }
                            }
                            ui.separator();
                            ui.checkbox(&mut transparent, "Transparent PNG images")
                                .on_hover_text(
                                    "The PNG images have a transparent background, to lay them \
                                     over a video or a page of another color",
                                );
                            ui.separator();
                            if ui
                                .button("Share Link…")
                                .on_hover_text(
                                    "A link that opens this song in the browser version, with its \
                                 video and sync points",
                                )
                                .clicked()
                            {
                                share = true;
                                ui.close();
                            }
                            // Audio export is not in the browser build yet.
                            if !ExportFormat::Audio(gscore_audio::AudioFileFormat::Wav).available()
                            {
                                return;
                            }
                            ui.separator();
                            if ui
                            .button("Stems (WAV)…")
                            .on_hover_text(
                                "A file per track, for mixing in another program: choose the \
                                 tracks, their names and format",
                            )
                            .clicked()
                        {
                            stems = true;
                            ui.close();
                        }
                        });
                    });
                    if transparent != self.settings.transparent_images {
                        self.settings.transparent_images = transparent;
                        self.save_settings();
                    }
                    if stems {
                        self.open_stems_window();
                    }
                    if let Some(format) = export {
                        self.ask_export(format, ui.ctx());
                    }
                    if share {
                        self.share_link_active(ui.ctx());
                    }
                    // Syncing the song to a recording and an optional video (M27).
                    ui.separator();
                    ui.add_enabled_ui(has_document, |ui| {
                        let has_audio = self.links_recording();
                        let has_video = self.links_video();
                        let video_available = self.video.available();
                        paged_menu::submenu(ui, "Sync Audio…", |ui| {
                            if ui
                                .button("Link Audio…")
                                .on_hover_text(if cfg!(target_arch = "wasm32") {
                                    "Play the song along with a recording of it (WAV, MP3, M4A, \
                                 …); the browser keeps a copy, so it plays again after a reload"
                                } else {
                                    "Play the song along with a recording of it (WAV, FLAC, MP3, \
                                 Ogg, M4A, …); the recording is kept with the song as a path"
                                })
                                .clicked()
                            {
                                self.link_recording(ui.ctx());
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_audio, egui::Button::new("Unlink Audio"))
                                .on_hover_text(
                                    "Take the recording and its sync points away from the song \
                                 (one undo step); a linked YouTube video stays",
                                )
                                .on_disabled_hover_text("No audio is linked to this song")
                                .clicked()
                            {
                                self.ask_unlink_recording();
                                ui.close();
                            }
                            let (mut in_file, why_not) = self.recording_in_file();
                            let save = ui
                                .add_enabled(
                                    why_not.is_none(),
                                    egui::Checkbox::new(
                                        &mut in_file,
                                        "Save the Audio in the File",
                                    ),
                                )
                                .on_hover_text(self.in_file_tip())
                                .on_disabled_hover_text(
                                    self.not_in_file_tip(why_not.unwrap_or_default()),
                                );
                            if why_not.is_none() && save.contains_pointer() {
                                self.size_recording(ui.ctx());
                            }
                            if save.changed() {
                                self.save_recording_in_file(in_file);
                            }
                            ui.separator();
                            if ui
                            .add_enabled(
                                has_audio && video_available,
                                egui::Button::new("Link YouTube Video…"),
                            )
                            .on_hover_text(
                                "Play the song along with a YouTube video of it, in a window \
                                 that can be moved; the video follows the recording's sync",
                            )
                            .on_disabled_hover_text(if !has_audio {
                                "Link audio first: the video follows the recording's sync points"
                            } else {
                                "This build has no video player (GTK 4 + WebKitGTK 6.0 on Linux)"
                            })
                            .clicked()
                        {
                            self.ask_for_video();
                            ui.close();
                        }
                            if has_video {
                                let label = if self.video.hidden {
                                    "Show the Video Window"
                                } else {
                                    "Hide the Video Window"
                                };
                                if ui.button(label).clicked() {
                                    self.video.hidden = !self.video.hidden;
                                    ui.close();
                                }
                                if ui.button("Unlink YouTube Video").clicked() {
                                    self.unlink_video();
                                    ui.close();
                                }
                            }
                        });
                    });
                    ui.separator();
                    if self.action_button(ui, ActionId::OpenSettings, true) {
                        self.open_settings_window();
                        ui.close();
                    }
                    ui.separator();
                    if self.action_button(
                        ui,
                        ActionId::CloseTab,
                        self.tabs.get(self.active).is_some(),
                    ) {
                        self.close_tab(self.active);
                        ui.close();
                    }
                    if self.action_button(ui, ActionId::CloseAll, !self.tabs.is_empty()) {
                        self.close_all(ui.ctx());
                        ui.close();
                    }
                    // A browser tab is closed by the browser, not from the page.
                    if cfg!(not(target_arch = "wasm32"))
                        && self.action_button(ui, ActionId::Quit, true)
                    {
                        // Asks about unsaved changes first, like the window's close button.
                        self.request_close(ui.ctx());
                    }
                });
                top_menu(ui, "Edit", |ui| {
                    let (can_undo, can_redo) = self.document().map_or((false, false), |d| {
                        (d.editor().can_undo(), d.editor().can_redo())
                    });
                    for (action, enabled) in
                        [(ActionId::Undo, can_undo), (ActionId::Redo, can_redo)]
                    {
                        if self.action_button(ui, action, enabled) {
                            self.perform_action(gscore_edit::Action::Plain(action), ui.ctx());
                        }
                    }
                    ui.separator();
                    let has_document = self.document().is_some();
                    for action in [
                        ActionId::Cut,
                        ActionId::Copy,
                        ActionId::CopyAllTracks,
                        ActionId::Paste,
                        ActionId::PasteAround,
                        ActionId::SelectAll,
                    ] {
                        if self.action_button(ui, action, has_document) {
                            self.perform_action(gscore_edit::Action::Plain(action), ui.ctx());
                        }
                    }
                    ui.separator();
                    if self.action_button(ui, ActionId::ShowHistory, true) {
                        self.open_history();
                        ui.close();
                    }
                    ui.separator();
                    let has_document = self.document().is_some();
                    for action in [
                        ActionId::InsertBeat,
                        ActionId::DeleteBeat,
                        ActionId::InsertMeasure,
                        ActionId::DeleteMeasure,
                        ActionId::ClearNote,
                        ActionId::DurationShorter,
                        ActionId::DurationLonger,
                    ] {
                        if self.action_button(ui, action, has_document) {
                            self.perform_action(gscore_edit::Action::Plain(action), ui.ctx());
                        }
                    }
                });
                top_menu(ui, "View", |ui| {
                    ui.checkbox(&mut self.view.show_track_grid, "Track grid");
                    ui.checkbox(&mut self.view.show_track_panel, "Track panel");
                    ui.checkbox(&mut self.view.show_edit_panel, "Edit palette");
                    // The strip can open without a recording: it then offers the recording picker.
                    if self.document().is_some()
                        && ui
                            .checkbox(&mut self.view.show_sync_strip, "Sync strip")
                            .on_hover_text("The strip with the recording and the sync points")
                            .changed()
                    {
                        self.save_settings();
                    }
                    let key =
                        super::toolbar::menu_shortcut(&self.keymap, ActionId::TogglePracticeView);
                    if ui
                        .add(egui::Button::new("Practice view").shortcut_text(key))
                        .on_hover_text(
                            "For phones and tablets: the score, play, loop and speed, sized for a \
                         finger; its menu leads back here",
                        )
                        .clicked()
                    {
                        self.toggle_practice_view();
                        ui.close();
                    }
                    // The bottom panel shows the measure grid or the mixer (F3 switches them).
                    let key = super::toolbar::menu_shortcut(&self.keymap, ActionId::ToggleMixer);
                    if ui
                        .add(
                            egui::Button::selectable(self.view.grid_mixer, "Mixer")
                                .shortcut_text(key),
                        )
                        .on_hover_text(
                            "The mixer strips in the bottom panel, instead of the measure grid",
                        )
                        .clicked()
                    {
                        self.toggle_mixer();
                        ui.close();
                    }
                    if ui
                        .button("Reset panel sizes")
                        .on_hover_text(
                            "The side panels and the song grid go back to their usual sizes",
                        )
                        .clicked()
                    {
                        self.reset_panel_sizes();
                        ui.close();
                    }
                    ui.separator();
                    ui.radio_value(&mut self.view.theme, ThemeChoice::Light, "Light score");
                    ui.radio_value(&mut self.view.theme, ThemeChoice::Dark, "Dark score");
                    ui.radio_value(
                        &mut self.view.theme,
                        ThemeChoice::System,
                        "Score like the system",
                    );
                    ui.separator();
                    for view in crate::state::ScoreView::ALL {
                        ui.radio_value(&mut self.view.score_view, view, view.label());
                    }
                    ui.separator();
                    self.score_view_menu(ui);
                    ui.separator();
                    // The score's zoom: one row of controls that leaves the menu open, so a few
                    // steps can be taken in a row.
                    // Each with its first key, as the menu entries show one.
                    let hint = |action: ActionId| {
                        let key = super::toolbar::menu_shortcut(&self.keymap, action);
                        if key.is_empty() {
                            action.label().to_owned()
                        } else {
                            format!("{} ({key})", action.label())
                        }
                    };
                    let (zoom_in, zoom_out, zoom_reset) = (
                        hint(ActionId::ZoomIn),
                        hint(ActionId::ZoomOut),
                        hint(ActionId::ZoomReset),
                    );
                    let zoom = self.view.zoom();
                    paged_menu::inline_row(ui, "Zoom", |ui| {
                        if paged_menu::inline_button(ui, "+", &zoom_in).clicked() {
                            self.view.zoom_in();
                        }
                        if paged_menu::inline_button(
                            ui,
                            &format!("{:.0} %", zoom * 100.0),
                            &zoom_reset,
                        )
                        .clicked()
                        {
                            self.view.set_zoom(1.0);
                        }
                        if paged_menu::inline_button(ui, "−", &zoom_out).clicked() {
                            self.view.zoom_out();
                        }
                    });
                    // The whole interface: plain entries that close the menu (the open menu
                    // would grow or shrink under the pointer, so no buttons that keep it
                    // open). Ctrl+Shift with +, - and 0 (read in `interface_zoom_keys`, not
                    // from the keymap).
                    if ui
                        .add(
                            egui::Button::new("Larger interface")
                                .shortcut_text(self.chord_label("Cmd+Shift++")),
                        )
                        .on_hover_text("Menus, panels and icons larger")
                        .clicked()
                    {
                        self.view.interface_larger();
                    }
                    if ui
                        .add(
                            egui::Button::new("Smaller interface")
                                .shortcut_text(self.chord_label("Cmd+Shift+-")),
                        )
                        .on_hover_text("Menus, panels and icons smaller")
                        .clicked()
                    {
                        self.view.interface_smaller();
                    }
                    if ui
                        .add(
                            egui::Button::new("Normal interface size")
                                .shortcut_text(self.chord_label("Cmd+Shift+0")),
                        )
                        .clicked()
                    {
                        self.view.set_interface_zoom(1.0);
                    }
                    ui.separator();
                    if self.action_button(ui, ActionId::ToggleFullscreen, true) {
                        self.perform_action(
                            gscore_edit::Action::Plain(ActionId::ToggleFullscreen),
                            ui.ctx(),
                        );
                        ui.close();
                    }
                });
                // Guitar Pro's order: the track, its bars, their notes.
                for (title, section) in [
                    ("Track", Section::Track),
                    ("Bar", Section::Bar),
                    ("Note", Section::Note),
                ] {
                    ui.add_enabled_ui(self.document().is_some(), |ui| {
                        top_menu(ui, title, |ui| {
                            if let Some(tab) = self.tabs.get(self.active) {
                                let shown = tab.shown_tracks();
                                page_menu::with_target(&tab.document, &shown, |target| {
                                    page_menu::section(
                                        ui,
                                        section,
                                        target,
                                        &self.keymap,
                                        &mut choices,
                                    );
                                });
                            }
                        });
                    });
                }
                top_menu(ui, "Tools", |ui| {
                    if self.action_button(ui, ActionId::CommandPalette, true) {
                        self.perform_action(
                            gscore_edit::Action::Plain(ActionId::CommandPalette),
                            ui.ctx(),
                        );
                        ui.close();
                    }
                    ui.separator();
                    let has_document = self.document().is_some();
                    if ui
                        .add_enabled(has_document, egui::Button::new("Transpose…"))
                        .on_hover_text(
                            "Transpose the whole song or the shown track, its sound or the notes \
                         themselves",
                        )
                        .clicked()
                    {
                        self.open_transpose();
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_document, egui::Button::new("Palm mutes and let ring…"))
                        .on_hover_text(
                            "Palm mute many notes at once or let them ring, or take that off: those of \
                         the selection or the track on the strings and frets you choose",
                        )
                        .clicked()
                    {
                        self.open_note_marks(gscore_edit::NoteMark::PalmMute);
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_document, egui::Button::new("Fingering…"))
                        .on_hover_text(
                            "Play the selection or the track in other frets, at the same pitch",
                        )
                        .clicked()
                    {
                        self.open_fingering();
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_document, egui::Button::new("Fill bars with rests…"))
                        .on_hover_text(
                            "Find the bars with too few or too many beats, and add the \
                         missing rests or remove extra ones",
                        )
                        .clicked()
                    {
                        self.open_bar_lengths();
                        ui.close();
                    }
                    if ui
                        .add_enabled(has_document, egui::Button::new("Track colors…"))
                        .on_hover_text("Color all tracks, or those you tick, with a gradient")
                        .clicked()
                    {
                        self.open_track_colors();
                        ui.close();
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui
                        .button("Convert files…")
                        .on_hover_text(
                            "Convert every readable file in a folder to one Guitar Pro format, \
                             without overwriting any existing file",
                        )
                        .clicked()
                    {
                        self.open_batch_convert();
                        ui.close();
                    }
                    if self.action_button(ui, ActionId::SoundAutomation, has_document) {
                        let track = self.tabs.get(self.active).map_or(0, |tab| tab.track);
                        self.open_sound_automation(track);
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button("Tuner…")
                        .on_hover_text(if cfg!(target_arch = "wasm32") {
                            "A reference tone for tuning by ear"
                        } else {
                            "Listen to an instrument or play a reference tone"
                        })
                        .clicked()
                    {
                        self.open_tuner();
                        ui.close();
                    }
                    ui.separator();
                    if let Some(on) = self.document().map(|d| d.editor().step_entry())
                        && ui
                            .add(egui::Button::selectable(on, "Step entry").shortcut_text(
                                super::toolbar::menu_shortcut(
                                    &self.keymap,
                                    ActionId::ToggleStepEntry,
                                ),
                            ))
                            .on_hover_text("Each note, chord or rest entered moves the cursor on")
                            .clicked()
                    {
                        self.perform_action(
                            gscore_edit::Action::Plain(ActionId::ToggleStepEntry),
                            ui.ctx(),
                        );
                        ui.close();
                    }
                    // The note tools: each entry opens its window, or closes it again.
                    for tool in super::note_tools::NoteTool::ALL {
                        let mut open = self.note_tools.is_open(tool);
                        if ui
                            .checkbox(&mut open, tool.title())
                            .on_hover_text(tool.tip())
                            .clicked()
                        {
                            self.toggle_note_tool(tool);
                            ui.close();
                        }
                    }
                });
                top_menu(ui, "Help", |ui| {
                    let checking = self.checking_for_updates();
                    let label = if checking {
                        "Checking for updates…"
                    } else {
                        "Check for updates…"
                    };
                    if ui
                        .add_enabled(!checking, egui::Button::new(label))
                        .clicked()
                    {
                        self.check_for_updates(ui.ctx());
                        ui.close();
                    }
                    // The last resort when the browser keeps serving an old build.
                    #[cfg(target_arch = "wasm32")]
                    if ui
                        .button("Clear cached app files")
                        .on_hover_text(
                            "Removes this site's cached copy of the app and its service worker, \
                         then reloads from the network. Songs and settings are kept.",
                        )
                        .clicked()
                    {
                        super::about::clear_cached_app_files();
                        ui.close();
                    }
                    if ui.button("Show app logs…").clicked() {
                        self.open_logs();
                        ui.close();
                    }
                    if ui.button("About GuitarScore").clicked() {
                        self.open_about();
                        ui.close();
                    }
                });
                end = ui.cursor().left();
            });
        let ctx = ui.ctx().clone();
        self.run_menu_choices(choices, &ctx);
        end
    }

    /// The keys bound to `action`, as a tooltip suffix: " (Ctrl+S)".
    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        // Opening shows in the status bar (always present) rather than a panel of its own,
        // so the page does not jump when it appears.
        let progress = self.tasks.open_progress().cloned();
        let mut cancel = false;
        ui.horizontal(|ui| {
            match &progress {
                Some(progress) => {
                    ui.label("Opening…");
                    if let Some(fraction) = progress.fraction() {
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(200.0)
                                .desired_height(12.0)
                                .show_percentage(),
                        );
                    } else {
                        ui.add(egui::Spinner::new().size(14.0));
                    }
                    if progress.importing() {
                        ui.label("Importing…");
                    }
                    if ui.link("Cancel").clicked() {
                        cancel = true;
                    }
                    // Keep the progress and the spinner moving.
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
                None => {
                    // Loading sounds first (left of the file name), so it is seen as the
                    // app starts; Play waits for it rather than reporting keep-up errors.
                    if self.playback.is_loading()
                        && sounds_loading(ui, self.playback.load_progress())
                    {
                        self.playback.cancel_loading();
                    }
                    if let Some(document) = self.document() {
                        // The file name only (screenshots stay the same wherever the file
                        // is); the full path on hover.
                        let path = document.path();
                        let name = path.file_name().map_or_else(
                            || path.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        let name = if document.is_dirty() {
                            format!("{name} (changed)")
                        } else {
                            name
                        };
                        ui.label(name).on_hover_text(path.display().to_string());
                        // A background job (a save, a file dialog, an export) in progress.
                        if self.tasks.busy() {
                            ui.add(egui::Spinner::new().size(14.0))
                                .on_hover_text("Working…");
                        }
                        if let Some(status) = &self.status {
                            ui.separator();
                            ui.label(status);
                        }
                    } else {
                        ui.label("No file open");
                        if self.tasks.busy() {
                            ui.add(egui::Spinner::new().size(14.0))
                                .on_hover_text("Working…");
                        }
                    }
                }
            }
            // The audio load in the corner, then the open document's counts, page and
            // cursor, on the right.
            let load = self.playback.audio_load();
            let rate = self.playback.device_sample_rate();
            if self.document().is_none() {
                ui.with_layout(UiLayout::right_to_left(Align::Center), |ui| {
                    let _shown = self.status_meters(ui, load, rate, true);
                });
            }
            // The texts first: the zoom beside them changes the view.
            let texts = self.document().map(|document| {
                let song = document.song();
                let counts = format!(
                    "{}, {}",
                    count(song.measure_count(), "measure"),
                    count(song.track_count(), "track")
                );
                // Recorded by the page view; the view may have switched since.
                let page = self
                    .tabs
                    .get(self.active)
                    .and_then(|tab| tab.page_info)
                    .filter(|_| self.view.score_view.on_pages())
                    .map(|(page, pages)| format!("Page {page} of {pages}"));
                let cursor = document.editor().cursor();
                // On standard notation the note says more than the string behind it.
                let on = document.editor().staff_cursor_name().map_or_else(
                    || format!("string {}", cursor.string),
                    |note| format!("note {note}"),
                );
                let mut at = format!(
                    "Measure {}, beat {}, {on}",
                    cursor.measure.get() + 1,
                    cursor.beat.get() + 1,
                );
                // Its button may be scrolled away in the palette.
                if cursor.voice.get() > 0 {
                    at.push_str(&format!(", voice {}", cursor.voice.get() + 1));
                }
                let cursors = document.editor().cursors().len();
                if cursors > 1 {
                    at = format!("{cursors} cursors");
                }
                (counts, page, at)
            });
            if let Some((counts, page, at)) = texts {
                // A narrow window (a phone) keeps what matters most and leaves the rest
                // out, so nothing runs over the file name: the zoom, then the cursor.
                let width = ui.max_rect().width();
                let (show_at, show_rest) = (width >= 600.0, width >= 900.0);
                ui.with_layout(UiLayout::right_to_left(Align::Center), |ui| {
                    if self.status_meters(ui, load, rate, show_at) {
                        ui.separator();
                    }
                    // The score's zoom, left of the audio load.
                    self.status_zoom(ui);
                    if show_rest {
                        ui.separator();
                        ui.label(counts);
                        if let Some(page) = page {
                            ui.separator();
                            ui.label(page);
                        }
                    }
                    if show_at {
                        ui.separator();
                        ui.label(at);
                    }
                });
            }
        });
        if cancel {
            self.tasks.cancel_open();
        }
    }

    /// The meters in the corner, right beside each other: MIDI in, MIDI out (with `midi`)
    /// and the audio load. Returns whether any was shown.
    fn status_meters(
        &mut self,
        ui: &mut egui::Ui,
        load: Option<f32>,
        rate: Option<u32>,
        midi: bool,
    ) -> bool {
        let spacing = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 3.0);
        let shown = audio_load(ui, load, rate);
        #[cfg(not(target_arch = "wasm32"))]
        if midi {
            self.show_midi_lights(ui);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = midi;
        ui.spacing_mut().item_spacing.x = spacing;
        shown
    }
}

/// The SoundFont loading progress, while the built-in synthesizer loads: "Loading
/// sounds…", a slim progress bar (a spinner until the size is known) and a Cancel link.
/// Returns whether Cancel was clicked.
fn sounds_loading(ui: &mut egui::Ui, progress: Option<(u64, u64)>) -> bool {
    ui.label("Loading sounds…");
    let (fraction, text) = match progress {
        Some((done, total)) if total > 0 => {
            let percent = u16::try_from(done.saturating_mul(100).checked_div(total).unwrap_or(0))
                .unwrap_or(0)
                .min(100);
            (f32::from(percent) / 100.0, format!("{percent}%"))
        }
        _ => (0.0, String::new()),
    };
    ui.add(
        egui::ProgressBar::new(fraction)
            .text(text)
            .animate(fraction <= 0.0)
            .desired_width(80.0)
            .desired_height(12.0),
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
    let cancel = ui.link("Cancel").clicked();
    ui.separator();
    cancel
}

/// "1 track", "3 tracks".
fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// From this audio load the CPU bar turns red.
const OVERLOAD: f32 = 0.9;

/// How strongly a meter or light of the status bar that has nothing to show is drawn.
pub(super) const UNUSED: f32 = 0.18;
/// The size of each.
pub(super) const METER: egui::Vec2 = egui::vec2(5.0, 14.0);

/// The built-in synthesizer's audio load (`load`, 1 = all of each buffer's time at
/// `rate`): a small green bar filling from the bottom, red from [`OVERLOAD`]; dimmed while
/// the synthesizer does not run; hovering names it. Returns whether it was shown: a browser
/// does not tell the load.
fn audio_load(ui: &mut egui::Ui, load: Option<f32>, rate: Option<u32>) -> bool {
    if cfg!(target_arch = "wasm32") {
        return false;
    }
    let green = egui::Color32::from_rgb(0x4C, 0xAF, 0x50);
    let (rect, response) = ui.allocate_exact_size(METER, egui::Sense::hover());
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label("Audio CPU"));
    let Some(load) = load.filter(|load| load.is_finite()) else {
        ui.painter()
            .rect_filled(rect, 1.0, green.gamma_multiply(UNUSED));
        response.on_hover_text("Audio CPU: the built-in synthesizer is not running");
        return true;
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 1.0, green.gamma_multiply(UNUSED));
    let share = load.clamp(0.0, 1.0);
    let filled = egui::Rect::from_min_max(
        egui::pos2(rect.left(), rect.bottom() - rect.height() * share),
        rect.right_bottom(),
    );
    // Red from 90 %, where the sound is close to dropping out.
    let color = if load >= OVERLOAD {
        ui.visuals().error_fg_color
    } else {
        green
    };
    painter.rect_filled(filled, 1.0, color);
    let percent = (load * 100.0).round().clamp(0.0, 999.0);
    let rate = rate.map_or_else(String::new, |rate| {
        format!(" at {} kHz", f64::from(rate) / 1000.0)
    });
    response.on_hover_text(format!(
        "Audio CPU: {percent:.0} %{rate}. The share of each audio buffer's time the \
         built-in synthesizer needs to compute it; near 100 % the sound drops out."
    ));
    // Keep the bar current.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(500));
    true
}

/// A menu of the menu bar whose submenus open in its own panel (see [`paged_menu`]).
fn top_menu(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.menu_button(title, |ui| paged_menu::body(ui, add));
}
