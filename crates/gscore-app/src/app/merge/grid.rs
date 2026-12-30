//! The merge view's song grid: one row per merged track, one column per merged bar.
//! Conflicts are marked in bright red/orange so they stand out over the dimmed track
//! colours; clicking a column/row chooses the bar and track shown in the bar preview.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use gscore_model::{MeasureIndex, Song, TrackIndex};

use super::super::style;
use super::{MergeAction, MergeTab};

const ROW_HEIGHT: f32 = 24.0;
const RULER_HEIGHT: f32 = 26.0;
const COLUMN_WIDTH: f32 = 30.0;
const LABEL_WIDTH: f32 = 200.0;
const CONFLICT: Color32 = Color32::from_rgb(0xE8, 0x54, 0x3D);
const CONFLICT_ROW: Color32 = Color32::from_rgb(0xF2, 0x8B, 0x4B);
/// A bar changed by one side and merged by itself.
const MERGED: Color32 = Color32::from_rgb(0x5B, 0x9B, 0xD5);
/// A conflict that is decided.
const DECIDED: Color32 = Color32::from_rgb(0x4F, 0xA8, 0x72);

pub(super) fn default_height(song: &Song) -> f32 {
    let rows = song.track_count() as f32;
    (RULER_HEIGHT + rows * ROW_HEIGHT + 16.0).clamp(100.0, 390.0)
}

fn track_color(song: &Song, track: usize) -> Color32 {
    song.track(TrackIndex::new(track))
        .map_or(style::TOKENS.accent, |view| {
            let (red, green, blue) = view.color().parts();
            Color32::from_rgb(red, green, blue)
        })
}

fn dim(color: Color32, background: Color32) -> Color32 {
    let mix = |foreground: u8, behind: u8| -> u8 {
        let value = (u32::from(foreground)
            .saturating_mul(30)
            .saturating_add(u32::from(behind).saturating_mul(70)))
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

fn has_notes(song: &Song, track: usize, measure: usize) -> bool {
    song.track(TrackIndex::new(track))
        .and_then(|view| view.measure(MeasureIndex::new(measure)))
        .is_some_and(|measure| measure.has_notes())
}

pub(super) fn show(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    song: &Song,
    actions: &mut Vec<MergeAction>,
) {
    let measures = song.measure_count();
    let tracks = song.track_count();
    let width = LABEL_WIDTH + measures as f32 * COLUMN_WIDTH;
    let height = (RULER_HEIGHT + tracks as f32 * ROW_HEIGHT).max(ROW_HEIGHT);
    let visuals = ui.visuals().clone();
    let tokens = style::tokens(ui);
    ui.add_space(4.0);
    let scrolled = egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            vec2(width.max(ui.available_width()), height),
            Sense::hover(),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label("Merge grid");
            node.set_role(egui::Role::Group);
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, tokens.grid);
        let matrix_left = rect.left() + LABEL_WIDTH;
        let rows_top = rect.top() + RULER_HEIGHT;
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

        // Selected bar column highlight.
        if measures > 0 && merge.selected_bar < measures {
            let selected = Rect::from_min_max(
                pos2(
                    matrix_left + merge.selected_bar as f32 * COLUMN_WIDTH,
                    rect.top(),
                ),
                pos2(
                    matrix_left + (merge.selected_bar as f32 + 1.0) * COLUMN_WIDTH,
                    rect.bottom(),
                ),
            );
            painter.rect_filled(selected, 0.0, style::TOKENS.accent.gamma_multiply(0.12));
            // Bring the chosen conflict's bar and track into view (only scrolls when they
            // are off screen), the track names' column kept clear of it.
            if merge.reveal_bar.replace(false) {
                let top = rows_top + merge.selected_track as f32 * ROW_HEIGHT;
                let reveal = Rect::from_min_max(
                    pos2(selected.left() - LABEL_WIDTH, top - RULER_HEIGHT),
                    pos2(selected.right() + COLUMN_WIDTH, top + ROW_HEIGHT),
                );
                ui.scroll_to_rect(reveal, None);
            }
        }
        for row in 0..tracks {
            if row % 2 == 1 {
                let top = rows_top + row as f32 * ROW_HEIGHT;
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(matrix_left, top),
                        pos2(rect.right(), top + ROW_HEIGHT),
                    ),
                    0.0,
                    tokens.grid_stripe.gamma_multiply(0.7),
                );
            }
        }
        // Cells.
        for row in 0..tracks {
            let top = rows_top + row as f32 * ROW_HEIGHT;
            let color = track_color(song, row);
            for column in 0..measures {
                let left = matrix_left + column as f32 * COLUMN_WIDTH;
                let cell = Rect::from_min_size(
                    pos2(left + 1.5, top + 1.5),
                    vec2(COLUMN_WIDTH - 3.0, ROW_HEIGHT - 3.0),
                );
                let bar_conflicts: Vec<_> = merge
                    .conflicts
                    .iter()
                    .enumerate()
                    .filter(|(_, conflict)| {
                        // A bar's header is every track's: the ruler alone marks it.
                        conflict.bar == Some(column)
                            && match conflict.track {
                                Some(track) => track == row,
                                None => conflict.kind != gscore_model::ConflictKind::BarHeader,
                            }
                    })
                    .collect();
                if let Some((_, conflict)) = bar_conflicts.first() {
                    let decided = bar_conflicts
                        .iter()
                        .all(|(index, _)| merge.is_decided(*index));
                    let cell_color = if decided {
                        DECIDED
                    } else if conflict.track == Some(row) {
                        CONFLICT_ROW
                    } else {
                        CONFLICT
                    };
                    if has_notes(song, row, column)
                        || conflict.kind != gscore_model::ConflictKind::BarHeader
                    {
                        painter.rect_filled(cell, 2.0, cell_color);
                    } else {
                        painter.rect_filled(cell, 2.0, cell_color.gamma_multiply(0.25));
                        painter.rect_stroke(
                            cell,
                            2.0,
                            Stroke::new(1.5, cell_color),
                            egui::StrokeKind::Inside,
                        );
                    }
                    painter.rect_stroke(
                        cell,
                        2.0,
                        Stroke::new(1.0, Color32::from_white_alpha(110)),
                        egui::StrokeKind::Inside,
                    );
                } else if has_notes(song, row, column) {
                    painter.rect_filled(cell, 2.0, dim(color, tokens.grid));
                } else {
                    painter.rect_filled(cell, 2.0, dim(color, tokens.grid).gamma_multiply(0.5));
                    painter.rect_stroke(
                        cell,
                        2.0,
                        Stroke::new(1.0, dim(color, tokens.grid)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }

        // Lines.
        let line = Stroke::new(1.0, tokens.grid_line);
        for column in 0..=measures {
            let x = matrix_left + column as f32 * COLUMN_WIDTH;
            painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
        }
        for row in 0..=tracks {
            let y = rows_top + row as f32 * ROW_HEIGHT;
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], line);
        }

        // Ruler numbers and conflict marks.
        for column in 0..measures {
            let left = matrix_left + column as f32 * COLUMN_WIDTH;
            let conflicts = merge.bar_conflicts(column);
            if conflicts > 0 {
                let open = (0..merge.conflicts.len()).any(|index| {
                    merge.conflicts.get(index).and_then(|c| c.bar) == Some(column)
                        && !merge.is_decided(index)
                });
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(left + 2.0, rect.top() + 1.0),
                        pos2(left + COLUMN_WIDTH - 2.0, rect.top() + 5.0),
                    ),
                    1.0,
                    if open { CONFLICT } else { DECIDED },
                );
            } else if merge
                .auto
                .iter()
                .any(|change| change.place.bar == Some(column))
            {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(left + 2.0, rect.top() + 1.0),
                        pos2(left + COLUMN_WIDTH - 2.0, rect.top() + 4.0),
                    ),
                    1.0,
                    MERGED,
                );
            }
            painter.text(
                pos2(left + COLUMN_WIDTH / 2.0, rect.top() + 14.0),
                Align2::CENTER_CENTER,
                column.saturating_add(1).to_string(),
                FontId::monospace(9.0),
                if conflicts > 0 {
                    CONFLICT
                } else {
                    visuals.weak_text_color()
                },
            );
        }

        // Track labels.
        for row in 0..tracks {
            let top = rows_top + row as f32 * ROW_HEIGHT;
            let label_rect =
                Rect::from_min_max(pos2(rect.left(), top), pos2(matrix_left, top + ROW_HEIGHT));
            if row == merge.selected_track {
                painter.rect_filled(label_rect, 0.0, style::TOKENS.accent.gamma_multiply(0.18));
            }
            let color = track_color(song, row);
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(label_rect.left() + 7.0, top + ROW_HEIGHT / 2.0 - 5.0),
                    vec2(10.0, 10.0),
                ),
                1.0,
                color,
            );
            let name = song.track(TrackIndex::new(row)).map_or_else(
                || format!("Track {}", row.saturating_add(1)),
                |view| view.name().to_owned(),
            );
            painter
                .with_clip_rect(label_rect.shrink2(vec2(0.0, 1.0)))
                .text(
                    pos2(label_rect.left() + 22.0, label_rect.center().y),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(11.0),
                    tokens.text,
                );
        }

        // Selected column outline.
        if measures > 0 && merge.selected_bar < measures {
            let selected = Rect::from_min_max(
                pos2(
                    matrix_left + merge.selected_bar as f32 * COLUMN_WIDTH,
                    rect.top(),
                ),
                pos2(
                    matrix_left + (merge.selected_bar as f32 + 1.0) * COLUMN_WIDTH,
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

        // Per-column interaction and accessible labels.
        for column in 0..measures {
            let left = matrix_left + column as f32 * COLUMN_WIDTH;
            let rect_col = Rect::from_min_max(
                pos2(left, rect.top()),
                pos2(left + COLUMN_WIDTH, rect.bottom()),
            );
            let response = ui.interact(
                rect_col,
                ui.scope_id().with(("merge_column", column)),
                Sense::click(),
            );
            let conflicts = merge.bar_conflicts(column);
            let label = if conflicts > 0 {
                format!(
                    "Merge bar {}: {} conflict(s)",
                    column.saturating_add(1),
                    conflicts
                )
            } else {
                format!("Merge bar {}", column.saturating_add(1))
            };
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(&label);
                node.set_role(egui::Role::Button);
            });
            if response.clone().on_hover_text(&label).clicked() {
                let row = response
                    .interact_pointer_pos()
                    .filter(|pointer| pointer.y >= rows_top)
                    .map(|pointer| ((pointer.y - rows_top) / ROW_HEIGHT) as usize)
                    .filter(|&row| row < tracks);
                actions.push(match row {
                    Some(track) => MergeAction::SelectCell { bar: column, track },
                    None => MergeAction::SelectBar(column),
                });
            }
        }
        for row in 0..tracks {
            let top = rows_top + row as f32 * ROW_HEIGHT;
            let rect_row =
                Rect::from_min_max(pos2(rect.left(), top), pos2(matrix_left, top + ROW_HEIGHT));
            let response = ui.interact(
                rect_row,
                ui.scope_id().with(("merge_row", row)),
                Sense::click(),
            );
            let name = song
                .track(TrackIndex::new(row))
                .map_or_else(String::new, |view| view.name().to_owned());
            let label = format!("Merge track row {}: {name}", row.saturating_add(1));
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(&label);
                node.set_role(egui::Role::Button);
            });
            if response.clicked() {
                actions.push(MergeAction::ShowTrack(row));
            }
        }
    });
    merge.grid_scroll.set(scrolled.state.clamped_offset().x);
}
