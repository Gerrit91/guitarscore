//! The right-hand change list: every change of the two songs in groups — bars (clickable:
//! choosing one shows it in the grid and the old/new preview), song/layout summaries,
//! track changes and sound switches (a switch jumps to its bar), then the decoded sound
//! differences (`SoundDiff`) per track, buses and master chain.

use egui::{Color32, RichText, ScrollArea};
use gscore_model::diff::{BarPair, SoundSwitchChange, TrackDiff};
use gscore_model::{Song, TrackIndex};

use super::bar::{LineKind, change_lines};
use super::{BarStatus, DiffAction, DiffTab, count, field_line, pair_measures, sound};

/// Colours of an added and a removed line (the +/− counts' colours).
const ADDED: Color32 = count::PLUS;
const REMOVED: Color32 = count::MINUS;

fn track_name(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track)).map_or_else(
        || format!("Track {}", track.saturating_add(1)),
        |view| view.name().to_owned(),
    )
}

fn change_bar_label(pair: BarPair) -> String {
    match pair {
        BarPair::Same { old, new } | BarPair::Changed { old, new } => {
            if old == new {
                format!("bar {}", new.saturating_add(1))
            } else {
                format!(
                    "bar {} (was {})",
                    new.saturating_add(1),
                    old.saturating_add(1)
                )
            }
        }
        BarPair::Inserted { new } => format!("bar {}", new.saturating_add(1)),
        BarPair::Removed { old } => format!("old bar {}", old.saturating_add(1)),
    }
}

/// The alignment column where `old`/`new` bar numbers sit, for jumping from a sound switch.
fn column_of_bar(diff: &DiffTab, old: Option<usize>, new: Option<usize>) -> Option<usize> {
    (0..diff.bar_count()).find(|&column| {
        let Some(pair) = diff.pair(column) else {
            return false;
        };
        let (pair_old, pair_new) = pair_measures(pair);
        match (new, old) {
            (Some(new), _) => pair_new == Some(new),
            (None, Some(old)) => pair_old == Some(old),
            (None, None) => false,
        }
    })
}

fn switch_line(change: &SoundSwitchChange) -> String {
    let bar = change
        .new_bar
        .or(change.old_bar)
        .map_or_else(String::new, |bar| {
            format!("bar {}: ", bar.saturating_add(1))
        });
    let before = change.before.as_deref().unwrap_or("nothing");
    let after = change.after.as_deref().unwrap_or("nothing");
    format!("sound switch {bar}{before} -> {after}")
}

/// Draws the whole right-hand changes panel.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    actions: &mut Vec<DiffAction>,
) {
    let old_song = &diff.old_song;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.label(RichText::new("Changes").strong());
                ui.add_space(4.0);
                show_bars(ui, diff, new_song, actions);
                show_song_changes(ui, diff);
                show_track_changes(ui, diff, old_song, new_song, actions);
                egui::CollapsingHeader::new(RichText::new("Sound differences").strong())
                    .id_salt("diff_changes_sound")
                    .default_open(true)
                    .show(ui, |ui| {
                        sound::show(ui, &diff.sound_diff);
                    });
            });
    });
}

fn show_bars(ui: &mut egui::Ui, diff: &DiffTab, new_song: &Song, actions: &mut Vec<DiffAction>) {
    let columns: Vec<usize> = (0..diff.bar_count())
        .filter(|&column| {
            diff.pair(column)
                .is_some_and(|pair| BarStatus::of(pair).is_change())
        })
        .collect();
    if columns.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(RichText::new(format!("Bars ({})", columns.len())).strong())
        .id_salt("diff_changes_bars")
        .default_open(true)
        .show(ui, |ui| {
            for column in columns {
                show_bar_change(ui, diff, new_song, column, actions);
            }
        });
}

/// A clickable row of the change list: its text over a light wash of `tint` while it is
/// chosen (two colours: left half and right half, a changed bar's red and green), a fainter
/// one under the pointer. Readable in both themes, unlike the accent's selection fill.
fn change_row(
    ui: &mut egui::Ui,
    text: RichText,
    selected: bool,
    tint: (Color32, Color32),
) -> egui::Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
    let alpha = if selected {
        0.22
    } else if response.hovered() {
        0.10
    } else {
        0.0
    };
    if alpha > 0.0 {
        let rect = response.rect.expand2(egui::vec2(5.0, 2.0));
        let (left, right) = tint;
        let middle = rect.center().x;
        let halves = [
            egui::Rect::from_min_max(rect.min, egui::pos2(middle, rect.max.y)),
            egui::Rect::from_min_max(egui::pos2(middle, rect.min.y), rect.max),
        ];
        let shapes = if left == right {
            vec![egui::Shape::rect_filled(
                rect,
                3.0,
                left.gamma_multiply(alpha),
            )]
        } else {
            vec![
                egui::Shape::rect_filled(
                    halves[0],
                    egui::CornerRadius {
                        nw: 3,
                        sw: 3,
                        ne: 0,
                        se: 0,
                    },
                    left.gamma_multiply(alpha),
                ),
                egui::Shape::rect_filled(
                    halves[1],
                    egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: 3,
                        se: 3,
                    },
                    right.gamma_multiply(alpha),
                ),
            ]
        };
        ui.painter().set(background, egui::Shape::Vec(shapes));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// The wash of a bar's row: green for an inserted bar, red for a removed one, red and
/// green for a changed one (as its cells in the grid).
fn bar_tint(status: BarStatus) -> (Color32, Color32) {
    match status {
        BarStatus::Inserted => (ADDED, ADDED),
        BarStatus::Removed => (REMOVED, REMOVED),
        BarStatus::Same | BarStatus::Changed => (REMOVED, ADDED),
    }
}

/// A change line in its colour: an addition green, a removal red, a change plain.
fn line_text(text: String, kind: LineKind) -> RichText {
    let text = RichText::new(text);
    match kind {
        LineKind::Added => text.color(ADDED),
        LineKind::Removed => text.color(REMOVED),
        LineKind::Changed => text.weak(),
    }
}

/// One changed bar: "bar 5 +3" (click: show it), its details folded away until asked for:
/// the preview shows the change already, so the list stays short.
fn show_bar_change(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    column: usize,
    actions: &mut Vec<DiffAction>,
) {
    let Some(pair) = diff.pair(column) else {
        return;
    };
    let status = BarStatus::of(pair);
    let selected = diff.selected_bar == column;
    let lines = count::bar(diff, column);
    let id = ui.make_persistent_id(("diff_bar_change", column));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
        .show_header(ui, |ui| {
            let text = RichText::new(change_bar_label(pair)).strong();
            let response = change_row(ui, text, selected, bar_tint(status))
                .on_hover_text("Show this bar in the grid and the old/new view");
            if response.clicked() {
                actions.push(DiffAction::SelectBar(column));
            }
            lines.show(ui, false);
        })
        .body(|ui| show_bar_details(ui, diff, new_song, column, pair, actions));
}

/// The folded-away details of a changed bar: its header changes, then per track its beat
/// and note changes (a track line chooses that track).
fn show_bar_details(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    column: usize,
    pair: BarPair,
    actions: &mut Vec<DiffAction>,
) {
    let status = BarStatus::of(pair);
    let selected = diff.selected_bar == column;
    let (old_measure, new_measure) = pair_measures(pair);
    let mut listed = false;
    for header in &diff.song_diff.headers {
        if header.old == old_measure && header.new == new_measure && !header.fields.is_empty() {
            listed = true;
            for field in &header.fields {
                ui.label(format!("\u{2022} {}", field_line(field)));
            }
        }
    }
    for (track_index, track) in diff.song_diff.tracks.iter().enumerate() {
        let TrackDiff::Matched { new, .. } = track else {
            continue;
        };
        let Some(bar_diff) = diff.track_bar_diff(track_index, old_measure, new_measure) else {
            continue;
        };
        let lines = change_lines(bar_diff);
        if lines.is_empty() {
            continue;
        }
        listed = true;
        let track_selected = selected && diff.selected_track == track_index;
        let label = format!(
            "Track {}: {}",
            new.saturating_add(1),
            track_name(new_song, *new)
        );
        if change_row(ui, RichText::new(label), track_selected, bar_tint(status))
            .on_hover_text("Show this change in the old/new view")
            .clicked()
        {
            actions.push(DiffAction::SelectBar(column));
            actions.push(DiffAction::SelectTrack(track_index));
        }
        for line in lines {
            ui.label(line_text(format!("    {}", line.text), line.kind));
        }
    }
    if !listed {
        // An inserted or removed empty bar, or a change only in fields not shown above.
        let reason = match status {
            BarStatus::Inserted => "Inserted bar".to_owned(),
            BarStatus::Removed => "Removed bar".to_owned(),
            _ => "No note changes".to_owned(),
        };
        ui.label(RichText::new(reason).weak());
    }
}

fn show_song_changes(ui: &mut egui::Ui, diff: &DiffTab) {
    if diff.song_diff.song.is_empty() && diff.song_diff.summaries.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(RichText::new("Song and layout").strong())
        .id_salt("diff_changes_song")
        .default_open(true)
        .show(ui, |ui| {
            for field in &diff.song_diff.song {
                ui.label(format!("\u{2022} {}", field_line(field)));
            }
            for summary in &diff.song_diff.summaries {
                // The UI font has no arrow glyph; the model's line uses one.
                let line = summary.line().replace('\u{2192}', "->");
                ui.label(format!("\u{2022} {line}"));
            }
        });
}

fn show_track_changes(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    old_song: &Song,
    new_song: &Song,
    actions: &mut Vec<DiffAction>,
) {
    let any = diff.song_diff.tracks.iter().any(|track| match track {
        TrackDiff::Added { .. } | TrackDiff::Removed { .. } => true,
        TrackDiff::Matched {
            renamed,
            fields,
            sound_changes,
            ..
        } => renamed.is_some() || !fields.is_empty() || !sound_changes.is_empty(),
    });
    if !any {
        return;
    }
    egui::CollapsingHeader::new(RichText::new("Track changes").strong())
        .id_salt("diff_changes_tracks")
        .default_open(true)
        .show(ui, |ui| {
            for (track_index, track) in diff.song_diff.tracks.iter().enumerate() {
                match track {
                    TrackDiff::Added {
                        new,
                        name,
                        instrument,
                    } => {
                        let display = track_name(new_song, *new);
                        let display = if display.is_empty() {
                            name.clone()
                        } else {
                            display
                        };
                        ui.label(
                            RichText::new(format!(
                                "\u{2022} Track {}: {display} added ({instrument})",
                                new.saturating_add(1)
                            ))
                            .color(ADDED),
                        );
                    }
                    TrackDiff::Removed {
                        old,
                        name,
                        instrument,
                    } => {
                        let display = track_name(old_song, *old);
                        let display = if display.is_empty() {
                            name.clone()
                        } else {
                            display
                        };
                        ui.label(
                            RichText::new(format!(
                                "\u{2022} Track {}: {display} removed ({instrument})",
                                old.saturating_add(1)
                            ))
                            .color(REMOVED),
                        );
                    }
                    TrackDiff::Matched {
                        old,
                        new,
                        renamed,
                        fields,
                        sound_changes,
                        ..
                    } => {
                        let old_name = track_name(old_song, *old);
                        let new_name = track_name(new_song, *new);
                        if renamed.is_some() {
                            ui.label(format!(
                                "\u{2022} Track {}: {new_name} (was {old_name})",
                                new.saturating_add(1)
                            ));
                        }
                        for field in fields {
                            ui.label(format!(
                                "\u{2022} Track {}: {}",
                                new.saturating_add(1),
                                field_line(field)
                            ));
                        }
                        for switch in sound_changes {
                            let line = format!(
                                "\u{2022} Track {}: {}",
                                new.saturating_add(1),
                                switch_line(switch)
                            );
                            let column = column_of_bar(diff, switch.old_bar, switch.new_bar);
                            match column {
                                Some(column) => {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(line).weak())
                                                .frame(false),
                                        )
                                        .on_hover_text("Show this bar")
                                        .clicked()
                                    {
                                        actions.push(DiffAction::SelectBar(column));
                                        actions.push(DiffAction::SelectTrack(track_index));
                                    }
                                }
                                None => {
                                    ui.label(RichText::new(line).weak());
                                }
                            }
                        }
                    }
                }
            }
        });
}
