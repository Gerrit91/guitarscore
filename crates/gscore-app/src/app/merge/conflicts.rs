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
                ui.label(RichText::new(format!("Conflicts ({})", merge.conflicts.len())).strong());
                ui.add_space(4.0);
                if merge.conflicts.is_empty() {
                    ui.label(RichText::new("No conflicts: ready to save.").weak());
                    return;
                }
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
                    let response =
                        change_table::row(ui, index, selected, (kind, &place), &right, &label)
                            .on_hover_text("Show this conflict mine and theirs");
                    if response.clicked() {
                        actions.push(MergeAction::Select(index));
                    }
                    if selected && merge.reveal_row.get() {
                        response.scroll_to_me(None);
                        merge.reveal_row.set(false);
                    }
                }
            });
    });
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

/// Where a conflict is, in words: "Bar 5 · Clean Guitar · beat 2" for one in a bar, the
/// model's own words for the rest.
pub(super) fn place(song: &Song, conflict: &MergeConflict) -> String {
    let Some(bar) = conflict.bar else {
        return capitalized(&conflict.location);
    };
    let mut parts = vec![format!("Bar {}", bar.saturating_add(1))];
    if let Some(track) = conflict.track {
        let name = song
            .track(TrackIndex::new(track))
            .map(|view| view.name().to_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| format!("Track {}", track.saturating_add(1)));
        parts.push(name);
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
    } else if conflict.kind == ConflictKind::BarHeader {
        // The header field: the model's location ends in it ("bar 3: tempo").
        if let Some((_, field)) = conflict.location.rsplit_once(": ") {
            parts.push(field.to_owned());
        }
    }
    parts.join(" \u{00b7} ")
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
