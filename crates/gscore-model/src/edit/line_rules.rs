//! The layout arranger: rules for how many bars the lines hold, for the song and for each of
//! its sections. The lines are worked out from them when the song is laid out, so they still
//! hold after bars were added or deleted.

use gscore_gp::{HandLine, LastLine, LineBars, LineRules, LineView, SectionStart};

use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::page::MAX_BARS_PER_SYSTEM;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;

/// A section with the rules its lines follow, nothing left open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrangedSection {
    /// Its first measure. The measures before the first section are one without a name.
    pub first: MeasureIndex,
    /// How many bars a line holds; `None` for as many as read well.
    pub bars: Option<u8>,
    /// Every bar of a line is equally wide.
    pub even_grid: bool,
    /// Where it starts.
    pub start: SectionStart,
    /// What becomes of the bars left over at its end.
    pub last: LastLine,
    /// The lines (from 0) that hold a number of bars set for them alone, in order.
    pub hand: Vec<(usize, u8)>,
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

/// What rules hold for: the whole song, or one way to see it that differs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineScope {
    /// All tracks shown together, and whatever inherits their rules.
    #[default]
    Song,
    /// A track alone.
    Track(TrackIndex),
    /// A score view, by its place.
    View(usize),
}

fn of_view(rules: &[(LineView, LineRules)], view: LineView) -> Option<LineRules> {
    rules.iter().find(|own| own.0 == view).map(|own| own.1)
}

/// Sets the rules of `view`, or takes them out.
fn set_of_view(rules: &mut Vec<(LineView, LineRules)>, view: LineView, own: Option<LineRules>) {
    let there = rules.iter_mut().find(|own| own.0 == view);
    match (there, own) {
        (Some(there), Some(own)) => there.1 = own,
        (None, Some(own)) => rules.push((view, own)),
        (_, None) => rules.retain(|own| own.0 != view),
    }
}

impl Song {
    /// The key of a view's rules; `None` for the whole song.
    fn line_view(&self, scope: LineScope) -> Result<Option<LineView>, ModelError> {
        match scope {
            LineScope::Song => Ok(None),
            LineScope::Track(track) => {
                let found = self.inner().tracks.get(track.get());
                let found = found.ok_or(ModelError::Invalid(format!("{track}: no such track")))?;
                Ok(Some(LineView::Track(found.session_key)))
            }
            LineScope::View(view) => {
                let found = self.score_views.get(view).ok_or_else(|| {
                    let number = view.saturating_add(1);
                    ModelError::Invalid(format!("there is no score view {number}"))
                })?;
                Ok(Some(LineView::View(found.key)))
            }
        }
    }

    /// Every view that can have rules of its own.
    pub fn line_views(&self) -> impl Iterator<Item = LineScope> + use<> {
        let tracks = (0..self.track_count()).map(|track| LineScope::Track(TrackIndex::new(track)));
        tracks.chain((0..self.score_views.len()).map(LineScope::View))
    }

    /// The rules of the song's lines, or a view's own. `None` while nobody has set
    /// any: a score view follows the song's then, and all else is automatic.
    pub fn line_rules(&self, scope: LineScope) -> Option<LineRules> {
        match self.line_view(scope).ok()? {
            None => self.inner().line_rules,
            Some(view) => of_view(&self.inner().view_line_rules, view),
        }
    }

    /// The rules `scope` has for the section that starts at `measure`. `None` when no section
    /// starts there.
    pub fn section_line_rules(&self, scope: LineScope, measure: MeasureIndex) -> Option<LineRules> {
        let header = self.inner().measure_headers.get(measure.get())?;
        let marker = header.marker.as_ref()?;
        match self.line_view(scope).ok()? {
            None => Some(marker.line_rules),
            Some(view) => Some(of_view(&marker.view_line_rules, view).unwrap_or_default()),
        }
    }

    /// Whether `scope` takes over the rules of all tracks where it has none of its own. A
    /// score view does; a track alone has other needs than several together, and does so only
    /// if it is told to.
    pub fn inherits_lines(&self, scope: LineScope) -> bool {
        match scope {
            LineScope::Song => false,
            LineScope::View(_) => true,
            LineScope::Track(_) => self.line_rules(scope).is_some_and(|rules| rules.inherit),
        }
    }

    /// Whether anything is set for `scope`: a rule, for all or for a section, or a line by
    /// hand.
    pub fn has_own_lines(&self, scope: LineScope) -> bool {
        let sets = |rules: LineRules| {
            let open = LineRules {
                inherit: rules.inherit,
                ..LineRules::default()
            };
            rules != open
        };
        self.line_rules(scope).is_some_and(sets)
            || (0..self.measure_count()).map(MeasureIndex::new).any(|at| {
                self.section_line_rules(scope, at).is_some_and(sets)
                    || !self.hand_lines(scope, at).is_empty()
            })
    }

    /// Sets the rules of the song's lines or a view's own. With `None` nothing is set for it
    /// any more, neither for its sections nor by hand: all is automatic again, or for a score
    /// view as for all tracks.
    pub fn set_line_rules(
        &mut self,
        scope: LineScope,
        rules: Option<LineRules>,
    ) -> Result<Change, ModelError> {
        if let Some(rules) = &rules {
            check(rules)?;
        }
        let view = self.line_view(scope)?;
        let rules = rules.map(|rules| LineRules {
            inherit: rules.inherit && matches!(scope, LineScope::Track(_)),
            ..rules
        });
        let mut changes = vec![self.put_line_rules(view, rules)?];
        if rules.is_none() {
            self.clear_sections(view, &mut changes)?;
        }
        self.settle_rules(scope, changes)
    }

    /// Writes the rules for the whole song or view alone; `None` also takes out the lines by
    /// hand before the first section.
    fn put_line_rules(
        &mut self,
        view: Option<LineView>,
        rules: Option<LineRules>,
    ) -> Result<Change, ModelError> {
        self.edit_metadata(|inner| {
            let change = Change {
                kind: ChangeKind::LineRules {
                    previous: inner.line_rules,
                    previous_views: inner.view_line_rules.clone(),
                    previous_hand: inner.hand_lines.clone(),
                },
            };
            match view {
                None => inner.line_rules = rules,
                Some(view) => set_of_view(&mut inner.view_line_rules, view, rules),
            }
            if rules.is_none() {
                inner.hand_lines.retain(|own| own.view != view);
            }
            Ok(change)
        })
    }

    /// Takes out what the sections have for `view`.
    fn clear_sections(
        &mut self,
        view: Option<LineView>,
        changes: &mut Vec<Change>,
    ) -> Result<(), ModelError> {
        self.edit_headers(|inner| {
            for (index, header) in inner.measure_headers.iter_mut().enumerate() {
                let Some(marker) = header.marker.as_mut() else {
                    continue;
                };
                let previous = marker.clone();
                match view {
                    None => marker.line_rules = LineRules::default(),
                    Some(view) => set_of_view(&mut marker.view_line_rules, view, None),
                }
                marker.hand_lines.retain(|own| own.view != view);
                if *marker != previous {
                    changes.push(Change {
                        kind: ChangeKind::Section {
                            measure: MeasureIndex::new(index),
                            previous: Some(previous),
                        },
                    });
                }
            }
            Ok(())
        })
    }

    /// Sets the rules `scope` has for the section that starts at `measure`. The usual
    /// rules then hold for the rest, if there were none.
    pub fn set_section_line_rules(
        &mut self,
        scope: LineScope,
        measure: MeasureIndex,
        rules: LineRules,
    ) -> Result<Change, ModelError> {
        check(&rules)?;
        let rules = LineRules {
            inherit: false,
            ..rules
        };
        let view = self.line_view(scope)?;
        let change = self.edit_headers(|inner| {
            let header = inner.measure_headers.get_mut(measure.get());
            let marker = header.and_then(|header| header.marker.as_mut());
            let marker = marker.ok_or_else(|| {
                ModelError::Invalid(format!("{measure}: no section starts there"))
            })?;
            let previous = Some(marker.clone());
            match view {
                None => marker.line_rules = rules,
                Some(view) => {
                    let own = (rules != LineRules::default()).then_some(rules);
                    set_of_view(&mut marker.view_line_rules, view, own);
                }
            }
            Ok(Change {
                kind: ChangeKind::Section { measure, previous },
            })
        })?;
        self.settle_rules(scope, vec![change])
    }

    /// Sees to it that `scope` has rules if anything is set for it, and none if nothing is
    /// any more, after `changes`.
    fn settle_rules(
        &mut self,
        scope: LineScope,
        mut changes: Vec<Change>,
    ) -> Result<Change, ModelError> {
        let none = LineRules::default();
        let own = self.has_own_lines(scope);
        let settled = match self.line_rules(scope) {
            None if own => Some(Some(none)),
            Some(rules) if rules == none && !own => Some(None),
            _ => None,
        };
        if let Some(rules) = settled {
            let view = self.line_view(scope)?;
            changes.push(self.put_line_rules(view, rules)?);
        }
        Ok(Change::batch(changes))
    }

    /// The lines of the section that starts at `measure` which hold a number of bars set for
    /// them alone in `scope`, from 0 and in order. The first measure stands for the bars
    /// before the first section, if none starts there. No view inherits them:
    /// with other tracks its lines are others.
    pub fn hand_lines(&self, scope: LineScope, measure: MeasureIndex) -> Vec<(usize, u8)> {
        let Ok(view) = self.line_view(scope) else {
            return Vec::new();
        };
        let header = self.inner().measure_headers.get(measure.get());
        let own = match header.and_then(|header| header.marker.as_ref()) {
            Some(marker) => &marker.hand_lines,
            None if measure.get() == 0 => &self.inner().hand_lines,
            None => return Vec::new(),
        };
        let own = own.iter().filter(|own| own.view == view);
        let mut lines: Vec<(usize, u8)> = own.map(|own| (own.line, own.bars)).collect();
        lines.sort_unstable();
        lines
    }

    /// Sets the lines that hold a number of bars of their own, all of a section at once (as
    /// [`Song::hand_lines`] gives them).
    pub fn set_hand_lines(
        &mut self,
        scope: LineScope,
        measure: MeasureIndex,
        lines: &[(usize, u8)],
    ) -> Result<Change, ModelError> {
        for (_, bars) in lines {
            check(&LineRules {
                bars: Some(LineBars::Number(*bars)),
                ..LineRules::default()
            })?;
        }
        let view = self.line_view(scope)?;
        let set = |own: &mut Vec<HandLine>| {
            own.retain(|own| own.view != view);
            own.extend(
                lines
                    .iter()
                    .map(|&(line, bars)| HandLine { view, line, bars }),
            );
        };
        let change = self.edit_headers(|inner| {
            let header = inner.measure_headers.get_mut(measure.get());
            if let Some(marker) = header.and_then(|header| header.marker.as_mut()) {
                let previous = Some(marker.clone());
                set(&mut marker.hand_lines);
                return Ok(Change {
                    kind: ChangeKind::Section { measure, previous },
                });
            }
            if measure.get() != 0 {
                return Err(ModelError::Invalid(format!(
                    "{measure}: no section starts there"
                )));
            }
            let change = Change {
                kind: ChangeKind::LineRules {
                    previous: inner.line_rules,
                    previous_views: inner.view_line_rules.clone(),
                    previous_hand: inner.hand_lines.clone(),
                },
            };
            set(&mut inner.hand_lines);
            Ok(change)
        })?;
        self.settle_rules(scope, vec![change])
    }

    /// Gives one line of a section a number of bars of its own, or (`None`) takes it back.
    pub fn set_line_bars(
        &mut self,
        scope: LineScope,
        measure: MeasureIndex,
        line: usize,
        bars: Option<u8>,
    ) -> Result<Change, ModelError> {
        let mut lines = self.hand_lines(scope, measure);
        lines.retain(|own| own.0 != line);
        lines.extend(bars.map(|bars| (line, bars)));
        self.set_hand_lines(scope, measure, &lines)
    }

    /// Takes out all rules, of every view, before those kept in the song's notes are read.
    pub fn clear_line_rules(&mut self) {
        let _ = self.edit_metadata(|inner| {
            inner.line_rules = None;
            inner.view_line_rules.clear();
            inner.hand_lines.clear();
            let markers = inner.measure_headers.iter_mut();
            for marker in markers.filter_map(|header| header.marker.as_mut()) {
                marker.line_rules = LineRules::default();
                marker.view_line_rules.clear();
                marker.hand_lines.clear();
            }
            Ok(())
        });
    }

    /// The sections with the rules their lines follow in the view `scope`, in order. What a
    /// view that inherits leaves open for a section follows the song's rules for that section,
    /// then the view's and the song's for all.
    pub fn arranged_sections(&self, scope: LineScope) -> Vec<ArrangedSection> {
        let song = self
            .inner()
            .line_rules
            .filter(|_| self.inherits_lines(scope));
        let whole = self.line_rules(scope).unwrap_or_default();
        let mut sections = Vec::new();
        for index in 0..self.measure_count() {
            let first = MeasureIndex::new(index);
            if index > 0 && self.section_line_rules(scope, first).is_none() {
                continue;
            }
            let own = self.section_line_rules(scope, first).unwrap_or_default();
            // Without rules for the song, what it still has for its sections rests.
            let songs = song.and_then(|_| self.section_line_rules(LineScope::Song, first));
            let order = [
                own,
                songs.unwrap_or_default(),
                whole,
                song.unwrap_or_default(),
            ];
            let bars = order.iter().find_map(|own| own.bars);
            let even_grid = order.iter().find_map(|own| own.even_grid).unwrap_or(false);
            let usual = if even_grid {
                SectionStart::FlowsOn
            } else {
                SectionStart::Line
            };
            sections.push(ArrangedSection {
                first,
                bars: match bars {
                    Some(LineBars::Number(bars)) => Some(bars),
                    Some(LineBars::Auto) | None => None,
                },
                even_grid,
                start: order.iter().find_map(|own| own.start).unwrap_or(usual),
                last: order
                    .iter()
                    .find_map(|own| own.last)
                    .unwrap_or(LastLine::Auto),
                hand: self.hand_lines(scope, first),
            });
        }
        sections
    }
}

/// The names of the values, as the commands and the song's notes write them.
pub mod line_rule_ids {
    use gscore_gp::{LastLine, LineBars, SectionStart};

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

    /// Every way with a last line and its name.
    pub const LASTS: [(LastLine, &str); 4] = [
        (LastLine::Auto, "auto"),
        (LastLine::Stretch, "stretch"),
        (LastLine::Join, "join"),
        (LastLine::Short, "short"),
    ];

    pub fn last_id(last: LastLine) -> &'static str {
        let mut known = LASTS.iter();
        known.find(|own| own.0 == last).map_or("", |own| own.1)
    }

    pub fn last_of(id: &str) -> Option<LastLine> {
        LASTS.iter().find(|own| own.1 == id).map(|own| own.0)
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
