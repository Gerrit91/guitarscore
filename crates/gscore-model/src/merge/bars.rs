//! Bar sequence planning, header merging and beat-by-beat measure merging for the
//! three-way merge.

use gscore_gp as gp;

use super::{ConflictInfo, ConflictKind, Resolver, detail_pair};
use crate::Song;
use crate::diff::{BarPair, SongDiff, TrackDiff};

/// One bar of the merged song and the base/mine/theirs bars it comes from.
#[derive(Debug, Clone, Copy)]
pub(super) enum BarItem {
    ThreeWay {
        base: usize,
        mine: usize,
        theirs: usize,
    },
    MineOnly {
        base: Option<usize>,
        mine: usize,
    },
    TheirsOnly {
        base: Option<usize>,
        theirs: usize,
    },
}

impl BarItem {
    pub(super) fn base(self) -> Option<usize> {
        match self {
            BarItem::ThreeWay { base, .. } => Some(base),
            BarItem::MineOnly { base, .. } | BarItem::TheirsOnly { base, .. } => base,
        }
    }
    pub(super) fn mine(self) -> Option<usize> {
        match self {
            BarItem::ThreeWay { mine, .. } | BarItem::MineOnly { mine, .. } => Some(mine),
            BarItem::TheirsOnly { .. } => None,
        }
    }
    pub(super) fn theirs(self) -> Option<usize> {
        match self {
            BarItem::ThreeWay { theirs, .. } | BarItem::TheirsOnly { theirs, .. } => Some(theirs),
            BarItem::MineOnly { .. } => None,
        }
    }
}

/// How a side's bars align to base bars: matched base bars map to side bars, and inserted
/// bars sit in the gaps between base bars.
pub(super) struct SideBars {
    map: Vec<Option<usize>>,
    inserted: Vec<Vec<usize>>,
}

fn side_bars(diff: &SongDiff, base_count: usize) -> SideBars {
    let mut map = vec![None; base_count];
    let mut inserted = vec![Vec::new(); base_count.saturating_add(1)];
    let mut next = 0_usize;
    for pair in diff.bars.iter() {
        match *pair {
            BarPair::Same { old, new } | BarPair::Changed { old, new } => {
                if let Some(slot) = map.get_mut(old) {
                    *slot = Some(new);
                }
                next = next.max(old.saturating_add(1));
            }
            BarPair::Removed { old } => {
                next = next.max(old.saturating_add(1));
            }
            BarPair::Inserted { new } => {
                if let Some(slot) = inserted.get_mut(next.min(base_count)) {
                    slot.push(new);
                }
            }
        }
    }
    SideBars { map, inserted }
}

/// Whether a side changed the base bar's header or any matched track's content.
fn base_bar_changed(diff: &SongDiff, base_bar: usize) -> bool {
    let paired_changed = diff
        .bars
        .iter()
        .any(|pair| matches!(pair, BarPair::Changed { old, .. } if *old == base_bar));
    if paired_changed {
        return true;
    }
    let header = diff
        .headers
        .iter()
        .any(|header| header.old == Some(base_bar) && !header.fields.is_empty());
    header
        || diff.tracks.iter().any(|track| match track {
            TrackDiff::Matched { sound_changes, .. } => sound_changes
                .iter()
                .any(|change| change.old_bar == Some(base_bar)),
            _ => false,
        })
}

/// Whether a side's master volume or pan changes in base bar `base_bar` (its own `bar`) are
/// others than the original's.
fn master_changed(base: &Song, side: &Song, base_bar: usize, bar: usize) -> bool {
    [gp::MixTarget::Volume, gp::MixTarget::Pan]
        .into_iter()
        .any(|target| {
            let in_bar = |song: &Song, bar: usize| -> Vec<gp::MixPoint> {
                let points = song.inner().written_master_points(target);
                let own = points.into_iter().filter(|(at, _)| *at == bar);
                own.map(|(_, point)| point).collect()
            };
            in_bar(base, base_bar) != in_bar(side, bar)
        })
}

/// Plans the merged bar sequence, recording conflicts for bars deleted/changed on both
/// sides and for different bars inserted at the same place.
pub(super) fn plan_bars(
    resolver: &mut Resolver<'_>,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    mine_diff: &SongDiff,
    theirs_diff: &SongDiff,
) -> Vec<BarItem> {
    let base_count = base.measure_count();
    let mine_bars = side_bars(mine_diff, base_count);
    let theirs_bars = side_bars(theirs_diff, base_count);
    let mut out = Vec::new();
    for gap in 0..=base_count {
        let m_ins = mine_bars.inserted.get(gap).cloned().unwrap_or_default();
        let t_ins = theirs_bars.inserted.get(gap).cloned().unwrap_or_default();
        let common = m_ins.len().min(t_ins.len());
        for offset in 0..common {
            let (Some(&mine_bar), Some(&theirs_bar)) = (m_ins.get(offset), t_ins.get(offset))
            else {
                continue;
            };
            let mine_gp = mine.inner();
            let theirs_gp = theirs.inner();
            if bars_equal(mine_gp, mine_bar, theirs_gp, theirs_bar) {
                out.push(BarItem::MineOnly {
                    base: None,
                    mine: mine_bar,
                });
            } else {
                let bar = out.len();
                let choice = resolver.decide_bar(
                    ConflictInfo {
                        kind: ConflictKind::BarStructure,
                        location: format!(
                            "bar {}: both sides inserted different bars",
                            bar.saturating_add(1)
                        ),
                        detail: "mine and theirs inserted bars at the same place".to_owned(),
                        bar: Some(bar),
                        track: None,
                        voice: None,
                        beat: None,
                    },
                    super::BarOrigin {
                        base: None,
                        mine: Some(mine_bar),
                        theirs: Some(theirs_bar),
                    },
                );
                match choice {
                    super::Choice::Mine => out.push(BarItem::MineOnly {
                        base: None,
                        mine: mine_bar,
                    }),
                    super::Choice::Theirs => out.push(BarItem::TheirsOnly {
                        base: None,
                        theirs: theirs_bar,
                    }),
                }
            }
        }
        for &mine_bar in m_ins.iter().skip(common) {
            out.push(BarItem::MineOnly {
                base: None,
                mine: mine_bar,
            });
        }
        for &theirs_bar in t_ins.iter().skip(common) {
            // Two songs alone: a bar only theirs has is a question.
            if resolver.two_way {
                let bar = out.len();
                let choice = resolver.decide_bar(
                    ConflictInfo {
                        kind: ConflictKind::BarStructure,
                        location: format!("bar {}: removed in mine", bar.saturating_add(1)),
                        detail: "mine removed this bar; theirs still has it".to_owned(),
                        bar: Some(bar),
                        track: None,
                        voice: None,
                        beat: None,
                    },
                    super::BarOrigin {
                        base: None,
                        mine: None,
                        theirs: Some(theirs_bar),
                    },
                );
                if choice == super::Choice::Mine {
                    continue;
                }
            }
            out.push(BarItem::TheirsOnly {
                base: None,
                theirs: theirs_bar,
            });
        }
        if gap == base_count {
            break;
        }
        let base_bar = gap;
        let mine_bar = mine_bars.map.get(base_bar).copied().flatten();
        let theirs_bar = theirs_bars.map.get(base_bar).copied().flatten();
        match (mine_bar, theirs_bar) {
            (Some(m), Some(t)) => out.push(BarItem::ThreeWay {
                base: base_bar,
                mine: m,
                theirs: t,
            }),
            (None, Some(t)) => {
                if base_bar_changed(theirs_diff, base_bar)
                    || master_changed(base, theirs, base_bar, t)
                {
                    let bar = out.len();
                    let choice = resolver.decide_bar(
                        ConflictInfo {
                            kind: ConflictKind::BarStructure,
                            location: format!(
                                "bar {}: removed on mine, changed on theirs",
                                bar.saturating_add(1)
                            ),
                            detail: "mine deleted this bar; theirs changed it".to_owned(),
                            bar: Some(bar),
                            track: None,
                            voice: None,
                            beat: None,
                        },
                        super::BarOrigin {
                            base: Some(base_bar),
                            mine: None,
                            theirs: Some(t),
                        },
                    );
                    if choice == super::Choice::Theirs {
                        out.push(BarItem::TheirsOnly {
                            base: Some(base_bar),
                            theirs: t,
                        });
                    }
                }
            }
            (Some(m), None) if resolver.two_way => {
                let bar = out.len();
                let choice = resolver.decide_bar(
                    ConflictInfo {
                        kind: ConflictKind::BarStructure,
                        location: format!("bar {}: added in mine", bar.saturating_add(1)),
                        detail: "mine added this bar; theirs does not have it".to_owned(),
                        bar: Some(bar),
                        track: None,
                        voice: None,
                        beat: None,
                    },
                    super::BarOrigin {
                        base: Some(base_bar),
                        mine: Some(m),
                        theirs: None,
                    },
                );
                if choice == super::Choice::Mine {
                    out.push(BarItem::MineOnly {
                        base: Some(base_bar),
                        mine: m,
                    });
                }
            }
            (Some(m), None) => {
                if base_bar_changed(mine_diff, base_bar) || master_changed(base, mine, base_bar, m)
                {
                    let bar = out.len();
                    let choice = resolver.decide_bar(
                        ConflictInfo {
                            kind: ConflictKind::BarStructure,
                            location: format!(
                                "bar {}: changed on mine, removed on theirs",
                                bar.saturating_add(1)
                            ),
                            detail: "theirs deleted this bar; mine changed it".to_owned(),
                            bar: Some(bar),
                            track: None,
                            voice: None,
                            beat: None,
                        },
                        super::BarOrigin {
                            base: Some(base_bar),
                            mine: Some(m),
                            theirs: None,
                        },
                    );
                    if choice == super::Choice::Mine {
                        out.push(BarItem::MineOnly {
                            base: Some(base_bar),
                            mine: m,
                        });
                    }
                }
            }
            (None, None) => {}
        }
    }
    out
}

/// A header without its positional number/start, for comparing bar content.
fn header_content(mut header: gp::MeasureHeader) -> gp::MeasureHeader {
    header.number = 0;
    header.start = 0;
    header
}

/// A measure without positional fields and without the header's copies of signatures, for
/// comparing two bars' musical content.
pub(super) fn measure_body(mut measure: gp::Measure) -> gp::Measure {
    // A switch is to a sound of the track, whatever that was called when it was read.
    for switch in &mut measure.sound_switches {
        switch.value = None;
    }
    measure.number = 0;
    measure.start = 0;
    measure.track_index = 0;
    measure.header_index = 0;
    measure.has_double_bar = false;
    measure.key_signature = gp::KeySignature::default();
    measure.time_signature = gp::TimeSignature::default();
    for voice in &mut measure.voices {
        voice.measure_index = 0;
        for beat in &mut voice.beats {
            comparable_beat(beat);
        }
    }
    measure
}

/// Takes from `beat` what is no difference in the music: where it starts, how the file
/// stored its notes' pitches, a bend's height beside its points (which say it), and a
/// strummed chord's speed not written, which a save writes as an eighth's.
fn comparable_beat(beat: &mut gp::Beat) {
    beat.start = None;
    let effect = &mut beat.effect;
    if effect.arpeggio != gp::BeatStrokeDirection::None && effect.arpeggio_speed == 0 {
        effect.arpeggio_speed = 8;
    }
    let bends = beat.notes.iter_mut().map(|note| &mut note.effect.bend);
    for bend in bends.flatten().chain(&mut effect.tremolo_bar) {
        if !bend.points.is_empty() {
            bend.value = 0;
        }
    }
    for note in &mut beat.notes {
        crate::spelling::compare_by_spelling(note);
    }
}

fn bars_equal(mine: &gp::Song, mine_bar: usize, theirs: &gp::Song, theirs_bar: usize) -> bool {
    let (Some(mine_header), Some(theirs_header)) = (
        mine.measure_headers.get(mine_bar),
        theirs.measure_headers.get(theirs_bar),
    ) else {
        return false;
    };
    if header_content(mine_header.clone()) != header_content(theirs_header.clone()) {
        return false;
    }
    if mine.tracks.len() != theirs.tracks.len() {
        return false;
    }
    mine.tracks.iter().zip(&theirs.tracks).all(|(a, b)| {
        let a_m = a.measures.get(mine_bar);
        let b_m = b.measures.get(theirs_bar);
        match (a_m, b_m) {
            (Some(a), Some(b)) => measure_body(a.clone()) == measure_body(b.clone()),
            (None, None) => true,
            _ => false,
        }
    })
}

/// The volume and pan changes in one bar of a track, each value a choice of its own.
fn merge_mix_points(
    resolver: &mut Resolver<'_>,
    base: &gp::Measure,
    mine: &gp::Measure,
    theirs: &gp::Measure,
    (bar, track): (usize, usize),
) -> Vec<gp::MixPoint> {
    let mut merged = Vec::new();
    for target in [gp::MixTarget::Volume, gp::MixTarget::Pan] {
        let of = |measure: &gp::Measure| -> Vec<gp::MixPoint> {
            let points = measure.mix_points.iter();
            points
                .filter(|point| point.target == target)
                .copied()
                .collect()
        };
        merged.extend(resolver.pick_rendered(
            &of(base),
            &of(mine),
            &of(theirs),
            || ConflictInfo {
                kind: ConflictKind::BarHeader,
                location: format!(
                    "bar {}, Track {}: {} changes",
                    bar.saturating_add(1),
                    track.saturating_add(1),
                    super::readable::mix_word(target)
                ),
                detail: String::new(),
                bar: Some(bar),
                track: Some(track),
                voice: None,
                beat: None,
            },
            |mine, theirs| {
                let value = |points: &Vec<gp::MixPoint>| super::readable::mix_points_value(points);
                format!("mine: {}; theirs: {}", value(mine), value(theirs))
            },
            |points: &Vec<gp::MixPoint>| super::readable::mix_points_value(points),
        ));
    }
    merged.sort_by(gp::MixPoint::order);
    merged
}

macro_rules! merge_header_field {
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $bar:expr) => {
        merge_header_field!(
            $resolver,
            $base,
            $mine,
            $theirs,
            $out,
            $field,
            $bar,
            super::readable::readable_value
        )
    };
    ($resolver:ident, $base:expr, $mine:expr, $theirs:expr, $out:expr, $field:ident, $bar:expr, $render:expr) => {{
        let value = $resolver.pick_rendered(
            &$base.$field,
            &$mine.$field,
            &$theirs.$field,
            || ConflictInfo {
                kind: ConflictKind::BarHeader,
                location: format!(
                    "bar {}: {}",
                    $bar.saturating_add(1),
                    crate::merge::field_label(stringify!($field))
                ),
                detail: String::new(),
                bar: Some($bar),
                track: None,
                voice: None,
                beat: None,
            },
            detail_pair,
            $render,
        );
        $out.$field = value;
    }};
}

/// Builds the merged measure headers (numbered in merged order).
pub(super) fn merge_headers(
    resolver: &mut Resolver<'_>,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    bars: &[BarItem],
    out: &mut gp::Song,
) -> Vec<gp::MeasureHeader> {
    let base_gp = base.inner();
    let mine_gp = mine.inner();
    let theirs_gp = theirs.inner();
    let mut headers = Vec::with_capacity(bars.len());
    for (bar, item) in bars.iter().enumerate() {
        let number = u16::try_from(bar.saturating_add(1)).unwrap_or(u16::MAX);
        let header = match *item {
            BarItem::ThreeWay {
                base: b,
                mine: m,
                theirs: t,
            } => {
                let base_h = base_gp.measure_headers.get(b).cloned().unwrap_or_default();
                let mine_h = mine_gp.measure_headers.get(m).cloned().unwrap_or_default();
                let theirs_h = theirs_gp
                    .measure_headers
                    .get(t)
                    .cloned()
                    .unwrap_or_default();
                let mut merged = mine_h.clone();
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    time_signature,
                    bar
                );
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    tempo,
                    bar,
                    super::readable::tempo_change_value
                );
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    marker,
                    bar,
                    super::readable::section_value
                );
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, repeat_open, bar);
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    repeat_alternative,
                    bar
                );
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    repeat_close,
                    bar
                );
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    triplet_feel,
                    bar
                );
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, directions, bar);
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    key_signature,
                    bar
                );
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, double_bar, bar);
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    fermatas,
                    bar,
                    |value: &Vec<(String, String, String)>| {
                        super::readable::fermatas_value(value)
                    }
                );
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, tempo_name, bar);
                // Not a choice of its own: it belongs to the tempo taken, the side's that
                // changed it.
                let taken = [&mine_h, &theirs_h].into_iter().find(|side| {
                    side.tempo == merged.tempo && side.tempo_mark != base_h.tempo_mark
                });
                merged.tempo_mark = taken.unwrap_or(&mine_h).tempo_mark;
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, hide_tempo, bar);
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    gradual_tempo,
                    bar,
                    super::readable::gradual_value
                );
                // Without the tempo there is nothing to name, to hide or to start from.
                if merged.tempo == 0 && mine_h.tempo != theirs_h.tempo {
                    merged.tempo_name.clear();
                    merged.hide_tempo = false;
                    merged.gradual_tempo = false;
                    merged.tempo_mark = gp::TempoMark::default();
                }
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    end_tempos,
                    bar,
                    |tempos: &Vec<(f32, i16)>| {
                        let tempos = tempos.iter().map(|&(_, tempo)| (1.0, tempo, false));
                        super::readable::tempos_value(tempos)
                    }
                );
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    mid_tempos,
                    bar,
                    |tempos: &Vec<(f32, i16, bool)>| {
                        super::readable::tempos_value(tempos.iter().copied())
                    }
                );
                // As with the note a tempo counts: it belongs to the changes taken.
                let taken = [&mine_h, &theirs_h].into_iter().find(|side| {
                    side.mid_tempos == merged.mid_tempos
                        && side.mid_tempo_signs != base_h.mid_tempo_signs
                });
                merged
                    .mid_tempo_signs
                    .clone_from(&taken.unwrap_or(&mine_h).mid_tempo_signs);
                // How a transposed key is written goes with the key taken.
                let taken = [&mine_h, &theirs_h].into_iter().find(|side| {
                    side.key_signature == merged.key_signature
                        && side.key_as_sharps != base_h.key_as_sharps
                });
                merged.key_as_sharps = taken.unwrap_or(&mine_h).key_as_sharps;
                merge_header_field!(resolver, base_h, mine_h, theirs_h, merged, free_time, bar);
                merge_header_field!(
                    resolver,
                    base_h,
                    mine_h,
                    theirs_h,
                    merged,
                    x_properties,
                    bar
                );
                merged.number = number;
                merged
            }
            BarItem::MineOnly { mine: m, .. } => {
                let mut h = mine_gp.measure_headers.get(m).cloned().unwrap_or_default();
                h.number = number;
                h
            }
            BarItem::TheirsOnly { theirs: t, .. } => {
                let mut h = theirs_gp
                    .measure_headers
                    .get(t)
                    .cloned()
                    .unwrap_or_default();
                h.number = number;
                h
            }
        };
        headers.push(header);
    }
    // Keep the compile-time check that `out` is the song header list will go to.
    let _ = out;
    headers
}

/// Sets measure numbers and indices after assembling the merged songs.
pub(super) fn renumber(song: &mut gp::Song) {
    for (index, header) in song.measure_headers.iter_mut().enumerate() {
        header.number = u16::try_from(index.saturating_add(1)).unwrap_or(u16::MAX);
    }
    for (track_index, track) in song.tracks.iter_mut().enumerate() {
        for measures in track.measure_lists_mut() {
            for (measure_index, measure) in measures.iter_mut().enumerate() {
                measure.number = measure_index.saturating_add(1);
                measure.header_index = measure_index;
                measure.track_index = track_index;
                if let Some(voice) = measure.voices.first_mut() {
                    voice.measure_index = i16::try_from(measure_index).unwrap_or(0);
                }
            }
        }
    }
}

/// A beat's readable content for conflict details.
fn beat_summary(beat: &gp::Beat) -> String {
    let notes: Vec<String> = beat
        .notes
        .iter()
        .map(|note| format!("string {} fret {}", note.string, note.value))
        .collect();
    let text = if beat.text.is_empty() {
        String::new()
    } else {
        format!(" text {:?}", beat.text)
    };
    format!(
        "note value {} duration, notes [{}]{}",
        beat.duration.value,
        notes.join(", "),
        text
    )
}

#[allow(clippy::too_many_arguments)]
fn merge_measure(
    resolver: &mut Resolver<'_>,
    merged_bar: usize,
    merged_track: usize,
    first_bar: bool,
    base: &gp::Measure,
    mine: &gp::Measure,
    theirs: &gp::Measure,
    mine_rhythm_changed: bool,
    theirs_rhythm_changed: bool,
) -> gp::Measure {
    // The song's first switch says what the track plays anyway, as long as the bar is the
    // first on every side (`first_bar`): with a bar inserted before it, the switch counts.
    let body = |measure: &gp::Measure| {
        let mut body = measure_body(measure.clone());
        body.sound_switches
            .retain(|switch| !(first_bar && switch.sound == 0 && switch.position.abs() < 1e-6));
        body
    };
    let (base_body, mine_body, theirs_body) = (body(base), body(mine), body(theirs));
    match resolver.auto(&base_body, &mine_body, &theirs_body) {
        Some(super::Choice::Mine) => return mine.clone(),
        Some(super::Choice::Theirs) => return theirs.clone(),
        None => {}
    }
    // Both sides changed this bar: only one of them its music, or beat by beat.
    let music = resolver.auto(&base_body.voices, &mine_body.voices, &theirs_body.voices);
    let can_merge_beats = !mine_rhythm_changed
        && !theirs_rhythm_changed
        && base.voices.len() == mine.voices.len()
        && base.voices.len() == theirs.voices.len()
        && base
            .voices
            .iter()
            .zip(&mine.voices)
            .zip(&theirs.voices)
            .all(|((base_v, mine_v), theirs_v)| {
                base_v.beats.len() == mine_v.beats.len()
                    && base_v.beats.len() == theirs_v.beats.len()
            });
    if music.is_none() && !can_merge_beats {
        let choice = resolver.decide(ConflictInfo {
            kind: ConflictKind::BarRhythm,
            location: format!(
                "bar {}, Track {}: rhythm changed differently",
                merged_bar.saturating_add(1),
                merged_track.saturating_add(1)
            ),
            detail: format!(
                "mine: {} beat(s); theirs: {} beat(s)",
                mine.voices.iter().map(|v| v.beats.len()).sum::<usize>(),
                theirs.voices.iter().map(|v| v.beats.len()).sum::<usize>()
            ),
            bar: Some(merged_bar),
            track: Some(merged_track),
            voice: None,
            beat: None,
        });
        return match choice {
            super::Choice::Mine => mine.clone(),
            super::Choice::Theirs => theirs.clone(),
        };
    }
    let mut merged = mine.clone();
    // Measure-level fields (other than header copies and the beats).
    macro_rules! merge_measure_field {
        ($field:ident) => {
            merge_measure_field!($field, super::readable::readable_value)
        };
        ($field:ident, $render:expr) => {{
            let value = resolver.pick_rendered(
                &base.$field,
                &mine.$field,
                &theirs.$field,
                || ConflictInfo {
                    kind: ConflictKind::BarHeader,
                    location: format!(
                        "bar {}, Track {}: {}",
                        merged_bar.saturating_add(1),
                        merged_track.saturating_add(1),
                        crate::merge::field_label(stringify!($field))
                    ),
                    detail: String::new(),
                    bar: Some(merged_bar),
                    track: Some(merged_track),
                    voice: None,
                    beat: None,
                },
                detail_pair,
                $render,
            );
            merged.$field = value;
        }};
    }
    merge_measure_field!(line_break, super::readable::line_break_value);
    merge_measure_field!(simile_mark);
    // The clef and whether the bar names one are one thing.
    let named = |measure: &gp::Measure| measure.has_clef.then(|| measure.clef.clone());
    let clef = resolver.pick_rendered(
        &named(base),
        &named(mine),
        &named(theirs),
        || ConflictInfo {
            kind: ConflictKind::BarHeader,
            location: format!(
                "bar {}, Track {}: clef",
                merged_bar.saturating_add(1),
                merged_track.saturating_add(1)
            ),
            detail: String::new(),
            bar: Some(merged_bar),
            track: Some(merged_track),
            voice: None,
            beat: None,
        },
        |mine, theirs| {
            let text = super::readable::clef_value;
            format!("mine: {}; theirs: {}", text(mine), text(theirs))
        },
        super::readable::clef_value,
    );
    merged.has_clef = clef.is_some();
    merged.clef = clef.unwrap_or_else(|| mine.clef.clone());
    merge_measure_field!(clef_ottava);
    merge_measure_field!(x_properties);
    merge_measure_field!(sound_changes);
    let raw = |switches: &Vec<gp::SoundSwitch>| {
        if *switches == mine_body.sound_switches {
            &mine.sound_switches
        } else {
            &theirs.sound_switches
        }
    };
    let switches = resolver.pick_rendered(
        &base_body.sound_switches,
        &mine_body.sound_switches,
        &theirs_body.sound_switches,
        || ConflictInfo {
            kind: ConflictKind::BarHeader,
            location: format!(
                "bar {}, Track {}: sound changes",
                merged_bar.saturating_add(1),
                merged_track.saturating_add(1)
            ),
            detail: String::new(),
            bar: Some(merged_bar),
            track: Some(merged_track),
            voice: None,
            beat: None,
        },
        detail_pair,
        |switches| super::readable::switches_value(raw(switches)),
    );
    merged.sound_switches.clone_from(raw(&switches));
    merge_measure_field!(midi_points, |points: &Vec<gp::MidiPoint>| {
        super::readable::midi_points_value(points)
    });
    merge_measure_field!(pedals, |marks: &Vec<gp::PedalMark>| {
        super::readable::pedals_value(marks)
    });
    merged.mix_points = merge_mix_points(resolver, base, mine, theirs, (merged_bar, merged_track));
    if let Some(side) = music {
        if side == super::Choice::Theirs {
            merged.voices.clone_from(&theirs.voices);
        }
        return merged;
    }

    for (voice_index, ((base_v, mine_v), theirs_v)) in base
        .voices
        .iter()
        .zip(&mine.voices)
        .zip(&theirs.voices)
        .enumerate()
    {
        let Some(out_voice) = merged.voices.get_mut(voice_index) else {
            continue;
        };
        out_voice.measure_index = mine_v.measure_index;
        out_voice.directions = resolver.pick_described(
            &base_v.directions,
            &mine_v.directions,
            &theirs_v.directions,
            || ConflictInfo {
                kind: ConflictKind::BarHeader,
                location: format!(
                    "bar {}, Track {}, voice {}: directions",
                    merged_bar.saturating_add(1),
                    merged_track.saturating_add(1),
                    voice_index.saturating_add(1)
                ),
                detail: String::new(),
                bar: Some(merged_bar),
                track: Some(merged_track),
                voice: Some(voice_index),
                beat: None,
            },
            detail_pair,
        );
        for (beat_index, ((base_b, mine_b), theirs_b)) in base_v
            .beats
            .iter()
            .zip(&mine_v.beats)
            .zip(&theirs_v.beats)
            .enumerate()
        {
            let mut bnorm = base_b.clone();
            let mut mnorm = mine_b.clone();
            let mut tnorm = theirs_b.clone();
            for beat in [&mut bnorm, &mut mnorm, &mut tnorm] {
                comparable_beat(beat);
                // The syllables follow the lyrics decision (`copy_lyrics`).
                beat.lyrics.clear();
            }
            let beat = if let Some(choice) = resolver.auto(&bnorm, &mnorm, &tnorm) {
                match choice {
                    super::Choice::Mine => mine_b.clone(),
                    super::Choice::Theirs => theirs_b.clone(),
                }
            } else {
                let choice = resolver.decide(ConflictInfo {
                    kind: ConflictKind::Beat,
                    location: format!(
                        "bar {}, Track {}, beat {}",
                        merged_bar.saturating_add(1),
                        merged_track.saturating_add(1),
                        beat_index.saturating_add(1)
                    ),
                    detail: format!(
                        "mine: {}; theirs: {}",
                        beat_summary(mine_b),
                        beat_summary(theirs_b)
                    ),
                    bar: Some(merged_bar),
                    track: Some(merged_track),
                    voice: Some(voice_index),
                    beat: Some(beat_index),
                });
                match choice {
                    super::Choice::Mine => mine_b.clone(),
                    super::Choice::Theirs => theirs_b.clone(),
                }
            };
            if let Some(slot) = out_voice.beats.get_mut(beat_index) {
                *slot = beat;
            }
        }
    }
    merged
}

#[allow(clippy::too_many_arguments)]
pub(super) fn merge_measure_for(
    resolver: &mut Resolver<'_>,
    merged_bar: usize,
    merged_track: usize,
    first_bar: bool,
    base: &gp::Measure,
    mine: &gp::Measure,
    theirs: &gp::Measure,
    mine_rhythm_changed: bool,
    theirs_rhythm_changed: bool,
) -> gp::Measure {
    merge_measure(
        resolver,
        merged_bar,
        merged_track,
        first_bar,
        base,
        mine,
        theirs,
        mine_rhythm_changed,
        theirs_rhythm_changed,
    )
}

/// Make an empty measure for a track that has no measure in a bar inserted by the other
/// side: matches the merged header and holds one rest.
pub(super) fn empty_measure(
    header: &gp::MeasureHeader,
    track_index: usize,
    measure_index: usize,
) -> gp::Measure {
    let mut measure = gp::Measure {
        number: measure_index.saturating_add(1),
        header_index: measure_index,
        track_index,
        time_signature: header.time_signature.clone(),
        key_signature: header.key_signature.clone(),
        has_double_bar: header.double_bar,
        ..gp::Measure::default()
    };
    let rests = crate::edit::rests_for_merge(&header.time_signature).unwrap_or_default();
    if !rests.is_empty() {
        measure.voices = vec![gp::Voice {
            measure_index: i16::try_from(measure_index).unwrap_or(0),
            beats: rests,
            ..gp::Voice::default()
        }];
    }
    measure
}
