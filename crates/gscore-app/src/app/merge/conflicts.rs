//! The merge view's conflicts table (right panel): one row per conflict with its kind,
//! where it is and the side taken, styled like the diff's Changes table.

use egui::{RichText, ScrollArea};
use gscore_model::{Choice, ConflictKind, MergeConflict, Song, TrackIndex};

use super::{MergeAction, MergeTab};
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
            let kind = kind_label(conflict.kind);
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
            let response = change_table::row(ui, index, selected, (kind, &place), &right, &label)
                .on_hover_text("Show this conflict mine and theirs");
            if response.clicked() {
                actions.push(MergeAction::Select(index));
            }
            if selected && merge.reveal_row.get() {
                response.scroll_to_me(None);
                merge.reveal_row.set(false);
            }
            if selected {
                side_changes(ui, merge, conflict);
            }
        }
    });
}

/// Under the chosen conflict, folded: what each side changed in its bar (in a two-way
/// merge, how theirs differs from mine), or, where the bar's notes do not show it (a
/// song or track value, a line break), each side's value.
fn side_changes(ui: &mut egui::Ui, merge: &MergeTab, conflict: &MergeConflict) {
    let title = if merge.two_way {
        "How theirs differs"
    } else {
        "What each side changed"
    };
    ui.spacing_mut().item_spacing.y = 2.0;
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 16,
            right: 4,
            top: 2,
            bottom: 6,
        })
        .show(ui, |ui| {
            egui::CollapsingHeader::new(RichText::new(title).weak())
                .id_salt("merge_side_changes")
                .default_open(false)
                .show(ui, |ui| {
                    let sides: &[Choice] = if merge.two_way {
                        &[Choice::Theirs]
                    } else {
                        &[Choice::Mine, Choice::Theirs]
                    };
                    for &side in sides {
                        if !merge.two_way {
                            ui.label(RichText::new(choice_label(side)).strong());
                        }
                        let lines = if conflict.bar.is_some() && !is_lyrics_conflict(conflict) {
                            super::bar_view::side_lines(merge, conflict, side)
                        } else {
                            Vec::new()
                        };
                        if lines.is_empty() {
                            let value = conflict.values.as_ref().map(|(mine, theirs)| match side {
                                Choice::Mine => mine,
                                Choice::Theirs => theirs,
                            });
                            match value {
                                Some(value) => {
                                    if merge.two_way {
                                        ui.label(RichText::new("Mine").strong());
                                        let mine = conflict
                                            .values
                                            .as_ref()
                                            .map_or(String::new(), |(mine, _)| mine.clone());
                                        ui.label(RichText::new(mine).weak());
                                        ui.label(RichText::new("Theirs").strong());
                                    }
                                    ui.label(RichText::new(value).weak());
                                }
                                None if conflict.bar.is_some() => {
                                    ui.label(RichText::new("No change in this bar").weak());
                                }
                                // The detail names both sides: once.
                                None if sides.first() == Some(&side) => {
                                    ui.label(RichText::new(&conflict.detail).weak());
                                }
                                None => {}
                            }
                        }
                        for line in &lines {
                            super::bar_view::line_label(ui, line);
                        }
                    }
                });
        });
    ui.spacing_mut().item_spacing.y = 0.0;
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
pub(super) const OPEN: egui::Color32 = egui::Color32::from_rgb(0xE6, 0xAE, 0x4B);

/// The kind column's word.
pub(super) fn kind_label(kind: ConflictKind) -> &'static str {
    match kind {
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
