//! The right-hand change list: every change of the two songs in groups — bars (clickable:
//! choosing one shows it in the grid and the old/new preview), song/layout summaries,
//! track changes and sound switches (a switch jumps to its bar), then the decoded sound
//! differences (`SoundDiff`) per track, buses and master chain.

use egui::{Color32, RichText, ScrollArea};
use gscore_model::diff::{BarPair, SoundSwitchChange, TrackDiff};
use gscore_model::{Song, TrackIndex};

use super::bar::change_lines;
use super::{BarStatus, DiffAction, DiffTab, field_line, pair_measures, sound};

/// Colours of the change kinds (matching the grid).
const ADDED: Color32 = Color32::from_rgb(0x63, 0xC2, 0x86);
const REMOVED: Color32 = Color32::from_rgb(0xE5, 0x70, 0x69);
const CHANGED: Color32 = Color32::from_rgb(0xE6, 0xAE, 0x4B);

fn status_color(status: BarStatus) -> Color32 {
    match status {
        BarStatus::Same => Color32::from_rgb(0x9A, 0xA0, 0xA8),
        BarStatus::Changed => CHANGED,
        BarStatus::Inserted => ADDED,
        BarStatus::Removed => REMOVED,
    }
}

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
                show_bars(ui, diff, old_song, new_song, actions);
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

fn show_bars(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    old_song: &Song,
    new_song: &Song,
    actions: &mut Vec<DiffAction>,
) {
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
                show_bar_change(ui, diff, old_song, new_song, column, actions);
            }
        });
}

fn show_bar_change(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    old_song: &Song,
    new_song: &Song,
    column: usize,
    actions: &mut Vec<DiffAction>,
) {
    let Some(pair) = diff.pair(column) else {
        return;
    };
    let status = BarStatus::of(pair);
    let selected = diff.selected_bar == column;
    let text = RichText::new(format!(
        "{} \u{00b7} {}",
        change_bar_label(pair),
        status.label()
    ))
    .color(status_color(status))
    .strong();
    if ui
        .selectable_label(selected, text)
        .on_hover_text("Show this bar in the grid and the old/new view")
        .clicked()
    {
        actions.push(DiffAction::SelectBar(column));
    }
    let (old_measure, new_measure) = pair_measures(pair);
    ui.indent(("diff_bar_change", column), |ui| {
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
            if ui
                .selectable_label(track_selected, RichText::new(label).weak())
                .on_hover_text("Show this change in the old/new view")
                .clicked()
            {
                actions.push(DiffAction::SelectBar(column));
                actions.push(DiffAction::SelectTrack(track_index));
            }
            for line in lines {
                ui.label(RichText::new(format!("    {line}")).weak());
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
        let _ = old_song;
    });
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
