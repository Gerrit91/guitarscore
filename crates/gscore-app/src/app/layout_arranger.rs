//! Tools › Layout arranger…: how many bars the lines of the song and of each of its sections
//! hold, whether they are equally wide, and where a section starts. Every choice is one
//! undoable edit and shows in the score at once.

use egui::{Margin, RichText, vec2};
use gscore_edit::Command;
use gscore_layout::CrowdedBars;
use gscore_model::{LineBars, LineRules, MeasureIndex, SectionStart, Song};

use super::GuitarScoreApp;
use super::style;
use crate::state::ScoreView;

const WIDTH: f32 = 620.0;
const NAME_WIDTH: f32 = 170.0;
const CHOICE_WIDTH: f32 = 104.0;
/// The numbers of bars offered.
const MOST_OFFERED: u8 = 16;

/// The open window.
#[derive(Debug, Default)]
pub(super) struct LayoutArranger {
    /// Where the window is; `None` until its first frame.
    pos: Option<egui::Pos2>,
    error: Option<String>,
}

/// A section's row.
struct Row {
    at: MeasureIndex,
    name: String,
    rules: LineRules,
    /// The other sections of the same name that have other rules.
    others: Vec<MeasureIndex>,
    /// Its bars that are too close together: what the row says about them.
    crowded: Option<String>,
}

fn rows(song: &Song, crowded: &[CrowdedBars]) -> Vec<Row> {
    let mut found: Vec<Row> = Vec::new();
    for index in 0..song.measure_count() {
        let at = MeasureIndex::new(index);
        if let (Some(section), Some(rules)) = (song.section(at), song.section_line_rules(at)) {
            found.push(Row {
                at,
                name: section.title,
                rules,
                others: Vec::new(),
                crowded: None,
            });
        }
    }
    let all: Vec<_> = found
        .iter()
        .map(|row| (row.at, row.name.clone(), row.rules))
        .collect();
    let ends = all.iter().skip(1).map(|own| own.0.get());
    let ends: Vec<usize> = ends.chain([song.measure_count()]).collect();
    for (row, end) in found.iter_mut().zip(ends) {
        let alike = all.iter().filter(|own| own.1 == row.name);
        let differ = alike.filter(|own| own.2 != row.rules);
        row.others = differ.map(|own| own.0).collect();
        row.crowded = crowded_text(crowded, row.at.get()..end);
    }
    found
}

/// What is said about the crowded bars among `bars`, if any are.
fn crowded_text(crowded: &[CrowdedBars], bars: std::ops::Range<usize>) -> Option<String> {
    let own: Vec<&CrowdedBars> = crowded
        .iter()
        .filter(|own| own.measures.start < bars.end && bars.start < own.measures.end)
        .collect();
    let first = own.first()?;
    let (from, to) = (
        first.measures.start.saturating_add(1),
        first.measures.end.max(1),
    );
    let place = if from >= to {
        format!("bar {from}")
    } else {
        format!("bars {from} to {to}")
    };
    Some(if own.iter().any(|own| own.fewer) {
        format!("So many bars do not fit on a line: some lines hold fewer, first at {place}")
    } else {
        format!("The notes are closer together than they should be, first in {place}")
    })
}

fn bars_text(bars: LineBars) -> String {
    match bars {
        LineBars::Auto => "Auto".to_owned(),
        LineBars::Number(bars) => bars.to_string(),
    }
}

fn grid_text(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

fn start_text(start: SectionStart) -> &'static str {
    match start {
        SectionStart::FlowsOn => "Flows on",
        SectionStart::Line => "New line",
        SectionStart::Page => "New page",
    }
}

/// A list to choose a rule from. `own` is the row's, `usual` what holds without one, written
/// weakly; `follow` names that choice. Returns whether it was changed.
fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    name: &str,
    own: &mut Option<T>,
    usual: T,
    follow: Option<&str>,
    offered: &[T],
    text: impl Fn(T) -> String,
) -> bool {
    let before = *own;
    let weak = style::tokens(ui).text_weak;
    let shown = RichText::new(text(own.unwrap_or(usual)));
    let shown = if own.is_none() && follow.is_some() {
        shown.color(weak)
    } else {
        shown
    };
    let list = egui::ComboBox::from_id_salt(name)
        .width(CHOICE_WIDTH)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if let Some(follow) = follow {
                ui.selectable_value(own, None, follow);
            }
            for &value in offered {
                let chosen = own.or(follow.is_none().then_some(usual)) == Some(value);
                if ui.selectable_label(chosen, text(value)).clicked() {
                    *own = Some(value);
                }
            }
        });
    ui.ctx().accesskit_node_builder(list.response.id, |node| {
        node.set_label(name);
    });
    *own != before
}

/// The three lists of a row. `song` holds the song's rules for a section's row.
fn choices(ui: &mut egui::Ui, name: &str, rules: &mut LineRules, song: Option<LineRules>) -> bool {
    let follow = song.map(|_| "As the song");
    let song = song.unwrap_or_default();
    let numbers = (1..=MOST_OFFERED).map(LineBars::Number);
    let numbers: Vec<LineBars> = [LineBars::Auto].into_iter().chain(numbers).collect();
    let mut changed = choice(
        ui,
        &format!("{name}: bars per line"),
        &mut rules.bars,
        song.bars.unwrap_or(LineBars::Auto),
        follow,
        &numbers,
        bars_text,
    );
    let grid = song.even_grid.unwrap_or(false);
    changed |= choice(
        ui,
        &format!("{name}: even grid"),
        &mut rules.even_grid,
        grid,
        follow,
        &[false, true],
        |on| grid_text(on).to_owned(),
    );
    let usual = if rules.even_grid.unwrap_or(grid) {
        SectionStart::FlowsOn
    } else {
        SectionStart::Line
    };
    changed |= choice(
        ui,
        &format!("{name}: starts"),
        &mut rules.start,
        song.start.unwrap_or(usual),
        follow,
        &[
            SectionStart::FlowsOn,
            SectionStart::Line,
            SectionStart::Page,
        ],
        |start| start_text(start).to_owned(),
    );
    changed
}

impl GuitarScoreApp {
    /// Opens the layout arranger (or brings it up again).
    pub(super) fn open_layout_arranger(&mut self) {
        let _ = self
            .layout_arranger
            .get_or_insert_with(LayoutArranger::default);
    }

    /// The layout arranger, while it is open.
    pub(super) fn show_layout_arranger(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.layout_arranger.take() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let arranged = song.line_rules();
        let on_pages = self.view.score_view.on_pages();
        let rows = rows(song, if on_pages { &tab.crowded } else { &[] });
        // Without sections the song's own row says it, as for bars before the first one.
        let first = rows
            .first()
            .map_or(song.measure_count(), |row| row.at.get());
        let song_crowded = on_pages
            .then(|| crowded_text(&tab.crowded, 0..first))
            .flatten();
        let mut command = None;
        let mut close = false;
        let mut show_pages = false;
        let title = "Layout arranger";
        // At the bottom, so that the lines it changes stay in sight.
        let height = (150.0 + 34.0 * rows.len() as f32).min(620.0);
        let screen = ctx.content_rect();
        let pos = *window.pos.get_or_insert_with(|| {
            let centered = style::centered_window_pos(ctx, vec2(WIDTH + 32.0, height));
            let low = screen.bottom() - height - 60.0;
            egui::pos2(centered.x, low.max(centered.y))
        });
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    close = true;
                }
                close |= style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    let mut on = arranged.is_some();
                    let switch = ui
                        .checkbox(&mut on, "Arrange the lines by these rules")
                        .on_hover_text(
                            "The lines are worked out from the rules below after every edit. \
                             Off, the line breaks of the file count again.",
                        );
                    if switch.changed() {
                        command = Some(Command::SetLineRules {
                            rules: on.then(LineRules::default),
                        });
                    }
                    ui.add_space(8.0);
                    let weak = style::tokens(ui).text_weak;
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 260.0).clamp(120.0, 420.0))
                        .show(ui, |ui| {
                            egui::Grid::new("layout arranger")
                                .num_columns(5)
                                .spacing(vec2(12.0, 8.0))
                                .show(ui, |ui| {
                                    for head in ["", "Bars per line", "Even grid", "Starts", ""] {
                                        ui.label(RichText::new(head).color(weak).size(12.0));
                                    }
                                    ui.end_row();
                                    name_cell(ui, "Whole song", None);
                                    let mut rules = arranged.unwrap_or_default();
                                    if choices(ui, "Whole song", &mut rules, None) {
                                        command =
                                            Some(Command::SetLineRules { rules: Some(rules) });
                                    }
                                    crowded_cell(ui, song_crowded.as_deref());
                                    ui.end_row();
                                    for row in &rows {
                                        let found = section_row(ui, row, arranged);
                                        command = found.or(command.take());
                                    }
                                });
                        });
                    ui.add_space(6.0);
                    let hint = |ui: &mut egui::Ui, text: &str| {
                        ui.label(RichText::new(text).color(weak).size(12.0));
                    };
                    if rows.is_empty() {
                        hint(
                            ui,
                            "With sections in the song, each can have rules of its own.",
                        );
                    }
                    if !on_pages {
                        ui.horizontal(|ui| {
                            hint(
                                ui,
                                "The score is shown for the screen, which has no lines to arrange.",
                            );
                            show_pages = ui.button("Show pages").clicked();
                        });
                    }
                    if let Some(error) = &window.error {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                });
            });
        if show_pages {
            self.view.score_view = ScoreView::PageVertical;
        }
        if let Some(command) = command {
            window.error = self.run_command_from_window(command).err();
            // The score behind has the new lines, and what is crowded, in the next frame.
            ctx.request_repaint();
        }
        if !close {
            self.layout_arranger = Some(window);
        }
    }
}

fn section_row(ui: &mut egui::Ui, row: &Row, song: Option<LineRules>) -> Option<Command> {
    let bar = row.at.get().saturating_add(1);
    name_cell(ui, &row.name, Some(bar));
    let mut rules = row.rules;
    let mut command = None;
    // Names may come twice: the bar tells the lists apart.
    let name = format!("{} (bar {bar})", row.name);
    if choices(ui, &name, &mut rules, Some(song.unwrap_or_default())) {
        command = Some(Command::SetSectionLineRules {
            measure: row.at,
            rules,
        });
    }
    ui.horizontal(|ui| {
        crowded_cell(ui, row.crowded.as_deref());
        if !row.others.is_empty()
            && ui
                .small_button("Use for all")
                .on_hover_text(format!(
                    "Gives every section named “{}” these rules",
                    row.name
                ))
                .clicked()
        {
            let commands = row
                .others
                .iter()
                .map(|&measure| Command::SetSectionLineRules {
                    measure,
                    rules: row.rules,
                });
            command = Some(Command::Batch {
                commands: commands.collect(),
            });
        }
    });
    ui.end_row();
    command
}

fn name_cell(ui: &mut egui::Ui, name: &str, bar: Option<usize>) {
    ui.horizontal(|ui| {
        ui.set_width(NAME_WIDTH);
        if let Some(bar) = bar {
            let weak = style::tokens(ui).text_weak;
            ui.label(RichText::new(name));
            ui.label(RichText::new(format!("bar {bar}")).color(weak).size(12.0));
        } else {
            ui.label(RichText::new(name).strong());
        }
    });
}

fn crowded_cell(ui: &mut egui::Ui, crowded: Option<&str>) {
    if let Some(text) = crowded {
        let warning = RichText::new("Crowded")
            .color(style::tokens(ui).solo)
            .strong();
        ui.label(warning).on_hover_text(text);
    } else {
        ui.label("");
    }
}
