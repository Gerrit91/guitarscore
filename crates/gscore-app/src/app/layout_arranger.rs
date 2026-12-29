//! The layout arranger's table: how many bars the lines of the song and of each of its
//! sections hold, whether they are equally wide, where a section starts and what becomes of
//! the bars left over at its end. All tracks together have the song's rules, and a score view
//! takes them over where it has none of its own; a track alone stands by itself. Only sections
//! that differ have a row, and below a row its crowded bars can be listed. Every choice is one
//! undoable edit and shows in the score at once. Lines that got a number of bars by hand (in
//! the design mode, or taken over from the file) are listed below their section. The views and
//! layouts window shows it.

use egui::{Rect, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_layout::{ArrangedLine, CrowdedBars};
use gscore_model::{LastLine, LineBars, LineRules, LineScope, MeasureIndex, SectionStart, Song};

use super::icons::{self, Icon};
use super::style;
use super::table::{self, cell_button, cell_list, paint_text};

/// The least width of the names, and the widths of the other columns: the four rules, what is
/// said about the row, and the trash can.
const NAME_WIDTH: f32 = 130.0;
const COLUMNS: [f32; 6] = [92.0, 84.0, 98.0, 126.0, 132.0, 34.0];
/// The room of a trash can, as the last column.
const HAND_TRASH: f32 = 34.0;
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

/// The crowded bars for which `among` holds.
fn crowded_in(crowded: &[CrowdedBars], among: impl Fn(usize) -> bool) -> Vec<&CrowdedBars> {
    let all = crowded.iter();
    let mut own: Vec<_> = all.filter(|own| own.measures.clone().any(&among)).collect();
    own.sort_by_key(|own| (own.measures.start, std::cmp::Reverse(own.measures.end)));
    own
}

/// "Bars 5 to 8".
fn range_text(bars: &std::ops::Range<usize>) -> String {
    let from = bars.start.saturating_add(1);
    let to = bars.end;
    if from >= to {
        format!("Bar {from}")
    } else {
        format!("Bars {from} to {to}")
    }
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
    /// The lines of the score as it is shown, if they are this view's.
    pub(super) lines: &'a [ArrangedLine],
}

/// What the table shows beyond the song's rules, until another view is chosen.
#[derive(Debug, Default)]
pub(super) struct Opened {
    /// The sections that got a row and may have no rules yet.
    added: Vec<MeasureIndex>,
    /// The rows whose crowded bars are listed: a section's first bar, `None` the whole song.
    crowded: Vec<Option<MeasureIndex>>,
    /// The rows whose lines changed by hand are listed, by the bar these are counted from.
    by_hand: Vec<MeasureIndex>,
    /// The section just added: its row comes into sight.
    new_row: Option<MeasureIndex>,
    /// A list of crowded bars was just opened: it comes into sight.
    new_list: bool,
}

/// What was done in the table.
#[derive(Debug, Default)]
pub(super) struct Answer {
    pub(super) command: Option<Command>,
    /// The bar whose section was clicked.
    pub(super) go_to: Option<MeasureIndex>,
    /// The section, with the bar after its last one, that shall get as many bars per line as
    /// fit.
    pub(super) fit: Option<(MeasureIndex, usize)>,
}

impl LineTable<'_> {
    /// Shows it, as many as `visible` rows at once.
    pub(super) fn show(&self, ui: &mut egui::Ui, visible: usize, opened: &mut Opened) -> Answer {
        let sections = rows(self.song, self.scope);
        let is_view = self.scope.inherits();
        let none = LineRules::default();
        let places: Vec<Place> = sections
            .iter()
            .map(|row| (row.at, row.end, row.name.clone()))
            .collect();
        let (listed, others): (Vec<Row>, Vec<Row>) = sections.into_iter().partition(|row| {
            row.rules != none
                || (is_view && row.songs != none)
                || opened.added.contains(&row.at)
                || !self.song.hand_lines(self.scope, row.at).is_empty()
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
        let mut chosen = None;
        let foot = |ui: &mut egui::Ui| {
            if !others.is_empty() {
                chosen = add_row(ui, &others);
            }
        };
        let add_rows = |ui: &mut egui::Ui| {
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
            let crowded = crowded_in(self.crowded, unlisted);
            crowded_cell(
                ui,
                said,
                (None, "Whole song"),
                &crowded,
                opened,
                &mut answer,
            );
            if is_view && whole != none {
                let tip = "Take the layout of the whole song from All tracks again";
                if trash_can(ui, trash, "Remove the whole song's layout", tip) {
                    answer.command = Some(self.set_whole(none));
                }
            }
            table::line_under(ui, rect);
            crowded_rows(ui, None, &crowded, &places, opened, &mut answer);
            // The bars before the first section have no row of their own.
            let start = MeasureIndex::new(0);
            if places.first().is_none_or(|first| first.0 != start) {
                self.hand_rows(ui, start, "the whole song", opened, &mut answer);
            }
            for row in &listed {
                // As the lines are worked out: the first that says something counts.
                let view = [(ALL, row.songs), (WHOLE, whole), (ALL, songs)];
                let song = [(WHOLE, whole)];
                let follows = if is_view { &view[..] } else { &song[..] };
                self.section_row(ui, row, (follows, &places), opened, &mut answer);
            }
        };
        // Without the row that adds a section there is room for another.
        let visible = visible.saturating_add(usize::from(others.is_empty()));
        table::surface_with_foot(ui, "layout_table", visible, add_rows, foot);
        if let Some(at) = chosen {
            opened.added.push(at);
            opened.new_row = Some(at);
            answer.go_to = Some(at);
        }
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
        (follows, places): (&[Follows], &[Place]),
        opened: &mut Opened,
        answer: &mut Answer,
    ) {
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        if opened.new_row == Some(row.at) {
            opened.new_row = None;
            ui.scroll_to_rect(rect, None);
        }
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
        let crowded = crowded_in(self.crowded, |bar| bars.contains(&bar));
        let (said, all) = said.split_left_right_at_x(said.left() + 92.0);
        crowded_cell(ui, said, (Some(row.at), &name), &crowded, opened, answer);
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
        if own || opened.added.contains(&row.at) {
            let tip = if self.scope.inherits() {
                "The section follows All tracks again"
            } else {
                "The section follows the whole song again"
            };
            if trash_can(ui, trash, &format!("Remove the layout of {name}"), tip) {
                opened.added.retain(|at| *at != row.at);
                if own {
                    answer.command = Some(self.set_section(row.at, LineRules::default()));
                }
            }
        }
        table::line_under(ui, rect);
        crowded_rows(ui, Some(row.at), &crowded, places, opened, answer);
        self.hand_rows(ui, row.at, &name, opened, answer);
    }

    /// The lines counted from the bar `at` that have a number of bars of their own: how many
    /// there are, and each of them once that is opened.
    fn hand_rows(
        &self,
        ui: &mut egui::Ui,
        at: MeasureIndex,
        name: &str,
        opened: &mut Opened,
        answer: &mut Answer,
    ) {
        let lines = self.song.hand_lines(self.scope, at);
        if lines.is_empty() {
            return;
        }
        let bar = at.get();
        let back = |line: usize| Command::SetLineBars {
            scope: self.scope,
            measure: at,
            line,
            bars: None,
        };
        let open = opened.by_hand.contains(&at);
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        let (cell, [trash]) = table::cut(rect, NAME_WIDTH, [HAND_TRASH]);
        let count = lines.len();
        let text = if count == 1 {
            "1 line changed by hand".to_owned()
        } else {
            format!("{count} lines changed by hand")
        };
        let cell = cell.with_min_x(cell.left() + 6.0);
        let label = format!("Lines of {name} changed by hand");
        let click = cell_button(ui, cell, ("layout_hand", bar), "", tokens.text, &label);
        disclosure(ui, cell, open, super::design::CHANGED);
        let text_cell = cell.with_min_x(cell.left() + 13.0);
        paint_text(ui, text_cell, &text, 12.0, tokens.text);
        let tip = if open {
            "Hide these lines"
        } else {
            "These lines have a number of bars of their own, whatever the layout says. Click to \
             list them"
        };
        if click.on_hover_text(tip).clicked() {
            if open {
                opened.by_hand.retain(|own| *own != at);
            } else {
                opened.by_hand.push(at);
            }
        }
        let tip = "All these lines follow the layout again";
        if trash_can(ui, trash, &format!("Reset the lines of {name}"), tip) {
            let commands = lines.iter().map(|own| back(own.0)).collect();
            answer.command = Some(Command::Batch { commands });
        }
        table::line_under(ui, rect);
        if !open {
            return;
        }
        for &(line, bars) in &lines {
            let number = line.saturating_add(1);
            let rect = table::cells_row(ui);
            let (cell, [said, place, trash]) =
                table::cut(rect, NAME_WIDTH, [90.0, 300.0, HAND_TRASH]);
            let mut shown = self.lines.iter();
            let shown = shown.find(|own| own.section == at && own.line == line);
            let show = rect.with_max_x(trash.left());
            let label = format!("Show line {number} of {name}");
            let id = ("layout_hand_line", bar, line);
            let click = cell_button(ui, show, id, "", tokens.text, &label);
            let ink = if click.hovered() && shown.is_some() {
                tokens.accent
            } else {
                tokens.text
            };
            let cell = cell.with_min_x(cell.left() + 19.0);
            paint_text(ui, cell, &format!("Line {number}"), 12.0, ink);
            let bars = if bars == 1 {
                "1 bar".to_owned()
            } else {
                format!("{bars} bars")
            };
            paint_text(ui, said, &bars, 12.0, tokens.text);
            let (text, tip) = match shown {
                Some(own) => (range_text(&own.measures), "Show it in the score"),
                None if self.lines.is_empty() => (String::new(), ""),
                None => (
                    "Not used now".to_owned(),
                    "The section has fewer lines than this now",
                ),
            };
            paint_text(ui, place, &text, 11.5, tokens.text_weak);
            let click = if tip.is_empty() {
                click
            } else {
                click.on_hover_text(tip)
            };
            if click.clicked() {
                answer.go_to = shown.map(|own| MeasureIndex::new(own.measures.start));
            }
            let tip = "This line follows the layout again";
            if trash_can(ui, trash, &format!("Reset line {number} of {name}"), tip) {
                answer.command = Some(back(line));
            }
            table::line_under(ui, rect);
        }
    }

    fn set_whole(&self, rules: LineRules) -> Command {
        let left = rules != LineRules::default() || self.any_section(None);
        Command::SetLineRules {
            scope: self.scope,
            rules: (!self.scope.inherits() || left).then_some(rules),
        }
    }

    /// A score view without anything of its own any more follows all tracks again.
    fn set_section(&self, measure: MeasureIndex, rules: LineRules) -> Command {
        let none = LineRules::default();
        let whole = self.song.line_rules(self.scope).unwrap_or_default();
        let left = rules != none || whole != none || self.any_section(Some(measure));
        if self.scope.inherits() && !left {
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
}

/// The arrow at the left of a cell that opens a list.
fn disclosure(ui: &egui::Ui, cell: Rect, open: bool, color: egui::Color32) {
    let arrow = Rect::from_center_size(
        egui::pos2(cell.left() + 4.0, cell.center().y),
        egui::Vec2::splat(7.0),
    );
    let points = if open {
        vec![arrow.left_top(), arrow.right_top(), arrow.center_bottom()]
    } else {
        vec![arrow.left_top(), arrow.right_center(), arrow.left_bottom()]
    };
    let arrow = egui::Shape::convex_polygon(points, color, egui::Stroke::NONE);
    ui.painter().add(arrow);
}

/// Says that a row has crowded bars. A click lists them below it and shows the first.
fn crowded_cell(
    ui: &egui::Ui,
    cell: Rect,
    (at, name): (Option<MeasureIndex>, &str),
    crowded: &[&CrowdedBars],
    opened: &mut Opened,
    answer: &mut Answer,
) {
    let Some(first) = crowded.first() else {
        return;
    };
    let open = opened.crowded.contains(&at);
    let color = style::tokens(ui).solo;
    disclosure(ui, cell, open, color);
    let text = format!("Crowded ({})", crowded.len());
    let id = ("layout_crowded", at.map(MeasureIndex::get));
    let click = cell_button(ui, cell, id, "", color, &format!("Crowded bars of {name}"));
    let text_cell = cell.with_min_x(cell.left() + 13.0);
    paint_text(ui, text_cell, &text, 12.0, color);
    let tip = if open {
        "Hide the crowded bars"
    } else {
        "The notes are closer together than they should be. Click to list these bars and to go to \
         the first"
    };
    if click.on_hover_text(tip).clicked() {
        if open {
            opened.crowded.retain(|own| *own != at);
        } else {
            opened.crowded.push(at);
            opened.new_list = true;
            answer.go_to = Some(MeasureIndex::new(first.measures.start));
        }
    }
}

/// A section: its first bar, the bar after its last one, and its name.
type Place = (MeasureIndex, usize, String);

/// The columns of a crowded place: its section, what is wrong, and the button.
const CROWDED_COLUMNS: [f32; 3] = [150.0, 300.0, 90.0];

/// The crowded bars of the row `at`, if they are listed: a click on one shows it, and its
/// section can get a rule that makes it fit.
fn crowded_rows(
    ui: &mut egui::Ui,
    at: Option<MeasureIndex>,
    crowded: &[&CrowdedBars],
    places: &[Place],
    opened: &mut Opened,
    answer: &mut Answer,
) {
    if !opened.crowded.contains(&at) {
        return;
    }
    let new = std::mem::take(&mut opened.new_list);
    for (index, own) in crowded.iter().enumerate() {
        let place = range_text(&own.measures);
        let why = if own.fewer {
            "Fewer bars than chosen: more do not fit on the line"
        } else {
            "The notes are close together"
        };
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        if new && index < 2 {
            ui.scroll_to_rect(rect, None);
        }
        let (bars, [section, said, fit]) = table::cut(rect, NAME_WIDTH, CROWDED_COLUMNS);
        let start = own.measures.start;
        let show = rect.with_max_x(fit.left());
        let name = format!("Show crowded {}", place.to_lowercase());
        let id = (
            "layout_crowded_bars",
            at.map(MeasureIndex::get),
            &own.measures,
        );
        let click = cell_button(ui, show, id, "", tokens.text, &name);
        let ink = if click.hovered() {
            tokens.accent
        } else {
            tokens.text
        };
        let bars = bars.with_min_x(bars.left() + 18.0);
        paint_text(ui, bars, &place, 12.0, ink);
        paint_text(ui, said, why, 11.5, tokens.text_weak);
        if click.on_hover_text("Show it in the score").clicked() {
            answer.go_to = Some(MeasureIndex::new(start));
        }
        // Bars before the first section have no rule of their own to set.
        let held = places.iter().rev().find(|(first, ..)| first.get() <= start);
        if let Some((first, end, title)) = held {
            paint_text(ui, section, title, 12.0, tokens.text_weak);
            let bar = first.get().saturating_add(1);
            let name = format!("Make {title} (bar {bar}) fit, for {}", place.to_lowercase());
            let id = ("layout_fit", at.map(MeasureIndex::get), &own.measures);
            let click = cell_button(ui, fit, id, "Make it fit", tokens.accent, &name);
            let tip = format!(
                "Gives “{title}” a layout with as many bars per line as fit without crowding"
            );
            if click.on_hover_text(tip).clicked() {
                answer.fit = Some((*first, *end));
            }
        }
        table::line_under(ui, rect);
    }
}

/// The row that gives another section a layout of its own: the one chosen.
fn add_row(ui: &mut egui::Ui, others: &[Row]) -> Option<MeasureIndex> {
    let mut chosen = None;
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
                        chosen = Some(row.at);
                        ui.close();
                    }
                }
            });
    });
    let _ = click.on_hover_text("Choose a section that gets a layout of its own");
    chosen
}

fn trash_can(ui: &mut egui::Ui, cell: Rect, name: &str, tip: &str) -> bool {
    let place = Rect::from_center_size(cell.center(), icons::BUTTON);
    ui.put(place, |ui: &mut egui::Ui| {
        icons::toolbar_button(ui, Icon::Delete, name, tip)
    })
    .clicked()
}
