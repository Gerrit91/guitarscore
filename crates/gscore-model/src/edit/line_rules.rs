//! The layout arranger: rules for how many bars the lines hold, for the song and for each of
//! its sections. The lines are worked out from them when the song is laid out, so they still
//! hold after bars were added or deleted.

use gscore_gp::{HandLine, LastLine, LineBars, LineRules, LineSource, LineView, SectionStart};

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

/// What the lines of a view are based on: whose rules hold where it has none of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineBase {
    /// Nobody's: they are automatic. The usual for a track alone, which has other needs than
    /// several together.
    Auto,
    /// Those of all tracks. The usual for a score view.
    Song,
    /// Those of a score view, by its place, and what that one is based on.
    View(usize),
}

/// The rules of `inner`, to put them back.
pub(super) fn rules_before(inner: &gscore_gp::Song) -> Change {
    Change {
        kind: ChangeKind::LineRules {
            previous: inner.line_rules,
            previous_views: inner.view_line_rules.clone(),
            previous_sources: inner.view_line_sources.clone(),
            previous_hand: inner.hand_lines.clone(),
        },
    }
}

/// `own` with what it leaves open as `base` has it.
fn filled(own: LineRules, base: LineRules) -> LineRules {
    LineRules {
        bars: own.bars.or(base.bars),
        even_grid: own.even_grid.or(base.even_grid),
        start: own.start.or(base.start),
        last: own.last.or(base.last),
    }
}

/// Where `view` takes rules from unless it is told otherwise.
fn usual_source(view: LineView) -> LineSource {
    match view {
        LineView::Track(_) => LineSource::Auto,
        LineView::View(_) => LineSource::Song,
    }
}

fn source_of(inner: &gscore_gp::Song, view: LineView) -> LineSource {
    let mut told = inner.view_line_sources.iter();
    let told = told.find(|own| own.0 == view);
    told.map_or_else(|| usual_source(view), |own| own.1)
}

fn set_source(inner: &mut gscore_gp::Song, view: LineView, source: LineSource) {
    inner.view_line_sources.retain(|own| own.0 != view);
    if source != usual_source(view) {
        inner.view_line_sources.push((view, source));
    }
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
    /// any: all is as in what it is based on then.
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

    /// What the lines of `scope` are based on. The song's are on nothing.
    pub fn line_base(&self, scope: LineScope) -> LineBase {
        let view = match (self.line_view(scope), scope) {
            (Ok(Some(view)), _) => view,
            // A score view that is gone looks like all tracks.
            (Err(_), LineScope::View(_)) => return LineBase::Song,
            _ => return LineBase::Auto,
        };
        match source_of(self.inner(), view) {
            LineSource::Auto => LineBase::Auto,
            LineSource::Song => LineBase::Song,
            LineSource::View(key) => {
                let place = self.score_views.iter().position(|own| own.key == key);
                place.map_or(LineBase::Song, LineBase::View)
            }
        }
    }

    /// Whose rules hold where `scope` has none, the nearest first.
    pub fn line_bases(&self, scope: LineScope) -> Vec<LineScope> {
        let mut found = Vec::new();
        let mut at = scope;
        loop {
            at = match self.line_base(at) {
                LineBase::Auto => return found,
                LineBase::Song => LineScope::Song,
                LineBase::View(view) => LineScope::View(view),
            };
            if at == scope || found.contains(&at) {
                return found;
            }
            found.push(at);
        }
    }

    /// Bases the lines of `scope` on others. Its own rules stay. A view cannot be based on
    /// itself, also not by way of others.
    pub fn set_line_base(
        &mut self,
        scope: LineScope,
        base: LineBase,
    ) -> Result<Change, ModelError> {
        let view = self.line_view(scope)?.ok_or_else(|| {
            ModelError::Invalid("the layout of all tracks is based on nothing".to_owned())
        })?;
        let source = match base {
            LineBase::Auto => LineSource::Auto,
            LineBase::Song => LineSource::Song,
            LineBase::View(place) => {
                let on = LineScope::View(place);
                let Some(LineView::View(key)) = self.line_view(on)? else {
                    return Err(ModelError::Invalid("no score view".to_owned()));
                };
                if on == scope || self.line_bases(on).contains(&scope) {
                    return Err(ModelError::Invalid(
                        "a view cannot be based on itself".to_owned(),
                    ));
                }
                LineSource::View(key)
            }
        };
        self.edit_metadata(|inner| {
            let change = rules_before(inner);
            set_source(inner, view, source);
            Ok(change)
        })
    }

    /// Before the score views with the keys `gone` are taken out: what is based on one gets its
    /// rules and its base, so that its lines stay as they are.
    pub(super) fn keep_lines_based_on(&mut self, gone: &[u64]) -> Result<Vec<Change>, ModelError> {
        let mut changes = Vec::new();
        for &key in gone {
            let base = LineView::View(key);
            let sources = &self.inner().view_line_sources;
            let on_it = sources.iter().filter(|own| own.1 == LineSource::View(key));
            let views: Vec<LineView> = on_it.map(|own| own.0).collect();
            if views.is_empty() {
                continue;
            }
            changes.push(self.edit_metadata(|inner| {
                let change = rules_before(inner);
                let source = source_of(inner, base);
                let whole = of_view(&inner.view_line_rules, base).unwrap_or_default();
                for &view in &views {
                    set_source(inner, view, source);
                    let own = of_view(&inner.view_line_rules, view).unwrap_or_default();
                    set_of_view(&mut inner.view_line_rules, view, Some(filled(own, whole)));
                }
                Ok::<_, ModelError>(change)
            })?);
            self.edit_headers(|inner| {
                for (index, header) in inner.measure_headers.iter_mut().enumerate() {
                    let Some(marker) = header.marker.as_mut() else {
                        continue;
                    };
                    let Some(rules) = of_view(&marker.view_line_rules, base) else {
                        continue;
                    };
                    let previous = Some(marker.clone());
                    for &view in &views {
                        let own = of_view(&marker.view_line_rules, view).unwrap_or_default();
                        set_of_view(&mut marker.view_line_rules, view, Some(filled(own, rules)));
                    }
                    changes.push(Change {
                        kind: ChangeKind::Section {
                            measure: MeasureIndex::new(index),
                            previous,
                        },
                    });
                }
                Ok::<_, ModelError>(())
            })?;
            for view in views {
                let mut scopes = self.line_views();
                let scope = scopes.find(|&own| self.line_view(own).ok() == Some(Some(view)));
                if let Some(scope) = scope {
                    changes.push(self.settle_rules(scope, Vec::new())?);
                }
            }
        }
        Ok(changes)
    }

    /// Whether anything is set for `scope`: a rule, for all or for a section, or a line by
    /// hand.
    pub fn has_own_lines(&self, scope: LineScope) -> bool {
        let sets = |rules: LineRules| rules != LineRules::default();
        self.line_rules(scope).is_some_and(sets)
            || (0..self.measure_count()).map(MeasureIndex::new).any(|at| {
                self.section_line_rules(scope, at).is_some_and(sets)
                    || !self.hand_lines(scope, at).is_empty()
            })
    }

    /// Sets the rules of the song's lines or a view's own. With `None` nothing is set for it
    /// any more, neither for its sections nor by hand: all is as in what it is based on.
    pub fn set_line_rules(
        &mut self,
        scope: LineScope,
        rules: Option<LineRules>,
    ) -> Result<Change, ModelError> {
        if let Some(rules) = &rules {
            check(rules)?;
        }
        let view = self.line_view(scope)?;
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
            let change = rules_before(inner);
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
            let change = rules_before(inner);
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
            inner.view_line_sources.clear();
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
    /// view leaves open for a section follows what its [bases](Song::line_bases) have for that
    /// section, then the view's rules for all and those of its bases.
    pub fn arranged_sections(&self, scope: LineScope) -> Vec<ArrangedSection> {
        let mut scopes = vec![scope];
        scopes.extend(self.line_bases(scope));
        // Without rules for the song, what it still has for its sections rests.
        let rests = |own: &LineScope| *own == LineScope::Song && self.inner().line_rules.is_none();
        let wholes: Vec<LineRules> = scopes
            .iter()
            .filter_map(|&own| self.line_rules(own))
            .collect();
        let mut sections = Vec::new();
        for index in 0..self.measure_count() {
            let first = MeasureIndex::new(index);
            if index > 0 && self.section_line_rules(scope, first).is_none() {
                continue;
            }
            let told = scopes.iter().filter(|own| **own == scope || !rests(own));
            let mut order: Vec<LineRules> = told
                .filter_map(|&own| self.section_line_rules(own, first))
                .collect();
            order.extend(&wholes);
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
