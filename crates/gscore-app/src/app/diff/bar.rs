//! The chosen bar shown old and new, one above the other, with one bar of context on
//! either side. Changes are highlighted like a code diff: removals red, additions green,
//! modifications darker red (old value) and darker green (new value). The staves shown
//! (standard notation, tablature, slash notation) are switched on and off in the header.

use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea, Stroke};
use gscore_layout::{Fonts, Layout, MusicFontChoice, Theme};
use gscore_model::diff::{BarDiff, BarPair, BeatChange, NoteChange, TrackDiff};
use gscore_model::{
    BeatIndex, BeatPosition, InstrumentSymbol, MeasureIndex, Song, StaffIndex, TrackIndex,
    TrackStaves, VoiceIndex,
};

use super::{DiffTab, field_line, pair_measures};
use crate::app::bar_preview::{
    self, Frame, HighlightTarget, Look, PlaybackCursor, ROOMY, content_span, range_layout,
    width_key,
};
use crate::app::icons::{self, Icon};
use crate::app::style;

/// Bright green of an addition.
const ADDED: Color32 = Color32::from_rgb(0x2D, 0xA4, 0x4E);
/// Bright red of a removal.
const REMOVED: Color32 = Color32::from_rgb(0xD1, 0x3A, 0x43);
/// Darker red of the old value of a modification.
const MODIFIED_OLD: Color32 = Color32::from_rgb(0x9A, 0x2A, 0x33);
/// Darker green of the new value of a modification.
const MODIFIED_NEW: Color32 = Color32::from_rgb(0x1F, 0x78, 0x3D);

/// The cache key of a bar preview: chosen bar, chosen track, width and staves.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewKey {
    bar: usize,
    track: usize,
    width: f32,
    staves: TrackStaves,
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
    /// How far up and down the layout draws, in staff spaces.
    pub(super) span: Option<(f32, f32)>,
    /// The track and the bars shown (`start..=end` of this side's song), for playing them.
    pub(super) bars: Option<(usize, usize, usize)>,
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
    /// How much larger than the score's zoom the bars are drawn: [`ROOMY`] when both sides
    /// still fit on one line at that size, else 1.
    pub(super) scale: f32,
}

/// Builds the preview for the chosen bar and track when it is not cached.
pub(super) fn ensure_preview(diff: &mut DiffTab, new_song: &Song, fonts: &Fonts, width: f32) {
    let key = PreviewKey {
        bar: diff.selected_bar,
        track: diff.selected_track,
        width: width_key(width),
        staves: diff.staves,
    };
    if diff
        .preview
        .as_ref()
        .is_some_and(|preview| preview.key == key)
    {
        return;
    }
    // Larger first; back to the zoom's size when that would break a side onto two lines.
    let roomy = PreviewKey {
        width: width_key(width / ROOMY),
        ..key
    };
    let mut preview = build_preview(diff, new_song, fonts, roomy);
    let lines = |side: &SidePreview| match &side.layout {
        Some(Ok(layout)) => layout.places.systems.len(),
        _ => 1,
    };
    if lines(&preview.old) > 1 || lines(&preview.new) > 1 {
        preview = build_preview(diff, new_song, fonts, key);
        preview.scale = 1.0;
    } else {
        preview.scale = ROOMY;
    }
    // Cached under the width asked for, whichever was built.
    preview.key = key;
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
        let start = measure.saturating_sub(2);
        let end = measure.saturating_add(2).min(last);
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
        HighlightTarget::Beat { .. }
        | HighlightTarget::BeatText { .. }
        | HighlightTarget::Lyrics => 1,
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
    staves: TrackStaves,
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
                        let text_changed = beat.iter().any(|field| field.what == "text");
                        let other_beat_changed = beat.iter().any(|field| field.what != "text");
                        if other_beat_changed {
                            out.push(PreviewHighlight {
                                measure: local,
                                kind: mod_kind,
                                target: HighlightTarget::Beat {
                                    voice: voice.voice,
                                    beat: at.index,
                                },
                            });
                        }
                        if text_changed {
                            out.push(PreviewHighlight {
                                measure: local,
                                kind: mod_kind,
                                target: HighlightTarget::BeatText {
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
    // A note's box sits on its tab string; every changed note's beat is framed as well,
    // over all the staves shown (standard and slash notation have no strings to box).
    let columns: Vec<PreviewHighlight> = out
        .iter()
        .filter_map(|highlight| match highlight.target {
            HighlightTarget::String { voice, beat, .. } => Some(PreviewHighlight {
                measure: highlight.measure,
                kind: highlight.kind,
                target: HighlightTarget::Beat { voice, beat },
            }),
            HighlightTarget::Bar
            | HighlightTarget::Beat { .. }
            | HighlightTarget::BeatText { .. }
            | HighlightTarget::Lyrics => None,
        })
        .collect();
    if !staves.tablature() {
        out.retain(|highlight| !matches!(highlight.target, HighlightTarget::String { .. }));
    }
    for column in columns {
        if !out.contains(&column) {
            out.push(column);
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
    // A whole bar added or removed is one line, not one per note and header field.
    let whole = match pair {
        Some(BarPair::Inserted { .. }) => Some("Bar added"),
        Some(BarPair::Removed { .. }) => Some("Bar removed"),
        _ => None,
    };
    let beat_changes: Vec<String> = match whole {
        Some(line) => vec![line.to_owned()],
        None => bar_diff
            .map(|bar| {
                change_lines(bar)
                    .into_iter()
                    .map(|line| line.text)
                    .collect()
            })
            .unwrap_or_default(),
    };
    let header_changes = if whole.is_some() {
        Vec::new()
    } else {
        diff.song_diff
            .headers
            .iter()
            .filter(|header| {
                header.old == old_measure && header.new == new_measure && !header.fields.is_empty()
            })
            .flat_map(|header| header.fields.iter().map(field_line))
            .collect::<Vec<_>>()
    };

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
        scale: 1.0,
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
            span: None,
            bars: None,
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
            span: None,
            bars: None,
        };
    };
    let layout = range_layout(song, track, start, end, fonts, key.width, key.staves);
    // A bar only this side has (removed on the old side, added on the new) is framed whole.
    let whole_bars: Vec<usize> = (start..=end)
        .filter(|&measure| {
            diff.song_diff.bars.iter().any(|pair| match *pair {
                BarPair::Removed { old } => old_side && old == measure,
                BarPair::Inserted { new } => !old_side && new == measure,
                BarPair::Same { .. } | BarPair::Changed { .. } => false,
            })
        })
        .collect();
    let mut highlights: Vec<PreviewHighlight> =
        side_highlights(track_diff, old_side, start, end, key.staves)
            .into_iter()
            .filter(|highlight| !whole_bars.contains(&start.saturating_add(highlight.measure)))
            .collect();
    for measure in &whole_bars {
        highlights.push(PreviewHighlight {
            measure: measure.saturating_sub(start),
            kind: if old_side {
                HighlightKind::Removed
            } else {
                HighlightKind::Added
            },
            target: HighlightTarget::Bar,
        });
    }
    let span = layout
        .as_ref()
        .ok()
        .and_then(|layout| content_span(layout, fonts));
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
        span,
        bars: Some((track, start, end)),
    }
}

/// Whether a change line adds, removes or changes something (its colour and its count:
/// GitHub counts a changed line as one removed and one added).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum LineKind {
    /// Something new: counts +1.
    Added,
    /// Something gone: counts −1.
    Removed,
    /// Something different: counts −1 and +1.
    Changed,
}

/// One readable line of a bar's changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct ChangeLine {
    /// What the line does.
    pub(in crate::app) kind: LineKind,
    /// The text.
    pub(in crate::app) text: String,
}

impl ChangeLine {
    pub(in crate::app) fn new(kind: LineKind, text: String) -> Self {
        ChangeLine { kind, text }
    }
}

fn note_line(prefix: &str, change: &NoteChange) -> Vec<ChangeLine> {
    let named = |string: &u8, description: &String| {
        if description.is_empty() {
            format!("string {string}")
        } else {
            description.clone()
        }
    };
    match change {
        NoteChange::Added {
            string,
            description,
            ..
        } => vec![ChangeLine::new(
            LineKind::Added,
            format!("{prefix}note added: {}", named(string, description)),
        )],
        NoteChange::Removed {
            string,
            description,
            ..
        } => vec![ChangeLine::new(
            LineKind::Removed,
            format!("{prefix}note removed: {}", named(string, description)),
        )],
        NoteChange::Changed { string, fields } => fields
            .iter()
            .map(|field| {
                ChangeLine::new(
                    LineKind::Changed,
                    format!("{prefix}string {string}: {}", field_line(field)),
                )
            })
            .collect(),
    }
}

/// The readable lines of a bar's beat and note changes (also used by the change list and
/// the +/− counts).
pub(in crate::app) fn change_lines(bar: &BarDiff) -> Vec<ChangeLine> {
    let mut lines = Vec::new();
    if let Some((old, new)) = bar.simile {
        lines.push(match (old, new) {
            (None, Some(mark)) => {
                ChangeLine::new(LineKind::Added, format!("The bar {}", mark.describe()))
            }
            (Some(mark), None) => ChangeLine::new(
                LineKind::Removed,
                format!("The bar no longer {}", mark.describe()),
            ),
            (old, new) => ChangeLine::new(
                LineKind::Changed,
                format!(
                    "Bar repeat: {} \u{2192} {}",
                    old.map_or("none", gscore_model::SimileMark::describe),
                    new.map_or("none", gscore_model::SimileMark::describe)
                ),
            ),
        });
    }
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
                    let prefix = format!("{voice_prefix}Beat {}: ", at.index.saturating_add(1));
                    lines.push(ChangeLine::new(
                        LineKind::Added,
                        format!("{prefix}added {description}"),
                    ));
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
                    let prefix = format!("{voice_prefix}Beat {}: ", at.index.saturating_add(1));
                    lines.push(ChangeLine::new(
                        LineKind::Removed,
                        format!("{prefix}removed {description}"),
                    ));
                    for note in notes {
                        lines.extend(note_line(&prefix, note));
                    }
                }
                BeatChange::Changed { at, beat, notes } => {
                    let prefix = format!("{voice_prefix}Beat {}: ", at.index.saturating_add(1));
                    for field in beat {
                        lines.push(ChangeLine::new(
                            LineKind::Changed,
                            format!("{prefix}{}", field_line(field)),
                        ));
                    }
                    for note in notes {
                        lines.extend(note_line(&prefix, note));
                    }
                    if beat.is_empty() && notes.is_empty() {
                        lines.push(ChangeLine::new(
                            LineKind::Changed,
                            format!("{prefix}changed"),
                        ));
                    }
                }
            }
        }
    }
    if bar.rhythm_changed {
        lines.push(ChangeLine::new(
            LineKind::Changed,
            "Rhythm changed".to_owned(),
        ));
    }
    lines
}

/// Draws the chosen bar's heading, notation switcher, old/new previews and change lines.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &mut DiffTab,
    new_song: &Song,
    fonts: Option<&Fonts>,
    palette: &Theme,
    music: MusicFontChoice,
    zoom: f32,
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) -> Option<BarPlay> {
    let mut play = None;
    let sounding = diff.playing;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                // Laid out for the width at 100 %, drawn at the zoom: zoomed in, the notes
                // grow and fewer bars fit across.
                if let Some(fonts) = fonts {
                    ensure_preview(diff, new_song, fonts, ui.available_width() / zoom);
                }
                let heading = diff
                    .preview
                    .as_ref()
                    .map(|preview| (preview.heading.clone(), preview.track_title.clone()));
                if let Some((heading, track_title)) = heading {
                    ui.horizontal(|ui| {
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
                if fonts.is_none() {
                    ui.label("The music font could not be loaded.");
                    return;
                }
                let with_band = diff.with_band;
                let old_symbols = crate::app::instrument::song_symbols(&diff.old_song);
                let new_symbols = crate::app::instrument::song_symbols(new_song);
                let Some(preview) = diff.preview.as_ref() else {
                    return;
                };
                let side_cursor = |old: bool, shown: &SidePreview| -> Option<PlaybackCursor> {
                    if diff.playing != Some(old) {
                        return None;
                    }
                    let (sequence, tick) = playback?;
                    let playing = diff.playing_bars.as_ref()?;
                    let (track, start, end) = shown.bars?;
                    if playing.old != old
                        || playing.track != track
                        || playing.start != start
                        || playing.end != end
                    {
                        return None;
                    }
                    playback_cursor(sequence, &playing.song, track, tick, flowing)
                };
                let cursors = [
                    side_cursor(true, &preview.old),
                    side_cursor(false, &preview.new),
                ];
                ui.add_space(4.0);
                let look = (palette, music, zoom * preview.scale, fonts);
                let mut band = false;
                for (old, side, label, shown, symbols, cursor) in [
                    (
                        true,
                        "Old",
                        &diff.labels.0,
                        &preview.old,
                        &old_symbols,
                        cursors[0],
                    ),
                    (
                        false,
                        "New",
                        &diff.labels.1,
                        &preview.new,
                        &new_symbols,
                        cursors[1],
                    ),
                ] {
                    let playing = sounding == Some(old);
                    let clicked = side_section(
                        ui,
                        side,
                        label,
                        shown,
                        (playing, with_band),
                        symbols,
                        cursor,
                        look,
                    );
                    if clicked.play {
                        play = Some(if playing {
                            BarPlay::Stop
                        } else {
                            BarPlay::Play { old }
                        });
                    }
                    band |= clicked.band;
                    if old {
                        ui.add_space(4.0);
                    }
                }
                if band {
                    diff.with_band = !diff.with_band;
                }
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
    play
}

/// What a side's play button asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarPlay {
    /// Play the bars the old (`true`) or new side shows.
    Play { old: bool },
    /// Stop the bars playing.
    Stop,
}

/// What was clicked in a side's title row.
#[derive(Debug, Default)]
struct SideClicks {
    /// The play button (or, while this side plays, stop).
    play: bool,
    /// The "With band" toggle.
    band: bool,
}

/// One side's title (with its play button and the "With band" toggle), then its bars.
/// `playing`: this side's bars play; `with_band`: every track plays.
#[allow(clippy::too_many_arguments)]
fn side_section(
    ui: &mut egui::Ui,
    side: &str,
    label: &str,
    preview: &SidePreview,
    (playing, with_band): (bool, bool),
    symbols: &[InstrumentSymbol],
    cursor: Option<PlaybackCursor>,
    (palette, music, zoom, fonts): (&Theme, MusicFontChoice, f32, Option<&Fonts>),
) -> SideClicks {
    let mut clicked = SideClicks::default();
    let title = if preview.range_label.is_empty() {
        format!("{side} \u{2014} {label}")
    } else {
        format!("{side} \u{2014} {label} \u{00b7} {}", preview.range_label)
    };
    ui.horizontal(|ui| {
        if preview.bars.is_some() {
            let (icon, text, tip) = if playing {
                (
                    Icon::Stop,
                    format!("Stop {side}"),
                    "Stop playing these bars".to_owned(),
                )
            } else {
                (
                    Icon::Play,
                    format!("Play {side}"),
                    format!(
                        "Play these bars as the {} version has them",
                        side.to_lowercase()
                    ),
                )
            };
            clicked.play = icons::toolbar_button(ui, icon, &text, &tip).clicked();
            clicked.band = icons::band_toggle(
                ui,
                symbols,
                &format!("With band ({side})"),
                "With band: play every track at these bars, not only the one shown",
                with_band,
            )
            .clicked();
        }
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
        return clicked;
    }
    let Some(result) = &preview.layout else {
        return clicked;
    };
    let layout = match result {
        Ok(layout) => layout,
        Err(error) => {
            ui.label(format!("The bar could not be drawn: {error}"));
            return clicked;
        }
    };
    let frames: Vec<Frame> = preview
        .highlights
        .iter()
        .map(|highlight| {
            let wash = Frame::wash(highlight.measure, highlight.target, highlight.kind.color());
            // A bar added or removed whole is framed plainly in its colour.
            if highlight.target == HighlightTarget::Bar
                && matches!(
                    highlight.kind,
                    HighlightKind::Added | HighlightKind::Removed
                )
            {
                Frame {
                    fill: 0.08,
                    edge: 1.0,
                    width: 2.0,
                    ..wash
                }
            } else {
                wash
            }
        })
        .collect();
    let look = Look {
        palette,
        music,
        zoom,
        fonts,
    };
    let _ = bar_preview::paint(
        ui,
        &format!("{side} bar preview"),
        layout,
        preview.span,
        preview.selected_measure,
        &frames,
        cursor,
        look,
    );
    clicked
}

/// Where `tick` of a playing excerpt (`sequence`, made from `song`, the playing side's
/// bars cut down to the preview's range) is in the preview's local measures and beats.
pub(super) fn playback_cursor(
    sequence: &gscore_play::Sequence,
    song: &Song,
    track: usize,
    tick: u64,
    flowing: bool,
) -> Option<PlaybackCursor> {
    let at = BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let span = sequence.beat_span_at(song, at, tick)?;
    let next_measure = sequence.measure_at(span.end).map(|next| next.measure.get());
    Some(PlaybackCursor {
        measure: span.at.measure.get(),
        voice: span.at.voice.get(),
        beat: span.at.beat.get(),
        progress: if flowing { span.progress(tick) } else { 0.0 },
        next_measure,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use gscore_model::testing::{self, TestNote};
    use gscore_model::{
        BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, TrackStaves, VoiceIndex,
    };

    use gscore_play::Sequence;

    use super::{HighlightTarget, playback_cursor, side_highlights};

    #[test]
    fn a_beat_text_change_frames_the_text_not_the_notes() {
        let before = testing::song_with_notes(&[
            (4, &[TestNote::new(1, 5)]),
            (4, &[TestNote::new(1, 5)]),
            (4, &[]),
            (4, &[]),
        ])
        .unwrap();
        let mut after = before.clone();
        let at = BeatPosition {
            staff: StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let _ = after.set_beat_text(at, "Tied note").unwrap();
        let diff = gscore_model::diff::diff(&before, &after);
        let track = diff.tracks.first().unwrap();
        let highlights = side_highlights(Some(track), false, 0, 0, TrackStaves::default());
        assert!(
            highlights.iter().any(
                |highlight| highlight.target == HighlightTarget::BeatText { voice: 0, beat: 0 }
            ),
            "{highlights:?}"
        );
        assert!(
            !highlights
                .iter()
                .any(|highlight| matches!(highlight.target, HighlightTarget::Beat { .. })),
            "the notes did not change: {highlights:?}"
        );
    }

    #[test]
    fn the_playback_cursor_follows_the_playing_measure_and_beat() {
        let song = testing::song(&[testing::GUITAR_6], 3).unwrap();
        let sequence = Sequence::new(&song, Some(&[TrackIndex::new(0)])).unwrap();
        let at = |measure: usize| BeatPosition {
            staff: StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(measure),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let second = sequence.tick_of(&song, at(1)).unwrap();
        let cursor = playback_cursor(&sequence, &song, 0, second, true).unwrap();
        assert_eq!((cursor.measure, cursor.beat), (1, 0));
        assert!(cursor.progress.abs() < 1e-3);
        let span = sequence.beat_span_at(&song, at(1), second).unwrap();
        let later = second + (span.end - span.start) / 2;
        let cursor = playback_cursor(&sequence, &song, 0, later, true).unwrap();
        assert_eq!(cursor.measure, 1);
        assert!((cursor.progress - 0.5).abs() < 1e-2, "{}", cursor.progress);
        let steady = playback_cursor(&sequence, &song, 0, later, false).unwrap();
        assert_eq!(
            steady.progress, 0.0,
            "without a flowing cursor it holds on the beat"
        );
        // On a measure's last beat the next measure is the one glided to.
        let last = BeatPosition {
            beat: BeatIndex::new(3),
            ..at(1)
        };
        let tick = sequence.tick_of(&song, last).unwrap();
        let cursor = playback_cursor(&sequence, &song, 0, tick, true).unwrap();
        assert_eq!((cursor.measure, cursor.beat), (1, 3));
        assert_eq!(cursor.next_measure, Some(2));
    }
}
