//! The layout arranger: rules for how many bars the lines hold, for the song and for each of
//! its sections. The lines are worked out from them when the song is laid out, so they still
//! hold after bars were added or deleted.

use gscore_gp::{LineBars, LineRules, SectionStart};

use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::page::MAX_BARS_PER_SYSTEM;
use crate::position::MeasureIndex;
use crate::song::Song;

/// A section with the rules its lines follow, nothing left open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArrangedSection {
    /// Its first measure. The measures before the first section are one without a name.
    pub first: MeasureIndex,
    /// How many bars a line holds; `None` for as many as read well.
    pub bars: Option<u8>,
    /// Every bar of a line is equally wide.
    pub even_grid: bool,
    /// Where it starts.
    pub start: SectionStart,
}

fn check(rules: &LineRules) -> Result<(), ModelError> {
    match rules.bars {
        Some(LineBars::Number(bars)) if !(1..=MAX_BARS_PER_SYSTEM).contains(&bars) => {
            Err(ModelError::Invalid(format!(
                "{bars} bars per line is outside 1 to {MAX_BARS_PER_SYSTEM}"
            )))
        }
        _ => Ok(()),
    }
}

impl Song {
    /// The rules the song's lines follow, or `None` while the line breaks of the file do.
    pub fn line_rules(&self) -> Option<LineRules> {
        self.inner().line_rules
    }

    /// The rules of the section that starts at `measure`; what it leaves open follows the
    /// song's. `None` when no section starts there.
    pub fn section_line_rules(&self, measure: MeasureIndex) -> Option<LineRules> {
        let header = self.inner().measure_headers.get(measure.get())?;
        header.marker.as_ref().map(|marker| marker.line_rules)
    }

    /// Sets the rules of the song's lines, or goes back to the file's line breaks. Those of
    /// the sections stay for when there are rules again.
    pub fn set_line_rules(&mut self, rules: Option<LineRules>) -> Result<Change, ModelError> {
        if let Some(rules) = &rules {
            check(rules)?;
        }
        self.edit_metadata(|inner| {
            let previous = std::mem::replace(&mut inner.line_rules, rules);
            Ok(Change {
                kind: ChangeKind::LineRules { previous },
            })
        })
    }

    /// Sets the rules of the section that starts at `measure`. In a song that follows its
    /// file's line breaks, the usual rules then hold for the rest.
    pub fn set_section_line_rules(
        &mut self,
        measure: MeasureIndex,
        rules: LineRules,
    ) -> Result<Change, ModelError> {
        check(&rules)?;
        let change = self.edit_headers(|inner| {
            let header = inner.measure_headers.get_mut(measure.get());
            let marker = header.and_then(|header| header.marker.as_mut());
            let marker = marker.ok_or_else(|| {
                ModelError::Invalid(format!("{measure}: no section starts there"))
            })?;
            let previous = Some(marker.clone());
            marker.line_rules = rules;
            Ok(Change {
                kind: ChangeKind::Section { measure, previous },
            })
        })?;
        if self.line_rules().is_some() {
            return Ok(change);
        }
        let song = self.set_line_rules(Some(LineRules::default()))?;
        Ok(Change::batch(vec![change, song]))
    }

    /// The song's sections with the rules of their lines, in order; empty while the song
    /// follows the line breaks of its file.
    pub fn arranged_sections(&self) -> Vec<ArrangedSection> {
        let Some(song) = self.line_rules() else {
            return Vec::new();
        };
        let mut sections = Vec::new();
        for index in 0..self.measure_count() {
            let first = MeasureIndex::new(index);
            let own = match self.section_line_rules(first) {
                Some(own) => own,
                None if index == 0 => LineRules::default(),
                None => continue,
            };
            let bars = own.bars.or(song.bars).unwrap_or(LineBars::Auto);
            let even_grid = own.even_grid.or(song.even_grid).unwrap_or(false);
            let usual = if even_grid {
                SectionStart::FlowsOn
            } else {
                SectionStart::Line
            };
            sections.push(ArrangedSection {
                first,
                bars: match bars {
                    LineBars::Auto => None,
                    LineBars::Number(bars) => Some(bars),
                },
                even_grid,
                start: own.start.or(song.start).unwrap_or(usual),
            });
        }
        sections
    }
}

/// The names of the values, as the commands and the song's notes write them.
pub mod line_rule_ids {
    use gscore_gp::{LineBars, SectionStart};

    /// Every start with its name.
    pub const STARTS: [(SectionStart, &str); 3] = [
        (SectionStart::FlowsOn, "flow"),
        (SectionStart::Line, "line"),
        (SectionStart::Page, "page"),
    ];

    pub fn start_id(start: SectionStart) -> &'static str {
        let mut known = STARTS.iter();
        known.find(|own| own.0 == start).map_or("", |own| own.1)
    }

    pub fn start_of(id: &str) -> Option<SectionStart> {
        STARTS.iter().find(|own| own.1 == id).map(|own| own.0)
    }

    /// "auto" or the number.
    pub fn bars_id(bars: LineBars) -> String {
        match bars {
            LineBars::Auto => "auto".to_owned(),
            LineBars::Number(bars) => bars.to_string(),
        }
    }

    /// The other way; a number out of range is `None`.
    pub fn bars_of(id: &str) -> Option<LineBars> {
        if id == "auto" {
            return Some(LineBars::Auto);
        }
        let bars = id.parse().ok()?;
        (1..=crate::page::MAX_BARS_PER_SYSTEM)
            .contains(&bars)
            .then_some(LineBars::Number(bars))
    }
}
