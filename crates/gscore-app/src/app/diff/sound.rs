//! The diff's decoded sound differences: per track the Engine/tone/chain fields, chain
//! block changes (by slot, with each knob's Sound chain label), added/removed tones,
//! unreadable blocks, then the mixer buses and master chain.

use egui::{Color32, RichText};
use gscore_sound_state::SoundDiff;
use gscore_sound_state::diff::{BlockChange, BlockChangeKind};

use super::field_line;

const ADDED: Color32 = super::count::PLUS;
const REMOVED: Color32 = super::count::MINUS;

fn slot_prefix(slot: Option<usize>) -> String {
    slot.map_or_else(String::new, |slot| format!("Slot {slot}: "))
}

/// The lines describing one block change: the first is the coloured summary, the rest
/// are the knob changes.
fn block_lines(block: &BlockChange) -> (String, Option<Color32>, Vec<String>) {
    let slot = slot_prefix(block.slot);
    match block.kind {
        BlockChangeKind::Added => {
            let details = block
                .changes
                .iter()
                .map(|change| format!("{}: {}", change.what, change.after))
                .collect();
            (format!("{slot}{} added", block.label), Some(ADDED), details)
        }
        BlockChangeKind::Removed => {
            let details = block
                .changes
                .iter()
                .map(|change| format!("{}: {}", change.what, change.before))
                .collect();
            (
                format!("{slot}{} removed", block.label),
                Some(REMOVED),
                details,
            )
        }
        BlockChangeKind::Replaced => {
            let details = block.changes.iter().map(field_line).collect();
            (format!("{slot}{} replaced", block.label), None, details)
        }
        BlockChangeKind::Changed => {
            let details = block.changes.iter().map(field_line).collect();
            (format!("{slot}{} changed", block.label), None, details)
        }
    }
}

fn show_block(ui: &mut egui::Ui, block: &BlockChange) {
    let (headline, color, details) = block_lines(block);
    let text = RichText::new(format!("\u{2022} {headline}"));
    ui.label(match color {
        Some(color) => text.color(color),
        None => text,
    });
    for detail in details {
        ui.label(RichText::new(format!("      {detail}")).weak());
    }
}

/// Draws the decoded sound differences (`SoundDiff`) inside the caller's scroll area.
pub(super) fn show(ui: &mut egui::Ui, sound: &SoundDiff) {
    let mut any = false;
    for (index, track) in sound.tracks.iter().enumerate() {
        let changed = track.added
            || track.removed
            || track.unreadable
            || !track.fields.is_empty()
            || !track.blocks.is_empty();
        if !changed {
            continue;
        }
        any = true;
        let number = track
            .new
            .or(track.old)
            .map_or(0, |track| track.saturating_add(1));
        let suffix = if track.added {
            " (added)"
        } else if track.removed {
            " (removed)"
        } else {
            ""
        };
        let title = format!("Track {number}: {}{suffix}", track.name);
        egui::CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("diff_sound_track", index))
            .default_open(true)
            .show(ui, |ui| {
                if track.added {
                    ui.label(RichText::new("\u{2022} Track added").color(ADDED));
                }
                if track.removed {
                    ui.label(RichText::new("\u{2022} Track removed").color(REMOVED));
                }
                if track.unreadable {
                    ui.label("\u{2022} GuitarScore sound settings unreadable");
                }
                if let Some(tone) = &track.tone_name {
                    ui.label(format!("\u{2022} Tone: {tone}"));
                }
                for field in &track.fields {
                    ui.label(format!("\u{2022} {}", field_line(field)));
                }
                for block in &track.blocks {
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
}
