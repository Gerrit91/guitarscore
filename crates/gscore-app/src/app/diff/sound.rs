//! The diff's sound differences panel: per track the changed Guitar Pro fields, sound
//! switches, decoded `SoundDiff` fields and chain block changes (by slot, with each knob's
//! Sound chain label); then the mixer buses and master chain.

use egui::{Color32, RichText, ScrollArea};
use gscore_model::diff::{SoundSwitchChange, TrackDiff};
use gscore_model::{Song, TrackIndex};
use gscore_sound_state::SoundDiff;
use gscore_sound_state::diff::{BlockChange, BlockChangeKind, TrackSoundDiff};

use super::{DiffTab, field_line};

const ADDED: Color32 = Color32::from_rgb(0x63, 0xC2, 0x86);
const REMOVED: Color32 = Color32::from_rgb(0xE5, 0x70, 0x69);
const CHANGED: Color32 = Color32::from_rgb(0xE6, 0xAE, 0x4B);

fn track_name(song: &Song, track: usize) -> String {
    song.track(TrackIndex::new(track)).map_or_else(
        || format!("Track {}", track.saturating_add(1)),
        |view| view.name().to_owned(),
    )
}

fn slot_prefix(slot: Option<usize>) -> String {
    slot.map_or_else(String::new, |slot| format!("Slot {slot}: "))
}

/// The lines describing one block change: the first is the coloured summary, the rest
/// are the knob changes.
fn block_lines(block: &BlockChange) -> (String, Color32, Vec<String>) {
    let slot = slot_prefix(block.slot);
    match block.kind {
        BlockChangeKind::Added => {
            let details = block
                .changes
                .iter()
                .map(|change| format!("{}: {}", change.what, change.after))
                .collect();
            (format!("{slot}{} added", block.label), ADDED, details)
        }
        BlockChangeKind::Removed => {
            let details = block
                .changes
                .iter()
                .map(|change| format!("{}: {}", change.what, change.before))
                .collect();
            (format!("{slot}{} removed", block.label), REMOVED, details)
        }
        BlockChangeKind::Replaced => {
            let details = block.changes.iter().map(field_line).collect();
            (format!("{slot}{} replaced", block.label), CHANGED, details)
        }
        BlockChangeKind::Changed => {
            let details = block.changes.iter().map(field_line).collect();
            (format!("{slot}{} changed", block.label), CHANGED, details)
        }
    }
}

fn show_block(ui: &mut egui::Ui, block: &BlockChange) {
    let (headline, color, details) = block_lines(block);
    ui.label(RichText::new(format!("\u{2022} {headline}")).color(color));
    for detail in details {
        ui.label(RichText::new(format!("      {detail}")).weak());
    }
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

/// The sound diff entry paired with a track diff.
fn sound_track(
    sound: &SoundDiff,
    old: Option<usize>,
    new: Option<usize>,
) -> Option<&TrackSoundDiff> {
    sound
        .tracks
        .iter()
        .find(|track| track.old == old && track.new == new)
}

/// Draws the sound differences panel for the active diff.
pub(super) fn show(ui: &mut egui::Ui, diff: &DiffTab, new_song: &Song) {
    let old_song = &diff.old_song;
    let sound = &diff.sound_diff;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.label(RichText::new("Sound differences").strong());
                ui.add_space(4.0);
                let mut any = false;
                for (index, track_diff) in diff.song_diff.tracks.iter().enumerate() {
                    let (old, new, title, song_fields, switches) = match track_diff {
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
                            let title = if renamed.is_some() {
                                format!(
                                    "Track {}: {new_name} (was {old_name})",
                                    new.saturating_add(1)
                                )
                            } else {
                                format!("Track {}: {new_name}", new.saturating_add(1))
                            };
                            (
                                Some(*old),
                                Some(*new),
                                title,
                                fields.clone(),
                                sound_changes.as_slice(),
                            )
                        }
                        TrackDiff::Added { new, name, .. } => {
                            let display = track_name(new_song, *new);
                            let display = if display.is_empty() {
                                name.clone()
                            } else {
                                display
                            };
                            (
                                None,
                                Some(*new),
                                format!("Track {}: {display} (added)", new.saturating_add(1)),
                                Vec::new(),
                                &[][..],
                            )
                        }
                        TrackDiff::Removed { old, name, .. } => {
                            let display = track_name(old_song, *old);
                            let display = if display.is_empty() {
                                name.clone()
                            } else {
                                display
                            };
                            (
                                Some(*old),
                                None,
                                format!("Track {}: {display} (removed)", old.saturating_add(1)),
                                Vec::new(),
                                &[][..],
                            )
                        }
                    };
                    let sound_track = sound_track(sound, old, new);
                    let added = matches!(track_diff, TrackDiff::Added { .. })
                        || sound_track.is_some_and(|track| track.added);
                    let removed = matches!(track_diff, TrackDiff::Removed { .. })
                        || sound_track.is_some_and(|track| track.removed);
                    let unreadable = sound_track.is_some_and(|track| track.unreadable);
                    let tone_name = sound_track.and_then(|track| track.tone_name.as_deref());
                    let sound_fields = sound_track.map_or(&[][..], |track| track.fields.as_slice());
                    let blocks = sound_track.map_or(&[][..], |track| track.blocks.as_slice());
                    let changed = !song_fields.is_empty()
                        || !switches.is_empty()
                        || !sound_fields.is_empty()
                        || !blocks.is_empty()
                        || added
                        || removed
                        || unreadable;
                    if !changed {
                        continue;
                    }
                    any = true;
                    egui::CollapsingHeader::new(RichText::new(&title).strong())
                        .id_salt(("diff_sound_track", index))
                        .default_open(true)
                        .show(ui, |ui| {
                            if added {
                                ui.label(RichText::new("\u{2022} Track added").color(ADDED));
                            }
                            if removed {
                                ui.label(RichText::new("\u{2022} Track removed").color(REMOVED));
                            }
                            if unreadable {
                                ui.label(
                                    RichText::new("\u{2022} GuitarScore sound settings unreadable")
                                        .color(CHANGED),
                                );
                            }
                            if let Some(tone) = tone_name {
                                ui.label(format!("\u{2022} Tone: {tone}"));
                            }
                            for field in &song_fields {
                                ui.label(format!("\u{2022} {}", field_line(field)));
                            }
                            for switch in switches {
                                ui.label(format!("\u{2022} {}", switch_line(switch)));
                            }
                            for field in sound_fields {
                                ui.label(format!("\u{2022} {}", field_line(field)));
                            }
                            for block in blocks {
                                show_block(ui, block);
                            }
                        });
                }
                if !sound.buses.is_empty() {
                    any = true;
                    egui::CollapsingHeader::new(RichText::new("Mixer buses").strong())
                        .id_salt(("diff_sound_buses", 0))
                        .default_open(true)
                        .show(ui, |ui| {
                            for field in &sound.buses {
                                ui.label(format!("\u{2022} {}", field_line(field)));
                            }
                        });
                }
                if !sound.master.is_empty() {
                    any = true;
                    egui::CollapsingHeader::new(RichText::new("Master chain").strong())
                        .id_salt(("diff_sound_master", 0))
                        .default_open(true)
                        .show(ui, |ui| {
                            for block in &sound.master {
                                show_block(ui, block);
                            }
                        });
                }
                if !any {
                    ui.label(RichText::new("No sound differences.").weak());
                }
            });
    });
}
