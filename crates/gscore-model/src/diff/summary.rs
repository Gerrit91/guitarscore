//! Layout, score view, media and file metadata summaries.

use crate::Song;
use crate::compare::shorten;
use crate::diff::Summary;
use crate::page::{PageSetup, PaperSize, SystemBreak};
use crate::position::MeasureIndex;

use super::describe;

/// One-line summaries of changes outside the music.
pub(crate) fn summaries(before: &Song, after: &Song) -> Vec<Summary> {
    let mut out = Vec::new();
    let old_layout = layout_text(before);
    let new_layout = layout_text(after);
    if old_layout != new_layout {
        out.push(Summary {
            what: "layout",
            before: old_layout,
            after: new_layout,
        });
    }
    let old_views = score_views_text(before);
    let new_views = score_views_text(after);
    if old_views != new_views {
        out.push(Summary {
            what: "score views",
            before: old_views,
            after: new_views,
        });
    }
    let old_media = media_text(before);
    let new_media = media_text(after);
    let old_points: Vec<_> = before.embedded_sync_points().collect();
    let new_points: Vec<_> = after.embedded_sync_points().collect();
    let media_changed = old_media != new_media
        || before.media_state() != after.media_state()
        || audio_differs(before, after)
        || old_points != new_points;
    if media_changed {
        let (moved, added, removed) = sync_changes(&old_points, &new_points);
        out.push(Summary {
            what: "media",
            before: old_media,
            after: format!(
                "{new_media} ({moved} sync point(s) moved, {added} added, {removed} removed)"
            ),
        });
    }
    let old_metadata = metadata_text(before);
    let new_metadata = metadata_text(after);
    if old_metadata != new_metadata {
        out.push(Summary {
            what: "file metadata",
            before: old_metadata,
            after: new_metadata,
        });
    }
    out
}

/// A page setup in one line.
fn page_setup_text(setup: &PageSetup) -> String {
    let orientation = if setup.is_landscape() {
        "landscape"
    } else {
        "portrait"
    };
    let paper = match PaperSize::of(setup.width_mm, setup.height_mm) {
        Some(size) => format!("{} {orientation}", size.name()),
        None => format!("{}×{} mm {orientation}", setup.width_mm, setup.height_mm),
    };
    format!(
        "{paper} {}×{} mm, margins top {} right {} bottom {} left {} mm, scale {}%, page numbers {}, copyright {}, running header {}",
        setup.width_mm,
        setup.height_mm,
        setup.margins.top,
        setup.margins.right,
        setup.margins.bottom,
        setup.margins.left,
        setup.scale_percent,
        on_off(setup.page_numbers),
        on_off(setup.copyright),
        on_off(setup.running_header),
    )
}

/// `on` or `off`.
fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

/// A line break kind.
fn break_text(kind: SystemBreak) -> &'static str {
    match kind {
        SystemBreak::None => "none",
        SystemBreak::Line => "line",
        SystemBreak::Page => "page",
    }
}

/// The layout as one canonical line: page setup, line breaks, bar limits and widths.
fn layout_text(song: &Song) -> String {
    let mut parts = vec![format!("page {}", page_setup_text(&song.page_setup()))];
    let texts = song.page_texts();
    if !texts.is_empty() {
        parts.push(format!("header and footer: {texts}"));
    }
    let multi_starts: Vec<String> = song
        .score_line_breaks()
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(index, _)| format!("bar {}", index.saturating_add(1)))
        .collect();
    parts.push(format!(
        "multi-track line starts: {}",
        if multi_starts.is_empty() {
            "none".to_owned()
        } else {
            multi_starts.join(", ")
        }
    ));
    let song_widths: Vec<String> = (0..song.measure_count())
        .filter_map(|index| {
            song.song_measure_scale(MeasureIndex::new(index))
                .map(|scale| format!("bar {} ×{scale:.2}", index.saturating_add(1)))
        })
        .collect();
    parts.push(format!(
        "song bar widths: {}",
        if song_widths.is_empty() {
            "none".to_owned()
        } else {
            song_widths.join(", ")
        }
    ));
    for track in song.tracks() {
        let bars_per_line = track
            .bars_per_system()
            .map_or_else(|| "auto".to_owned(), |bars| bars.to_string());
        let breaks: Vec<String> = track
            .measures()
            .filter(|measure| measure.system_break() != SystemBreak::None)
            .map(|measure| {
                format!(
                    "bar {} {}",
                    measure.index().get().saturating_add(1),
                    break_text(measure.system_break())
                )
            })
            .collect();
        let widths: Vec<String> = track
            .measures()
            .filter_map(|measure| {
                measure.display_scale().map(|scale| {
                    format!(
                        "bar {} ×{scale:.2}",
                        measure.index().get().saturating_add(1)
                    )
                })
            })
            .collect();
        // A track with default layout says nothing; adding, removing or renaming a track
        // is not a layout change of the existing bars.
        if track.bars_per_system().is_none() && breaks.is_empty() && widths.is_empty() {
            continue;
        }
        parts.push(format!(
            "track {}: bars per line {}, line breaks [{}], bar widths [{}]",
            track.index().get().saturating_add(1),
            bars_per_line,
            if breaks.is_empty() {
                "none".to_owned()
            } else {
                breaks.join(", ")
            },
            if widths.is_empty() {
                "none".to_owned()
            } else {
                widths.join(", ")
            }
        ));
    }
    parts.join("; ")
}

/// Score views in one canonical line.
fn score_views_text(song: &Song) -> String {
    let views = song.score_views();
    if views.is_empty() {
        return "none".to_owned();
    }
    views
        .iter()
        .map(|view| {
            let tracks = view
                .tracks
                .iter()
                .map(|entry| {
                    format!(
                        "{} ({})",
                        entry.track.get().saturating_add(1),
                        entry.staves.id()
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}: {} [{}]",
                view.name,
                tracks,
                if view.hide_empty_staves {
                    "hide empty staves"
                } else {
                    "show empty staves"
                }
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Embedded audio in one canonical phrase.
fn audio_text(song: &Song) -> String {
    match song.embedded_audio() {
        Some(audio) => format!(
            "embedded audio {} ({} bytes, {}, padding {})",
            audio
                .asset_path
                .map_or_else(|| "unnamed".to_owned(), shorten),
            audio.bytes.len(),
            if audio.enabled { "enabled" } else { "disabled" },
            audio.frame_padding
        ),
        None => "no embedded audio".to_owned(),
    }
}

/// Whether the two songs' embedded audio differs in bytes or metadata.
fn audio_differs(before: &Song, after: &Song) -> bool {
    match (before.embedded_audio(), after.embedded_audio()) {
        (None, None) => false,
        (Some(old), Some(new)) => {
            old.bytes != new.bytes
                || old.asset_path != new.asset_path
                || old.enabled != new.enabled
                || old.frame_padding != new.frame_padding
        }
        _ => true,
    }
}

/// Linked media, embedded audio and sync point count in one canonical line.
fn media_text(song: &Song) -> String {
    let linked = match song.media_state() {
        Some(state) => format!("linked media: {}", shorten(state)),
        None => "no linked media".to_owned(),
    };
    let points = song.embedded_sync_points().count();
    format!("{linked}; {}; {points} sync point(s)", audio_text(song))
}

/// How many sync points moved, were added or were removed.
fn sync_changes(
    old: &[crate::EmbeddedSyncPoint],
    new: &[crate::EmbeddedSyncPoint],
) -> (usize, usize, usize) {
    let mut new_used = vec![false; new.len()];
    let mut old_remaining = 0_usize;
    for point in old {
        let found = new.iter().enumerate().position(|(index, candidate)| {
            !new_used.get(index).copied().unwrap_or(false) && candidate == point
        });
        match found {
            Some(index) => {
                if let Some(slot) = new_used.get_mut(index) {
                    *slot = true;
                }
            }
            None => old_remaining = old_remaining.saturating_add(1),
        }
    }
    let new_remaining = new_used.iter().filter(|used| !**used).count();
    let moved = old_remaining.min(new_remaining);
    let added = new_remaining.saturating_sub(moved);
    let removed = old_remaining.saturating_sub(moved);
    (moved, added, removed)
}

/// Guitar Pro file metadata in one canonical line.
fn metadata_text(song: &Song) -> String {
    let inner = song.inner();
    let version = format!(
        "{}.{}.{}",
        inner.version.number.0, inner.version.number.1, inner.version.number.2
    );
    let version_data = if inner.version.data.is_empty() {
        "nothing".to_owned()
    } else {
        shorten(&inner.version.data)
    };
    let string_field = |value: &str| {
        if value.is_empty() {
            "nothing".to_owned()
        } else {
            shorten(value)
        }
    };
    format!(
        "date: {}; transcriber: {}; comments: {}; tempo name: {}; page header: {}; page footer: {}; first page header: {}; first page footer: {}; words and music: {}; hide tempo: {}; anacrusis: {}; version: {version} ({version_data})",
        string_field(&inner.date),
        string_field(&inner.transcriber),
        string_field(&inner.comments),
        string_field(&inner.tempo_name),
        string_field(&inner.page_header),
        string_field(&inner.page_footer),
        string_field(&inner.first_page_header),
        string_field(&inner.first_page_footer),
        string_field(&inner.words_and_music),
        describe::yes_no(inner.hide_tempo),
        describe::yes_no(inner.anacrusis),
    )
}
