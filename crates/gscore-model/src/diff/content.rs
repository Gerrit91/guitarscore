//! Song, header, track and bar content differences (stubs filled by task A).

use crate::Song;
use crate::diff::{BarAlignment, FieldChange, HeaderChange, TrackDiff};
use crate::views::TrackView;

/// A readable instrument label for a track.
pub(crate) fn instrument_label(track: &TrackView<'_>) -> String {
    track
        .instrument_name()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{:?}", track.instrument_kind()))
}

/// Song-wide information differences (stub).
pub(crate) fn compare_song(_before: &Song, _after: &Song) -> Vec<FieldChange> {
    Vec::new()
}

/// Header differences per aligned bar (stub).
pub(crate) fn compare_headers(
    _before: &Song,
    _after: &Song,
    _bars: &BarAlignment,
) -> Vec<HeaderChange> {
    Vec::new()
}

/// A matched track's differences (stub).
pub(crate) fn matched_track(
    _before: &Song,
    _after: &Song,
    old: usize,
    new: usize,
    renamed: Option<(String, String)>,
    _bars: &BarAlignment,
) -> TrackDiff {
    TrackDiff::Matched {
        old,
        new,
        renamed,
        fields: Vec::new(),
        sound_changes: Vec::new(),
        bars: Vec::new(),
    }
}
