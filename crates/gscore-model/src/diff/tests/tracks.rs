use super::*;

#[test]
fn a_track_added_is_reported_as_added() {
    let old = named_song(&[("Guitar", &[0, 1])]);
    let new = named_song(&[("Guitar", &[0, 1]), ("Bass", &[5, 7])]);
    let diff = diff(&old, &new);
    assert!(diff.tracks.iter().any(|track| matches!(
        track,
        TrackDiff::Matched {
            old: 0,
            new: 0,
            renamed: None,
            ..
        }
    )));
    let added = diff
        .tracks
        .iter()
        .find(|track| matches!(track, TrackDiff::Added { .. }));
    assert!(
        matches!(
            added,
            Some(TrackDiff::Added { new: 1, name, .. }) if name == "Bass"
        ),
        "{:#?}",
        diff.tracks
    );
}

#[test]
fn a_track_removed_is_reported_as_removed() {
    let old = named_song(&[("Guitar", &[0, 1]), ("Bass", &[5, 7])]);
    let new = named_song(&[("Guitar", &[0, 1])]);
    let diff = diff(&old, &new);
    let removed = diff
        .tracks
        .iter()
        .find(|track| matches!(track, TrackDiff::Removed { .. }));
    assert!(
        matches!(
            removed,
            Some(TrackDiff::Removed { old: 1, name, .. }) if name == "Bass"
        ),
        "{:#?}",
        diff.tracks
    );
    assert!(
        diff.tracks
            .iter()
            .any(|track| matches!(track, TrackDiff::Matched { old: 0, new: 0, .. }))
    );
}

#[test]
fn a_renamed_track_at_the_same_position_is_matched_and_renamed() {
    let old = named_song(&[("Guitar", &[0, 1, 2, 3])]);
    let new = named_song(&[("Lead Guitar", &[0, 1, 2, 3])]);
    let diff = diff(&old, &new);
    match &diff.tracks[0] {
        TrackDiff::Matched {
            old: 0,
            new: 0,
            renamed,
            ..
        } => assert_eq!(
            renamed,
            &Some(("Guitar".to_owned(), "Lead Guitar".to_owned()))
        ),
        other => panic!("expected renamed track, got {other:#?}"),
    }
}

#[test]
fn reordered_tracks_match_by_name() {
    let old = named_song(&[("Rhythm", &[0, 1]), ("Lead", &[5, 6]), ("Bass", &[9, 10])]);
    let new = named_song(&[("Bass", &[9, 10]), ("Lead", &[5, 6]), ("Rhythm", &[0, 1])]);
    let diff = diff(&old, &new);
    assert_eq!(diff.tracks.len(), 3);
    let mut expected = vec![(0, 2), (1, 1), (2, 0)];
    expected.sort_unstable();
    let mut actual: Vec<(usize, usize)> = diff
        .tracks
        .iter()
        .filter_map(|track| match track {
            TrackDiff::Matched {
                old,
                new,
                renamed: None,
                bars,
                ..
            } => {
                assert!(bars.is_empty(), "no bar musical changes");
                Some((*old, *new))
            }
            _ => None,
        })
        .collect();
    actual.sort_unstable();
    assert_eq!(actual, expected, "{:#?}", diff.tracks);
}

#[test]
fn a_name_kept_in_gp3_5_binary_form_still_matches() {
    let long = "Guitar with a very long name that is cut at forty bytes";
    let truncated = crate::track_name_in_binary_formats(long);
    assert_ne!(long, truncated);
    let old = named_song(&[(long, &[0, 1])]);
    let new = named_song(&[(truncated.as_str(), &[0, 1])]);
    let diff = diff(&old, &new);
    match &diff.tracks[0] {
        TrackDiff::Matched {
            old: 0,
            new: 0,
            renamed: None,
            ..
        } => {}
        other => panic!("expected name-equivalent match, got {other:#?}"),
    }
}

#[test]
fn unmatched_tracks_fall_back_to_instrument() {
    let build = |kit_name: &str, kit_fret: i16, kit_first: bool| -> Song {
        let measures = |fret: i16| {
            vec![test_support::measure(
                (4, 4),
                vec![vec![test_support::beat(1, &[(1, fret)])]],
            )]
        };
        let mut kit = test_support::track(kit_name, GUITAR_6, measures(kit_fret));
        kit.instrument_type = Some("voice".to_owned());
        let guitar = test_support::track("Guitar", GUITAR_6, measures(1));
        let tracks = if kit_first {
            vec![kit, guitar]
        } else {
            vec![guitar, kit]
        };
        wrap(test_support::song(tracks))
    };
    let old = build("Old Kit", 3, true);
    let new = build("New Kit", 0, false);
    let diff = diff(&old, &new);
    assert_eq!(diff.tracks.len(), 2);
    assert!(
        diff.tracks.iter().any(|track| matches!(
            track,
            TrackDiff::Matched {
                old: 1,
                new: 0,
                renamed: None,
                ..
            }
        )),
        "{:#?}",
        diff.tracks
    );
    let kit = diff
        .tracks
        .iter()
        .find(|track| matches!(track, TrackDiff::Matched { old: 0, .. }))
        .unwrap_or_else(|| panic!("expected the kit matched by instrument: {:#?}", diff.tracks));
    match kit {
        TrackDiff::Matched {
            old: 0,
            new: 1,
            renamed: None,
            fields,
            ..
        } => {
            assert!(fields.iter().any(|field| field.what == "name"));
        }
        other => panic!("expected kit matched to new track 1, got {other:#?}"),
    }
}

#[test]
fn more_than_the_lcs_bound_bars_still_pair_by_index() {
    let old = rest_bars(4001);
    let new = rest_bars(4000);
    let diff = diff(&old, &new);
    assert_eq!(diff.bars.0.len(), 4001);
    assert_eq!(diff.bars.0[4000], BarPair::Removed { old: 4000 });
    assert!(diff.bars.0[..4000].iter().all(|pair| matches!(
        pair,
        BarPair::Same { old, new } if old == new
    )));
}
