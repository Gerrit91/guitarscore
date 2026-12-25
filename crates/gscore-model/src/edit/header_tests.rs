//! Tests for the header and beat-switch edits of M14: rests, ties, tempo, signatures,
//! section markers and batches.

use crate::duration::TimeSignature;
use crate::interop::from_gp;
use crate::position::{
    BeatIndex, BeatPosition, MeasureIndex, StringNumber, TrackIndex, VoiceIndex,
};
use crate::style::TrackColor;
use crate::test_support::{GUITAR_6, beat, measure, rest, song as test_song, track};
use crate::views::BeatKind;
use crate::{Change, Song, differences};

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        staff: crate::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn assert_unchanged(before: &Song, song: &Song) {
    assert!(
        differences(before, song).is_empty(),
        "{:?}",
        differences(before, song)
    );
}

#[test]
fn a_beat_becomes_a_rest_and_undo_puts_its_notes_back() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[(1, 3), (2, 5)])]])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song.set_beat_rest(at(0)).unwrap();
    assert_eq!(song.beat(at(0)).unwrap().kind(), BeatKind::Rest);
    assert_eq!(song.beat(at(0)).unwrap().notes().count(), 0);
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_note_can_be_tied_and_untied() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[(1, 3)])]])],
    )]))
    .unwrap();
    let before = song.clone();
    let string = StringNumber::new(1).unwrap();
    let change = song.set_note_tie(at(0), string, true).unwrap();
    assert_eq!(
        song.beat(at(0)).unwrap().notes().next().unwrap().kind(),
        crate::NoteKind::Tie
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_note_tie(at(0), StringNumber::new(9).unwrap(), true)
            .is_err()
    );
}

#[test]
fn a_whole_beat_ties_every_note_of_a_chord() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure(
            (4, 4),
            vec![vec![
                beat(4, &[(1, 3), (2, 5)]),
                beat(4, &[(1, 3), (2, 5), (3, 2)]),
            ]],
        )],
    )]))
    .unwrap();
    let before = song.clone();
    assert_eq!(song.beat_tie_state(at(1)), Some(false));
    let change = song.set_beat_tie(at(1), true).unwrap();
    assert_eq!(song.beat_tie_state(at(1)), Some(true));
    // Strings 1 and 2 exist in the previous beat and continue; string 3 has nothing to
    // continue from, so it stays a normal note.
    for note in song.beat(at(1)).unwrap().notes() {
        let expected = if note.string().unwrap().get() == 3 {
            crate::NoteKind::Normal
        } else {
            crate::NoteKind::Tie
        };
        assert_eq!(
            note.kind(),
            expected,
            "string {}",
            note.string().unwrap().get()
        );
    }
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    // With no matching note in the previous beat there is nothing to tie.
    assert!(song.set_beat_tie(at(0), true).is_err());
}

#[test]
fn a_beat_with_one_note_holds_the_whole_chord_before_it() {
    // A chord, then a beat with one of its notes: tying the beat holds the whole chord.
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure(
            (4, 4),
            vec![vec![beat(4, &[(1, 3), (2, 5), (3, 2)]), beat(4, &[(2, 5)])]],
        )],
    )]))
    .unwrap();
    let before = song.clone();
    assert_eq!(song.beat_tie_state(at(1)), Some(false));
    let change = song.set_beat_tie(at(1), true).unwrap();
    assert_eq!(song.beat_tie_state(at(1)), Some(true));
    let held: Vec<(u8, u8)> = song
        .beat(at(1))
        .unwrap()
        .notes()
        .inspect(|note| assert_eq!(note.kind(), crate::NoteKind::Tie))
        .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
        .collect();
    assert_eq!(held.len(), 3, "{held:?}");
    assert!(held.contains(&(1, 3)) && held.contains(&(2, 5)) && held.contains(&(3, 2)));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    // Untying takes back the notes the tie added and leaves the beat's own note.
    let _ = song.set_beat_tie(at(1), true).unwrap();
    let _ = song.set_beat_tie(at(1), false).unwrap();
    assert_eq!(song.beat(at(1)).unwrap().notes().len(), 1);
}

#[test]
fn a_beat_text_is_set_changed_and_removed() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[(1, 3)])]])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song.set_beat_text(at(0), "Fermata").unwrap();
    assert_eq!(song.beat(at(0)).unwrap().text(), "Fermata");
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    let change = song.set_beat_text(at(0), "Long text").unwrap();
    let undo = song.set_beat_text(at(0), "").unwrap();
    assert_eq!(song.beat(at(0)).unwrap().text(), "");
    song.revert(&undo).unwrap();
    assert_eq!(song.beat(at(0)).unwrap().text(), "Long text");
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

/// A tempo change kept at the very end of a bar (as a Guitar Pro file can have it) falls
/// on the next bar's start: setting that bar's tempo replaces it, and undo brings it back.
#[test]
fn setting_a_bars_tempo_replaces_the_one_kept_at_the_end_of_the_bar_before() {
    let mut inner = test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]);
    inner.measure_headers[0].end_tempos = vec![(1.0, 150)];
    let mut song = from_gp(inner).unwrap();
    let change = song.set_measure_tempo(MeasureIndex::new(1), 90).unwrap();
    assert!(song.inner().measure_headers[0].end_tempos.is_empty());
    song.revert(&change).unwrap();
    assert_eq!(song.inner().measure_headers[0].end_tempos, vec![(1.0, 150)]);
}

#[test]
fn the_measure_tempo_changes_and_undo_restores_it() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song.set_measure_tempo(MeasureIndex::new(1), 144).unwrap();
    assert_eq!(
        song.tempo_change(MeasureIndex::new(1)),
        Some(144),
        "the sequence reads the header tempo"
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(song.set_measure_tempo(MeasureIndex::new(0), 0).is_err());
    assert!(song.set_measure_tempo(MeasureIndex::new(9), 120).is_err());
}

/// A hidden tempo shows when the user sets it, and hides again when that is undone.
#[test]
fn a_tempo_the_user_sets_is_shown() {
    let bars = vec![measure((4, 4), vec![]), measure((4, 4), vec![])];
    let mut inner = test_song(vec![track("Guitar", GUITAR_6, bars)]);
    inner.hide_tempo = true;
    inner.measure_headers[1].tempo = 90;
    inner.measure_headers[1].hide_tempo = true;
    let mut song = from_gp(inner).unwrap();
    let first = MeasureIndex::new(0);
    for (measure, at) in [(0, first), (1, MeasureIndex::new(1))] {
        assert!(song.tempo_is_hidden(at));
        let before = song.clone();
        let change = song.set_measure_tempo(at, 144).unwrap();
        assert!(!song.tempo_is_hidden(at), "bar {measure}");
        song.revert(&change).unwrap();
        assert_unchanged(&before, &song);
    }
    let change = song.set_tempo(100).unwrap();
    assert!(!song.tempo_is_hidden(first));
    song.revert(&change).unwrap();
    assert!(song.tempo_is_hidden(first));
}

#[test]
fn a_time_signature_reaches_every_track_and_undoes() {
    let mut song = from_gp(test_song(vec![
        track("Guitar", GUITAR_6, vec![measure((4, 4), vec![])]),
        track("Bass", GUITAR_6, vec![measure((4, 4), vec![])]),
    ]))
    .unwrap();
    let before = song.clone();
    let change = song.set_time_signature(MeasureIndex::new(0), 3, 4).unwrap();
    assert_eq!(
        song.track(TrackIndex::new(1))
            .unwrap()
            .measure(MeasureIndex::new(0))
            .unwrap()
            .time_signature()
            .unwrap(),
        TimeSignature::new(3, 4).unwrap()
    );
    let stamp = song.measure_stamp(MeasureIndex::new(0));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    // Undo changes the layout back, so cached layouts must not be reused.
    assert_ne!(song.measure_stamp(MeasureIndex::new(0)), stamp);
    assert!(song.set_time_signature(MeasureIndex::new(0), 4, 3).is_err());
    assert!(song.set_time_signature(MeasureIndex::new(9), 4, 4).is_err());
}

#[test]
fn a_key_signature_reaches_every_track_and_undoes() {
    let mut song = from_gp(test_song(vec![
        track("Guitar", GUITAR_6, vec![measure((4, 4), vec![])]),
        track("Bass", GUITAR_6, vec![measure((4, 4), vec![])]),
    ]))
    .unwrap();
    let before = song.clone();
    let change = song
        .set_key_signature(MeasureIndex::new(0), 2, true)
        .unwrap();
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_key_signature(MeasureIndex::new(0), 8, false)
            .is_err()
    );
}

#[test]
fn a_section_marker_is_set_and_removed() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song
        .set_section(MeasureIndex::new(1), "Chorus", TrackColor::new(0x00FF00))
        .unwrap();
    let section = song.section(MeasureIndex::new(1)).unwrap();
    assert_eq!(section.title, "Chorus");
    assert_eq!(section.color, TrackColor::new(0x00FF00));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    let change = song
        .set_section(MeasureIndex::new(0), "Intro", TrackColor::DEFAULT)
        .unwrap();
    let remove = song
        .set_section(MeasureIndex::new(0), "", TrackColor::DEFAULT)
        .unwrap();
    assert!(song.section(MeasureIndex::new(0)).is_none());
    song.revert(&remove).unwrap();
    assert!(song.section(MeasureIndex::new(0)).is_some());
    song.revert(&change).unwrap();
    assert!(song.section(MeasureIndex::new(0)).is_none());
    assert!(
        song.set_section(MeasureIndex::new(0), &"x".repeat(300), TrackColor::DEFAULT)
            .is_err()
    );
}

#[test]
fn repeat_signs_and_endings_are_set_and_undone() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    let repeat = crate::Repeat {
        start: true,
        end_repeats: Some(2),
        endings: 0b10,
    };
    let change = song.set_repeat(MeasureIndex::new(1), repeat).unwrap();
    assert_eq!(song.repeat(MeasureIndex::new(1)), Some(repeat));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_repeat(
            MeasureIndex::new(0),
            crate::Repeat {
                end_repeats: Some(0),
                ..crate::Repeat::default()
            },
        )
        .is_err()
    );
    assert!(
        song.set_repeat(MeasureIndex::new(9), crate::Repeat::default())
            .is_err()
    );
}

#[test]
fn a_double_barline_is_set_and_undone() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song.set_double_bar(MeasureIndex::new(0), true).unwrap();
    assert_eq!(song.double_bar(MeasureIndex::new(0)), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(song.set_double_bar(MeasureIndex::new(9), true).is_err());
}

#[test]
fn a_feel_is_set_and_undone() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    let change = song
        .set_feel(MeasureIndex::new(1), crate::Feel::Eighth)
        .unwrap();
    assert_eq!(song.feel(MeasureIndex::new(1)), Some(crate::Feel::Eighth));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    let change = song
        .set_feel(MeasureIndex::new(0), crate::Feel::DottedEighth)
        .unwrap();
    assert_eq!(
        song.feel(MeasureIndex::new(0)),
        Some(crate::Feel::DottedEighth)
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_feel(MeasureIndex::new(9), crate::Feel::None)
            .is_err()
    );
}

#[test]
fn a_fermata_is_set_and_undone() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let start = crate::Duration::ZERO;
    let before = song.clone();
    let change = song
        .set_fermata(MeasureIndex::new(1), start, Some(crate::Fermata::Long))
        .unwrap();
    assert_eq!(
        song.fermata_at(MeasureIndex::new(1), start),
        Some(crate::Fermata::Long)
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    let change = song
        .set_fermata(MeasureIndex::new(0), start, Some(crate::Fermata::Short))
        .unwrap();
    let remove = song.set_fermata(MeasureIndex::new(0), start, None).unwrap();
    assert!(song.fermatas(MeasureIndex::new(0)).is_empty());
    song.revert(&remove).unwrap();
    assert_eq!(
        song.fermata_at(MeasureIndex::new(0), start),
        Some(crate::Fermata::Short)
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_fermata(MeasureIndex::new(9), start, Some(crate::Fermata::Medium))
            .is_err()
    );
}

#[test]
fn a_bar_holds_a_fermata_on_each_of_several_beats() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![])],
    )]))
    .unwrap();
    let bar = MeasureIndex::new(0);
    let last = crate::Duration::new(3, 4).unwrap();
    let _ = song
        .set_fermata(bar, last, Some(crate::Fermata::Long))
        .unwrap();
    let _ = song
        .set_fermata(bar, crate::Duration::ZERO, Some(crate::Fermata::Short))
        .unwrap();
    assert_eq!(
        song.fermatas(bar),
        vec![
            (crate::Fermata::Short, crate::Duration::ZERO),
            (crate::Fermata::Long, last)
        ]
    );
    // Guitar Pro counts the offset in quarter notes: the fourth beat is "3/1".
    let offsets: Vec<&str> = song.inner().measure_headers[0]
        .fermatas
        .iter()
        .map(|(_, offset, _)| offset.as_str())
        .collect();
    assert_eq!(offsets, ["0/1", "3/1"]);
    // Clearing one keeps the other; setting one again replaces it.
    let _ = song.set_fermata(bar, crate::Duration::ZERO, None).unwrap();
    let _ = song
        .set_fermata(bar, last, Some(crate::Fermata::Medium))
        .unwrap();
    assert_eq!(song.fermatas(bar), vec![(crate::Fermata::Medium, last)]);
}

#[test]
fn directions_are_set_in_order_and_undone() {
    use crate::Direction as D;
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
    )]))
    .unwrap();
    let before = song.clone();
    // Kept in the canonical order (targets first), each sign once.
    let change = song
        .set_directions(MeasureIndex::new(1), &[D::DaCoda, D::Segno, D::DaCoda])
        .unwrap();
    assert_eq!(song.directions(MeasureIndex::new(1)), [D::Segno, D::DaCoda]);
    let clear = song.set_directions(MeasureIndex::new(1), &[]).unwrap();
    assert!(song.directions(MeasureIndex::new(1)).is_empty());
    song.revert(&clear).unwrap();
    assert_eq!(song.directions(MeasureIndex::new(1)), [D::Segno, D::DaCoda]);
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert!(
        song.set_directions(MeasureIndex::new(9), &[D::Fine])
            .is_err()
    );
}

#[test]
fn a_batch_undoes_its_parts_in_reverse() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[(1, 3)])]])],
    )]))
    .unwrap();
    let before = song.clone();
    let first = song
        .set_note(
            at(0),
            StringNumber::new(2).unwrap(),
            crate::Fret::new(7).unwrap(),
        )
        .unwrap();
    let second = song.set_measure_tempo(MeasureIndex::new(0), 90).unwrap();
    let batch = Change::batch(vec![first, second]);
    assert_eq!(song.beat(at(0)).unwrap().notes().count(), 2);
    song.revert(&batch).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_second_voice_is_created_for_its_first_beat() {
    use crate::duration::NoteValue;
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[])]])],
    )]))
    .unwrap();
    let quarter = NoteValue::new(4, 0, None).unwrap();
    let at = BeatPosition {
        staff: crate::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(1),
        beat: BeatIndex::new(0),
    };
    let change = song.insert_beat(at, quarter).unwrap();
    assert_eq!(
        song.track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(0))
            .unwrap()
            .voices()
            .len(),
        2
    );
    song.revert(&change).unwrap();
    assert_eq!(
        song.track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(0))
            .unwrap()
            .voices()
            .len(),
        1
    );
}

#[test]
fn free_time_is_set_and_undone() {
    let mut song = from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![beat(4, &[(1, 3)])]])],
    )]))
    .unwrap();
    let before = song.clone();
    assert_eq!(song.free_time(MeasureIndex::new(0)), Some(false));
    let change = song.set_free_time(MeasureIndex::new(0), true).unwrap();
    assert_eq!(song.free_time(MeasureIndex::new(0)), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

fn at_measure(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        measure: MeasureIndex::new(measure),
        ..at(beat)
    }
}

/// A song of `bars` 4/4 bars, each four quarter-note rests.
fn bars(bars: usize) -> Song {
    let measures = (0..bars)
        .map(|_| measure((4, 4), vec![vec![rest(4), rest(4), rest(4), rest(4)]]))
        .collect();
    from_gp(test_song(vec![track("Guitar", GUITAR_6, measures)])).unwrap()
}

#[test]
fn a_tie_in_an_empty_bar_creates_the_note_from_the_previous_bar() {
    let mut song = bars(2);
    let string = StringNumber::new(1).unwrap();
    let _ = song
        .set_note(at_measure(0, 3), string, crate::Fret::new(3).unwrap())
        .unwrap();
    let before = song.clone();
    let empty = at_measure(1, 0);
    assert_eq!(song.note_tie_state(empty, string), Some(false));
    let change = song.set_note_tie(empty, string, true).unwrap();
    let note = song
        .beat(empty)
        .unwrap()
        .notes()
        .next()
        .expect("the tie created the note");
    assert_eq!(note.kind(), crate::NoteKind::Tie);
    assert_eq!(note.fret().unwrap().get(), 3, "the previous bar's fret");
    assert_eq!(song.note_tie_state(empty, string), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_beat_tie_in_an_empty_bar_ties_the_previous_chord() {
    let mut song = bars(2);
    let previous = at_measure(0, 3);
    let _ = song
        .set_note(
            previous,
            StringNumber::new(1).unwrap(),
            crate::Fret::new(3).unwrap(),
        )
        .unwrap();
    let _ = song
        .set_note(
            previous,
            StringNumber::new(2).unwrap(),
            crate::Fret::new(5).unwrap(),
        )
        .unwrap();
    let before = song.clone();
    let empty = at_measure(1, 0);
    assert_eq!(song.beat_tie_state(empty), Some(false));
    let change = song.set_beat_tie(empty, true).unwrap();
    let notes: Vec<(u8, crate::NoteKind, u8)> = song
        .beat(empty)
        .unwrap()
        .notes()
        .map(|note| {
            (
                note.string().unwrap().get(),
                note.kind(),
                note.fret().unwrap().get(),
            )
        })
        .collect();
    assert_eq!(
        notes,
        vec![(1, crate::NoteKind::Tie, 3), (2, crate::NoteKind::Tie, 5)]
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_tie_reaches_back_across_rests_and_bars() {
    // A note on the last beat of bar 1; the cursor two bars later, on a beat with nothing
    // before it in its bar. Guitar Pro still ties to that note.
    let mut song = bars(3);
    let string = StringNumber::new(1).unwrap();
    let _ = song
        .set_note(at_measure(0, 3), string, crate::Fret::new(5).unwrap())
        .unwrap();
    let at = at_measure(2, 2);
    let before = song.clone();
    assert_eq!(song.note_tie_state(at, string), Some(false));
    let change = song.set_note_tie(at, string, true).unwrap();
    let note = song
        .beat(at)
        .unwrap()
        .notes()
        .next()
        .expect("the tie created the note");
    assert_eq!(note.kind(), crate::NoteKind::Tie);
    assert_eq!(note.fret().unwrap().get(), 5, "the last note's fret");
    assert_eq!(song.note_tie_state(at, string), Some(true));
    // As in Guitar Pro, every beat in between holds the note as a tie: one chain, no tie
    // across a rest.
    for gap in [
        at_measure(1, 0),
        at_measure(1, 1),
        at_measure(1, 2),
        at_measure(1, 3),
        at_measure(2, 0),
        at_measure(2, 1),
    ] {
        let held = song
            .beat(gap)
            .unwrap()
            .notes()
            .next()
            .expect("a tie fills it");
        assert_eq!(
            (held.kind(), held.fret().unwrap().get()),
            (crate::NoteKind::Tie, 5)
        );
    }
    // Untying turns it back into a normal note.
    let untied = song.set_note_tie(at, string, false).unwrap();
    assert_eq!(song.note_tie_state(at, string), Some(false));
    song.revert(&untied).unwrap();
    assert_eq!(song.note_tie_state(at, string), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_beat_tie_reaches_back_across_rests_and_bars() {
    let mut song = bars(3);
    let chord = at_measure(0, 0);
    let _ = song
        .set_note(
            chord,
            StringNumber::new(1).unwrap(),
            crate::Fret::new(3).unwrap(),
        )
        .unwrap();
    let _ = song
        .set_note(
            chord,
            StringNumber::new(2).unwrap(),
            crate::Fret::new(5).unwrap(),
        )
        .unwrap();
    let at = at_measure(2, 1);
    let before = song.clone();
    assert_eq!(song.beat_tie_state(at), Some(false));
    let change = song.set_beat_tie(at, true).unwrap();
    let notes: Vec<(u8, crate::NoteKind, u8)> = song
        .beat(at)
        .unwrap()
        .notes()
        .map(|note| {
            (
                note.string().unwrap().get(),
                note.kind(),
                note.fret().unwrap().get(),
            )
        })
        .collect();
    assert_eq!(
        notes,
        vec![(1, crate::NoteKind::Tie, 3), (2, crate::NoteKind::Tie, 5)]
    );
    assert_eq!(song.beat_tie_state(at), Some(true));
    // The whole chord is held through the rests in between.
    for gap in [at_measure(0, 1), at_measure(1, 2), at_measure(2, 0)] {
        let held: Vec<(u8, crate::NoteKind)> = song
            .beat(gap)
            .unwrap()
            .notes()
            .map(|note| (note.string().unwrap().get(), note.kind()))
            .collect();
        assert_eq!(
            held,
            vec![(1, crate::NoteKind::Tie), (2, crate::NoteKind::Tie)],
            "{gap}"
        );
    }
    // The tile unties the whole chord again and takes the artificial chord out: the beat
    // is the rest it was before the tie.
    let untied = song.set_beat_tie(at, false).unwrap();
    assert_eq!(song.beat(at).unwrap().notes().count(), 0);
    assert_eq!(song.beat(at).unwrap().kind(), BeatKind::Rest);
    for gap in [at_measure(0, 1), at_measure(1, 2), at_measure(2, 0)] {
        assert_eq!(
            song.beat(gap).unwrap().notes().count(),
            0,
            "{gap} is a rest again"
        );
    }
    song.revert(&untied).unwrap();
    assert_eq!(song.beat_tie_state(at), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_chord_tie_reaches_each_string_back_to_its_own_last_note() {
    // String 1 last played a beat before the target, string 2 two beats before it: the
    // ties are as long as each string needs, and the beat in between holds string 2 too.
    let mut song = bars(2);
    let string_1 = StringNumber::new(1).unwrap();
    let string_2 = StringNumber::new(2).unwrap();
    let chord = at_measure(0, 0);
    for (string, fret) in [(string_1, 3), (string_2, 5)] {
        let _ = song
            .set_note(chord, string, crate::Fret::new(fret).unwrap())
            .unwrap();
    }
    let middle = at_measure(0, 1);
    let _ = song
        .set_note(middle, string_1, crate::Fret::new(4).unwrap())
        .unwrap();
    let target = at_measure(0, 2);
    for (string, fret) in [(string_1, 4), (string_2, 5)] {
        let _ = song
            .set_note(target, string, crate::Fret::new(fret).unwrap())
            .unwrap();
    }
    let before = song.clone();
    let change = song.set_beat_tie(target, true).unwrap();
    for (position, expected) in [
        (
            middle,
            vec![(1, crate::NoteKind::Normal), (2, crate::NoteKind::Tie)],
        ),
        (
            target,
            vec![(1, crate::NoteKind::Tie), (2, crate::NoteKind::Tie)],
        ),
    ] {
        let notes: Vec<(u8, crate::NoteKind)> = song
            .beat(position)
            .unwrap()
            .notes()
            .map(|note| (note.string().unwrap().get(), note.kind()))
            .collect();
        assert_eq!(notes, expected, "{position}");
    }
    assert_eq!(
        song.beat(middle)
            .unwrap()
            .notes()
            .find(|note| note.string().ok() == Some(string_2))
            .and_then(|note| note.fret().ok())
            .map(crate::Fret::get),
        Some(5),
        "the longer tie holds the note string 2 last played"
    );
    // Untying gives back the rests and the normal notes exactly.
    let untied = song.set_beat_tie(target, false).unwrap();
    assert_unchanged(&before, &song);
    song.revert(&untied).unwrap();
    assert_eq!(song.beat_tie_state(target), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn untying_a_note_from_far_back_gives_the_rests_back() {
    let mut song = bars(3);
    let string = StringNumber::new(1).unwrap();
    let _ = song
        .set_note(at_measure(0, 3), string, crate::Fret::new(5).unwrap())
        .unwrap();
    let at = at_measure(2, 2);
    let before = song.clone();
    let change = song.set_note_tie(at, string, true).unwrap();
    let untied = song.set_note_tie(at, string, false).unwrap();
    // The created tied note and every rest-filling tie are gone.
    assert_eq!(song.beat(at).unwrap().notes().count(), 0);
    for gap in [
        at_measure(1, 0),
        at_measure(1, 1),
        at_measure(1, 2),
        at_measure(1, 3),
        at_measure(2, 0),
        at_measure(2, 1),
    ] {
        assert_eq!(
            song.beat(gap).unwrap().notes().count(),
            0,
            "{gap} is a rest again"
        );
    }
    assert_unchanged(&before, &song);
    // Undo puts every tie back, and the original is still one command away.
    song.revert(&untied).unwrap();
    assert_eq!(song.note_tie_state(at, string), Some(true));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn untying_one_chain_leaves_a_tie_made_before_it() {
    // A tie from bar 1 to bar 2, then a second from there to bar 3. Taking the second off
    // must not dissolve the first.
    let mut song = bars(2);
    let string = StringNumber::new(1).unwrap();
    let _ = song
        .set_note(at_measure(0, 0), string, crate::Fret::new(3).unwrap())
        .unwrap();
    let first = at_measure(0, 1);
    let _ = song.set_note_tie(first, string, true).unwrap();
    let second = at_measure(1, 1);
    let _ = song.set_note_tie(second, string, true).unwrap();
    let untied = song.set_note_tie(second, string, false).unwrap();
    assert_eq!(
        song.beat(first).unwrap().notes().next().unwrap().kind(),
        crate::NoteKind::Tie,
        "the first tie is still there"
    );
    assert_eq!(
        song.beat(at_measure(1, 0)).unwrap().notes().count(),
        0,
        "the second chain's fill is gone"
    );
    assert_eq!(song.beat(second).unwrap().notes().count(), 0);
    song.revert(&untied).unwrap();
    assert_eq!(song.note_tie_state(second, string), Some(true));
}

#[test]
fn a_tie_at_an_impossible_position_fails_at_once() {
    // A hostile position must not walk down from a huge measure index to zero.
    let mut song = bars(1);
    let at = BeatPosition {
        measure: MeasureIndex::new(usize::MAX),
        ..at(0)
    };
    let string = StringNumber::new(1).unwrap();
    assert_eq!(song.note_tie_state(at, string), None);
    assert_eq!(song.beat_tie_state(at), None);
    assert!(song.set_note_tie(at, string, true).is_err());
    assert!(song.set_beat_tie(at, true).is_err());
    assert!(song.set_beat_tie(at, false).is_err());
}

#[test]
fn a_tie_in_a_later_beat_of_a_bar_reaches_the_note_before_a_rest() {
    let mut song = bars(1);
    let string = StringNumber::new(1).unwrap();
    let _ = song
        .set_note(at(0), string, crate::Fret::new(2).unwrap())
        .unwrap();
    // Beats 1 to 2 are rests; beat 3 ties back to beat 0, and the rests become ties.
    let last = at(3);
    let change = song.set_note_tie(last, string, true).unwrap();
    for beat in 1..=3 {
        let note = song.beat(at(beat)).unwrap().notes().next().unwrap();
        assert_eq!(note.kind(), crate::NoteKind::Tie);
        assert_eq!(note.fret().unwrap().get(), 2);
    }
    song.revert(&change).unwrap();
    for beat in 1..=3 {
        assert!(
            song.beat(at(beat)).unwrap().notes().next().is_none(),
            "beat {beat}"
        );
    }
    // With no earlier note at all, the tie still fails as before.
    assert!(
        song.set_note_tie(at(3), StringNumber::new(4).unwrap(), true)
            .is_err()
    );
}

#[test]
fn a_time_signature_set_here_leaves_the_following_bar_alone() {
    let mut song = bars(3);
    let signature = |song: &Song, measure: usize| {
        song.track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(measure))
            .unwrap()
            .time_signature()
            .unwrap()
            .numerator()
    };
    let change = song
        .set_time_signature_here(MeasureIndex::new(0), 6, 4)
        .unwrap();
    assert_eq!(signature(&song, 0), 6);
    assert_eq!(signature(&song, 1), 4, "the next bar keeps its signature");
    song.revert(&change).unwrap();
    assert_eq!(signature(&song, 0), 4);
}

#[test]
fn clearing_a_note_clears_the_notes_tied_to_it_across_the_barline() {
    let mut song = bars(2);
    let string = StringNumber::new(1).unwrap();
    let other = StringNumber::new(2).unwrap();
    let fret = |value| crate::Fret::new(value).unwrap();
    // A note on beat 2 held into the next bar (beats 3, 4 and the next bar's 1 tied), a
    // chord note on another string in between, and a new note after the tie.
    let _ = song.set_note(at_measure(0, 1), string, fret(3)).unwrap();
    let _ = song.set_note(at_measure(0, 2), other, fret(5)).unwrap();
    let _ = song.set_note_tie(at_measure(1, 0), string, true).unwrap();
    let _ = song.set_note(at_measure(1, 2), string, fret(7)).unwrap();
    let before = song.clone();
    let tied = |song: &Song, position: BeatPosition| {
        song.beat(position)
            .unwrap()
            .notes()
            .any(|note| note.string().ok() == Some(string))
    };
    assert!(tied(&song, at_measure(0, 3)) && tied(&song, at_measure(1, 0)));

    let change = song.clear_note_and_ties(at_measure(0, 1), string).unwrap();
    for position in [
        at_measure(0, 1),
        at_measure(0, 2),
        at_measure(0, 3),
        at_measure(1, 0),
    ] {
        assert!(
            !tied(&song, position),
            "{position} still plays the held note"
        );
    }
    // The other string's note and the note after the tie stay.
    assert!(
        song.beat(at_measure(0, 2))
            .unwrap()
            .notes()
            .any(|note| note.string().ok() == Some(other))
    );
    assert!(tied(&song, at_measure(1, 2)));
    assert_eq!(song.beat(at_measure(1, 0)).unwrap().kind(), BeatKind::Rest);
    // One undo brings the whole tie back.
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

/// A bar's own beam groups fit its time signature only: another signature drops them, the
/// same one keeps them, and undo brings them back.
#[test]
fn a_new_time_signature_drops_the_bars_beam_groups() {
    let notes = vec![measure((6, 4), vec![vec![beat(4, &[(1, 3)])]])];
    let mut inner = test_song(vec![track("Guitar", GUITAR_6, notes)]);
    gscore_gp::set_beam_groups(&mut inner.measure_headers[0].x_properties, &[6, 6]);
    let mut song = from_gp(inner).unwrap();
    let before = song.clone();
    let bar = MeasureIndex::new(0);
    let _ = song.set_time_signature(bar, 6, 4).unwrap();
    assert_eq!(song.beam_groups(bar), [6, 6]);
    let change = song.set_time_signature(bar, 4, 4).unwrap();
    assert!(song.beam_groups(bar).is_empty());
    song.revert(&change).unwrap();
    assert_eq!(song.beam_groups(bar), [6, 6]);
    assert_unchanged(&before, &song);
}
