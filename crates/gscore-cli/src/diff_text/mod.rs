//! Text rendering of a song diff (`gscore-cli diff`) and stable song text (`diff-text`).
//!
//! The renderer only reads the `SongDiff` and `SoundDiff` contract types plus the two
//! songs (for ASCII tablature and time signatures); the model diff and sound diff stay
//! free of text. Colours are optional ANSI red (removed) and green (added).

pub(crate) mod beat;
mod changes;
#[cfg(test)]
mod golden_tests;
pub(crate) mod sound;
mod style;
mod tab;
mod textconv;

use gscore_model::{BarPair, Song, SongDiff, TrackDiff};
use gscore_sound_state::SoundDiff;

pub(crate) use style::{ColorChoice, Paint};
pub(crate) use textconv::render_song_text;

/// Everything the renderer needs besides the diff itself.
#[derive(Debug, Clone)]
pub(crate) struct RenderOptions {
    /// Header label for the old side (a `-L` label or the file name).
    pub old_label: String,
    /// Header label for the new side.
    pub new_label: String,
    /// Maximum line width for side-by-side ASCII tab.
    pub width: usize,
    /// The ANSI painter.
    pub paint: Paint,
    /// Show only the header, summary, bar labels and old/new ASCII tab.
    pub tab_only: bool,
}

/// Renders a song diff as text. An empty diff still gets the header and a summary line.
pub(crate) fn render_diff(
    old_song: &Song,
    new_song: &Song,
    diff: &SongDiff,
    sound_diff: &SoundDiff,
    options: &RenderOptions,
) -> String {
    let paint = options.paint;
    let mut out = String::new();
    out.push_str(&format!("--- {}\n", options.old_label));
    out.push_str(&format!("+++ {}\n", options.new_label));
    out.push_str(&format!("{}\n", summary_line(diff, sound_diff)));

    let mut wrote = false;
    if options.tab_only {
        if changes::push_tab_only(
            &mut out,
            old_song,
            new_song,
            &diff.tracks,
            options.width,
            &paint,
        ) {
            wrote = true;
        }
    } else {
        if changes::push_song_changes(&mut out, &diff.song, &paint) {
            wrote = true;
        }
        if changes::push_header_changes(&mut out, &diff.headers, &paint) {
            wrote = true;
        }
        if changes::push_tracks(
            &mut out,
            old_song,
            new_song,
            &diff.tracks,
            options.width,
            &paint,
        ) {
            wrote = true;
        }
        if sound::push_sound(&mut out, sound_diff, &paint) {
            wrote = true;
        }
        if changes::push_summaries(&mut out, &diff.summaries, &paint) {
            wrote = true;
        }
    }
    if wrote {
        // Sections already end in newlines; keep a single final newline.
        while out.ends_with("\n\n") {
            out.pop();
        }
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// The one summary line: "3 bars changed, 4 inserted in 2 tracks; sound changed in 1 track".
fn summary_line(diff: &SongDiff, sound: &SoundDiff) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut changed = 0_usize;
    let mut inserted = 0_usize;
    let mut removed = 0_usize;
    for pair in diff.bars.iter() {
        match pair {
            BarPair::Changed { .. } => changed = changed.saturating_add(1),
            BarPair::Inserted { .. } => inserted = inserted.saturating_add(1),
            BarPair::Removed { .. } => removed = removed.saturating_add(1),
            BarPair::Same { .. } => {}
        }
    }
    let tracks_changed = diff.tracks.iter().filter(|t| track_changed(t)).count();
    let tracks_added = diff
        .tracks
        .iter()
        .filter(|t| matches!(t, TrackDiff::Added { .. }))
        .count();
    let tracks_removed = diff
        .tracks
        .iter()
        .filter(|t| matches!(t, TrackDiff::Removed { .. }))
        .count();
    let mut bar_parts: Vec<String> = Vec::new();
    if changed > 0 {
        bar_parts.push(format!(
            "{changed} {}",
            plural(changed, "bar changed", "bars changed")
        ));
    }
    if inserted > 0 {
        bar_parts.push(format!("{inserted} inserted"));
    }
    if removed > 0 {
        bar_parts.push(format!("{removed} removed"));
    }
    if !bar_parts.is_empty() {
        let mut phrase = bar_parts.join(", ");
        if tracks_changed > 0 {
            phrase.push_str(&format!(
                " in {tracks_changed} {}",
                plural(tracks_changed, "track", "tracks")
            ));
        }
        parts.push(phrase);
    } else if tracks_added > 0 || tracks_removed > 0 {
        if tracks_added > 0 {
            parts.push(format!(
                "{tracks_added} {} added",
                plural(tracks_added, "track", "tracks")
            ));
        }
        if tracks_removed > 0 {
            parts.push(format!(
                "{tracks_removed} {} removed",
                plural(tracks_removed, "track", "tracks")
            ));
        }
    } else if tracks_changed > 0 {
        parts.push(format!(
            "{tracks_changed} {} changed",
            plural(tracks_changed, "track", "tracks")
        ));
    }
    if !diff.song.is_empty() {
        parts.push("song information changed".to_owned());
    }
    if diff.headers.iter().any(|header| !header.fields.is_empty()) {
        parts.push("bar headers changed".to_owned());
    }
    let sound_tracks = sound
        .tracks
        .iter()
        .filter(|t| {
            t.added || t.removed || t.unreadable || !t.fields.is_empty() || !t.blocks.is_empty()
        })
        .count();
    if sound_tracks > 0 {
        parts.push(format!(
            "sound changed in {sound_tracks} {}",
            plural(sound_tracks, "track", "tracks")
        ));
    }
    if !sound.buses.is_empty() {
        parts.push("buses changed".to_owned());
    }
    if !sound.master.is_empty() {
        parts.push("master chain changed".to_owned());
    }
    if !diff.summaries.is_empty() {
        parts.push(format!(
            "{} other {}",
            diff.summaries.len(),
            plural(diff.summaries.len(), "change", "changes")
        ));
    }
    if parts.is_empty() {
        "No differences.".to_owned()
    } else {
        parts.join("; ")
    }
}

fn track_changed(track: &TrackDiff) -> bool {
    match track {
        TrackDiff::Added { .. } | TrackDiff::Removed { .. } => true,
        TrackDiff::Matched {
            renamed,
            fields,
            sound_changes,
            bars,
            ..
        } => {
            renamed.is_some() || !fields.is_empty() || !sound_changes.is_empty() || !bars.is_empty()
        }
    }
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

/// A one-line field change ("tempo: 120 → 90"), with the old value red and new green.
pub(crate) fn field_line(change: &gscore_model::FieldChange, paint: &Paint) -> String {
    format!(
        "{}: {} → {}",
        change.what,
        paint.red(&change.before),
        paint.green(&change.after)
    )
}

/// Names a bar by its new 1-based number, with the old number when it differs:
/// "bar 21 (was 17)", "bar 4 (new)", "bar 2 (removed)".
pub(crate) fn bar_label(old: Option<usize>, new: Option<usize>) -> String {
    match (old, new) {
        (Some(old), Some(new)) if old == new => format!("bar {}", new.saturating_add(1)),
        (Some(old), Some(new)) => format!(
            "bar {} (was {})",
            new.saturating_add(1),
            old.saturating_add(1)
        ),
        (None, Some(new)) => format!("bar {} (new)", new.saturating_add(1)),
        (Some(old), None) => format!("bar {} (removed)", old.saturating_add(1)),
        (None, None) => "bar".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_labels_use_new_numbering_and_show_the_old_one() {
        assert_eq!(bar_label(Some(0), Some(0)), "bar 1");
        assert_eq!(bar_label(Some(16), Some(20)), "bar 21 (was 17)");
        assert_eq!(bar_label(None, Some(3)), "bar 4 (new)");
        assert_eq!(bar_label(Some(1), None), "bar 2 (removed)");
    }

    #[test]
    fn empty_diff_has_a_header_and_summary() {
        let song = Song::default();
        let options = RenderOptions {
            old_label: "a".to_owned(),
            new_label: "b".to_owned(),
            width: 100,
            paint: Paint::new(false),
            tab_only: false,
        };
        let out = render_diff(
            &song,
            &song,
            &SongDiff::default(),
            &SoundDiff::default(),
            &options,
        );
        assert_eq!(out, "--- a\n+++ b\nNo differences.\n");
    }
}
