//! The merge view's centre: the chosen conflict. A conflict in a bar shows the bar as mine
//! and theirs have it, side by side, with every conflict of the bar framed: the side taken
//! framed solid in the accent colour, the other faint; a click on a framed beat takes that
//! side. The merged result follows across the whole width (with a bar of context either
//! side), then what each side changed in the bar. Any other conflict shows its two values.

use std::sync::Arc;

use egui::{Color32, RichText, ScrollArea};
use gscore_layout::Layout;
use gscore_model::{Choice, MergeConflict, Song, TrackStaves};

use super::conflicts::{choice_label, kind_label, place};
use super::{Heard, MergeAction, MergeTab};
use crate::app::bar_preview::{self, Frame, HighlightTarget, ROOMY, range_layout, width_key};
use crate::app::diff::bar::{LineKind, change_lines};
use crate::app::diff::count::{MINUS, PLUS};
use crate::app::icons::{self, Icon};
use crate::app::style;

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

/// A side's play button (stop while it plays) and the "With band" toggle.
fn play_buttons(ui: &mut egui::Ui, merge: &MergeTab, heard: Heard, actions: &mut Vec<MergeAction>) {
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
    if icons::toolbar_button(ui, icon, &text, &tip).clicked() {
        actions.push(MergeAction::Play((!playing).then_some(heard)));
    }
    if icons::toggle_button(
        ui,
        Icon::Band,
        &format!("With band ({name})"),
        "With band: play every track at these bars, not only the one shown",
        merge.with_band,
    )
    .clicked()
    {
        actions.push(MergeAction::Band);
    }
}

/// Lays out the chosen conflict's previews unless they are laid out for this width.
fn ensure_preview(merge: &mut MergeTab, song: &Song, fonts: &gscore_layout::Fonts, width: f32) {
    let Some(conflict) = merge.row(merge.chosen) else {
        merge.preview = None;
        return;
    };
    let track = conflict.track.unwrap_or(merge.selected_track);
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
    let origin = merge.bar_origins.get(bar).copied().unwrap_or_default();
    let tracks = merge.track_origins.get(track).copied().unwrap_or_default();
    // Mine and theirs share the width, side by side.
    let half = (width - 16.0) / 2.0;
    let mine = side(
        merge.side_song(true),
        (origin.mine, tracks.mine),
        0,
        fonts,
        half,
        merge.staves,
        "mine",
    );
    let theirs = side(
        merge.side_song(false),
        (origin.theirs, tracks.theirs),
        0,
        fonts,
        half,
        merge.staves,
        "theirs",
    );
    let result = side(
        song,
        (Some(bar), Some(track)),
        1,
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
    });
}

/// The conflicts of merged bar `bar` that concern `track` (or the whole bar), with their
/// indices.
fn bar_conflicts(merge: &MergeTab, bar: usize, track: usize) -> Vec<(usize, &MergeConflict)> {
    merge
        .conflicts
        .iter()
        .enumerate()
        .filter(|(_, conflict)| {
            conflict.bar == Some(bar) && conflict.track.is_none_or(|row| row == track)
        })
        .collect()
}

/// Where a conflict sits in a preview whose first bar is the conflict's bar minus `offset`.
fn target(conflict: &MergeConflict) -> HighlightTarget {
    match (conflict.voice, conflict.beat) {
        (Some(voice), Some(beat)) => HighlightTarget::Beat { voice, beat },
        _ => HighlightTarget::Bar,
    }
}

/// Draws the centre.
pub(super) fn show(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 6))
            .show(ui, |ui| {
                if let Some(change) = merge.auto_row(merge.chosen).cloned() {
                    auto_section(ui, merge, song, &change, look, actions);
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
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind_label(conflict.kind)).size(18.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new(place(song, &conflict)).size(13.0));
                });
                // A bar with several conflicts can be decided at once.
                let several = conflict.bar.is_some_and(|bar| {
                    let track = conflict.track.unwrap_or(merge.selected_track);
                    bar_conflicts(merge, bar, track).len() > 1
                });
                if several {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        for side in [Choice::Mine, Choice::Theirs] {
                            let text =
                                format!("Take {} for this bar", choice_label(side).to_lowercase());
                            if ui
                                .button(text)
                                .on_hover_text("Decide every conflict of this bar this way")
                                .clicked()
                            {
                                actions.push(MergeAction::TakeBar(side));
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                if conflict.bar.is_some() {
                    match look.fonts {
                        Some(fonts) => bar_section(ui, merge, song, fonts, look, actions),
                        None => {
                            ui.label("The music font could not be loaded.");
                        }
                    }
                } else {
                    if let Some(side) = values(ui, &conflict, taken, index) {
                        actions.push(MergeAction::Choose {
                            conflict: index,
                            choice: side,
                        });
                    }
                    super::sound_view::boards(ui, merge, &conflict);
                }
            });
    });
}

/// A change merged by itself: where it is, the side it came from and, in a bar, the bar
/// as mine, theirs and the result have it.
fn auto_section(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    change: &super::auto::AutoChange,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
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
    super::sound_view::boards(ui, merge, &change.place);
    ui.add_space(6.0);
    if change.place.bar.is_some() {
        match look.fonts {
            Some(fonts) => bar_section(ui, merge, song, fonts, look, actions),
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
    let (bar, track) = (editing.bar, editing.track);
    merge.editing = Some(editing);
    let Some(preview) = merge.preview.as_ref() else {
        return;
    };
    let in_bar = bar_conflicts(merge, bar, track);
    let _ = sides(ui, merge, preview, &in_bar, look, (false, None));
}

/// Mine and theirs side by side, the result below, and what each side changed.
fn bar_section(
    ui: &mut egui::Ui,
    merge: &mut MergeTab,
    song: &Song,
    fonts: &gscore_layout::Fonts,
    look: Look<'_>,
    actions: &mut Vec<MergeAction>,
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
    let track = conflict.track.unwrap_or(merge.selected_track);
    let in_bar = bar_conflicts(merge, bar, track);
    if let Some((conflict, choice)) = sides(
        ui,
        merge,
        preview,
        &in_bar,
        look,
        (decide, Some(&mut *actions)),
    ) {
        actions.push(MergeAction::Choose { conflict, choice });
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
            play_buttons(ui, merge, Heard::Result, actions);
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
        });
        let local = bar.saturating_sub(*first);
        let frames: Vec<Frame> = in_bar
            .iter()
            .map(|&(index, conflict)| Frame {
                width: if index == merge.chosen { 2.0 } else { 1.0 },
                ..Frame::wash(local, target(conflict), CONFLICT)
            })
            .collect();
        match layout {
            Ok(layout) => {
                let _ = bar_preview::paint(
                    ui,
                    "Result bar preview",
                    layout,
                    *span,
                    Some(local),
                    &frames,
                    Look {
                        zoom: look.zoom * scale,
                        ..look
                    },
                );
            }
            Err(error) => {
                ui.label(format!("The result could not be drawn: {error}"));
            }
        }
    }
    ui.add_space(8.0);
    // What each side changed in the bar, from the common version; without one, how
    // theirs differs from mine (mine stands in for the original).
    let (mine_diff, theirs_diff) = merge.side_diffs();
    let two_way = merge.two_way;
    ui.columns(2, |columns| {
        for (column, (name, shown, diff)) in columns.iter_mut().zip([
            ("Mine", &preview.mine, mine_diff),
            ("Theirs", &preview.theirs, theirs_diff),
        ]) {
            let heading = match (two_way, name) {
                (true, "Mine") => continue,
                (true, _) => "How theirs differs from mine".to_owned(),
                (false, _) => format!("What {} changed", name.to_lowercase()),
            };
            column.label(RichText::new(heading).strong());
            let Side::Shown { bar, track, .. } = shown else {
                continue;
            };
            let lines = diff
                .tracks
                .iter()
                .find_map(|track_diff| match track_diff {
                    gscore_model::diff::TrackDiff::Matched { new, bars, .. } if new == track => {
                        bars.iter().find(|changed| changed.new == Some(*bar))
                    }
                    _ => None,
                })
                .map(change_lines)
                .unwrap_or_default();
            if lines.is_empty() {
                column.label(RichText::new("Nothing in this bar").weak());
            }
            for line in lines {
                let text = RichText::new(format!("\u{2022} {}", line.text));
                column.label(match line.kind {
                    LineKind::Added => text.color(PLUS),
                    LineKind::Removed => text.color(MINUS),
                    LineKind::Changed => text,
                });
            }
        }
    });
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
    let taken = merge.taken(index) == Some(side);
    let mut ticked = taken;
    let response = ui
        .checkbox(&mut ticked, title)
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

/// Mine's and theirs' bar side by side, every conflict of `in_bar` framed (the side taken
/// solid); with `clickable`, a click on a framed beat returns that conflict and side.
fn sides(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    preview: &MergePreview,
    in_bar: &[(usize, &MergeConflict)],
    look: Look<'_>,
    (clickable, mut actions): (bool, Option<&mut Vec<MergeAction>>),
) -> Option<(usize, Choice)> {
    let tokens = style::tokens(ui);
    let side_frames = |side: Choice| -> Vec<Frame> {
        in_bar
            .iter()
            .map(|&(index, conflict)| {
                let taken = merge.taken(index) == Some(side);
                let (color, fill, edge, width) = if taken {
                    (tokens.accent, 0.16, 1.0, 2.0)
                } else {
                    (tokens.text_weak, 0.04, 0.6, 1.0)
                };
                Frame {
                    measure: 0,
                    target: target(conflict),
                    color,
                    fill,
                    edge,
                    width,
                    hit: clickable.then_some(index),
                }
            })
            .collect()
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
                    ..
                } => {
                    let title = format!("{name} \u{00b7} bar {}", bar.saturating_add(1));
                    let picked = column
                        .horizontal(|row| {
                            if let Some(actions) = actions.as_deref_mut() {
                                let heard = if side == Choice::Mine {
                                    Heard::Mine
                                } else {
                                    Heard::Theirs
                                };
                                play_buttons(row, merge, heard, actions);
                            }
                            side_check(row, merge, side, &title, clickable)
                        })
                        .inner;
                    if let Some(side) = picked {
                        clicked = Some(side);
                    }
                    match layout {
                        Ok(layout) => {
                            let hit = bar_preview::paint(
                                column,
                                &format!("{name} bar preview"),
                                layout,
                                *span,
                                None,
                                &side_frames(side),
                                Look {
                                    zoom: look.zoom * scale,
                                    ..look
                                },
                            );
                            if let Some(hit) = hit {
                                clicked = Some((hit, side));
                            }
                        }
                        Err(error) => {
                            column.label(format!("The bar could not be drawn: {error}"));
                        }
                    }
                }
                Side::Absent(reason) => {
                    if let Some(side) = side_check(column, merge, side, name, clickable) {
                        clicked = Some(side);
                    }
                    column.label(RichText::new(reason).weak());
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
    let Some((mine, theirs)) = parsed else {
        ui.label(&conflict.detail);
        return None;
    };
    egui::Grid::new("merge_values")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            for (side, value) in [(Choice::Mine, mine), (Choice::Theirs, theirs)] {
                let mut ticked = taken == Some(side);
                let response = ui
                    .checkbox(&mut ticked, choice_label(side))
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

/// A value without the quotes around a text.
fn unquoted(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(value)
}
