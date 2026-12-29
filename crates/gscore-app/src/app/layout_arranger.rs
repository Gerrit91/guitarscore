//! The layout arranger's table: how many bars the lines of the song and of each of its
//! sections hold, whether they are equally wide, where a section starts and what becomes of
//! the bars left over at its end. All tracks together have the song's rules, and every other
//! view takes them over where it has none of its own. Only sections that differ have a row. Every choice is
//! one undoable edit and shows in the score at once. The score views window shows it.

use egui::{Rect, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_layout::CrowdedBars;
use gscore_model::{LastLine, LineBars, LineRules, LineScope, MeasureIndex, SectionStart, Song};

use super::icons::{self, Icon};
use super::style;
use super::table::{self, cell_button, cell_list, paint_text};

/// The least width of the names, and the widths of the other columns: the four rules, what is
/// said about the row, and the trash can.
const NAME_WIDTH: f32 = 130.0;
const COLUMNS: [f32; 6] = [92.0, 84.0, 98.0, 126.0, 132.0, 26.0];
/// The numbers of bars offered.
const MOST_OFFERED: u8 = 16;

/// A section's row.
struct Row {
    at: MeasureIndex,
    name: String,
    /// The bar after its last one.
    end: usize,
    rules: LineRules,
    /// What all tracks have for it.
    songs: LineRules,
    /// The other sections of the same name that have other rules.
    others: Vec<MeasureIndex>,
}

/// All sections of the song.
fn rows(song: &Song, scope: LineScope) -> Vec<Row> {
    let mut found: Vec<Row> = Vec::new();
    for index in 0..song.measure_count() {
        let at = MeasureIndex::new(index);
        let Some(section) = song.section(at) else {
            continue;
        };
        if let Some(before) = found.last_mut() {
            before.end = index;
        }
        found.push(Row {
            at,
            name: section.title,
            end: song.measure_count(),
            rules: song.section_line_rules(scope, at).unwrap_or_default(),
            songs: song
                .section_line_rules(LineScope::Song, at)
                .unwrap_or_default(),
            others: Vec::new(),
        });
    }
    let all: Vec<_> = found
        .iter()
        .map(|row| (row.at, row.name.clone(), row.rules))
        .collect();
    for row in &mut found {
        let alike = all.iter().filter(|own| own.1 == row.name);
        let differ = alike.filter(|own| own.2 != row.rules);
        row.others = differ.map(|own| own.0).collect();
    }
    found
}

/// What is said about the crowded bars for which `among` holds, if any are.
fn crowded_text(crowded: &[CrowdedBars], among: impl Fn(usize) -> bool) -> Option<String> {
    let own: Vec<&CrowdedBars> = crowded
        .iter()
        .filter(|own| own.measures.clone().any(&among))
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

fn last_text(last: LastLine) -> &'static str {
    match last {
        LastLine::Auto => "Auto",
        LastLine::Stretch => "Stretch",
        LastLine::Join => "Join line before",
        LastLine::Short => "Leave short",
    }
}

/// Rules that hold where a row has none, and whose they are.
type Follows = (&'static str, LineRules);

const ALL: &str = "From All tracks";
const WHOLE: &str = "As the whole song";

/// A cell to choose a rule in. `own` is the row's, `usual` what holds without one, written
/// weakly; `follow` names that choice. Returns whether it was changed.
fn choice<T: Copy + PartialEq>(
    ui: &egui::Ui,
    cell: Rect,
    name: &str,
    own: &mut Option<T>,
    (follow, usual): (Option<&str>, T),
    offered: &[T],
    text: impl Fn(T) -> String,
) -> bool {
    let before = *own;
    let tokens = style::tokens(ui);
    let color = if own.is_none() && follow.is_some() {
        tokens.text_weak
    } else {
        tokens.text
    };
    let shown = text(own.unwrap_or(usual));
    cell_list(ui, cell, &shown, color, name, |ui| {
        if let Some(follow) = follow {
            let follow = format!("{follow} ({})", text(usual));
            if ui.selectable_label(own.is_none(), follow).clicked() {
                *own = None;
            }
        }
        for &value in offered {
            let chosen = own.or(follow.is_none().then_some(usual)) == Some(value);
            if ui.selectable_label(chosen, text(value)).clicked() {
                *own = Some(value);
            }
        }
    });
    *own != before
}

/// The rule cells of a row. `follows`: whose rules hold where the row says nothing, the first
/// that says something; empty for the song's own row.
fn choices(
    ui: &egui::Ui,
    [bars, grid, start, last]: [Rect; 4],
    name: &str,
    rules: &mut LineRules,
    follows: &[Follows],
) -> bool {
    fn followed<T>(
        follows: &[Follows],
        rule: impl Fn(&LineRules) -> Option<T>,
        otherwise: T,
    ) -> (Option<&'static str>, T) {
        let mut said = follows
            .iter()
            .filter_map(|(name, rules)| Some((*name, rule(rules)?)));
        match said.next() {
            Some((name, value)) => (Some(name), value),
            None => (follows.last().map(|own| own.0), otherwise),
        }
    }
    let numbers = (1..=MOST_OFFERED).map(LineBars::Number);
    let numbers: Vec<LineBars> = [LineBars::Auto].into_iter().chain(numbers).collect();
    let mut changed = choice(
        ui,
        bars,
        &format!("{name}: bars per line"),
        &mut rules.bars,
        followed(follows, |rules| rules.bars, LineBars::Auto),
        &numbers,
        bars_text,
    );
    let usual_grid = followed(follows, |rules| rules.even_grid, false);
    changed |= choice(
        ui,
        grid,
        &format!("{name}: even grid"),
        &mut rules.even_grid,
        usual_grid,
        &[false, true],
        |on| grid_text(on).to_owned(),
    );
    let usual_start = if rules.even_grid.unwrap_or(usual_grid.1) {
        SectionStart::FlowsOn
    } else {
        SectionStart::Line
    };
    changed |= choice(
        ui,
        start,
        &format!("{name}: section start"),
        &mut rules.start,
        followed(follows, |rules| rules.start, usual_start),
        &[
            SectionStart::FlowsOn,
            SectionStart::Line,
            SectionStart::Page,
        ],
        |start| start_text(start).to_owned(),
    );
    changed |= choice(
        ui,
        last,
        &format!("{name}: last line"),
        &mut rules.last,
        followed(follows, |rules| rules.last, LastLine::Auto),
        &[
            LastLine::Auto,
            LastLine::Stretch,
            LastLine::Join,
            LastLine::Short,
        ],
        |last| last_text(last).to_owned(),
    );
    changed
}

/// The table of a view's layout: a row for the whole song, one for each section that
/// differs, and one to add a section. It stands alone, so any window or panel can show it.
pub(super) struct LineTable<'a> {
    pub(super) song: &'a Song,
    /// Whose rules are set: the song's or a view's.
    pub(super) scope: LineScope,
    /// The bars too close together in the score as it is shown.
    pub(super) crowded: &'a [CrowdedBars],
}

/// What was done in the table.
#[derive(Debug, Default)]
pub(super) struct Answer {
    pub(super) command: Option<Command>,
    /// The bar whose section was clicked.
    pub(super) go_to: Option<MeasureIndex>,
}

impl LineTable<'_> {
    /// Shows it, as many as `visible` rows at once. `added`: the sections that got a row and
    /// may have no rules yet.
    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        visible: usize,
        added: &mut Vec<MeasureIndex>,
    ) -> Answer {
        let sections = rows(self.song, self.scope);
        let is_view = self.scope != LineScope::Song;
        let none = LineRules::default();
        let (listed, others): (Vec<Row>, Vec<Row>) = sections.into_iter().partition(|row| {
            row.rules != none || (is_view && row.songs != none) || added.contains(&row.at)
        });
        let whole = self.song.line_rules(self.scope).unwrap_or_default();
        let songs = self.song.line_rules(LineScope::Song).unwrap_or_default();
        let mut answer = Answer::default();
        let size = vec2(ui.available_width(), table::row_height(ui));
        let (header, _) = ui.allocate_exact_size(size, Sense::hover());
        let (name, [bars, grid, start, last, _, _]) =
            table::cut(header.shrink2(vec2(2.0, 0.0)), NAME_WIDTH, COLUMNS);
        let titles = [
            (name, "Section", "Click a section to show it in the score"),
            (bars, "Bars per line", "How many bars each line holds"),
            (grid, "Even grid", "All bars of a line are equally wide"),
            (
                start,
                "Section start",
                "Whether a section goes on in the line before it or starts a new one",
            ),
            (
                last,
                "Last line",
                "The bars left over at a section's end. Auto: up to half a line of them join the \
                 line before if they are not crowded there; others fill their own line",
            ),
        ];
        table::titles(ui, &titles.map(|(cell, title, _)| (cell, title)));
        for (cell, title, tip) in titles {
            let id = ui.scope_id().with(("layout_title", title));
            let _ = ui.interact(cell, id, Sense::hover()).on_hover_text(tip);
        }
        table::surface(ui, "layout_table", visible, |ui| {
            let rect = table::cells_row(ui);
            let (name, [cells @ .., said, trash]) = table::cut(rect, NAME_WIDTH, COLUMNS);
            paint_text(ui, name, "Whole song", 12.0, style::tokens(ui).text);
            let mut rules = whole;
            let from_all = [(ALL, songs)];
            let follows = if is_view { &from_all[..] } else { &[] };
            if choices(ui, cells, "Whole song", &mut rules, follows) {
                answer.command = Some(self.set_whole(rules));
            }
            let unlisted = |bar| {
                !listed
                    .iter()
                    .any(|row| (row.at.get()..row.end).contains(&bar))
            };
            self.say(ui, said, crowded_text(self.crowded, unlisted));
            if is_view && whole != none {
                let tip = "Take the layout of the whole song from All tracks again";
                if trash_can(ui, trash, "Remove the whole song's layout", tip) {
                    answer.command = Some(self.set_whole(none));
                }
            }
            table::line_under(ui, rect);
            for row in &listed {
                // As the lines are worked out: the first that says something counts.
                let view = [(ALL, row.songs), (WHOLE, whole), (ALL, songs)];
                let song = [(WHOLE, whole)];
                let follows = if is_view { &view[..] } else { &song[..] };
                self.section_row(ui, row, follows, added, &mut answer);
            }
            if !others.is_empty() {
                add_row(ui, &others, added, &mut answer);
            }
        });
        if listed.is_empty() && others.is_empty() {
            let hint = "With sections in the song, each can have a layout of its own.";
            ui.label(RichText::new(hint).weak().small());
        }
        answer
    }

    fn section_row(
        &self,
        ui: &mut egui::Ui,
        row: &Row,
        follows: &[Follows],
        added: &mut Vec<MeasureIndex>,
        answer: &mut Answer,
    ) {
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        let (name_cell, [cells @ .., said, trash]) = table::cut(rect, NAME_WIDTH, COLUMNS);
        let bar = row.at.get().saturating_add(1);
        // Names may come twice: the bar tells the rows apart.
        let name = format!("{} (bar {bar})", row.name);
        let id = ("layout_section", bar);
        let tip = "Show this section in the score";
        let (text_cell, bar_cell) = name_cell.split_left_right_at_x(name_cell.right() - 52.0);
        let click = cell_button(ui, name_cell, id, "", tokens.text, &name);
        let ink = if click.hovered() {
            tokens.accent
        } else {
            tokens.text
        };
        paint_text(ui, text_cell, &row.name, 12.0, ink);
        paint_text(ui, bar_cell, &format!("bar {bar}"), 11.5, tokens.text_weak);
        if click.on_hover_text(tip).clicked() {
            answer.go_to = Some(row.at);
        }
        let mut rules = row.rules;
        if choices(ui, cells, &name, &mut rules, follows) {
            answer.command = Some(self.set_section(row.at, rules));
        }
        let bars = row.at.get()..row.end;
        let crowded = crowded_text(self.crowded, |bar| bars.contains(&bar));
        let (said, all) = said.split_left_right_at_x(said.left() + 60.0);
        self.say(ui, said, crowded);
        if row.rules != LineRules::default() && !row.others.is_empty() {
            let name = format!("Use the layout of {name} for all");
            let id = ("layout_for_all", bar);
            let use_all = cell_button(ui, all, id, "Use for all", tokens.text_weak, &name);
            let tip = format!("Gives every section named “{}” this layout", row.name);
            if use_all.on_hover_text(tip).clicked() {
                let commands = row.others.iter().map(|&at| Command::SetSectionLineRules {
                    scope: self.scope,
                    measure: at,
                    rules: row.rules,
                });
                answer.command = Some(Command::Batch {
                    commands: commands.collect(),
                });
            }
        }
        let own = row.rules != LineRules::default();
        if own || added.contains(&row.at) {
            let tip = if self.scope == LineScope::Song {
                "The section follows the whole song again"
            } else {
                "The section follows All tracks again"
            };
            if trash_can(ui, trash, &format!("Remove the layout of {name}"), tip) {
                added.retain(|at| *at != row.at);
                if own {
                    answer.command = Some(self.set_section(row.at, LineRules::default()));
                }
            }
        }
        table::line_under(ui, rect);
    }

    fn set_whole(&self, rules: LineRules) -> Command {
        let left = rules != LineRules::default() || self.any_section(None);
        Command::SetLineRules {
            scope: self.scope,
            rules: (self.scope == LineScope::Song || left).then_some(rules),
        }
    }

    /// A view without anything of its own any more follows all tracks again.
    fn set_section(&self, measure: MeasureIndex, rules: LineRules) -> Command {
        let none = LineRules::default();
        let whole = self.song.line_rules(self.scope).unwrap_or_default();
        let left = rules != none || whole != none || self.any_section(Some(measure));
        if self.scope != LineScope::Song && !left {
            return Command::SetLineRules {
                scope: self.scope,
                rules: None,
            };
        }
        Command::SetSectionLineRules {
            scope: self.scope,
            measure,
            rules,
        }
    }

    /// Whether a section other than `but` has rules.
    fn any_section(&self, but: Option<MeasureIndex>) -> bool {
        let mut bars = (0..self.song.measure_count()).map(MeasureIndex::new);
        bars.any(|at| {
            let rules = self.song.section_line_rules(self.scope, at);
            Some(at) != but && rules.unwrap_or_default() != LineRules::default()
        })
    }

    fn say(&self, ui: &egui::Ui, cell: Rect, crowded: Option<String>) {
        let Some(text) = crowded else {
            return;
        };
        let click = ui.interact(
            cell,
            ui.scope_id().with(cell.min.to_string()),
            Sense::hover(),
        );
        click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Crowded"));
        paint_text(ui, cell, "Crowded", 12.0, style::tokens(ui).solo);
        let _ = click.on_hover_text(text);
    }
}

/// The row that gives another section a layout of its own.
fn add_row(ui: &mut egui::Ui, others: &[Row], added: &mut Vec<MeasureIndex>, answer: &mut Answer) {
    let rect = table::cells_row(ui);
    let cell = rect.shrink2(vec2(9.0, 0.0));
    let color = style::tokens(ui).accent;
    let name = "Add a section";
    let click = cell_button(ui, cell, name, "+ Add a section", color, name);
    egui::Popup::menu(&click).show(|ui| {
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for row in others {
                    let bar = row.at.get().saturating_add(1);
                    if ui.button(format!("{} (bar {bar})", row.name)).clicked() {
                        added.push(row.at);
                        answer.go_to = Some(row.at);
                        ui.close();
                    }
                }
            });
    });
    let _ = click.on_hover_text("Choose a section that gets a layout of its own");
}

fn trash_can(ui: &mut egui::Ui, cell: Rect, name: &str, tip: &str) -> bool {
    let place = Rect::from_center_size(cell.center(), icons::BUTTON);
    ui.put(place, |ui: &mut egui::Ui| {
        icons::button(ui, Icon::Delete, name, tip)
    })
    .clicked()
}
