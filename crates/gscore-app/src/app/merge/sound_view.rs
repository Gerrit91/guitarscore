//! A sound conflict about a track's effect chain or strings, shown as the Sound chain
//! window draws it: mine's and theirs' board, read-only, with the place in question
//! outlined (in the accent colour on the side taken).

use egui::RichText;
use gscore_model::{Choice, MergeConflict};
use gscore_sound_state::{SongState, chain_place, is_strings};

use super::MergeTab;
use crate::app::diff::detail::{marked_block_knobs, marked_strings_tabs, read_only_board};
use crate::app::style;
use crate::chain_settings::BlockChoice;
use crate::settings::kind_from_id;

/// Mine's and theirs' decoded sound blocks.
pub(super) type SideStates = (Option<SongState>, Option<SongState>);

/// Decodes the sound block of mine and theirs.
pub(super) fn side_states(merge: &MergeTab) -> SideStates {
    let decode = |mine: bool| SongState::of_song(merge.side_song(mine)).ok().flatten();
    (decode(true), decode(false))
}

/// The knobs the conflict is about: every knob mine or theirs turned at `place` (the
/// strings with `None`), so each side and the result ring the same ones.
fn turned_knobs(
    merge: &MergeTab,
    place: Option<usize>,
    numbers: (Option<usize>, Option<usize>),
) -> Vec<String> {
    let (mine, theirs) = merge.sound_diffs();
    let mut names: Vec<String> = Vec::new();
    for (diff, number) in [(mine, numbers.0), (theirs, numbers.1)] {
        let Some(track) =
            number.and_then(|number| diff.tracks.iter().find(|track| track.new == Some(number)))
        else {
            continue;
        };
        let turned: Vec<&str> = match place {
            Some(place) => track
                .blocks
                .iter()
                .filter(|block| block.slot == Some(place))
                .flat_map(|block| block.changes.iter().map(|change| change.what))
                .collect(),
            None => track.fields.iter().map(|field| field.what).collect(),
        };
        for name in turned {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

/// Whether the conflict is about a chain place or the strings, shown as boards.
pub(super) fn has_boards(conflict: &MergeConflict) -> bool {
    conflict.track.is_some() && (chain_place(conflict).is_some() || is_strings(conflict))
}

/// Mine's and theirs' boards for a chain or strings conflict, each under its heading with
/// the side's value and (when `index` is the conflict to decide) the box that takes it,
/// and with the knobs in question. Returns the side whose box was ticked.
pub(super) fn boards(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    conflict: &MergeConflict,
    index: Option<usize>,
) -> Option<Choice> {
    let place = chain_place(conflict);
    if place.is_none() && !is_strings(conflict) {
        return None;
    }
    let track = conflict.track?;
    let values = conflict
        .detail
        .strip_prefix("mine: ")
        .and_then(|rest| rest.split_once("; theirs: "));
    let mut clicked = None;
    let origin = merge.track_origins.get(track).copied().unwrap_or_default();
    let (mine_state, theirs_state) = merge.sound_states();
    // The board's first box is the strings; places count from 1 after it.
    let outlined: Vec<usize> = vec![place.unwrap_or(0)];
    let turned = turned_knobs(merge, place, (origin.mine, origin.theirs));
    let taken = merge.taken(merge.chosen);
    let tokens = style::tokens(ui);
    ui.add_space(10.0);
    for (heard, label, state, number, song) in [
        (
            Choice::Mine,
            merge.labels.0.as_str(),
            mine_state.as_ref(),
            origin.mine,
            merge.side_song(true),
        ),
        (
            Choice::Theirs,
            merge.labels.1.as_str(),
            theirs_state.as_ref(),
            origin.theirs,
            merge.side_song(false),
        ),
    ] {
        let name = super::conflicts::choice_label(heard);
        ui.horizontal(|ui| {
            let title = RichText::new(format!("{name} \u{2014} {label}")).strong();
            match index {
                Some(index) => {
                    let mut ticked = taken == Some(heard);
                    let response = style::check_box(ui, &mut ticked, title)
                        .on_hover_text("Keep this side's sound here in the result");
                    let described = format!("{name} for conflict {index} {}", conflict.location);
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label(described.as_str());
                    });
                    if response.clicked() && taken != Some(heard) {
                        clicked = Some(heard);
                    }
                }
                None => {
                    ui.label(title);
                }
            }
            if let Some((mine, theirs)) = values {
                let value = if heard == Choice::Mine { mine } else { theirs };
                ui.add_space(8.0);
                ui.label(RichText::new(value).weak());
            }
        });
        ui.add_space(2.0);
        let tone = number
            .and_then(|number| state?.track(number))
            .and_then(|entry| entry.sound.tone.as_ref());
        let Some(tone) = tone else {
            ui.label(RichText::new("The built-in tone: no chain of its own.").weak());
            ui.add_space(8.0);
            continue;
        };
        // The side taken in the accent colour.
        let color = if taken == Some(heard) {
            tokens.accent
        } else {
            tokens.text_weak
        };
        let track_name = number
            .and_then(|number| song.track(gscore_model::TrackIndex::new(number)))
            .map(|track| track.name().to_owned())
            .unwrap_or_default();
        ui.push_id(("merge_board", merge.chosen, name), |ui| {
            read_only_board(ui, &tone.chain, (&track_name, name), &outlined, color);
        });
        ui.add_space(4.0);
        let salt = (merge.chosen, name);
        match place {
            Some(place) => {
                let block = place
                    .checked_sub(1)
                    .and_then(|index| tone.chain.blocks.get(index))
                    .filter(|block| block.choice != BlockChoice::Empty);
                match block {
                    Some(block) => marked_block_knobs(ui, salt, block.clone(), &turned, color),
                    None => {
                        ui.label(RichText::new("No block in this place.").weak());
                    }
                }
            }
            None => {
                let sound = match kind_from_id(&tone.kind) {
                    Some(kind) => tone.sound.for_kind(kind),
                    None => tone.sound,
                };
                ui.label(format!("Strings: {}", tone.kind));
                marked_strings_tabs(ui, salt, sound, &turned, color);
            }
        }
        ui.add_space(8.0);
    }
    clicked
}
