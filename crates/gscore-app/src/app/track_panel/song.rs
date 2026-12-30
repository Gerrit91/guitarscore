//! The track panel's Song tab: the song's text information, the list of its sections and the
//! layout of the view the score shows.
//!
//! The settings window's Song tab has every field; this keeps the ones a song is usually
//! identified by at hand while editing. A section's row selects all its bars in every
//! track, ready for copying, deleting or looping, and puts the cursor on its first bar so
//! the score follows.

use egui::{Color32, RichText};
use gscore_edit::Command;
use gscore_model::{MAX_SONG_TEXT_CHARS, Section, SongInfo, SongTextField};

use super::super::GuitarScoreApp;
use super::super::grid::GridAction;
use super::super::score_views_dialog::{PanelLayout, PanelOpened};
use super::super::style;
use super::super::table;
use crate::document::GridData;
use crate::state::MeasureSelection;

/// The fields the Song tab shows, in order. The settings window edits all of them.
const FIELDS: &[SongTextField] = &[
    SongTextField::Title,
    SongTextField::Subtitle,
    SongTextField::Artist,
    SongTextField::Album,
    SongTextField::Composer,
    SongTextField::Lyricist,
    SongTextField::Copyright,
];

/// What the Song tab keeps between frames: its text fields as typed, one entry per field
/// in [`FIELDS`], and the song's values they were last synced from. Keeping the buffers
/// (rather than drawing them from the song every frame) keeps an input method's
/// composition intact while it is being typed.
#[derive(Debug, Default)]
pub(in crate::app) struct SongPanelState {
    /// The fields as typed.
    draft: Vec<String>,
    /// The song's values the draft was synced from, to notice outside edits (undo).
    base: Vec<String>,
    /// The section being dragged in the list (the bar its name starts at) and the one the
    /// pointer is over, which it would swap with.
    dragging: Option<usize>,
    target: Option<usize>,
    /// While several selected sections are dragged together: their first and last bar.
    run: Option<(usize, usize)>,
    /// What is opened in the View Layout group.
    layout: PanelOpened,
}

impl SongPanelState {
    /// Takes the song's values in, except the ones the user has typed over and not yet
    /// written (a command in flight, or an input method's composition).
    fn sync(&mut self, info: &SongInfo) {
        let song: Vec<String> = FIELDS.iter().map(|field| field.get(info)).collect();
        if song == self.base && self.draft.len() == song.len() {
            return;
        }
        if self.draft == self.base || self.draft.len() != song.len() {
            self.draft.clone_from(&song);
        }
        self.base = song;
    }
}

/// One section as the list shows it: where it starts, where its bars end (the bar before
/// the next section, or the song's last bar), and what it is called.
struct SectionRow<'a> {
    start: usize,
    end: usize,
    section: &'a Section,
}

impl GuitarScoreApp {
    /// The Song tab: the song's text fields and its sections.
    pub(super) fn song_tab(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let info = tab.document.song().info();
        let measure_count = tab.document.song().measure_count();
        let grid = tab.document.grid();
        // What the grid shows as selected, to mark the section whose bars are.
        let selection = tab.loop_measures();
        let track = tab.track;
        let mut layout = PanelLayout::of(tab, self.view.score_view.on_pages());
        let state = &mut tab.track_panel.song;
        state.sync(&info);
        let mut commands: Vec<Command> = Vec::new();
        let mut break_merge = false;
        let mut actions = SectionActions::default();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                style::section(ui, "song_information", "Song", |ui| {
                    for (index, field) in FIELDS.iter().enumerate() {
                        // A field that took the keyboard starts its own undo step, so each
                        // edit of a field is one step however long it is typed.
                        break_merge |= song_field(ui, *field, index, state, &info, &mut commands);
                    }
                });
                style::section(ui, "song_sections", "Sections", |ui| {
                    sections(ui, &grid, measure_count, selection, state, &mut actions);
                });
                style::section(ui, "song_view_layout", "View layout", |ui| {
                    let song = tab.document.song();
                    let kept = &mut state.layout;
                    layout.show(ui, song, &tab.lines, &tab.crowded, kept);
                });
            });
        if break_merge && let Some(tab) = self.tabs.get_mut(self.active) {
            tab.document.editor_mut().break_merge();
        }
        // Typing continues the undo step it started; the commands carry the field's text.
        for command in commands {
            self.apply_command(command, true);
        }
        // The drafts now follow what the song says (a command may have been refused).
        let info = self.document().map(|document| document.song().info());
        if let (Some(info), Some(tab)) = (&info, self.tabs.get_mut(self.active)) {
            tab.track_panel.song.sync(info);
        }
        self.apply_panel_layout(layout);
        // A drag starts by dropping the selection, so only the dragged section is marked.
        if actions.clear {
            self.apply_grid_action(GridAction::ClearSelection);
        }
        if let Some((from, to)) = actions.swap {
            self.swap_sections(from, to);
        }
        if let Some((first, last, to)) = actions.swap_run {
            self.swap_section_run(first, last, to);
        }
        if let Some(selection) = actions.select {
            self.apply_grid_action(GridAction::Select(selection));
            // The song grid shows the clicked section's first bar.
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.grid_reveal = actions.reveal.or(Some(selection.start()));
            }
            // The score follows to the section's first bar; the selection itself covers
            // every track, as the grid ruler's does.
            self.apply_grid_action(GridAction::MoveCursor {
                track,
                measure: selection.start(),
            });
        }
    }
}

/// One text field of the Song tab: its label, then the field filling the row. A change is
/// a [`Command`], so it can be undone. Returns whether the field took the keyboard this
/// frame.
fn song_field(
    ui: &mut egui::Ui,
    field: SongTextField,
    index: usize,
    state: &mut SongPanelState,
    info: &SongInfo,
    commands: &mut Vec<Command>,
) -> bool {
    let tokens = style::tokens(ui);
    let (changed, gained_focus) = ui
        .horizontal(|ui| {
            // The labels line up on the right, as a property sheet's do; a long one
            // shortens rather than widening the panel.
            let label_width = 64.0_f32.min(ui.available_width() * 0.4);
            ui.allocate_ui_with_layout(
                egui::vec2(label_width, 18.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(field.label()).small().color(tokens.text_weak),
                        )
                        .truncate(),
                    );
                },
            );
            let Some(text) = state.draft.get_mut(index) else {
                return (false, false);
            };
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .hint_text(field.label())
                    .char_limit(MAX_SONG_TEXT_CHARS)
                    .desired_width((ui.available_width() - 2.0).max(40.0)),
            );
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_label(format!("{} field", field.label()));
            });
            style::select_when_tabbed_into(ui, &response, text);
            (response.changed(), response.gained_focus())
        })
        .inner;
    if changed {
        let typed = state.draft.get(index).cloned().unwrap_or_default();
        if typed != field.get(info) {
            commands.push(Command::SetSongText { field, text: typed });
        }
    }
    gained_focus
}

/// One section as the table lists it: its bars, its name, its color, and whether the grid
/// shows those bars selected now.
struct SectionLine {
    start: usize,
    end: usize,
    title: String,
    bars: String,
    color: Color32,
    chosen: bool,
}

/// What the section rows asked for this frame.
#[derive(Debug, Default)]
struct SectionActions {
    /// A row was clicked: select its bars.
    select: Option<MeasureSelection>,
    /// The first bar of the section clicked, which the song grid scrolls to.
    reveal: Option<usize>,
    /// A row's drag began: drop the selection, so only the dragged section is marked.
    clear: bool,
    /// A row was dragged onto another: swap the two sections' bars.
    swap: Option<(usize, usize)>,
    /// Several selected sections (their first and last bar) were dragged onto another
    /// section (its first bar): swap the run with it.
    swap_run: Option<(usize, usize, usize)>,
}

/// The Sections category: a table like the track's tone presets, one row per section with
/// its color, its name and its bars; a click selects those bars in every track, and
/// dragging a row onto another swaps the two sections' bars.
fn sections(
    ui: &mut egui::Ui,
    grid: &GridData,
    measure_count: usize,
    selection: Option<MeasureSelection>,
    state: &mut SongPanelState,
    actions: &mut SectionActions,
) {
    let lines: Vec<SectionLine> = section_rows(grid, measure_count)
        .into_iter()
        .map(|row| {
            let title = if row.section.title.trim().is_empty() {
                "(untitled section)".to_owned()
            } else {
                row.section.title.clone()
            };
            let (first, last) = (row.start.saturating_add(1), row.end.saturating_add(1));
            let bars = if row.start == row.end {
                format!("bar {first}")
            } else {
                format!("bars {first}–{last}")
            };
            let (red, green, blue) = row.section.color.parts();
            SectionLine {
                start: row.start,
                end: row.end,
                title,
                bars,
                color: Color32::from_rgb(red, green, blue),
                // Every section a selection covers whole is marked (shift-clicks select several).
                chosen: selection.is_some_and(|shown| {
                    shown.track.is_none() && shown.start() <= row.start && row.end <= shown.end()
                }),
            }
        })
        .collect();
    if lines.is_empty() {
        ui.label(RichText::new("This song has no sections yet.").weak());
        ui.label(
            RichText::new(
                "Name a bar with the Section tool in the edit palette; it then lists here, \
                 and a click selects all its bars.",
            )
            .small()
            .weak(),
        );
        return;
    }
    // The row under the pointer while a row is dragged (not the dragged one), found anew
    // every frame: off the rows the drop does nothing.
    let mut hovered = None;
    let mut dropped = false;
    table::surface(ui, "song_sections_table", table::VISIBLE_ROWS, |ui| {
        // Rows scrolled out of view are still laid out; only the visible part counts.
        let visible = ui.clip_rect();
        let pointer = ui.input(|input| input.pointer.interact_pos());
        // Whether a bar lies in the run of sections being dragged together.
        let in_run = |run: Option<(usize, usize)>, bar: usize| {
            run.is_some_and(|(first, last)| (first..=last).contains(&bar))
        };
        for line in &lines {
            let dragging = state.dragging == Some(line.start) || in_run(state.run, line.start);
            let target = state.target == Some(line.start);
            let selected = line.chosen || dragging || target;
            let accessible = format!("Select the bars of section {}", line.title);
            let hint = format!("Select {} of \"{}\" in every track", line.bars, line.title);
            let (rect, response) = table::row(
                ui,
                &table::Row {
                    label: &line.title,
                    detail: Some(&line.bars),
                    swatch: Some(line.color),
                    symbol: None,
                    selected,
                    draggable: true,
                    accessible: &accessible,
                    hint: &hint,
                    reserve_right: 0.0,
                    check: None,
                },
            );
            if response.clicked() {
                let section = MeasureSelection {
                    anchor: line.start,
                    focus: line.end,
                    track: None,
                };
                actions.reveal = Some(line.start);
                // Shift-click grows the selection to take in this section too (and every
                // section between), as in the song grid's ruler.
                actions.select = Some(if ui.input(|input| input.modifiers.shift) {
                    let mut grown = selection
                        .unwrap_or(section)
                        .extend_to(line.start)
                        .extend_to(line.end);
                    grown.track = None;
                    grown
                } else {
                    section
                });
            }
            if response.drag_started() {
                state.dragging = Some(line.start);
                state.target = None;
                // A row of a selection of several sections drags them all; any other row
                // drags its own section, and the selection goes.
                let several = selection.filter(|selection| {
                    line.chosen
                        && selection.track.is_none()
                        && (selection.start() != line.start || selection.end() != line.end)
                });
                state.run = several.map(|selection| (selection.start(), selection.end()));
                if state.run.is_none() {
                    actions.clear = true;
                }
            }
            if state.dragging.is_some_and(|from| from != line.start)
                && !in_run(state.run, line.start)
                && pointer
                    .is_some_and(|pointer| rect.contains(pointer) && visible.contains(pointer))
            {
                hovered = Some(line.start);
            }
            if response.drag_stopped() {
                dropped = true;
            }
        }
    });
    if state.dragging.is_some() {
        state.target = hovered;
    }
    if dropped {
        if let Some(from) = state.dragging
            && let Some(to) = state.target
            && from != to
        {
            match state.run {
                Some((first, last)) => actions.swap_run = Some((first, last, to)),
                None => actions.swap = Some((from, to)),
            }
        }
        state.dragging = None;
        state.target = None;
        state.run = None;
    } else if state.dragging.is_some() && !ui.input(|input| input.pointer.any_down()) {
        // The drag ended without its row seeing it (the panel changed tab): forget it.
        state.dragging = None;
        state.target = None;
        state.run = None;
    }
}

/// The sections in `grid`, in order: each lasts from its bar to the bar before the next
/// section, or the song's last bar (as the grid's ruler shows them).
fn section_rows<'a>(grid: &'a GridData, measure_count: usize) -> Vec<SectionRow<'a>> {
    let starts: Vec<usize> = (0..measure_count)
        .filter(|measure| grid.sections.get(*measure).is_some_and(Option::is_some))
        .collect();
    starts
        .iter()
        .enumerate()
        .filter_map(|(index, &start)| {
            let Some(Some(section)) = grid.sections.get(start) else {
                return None;
            };
            let next = starts
                .get(index.saturating_add(1))
                .copied()
                .unwrap_or(measure_count);
            Some(SectionRow {
                start,
                end: next.saturating_sub(1).max(start),
                section,
            })
        })
        .collect()
}
