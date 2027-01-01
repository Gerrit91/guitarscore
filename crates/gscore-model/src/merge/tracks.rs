//! Track sequence planning and per-track merging (fields, channels, and measures from the
//! merged bar sequence).

use std::borrow::Cow;

use gscore_gp as gp;

use super::bars::{self, BarItem};
use super::{Choice, ConflictInfo, ConflictKind, Resolver, TrackOrigin, detail_pair};
use crate::Song;
use crate::diff::{SongDiff, TrackDiff};

/// One merged track and where it came from.
pub(super) struct TrackItem {
    pub origin: TrackOrigin,
}

/// How a side's tracks align to base tracks.
struct SideTracks {
    map: Vec<Option<usize>>,
    inserted: Vec<Vec<usize>>,
}

fn side_tracks(diff: &SongDiff, base_count: usize) -> SideTracks {
    let mut map = vec![None; base_count];
    let mut inserted = vec![Vec::new(); base_count.saturating_add(1)];
    let mut next = 0_usize;
    for track in &diff.tracks {
        match track {
            TrackDiff::Matched { old, new, .. } => {
                if let Some(slot) = map.get_mut(*old) {
                    *slot = Some(*new);
                }
                next = next.max(old.saturating_add(1));
            }
            TrackDiff::Removed { old, .. } => {
                next = next.max(old.saturating_add(1));
            }
            TrackDiff::Added { new, .. } => {
                if let Some(slot) = inserted.get_mut(next.min(base_count)) {
                    slot.push(*new);
                }
            }
        }
    }
    SideTracks { map, inserted }
}

fn base_track_changed(diff: &SongDiff, base_track: usize) -> bool {
    diff.tracks.iter().any(|track| match track {
        TrackDiff::Matched {
            old,
            renamed,
            fields,
            sound_changes,
            bars,
            ..
        } if *old == base_track => {
            renamed.is_some() || !fields.is_empty() || !sound_changes.is_empty() || !bars.is_empty()
        }
        _ => false,
    })
}

/// Whether a matched track's bar at `base_bar` has a rhythm change on that side.
fn rhythm_changed(diff: &SongDiff, base_track: usize, base_bar: usize) -> bool {
    diff.tracks.iter().any(|track| match track {
        TrackDiff::Matched { old, bars, .. } if *old == base_track => bars
            .iter()
            .find(|bar| bar.old == Some(base_bar))
            .is_some_and(|bar| bar.rhythm_changed),
        _ => false,
    })
}

/// A track without its measures, for comparing two added tracks or staff lists.
fn track_meta(mut track: gp::Track) -> gp::Track {
    track.measures.clear();
    for staff in &mut track.staves {
        staff.measures.clear();
    }
    track.channel_index = 0;
    track.number = 0;
    track.session_key = 0;
    track
}

/// Whether two added tracks are the same: their settings and their music.
fn same_track(one: &gp::Track, other: &gp::Track) -> bool {
    let music = |track: &gp::Track| -> Vec<Vec<gp::Measure>> {
        std::iter::once(&track.measures)
            .chain(track.staves.iter().map(|staff| &staff.measures))
            .map(|bars| bars.iter().cloned().map(bars::measure_body).collect())
            .collect()
    };
    track_meta(one.clone()) == track_meta(other.clone()) && music(one) == music(other)
}

fn staves_meta(staves: &[gp::Staff]) -> Vec<gp::Staff> {
    staves
        .iter()
        .cloned()
        .map(|mut staff| {
            staff.measures.clear();
            staff
        })
        .collect()
}

/// Plans the merged track list, recording conflicts for tracks put in another order on
/// both sides, removed on one side and changed on the other, or added differently at the
/// same place.
pub(super) fn plan_tracks(
    resolver: &mut Resolver<'_>,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    mine_diff: &SongDiff,
    theirs_diff: &SongDiff,
) -> Vec<TrackItem> {
    let mut found = found_tracks(mine_diff, theirs_diff, base.track_count());
    let order = decide_order(resolver, &found, mine, theirs);
    put_in_order(&mut found, order);
    let mut out: Vec<TrackItem> = Vec::new();
    for origin in found {
        let mut place = TrackPlace {
            resolver,
            mine,
            theirs,
            at: out.len(),
        };
        let kept = match (origin.base, origin.mine, origin.theirs) {
            (None, Some(m), Some(t)) => Some(place.both_added(m, t)),
            // Two songs alone: a track only theirs has is a question.
            (None, None, Some(t)) if place.resolver.two_way => place.only_theirs(origin, t),
            (Some(_), Some(m), None) if place.resolver.two_way => place.only_mine(origin, m),
            (Some(track), None, Some(t)) => {
                place.removed_here(origin, t, base_track_changed(theirs_diff, track))
            }
            (Some(track), Some(m), None) => {
                place.removed_there(origin, m, base_track_changed(mine_diff, track))
            }
            _ => Some(origin),
        };
        out.extend(kept.map(|origin| TrackItem { origin }));
    }
    out
}

/// Every track of the original and those each side added. Tracks both sides added at the
/// same place are one entry.
fn found_tracks(
    mine_diff: &SongDiff,
    theirs_diff: &SongDiff,
    base_count: usize,
) -> Vec<TrackOrigin> {
    let mine = side_tracks(mine_diff, base_count);
    let theirs = side_tracks(theirs_diff, base_count);
    let mut found = Vec::new();
    for gap in 0..=base_count {
        let added = |side: &SideTracks| side.inserted.get(gap).cloned().unwrap_or_default();
        let (m, t) = (added(&mine), added(&theirs));
        for offset in 0..m.len().max(t.len()) {
            found.push(TrackOrigin {
                base: None,
                mine: m.get(offset).copied(),
                theirs: t.get(offset).copied(),
            });
        }
        let track = |side: &SideTracks| side.map.get(gap).copied().flatten();
        let origin = TrackOrigin {
            base: Some(gap),
            mine: track(&mine),
            theirs: track(&theirs),
        };
        if origin.mine.is_some() || origin.theirs.is_some() {
            found.push(origin);
        }
    }
    found
}

/// A track's place on `side`.
fn on_side(origin: &TrackOrigin, side: Choice) -> Option<usize> {
    match side {
        Choice::Mine => origin.mine,
        Choice::Theirs => origin.theirs,
    }
}

/// Whose order the tracks get: that of the side that moved any, a question when both did.
fn decide_order(
    resolver: &mut Resolver<'_>,
    found: &[TrackOrigin],
    mine: &Song,
    theirs: &Song,
) -> Choice {
    // The original's tracks, as one side has them in its own order.
    let order = |side: Choice, both: bool| -> Vec<Option<usize>> {
        let mut tracks: Vec<&TrackOrigin> = found
            .iter()
            .filter(|origin| origin.base.is_some() && on_side(origin, side).is_some())
            .filter(|origin| !both || (origin.mine.is_some() && origin.theirs.is_some()))
            .collect();
        tracks.sort_by_key(|origin| on_side(origin, side));
        tracks.iter().map(|origin| origin.base).collect()
    };
    let moved = |side: Choice| !order(side, false).is_sorted();
    if !moved(Choice::Theirs) || order(Choice::Mine, true) == order(Choice::Theirs, true) {
        return Choice::Mine;
    }
    if !resolver.two_way && !moved(Choice::Mine) {
        return Choice::Theirs;
    }
    let names = |song: &Song| -> String {
        let names: Vec<String> = song.tracks().map(|track| track.name().to_owned()).collect();
        names.join("\n")
    };
    resolver.decide_values(
        ConflictInfo {
            kind: ConflictKind::TrackStructure,
            location: "Order of the tracks".to_owned(),
            detail: "mine and theirs have the tracks in another order".to_owned(),
            bar: None,
            track: None,
            voice: None,
            beat: None,
        },
        (names(mine), names(theirs)),
    )
}

/// Puts the tracks in the order `side` has them, each track only the other side has behind
/// the one it follows there.
fn put_in_order(found: &mut Vec<TrackOrigin>, side: Choice) {
    let other = match side {
        Choice::Mine => Choice::Theirs,
        Choice::Theirs => Choice::Mine,
    };
    let (mut ordered, mut rest): (Vec<TrackOrigin>, Vec<TrackOrigin>) = found
        .drain(..)
        .partition(|origin| on_side(origin, side).is_some());
    ordered.sort_by_key(|origin| on_side(origin, side));
    rest.sort_by_key(|origin| on_side(origin, other));
    for origin in rest {
        let place = on_side(&origin, other);
        let before = ordered
            .iter()
            .enumerate()
            .filter(|(_, track)| on_side(track, other).is_some_and(|at| Some(at) < place))
            .max_by_key(|(_, track)| on_side(track, other))
            .map_or(0, |(index, _)| index.saturating_add(1));
        // Tracks `side` added at the same place come first.
        let added = ordered
            .iter()
            .skip(before)
            .take_while(|track| on_side(track, other).is_none())
            .count();
        ordered.insert(before.saturating_add(added), origin);
    }
    *found = ordered;
}

/// The question about one track, which would be number `at` of the merged song.
struct TrackPlace<'a, 'b> {
    resolver: &'a mut Resolver<'b>,
    mine: &'a Song,
    theirs: &'a Song,
    at: usize,
}

impl TrackPlace<'_, '_> {
    /// Asks which side's version to take: mine's track `mine` or theirs' track `theirs`.
    fn ask(
        &mut self,
        what: &str,
        detail: String,
        mine: Option<usize>,
        theirs: Option<usize>,
    ) -> Choice {
        let value = |song: &Song, track: Option<usize>| {
            super::readable::track_value(track.and_then(|track| song.inner().tracks.get(track)))
        };
        let values = (value(self.mine, mine), value(self.theirs, theirs));
        self.resolver.decide_values(
            ConflictInfo {
                kind: ConflictKind::TrackStructure,
                location: format!("Track {}: {what}", self.at.saturating_add(1)),
                detail,
                bar: None,
                track: Some(self.at),
                voice: None,
                beat: None,
            },
            values,
        )
    }

    fn name(song: &Song, track: usize) -> String {
        let track = song.inner().tracks.get(track);
        track.map_or_else(String::new, |track| track.name.clone())
    }

    fn both_added(&mut self, m: usize, t: usize) -> TrackOrigin {
        let tracks = |song: &Song, track: usize| song.inner().tracks.get(track).cloned();
        let same = tracks(self.mine, m)
            .zip(tracks(self.theirs, t))
            .is_some_and(|(mine, theirs)| same_track(&mine, &theirs));
        let detail = format!(
            "mine: {:?}; theirs: {:?}",
            Self::name(self.mine, m),
            Self::name(self.theirs, t)
        );
        let what = "both sides added different tracks";
        if same || self.ask(what, detail, Some(m), Some(t)) == Choice::Mine {
            TrackOrigin {
                mine: Some(m),
                ..TrackOrigin::default()
            }
        } else {
            TrackOrigin {
                theirs: Some(t),
                ..TrackOrigin::default()
            }
        }
    }

    fn only_theirs(&mut self, origin: TrackOrigin, t: usize) -> Option<TrackOrigin> {
        let name = Self::name(self.theirs, t);
        let detail = format!("mine removed the track {name:?}; theirs still has it");
        (self.ask("removed in mine", detail, None, Some(t)) == Choice::Theirs).then_some(origin)
    }

    fn only_mine(&mut self, origin: TrackOrigin, m: usize) -> Option<TrackOrigin> {
        let name = Self::name(self.mine, m);
        let detail = format!("mine added the track {name:?}; theirs does not have it");
        (self.ask("added in mine", detail, Some(m), None) == Choice::Mine).then_some(origin)
    }

    /// Mine deleted the track: it is gone unless theirs `changed` it and is chosen.
    fn removed_here(
        &mut self,
        origin: TrackOrigin,
        t: usize,
        changed: bool,
    ) -> Option<TrackOrigin> {
        let what = "removed on mine, changed on theirs";
        let detail = "mine deleted this track; theirs changed it".to_owned();
        (changed && self.ask(what, detail, None, Some(t)) == Choice::Theirs).then_some(origin)
    }

    /// Theirs deleted the track: it is gone unless mine `changed` it and is chosen.
    fn removed_there(
        &mut self,
        origin: TrackOrigin,
        m: usize,
        changed: bool,
    ) -> Option<TrackOrigin> {
        let what = "changed on mine, removed on theirs";
        let detail = "theirs deleted this track; mine changed it".to_owned();
        (changed && self.ask(what, detail, Some(m), None) == Choice::Mine).then_some(origin)
    }
}

macro_rules! merge_track_field {
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $track:expr) => {
        merge_track_field!(
            $resolver,
            $base,
            $mine,
            $theirs,
            $out,
            $field,
            $track,
            super::readable::readable_value
        )
    };
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $track:expr, $render:expr) => {{
        let value = $resolver.pick_rendered(
            &$base.$field,
            &$mine.$field,
            &$theirs.$field,
            || ConflictInfo {
                kind: ConflictKind::TrackField,
                location: format!(
                    "Track {}: {}",
                    $track.saturating_add(1),
                    crate::merge::field_label(stringify!($field))
                ),
                detail: String::new(),
                bar: None,
                track: Some($track),
                voice: None,
                beat: None,
            },
            detail_pair,
            $render,
        );
        $out.$field = value;
    }};
}

/// What a mixer value is called, as in the diff and the mixer.
fn channel_label(field: &str) -> &str {
    match field {
        "balance" => "pan",
        "channel" => "MIDI channel",
        "effect_channel" => "second MIDI channel",
        "instrument" => "MIDI channel program",
        "bank" => "MIDI bank",
        other => other,
    }
}

/// Guitar Pro's channel strip, compared without the volume and pan it repeats: the track's
/// own, each a choice of its own, are written into it by a save.
fn merge_channel_strip(
    resolver: &mut Resolver<'_>,
    merged_track: usize,
    [base, mine, theirs]: [&Option<String>; 3],
) -> Option<String> {
    let own = |strip: &Option<String>| strip.as_deref().map(gp::channel_strip_without_mixer);
    let (base, mine_own, theirs_own) = (own(base), own(mine), own(theirs));
    let raw = |value: &Option<String>| if *value == mine_own { mine } else { theirs };
    let picked = resolver.pick_rendered(
        &base,
        &mine_own,
        &theirs_own,
        || ConflictInfo {
            kind: ConflictKind::TrackField,
            location: format!(
                "Track {}: {}",
                merged_track.saturating_add(1),
                crate::merge::field_label("gpif_channel_strip")
            ),
            detail: String::new(),
            bar: None,
            track: Some(merged_track),
            voice: None,
            beat: None,
        },
        detail_pair,
        |value| super::readable::readable_value(raw(value)),
    );
    raw(&picked).clone()
}

fn merge_channel(
    resolver: &mut Resolver<'_>,
    merged_track: usize,
    base: &gp::MidiChannel,
    mine: &gp::MidiChannel,
    theirs: &gp::MidiChannel,
) -> gp::MidiChannel {
    let mut out = *mine;
    macro_rules! merge_chan_field {
        ($field:ident) => {{
            let value = resolver.pick_described(
                &base.$field,
                &mine.$field,
                &theirs.$field,
                || ConflictInfo {
                    kind: ConflictKind::TrackField,
                    location: format!(
                        "Track {}: {}",
                        merged_track.saturating_add(1),
                        channel_label(stringify!($field))
                    ),
                    detail: String::new(),
                    bar: None,
                    track: Some(merged_track),
                    voice: None,
                    beat: None,
                },
                detail_pair,
            );
            out.$field = value;
        }};
    }
    merge_chan_field!(channel);
    merge_chan_field!(effect_channel);
    merge_chan_field!(instrument);
    merge_chan_field!(volume);
    merge_chan_field!(balance);
    merge_chan_field!(chorus);
    merge_chan_field!(reverb);
    merge_chan_field!(phaser);
    merge_chan_field!(tremolo);
    merge_chan_field!(bank);
    out
}

fn measure_at(track: &gp::Track, staff: usize, measure: usize) -> Option<&gp::Measure> {
    if staff == 0 {
        track.measures.get(measure)
    } else {
        track
            .staves
            .get(staff.saturating_sub(1))
            .and_then(|s| s.measures.get(measure))
    }
}

/// Which of its tuning's fields a lower staff shares with its track. As when the tuning is
/// edited, a staff with the track's strings goes with them (a guitar on a grand staff); one with
/// strings of its own, as a keyboard's, does not.
#[derive(Clone, Copy)]
struct Shared {
    strings: bool,
    has_tuning: bool,
    label: bool,
    capo: bool,
}

impl Shared {
    fn of(track: &gp::Track, staff: &gp::Staff) -> Self {
        let strings = staff.strings == track.strings;
        Shared {
            strings,
            has_tuning: strings && staff.has_tuning == track.has_tuning,
            label: strings && staff.tuning_label == track.tuning_label,
            capo: staff.offset == track.offset,
        }
    }

    fn and(self, other: Self) -> Self {
        Shared {
            strings: self.strings && other.strings,
            has_tuning: self.has_tuning && other.has_tuning,
            label: self.label && other.label,
            capo: self.capo && other.capo,
        }
    }

    /// Gives `staff` what it shares with the merged track.
    fn follow(self, staff: &mut gp::Staff, merged: &gp::Track) {
        if self.strings {
            staff.strings.clone_from(&merged.strings);
        }
        if self.has_tuning {
            staff.has_tuning = merged.has_tuning;
        }
        if self.label {
            staff.tuning_label.clone_from(&merged.tuning_label);
        }
        if self.capo {
            staff.offset = merged.offset;
        }
    }
}

/// The lower staves without their bars; `merged` is the track, its own fields merged already.
fn merged_staves(
    resolver: &mut Resolver<'_>,
    merged_track: usize,
    merged: &gp::Track,
    base: &gp::Track,
    mine: &gp::Track,
    theirs: &gp::Track,
) -> Vec<gp::Staff> {
    let base_meta = staves_meta(&base.staves);
    let mine_meta = staves_meta(&mine.staves);
    let theirs_meta = staves_meta(&theirs.staves);
    if base_meta.len() == mine_meta.len() && base_meta.len() == theirs_meta.len() {
        let mut out = Vec::with_capacity(mine_meta.len());
        for ((base_staff, mine_staff), theirs_staff) in
            base_meta.iter().zip(&mine_meta).zip(&theirs_meta)
        {
            let mut staff = mine_staff.clone();
            let shared = Shared::of(base, base_staff)
                .and(Shared::of(mine, mine_staff))
                .and(Shared::of(theirs, theirs_staff));
            macro_rules! merge_staff_field {
                ($field:ident) => {{
                    let value = resolver.pick_described(
                        &base_staff.$field,
                        &mine_staff.$field,
                        &theirs_staff.$field,
                        || ConflictInfo {
                            kind: ConflictKind::TrackField,
                            location: format!(
                                "Track {}: staff {} {}",
                                merged_track.saturating_add(1),
                                out.len().saturating_add(1),
                                crate::merge::field_label(stringify!($field))
                            ),
                            detail: String::new(),
                            bar: None,
                            track: Some(merged_track),
                            voice: None,
                            beat: None,
                        },
                        detail_pair,
                    );
                    staff.$field = value;
                }};
            }
            // What goes with the track was decided there.
            if !shared.strings {
                merge_staff_field!(strings);
            }
            if !shared.has_tuning {
                merge_staff_field!(has_tuning);
            }
            if !shared.label {
                merge_staff_field!(tuning_label);
            }
            if !shared.capo {
                merge_staff_field!(offset);
            }
            shared.follow(&mut staff, merged);
            merge_staff_field!(fret_count);
            merge_staff_field!(kept);
            staff.measures.clear();
            out.push(staff);
        }
        out
    } else {
        let choice = resolver.auto(&base_meta, &mine_meta, &theirs_meta);
        let choice = choice.unwrap_or_else(|| {
            resolver.decide(ConflictInfo {
                kind: ConflictKind::TrackField,
                location: format!("Track {}: staves", merged_track.saturating_add(1)),
                detail: format!(
                    "mine: {} staff/staves; theirs: {}",
                    mine_meta.len().saturating_add(1),
                    theirs_meta.len().saturating_add(1)
                ),
                bar: None,
                track: Some(merged_track),
                voice: None,
                beat: None,
            })
        });
        let (side, mut chosen) = match choice {
            Choice::Mine => (mine, mine_meta),
            Choice::Theirs => (theirs, theirs_meta),
        };
        for staff in &mut chosen {
            Shared::of(side, staff).follow(staff, merged);
        }
        chosen
    }
}

/// Whether a track's volume and pan changes are heard, each a choice of its own; Guitar Pro
/// keeps both in one list with other names.
fn merge_mix_switches(
    resolver: &mut Resolver<'_>,
    (base, mine, theirs): (&gp::Track, &gp::Track, &gp::Track),
    out: &mut gp::Track,
    track: usize,
) {
    const TARGETS: [gp::MixTarget; 2] = [gp::MixTarget::Volume, gp::MixTarget::Pan];
    let info = |what: &str| ConflictInfo {
        kind: ConflictKind::TrackField,
        location: format!("Track {}: {what}", track.saturating_add(1)),
        detail: String::new(),
        bar: None,
        track: Some(track),
        voice: None,
        beat: None,
    };
    let others = |side: &gp::Track| {
        let mut list = gp::Track {
            gpif_bypassed_automations: side.gpif_bypassed_automations.clone(),
            ..gp::Track::default()
        };
        for target in TARGETS {
            list.switch_mix_points(target, true);
        }
        list.gpif_bypassed_automations
    };
    out.gpif_bypassed_automations = resolver.pick_described(
        &others(base),
        &others(mine),
        &others(theirs),
        || info(&super::field_label("gpif_bypassed_automations")),
        detail_pair,
    );
    for target in TARGETS {
        let on = resolver.pick_rendered(
            &base.plays_mix_points(target),
            &mine.plays_mix_points(target),
            &theirs.plays_mix_points(target),
            || {
                let word = super::readable::mix_word(target);
                info(&format!("{word} changes on or off"))
            },
            |mine, theirs| {
                let value = super::readable::switch_value;
                format!("mine: {}; theirs: {}", value(mine), value(theirs))
            },
            super::readable::switch_value,
        );
        out.switch_mix_points(target, on);
    }
    // A side's own text is kept when it says the same.
    let says = |side: &gp::Track| {
        (
            others(side),
            TARGETS.map(|target| side.plays_mix_points(target)),
        )
    };
    if let Some(side) = [mine, theirs]
        .into_iter()
        .find(|side| says(side) == says(out))
    {
        out.gpif_bypassed_automations
            .clone_from(&side.gpif_bypassed_automations);
    }
}

/// How far the track sounds from its written notes: one question, by what it means. A guitar
/// whose file does not say so is written as one whose file does.
fn merge_written_pitch(
    resolver: &mut Resolver<'_>,
    (base, mine, theirs): (&gp::Track, &gp::Track, &gp::Track),
    out: &mut gp::Track,
    merged_track: usize,
) {
    let pitch = resolver.pick_rendered(
        &base.notation_transposition(),
        &mine.notation_transposition(),
        &theirs.notation_transposition(),
        || ConflictInfo {
            kind: ConflictKind::TrackField,
            location: format!("Track {}: written pitch", merged_track.saturating_add(1)),
            detail: String::new(),
            bar: None,
            track: Some(merged_track),
            voice: None,
            beat: None,
        },
        |mine, theirs| {
            let text = crate::diff::written_pitch_text;
            format!("mine: {}; theirs: {}", text(*mine), text(*theirs))
        },
        |pitch| crate::diff::written_pitch_text(*pitch),
    );
    if out.notation_transposition() != pitch {
        (out.transpose_chromatic, out.transpose_octave) = pitch;
        out.transpose_set = true;
    }
}

/// Merges one track (fields, channel and measures for the merged bar sequence).
#[allow(clippy::too_many_arguments)]
pub(super) fn merge_track(
    resolver: &mut Resolver<'_>,
    merged_track: usize,
    item: &TrackItem,
    bars: &[BarItem],
    headers: &[gp::MeasureHeader],
    base: &Song,
    mine: &Song,
    theirs: &Song,
    mine_diff: &SongDiff,
    theirs_diff: &SongDiff,
    channels: &mut Vec<gp::MidiChannel>,
) -> gp::Track {
    let origin = item.origin;
    let base_gp = base.inner();
    let mine_gp = mine.inner();
    let theirs_gp = theirs.inner();
    let three_way = origin.base.is_some() && origin.mine.is_some() && origin.theirs.is_some();
    let side_track = |side_mine: bool| -> Option<&gp::Track> {
        if side_mine {
            origin.mine.and_then(|i| mine_gp.tracks.get(i))
        } else {
            origin.theirs.and_then(|i| theirs_gp.tracks.get(i))
        }
    };
    let chosen_mine = origin.mine.is_some();
    let chosen_track = if chosen_mine {
        side_track(true)
    } else {
        side_track(false)
    };

    let mut out: gp::Track;
    let staff_meta: Vec<gp::Staff>;
    if three_way {
        let (Some(base_i), Some(mine_i), Some(theirs_i)) =
            (origin.base, origin.mine, origin.theirs)
        else {
            return gp::Track::default();
        };
        let (Some(base_track), Some(mine_track), Some(theirs_track)) = (
            base_gp.tracks.get(base_i),
            mine_gp.tracks.get(mine_i),
            theirs_gp.tracks.get(theirs_i),
        ) else {
            return gp::Track::default();
        };
        out = mine_track.clone();
        let settled = settle_kind_and_mix(
            resolver,
            [base_track, mine_track, theirs_track],
            &mut out,
            merged_track,
        );
        let [base_track, mine_track, theirs_track] = settled.each_ref().map(AsRef::as_ref);
        // Track fields.
        macro_rules! merge_track_attr {
            ($field:ident) => {
                merge_track_field!(
                    resolver,
                    base_track,
                    mine_track,
                    theirs_track,
                    out,
                    $field,
                    merged_track
                );
            };
            ($field:ident, $render:expr) => {
                merge_track_field!(
                    resolver,
                    base_track,
                    mine_track,
                    theirs_track,
                    out,
                    $field,
                    merged_track,
                    $render
                );
            };
        }
        merge_track_attr!(offset);
        merge_track_attr!(solo);
        merge_track_attr!(mute);
        merge_track_attr!(visible);
        merge_track_attr!(layout_second);
        merge_track_attr!(name);
        merge_track_attr!(short_name);
        merge_track_attr!(strings);
        merge_track_attr!(color, |color: &i32| super::readable::color_value(*color));
        merge_track_attr!(percussion_track);
        merge_track_attr!(twelve_stringed_guitar_track);
        merge_track_attr!(banjo_track);
        merge_track_attr!(port);
        merge_track_attr!(fret_count);
        merge_track_attr!(staff_kept);
        merge_track_attr!(gpif_diagram_ids);
        merge_track_attr!(indicate_tuning);
        merge_track_attr!(use_rse);
        merge_track_attr!(rse);
        merge_track_attr!(settings);
        let percussion = mine_track.percussion_track || theirs_track.percussion_track;
        merge_track_attr!(midi_program_gpif, |value: &Option<i32>| {
            super::readable::program_value_with(value, percussion)
        });
        merge_track_attr!(transpose_sound);
        merge_track_attr!(has_tuning);
        merge_track_attr!(instrument_type);
        merge_written_pitch(
            resolver,
            (base_track, mine_track, theirs_track),
            &mut out,
            merged_track,
        );
        if mine_track.instrument_type == theirs_track.instrument_type {
            merge_track_attr!(instrument_name);
        } else {
            // One question: a trumpet is not called a guitar.
            let own = if out.instrument_type == mine_track.instrument_type {
                mine_track
            } else {
                theirs_track
            };
            out.instrument_name.clone_from(&own.instrument_name);
        }
        merge_track_attr!(tuning_label);
        merge_track_attr!(bars_per_system, super::readable::bars_per_line_value);
        merge_track_attr!(symbol);
        merge_track_attr!(gpif_sounds);
        out.gpif_channel_strip = merge_channel_strip(
            resolver,
            merged_track,
            [base_track, mine_track, theirs_track].map(|track| &track.gpif_channel_strip),
        );
        merge_track_attr!(gpif_audio_engine);
        merge_track_attr!(gpif_playback);
        // The file's own line layout text, kept only to write an unchanged layout back:
        // what shows are the bars' line breaks, decided bar by bar. Never a question;
        // the side that changed it, else mine.
        for (base_value, mine_value, theirs_value, out_value) in [
            (
                &base_track.gpif_systems_layout,
                &mine_track.gpif_systems_layout,
                &theirs_track.gpif_systems_layout,
                &mut out.gpif_systems_layout,
            ),
            (
                &base_track.gpif_systems_default,
                &mine_track.gpif_systems_default,
                &theirs_track.gpif_systems_default,
                &mut out.gpif_systems_default,
            ),
        ] {
            *out_value = match resolver.auto(base_value, mine_value, theirs_value) {
                Some(Choice::Theirs) => theirs_value.clone(),
                _ => mine_value.clone(),
            };
        }
        merge_mix_switches(
            resolver,
            (base_track, mine_track, theirs_track),
            &mut out,
            merged_track,
        );
        // gpif_lyrics follows the lyrics decision (`copy_lyrics`).
        merge_track_attr!(gpif_instrument_set);
        merge_track_attr!(sound_entries);
        staff_meta = merged_staves(
            resolver,
            merged_track,
            &out,
            base_track,
            mine_track,
            theirs_track,
        );
        // Channel.
        let base_ch = base_gp
            .channels
            .get(base_track.channel_index)
            .copied()
            .unwrap_or_default();
        let mine_ch = mine_gp
            .channels
            .get(mine_track.channel_index)
            .copied()
            .unwrap_or_default();
        let theirs_ch = theirs_gp
            .channels
            .get(theirs_track.channel_index)
            .copied()
            .unwrap_or_default();
        let channel = merge_channel(resolver, merged_track, &base_ch, &mine_ch, &theirs_ch);
        out.channel_index = channels.len();
        channels.push(channel);
    } else {
        let Some(side_track) = chosen_track else {
            return gp::Track::default();
        };
        out = side_track.clone();
        out.measures.clear();
        staff_meta = staves_meta(&side_track.staves);
        if chosen_mine {
            let ch = origin
                .mine
                .and_then(|i| mine_gp.tracks.get(i))
                .and_then(|t| mine_gp.channels.get(t.channel_index).copied())
                .unwrap_or_default();
            out.channel_index = channels.len();
            channels.push(ch);
        } else {
            let ch = origin
                .theirs
                .and_then(|i| theirs_gp.tracks.get(i))
                .and_then(|t| theirs_gp.channels.get(t.channel_index).copied())
                .unwrap_or_default();
            out.channel_index = channels.len();
            channels.push(ch);
        }
    }

    // Build each staff's measure list for the merged bar sequence.
    let staff_total = staff_meta.len().saturating_add(1);
    let mut staff_measures: Vec<Vec<gp::Measure>> = vec![Vec::new(); staff_total];
    for staff in 0..staff_total {
        let mut list = Vec::with_capacity(bars.len());
        let mut filled = Vec::new();
        for (bar, item) in bars.iter().enumerate() {
            let header = headers.get(bar).cloned().unwrap_or_default();
            let measure = if three_way {
                let (Some(base_i), Some(mine_i), Some(theirs_i)) =
                    (origin.base, origin.mine, origin.theirs)
                else {
                    continue;
                };
                let base_track = base_gp.tracks.get(base_i);
                let mine_track = mine_gp.tracks.get(mine_i);
                let theirs_track = theirs_gp.tracks.get(theirs_i);
                let base_m = item
                    .base()
                    .and_then(|b| base_track.and_then(|t| measure_at(t, staff, b)));
                let mine_m = item
                    .mine()
                    .and_then(|b| mine_track.and_then(|t| measure_at(t, staff, b)));
                let theirs_m = item
                    .theirs()
                    .and_then(|b| theirs_track.and_then(|t| measure_at(t, staff, b)));
                match (base_m, mine_m, theirs_m) {
                    (Some(base_m), Some(mine_m), Some(theirs_m)) => {
                        let base_bar = item.base().unwrap_or(0);
                        let mine_rhythm = rhythm_changed(mine_diff, base_i, base_bar);
                        let theirs_rhythm = rhythm_changed(theirs_diff, base_i, base_bar);
                        bars::merge_measure_for(
                            resolver,
                            bar,
                            merged_track,
                            [item.base(), item.mine(), item.theirs()] == [Some(0); 3],
                            base_m,
                            mine_m,
                            theirs_m,
                            mine_rhythm,
                            theirs_rhythm,
                        )
                    }
                    (_, Some(mine_m), _) => mine_m.clone(),
                    (_, _, Some(theirs_m)) => theirs_m.clone(),
                    (Some(base_m), _, _) => base_m.clone(),
                    _ => {
                        filled.push(list.len());
                        bars::empty_measure(&header, merged_track, bar)
                    }
                }
            } else {
                let side_m = chosen_track.and_then(|t| {
                    let side_bar = if chosen_mine {
                        item.mine()
                    } else {
                        item.theirs()
                    };
                    side_bar.and_then(|b| measure_at(t, staff, b))
                });
                match side_m {
                    Some(measure) => measure.clone(),
                    None => {
                        filled.push(list.len());
                        bars::empty_measure(&header, merged_track, bar)
                    }
                }
            };
            let mut measure = measure;
            measure.time_signature = header.time_signature.clone();
            measure.key_signature = header.key_signature.clone();
            measure.has_double_bar = header.double_bar;
            measure.start = header.start;
            list.push(measure);
        }
        continue_clefs(&mut list, &filled);
        if let Some(slot) = staff_measures.get_mut(staff) {
            *slot = list;
        }
    }
    out.measures = staff_measures.first().cloned().unwrap_or_default();
    out.staves.clear();
    for (index, staff) in staff_meta.into_iter().enumerate() {
        let mut staff = staff;
        staff.measures = staff_measures
            .get(index.saturating_add(1))
            .cloned()
            .unwrap_or_default();
        out.staves.push(staff);
    }
    if three_way {
        let sides = [side_track(true), side_track(false)];
        settle_switches(&mut out, sides);
    }
    out.number = i32::try_from(merged_track.saturating_add(1)).unwrap_or(1);
    out
}

/// The bars `filled` in, which no side has on this staff (one side added the bar, the other the
/// staff), go on in the clef before them, or in the next one at the start.
fn continue_clefs(list: &mut [gp::Measure], filled: &[usize]) {
    let clef = |measure: &gp::Measure| (measure.clef.clone(), measure.has_clef);
    for &at in filled {
        let before = at.checked_sub(1).and_then(|before| list.get(before));
        let after = || {
            let mut later = list.iter().enumerate().skip(at);
            later.find_map(|(index, measure)| (!filled.contains(&index)).then_some(measure))
        };
        let own = before.or_else(after).map(clef);
        if let (Some((clef, has_clef)), Some(measure)) = (own, list.get_mut(at)) {
            measure.clef = clef;
            measure.has_clef = has_clef;
        }
    }
}

/// Settings of a track that only make sense together are one question: mute and solo (a
/// track has one of them), and what the track is, a drum kit or an instrument, with all that
/// says so in the file. Returns the sides with these settled, so nothing else asks.
fn settle_kind_and_mix<'a>(
    resolver: &mut Resolver<'_>,
    sides: [&'a gp::Track; 3],
    out: &mut gp::Track,
    merged_track: usize,
) -> [Cow<'a, gp::Track>; 3] {
    let [base, mine, theirs] = sides;
    let mut settled = sides.map(Cow::Borrowed);
    let info = |what: &str| ConflictInfo {
        kind: ConflictKind::TrackField,
        location: format!("Track {}: {what}", merged_track.saturating_add(1)),
        detail: String::new(),
        bar: None,
        track: Some(merged_track),
        voice: None,
        beat: None,
    };
    let mix = |track: &gp::Track| (track.mute, track.solo);
    if mine.mute != theirs.mute && mine.solo != theirs.solo {
        let text = |(mute, solo): &(bool, bool)| match (mute, solo) {
            (true, _) => "mute".to_owned(),
            (false, true) => "solo".to_owned(),
            (false, false) => "none".to_owned(),
        };
        let (mute, solo) = resolver.pick_rendered(
            &mix(base),
            &mix(mine),
            &mix(theirs),
            || info("mute or solo"),
            |mine, theirs| format!("mine: {}; theirs: {}", text(mine), text(theirs)),
            text,
        );
        for side in &mut settled {
            let side = side.to_mut();
            (side.mute, side.solo) = (mute, solo);
        }
        (out.mute, out.solo) = (mute, solo);
    }
    if mine.percussion_track != theirs.percussion_track {
        let text = |drums: &bool| if *drums { "drums" } else { "an instrument" }.to_owned();
        let drums = resolver.pick_rendered(
            &base.percussion_track,
            &mine.percussion_track,
            &theirs.percussion_track,
            || info("drums or an instrument"),
            |mine, theirs| format!("mine: {}; theirs: {}", text(mine), text(theirs)),
            text,
        );
        let own = if mine.percussion_track == drums {
            mine
        } else {
            theirs
        };
        let take = |track: &mut gp::Track| {
            track.percussion_track = own.percussion_track;
            track.instrument_type.clone_from(&own.instrument_type);
            track.instrument_name.clone_from(&own.instrument_name);
            track.strings.clone_from(&own.strings);
            track.has_tuning = own.has_tuning;
            track
                .gpif_instrument_set
                .clone_from(&own.gpif_instrument_set);
            track.transpose_chromatic = own.transpose_chromatic;
            track.transpose_octave = own.transpose_octave;
            track.transpose_set = own.transpose_set;
        };
        for side in &mut settled {
            take(side.to_mut());
        }
        take(out);
    }
    settled
}

/// Points the sound changes of `out` at its merged sounds, which can be the other side's: a
/// sound is found by its name, or in its place when only its name changed. One the merge
/// does not have is not switched to, as when it is deleted from the track.
fn settle_switches(out: &mut gp::Track, sides: [Option<&gp::Track>; 2]) {
    let entries = &out.sound_entries;
    let place = |switch: &gp::SoundSwitch| -> Option<usize> {
        let Some(value) = switch.value.as_ref().filter(|value| !value.is_empty()) else {
            return (switch.sound < entries.len().max(1)).then_some(switch.sound);
        };
        let named = |entry: &gp::SoundEntry| entry.automation_value() == *value;
        if entries.get(switch.sound).is_some_and(named) {
            return Some(switch.sound);
        }
        if let Some(place) = entries.iter().position(named) {
            return Some(place);
        }
        let own = sides.into_iter().flatten().find_map(|side| {
            let own = side
                .sound_entries
                .get(switch.sound)
                .filter(|own| named(own));
            own.map(|own| (own, side.sound_entries.len()))
        });
        let kept = match (own, entries.get(switch.sound)) {
            // No side lists it (older formats list none): the change names its sound itself.
            (None, _) => true,
            // As many sounds: the one in its place was changed, not another one's.
            (Some((own, count)), Some(entry)) => {
                count == entries.len() || (own.path == entry.path && own.program == entry.program)
            }
            (Some(_), None) => false,
        };
        kept.then_some(switch.sound)
    };
    let staves = out.staves.iter_mut().flat_map(|staff| &mut staff.measures);
    for measure in out.measures.iter_mut().chain(staves) {
        measure
            .sound_switches
            .retain_mut(|switch| match place(switch) {
                Some(sound) => {
                    switch.sound = sound;
                    true
                }
                None => false,
            });
    }
}
