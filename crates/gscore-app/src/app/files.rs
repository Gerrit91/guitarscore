//! Opening, saving and closing songs, and the questions around them: unsaved changes before
//! closing a tab or the window, and a save that would lose details.
//!
//! Every song opens in its own tab; opening another file never closes or disturbs the
//! current one. Saving always writes Guitar Pro 7 (`.gp`) with the safe-save procedure of
//! `gscore-session`. A file opened in another format is never overwritten: Save asks for
//! a new `.gp` file instead (AGENTS.md "Saving").

use std::path::{Path, PathBuf};

/// The browser version a link made on the desktop opens in (the release's GitHub Pages
/// site, which takes the song from the link's `#s=`).
#[cfg(not(target_arch = "wasm32"))]
const PUBLIC_SITE: &str = "https://gerrit91.github.io/guitarscore/";

use gscore_model::SongTextField;
use gscore_session::FoundSession;

use super::GuitarScoreApp;
use super::alert::{AlertIcon, Answer, Reply, alert};
use super::tab::{Tab, TabId};
use crate::document::Document;
use crate::settings::{FilePosition, same_file};
use crate::tasks::{Event, SaveFailure};

/// The path and format of a new, unsaved score: Save asks for a real `.gp` file.
const UNTITLED: &str = "Untitled.gp";

/// How many lost details a dialog lists before "and N more".
const SHOWN_LOSSES: usize = 8;

/// What to do once the unsaved changes of a tab are dealt with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    /// Close this tab (after its changes were saved or discarded).
    CloseTab(TabId),
    /// Go on with the next tab of Save All.
    SaveNext,
}

/// A question for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Dialog {
    /// The tab has unsaved changes; save them before going on?
    Unsaved(Then),
    /// Guitar Pro 7 has no place for `details` as they are; save them changed?
    Losses { path: PathBuf, details: Vec<String> },
    /// The file `path` would be written to reads back differently from the song: a defect
    /// in the writer or reader, not a format limit. Save anyway?
    ReadBack { path: PathBuf, details: Vec<String> },
    /// Another program changed `path` since it was opened or saved here; replace it?
    #[cfg(not(target_arch = "wasm32"))]
    ChangedOnDisk { path: PathBuf },
    /// Take the recording and its sync points away from the song?
    UnlinkAudio,
    /// Merge a diff's two songs: two versions only, or with the original version?
    MergeHow,
    /// A document was not closed normally; restore it?
    Recover(Box<FoundSession>),
    /// The browser kept a copy of a song whose page went with unsaved edits; restore it?
    #[cfg(target_arch = "wasm32")]
    RecoverCopy(super::web_rescue::FoundCopy),
}

/// The link for a share payload: the page's own address in the browser, the public
/// browser version's from the desktop (the link opens the song there).
fn share_url(payload: &[u8]) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::share_link::url(payload)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(format!(
            "{PUBLIC_SITE}#s={}",
            crate::base64::encode_url(payload)
        ))
    }
}

/// `song`, read from a share link, with the GP8 sync points of the sync its state carries
/// (a link sends them only there), so Guitar Pro 8 can use them in a file saved from it,
/// and the sync points the link left out rebuilt in that state.
pub(super) fn with_link_sync_points(mut song: gscore_model::Song) -> gscore_model::Song {
    let (notes, mut state) = super::song_state::split(song.notes().map(str::to_owned));
    // The automatic points the link left out (they lie where the steady timing puts them)
    // are rebuilt first.
    if let Some(state) = state.as_mut()
        && let Some(json) = state.media.as_deref()
        && let Some(rebuilt) = super::media::with_rebuilt_link_points(json, &song)
    {
        state.media = Some(rebuilt);
        song = song.with_notes(super::song_state::encode_for_link(notes, Some(state)));
    }
    let media = state
        .and_then(|state| state.media)
        .and_then(|json| super::media::MediaState::from_json(&json));
    match media.and_then(|media| super::media_gp8::gp8_points(&song, &media, 0)) {
        Some(points) => song.with_share_sync_points(&points),
        None => song,
    }
}

/// `song` as opened, with GuitarScore's own state applied. The state travels in the song's
/// free-text notes ("Notices", which Guitar Pro keeps): it is taken out and put onto the
/// tracks before the document exists, so every edit (and its undo) carries it from the
/// start.
pub(super) fn with_song_state(song: gscore_model::Song) -> gscore_model::Song {
    as_written(song)
}

/// The song with the app's state the file carries applied, as the file has it.
pub(super) fn as_written(mut song: gscore_model::Song) -> gscore_model::Song {
    let (notes, state) = super::song_state::split(song.notes().map(str::to_owned));
    if state.is_some() {
        song = song.with_notes(notes);
    }
    if let Some(state) = state.as_ref() {
        state.apply_to_song(&mut song);
    }
    // A Guitar Pro 8 file's own backing track, when GuitarScore has not linked media to
    // the song yet: part of the file as opened (no edit, nothing to save).
    if song.media_state().is_none()
        && let Some(media) = super::media_gp8::imported(&song)
    {
        let _ = song.set_media_state(Some(media.to_json()));
    }
    song
}

/// The loss a save reports when GuitarScore's own state for the song is too large to store.
const STATE_TOO_LARGE: &str = "GuitarScore's own settings for this song (tones, plugin \
                               settings, mixer and views) are too large to store in the file \
                               and would not be saved";

impl GuitarScoreApp {
    /// Opens the new-song dialog (its fields start as "New Song", 120 BPM).
    pub fn new_song(&mut self, ctx: &egui::Context) {
        self.new_song_dialog = Some(super::new_song::NewSongDialog::default());
        ctx.request_repaint();
    }

    /// Makes a new, unsaved one-track score with `title` and `tempo`, in a new tab.
    pub(super) fn create_new_song(&mut self, title: String, tempo: u32) {
        match gscore_model::Song::new_score() {
            Ok(mut song) => {
                if !title.is_empty() {
                    let _ = song.set_text(SongTextField::Title, &title);
                }
                let _ = song.set_tempo(tempo);
                let document = Document::unsaved(
                    PathBuf::from(UNTITLED),
                    song,
                    gscore_session::FileFormat::Gpx,
                );
                self.notice = None;
                #[cfg(not(target_arch = "wasm32"))]
                let document = {
                    let mut document = document;
                    if let Some(root) = &self.recovery_dir
                        && let Err(error) =
                            document.journal_new_song(root, self.settings.recovery_options())
                    {
                        self.notice = Some(format!(
                            "{error}. Edits are not protected against a crash; save often."
                        ));
                    }
                    document
                };
                self.push_tab(document);
                self.status = Some("New song".to_owned());
            }
            Err(error) => self.notice = Some(format!("Could not create a song: {error}")),
        }
    }

    /// Opens the song of a share link in the page's address (`#s=`), as a new unsaved tab,
    /// and takes the link out of the address. Cheap when there is none: called every
    /// frame, so a link pasted into this tab's address (which does not reload the page)
    /// opens too.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn take_share_link(&mut self, ctx: &egui::Context) {
        let Some(payload) = crate::share_link::fragment() else {
            return;
        };
        match gscore_io::import_shared_bytes(&payload) {
            Ok(imported) => {
                let title = imported.song.title().trim();
                let name = if title.is_empty() {
                    "Shared song.gp".to_owned()
                } else {
                    let safe: String = title
                        .chars()
                        .map(|character| match character {
                            '/' | '\\' | ':' => '-',
                            other => other,
                        })
                        .collect();
                    format!("{safe}.gp")
                };
                self.open_shared(PathBuf::from(name), imported, ctx);
            }
            Err(error) => self.set_notice(format!("The shared link could not be opened: {error}")),
        }
    }

    /// Opens a song read from a share link, as a new unsaved tab.
    pub(crate) fn open_shared(
        &mut self,
        path: PathBuf,
        mut imported: gscore_io::Imported,
        ctx: &egui::Context,
    ) {
        imported.song = with_link_sync_points(imported.song);
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = self.tasks.open_imported(path, imported, ctx) {
            self.notice = Some(error);
        }
        // The desktop: a tab with no file yet (Save asks where), named after the song.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ctx;
            self.push_tab(Document::unsaved(
                path,
                with_song_state(imported.song),
                gscore_session::FileFormat::Gp,
            ));
            self.notice = None;
            self.status = Some("Opened the shared song".to_owned());
        }
    }

    /// Opens `path` in the background, in a new tab (or shows it if it is already open).
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        // Never open the same file twice: show the tab that already has it.
        if let Some(index) = self.find_open_tab(&path) {
            self.switch_tab(index);
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            self.status = Some(format!("{name} is already open"));
            // Choosing it (Open Recent, a drop) still makes it the most recent file.
            self.settings.add_recent(path);
            self.save_settings();
            return;
        }
        // The same file is being opened right now, or waits its turn: it becomes a tab
        // shortly.
        if self
            .tasks
            .opening_path()
            .into_iter()
            .chain(self.pending_opens.iter().map(PathBuf::as_path))
            .any(|opening| same_file(opening, &path))
        {
            return;
        }
        // One open at a time: this one starts when the running one is done.
        if self.tasks.open_progress().is_some() {
            self.pending_opens.push_back(path);
            return;
        }
        let options = self.settings.recovery_options();
        if let Err(error) = self
            .tasks
            .open(path, self.recovery_dir.clone(), options, ctx)
        {
            self.notice = Some(error);
        }
    }

    /// The tab that already has `path` open, if any (compared as files, not spellings).
    pub(super) fn find_open_tab(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            tab.document
                .reopen_path()
                .is_some_and(|open| same_file(open, path))
        })
    }

    /// Reopens the tabs that were open last time, one after another, then selects the tab
    /// that was active (if it was restored).
    pub(super) fn restore_tabs(
        &mut self,
        files: Vec<PathBuf>,
        active: Option<PathBuf>,
        ctx: &egui::Context,
    ) {
        self.startup_active = active;
        self.pending_opens = files.into();
        self.open_next_pending(ctx);
    }

    /// Starts the next waiting open (the tabs from last time, or files chosen while another
    /// was opening), or finishes the restore when none is left.
    fn open_next_pending(&mut self, ctx: &egui::Context) {
        if self.tasks.open_progress().is_some() {
            return;
        }
        let options = self.settings.recovery_options();
        while let Some(path) = self.pending_opens.pop_front() {
            // Settings written before this could list the same file twice: only one tab.
            if self.find_open_tab(&path).is_some() {
                continue;
            }
            // A spawn failure only skips this file; the next one still opens.
            if let Err(error) = self
                .tasks
                .open(path, self.recovery_dir.clone(), options, ctx)
            {
                self.notice = Some(error);
                continue;
            }
            return;
        }
        self.finish_restore();
    }

    /// Selects the tab that was active when the tabs were saved, if it is open now.
    fn finish_restore(&mut self) {
        let Some(active) = self.startup_active.take() else {
            return;
        };
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.reopen_path() == Some(active.as_path()))
        {
            self.switch_tab(index);
        }
    }

    /// Shows the open dialog.
    pub(super) fn ask_open(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.tasks.pick_file(ctx) {
            self.notice = Some(error);
        }
    }

    /// Opens the Share Link window for the active tab (File › Export › Share Link…): which
    /// tracks the link carries, its video and sound settings, and the link they make.
    pub(super) fn share_link_active(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let tracks = super::share_song::tracks_of(song);
        let videos = super::share_dialog::video_names(song);
        let options = super::share_song::ShareOptions::all(tracks.len(), videos.len());
        self.share_dialog = Some(super::share_dialog::ShareDialog::Make(
            super::share_dialog::ShareMake {
                tab: tab.id,
                shown: tab.track.min(song.track_count().saturating_sub(1)),
                tracks,
                options,
                videos,
                build: super::share_dialog::ShareBuild::Making,
                generation: 0,
                revision: tab.document.editor().revision(),
                tracks_changed: false,
                dirty: false,
                copied: false,
            },
        ));
        self.start_share_build(ctx);
        ctx.request_repaint();
    }

    /// Builds the link the Share Link window's options ask for (on a background thread;
    /// the browser has no threads and builds it in this frame).
    fn start_share_build(&mut self, ctx: &egui::Context) {
        let Some(super::share_dialog::ShareDialog::Make(make)) = &mut self.share_dialog else {
            return;
        };
        if !make.options.any_track() {
            make.build =
                super::share_dialog::ShareBuild::Problem("Choose at least one track.".to_owned());
            return;
        }
        let tab_id = make.tab;
        let options = make.options.clone();
        let generation = make.generation;
        make.build = super::share_dialog::ShareBuild::Making;
        make.copied = false;
        let Some(index) = self.tab_index(tab_id) else {
            self.share_link_problem(generation, "The song was closed.".to_owned());
            return;
        };
        let Some(tab) = self.tabs.get(index) else {
            self.share_link_problem(generation, "The song was closed.".to_owned());
            return;
        };
        let revision = tab.document.editor().revision();
        let song = match self.song_to_share(tab, &options) {
            Ok(song) => song,
            Err(error) => {
                self.share_link_problem(generation, error);
                return;
            }
        };
        if let Some(super::share_dialog::ShareDialog::Make(make)) = &mut self.share_dialog {
            make.revision = revision;
        }
        if let Err(error) = self.tasks.share(song, generation, ctx) {
            self.share_link_problem(generation, error);
        }
    }

    /// The link's options changed: build the link again, or once the running build reports.
    pub(super) fn share_options_changed(&mut self, ctx: &egui::Context) {
        let start = {
            let Some(super::share_dialog::ShareDialog::Make(make)) = &mut self.share_dialog else {
                return;
            };
            make.copied = false;
            if matches!(make.build, super::share_dialog::ShareBuild::Making) {
                make.dirty = true;
                false
            } else {
                make.generation = make.generation.wrapping_add(1);
                make.dirty = false;
                true
            }
        };
        if start {
            self.start_share_build(ctx);
        }
    }

    /// A share link's payload was built. Older builds are ignored; options changed while
    /// one ran make another.
    fn share_link_built(
        &mut self,
        generation: u64,
        result: Result<Vec<u8>, String>,
        ctx: &egui::Context,
    ) {
        let restart = {
            let Some(super::share_dialog::ShareDialog::Make(make)) = &mut self.share_dialog else {
                return;
            };
            if make.generation != generation {
                return;
            }
            let built = result.and_then(|payload| share_url(&payload));
            if make.dirty {
                // For options the user already changed: make the link for the new ones.
                make.dirty = false;
                true
            } else {
                match built {
                    Ok(url) => {
                        let characters = url.chars().count();
                        log::info!(
                            target: "gscore_app::share",
                            "share link: {characters} characters"
                        );
                        make.build = super::share_dialog::ShareBuild::Ready { url, characters };
                    }
                    Err(error) => {
                        make.build = super::share_dialog::ShareBuild::Problem(error);
                    }
                }
                false
            }
        };
        ctx.request_repaint();
        if restart {
            self.start_share_build(ctx);
        }
    }

    /// The link could not be built for generation `generation`.
    fn share_link_problem(&mut self, generation: u64, problem: String) {
        if let Some(super::share_dialog::ShareDialog::Make(make)) = &mut self.share_dialog
            && make.generation == generation
        {
            make.build = super::share_dialog::ShareBuild::Problem(problem);
        }
    }

    /// Shows the MIDI import dialog (File › Import › MIDI).
    pub(super) fn ask_import_midi(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.tasks.pick_midi(ctx) {
            self.notice = Some(error);
        }
    }

    /// Shows the TuxGuitar import dialog (File › Import › TuxGuitar).
    pub(super) fn ask_import_tuxguitar(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.tasks.pick_tuxguitar(ctx) {
            self.notice = Some(error);
        }
    }

    /// Saves the active tab: to its own file if that is a `.gp` file, otherwise to a new one.
    pub fn save_song(&mut self, ctx: &egui::Context) {
        // While a merge's bar is edited, Save keeps the edit and returns to the merge.
        if self.tabs.get(self.active).is_some_and(Tab::is_merge_edit) {
            self.finish_merge_edit(true);
            return;
        }
        let Some(id) = self.tabs.get(self.active).map(|tab| tab.id) else {
            return;
        };
        self.save_tab(id, None, ctx);
    }

    /// The index of the tab `id`, if it is still open.
    pub(super) fn tab_index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// Saves tab `id`'s document, asking for a `.gp` file when it has none, and does `then`
    /// once it is saved. While another save is running, nothing starts: its result could
    /// not tell the two apart.
    fn save_tab(&mut self, id: TabId, then: Option<Then>, ctx: &egui::Context) {
        // A merge's bar being edited is kept as its own version first: Save writes the
        // merged result, never the bar alone.
        self.end_merge_edits();
        let Some(tab) = self.tab_index(id).and_then(|index| self.tabs.get(index)) else {
            return;
        };
        if !tab.document.may_save() {
            self.status = Some("This diff tab is read-only".to_owned());
            self.closing_window = false;
            return;
        }
        // A merge is saved once every conflict is decided.
        if let Some(open) = tab
            .merge
            .as_deref()
            .map(super::merge::MergeTab::open_count)
            .filter(|&open| open > 0)
        {
            self.status = Some(format!(
                "Decide every conflict before saving the merge: {open} still open"
            ));
            self.closing_window = false;
            return;
        }
        if self.saving_tab.is_some() {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
            self.closing_window = false;
            return;
        }
        self.saving_tab = Some(id);
        self.after_save = then;
        // On the desktop a song must have a real file to be saved to: a shared or new one
        // (its path only a name) asks where. The browser downloads either way.
        // A merge result goes to the merge's output file once it is chosen; until then
        // (a merge started from a diff) Save asks where.
        let in_place = if tab.document.is_merge_result() {
            tab.document.merge_output_chosen()
        } else {
            tab.document.saves_in_place()
                && (cfg!(target_arch = "wasm32") || tab.document.reopen_path().is_some())
        };
        if in_place {
            let path = tab.document.path().to_path_buf();
            // Another program (Guitar Pro, a sync folder) changed the file since it was
            // opened or saved here: ask before overwriting it.
            #[cfg(not(target_arch = "wasm32"))]
            if tab
                .disk
                .is_some_and(|stamp| crate::tasks::changed_on_disk(&path, stamp))
            {
                self.dialog = Some(Dialog::ChangedOnDisk { path });
                return;
            }
            self.start_save(path, false, ctx);
        } else {
            self.save_as(ctx);
        }
    }

    /// Starts "Save As…" for the active tab (the File menu and the toolbar): unlike
    /// [`Self::save_tab`], nothing was prepared before this call, so the tab to save is
    /// chosen here. Nothing starts while another save is running: its result could not
    /// tell the two apart.
    pub(super) fn save_as_active(&mut self, ctx: &egui::Context) {
        if self.saving_tab.is_some() {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
            self.closing_window = false;
            return;
        }
        let Some(id) = self.save_as_target() else {
            return;
        };
        if self
            .tab_index(id)
            .and_then(|index| self.tabs.get(index))
            .is_some_and(|tab| tab.document.is_read_only())
        {
            self.status = Some("This diff tab is read-only".to_owned());
            return;
        }
        self.saving_tab = Some(id);
        self.after_save = None;
        self.save_as(ctx);
    }

    /// The tab "Save As…" asks a path for: the one being saved already, else the active
    /// one. `None` without an open tab.
    fn save_as_target(&self) -> Option<TabId> {
        self.saving_tab
            .or_else(|| self.tabs.get(self.active).map(|tab| tab.id))
    }

    /// Asks where to save the tab being saved as a `.gp` file.
    pub(super) fn save_as(&mut self, ctx: &egui::Context) {
        let Some(tab) = self
            .saving_tab
            .and_then(|id| self.tab_index(id))
            .and_then(|index| self.tabs.get(index))
        else {
            self.abandon_save();
            return;
        };
        let stem = tab.document.path().file_stem().map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        if let Err(error) = self.tasks.pick_save_file(format!("{stem}.gp"), ctx) {
            self.notice = Some(error);
            self.abandon_save();
        }
    }

    /// Asks where to export the active tab, in `format`.
    pub(super) fn ask_export(&mut self, format: crate::export::ExportFormat, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let stem = tab.document.path().file_stem().map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        let name = format!("{stem}.{}", format.extension());
        if let Err(error) = self.tasks.pick_export_file(format, name, ctx) {
            self.notice = Some(error);
        }
    }

    /// Asks for a folder and then writes the active tab's stems (one WAV per track and per
    /// bus) into it, in the background.
    pub(super) fn ask_export_stems(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.tasks.pick_stems_folder(ctx) {
            self.notice = Some(error);
        }
    }

    /// Starts the stem export of the active tab into `folder`.
    fn start_stems_export(&mut self, folder: PathBuf, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song().clone();
        let base = tab.document.path().file_stem().map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        let audio = self.audio_export();
        match self.tasks.export_stems(song, base, folder, audio, ctx) {
            // The list opens, so the progress and its Cancel are seen.
            Ok(()) => self.inbox.open = true,
            Err(error) => self.notice = Some(error),
        }
    }

    /// The export settings the player has now (the engine, tones, buses), for rendering
    /// audio files.
    pub(super) fn audio_export(&mut self) -> crate::tasks::AudioExport {
        crate::tasks::AudioExport {
            soundfont: self.playback.soundfont().map(Path::to_path_buf),
            modelled: self.playback.modelled_guitars(),
            sample_rate: self.playback.sample_rate(),
            models: self.playback.string_models(),
            engines: self.playback.track_engines(),
            tones: self.playback.export_tones(),
            trims: self.playback.trims().to_vec(),
            rooms: self.playback.export_rooms(),
            parts: self.playback.export_parts(),
            buses: self.playback.export_buses(),
        }
    }

    /// Starts the export of the active tab in `format` to `path`, in the background.
    fn start_export(
        &mut self,
        format: crate::export::ExportFormat,
        path: PathBuf,
        ctx: &egui::Context,
    ) {
        use crate::export::ExportFormat;
        match format {
            ExportFormat::Pdf => self.start_pdf_export(path, ctx),
            ExportFormat::Ascii => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let song = tab.document.song().clone();
                if let Err(error) = self.tasks.export_ascii(song, path, ctx) {
                    self.notice = Some(error);
                }
            }
            ExportFormat::Midi => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let song = tab.document.song().clone();
                if let Err(error) = self.tasks.export_midi(song, path, ctx) {
                    self.notice = Some(error);
                }
            }
            ExportFormat::Audio(file_format) => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let song = tab.document.song().clone();
                let audio = self.audio_export();
                match self.tasks.export_audio(song, path, file_format, audio, ctx) {
                    // The list opens, so the progress and its Cancel are seen.
                    Ok(()) => self.inbox.open = true,
                    Err(error) => self.notice = Some(error),
                }
            }
            ExportFormat::Gp
            | ExportFormat::Gpx
            | ExportFormat::Gp5
            | ExportFormat::Gp4
            | ExportFormat::Gp3 => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let song = tab.document.song().clone();
                let Some(file_format) = format.score_format() else {
                    return;
                };
                if let Err(error) = self.tasks.export_score(song, file_format, path, ctx) {
                    self.notice = Some(error);
                }
            }
        }
    }

    /// Exports the active tab's chosen view to `path` as PDF in the background, on pages
    /// with the song's page setup (whatever the view shows).
    fn start_pdf_export(&mut self, path: PathBuf, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song().clone();
        let score = self.printed_score(tab, &song.page_setup());
        if let Err(error) = self.tasks.export_pdf(song, score, path, ctx) {
            self.notice = Some(error);
        }
    }

    /// `tab`'s score as it is printed: the chosen view on the pages of `setup`.
    pub(super) fn printed_score(
        &self,
        tab: &Tab,
        setup: &gscore_model::PageSetup,
    ) -> crate::tasks::PrintedScore {
        let (tracks, options) = self.print_options(tab, setup);
        crate::tasks::PrintedScore {
            tracks,
            options,
            music: self.view.music_font,
        }
    }

    /// What `tab` prints with `setup` (the PDF, and the page layout tab's preview): the
    /// chosen view exactly as built (no cursor to keep), its tracks and their staves, every
    /// empty staff left out when it says so, and multi-bar rests as the view shows them.
    pub(super) fn print_options(
        &self,
        tab: &Tab,
        setup: &gscore_model::PageSetup,
    ) -> (Vec<usize>, gscore_layout::LayoutOptions) {
        let options = self.options.clone().with_page_setup(setup).on_pages();
        let score = tab.shown_score(false);
        let options = gscore_layout::LayoutOptions {
            empty_staves: if score
                .hide_empty_staves
                .unwrap_or(self.view.hide_empty_staves)
            {
                gscore_layout::EmptyStaves::Hidden
            } else {
                gscore_layout::EmptyStaves::Shown
            },
            track_staves: score.staves,
            multi_bar_rests: self.view.multi_bar_rests,
            ..options
        };
        (score.tracks, options)
    }

    /// `tab`'s song as Save writes it: our own state travels in the song's free-text notes
    /// ("Notices"), which Guitar Pro shows and keeps when it saves the file again.
    #[cfg_attr(all(not(target_arch = "wasm32"), not(test)), allow(dead_code))] // web rescue
    pub(super) fn song_with_state(&self, tab: &Tab) -> gscore_model::Song {
        self.song_with_state_checked(tab).0
    }

    /// As [`Self::song_with_state`], and whether our state had to be left out of it (too
    /// large to store in the file).
    pub(super) fn song_with_state_checked(&self, tab: &Tab) -> (gscore_model::Song, bool) {
        let mut song = tab.document.song().clone();
        // Our sync of the file's own backing track becomes its GP8 sync points.
        if let Some(points) = super::media::MediaState::of_song(&song)
            .and_then(|media| super::media_gp8::exported(&song, &media))
        {
            song = song.with_embedded_sync_points(&points);
        }
        let state = self.song_state(tab);
        let (notes, dropped) =
            super::song_state::encode_checked(song.notes().map(str::to_owned), state.as_ref());
        (song.with_notes(notes), dropped)
    }

    /// `tab`'s song as a share link with `options` carries it: the chosen tracks and our
    /// own state (the video and its sync points when asked, the sound settings when
    /// asked), without the recording itself. The GP8 sync points are not sent: the
    /// recipient makes them from the state ([`with_link_sync_points`]).
    pub(super) fn song_to_share(
        &self,
        tab: &Tab,
        options: &super::share_song::ShareOptions,
    ) -> Result<gscore_model::Song, String> {
        let song = tab.document.song().clone().with_share_sync_points(&[]);
        let state = self.song_state(tab);
        let (song, state) = super::share_song::reduce(song, state, options)?;
        let notes =
            super::song_state::encode_for_link(song.notes().map(str::to_owned), state.as_ref());
        Ok(song.with_notes(notes))
    }

    /// Saves the tab being saved to `path` in the background.
    pub(super) fn start_save(&mut self, path: PathBuf, allow_losses: bool, ctx: &egui::Context) {
        // What the plugins' open editors changed is in the song first.
        self.take_plugin_states_before_saving();
        // The tab may have been closed meanwhile (while the file dialog was open).
        let Some(index) = self.saving_tab.and_then(|id| self.tab_index(id)) else {
            self.abandon_save();
            return;
        };
        let Some(tab) = self.tabs.get(index) else {
            self.abandon_save();
            return;
        };
        if !tab.document.may_save() {
            self.abandon_save();
            self.status = Some("This diff tab is read-only".to_owned());
            return;
        }
        // A merge result already carries its merged sound block (the merge wrote it); the
        // tab's own sound state is not the song's to write back.
        let (song, state_dropped) = if tab.document.is_merge_result() {
            (tab.document.song().clone(), false)
        } else {
            self.song_with_state_checked(tab)
        };
        // GuitarScore's own settings for the song do not fit in the file: asked first, as
        // for any detail the file cannot keep.
        if state_dropped && !allow_losses {
            if self.auto_saving.saving.is_some() {
                self.auto_save_skipped("has GuitarScore settings too large for the file");
                return;
            }
            self.dialog = Some(Dialog::Losses {
                path,
                details: vec![STATE_TOO_LARGE.to_owned()],
            });
            return;
        }
        // Which state is written, so undoing back to it later counts as saved.
        let Some(tab) = self.tabs.get_mut(index) else {
            self.abandon_save();
            return;
        };
        let revision = tab.document.save_started();
        if let Err(error) = self.tasks.save(song, path, revision, allow_losses, ctx) {
            self.notice = Some(error);
            self.abandon_save();
        }
    }

    /// The save did not happen (cancelled or failed): what waited for it does not happen
    /// either, and a window close or a multi-tab close (Close All, Close Others) that
    /// waited for it is called off (a fresh close asks again). Left queued, the other tabs
    /// would close later, after some unrelated tab's question.
    pub(super) fn abandon_save(&mut self) {
        self.after_save = None;
        self.auto_saving.saving = None;
        self.saving_tab = None;
        self.closing_window = false;
        self.pending_saves.clear();
        self.pending_close.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.cancel_pending_update();
    }

    /// Handles finished background jobs.
    pub(super) fn handle_events(&mut self, ctx: &egui::Context) {
        let was_opening = self.tasks.open_progress().is_some();
        for event in self.tasks.poll() {
            match event {
                Event::Picked { files, problem } => {
                    // Each in its own tab, one after the other (`open` queues them).
                    for picked in &files {
                        let path = self.tasks.remember_picked(picked);
                        self.open(path, ctx);
                    }
                    if let Some(problem) = problem {
                        self.notice = Some(problem);
                    }
                }
                Event::Opened { path, result } => match result {
                    Ok(opened) => {
                        let recent = path.clone();
                        // A crash recovery may have restored this path into a tab while
                        // this open ran (the last session reopens the same file): never
                        // two tabs for one path.
                        if self.find_open_tab(&recent).is_some() {
                            // The open made a journal of its own: close it, or its folder
                            // would be offered as a crashed document at the next start.
                            if let Ok(Some(journal)) = opened.journal {
                                journal.close();
                            }
                            self.settings.add_recent(recent);
                            self.save_settings();
                        } else {
                            let song = with_song_state(opened.song);
                            let (document, problem) = match opened.journal {
                                Ok(Some(journal)) => (
                                    Document::with_journal(path, song, opened.format, journal),
                                    None,
                                ),
                                Ok(None) => (Document::new(path, song, opened.format), None),
                                Err(error) => (
                                    Document::new(path, song, opened.format),
                                    Some(format!(
                                        "{error}. Edits are not protected against a crash; save \
                                         often."
                                    )),
                                ),
                            };
                            self.push_tab(document);
                            if let Some(tab) = self.tabs.last_mut() {
                                tab.disk = opened.disk;
                            }
                            // Back to where the file was left last time (its cursor and
                            // selection), if the settings remember it.
                            self.restore_position(&recent);
                            self.notice = problem;
                            self.status = None;
                            self.settings.add_recent(recent);
                            self.save_settings();
                        }
                    }
                    Err(error) => self.notice = Some(error),
                },
                #[cfg(not(target_arch = "wasm32"))]
                Event::PickedCompareFile(picked) => {
                    if let Some(picked) = picked {
                        self.compare_open_tab_with(picked.path, ctx);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                Event::PickedCompareFile(_) => {}
                #[cfg(not(target_arch = "wasm32"))]
                Event::PickedMergeOriginal { picked, sides } => {
                    if let Some(picked) = picked
                        && let Err(error) = self.tasks.merge_sides(Some(picked.path), *sides, ctx)
                    {
                        self.notice = Some(error);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                Event::PickedMergeOriginal { .. } => {}
                Event::Diffed { result } => match result {
                    Ok(diffed) => self.push_diff_tab(*diffed),
                    Err(error) => {
                        self.notice = Some(format!("The diff could not be opened: {error}"));
                    }
                },
                Event::Merged { result } => match result {
                    Ok(loaded) => self.push_merge_tab(*loaded),
                    Err(error) => {
                        self.notice = Some(format!("The merge could not be opened: {error}"));
                    }
                },
                Event::FoundRecoverable(sessions) => self.found_recoverable(sessions),
                Event::Previewed { path, result } => self.recent.previewed(&path, result),
                Event::Recovered { session, result } => self.recovered(&session, result),
                Event::PickedSave(Some(picked)) => {
                    let path = if picked.path.extension().is_some_and(|e| e == "gp") {
                        picked.path
                    } else {
                        picked.path.with_extension("gp")
                    };
                    self.start_save(path, false, ctx);
                }
                Event::PickedStemsFolder(Some(folder)) => {
                    self.start_stems_export(folder, ctx);
                }
                Event::PickedStemsFolder(None) => {}
                Event::PickedPluginFolder(Some(folder)) => self.add_plugin_folder(folder),
                Event::PickedPluginFolder(None) => {}
                Event::PickedSoundFont(Some(picked)) => self.playback.use_soundfont(picked.path),
                Event::PickedSoundFont(None) => {}
                Event::PickedImpulse {
                    track,
                    kind,
                    place,
                    part,
                    path: Some(path),
                } => self.use_impulse(track, kind, place, part, path),
                Event::PickedImpulse { path: None, .. } => {}
                Event::PickedRecording(Some(path)) => self.use_picked_recording(path),
                Event::PickedRecording(None) => {}
                Event::DecodedRecording { path, result } => {
                    self.recording_decoded(path, result, ctx)
                }
                Event::AutoSynced { path, result } => self.auto_synced(path, result),
                Event::PickedBusImpulse(Some(path)) => self.use_bus_impulse(path),
                Event::PickedBusImpulse(None) => {}
                Event::PickedMasterImpulse {
                    place,
                    path: Some(path),
                } => self.use_master_impulse(place, path),
                Event::PickedMasterImpulse { path: None, .. } => {}
                // Cancelled: whatever was waiting for the save does not happen.
                Event::PickedSave(None) => self.abandon_save(),
                Event::PickedExport { format, picked } => {
                    if let Some(picked) = picked {
                        let path = crate::export::with_extension(picked.path, format);
                        self.start_export(format, path, ctx);
                    }
                }
                Event::Exported(Ok(message)) => self.status = Some(message),
                Event::AudioExported(message) => {
                    // In the list too, where its progress was.
                    self.inform(message.clone());
                    self.status = Some(message);
                }
                Event::ExportCancelled(message) => self.inform(message),
                Event::Exported(Err(error)) => {
                    self.notice = Some(format!("Not exported: {error}"));
                }
                Event::Printers { dialog, printers } => self.printers_found(dialog, printers),
                Event::PrintPages { dialog, pages } => self.print_laid_out(dialog, pages),
                Event::Printed(Ok(message)) => self.status = Some(message),
                Event::Printed(Err(error)) => {
                    self.notice = Some(format!("Not printed: {error}"));
                }
                Event::Shared { generation, result } => {
                    self.share_link_built(generation, result, ctx);
                }
                Event::ExportedTone(Some(Ok(path))) => {
                    self.status = Some(format!("Exported the tone to {}", path.display()));
                }
                Event::ExportedTone(Some(Err(error))) => {
                    self.notice = Some(format!("Not exported: {error}"));
                }
                Event::PickedTone(Some(Ok(bytes))) => self.import_tone_file(&bytes),
                Event::PickedTone(Some(Err(error))) => {
                    self.notice = Some(format!("Not imported: {error}"));
                }
                Event::ExportedTone(None) | Event::PickedTone(None) => {}
                Event::Saved {
                    path,
                    revision,
                    result,
                    disk,
                } => match result {
                    Ok(message) => {
                        self.settings.last_file = Some(path.clone());
                        if let Some(index) =
                            self.saving_tab.take().and_then(|id| self.tab_index(id))
                            && let Some(tab) = self.tabs.get_mut(index)
                        {
                            tab.document.mark_saved(path.clone(), revision);
                            tab.disk = disk;
                        }
                        // A conflict merged for version control still has to be marked
                        // resolved there: that step is the person's.
                        let resolve = self
                            .tabs
                            .iter()
                            .find(|tab| tab.document.path() == path)
                            .and_then(|tab| tab.merge.as_deref())
                            .filter(|merge| merge.from_tool)
                            .map(|_| {
                                let name = crate::tasks::file_label(&path);
                                format!(
                                    ". Now mark it resolved: svn resolve --accept=working \
                                     {name}, or git add {name}"
                                )
                            })
                            .unwrap_or_default();
                        self.status = Some(if self.auto_saving.saving.take().is_some() {
                            format!("{message} automatically")
                        } else {
                            format!("{message}{resolve}")
                        });
                        self.continue_after_save(ctx);
                    }
                    Err(SaveFailure::Losses(_)) if self.auto_saving.saving.is_some() => {
                        self.auto_save_skipped("has details Guitar Pro 7 cannot store as they are");
                    }
                    Err(SaveFailure::Losses(details)) => {
                        self.dialog = Some(Dialog::Losses { path, details });
                    }
                    Err(SaveFailure::ReadBackDifferences(details)) => {
                        // A defect: the file we write does not read back as the song. It is
                        // logged here (not only shown) so it is found in a report.
                        log::error!(
                            target: "gscore_app::save",
                            "{} would read back differently from the song: {}",
                            path.display(),
                            details.join("; ")
                        );
                        if self.auto_saving.saving.is_some() {
                            self.auto_save_skipped("would not read back exactly as it is");
                        } else {
                            self.dialog = Some(Dialog::ReadBack { path, details });
                        }
                    }
                    Err(SaveFailure::Other(error)) => {
                        self.notice = Some(format!("Not saved: {error}"));
                        self.abandon_save();
                    }
                },
                Event::Failed(error) => {
                    // A preview that panicked stops waiting for its page.
                    self.recent.stop_waiting();
                    self.notice = Some(error);
                    self.abandon_save();
                }
            }
        }
        self.inbox.exports = self
            .tasks
            .audio_exports()
            .iter()
            .map(|job| {
                let activity = super::messages::Activity {
                    title: job.title.clone(),
                    detail: job.progress.detail(),
                    fraction: job.progress.fraction(),
                    cancelling: job.progress.cancelled(),
                };
                (job.id, activity)
            })
            .collect();
        // The running open is done (opened, failed or cancelled): the next waiting one
        // starts.
        if was_opening && self.tasks.open_progress().is_none() {
            self.open_next_pending(ctx);
        }
    }

    /// Keeps the window open when the window manager asks to close it with unsaved changes,
    /// and asks about each changed tab in turn before letting it close.
    pub(super) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.request_close(ctx);
        }
    }

    /// Asks about every changed tab in turn, then closes the window. The window manager's
    /// close request, the app's own close button and Quit all come through here: a
    /// `ViewportCommand::Close` closes the window at once, so it must never come before
    /// these questions.
    pub(super) fn request_close(&mut self, ctx: &egui::Context) {
        if self.may_close {
            return;
        }
        self.end_merge_edits();
        let requested = ctx.input(|i| i.viewport().close_requested());
        log::info!(
            target: "gscore_app::close",
            "asked to close ({}): {} dirty tab(s), {} already handled",
            if requested { "the window manager" } else { "the app" },
            self.tabs.iter().filter(|tab| tab.document.is_dirty()).count(),
            self.close_handled.len()
        );
        // A fresh close asks about every dirty tab again.
        if !self.closing_window {
            self.close_handled.clear();
        }
        if let Some(id) = self.first_dirty_tab() {
            // The window's own request has to be called off first; the app's buttons have
            // none to cancel.
            if requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            // Already asking (or saving for it, or another question is up): just stay open.
            if self.closing_window || self.dialog.is_some() || self.saving_tab.is_some() {
                return;
            }
            self.closing_window = true;
            self.dialog = Some(Dialog::Unsaved(Then::CloseTab(id)));
            // Asked while minimized or hidden: show the window, so the question is seen.
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        } else {
            log::info!(
                target: "gscore_app::close",
                "no dirty tab is left unasked: the window may close"
            );
            self.close_window(ctx);
        }
    }

    /// Closes the window for good (unsaved changes were asked about). On macOS the app
    /// ends through `NSApplication terminate:` (`craft-quit`) after the exit work: an eframe
    /// window closed there while AppKit's run loop still runs can crash the app (the Touch
    /// Bar observer of the dropped view). Elsewhere the window closes and `on_exit` follows.
    fn close_window(&mut self, ctx: &egui::Context) {
        // An update that waited for the unsaved-change questions goes in now. A failure
        // keeps the window open, with what happened.
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.launch_update_if_pending() {
            self.notice = Some(format!("The update could not be installed: {error}"));
            return;
        }
        self.may_close = true;
        #[cfg(target_os = "macos")]
        {
            self.shutdown();
            if craft_quit::quit() {
                return;
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The first tab with unsaved changes not asked about during this window close yet,
    /// if any.
    fn first_dirty_tab(&self) -> Option<TabId> {
        self.tabs
            .iter()
            .find(|tab| tab.document.is_dirty() && !self.close_handled.contains(&tab.id))
            .map(|tab| tab.id)
    }

    /// Makes `document` the active tab.
    pub(super) fn push_tab(&mut self, document: Document) {
        self.playback.song_changed();
        // Start loading the synthesizer's SoundFont now, not on the first note: it takes
        // seconds, and it does so on its own thread.
        self.playback.preload_synth();
        // The empty workspace's preview page is no longer needed.
        self.recent.forget_preview();
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        self.tabs.push(Tab::new(id, document));
        self.active = self.tabs.len() - 1;
    }

    /// Closes `index`, asking first if it has unsaved changes.
    pub(crate) fn close_tab(&mut self, index: usize) {
        self.end_merge_edits();
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if tab.document.is_dirty() {
            // Another question is up (or this tab's save runs): that comes first.
            if self.dialog.is_none() && self.saving_tab != Some(tab.id) {
                self.dialog = Some(Dialog::Unsaved(Then::CloseTab(tab.id)));
            }
        } else {
            self.remove_tab(index);
        }
    }

    /// Removes `index` (its changes were saved or discarded). The active tab follows the
    /// one that closed; closing the last tab leaves an empty workspace.
    fn remove_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let was_active = index == self.active;
        // Where the tab was stays remembered for the next time the file opens.
        let remembered = self.tabs.get(index).and_then(|tab| {
            tab.document
                .reopen_path()
                .map(|path| FilePosition::of_tab(path, tab))
        });
        if let Some(position) = remembered {
            self.settings.remember_position(position);
        }
        let tab = self.tabs.remove(index);
        tab.document.close(false);
        if self.tabs.is_empty() {
            self.active = 0;
            self.playback.song_changed();
            return;
        }
        if index < self.active {
            self.active = self.active.saturating_sub(1);
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        if was_active {
            self.playback.song_changed();
            self.playback.preload_synth();
        }
    }

    /// A successful write only covers the edits present when it started.
    fn continue_after_save(&mut self, ctx: &egui::Context) {
        let Some(then) = self.after_save.take() else {
            return;
        };
        if let Then::CloseTab(id) = then
            && let Some(index) = self.tab_index(id)
            && self
                .tabs
                .get(index)
                .is_some_and(|tab| tab.document.is_dirty())
        {
            self.dialog = Some(Dialog::Unsaved(then));
            return;
        }
        self.go_on(then, ctx);
    }

    /// Goes on with what waited for unsaved changes to be dealt with.
    pub(super) fn go_on(&mut self, then: Then, ctx: &egui::Context) {
        match then {
            Then::SaveNext => self.save_next(ctx),
            Then::CloseTab(id) => self.close_after_question(id, ctx),
        }
    }

    /// Closes tab `id` after its unsaved question was answered (or the window's sequence
    /// goes on to the next dirty tab).
    fn close_after_question(&mut self, id: TabId, ctx: &egui::Context) {
        // Closing the window asks about each dirty tab in turn, then lets it close. The tabs
        // stay open until then: the open files are remembered at exit, and one removed
        // here would not be reopened at the next start.
        if self.closing_window {
            // Only a deliberate discard exempts a dirty tab. A saved tab can
            // become dirty again while another tab's save runs.
            if self
                .tabs
                .iter()
                .any(|tab| tab.id == id && tab.document.is_dirty())
            {
                self.close_handled.push(id);
            }
            if let Some(next) = self.first_dirty_tab() {
                self.dialog = Some(Dialog::Unsaved(Then::CloseTab(next)));
            } else {
                self.closing_window = false;
                self.close_window(ctx);
            }
        } else if let Some(index) = self.tab_index(id) {
            self.remove_tab(index);
            self.close_next();
        }
    }

    /// The ids of the tabs with unsaved changes, in tab order.
    fn dirty_tab_ids(&self) -> Vec<TabId> {
        self.tabs
            .iter()
            .filter(|tab| tab.document.is_dirty())
            .map(|tab| tab.id)
            .collect()
    }

    /// Saves every tab with unsaved changes, one at a time (asking for a file for a new
    /// song); stops at the first question or failure.
    pub(super) fn save_all(&mut self, ctx: &egui::Context) {
        if self.saving_tab.is_some() {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
            return;
        }
        self.end_merge_edits();
        self.pending_saves = self.dirty_tab_ids();
        self.save_next(ctx);
    }

    /// Saves the next dirty tab of Save All, if any.
    fn save_next(&mut self, ctx: &egui::Context) {
        while let Some(id) = self.pending_saves.first().copied() {
            self.pending_saves.remove(0);
            let Some(tab) = self.tab_index(id).and_then(|index| self.tabs.get(index)) else {
                continue;
            };
            if !tab.document.is_dirty() {
                continue;
            }
            self.save_tab(id, Some(Then::SaveNext), ctx);
            return;
        }
    }

    /// Closes every tab except `id`, asking about each dirty one in turn.
    pub(super) fn close_others(&mut self, id: TabId, _ctx: &egui::Context) {
        self.pending_close = self
            .tabs
            .iter()
            .filter(|tab| tab.id != id)
            .map(|tab| tab.id)
            .collect();
        self.close_next();
    }

    /// Closes the tabs after `id`, asking about each dirty one in turn.
    pub(super) fn close_right(&mut self, id: TabId, _ctx: &egui::Context) {
        let Some(index) = self.tab_index(id) else {
            return;
        };
        self.pending_close = self
            .tabs
            .iter()
            .skip(index.saturating_add(1))
            .map(|tab| tab.id)
            .collect();
        self.close_next();
    }

    /// Closes every tab, asking about each dirty one in turn.
    pub(super) fn close_all(&mut self, _ctx: &egui::Context) {
        self.pending_close = self.tabs.iter().map(|tab| tab.id).collect();
        self.close_next();
    }

    /// Closes the next tab of a multi-tab close, asking first when it is dirty.
    fn close_next(&mut self) {
        self.end_merge_edits();
        while let Some(id) = self.pending_close.first().copied() {
            self.pending_close.remove(0);
            let Some(index) = self.tab_index(id) else {
                continue;
            };
            let Some(tab) = self.tabs.get(index) else {
                continue;
            };
            if tab.document.is_dirty() {
                if self.dialog.is_none() && self.saving_tab.is_none() {
                    self.dialog = Some(Dialog::Unsaved(Then::CloseTab(id)));
                }
                return;
            }
            self.remove_tab(index);
        }
    }

    /// Shows the pending question, if any, as a modal window.
    pub(super) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        match dialog {
            Dialog::Unsaved(then) => self.unsaved_dialog(ctx, then),
            Dialog::Losses { path, details } => self.losses_dialog(ctx, path, &details),
            Dialog::ReadBack { path, details } => self.read_back_dialog(ctx, path, &details),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ChangedOnDisk { path } => self.changed_on_disk_dialog(ctx, path),
            Dialog::UnlinkAudio => self.unlink_recording_dialog(ctx),
            Dialog::MergeHow => self.merge_how_dialog(ctx),
            Dialog::Recover(session) => self.recover_dialog(ctx, *session),
            #[cfg(target_arch = "wasm32")]
            Dialog::RecoverCopy(copy) => self.recover_copy_dialog(ctx, copy),
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context, then: Then) {
        let Then::CloseTab(id) = then else {
            return;
        };
        let title = self
            .tab_index(id)
            .and_then(|index| self.tabs.get(index))
            .map_or_else(String::new, |tab| tab.display_title());
        let reply = alert(
            ctx,
            "Unsaved changes",
            AlertIcon::Warning,
            &format!("Save the changes to “{title}”?"),
            |ui| {
                ui.label("Your changes are lost if you go on without saving them.");
            },
            &[
                Answer {
                    text: "Discard changes",
                    main: false,
                },
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Save",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(2) => {
                self.dialog = None;
                self.save_tab(id, Some(then), ctx);
            }
            Reply::Answer(0) => {
                self.dialog = None;
                self.go_on(then, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                // A cancelled or dismissed question about closing the window leaves it open;
                // a fresh close asks again.
                self.pending_close.clear();
                self.closing_window = false;
                #[cfg(not(target_arch = "wasm32"))]
                self.cancel_pending_update();
            }
            Reply::Open => {}
        }
    }

    /// The file changed on disk since it was opened or saved here: replace it, save the
    /// song elsewhere, or leave both alone.
    #[cfg(not(target_arch = "wasm32"))]
    fn changed_on_disk_dialog(&mut self, ctx: &egui::Context, path: PathBuf) {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let reply = alert(
            ctx,
            "File changed on disk",
            AlertIcon::Warning,
            &format!("“{name}” was changed by another program"),
            |ui| {
                ui.label(
                    "It changed after you opened or last saved it here. Saving replaces \
                     those changes with this song.",
                );
            },
            &[
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Replace",
                    main: false,
                },
                Answer {
                    text: "Save as…",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(1) => {
                self.dialog = None;
                self.start_save(path, false, ctx);
            }
            Reply::Answer(2) => {
                self.dialog = None;
                self.save_as(ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }

    /// Guitar Pro 7 has no place for some details: a limit of the format, stated plainly.
    fn losses_dialog(&mut self, ctx: &egui::Context, path: PathBuf, details: &[String]) {
        let reply = alert(
            ctx,
            "Save as Guitar Pro 7",
            AlertIcon::Warning,
            "Guitar Pro 7 cannot keep these details",
            |ui| {
                ui.label("The file can still be saved, with these details changed:");
                for detail in details.iter().take(SHOWN_LOSSES) {
                    ui.label(format!("• {detail}"));
                }
                if details.len() > SHOWN_LOSSES {
                    ui.label(
                        egui::RichText::new(format!(
                            "and {} more",
                            details.len().saturating_sub(SHOWN_LOSSES)
                        ))
                        .weak(),
                    );
                }
            },
            &[
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Save anyway",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(1) => {
                self.dialog = None;
                self.start_save(path, true, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }

    /// The file would read back differently from the song: a defect in GuitarScore, not a
    /// format limit. The user may still write it.
    fn read_back_dialog(&mut self, ctx: &egui::Context, path: PathBuf, details: &[String]) {
        let reply = alert(
            ctx,
            "Save as Guitar Pro 7",
            AlertIcon::Warning,
            "The saved file would differ from the song",
            |ui| {
                ui.label(
                    "This is a problem in GuitarScore, not a limit of Guitar Pro 7: the \
                     file written now would read back differently.",
                );
                ui.add_space(2.0);
                for detail in details.iter().take(SHOWN_LOSSES) {
                    ui.label(format!("• {detail}"));
                }
                if details.len() > SHOWN_LOSSES {
                    ui.label(
                        egui::RichText::new(format!(
                            "and {} more",
                            details.len().saturating_sub(SHOWN_LOSSES)
                        ))
                        .weak(),
                    );
                }
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(
                        "Saving anyway keeps the file as GuitarScore reads it back. Please \
                         report this with Help › Report a Problem.",
                    )
                    .small()
                    .weak(),
                );
            },
            &[
                Answer {
                    text: "Save anyway",
                    main: false,
                },
                Answer {
                    text: "Cancel",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(0) => {
                self.dialog = None;
                self.start_save(path, true, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::Keymap;
    use crate::Settings;
    use crate::settings::{FilePosition, FileScore, FileSelection};

    #[test]
    fn new_songs_recover_edits_before_and_after_first_save() {
        for (saved, during) in [(false, false), (true, false), (true, true)] {
            let root = std::env::temp_dir().join(format!(
                "gscore-new-{}-{saved}-{during}",
                std::process::id()
            ));
            let mut app = app_with_tabs(0);
            app.recovery_dir = Some(root.clone());
            app.create_new_song("First draft".to_owned(), 137);
            let document = &mut app.tabs[0].document;
            assert!(document.is_journaled());
            assert!(!document.saves_in_place());
            let path = root.join("first.gp");
            let revision = saved.then(|| document.save_started());
            if let Some(revision) = revision
                && !during
            {
                document.mark_saved(path.clone(), revision);
            }
            document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(5), 0)
                .unwrap();
            if let Some(revision) = revision
                && during
            {
                document.mark_saved(path.clone(), revision);
            }
            assert!(document.record_changes().is_none());
            // Drop without closing, as on an unclean exit.
            drop(app);
            let sessions = gscore_session::find_sessions(&root);
            assert_eq!(sessions.len(), 1);
            let restored = gscore_session::recover(&sessions[0]).unwrap();
            assert_eq!(restored.source, saved.then_some(path));
            assert_eq!(restored.editor.song().title(), "First draft");
            assert_eq!(restored.editor.song().tempo(), 137);
            assert_eq!((restored.replayed, restored.lost), (1, 0));
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn a_late_save_cannot_mark_a_replacement_merge_clean() {
        let song = gscore_model::Song::new_score().unwrap();
        let mut document = Document::merge_result("merge.gp".into(), song.clone(), true);
        let revision = document.save_started();
        let mut replacement = song;
        let _ = replacement.set_tempo(177).unwrap();
        document.replace_read_only_song(replacement);
        assert_eq!(document.editor().revision(), revision);
        document.mark_saved("merge.gp".into(), revision);
        assert!(document.is_dirty());
        let revision = document.save_started();
        document.mark_saved("merge.gp".into(), revision);
        assert!(!document.is_dirty());
    }

    #[test]
    fn an_edit_during_save_asks_again_before_closing() {
        let ctx = egui::Context::default();
        for window in [false, true] {
            let mut app = app_with_tabs(1);
            app.closing_window = window;
            let tab = &mut app.tabs[0];
            let id = tab.id;
            app.after_save = Some(Then::CloseTab(id));
            tab.document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(2), 0)
                .unwrap();
            let revision = tab.document.save_started();
            tab.document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(3), 1000)
                .unwrap();
            tab.document.mark_saved("song.gp".into(), revision);
            app.continue_after_save(&ctx);
            assert!(
                matches!(app.dialog, Some(Dialog::Unsaved(Then::CloseTab(asked))) if asked == id)
            );
            assert!(app.tabs[0].document.is_dirty());
            assert!(!app.may_close);
        }
    }

    /// Save All takes exactly the tabs with unsaved changes, in tab order.
    #[test]
    fn save_all_takes_only_the_tabs_with_changes() {
        let mut app = app_with_tabs(3);
        assert!(app.dirty_tab_ids().is_empty());
        app.tabs[1]
            .document
            .editor_mut()
            .execute_command_merged(
                gscore_edit::Command::SetTrackVolume {
                    track: gscore_model::TrackIndex::new(0),
                    volume: 40,
                },
                false,
            )
            .expect("a volume change");
        assert!(app.tabs[1].document.is_dirty());
        assert_eq!(app.dirty_tab_ids(), vec![app.tabs[1].id]);
    }

    /// A Close All whose first question is answered with Save and then cancelled (the
    /// Save As dialog, or the format-loss question) is called off whole: a later close of
    /// one tab must not go on to close the tabs Close All had queued.
    #[test]
    fn a_cancelled_save_calls_off_the_rest_of_a_multi_tab_close() {
        let ctx = egui::Context::default();
        let mut app = app_with_tabs(3);
        app.tabs[0]
            .document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        let first = app.tabs[0].id;
        app.close_all(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::Unsaved(Then::CloseTab(id))) if id == first));
        assert_eq!(app.pending_close.len(), 2);
        // Save was chosen, and its save was cancelled.
        app.dialog = None;
        app.abandon_save();
        assert!(app.pending_close.is_empty());
        // Later the changed tab alone is closed (Don't Save): only it goes.
        app.go_on(Then::CloseTab(first), &ctx);
        assert_eq!(app.tabs.len(), 2);
    }

    fn app_with_tabs(count: usize) -> GuitarScoreApp {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        for index in 0..count {
            let song =
                gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("song");
            app.push_tab(Document::new(
                PathBuf::from(format!("song-{index}.gp")),
                song,
                gscore_session::FileFormat::Gp,
            ));
        }
        app
    }

    #[test]
    fn save_as_asks_for_the_active_tabs_path_when_nothing_is_being_saved() {
        let app = app_with_tabs(2);
        assert_eq!(app.saving_tab, None);
        // The bug this guards against: with no save running, "Save As" had no tab to save
        // and did nothing. It must use the active tab.
        assert_eq!(
            app.save_as_target(),
            app.tabs.get(app.active).map(|tab| tab.id)
        );
        // When a save is being prepared, that tab stays the one Save As asks for.
        let mut app = app;
        let id = app.tabs.first().unwrap().id;
        app.saving_tab = Some(id);
        assert_eq!(app.save_as_target(), Some(id));
        // Without an open tab there is nothing to save.
        let app = app_with_tabs(0);
        assert_eq!(app.save_as_target(), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn saving_over_a_file_another_program_changed_asks_first() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("gscore-changed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.gp");
        std::fs::write(&path, b"as opened").unwrap();
        let mut app = app_with_tabs(0);
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
        app.push_tab(Document::new(
            path.clone(),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.tabs.last_mut().unwrap().disk = crate::tasks::DiskStamp::at(&path);

        // Unchanged: the save starts at once.
        app.save_song(&ctx);
        assert!(app.dialog.is_none());
        assert!(app.tasks.busy());
        while app.tasks.busy() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.handle_events(&ctx);
        }
        assert_eq!(app.saving_tab, None);
        let saved = app.tabs.last().unwrap().disk;
        assert_eq!(
            saved,
            crate::tasks::DiskStamp::at(&path),
            "the save's stamp is kept"
        );

        // Another program writes the file: Save asks and writes nothing yet.
        std::fs::write(&path, b"changed elsewhere, longer").unwrap();
        app.save_song(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::ChangedOnDisk { .. })));
        assert!(!app.tasks.busy());
        assert_eq!(std::fs::read(&path).unwrap(), b"changed elsewhere, longer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_close_with_unsaved_changes_is_held_and_shows_the_window() {
        let ctx = egui::Context::default();
        let mut app = app_with_tabs(1);
        app.tabs[0]
            .document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        assert!(app.tabs[0].document.is_dirty());
        let mut input = egui::RawInput::default();
        let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        root.events.push(egui::ViewportEvent::Close);
        root.minimized = Some(true);
        let mut output = ctx.run_ui(input, |ui| app.handle_close_request(ui.ctx()));
        output.textures_delta.clear();
        assert!(matches!(app.dialog, Some(Dialog::Unsaved(_))));
        assert!(!app.may_close);
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        for wanted in [
            egui::ViewportCommand::CancelClose,
            egui::ViewportCommand::Minimized(false),
            egui::ViewportCommand::Focus,
        ] {
            assert!(commands.contains(&wanted), "{wanted:?} in {commands:?}");
        }
    }

    #[test]
    fn the_apps_own_quit_and_close_ask_before_closing() {
        // The bug this guards against: the app's close button and Quit sent
        // `ViewportCommand::Close` at once, and a window backend (GTK) closed on it without
        // the questions; only the window manager's own close request was held.
        let ctx = egui::Context::default();
        let mut app = app_with_tabs(1);
        app.tabs[0]
            .document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        assert!(app.tabs[0].document.is_dirty());
        app.request_close(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::Unsaved(_))));
        assert!(!app.may_close);
        assert!(app.closing_window);

        // Without changes it closes at once (not on macOS, where closing goes through
        // `NSApplication terminate:` and would end the test process).
        #[cfg(not(target_os = "macos"))]
        {
            let mut app = app_with_tabs(1);
            let mut output =
                ctx.run_ui(egui::RawInput::default(), |ui| app.request_close(ui.ctx()));
            output.textures_delta.clear();
            assert!(app.may_close);
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(
                commands.contains(&egui::ViewportCommand::Close),
                "closing at once: {commands:?}"
            );
        }
    }

    #[test]
    fn the_format_loss_and_read_back_dialogs_are_told_apart_and_readable() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.dialog = Some(Dialog::Losses {
                    path: PathBuf::from("Band Song.gp"),
                    details: vec![
                        "Track 1, measure 27, voice 1, beat 2, string 4 — tremolo picking: \
                         nothing became Sixteenth"
                            .to_owned(),
                        "Track 1, measure 27, voice 1, beat 2, string 5 — tremolo picking: \
                         nothing became Sixteenth"
                            .to_owned(),
                    ],
                });
                app
            });
        harness.run();
        harness.get_by_label("Guitar Pro 7 cannot keep these details");
        harness.snapshot("save_format_losses");

        // The same details, but as a read-back defect: different words, and the dialog
        // makes clear it is not a limit of Guitar Pro.
        harness.state_mut().dialog = Some(Dialog::ReadBack {
            path: PathBuf::from("Band Song.gp"),
            details: vec![
                "Track 3 — stereo position: 64 became 105".to_owned(),
                "Track 3 — reverb send: 43 became 11".to_owned(),
            ],
        });
        harness.run();
        harness.get_by_label("The saved file would differ from the song");
        harness.get_by_label("Cancel");
        harness.get_by_label("Save anyway");
        harness.snapshot("save_read_back_differences");
    }

    #[test]
    fn the_exit_work_runs_once_and_keeps_the_open_files() {
        let mut app = app_with_tabs(2);
        app.shutdown();
        assert_eq!(app.settings.open_files.len(), 2);
        // A second run (on macOS `on_exit` after the quit's own) finds no tabs left and
        // must not save that as "nothing open".
        app.shutdown();
        assert_eq!(app.settings.open_files.len(), 2);
    }

    #[test]
    fn save_as_does_not_start_while_another_save_is_running() {
        let ctx = egui::Context::default();
        let mut app = app_with_tabs(2);
        let saving = app.tabs.first().unwrap().id;
        app.saving_tab = Some(saving);
        app.active = 1;
        app.status = None;
        // No dialog may start here: the other save's result could not be told apart.
        app.save_as_active(&ctx);
        assert_eq!(app.saving_tab, Some(saving));
        assert!(
            app.status
                .as_deref()
                .is_some_and(|s| s.contains("still running")),
            "{:?}",
            app.status
        );
    }

    #[test]
    fn a_video_link_is_kept_when_it_is_opened() {
        let song = |media: &str| {
            let mut song =
                gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("song");
            let _ = song.set_media_state(Some(media.to_owned()));
            song
        };
        let video =
            r#"{"video":{"video":"aB3_dE5-gH7"},"points":[{"measure":0,"media_micros":500000}]}"#;
        assert!(as_written(song(video)).media_state().is_some());
        let recording = r#"{"source":{"kind":"local","path":"/x/take.wav","name":"take.wav"}}"#;
        assert!(as_written(song(recording)).media_state().is_some());
    }

    #[test]
    fn a_recording_path_and_video_link_survive_a_save_and_open() {
        use super::super::media::{MediaPoint, MediaSource, MediaState, VideoLink};

        let mut app = app_with_song("song.gp", 4);
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/music/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: -1_500_000,
            }],
            points: vec![MediaPoint {
                measure: 0,
                beat: 0,
                occurrence: 0,
                media_micros: 500_000,
                auto: false,
            }],
            ..MediaState::default()
        };
        app.apply_command(
            gscore_edit::Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        let tab = app.tabs.first().expect("a tab");
        let song = app.song_with_state(tab);
        let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).expect("save");
        let imported = gscore_io::import_guitar_pro_from_bytes(&bytes).expect("open");
        let opened = as_written(imported.song);
        assert_eq!(MediaState::of_song(&opened), Some(state));
    }

    #[test]
    fn a_share_link_brings_the_sync_points_also_as_gp8_automations() {
        use super::super::media::{MediaPoint, MediaSource, MediaState, VideoLink};

        let mut app = app_with_song("song.gp", 4);
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: 1_500_000,
            }],
            points: vec![
                MediaPoint {
                    measure: 0,
                    beat: 0,
                    occurrence: 0,
                    media_micros: 500_000,
                    auto: false,
                },
                MediaPoint {
                    measure: 2,
                    beat: 0,
                    occurrence: 0,
                    media_micros: 5_000_000,
                    auto: true,
                },
            ],
            ..MediaState::default()
        };
        app.apply_command(
            gscore_edit::Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        let tab = app.tabs.first().expect("a tab");
        let options = super::super::share_song::ShareOptions::all(1, 1);
        let shared = app.song_to_share(tab, &options).expect("shared");
        // The link sends the points once, in the state...
        assert_eq!(shared.embedded_sync_points().count(), 0);
        let payload = gscore_io::share_bytes(&shared).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        // ...and the recipient makes the GP8 automations from it, for a file saved later.
        let opened = with_link_sync_points(read);
        let gp8: Vec<_> = opened.embedded_sync_points().collect();
        assert_eq!(gp8.len(), 2);
        assert_eq!(gp8.first().map(|point| point.bar), Some(0));
        assert!(
            gp8.first()
                .is_some_and(|point| point.frame_offset.is_some())
        );
        // The video and offset come in the notes, without the recording.
        let read = opened;
        // A shared song opens through the notes state, as Open does.
        let opened = as_written(read.clone());
        let media = MediaState::of_song(&opened).expect("media");
        assert_eq!(media.source, None);
        assert_eq!(media.videos, state.videos);
        assert_eq!(media.points, state.points);
        assert_eq!(read.embedded_sync_points().count(), 2);
    }

    /// Lets the Share Link window's background build report.
    fn share_link_of(app: &mut GuitarScoreApp, ctx: &egui::Context) -> Option<String> {
        use super::super::share_dialog::{ShareBuild, ShareDialog};
        while app.tasks.busy() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.handle_events(ctx);
        }
        match &app.share_dialog {
            Some(ShareDialog::Make(make)) => match &make.build {
                ShareBuild::Ready { url, .. } => Some(url.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    #[test]
    fn the_share_window_builds_again_for_new_options_and_a_changed_song() {
        use super::super::share_dialog::ShareDialog;

        let ctx = egui::Context::default();
        let mut app = app_with_song("song.gp", 4);
        app.apply_command(
            gscore_edit::Command::InsertTrack {
                at: gscore_model::TrackIndex::new(1),
            },
            false,
        );
        // A note on the first track, so the links of each track differ.
        app.tabs[0]
            .document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .expect("a note");
        app.share_link_active(&ctx);
        let both = share_link_of(&mut app, &ctx).expect("a link of both tracks");

        let Some(ShareDialog::Make(make)) = &mut app.share_dialog else {
            panic!("the make window");
        };
        assert_eq!(make.tracks.len(), 2);
        make.options.tracks = vec![true, false];
        app.share_options_changed(&ctx);
        let one = share_link_of(&mut app, &ctx).expect("a link of one track");
        assert!(one.len() < both.len(), "{} < {}", one.len(), both.len());

        // A track deleted while the window is open: the checkboxes are read again rather
        // than pointing at the wrong tracks, and the link is built again.
        app.apply_command(
            gscore_edit::Command::DeleteTrack {
                track: gscore_model::TrackIndex::new(0),
            },
            false,
        );
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.show_share_dialog(ui.ctx());
        });
        output.textures_delta.clear();
        let Some(ShareDialog::Make(make)) = &app.share_dialog else {
            panic!("the make window stays");
        };
        assert!(make.tracks_changed);
        assert_eq!(make.options.tracks, vec![true]);
        // Only the second track (empty, unticked before) is left, and the link is its.
        let after = share_link_of(&mut app, &ctx).expect("a link of the remaining track");
        assert_ne!(after, one);
    }

    /// A tab with `measures` empty 4/4 bars on a six-string guitar, opened from `path`.
    fn app_with_song(path: &str, measures: usize) -> GuitarScoreApp {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], measures)
            .expect("song");
        app.push_tab(Document::new(
            PathBuf::from(path),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app
    }

    /// Puts the active tab's cursor at `measure`/`beat`/`string` (all exist in the test songs).
    fn move_cursor(app: &mut GuitarScoreApp, measure: usize, beat: usize, string: u8) {
        let mut cursor = gscore_edit::Cursor::start(gscore_model::TrackIndex::new(0));
        cursor.measure = gscore_model::MeasureIndex::new(measure);
        cursor.beat = gscore_model::BeatIndex::new(beat);
        cursor.string = string;
        app.document_mut()
            .expect("document")
            .editor_mut()
            .set_cursor(cursor);
    }

    #[test]
    fn opening_a_file_returns_to_the_cursor_and_selection_it_was_left_at() {
        let path = PathBuf::from("remembered.gp");
        let mut settings = Settings::default();
        settings.remember_position(FilePosition {
            path: path.clone(),
            track: 0,
            staff: 0,
            measure: 2,
            voice: 0,
            beat: 1,
            string: 3,
            shown_track: 0,
            score: FileScore::One,
            selection: Some(FileSelection::Beats {
                track: 0,
                staff: 0,
                voice: 0,
                anchor_measure: 1,
                anchor_beat: 0,
                focus_measure: 2,
                focus_beat: 1,
            }),
        });
        let ctx = egui::Context::default();
        let mut app =
            GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("song");
        app.push_tab(Document::new(
            path.clone(),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.restore_position(&path);
        let editor = app.document().expect("document").editor();
        assert_eq!(editor.cursor().measure.get(), 2);
        assert_eq!(editor.cursor().beat.get(), 1);
        assert_eq!(editor.cursor().string, 3);
        let selection = editor.selection().expect("the selection came back");
        assert_eq!(selection.first_measure().get(), 1);
        assert_eq!(selection.last_measure().get(), 2);
    }

    #[test]
    fn a_measure_selection_comes_back_to_the_grid_too() {
        let path = PathBuf::from("bars.gp");
        let mut settings = Settings::default();
        settings.remember_position(FilePosition {
            path: path.clone(),
            measure: 1,
            selection: Some(FileSelection::Measures {
                anchor: 1,
                focus: 2,
                track: None,
            }),
            ..FilePosition::default()
        });
        let ctx = egui::Context::default();
        let mut app =
            GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 3).expect("song");
        app.push_tab(Document::new(
            path.clone(),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.restore_position(&path);
        let selection = app.selection().expect("the grid shows the selection");
        assert_eq!(selection.anchor, 1);
        assert_eq!(selection.focus, 2);
        assert_eq!(selection.track, None);
    }

    #[test]
    fn a_stored_place_that_no_longer_exists_is_clamped_or_dropped() {
        let path = PathBuf::from("shorter.gp");
        let mut settings = Settings::default();
        settings.remember_position(FilePosition {
            path: path.clone(),
            measure: 99,
            beat: 99,
            selection: Some(FileSelection::Beats {
                track: 0,
                staff: 0,
                voice: 0,
                anchor_measure: 99,
                anchor_beat: 99,
                focus_measure: 99,
                focus_beat: 99,
            }),
            ..FilePosition::default()
        });
        let ctx = egui::Context::default();
        let mut app =
            GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("song");
        app.push_tab(Document::new(
            path.clone(),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.restore_position(&path);
        let editor = app.document().expect("document").editor();
        assert_eq!(editor.cursor().measure.get(), 1);
        assert!(editor.selection().is_none());
    }

    #[test]
    fn the_settings_remember_where_each_open_tab_is() {
        let mut app = app_with_song("place.gp", 4);
        move_cursor(&mut app, 2, 1, 4);
        let document = app.document_mut().expect("document");
        document
            .editor_mut()
            .set_selection(Some(gscore_edit::Selection::Measures {
                anchor: gscore_model::MeasureIndex::new(1),
                focus: gscore_model::MeasureIndex::new(2),
                track: None,
            }));
        let settings = app.settings();
        let stored = settings
            .position_for(Path::new("place.gp"))
            .expect("the place is remembered");
        assert_eq!(stored.measure, 2);
        assert_eq!(stored.beat, 1);
        assert_eq!(stored.string, 4);
        assert_eq!(
            stored.selection,
            Some(FileSelection::Measures {
                anchor: 1,
                focus: 2,
                track: None,
            })
        );
    }

    /// A song of three tracks with the score views `views`, each of the last two tracks.
    fn song_with_views(views: &[&str]) -> gscore_model::Song {
        let tunings = [gscore_model::testing::GUITAR_6; 3];
        let mut song = gscore_model::testing::song(&tunings, 2).expect("song");
        let views: Vec<_> = views
            .iter()
            .map(|name| gscore_model::ScoreView {
                name: (*name).to_owned(),
                tracks: [1, 2]
                    .map(|track| gscore_model::ViewTrack {
                        track: gscore_model::TrackIndex::new(track),
                        staves: gscore_model::TrackStaves::TAB_ONLY,
                    })
                    .to_vec(),
                hide_empty_staves: false,
            })
            .collect();
        let _change = song.set_score_views(&views).expect("views");
        song
    }

    /// The tracks a score shows come back when its file is opened again, a score view by
    /// its name; all tracks when that view is gone.
    #[test]
    fn opening_a_file_shows_the_tracks_it_was_left_with() {
        use super::super::score_view::ScoreTracks;
        let path = PathBuf::from("band.gp");
        let left = ["Rhythm", "Solo"];
        for (shown, views, back) in [
            (ScoreTracks::Cursor, left.as_slice(), ScoreTracks::Cursor),
            (ScoreTracks::All, left.as_slice(), ScoreTracks::All),
            (ScoreTracks::View(1), left.as_slice(), ScoreTracks::View(1)),
            // Moved to the front meanwhile, then gone.
            (
                ScoreTracks::View(1),
                ["Solo", "Rhythm"].as_slice(),
                ScoreTracks::View(0),
            ),
            (
                ScoreTracks::View(1),
                ["Rhythm"].as_slice(),
                ScoreTracks::All,
            ),
        ] {
            let mut app = app_with_song("unused.gp", 1);
            app.remove_tab(0);
            let open = |app: &mut GuitarScoreApp, views: &[&str]| {
                app.push_tab(Document::new(
                    path.clone(),
                    song_with_views(views),
                    gscore_session::FileFormat::Gp,
                ));
                app.restore_position(&path);
            };
            open(&mut app, &left);
            assert_eq!(app.tabs[0].score, ScoreTracks::Cursor, "a new file");
            app.choose_score_tracks(shown);
            app.remove_tab(0);
            open(&mut app, views);
            assert_eq!(app.tabs[0].score, back, "left with {shown:?}");
        }
    }

    #[test]
    fn closing_a_tab_keeps_its_place_for_the_next_open() {
        let mut app = app_with_song("closed.gp", 4);
        move_cursor(&mut app, 2, 1, 4);
        app.remove_tab(0);
        assert_eq!(app.tab_count(), 0);
        let settings = app.settings();
        let stored = settings
            .position_for(Path::new("closed.gp"))
            .expect("the closed tab's place stays");
        assert_eq!(stored.measure, 2);
    }
}
