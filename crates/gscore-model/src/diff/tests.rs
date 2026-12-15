//! Tests for the structured song diff.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::Song;

#[test]
fn a_song_does_not_differ_from_itself() {
    let song = Song::new_score().unwrap();
    let diff = diff(&song, &song);
    assert!(diff.is_empty(), "{diff:#?}");
    assert!(diff.track_pairings().len() == song.track_count());
}

#[test]
fn fractions_reduce_and_handle_zero_denominators() {
    assert_eq!(
        Fraction::new(2, 4),
        Fraction {
            numerator: 1,
            denominator: 2
        }
    );
    assert_eq!(
        Fraction::new(3, 0),
        Fraction {
            numerator: 0,
            denominator: 1
        }
    );
    assert_eq!(Fraction::new(0, 0).numerator, 0);
}
