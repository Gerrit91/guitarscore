//! The centre of a diff tab when a non-bar entry of the Changes panel is chosen: the
//! change old and new. Song info, layout summaries, tracks and the mixer buses are tables
//! (what, old, new; differing values red and green). A track's sound and the master chain
//! show the Sound chain board old and new, the changed blocks outlined, and under them
//! each changed block's knobs old and new with the turned knobs marked red (old) and
//! green (new). Everything here is read-only.

use std::collections::BTreeSet;

use egui::{Color32, RichText, ScrollArea, Sense, Stroke};
use gscore_guitar::BLOCKS;
use gscore_model::diff::{BarPair, Summary, TrackDiff};
use gscore_model::{MeasureIndex, Song, TrackIndex};
use gscore_sound_state::SongState;
use gscore_sound_state::diff::{BlockChange, BlockChangeKind};

use super::entries::{self, ChangeEntry, track_name};
use super::{DiffTab, count};
use crate::app::bar_preview::line_box;
use crate::app::sound_chain::{BoardExtras, block_knobs, board, board_box_rects};
use crate::app::string_sound::{
    KnobMarks, StringsTab, sound_knobs, take_marked_knob_drawn, with_knob_marks,
};
use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
use crate::settings::{StringSound, kind_from_id};

const ADDED: Color32 = count::PLUS;
const REMOVED: Color32 = count::MINUS;

/// One table row: what, the old value, the new value.
struct Row {
    what: String,
    before: String,
    after: String,
}

impl Row {
    fn new(what: impl Into<String>, before: impl Into<String>, after: impl Into<String>) -> Self {
        Row {
            what: what.into(),
            before: before.into(),
            after: after.into(),
        }
    }
}

/// Draws the chosen non-bar `entry` old and new.
pub(super) fn show(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    entry: ChangeEntry,
    fonts: Option<(&gscore_layout::Fonts, gscore_layout::MusicFontChoice)>,
    zoom: f32,
) {
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(16, 8))
            .show(ui, |ui| {
                let (kind, what) = entries::columns(diff, new_song, entry);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(kind).size(18.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new(what).size(13.0));
                    ui.add_space(8.0);
                    count::entry(diff, entry).show(ui, false);
                });
                ui.add_space(6.0);
                match entry {
                    ChangeEntry::Bar(_) => {}
                    ChangeEntry::Song => {
                        let rows = diff
                            .song_diff
                            .song
                            .iter()
                            .map(|field| Row::new(field.what, &field.before, &field.after))
                            .collect();
                        table(ui, "diff_detail_song", diff, rows);
                    }
                    ChangeEntry::Summary(index) => {
                        if let Some(summary) = diff.song_diff.summaries.get(index) {
                            // A layout change shows the pages first, then its values.
                            if summary.what == "layout"
                                && let Some((fonts, music)) = fonts
                            {
                                page_previews(ui, diff, new_song, summary, fonts, music, zoom);
                                ui.add_space(10.0);
                            }
                            let rows = summary_rows(&summary.before, &summary.after);
                            table(ui, "diff_detail_summary", diff, rows);
                        }
                    }
                    ChangeEntry::Track(index) => {
                        let rows = track_rows(diff, new_song, index);
                        table(ui, "diff_detail_track", diff, rows);
                    }
                    ChangeEntry::Sound(index) => show_sound(ui, diff, new_song, index),
                    ChangeEntry::Buses => {
                        let rows = diff
                            .sound_diff
                            .buses
                            .iter()
                            .map(|field| Row::new(field.what, &field.before, &field.after))
                            .collect();
                        table(ui, "diff_detail_buses", diff, rows);
                    }
                    ChangeEntry::Master => {
                        let (old, new) = diff.sound_states(new_song);
                        let chain = |state: Option<&SongState>| {
                            state.and_then(|state| state.buses.master.clone())
                        };
                        chain_compare(
                            ui,
                            diff,
                            "diff_master",
                            (chain(old), chain(new)),
                            &diff.sound_diff.master,
                            (
                                "Master",
                                ("After the tracks and buses", "After the tracks and buses"),
                            ),
                            |_| {},
                        );
                    }
                }
            });
    });
}

/// A layout/media summary's parts ("; "-separated) side by side, matched by their name
/// (the text before ": ", or the first word), so the one changed part stands out.
/// Space between the old and new page previews, in points.
const PAGE_GAP: f32 = 16.0;

/// Width of each page preview: half the centre at 100% (within limits), scaled by the
/// score's zoom.
fn page_preview_width(available: f32, zoom: f32) -> f32 {
    let base = if available.is_finite() {
        ((available - PAGE_GAP) / 2.0 - 4.0).clamp(220.0, 430.0)
    } else {
        220.0
    };
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    (base * zoom).max(60.0)
}

/// The track whose own layout changed, when only track layout changed (no page setup,
/// whole-score line layout or song bar width): the first such track that exists in both
/// songs. `None` previews every track.
fn track_layout_parts<'a>(parts: &[&'a str]) -> Vec<(usize, &'a str)> {
    parts
        .iter()
        .skip(3)
        .filter_map(|part| {
            let rest = part.strip_prefix("track ")?;
            let (number, _) = rest.split_once(':')?;
            let index = number.parse::<usize>().ok()?.checked_sub(1)?;
            Some((index, *part))
        })
        .collect()
}

fn changed_track_layout(summary: &Summary, old_song: &Song, new_song: &Song) -> Option<usize> {
    let old_parts: Vec<&str> = summary.before.split("; ").collect();
    let new_parts: Vec<&str> = summary.after.split("; ").collect();
    let song_wide_unequal = !old_parts
        .iter()
        .take(3)
        .copied()
        .eq(new_parts.iter().take(3).copied());
    if song_wide_unequal {
        return None;
    }
    let old_tracks = track_layout_parts(&old_parts);
    let new_tracks = track_layout_parts(&new_parts);
    let keys: BTreeSet<usize> = old_tracks
        .iter()
        .chain(&new_tracks)
        .map(|(index, _)| *index)
        .collect();
    for index in keys {
        if index >= old_song.track_count() || index >= new_song.track_count() {
            continue;
        }
        let old = old_tracks
            .iter()
            .find(|(at, _)| *at == index)
            .map(|(_, part)| *part);
        let new = new_tracks
            .iter()
            .find(|(at, _)| *at == index)
            .map(|(_, part)| *part);
        if old != new {
            return Some(index);
        }
    }
    None
}

/// The old and new measure of the first aligned bar whose line break on `track` differs.
fn changed_break(diff: &DiffTab, new_song: &Song, track: usize) -> Option<(usize, usize)> {
    let key = TrackIndex::new(track);
    let old_track = diff.old_song.track(key)?;
    let new_track = new_song.track(key)?;
    for pair in diff.song_diff.bars.iter() {
        let (old, new) = match *pair {
            BarPair::Same { old, new } | BarPair::Changed { old, new } => (old, new),
            BarPair::Inserted { .. } | BarPair::Removed { .. } => continue,
        };
        let (Some(old_measure), Some(new_measure)) = (
            old_track.measure(MeasureIndex::new(old)),
            new_track.measure(MeasureIndex::new(new)),
        ) else {
            continue;
        };
        if old_measure.system_break() != new_measure.system_break() {
            return Some((old, new));
        }
    }
    None
}

/// The system (line) of `layout` that holds `measure`.
fn line_of_measure(layout: &gscore_layout::Layout, measure: usize) -> Option<usize> {
    layout
        .places
        .measures
        .iter()
        .find(|place| place.measure.get() == measure)
        .map(|place| place.system)
}

/// The page where the two versions' lines first differ, old and new side by side, as
/// each prints it; the differing line is framed on each page, at the score's zoom. A
/// change to one track's own layout previews that track alone, at its changed break.
#[allow(clippy::too_many_arguments)]
fn page_previews(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    new_song: &Song,
    summary: &Summary,
    fonts: &gscore_layout::Fonts,
    music: gscore_layout::MusicFontChoice,
    zoom: f32,
) {
    let gap = PAGE_GAP;
    let width = page_preview_width(ui.available_width(), zoom);
    let track = changed_track_layout(summary, &diff.old_song, new_song);
    let focus = track.and_then(|track| changed_break(diff, new_song, track));
    let (old, new) = diff.page_layouts(new_song, fonts, track);
    let parting = match (old.as_deref(), new.as_deref()) {
        (Some(old), Some(new)) => {
            let old_starts = line_starts(old);
            let new_starts = line_starts(new);
            let at = old_starts
                .iter()
                .zip(&new_starts)
                .position(|(a, b)| a != b)
                .unwrap_or_else(|| old_starts.len().min(new_starts.len()));
            (at < old_starts.len().max(new_starts.len())).then_some(at)
        }
        _ => None,
    };
    if let Some(track) = track {
        ui.label(
            RichText::new(format!(
                "Track {}: {}",
                track.saturating_add(1),
                track_name(new_song, track)
            ))
            .weak(),
        );
        ui.add_space(2.0);
    }
    ui.horizontal_top(|ui| {
        for (side, label, layout, color, focus) in [
            (
                "Old",
                &diff.labels.0,
                old.as_deref(),
                REMOVED,
                focus.map(|(old, _)| old),
            ),
            (
                "New",
                &diff.labels.1,
                new.as_deref(),
                ADDED,
                focus.map(|(_, new)| new),
            ),
        ] {
            ui.vertical(|ui| {
                ui.label(RichText::new(format!("{side} \u{2014} {label}")).strong());
                ui.add_space(2.0);
                match layout {
                    Some(layout) => {
                        let line = focus
                            .and_then(|measure| line_of_measure(layout, measure))
                            .or(parting);
                        let (page, mark) = preview_page(layout, line, &fonts.music);
                        egui::Frame::new()
                            .stroke(Stroke::new(2.0, color))
                            .show(ui, |ui| {
                                crate::app::settings_page::paint_page(
                                    ui,
                                    layout,
                                    page,
                                    width,
                                    music,
                                    &format!("{side} page {}", page.saturating_add(1)),
                                    &mark.map(|mark| vec![(mark, color)]).unwrap_or_default(),
                                );
                            });
                        ui.label(
                            RichText::new(format!(
                                "Page {} of {}",
                                page.saturating_add(1),
                                layout.pages.len()
                            ))
                            .small()
                            .weak(),
                        );
                    }
                    None => {
                        ui.label(RichText::new("The pages could not be laid out.").weak());
                    }
                }
            });
            ui.add_space(gap);
        }
    });
}

/// The first bar of each line of a layout.
fn line_starts(layout: &gscore_layout::Layout) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut system = None;
    for measure in &layout.places.measures {
        if system != Some(measure.system) {
            system = Some(measure.system);
            starts.push(measure.measure.get());
        }
    }
    starts
}

/// The page holding line `line` of `layout`, and the line's area on it.
fn preview_page(
    layout: &gscore_layout::Layout,
    line: Option<usize>,
    music: &gscore_layout::MusicFont,
) -> (usize, Option<gscore_layout::Rect>) {
    let mark = line.and_then(|line| line_box(layout, line, music));
    let page = mark.map_or(0, |mark| {
        layout
            .pages
            .iter()
            .rposition(|page| page.origin.y <= mark.origin.y)
            .unwrap_or(0)
    });
    (page, mark)
}

fn summary_rows(before: &str, after: &str) -> Vec<Row> {
    fn parts(text: &str) -> Vec<(String, String)> {
        text.split("; ")
            .filter(|part| !part.is_empty())
            .map(|part| match part.split_once(": ") {
                Some((name, value)) => (name.to_owned(), value.to_owned()),
                None => (
                    part.split_whitespace().next().unwrap_or(part).to_owned(),
                    part.to_owned(),
                ),
            })
            .collect()
    }
    let old = parts(before);
    let new = parts(after);
    let mut names: Vec<String> = old.iter().map(|(name, _)| name.clone()).collect();
    for (name, _) in &new {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    let value = |list: &[(String, String)], name: &str| {
        list.iter()
            .find(|(other, _)| other == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    names
        .iter()
        .map(|name| Row::new(name.clone(), value(&old, name), value(&new, name)))
        .collect()
}

/// A track's own changes: added or removed, renamed, its fields, its sound switches.
fn track_rows(diff: &DiffTab, new_song: &Song, index: usize) -> Vec<Row> {
    let old_song = &diff.old_song;
    match diff.song_diff.tracks.get(index) {
        Some(TrackDiff::Added {
            new, instrument, ..
        }) => vec![Row::new(
            "track",
            "",
            format!("{} ({instrument})", track_name(new_song, *new)),
        )],
        Some(TrackDiff::Removed {
            old, instrument, ..
        }) => vec![Row::new(
            "track",
            format!("{} ({instrument})", track_name(old_song, *old)),
            "",
        )],
        Some(TrackDiff::Matched {
            old,
            new,
            renamed,
            fields,
            sound_changes,
            ..
        }) => {
            let mut rows = Vec::new();
            if renamed.is_some() {
                rows.push(Row::new(
                    "name",
                    track_name(old_song, *old),
                    track_name(new_song, *new),
                ));
            }
            for field in fields {
                rows.push(Row::new(field.what, &field.before, &field.after));
            }
            for change in sound_changes {
                let bar = change
                    .new_bar
                    .or(change.old_bar)
                    .map_or_else(String::new, |bar| {
                        format!(", bar {}", bar.saturating_add(1))
                    });
                rows.push(Row::new(
                    format!("{} change{bar}", change.what),
                    change.before.clone().unwrap_or_default(),
                    change.after.clone().unwrap_or_default(),
                ));
            }
            rows
        }
        None => Vec::new(),
    }
}

/// A table of `rows`: what, then the old and the new value; a value that differs from the
/// other side is red (old) or green (new), an empty one a weak dash.
fn table(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    diff: &DiffTab,
    rows: Vec<Row>,
) {
    if rows.is_empty() {
        return;
    }
    let what_width = 150.0;
    let spacing = ui.spacing().item_spacing.x;
    let value_width = ((ui.available_width() - what_width - 2.0 * spacing) / 2.0 - 4.0).max(60.0);
    // Grid centers each cell in the row; give every cell the row's height so wrapped
    // values and the one-line labels next to them all start at the top.
    let height = |ui: &egui::Ui, width: f32, text: &RichText| {
        egui::WidgetText::from(text.clone())
            .into_galley(
                ui,
                Some(egui::TextWrapMode::Wrap),
                width,
                egui::FontSelection::Default,
            )
            .size()
            .y
    };
    let min_height = ui.spacing().interact_size.y;
    let cell = |ui: &mut egui::Ui, width: f32, row_height: f32, text: RichText| {
        ui.allocate_ui_with_layout(
            egui::vec2(width, row_height),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_width(width);
                ui.add(egui::Label::new(text).wrap());
            },
        );
    };
    egui::Grid::new(id)
        .striped(true)
        .num_columns(3)
        .spacing(egui::vec2(spacing, 6.0))
        .show(ui, |ui| {
            let blank = RichText::new("").weak();
            let old = RichText::new(format!("Old \u{2014} {}", diff.labels.0)).strong();
            let new = RichText::new(format!("New \u{2014} {}", diff.labels.1)).strong();
            let header_height = height(ui, what_width, &blank)
                .max(height(ui, value_width, &old))
                .max(height(ui, value_width, &new))
                .max(min_height);
            cell(ui, what_width, header_height, blank);
            cell(ui, value_width, header_height, old);
            cell(ui, value_width, header_height, new);
            ui.end_row();
            for row in rows {
                let differs = row.before != row.after;
                let value = |text: &str, color: Color32| {
                    if text.is_empty() {
                        RichText::new("\u{2014}").weak()
                    } else if differs {
                        RichText::new(text).color(color)
                    } else {
                        RichText::new(text)
                    }
                };
                let what = RichText::new(&row.what).weak();
                let before = value(&row.before, REMOVED);
                let after = value(&row.after, ADDED);
                let row_height = height(ui, what_width, &what)
                    .max(height(ui, value_width, &before))
                    .max(height(ui, value_width, &after))
                    .max(min_height);
                cell(ui, what_width, row_height, what);
                cell(ui, value_width, row_height, before);
                cell(ui, value_width, row_height, after);
                ui.end_row();
            }
        });
}

/// A track's sound old and new: its notes and field changes, then its chain.
fn show_sound(ui: &mut egui::Ui, diff: &DiffTab, new_song: &Song, index: usize) {
    let Some(track) = diff.sound_diff.tracks.get(index) else {
        return;
    };
    if track.added {
        ui.label(RichText::new("The track is new, with this sound.").color(ADDED));
    }
    if track.removed {
        ui.label(RichText::new("The track was removed, with this sound.").color(REMOVED));
    }
    if track.unreadable {
        ui.label("The GuitarScore sound settings of one version cannot be read.");
    }
    if let Some(tone) = &track.tone_name {
        ui.label(format!("Tone: {tone}"));
    }
    let (old, new) = diff.sound_states(new_song);
    // The strings' own knobs (the board's first box), old and new.
    let strings = |state: Option<&SongState>, number: Option<usize>| {
        let tone = state?.track(number?)?.sound.tone.as_ref()?;
        Some(match kind_from_id(&tone.kind) {
            Some(kind) => tone.sound.for_kind(kind),
            None => tone.sound,
        })
    };
    let sounds = (strings(old, track.old), strings(new, track.new));
    // The strings' knobs are drawn below, ringed, in their place: the table keeps the rest.
    let knobs: Vec<&str> = match sounds {
        (Some(old), Some(new)) => gscore_sound_state::string_sound_changes(&old, &new)
            .iter()
            .map(|change| change.what)
            .collect(),
        _ => Vec::new(),
    };
    let rows: Vec<Row> = track
        .fields
        .iter()
        .filter(|field| !knobs.contains(&field.what))
        .map(|field| Row::new(field.what, &field.before, &field.after))
        .collect();
    if !rows.is_empty() {
        table(ui, ("diff_detail_sound", index), diff, rows);
        ui.add_space(10.0);
    }
    let chain = |state: Option<&SongState>, number: Option<usize>| {
        let number = number?;
        state?
            .track(number)?
            .sound
            .tone
            .as_ref()
            .map(|tone| tone.chain.clone())
    };
    let chains = (chain(old, track.old), chain(new, track.new));
    if chains.0.is_none() && chains.1.is_none() && track.blocks.is_empty() {
        return;
    }
    // The source box's second line: the tone each side plays, when it changed.
    let tone = track.fields.iter().find(|field| field.what == "tone");
    let subtitles = (
        tone.map_or("Old", |field| field.before.as_str()),
        tone.map_or("New", |field| field.after.as_str()),
    );
    let turned: Vec<String> = track
        .fields
        .iter()
        .map(|field| field.what.to_owned())
        .collect();
    chain_compare(
        ui,
        diff,
        &format!("diff_sound_{index}"),
        chains,
        &track.blocks,
        (&track.name, subtitles),
        |ui| {
            if let (Some(old), Some(new)) = sounds {
                strings_compare(ui, diff, index, (old, new), &turned);
            }
        },
    );
}

/// The strings box's knob tabs that hold a turned knob, old and new: the turned knobs
/// ringed red (old) and green (new).
fn strings_compare(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    index: usize,
    (old, new): (StringSound, StringSound),
    turned: &[String],
) {
    let marks = |color| KnobMarks {
        names: turned.to_vec(),
        color,
    };
    for tab in StringsTab::ALL {
        if tab == StringsTab::Kind {
            continue;
        }
        // Drawn once where nobody sees it, to learn whether this tab has a turned knob.
        let _ = take_marked_knob_drawn(ui);
        let mut probe = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("diff_strings_probe", index, tab))
                .max_rect(ui.max_rect())
                .invisible(),
        );
        with_knob_marks(&mut probe, marks(REMOVED), |ui| {
            let (mut sound, mut shown) = (old, tab);
            let _ = sound_knobs(ui, &mut sound, &mut shown, false);
        });
        if !take_marked_knob_drawn(ui) {
            continue;
        }
        ui.separator();
        ui.label(RichText::new(format!("Strings \u{00b7} {}", tab.label())).strong());
        ui.add_space(4.0);
        for (side, label, sound, color) in [
            ("Old", &diff.labels.0, old, REMOVED),
            ("New", &diff.labels.1, new, ADDED),
        ] {
            ui.label(RichText::new(format!("{side} \u{2014} {label}")).weak());
            let shown = ui.push_id(("diff_strings", index, tab, side), |ui| {
                with_knob_marks(ui, marks(color), |ui| {
                    let (mut sound, mut shown) = (sound, tab);
                    let _ = sound_knobs(ui, &mut sound, &mut shown, false);
                });
            });
            let _ = ui.interact(
                shown.response.rect,
                ui.scope_id().with(("diff_strings_cover", index, tab, side)),
                Sense::click_and_drag(),
            );
            ui.add_space(4.0);
        }
        let _ = take_marked_knob_drawn(ui);
    }
    ui.add_space(8.0);
}

/// The strings box's knob tabs of `sound` that hold a knob named in `names`, each with its
/// tab name: those knobs ringed in `color`. For one side of a merge.
pub(in crate::app) fn marked_strings_tabs(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    sound: StringSound,
    names: &[String],
    color: Color32,
) {
    let marks = || KnobMarks {
        names: names.to_vec(),
        color,
    };
    for tab in StringsTab::ALL {
        if tab == StringsTab::Kind {
            continue;
        }
        let _ = take_marked_knob_drawn(ui);
        let mut probe = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("marked_strings_probe", salt, tab))
                .max_rect(ui.max_rect())
                .invisible(),
        );
        with_knob_marks(&mut probe, marks(), |ui| {
            let (mut sound, mut shown) = (sound, tab);
            let _ = sound_knobs(ui, &mut sound, &mut shown, false);
        });
        if !take_marked_knob_drawn(ui) {
            continue;
        }
        ui.label(RichText::new(format!("Strings \u{00b7} {}", tab.label())).weak());
        let shown = ui.push_id(("marked_strings", salt, tab), |ui| {
            with_knob_marks(ui, marks(), |ui| {
                let (mut sound, mut shown) = (sound, tab);
                let _ = sound_knobs(ui, &mut sound, &mut shown, false);
            });
        });
        let _ = ui.interact(
            shown.response.rect,
            ui.scope_id().with(("marked_strings_cover", salt, tab)),
            Sense::click_and_drag(),
        );
        let _ = take_marked_knob_drawn(ui);
    }
}

/// A chain block's knobs, read-only, the ones named in `names` ringed in `color`. For one
/// side of a merge.
pub(in crate::app) fn marked_block_knobs(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    mut setting: BlockSetting,
    names: &[String],
    color: Color32,
) {
    let shown = ui.push_id(("marked_block", salt), |ui| {
        let marks = KnobMarks {
            names: names.to_vec(),
            color,
        };
        with_knob_marks(ui, marks, |ui| {
            let _ = block_knobs(ui, &mut setting, false, 0.0, None);
        });
    });
    let _ = ui.interact(
        shown.response.rect,
        ui.scope_id().with(("marked_block_cover", salt)),
        Sense::click_and_drag(),
    );
    let _ = take_marked_knob_drawn(ui);
}

/// The chain old and new as Sound chain boards (changed blocks outlined), then each
/// changed block's knobs old and new.
fn chain_compare(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    salt: &str,
    (old, new): (Option<ChainSetting>, Option<ChainSetting>),
    blocks: &[BlockChange],
    (source, (old_subtitle, new_subtitle)): (&str, (&str, &str)),
    before_blocks: impl FnOnce(&mut egui::Ui),
) {
    let changed_slots: Vec<usize> = blocks.iter().filter_map(|block| block.slot).collect();
    for (side, label, chain, color, subtitle) in [
        ("Old", &diff.labels.0, &old, REMOVED, old_subtitle),
        ("New", &diff.labels.1, &new, ADDED, new_subtitle),
    ] {
        ui.label(RichText::new(format!("{side} \u{2014} {label}")).strong());
        ui.add_space(2.0);
        match chain {
            Some(chain) => {
                ui.push_id((salt, side), |ui| {
                    read_only_board(ui, chain, (source, subtitle), &changed_slots, color);
                });
            }
            None => {
                ui.label(
                    RichText::new("The built-in tone: this version stores no chain of its own.")
                        .weak(),
                );
            }
        }
        ui.add_space(8.0);
    }
    before_blocks(ui);
    for block in blocks {
        ui.push_id((salt, "block", block.slot), |ui| {
            show_block(ui, diff, block, (old.as_ref(), new.as_ref()));
        });
    }
}

/// A Sound chain board that cannot be changed: drawn as the window draws it, with a cover
/// over it that takes the clicks, and the places in `changed` outlined in `color`.
pub(in crate::app) fn read_only_board(
    ui: &mut egui::Ui,
    chain: &ChainSetting,
    source: (&str, &str),
    changed: &[usize],
    color: Color32,
) {
    let drawn = ui.scope(|ui| {
        let _ = board(
            ui,
            super::super::sound_chain::BoardSource {
                symbol: None,
                title: source.0,
                detail: source.1,
            },
            chain,
            usize::MAX,
            usize::MAX - 1,
            None,
            BoardExtras {
                can_send: false,
                ends: None,
                plugins: None,
                editors_open: [false; BLOCKS],
            },
        );
    });
    let area = drawn.response.rect;
    let painter = ui.painter();
    for (index, rect) in board_box_rects(area, false) {
        if changed.contains(&index) {
            let rect = rect.expand(3.0);
            painter.rect_filled(rect, 6.0, color.gamma_multiply(0.12));
            painter.rect_stroke(
                rect,
                6.0,
                Stroke::new(2.0, color),
                egui::StrokeKind::Outside,
            );
        }
    }
    let _ = ui.interact(area, ui.scope_id().with("cover"), Sense::click_and_drag());
}

/// One changed block: its place and name, then its knobs old and new (the turned ones
/// marked; an added, removed or replaced block's whole row framed in its colour), and
/// its values as a table.
fn show_block(
    ui: &mut egui::Ui,
    diff: &DiffTab,
    block: &BlockChange,
    (old, new): (Option<&ChainSetting>, Option<&ChainSetting>),
) {
    let place = block
        .slot
        .map_or_else(String::new, |slot| format!("Place {slot} \u{00b7} "));
    let verb = match block.kind {
        BlockChangeKind::Added => "added",
        BlockChangeKind::Removed => "removed",
        BlockChangeKind::Replaced => "replaced",
        BlockChangeKind::Changed => "changed",
    };
    ui.separator();
    ui.label(RichText::new(format!("{place}{} {verb}", block.label)).strong());
    ui.add_space(4.0);
    let at = |chain: Option<&ChainSetting>| -> Option<BlockSetting> {
        let index = block.slot?.checked_sub(1)?;
        chain?
            .blocks
            .get(index)
            .filter(|setting| setting.choice != BlockChoice::Empty)
            .cloned()
    };
    let turned: Vec<String> = block
        .changes
        .iter()
        .map(|change| change.what.to_owned())
        .collect();
    let whole = block.kind != BlockChangeKind::Changed;
    // Whether the knobs show the change: then a table of the same values says it twice.
    let mut shown_in_knobs = false;
    let _ = take_marked_knob_drawn(ui);
    for (side, label, setting, color) in [
        ("Old", &diff.labels.0, at(old), REMOVED),
        ("New", &diff.labels.1, at(new), ADDED),
    ] {
        let Some(mut setting) = setting else {
            continue;
        };
        ui.label(RichText::new(format!("{side} \u{2014} {label}")).weak());
        let frame = egui::Frame::new()
            .inner_margin(egui::Margin::same(4))
            .corner_radius(6.0)
            .stroke(if whole {
                Stroke::new(2.0, color)
            } else {
                Stroke::NONE
            })
            .fill(if whole {
                color.gamma_multiply(0.08)
            } else {
                Color32::TRANSPARENT
            });
        // Each side in its own id scope: the same knobs appear old and new.
        let shown = ui
            .push_id(side, |ui| {
                frame.show(ui, |ui| {
                    let marks = KnobMarks {
                        names: if whole { Vec::new() } else { turned.clone() },
                        color,
                    };
                    with_knob_marks(ui, marks, |ui| {
                        let _ = block_knobs(ui, &mut setting, false, 0.0, None);
                    });
                    shown_in_knobs |= whole || take_marked_knob_drawn(ui);
                })
            })
            .inner;
        let _ = ui.interact(
            shown.response.rect,
            ui.scope_id().with((side, "cover")),
            Sense::click_and_drag(),
        );
        ui.add_space(4.0);
    }
    if !shown_in_knobs {
        // A plugin's parameters or the output level: no knob of this board shows them.
        let rows: Vec<Row> = block
            .changes
            .iter()
            .map(|change| Row::new(change.what, &change.before, &change.after))
            .collect();
        table(ui, ("diff_block", block.slot), diff, rows);
    }
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use gscore_model::testing;
    use gscore_model::{MeasureIndex, SystemBreak, TrackIndex};

    use super::{
        DiffTab, Row, Summary, changed_break, changed_track_layout, page_preview_width, table,
    };

    #[test]
    fn page_previews_fill_half_the_width_and_follow_the_zoom() {
        let base = page_preview_width(838.0, 1.0);
        assert!((base - 407.0).abs() < 0.1, "{base}");
        assert!((page_preview_width(838.0, 1.25) - base * 1.25).abs() < 0.1);
        assert!(
            page_preview_width(100.0, 1.0) >= 220.0,
            "not tinier than its floor"
        );
        assert!(
            page_preview_width(2000.0, 1.0) <= 430.0,
            "capped on a wide screen"
        );
        assert!(page_preview_width(838.0, f32::NAN).is_finite());
        assert!(page_preview_width(f32::NAN, 1.25).is_finite());
    }

    #[test]
    fn table_rows_align_wrapped_values_at_the_top() {
        let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
        let tab = DiffTab::new(
            song.clone(),
            ("old".to_owned(), "new".to_owned()),
            gscore_model::diff::diff(&song, &song),
            Default::default(),
        );
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 300.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                let rows = vec![Row::new(
                    "page",
                    "page A4 portrait 210 x 297 mm, margins top 15 right 10 bottom 10 left 10 mm, \
                     scale 100%, page numbers on, copyright on, running header off",
                    "short",
                )];
                table(ui, "test_wrapped_table", &tab, rows);
            });
        harness.run();
        let label = harness.get_by_label("page").rect();
        let value = harness.get_by_label_contains("page A4 portrait 210").rect();
        assert!(
            (label.top() - value.top()).abs() < 1.5,
            "the label starts at the wrapped value's first line: {label:?} vs {value:?}"
        );
    }

    #[test]
    fn a_tracks_own_line_layout_previews_that_track_at_its_changed_break() {
        let old = testing::song(&[testing::GUITAR_6; 4], 7).unwrap();
        let mut new = old.clone();
        // An earlier bar may be removed; the break still pairs with its opposite bar.
        let _ = new.delete_measure(MeasureIndex::new(1)).unwrap();
        let _ = new
            .set_system_break(TrackIndex::new(2), MeasureIndex::new(4), SystemBreak::Line)
            .unwrap();
        let song_diff = gscore_model::diff::diff(&old, &new);
        let summary = song_diff
            .summaries
            .iter()
            .find(|summary| summary.what == "layout")
            .expect("a layout change");
        assert_eq!(changed_track_layout(summary, &old, &new), Some(2));
        let tab = DiffTab::new(
            old,
            ("old".to_owned(), "new".to_owned()),
            song_diff,
            Default::default(),
        );
        let expected_old = tab
            .song_diff
            .bars
            .iter()
            .find_map(|pair| match *pair {
                gscore_model::diff::BarPair::Same { old, new: 4 }
                | gscore_model::diff::BarPair::Changed { old, new: 4 } => Some(old),
                _ => None,
            })
            .expect("bar 5 exists in both");
        assert_eq!(changed_break(&tab, &new, 2), Some((expected_old, 4)));
        // A song-wide layout change previews every track instead.
        let wide = Summary {
            what: "layout",
            before: "page A; multi-track line starts: none; song bar widths: none".to_owned(),
            after: "page B; multi-track line starts: none; song bar widths: none".to_owned(),
        };
        assert_eq!(changed_track_layout(&wide, &new, &new), None);
    }
}
