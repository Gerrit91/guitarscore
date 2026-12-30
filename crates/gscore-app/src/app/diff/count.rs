//! The GitHub-style "+N −M" counts of a diff: every line that explains a change counts,
//! an added line +1, a removed line −1 and a changed line −1 and +1 (as GitHub counts a
//! modified line). In an inserted bar every line is an addition, in a removed bar a
//! removal. Every changed beat and note
//! counts, also where the Changes panel tells several in one line.

use egui::{Color32, RichText};
use gscore_model::diff::{BarPair, TrackDiff};
use gscore_sound_state::diff::{BlockChange, BlockChangeKind, TrackSoundDiff};

use super::bar::{LineKind, change_kinds};
use super::entries::{ChangeEntry, entries};
use super::{BarStatus, DiffTab, pair_measures};

/// Green of an addition count.
pub(in crate::app) const PLUS: Color32 = Color32::from_rgb(0x3F, 0xB9, 0x50);
/// Red of a removal count.
pub(in crate::app) const MINUS: Color32 = Color32::from_rgb(0xF8, 0x51, 0x49);

/// How many lines were added and removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct LineCount {
    /// Lines added (changed lines included).
    pub(super) added: usize,
    /// Lines removed (changed lines included).
    pub(super) removed: usize,
}

impl LineCount {
    /// Counts one line of `kind`.
    pub(super) fn add(&mut self, kind: LineKind) {
        match kind {
            LineKind::Added => self.added = self.added.saturating_add(1),
            LineKind::Removed => self.removed = self.removed.saturating_add(1),
            LineKind::Changed => {
                self.added = self.added.saturating_add(1);
                self.removed = self.removed.saturating_add(1);
            }
        }
    }

    /// Counts `count` lines of `kind`.
    fn add_n(&mut self, kind: LineKind, count: usize) {
        for _ in 0..count {
            self.add(kind);
        }
    }

    fn merge(&mut self, other: LineCount) {
        self.added = self.added.saturating_add(other.added);
        self.removed = self.removed.saturating_add(other.removed);
    }

    /// Whether nothing was counted.
    pub(super) fn is_empty(self) -> bool {
        self.added == 0 && self.removed == 0
    }

    /// Draws "+N −M" (only the parts that are not zero) in green and red.
    pub(super) fn show(self, ui: &mut egui::Ui, strong: bool) {
        let text = |text: String, color: Color32| {
            let text = RichText::new(text).color(color).monospace();
            if strong { text.strong() } else { text }
        };
        if self.added > 0 {
            ui.label(text(format!("+{}", self.added), PLUS));
        }
        if self.removed > 0 {
            ui.label(text(format!("\u{2212}{}", self.removed), MINUS));
        }
    }

    /// [`Self::show`] in a row laid out right to left (the header's right side): the
    /// same "+N −M" on screen.
    pub(super) fn show_right_to_left(self, ui: &mut egui::Ui, strong: bool) {
        let text = |text: String, color: Color32| {
            let text = RichText::new(text).color(color).monospace();
            if strong { text.strong() } else { text }
        };
        if self.removed > 0 {
            ui.label(text(format!("\u{2212}{}", self.removed), MINUS));
        }
        if self.added > 0 {
            ui.label(text(format!("+{}", self.added), PLUS));
        }
    }

    /// "+N −M" as plain text, for accessible labels and tests.
    pub(super) fn text(self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!("+{}", self.added));
        }
        if self.removed > 0 {
            parts.push(format!("\u{2212}{}", self.removed));
        }
        parts.join(" ")
    }
}

/// The kind a line of a bar counts as: every line of an inserted bar is an addition, of a
/// removed bar a removal.
fn in_bar(status: BarStatus, kind: LineKind) -> LineKind {
    match status {
        BarStatus::Inserted => LineKind::Added,
        BarStatus::Removed => LineKind::Removed,
        BarStatus::Same | BarStatus::Changed => kind,
    }
}

/// The lines of aligned bar `column`: its header changes and every track's beat and note
/// changes, or the one "Inserted bar" / "Removed bar" line when there are none.
pub(super) fn bar(diff: &DiffTab, column: usize) -> LineCount {
    let mut count = LineCount::default();
    let Some(pair) = diff.pair(column) else {
        return count;
    };
    // A whole bar added or removed is one line, not one per note.
    match pair {
        BarPair::Inserted { .. } => {
            count.add(LineKind::Added);
            return count;
        }
        BarPair::Removed { .. } => {
            count.add(LineKind::Removed);
            return count;
        }
        BarPair::Same { .. } | BarPair::Changed { .. } => {}
    }
    let status = BarStatus::of(pair);
    let (old, new) = pair_measures(pair);
    for header in &diff.song_diff.headers {
        if header.old == old && header.new == new {
            count.add_n(in_bar(status, LineKind::Changed), header.fields.len());
        }
    }
    for (index, track) in diff.song_diff.tracks.iter().enumerate() {
        if !matches!(track, TrackDiff::Matched { .. }) {
            continue;
        }
        if let Some(bar) = diff.track_bar_diff(index, old, new) {
            for kind in change_kinds(bar) {
                count.add(in_bar(status, kind));
            }
        }
    }
    if count.is_empty() {
        match pair {
            BarPair::Inserted { .. } => count.add(LineKind::Added),
            BarPair::Removed { .. } => count.add(LineKind::Removed),
            BarPair::Same { .. } | BarPair::Changed { .. } => {}
        }
    }
    count
}

/// The lines of one block change: its headline and its knob lines.
fn block(change: &BlockChange) -> LineCount {
    let kind = match change.kind {
        BlockChangeKind::Added => LineKind::Added,
        BlockChangeKind::Removed => LineKind::Removed,
        BlockChangeKind::Replaced | BlockChangeKind::Changed => LineKind::Changed,
    };
    let mut count = LineCount::default();
    count.add_n(kind, change.changes.len().saturating_add(1));
    count
}

/// The lines of one track's decoded sound.
fn sound_track(track: &TrackSoundDiff) -> LineCount {
    let mut count = LineCount::default();
    if track.added {
        count.add(LineKind::Added);
    }
    if track.removed {
        count.add(LineKind::Removed);
    }
    if track.unreadable {
        count.add(LineKind::Changed);
    }
    if track.tone_name.is_some() {
        count.add(if track.removed {
            LineKind::Removed
        } else {
            LineKind::Added
        });
    }
    count.add_n(LineKind::Changed, track.fields.len());
    for change in &track.blocks {
        count.merge(block(change));
    }
    count
}

/// The lines of one track's own changes: added, removed, renamed, fields, sound, volume and pan changes.
fn track(track: &TrackDiff) -> LineCount {
    let mut count = LineCount::default();
    match track {
        TrackDiff::Added { .. } => count.add(LineKind::Added),
        TrackDiff::Removed { .. } => count.add(LineKind::Removed),
        TrackDiff::Matched {
            renamed,
            fields,
            sound_changes,
            ..
        } => {
            if renamed.is_some() {
                count.add(LineKind::Changed);
            }
            count.add_n(LineKind::Changed, fields.len());
            for change in sound_changes {
                count.add(match (&change.before, &change.after) {
                    (None, Some(_)) => LineKind::Added,
                    (Some(_), None) => LineKind::Removed,
                    _ => LineKind::Changed,
                });
            }
        }
    }
    count
}

/// The lines of one entry of the Changes panel.
pub(super) fn entry(diff: &DiffTab, entry: ChangeEntry) -> LineCount {
    let mut count = LineCount::default();
    match entry {
        ChangeEntry::Bar(column) => return bar(diff, column),
        ChangeEntry::Song => count.add_n(LineKind::Changed, diff.song_diff.song.len()),
        ChangeEntry::Summary(_) => count.add(LineKind::Changed),
        ChangeEntry::Track(index) => {
            if let Some(changed) = diff.song_diff.tracks.get(index) {
                return track(changed);
            }
        }
        ChangeEntry::Sound(index) => {
            if let Some(changed) = diff.sound_diff.tracks.get(index) {
                return sound_track(changed);
            }
        }
        ChangeEntry::Buses => {
            for bus in &diff.sound_diff.buses {
                count.add_n(LineKind::Changed, bus.fields.len());
            }
        }
        ChangeEntry::Master => {
            for change in &diff.sound_diff.master {
                count.merge(block(change));
            }
        }
    }
    count
}

/// Every line of the diff: the sum of the Changes panel's entries.
pub(super) fn total(diff: &DiffTab) -> LineCount {
    let mut count = LineCount::default();
    for listed in entries(diff) {
        count.merge(entry(diff, listed));
    }
    count
}
