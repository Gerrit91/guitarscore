//! Layout, score view, media and file metadata summaries.

use crate::compare::shorten;
use crate::diff::Summary;
use crate::page::{BarNumbers, LyricPlace, PageSetup, PaperSize, SystemBreak, TabRhythm};
use crate::position::MeasureIndex;
use crate::{LineBase, LineScope, Song};

use super::{BarAlignment, describe, media};

/// One-line summaries of changes outside the music.
pub(crate) fn summaries(before: &Song, after: &Song, bars: &BarAlignment) -> Vec<Summary> {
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
    let (old_marks, new_marks) = moved_marks_text(before, after);
    if old_marks != new_marks {
        out.push(Summary {
            what: "marks moved by hand",
            before: old_marks,
            after: new_marks,
        });
    }
    if let Some(media) = media_summary(before, after, bars) {
        out.push(media);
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

/// The marks of each side with a place of their own that the other side has not there.
pub fn moved_marks_text(before: &Song, after: &Song) -> (String, String) {
    let marks = |song: &Song| -> Vec<String> {
        let mut out = Vec::new();
        for track in song.tracks() {
            for staff in 0..track.all_staves().count() {
                let staff = crate::StaffIndex::new(staff);
                for (at, mark, place) in song.staff_moved_marks(track.index(), staff) {
                    out.push(format!(
                        "track {} bar {} beat {}: {} {:+} {:+}",
                        at.track.get().saturating_add(1),
                        at.measure.get().saturating_add(1),
                        at.beat.get().saturating_add(1),
                        mark.name(),
                        place.x,
                        place.y,
                    ));
                }
            }
        }
        out
    };
    let (old, new) = (marks(before), marks(after));
    let only = |own: &[String], other: &[String]| {
        let own: Vec<&str> = (own.iter())
            .filter(|mark| !other.contains(mark))
            .map(String::as_str)
            .collect();
        if own.is_empty() {
            "none".to_owned()
        } else {
            own.join("; ")
        }
    };
    (only(&old, &new), only(&new, &old))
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
        "{paper} {}×{} mm, margins top {} right {} bottom {} left {} mm, scale {}%, page numbers {}, copyright {}, running header {}{}{}{}{}{}{}{}{}{}{}",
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
        if setup.tab_rhythm {
            ", tab rhythm with notation on"
        } else {
            ""
        },
        if setup.chord_list {
            ", chords listed at the top"
        } else {
            ""
        },
        if setup.diagrams {
            ""
        } else {
            ", chords without diagrams"
        },
        match setup.bar_numbers {
            BarNumbers::All => "",
            BarNumbers::EachLine => ", bar numbers on each line",
            BarNumbers::None => ", no bar numbers",
        },
        match setup.lyrics {
            LyricPlace::Below => "",
            LyricPlace::Above => ", lyrics above the staff",
            LyricPlace::Hidden => ", no lyrics",
        },
        if setup.dynamics { "" } else { ", no dynamics" },
        if setup.slide_text {
            ""
        } else {
            ", slides without sl."
        },
        if setup.concert_tone {
            ", concert tone"
        } else {
            ""
        },
        if setup.standard_reading {
            ", other tunings read as standard"
        } else {
            ""
        },
        tab_voices(setup.tab_voices),
    ) + &lines_text(setup)
}

/// The first line's indent and the space between lines, unless they are as usual.
fn lines_text(setup: &PageSetup) -> String {
    let mut said = String::new();
    if setup.first_indent_mm != 0 {
        said.push_str(&format!(
            ", first line indented {} mm",
            setup.first_indent_mm
        ));
    }
    if setup.line_space_percent != 100 {
        said.push_str(&format!(
            ", space between lines {} %",
            setup.line_space_percent
        ));
    }
    said
}

/// Where the tab writes each voice's rhythm, unless it is as usual.
fn tab_voices(places: [TabRhythm; 4]) -> String {
    if places == TabRhythm::USUAL {
        return String::new();
    }
    format!(", tab rhythm {}", places.map(TabRhythm::id).join("/"))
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
    parts.extend(line_rules_text(song));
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

/// The rules of the song's and its sections' lines, if there are any.
fn line_rules_text(song: &Song) -> Option<String> {
    let text = |rules: crate::LineRules| {
        let bars = rules.bars.map(|bars| {
            let bars = crate::line_rule_ids::bars_id(bars);
            format!("{bars} bars per line")
        });
        let grid = rules
            .even_grid
            .map(|on| format!("even grid {}", on_off(on)));
        let start = rules
            .start
            .map(|start| format!("starts: {}", crate::line_rule_ids::start_id(start)));
        let last = rules
            .last
            .map(|last| format!("last line: {}", crate::line_rule_ids::last_id(last)));
        let said: Vec<String> = [bars, grid, start, last].into_iter().flatten().collect();
        if said.is_empty() {
            "as usual".to_owned()
        } else {
            said.join(", ")
        }
    };
    let views = song.score_views();
    let mut said = Vec::new();
    for scope in [LineScope::Song].into_iter().chain(song.line_views()) {
        let base = match (scope, song.line_base(scope)) {
            (LineScope::Song, _)
            | (LineScope::Track(_), LineBase::Auto)
            | (LineScope::View(_), LineBase::Song) => None,
            (_, LineBase::Auto) => Some("nothing".to_owned()),
            (_, LineBase::Song) => Some("all tracks".to_owned()),
            (_, LineBase::View(view)) => {
                let name = views.get(view).map_or("", |view| view.name.as_str());
                Some(format!("view \"{}\"", shorten(name)))
            }
        };
        let whole = match song.line_rules(scope) {
            Some(whole) => whole,
            None if base.is_some() => crate::LineRules::default(),
            None => continue,
        };
        let name = match scope {
            LineScope::Song => "song".to_owned(),
            LineScope::Track(track) => format!("track {}", track.get().saturating_add(1)),
            LineScope::View(view) => {
                let name = views.get(view).map_or("", |view| view.name.as_str());
                format!("view \"{}\"", shorten(name))
            }
        };
        let mut rules = vec![format!("{name} {}", text(whole))];
        rules.extend(base.map(|base| format!("based on {base}")));
        for index in 0..song.measure_count() {
            let at = MeasureIndex::new(index);
            let own = song.section_line_rules(scope, at).unwrap_or_default();
            if own != crate::LineRules::default() {
                let title = song.section(at).map_or_else(String::new, |own| own.title);
                rules.push(format!("\"{}\" {}", shorten(&title), text(own)));
            }
            rules.extend(song.hand_lines(scope, at).into_iter().map(|(line, bars)| {
                let line = line.saturating_add(1);
                let bar = index.saturating_add(1);
                format!("line {line} from bar {bar}: {bars} bars")
            }));
        }
        said.push(rules.join("; "));
    }
    (!said.is_empty()).then(|| format!("lines arranged: {}", said.join("; ")))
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

/// The linked media and its sync markers, and the audio in the file with Guitar Pro's sync
/// points: what differs, as "name: value" parts on both sides.
fn media_summary(before: &Song, after: &Song, bars: &BarAlignment) -> Option<Summary> {
    let mut parts = media::changes(before, after, bars);
    if audio_differs(before, after) {
        parts.push((
            "audio in the file".to_owned(),
            audio_text(before),
            audio_text(after),
        ));
    }
    let old: Vec<_> = before.embedded_sync_points().collect();
    let new: Vec<_> = after.embedded_sync_points().collect();
    if old != new {
        let (moved, added, removed) = sync_changes(&old, &new);
        parts.push((
            "Guitar Pro sync points".to_owned(),
            old.len().to_string(),
            format!(
                "{} ({moved} moved, {added} added, {removed} removed)",
                new.len()
            ),
        ));
    }
    if parts.is_empty() {
        return None;
    }
    let side = |value: fn(&(String, String, String)) -> &String| {
        parts
            .iter()
            .map(|part| format!("{}: {}", part.0, value(part)))
            .collect::<Vec<_>>()
            .join("; ")
    };
    Some(Summary {
        what: "media",
        before: side(|part| &part.1),
        after: side(|part| &part.2),
    })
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
