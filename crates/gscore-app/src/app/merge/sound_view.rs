//! A sound conflict about a track's effect chain or strings, shown as the Sound chain
//! window draws it: mine's and theirs' board, read-only, with the place in question
//! outlined, each in its color (the side taken in the accent's outline).

use egui::RichText;
use gscore_model::{Choice, ConflictKind, MergeConflict, TrackOrigin};
use gscore_sound_state::merge::is_settings;
use gscore_sound_state::state::{Buses, TrackSound};
use gscore_sound_state::{SongState, bus_of, chain_place, is_strings};

use super::MergeTab;
use super::auto::{AutoChange, Source};
use crate::app::diff::count::{MINUS, PLUS};
use crate::app::diff::detail::{
    Sides, marked_block_knobs, marked_strings_tabs, read_only_board, settings_compare, show_kit,
    show_mixer_bus,
};
use crate::app::side_by_side;
use crate::app::style;
use crate::chain_settings::{BlockChoice, ChainSetting};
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

/// The knobs mine or theirs turned at `place` of the master chain.
fn turned_master_knobs(merge: &MergeTab, place: Option<usize>) -> Vec<String> {
    let (mine, theirs) = merge.sound_diffs();
    let blocks = mine.master.iter().chain(&theirs.master);
    let turned = blocks
        .filter(|block| block.slot == place)
        .flat_map(|block| &block.changes);
    let mut names: Vec<String> = turned.map(|change| change.what.to_owned()).collect();
    names.sort();
    names.dedup();
    names
}

/// Whether the conflict is about a chain place or the strings, shown as boards.
pub(super) fn has_boards(conflict: &MergeConflict) -> bool {
    chain_place(conflict).is_some() || (conflict.track.is_some() && is_strings(conflict))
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
    // The master's chain, or a track's.
    let master = conflict.kind == ConflictKind::Master;
    let origin = match conflict.track {
        Some(track) => merge.track_origins.get(track).copied().unwrap_or_default(),
        None if master => TrackOrigin::default(),
        None => return None,
    };
    let values = conflict
        .detail
        .strip_prefix("mine: ")
        .and_then(|rest| rest.split_once("; theirs: "));
    let mut clicked = None;
    let (mine_state, theirs_state) = merge.sound_states();
    // The board's first box is the strings; places count from 1 after it.
    let outlined: Vec<usize> = vec![place.unwrap_or(0)];
    let turned = if master {
        turned_master_knobs(merge, place)
    } else {
        turned_knobs(merge, place, (origin.mine, origin.theirs))
    };
    let taken = merge.taken(merge.chosen);
    ui.add_space(10.0);
    let choices = [Choice::Mine, Choice::Theirs];
    let colors = side_colors(merge);
    side_by_side::show(
        ui,
        colors,
        choices.iter().position(|side| taken == Some(*side)),
        |ui, side| {
            let mine = side == 0;
            let heard = if mine { Choice::Mine } else { Choice::Theirs };
            let label = if mine {
                &merge.labels.0
            } else {
                &merge.labels.1
            };
            let name = super::conflicts::choice_label(heard);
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
            if let Some((mine_value, theirs_value)) = values {
                let value = if mine { mine_value } else { theirs_value };
                ui.add(egui::Label::new(RichText::new(value).weak()).truncate())
                    .on_hover_text(value);
            }
        },
        |ui, side| {
            let mine = side == 0;
            let (state, number) = if mine {
                (mine_state.as_ref(), origin.mine)
            } else {
                (theirs_state.as_ref(), origin.theirs)
            };
            let name = if mine { "Mine" } else { "Theirs" };
            let color = colors.get(side).copied().unwrap_or(PLUS);
            let salt = (merge.chosen, name);
            let show_board = |ui: &mut egui::Ui, chain: &ChainSetting, title: &str| {
                ui.push_id(("merge_board", merge.chosen, name), |ui| {
                    read_only_board(ui, chain, (title, name), &outlined, color);
                });
                ui.add_space(4.0);
            };
            let show_place = |ui: &mut egui::Ui, chain: &ChainSetting, place: usize| {
                let block = place
                    .checked_sub(1)
                    .and_then(|index| chain.blocks.get(index))
                    .filter(|block| block.choice != BlockChoice::Empty);
                match block {
                    Some(block) => marked_block_knobs(ui, salt, block.clone(), &turned, color),
                    None => side_by_side::note(ui, "No block in this place."),
                }
            };
            if master {
                let chain = state.and_then(|state| state.buses.master.clone());
                let chain = chain.unwrap_or_default();
                show_board(ui, &chain, "Master");
                if let Some(place) = place {
                    show_place(ui, &chain, place);
                }
                return;
            }
            let tone = number
                .and_then(|number| state?.track(number))
                .and_then(|entry| entry.sound.tone.as_ref());
            let Some(tone) = tone else {
                side_by_side::note(ui, "The built-in tone: no chain of its own.");
                return;
            };
            let track_name = number
                .and_then(|number| {
                    let song = merge.side_song(mine);
                    song.track(gscore_model::TrackIndex::new(number))
                })
                .map(|track| track.name().to_owned())
                .unwrap_or_default();
            show_board(ui, &tone.chain, &track_name);
            match place {
                Some(place) => show_place(ui, &tone.chain, place),
                None => {
                    let sound = match kind_from_id(&tone.kind) {
                        Some(kind) => tone.sound.for_kind(kind),
                        None => tone.sound,
                    };
                    ui.label(format!("Strings: {}", tone.kind));
                    marked_strings_tabs(ui, salt, sound, &turned, color);
                }
            }
        },
    );
    ui.add_space(8.0);
    clicked
}

/// Mine's and theirs' color: with two versions mine is what is new (green) and theirs what
/// was (red); with an original both changed it.
pub(super) fn side_colors(merge: &MergeTab) -> [egui::Color32; 2] {
    [PLUS, if merge.two_way { MINUS } else { PLUS }]
}

/// The sound of track `number` in `state`, or an empty one.
fn sound_of(state: Option<&SongState>, number: Option<usize>) -> TrackSound {
    let track = state.and_then(|state| state.track(number?));
    track.map(|track| track.sound.clone()).unwrap_or_default()
}

/// Whether the conflict is about a track's sound settings outside its chain and strings.
pub(super) fn has_settings(conflict: &MergeConflict) -> bool {
    conflict.track.is_some() && is_settings(conflict)
}

/// The boxes that take mine or theirs for conflict `index`, over what is compared. Returns
/// the side ticked.
fn side_boxes(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    conflict: &MergeConflict,
    index: usize,
) -> Option<Choice> {
    let taken = merge.taken(index);
    let mut clicked = None;
    ui.columns(2, |columns| {
        for (ui, side) in columns.iter_mut().zip([Choice::Mine, Choice::Theirs]) {
            let name = super::conflicts::choice_label(side);
            let mut ticked = taken == Some(side);
            let response = style::check_box(ui, &mut ticked, RichText::new(name).strong())
                .on_hover_text("Keep this side's sound settings in the result");
            let label = format!("{name} for conflict {index} {}", conflict.location);
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(label.as_str());
            });
            if response.clicked() && taken != Some(side) {
                clicked = Some(side);
            }
        }
    });
    ui.add_space(8.0);
    clicked
}

/// Mine and theirs against each other, for conflict `index`.
fn both_sides(merge: &MergeTab, index: usize) -> Sides<'_> {
    Sides {
        words: ["Mine", "Theirs"],
        labels: [&merge.labels.0, &merge.labels.1],
        colors: side_colors(merge),
        taken: match merge.taken(index) {
            Some(Choice::Mine) => Some(0),
            Some(Choice::Theirs) => Some(1),
            None => None,
        },
    }
}

/// The original against what a side made of it, for a change merged by itself.
const ORIGINAL_AND_RESULT: Sides<'static> = Sides {
    words: ["Original", "Result"],
    labels: ["", ""],
    colors: [MINUS, PLUS],
    taken: None,
};

/// Mine's and theirs' mixer bus for conflict `index`: the boxes that take a side, then its
/// level and mute and its effect's knobs. Returns the side ticked.
pub(super) fn mixer_bus(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    conflict: &MergeConflict,
    index: usize,
) -> Option<Choice> {
    let bus = bus_of(conflict)?;
    let clicked = side_boxes(ui, merge, conflict, index);
    let (mine, theirs) = merge.sound_states();
    let [mine, theirs] = [mine, theirs].map(|state| buses(state.as_ref()));
    show_mixer_bus(ui, &both_sides(merge, index), bus, [&mine, &theirs]);
    clicked
}

/// What a side changed of a mixer bus, from the original, for a change merged by itself.
pub(super) fn bus_change(ui: &mut egui::Ui, merge: &MergeTab, change: &AutoChange) {
    let Some(bus) = bus_of(&change.place) else {
        return;
    };
    let (mine, theirs) = merge.sound_states();
    let new = match change.from {
        Source::Theirs => theirs,
        Source::Mine | Source::Both => mine,
    };
    let base = SongState::of_song(merge.base_song()).ok().flatten();
    let [old, new] = [&base, new].map(|state| buses(state.as_ref()));
    ui.add_space(6.0);
    show_mixer_bus(ui, &ORIGINAL_AND_RESULT, bus, [&old, &new]);
}

/// The mixer buses of `state`.
fn buses(state: Option<&SongState>) -> Buses {
    state.map_or_else(Buses::default, |state| state.buses.clone())
}

/// Mine's and theirs' sound settings for conflict `index`: the boxes that take a side, then
/// what differs as a table and, of a drum kit, part by part. Returns the side ticked.
pub(super) fn settings(
    ui: &mut egui::Ui,
    merge: &MergeTab,
    conflict: &MergeConflict,
    index: usize,
) -> Option<Choice> {
    let origin = merge.track_origins.get(conflict.track?).copied()?;
    let (mine, theirs) = merge.sound_states();
    let sounds = [
        sound_of(mine.as_ref(), origin.mine),
        sound_of(theirs.as_ref(), origin.theirs),
    ];
    let clicked = side_boxes(ui, merge, conflict, index);
    let sides = both_sides(merge, index);
    let salt = ("merge_settings", index);
    settings_compare(ui, salt, &sides, [&sounds[0], &sounds[1]]);
    clicked
}

/// What a side changed of a drum kit, from the original, for a change merged by itself.
pub(super) fn kit_change(ui: &mut egui::Ui, merge: &MergeTab, change: &AutoChange) {
    let place = &change.place;
    let origin = place.track.and_then(|track| merge.track_origins.get(track));
    let Some(origin) = origin.copied() else {
        return;
    };
    if place.kind != ConflictKind::SoundTrack || chain_place(place).is_some() {
        return;
    }
    let (mine, theirs) = merge.sound_states();
    let new = match change.from {
        Source::Theirs => sound_of(theirs.as_ref(), origin.theirs),
        Source::Mine | Source::Both => sound_of(mine.as_ref(), origin.mine),
    };
    let base = SongState::of_song(merge.base_song()).ok().flatten();
    let old = sound_of(base.as_ref(), origin.base);
    show_kit(
        ui,
        &ORIGINAL_AND_RESULT,
        ("merge_kit", merge.chosen),
        [&old, &new],
    );
}
