//! The chosen bar shown old and new, one above the other, laid out like the page. Changed
//! beats are highlighted in amber on both sides, and the bar's header and beat/note changes
//! are listed in words below. A side that has no such bar (inserted or removed) or no such
//! track (an added or removed track) says so.

use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea, Sense, Stroke, vec2};
use gscore_layout::{Fonts, Layout, LayoutOptions, MusicFontChoice, Theme};
use gscore_model::diff::{BarDiff, BarPair, BeatChange, NoteChange, TrackDiff};
use gscore_model::{BeatIndex, MeasureIndex, Song, SongTextField, TrackIndex, VoiceIndex};

use super::{DiffTab, field_line, pair_measures};
use crate::app::style;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE, Surface};

/// Amber of a marked changed beat.
const HIGHLIGHT: Color32 = Color32::from_rgb(0xDE, 0x9E, 0x35);

/// The cache key of a bar preview: chosen bar, chosen track and available width.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewKey {
    bar: usize,
    track: usize,
    width: f32,
}

/// A beat column to highlight in a side's layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PreviewHighlight {
    pub(super) voice: usize,
    pub(super) beat: usize,
}

/// One side (old or new) of the chosen bar.
#[derive(Debug)]
pub(super) struct SidePreview {
    /// Why this side has no bar or track, when it has none.
    pub(super) absent: Option<String>,
    /// The laid-out one-bar song, or why layout failed.
    pub(super) layout: Option<Result<Arc<Layout>, String>>,
    /// The changed beats to mark in amber.
    pub(super) highlights: Vec<PreviewHighlight>,
    /// The rhythm of the whole bar changed: mark the whole bar.
    pub(super) rhythm_changed: bool,
}

/// The chosen bar's old and new preview.
#[derive(Debug)]
pub(super) struct BarPreview {
    key: PreviewKey,
    heading: String,
    track_title: String,
    track_notes: Vec<String>,
    header_changes: Vec<String>,
    beat_changes: Vec<String>,
    pub(super) old: SidePreview,
    pub(super) new: SidePreview,
    /// Whether the two sides exist and are identical.
    pub(super) unchanged: bool,
}

/// The preview key's width, rounded and bounded so tiny layout changes do not re-layout.
fn width_key(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(120.0, 2400.0)
    } else {
        600.0
    }
}

/// Builds the preview for the chosen bar and track when it is not cached.
pub(super) fn ensure_preview(diff: &mut DiffTab, new_song: &Song, fonts: &Fonts, width: f32) {
    let key = PreviewKey {
        bar: diff.selected_bar,
        track: diff.selected_track,
        width: width_key(width),
    };
    if diff
        .preview
        .as_ref()
        .is_some_and(|preview| preview.key == key)
    {
        return;
    }
    let preview = build_preview(diff, new_song, fonts, key);
    diff.preview = Some(preview);
}

fn track_display_name(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track)).map_or_else(
        || format!("Track {}", track.saturating_add(1)),
        |view| view.name().to_owned(),
    )
}

fn bar_heading(pair: Option<BarPair>) -> String {
    match pair {
        Some(BarPair::Same { old, new }) | Some(BarPair::Changed { old, new }) => {
            if old == new {
                format!("Bar {}", new.saturating_add(1))
            } else {
                format!(
                    "Bar {} (was bar {})",
                    new.saturating_add(1),
                    old.saturating_add(1)
                )
            }
        }
        Some(BarPair::Inserted { new }) => {
            format!("Bar {} (inserted)", new.saturating_add(1))
        }
        Some(BarPair::Removed { old }) => {
            format!("Bar {} (removed)", old.saturating_add(1))
        }
        None => "No bar".to_owned(),
    }
}

fn build_preview(diff: &DiffTab, new_song: &Song, fonts: &Fonts, key: PreviewKey) -> BarPreview {
    let pair = diff.pair(diff.selected_bar);
    let (old_measure, new_measure) = pair.map(pair_measures).unwrap_or((None, None));
    let track = diff.song_diff.tracks.get(diff.selected_track);
    let (old_track, new_track, track_title, track_notes) = match track {
        Some(TrackDiff::Matched {
            old,
            new,
            renamed,
            fields,
            ..
        }) => {
            let old_name = track_display_name(&diff.old_song, *old);
            let new_name = track_display_name(new_song, *new);
            let title = if renamed.is_some() {
                format!(
                    "Track {}: {new_name} (was {old_name})",
                    new.saturating_add(1)
                )
            } else {
                format!("Track {}: {new_name}", new.saturating_add(1))
            };
            let mut notes = Vec::new();
            for field in fields {
                notes.push(field_line(field));
            }
            (Some(*old), Some(*new), title, notes)
        }
        Some(TrackDiff::Added {
            new,
            name,
            instrument,
        }) => {
            let display = track_display_name(new_song, *new);
            let display = if display.is_empty() {
                name.clone()
            } else {
                display
            };
            (
                None,
                Some(*new),
                format!("Track {}: {display} (added)", new.saturating_add(1)),
                vec![format!("Added track: {instrument}")],
            )
        }
        Some(TrackDiff::Removed {
            old,
            name,
            instrument,
        }) => {
            let display = track_display_name(&diff.old_song, *old);
            let display = if display.is_empty() {
                name.clone()
            } else {
                display
            };
            (
                Some(*old),
                None,
                format!("Track {}: {display} (removed)", old.saturating_add(1)),
                vec![format!("Removed track: {instrument}")],
            )
        }
        None => (None, None, "No track".to_owned(), Vec::new()),
    };
    let bar_diff = diff.track_bar_diff(diff.selected_track, old_measure, new_measure);
    let old_highlights = highlights_for(bar_diff, true);
    let new_highlights = highlights_for(bar_diff, false);
    let rhythm_changed = bar_diff.is_some_and(|bar| bar.rhythm_changed);
    let beat_changes = bar_diff.map(change_lines).unwrap_or_default();
    let header_changes = diff
        .song_diff
        .headers
        .iter()
        .filter(|header| {
            header.old == old_measure && header.new == new_measure && !header.fields.is_empty()
        })
        .flat_map(|header| header.fields.iter().map(field_line))
        .collect::<Vec<_>>();

    let old = side_preview(
        &diff.old_song,
        old_track,
        old_measure,
        old_highlights,
        rhythm_changed,
        fonts,
        key.width,
        "old",
    );
    let new = side_preview(
        new_song,
        new_track,
        new_measure,
        new_highlights,
        rhythm_changed,
        fonts,
        key.width,
        "new",
    );
    let unchanged = matches!(pair, Some(BarPair::Same { .. }))
        && header_changes.is_empty()
        && beat_changes.is_empty()
        && track_notes.is_empty();
    BarPreview {
        key,
        heading: bar_heading(pair),
        track_title,
        track_notes,
        header_changes,
        beat_changes,
        old,
        new,
        unchanged,
    }
}

#[allow(clippy::too_many_arguments)]
fn side_preview(
    song: &Song,
    track: Option<usize>,
    measure: Option<usize>,
    highlights: Vec<PreviewHighlight>,
    rhythm_changed: bool,
    fonts: &Fonts,
    width: f32,
    side_name: &str,
) -> SidePreview {
    let Some(track) = track else {
        return SidePreview {
            absent: Some(format!("Track not in {side_name} version")),
            layout: None,
            highlights: Vec::new(),
            rhythm_changed: false,
        };
    };
    let Some(measure) = measure else {
        return SidePreview {
            absent: Some(format!("Bar not in {side_name} version")),
            layout: None,
            highlights: Vec::new(),
            rhythm_changed: false,
        };
    };
    let layout = single_bar_layout(song, track, measure, fonts, width);
    SidePreview {
        absent: None,
        layout: Some(layout),
        highlights,
        rhythm_changed,
    }
}

/// Copies `song` down to just `measure`, with the title block cleared, and lays out
/// `track` of it on one line as wide as the preview.
fn single_bar_layout(
    song: &Song,
    track: usize,
    measure: usize,
    fonts: &Fonts,
    width: f32,
) -> Result<Arc<Layout>, String> {
    let count = song.measure_count();
    if measure >= count || track >= song.track_count() {
        return Err("the bar or track is not in this version".to_owned());
    }
    let mut copy = song.clone();
    while copy.measure_count() > measure.saturating_add(1) {
        let last = copy.measure_count().saturating_sub(1);
        let _ = copy
            .delete_measure(MeasureIndex::new(last))
            .map_err(|error| error.to_string())?;
    }
    for _ in 0..measure {
        let _ = copy
            .delete_measure(MeasureIndex::new(0))
            .map_err(|error| error.to_string())?;
    }
    for field in [
        SongTextField::Title,
        SongTextField::Subtitle,
        SongTextField::Artist,
        SongTextField::Album,
        SongTextField::Copyright,
    ] {
        let _ = copy.set_text(field, "");
    }
    let scale = POINTS_PER_SPACE;
    let width_units = (width_key(width) / scale).max(40.0);
    let options = LayoutOptions {
        page_width: width_units,
        margin_left: 1.0,
        margin_right: 1.0,
        margin_top: 1.0,
        margin_bottom: 1.0,
        page_numbers: false,
        copyright: false,
        running_header: false,
        multi_bar_rests: false,
        // The old and new bars are compact tablature, so both fit above the changes.
        notation: false,
        ..LayoutOptions::default()
    };
    gscore_layout::layout_track(&copy, TrackIndex::new(track), &options, fonts)
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

fn highlights_for(bar_diff: Option<&BarDiff>, old_side: bool) -> Vec<PreviewHighlight> {
    let Some(bar) = bar_diff else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for voice in &bar.voices {
        for change in &voice.beats {
            let include = match change {
                BeatChange::Changed { .. } => true,
                BeatChange::Added { .. } => !old_side,
                BeatChange::Removed { .. } => old_side,
            };
            if include {
                out.push(PreviewHighlight {
                    voice: voice.voice,
                    beat: change.at().index,
                });
            }
        }
    }
    out
}

fn note_line(prefix: &str, change: &NoteChange) -> Vec<String> {
    match change {
        NoteChange::Added {
            string,
            description,
            ..
        } => vec![format!(
            "{prefix}note added: {}",
            if description.is_empty() {
                format!("string {string}")
            } else {
                description.clone()
            }
        )],
        NoteChange::Removed {
            string,
            description,
            ..
        } => vec![format!(
            "{prefix}note removed: {}",
            if description.is_empty() {
                format!("string {string}")
            } else {
                description.clone()
            }
        )],
        NoteChange::Changed { string, fields } => fields
            .iter()
            .map(|field| format!("{prefix}string {string}: {}", field_line(field)))
            .collect(),
    }
}

fn change_lines(bar: &BarDiff) -> Vec<String> {
    let mut lines = Vec::new();
    for voice in &bar.voices {
        let voice_prefix = if voice.voice == 0 {
            String::new()
        } else {
            format!("voice {} ", voice.voice.saturating_add(1))
        };
        for change in &voice.beats {
            match change {
                BeatChange::Added {
                    at,
                    description,
                    notes,
                    ..
                } => {
                    lines.push(format!(
                        "Beat {}: added {}",
                        at.index.saturating_add(1),
                        description
                    ));
                    let prefix = format!("Beat {}: ", at.index.saturating_add(1));
                    for note in notes {
                        lines.extend(note_line(&prefix, note));
                    }
                }
                BeatChange::Removed {
                    at,
                    description,
                    notes,
                    ..
                } => {
                    lines.push(format!(
                        "Beat {}: removed {}",
                        at.index.saturating_add(1),
                        description
                    ));
                    let prefix = format!("Beat {}: ", at.index.saturating_add(1));
                    for note in notes {
                        lines.extend(note_line(&prefix, note));
                    }
                }
                BeatChange::Changed { at, beat, notes } => {
                    let prefix = format!("{voice_prefix}Beat {}: ", at.index.saturating_add(1));
                    for field in beat {
                        lines.push(format!("{prefix}{}", field_line(field)));
                    }
                    for note in notes {
                        lines.extend(note_line(&prefix, note));
                    }
                    if beat.is_empty() && notes.is_empty() {
                        lines.push(format!("{prefix}changed"));
                    }
                }
            }
        }
    }
    if bar.rhythm_changed {
        lines.push("Rhythm changed".to_owned());
    }
    lines
}

/// Draws the chosen bar's heading, old/new previews and the change lines.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    _new_song: &Song,
    palette: &Theme,
    music: MusicFontChoice,
    fonts_ok: bool,
) {
    let Some(preview) = diff.preview.as_ref() else {
        return;
    };
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&preview.heading).size(18.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new(&preview.track_title).size(13.0));
                });
                for note in &preview.track_notes {
                    ui.label(RichText::new(format!("\u{2022} {note}")).weak());
                }
                ui.add_space(4.0);
                if !fonts_ok {
                    ui.label("The music font could not be loaded.");
                }
                side_section(ui, "Old", &diff.labels.0, &preview.old, palette, music);
                ui.add_space(4.0);
                side_section(ui, "New", &diff.labels.1, &preview.new, palette, music);
                if !preview.header_changes.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new("Bar changes").strong());
                    for line in &preview.header_changes {
                        ui.label(format!("\u{2022} {line}"));
                    }
                }
                if !preview.beat_changes.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new("Beat and note changes").strong());
                    for line in &preview.beat_changes {
                        ui.label(format!("\u{2022} {line}"));
                    }
                }
                if preview.header_changes.is_empty()
                    && preview.beat_changes.is_empty()
                    && preview.unchanged
                {
                    ui.add_space(10.0);
                    ui.label(RichText::new("No changes in this bar.").weak());
                }
            });
    });
}

fn side_section(
    ui: &mut egui::Ui,
    side: &str,
    label: &str,
    preview: &SidePreview,
    palette: &Theme,
    music: MusicFontChoice,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{side} \u{2014} {label}")).strong());
    });
    if let Some(reason) = &preview.absent {
        egui::Frame::new()
            .fill(style::tokens(ui).control.gamma_multiply(0.6))
            .stroke(Stroke::new(1.0, style::tokens(ui).line))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(12, 14))
            .show(ui, |ui| {
                ui.label(RichText::new(reason).weak());
            });
        return;
    }
    let Some(result) = &preview.layout else {
        return;
    };
    let layout = match result {
        Ok(layout) => layout,
        Err(error) => {
            ui.label(format!("The bar could not be drawn: {error}"));
            return;
        }
    };
    let scale = POINTS_PER_SPACE;
    let width = ui.available_width().max(80.0);
    // Crop the song header (title block, tuning and tempo) above the system, leaving the
    // bar itself (with its measure number and any marks above the staff).
    let top_units = layout
        .places
        .systems
        .first()
        .map_or(0.0, |system| (system.top - 2.5).max(0.0));
    let height_units = (layout.height - top_units).max(5.0);
    let height = (height_units * scale + 8.0).max(48.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("{side} bar preview"));
        node.set_role(egui::Role::Image);
    });
    let painter = ui.painter_at(rect);
    let paper = canvas::color(palette.paper);
    let tokens = style::tokens(ui);
    painter.rect_filled(rect, 4.0, paper);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, tokens.line),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(4.0);
    let origin = egui::pos2(inner.left(), inner.top() - top_units * scale);
    let clip = painter.with_clip_rect(inner);
    let arrangement = Arrangement::new(layout, 1);
    canvas::paint(
        &clip,
        origin,
        layout,
        &arrangement,
        palette,
        1.0,
        inner,
        Surface::Screen,
        music,
    );
    let to_screen = |r: gscore_layout::Rect| {
        egui::Rect::from_min_size(
            egui::pos2(origin.x + r.origin.x * scale, origin.y + r.origin.y * scale),
            vec2(r.width * scale, r.height * scale),
        )
    };
    if preview.rhythm_changed
        && let Some(r) = layout.places.measure_rect(MeasureIndex::new(0))
    {
        let r = to_screen(r);
        clip.rect_filled(r, 2.0, HIGHLIGHT.gamma_multiply(0.12));
        clip.rect_stroke(
            r,
            2.0,
            Stroke::new(1.5, HIGHLIGHT),
            egui::StrokeKind::Inside,
        );
    }
    for highlight in &preview.highlights {
        if let Some(r) = layout.places.column_rect(
            MeasureIndex::new(0),
            VoiceIndex::new(highlight.voice),
            BeatIndex::new(highlight.beat),
        ) {
            let r = to_screen(r);
            clip.rect_filled(r, 2.0, HIGHLIGHT.gamma_multiply(0.22));
            clip.rect_stroke(
                r,
                2.0,
                Stroke::new(1.5, HIGHLIGHT),
                egui::StrokeKind::Inside,
            );
        }
    }
}
