//! The chosen bar shown old and new, one above the other, with one bar of context on
//! either side. Changes are highlighted like a code diff: removals red, additions green,
//! modifications darker red (old value) and darker green (new value). The notation can be
//! switched between tablature, standard notation and slash notation.

use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea, Sense, Stroke, vec2};
use gscore_layout::{Fonts, Layout, LayoutOptions, MusicFontChoice, Theme};
use gscore_model::diff::{BarDiff, BarPair, BeatChange, NoteChange, TrackDiff};
use gscore_model::{
    BeatIndex, MeasureIndex, Song, SongTextField, TrackIndex, TrackStaves, VoiceIndex,
};

use super::{DiffNotation, DiffTab, field_line, pair_measures};
use crate::app::style;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE, Surface};

/// Bright green of an addition.
const ADDED: Color32 = Color32::from_rgb(0x2D, 0xA4, 0x4E);
/// Bright red of a removal.
const REMOVED: Color32 = Color32::from_rgb(0xD1, 0x3A, 0x43);
/// Darker red of the old value of a modification.
const MODIFIED_OLD: Color32 = Color32::from_rgb(0x9A, 0x2A, 0x33);
/// Darker green of the new value of a modification.
const MODIFIED_NEW: Color32 = Color32::from_rgb(0x1F, 0x78, 0x3D);

/// The cache key of a bar preview: chosen bar, chosen track, width and notation.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewKey {
    bar: usize,
    track: usize,
    width: f32,
    notation: DiffNotation,
}

/// What a coloured highlight of the preview means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HighlightKind {
    /// Added (new side only): green.
    Added,
    /// Removed (old side only): red.
    Removed,
    /// Old value of a modification: darker red.
    ModifiedOld,
    /// New value of a modification: darker green.
    ModifiedNew,
}

impl HighlightKind {
    fn color(self) -> Color32 {
        match self {
            HighlightKind::Added => ADDED,
            HighlightKind::Removed => REMOVED,
            HighlightKind::ModifiedOld => MODIFIED_OLD,
            HighlightKind::ModifiedNew => MODIFIED_NEW,
        }
    }
}

/// What part of the layout a highlight covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HighlightTarget {
    /// The whole measure (the rhythm changed).
    Bar,
    /// The whole beat column (beat fields changed or a beat was added/removed).
    Beat { voice: usize, beat: usize },
    /// One string of a beat (a note was added, removed or changed).
    String {
        voice: usize,
        beat: usize,
        string: u8,
    },
}

/// A coloured highlight in a side's layout; `measure` is the local measure index in the
/// preview's context range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PreviewHighlight {
    pub(super) measure: usize,
    pub(super) kind: HighlightKind,
    pub(super) target: HighlightTarget,
}

/// One side (old or new) of the chosen bar and its context.
#[derive(Debug)]
pub(super) struct SidePreview {
    /// Why this side has no track at all, when it has none.
    pub(super) absent: Option<String>,
    /// A note shown above the layout (for a bar missing on this side, context is shown).
    pub(super) context_note: Option<String>,
    /// Which bars are shown ("bar 3" or "bars 2-4").
    pub(super) range_label: String,
    /// The local measure of the chosen bar, for its focus outline; `None` when the chosen
    /// bar does not exist on this side (inserted or removed).
    pub(super) selected_measure: Option<usize>,
    /// The laid-out bars, or why layout failed.
    pub(super) layout: Option<Result<Arc<Layout>, String>>,
    /// The coloured highlights.
    pub(super) highlights: Vec<PreviewHighlight>,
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
        notation: diff.notation,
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

fn range_label(start: usize, end: usize) -> String {
    if start == end {
        format!("bar {}", start.saturating_add(1))
    } else {
        format!("bars {}-{}", start.saturating_add(1), end.saturating_add(1))
    }
}

/// The measure numbers of the old and new sides in alignment column `column`.
fn measure_at(diff: &DiffTab, column: usize, old_side: bool) -> Option<usize> {
    let pair = diff.pair(column)?;
    let (old, new) = pair_measures(pair);
    if old_side { old } else { new }
}

/// The contiguous range of bars to show on a side: one before and one after the chosen
/// bar, or the old/new bars around the insertion/removal point when the chosen bar does
/// not exist on this side. Returns `(start, end, local_selected)`.
fn side_range(
    diff: &DiffTab,
    column: usize,
    old_side: bool,
    selected: Option<usize>,
    count: usize,
) -> Option<(usize, usize, Option<usize>)> {
    if count == 0 {
        return None;
    }
    let last = count.saturating_sub(1);
    if let Some(measure) = selected {
        let measure = measure.min(last);
        let start = measure.saturating_sub(1);
        let end = measure.saturating_add(1).min(last);
        return Some((start, end, Some(measure.saturating_sub(start))));
    }
    let mut previous = None;
    for earlier in (0..column).rev() {
        if let Some(measure) = measure_at(diff, earlier, old_side) {
            previous = Some(measure.min(last));
            break;
        }
    }
    let mut next = None;
    for later in column.saturating_add(1)..diff.bar_count() {
        if let Some(measure) = measure_at(diff, later, old_side) {
            next = Some(measure.min(last));
            break;
        }
    }
    match (previous, next) {
        (Some(previous), Some(next)) => {
            let start = previous.min(next);
            let end = previous.max(next);
            Some((start, end, None))
        }
        (Some(previous), None) => Some((previous.saturating_sub(1), previous, None)),
        (None, Some(next)) => Some((next, next.saturating_add(1).min(last), None)),
        (None, None) => None,
    }
}

fn track_rank(target: HighlightTarget) -> u8 {
    match target {
        HighlightTarget::Bar => 0,
        HighlightTarget::Beat { .. } => 1,
        HighlightTarget::String { .. } => 2,
    }
}

/// The highlights of one side's context range: marks changes in the selected bar and in
/// its context bars too (both sides of a modification get their own colour).
fn side_highlights(
    track: Option<&TrackDiff>,
    old_side: bool,
    start: usize,
    end: usize,
) -> Vec<PreviewHighlight> {
    let Some(TrackDiff::Matched { bars, .. }) = track else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mod_kind = if old_side {
        HighlightKind::ModifiedOld
    } else {
        HighlightKind::ModifiedNew
    };
    for measure in start..=end {
        let local = measure.saturating_sub(start);
        let Some(bar) = bars.iter().find(|bar| {
            if old_side {
                bar.old == Some(measure)
            } else {
                bar.new == Some(measure)
            }
        }) else {
            continue;
        };
        if bar.rhythm_changed {
            out.push(PreviewHighlight {
                measure: local,
                kind: mod_kind,
                target: HighlightTarget::Bar,
            });
        }
        for voice in &bar.voices {
            for change in &voice.beats {
                match change {
                    BeatChange::Added { at, .. } if !old_side => {
                        out.push(PreviewHighlight {
                            measure: local,
                            kind: HighlightKind::Added,
                            target: HighlightTarget::Beat {
                                voice: voice.voice,
                                beat: at.index,
                            },
                        });
                    }
                    BeatChange::Removed { at, .. } if old_side => {
                        out.push(PreviewHighlight {
                            measure: local,
                            kind: HighlightKind::Removed,
                            target: HighlightTarget::Beat {
                                voice: voice.voice,
                                beat: at.index,
                            },
                        });
                    }
                    BeatChange::Changed { at, beat, notes } => {
                        if !beat.is_empty() {
                            out.push(PreviewHighlight {
                                measure: local,
                                kind: mod_kind,
                                target: HighlightTarget::Beat {
                                    voice: voice.voice,
                                    beat: at.index,
                                },
                            });
                        }
                        for note in notes {
                            match note {
                                NoteChange::Added { string, .. } if !old_side => {
                                    out.push(PreviewHighlight {
                                        measure: local,
                                        kind: HighlightKind::Added,
                                        target: if *string > 0 {
                                            HighlightTarget::String {
                                                voice: voice.voice,
                                                beat: at.index,
                                                string: *string,
                                            }
                                        } else {
                                            HighlightTarget::Beat {
                                                voice: voice.voice,
                                                beat: at.index,
                                            }
                                        },
                                    });
                                }
                                NoteChange::Removed { string, .. } if old_side => {
                                    out.push(PreviewHighlight {
                                        measure: local,
                                        kind: HighlightKind::Removed,
                                        target: if *string > 0 {
                                            HighlightTarget::String {
                                                voice: voice.voice,
                                                beat: at.index,
                                                string: *string,
                                            }
                                        } else {
                                            HighlightTarget::Beat {
                                                voice: voice.voice,
                                                beat: at.index,
                                            }
                                        },
                                    });
                                }
                                NoteChange::Changed { string, .. } if *string > 0 => {
                                    out.push(PreviewHighlight {
                                        measure: local,
                                        kind: mod_kind,
                                        target: HighlightTarget::String {
                                            voice: voice.voice,
                                            beat: at.index,
                                            string: *string,
                                        },
                                    });
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out.sort_by_key(|highlight| track_rank(highlight.target));
    out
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
            let notes = fields.iter().map(field_line).collect();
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
        diff,
        &diff.old_song,
        old_track,
        old_measure,
        true,
        track,
        fonts,
        key,
        "old",
    );
    let new = side_preview(
        diff,
        new_song,
        new_track,
        new_measure,
        false,
        track,
        fonts,
        key,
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
    diff: &DiffTab,
    song: &Song,
    track: Option<usize>,
    measure: Option<usize>,
    old_side: bool,
    track_diff: Option<&TrackDiff>,
    fonts: &Fonts,
    key: PreviewKey,
    side_name: &str,
) -> SidePreview {
    let Some(track) = track else {
        return SidePreview {
            absent: Some(format!("Track not in {side_name} version")),
            context_note: None,
            range_label: String::new(),
            selected_measure: None,
            layout: None,
            highlights: Vec::new(),
        };
    };
    let count = song.measure_count();
    let Some((start, end, selected_measure)) = side_range(diff, key.bar, old_side, measure, count)
    else {
        return SidePreview {
            absent: Some(format!("No bars in {side_name} version")),
            context_note: None,
            range_label: String::new(),
            selected_measure: None,
            layout: None,
            highlights: Vec::new(),
        };
    };
    let layout = range_layout(song, track, start, end, fonts, key.width, key.notation);
    let highlights = side_highlights(track_diff, old_side, start, end);
    let context_note = measure.is_none().then(|| {
        format!("Selected bar is not in the {side_name} version; showing the bars around it.")
    });
    SidePreview {
        absent: None,
        context_note,
        range_label: range_label(start, end),
        selected_measure,
        layout: Some(layout),
        highlights,
    }
}

fn staves_for(notation: DiffNotation) -> TrackStaves {
    match notation {
        DiffNotation::Tablature => TrackStaves::TAB_ONLY,
        DiffNotation::Standard => TrackStaves::NOTATION_ONLY,
        DiffNotation::Slash => TrackStaves::SLASH_ONLY,
    }
}

/// Copies `song` down to the contiguous bars `start..=end`, with the title block cleared,
/// and lays out `track` of it in `notation` as wide as the preview.
fn range_layout(
    song: &Song,
    track: usize,
    start: usize,
    end: usize,
    fonts: &Fonts,
    width: f32,
    notation: DiffNotation,
) -> Result<Arc<Layout>, String> {
    let count = song.measure_count();
    if start > end || end >= count || track >= song.track_count() {
        return Err("the bar or track is not in this version".to_owned());
    }
    let mut copy = song.clone();
    while copy.measure_count() > end.saturating_add(1) {
        let last = copy.measure_count().saturating_sub(1);
        let _ = copy
            .delete_measure(MeasureIndex::new(last))
            .map_err(|error| error.to_string())?;
    }
    for _ in 0..start {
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
        ignore_bars_per_system: true,
        notation: true,
        track_staves: vec![(TrackIndex::new(track), staves_for(notation))],
        ..LayoutOptions::default()
    };
    gscore_layout::layout_track(&copy, TrackIndex::new(track), &options, fonts)
        .map(Arc::new)
        .map_err(|error| error.to_string())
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

/// The readable lines of a bar's beat and note changes (also used by the change list).
pub(super) fn change_lines(bar: &BarDiff) -> Vec<String> {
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

/// Draws the chosen bar's heading, notation switcher, old/new previews and change lines.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &mut DiffTab,
    new_song: &Song,
    fonts: Option<&Fonts>,
    palette: &Theme,
    music: MusicFontChoice,
) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                if let Some(fonts) = fonts {
                    ensure_preview(diff, new_song, fonts, ui.available_width());
                }
                let heading = diff
                    .preview
                    .as_ref()
                    .map(|preview| (preview.heading.clone(), preview.track_title.clone()));
                if let Some((heading, track_title)) = heading {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(heading).size(18.0).strong());
                        ui.add_space(8.0);
                        ui.label(RichText::new(track_title).size(13.0));
                    });
                }
                let preview_notes = diff
                    .preview
                    .as_ref()
                    .map(|preview| preview.track_notes.clone())
                    .unwrap_or_default();
                for note in preview_notes {
                    ui.label(RichText::new(format!("\u{2022} {note}")).weak());
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Notation:").weak());
                    for notation in DiffNotation::ALL {
                        let selected = diff.notation == notation;
                        if ui.selectable_label(selected, notation.label()).clicked() && !selected {
                            diff.notation = notation;
                            diff.preview = None;
                        }
                    }
                });
                if let Some(fonts) = fonts
                    && diff.preview.is_none()
                {
                    ensure_preview(diff, new_song, fonts, ui.available_width());
                }
                if fonts.is_none() {
                    ui.label("The music font could not be loaded.");
                    return;
                }
                let Some(preview) = diff.preview.as_ref() else {
                    return;
                };
                ui.add_space(4.0);
                side_section(ui, "Old", &diff.labels.0, &preview.old, palette, music);
                ui.add_space(4.0);
                side_section(ui, "New", &diff.labels.1, &preview.new, palette, music);
                if !preview.header_changes.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Bar changes").strong());
                    for line in &preview.header_changes {
                        ui.label(format!("\u{2022} {line}"));
                    }
                }
                if !preview.beat_changes.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Beat and note changes").strong());
                    for line in &preview.beat_changes {
                        ui.label(format!("\u{2022} {line}"));
                    }
                }
                if preview.header_changes.is_empty()
                    && preview.beat_changes.is_empty()
                    && preview.unchanged
                {
                    ui.add_space(8.0);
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
    let title = if preview.range_label.is_empty() {
        format!("{side} \u{2014} {label}")
    } else {
        format!("{side} \u{2014} {label} \u{00b7} {}", preview.range_label)
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
    });
    if let Some(note) = &preview.context_note {
        ui.label(RichText::new(note).weak());
    }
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
    if let Some(local) = preview.selected_measure
        && let Some(r) = layout.places.measure_rect(MeasureIndex::new(local))
    {
        let r = to_screen(r);
        clip.rect_filled(r, 2.0, tokens.accent.gamma_multiply(0.06));
        clip.rect_stroke(
            r,
            2.0,
            Stroke::new(1.2, tokens.accent),
            egui::StrokeKind::Inside,
        );
    }
    for highlight in &preview.highlights {
        let local = MeasureIndex::new(highlight.measure);
        let rect = match highlight.target {
            HighlightTarget::Bar => layout.places.measure_rect(local),
            HighlightTarget::Beat { voice, beat } => {
                layout
                    .places
                    .column_rect(local, VoiceIndex::new(voice), BeatIndex::new(beat))
            }
            HighlightTarget::String {
                voice,
                beat,
                string,
            } => layout.places.cursor_rect(
                local,
                VoiceIndex::new(voice),
                BeatIndex::new(beat),
                string,
            ),
        };
        let Some(rect) = rect else {
            continue;
        };
        let color = highlight.kind.color();
        let (alpha, width) = match highlight.target {
            HighlightTarget::Bar => (0.10, 1.0),
            HighlightTarget::Beat { .. } => (0.24, 1.4),
            HighlightTarget::String { .. } => (0.48, 1.8),
        };
        let r = to_screen(rect);
        clip.rect_filled(r, 2.0, color.gamma_multiply(alpha));
        clip.rect_stroke(r, 2.0, Stroke::new(width, color), egui::StrokeKind::Inside);
    }
}
