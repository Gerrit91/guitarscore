//! Bar alignment and track matching (stubs filled by task A).

use crate::Song;
use crate::diff::{BarAlignment, BarPair};

/// Track matching result (stub).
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

/// Aligns the bars of two songs (stub: by index).
pub(crate) fn align_bars(before: &Song, after: &Song) -> BarAlignment {
    let mut pairs = Vec::new();
    let count = before.measure_count().max(after.measure_count());
    for index in 0..count {
        match (
            index < before.measure_count(),
            index < after.measure_count(),
        ) {
            (true, true) => pairs.push(BarPair::Same {
                old: index,
                new: index,
            }),
            (false, true) => pairs.push(BarPair::Inserted { new: index }),
            (true, false) => pairs.push(BarPair::Removed { old: index }),
            (false, false) => {}
        }
    }
    BarAlignment(pairs)
}

/// Matches the tracks of two songs (stub: by index).
pub(crate) fn match_tracks(before: &Song, after: &Song) -> Vec<MatchedTrack> {
    let mut matched = Vec::new();
    let count = before.track_count().max(after.track_count());
    for index in 0..count {
        match (index < before.track_count(), index < after.track_count()) {
            (true, true) => matched.push(MatchedTrack::Pair {
                old: index,
                new: index,
                renamed: None,
            }),
            (false, true) => matched.push(MatchedTrack::Added { new: index }),
            (true, false) => matched.push(MatchedTrack::Removed { old: index }),
            (false, false) => {}
        }
    }
    matched
}
