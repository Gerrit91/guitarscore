//! Playback that begins inside a note: what is written over the place is struck there, what
//! only rings on is not.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::sync::Arc;

use gscore_model::testing::{self, TestNote};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, NoteEffect, Song, StaffIndex, StringNumber, TrackIndex,
    VoiceIndex,
};
use gscore_play::{Click, Held, MidiEvent, PPQ, Scheduler, Sequence, count_in, lead_in};

const QUARTER: u64 = PPQ as u64;

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

/// The keys struck when playback begins or goes on at `tick`.
fn struck(song: &Song, tick: u64, held: Held) -> Vec<u8> {
    let sequence = Arc::new(Sequence::new(song, None).unwrap());
    let mut scheduler = Scheduler::new(sequence);
    let _ = scheduler.seek(tick, 0);
    let mut keys = Vec::new();
    scheduler.restrike(held, |timed| {
        if let MidiEvent::NoteOn { key, .. } = timed.event {
            keys.push(key);
        }
    });
    keys.sort_unstable();
    keys
}

/// A half note tied to another one.
fn tied() -> Song {
    let half = [TestNote::new(3, 2)];
    let mut song = testing::song_with_notes(&[(2, &half), (2, &half)]).unwrap();
    let _ = song.set_note_tie(at(0, 1), string(3), true).unwrap();
    song
}

#[test]
fn a_note_held_or_tied_over_the_place_is_struck() {
    let song = tied();
    for tick in [QUARTER, QUARTER + 7, 2 * QUARTER, 3 * QUARTER] {
        assert_eq!(struck(&song, tick, Held::WRITTEN), [57], "at {tick}");
    }
    assert!(struck(&song, 0, Held::WRITTEN).is_empty(), "it starts here");
    let over = 4 * QUARTER - 1;
    assert!(
        struck(&song, over, Held::WRITTEN).is_empty(),
        "nearly over: a click, not a note"
    );
}

#[test]
fn a_note_that_only_rings_on_is_not_struck_where_playback_begins() {
    let notes = [TestNote::new(3, 2), TestNote::new(6, 0)];
    let mut song = testing::song_with_notes(&[(4, &notes), (4, &[]), (2, &[])]).unwrap();
    for number in [3, 6] {
        let ring = NoteEffect::LetRing(true);
        let _ = song
            .set_note_effect(at(0, 0), string(number), ring)
            .unwrap();
    }
    assert!(struck(&song, QUARTER, Held::WRITTEN).is_empty());
    // Within its written length it is.
    assert_eq!(struck(&song, QUARTER / 2, Held::WRITTEN), [40, 57]);
    // After a pause it goes on ringing, unless playback began after it.
    assert_eq!(struck(&song, QUARTER, Held { since: 0 }), [40, 57]);
    assert!(struck(&song, QUARTER, Held { since: 1 }).is_empty());
}

#[test]
fn a_count_in_leads_into_the_held_note_with_its_bend_where_it_is() {
    let bent = [TestNote::new(3, 2).with_bend(4)];
    let song = testing::song_with_notes(&[(1, &bent)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let clicks = count_in(
        &song,
        at(0, 0),
        gscore_play::CountIn::default(),
        Click::default(),
    )
    .unwrap();
    let start = 2 * QUARTER;
    let led = lead_in(&sequence, &clicks, start);
    let ons: Vec<u64> = led
        .events
        .iter()
        .filter(|timed| matches!(timed.event, MidiEvent::NoteOn { key: 57, .. }))
        .map(|timed| timed.tick)
        .collect();
    assert_eq!(ons, [clicks.end], "the SoundFont strikes it with the song");
    let whole = sequence.performance.notes[0];
    let rest = led.performance.notes[0];
    assert_eq!((rest.start, rest.onset), (clicks.end, clicks.end));
    assert_eq!(rest.end - rest.start, whole.end - start);
    let (rest, whole) = (rest.pitch.unwrap(), whole.pitch.unwrap());
    for over in [0, QUARTER, 2 * QUARTER] {
        assert_eq!(rest.cents_at(over), whole.cents_at(start + over));
    }
    assert!(rest.cents_at(0) > 100.0, "the bend has arrived");
}
