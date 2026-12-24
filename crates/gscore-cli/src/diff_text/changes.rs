//! Rendering the structured parts of a `SongDiff`: song-wide fields, bar headers, tracks,
//! bars, voices, beats, notes, sound, volume and pan changes and one-line summaries.

mod beats;

use gscore_model::{
    BarDiff, FieldChange, HeaderChange, Song, SoundPointChange, Summary, TrackDiff, TrackIndex,
};

use super::style::Paint;
use super::tab::push_tab;
use super::{bar_label, field_line};
use beats::push_bar_diff;

struct BarContext<'a> {
    old_track: usize,
    new_track: usize,
    bar: &'a BarDiff,
    width: usize,
}

/// Appends the song-wide section.
pub(crate) fn push_song_changes(out: &mut String, song: &[FieldChange], paint: &Paint) -> bool {
    if song.is_empty() {
        return false;
    }
    out.push_str("\nSong changes:\n");
    for change in song {
        out.push_str(&format!("  {}\n", field_line(change, paint)));
    }
    true
}

/// Appends the per-bar header section.
pub(crate) fn push_header_changes(
    out: &mut String,
    headers: &[HeaderChange],
    paint: &Paint,
) -> bool {
    let nonempty: Vec<&HeaderChange> = headers
        .iter()
        .filter(|header| !header.fields.is_empty())
        .collect();
    if nonempty.is_empty() {
        return false;
    }
    out.push_str("\nBar header changes:\n");
    for header in nonempty {
        let fields: Vec<String> = header
            .fields
            .iter()
            .map(|change| field_line(change, paint))
            .collect();
        out.push_str(&format!(
            "  {}: {}\n",
            bar_label(header.old, header.new),
            fields.join("; ")
        ));
    }
    true
}

/// Appends every track's section. Returns true when anything was written.
pub(crate) fn push_tracks(
    out: &mut String,
    old_song: &Song,
    new_song: &Song,
    tracks: &[TrackDiff],
    width: usize,
    paint: &Paint,
) -> bool {
    if tracks.is_empty() {
        return false;
    }
    let mut wrote = false;
    for track in tracks {
        wrote |= push_track(out, old_song, new_song, track, width, paint);
    }
    wrote
}

fn push_track(
    out: &mut String,
    old_song: &Song,
    new_song: &Song,
    track: &TrackDiff,
    width: usize,
    paint: &Paint,
) -> bool {
    match track {
        TrackDiff::Added {
            new,
            name,
            instrument,
        } => {
            out.push_str(&format!(
                "\n{}\n",
                paint.green(&format!(
                    "Track {} added: {}{}",
                    new.saturating_add(1),
                    name,
                    instrument_suffix(instrument)
                ))
            ));
            true
        }
        TrackDiff::Removed {
            old,
            name,
            instrument,
        } => {
            out.push_str(&format!(
                "\n{}\n",
                paint.red(&format!(
                    "Track {} removed: {}{}",
                    old.saturating_add(1),
                    name,
                    instrument_suffix(instrument)
                ))
            ));
            true
        }
        TrackDiff::Matched {
            old,
            new,
            renamed,
            fields,
            sound_changes,
            bars,
        } => push_matched_track(
            out,
            old_song,
            new_song,
            *old,
            *new,
            renamed.as_ref(),
            fields,
            sound_changes,
            bars,
            width,
            paint,
        ),
    }
}

fn instrument_suffix(instrument: &str) -> String {
    let instrument = instrument.trim();
    if instrument.is_empty() {
        String::new()
    } else {
        format!(" ({instrument})")
    }
}

#[allow(clippy::too_many_arguments)]
fn push_matched_track(
    out: &mut String,
    old_song: &Song,
    new_song: &Song,
    old: usize,
    new: usize,
    renamed: Option<&(String, String)>,
    fields: &[FieldChange],
    sound_changes: &[SoundPointChange],
    bars: &[BarDiff],
    width: usize,
    paint: &Paint,
) -> bool {
    if renamed.is_none() && fields.is_empty() && sound_changes.is_empty() && bars.is_empty() {
        return false;
    }
    out.push('\n');
    let song_name = new_song
        .track(TrackIndex::new(new))
        .map(|track| track.name().to_owned())
        .unwrap_or_default();
    let heading = match renamed {
        Some((before, after)) => format!("Track {}: {after} (was {before})", new.saturating_add(1)),
        None if old == new => format!("Track {}: {song_name}", new.saturating_add(1)),
        None => format!(
            "Track {} (was {}): {song_name}",
            new.saturating_add(1),
            old.saturating_add(1)
        ),
    };
    out.push_str(&format!("{heading}\n"));
    for change in fields {
        out.push_str(&format!("  {}\n", field_line(change, paint)));
    }
    for change in sound_changes {
        out.push_str(&format!("  {}\n", sound_point_line(change, paint)));
    }
    for bar in bars {
        push_bar_diff(
            out,
            old_song,
            new_song,
            BarContext {
                old_track: old,
                new_track: new,
                bar,
                width,
            },
            paint,
        );
    }
    true
}

fn sound_point_line(change: &SoundPointChange, paint: &Paint) -> String {
    let bar = match (change.new_bar, change.old_bar) {
        (Some(new), _) => format!("bar {}", new.saturating_add(1)),
        (None, Some(old)) => format!("bar {}", old.saturating_add(1)),
        (None, None) => "bar".to_owned(),
    };
    let position = if change.position.is_finite() && change.position > 0.0 {
        format!(" at {:.0}%", change.position * 100.0)
    } else {
        String::new()
    };
    let (what, verb) = match change.what {
        "sound" => (String::new(), "switches"),
        what => (format!("{what} "), "changes"),
    };
    match (&change.before, &change.after) {
        (None, Some(after)) => paint.green(&format!("{bar}{position}: {what}{verb} to {after}")),
        (Some(before), None) => paint.red(&format!(
            "{bar}{position}: {what}no longer {verb} to {before}"
        )),
        (Some(before), Some(after)) => format!(
            "{bar}{position}: {what}{verb} to {} (was {})",
            paint.green(after),
            paint.red(before)
        ),
        (None, None) => format!("{bar}{position}: {} change", change.what),
    }
}

/// Appends only the changed/inserted/removed bars' old and new ASCII tablature, with the
/// track and bar labels: `--tab-only` for larger changes.
pub(crate) fn push_tab_only(
    out: &mut String,
    old_song: &Song,
    new_song: &Song,
    tracks: &[TrackDiff],
    width: usize,
    paint: &Paint,
) -> bool {
    let mut wrote = false;
    for track in tracks {
        let TrackDiff::Matched {
            old,
            new,
            renamed,
            bars,
            ..
        } = track
        else {
            continue;
        };
        if bars.is_empty() {
            continue;
        }
        out.push('\n');
        let song_name = new_song
            .track(TrackIndex::new(*new))
            .map(|track| track.name().to_owned())
            .unwrap_or_default();
        let heading = match renamed {
            Some((before, after)) => {
                format!("Track {}: {after} (was {before})", new.saturating_add(1))
            }
            None if old == new => format!("Track {}: {song_name}", new.saturating_add(1)),
            None => format!(
                "Track {} (was {}): {song_name}",
                new.saturating_add(1),
                old.saturating_add(1)
            ),
        };
        out.push_str(&format!("{heading}\n"));
        for bar in bars {
            out.push_str(&format!("  {}\n", bar_label(bar.old, bar.new)));
            let old_side = bar.old.map(|bar| (old_song, *old, bar));
            let new_side = bar.new.map(|bar| (new_song, *new, bar));
            push_tab(out, old_side, new_side, width, "    ", paint);
        }
        wrote = true;
    }
    wrote
}

/// Appends the one-line layout, score view, media and metadata summaries.
pub(crate) fn push_summaries(out: &mut String, summaries: &[Summary], _paint: &Paint) -> bool {
    if summaries.is_empty() {
        return false;
    }
    out.push_str("\nOther changes:\n");
    for summary in summaries {
        out.push_str(&format!("  {}\n", summary.line()));
    }
    true
}
