//! A sound conflict about a track's effect chain or strings, shown as the Sound chain
//! window draws it: mine's and theirs' board, read-only, with the place in question
//! outlined (in the accent colour on the side taken).

use egui::RichText;
use gscore_model::{Choice, MergeConflict};
use gscore_sound_state::{SongState, chain_place, is_strings};

use super::MergeTab;
use crate::app::diff::detail::read_only_board;
use crate::app::style;

/// Mine's and theirs' decoded sound blocks.
pub(super) type SideStates = (Option<SongState>, Option<SongState>);

/// Decodes the sound block of mine and theirs.
pub(super) fn side_states(merge: &MergeTab) -> SideStates {
    let decode = |mine: bool| SongState::of_song(merge.side_song(mine)).ok().flatten();
    (decode(true), decode(false))
}

/// Draws mine's and theirs' boards below a chain or strings conflict; nothing for other
/// conflicts.
pub(super) fn boards(ui: &mut egui::Ui, merge: &MergeTab, conflict: &MergeConflict) {
    let place = chain_place(conflict);
    if place.is_none() && !is_strings(conflict) {
        return;
    }
    let Some(track) = conflict.track else {
        return;
    };
    let origin = merge.track_origins.get(track).copied().unwrap_or_default();
    let (mine_state, theirs_state) = merge.sound_states();
    // The board's first box is the strings; places count from 1 after it.
    let outlined: Vec<usize> = vec![place.unwrap_or(0)];
    let taken = merge.taken(merge.chosen);
    let tokens = style::tokens(ui);
    ui.add_space(10.0);
    for (side, label, state, number) in [
        (Choice::Mine, &merge.labels.0, mine_state, origin.mine),
        (Choice::Theirs, &merge.labels.1, theirs_state, origin.theirs),
    ] {
        let name = super::conflicts::choice_label(side);
        ui.label(RichText::new(format!("{name} \u{2014} {label}")).strong());
        ui.add_space(2.0);
        let tone = number
            .and_then(|number| state.as_ref()?.track(number))
            .and_then(|entry| entry.sound.tone.as_ref());
        match tone {
            Some(tone) => {
                let color = if taken == Some(side) {
                    tokens.accent
                } else {
                    tokens.text_weak
                };
                let track_name = number
                    .and_then(|number| {
                        merge
                            .side_song(side == Choice::Mine)
                            .track(gscore_model::TrackIndex::new(number))
                            .map(|track| track.name().to_owned())
                    })
                    .unwrap_or_default();
                ui.push_id(("merge_board", merge.chosen, name), |ui| {
                    read_only_board(ui, &tone.chain, (&track_name, name), &outlined, color);
                });
            }
            None => {
                ui.label(RichText::new("The built-in tone: no chain of its own.").weak());
            }
        }
        ui.add_space(8.0);
    }
}
