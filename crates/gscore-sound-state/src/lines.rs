//! The layout arranger's rules in the song's block, and finding their sections again: by
//! name, as another program may have put bars in before them.

use gscore_model::line_rule_ids::{bars_id, bars_of, start_id, start_of};
use gscore_model::{LineRules, MeasureIndex, Song};
use serde::{Deserialize, Serialize};

/// The rules of the song's lines and its sections' own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinesState {
    #[serde(default)]
    pub song: RulesState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionLines>,
}

/// One section's rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionLines {
    /// The section's name, and how many of that name stand before it.
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nth: usize,
    /// The bar it started at, counted from 0.
    pub bar: usize,
    #[serde(flatten)]
    pub rules: RulesState,
}

/// Rules as the command language writes them; what is not there is left open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RulesState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub even: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl RulesState {
    fn of(rules: LineRules) -> Self {
        RulesState {
            bars: rules.bars.map(bars_id),
            even: rules.even_grid,
            start: rules.start.map(|start| start_id(start).to_owned()),
        }
    }

    /// The rules; a value this version does not know is left open.
    fn rules(&self) -> LineRules {
        LineRules {
            bars: self.bars.as_deref().and_then(bars_of),
            even_grid: self.even,
            start: self.start.as_deref().and_then(start_of),
        }
    }
}

/// The sections of `song`: where each starts, its name, and how many of that name are
/// before it.
fn sections(song: &Song) -> Vec<(MeasureIndex, String, usize)> {
    let mut found: Vec<(MeasureIndex, String, usize)> = Vec::new();
    for index in 0..song.measure_count() {
        let at = MeasureIndex::new(index);
        if let Some(section) = song.section(at) {
            let nth = found.iter().filter(|own| own.1 == section.title).count();
            found.push((at, section.title, nth));
        }
    }
    found
}

impl LinesState {
    /// The rules of `song`, if it has any. Sections without own rules are left out.
    pub fn of_song(song: &Song) -> Option<LinesState> {
        let own = sections(song).into_iter().filter_map(|(at, name, nth)| {
            let rules = song.section_line_rules(at)?;
            (rules != LineRules::default()).then(|| SectionLines {
                name,
                nth,
                bar: at.get(),
                rules: RulesState::of(rules),
            })
        });
        Some(LinesState {
            song: RulesState::of(song.line_rules()?),
            sections: own.collect(),
        })
    }

    /// The rules of base, mine and theirs merged: the song's and each section's by
    /// themselves. `pick` chooses between the three, by the section's name (`None`: the song).
    pub(crate) fn merged(
        sides: [Option<&LinesState>; 3],
        mut pick: impl FnMut(Option<&str>, [Option<RulesState>; 3]) -> Option<RulesState>,
    ) -> Option<LinesState> {
        let song = pick(None, sides.map(|side| side.map(|own| own.song.clone())))?;
        let mut sections: Vec<SectionLines> = Vec::new();
        for section in sides
            .into_iter()
            .rev()
            .flatten()
            .flat_map(|own| &own.sections)
        {
            let same = |own: &&SectionLines| own.name == section.name && own.nth == section.nth;
            if sections.iter().any(|own| same(&own)) {
                continue;
            }
            let own = |side: Option<&LinesState>| {
                let found = side.and_then(|side| side.sections.iter().find(same));
                found.map(|own| own.rules.clone())
            };
            // One nobody has any more is taken out below.
            let rules = pick(Some(&section.name), sides.map(own)).unwrap_or_default();
            sections.push(SectionLines {
                rules,
                ..section.clone()
            });
        }
        sections.retain(|own| own.rules != RulesState::default());
        sections.sort_by_key(|own| own.bar);
        Some(LinesState { song, sections })
    }

    /// Puts the rules into `song`. A section is the one of its name and number, or else the
    /// one at its bar (renamed); one that is gone takes its rules with it.
    pub(crate) fn apply(&self, song: &mut Song) {
        let _ = song.set_line_rules(Some(self.song.rules()));
        let there = sections(song);
        for state in &self.sections {
            let named = |own: &&(MeasureIndex, String, usize)| own.1 == state.name;
            let found = there
                .iter()
                .find(|own| named(own) && own.2 == state.nth)
                .or_else(|| {
                    // A name of another entry belongs to that one.
                    let taken = |name: &str| self.sections.iter().any(|own| own.name == name);
                    let mut at_bar = there.iter().filter(|own| own.0.get() == state.bar);
                    at_bar.find(|own| !taken(&own.1))
                });
            if let Some((at, ..)) = found {
                let _ = song.set_section_line_rules(*at, state.rules.rules());
            }
        }
    }
}

/// Takes all rules out of `song`.
pub(crate) fn clear_lines(song: &mut Song) {
    for (at, ..) in sections(song) {
        let _ = song.set_section_line_rules(at, LineRules::default());
    }
    let _ = song.set_line_rules(None);
}
