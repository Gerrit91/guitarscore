//! The changes a three-way merge took by itself: what mine or theirs changed from the
//! original where the other side left it alone (or both made the same change). The merge
//! view lists them after the conflicts, so a person sees everything that came in, not only
//! what had to be decided.

use gscore_model::diff::{BarPair, FieldChange, SongDiff, Summary, TrackDiff};
use gscore_model::{BarOrigin, ConflictKind, MergeConflict, Song, TrackIndex, TrackOrigin};
use gscore_sound_state::{SoundDiff, chain_place};

use crate::app::diff::detail::drawn_as_kit;

/// Which side a change came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Mine,
    Theirs,
    Both,
}

impl Source {
    pub(super) fn label(self) -> &'static str {
        match self {
            Source::Mine => "Mine",
            Source::Theirs => "Theirs",
            Source::Both => "Both",
        }
    }
}

/// One change merged by itself: where it is (in the merged song) and what it is, as a
/// conflict would say it, and the side it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AutoChange {
    /// The table's kind word ("Notes", "Rhythm", "Bar", "Bars", "Track", "Song").
    pub(super) kind: &'static str,
    /// Where it is; `detail` says what changed.
    pub(super) place: MergeConflict,
    pub(super) from: Source,
}

/// The merge's bars and tracks, mapped from each side.
pub(super) struct Origins<'a> {
    pub(super) bars: &'a [BarOrigin],
    pub(super) tracks: &'a [TrackOrigin],
}

impl Origins<'_> {
    fn bar(&self, mine: bool, bar: usize) -> Option<usize> {
        self.bars
            .iter()
            .position(|origin| (if mine { origin.mine } else { origin.theirs }) == Some(bar))
    }

    fn track(&self, mine: bool, track: usize) -> Option<usize> {
        self.tracks
            .iter()
            .position(|origin| (if mine { origin.mine } else { origin.theirs }) == Some(track))
    }
}

/// Every change of `diffs` (original to mine, original to theirs) the merge took without a
/// conflict, in the order of the song: song fields, tracks, then bar by bar.
pub(super) fn collect(
    diffs: &(SongDiff, SongDiff),
    sounds: &(SoundDiff, SoundDiff),
    origins: &Origins<'_>,
    conflicts: &[MergeConflict],
    song: &Song,
) -> Vec<AutoChange> {
    let mut changes: Vec<AutoChange> = Vec::new();
    for (mine, diff, sound) in [(true, &diffs.0, &sounds.0), (false, &diffs.1, &sounds.1)] {
        let from = if mine { Source::Mine } else { Source::Theirs };
        let mut side = side_changes(mine, diff, origins, song);
        side.extend(sound_changes(mine, sound, origins));
        for change in side {
            if covered(&change, conflicts) {
                continue;
            }
            let mut change = AutoChange { from, ..change };
            // The same change on both sides is one row.
            if let Some(same) = changes
                .iter_mut()
                .find(|other| other.kind == change.kind && other.place == change.place)
            {
                same.from = Source::Both;
                continue;
            }
            change.from = from;
            changes.push(change);
        }
    }
    changes.sort_by_key(|change| order(&change.place));
    changes
}

/// Song fields first, then whole tracks, then bars in order (a bar's whole-bar rows before
/// its tracks).
fn order(place: &MergeConflict) -> (u8, usize, usize) {
    match (place.bar, place.track) {
        (None, None) if place.kind == ConflictKind::SongField => (0, 0, 0),
        (None, None) => (1, 0, 0),
        (None, Some(track)) => (2, track, 0),
        (Some(bar), None) => (3, bar, 0),
        (Some(bar), Some(track)) => (3, bar, track.saturating_add(1)),
    }
}

/// Whether a conflict is about the same thing (then the change is the conflict's).
fn covered(change: &AutoChange, conflicts: &[MergeConflict]) -> bool {
    let place = &change.place;
    if place.kind == ConflictKind::SoundTrack {
        // A chain place by its conflict; the rest of a track's sound by any of its sound
        // conflicts but the chain places'.
        return conflicts.iter().any(|conflict| {
            conflict.kind == ConflictKind::SoundTrack
                && conflict.track == place.track
                && match chain_place(place) {
                    Some(at) => chain_place(conflict) == Some(at),
                    None => chain_place(conflict).is_none(),
                }
        });
    }
    if place.kind == ConflictKind::Master {
        return conflicts.iter().any(|conflict| {
            conflict.kind == place.kind && chain_place(conflict) == chain_place(place)
        });
    }
    if place.kind == ConflictKind::Buses {
        return conflicts
            .iter()
            .any(|conflict| conflict.kind == place.kind && conflict.location == place.location);
    }
    // A bar header change merged by itself is only covered by a conflict about a bar
    // header, not by a beat conflict in the same bar.
    if place.kind == ConflictKind::BarHeader && place.bar.is_some() && place.track.is_none() {
        return conflicts.iter().any(|conflict| {
            conflict.kind == ConflictKind::BarHeader
                && (conflict.bar, conflict.track) == (place.bar, None)
        });
    }
    if place.bar.is_none()
        && place.track.is_none()
        && matches!(
            place.location.as_str(),
            "layout" | "score views" | "media" | "file metadata"
        )
    {
        return conflicts.iter().any(|conflict| {
            summary_conflict(&place.location, conflict)
                || (conflict.bar.is_none()
                    && conflict.track.is_none()
                    && conflict.kind == place.kind
                    && conflict.location == place.location)
        });
    }
    conflicts
        .iter()
        .any(|conflict| match (place.bar, place.track) {
            (Some(bar), track) => {
                conflict.bar == Some(bar)
                    && (track.is_none() || conflict.track.is_none_or(|row| Some(row) == track))
            }
            (None, Some(track)) => conflict.bar.is_none() && conflict.track == Some(track),
            (None, None) => {
                conflict.bar.is_none() && conflict.track.is_none() && {
                    conflict.kind == place.kind && conflict.location == place.location
                }
            }
        })
        // The master's changes are one row, and their conflicts lie in the bars.
        || (place.location.starts_with("master ")
            && conflicts.iter().any(|conflict| {
                conflict.track.is_none()
                    && conflict.location.ends_with(&format!(": {}", place.location))
            }))
}

/// Whether `conflict` decides part of a diff summary category ("layout", "score views",
/// "media", "file metadata"), so the category is not listed as merged by itself.
fn summary_conflict(category: &str, conflict: &MergeConflict) -> bool {
    let location = conflict.location.as_str();
    match category {
        "layout" => {
            matches!(
                location,
                "page setup"
                    | "systems layout"
                    | "default systems layout"
                    | "stylesheet"
                    | "layout configuration"
            ) || location.ends_with(": line break")
                || location.ends_with(": line layout")
                || location.ends_with(": bars per line")
        }
        "score views" => matches!(
            location,
            "score views metadata" | "Score views" | "GuitarScore sound settings"
        ),
        "media" => matches!(
            location,
            "sync points"
                | "backing track audio"
                | "backing track audio path"
                | "audio tracks"
                | "backing track"
                | "backing track enabled"
                | "backing track padding"
                | "Linked media"
                | "Tempo changes on or off"
                | "GuitarScore sound settings"
        ),
        "file metadata" => matches!(
            location,
            "date"
                | "transcriber"
                | "comments"
                | "tempo name"
                | "page header"
                | "page footer"
                | "first page header"
                | "first page footer"
                | "words and music"
                | "hide tempo"
                | "anacrusis"
        ),
        _ => false,
    }
}

/// The changed parts of a summary as "name: old -> new" bullets (a summary joins its parts
/// with "; ", as the diff view's table splits them).
fn summary_detail(summary: &Summary) -> String {
    let parts = |text: &str| -> Vec<(String, String)> {
        text.split("; ")
            .filter(|part| !part.is_empty())
            .map(|part| match part.split_once(": ") {
                Some((name, value)) => (name.to_owned(), value.to_owned()),
                None => (
                    part.split_whitespace().next().unwrap_or(part).to_owned(),
                    part.to_owned(),
                ),
            })
            .collect()
    };
    let before = parts(&summary.before);
    let after = parts(&summary.after);
    let mut names: Vec<String> = before.iter().map(|(name, _)| name.clone()).collect();
    for (name, _) in &after {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    let value = |list: &[(String, String)], name: &str| {
        list.iter()
            .find(|(other, _)| other == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let changed: Vec<String> = names
        .iter()
        .filter_map(|name| {
            let old = value(&before, name);
            let new = value(&after, name);
            if old == new {
                return None;
            }
            Some(match (old.is_empty(), new.is_empty()) {
                (true, _) => format!("{name}: {new}"),
                (_, true) => format!("{name}: {old} -> nothing"),
                (false, false) => format!("{name}: {old} -> {new}"),
            })
        })
        .collect();
    if changed.is_empty() {
        summary.line()
    } else {
        changed.join("; ")
    }
}

fn track_name(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track))
        .map(|view| view.name().to_owned())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| format!("Track {}", track.saturating_add(1)))
}

fn fields_detail(fields: &[FieldChange]) -> String {
    fields
        .iter()
        .map(|field| format!("{}: {} -> {}", field.what, field.before, field.after))
        .collect::<Vec<_>>()
        .join("; ")
}

fn fields_names(fields: &[FieldChange]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for field in fields {
        if !names.contains(&field.what) {
            names.push(field.what);
        }
    }
    names.join(", ")
}

fn change(
    kind: &'static str,
    conflict_kind: ConflictKind,
    location: String,
    detail: String,
    (bar, track): (Option<usize>, Option<usize>),
) -> AutoChange {
    AutoChange {
        kind,
        place: MergeConflict {
            kind: conflict_kind,
            location,
            detail,
            bar,
            track,
            voice: None,
            beat: None,
            sides: None,
            values: None,
        },
        from: Source::Mine,
    }
}

/// One side's changes from the original, placed in the merged song.
fn side_changes(
    mine: bool,
    diff: &SongDiff,
    origins: &Origins<'_>,
    song: &Song,
) -> Vec<AutoChange> {
    let mut changes = Vec::new();
    for field in &diff.song {
        changes.push(change(
            "Song",
            ConflictKind::SongField,
            field.what.to_owned(),
            fields_detail(std::slice::from_ref(field)),
            (None, None),
        ));
    }
    for summary in &diff.summaries {
        changes.push(change(
            "Layout",
            ConflictKind::SongField,
            summary.what.to_owned(),
            summary_detail(summary),
            (None, None),
        ));
    }
    for pair in diff.bars.iter() {
        match *pair {
            BarPair::Inserted { new } => {
                if let Some(bar) = origins.bar(mine, new) {
                    changes.push(change(
                        "Bars",
                        ConflictKind::BarStructure,
                        "bar added".to_owned(),
                        String::new(),
                        (Some(bar), None),
                    ));
                }
            }
            BarPair::Removed { old } => changes.push(change(
                "Bars",
                ConflictKind::BarStructure,
                format!("bar {} of the original removed", old.saturating_add(1)),
                String::new(),
                (None, None),
            )),
            BarPair::Same { .. } | BarPair::Changed { .. } => {}
        }
    }
    for header in &diff.headers {
        let Some(bar) = header.new.and_then(|new| origins.bar(mine, new)) else {
            continue;
        };
        if header.old.is_none() || header.fields.is_empty() {
            continue;
        }
        changes.push(change(
            "Bar",
            ConflictKind::BarHeader,
            format!(
                "bar {}: {}",
                bar.saturating_add(1),
                fields_names(&header.fields)
            ),
            fields_detail(&header.fields),
            (Some(bar), None),
        ));
    }
    for track_diff in &diff.tracks {
        match track_diff {
            TrackDiff::Added { new, name, .. } => {
                if let Some(track) = origins.track(mine, *new) {
                    changes.push(change(
                        "Track",
                        ConflictKind::TrackStructure,
                        format!("track added: {name}"),
                        String::new(),
                        (None, Some(track)),
                    ));
                }
            }
            TrackDiff::Removed { name, .. } => changes.push(change(
                "Track",
                ConflictKind::TrackStructure,
                format!("track removed: {name}"),
                String::new(),
                (None, None),
            )),
            TrackDiff::Matched {
                new,
                renamed,
                fields,
                sound_changes,
                bars,
                ..
            } => {
                let Some(track) = origins.track(mine, *new) else {
                    continue;
                };
                let name = track_name(song, track);
                let mut what: Vec<String> = Vec::new();
                if let Some((before, after)) = renamed {
                    what.push(format!("renamed {before} -> {after}"));
                }
                if !fields.is_empty() {
                    what.push(fields_names(fields));
                }
                for kind in ["sound", "volume", "pan", "sustain pedal"] {
                    if sound_changes.iter().any(|change| change.what == kind) {
                        what.push(format!("{kind} changes"));
                    }
                }
                if !what.is_empty() {
                    changes.push(change(
                        "Track",
                        ConflictKind::TrackField,
                        format!("{name}: {}", what.join(", ")),
                        fields_detail(fields),
                        (None, Some(track)),
                    ));
                }
                for bar_diff in bars {
                    // Added and removed bars are rows of their own.
                    let (Some(_), Some(new_bar)) = (bar_diff.old, bar_diff.new) else {
                        continue;
                    };
                    let Some(bar) = origins.bar(mine, new_bar) else {
                        continue;
                    };
                    let rhythm = bar_diff.rhythm_changed;
                    changes.push(change(
                        if rhythm { "Rhythm" } else { "Notes" },
                        if rhythm {
                            ConflictKind::BarRhythm
                        } else {
                            ConflictKind::Beat
                        },
                        format!("bar {}, {name}", bar.saturating_add(1)),
                        String::new(),
                        (Some(bar), Some(track)),
                    ));
                }
            }
        }
    }
    changes
}

/// One side's changes of the sound settings, placed in the merged song: per track its
/// settings (strings, tone, engine, ...) as one row and each chain place as one, then the
/// mixer buses and the master chain.
fn sound_changes(mine: bool, diff: &SoundDiff, origins: &Origins<'_>) -> Vec<AutoChange> {
    let mut changes = Vec::new();
    for track_diff in &diff.tracks {
        let (Some(_), Some(new)) = (track_diff.old, track_diff.new) else {
            continue;
        };
        let Some(track) = origins.track(mine, new) else {
            continue;
        };
        let number = track.saturating_add(1);
        if !track_diff.fields.is_empty() {
            // A kit's room and parts are drawn (see `sound_view::kit_change`), not told.
            let (kit, told): (Vec<FieldChange>, Vec<FieldChange>) = track_diff
                .fields
                .iter()
                .cloned()
                .partition(|field| drawn_as_kit(field.what));
            let mut names = fields_names(&told);
            if !kit.is_empty() {
                if !names.is_empty() {
                    names.push_str(", ");
                }
                names.push_str("drum mix");
            }
            changes.push(change(
                "Sound",
                ConflictKind::SoundTrack,
                format!("Track {number}: {names}"),
                fields_detail(&told),
                (None, Some(track)),
            ));
        }
        for block in &track_diff.blocks {
            let Some(slot) = block.slot else {
                continue;
            };
            changes.push(change(
                "Sound",
                ConflictKind::SoundTrack,
                format!("Track {number}: chain place {slot} ({})", block.label),
                fields_detail(&block.changes),
                (None, Some(track)),
            ));
        }
    }
    // Drawn with their values (see `sound_view::bus_change`), not told.
    for bus in &diff.buses {
        changes.push(change(
            "Buses",
            ConflictKind::Buses,
            bus.bus.label().to_owned(),
            String::new(),
            (None, None),
        ));
    }
    for block in &diff.master {
        let place = block.slot.map_or_else(
            || "Master output level".to_owned(),
            |slot| format!("Master chain place {slot} ({})", block.label),
        );
        changes.push(change(
            "Master",
            ConflictKind::Master,
            place,
            fields_detail(&block.changes),
            (None, None),
        ));
    }
    changes
}
