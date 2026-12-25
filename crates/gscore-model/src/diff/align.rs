//! Bar alignment and track matching.

use std::ops::Range;

use crate::diff::{BarAlignment, BarPair, fingerprint};
use crate::position::TrackIndex;
use crate::{Song, track_name_in_binary_formats};

/// Most bars each side may have for the full LCS alignment; beyond this bars pair by index.
const MAX_LCS_BARS: usize = 4000;

/// Track matching result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MatchedTrack {
    /// A track only in the new song.
    Added { new: usize },
    /// A track only in the old song.
    Removed { old: usize },
    /// A pair of tracks.
    Pair {
        old: usize,
        new: usize,
        renamed: Option<(String, String)>,
    },
}

/// Aligns the bars of two songs by the content fingerprints of their matched tracks (plus
/// their song-wide headers), with an LCS over the fingerprints. Added and removed tracks
/// do not shift every bar, and their bars are reported on the track itself.
pub(crate) fn align_bars(before: &Song, after: &Song, matched: &[MatchedTrack]) -> BarAlignment {
    let before_count = before.measure_count();
    let after_count = after.measure_count();
    let mut old_tracks = Vec::new();
    let mut new_tracks = Vec::new();
    for track in matched {
        if let MatchedTrack::Pair { old, new, .. } = *track {
            old_tracks.push(old);
            new_tracks.push(new);
        }
    }
    let before_fp = fingerprint::bar_fingerprints(before, &old_tracks);
    let after_fp = fingerprint::bar_fingerprints(after, &new_tracks);
    if before_count > MAX_LCS_BARS || after_count > MAX_LCS_BARS {
        return pair_by_index(before_count, after_count, &before_fp, &after_fp);
    }
    let matches = lcs_matches(&before_fp, &after_fp);
    // Between the bars that are the same: those with the same notes, then by position.
    let before_music = fingerprint::music_fingerprints(before, &old_tracks);
    let after_music = fingerprint::music_fingerprints(after, &new_tracks);
    let mut pairs = Vec::new();
    for (gap, same) in gaps(&matches, before_count, after_count) {
        let alike = lcs_matches(
            before_music.get(gap.0.clone()).unwrap_or_default(),
            after_music.get(gap.1.clone()).unwrap_or_default(),
        );
        for (rest, changed) in gaps(&alike, gap.0.len(), gap.1.len()) {
            let place = |start: usize, run: &Range<usize>| {
                start.saturating_add(run.start)..start.saturating_add(run.end)
            };
            emit_unmatched(
                place(gap.0.start, &rest.0),
                place(gap.1.start, &rest.1),
                &mut pairs,
            );
            pairs.extend(changed.map(|(old, new)| BarPair::Changed {
                old: gap.0.start.saturating_add(old),
                new: gap.1.start.saturating_add(new),
            }));
        }
        pairs.extend(same.map(|(old, new)| BarPair::Same { old, new }));
    }
    BarAlignment(pairs)
}

/// Pairs bars by index when the song is too long for the LCS table.
fn pair_by_index(
    before_count: usize,
    after_count: usize,
    before_fp: &[u64],
    after_fp: &[u64],
) -> BarAlignment {
    let count = before_count.max(after_count);
    let mut pairs = Vec::with_capacity(count);
    for index in 0..count {
        match (index < before_count, index < after_count) {
            (true, true) => {
                let same = before_fp.get(index) == after_fp.get(index);
                pairs.push(if same {
                    BarPair::Same {
                        old: index,
                        new: index,
                    }
                } else {
                    BarPair::Changed {
                        old: index,
                        new: index,
                    }
                });
            }
            (false, true) => pairs.push(BarPair::Inserted { new: index }),
            (true, false) => pairs.push(BarPair::Removed { old: index }),
            (false, false) => {}
        }
    }
    BarAlignment(pairs)
}

/// The bars of each side before a match, and the match.
type Gap = ((Range<usize>, Range<usize>), Option<(usize, usize)>);

/// The bars between `matches`, each with the match after it; the last gap has none.
fn gaps(matches: &[(usize, usize)], before_count: usize, after_count: usize) -> Vec<Gap> {
    let (mut old_at, mut new_at) = (0_usize, 0_usize);
    let mut out = Vec::with_capacity(matches.len().saturating_add(1));
    for &(old, new) in matches {
        out.push(((old_at..old, new_at..new), Some((old, new))));
        old_at = old.saturating_add(1);
        new_at = new.saturating_add(1);
    }
    out.push(((old_at..before_count, new_at..after_count), None));
    out
}

/// Emits a run without matches: changed pairs first, then bars left over on one side as
/// removed or inserted.
fn emit_unmatched(old_range: Range<usize>, new_range: Range<usize>, pairs: &mut Vec<BarPair>) {
    let shared = old_range.len().min(new_range.len());
    pairs.extend(
        old_range
            .clone()
            .zip(new_range.clone())
            .map(|(old, new)| BarPair::Changed { old, new }),
    );
    pairs.extend(old_range.skip(shared).map(|old| BarPair::Removed { old }));
    pairs.extend(new_range.skip(shared).map(|new| BarPair::Inserted { new }));
}

/// The length of the longest common subsequence starting at `(row, col)`.
fn lcs_at(table: &[u16], cols: usize, row: usize, col: usize) -> u16 {
    row.checked_mul(cols)
        .and_then(|index| index.checked_add(col))
        .and_then(|index| table.get(index))
        .copied()
        .unwrap_or(0)
}

/// The flat index of `(row, col)` in the LCS table.
fn lcs_index(cols: usize, row: usize, col: usize) -> Option<usize> {
    row.checked_mul(cols)?.checked_add(col)
}

/// Suffix-table LCS, reconstructed from the start so insertions in repeated bars land
/// nearest to the surrounding change.
pub(crate) fn lcs_matches<T: PartialEq>(before: &[T], after: &[T]) -> Vec<(usize, usize)> {
    let rows = before.len().saturating_add(1);
    let cols = after.len().saturating_add(1);
    let Some(total) = rows.checked_mul(cols) else {
        return Vec::new();
    };
    let mut table = vec![0_u16; total];
    for row in (0..before.len()).rev() {
        for col in (0..after.len()).rev() {
            let value = if before.get(row) == after.get(col) {
                lcs_at(&table, cols, row.saturating_add(1), col.saturating_add(1)).saturating_add(1)
            } else {
                lcs_at(&table, cols, row.saturating_add(1), col).max(lcs_at(
                    &table,
                    cols,
                    row,
                    col.saturating_add(1),
                ))
            };
            if let Some(slot) = lcs_index(cols, row, col).and_then(|index| table.get_mut(index)) {
                *slot = value;
            }
        }
    }
    let mut matches = Vec::new();
    let mut row = 0_usize;
    let mut col = 0_usize;
    while row < before.len() && col < after.len() {
        if before.get(row) == after.get(col) {
            matches.push((row, col));
            row = row.saturating_add(1);
            col = col.saturating_add(1);
            continue;
        }
        let next_row = lcs_at(&table, cols, row.saturating_add(1), col);
        let next_col = lcs_at(&table, cols, row, col.saturating_add(1));
        if next_row >= next_col {
            row = row.saturating_add(1);
        } else {
            col = col.saturating_add(1);
        }
    }
    matches
}

/// Whether two track names name the same track, including GP3-5's shortened/code-page form.
fn same_track_name(a: &str, b: &str) -> bool {
    a == b || track_name_in_binary_formats(a) == track_name_in_binary_formats(b)
}

/// Whether two tracks have mostly the same bar content at the same positions.
fn mostly_same_bars(before: &Song, after: &Song, old: usize, new: usize) -> bool {
    let old_count = before
        .track(TrackIndex::new(old))
        .map(|track| track.measures().len())
        .unwrap_or(0);
    let new_count = after
        .track(TrackIndex::new(new))
        .map(|track| track.measures().len())
        .unwrap_or(0);
    let longest = old_count.max(new_count);
    if longest == 0 {
        return false;
    }
    let shared = old_count.min(new_count);
    let mut same = 0_usize;
    for bar in 0..shared {
        if fingerprint::track_measure_content_hash(before, old, bar)
            == fingerprint::track_measure_content_hash(after, new, bar)
        {
            same = same.saturating_add(1);
        }
    }
    same.saturating_mul(2) > longest
}

/// A track's instrument label, for matching unmatched tracks by instrument.
fn track_instrument(song: &Song, track: usize) -> String {
    match song.track(TrackIndex::new(track)) {
        Some(view) => super::content::instrument_label(&view),
        None => String::new(),
    }
}

/// The tracks of both songs in each song's order, by name, when the two orders differ.
pub(crate) fn moved_tracks(after: &Song, matched: &[MatchedTrack]) -> Option<(String, String)> {
    // In the order of `after`; a renamed track goes by its new name in both.
    let mut pairs: Vec<(usize, String)> = matched
        .iter()
        .filter_map(|track| match track {
            MatchedTrack::Pair { old, new, .. } => {
                let name = after.track(TrackIndex::new(*new))?.name().to_owned();
                Some((*old, name))
            }
            _ => None,
        })
        .collect();
    let names = |pairs: &[(usize, String)]| {
        let names: Vec<&str> = pairs.iter().map(|(_, name)| name.as_str()).collect();
        names.join(", ")
    };
    let now = names(&pairs);
    if pairs.is_sorted_by_key(|(old, _)| *old) {
        return None;
    }
    pairs.sort_by_key(|(old, _)| *old);
    Some((names(&pairs), now))
}

/// Matches two songs' tracks: by name, rename at the same position, then position among
/// the unmatched, then instrument.
pub(crate) fn match_tracks(before: &Song, after: &Song) -> Vec<MatchedTrack> {
    let old_count = before.track_count();
    let new_count = after.track_count();
    let mut old_matched = vec![false; old_count];
    let mut new_matched = vec![false; new_count];
    let mut pairs: Vec<(usize, usize, bool)> = Vec::new();

    let old_name = |track: usize| -> String {
        before
            .track(TrackIndex::new(track))
            .map(|view| view.name().to_owned())
            .unwrap_or_default()
    };
    let new_name = |track: usize| -> String {
        after
            .track(TrackIndex::new(track))
            .map(|view| view.name().to_owned())
            .unwrap_or_default()
    };
    let mark = |old: usize,
                new: usize,
                old_matched: &mut Vec<bool>,
                new_matched: &mut Vec<bool>,
                pairs: &mut Vec<(usize, usize, bool)>| {
        if let Some(slot) = old_matched.get_mut(old) {
            *slot = true;
        }
        if let Some(slot) = new_matched.get_mut(new) {
            *slot = true;
        }
        pairs.push((old, new, false));
    };

    // 1. Same name (including GP3-5 binary-form equivalence): first those that mostly play
    // the same, as several tracks may share a name.
    for (old, alike) in [true, false]
        .into_iter()
        .flat_map(|alike| (0..old_count).map(move |old| (old, alike)))
    {
        if old_matched.get(old).copied().unwrap_or(false) {
            continue;
        }
        let old_track_name = old_name(old);
        let old_instrument = track_instrument(before, old);
        let best = (0..new_count)
            .filter(|&new| !new_matched.get(new).copied().unwrap_or(false))
            .filter(|&new| {
                let candidate = new_name(new);
                same_track_name(&old_track_name, &candidate)
            })
            .filter(|&new| !alike || mostly_same_bars(before, after, old, new))
            .min_by_key(|&new| {
                let instrument_penalty =
                    usize::from(track_instrument(after, new) != old_instrument);
                let position_penalty = usize::from(new != old);
                let distance = old.abs_diff(new);
                (position_penalty, instrument_penalty, distance, new)
            });
        if let Some(new) = best {
            mark(old, new, &mut old_matched, &mut new_matched, &mut pairs);
        }
    }

    // 2. Rename detection at the same position when mostly the same bars remain.
    for old in 0..old_count {
        if old_matched.get(old).copied().unwrap_or(false) {
            continue;
        }
        let new = old;
        if new >= new_count || new_matched.get(new).copied().unwrap_or(false) {
            continue;
        }
        let old_track_name = old_name(old);
        let candidate_name = new_name(new);
        if !same_track_name(&old_track_name, &candidate_name)
            && mostly_same_bars(before, after, old, new)
        {
            mark(old, new, &mut old_matched, &mut new_matched, &mut pairs);
            if let Some(entry) = pairs.last_mut() {
                entry.2 = true;
            }
        }
    }

    // 3. Position among the unmatched (same absolute track index).
    for old in 0..old_count {
        if old_matched.get(old).copied().unwrap_or(false) {
            continue;
        }
        let new = old;
        if new >= new_count || new_matched.get(new).copied().unwrap_or(false) {
            continue;
        }
        let renamed = !same_track_name(&old_name(old), &new_name(new))
            && mostly_same_bars(before, after, old, new);
        mark(old, new, &mut old_matched, &mut new_matched, &mut pairs);
        if let Some(entry) = pairs.last_mut() {
            entry.2 = renamed;
        }
    }

    // 4. Instrument among the remaining unmatched tracks.
    for old in 0..old_count {
        if old_matched.get(old).copied().unwrap_or(false) {
            continue;
        }
        let old_instrument = track_instrument(before, old);
        let best = (0..new_count)
            .filter(|&new| !new_matched.get(new).copied().unwrap_or(false))
            .filter(|&new| {
                let candidate = track_instrument(after, new);
                !candidate.is_empty() && candidate == old_instrument
            })
            .min_by_key(|&new| old.abs_diff(new));
        if let Some(new) = best {
            let renamed = !same_track_name(&old_name(old), &new_name(new))
                && mostly_same_bars(before, after, old, new);
            mark(old, new, &mut old_matched, &mut new_matched, &mut pairs);
            if let Some(entry) = pairs.last_mut() {
                entry.2 = renamed;
            }
        }
    }

    // Output in new-track order, with removed old tracks placed near their old position.
    let mut assigned_old: Vec<Option<(usize, bool)>> = vec![None; new_count];
    for &(old, new, renamed) in &pairs {
        if let Some(slot) = assigned_old.get_mut(new) {
            *slot = Some((old, renamed));
        }
    }
    let removed: Vec<usize> = (0..old_count)
        .filter(|&old| !old_matched.get(old).copied().unwrap_or(false))
        .collect();
    let mut removed_at = 0_usize;
    let mut out = Vec::with_capacity(old_count.max(new_count));
    for new in 0..new_count {
        let threshold = match assigned_old.get(new).and_then(|entry| *entry) {
            Some((old, _)) => old,
            None => assigned_old
                .get(new..)
                .unwrap_or_default()
                .iter()
                .filter_map(|entry| entry.as_ref().map(|&(old, _)| old))
                .min()
                .unwrap_or(old_count),
        };
        while let Some(&old) = removed.get(removed_at) {
            if old < threshold {
                out.push(MatchedTrack::Removed { old });
                removed_at = removed_at.saturating_add(1);
            } else {
                break;
            }
        }
        match assigned_old.get(new).and_then(|entry| *entry) {
            Some((old, renamed)) => out.push(MatchedTrack::Pair {
                old,
                new,
                renamed: if renamed {
                    Some((old_name(old), new_name(new)))
                } else {
                    None
                },
            }),
            None => out.push(MatchedTrack::Added { new }),
        }
    }
    for &old in removed.iter().skip(removed_at) {
        out.push(MatchedTrack::Removed { old });
    }
    out
}
