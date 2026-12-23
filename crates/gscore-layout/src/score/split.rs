//! A system taller than a page, split between its tracks (a track taller than a page: between
//! its staves) onto the pages that follow.

use std::ops::Range;

use gscore_model::TrackIndex;

/// The pieces a system of staves `heights` (in `parts`' order) is placed in: one when it
/// fits the first of `rooms` (or there are no pages), else as many as needed, each as tall
/// as the room allows (the first piece's room, then the later pages'). A piece ends between
/// tracks, a track's staves staying together, unless the track alone is taller than a page:
/// then between its staves (a piano's right and left hand). One staff with all its rows
/// (notation and tab) is never split.
///
/// When not even the first track fits the first room (the title takes it), the system goes to
/// a later page (`place_systems` moves it there), so that page's room counts from the start.
pub(super) fn split_system(
    heights: &[f32],
    tracks: &[TrackIndex],
    rooms: Option<(f32, f32)>,
) -> Vec<Range<usize>> {
    let all = 0..heights.len();
    let Some((first, later)) = rooms else {
        return vec![all];
    };
    let height_of = |staves: &Range<usize>| -> f32 {
        heights
            .get(staves.clone())
            .map_or(0.0, |staves| staves.iter().sum())
    };
    // What stays together: each track's staves, or each staff of a track taller than a page.
    let mut groups: Vec<Range<usize>> = Vec::new();
    let mut start = 0;
    while start < heights.len() {
        let track = tracks.get(start);
        let end = (start..heights.len())
            .find(|&next| tracks.get(next) != track)
            .unwrap_or(heights.len());
        if height_of(&(start..end)) > first.max(later) {
            groups.extend((start..end).map(|staff| staff..staff.saturating_add(1)));
        } else {
            groups.push(start..end);
        }
        start = end;
    }
    let first = match groups.first() {
        Some(group) if height_of(group) > first => first.max(later),
        _ => first,
    };
    if height_of(&all) <= first {
        return vec![all];
    }
    let mut pieces = Vec::new();
    let (mut start, mut used) = (0, 0.0_f32);
    for group in groups {
        let height = height_of(&group);
        let limit = if pieces.is_empty() { first } else { later };
        if used + height > limit && group.start > start {
            pieces.push(start..group.start);
            start = group.start;
            used = 0.0;
        }
        used += height;
    }
    pieces.push(start..heights.len());
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(of: &[usize]) -> Vec<TrackIndex> {
        of.iter().copied().map(TrackIndex::new).collect()
    }

    #[test]
    fn a_system_that_fits_or_has_no_page_stays_whole() {
        let staves = tracks(&[0, 1, 2]);
        let whole: Vec<Range<usize>> = std::iter::once(0..3).collect();
        assert_eq!(split_system(&[10.0; 3], &staves, Some((30.0, 30.0))), whole);
        assert_eq!(split_system(&[10.0; 3], &staves, None), whole);
    }

    #[test]
    fn pieces_end_between_tracks_only() {
        // Track 1 has two staves; the first page has less room (the title block).
        let staves = tracks(&[0, 1, 1, 2, 3]);
        assert_eq!(
            split_system(&[10.0; 5], &staves, Some((15.0, 30.0))),
            [0..1, 1..4, 4..5]
        );
        // A track taller than a page is a piece of its own.
        assert_eq!(
            split_system(&[10.0, 50.0, 10.0], &tracks(&[0, 1, 2]), Some((20.0, 20.0))),
            [0..1, 1..2, 2..3]
        );
    }

    #[test]
    fn a_track_taller_than_a_page_ends_pieces_between_its_staves() {
        // A piano's two staves; then between two other tracks.
        assert_eq!(
            split_system(&[15.0, 15.0], &tracks(&[0, 0]), Some((20.0, 20.0))),
            [0..1, 1..2]
        );
        assert_eq!(
            split_system(
                &[5.0, 15.0, 15.0, 5.0],
                &tracks(&[0, 1, 1, 2]),
                Some((20.0, 20.0))
            ),
            [0..2, 2..4]
        );
    }

    #[test]
    fn a_first_track_that_only_fits_a_later_page_keeps_the_system_together_there() {
        let whole: Vec<Range<usize>> = std::iter::once(0..2).collect();
        assert_eq!(
            split_system(&[15.0, 15.0], &tracks(&[0, 0]), Some((20.0, 30.0))),
            whole
        );
        assert_eq!(
            split_system(&[25.0, 5.0], &tracks(&[0, 1]), Some((20.0, 30.0))),
            whole
        );
    }
}
