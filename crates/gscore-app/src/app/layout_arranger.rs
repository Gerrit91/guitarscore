//! The layout arranger's table: how many bars the lines of the song and of each of its
//! sections hold, whether they are equally wide, where a section starts and what becomes of
//! the bars left over at its end; for every view, or for one that differs. Every choice is
//! one undoable edit and shows in the score at once. The score views window shows it.

use egui::{RichText, vec2};
use gscore_edit::Command;
use gscore_layout::CrowdedBars;
use gscore_model::{LastLine, LineBars, LineRules, LineScope, MeasureIndex, SectionStart, Song};

use super::style;

const NAME_WIDTH: f32 = 160.0;
const CHOICE_WIDTH: f32 = 112.0;
/// The numbers of bars offered.
const MOST_OFFERED: u8 = 16;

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

fn rows(song: &Song, scope: LineScope, crowded: &[CrowdedBars]) -> Vec<Row> {
    let mut found: Vec<Row> = Vec::new();
    for index in 0..song.measure_count() {
        let at = MeasureIndex::new(index);
        if let (Some(section), Some(rules)) = (song.section(at), song.section_line_rules(scope, at))
        {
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

fn last_text(last: LastLine) -> &'static str {
    match last {
        LastLine::Auto => "Auto",
        LastLine::Stretch => "Stretch",
        LastLine::Join => "Join line before",
        LastLine::Short => "Leave short",
    }
}

/// Rules that hold where a row has none, and what choosing to follow them is called.
type Follows = (&'static str, LineRules);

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

/// The lists of a row. `follows`: whose rules hold where the row says nothing, the first that
/// says something; empty for the song's own row.
fn choices(ui: &mut egui::Ui, name: &str, rules: &mut LineRules, follows: &[Follows]) -> bool {
    fn followed<T>(
        follows: &[Follows],
        rule: impl Fn(&LineRules) -> Option<T>,
    ) -> (Option<&'static str>, Option<T>) {
        let mut said = follows
            .iter()
            .filter_map(|(name, rules)| Some((*name, rule(rules)?)));
        match said.next() {
            Some((name, value)) => (Some(name), Some(value)),
            None => (follows.last().map(|own| own.0), None),
        }
    }
    let numbers = (1..=MOST_OFFERED).map(LineBars::Number);
    let numbers: Vec<LineBars> = [LineBars::Auto].into_iter().chain(numbers).collect();
    let (follow, usual) = followed(follows, |rules| rules.bars);
    let mut changed = choice(
        ui,
        &format!("{name}: bars per line"),
        &mut rules.bars,
        usual.unwrap_or(LineBars::Auto),
        follow,
        &numbers,
        bars_text,
    );
    let (follow, grid) = followed(follows, |rules| rules.even_grid);
    let grid = grid.unwrap_or(false);
    changed |= choice(
        ui,
        &format!("{name}: even grid"),
        &mut rules.even_grid,
        grid,
        follow,
        &[false, true],
        |on| grid_text(on).to_owned(),
    );
    let start = if rules.even_grid.unwrap_or(grid) {
        SectionStart::FlowsOn
    } else {
        SectionStart::Line
    };
    let (follow, usual) = followed(follows, |rules| rules.start);
    changed |= choice(
        ui,
        &format!("{name}: section start"),
        &mut rules.start,
        usual.unwrap_or(start),
        follow,
        &[
            SectionStart::FlowsOn,
            SectionStart::Line,
            SectionStart::Page,
        ],
        |start| start_text(start).to_owned(),
    );
    let (follow, usual) = followed(follows, |rules| rules.last);
    changed |= choice(
        ui,
        &format!("{name}: last line"),
        &mut rules.last,
        usual.unwrap_or(LastLine::Auto),
        follow,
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

/// The table of a view's rules: a row for the whole song and one for each section. It stands
/// alone, so any window or panel can show it.
pub(super) struct LineTable<'a> {
    pub(super) song: &'a Song,
    /// Whose rules are set: the song's or a view's.
    pub(super) scope: LineScope,
    /// The bars too close together in the score as it is shown.
    pub(super) crowded: &'a [CrowdedBars],
    /// The cursor's bar, whose section is marked.
    pub(super) bar: MeasureIndex,
}

/// What was done in the table.
#[derive(Debug, Default)]
pub(super) struct Answer {
    pub(super) command: Option<Command>,
    /// The bar whose section was clicked.
    pub(super) go_to: Option<MeasureIndex>,
}

impl LineTable<'_> {
    pub(super) fn show(&self, ui: &mut egui::Ui) -> Answer {
        let rows = rows(self.song, self.scope, self.crowded);
        // Without sections the song's own row says it, as for bars before the first one.
        let first = rows
            .first()
            .map_or(self.song.measure_count(), |row| row.at.get());
        let crowded = crowded_text(self.crowded, 0..first);
        let own = self.song.line_rules(self.scope).unwrap_or_default();
        let global = self.song.line_rules(LineScope::Song).unwrap_or_default();
        let is_view = self.scope != LineScope::Song;
        let mut answer = Answer::default();
        let weak = style::tokens(ui).text_weak;
        egui::Grid::new("layout arranger")
            .num_columns(6)
            .spacing(vec2(10.0, 8.0))
            .show(ui, |ui| {
                for (head, tip) in [
                    ("", ""),
                    ("Bars per line", "How many bars each line holds"),
                    ("Even grid", "All bars of a line are equally wide"),
                    (
                        "Section start",
                        "Whether a section goes on in the line before it or starts a new one",
                    ),
                    (
                        "Last line",
                        "The bars left over at a section's end. Auto: up to half a line of them \
                         join the line before if they are not crowded there; others fill their \
                         own line",
                    ),
                    ("", ""),
                ] {
                    let head = ui.label(RichText::new(head).color(weak).size(12.0));
                    if !tip.is_empty() {
                        head.on_hover_text(tip);
                    }
                }
                ui.end_row();
                let _ = name_cell(ui, "Whole song", None);
                let mut rules = own;
                let follows = [("As Global", global)];
                let follows = if is_view { &follows[..] } else { &[] };
                if choices(ui, "Whole song", &mut rules, follows) {
                    answer.command = Some(Command::SetLineRules {
                        scope: self.scope,
                        rules: Some(rules),
                    });
                }
                crowded_cell(ui, crowded.as_deref());
                ui.end_row();
                for (at, row) in rows.iter().enumerate() {
                    let next = rows.get(at.saturating_add(1));
                    let here = row.at <= self.bar && next.is_none_or(|next| self.bar < next.at);
                    let songs = self.song.section_line_rules(LineScope::Song, row.at);
                    // As the lines are worked out: the first that says something counts.
                    let view = [
                        ("As Global", songs.unwrap_or_default()),
                        ("As the whole song", own),
                        ("As Global", global),
                    ];
                    let follows = if is_view {
                        &view[..]
                    } else {
                        &[("As the whole song", own)]
                    };
                    self.section_row(ui, row, here, follows, &mut answer);
                }
            });
        if rows.is_empty() {
            let hint = "With sections in the song, each can have rules of its own.";
            ui.label(RichText::new(hint).color(weak).size(12.0));
        }
        answer
    }

    fn section_row(
        &self,
        ui: &mut egui::Ui,
        row: &Row,
        here: bool,
        follows: &[Follows],
        answer: &mut Answer,
    ) {
        let bar = row.at.get().saturating_add(1);
        if name_cell(ui, &row.name, Some((bar, here))) {
            answer.go_to = Some(row.at);
        }
        let mut rules = row.rules;
        // Names may come twice: the bar tells the lists apart.
        let name = format!("{} (bar {bar})", row.name);
        let set = |measure, rules| Command::SetSectionLineRules {
            scope: self.scope,
            measure,
            rules,
        };
        if choices(ui, &name, &mut rules, follows) {
            answer.command = Some(set(row.at, rules));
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
                let commands = row.others.iter().map(|&at| set(at, row.rules));
                answer.command = Some(Command::Batch {
                    commands: commands.collect(),
                });
            }
        });
        ui.end_row();
    }
}

/// A name, that of a section with its bar and whether the cursor is in it. Returns whether
/// the section was clicked.
fn name_cell(ui: &mut egui::Ui, name: &str, section: Option<(usize, bool)>) -> bool {
    ui.horizontal(|ui| {
        ui.set_width(NAME_WIDTH);
        let Some((bar, here)) = section else {
            ui.label(RichText::new(name).strong());
            return false;
        };
        let weak = style::tokens(ui).text_weak;
        let size = ui.spacing().interact_size.y;
        let bar = RichText::new(format!("bar {bar}")).size(12.0);
        let bar = if here { bar } else { bar.color(weak) };
        let button = egui::Button::selectable(here, name)
            .right_text(bar)
            .truncate()
            .min_size(vec2(NAME_WIDTH, size));
        let clicked = ui.add_sized([NAME_WIDTH, size], button);
        clicked
            .on_hover_text("Show this section in the score")
            .clicked()
    })
    .inner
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
