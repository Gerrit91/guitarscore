//! Messages for the player's MIDI device along a song.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
#![allow(unused_crate_dependencies)]

use gscore_model::testing::{self, TestNote};
use gscore_model::{
    MeasureIndex, MidiAction, MidiMessage, Song, SoundEntry, SoundSwitch, TrackIndex,
};
use gscore_play::{DEVICE_TRACK, PPQ, Sequence, device_events, device_message};

const TRACK: TrackIndex = TrackIndex::new(0);
const BAR: u64 = 4 * PPQ as u64;

fn program(program: u8) -> MidiMessage {
    MidiMessage::new(1, MidiAction::Program(program))
}

fn control(controller: u8, value: u8) -> MidiMessage {
    MidiMessage::new(1, MidiAction::Control(controller, value))
}

/// What `song` sends: the tick and the message.
fn sent(song: &Song, sounds: &[(usize, usize, Vec<MidiMessage>)]) -> Vec<(u64, MidiMessage)> {
    let sequence = Sequence::new(song, None).unwrap();
    device_events(song, &sequence.measures, sounds)
        .iter()
        .map(|event| (event.tick, device_message(event.event).unwrap()))
        .collect()
}

fn point(song: &mut Song, bar: usize, position: f32, messages: &[MidiMessage]) {
    let _ = song
        .set_midi_point(TRACK, MeasureIndex::new(bar), position, Some(messages))
        .unwrap();
}

fn switch(song: &mut Song, bar: usize, sound: usize) {
    let switch = SoundSwitch::new(0.0, sound, None);
    let _ = song
        .set_sound_switch(TRACK, MeasureIndex::new(bar), switch)
        .unwrap();
}

/// Bars with a repeat from bar `first` to bar `last`, and a second sound.
fn repeated(bars: usize, first: usize, last: usize) -> Song {
    let marks = [(first, true, -1, 0), (last, false, 1, 0)];
    let mut song = testing::song_with_repeats(bars, &marks).unwrap();
    let lead = SoundEntry {
        name: "Lead".to_owned(),
        ..SoundEntry::default()
    };
    let _ = song.add_track_sound(TRACK, lead).unwrap();
    song
}

#[test]
fn sounds_and_points_send_their_messages_and_a_muted_track_too() {
    let note = [TestNote::new(3, 2)];
    let mut song = testing::song_with_notes(&[(1, &note)]).unwrap();
    point(&mut song, 0, 0.5, &[control(69, 2), control(70, 1)]);
    let sounds = [(0, 0, vec![program(1)])];
    let expected = vec![
        (0, program(1)),
        (BAR / 2, control(69, 2)),
        (BAR / 2, control(70, 1)),
    ];
    assert_eq!(sent(&song, &sounds), expected);
    let _ = song.set_track_mute(TRACK, true).unwrap();
    assert_eq!(sent(&song, &sounds), expected);
}

#[test]
fn a_sound_written_again_switches_the_device_back() {
    let mut song = repeated(4, 3, 3);
    switch(&mut song, 0, 0);
    point(&mut song, 1, 0.0, &[program(9)]);
    switch(&mut song, 2, 0);
    let sent = sent(&song, &[(0, 0, vec![program(1)])]);
    let expected = [(0, program(1)), (BAR, program(9)), (2 * BAR, program(1))];
    assert_eq!(sent[..3], expected);
}

#[test]
fn a_repeated_bar_begins_with_what_it_began_with() {
    // Bars 2 and 3 are played twice; the lead comes in bar 3.
    let mut song = repeated(4, 1, 2);
    switch(&mut song, 2, 1);
    point(&mut song, 0, 0.0, &[control(5, 1)]);
    let clean = vec![program(1), control(69, 0)];
    let lead = vec![program(2), control(69, 1)];
    let sent = sent(&song, &[(0, 0, clean), (0, 1, lead)]);
    let expected = vec![
        (0, program(1)),
        (0, control(69, 0)),
        (0, control(5, 1)),
        (2 * BAR, program(2)),
        (2 * BAR, control(69, 1)),
        // Back: another program may have changed the controllers, so they follow it.
        (3 * BAR, program(1)),
        (3 * BAR, control(69, 0)),
        (3 * BAR, control(5, 1)),
        (4 * BAR, program(2)),
        (4 * BAR, control(69, 1)),
    ];
    assert_eq!(sent, expected);
}

#[test]
fn the_setup_is_the_last_of_each_kind_and_no_notes_go_there() {
    let note = [TestNote::new(3, 2)];
    let mut song = testing::song_with_notes(&[(1, &note)]).unwrap();
    point(&mut song, 0, 0.0, &[program(1), control(69, 1)]);
    point(&mut song, 0, 0.25, &[control(69, 2)]);
    point(&mut song, 0, 0.5, &[program(3)]);
    let sequence = Sequence::new(&song, None).unwrap();
    let events = device_events(&song, &sequence.measures, &[]);
    let plain = sequence.channels().len();
    let sequence = sequence.with_device_events(&events);
    assert_eq!(sequence.channels().len(), plain, "never silenced");
    let setup = |tick: u64| -> Vec<MidiMessage> {
        let setup = sequence.setup_at(tick);
        let device = setup.filter(|event| event.track == DEVICE_TRACK);
        device
            .map(|event| device_message(event.event).unwrap())
            .collect()
    };
    assert_eq!(setup(0), [program(1), control(69, 1)]);
    assert_eq!(setup(BAR / 8), [program(1), control(69, 1)]);
    // What comes at the place itself is not sent before it.
    assert_eq!(setup(BAR / 4), [program(1)]);
    assert_eq!(setup(BAR / 2), [control(69, 2)]);
    assert_eq!(setup(BAR), [control(69, 2), program(3)]);
}

/// Two devices on one port: another preset on one leaves the other alone.
#[test]
fn channels_are_apart_and_all_means_each() {
    let on = |channel, action| MidiMessage::new(channel, action);
    let mut song = repeated(3, 1, 1);
    let start = [
        on(1, MidiAction::Program(1)),
        on(2, MidiAction::Program(2)),
        on(2, MidiAction::Control(7, 5)),
    ];
    point(&mut song, 0, 0.0, &start);
    point(&mut song, 1, 0.5, &[on(1, MidiAction::Program(9))]);
    let back: Vec<_> = sent(&song, &[]);
    let back: Vec<_> = back.iter().filter(|(tick, _)| *tick == 2 * BAR).collect();
    assert_eq!(back, [&(2 * BAR, start[0])]);
    let mut song = testing::song_with_notes(&[(1, &[])]).unwrap();
    point(
        &mut song,
        0,
        0.0,
        &[on(MidiMessage::ALL, MidiAction::Program(4))],
    );
    let channels: Vec<u8> = sent(&song, &[])
        .iter()
        .map(|(_, one)| one.channel)
        .collect();
    assert_eq!(channels, (1..=16).collect::<Vec<u8>>());
}
