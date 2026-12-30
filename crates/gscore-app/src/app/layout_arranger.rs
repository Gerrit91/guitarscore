//! The layout arranger's table: how many bars the lines of the song and of each of its
//! sections hold, whether they are equally wide, where a section starts and what becomes of
//! the bars left over at its end. All tracks together have the song's rules, and a score view
//! takes them over where it has none of its own; a track alone does so if told to. Only sections
//! that differ have a row; the crowded bars are listed in a table of their own. Every choice is one
//! undoable edit and shows in the score at once. Lines that got a number of bars by hand (in
//! the design mode, or taken over from the file) are listed below their section. The views and
//! layouts window shows it.

use egui::{Rect, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_layout::{ArrangedLine, CrowdedBars};
use gscore_model::{
    LastLine, LineBars, LineRules, LineScope, MeasureIndex, ScoreView, SectionStart, Song,
    SystemBreak, TrackIndex,
};

use super::icons::{self, Icon};
use super::style;
use super::table::{self, cell_button, cell_list, paint_text};

/// The least width of the names, and the widths of the other columns: the four rules, what is
/// said about the row, and the trash can.
const NAME_WIDTH: f32 = 130.0;
const COLUMNS: [f32; 6] = [88.0, 72.0, 98.0, 110.0, 76.0, 34.0];
/// The same in a side panel, where pictures stand for the words, and a sign for crowded bars for
/// "Use for all".
const NARROW_NAME: f32 = 60.0;
const NARROW_COLUMNS: [f32; 6] = [38.0, 24.0, 24.0, 24.0, 20.0, 24.0];
/// The room of a section's bar number after its name, and the least space between them.
const BAR_WIDTH: f32 = 50.0;
const BAR_GAP: f32 = 8.0;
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
    /// What the views have for it that this one is based on, the nearest first.
    bases: Vec<LineRules>,
    /// The other sections of the same name that have other rules.
    others: Vec<MeasureIndex>,
}

/// All sections of the song.
fn rows(song: &Song, scope: LineScope) -> Vec<Row> {
    let bases = song.line_bases(scope);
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
            bases: bases
                .iter()
                .map(|&base| song.section_line_rules(base, at).unwrap_or_default())
                .collect(),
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

/// The crowded bars in their order, a line before the bars of it.
fn in_order(crowded: &[CrowdedBars]) -> Vec<&CrowdedBars> {
    let mut own: Vec<_> = crowded.iter().collect();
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
type Follows<'a> = (&'a str, LineRules);

const WHOLE: &str = "As the whole song";

/// What a view that others are based on is called.
pub(super) fn base_name(views: &[ScoreView], scope: LineScope) -> String {
    match scope {
        LineScope::View(view) => views
            .get(view)
            .map_or_else(String::new, |view| view.name.clone()),
        LineScope::Song | LineScope::Track(_) => "All tracks".to_owned(),
    }
}

/// What a rule's picture shows.
#[derive(Debug, Clone, Copy)]
enum Glyph {
    Grid(bool),
    Start(SectionStart),
    Last(LastLine),
}

impl Glyph {
    /// Draws it into the middle of `cell`.
    fn paint(self, ui: &egui::Ui, cell: Rect, color: egui::Color32) {
        let area = Rect::from_center_size(cell.center(), vec2(15.0, 11.0));
        let stroke = egui::Stroke::new(1.3, color);
        let painter = ui.painter();
        let at = |x: f32, y: f32| area.lerp_inside(vec2(x, y));
        let line = |points: &[(f32, f32)]| {
            let points = points.iter().map(|&(x, y)| at(x, y)).collect();
            painter.add(egui::Shape::line(points, stroke));
        };
        match self {
            // Bars of one width, or of different ones.
            Glyph::Grid(even) => {
                line(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]);
                let inner = if even { [0.333, 0.667] } else { [0.5, 0.75] };
                for x in inner {
                    line(&[(x, 0.0), (x, 1.0)]);
                }
            }
            // On in the same line, down to a new one, or on a new page.
            Glyph::Start(SectionStart::FlowsOn) => {
                line(&[(0.0, 0.5), (1.0, 0.5)]);
                line(&[(0.7, 0.1), (1.0, 0.5), (0.7, 0.9)]);
            }
            Glyph::Start(SectionStart::Line) => {
                line(&[(1.0, 0.0), (1.0, 0.65), (0.0, 0.65)]);
                line(&[(0.3, 0.3), (0.0, 0.65), (0.3, 1.0)]);
            }
            Glyph::Start(SectionStart::Page) => {
                line(&[
                    (0.2, -0.1),
                    (0.6, -0.1),
                    (0.85, 0.25),
                    (0.85, 1.1),
                    (0.2, 1.1),
                    (0.2, -0.1),
                ]);
                line(&[(0.6, -0.1), (0.6, 0.25), (0.85, 0.25)]);
            }
            Glyph::Last(LastLine::Auto) => {
                let font = egui::FontId::proportional(10.0);
                let center = cell.center();
                painter.text(center, egui::Align2::CENTER_CENTER, "Auto", font, color);
            }
            // A full line, and what the last one looks like below it.
            Glyph::Last(LastLine::Stretch) => {
                line(&[(0.0, 0.2), (1.0, 0.2)]);
                line(&[(0.0, 0.8), (1.0, 0.8)]);
            }
            Glyph::Last(LastLine::Short) => {
                line(&[(0.0, 0.2), (1.0, 0.2)]);
                line(&[(0.0, 0.8), (0.45, 0.8)]);
            }
            Glyph::Last(LastLine::Join) => {
                line(&[(0.0, 0.1), (1.0, 0.1)]);
                line(&[(0.5, 1.1), (0.5, 0.4)]);
                line(&[(0.25, 0.7), (0.5, 0.4), (0.75, 0.7)]);
            }
        }
    }
}

/// A cell to choose a rule in. `own` is the row's, `usual` what holds without one, written
/// weakly; `follow` names that choice. A `glyph` stands for the text where there is no room for
/// it. Returns whether it was changed.
#[allow(clippy::too_many_arguments)]
fn choice<T: Copy + PartialEq>(
    ui: &egui::Ui,
    cell: Rect,
    name: &str,
    own: &mut Option<T>,
    (follow, usual): (Option<&str>, T),
    offered: &[T],
    text: impl Fn(T) -> String,
    glyph: Option<&dyn Fn(T) -> Glyph>,
) -> bool {
    let before = *own;
    let tokens = style::tokens(ui);
    let color = if own.is_none() && follow.is_some() {
        tokens.text_weak
    } else {
        tokens.text
    };
    let value = own.unwrap_or(usual);
    let shown = text(value);
    let mut entries = |ui: &mut egui::Ui| {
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
    };
    if let Some(glyph) = glyph {
        let click = cell_button(ui, cell, name, "", color, name);
        let ink = if click.hovered() {
            tokens.accent
        } else {
            color
        };
        glyph(value).paint(ui, cell, ink);
        egui::Popup::menu(&click).show(&mut entries);
        click.on_hover_text(format!("{name}: {shown}"));
    } else {
        cell_list(ui, cell, &shown, color, name, entries);
    }
    *own != before
}

/// The rule cells of a row. `follows`: whose rules hold where the row says nothing, the first
/// that says something; empty for the song's own row.
fn choices(
    ui: &egui::Ui,
    [bars, grid, start, last]: [Rect; 4],
    name: &str,
    rules: &mut LineRules,
    follows: &[Follows<'_>],
    narrow: bool,
) -> bool {
    fn followed<'a, T>(
        follows: &[Follows<'a>],
        rule: impl Fn(&LineRules) -> Option<T>,
        otherwise: T,
    ) -> (Option<&'a str>, T) {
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
        None,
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
        narrow.then_some(&Glyph::Grid),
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
        narrow.then_some(&Glyph::Start),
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
        narrow.then_some(&Glyph::Last),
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
    /// The bars a page break stands before in that score, with the tracks that have it.
    pub(super) pages: &'a [(MeasureIndex, Vec<TrackIndex>)],
    /// In a side panel: pictures instead of words.
    pub(super) narrow: bool,
}

/// What the table shows beyond the song's rules, until another view is chosen.
#[derive(Debug, Default)]
pub(super) struct Opened {
    /// The sections that got a row and may have no rules yet.
    added: Vec<MeasureIndex>,
    /// The rows whose lines changed by hand are listed, by the bar these are counted from.
    by_hand: Vec<MeasureIndex>,
    /// The section just added: its row comes into sight.
    new_row: Option<MeasureIndex>,
    /// A list of changes by hand was just opened: it comes into sight.
    new_by_hand: bool,
}

impl Opened {
    /// Gives the section that starts at `at` a row and brings it into sight.
    pub(super) fn show_section(&mut self, at: MeasureIndex) {
        self.added.push(at);
        self.new_row = Some(at);
    }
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
    /// The sign for crowded bars was clicked, in a side panel.
    pub(super) crowded: bool,
}

impl LineTable<'_> {
    /// `row` cut into its cells.
    fn cells(&self, row: Rect) -> (Rect, [Rect; 6]) {
        if self.narrow {
            table::cut(row, NARROW_NAME, NARROW_COLUMNS)
        } else {
            table::cut(row, NAME_WIDTH, COLUMNS)
        }
    }

    /// `row` cut into the cells of something changed by hand: what, how much, where, and the
    /// trash can.
    fn hand_cells(&self, row: Rect) -> (Rect, [Rect; 3]) {
        if self.narrow {
            table::cut(row, NARROW_NAME, [48.0, 74.0, 26.0])
        } else {
            table::cut(row, NAME_WIDTH, [90.0, 300.0, HAND_TRASH])
        }
    }

    /// Shows it, as many as `visible` rows at once.
    pub(super) fn show(&self, ui: &mut egui::Ui, visible: usize, opened: &mut Opened) -> Answer {
        let sections = rows(self.song, self.scope);
        // Whose rules hold where there are none, by name, with those for the whole song.
        let views = self.song.score_views();
        let bases: Vec<(String, LineRules)> = self
            .song
            .line_bases(self.scope)
            .into_iter()
            .map(|base| {
                let rules = self.song.line_rules(base).unwrap_or_default();
                (format!("From {}", base_name(&views, base)), rules)
            })
            .collect();
        let none = LineRules::default();
        let places: Vec<Place> = sections
            .iter()
            .map(|row| (row.at, row.end, row.name.clone()))
            .collect();
        let (listed, others): (Vec<Row>, Vec<Row>) = sections.into_iter().partition(|row| {
            row.rules != none
                || row.bases.iter().any(|rules| *rules != none)
                || opened.added.contains(&row.at)
                || !self.song.hand_lines(self.scope, row.at).is_empty()
                || self.pages_in(row.at, row.end).next().is_some()
        });
        let whole = self.song.line_rules(self.scope).unwrap_or_default();
        let mut answer = Answer::default();
        let size = vec2(ui.available_width(), table::row_height(ui));
        let (header, _) = ui.allocate_exact_size(size, Sense::hover());
        let (name, [bars, grid, start, last, _, _]) =
            self.cells(header.shrink2(vec2(if self.narrow { 0.0 } else { 2.0 }, 0.0)));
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
        if self.narrow {
            table::titles(ui, &[(name, "Section"), (bars, "Bars")]);
        } else {
            table::titles(ui, &titles.map(|(cell, title, _)| (cell, title)));
        }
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
            let (name, [cells @ .., said, trash]) = self.cells(rect);
            paint_text(ui, name, "Whole song", 12.0, style::tokens(ui).text);
            let mut rules = whole;
            let follows: Vec<Follows<'_>> = bases
                .iter()
                .map(|(name, rules)| (name.as_str(), *rules))
                .collect();
            if choices(ui, cells, "Whole song", &mut rules, &follows, self.narrow) {
                answer.command = Some(self.set_whole(rules));
            }
            if self.narrow {
                // Those of the sections without a row are told here.
                let own = |bar: usize| {
                    let mut rows = listed.iter();
                    rows.any(|row| (row.at.get()..row.end).contains(&bar))
                };
                let crowded = self.crowded.iter().filter(|bars| !own(bars.measures.start));
                answer.crowded |= crowded_sign(ui, said, "the whole song", crowded);
            }
            if let Some((from, _)) = bases.first()
                && whole != none
            {
                let from = from.replacen("From", "from", 1);
                let tip = format!("Take the layout of the whole song {from} again");
                if trash_can(ui, trash, "Remove the whole song's layout", &tip) {
                    answer.command = Some(self.set_whole(none));
                }
            }
            table::line_under(ui, rect);
            // The bars before the first section have no row of their own.
            let start = MeasureIndex::new(0);
            if places.first().is_none_or(|first| first.0 != start) {
                let end = places
                    .first()
                    .map_or(self.song.measure_count(), |own| own.0.get());
                let bars = (start, end);
                self.hand_rows(ui, bars, "the whole song", opened, &mut answer);
            }
            for row in &listed {
                // As the lines are worked out: the first that says something counts.
                let names = bases.iter().map(|own| own.0.as_str());
                let mut follows: Vec<Follows<'_>> = names.zip(row.bases.iter().copied()).collect();
                follows.push((WHOLE, whole));
                follows.extend(bases.iter().map(|(name, rules)| (name.as_str(), *rules)));
                self.section_row(ui, row, &follows, opened, &mut answer);
            }
        };
        // Without the row that adds a section there is room for another.
        let visible = visible.saturating_add(usize::from(others.is_empty()));
        table::surface_with_foot(ui, "layout_table", visible, add_rows, foot);
        if let Some(at) = chosen {
            opened.show_section(at);
            answer.go_to = Some(at);
        }
        if listed.is_empty() && others.is_empty() {
            let hint = "With sections in the song, each can have a layout of its own.";
            ui.label(RichText::new(hint).weak().small());
        }
        answer
    }

    /// Shows the crowded bars, as many as `visible` rows at once.
    pub(super) fn show_crowded(&self, ui: &mut egui::Ui, visible: usize) -> Answer {
        let sections = rows(self.song, self.scope).into_iter();
        let places: Vec<Place> = sections.map(|row| (row.at, row.end, row.name)).collect();
        let mut answer = Answer::default();
        crowded_title(ui, self.crowded);
        table::surface(ui, "layout_crowded_table", visible, |ui| {
            crowded_rows(ui, self.crowded, &places, &mut answer);
        });
        answer
    }

    fn section_row(
        &self,
        ui: &mut egui::Ui,
        row: &Row,
        follows: &[Follows<'_>],
        opened: &mut Opened,
        answer: &mut Answer,
    ) {
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        if opened.new_row == Some(row.at) {
            opened.new_row = None;
            ui.scroll_to_rect(rect, None);
        }
        let (name_cell, [cells @ .., said, trash]) = self.cells(rect);
        let bar = row.at.get().saturating_add(1);
        // Names may come twice: the bar tells the rows apart.
        let name = format!("{} (bar {bar})", row.name);
        let id = ("layout_section", bar);
        let tip = format!("Show “{}” in the score", row.name);
        // In a side panel the bar number is only in the hover text.
        let tip = if self.narrow {
            format!("{tip} (bar {bar})")
        } else {
            tip
        };
        let bar_width = if self.narrow { 0.0 } else { BAR_WIDTH };
        let (text_cell, bar_cell) = name_cell.split_left_right_at_x(name_cell.right() - bar_width);
        let text_cell = text_cell.with_max_x(text_cell.right() - BAR_GAP);
        let click = cell_button(ui, name_cell, id, "", tokens.text, &name);
        let ink = if click.hovered() {
            tokens.accent
        } else {
            tokens.text
        };
        paint_text(ui, text_cell, &row.name, 12.0, ink);
        if !self.narrow {
            paint_text(ui, bar_cell, &format!("bar {bar}"), 11.5, tokens.text_weak);
        }
        if click.on_hover_text(tip).clicked() {
            answer.go_to = Some(row.at);
        }
        let mut rules = row.rules;
        if choices(ui, cells, &name, &mut rules, follows, self.narrow) {
            answer.command = Some(self.set_section(row.at, rules));
        }
        if self.narrow {
            let bars = row.at.get()..row.end;
            let crowded = self.crowded.iter();
            let crowded = crowded.filter(|own| bars.contains(&own.measures.start));
            answer.crowded |= crowded_sign(ui, said, &name, crowded);
        }
        if !self.narrow && row.rules != LineRules::default() && !row.others.is_empty() {
            let name = format!("Use the layout of {name} for all");
            let id = ("layout_for_all", bar);
            let use_all = cell_button(ui, said, id, "Use for all", tokens.text_weak, &name);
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
            let tip = match self.song.line_bases(self.scope).first() {
                Some(&base) => {
                    let base = base_name(&self.song.score_views(), base);
                    format!("The section follows {base} again")
                }
                None => "The section follows the whole song again".to_owned(),
            };
            if trash_can(ui, trash, &format!("Remove the layout of {name}"), &tip) {
                opened.added.retain(|at| *at != row.at);
                if own {
                    answer.command = Some(self.set_section(row.at, LineRules::default()));
                }
            }
        }
        table::line_under(ui, rect);
        self.hand_rows(ui, (row.at, row.end), &name, opened, answer);
    }

    /// The page breaks from the bar `at` up to `end`.
    fn pages_in(
        &self,
        at: MeasureIndex,
        end: usize,
    ) -> impl Iterator<Item = &(MeasureIndex, Vec<TrackIndex>)> {
        let bars = at.get()..end;
        let pages = self.pages.iter();
        pages.filter(move |own| bars.contains(&own.0.get()))
    }

    /// What was changed by hand from the bar `at` up to `end`: the lines with a number of bars
    /// of their own and the page breaks. How many there are, and each once that is opened.
    fn hand_rows(
        &self,
        ui: &mut egui::Ui,
        (at, end): (MeasureIndex, usize),
        name: &str,
        opened: &mut Opened,
        answer: &mut Answer,
    ) {
        let lines = self.song.hand_lines(self.scope, at);
        let pages: Vec<_> = self.pages_in(at, end).collect();
        if lines.is_empty() && pages.is_empty() {
            return;
        }
        let no_page = |(measure, tracks): &(MeasureIndex, Vec<TrackIndex>)| {
            let measure = *measure;
            let tracks = tracks.clone().into_iter();
            tracks.map(move |track| Command::SetSystemBreak {
                track,
                measure,
                kind: SystemBreak::None,
            })
        };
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
        let text = by_hand_text(lines.len(), pages.len());
        let cell = cell.with_min_x(cell.left() + 6.0);
        let label = format!("Changed by hand in {name}");
        let click = cell_button(ui, cell, ("layout_hand", bar), "", tokens.text, &label);
        disclosure(ui, cell, open, super::design::CHANGED);
        let text_cell = cell.with_min_x(cell.left() + 13.0);
        paint_text(ui, text_cell, &text, 12.0, tokens.text);
        let tip = if open {
            "Hide these changes"
        } else {
            "These lines have a number of bars of their own, or start a page, whatever the layout \
             says. Click to list them"
        };
        if click.on_hover_text(tip).clicked() {
            if open {
                opened.by_hand.retain(|own| *own != at);
            } else {
                opened.by_hand.push(at);
                opened.new_by_hand = true;
            }
        }
        let tip = "All these lines follow the layout again, and the page breaks go";
        if trash_can(ui, trash, &format!("Reset the lines of {name}"), tip) {
            let lines = lines.iter().map(|own| back(own.0));
            let pages = pages.iter().copied().flat_map(no_page);
            answer.command = Some(Command::Batch {
                commands: lines.chain(pages).collect(),
            });
        }
        table::line_under(ui, rect);
        if !open {
            return;
        }
        let mut new = if std::mem::take(&mut opened.new_by_hand) {
            2
        } else {
            0
        };
        let mut into_sight = |ui: &egui::Ui, rect: Rect| {
            if new > 0 {
                new -= 1;
                ui.scroll_to_rect(rect, None);
            }
        };
        for &(line, bars) in &lines {
            let number = line.saturating_add(1);
            let rect = table::cells_row(ui);
            into_sight(ui, rect);
            let (cell, [said, place, trash]) = self.hand_cells(rect);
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
        for page in pages {
            let number = page.0.get().saturating_add(1);
            let rect = table::cells_row(ui);
            into_sight(ui, rect);
            let (cell, [said, place, trash]) = self.hand_cells(rect);
            let said = said.union(place);
            let show = rect.with_max_x(trash.left());
            let label = format!("Show the page break before bar {number}");
            let id = ("layout_hand_page", number);
            let click = cell_button(ui, show, id, "", tokens.text, &label);
            let ink = if click.hovered() {
                tokens.accent
            } else {
                tokens.text
            };
            let cell = cell.with_min_x(cell.left() + 19.0);
            paint_text(ui, cell, "Page break", 12.0, ink);
            paint_text(ui, said, &format!("Before bar {number}"), 12.0, tokens.text);
            if click.on_hover_text("Show it in the score").clicked() {
                answer.go_to = Some(page.0);
            }
            let label = format!("Remove the page break before bar {number}");
            if trash_can(ui, trash, &label, "No page starts here any more") {
                answer.command = Some(Command::Batch {
                    commands: no_page(page).collect(),
                });
            }
            table::line_under(ui, rect);
        }
    }

    fn set_whole(&self, rules: LineRules) -> Command {
        Command::SetLineRules {
            scope: self.scope,
            rules: Some(rules),
        }
    }

    fn set_section(&self, measure: MeasureIndex, rules: LineRules) -> Command {
        Command::SetSectionLineRules {
            scope: self.scope,
            measure,
            rules,
        }
    }
}

/// A sign in `cell` for the `crowded` bars of `name`, if there are any. Returns whether it was
/// clicked.
fn crowded_sign<'a>(
    ui: &egui::Ui,
    cell: Rect,
    name: &str,
    crowded: impl Iterator<Item = &'a CrowdedBars>,
) -> bool {
    let mut places: Vec<_> = crowded.map(|own| &own.measures).collect();
    if places.is_empty() {
        return false;
    }
    places.sort_by_key(|own| own.start);
    let label = format!("Crowded bars in {name}");
    let click = cell_button(ui, cell, &label, "", style::tokens(ui).solo, &label);
    let sign = Rect::from_center_size(cell.center(), egui::Vec2::splat(14.0));
    let color = if click.hovered() {
        style::tokens(ui).accent
    } else {
        style::tokens(ui).solo
    };
    let stroke = egui::Stroke::new(1.4, color);
    let corners = vec![sign.center_top(), sign.right_bottom(), sign.left_bottom()];
    ui.painter().add(egui::Shape::closed_line(corners, stroke));
    let at = |y: f32| sign.lerp_inside(vec2(0.5, y));
    ui.painter().line_segment([at(0.38), at(0.66)], stroke);
    ui.painter().circle_filled(at(0.83), 0.9, color);
    let places: Vec<String> = places.into_iter().map(range_text).collect();
    let tip = format!(
        "Too many notes for the width of the line: {}. Click to see them in the layout manager",
        places.join(", ").to_lowercase()
    );
    click.on_hover_text(tip).clicked()
}

/// "2 lines, 1 page break by hand".
fn by_hand_text(lines: usize, pages: usize) -> String {
    let count = |count: usize, what: &str| match count {
        0 => None,
        1 => Some(format!("1 {what}")),
        _ => Some(format!("{count} {what}s")),
    };
    let said: Vec<String> = [count(lines, "line"), count(pages, "page break")]
        .into_iter()
        .flatten()
        .collect();
    format!("{} by hand", said.join(", "))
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

/// A section: its first bar, the bar after its last one, and its name.
type Place = (MeasureIndex, usize, String);

/// The columns of a crowded place: its section, what is wrong, and the button.
const CROWDED_COLUMNS: [f32; 3] = [150.0, 300.0, 90.0];
/// The room of a crowded place's bars.
const CROWDED_BARS: f32 = 118.0;

/// The columns' title of the crowded bars.
fn crowded_title(ui: &mut egui::Ui, crowded: &[CrowdedBars]) {
    let size = vec2(ui.available_width(), table::row_height(ui));
    let (rect, title) = ui.allocate_exact_size(size, Sense::hover());
    let color = style::tokens(ui).solo;
    let text = format!("Crowded ({})", crowded.len());
    paint_text(ui, rect.shrink2(vec2(11.0, 0.0)), &text, 12.0, color);
    title.on_hover_text(
        "Too many notes for the width of the line: they are squeezed closer together than reads \
         well. The score shows them in orange. Fewer bars per line help",
    );
}

/// The rows of the crowded bars: a click on one shows it, and its section can get a rule that
/// makes it fit.
fn crowded_rows(ui: &mut egui::Ui, crowded: &[CrowdedBars], places: &[Place], answer: &mut Answer) {
    for own in in_order(crowded) {
        let place = range_text(&own.measures);
        let why = if own.fewer {
            "Fewer bars than chosen: more do not fit on the line"
        } else {
            "Too many notes for the width"
        };
        let tokens = style::tokens(ui);
        let rect = table::cells_row(ui);
        let (bars, [section, said, fit]) = table::cut(rect, NAME_WIDTH, CROWDED_COLUMNS);
        // The section gets what the bars leave.
        let section = Rect::from_x_y_ranges(
            (bars.left() + CROWDED_BARS)..=(section.right() - BAR_GAP),
            section.y_range(),
        );
        let bars = bars.with_max_x(section.left() - BAR_GAP);
        let start = own.measures.start;
        let show = rect.with_max_x(fit.left());
        let name = format!("Show crowded {}", place.to_lowercase());
        let id = ("layout_crowded_bars", &own.measures);
        let click = cell_button(ui, show, id, "", tokens.text, &name);
        let ink = if click.hovered() {
            tokens.accent
        } else {
            tokens.text
        };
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
            let id = ("layout_fit", &own.measures);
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
