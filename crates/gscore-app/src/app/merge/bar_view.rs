//! The merge view's centre: the chosen conflict. A conflict in a bar shows the bar as mine
//! and theirs have it, side by side, with every conflict of the bar framed: the side taken
//! framed solid in the accent colour, the other faint; a click on a framed beat takes that
//! side. The merged result follows across the whole width (with a bar of context either
//! side), then what each side changed in the bar. Any other conflict shows its two values.

use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea};
use gscore_layout::Layout;
use gscore_model::{Choice, MergeConflict, Song, TrackStaves};

use super::conflicts::{
    choice_label, is_layout_conflict, is_lyrics_conflict, place, row_kind, row_place,
};
use super::{Heard, MergeAction, MergeTab};
use crate::app::bar_preview::{
    self, BarSign, Frame, HighlightTarget, ROOMY, line_box, measure_box, range_layout, width_key,
};
use crate::app::diff::bar::{ChangeLine, LineKind, change_frames, change_lines};
use crate::app::diff::count::MINUS;
use crate::app::diff::field_line;
use crate::app::icons::{self, Icon};
use crate::app::style;
use crate::app::value_marks;

pub(super) use crate::app::bar_preview::Look;

/// The orange of a conflict in the merged result.
const CONFLICT: Color32 = Color32::from_rgb(0xE6, 0x8A, 0x2E);

/// The chosen conflict's three previews, laid out once.
#[derive(Debug)]
pub(super) struct MergePreview {
    key: PreviewKey,
    mine: Side,
    theirs: Side,
    result: Side,
    /// Up to three instrument symbols of each side's song, for the "With band" button.
    mine_symbols: Vec<gscore_model::InstrumentSymbol>,
    theirs_symbols: Vec<gscore_model::InstrumentSymbol>,
    result_symbols: Vec<gscore_model::InstrumentSymbol>,
}

/// What a preview was laid out for: the conflict, the merge it shows, the width and the
/// staves.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviewKey {
    row: usize,
    revision: u64,
    track: usize,
    width: f32,
    staves: TrackStaves,
}

/// One preview: the bars `first..` of a track laid out, how much larger than the zoom it is
/// drawn and how far up and down it draws; or why the side has no such bar.
#[derive(Debug)]
enum Side {
    Shown {
        layout: Result<Arc<Layout>, String>,
        span: Option<(f32, f32)>,
        scale: f32,
        /// The bars shown, first and last.
        first: usize,
        last: usize,
        /// The bar and track in this side's song.
        bar: usize,
        track: usize,
    },
    Absent(String),
}

/// Lays out bars `start..=end` of `track`, larger by [`ROOMY`] when that still fits on one
/// line; returns the layout and its scale.
fn fitted(
    song: &Song,
    track: usize,
    (start, end): (usize, usize),
    fonts: &gscore_layout::Fonts,
    width: f32,
    staves: TrackStaves,
) -> (Result<Arc<Layout>, String>, f32) {
    let roomy = range_layout(song, track, start, end, fonts, width / ROOMY, staves);
    match &roomy {
        Ok(layout) if layout.places.systems.len() <= 1 => (roomy, ROOMY),
        _ => (
            range_layout(song, track, start, end, fonts, width, staves),
            1.0,
        ),
    }
}

/// A side's preview of `bar`/`track` of `song` (only that bar, `context` bars either side).
fn side(
    song: &Song,
    (bar, track): (Option<usize>, Option<usize>),
    context: usize,
    fonts: &gscore_layout::Fonts,
    width: f32,
    staves: TrackStaves,
    name: &str,
) -> Side {
    let (Some(bar), Some(track)) = (bar, track) else {
        return Side::Absent(format!("Not in {name}"));
    };
    if bar >= song.measure_count() || track >= song.track_count() {
        return Side::Absent(format!("Not in {name}"));
    }
    let first = bar.saturating_sub(context);
    let last = bar
        .saturating_add(context)
        .min(song.measure_count().saturating_sub(1));
    let (layout, scale) = fitted(song, track, (first, last), fonts, width, staves);
    let span = layout
        .as_ref()
        .ok()
        .and_then(|layout| gscore_layout::ops_span(&layout.ops, &fonts.music));
    Side::Shown {
        layout,
        span,
        scale,
        first,
        last,
        bar,
        track,
    }
}

impl MergeTab {
    /// The track and bars (`first..=last` of that side's song) a side of the chosen row
    /// shows, for playing them.
    pub(super) fn shown_bars(&self, heard: Heard) -> Option<(usize, usize, usize)> {
        let preview = self.preview.as_ref()?;
        let side = match heard {
            Heard::Mine => &preview.mine,
            Heard::Theirs => &preview.theirs,
            Heard::Result => &preview.result,
        };
        match side {
            Side::Shown {
                first, last, track, ..
            } => Some((*track, *first, *last)),
            Side::Absent(_) => None,
        }
    }
}

fn play_button(ui: &mut egui::Ui, merge: &MergeTab, heard: Heard, actions: &mut Vec<MergeAction>) {
    let name = match heard {
        Heard::Mine => "Mine",
        Heard::Theirs => "Theirs",
        Heard::Result => "Result",
    };
    let playing = merge.playing == Some(heard);
    let (icon, text, tip) = if playing {
        (
            Icon::Stop,
            format!("Stop {name}"),
            "Stop playing these bars".to_owned(),
        )
    } else {
        (
            Icon::Play,
            format!("Play {name}"),
            format!(
                "Play these bars as {} has them, with its sound",
                match heard {
                    Heard::Mine => "mine",
                    Heard::Theirs => "theirs",
                    Heard::Result => "the result",
                }
            ),
        )
    };
    if icons::boxed_button(ui, icon, &text, &tip, playing).clicked() {
        actions.push(MergeAction::Play((!playing).then_some(heard)));
    }
}

fn band_button(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    heard: Heard,
    symbols: &[gscore_model::InstrumentSymbol],
    actions: &mut Vec<MergeAction>,
) {
    let name = match heard {
        Heard::Mine => "Mine",
        Heard::Theirs => "Theirs",
        Heard::Result => "Result",
    };
    if icons::band_toggle(
        ui,
        symbols,
        &format!("With band ({name})"),
        "With band: play every track at these bars, not only the one shown",
        merge.with_band,
    )
    .clicked()
    {
        actions.push(MergeAction::Band);
    }
}

/// A side's play button (stop while it plays) and the "With band" toggle.
fn play_buttons(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    heard: Heard,
    symbols: &[gscore_model::InstrumentSymbol],
    actions: &mut Vec<MergeAction>,
    right_to_left: bool,
) {
    if right_to_left {
        band_button(ui, merge, heard, symbols, actions);
        play_button(ui, merge, heard, actions);
    } else {
        play_button(ui, merge, heard, actions);
        band_button(ui, merge, heard, symbols, actions);
    }
}

/// Lays out the chosen conflict's previews unless they are laid out for this width.
fn ensure_preview(merge: &mut MergeTab, song: &Song, fonts: &gscore_layout::Fonts, width: f32) {
    let Some(conflict) = merge.row(merge.chosen) else {
        merge.preview = None;
        return;
    };
    let track = super::preview_track(song, conflict);
    let key = PreviewKey {
        row: merge.chosen,
        revision: merge.revision,
        track,
        width: width_key(width),
        staves: merge.staves,
    };
    if merge
        .preview
        .as_ref()
        .is_some_and(|preview| preview.key == key)
    {
        return;
    }
    let Some(bar) = conflict.bar else {
        merge.preview = None;
        return;
    };
    // A whole-bar conflict knows its bar on each side, kept in the result or not.
    let origin = conflict
        .sides
        .or_else(|| merge.bar_origins.get(bar).copied())
        .unwrap_or_default();
    let tracks = merge.track_origins.get(track).copied().unwrap_or_default();
    // Mine and theirs share the width, side by side. Lyrics and other changes get a few
    // bars of context either side, so a phrase that spans bars is not cut off.
    let half = (width - 16.0) / 2.0;
    let context = if is_lyrics_conflict(conflict) { 2 } else { 1 };
    // A side without the bar the original had removed it.
    let removed = |side_bar: Option<usize>, name: &str| {
        (origin.base.is_some() && side_bar.is_none() && !merge.two_way)
            .then(|| Side::Absent(format!("{name} removed this bar")))
    };
    let mine = if merge.two_way && origin.mine.is_none() && origin.theirs.is_some() {
        Side::Absent("Mine removed this bar".to_owned())
    } else {
        removed(origin.mine, "Mine").unwrap_or_else(|| {
            side(
                merge.side_song(true),
                (origin.mine, tracks.mine),
                context,
                fonts,
                half,
                merge.staves,
                "mine",
            )
        })
    };
    let theirs = removed(origin.theirs, "Theirs").unwrap_or_else(|| {
        side(
            merge.side_song(false),
            (origin.theirs, tracks.theirs),
            context,
            fonts,
            half,
            merge.staves,
            "theirs",
        )
    });
    let result = side(
        song,
        (Some(bar), Some(track)),
        context,
        fonts,
        width,
        merge.staves,
        "the result",
    );
    merge.preview = Some(MergePreview {
        key,
        mine,
        theirs,
        result,
        mine_symbols: crate::app::instrument::song_symbols(merge.side_song(true)),
        theirs_symbols: crate::app::instrument::song_symbols(merge.side_song(false)),
        result_symbols: crate::app::instrument::song_symbols(song),
    });
}

/// The conflicts of the chosen row, with their indices.
fn row_conflicts(merge: &MergeTab) -> Vec<(usize, &MergeConflict)> {
    merge
        .members(merge.chosen)
        .into_iter()
        .filter_map(|index| Some((index, merge.conflicts.get(index)?)))
        .collect()
}

/// Where a conflict sits in a preview: a whole beat, its text when only the text changed
/// on both sides, or the whole bar.
fn target(merge: &MergeTab, conflict: &MergeConflict) -> HighlightTarget {
    if is_lyrics_conflict(conflict) {
        return HighlightTarget::Lyrics;
    }
    match (conflict.voice, conflict.beat) {
        (Some(voice), Some(beat)) => {
            if conflict.kind == gscore_model::ConflictKind::Beat
                && conflict
                    .bar
                    .zip(conflict.track)
                    .is_some_and(|(bar, track)| {
                        let bar_origin = merge.bar_origins.get(bar).copied().unwrap_or_default();
                        let track_origin =
                            merge.track_origins.get(track).copied().unwrap_or_default();
                        let (mine_diff, theirs_diff) = merge.side_diffs();
                        let side_text_only =
                            |diff: &gscore_model::SongDiff,
                             side_track: Option<usize>,
                             side_bar: Option<usize>| {
                                let Some(bar_diff) =
                                    diff.tracks.iter().find_map(|track_diff| match track_diff {
                                        gscore_model::diff::TrackDiff::Matched {
                                            new,
                                            bars,
                                            ..
                                        } if Some(*new) == side_track => {
                                            bars.iter().find(|bar| bar.new == side_bar)
                                        }
                                        _ => None,
                                    })
                                else {
                                    return false;
                                };
                                let Some(beat_change) = bar_diff
                                    .voices
                                    .iter()
                                    .find(|voice_diff| voice_diff.voice == voice)
                                    .and_then(|voice_diff| {
                                        voice_diff
                                            .beats
                                            .iter()
                                            .find(|change| change.at().index == beat)
                                    })
                                else {
                                    return false;
                                };
                                match beat_change {
                                    gscore_model::diff::BeatChange::Changed {
                                        beat, notes, ..
                                    } => {
                                        !beat.is_empty()
                                            && beat.iter().all(|field| field.what == "text")
                                            && notes.is_empty()
                                    }
                                    _ => false,
                                }
                            };
                        // In a two-way merge mine stands in for the base, so only theirs
                        // has a change from it.
                        if merge.two_way {
                            side_text_only(theirs_diff, track_origin.theirs, bar_origin.theirs)
                        } else {
                            side_text_only(mine_diff, track_origin.mine, bar_origin.mine)
                                && side_text_only(
                                    theirs_diff,
                                    track_origin.theirs,
                                    bar_origin.theirs,
                                )
                        }
                    })
            {
                HighlightTarget::BeatText { voice, beat }
            } else {
                HighlightTarget::Beat { voice, beat }
            }
        }
        _ => HighlightTarget::Bar,
    }
}

/// The signs a bar header conflict is about, as the score draws them; none for a header
/// value without a sign of its own.
fn conflict_sign(conflict: &MergeConflict) -> Option<BarSign> {
    if conflict.kind != gscore_model::ConflictKind::BarHeader {
        return None;
    }
    let (_, what) = conflict.location.rsplit_once(": ")?;
    Some(match what {
        "section" => BarSign::Section,
        "tempo change"
        | "gradual tempo change"
        | "tempo changes within the bar"
        | "tempo at the bar's end"
        | "tempo name" => BarSign::Tempo,
        "key signature" => BarSign::Key,
        "time signature" => BarSign::Time,
        "directions" => BarSign::Directions,
        "triplet feel" => BarSign::Feel,
        "free time" => BarSign::FreeTime,
        "fermata" => BarSign::Fermata,
        "alternative ending" => BarSign::Ending,
        "start repeat" => BarSign::Start,
        "end repeat" | "double barline" => BarSign::End,
        _ => return None,
    })
}

/// What the diff calls the bar header field a conflict names.
fn header_field(what: &str) -> &str {
    match what {
        "double barline" => "double bar",
        "triplet feel" => "feel",
        "start repeat" | "end repeat" | "alternative ending" => "repeat",
        other => other,
    }
}

/// Whether a frame belongs to what `place` is about: a track's row frames that track's
/// changes, a bar's row its signs (one conflict its own sign), a whole bar's row everything.
fn is_about(place: &MergeConflict, target: HighlightTarget) -> bool {
    let sign = match target {
        HighlightTarget::Sign(BarSign::Sound(_)) => None,
        HighlightTarget::Sign(sign) => Some(sign),
        _ => None,
    };
    match (place.kind, place.track) {
        (gscore_model::ConflictKind::BarStructure, _) => true,
        (gscore_model::ConflictKind::BarHeader, None) => {
            sign.is_some() && conflict_sign(place).is_none_or(|own| sign == Some(own))
        }
        (_, Some(_)) => sign.is_none(),
        (_, None) => true,
    }
}

/// `frame` and, for a conflict about a sign, a clear frame around the sign itself: the
/// bar's then only shows where to click.
fn with_sign(frame: Frame, conflict: &MergeConflict) -> Vec<Frame> {
    let Some(sign) = conflict_sign(conflict) else {
        return vec![frame];
    };
    vec![
        Frame {
            fill: 0.0,
            edge: frame.edge * 0.4,
            width: 1.0,
            ..frame
        },
        Frame {
            target: HighlightTarget::Sign(sign),
            fill: frame.fill.max(0.12),
            edge: 1.0,
            ..frame
        },
    ]
}

/// Draws the centre.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                if let Some(change) = merge.auto_row(merge.chosen).cloned() {
                    auto_section(ui, merge, song, &change, look, actions, playback, flowing);
                    return;
                }
                let Some(conflict) = merge.conflicts.get(merge.chosen).cloned() else {
                    ui.label(RichText::new("No conflicts").size(18.0).strong());
                    ui.label(
                        RichText::new("Both sides' changes were merged; save the result.").weak(),
                    );
                    return;
                };
                let index = merge.chosen;
                let taken = merge.taken(index);
                let kind = row_kind(&conflict, merge.members(index).len());
                let place = row_place(merge, song, index);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind).size(18.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new(place).size(13.0));
                });
                ui.add_space(6.0);
                if conflict.bar.is_some() && !is_layout_conflict(&conflict) {
                    match look.fonts {
                        Some(fonts) => {
                            bar_section(ui, merge, song, fonts, look, actions, playback, flowing)
                        }
                        None => {
                            ui.label("The music font could not be loaded.");
                        }
                    }
                } else {
                    // Each side with its box in its heading, as the bars have it: a sound
                    // place as its boards, any other value in words.
                    let picked = if super::sound_view::has_boards(&conflict) {
                        super::sound_view::boards(ui, merge, &conflict, Some(index))
                    } else if super::sound_view::has_settings(&conflict) {
                        super::sound_view::settings(ui, merge, &conflict, index)
                    } else if gscore_sound_state::bus_of(&conflict).is_some() {
                        super::sound_view::mixer_bus(ui, merge, &conflict, index)
                    } else if let Some(sides) = &conflict.values {
                        value_columns(ui, merge, &conflict, sides, taken, Some(index))
                    } else {
                        values(ui, &conflict, taken, index)
                    };
                    if let Some(side) = picked {
                        actions.push(MergeAction::Choose {
                            conflict: index,
                            choice: side,
                            beat_only: false,
                        });
                    }
                    // How the lines fall: each side's page where they differ, as bars
                    // alone would not show it.
                    if is_layout_conflict(&conflict)
                        && let Some(fonts) = look.fonts
                    {
                        ui.add_space(10.0);
                        layout_pages(
                            ui,
                            merge,
                            index,
                            &conflict,
                            conflict.track,
                            fonts,
                            look.music,
                        );
                    }
                }
            });
    });
}

/// A change merged by itself: where it is, the side it came from and, in a bar, the bar
/// as mine, theirs and the result have it.
#[allow(clippy::too_many_arguments)]
fn auto_section(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    change: &super::auto::AutoChange,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) {
    use super::auto::Source;
    ui.horizontal(|ui| {
        ui.label(RichText::new(change.kind).size(18.0).strong());
        ui.add_space(8.0);
        ui.label(RichText::new(place(song, &change.place)).size(13.0));
    });
    let from = match change.from {
        Source::Mine => "Taken from mine: theirs left it as in the original",
        Source::Theirs => "Taken from theirs: mine left it as in the original",
        Source::Both => "Both made this change the same way",
    };
    ui.label(RichText::new(from).weak());
    if !change.place.detail.is_empty() {
        ui.add_space(4.0);
        for line in change.place.detail.split("; ") {
            ui.label(format!("\u{2022} {line}"));
        }
    }
    let _ = super::sound_view::boards(ui, merge, &change.place, None);
    super::sound_view::kit_change(ui, merge, change);
    super::sound_view::bus_change(ui, merge, change);
    ui.add_space(6.0);
    if change.place.bar.is_some() {
        match look.fonts {
            Some(fonts) => bar_section(ui, merge, song, fonts, look, actions, playback, flowing),
            None => {
                ui.label("The music font could not be loaded.");
            }
        }
    }
}

/// Mine's and theirs' bar side by side above the editor while the chosen conflict's bar
/// is edited (for reference: no clicks).
pub(super) fn edit_sides(ui: &mut egui::Ui, merge: &mut MergeTab, look: Look<'_>) {
    let Some(fonts) = look.fonts else {
        return;
    };
    // The merged result is parked in the editing state: lay the previews out from it.
    let Some(editing) = merge.editing.take() else {
        return;
    };
    ensure_preview(
        merge,
        editing.result().song(),
        fonts,
        ui.available_width() / look.zoom,
    );
    merge.editing = Some(editing);
    let Some(preview) = merge.preview.as_ref() else {
        return;
    };
    let in_bar = row_conflicts(merge);
    let _ = sides(
        ui,
        merge,
        preview,
        &in_bar,
        look,
        (false, None),
        None,
        false,
    );
}

/// Mine and theirs side by side, the result below, and what each side changed.
#[allow(clippy::too_many_arguments)]
fn bar_section(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    fonts: &gscore_layout::Fonts,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) {
    ensure_preview(merge, song, fonts, ui.available_width() / look.zoom);
    let Some(preview) = merge.preview.as_ref() else {
        return;
    };
    let Some(conflict) = merge.row(merge.chosen) else {
        return;
    };
    let Some(bar) = conflict.bar else {
        return;
    };
    // A change merged by itself shows its bar; nothing there to decide.
    let decide = merge.chosen < merge.conflicts.len();
    // A bar header conflict is chosen from the rendered bar itself; lyrics show their
    // lines above their bars, where a preview may cut the words short.
    if is_lyrics_conflict(conflict)
        && let Some(values) = conflict.values.clone()
    {
        let shown = conflict.clone();
        let _ = value_columns(ui, merge, &shown, &values, merge.taken(merge.chosen), None);
        ui.add_space(8.0);
    }
    let in_bar = row_conflicts(merge);
    if let Some((conflict, choice, beat_only)) = sides(
        ui,
        merge,
        preview,
        &in_bar,
        look,
        (decide, Some(&mut *actions)),
        playback,
        flowing,
    ) {
        actions.push(MergeAction::Choose {
            conflict,
            choice,
            beat_only,
        });
    }
    ui.add_space(8.0);
    if let Side::Shown {
        layout,
        span,
        scale,
        first,
        last,
        ..
    } = &preview.result
    {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "Result \u{00b7} bars {}-{}",
                    first.saturating_add(1),
                    last.saturating_add(1)
                ))
                .strong(),
            );
            if decide && MergeTab::can_edit(conflict) {
                let own = merge.own_covers(conflict);
                if icons::toggle_button(
                    ui,
                    Icon::Rename,
                    "Edit bar",
                    &format!(
                        "Write your own version of bar {} in the editor; it is then this \
                         conflict's choice",
                        bar.saturating_add(1)
                    ),
                    own,
                )
                .clicked()
                {
                    actions.push(MergeAction::Edit);
                }
                if own {
                    ui.label(RichText::new("Own version").color(style::tokens(ui).accent));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                play_buttons(
                    ui,
                    merge,
                    Heard::Result,
                    &preview.result_symbols,
                    actions,
                    true,
                );
            });
        });
        let local = bar.saturating_sub(*first);
        let frames: Vec<Frame> = in_bar
            .iter()
            .flat_map(|&(index, conflict)| {
                let frame = Frame {
                    width: if merge.lead(index) == merge.chosen {
                        2.0
                    } else {
                        1.0
                    },
                    ..Frame::wash(local, target(merge, conflict), CONFLICT)
                };
                with_sign(frame, conflict)
            })
            .collect();
        let cursor = side_cursor(merge, Heard::Result, &preview.result, playback, flowing);
        match layout {
            Ok(layout) => {
                let hit = bar_preview::paint(
                    ui,
                    "Result bar preview",
                    layout,
                    *span,
                    Some(local),
                    &frames,
                    cursor,
                    Look {
                        zoom: look.zoom * scale,
                        ..look
                    },
                );
                if let Some(spot) = hit.spot {
                    actions.push(MergeAction::Seek {
                        heard: Heard::Result,
                        spot,
                    });
                }
            }
            Err(error) => {
                ui.label(format!("The result could not be drawn: {error}"));
            }
        }
    }
}

/// What `side` changed in the conflict's bar, from the common version (with two versions
/// only, mine from theirs): a removed or added bar as one line, else its bar header
/// changes, then its beat and note changes.
pub(super) fn side_lines(
    merge: &MergeTab,
    conflict: &MergeConflict,
    side: Choice,
) -> Vec<ChangeLine> {
    let Some(bar) = conflict.bar else {
        return Vec::new();
    };
    let origin = conflict
        .sides
        .or_else(|| merge.bar_origins.get(bar).copied())
        .unwrap_or_default();
    let track = conflict.track.unwrap_or(0);
    let tracks = merge.track_origins.get(track).copied().unwrap_or_default();
    let (side_bar, side_track) = match side {
        Choice::Mine => (origin.mine, tracks.mine),
        Choice::Theirs => (origin.theirs, tracks.theirs),
    };
    // Whether the bar was there before (with two versions only, in theirs) and is now.
    let there = if merge.two_way {
        (origin.theirs.is_some(), origin.mine.is_some())
    } else {
        (origin.base.is_some(), side_bar.is_some())
    };
    let whole = |kind, text: &str| vec![ChangeLine::new(kind, text.to_owned())];
    match there {
        (true, false) => return whole(LineKind::Removed, "Bar removed"),
        (false, true) => return whole(LineKind::Added, "Bar added"),
        (false, false) => return Vec::new(),
        (true, true) => {}
    }
    let (side_bar, side_track) = if merge.two_way {
        (origin.mine, tracks.mine)
    } else {
        (side_bar, side_track)
    };
    let Some(side_bar) = side_bar else {
        return Vec::new();
    };
    let (mine_diff, theirs_diff) = merge.side_diffs();
    let diff = match side {
        _ if merge.two_way => merge.between(),
        Choice::Mine => mine_diff,
        Choice::Theirs => theirs_diff,
    };
    // The beats of the conflict's row.
    let beat_scope = (conflict.kind == gscore_model::ConflictKind::Beat).then(|| {
        merge
            .conflicts
            .iter()
            .filter(|other| {
                other.kind == conflict.kind
                    && (other.bar, other.track) == (conflict.bar, conflict.track)
            })
            .filter_map(|other| Some((other.voice.unwrap_or(0), other.beat?)))
            .collect::<std::collections::BTreeSet<_>>()
    });
    let header_only = conflict.kind == gscore_model::ConflictKind::BarHeader;
    let own_field = conflict.location.rsplit_once(": ").map(|(_, what)| what);
    let mut lines: Vec<ChangeLine> = Vec::new();
    // A decision about the bar shows its own field; one about a track just that track.
    if conflict.track.is_none() {
        lines.extend(
            diff.headers
                .iter()
                .filter(|header| header.new == Some(side_bar))
                .flat_map(|header| header.fields.iter())
                .filter(|field| {
                    !header_only || own_field.is_some_and(|own| header_field(own) == field.what)
                })
                .map(|field| ChangeLine::new(LineKind::Changed, field_line(field))),
        );
    }
    if !header_only
        && let Some(changed) = diff.tracks.iter().find_map(|track_diff| match track_diff {
            gscore_model::diff::TrackDiff::Matched { new, bars, .. }
                if Some(*new) == side_track =>
            {
                bars.iter().find(|changed| changed.new == Some(side_bar))
            }
            _ => None,
        })
    {
        if let Some(scope) = &beat_scope {
            let mut scoped = changed.clone();
            scoped.simile = None;
            scoped.clef = None;
            scoped.rhythm_changed = false;
            scoped.voices = changed
                .voices
                .iter()
                .filter_map(|voice_diff| {
                    let beats: Vec<_> = voice_diff
                        .beats
                        .iter()
                        .filter(|change| scope.contains(&(voice_diff.voice, change.at().index)))
                        .cloned()
                        .collect();
                    (!beats.is_empty()).then_some(gscore_model::diff::VoiceDiff {
                        voice: voice_diff.voice,
                        beats,
                    })
                })
                .collect();
            lines.extend(change_lines(&scoped));
        } else {
            lines.extend(change_lines(changed));
        }
    }
    lines
}

/// A side's title, with (when `clickable`) the checkbox that takes that side for the
/// chosen conflict: ticked while it is taken (not while an own version decides it).
/// Returns the conflict and side when the box is ticked.
fn side_check(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    side: Choice,
    title: &str,
    clickable: bool,
) -> Option<(usize, Choice)> {
    let title = RichText::new(title).strong();
    if !clickable {
        ui.label(title);
        return None;
    }
    let index = merge.chosen;
    let conflict = merge.conflicts.get(index)?;
    let taken = merge.row_taken(index) == Some(side);
    let mut ticked = taken;
    let response = style::check_box(ui, &mut ticked, title)
        .on_hover_text("Keep this side's version in the result");
    let label = format!(
        "{} for conflict {index} {}",
        choice_label(side),
        conflict.location
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label.as_str());
    });
    (response.clicked() && !taken).then_some((index, side))
}

/// The playback cursor of `side` when `heard`'s bars are playing and match the side's
/// preview range, else `None`.
fn side_cursor(
    merge: &MergeTab,
    heard: Heard,
    side: &Side,
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) -> Option<bar_preview::PlaybackCursor> {
    let Side::Shown {
        first, last, track, ..
    } = side
    else {
        return None;
    };
    let (sequence, tick) = playback?;
    let playing = merge.playing_bars.as_ref()?;
    if merge.playing != Some(heard)
        || playing.heard != heard
        || playing.track != *track
        || playing.start != *first
        || playing.end != *last
    {
        return None;
    }
    bar_preview::playback_cursor(sequence, &playing.song, *track, tick, flowing)
}

/// What to frame in `side`'s bar of merged bar `bar`, drawn as the preview's bar `local`: as
/// the diff does, green what the side added or changed, red what the other side dropped. With
/// two versions only, mine stands against theirs.
fn difference_frames(
    merge: &MergeTab,
    place: &MergeConflict,
    track: usize,
    side: Choice,
    local: usize,
) -> Vec<Frame> {
    let origin = place
        .sides
        .or_else(|| merge.bar_origins.get(place.bar?).copied())
        .unwrap_or_default();
    let tracks = merge.track_origins.get(track).copied().unwrap_or_default();
    let (bar, own_track) = match side {
        Choice::Mine => (origin.mine, tracks.mine),
        Choice::Theirs => (origin.theirs, tracks.theirs),
    };
    let Some(bar) = bar else {
        return Vec::new();
    };
    if merge.two_way {
        let old_side = side == Choice::Theirs;
        return change_frames(
            merge.between(),
            old_side,
            own_track,
            bar,
            local,
            merge.staves,
        );
    }
    let (mine, theirs) = merge.side_diffs();
    let (own, other) = match side {
        Choice::Mine => (mine, theirs),
        Choice::Theirs => (theirs, mine),
    };
    let mut frames = change_frames(own, false, own_track, bar, local, merge.staves);
    // The original's beats are this side's as long as its rhythm is the original's.
    let same_rhythm = !own.tracks.iter().any(|entry| match entry {
        gscore_model::diff::TrackDiff::Matched { new, bars, .. } if Some(*new) == own_track => bars
            .iter()
            .any(|changed| changed.new == Some(bar) && changed.rhythm_changed),
        _ => false,
    });
    if let Some(base) = origin.base.filter(|_| same_rhythm) {
        let dropped = change_frames(other, true, tracks.base, base, local, merge.staves);
        for frame in dropped {
            if !frames.iter().any(|own| own.target == frame.target) {
                frames.push(frame);
            }
        }
    }
    frames
}

/// Mine's and theirs' bar side by side, their differences framed as in the diff and the side
/// taken of each conflict of `in_bar` outlined; with `clickable`, a click on a beat returns
/// that conflict and side, and whether it is for that beat alone.
#[allow(clippy::too_many_arguments)]
fn sides(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    preview: &MergePreview,
    in_bar: &[(usize, &MergeConflict)],
    look: Look<'_>,
    (clickable, mut actions): (bool, Option<&mut Vec<MergeAction>>),
    playback: Option<(&gscore_play::Sequence, u64)>,
    flowing: bool,
) -> Option<(usize, Choice, bool)> {
    let tokens = style::tokens(ui);
    let side_frames = |side: Choice, local: usize| -> Vec<Frame> {
        let mut frames = merge
            .row(merge.chosen)
            .map(|place| {
                let mut frames = difference_frames(merge, place, preview.key.track, side, local);
                frames.retain(|frame| is_about(place, frame.target));
                frames
            })
            .unwrap_or_default();
        if merge.chosen >= merge.conflicts.len() {
            return frames;
        }
        // A conflict without a difference to see (lyrics) keeps a faint frame.
        let plain = frames.is_empty();
        for &(index, conflict) in in_bar {
            let taken = merge.taken(index) == Some(side);
            let (color, edge, width) = match (taken, plain) {
                (true, _) => (tokens.accent, 1.0, 2.0),
                (false, true) => (tokens.text_weak, 0.6, 1.0),
                (false, false) => (tokens.text_weak, 0.0, 1.0),
            };
            let frame = Frame {
                measure: local,
                target: target(merge, conflict),
                color,
                fill: 0.0,
                edge,
                width,
                hit: clickable.then_some(index),
            };
            // The bar is where to click; the sign itself shows what is taken.
            match conflict_sign(conflict) {
                Some(sign) => frames.extend([
                    Frame { edge: 0.0, ..frame },
                    Frame {
                        target: HighlightTarget::Sign(sign),
                        edge: if taken { 1.0 } else { 0.0 },
                        ..frame
                    },
                ]),
                None => frames.push(frame),
            }
        }
        frames
    };
    let mut clicked = None;
    ui.columns(2, |columns| {
        for (column, (side, name, shown)) in columns.iter_mut().zip([
            (Choice::Mine, "Mine", &preview.mine),
            (Choice::Theirs, "Theirs", &preview.theirs),
        ]) {
            match shown {
                Side::Shown {
                    layout,
                    span,
                    scale,
                    bar,
                    first,
                    ..
                } => {
                    let local = (*bar).saturating_sub(*first);
                    let title = format!("{name} \u{00b7} bar {}", bar.saturating_add(1));
                    let (heard, symbols) = if side == Choice::Mine {
                        (Heard::Mine, &preview.mine_symbols)
                    } else {
                        (Heard::Theirs, &preview.theirs_symbols)
                    };
                    let cursor = side_cursor(merge, heard, shown, playback, flowing);
                    let picked = column
                        .horizontal(|row| {
                            let picked = side_check(row, merge, side, &title, clickable);
                            row.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |row| {
                                    if let Some(actions) = actions.as_deref_mut() {
                                        play_buttons(row, merge, heard, symbols, actions, true);
                                    }
                                },
                            );
                            picked
                        })
                        .inner;
                    if let Some(side) = picked {
                        clicked = Some((side.0, side.1, false));
                    }
                    match layout {
                        Ok(layout) => {
                            let hit = bar_preview::paint(
                                column,
                                &format!("{name} bar preview"),
                                layout,
                                *span,
                                None,
                                &side_frames(side, local),
                                cursor,
                                Look {
                                    zoom: look.zoom * scale,
                                    ..look
                                },
                            );
                            if let Some(frame) = hit.frame {
                                clicked = Some((frame, side, true));
                            }
                            if let Some(spot) = hit.spot
                                && let Some(actions) = actions.as_deref_mut()
                            {
                                actions.push(MergeAction::Seek { heard, spot });
                            }
                        }
                        Err(error) => {
                            column.label(format!("The bar could not be drawn: {error}"));
                        }
                    }
                }
                Side::Absent(reason) => {
                    if let Some(side) = side_check(column, merge, side, name, clickable) {
                        clicked = Some((side.0, side.1, false));
                    }
                    if reason.ends_with("removed this bar") {
                        // Where the bar would be: a red frame that says it is gone.
                        egui::Frame::new()
                            .stroke(egui::Stroke::new(2.0, MINUS))
                            .fill(MINUS.gamma_multiply(0.08))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::same(12))
                            .show(column, |ui| {
                                // A fixed height: justified in the scroll area's room it
                                // would cover the rest of the window and push the result
                                // preview off screen.
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 72.0),
                                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                                    |ui| {
                                        ui.label(RichText::new(reason).color(MINUS).strong());
                                    },
                                );
                            });
                    } else {
                        column.label(RichText::new(reason).weak());
                    }
                }
            }
        }
    });
    clicked
}

/// A conflict outside the bars: mine's and theirs' values, the side taken marked.
fn values(
    ui: &mut egui::Ui,
    conflict: &MergeConflict,
    taken: Option<Choice>,
    index: usize,
) -> Option<Choice> {
    let tokens = style::tokens(ui);
    let mut clicked = None;
    let parsed = conflict
        .detail
        .strip_prefix("mine: ")
        .and_then(|rest| rest.split_once("; theirs: "));
    // Values that cannot be put in words (stored Guitar Pro data): the detail says so
    // once, and the boxes still decide.
    let (mine, theirs) = parsed.unwrap_or_else(|| {
        if !conflict.detail.is_empty() {
            ui.label(RichText::new(&conflict.detail).weak());
            ui.add_space(4.0);
        }
        ("", "")
    });
    egui::Grid::new("merge_values")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for (side, value) in [(Choice::Mine, mine), (Choice::Theirs, theirs)] {
                let mut ticked = taken == Some(side);
                let response = style::check_box(ui, &mut ticked, RichText::new(choice_label(side)))
                    .on_hover_text("Keep this side's value in the result");
                let label = format!(
                    "{} for conflict {index} {}",
                    choice_label(side),
                    conflict.location
                );
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_label(label.as_str());
                });
                if response.clicked() && taken != Some(side) {
                    clicked = Some(side);
                }
                let value = RichText::new(unquoted(value));
                ui.label(if taken == Some(side) {
                    value.color(tokens.accent).strong()
                } else {
                    value
                });
                ui.end_row();
            }
        });
    clicked
}

/// Mine's and theirs' values side by side, each under its heading (with the box that takes
/// it when `index` is the conflict to decide); the lines one side has and the other not
/// stand out in the side's colour, which its frame has too. Returns the side whose box was ticked.
pub(super) fn value_columns(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    conflict: &MergeConflict,
    (mine, theirs): &(String, String),
    taken: Option<Choice>,
    index: Option<usize>,
) -> Option<Choice> {
    let tokens = style::tokens(ui);
    let mut clicked = None;
    ui.columns(2, |columns| {
        let sides = [(Choice::Mine, mine, theirs), (Choice::Theirs, theirs, mine)];
        let colors = super::sound_view::side_colors(merge);
        for ((column, (side, text, other)), color) in columns.iter_mut().zip(sides).zip(colors) {
            let title = RichText::new(choice_label(side)).strong();
            match index {
                Some(index) => {
                    let mut ticked = taken == Some(side);
                    let response = style::check_box(column, &mut ticked, title)
                        .on_hover_text("Keep this side's value in the result");
                    let label = format!(
                        "{} for conflict {index} {}",
                        choice_label(side),
                        conflict.location
                    );
                    column.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label(label.as_str());
                    });
                    if response.clicked() && taken != Some(side) {
                        clicked = Some(side);
                    }
                }
                None => {
                    column.label(title);
                }
            }
            column.add_space(4.0);
            let other: Vec<&str> = other.lines().collect();
            let what = conflict
                .location
                .rsplit_once(": ")
                .map_or("", |(_, what)| what);
            let edge = if taken == Some(side) {
                tokens.accent
            } else {
                color
            };
            egui::Frame::new()
                .stroke(egui::Stroke::new(
                    if taken == Some(side) { 2.0 } else { 1.0 },
                    edge,
                ))
                .fill(color.gamma_multiply(0.07))
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(8))
                .show(column, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt(("merge_value", side == Choice::Mine))
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for (at, line) in text.lines().enumerate() {
                                // Guitar Pro's stored numbers say more as bars.
                                if let Some(numbers) = value_marks::parameters(line) {
                                    let theirs = other
                                        .get(at)
                                        .and_then(|line| value_marks::parameters(line));
                                    value_marks::bars(ui, &numbers, theirs.as_deref(), color);
                                    continue;
                                }
                                value_marks::show(ui, what, line, |words| {
                                    let rich = RichText::new(words);
                                    if other.contains(&line) {
                                        rich
                                    } else {
                                        rich.color(color).strong()
                                    }
                                });
                            }
                        });
                });
        }
    });
    clicked
}

/// Width of each side's page, in points.
const PAGE_WIDTH: f32 = 340.0;

/// Each side's page where the conflict shows: for a line break the page with its bar,
/// marked; for a track's line layout the first page where the two sides' lines part,
/// with that line marked.
fn layout_pages(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    index: usize,
    conflict: &MergeConflict,
    track: Option<usize>,
    fonts: &gscore_layout::Fonts,
    music: gscore_layout::MusicFontChoice,
) {
    let layouts = merge.page_layouts(index, track, fonts);
    let Some((_, (mine, theirs))) = layouts.as_ref() else {
        return;
    };
    let bars = conflict.bar.and_then(|bar| {
        conflict
            .sides
            .or_else(|| merge.bar_origins.get(bar).copied())
    });
    // Where the two sides' lines first start on different bars.
    let parting = match (mine, theirs) {
        (Some(mine), Some(theirs)) => {
            let (mine, theirs) = (line_starts(mine), line_starts(theirs));
            mine.iter()
                .zip(&theirs)
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| mine.len().min(theirs.len()))
        }
        _ => 0,
    };
    ui.horizontal_top(|ui| {
        for (side, layout) in [(Choice::Mine, mine), (Choice::Theirs, theirs)] {
            ui.vertical(|ui| {
                let Some(layout) = layout else {
                    ui.label(RichText::new(choice_label(side)).strong());
                    ui.label(RichText::new("The pages could not be laid out.").weak());
                    return;
                };
                let whole_line = conflict.location.ends_with("line break");
                let mark = match bars {
                    Some(origin) => {
                        let bar = match side {
                            Choice::Mine => origin.mine,
                            Choice::Theirs => origin.theirs,
                        };
                        bar.and_then(|bar| {
                            if whole_line {
                                let system = layout
                                    .places
                                    .measures
                                    .iter()
                                    .find(|measure| measure.measure.get() == bar)?
                                    .system;
                                line_box(layout, system, &fonts.music)
                            } else {
                                measure_box(layout, bar, &fonts.music)
                            }
                        })
                    }
                    None => line_box(layout, parting, &fonts.music),
                };
                let page = mark.map_or(0, |mark| {
                    layout
                        .pages
                        .iter()
                        .rposition(|page| page.origin.y <= mark.origin.y)
                        .unwrap_or(0)
                });
                ui.label(
                    RichText::new(format!(
                        "{} \u{00b7} page {} of {}",
                        choice_label(side),
                        page.saturating_add(1),
                        layout.pages.len()
                    ))
                    .strong(),
                );
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, style::tokens(ui).text_weak))
                    .show(ui, |ui| {
                        crate::app::settings_page::paint_page(
                            ui,
                            layout,
                            page,
                            PAGE_WIDTH,
                            music,
                            &format!("{} page {}", choice_label(side), page.saturating_add(1)),
                            &mark
                                .map(|mark| (mark, CONFLICT))
                                .into_iter()
                                .collect::<Vec<_>>(),
                        );
                    });
            });
            ui.add_space(16.0);
        }
    });
}

/// The first bar of each line of a layout.
fn line_starts(layout: &Layout) -> Vec<usize> {
    let mut starts: Vec<usize> = Vec::new();
    let mut system = None;
    for measure in &layout.places.measures {
        if system != Some(measure.system) {
            system = Some(measure.system);
            starts.push(measure.measure.get());
        }
    }
    starts
}

/// A value without the quotes around a text.
fn unquoted(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use gscore_model::testing::{self, TestNote};
    use gscore_model::{
        BeatIndex, BeatPosition, ConflictKind, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex,
    };

    use super::{BarSign, HighlightTarget, MergeTab, is_about, target};

    /// A track's row marks the track's changes, a sign's row only that sign.
    #[test]
    fn a_row_frames_only_what_it_is_about() {
        let place = |kind, location: &str, track| gscore_model::MergeConflict {
            kind,
            location: location.to_owned(),
            detail: String::new(),
            bar: Some(0),
            track,
            voice: None,
            beat: None,
            sides: None,
            values: None,
        };
        let section = HighlightTarget::Sign(BarSign::Section);
        let line = HighlightTarget::Sign(BarSign::End);
        let sound = HighlightTarget::Sign(BarSign::Sound(0));
        let beat = HighlightTarget::Beat { voice: 0, beat: 0 };
        let of_track = place(ConflictKind::Beat, "bar 1, Track 1, beat 1", Some(0));
        let of_section = place(ConflictKind::BarHeader, "bar 1: section", None);
        let whole = place(ConflictKind::BarStructure, "bar 1", None);
        let told = |place| [section, line, sound, beat].map(|target| is_about(place, target));
        assert_eq!(told(&of_track), [false, false, true, true]);
        assert_eq!(told(&of_section), [true, false, false, false]);
        assert_eq!(told(&whole), [true; 4]);
    }

    fn merged_tab(mine: &gscore_model::Song, theirs: &gscore_model::Song) -> MergeTab {
        let merged = gscore_sound_state::merge_all_two(mine, theirs, Default::default());
        MergeTab::new(crate::tasks::MergedLoad {
            base: Box::new(mine.clone()),
            mine: Box::new(mine.clone()),
            theirs: Box::new(theirs.clone()),
            song: Box::new(merged.song),
            model_conflicts: merged.score.conflicts,
            sound_conflicts: merged.sound.conflicts,
            bar_origins: merged.score.bar_origins,
            track_origins: merged.score.track_origins,
            output_path: std::path::PathBuf::from("merged.gp"),
            output_chosen: false,
            name: "merged.gp".to_owned(),
            labels: ("mine".to_owned(), "theirs".to_owned()),
            two_way: true,
        })
    }

    #[test]
    fn a_text_only_beat_conflict_targets_the_beat_text_in_a_two_way_merge() {
        let note = [TestNote::new(1, 5)];
        let base = testing::song_with_notes(&[(4, &note), (4, &note), (4, &[]), (4, &[])]).unwrap();
        let at = BeatPosition {
            staff: StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let mut mine = base.clone();
        let _ = mine.set_beat_text(at, "Mine").unwrap();
        let mut theirs = base.clone();
        let _ = theirs.set_beat_text(at, "Theirs").unwrap();
        let merge = merged_tab(&mine, &theirs);
        let conflict = merge
            .conflicts
            .iter()
            .find(|conflict| conflict.kind == ConflictKind::Beat)
            .unwrap_or_else(|| panic!("a beat conflict: {:?}", merge.conflicts));
        assert_eq!(
            target(&merge, conflict),
            HighlightTarget::BeatText { voice: 0, beat: 0 }
        );
    }

    #[test]
    fn a_lyrics_conflict_targets_the_lyrics() {
        let note = [TestNote::new(1, 5)];
        let base = testing::song_with_notes(&[(4, &note), (4, &note), (4, &[]), (4, &[])]).unwrap();
        let mut mine = base.clone();
        let _ = mine
            .set_lyric_line(TrackIndex::new(0), 0, MeasureIndex::new(0), "mine words")
            .unwrap();
        let mut theirs = base.clone();
        let _ = theirs
            .set_lyric_line(TrackIndex::new(0), 0, MeasureIndex::new(0), "theirs words")
            .unwrap();
        let merge = merged_tab(&mine, &theirs);
        let conflict = merge
            .conflicts
            .iter()
            .find(|conflict| conflict.location.ends_with("lyrics"))
            .unwrap_or_else(|| panic!("a lyrics conflict: {:?}", merge.conflicts));
        assert_eq!(target(&merge, conflict), HighlightTarget::Lyrics);
    }
}
