//! The open document: the song being edited (through a [`TabEditor`]), where it came from,
//! whether it has unsaved changes, its layouts, and its recovery journal.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gscore_edit::{Command, TabEditor};
use gscore_layout::{Fonts, Layout, LayoutCache, LayoutOptions};
use gscore_model::{
    LastLine, LineBars, LineRules, LineScope, MeasureIndex, Repeat, Section, Song, TrackIndex,
};
use gscore_play::Timeline;
use gscore_session::{FileFormat, Journal};

/// The layout last shown (its tracks, primary track, revision and options), and the
/// measure cache (per track) that makes the next layout after an edit cheap.
#[derive(Debug, Default)]
struct Layouts {
    shown: Option<Shown>,
    cache: LayoutCache,
}

/// What a layout shows, and the layout.
#[derive(Debug)]
struct Shown {
    tracks: Vec<usize>,
    primary: usize,
    revision: u64,
    /// The preview it shows (its number), if any.
    preview: Option<u64>,
    options: LayoutOptions,
    layout: Result<Arc<Layout>, String>,
}

/// Edits shown in the score before they are made, on a copy of the song.
#[derive(Debug)]
struct Preview {
    commands: Vec<Command>,
    /// The revision they were tried on.
    revision: u64,
    /// Told apart from the previews before it.
    number: u64,
    /// The song with them; `None` if they do not work.
    song: Option<Song>,
}

/// What the song grid shows: which measures have notes (one row per track), and the
/// section markers and repeats above the measure columns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GridData {
    /// One row per track, one `true` per measure that holds notes.
    pub cells: Vec<Vec<bool>>,
    /// The section marker at each measure, if any.
    pub sections: Vec<Option<Section>>,
    /// The repeat signs at each measure.
    pub repeats: Vec<Repeat>,
    /// The tempo changes within the song, for its automation lane.
    pub tempos: Vec<gscore_model::TempoChange>,
}

/// A song open in the app.
#[derive(Debug)]
pub struct Document {
    path: PathBuf,
    /// The format the file is in; only `.gp` files are saved in place.
    format: FileFormat,
    /// Whether `path` is a real file this tab can be reopened from after a restart (a
    /// brand-new or recovered-without-a-file song is not).
    reopenable: bool,
    editor: TabEditor,
    /// The content mark of the song as last saved (or opened); `None` while nothing of it
    /// is saved (a recovered document). Undoing back to that state makes the document
    /// saved again ([`gscore_edit::TabEditor::content_mark`]).
    saved_mark: Option<u64>,
    /// The save running in the background: the revision it writes and that revision's
    /// content mark, so edits made meanwhile stay unsaved.
    saving: Option<(u64, u64)>,
    /// The shown layout and the measure cache. An edit makes the layout stale; it is laid
    /// out again on the next frame, reusing every measure that did not change.
    layouts: Layouts,
    /// What the score shows instead of the song while a command is being chosen. Never
    /// saved, journaled, played or undone.
    preview: Option<Preview>,
    /// How many previews there were.
    previews: u64,
    /// The song grid's squares and markers, with the revision they show.
    grid: Option<(u64, Arc<GridData>)>,
    /// The song's played measures and tempo, with the revision they show, for the time
    /// readout.
    timeline: Option<(u64, Option<Arc<Timeline>>)>,
    /// The recovery journal every edit is recorded in (`None` without a recovery
    /// directory, or if it could not be created).
    journal: Option<Journal>,
    /// The journal's error, once reported.
    journal_reported: bool,
    /// A read-only view (a diff tab's song): never saved, journaled, reopened or edited.
    read_only: bool,
    /// A merge tab's result: read-only for editing, but saved to the merge's output file
    /// and unsaved until it is (closing or quitting asks first).
    merge_result: bool,
    /// For a merge result: whether its file is chosen (else the first Save asks where,
    /// suggesting `path`).
    merge_output_chosen: bool,
    /// A bar of a merge being edited for an own version: kept by the merge, never saved
    /// to a file or on a timer.
    merge_edit: bool,
}

impl Document {
    /// A document for `song`, read from `path` in `format`.
    pub fn new(path: PathBuf, song: Song, format: FileFormat) -> Self {
        Document::with_editor(
            path,
            TabEditor::new(song, TrackIndex::new(0)),
            format,
            None,
            true,
        )
    }

    /// A new, unsaved song: `path` is a placeholder, so Save asks for a real `.gp` file and
    /// the tab is not reopened at the next start.
    pub fn unsaved(path: PathBuf, song: Song, format: FileFormat) -> Self {
        Document::with_editor(
            path,
            TabEditor::new(song, TrackIndex::new(0)),
            format,
            None,
            false,
        )
    }

    /// Protects a new desktop song without giving its placeholder path a file on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn journal_new_song(
        &mut self,
        root: &Path,
        options: gscore_session::RecoveryOptions,
    ) -> Result<(), String> {
        self.journal = Some(Journal::start_new(root, self.song().clone(), options)?);
        Ok(())
    }

    /// A document whose edits are recorded in `journal`.
    pub fn with_journal(path: PathBuf, song: Song, format: FileFormat, journal: Journal) -> Self {
        Document::with_editor(
            path,
            TabEditor::new(song, TrackIndex::new(0)),
            format,
            Some(journal),
            true,
        )
    }

    /// A read-only document holding a diff tab's song: it has no journal, is not reopened
    /// at the next start, and is never saved.
    pub fn read_only(path: PathBuf, song: Song, format: FileFormat) -> Self {
        let mut document = Document::with_editor(
            path,
            TabEditor::new(song, TrackIndex::new(0)),
            format,
            None,
            false,
        );
        document.read_only = true;
        document
    }

    /// A merge tab's merged song, written to `output` by Save. Nothing of it is saved yet:
    /// until it is, closing the tab or quitting asks first.
    pub fn merge_result(output: PathBuf, song: Song, output_chosen: bool) -> Self {
        let mut document = Document::read_only(output, song, FileFormat::Gp);
        document.merge_result = true;
        document.merge_output_chosen = output_chosen;
        document.saved_mark = None;
        document
    }

    /// A recovered document: `editor` holds the replayed edits (not saved yet).
    /// `reopenable` says whether `path` is a real file to reopen at the next start.
    pub fn recovered(
        path: PathBuf,
        editor: TabEditor,
        format: FileFormat,
        journal: Option<Journal>,
        reopenable: bool,
    ) -> Self {
        let mut document = Document::with_editor(path, editor, format, journal, reopenable);
        // Nothing of it is saved: no state ever matches.
        document.saved_mark = None;
        document
    }

    fn with_editor(
        path: PathBuf,
        editor: TabEditor,
        format: FileFormat,
        journal: Option<Journal>,
        reopenable: bool,
    ) -> Self {
        Document {
            path,
            format,
            reopenable,
            saved_mark: Some(editor.content_mark()),
            saving: None,
            editor,
            layouts: Layouts::default(),
            preview: None,
            previews: 0,
            grid: None,
            timeline: None,
            journal,
            journal_reported: false,
            read_only: false,
            merge_result: false,
            merge_output_chosen: false,
            merge_edit: false,
        }
    }

    /// Whether this is a read-only view (a diff or merge tab's song).
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Whether this is a merge tab's result, which Save writes to the merge's output.
    pub fn is_merge_result(&self) -> bool {
        self.merge_result
    }

    /// A bar of a merge, editable, for an own version: like [`Document::unsaved`], but the
    /// merge keeps it, so it is never saved to a file or on a timer.
    pub fn merge_edit(path: PathBuf, song: Song, format: FileFormat) -> Self {
        let mut document = Document::unsaved(path, song, format);
        document.merge_edit = true;
        document
    }

    /// Whether this is a bar of a merge being edited ([`Document::merge_edit`]).
    pub fn is_merge_edit(&self) -> bool {
        self.merge_edit
    }

    /// Whether this merge result's file is chosen: Save writes it without asking.
    pub fn merge_output_chosen(&self) -> bool {
        self.merge_result && self.merge_output_chosen
    }

    /// Whether Save may write this document: every editable one, and a merge result.
    pub fn may_save(&self) -> bool {
        !self.read_only || self.merge_result
    }

    /// Replaces the song of a read-only view (a merge tab after a conflict choice),
    /// dropping its cached layout/grid/timeline.
    pub fn replace_read_only_song(&mut self, song: Song) {
        if !self.read_only {
            return;
        }
        self.editor = TabEditor::new(song, TrackIndex::new(0));
        // A new conflict choice in a merge is not saved yet; a diff view never is dirty.
        self.saved_mark = if self.merge_result {
            None
        } else {
            Some(self.editor.content_mark())
        };
        self.saving = None;
        self.layouts = Layouts::default();
        self.grid = None;
        self.timeline = None;
    }

    /// Hands the edits since the last call to the recovery journal (the writing happens
    /// in the background). Returns the journal's error the first time there is one.
    pub fn record_changes(&mut self) -> Option<String> {
        let applied = self.editor.take_applied();
        let journal = self.journal.as_mut()?;
        journal.record(&applied, self.editor.song());
        if self.journal_reported {
            return None;
        }
        let error = journal.error()?;
        self.journal_reported = true;
        Some(format!(
            "{error}. Edits are not protected against a crash; save often."
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn journal_needs_flush(&self) -> bool {
        self.journal.as_ref().is_some_and(Journal::needs_flush)
    }

    /// Tells the recovery journal where the user is (`place`: a `FilePosition` as JSON), so
    /// a recovered document opens there. Cheap when nothing changed.
    pub fn record_place(&mut self, place: &str) {
        if let Some(journal) = &mut self.journal {
            journal.place(place);
        }
    }

    /// Writes a recovery snapshot of the song now (after a contained panic).
    pub fn snapshot(&mut self) {
        let _ = self.record_changes();
        if let Some(journal) = &mut self.journal {
            journal.snapshot(self.editor.song());
        }
    }

    /// Whether edits are recorded for crash recovery.
    pub fn is_journaled(&self) -> bool {
        self.journal.is_some()
    }

    /// The document is closed normally (saved, or its changes discarded): its recovery
    /// folder goes. The journal finishes on a thread of its own, unless `wait` (at exit).
    pub fn close(mut self, wait: bool) {
        let _ = self.record_changes();
        if let Some(journal) = self.journal.take() {
            if wait {
                journal.close();
            } else {
                // The thread only exists to keep file work off the UI thread; if it cannot
                // start, the folder stays and is cleaned up on the next start.
                let _ = std::thread::Builder::new()
                    .name("gscore-journal-close".to_owned())
                    .spawn(move || journal.close());
            }
        }
    }

    /// The format the song was read in (or is saved in).
    pub fn format(&self) -> FileFormat {
        self.format
    }

    /// The file the song came from (or was last saved to).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file to reopen after a restart, if this tab is backed by a real file (a brand-new
    /// or recovered-without-a-file song is not).
    pub fn reopen_path(&self) -> Option<&Path> {
        self.reopenable.then_some(self.path.as_path())
    }

    /// The song as edited so far.
    pub fn song(&self) -> &Song {
        self.editor.song()
    }

    /// Shows the score as `commands` would leave it, without making the edit; none ends the
    /// preview. Returns whether what is shown changed.
    pub fn set_preview(&mut self, commands: Vec<Command>) -> bool {
        let revision = self.editor.revision();
        if commands.is_empty() {
            return self.preview.take().is_some_and(|old| old.song.is_some());
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|old| old.revision == revision && old.commands == commands)
        {
            return false;
        }
        let mut song = self.song().clone();
        let tracks = song.track_count();
        let works = commands
            .iter()
            .all(|command| command.apply(&mut song).is_ok());
        self.previews = self.previews.wrapping_add(1);
        self.preview = Some(Preview {
            commands,
            revision,
            number: self.previews,
            // The view is of the tracks there are.
            song: (works && song.track_count() == tracks).then_some(song),
        });
        true
    }

    fn preview(&self) -> Option<(u64, &Song)> {
        let revision = self.editor.revision();
        let preview = self.preview.as_ref()?;
        let song = preview.song.as_ref()?;
        (preview.revision == revision).then_some((preview.number, song))
    }

    /// Whether the score shows an edit that is not made.
    pub fn is_previewing(&self) -> bool {
        self.preview().is_some()
    }

    /// The song the score shows: with the edit being chosen, else as it is.
    pub fn shown_song(&self) -> &Song {
        self.preview().map_or_else(|| self.song(), |(_, song)| song)
    }

    /// The editor: cursor, history, revision.
    pub fn editor(&self) -> &TabEditor {
        &self.editor
    }

    /// The editor, to edit.
    pub fn editor_mut(&mut self) -> &mut TabEditor {
        &mut self.editor
    }

    /// Whether the song differs from what was opened or last saved. Undoing back to that
    /// state makes it saved again.
    pub fn is_dirty(&self) -> bool {
        self.may_save() && self.saved_mark != Some(self.editor.content_mark())
    }

    /// A save of the current revision starts (in the background): remembers which state
    /// it writes, for [`Document::mark_saved`]. Returns the revision to report back.
    pub fn save_started(&mut self) -> u64 {
        let revision = self.editor.revision();
        self.saving = Some((revision, self.editor.content_mark()));
        revision
    }

    /// Whether Save can write back to the same file: only Guitar Pro 7+ files can be
    /// written, and a file opened in another format is never overwritten in a new one.
    pub fn saves_in_place(&self) -> bool {
        self.format == FileFormat::Gp
    }

    /// Records that `revision` was saved to `path`. Later edits stay recoverable
    /// under the new path, even if they arrived during the first Save As.
    pub fn mark_saved(&mut self, path: PathBuf, revision: u64) {
        let _ = self.record_changes();
        // Replacing a merge result clears the pending save. Its fresh editor can
        // have the very same revision as the editor whose song went to disk.
        self.saved_mark = self
            .saving
            .take()
            .filter(|(started, _)| *started == revision)
            .map(|(_, mark)| mark);
        if let Some(journal) = &mut self.journal {
            if self.saved_mark.is_some() && revision == self.editor.revision() {
                journal.saved(&path);
            } else {
                #[cfg(not(target_arch = "wasm32"))]
                journal.update_source(&path);
            }
        }
        self.path = path;
        self.format = FileFormat::Gp;
        // A merge result saved once keeps going to that file.
        self.merge_output_chosen = self.merge_result;
        // It is a real file now (a new song saved to disk can be reopened next time); a
        // merge tab stays a merge view, not a song to reopen.
        self.reopenable = !self.read_only;
    }

    /// The title to show: the song's title, or the file name.
    pub fn display_title(&self) -> String {
        if self.song().title().is_empty() {
            self.path.file_name().map_or_else(
                || "Untitled".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            )
        } else {
            self.song().title().to_owned()
        }
    }

    /// Drops the cached track layouts. Call after an edit that changes the score or the
    /// track order (the layout cache is keyed by track index).
    pub fn forget_layouts(&mut self) {
        self.layouts = Layouts::default();
    }

    /// What the song grid shows for the current revision, computed once per revision.
    pub fn grid(&mut self) -> Arc<GridData> {
        let revision = self.editor.revision();
        if let Some((cached, grid)) = &self.grid
            && *cached == revision
        {
            return Arc::clone(grid);
        }
        let song = self.editor.song();
        let measures = song.measure_count();
        let cells = song
            .tracks()
            .map(|track| {
                (0..measures)
                    .map(|index| {
                        track
                            .measure(MeasureIndex::new(index))
                            .is_some_and(|measure| measure.has_notes())
                    })
                    .collect()
            })
            .collect();
        let grid = Arc::new(GridData {
            cells,
            sections: (0..measures)
                .map(|index| song.section(MeasureIndex::new(index)))
                .collect(),
            repeats: (0..measures)
                .map(|index| song.repeat(MeasureIndex::new(index)).unwrap_or_default())
                .collect(),
            tempos: song.tempo_changes(),
        });
        self.grid = Some((revision, Arc::clone(&grid)));
        grid
    }

    /// The song's played measures and tempo for the current revision, computed once per
    /// revision; `None` if the song's timing cannot be read.
    pub fn timeline(&mut self) -> Option<Arc<Timeline>> {
        let revision = self.editor.revision();
        if let Some((cached, timeline)) = &self.timeline
            && *cached == revision
        {
            return timeline.clone();
        }
        let timeline = Timeline::new(&crate::playback::with_heard_tempo(self.editor.song()))
            .ok()
            .map(Arc::new);
        self.timeline = Some((revision, timeline.clone()));
        timeline
    }

    /// The layout drawn last, while the song has not changed since (what the page shows:
    /// Shift+Up and Shift+Down find the neighbouring line in it).
    pub fn shown_layout(&self) -> Option<Arc<Layout>> {
        let shown = self.layouts.shown.as_ref()?;
        if shown.revision != self.editor.revision() {
            return None;
        }
        shown.layout.as_ref().ok().cloned()
    }

    /// Whether the page drawn last is what laying out the song afresh gives (`None` with
    /// no page of the song as it is now).
    #[cfg(test)]
    pub(crate) fn shows_song(&self, fonts: &Fonts) -> Option<bool> {
        let layout = self.shown_layout()?;
        let shown = self.layouts.shown.as_ref()?;
        let tracks: Vec<TrackIndex> = shown.tracks.iter().copied().map(TrackIndex::new).collect();
        let primary = TrackIndex::new(shown.primary);
        let options = shown.options.clone();
        let options = options.with_timers(gscore_play::timers(self.song()));
        let fresh = gscore_layout::layout_tracks(self.song(), &tracks, primary, &options, fonts);
        Some(fresh.is_ok_and(|fresh| fresh == *layout))
    }

    /// Rules for the section from `section` up to the bar `end`, as `scope` has them but with
    /// the most bars per line that leave none of its bars crowded in the score as it is shown.
    pub fn fitting_rules(
        &self,
        scope: LineScope,
        section: MeasureIndex,
        end: usize,
        fonts: &Fonts,
    ) -> LineRules {
        let song = self.editor.song();
        let own = song.section_line_rules(scope, section).unwrap_or_default();
        // Always fits, but its lines may hold different numbers of bars.
        let auto = LineRules {
            bars: Some(LineBars::Auto),
            last: Some(LastLine::Auto),
            ..own
        };
        let Some(shown) = &self.layouts.shown else {
            return auto;
        };
        let Ok(layout) = &shown.layout else {
            return auto;
        };
        let bars = section.get()..end;
        let sections = song.arranged_sections(scope);
        let rule = sections.iter().rev().find(|own| own.first <= section);
        let rule = rule.and_then(|rule| rule.bars).unwrap_or(u8::MAX);
        let measures: Vec<_> = layout.places.measures.iter().collect();
        let held = measures
            .chunk_by(|a, b| a.system == b.system)
            .map(|line| {
                let own = line
                    .iter()
                    .filter(|place| bars.contains(&place.measure.get()));
                own.count()
            })
            .max()
            .unwrap_or(1);
        let most = u8::try_from(held).unwrap_or(u8::MAX).min(rule);
        let tracks: Vec<TrackIndex> = shown.tracks.iter().copied().map(TrackIndex::new).collect();
        let options = shown.options.clone().with_timers(gscore_play::timers(song));
        let mut tried = song.clone();
        let mut cache = LayoutCache::default();
        for number in (1..=most).rev() {
            let rules = LineRules {
                bars: Some(LineBars::Number(number)),
                ..own
            };
            if tried.set_section_line_rules(scope, section, rules).is_err() {
                break;
            }
            let primary = TrackIndex::new(shown.primary);
            let Ok(layout) = cache.layout_tracks(&tried, &tracks, primary, &options, fonts) else {
                break;
            };
            let crowded = |own: &gscore_layout::CrowdedBars| {
                own.measures.clone().any(|bar| bars.contains(&bar))
            };
            if !layout.crowded.iter().any(crowded) {
                return rules;
            }
        }
        auto
    }

    /// The layout of `tracks` (top to bottom; their places are `primary`'s) for the
    /// current revision. A panic inside layout is contained and shown as an error (the
    /// panic hook has already written a crash report).
    pub fn layout(
        &mut self,
        tracks: &[usize],
        primary: usize,
        options: &LayoutOptions,
        fonts: &Fonts,
    ) -> Result<Arc<Layout>, String> {
        let revision = self.editor.revision();
        let preview = self.preview().map(|(number, _)| number);
        let layouts = &mut self.layouts;
        if let Some(shown) = &layouts.shown
            && shown.revision == revision
            && shown.preview == preview
            && shown.primary == primary
            && shown.tracks == tracks
            && &shown.options == options
        {
            return shown.layout.clone();
        }
        let song = match &self.preview {
            Some(Preview {
                song: Some(song), ..
            }) if preview.is_some() => song,
            _ => self.editor.song(),
        };
        let timed = options.clone().with_timers(gscore_play::timers(song));
        let cache = &mut layouts.cache;
        let indices: Vec<TrackIndex> = tracks.iter().copied().map(TrackIndex::new).collect();
        let laid_out = catch_unwind(AssertUnwindSafe(|| {
            cache.layout_tracks(song, &indices, TrackIndex::new(primary), &timed, fonts)
        }));
        let layout = match laid_out {
            Ok(Ok(layout)) => Ok(Arc::new(layout)),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => {
                // The cache may be half updated: start it afresh.
                layouts.cache = LayoutCache::default();
                Err("drawing this track failed unexpectedly; a crash report was written".to_owned())
            }
        };
        layouts.shown = Some(Shown {
            tracks: tracks.to_vec(),
            primary,
            revision,
            preview,
            options: options.clone(),
            layout: layout.clone(),
        });
        layout
    }
}
