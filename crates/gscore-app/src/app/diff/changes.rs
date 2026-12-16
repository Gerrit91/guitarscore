//! The right-hand Changes panel: a table of every change, one row per entry (a changed
//! bar, the song's info, a layout summary, a track, a track's sound, the mixer buses, the
//! master chain) with its kind, what it is and its `+N −M`. Choosing a row shows it in the
//! centre; a bar's details fold out under its row. The arrow keys step through the rows
//! (`DiffTab::step_entry`).

use egui::{Align2, Color32, FontId, RichText, ScrollArea, Sense, Stroke, pos2, vec2};
use gscore_model::Song;
use gscore_model::diff::{BarPair, TrackDiff};

use super::bar::{LineKind, change_lines};
use super::entries::{self, ChangeEntry, track_name};
use super::{BarStatus, DiffAction, DiffTab, count, field_line, pair_measures};
use crate::app::style;

/// Colours of an added and a removed line (the +/− counts' colours).
const ADDED: Color32 = count::PLUS;
const REMOVED: Color32 = count::MINUS;

/// A table row's height, the fold arrow's room and the kind column's width.
const ROW: f32 = 24.0;
const FOLD: f32 = 18.0;
const KIND: f32 = 52.0;

/// Draws the whole right-hand changes panel.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    actions: &mut Vec<DiffAction>,
) {
    let list = entries::entries(diff);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                ui.label(RichText::new(format!("Changes ({})", list.len())).strong());
                ui.add_space(4.0);
                if list.is_empty() {
                    ui.label(RichText::new("The two versions are the same.").weak());
                    return;
                }
                header_row(ui);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, entry) in list.iter().enumerate() {
                    show_entry(ui, diff, new_song, index, *entry, actions);
                }
            });
    });
}

/// The table's column titles, over a line.
fn header_row(ui: &mut egui::Ui) {
    let tokens = style::tokens(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let painter = ui.painter();
    let font = FontId::proportional(11.0);
    let y = rect.center().y;
    painter.text(
        pos2(rect.left() + FOLD, y),
        Align2::LEFT_CENTER,
        "Kind",
        font.clone(),
        tokens.text_weak,
    );
    painter.text(
        pos2(rect.left() + FOLD + KIND, y),
        Align2::LEFT_CENTER,
        "Change",
        font.clone(),
        tokens.text_weak,
    );
    painter.text(
        pos2(rect.right() - 4.0, y),
        Align2::RIGHT_CENTER,
        "Lines",
        font,
        tokens.text_weak,
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, tokens.line),
    );
}

/// One row of the table (and, for an unfolded bar, its details under it).
fn show_entry(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    index: usize,
    entry: ChangeEntry,
    actions: &mut Vec<DiffAction>,
) {
    let tokens = style::tokens(ui);
    let (kind, what) = entries::columns(diff, new_song, entry);
    let lines = count::entry(diff, entry);
    let selected = diff.chosen == entry;
    let fold = match entry {
        ChangeEntry::Bar(column) => Some(diff.unfolded.contains(&column)),
        _ => None,
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let label = format!("{kind} {what} {}", lines.text());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label.as_str());
        node.set_role(egui::Role::Row);
    });
    let painter = ui.painter_at(rect);
    // Stripes, then the chosen row's wash (or a fainter one under the pointer).
    if index % 2 == 1 {
        painter.rect_filled(rect, 0.0, tokens.control.gamma_multiply(0.35));
    }
    // Chosen and hovered rows as in the app's other tables: an accent fill with an accent
    // bar at the left edge, a soft fill under the pointer.
    if selected {
        painter.rect_filled(rect, 3.0, tokens.accent.gamma_multiply(0.35));
        painter.rect_filled(
            egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            1.0,
            tokens.accent,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, 3.0, tokens.control_hover);
    }
    let y = rect.center().y;
    // The counts on the right, then what fits of the text on the left.
    let small = FontId::proportional(12.0);
    let mut right = rect.right() - 4.0;
    for (text, color) in [
        (format!("\u{2212}{}", lines.removed), REMOVED),
        (format!("+{}", lines.added), ADDED),
    ] {
        let shown = (color == REMOVED && lines.removed > 0) || (color == ADDED && lines.added > 0);
        if !shown {
            continue;
        }
        let drawn = painter.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            text,
            small.clone(),
            color,
        );
        right = drawn.left() - 6.0;
    }
    painter.text(
        pos2(rect.left() + FOLD, y),
        Align2::LEFT_CENTER,
        &kind,
        small.clone(),
        tokens.text_weak,
    );
    let what_left = rect.left() + FOLD + KIND;
    let what_font = FontId::proportional(13.0);
    let fitted = crate::app::sound_chain::fitted(
        &painter,
        &what,
        &what_font,
        (right - what_left - 4.0).max(0.0),
    );
    painter.text(
        pos2(what_left, y),
        Align2::LEFT_CENTER,
        fitted,
        what_font,
        tokens.text,
    );
    // The fold arrow of a bar: its own target, on top of the row's.
    let mut fold_clicked = false;
    if let Some(open) = fold {
        let arrow_rect = egui::Rect::from_min_size(rect.min, vec2(FOLD, ROW));
        let arrow = ui
            .interact(arrow_rect, response.id.with("fold"), Sense::click())
            .on_hover_text(if open {
                "Hide the details"
            } else {
                "Show the details"
            });
        ui.ctx().accesskit_node_builder(arrow.id, |node| {
            node.set_label(if open {
                "Hide the details"
            } else {
                "Show the details"
            });
        });
        let centre = arrow_rect.center();
        let color = if arrow.hovered() {
            tokens.text
        } else {
            tokens.text_weak
        };
        let points = if open {
            vec![
                centre + vec2(-4.0, -2.0),
                centre + vec2(4.0, -2.0),
                centre + vec2(0.0, 3.0),
            ]
        } else {
            vec![
                centre + vec2(-2.0, -4.0),
                centre + vec2(3.0, 0.0),
                centre + vec2(-2.0, 4.0),
            ]
        };
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        if arrow.clicked() {
            fold_clicked = true;
            if let ChangeEntry::Bar(column) = entry {
                actions.push(DiffAction::Choose(entry));
                actions.push(DiffAction::Fold(column, !open));
            }
        }
    }
    let response = response.on_hover_text(match entry {
        ChangeEntry::Bar(_) => "Show this bar in the grid and the old/new view",
        _ => "Show this change old and new",
    });
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && !fold_clicked {
        actions.push(DiffAction::Choose(entry));
    }
    if selected && diff.reveal_entry.get() {
        response.scroll_to_me(None);
        diff.reveal_entry.set(false);
    }
    if let (ChangeEntry::Bar(column), Some(true)) = (entry, fold)
        && let Some(pair) = diff.pair(column)
    {
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: FOLD as i8,
                right: 4,
                top: 4,
                bottom: 6,
            })
            .show(ui, |ui| {
                show_bar_details(ui, diff, new_song, column, pair, actions)
            });
        ui.spacing_mut().item_spacing.y = 0.0;
    }
}

/// A clickable line of a bar's details (a track): chosen and hovered as the table's rows.
fn change_row(ui: &mut egui::Ui, text: RichText, selected: bool) -> egui::Response {
    let tokens = style::tokens(ui);
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui.add(egui::Label::new(text).sense(Sense::click()));
    let rect = response.rect.expand2(vec2(5.0, 2.0));
    if selected {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(rect, 3.0, tokens.accent.gamma_multiply(0.35)),
        );
    } else if response.hovered() {
        ui.painter().set(
            background,
            egui::Shape::rect_filled(rect, 3.0, tokens.control_hover),
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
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
        if change_row(ui, RichText::new(label), track_selected)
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
