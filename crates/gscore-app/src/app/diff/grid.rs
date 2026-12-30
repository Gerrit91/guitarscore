//! The diff's aligned song grid: aligned bar columns (from `SongDiff::bars`) and, per
//! track, an old row and a new row (an added track only a new row, a removed track only an
//! old row). Bars only on one side are gaps on the other side; cells are coloured by
//! status (same: track colour; changed: amber; inserted/added: green; removed: red).

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use gscore_model::diff::{BarPair, SongDiff, TrackDiff};
use gscore_model::{MeasureIndex, Song, TrackIndex};

use super::style;
use super::{BarStatus, DiffAction, DiffTab, pair_measures};

/// Height of the ruler with the aligned bar numbers and change marks.
const RULER_HEIGHT: f32 = 28.0;
/// Height of one track-side row.
const ROW_HEIGHT: f32 = 20.0;
/// Width of one aligned bar column at zoom 1.
const COLUMN_WIDTH: f32 = 28.0;
/// Width of the track label column.
const LABEL_WIDTH: f32 = 190.0;
/// Colour of an inserted or added bar.
const ADDED: Color32 = Color32::from_rgb(0x2E, 0xA0, 0x43);
/// Colour of a removed bar.
const REMOVED: Color32 = Color32::from_rgb(0xD1, 0x3A, 0x43);
/// The faint mark of a gap (a bar only on the other side).
const GAP: Color32 = Color32::from_rgb(0x3A, 0x3D, 0x43);

/// Which side of a track a grid row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Old,
    New,
}

/// One row of the diff grid: one side of one track.
struct Row {
    track_diff: usize,
    side: Side,
    name: String,
    badge: &'static str,
    badge_color: Color32,
    color: Color32,
    /// The track's index in its side's song (old for `Old`, new for `New`).
    track: Option<usize>,
    /// Longer text for the hover label (instrument, rename).
    detail: String,
}

/// The grid's height that fits all rows (within the panel's limits).
pub(super) fn default_height(song_diff: &SongDiff) -> f32 {
    let rows = row_count(song_diff) as f32;
    (RULER_HEIGHT + rows * ROW_HEIGHT + 10.0).clamp(100.0, 390.0)
}

fn row_count(song_diff: &SongDiff) -> usize {
    song_diff
        .tracks
        .iter()
        .map(|track| match track {
            TrackDiff::Matched { .. } => 2,
            TrackDiff::Added { .. } | TrackDiff::Removed { .. } => 1,
        })
        .sum()
}

fn track_name(song: &Song, track: usize) -> Option<String> {
    song.track(TrackIndex::new(track))
        .map(|view| view.name().to_owned())
}

fn track_color(song: &Song, track: usize) -> Color32 {
    let Some(view) = song.track(TrackIndex::new(track)) else {
        return style::TOKENS.accent;
    };
    let (red, green, blue) = view.color().parts();
    Color32::from_rgb(red, green, blue)
}

fn track_instrument(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track)).map_or_else(
        || "no track".to_owned(),
        |view| {
            view.instrument_name()
                .map_or_else(|| format!("{:?}", view.instrument_kind()), str::to_owned)
        },
    )
}

/// The grid rows for `diff`, in track order (matched tracks have old then new).
fn rows(diff: &DiffTab, old_song: &Song, new_song: &Song) -> Vec<Row> {
    let mut rows = Vec::new();
    for (track_diff, track) in diff.song_diff.tracks.iter().enumerate() {
        match track {
            TrackDiff::Matched {
                old,
                new,
                renamed,
                fields,
                ..
            } => {
                let old_name = track_name(old_song, *old)
                    .or_else(|| renamed.as_ref().map(|names| names.0.clone()))
                    .unwrap_or_else(|| format!("Track {}", old + 1));
                let new_name = track_name(new_song, *new)
                    .or_else(|| renamed.as_ref().map(|names| names.1.clone()))
                    .unwrap_or_else(|| format!("Track {}", new + 1));
                let old_detail = format!(
                    "old: {old_name} \u{00b7} {}",
                    track_instrument(old_song, *old)
                );
                let mut new_detail = format!(
                    "new: {new_name} \u{00b7} {}",
                    track_instrument(new_song, *new)
                );
                if let Some((before, after)) = renamed {
                    new_detail.push_str(&format!(" \u{00b7} renamed from {before}"));
                    let _ = after;
                }
                if !fields.is_empty() {
                    new_detail.push_str(&format!(" \u{00b7} {} field change(s)", fields.len()));
                }
                rows.push(Row {
                    track_diff,
                    side: Side::Old,
                    name: old_name.clone(),
                    badge: "old",
                    badge_color: Color32::from_rgb(0x80, 0x86, 0x90),
                    color: track_color(old_song, *old),
                    track: Some(*old),
                    detail: old_detail,
                });
                rows.push(Row {
                    track_diff,
                    side: Side::New,
                    name: new_name,
                    badge: "new",
                    badge_color: style::TOKENS.accent,
                    color: track_color(new_song, *new),
                    track: Some(*new),
                    detail: new_detail,
                });
            }
            TrackDiff::Added {
                new,
                name,
                instrument,
            } => {
                let name = track_name(new_song, *new)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| name.clone());
                rows.push(Row {
                    track_diff,
                    side: Side::New,
                    detail: format!("added in new: {name} \u{00b7} {instrument}"),
                    name,
                    badge: "added",
                    badge_color: ADDED,
                    color: track_color(new_song, *new),
                    track: Some(*new),
                });
            }
            TrackDiff::Removed {
                old,
                name,
                instrument,
            } => {
                let name = track_name(old_song, *old)
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| name.clone());
                rows.push(Row {
                    track_diff,
                    side: Side::Old,
                    detail: format!("removed from old: {name} \u{00b7} {instrument}"),
                    name,
                    badge: "removed",
                    badge_color: REMOVED,
                    color: track_color(old_song, *old),
                    track: Some(*old),
                });
            }
        }
    }
    rows
}

/// The measures of the old and new side for an aligned pair.
fn measures(pair: BarPair) -> (Option<usize>, Option<usize>) {
    pair_measures(pair)
}

/// The status of `row` in the aligned bar `pair`, or `None` when this side has no bar
/// (a gap).
fn cell_status(diff: &DiffTab, row: &Row, pair: BarPair) -> Option<BarStatus> {
    let (old, new) = measures(pair);
    match row.side {
        Side::Old => old?,
        Side::New => new?,
    };
    let track = row.track?;
    let _ = track;
    match diff.song_diff.tracks.get(row.track_diff) {
        Some(TrackDiff::Added { .. }) if row.side == Side::New => Some(BarStatus::Inserted),
        Some(TrackDiff::Removed { .. }) if row.side == Side::Old => Some(BarStatus::Removed),
        Some(TrackDiff::Matched { .. }) => match pair {
            BarPair::Same { .. } => Some(BarStatus::Same),
            BarPair::Inserted { .. } => Some(BarStatus::Inserted),
            BarPair::Removed { .. } => Some(BarStatus::Removed),
            BarPair::Changed { .. } => {
                // A section or a tempo is every track's: the ruler's mark alone shows it.
                if diff.track_bar_diff(row.track_diff, old, new).is_some() {
                    Some(BarStatus::Changed)
                } else {
                    Some(BarStatus::Same)
                }
            }
        },
        _ => None,
    }
}

/// Whether the cell's measure holds notes in its side's song.
fn cell_has_notes(
    row: &Row,
    column: usize,
    old_song: &Song,
    new_song: &Song,
    diff: &DiffTab,
) -> bool {
    let Some(pair) = diff.pair(column) else {
        return false;
    };
    let (old, new) = measures(pair);
    let (song, measure) = match row.side {
        Side::Old => (old_song, old),
        Side::New => (new_song, new),
    };
    let Some(measure) = measure else {
        return false;
    };
    let Some(track) = row.track else {
        return false;
    };
    song.track(TrackIndex::new(track))
        .and_then(|view| view.measure(MeasureIndex::new(measure)))
        .is_some_and(|view| view.has_notes())
}

/// Blends `color` into `background` by `percent` of the colour (the rest background).
fn dim(color: Color32, background: Color32, color_percent: u32) -> Color32 {
    let rest = 100_u32.saturating_sub(color_percent.min(100));
    let mix = |foreground: u8, behind: u8| -> u8 {
        let value = (u32::from(foreground)
            .saturating_mul(color_percent.min(100))
            .saturating_add(u32::from(behind).saturating_mul(rest)))
        .saturating_div(100)
        .min(255);
        value as u8
    };
    Color32::from_rgb(
        mix(color.r(), background.r()),
        mix(color.g(), background.g()),
        mix(color.b(), background.b()),
    )
}

/// The colour of a status cell: unchanged bars are dimmed into the grid background so
/// the changes stand out. As in a code diff, a changed bar is red on its old row (the
/// version that went) and green on its new row (the one that came).
fn status_color(
    status: BarStatus,
    side: Side,
    track_color: Color32,
    background: Color32,
) -> Color32 {
    match (status, side) {
        (BarStatus::Same, _) => dim(track_color, background, 30),
        (BarStatus::Inserted, _) | (BarStatus::Changed, Side::New) => ADDED,
        (BarStatus::Removed, _) | (BarStatus::Changed, Side::Old) => REMOVED,
    }
}

/// The colours of a column's status mark in the ruler, left half and right half: a changed
/// bar is half red, half green.
fn status_mark_colors(status: BarStatus) -> Option<(Color32, Color32)> {
    match status {
        BarStatus::Same => None,
        BarStatus::Changed => Some((REMOVED, ADDED)),
        BarStatus::Inserted => Some((ADDED, ADDED)),
        BarStatus::Removed => Some((REMOVED, REMOVED)),
    }
}

/// The ruler/accessible name of an aligned bar column.
fn bar_title(pair: BarPair) -> String {
    match pair {
        BarPair::Same { old, new } | BarPair::Changed { old, new } => {
            if old == new {
                format!("bar {}", new.saturating_add(1))
            } else {
                format!(
                    "bar {} (old {})",
                    new.saturating_add(1),
                    old.saturating_add(1)
                )
            }
        }
        BarPair::Inserted { new } => format!("bar {} (inserted)", new.saturating_add(1)),
        BarPair::Removed { old } => format!("old bar {} (removed)", old.saturating_add(1)),
    }
}

/// Draws the diff grid into the bottom panel.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    actions: &mut Vec<DiffAction>,
    zoom: f32,
) {
    let old_song = &diff.old_song;
    let rows = rows(diff, old_song, new_song);
    let columns = diff.bar_count();
    let zoom = if zoom.is_finite() {
        zoom.clamp(0.5, 2.0)
    } else {
        1.0
    };
    let mw = (COLUMN_WIDTH * zoom).max(14.0);
    let matrix_width = columns as f32 * mw;
    let total_width = (LABEL_WIDTH + matrix_width).max(ui.available_width());
    let total_height = (RULER_HEIGHT + rows.len() as f32 * ROW_HEIGHT).max(ROW_HEIGHT);
    let visuals = ui.visuals().clone();
    let tokens = style::tokens(ui);
    ui.add_space(4.0);
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let (rect, response) =
            ui.allocate_exact_size(vec2(total_width, total_height), Sense::hover());
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Diff grid");
            node.set_role(egui::Role::Group);
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, tokens.grid);
        let matrix_left = rect.left() + LABEL_WIDTH;
        let rows_top = rect.top() + RULER_HEIGHT;

        // The ruler's background and the track column's background.
        painter.rect_filled(
            Rect::from_min_max(rect.min, pos2(rect.right(), rows_top)),
            0.0,
            tokens.grid_stripe,
        );
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), rows_top),
                pos2(matrix_left, rect.bottom()),
            ),
            0.0,
            tokens.panel,
        );

        // Selected aligned bar: a subtle column highlight under the cells.
        if diff.bar_count() > 0 && diff.selected_bar < diff.bar_count() {
            let selected = Rect::from_min_max(
                pos2(matrix_left + diff.selected_bar as f32 * mw, rect.top()),
                pos2(
                    matrix_left + (diff.selected_bar as f32 + 1.0) * mw,
                    rect.bottom(),
                ),
            );
            painter.rect_filled(selected, 0.0, style::TOKENS.accent.gamma_multiply(0.13));
            // Bring a newly chosen bar into view (only scrolls when it is off screen),
            // with the track names' column kept clear of it.
            if diff.reveal_bar.replace(false) {
                let reveal = Rect::from_min_max(
                    pos2(selected.left() - LABEL_WIDTH, selected.top()),
                    pos2(selected.right() + mw, selected.top() + RULER_HEIGHT),
                );
                ui.scroll_to_rect(reveal, None);
            }
        }

        // Row stripes.
        for (index, _) in rows.iter().enumerate() {
            if index % 2 == 1 {
                let top = rows_top + index as f32 * ROW_HEIGHT;
                let row_rect = Rect::from_min_max(
                    pos2(matrix_left, top),
                    pos2(rect.right(), top + ROW_HEIGHT),
                );
                painter.rect_filled(row_rect, 0.0, tokens.grid_stripe.gamma_multiply(0.7));
            }
        }

        // Cells and gaps.
        let gap_stroke = Stroke::new(1.0, Color32::from_white_alpha(36));
        for (row_index, row) in rows.iter().enumerate() {
            let top = rows_top + row_index as f32 * ROW_HEIGHT;
            for column in 0..columns {
                let Some(pair) = diff.pair(column) else {
                    continue;
                };
                let left = matrix_left + column as f32 * mw;
                let cell = Rect::from_min_size(
                    pos2(left + 1.5, top + 1.5),
                    vec2((mw - 3.0).max(1.0), ROW_HEIGHT - 3.0),
                );
                match cell_status(diff, row, pair) {
                    Some(status) => {
                        let color = status_color(status, row.side, row.color, tokens.grid);
                        if cell_has_notes(row, column, old_song, new_song, diff) {
                            painter.rect_filled(cell, 2.0, color);
                            if status != BarStatus::Same {
                                painter.rect_stroke(
                                    cell,
                                    2.0,
                                    Stroke::new(1.0, Color32::from_white_alpha(90)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        } else {
                            painter.rect_filled(
                                cell,
                                2.0,
                                if status == BarStatus::Same {
                                    color
                                } else {
                                    color.gamma_multiply(0.28)
                                },
                            );
                            painter.rect_stroke(
                                cell,
                                2.0,
                                Stroke::new(1.0, color),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    None => {
                        // A gap: this side has no bar in this alignment column.
                        painter.rect_filled(cell, 2.0, GAP.gamma_multiply(0.55));
                        let y = cell.center().y;
                        painter.line_segment(
                            [pos2(cell.left() + 5.0, y), pos2(cell.right() - 5.0, y)],
                            gap_stroke,
                        );
                    }
                }
            }
        }

        // Tile lines between columns and rows.
        let line = Stroke::new(1.0, tokens.grid_line);
        for column in 0..=columns {
            let x = matrix_left + column as f32 * mw;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
        }
        for row in 0..=rows.len() {
            let y = rows_top + row as f32 * ROW_HEIGHT;
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], line);
        }

        // The ruler's numbers and change marks.
        for column in 0..columns {
            let Some(pair) = diff.pair(column) else {
                continue;
            };
            let status = BarStatus::of(pair);
            let left = matrix_left + column as f32 * mw;
            let strip = status_mark_colors(status);
            if let Some((first, second)) = strip {
                let middle = left + mw / 2.0;
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(left + 2.0, rect.top() + 1.0),
                        pos2(middle, rect.top() + 5.0),
                    ),
                    1.0,
                    first,
                );
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(middle, rect.top() + 1.0),
                        pos2(left + mw - 2.0, rect.top() + 5.0),
                    ),
                    1.0,
                    second,
                );
            }
            // An inserted bar's number in green, a removed one's in red; the rest plain.
            let color = match status {
                BarStatus::Inserted => ADDED,
                BarStatus::Removed => REMOVED,
                BarStatus::Same | BarStatus::Changed => visuals.weak_text_color(),
            };
            let font = FontId::monospace(9.0);
            match pair {
                BarPair::Same { old, new } | BarPair::Changed { old, new } => {
                    let number = new.saturating_add(1).to_string();
                    painter.text(
                        pos2(left + mw / 2.0, rect.top() + 11.0),
                        Align2::CENTER_CENTER,
                        number,
                        font.clone(),
                        color,
                    );
                    if old != new {
                        painter.text(
                            pos2(left + mw / 2.0, rect.top() + 21.0),
                            Align2::CENTER_CENTER,
                            format!("was {}", old.saturating_add(1)),
                            FontId::proportional(6.5),
                            visuals.weak_text_color(),
                        );
                    }
                }
                BarPair::Inserted { new } => {
                    painter.text(
                        pos2(left + mw / 2.0, rect.top() + 14.0),
                        Align2::CENTER_CENTER,
                        new.saturating_add(1).to_string(),
                        font,
                        color,
                    );
                }
                BarPair::Removed { old } => {
                    painter.text(
                        pos2(left + mw / 2.0, rect.top() + 14.0),
                        Align2::CENTER_CENTER,
                        old.saturating_add(1).to_string(),
                        font,
                        color,
                    );
                }
            }
        }

        // The track labels in the left column.
        for (row_index, row) in rows.iter().enumerate() {
            let top = rows_top + row_index as f32 * ROW_HEIGHT;
            let label_rect =
                Rect::from_min_max(pos2(rect.left(), top), pos2(matrix_left, top + ROW_HEIGHT));
            if row.track_diff == diff.selected_track && !diff.song_diff.tracks.is_empty() {
                painter.rect_filled(label_rect, 0.0, style::TOKENS.accent.gamma_multiply(0.18));
            }
            let swatch = Rect::from_min_size(
                pos2(label_rect.left() + 7.0, top + ROW_HEIGHT / 2.0 - 5.0),
                vec2(10.0, 10.0),
            );
            painter.rect_filled(swatch, 1.0, row.color);
            painter
                .with_clip_rect(label_rect.shrink2(vec2(0.0, 1.0)))
                .text(
                    pos2(label_rect.left() + 22.0, label_rect.center().y),
                    Align2::LEFT_CENTER,
                    &row.name,
                    FontId::proportional(11.0),
                    tokens.text,
                );
            let badge_font = FontId::proportional(8.0);
            let badge_width = (row.badge.len() as f32 * 4.5 + 6.0).min(48.0);
            let badge = Rect::from_center_size(
                pos2(
                    label_rect.right() - badge_width / 2.0 - 4.0,
                    label_rect.center().y,
                ),
                vec2(badge_width, 13.0),
            );
            painter.rect_filled(badge, 2.0, row.badge_color.gamma_multiply(0.9));
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                row.badge,
                badge_font,
                Color32::from_rgb(0x18, 0x1A, 0x1D),
            );
        }

        // The selected column outline, over the cells.
        if diff.bar_count() > 0 && diff.selected_bar < diff.bar_count() {
            let selected = Rect::from_min_max(
                pos2(matrix_left + diff.selected_bar as f32 * mw, rect.top()),
                pos2(
                    matrix_left + (diff.selected_bar as f32 + 1.0) * mw,
                    rect.bottom(),
                ),
            );
            painter.rect_stroke(
                selected,
                0.0,
                Stroke::new(1.5, style::TOKENS.accent),
                egui::StrokeKind::Inside,
            );
        }

        // Per-column interaction: clicking chooses the bar (and the row's track when
        // the click is on a track row); accessible labels name the bar and status.
        for column in 0..columns {
            let Some(pair) = diff.pair(column) else {
                continue;
            };
            let left = matrix_left + column as f32 * mw;
            let rect_col =
                Rect::from_min_max(pos2(left, rect.top()), pos2(left + mw, rect.bottom()));
            let response = ui.interact(
                rect_col,
                ui.scope_id().with(("diff_column", column)),
                Sense::click(),
            );
            let title = bar_title(pair);
            let status = BarStatus::of(pair);
            let label = format!("Diff {title}: {}", status.label());
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(&label);
                node.set_role(egui::Role::Button);
            });
            let response = response.on_hover_text(format!("{title}: {}", status.label()));
            if response.clicked() {
                actions.push(DiffAction::SelectBar(column));
                if let Some(pointer) = response.interact_pointer_pos()
                    && pointer.y >= rows_top
                {
                    let row = ((pointer.y - rows_top) / ROW_HEIGHT) as usize;
                    if let Some(row) = rows.get(row) {
                        actions.push(DiffAction::SelectTrack(row.track_diff));
                    }
                }
            }
        }

        // Per-row interaction for the track labels.
        for (row_index, row) in rows.iter().enumerate() {
            let top = rows_top + row_index as f32 * ROW_HEIGHT;
            let rect_row =
                Rect::from_min_max(pos2(rect.left(), top), pos2(matrix_left, top + ROW_HEIGHT));
            let response = ui.interact(
                rect_row,
                ui.scope_id().with(("diff_row", row_index)),
                Sense::click(),
            );
            let label = format!("Diff track row {} {}: {}", row_index, row.badge, row.name);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(&label);
                node.set_role(egui::Role::Button);
            });
            if response.on_hover_text(&row.detail).clicked() {
                actions.push(DiffAction::ShowTrack(row.track_diff));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn bar_titles_name_the_new_number_and_old_number_when_it_differs() {
        assert_eq!(
            bar_title(BarPair::Changed { old: 3, new: 4 }),
            "bar 5 (old 4)"
        );
        assert_eq!(bar_title(BarPair::Inserted { new: 1 }), "bar 2 (inserted)");
        assert_eq!(
            bar_title(BarPair::Removed { old: 1 }),
            "old bar 2 (removed)"
        );
    }

    #[test]
    fn track_colour_defaults_to_accent_for_missing_tracks() {
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        assert_eq!(track_color(&song, 99), style::TOKENS.accent);
    }
}
