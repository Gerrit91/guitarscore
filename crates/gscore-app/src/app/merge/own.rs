//! Own versions of conflicting bars: instead of mine or theirs, the person edits the bar of
//! the merged result themselves. The merge tab then holds the bar (one track) in the normal
//! editor, the merged result parked; Save keeps the edited bar as that conflict's own
//! version, Discard drops the edit. An own version is written into every new merge result
//! of its bar and track until mine or theirs is taken there again.

use std::path::PathBuf;

use gscore_model::{MeasureIndex, MergeConflict, Song, SongTextField, TrackIndex};

use super::MergeTab;
use crate::document::Document;
use gscore_session::FileFormat;

/// Where an own version belongs, by the bar and track it has on mine and theirs (stable
/// while other choices add or remove bars and tracks of the merged song).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct OwnKey {
    bar: (Option<usize>, Option<usize>),
    track: (Option<usize>, Option<usize>),
}

/// The person's own version of one bar of one track.
#[derive(Debug, Clone)]
pub(super) struct OwnBar {
    key: OwnKey,
    /// A one-track, one-bar song holding the bar's music.
    music: Song,
}

/// A bar being edited: the merged result parked while the tab's document is the bar.
#[derive(Debug)]
pub(super) struct Editing {
    result: Document,
    key: OwnKey,
    /// The merged bar and track being edited (for the banner and the previews).
    pub(super) bar: usize,
    pub(super) track: usize,
}

impl Editing {
    /// The merged result while the bar is being edited.
    pub(super) fn result(&self) -> &Document {
        &self.result
    }
}

impl MergeTab {
    /// The key of merged bar `bar`, track `track`, if both exist.
    fn own_key(&self, bar: usize, track: usize) -> Option<OwnKey> {
        let bar = self.bar_origins.get(bar)?;
        let track = self.track_origins.get(track)?;
        Some(OwnKey {
            bar: (bar.mine, bar.theirs),
            track: (track.mine, track.theirs),
        })
    }

    /// The merged bar and track of `key`, if they are in the merged song.
    fn own_place(&self, key: OwnKey) -> Option<(usize, usize)> {
        let bar = self
            .bar_origins
            .iter()
            .position(|origin| (origin.mine, origin.theirs) == key.bar)?;
        let track = self
            .track_origins
            .iter()
            .position(|origin| (origin.mine, origin.theirs) == key.track)?;
        Some((bar, track))
    }

    /// Whether `conflict` is decided by an own version of its bar and track.
    pub(super) fn own_covers(&self, conflict: &MergeConflict) -> bool {
        if !Self::can_edit(conflict) {
            return false;
        }
        let (Some(bar), Some(track)) = (conflict.bar, conflict.track) else {
            return false;
        };
        self.own_key(bar, track)
            .is_some_and(|key| self.own.iter().any(|own| own.key == key))
    }

    /// Whether `conflict` can be edited: it lies in one bar of one track, and is about the
    /// bar's music (a track's lyrics name a bar only to preview them).
    pub(super) fn can_edit(conflict: &MergeConflict) -> bool {
        conflict.bar.is_some()
            && conflict.track.is_some()
            && conflict.kind != gscore_model::ConflictKind::TrackField
    }

    /// Drops the own version of merged bar `bar`, track `track` (mine or theirs was
    /// taken there).
    pub(super) fn drop_own(&mut self, bar: usize, track: usize) {
        if let Some(key) = self.own_key(bar, track) {
            self.own.retain(|own| own.key != key);
        }
    }

    /// Writes every own version into `song`, the merge result whose origins the tab
    /// holds; returns why one could not be written, if one could not.
    pub(super) fn write_own(&self, song: &mut Song) -> Option<String> {
        let mut failed = None;
        for own in &self.own {
            let Some((bar, track)) = self.own_place(own.key) else {
                continue;
            };
            let at = (TrackIndex::new(track), MeasureIndex::new(bar));
            let from = (TrackIndex::new(0), MeasureIndex::new(0));
            if let Err(error) = song.take_bar_music(at, &own.music, from) {
                failed = Some(format!(
                    "Your own version of bar {} could not be kept: {error}",
                    bar.saturating_add(1)
                ));
            }
        }
        failed
    }

    /// Whether a bar is being edited.
    pub(in crate::app) fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Starts editing the chosen conflict's bar and track: `document` (the merged result)
    /// is parked and becomes that bar, editable.
    pub(super) fn begin_edit(&mut self, document: &mut Document) -> Option<String> {
        if self.editing.is_some() {
            return None;
        }
        let conflict = self.conflicts.get(self.chosen)?;
        if !Self::can_edit(conflict) {
            return Some("Only a conflict in one bar of one track can be edited".to_owned());
        }
        let (Some(bar), Some(track)) = (conflict.bar, conflict.track) else {
            return Some("Only a conflict in one bar of one track can be edited".to_owned());
        };
        let key = self.own_key(bar, track)?;
        let excerpt = match bar_of_track(document.song(), bar, track) {
            Ok(excerpt) => excerpt,
            Err(error) => return Some(format!("The bar could not be opened: {error}")),
        };
        let name = format!("Bar {}.gp", bar.saturating_add(1));
        let edit = Document::merge_edit(PathBuf::from(name), excerpt, FileFormat::Gp);
        let result = std::mem::replace(document, edit);
        self.editing = Some(Editing {
            result,
            key,
            bar,
            track,
        });
        self.preview = None;
        None
    }

    /// Ends editing: `document` becomes the merged result again. With `save`, a changed
    /// bar becomes that conflict's own version and the result is merged again.
    pub(super) fn finish_edit(&mut self, document: &mut Document, save: bool) -> Option<String> {
        let editing = self.editing.take()?;
        let edit = std::mem::replace(document, editing.result);
        let changed = edit.is_dirty();
        let music = edit.song().clone();
        edit.close(false);
        self.preview = None;
        if !(save && changed) {
            return None;
        }
        self.checkpoint();
        self.own.retain(|own| own.key != editing.key);
        self.own.push(OwnBar {
            key: editing.key,
            music,
        });
        self.remerge(document)
    }
}

/// Bar `bar` of track `track` of `song` as a song of its own: that one track and bar, at
/// the tempo there.
fn bar_of_track(song: &Song, bar: usize, track: usize) -> Result<Song, String> {
    let mut excerpt = crate::app::bar_preview::bars_copy(song, bar, bar)?;
    for index in (0..excerpt.track_count()).rev() {
        if index != track {
            let _ = excerpt
                .delete_track(TrackIndex::new(index))
                .map_err(|error| error.to_string())?;
        }
    }
    // Only the bar's music goes back: the title block would only take room.
    for field in [
        SongTextField::Title,
        SongTextField::Subtitle,
        SongTextField::Artist,
        SongTextField::Album,
        SongTextField::Copyright,
    ] {
        let _ = excerpt.set_text(field, "");
    }
    Ok(excerpt)
}
