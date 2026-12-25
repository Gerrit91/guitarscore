//! The Changes panel's entries: one row for each changed bar, the song's info, each layout
//! summary, each changed track, each track's sound, the mixer buses and the master chain.
//! The chosen entry decides what the centre shows; the arrow keys step through them.

use gscore_model::diff::{BarPair, TrackDiff};
use gscore_model::{Song, TrackIndex};
use gscore_sound_state::diff::TrackSoundDiff;

use super::{BarStatus, DiffTab};

/// One row of the Changes panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ChangeEntry {
    /// An aligned bar column (a changed one, when it is listed).
    Bar(usize),
    /// The song's info fields (title, artist, tempo, ...).
    Song,
    /// A layout/media summary (index into `SongDiff::summaries`).
    Summary(usize),
    /// A track added, removed, renamed or with changed fields (index into
    /// `SongDiff::tracks`).
    Track(usize),
    /// A track's decoded sound (index into `SoundDiff::tracks`).
    Sound(usize),
    /// The mixer buses.
    Buses,
    /// The master chain.
    Master,
}

/// Whether the sound of `track` changed at all.
pub(super) fn sound_track_changed(track: &TrackSoundDiff) -> bool {
    track.added
        || track.removed
        || track.unreadable
        || !track.fields.is_empty()
        || !track.blocks.is_empty()
}

/// Whether `track` has a change of its own (beyond its bars).
fn track_changed(track: &TrackDiff) -> bool {
    match track {
        TrackDiff::Added { .. } | TrackDiff::Removed { .. } => true,
        TrackDiff::Matched {
            renamed,
            fields,
            sound_changes,
            ..
        } => renamed.is_some() || !fields.is_empty() || !sound_changes.is_empty(),
    }
}

/// Every entry of the Changes panel, in its order: bars, song, layout, tracks, sound.
pub(super) fn entries(diff: &DiffTab) -> Vec<ChangeEntry> {
    let mut list: Vec<ChangeEntry> = (0..diff.bar_count())
        .filter(|&column| {
            diff.pair(column)
                .is_some_and(|pair| BarStatus::of(pair).is_change())
        })
        .map(ChangeEntry::Bar)
        .collect();
    if !diff.song_diff.song.is_empty() {
        list.push(ChangeEntry::Song);
    }
    list.extend((0..diff.song_diff.summaries.len()).map(ChangeEntry::Summary));
    list.extend(
        diff.song_diff
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track_changed(track))
            .map(|(index, _)| ChangeEntry::Track(index)),
    );
    list.extend(
        diff.sound_diff
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| sound_track_changed(track))
            .map(|(index, _)| ChangeEntry::Sound(index)),
    );
    if !diff.sound_diff.buses.is_empty() {
        list.push(ChangeEntry::Buses);
    }
    if !diff.sound_diff.master.is_empty() {
        list.push(ChangeEntry::Master);
    }
    list
}

/// A track's name in `song`, or "Track N" when it has none.
pub(super) fn track_name(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track))
        .map(|view| view.name().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Track {}", track.saturating_add(1)))
}

/// The bar's label in the list: "5", "5 (was 4)", or "10 (old)" for a removed bar.
pub(super) fn bar_label(pair: BarPair) -> String {
    match pair {
        BarPair::Same { old, new } | BarPair::Changed { old, new } => {
            if old == new {
                format!("{}", new.saturating_add(1))
            } else {
                format!("{} (was {})", new.saturating_add(1), old.saturating_add(1))
            }
        }
        BarPair::Inserted { new } => format!("{}", new.saturating_add(1)),
        BarPair::Removed { old } => format!("{} (old)", old.saturating_add(1)),
    }
}

/// An entry's two columns: what kind of thing ("Bar", "Track", "Sound", ...) and which.
pub(super) fn columns(diff: &DiffTab, new_song: &Song, entry: ChangeEntry) -> (String, String) {
    let old_song = &diff.old_song;
    match entry {
        ChangeEntry::Bar(column) => (
            "Bar".to_owned(),
            diff.pair(column).map(bar_label).unwrap_or_default(),
        ),
        ChangeEntry::Song => {
            let fields: Vec<&str> = diff.song_diff.song.iter().map(|field| field.what).collect();
            ("Song".to_owned(), fields.join(", "))
        }
        ChangeEntry::Summary(index) => match diff.song_diff.summaries.get(index) {
            Some(summary) if summary.what == "media" => {
                let markers = summary.after.contains("sync marker");
                let text = if markers {
                    "sync markers"
                } else {
                    "recording, video"
                };
                ("Media".to_owned(), text.to_owned())
            }
            Some(summary) => ("Layout".to_owned(), summary.what.to_owned()),
            None => ("Layout".to_owned(), String::new()),
        },
        ChangeEntry::Track(index) => {
            let text = match diff.song_diff.tracks.get(index) {
                Some(TrackDiff::Added { new, .. }) => {
                    format!(
                        "{} {} (added)",
                        new.saturating_add(1),
                        track_name(new_song, *new)
                    )
                }
                Some(TrackDiff::Removed { old, .. }) => {
                    format!(
                        "{} {} (removed)",
                        old.saturating_add(1),
                        track_name(old_song, *old)
                    )
                }
                Some(TrackDiff::Matched { new, .. }) => {
                    format!("{} {}", new.saturating_add(1), track_name(new_song, *new))
                }
                None => String::new(),
            };
            ("Track".to_owned(), text)
        }
        ChangeEntry::Sound(index) => {
            let text = diff
                .sound_diff
                .tracks
                .get(index)
                .map_or_else(String::new, |track| {
                    let number = track
                        .new
                        .or(track.old)
                        .map_or(0, |track| track.saturating_add(1));
                    format!("Track {number}: {}", track.name)
                });
            ("Sound".to_owned(), text)
        }
        ChangeEntry::Buses => ("Sound".to_owned(), "Mixer buses".to_owned()),
        ChangeEntry::Master => ("Sound".to_owned(), "Master chain".to_owned()),
    }
}
