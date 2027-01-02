//! Opening, saving and closing songs, and the questions around them: unsaved changes before
//! closing a tab or the window, and a save that would lose details.
//!
//! Every song opens in its own tab; opening another file never closes or disturbs the
//! current one. Saving always writes Guitar Pro 7 (`.gp`) with the safe-save procedure of
//! `gscore-session`. A file opened in another format is never overwritten: Save asks for
//! a new `.gp` file instead (AGENTS.md "Saving").

mod closing;
mod dialogs;
mod events;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

/// The browser version a link made on the desktop opens in (the release's GitHub Pages
/// site, which takes the song from the link's `#s=`).
#[cfg(not(target_arch = "wasm32"))]
const PUBLIC_SITE: &str = "https://gerrit91.github.io/guitarscore/";

use gscore_model::SongTextField;
use gscore_session::FoundSession;

use super::GuitarScoreApp;
use super::save_close::Then;
use super::tab::{Tab, TabId};
use crate::document::Document;
use crate::settings::same_file;
use crate::tasks::MidiOpen;

/// The path and format of a new, unsaved score: Save asks for a real `.gp` file.
const UNTITLED: &str = "Untitled.gp";

/// A question for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Dialog {
    /// The tab has unsaved changes; save them before going on?
    Unsaved(TabId),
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
pub(crate) fn with_song_state(song: gscore_model::Song) -> gscore_model::Song {
    with_song_state_told(song).0
}

/// As [`with_song_state`], and what to tell the user when marks moved by hand could not keep
/// their place, as another program changed the notes there.
pub(crate) fn with_song_state_told(
    mut song: gscore_model::Song,
) -> (gscore_model::Song, Option<String>) {
    let mut told = None;
    let (notes, state) = super::song_state::split(song.notes().map(str::to_owned));
    if state.is_some() {
        song = song.with_notes(notes);
    }
    if let Some(state) = state.as_ref() {
        told = state.apply_to_song(&mut song).message();
    }
    // A Guitar Pro 8 file's own backing track, when GuitarScore has not linked media to
    // the song yet: part of the file as opened (no edit, nothing to save).
    if song.media_state().is_none()
        && let Some(media) = super::media_gp8::imported(&song)
    {
        let _ = song.set_media_state(Some(media.to_json()));
    }
    (song, told)
}

/// The loss a save reports when GuitarScore's own state for the song is too large to store.
const STATE_TOO_LARGE: &str = "GuitarScore's own settings for this song (tones, plugin \
                               settings, mixer and views) are too large to store in the file \
                               and would not be saved";

impl GuitarScoreApp {
    /// Opens the new-song dialog (its fields start as "New Song", 120 BPM).
    pub fn new_song(&mut self, ctx: &egui::Context) {
        let templates = self.templates_folder.as_deref();
        let templates = templates.map(super::templates::names).unwrap_or_default();
        self.new_song_dialog = Some(super::new_song::NewSongDialog::new(templates));
        ctx.request_repaint();
    }

    /// Makes a new, unsaved score with `title` and `tempo` in a new tab: a copy of
    /// `template`, or one guitar track.
    pub(super) fn create_new_song(
        &mut self,
        title: String,
        tempo: u32,
        template: Option<gscore_model::Song>,
    ) {
        match template.map_or_else(gscore_model::Song::new_score, Ok) {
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
            // Not behind a file dialog (a file dropped on the window): its answer is meant
            // for the song shown now.
            if !self.tasks.dialog_open() {
                self.switch_tab(index);
            }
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
            .chain(self.midi_imports.iter().map(|window| window.path()))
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
        if let Err(error) =
            self.tasks
                .open(path, self.recovery_dir.clone(), options, MidiOpen::Ask, ctx)
        {
            self.notice = Some(error);
        }
    }

    /// Lets later starts of the program open their files here.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn share_window(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let raise = move |_| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        };
        self.later_starts = crate::single_window::Listener::start(Box::new(raise));
    }

    /// How the window comes forward when a later start asks for it, called on any thread with
    /// the desktop's activation token; for a window egui's own commands do not reach.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_raise_window(&self, raise: crate::Raise) {
        if let Some(starts) = &self.later_starts {
            starts.set_raise(raise);
        }
    }

    /// Opens what later starts of the program handed over.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn open_from_later_starts(&mut self, ctx: &egui::Context) {
        while let Some(asked) = self.later_starts.as_ref().and_then(|starts| starts.next()) {
            if let Some(path) = asked {
                self.open(path, ctx);
            }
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
        self.restoring.clone_from(&files);
        self.open_first(files, active, ctx);
    }

    /// Opens `files` one after another, then selects the tab of `active`.
    pub(super) fn open_first(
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
            let restored = self.restoring.iter().position(|known| *known == path);
            let midi = match restored.map(|index| self.restoring.swap_remove(index)) {
                Some(path) => MidiOpen::Quiet(self.settings.midi_choices(&path).cloned()),
                None => MidiOpen::Ask,
            };
            // A spawn failure only skips this file; the next one still opens.
            if let Err(error) = self
                .tasks
                .open(path, self.recovery_dir.clone(), options, midi, ctx)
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

    /// Shows the MusicXML import dialog (File › Import › MusicXML).
    pub(super) fn ask_import_musicxml(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.tasks.pick_musicxml(ctx) {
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
            self.save_close.cancel_close();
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
            self.save_close.cancel_close();
            return;
        }
        if !self.save_close.begin(id, then) {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
            // Or the window would wait for this answer forever and never close.
            self.save_close.cancel_close();
            return;
        }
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
            if tab.changed_on_disk() {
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
        if self.save_close.saving_tab().is_some() {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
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
        if self.save_close.begin(id, None) {
            self.save_as(ctx);
        }
    }

    /// The tab "Save As…" asks a path for: the one being saved already, else the active
    /// one. `None` without an open tab.
    fn save_as_target(&self) -> Option<TabId> {
        self.save_close
            .saving_tab()
            .or_else(|| self.tabs.get(self.active).map(|tab| tab.id))
    }

    /// Asks where to save the tab being saved as a `.gp` file.
    pub(super) fn save_as(&mut self, ctx: &egui::Context) {
        // A second picker is ignored, so there would be no reply to release this save.
        if self.tasks.dialog_open() {
            self.notice = Some("Close the open file dialog before using Save As.".to_owned());
            self.abandon_save();
            return;
        }
        let Some(tab) = self
            .save_close
            .saving_tab()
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
        // The bars are in the name, so that it is not the song's own image.
        let bars = (format == crate::export::ExportFormat::Selection)
            .then(|| tab.document.editor().selection())
            .flatten()
            .map(|selection| {
                let number = |measure: gscore_model::MeasureIndex| measure.get().saturating_add(1);
                let (first, last) = (selection.first_measure(), selection.last_measure());
                if first == last {
                    format!(" bar {}", number(first))
                } else {
                    format!(" bars {}-{}", number(first), number(last))
                }
            })
            .unwrap_or_default();
        let name = format!("{stem}{bars}.{}", format.extension());
        if let Err(error) = self.tasks.pick_export_file(format, name, ctx) {
            self.notice = Some(error);
        }
    }

    /// The export settings the player has now (the engine, tones, buses), for rendering
    /// audio files.
    pub(super) fn audio_export(&mut self) -> crate::tasks::AudioExport {
        // Only this export's.
        let _ = self.playback.plugins().take_exported();
        crate::tasks::AudioExport {
            soundfont: self.playback.soundfont().map(Path::to_path_buf),
            modelled: self.playback.modelled_guitars(),
            sample_rate: self.playback.sample_rate(),
            models: self.playback.string_models(),
            engines: self.playback.lane_engines(),
            tones: self.playback.export_tones(),
            trims: self.playback.trims().to_vec(),
            rooms: self.playback.export_rooms(),
            kits: self.playback.export_kits(),
            parts: self.playback.export_parts(),
            buses: self.playback.export_buses(),
            playing: self.playback.further_lanes(),
            // Last: the lines above make them.
            plugins: self.playback.plugins().take_exported(),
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
            ExportFormat::Png => self.start_png_export(path, ctx),
            ExportFormat::Svg => self.start_svg_export(path, ctx),
            ExportFormat::Selection => self.start_bars_export(path, ctx),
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
            ExportFormat::MusicXml => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let song = tab.document.song().clone();
                if let Err(error) = self.tasks.export_musicxml(song, path, ctx) {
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

    /// Exports the pages the PDF would have as images, one file each.
    fn start_png_export(&mut self, path: PathBuf, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song().clone();
        let score = self.printed_score(tab, &song.page_setup());
        if let Err(error) = self.tasks.export_png(song, score, path, ctx) {
            self.notice = Some(error);
        }
    }

    /// Exports the selected bars as one image: of the selected track, or of every track the
    /// view shows when the selection is over all of them.
    fn start_bars_export(&mut self, path: PathBuf, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(selection) = tab.document.editor().selection() else {
            self.notice = Some("Not exported: no bars are selected".to_owned());
            return;
        };
        let song = tab.document.song().clone();
        let mut score = self.printed_score(tab, &song.page_setup());
        let track = match selection {
            gscore_edit::Selection::Beats { track, .. } => Some(track),
            gscore_edit::Selection::Measures { track, .. } => track,
        };
        if let Some(track) = track {
            score.tracks = vec![track.get()];
        }
        let bars = (
            selection.first_measure().get(),
            selection.last_measure().get(),
        );
        if let Err(error) = self.tasks.export_bars(song, score, bars, path, ctx) {
            self.notice = Some(error);
        }
    }

    /// Exports the pages the PDF would have as SVG images, one file each.
    fn start_svg_export(&mut self, path: PathBuf, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song().clone();
        let score = self.printed_score(tab, &song.page_setup());
        if let Err(error) = self.tasks.export_svg(song, score, path, ctx) {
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
            transparent: self.settings.transparent_images,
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
            line_scope: Some(score.lines),
            note_spacing: self.view.note_spacing,
            track_staves: score.staves,
            multi_bar_rests: self.view.multi_bar_rests,
            highlights: self.view.highlights,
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
        let song = super::media_gp8::for_saving(tab.document.song().clone());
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
        let song = tab.document.song().without_backing_track();
        let state = self.song_state(tab);
        let (song, state) = super::share_song::reduce(song, state, options)?;
        let notes =
            super::song_state::encode_for_link(song.notes().map(str::to_owned), state.as_ref());
        Ok(song.with_notes(notes))
    }

    /// Saves the tab being saved to `path` in the background.
    pub(in crate::app) fn start_save(
        &mut self,
        path: PathBuf,
        allow_losses: bool,
        ctx: &egui::Context,
    ) {
        // What the plugins' open editors changed is in the song first.
        self.take_plugin_states_before_saving();
        // The tab may have been closed meanwhile (while the file dialog was open).
        let Some(index) = self
            .save_close
            .saving_tab()
            .and_then(|id| self.tab_index(id))
        else {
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
        let (song, state_dropped, recording) = if tab.document.is_merge_result() {
            (tab.document.song().clone(), false, None)
        } else {
            let (song, dropped) = self.song_with_state_checked(tab);
            let recording = super::media_recording::linked_file(tab);
            let recording = super::media_gp8::to_embed(tab.document.song(), recording);
            (song, dropped, recording)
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
        let saving = self
            .tasks
            .save(song, recording, path, revision, allow_losses, ctx);
        if let Err(error) = saving {
            self.notice = Some(error);
            self.abandon_save();
        }
    }

    /// The save did not happen (cancelled or failed): what waited for it does not happen
    /// either, and a window close or a multi-tab close (Close All, Close Others) that
    /// waited for it is called off (a fresh close asks again). Left queued, the other tabs
    /// would close later, after some unrelated tab's question.
    pub(super) fn abandon_save(&mut self) {
        self.auto_saving.saving = None;
        self.save_close.abandon();
        #[cfg(not(target_arch = "wasm32"))]
        self.cancel_pending_update();
    }
}
