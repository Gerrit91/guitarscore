use super::*;

#[test]
fn bars_inserted_in_the_intro_are_inserted_and_later_bars_stay_same() {
    let old = bar_song(&[0, 2, 4, 6, 8, 10, 12, 14]);
    let new = bar_song(&[0, 2, 4, 6, 1, 3, 5, 7, 8, 10, 12, 14]);
    let diff = diff(&old, &new);
    let pairs = &diff.bars.0;
    assert_eq!(pairs.len(), 12, "{pairs:#?}");
    for (index, pair) in pairs.iter().enumerate().take(4) {
        assert_eq!(
            *pair,
            BarPair::Same {
                old: index,
                new: index
            }
        );
    }
    for (offset, pair) in pairs.iter().skip(4).take(4).enumerate() {
        let new = 4 + offset;
        assert_eq!(
            *pair,
            BarPair::Inserted { new },
            "inserted bars are 5-8 in 1-based numbering"
        );
    }
    for (offset, pair) in pairs.iter().skip(8).take(4).enumerate() {
        let old = 4 + offset;
        assert_eq!(*pair, BarPair::Same { old, new: old + 4 });
    }
    assert!(diff.headers.is_empty());
}

#[test]
fn deleted_bars_are_removed_and_later_bars_stay_same() {
    let old = bar_song(&[0, 1, 2, 3, 4, 5, 6, 7]);
    let new = bar_song(&[0, 1, 4, 5, 6, 7]);
    let diff = diff(&old, &new);
    let pairs = &diff.bars.0;
    assert_eq!(pairs[0], BarPair::Same { old: 0, new: 0 });
    assert_eq!(pairs[1], BarPair::Same { old: 1, new: 1 });
    assert_eq!(pairs[2], BarPair::Removed { old: 2 });
    assert_eq!(pairs[3], BarPair::Removed { old: 3 });
    assert_eq!(pairs[4], BarPair::Same { old: 4, new: 2 });
    assert_eq!(pairs[7], BarPair::Same { old: 7, new: 5 });
    assert_eq!(pairs.len(), 8);
}

#[test]
fn one_changed_bar_is_paired_as_changed() {
    let old = bar_song(&[0, 1, 2, 3]);
    let new = bar_song(&[0, 1, 5, 3]);
    let diff = diff(&old, &new);
    assert_eq!(diff.bars.0[2], BarPair::Changed { old: 2, new: 2 });
    assert!(diff.bars.0.iter().enumerate().all(|(index, pair)| {
        index == 2
            || *pair
                == BarPair::Same {
                    old: index,
                    new: index,
                }
    }));
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    assert_eq!(bars.len(), 1);
    assert_eq!(bars[0].old, Some(2));
    assert_eq!(bars[0].new, Some(2));
}

#[test]
fn a_moved_bar_reads_as_removed_and_inserted() {
    let old = bar_song(&[0, 5, 9]);
    let new = bar_song(&[5, 9, 0]);
    let diff = diff(&old, &new);
    assert!(
        diff.bars.0.contains(&BarPair::Removed { old: 0 }),
        "{:#?}",
        diff.bars
    );
    assert!(
        diff.bars.0.contains(&BarPair::Inserted { new: 2 }),
        "{:#?}",
        diff.bars
    );
    assert!(diff.bars.0.contains(&BarPair::Same { old: 1, new: 0 }));
    assert!(diff.bars.0.contains(&BarPair::Same { old: 2, new: 1 }));
    assert!(
        !diff
            .bars
            .0
            .iter()
            .any(|pair| matches!(pair, BarPair::Changed { .. }))
    );
}

#[test]
fn repeated_identical_bars_align_nearest_to_the_change() {
    let old = bar_song(&[0, 0, 5, 0, 0]);
    let new = bar_song(&[0, 0, 9, 5, 0, 0]);
    let diff = diff(&old, &new);
    let pairs = &diff.bars.0;
    assert_eq!(pairs[2], BarPair::Inserted { new: 2 }, "{pairs:#?}");
    assert_eq!(pairs[0], BarPair::Same { old: 0, new: 0 });
    assert_eq!(pairs[1], BarPair::Same { old: 1, new: 1 });
    assert_eq!(pairs[3], BarPair::Same { old: 2, new: 3 });
    assert_eq!(pairs[4], BarPair::Same { old: 3, new: 4 });
    assert_eq!(pairs[5], BarPair::Same { old: 4, new: 5 });
}

#[test]
fn a_bar_repeat_mark_is_a_change_of_its_own() {
    let old = bar_song(&[0, 1, 2]);
    let mut new = old.clone();
    let _ = new
        .set_simile_mark(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            Some(crate::SimileMark::Simple),
        )
        .unwrap();
    let diff = diff(&old, &new);
    assert_eq!(diff.bars.0[1], BarPair::Changed { old: 1, new: 1 });
    let TrackDiff::Matched { bars, .. } = &diff.tracks[0] else {
        panic!("{:?}", diff.tracks[0]);
    };
    assert_eq!(bars.len(), 1, "{bars:#?}");
    assert_eq!(
        bars[0].simile,
        Some((None, Some(crate::SimileMark::Simple)))
    );
    assert!(bars[0].voices.is_empty() && !bars[0].rhythm_changed);
}
