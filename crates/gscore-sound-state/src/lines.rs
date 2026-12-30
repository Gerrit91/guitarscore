//! The layout arranger's rules in the song's block, and finding their sections again: by
//! name, as another program may have put bars in before them.

use gscore_model::line_rule_ids::{bars_id, bars_of, last_id, last_of, start_id, start_of};
use gscore_model::{LineBase, LineRules, LineScope, MeasureIndex, Song, TrackIndex};
use serde::{Deserialize, Serialize};

use crate::state::{TrackIdentity, match_tracks};

/// The rules of the song's lines and its sections' own, and those of single views.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinesState {
    /// `None`: nobody has set any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<RulesState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionLines>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewLines>,
}

/// The rules of one view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewLines {
    pub view: LinesOf,
    #[serde(default)]
    pub rules: RulesState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionLines>,
}

/// The view that rules belong to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinesOf {
    /// All tracks together, which have the song's rules now: read, but not used.
    All,
    /// A track alone.
    Track {
        track: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        identity: Option<TrackIdentity>,
    },
    /// The score view of this name.
    View(String),
}

impl LinesOf {
    fn is(&self, other: &LinesOf) -> bool {
        match (self, other) {
            (LinesOf::Track { track, .. }, LinesOf::Track { track: other, .. }) => track == other,
            _ => self == other,
        }
    }

    /// What a person calls it.
    fn name(&self) -> String {
        match self {
            LinesOf::All => "all tracks".to_owned(),
            LinesOf::Track { track, identity } => match identity {
                Some(own) if !own.name.trim().is_empty() => own.name.trim().to_owned(),
                _ => format!("track {}", track.saturating_add(1)),
            },
            LinesOf::View(name) => name.clone(),
        }
    }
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

/// What a view's lines are based on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasedOn {
    /// Nothing: they are automatic.
    Auto,
    /// All tracks.
    Song,
    /// The score view of this name.
    View(String),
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// In the rules of a view: whose hold where it has none, if not the usual's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<BasedOn>,
    /// Lines (from 1) with a number of bars of their own. In the rules of a whole song or view,
    /// those before the first section.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_hand: Vec<(usize, u8)>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl RulesState {
    fn of(rules: LineRules, hand: Vec<(usize, u8)>) -> Self {
        RulesState {
            bars: rules.bars.map(bars_id),
            even: rules.even_grid,
            start: rules.start.map(|start| start_id(start).to_owned()),
            last: rules.last.map(|last| last_id(last).to_owned()),
            based_on: None,
            by_hand: hand
                .into_iter()
                .map(|(line, bars)| (line.saturating_add(1), bars))
                .collect(),
        }
    }

    fn hand(&self) -> Vec<(usize, u8)> {
        let own = self.by_hand.iter();
        own.filter_map(|(line, bars)| Some((line.checked_sub(1)?, *bars)))
            .collect()
    }

    /// The rules; a value this version does not know is left open.
    fn rules(&self) -> LineRules {
        LineRules {
            bars: self.bars.as_deref().and_then(bars_of),
            even_grid: self.even,
            start: self.start.as_deref().and_then(start_of),
            last: self.last.as_deref().and_then(last_of),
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

/// The rules `scope` has for the sections of `song`. Sections without any are left out.
fn sections_of(song: &Song, scope: LineScope) -> Vec<SectionLines> {
    let own = sections(song).into_iter().filter_map(|(at, name, nth)| {
        let rules = song.section_line_rules(scope, at)?;
        let hand = song.hand_lines(scope, at);
        (rules != LineRules::default() || !hand.is_empty()).then(|| SectionLines {
            name,
            nth,
            bar: at.get(),
            rules: RulesState::of(rules, hand),
        })
    });
    own.collect()
}

/// The rules of the whole song or a view, with the lines set by hand before the first section.
fn whole_of(song: &Song, scope: LineScope) -> Option<RulesState> {
    let first = MeasureIndex::new(0);
    let hand = match song.section(first) {
        Some(_) => Vec::new(),
        None => song.hand_lines(scope, first),
    };
    // The usual base is not written.
    let based_on = match (scope, song.line_base(scope)) {
        (LineScope::Song, _)
        | (LineScope::Track(_), LineBase::Auto)
        | (LineScope::View(_), LineBase::Song) => None,
        (_, LineBase::Auto) => Some(BasedOn::Auto),
        (_, LineBase::Song) => Some(BasedOn::Song),
        (_, LineBase::View(view)) => {
            let views = song.score_views();
            views.get(view).map(|view| BasedOn::View(view.name.clone()))
        }
    };
    let rules = song.line_rules(scope);
    if rules.is_none() && based_on.is_none() {
        return None;
    }
    Some(RulesState {
        based_on,
        ..RulesState::of(rules.unwrap_or_default(), hand)
    })
}

/// Puts the rules of `scope` into `song`. A section is the one of its name and number, or
/// else the one at its bar (renamed); one that is gone takes its rules with it.
fn apply(song: &mut Song, scope: LineScope, rules: &RulesState, own: &[SectionLines]) {
    let _ = song.set_line_rules(scope, Some(rules.rules()));
    let first = MeasureIndex::new(0);
    if song.section(first).is_none() && !rules.by_hand.is_empty() {
        let _ = song.set_hand_lines(scope, first, &rules.hand());
    }
    let there = sections(song);
    for state in own {
        let named = |place: &&(MeasureIndex, String, usize)| place.1 == state.name;
        let found = there
            .iter()
            .find(|place| named(place) && place.2 == state.nth)
            .or_else(|| {
                // A name of another entry belongs to that one.
                let taken = |name: &str| own.iter().any(|other| other.name == name);
                let mut at_bar = there.iter().filter(|place| place.0.get() == state.bar);
                at_bar.find(|place| !taken(&place.1))
            });
        if let Some((at, ..)) = found {
            let _ = song.set_section_line_rules(scope, *at, state.rules.rules());
            if !state.rules.by_hand.is_empty() {
                let _ = song.set_hand_lines(scope, *at, &state.rules.hand());
            }
        }
    }
}

/// The rules of one view on one side of a merge.
type Side<'a> = Option<(&'a RulesState, &'a [SectionLines])>;

/// The rules of one view merged: those for the whole song and each section's by themselves.
/// `pick` chooses between the three, by the section's name (`None`: the whole song).
fn merged_view(
    sides: [Side<'_>; 3],
    mut pick: impl FnMut(Option<&str>, [Option<RulesState>; 3]) -> Option<RulesState>,
) -> Option<(RulesState, Vec<SectionLines>)> {
    let whole = pick(None, sides.map(|side| side.map(|own| own.0.clone())))?;
    let mut sections: Vec<SectionLines> = Vec::new();
    for section in sides.into_iter().rev().flatten().flat_map(|own| own.1) {
        let same = |own: &&SectionLines| own.name == section.name && own.nth == section.nth;
        if sections.iter().any(|own| same(&own)) {
            continue;
        }
        let own = |side: Side<'_>| {
            let found = side.and_then(|side| side.1.iter().find(same));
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
    Some((whole, sections))
}

impl LinesState {
    /// The rules of `song`, if it has any.
    pub fn of_song(song: &Song) -> Option<LinesState> {
        let whole = whole_of(song, LineScope::Song);
        let names = song.score_views();
        let views = song.line_views().filter_map(|scope| {
            let rules = whole_of(song, scope)?;
            let view = match scope {
                LineScope::Song => return None,
                LineScope::Track(track) => LinesOf::Track {
                    track: track.get(),
                    identity: TrackIdentity::of(song, track.get()),
                },
                LineScope::View(view) => LinesOf::View(names.get(view)?.name.clone()),
            };
            Some(ViewLines {
                view,
                rules,
                sections: sections_of(song, scope),
            })
        });
        let views: Vec<ViewLines> = views.collect();
        if whole.is_none() && views.is_empty() {
            return None;
        }
        Some(LinesState {
            sections: match whole {
                Some(_) => sections_of(song, LineScope::Song),
                None => Vec::new(),
            },
            song: whole,
            views,
        })
    }

    /// The same with each track's rules on the track of `song` they belong to, by its number
    /// in `into` after `renumber`. A track that is not there takes its rules with it.
    pub(crate) fn on_tracks_of(
        &self,
        song: &Song,
        into: &Song,
        renumber: impl Fn(usize) -> Option<usize>,
    ) -> LinesState {
        let there: Vec<TrackIdentity> = (0..song.track_count())
            .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
            .collect();
        let entries: Vec<(usize, Option<&TrackIdentity>)> = self
            .views
            .iter()
            .filter_map(|own| match &own.view {
                LinesOf::Track { track, identity } => Some((*track, identity.as_ref())),
                LinesOf::All | LinesOf::View(_) => None,
            })
            .collect();
        let mut found = match_tracks(&entries, &there).into_iter();
        let views = self.views.iter().filter_map(|own| {
            let mut own = own.clone();
            if let LinesOf::Track { track, identity } = &mut own.view {
                *track = found.next().flatten().and_then(&renumber)?;
                // The track can have another name there.
                *identity = TrackIdentity::of(into, *track);
            }
            Some(own)
        });
        LinesState {
            views: views.collect(),
            ..self.clone()
        }
    }

    /// The rules of base, mine and theirs merged, with the tracks numbered alike: each view's
    /// by themselves. `pick` chooses between the three, by what they are for.
    pub(crate) fn merged(
        sides: [Option<&LinesState>; 3],
        mut pick: impl FnMut(&str, [Option<RulesState>; 3]) -> Option<RulesState>,
    ) -> Option<LinesState> {
        let place = |view: Option<&LinesOf>, section: Option<&str>| {
            let mut place = "Layout".to_owned();
            if let Some(view) = view {
                place.push_str(&format!(", {}", view.name()));
            }
            if let Some(section) = section {
                place.push_str(&format!(", section \"{section}\""));
            }
            place
        };
        let whole = sides.map(|side| {
            let side = side?;
            Some((side.song.as_ref()?, side.sections.as_slice()))
        });
        let whole = merged_view(whole, |section, own| pick(&place(None, section), own));
        let mut views: Vec<ViewLines> = Vec::new();
        let mut seen: Vec<&LinesOf> = Vec::new();
        for ViewLines { view, .. } in sides.into_iter().flatten().flat_map(|own| &own.views) {
            if seen.iter().any(|own| own.is(view)) {
                continue;
            }
            seen.push(view);
            let own = sides.map(|side| {
                let found = side?.views.iter().find(|own| own.view.is(view))?;
                Some((&found.rules, found.sections.as_slice()))
            });
            let merged = merged_view(own, |section, own| pick(&place(Some(view), section), own));
            if let Some((rules, sections)) = merged {
                views.push(ViewLines {
                    view: view.clone(),
                    rules,
                    sections,
                });
            }
        }
        if whole.is_none() && views.is_empty() {
            return None;
        }
        let (song, sections) = whole.unzip();
        Some(LinesState {
            song,
            sections: sections.unwrap_or_default(),
            views,
        })
    }

    /// Puts the rules into `song`, whose score views are there already.
    pub(crate) fn apply(&self, song: &mut Song) {
        if let Some(rules) = &self.song {
            apply(song, LineScope::Song, rules, &self.sections);
        }
        let names = song.score_views();
        for own in self.on_tracks_of(song, song, Some).views {
            let scope = match &own.view {
                LinesOf::All => continue,
                LinesOf::Track { track, .. } => LineScope::Track(TrackIndex::new(*track)),
                LinesOf::View(name) => {
                    let Some(view) = names.iter().position(|view| view.name == *name) else {
                        continue;
                    };
                    LineScope::View(view)
                }
            };
            apply(song, scope, &own.rules, &own.sections);
            let base = match &own.rules.based_on {
                None => continue,
                Some(BasedOn::Auto) => LineBase::Auto,
                Some(BasedOn::Song) => LineBase::Song,
                Some(BasedOn::View(name)) => {
                    let Some(view) = names.iter().position(|view| view.name == *name) else {
                        continue;
                    };
                    LineBase::View(view)
                }
            };
            // Two sides of a merge may have based two views on each other: the first counts.
            let _ = song.set_line_base(scope, base);
        }
    }
}
