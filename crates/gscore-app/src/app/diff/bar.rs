//! The chosen bar shown old and new, one above the other, with one bar of context on
//! either side. Changes are highlighted like a code diff: removals red, additions green,
//! modifications darker red (old value) and darker green (new value). The staves shown
//! (standard notation, tablature, slash notation) are switched on and off in the header.

use std::collections::BTreeSet;
use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea, Stroke};
use gscore_layout::{Fonts, Layout, MusicFontChoice, Theme};
use gscore_model::diff::{
    BarDiff, BarPair, BeatChange, FieldChange, HeaderChange, NoteChange, SongDiff, TrackDiff,
};
use gscore_model::{InstrumentSymbol, Song, TrackIndex, TrackStaves};

use super::{DiffTab, field_line, pair_measures};
use crate::app::bar_preview::{
    self, BarSign, Frame, HighlightTarget, Look, PlaybackCursor, ROOMY, Spot, content_span,
    playback_cursor, range_layout, width_key,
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

/// The contiguous range of bars to show on a side: two before and two after the chosen
/// bar, or two bars either side of the insertion/removal gap when the chosen bar does not
/// exist on this side. Returns `(start, end, local_selected)`.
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
            let start = previous.min(next).saturating_sub(1);
            let end = previous.max(next).saturating_add(1).min(last);
            Some((start, end, None))
        }
        (Some(previous), None) => Some((previous.saturating_sub(2), previous, None)),
        (None, Some(next)) => Some((next, next.saturating_add(2).min(last), None)),
        (None, None) => None,
    }
}

fn track_rank(target: HighlightTarget) -> u8 {
    match target {
        HighlightTarget::Bar => 0,
        HighlightTarget::Beat { .. }
        | HighlightTarget::BeatText { .. }
        | HighlightTarget::Lyrics
        | HighlightTarget::Sign(_) => 1,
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
        if let Some((old, new)) = bar.simile {
            let (own, other) = if old_side { (old, new) } else { (new, old) };
            if own.is_some() {
                out.push(PreviewHighlight {
                    measure: local,
                    kind: side_kind(old_side, other.is_some()),
                    target: HighlightTarget::Bar,
                });
            }
        }
        if bar.rhythm_changed || bar.clef.is_some() {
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
                        let (text, other): (Vec<_>, Vec<_>) =
                            beat.iter().partition(|field| field.what == "text");
                        if let Some(kind) = fields_kind(&other, old_side) {
                            out.push(PreviewHighlight {
                                measure: local,
                                kind,
                                target: HighlightTarget::Beat {
                                    voice: voice.voice,
                                    beat: at.index,
                                },
                            });
                        }
                        if let Some(kind) = fields_kind(&text, old_side) {
                            out.push(PreviewHighlight {
                                measure: local,
                                kind,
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
                                NoteChange::Changed { string, fields } if *string > 0 => {
                                    let fields: Vec<_> = fields.iter().collect();
                                    let Some(kind) = fields_kind(&fields, old_side) else {
                                        continue;
                                    };
                                    out.push(PreviewHighlight {
                                        measure: local,
                                        kind,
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
            | HighlightTarget::Lyrics
            | HighlightTarget::Sign(_) => None,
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

/// What `diff` changed in bar `bar` of its old or new side, framed in the preview's bar
/// `local`: the signs of the bar and the beats and notes of that side's track `track`, as the
/// diff frames them (red what the new side dropped, green what it added).
pub(in crate::app) fn change_frames(
    diff: &SongDiff,
    old_side: bool,
    track: Option<usize>,
    bar: usize,
    local: usize,
    staves: TrackStaves,
) -> Vec<Frame> {
    let whole = if old_side {
        (BarPair::Removed { old: bar }, REMOVED)
    } else {
        (BarPair::Inserted { new: bar }, ADDED)
    };
    if diff.bars.iter().any(|pair| *pair == whole.0) {
        return vec![Frame::wash(local, HighlightTarget::Bar, whole.1)];
    }
    let track = diff.tracks.iter().find(|entry| match entry {
        TrackDiff::Matched { old, new, .. } => Some(if old_side { *old } else { *new }) == track,
        _ => false,
    });
    side_highlights(track, old_side, bar, bar, staves)
        .into_iter()
        .chain(sound_highlights(track, old_side, bar, bar))
        .chain(sign_highlights(&diff.headers, old_side, bar, bar))
        .map(|highlight| Frame::wash(local, highlight.target, highlight.kind.color()))
        .collect()
}

/// The highlight of something one side has: `in_other` tells whether the other side has it
/// too, only different.
fn side_kind(old_side: bool, in_other: bool) -> HighlightKind {
    match (old_side, in_other) {
        (true, false) => HighlightKind::Removed,
        (false, false) => HighlightKind::Added,
        (true, true) => HighlightKind::ModifiedOld,
        (false, true) => HighlightKind::ModifiedNew,
    }
}

/// Whether the field `what` that reads `text` is there at all. A person's own words are
/// taken as they are: a section can be called "no".
fn is_set(what: &str, text: &str) -> bool {
    text != "nothing" && (matches!(what, "section" | "text") || !matches!(text, "no" | "none"))
}

/// The highlight of one side of a beat or a note whose `fields` changed: added when all of
/// them were only added, removed when all were removed (each framed only on the side that
/// has them), else changed. `None`: nothing to frame on this side.
fn fields_kind(fields: &[&FieldChange], old_side: bool) -> Option<HighlightKind> {
    if fields.is_empty() {
        return None;
    }
    // A rest that became a note, or the other way round, is a change, not an addition.
    let one_sided = |own_new: bool| {
        fields.iter().all(|field| {
            let (own, other) = if own_new {
                (&field.after, &field.before)
            } else {
                (&field.before, &field.after)
            };
            field.what != "rest" && is_set(field.what, own) && !is_set(field.what, other)
        })
    };
    match (one_sided(true), one_sided(false)) {
        (true, _) => (!old_side).then_some(HighlightKind::Added),
        (_, true) => old_side.then_some(HighlightKind::Removed),
        _ => Some(side_kind(old_side, true)),
    }
}

/// The sound switches of the bars `start..=end` of one side of `track` that changed.
fn sound_highlights(
    track: Option<&TrackDiff>,
    old_side: bool,
    start: usize,
    end: usize,
) -> Vec<PreviewHighlight> {
    let Some(TrackDiff::Matched { sound_changes, .. }) = track else {
        return Vec::new();
    };
    sound_changes
        .iter()
        .filter(|change| change.what == "sound")
        .filter_map(|change| {
            let (bar, own, other) = if old_side {
                (change.old_bar, &change.before, &change.after)
            } else {
                (change.new_bar, &change.after, &change.before)
            };
            let measure = bar.filter(|bar| own.is_some() && (start..=end).contains(bar))?;
            let position = (change.position.clamp(0.0, 1.0) * 1000.0).round() as u16;
            Some(PreviewHighlight {
                measure: measure.saturating_sub(start),
                kind: side_kind(old_side, other.is_some()),
                target: HighlightTarget::Sign(BarSign::Sound(position)),
            })
        })
        .collect()
}

/// The signs of the bars `start..=end` of one side that changed: a section, a tempo, a
/// repeat. A sign only this side has is added or removed, else it is a changed one.
fn sign_highlights(
    headers: &[HeaderChange],
    old_side: bool,
    start: usize,
    end: usize,
) -> Vec<PreviewHighlight> {
    let mut out = Vec::new();
    for header in headers {
        let measure = if old_side { header.old } else { header.new };
        let Some(measure) = measure.filter(|measure| (start..=end).contains(measure)) else {
            continue;
        };
        for field in &header.fields {
            let (own, other) = if old_side {
                (&field.before, &field.after)
            } else {
                (&field.after, &field.before)
            };
            for (sign, in_other) in signs(field.what, own, other) {
                out.push(PreviewHighlight {
                    measure: measure.saturating_sub(start),
                    kind: side_kind(old_side, in_other),
                    target: HighlightTarget::Sign(sign),
                });
            }
        }
    }
    out
}

/// The signs that the header field `what` puts at a bar where it reads `own`, each with
/// whether the other side, where it reads `other`, has one there too.
fn signs(what: &str, own: &str, other: &str) -> Vec<(BarSign, bool)> {
    let sign = match what {
        "section" => BarSign::Section,
        "tempo change" => BarSign::Tempo,
        "key signature" => BarSign::Key,
        "time signature" => BarSign::Time,
        "directions" => BarSign::Directions,
        "feel" => BarSign::Feel,
        "fermata" => BarSign::Fermata,
        "free time" => BarSign::FreeTime,
        "double bar" => BarSign::End,
        // One field for the signs at both bar lines and the ending's bracket.
        "repeat" => {
            let part = |text: &str, name: &str| {
                let at = text.find(name)?;
                let rest = text.get(at..)?;
                // An ending's numbers have commas of their own; it is the last part.
                let part = if name == "ending" {
                    rest
                } else {
                    rest.split(", end").next()?
                };
                Some(part.to_owned())
            };
            return [
                ("start repeat", BarSign::Start),
                ("end repeat", BarSign::End),
                ("ending", BarSign::Ending),
            ]
            .into_iter()
            .filter_map(|(name, sign)| {
                let (mine, theirs) = (part(own, name)?, part(other, name));
                (theirs.as_ref() != Some(&mine)).then_some((sign, theirs.is_some()))
            })
            .collect();
        }
        _ => return Vec::new(),
    };
    if is_set(what, own) {
        vec![(sign, is_set(what, other))]
    } else {
        Vec::new()
    }
}

fn build_preview(diff: &DiffTab, new_song: &Song, fonts: &Fonts, key: PreviewKey) -> BarPreview {
    let pair = diff.pair(diff.selected_bar);
    let (old_measure, new_measure) = pair.map(pair_measures).unwrap_or((None, None));
    let track = diff.song_diff.tracks.get(diff.selected_track);
    let (old_track, new_track, track_title) = match track {
        Some(TrackDiff::Matched {
            old, new, renamed, ..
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
            (Some(*old), Some(*new), title)
        }
        Some(TrackDiff::Added { new, name, .. }) => {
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
            )
        }
        Some(TrackDiff::Removed { old, name, .. }) => {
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
            )
        }
        None => (None, None, "No track".to_owned()),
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
        && beat_changes.is_empty();
    BarPreview {
        key,
        heading: bar_heading(pair),
        track_title,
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
            .chain(sound_highlights(track_diff, old_side, start, end))
            .chain(sign_highlights(
                &diff.song_diff.headers,
                old_side,
                start,
                end,
            ))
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

/// Where a change of a bar is: its voice, beat and, for a note, its string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    voice: usize,
    beat: usize,
    string: Option<u8>,
}

/// One change of a bar: what it does, where, and its text without the place.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    kind: LineKind,
    place: Option<Place>,
    text: String,
}

/// The changes of the note `change` at `place`.
fn note_changes(out: &mut Vec<Change>, place: Place, change: &NoteChange) {
    let named = |string: &u8, description: &String| {
        if description.is_empty() {
            format!("string {string}")
        } else {
            description.clone()
        }
    };
    let mut push = |kind, string, text| {
        let place = Some(Place { string, ..place });
        out.push(Change { kind, place, text });
    };
    match change {
        NoteChange::Added {
            string,
            description,
            ..
        } => push(
            LineKind::Added,
            None,
            format!("note added: {}", named(string, description)),
        ),
        NoteChange::Removed {
            string,
            description,
            ..
        } => push(
            LineKind::Removed,
            None,
            format!("note removed: {}", named(string, description)),
        ),
        NoteChange::Changed { string, fields } => {
            for field in fields {
                push(LineKind::Changed, Some(*string), field_line(field));
            }
        }
    }
}

/// Every single change of a bar, beat by beat and note by note.
fn single_changes(bar: &BarDiff) -> Vec<Change> {
    let mut out = Vec::new();
    let whole = |kind, text| Change {
        kind,
        place: None,
        text,
    };
    if let Some((old, new)) = bar.simile {
        out.push(match (old, new) {
            (None, Some(mark)) => whole(LineKind::Added, format!("The bar {}", mark.describe())),
            (Some(mark), None) => whole(
                LineKind::Removed,
                format!("The bar no longer {}", mark.describe()),
            ),
            (old, new) => whole(
                LineKind::Changed,
                format!(
                    "Bar repeat: {} \u{2192} {}",
                    old.map_or("none", gscore_model::SimileMark::describe),
                    new.map_or("none", gscore_model::SimileMark::describe)
                ),
            ),
        });
    }
    if let Some((old, new)) = bar.clef {
        out.push(whole(
            LineKind::Changed,
            format!("Clef: {} \u{2192} {}", old.label(), new.label()),
        ));
    }
    for voice in &bar.voices {
        for change in &voice.beats {
            let place = Place {
                voice: voice.voice,
                beat: change.at().index,
                string: None,
            };
            let at_beat = |kind, text| Change {
                kind,
                place: Some(place),
                text,
            };
            let notes = match change {
                BeatChange::Added {
                    description, notes, ..
                } => {
                    out.push(at_beat(LineKind::Added, format!("added {description}")));
                    notes
                }
                BeatChange::Removed {
                    description, notes, ..
                } => {
                    out.push(at_beat(LineKind::Removed, format!("removed {description}")));
                    notes
                }
                BeatChange::Changed { beat, notes, .. } => {
                    for field in beat {
                        out.push(at_beat(LineKind::Changed, field_line(field)));
                    }
                    if beat.is_empty() && notes.is_empty() {
                        out.push(at_beat(LineKind::Changed, "changed".to_owned()));
                    }
                    notes
                }
            };
            for note in notes {
                note_changes(&mut out, place, note);
            }
        }
    }
    if bar.rhythm_changed {
        out.push(whole(LineKind::Changed, "Rhythm changed".to_owned()));
    }
    out
}

/// What each single change of a bar does, for the +/− counts: a change of 24 notes counts
/// 24 times, although [`change_lines`] tells it in one line.
pub(super) fn change_kinds(bar: &BarDiff) -> impl Iterator<Item = LineKind> {
    single_changes(bar).into_iter().map(|change| change.kind)
}

/// Numbers as a person writes them: "1–4, 7".
fn ranges(numbers: &BTreeSet<usize>) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &number in numbers {
        match runs.last_mut() {
            Some((_, last)) if last.saturating_add(1) == number => *last = number,
            _ => runs.push((number, number)),
        }
    }
    let texts = runs.into_iter().map(|(first, last)| {
        if first == last {
            first.to_string()
        } else {
            format!("{first}\u{2013}{last}")
        }
    });
    texts.collect::<Vec<_>>().join(", ")
}

/// The places of one voice as a line starts with them: "Beats 1–4, strings 1–2". Where not
/// every beat has all the strings, the number of notes is told as well.
fn places_text(places: &[Place]) -> String {
    let beats: BTreeSet<usize> = places.iter().map(|at| at.beat.saturating_add(1)).collect();
    let strings: BTreeSet<usize> = places
        .iter()
        .filter_map(|at| at.string.map(usize::from))
        .collect();
    let plural = |count: usize| if count == 1 { "" } else { "s" };
    let mut text = match places.first() {
        Some(at) if at.voice > 0 => format!("Voice {}, beat", at.voice.saturating_add(1)),
        _ => "Beat".to_owned(),
    };
    text.push_str(&format!("{} {}", plural(beats.len()), ranges(&beats)));
    if !strings.is_empty() {
        let of = plural(strings.len());
        text.push_str(&format!(", string{of} {}", ranges(&strings)));
        if places.len() != beats.len().saturating_mul(strings.len()) {
            text.push_str(&format!(" ({} notes)", places.len()));
        }
    }
    text
}

/// The readable lines of a bar's beat and note changes (also used by the change list). The
/// same change at several beats or strings of a voice is one line, where the first was.
pub(in crate::app) fn change_lines(bar: &BarDiff) -> Vec<ChangeLine> {
    let mut groups: Vec<(Change, Vec<Place>)> = Vec::new();
    for change in single_changes(bar) {
        let of_note = |place: Option<Place>| place.map(|at| (at.voice, at.string.is_some()));
        let same = groups.iter_mut().find(|(first, _)| {
            change.place.is_some()
                && of_note(first.place) == of_note(change.place)
                && first.kind == change.kind
                && first.text == change.text
        });
        let place = change.place;
        match same {
            Some((_, places)) => places.extend(place),
            None => groups.push((change, place.into_iter().collect())),
        }
    }
    groups
        .into_iter()
        .map(|(change, places)| {
            let text = if places.is_empty() {
                change.text
            } else {
                format!("{}: {}", places_text(&places), change.text)
            };
            ChangeLine::new(change.kind, text)
        })
        .collect()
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
                // What the bar changed for every track (a section, a tempo, a repeat): the
                // bars below hardly show it. The track's own changes have a row of their own
                // in the Changes panel.
                for line in diff.preview.iter().flat_map(|shown| &shown.header_changes) {
                    ui.label(format!("\u{2022} {line}"));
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
                    if let Some(spot) = clicked.seek {
                        play = Some(BarPlay::Seek { old, spot });
                    }
                    band |= clicked.band;
                    if old {
                        ui.add_space(4.0);
                    }
                }
                if band {
                    diff.with_band = !diff.with_band;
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
    /// Move the playing bars to `spot` (a beat clicked in that side's preview).
    Seek { old: bool, spot: Spot },
}

/// What was clicked in a side's title row or preview.
#[derive(Debug, Default)]
struct SideClicks {
    /// The play button (or, while this side plays, stop).
    play: bool,
    /// The "With band" toggle.
    band: bool,
    /// A beat clicked in the preview while this side plays.
    seek: Option<Spot>,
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
            clicked.play = icons::boxed_button(ui, icon, &text, &tip, playing).clicked();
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
    let hit = bar_preview::paint(
        ui,
        &format!("{side} bar preview"),
        layout,
        preview.span,
        preview.selected_measure,
        &frames,
        cursor,
        look,
    );
    clicked.seek = hit.spot;
    clicked
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use gscore_model::testing::{self, TestNote};
    use gscore_model::{
        BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, TrackStaves, VoiceIndex,
    };

    use gscore_play::Sequence;

    use super::{HighlightTarget, side_highlights};
    use crate::app::bar_preview::{Spot, playback_cursor, spot_tick};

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
    fn the_signs_of_a_bar_are_framed_where_they_are_drawn() {
        use super::{BarSign, signs};
        assert_eq!(
            signs("section", "Verse", "nothing"),
            [(BarSign::Section, false)]
        );
        assert_eq!(signs("section", "nothing", "Verse"), []);
        assert_eq!(
            signs("time signature", "3/4", "4/4"),
            [(BarSign::Time, true)]
        );
        assert_eq!(signs("double bar", "yes", "no"), [(BarSign::End, false)]);
        let (all, start) = (
            "start repeat, end repeat, 1 more time(s), ending 1, 2",
            "start repeat",
        );
        assert_eq!(
            signs("repeat", all, start),
            [(BarSign::End, false), (BarSign::Ending, false)]
        );
        assert_eq!(signs("repeat", start, all), []);
        assert_eq!(
            signs("repeat", "end repeat, 2 more time(s)", all),
            [(BarSign::End, true)]
        );
    }

    #[test]
    fn only_what_was_added_or_removed_is_framed_as_such() {
        use super::{FieldChange, HighlightKind, fields_kind};
        let field = |what, before: &str, after: &str| FieldChange {
            what,
            before: before.to_owned(),
            after: after.to_owned(),
        };
        let kinds = |fields: &[&FieldChange]| [true, false].map(|old| fields_kind(fields, old));
        let (mute, unbent) = (
            field("palm mute", "no", "yes"),
            field("bend", "full", "nothing"),
        );
        let changed = [
            Some(HighlightKind::ModifiedOld),
            Some(HighlightKind::ModifiedNew),
        ];
        assert_eq!(kinds(&[]), [None, None]);
        assert_eq!(kinds(&[&mute]), [None, Some(HighlightKind::Added)]);
        assert_eq!(kinds(&[&unbent]), [Some(HighlightKind::Removed), None]);
        assert_eq!(kinds(&[&mute, &unbent]), changed);
        assert_eq!(kinds(&[&field("fret", "3", "5")]), changed);
        assert_eq!(kinds(&[&field("rest", "no", "yes")]), changed);
        assert_eq!(kinds(&[&field("text", "no", "yes")]), changed);
    }

    #[test]
    fn the_same_change_of_many_notes_is_one_line_and_counts_each_note() {
        use super::{BarDiff, BeatChange, FieldChange, NoteChange, change_kinds, change_lines};
        use gscore_model::diff::{BeatPos, VoiceDiff};
        let louder = |string| NoteChange::Changed {
            string,
            fields: vec![FieldChange {
                what: "dynamic",
                before: "mf".to_owned(),
                after: "f".to_owned(),
            }],
        };
        let lines = |voice: usize, strings: &[&[u8]]| {
            let beats = strings.iter().enumerate();
            let beats = beats
                .filter(|(_, strings)| !strings.is_empty())
                .map(|(index, strings)| BeatChange::Changed {
                    at: BeatPos {
                        index,
                        onset: gscore_model::diff::Fraction {
                            numerator: 0,
                            denominator: 1,
                        },
                    },
                    beat: Vec::new(),
                    notes: strings.iter().copied().map(louder).collect(),
                })
                .collect();
            let bar = BarDiff {
                old: Some(0),
                new: Some(0),
                voices: vec![VoiceDiff { voice, beats }],
                rhythm_changed: false,
                simile: None,
                clef: None,
            };
            let texts: Vec<String> = change_lines(&bar).into_iter().map(|l| l.text).collect();
            (texts, change_kinds(&bar).count())
        };
        let one = |text: &str, count| (vec![format!("{text}: dynamic: mf -> f")], count);
        assert_eq!(lines(0, &[&[2]]), one("Beat 1, string 2", 1));
        assert_eq!(
            lines(0, &[[1, 2].as_slice(); 12]),
            one("Beats 1\u{2013}12, strings 1\u{2013}2", 24)
        );
        assert_eq!(
            lines(0, &[&[1], &[1, 3], &[], &[1]]),
            one("Beats 1\u{2013}2, 4, strings 1, 3 (4 notes)", 4)
        );
        assert_eq!(
            lines(1, &[&[6], &[6]]),
            one("Voice 2, beats 1\u{2013}2, string 6", 2)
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
        // A clicked beat maps to the tick where that beat starts.
        assert_eq!(
            spot_tick(
                &sequence,
                &song,
                0,
                Spot {
                    measure: 1,
                    voice: 0,
                    beat: 0,
                }
            ),
            Some(second)
        );
    }
}
