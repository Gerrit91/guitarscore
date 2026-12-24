//! Track sequence planning and per-track merging (fields, channels, and measures from the
//! merged bar sequence).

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

/// Plans the merged track list, recording conflicts for tracks removed on one side and
/// changed on the other or different tracks added at the same place.
pub(super) fn plan_tracks(
    resolver: &mut Resolver<'_>,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    mine_diff: &SongDiff,
    theirs_diff: &SongDiff,
) -> Vec<TrackItem> {
    let base_count = base.track_count();
    let mine_tracks = side_tracks(mine_diff, base_count);
    let theirs_tracks = side_tracks(theirs_diff, base_count);
    let mine_gp = mine.inner();
    let theirs_gp = theirs.inner();
    let mut out: Vec<TrackItem> = Vec::new();
    for gap in 0..=base_count {
        let m_ins = mine_tracks.inserted.get(gap).cloned().unwrap_or_default();
        let t_ins = theirs_tracks.inserted.get(gap).cloned().unwrap_or_default();
        let common = m_ins.len().min(t_ins.len());
        for offset in 0..common {
            let (Some(&mine_track), Some(&theirs_track)) = (m_ins.get(offset), t_ins.get(offset))
            else {
                continue;
            };
            let mine_added = mine_gp.tracks.get(mine_track);
            let theirs_added = theirs_gp.tracks.get(theirs_track);
            let same = mine_added
                .zip(theirs_added)
                .is_some_and(|(mine, theirs)| same_track(mine, theirs));
            if same {
                out.push(TrackItem {
                    origin: TrackOrigin {
                        base: None,
                        mine: Some(mine_track),
                        theirs: None,
                    },
                });
            } else {
                let track = out.len();
                let name = |track: Option<&gp::Track>| track.map_or("", |t| &t.name).to_owned();
                let (mine_name, theirs_name) = (name(mine_added), name(theirs_added));
                let choice = resolver.decide_values(
                    ConflictInfo {
                        kind: ConflictKind::TrackStructure,
                        location: format!(
                            "Track {}: both sides added different tracks",
                            track.saturating_add(1)
                        ),
                        detail: format!("mine: {mine_name:?}; theirs: {theirs_name:?}"),
                        bar: None,
                        track: Some(track),
                        voice: None,
                        beat: None,
                    },
                    (
                        super::readable::track_value(mine_gp.tracks.get(mine_track)),
                        super::readable::track_value(theirs_gp.tracks.get(theirs_track)),
                    ),
                );
                let origin = match choice {
                    Choice::Mine => TrackOrigin {
                        base: None,
                        mine: Some(mine_track),
                        theirs: None,
                    },
                    Choice::Theirs => TrackOrigin {
                        base: None,
                        mine: None,
                        theirs: Some(theirs_track),
                    },
                };
                out.push(TrackItem { origin });
            }
        }
        for &mine_track in m_ins.iter().skip(common) {
            out.push(TrackItem {
                origin: TrackOrigin {
                    base: None,
                    mine: Some(mine_track),
                    theirs: None,
                },
            });
        }
        for &theirs_track in t_ins.iter().skip(common) {
            // Two songs alone: a track only theirs has is a question.
            if resolver.two_way {
                let track = out.len();
                let name = theirs_gp
                    .tracks
                    .get(theirs_track)
                    .map_or_else(String::new, |t| t.name.clone());
                let choice = resolver.decide_values(
                    ConflictInfo {
                        kind: ConflictKind::TrackStructure,
                        location: format!("Track {}: removed in mine", track.saturating_add(1)),
                        detail: format!("mine removed the track {name:?}; theirs still has it"),
                        bar: None,
                        track: Some(track),
                        voice: None,
                        beat: None,
                    },
                    (
                        super::readable::track_value(None),
                        super::readable::track_value(theirs_gp.tracks.get(theirs_track)),
                    ),
                );
                if choice == Choice::Mine {
                    continue;
                }
            }
            out.push(TrackItem {
                origin: TrackOrigin {
                    base: None,
                    mine: None,
                    theirs: Some(theirs_track),
                },
            });
        }
        if gap == base_count {
            break;
        }
        let base_track = gap;
        let mine_track = mine_tracks.map.get(base_track).copied().flatten();
        let theirs_track = theirs_tracks.map.get(base_track).copied().flatten();
        match (mine_track, theirs_track) {
            (Some(m), Some(t)) => out.push(TrackItem {
                origin: TrackOrigin {
                    base: Some(base_track),
                    mine: Some(m),
                    theirs: Some(t),
                },
            }),
            (None, Some(t)) => {
                if base_track_changed(theirs_diff, base_track) {
                    let track = out.len();
                    let choice = resolver.decide_values(
                        ConflictInfo {
                            kind: ConflictKind::TrackStructure,
                            location: format!(
                                "Track {}: removed on mine, changed on theirs",
                                track.saturating_add(1)
                            ),
                            detail: "mine deleted this track; theirs changed it".to_owned(),
                            bar: None,
                            track: Some(track),
                            voice: None,
                            beat: None,
                        },
                        (
                            super::readable::track_value(None),
                            super::readable::track_value(theirs_gp.tracks.get(t)),
                        ),
                    );
                    if choice == Choice::Theirs {
                        out.push(TrackItem {
                            origin: TrackOrigin {
                                base: Some(base_track),
                                mine: None,
                                theirs: Some(t),
                            },
                        });
                    }
                }
            }
            (Some(m), None) if resolver.two_way => {
                let track = out.len();
                let name = mine_gp
                    .tracks
                    .get(m)
                    .map_or_else(String::new, |t| t.name.clone());
                let choice = resolver.decide_values(
                    ConflictInfo {
                        kind: ConflictKind::TrackStructure,
                        location: format!("Track {}: added in mine", track.saturating_add(1)),
                        detail: format!("mine added the track {name:?}; theirs does not have it"),
                        bar: None,
                        track: Some(track),
                        voice: None,
                        beat: None,
                    },
                    (
                        super::readable::track_value(mine_gp.tracks.get(m)),
                        super::readable::track_value(None),
                    ),
                );
                if choice == Choice::Mine {
                    out.push(TrackItem {
                        origin: TrackOrigin {
                            base: Some(base_track),
                            mine: Some(m),
                            theirs: None,
                        },
                    });
                }
            }
            (Some(m), None) => {
                if base_track_changed(mine_diff, base_track) {
                    let track = out.len();
                    let choice = resolver.decide_values(
                        ConflictInfo {
                            kind: ConflictKind::TrackStructure,
                            location: format!(
                                "Track {}: changed on mine, removed on theirs",
                                track.saturating_add(1)
                            ),
                            detail: "theirs deleted this track; mine changed it".to_owned(),
                            bar: None,
                            track: Some(track),
                            voice: None,
                            beat: None,
                        },
                        (
                            super::readable::track_value(mine_gp.tracks.get(m)),
                            super::readable::track_value(None),
                        ),
                    );
                    if choice == Choice::Mine {
                        out.push(TrackItem {
                            origin: TrackOrigin {
                                base: Some(base_track),
                                mine: Some(m),
                                theirs: None,
                            },
                        });
                    }
                }
            }
            (None, None) => {}
        }
    }
    out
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
                        "Track {}: channel {}",
                        merged_track.saturating_add(1),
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

fn merged_staves(
    resolver: &mut Resolver<'_>,
    merged_track: usize,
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
            merge_staff_field!(strings);
            merge_staff_field!(has_tuning);
            merge_staff_field!(tuning_label);
            merge_staff_field!(offset);
            merge_staff_field!(fret_count);
            merge_staff_field!(kept);
            staff.measures.clear();
            out.push(staff);
        }
        out
    } else {
        let chosen = if let Some(choice) = resolver.auto(&base_meta, &mine_meta, &theirs_meta) {
            match choice {
                Choice::Mine => mine_meta,
                Choice::Theirs => theirs_meta,
            }
        } else {
            let choice = resolver.decide(ConflictInfo {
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
            });
            match choice {
                Choice::Mine => mine_meta,
                Choice::Theirs => theirs_meta,
            }
        };
        chosen
            .into_iter()
            .map(|mut s| {
                s.measures.clear();
                s
            })
            .collect()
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
        merge_track_attr!(color);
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
        merge_track_attr!(transpose_chromatic);
        merge_track_attr!(transpose_octave);
        merge_track_attr!(transpose_sound);
        merge_track_attr!(has_tuning);
        merge_track_attr!(instrument_type);
        merge_track_attr!(instrument_name);
        merge_track_attr!(tuning_label);
        merge_track_attr!(bars_per_system, super::readable::bars_per_line_value);
        merge_track_attr!(symbol);
        merge_track_attr!(gpif_sounds);
        merge_track_attr!(gpif_channel_strip);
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
        merge_track_attr!(gpif_bypassed_automations);
        // gpif_lyrics follows the lyrics decision (`copy_lyrics`).
        merge_track_attr!(gpif_instrument_set);
        merge_track_attr!(sound_entries);
        staff_meta = merged_staves(resolver, merged_track, base_track, mine_track, theirs_track);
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
                    _ => bars::empty_measure(&header, merged_track, bar),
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
                    None => bars::empty_measure(&header, merged_track, bar),
                }
            };
            let mut measure = measure;
            measure.time_signature = header.time_signature.clone();
            measure.key_signature = header.key_signature.clone();
            measure.has_double_bar = header.double_bar;
            measure.start = header.start;
            list.push(measure);
        }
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
    out.number = i32::try_from(merged_track.saturating_add(1)).unwrap_or(1);
    out
}
