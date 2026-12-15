//! Tests for bends over a held note: one note struck and tied over a barline, bent as one.

use crate::effects::{BendKind, BendPoint, BendShape};
use crate::interop::from_gp;
use crate::position::{
    BeatIndex, BeatPosition, MeasureIndex, StringNumber, TrackIndex, VoiceIndex,
};
use crate::test_support::{GUITAR_6, beat, measure, rest, song as gp_song, track};
use crate::views::NoteKind;
use crate::{Song, StaffIndex};

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string() -> StringNumber {
    StringNumber::new(2).unwrap()
}

fn point(position: u8, value: i8) -> BendPoint {
    BendPoint { position, value }
}

/// Two bars of quarter rests; the last beat of the first bar holds fret 14 on string 2,
/// tied into the first beat of the second.
fn held_over_barline() -> Song {
    let first = vec![rest(4), rest(4), rest(4), beat(4, &[(2, 14)])];
    let second = vec![rest(4), rest(4), rest(4), rest(4)];
    let mut song = from_gp(gp_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![first]), measure((4, 4), vec![second])],
    )]))
    .unwrap();
    let _ = song.set_note_tie(at(1, 0), string(), true).unwrap();
    song
}

fn bend_at(song: &Song, position: BeatPosition) -> Option<BendShape> {
    song.beat(position)?
        .notes()
        .find(|note| note.string().ok() == Some(string()))?
        .bend_shape()
}

#[test]
fn a_held_note_is_found_from_any_of_its_pieces() {
    let song = held_over_barline();
    assert_eq!(
        song.beat(at(1, 0)).unwrap().notes().next().unwrap().kind(),
        NoteKind::Tie
    );
    for from in [at(0, 3), at(1, 0)] {
        let pieces = song.held_note(from, string());
        let places: Vec<BeatPosition> = pieces.iter().map(|piece| piece.at).collect();
        assert_eq!(places, vec![at(0, 3), at(1, 0)]);
        assert!(
            pieces
                .iter()
                .all(|piece| (piece.length - 0.25).abs() < 1e-9)
        );
    }
    // A note that is not tied is a held note of its own; no note, none.
    assert_eq!(song.held_note(at(1, 1), string()).len(), 0);
}

#[test]
fn a_bend_over_the_held_note_is_split_into_its_pieces() {
    let mut song = held_over_barline();
    let full = BendShape::up(4).unwrap();
    let change = song.set_held_bend(at(1, 0), string(), Some(&full)).unwrap();
    // The first quarter rises half way, the tied one goes on from there.
    let first = bend_at(&song, at(0, 3)).unwrap();
    assert_eq!(first.kind, BendKind::Up);
    assert_eq!(first.points, vec![point(0, 0), point(12, 2)]);
    let second = bend_at(&song, at(1, 0)).unwrap();
    assert_eq!(second.kind, BendKind::Up);
    assert_eq!(second.points, vec![point(0, 2), point(12, 4)]);
    // Read back as one bend over the whole note.
    assert_eq!(song.held_bend(at(0, 3), string()), Some(full));
    // One undo takes back both pieces.
    song.revert(&change).unwrap();
    assert_eq!(bend_at(&song, at(0, 3)), None);
    assert_eq!(bend_at(&song, at(1, 0)), None);
}

/// A bend that is done within the first piece leaves the tied piece without a bend: as
/// Guitar Pro writes it, the tied note holds the bent pitch.
#[test]
fn a_tied_piece_that_only_holds_gets_no_bend() {
    let mut song = held_over_barline();
    let quick = BendShape::new(BendKind::Up, vec![point(0, 0), point(6, 4), point(12, 4)]).unwrap();
    let _ = song
        .set_held_bend(at(0, 3), string(), Some(&quick))
        .unwrap();
    let first = bend_at(&song, at(0, 3)).unwrap();
    assert_eq!(first.points, vec![point(0, 0), point(12, 4)]);
    assert_eq!(bend_at(&song, at(1, 0)), None);
    assert_eq!(song.held_bend(at(1, 0), string()), Some(quick));
}

/// A bend that rises over the held note and comes back in the tied piece: the tied piece
/// releases it.
#[test]
fn a_release_in_the_tied_piece_is_a_release() {
    let mut song = held_over_barline();
    let shape = BendShape::new(BendKind::Up, vec![point(0, 0), point(6, 4), point(12, 0)]).unwrap();
    let _ = song
        .set_held_bend(at(0, 3), string(), Some(&shape))
        .unwrap();
    let second = bend_at(&song, at(1, 0)).unwrap();
    assert_eq!(second.kind, BendKind::Release);
    assert_eq!(second.points, vec![point(0, 4), point(12, 0)]);
    assert_eq!(song.held_bend(at(0, 3), string()), Some(shape));
}

#[test]
fn removing_the_bend_clears_every_piece() {
    let mut song = held_over_barline();
    let _ = song
        .set_held_bend(at(0, 3), string(), Some(&BendShape::up(4).unwrap()))
        .unwrap();
    let _ = song.set_held_bend(at(1, 0), string(), None).unwrap();
    assert_eq!(bend_at(&song, at(0, 3)), None);
    assert_eq!(bend_at(&song, at(1, 0)), None);
    assert_eq!(song.held_bend(at(0, 3), string()), None);
}

/// A linear fall over a held note of uneven pieces reads back as the straight line drawn:
/// the pieces' values, rounded to whole quarter tones where they meet, add no corners.
#[test]
fn a_linear_fall_over_uneven_pieces_reads_back_straight() {
    let notes = [(2_i8, 14_i16)];
    let first = vec![
        beat(8, &notes),
        beat(4, &notes),
        beat(8, &notes),
        beat(2, &notes),
    ];
    let mut song = from_gp(gp_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![first])],
    )]))
    .unwrap();
    for tied in 1..4 {
        let _ = song.set_note_tie(at(0, tied), string(), true).unwrap();
    }
    let fall = BendShape::new(BendKind::Up, vec![point(0, 9), point(12, 0)]).unwrap();
    let _ = song.set_held_bend(at(0, 0), string(), Some(&fall)).unwrap();
    assert_eq!(
        song.held_bend(at(0, 2), string()).map(|shape| shape.points),
        Some(fall.points)
    );
}
