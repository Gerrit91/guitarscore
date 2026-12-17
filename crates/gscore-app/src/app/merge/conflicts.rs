//! The merge view's conflicts table (right panel): one row per conflict with its kind,
//! where it is and the side taken, styled like the diff's Changes table.

use egui::{Color32, RichText, ScrollArea, Sense, Stroke, vec2};
use gscore_model::{Choice, ConflictKind, MergeConflict, Song, TrackIndex};

use super::{MergeAction, MergeTab};
use crate::app::diff::bar::LineKind;
use crate::app::diff::count::{MINUS, PLUS};
use crate::app::{change_table, style};

/// Draws the conflicts table.
pub(super) fn show(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    song: &Song,
    actions: &mut Vec<MergeAction>,
) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 8))
            .show(ui, |ui| {
                conflicts_rows(ui, merge, song, actions);
                auto_rows(ui, merge, song, actions);
            });
    });
}

/// The conflicts, one row each.
fn conflicts_rows(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    song: &Song,
    actions: &mut Vec<MergeAction>,
) {
    let what = if merge.two_way {
        "Differences"
    } else {
        "Conflicts"
    };
    ui.label(RichText::new(format!("{what} ({})", merge.conflicts.len())).strong());
    ui.add_space(4.0);
    if merge.conflicts.is_empty() {
        ui.label(RichText::new("Nothing to decide: ready to save.").weak());
        return;
    }
    ui.scope(|ui| {
        change_table::header(ui, ("Kind", "Where", "Taken"));
        ui.spacing_mut().item_spacing.y = 0.0;
        let tokens = style::tokens(ui);
        for (index, conflict) in merge.conflicts.iter().enumerate() {
            let kind = kind_label(conflict);
            let place = place(song, conflict);
            let (taken, color) = if merge.own_covers(conflict) {
                ("Own", tokens.accent)
            } else {
                match merge.taken(index) {
                    Some(choice) => (choice_label(choice), tokens.text_weak),
                    None => ("Open", OPEN),
                }
            };
            let right = [(taken.to_owned(), color)];
            let label = format!("{kind} {place} {taken}");
            let selected = merge.chosen == index;
            let response = change_table::row(ui, index, selected, (kind, &place), &right, &label);
            let rect = response.rect;
            let painter = ui.painter_at(rect);
            // The fold arrow of a conflict: its own target, on top of the row's, at the
            // table's left indent.
            let open = merge.is_unfolded(index);
            let describe = if merge.two_way {
                "how theirs differs"
            } else {
                "what each side changed"
            };
            let arrow_title = if open {
                format!("Hide {describe}")
            } else {
                format!("Show {describe}")
            };
            let arrow_rect =
                egui::Rect::from_min_size(rect.min, vec2(change_table::INDENT, change_table::ROW));
            let arrow = ui
                .interact(arrow_rect, response.id.with("fold"), Sense::click())
                .on_hover_text(&arrow_title);
            ui.ctx().accesskit_node_builder(arrow.id, |node| {
                node.set_label(&arrow_title);
                node.set_role(egui::Role::Button);
            });
            let centre = arrow_rect.center();
            let arrow_color = if arrow.hovered() {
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
            painter.add(egui::Shape::convex_polygon(
                points,
                arrow_color,
                Stroke::NONE,
            ));
            let mut fold_clicked = false;
            if arrow.clicked() {
                fold_clicked = true;
                actions.push(MergeAction::Select(index));
                actions.push(MergeAction::Fold {
                    conflict: index,
                    open: !open,
                });
            }
            let response = response.on_hover_text("Show this conflict mine and theirs");
            if response.clicked() && !fold_clicked {
                actions.push(MergeAction::Select(index));
            }
            if selected && merge.reveal_row.get() {
                response.scroll_to_me(None);
                merge.reveal_row.set(false);
            }
            if open {
                side_changes(ui, merge, conflict);
            }
        }
    });
}

/// The lines of `own` not matched by a line of `other` (one-for-one, in order): what one
/// side's value has instead of the other's.
fn changed_lines<'a>(own: &'a str, other: &str) -> Vec<&'a str> {
    let mut remaining: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for line in other.lines() {
        let count = remaining.get(line).copied().unwrap_or(0);
        remaining.insert(line, count.saturating_add(1));
    }
    let mut changed = Vec::new();
    for line in own.lines() {
        match remaining.get_mut(line) {
            Some(count) if *count > 0 => *count = count.saturating_sub(1),
            _ => changed.push(line),
        }
    }
    changed
}

/// Rows of the lines that differ between the two sides' full values (not every unchanged
/// line of nested settings or stored Guitar Pro data).
fn push_value_rows(
    ui: &mut egui::Ui,
    row: &mut usize,
    (mine, theirs): &(String, String),
    color: Color32,
) {
    for (side, own, other) in [
        (Choice::Mine, mine.as_str(), theirs.as_str()),
        (Choice::Theirs, theirs.as_str(), mine.as_str()),
    ] {
        for line in changed_lines(own, other) {
            let label = format!("{} {line}", choice_label(side));
            change_table::detail_row(ui, *row, choice_label(side), line, color, &label);
            *row = row.saturating_add(1);
        }
    }
}

/// Under an unfolded conflict, as table rows: what each side changed in its bar (in a
/// two-way merge, how theirs differs from mine), or, where the bar's notes do not show it
/// (a song or track value, a line break), the lines in which the two sides' values differ.
fn side_changes(ui: &mut egui::Ui, merge: &MergeTab, conflict: &MergeConflict) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let tokens = style::tokens(ui);
    let sides: &[Choice] = if merge.two_way {
        &[Choice::Theirs]
    } else {
        &[Choice::Mine, Choice::Theirs]
    };
    let mut row = 0_usize;
    let mut values_shown = false;
    for &side in sides {
        let lines = if conflict.bar.is_some() && !is_lyrics_conflict(conflict) {
            super::bar_view::side_lines(merge, conflict, side)
        } else {
            Vec::new()
        };
        if !lines.is_empty() {
            for line in &lines {
                let color = match line.kind {
                    LineKind::Added => PLUS,
                    LineKind::Removed => MINUS,
                    LineKind::Changed => tokens.text,
                };
                let label = format!("{} {}", choice_label(side), line.text);
                change_table::detail_row(ui, row, choice_label(side), &line.text, color, &label);
                row = row.saturating_add(1);
            }
            continue;
        }
        let value = conflict.values.as_ref().map(|(mine, theirs)| match side {
            Choice::Mine => mine,
            Choice::Theirs => theirs,
        });
        match value {
            Some(_) => {
                if !values_shown && let Some(values) = conflict.values.as_ref() {
                    push_value_rows(ui, &mut row, values, tokens.text);
                }
                values_shown = true;
            }
            None if conflict.bar.is_some() => {
                let label = format!("{} No change in this bar", choice_label(side));
                change_table::detail_row(
                    ui,
                    row,
                    choice_label(side),
                    "No change in this bar",
                    tokens.text_weak,
                    &label,
                );
                row = row.saturating_add(1);
            }
            // The detail names both sides: once.
            None if sides.first() == Some(&side) && !conflict.detail.is_empty() => {
                let label = format!("Detail {}", conflict.detail);
                change_table::detail_row(
                    ui,
                    row,
                    "Detail",
                    &conflict.detail,
                    tokens.text_weak,
                    &label,
                );
                row = row.saturating_add(1);
            }
            None => {}
        }
    }
}

/// The changes the merge took by itself, after the conflicts; shown, not decided.
fn auto_rows(ui: &mut egui::Ui, merge: &MergeTab, song: &Song, actions: &mut Vec<MergeAction>) {
    if merge.two_way {
        return;
    }
    ui.add_space(12.0);
    ui.label(RichText::new(format!("Merged by themselves ({})", merge.auto.len())).strong())
        .on_hover_text(
            "What one side changed where the other left the original alone, or both \
             changed the same way: taken without a question",
        );
    ui.add_space(4.0);
    if merge.auto.is_empty() {
        ui.label(RichText::new("Nothing else changed.").weak());
        return;
    }
    change_table::header(ui, ("Kind", "Where", "From"));
    ui.spacing_mut().item_spacing.y = 0.0;
    let tokens = style::tokens(ui);
    let first = merge.conflicts.len();
    for (offset, change) in merge.auto.iter().enumerate() {
        let row = first.saturating_add(offset);
        let place = place(song, &change.place);
        let from = change.from.label();
        let right = [(from.to_owned(), tokens.text_weak)];
        let label = format!("{} {place} from {from}", change.kind);
        let selected = merge.chosen == row;
        let response = change_table::row(ui, row, selected, (change.kind, &place), &right, &label)
            .on_hover_text("Show this change");
        if response.clicked() {
            actions.push(MergeAction::Select(row));
        }
        if selected && merge.reveal_row.get() {
            response.scroll_to_me(None);
            merge.reveal_row.set(false);
        }
    }
}

/// The colour of a conflict still to decide.
pub(super) const OPEN: Color32 = Color32::from_rgb(0xE6, 0xAE, 0x4B);

/// Whether a conflict changes how the score or a track falls on lines or pages.
pub(super) fn is_layout_conflict(conflict: &MergeConflict) -> bool {
    [
        "line layout",
        "bars per line",
        "line break",
        "systems layout",
        "default systems layout",
        "page setup",
    ]
    .iter()
    .any(|what| conflict.location.ends_with(what))
}

/// The kind column's word: layout changes are "Layout" as in the diff view, whatever
/// model field carries them.
pub(super) fn kind_label(conflict: &MergeConflict) -> &'static str {
    if is_layout_conflict(conflict) {
        return "Layout";
    }
    match conflict.kind {
        ConflictKind::SongField => "Song",
        ConflictKind::BarHeader => "Bar",
        ConflictKind::BarRhythm => "Rhythm",
        ConflictKind::Beat => "Beat",
        ConflictKind::BarStructure => "Bars",
        ConflictKind::TrackStructure | ConflictKind::TrackField => "Track",
        ConflictKind::SoundTrack | ConflictKind::SoundBlock => "Sound",
        ConflictKind::Buses => "Buses",
        ConflictKind::Master => "Master",
    }
}

/// The side a choice takes, as the table and the buttons name it.
pub(super) fn choice_label(choice: Choice) -> &'static str {
    match choice {
        Choice::Mine => "Mine",
        Choice::Theirs => "Theirs",
    }
}

/// Whether `conflict` is about a track's lyrics (which are decided as a whole, even though
/// the conflict also names the first bar where the sides' syllables differ).
pub(super) fn is_lyrics_conflict(conflict: &MergeConflict) -> bool {
    conflict.kind == ConflictKind::TrackField && conflict.location.ends_with("lyrics")
}

/// Where a conflict is, in words: "Bar 5 · Clean Guitar · beat 2" for one in a bar, the
/// model's own words for the rest.
pub(super) fn place(song: &Song, conflict: &MergeConflict) -> String {
    let Some(bar) = conflict.bar else {
        // A track's sound: "Lead Guitar · chain place 2".
        if conflict.kind == ConflictKind::SoundTrack
            && let (Some(track), Some((_, what))) =
                (conflict.track, conflict.location.split_once(": "))
        {
            return format!("{} \u{00b7} {what}", track_label(song, track));
        }
        return capitalized(&conflict.location);
    };
    let mut parts = vec![format!("Bar {}", bar.saturating_add(1))];
    if let Some(track) = conflict.track {
        parts.push(track_label(song, track));
    }
    if let Some(beat) = conflict.beat {
        let voice = conflict.voice.unwrap_or(0);
        parts.push(if voice == 0 {
            format!("beat {}", beat.saturating_add(1))
        } else {
            format!(
                "voice {}, beat {}",
                voice.saturating_add(1),
                beat.saturating_add(1)
            )
        });
    } else if matches!(
        conflict.kind,
        ConflictKind::BarHeader | ConflictKind::TrackField
    ) {
        // The header or track field: the model's location ends in it ("bar 3: tempo").
        if let Some((_, field)) = conflict.location.rsplit_once(": ") {
            parts.push(field.to_owned());
        }
    }
    parts.join(" \u{00b7} ")
}

/// A track's name, or "Track N" for one without.
fn track_label(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track))
        .map(|view| view.name().to_owned())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| format!("Track {}", track.saturating_add(1)))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::changed_lines;

    #[test]
    fn value_rows_list_only_the_lines_that_differ() {
        let mine = "Sounds\n  Sound\n    Name: Drum Kit\n    Label: Drum Kit\n    Pickups\n      Volumes: 1 1";
        let theirs = "Sounds\n  Sound\n    Name: Drum Kit\n    Label: 000 Drum Kit\n    Pickups\n      Volumes: 1 1";
        assert_eq!(changed_lines(mine, theirs), ["    Label: Drum Kit"]);
        assert_eq!(changed_lines(theirs, mine), ["    Label: 000 Drum Kit"]);
        // Duplicate lines are matched one for one, in order.
        assert_eq!(changed_lines("A\nB\nB", "A\nB"), ["B"]);
        assert!(changed_lines("A\nB", "A\nB").is_empty());
    }
}
