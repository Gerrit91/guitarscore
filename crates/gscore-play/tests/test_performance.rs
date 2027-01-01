//! The engine-neutral performance: strings, frets, attacks and techniques of every note, as
//! a modelled guitar needs them, and the MIDI sequence derived from the same notes.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use gscore_model::testing::{self, TestNote};
use gscore_model::{
    BeatEffect, BeatIndex, BeatPosition, BendShape, Fret, HarmonicKind, InstrumentKind,
    MeasureIndex, NoteEffect, Repeat, SlapKind, SlideKind, Song, SoundEntry, SoundSwitch,
    StringNumber, StrokeDirection, TrackIndex, Trill, TrillSpeed, Vibrato, VoiceIndex,
};
use gscore_play::{
    Attack, Click, MidiEvent, PPQ, Performance, PlayedNote, Sequence, count_in, lead_in,
};

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

fn open(relative: &str) -> Song {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative);
    gscore_io::import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song
}

/// Two quarter notes on string 3: fret 5, then fret 7.
fn two_notes() -> Song {
    testing::song_with_notes(&[(4, &[TestNote::new(3, 5)]), (4, &[TestNote::new(3, 7)])]).unwrap()
}

fn notes(song: &Song) -> Vec<PlayedNote> {
    Performance::new(song, None).unwrap().notes
}

#[test]
fn a_sound_switch_puts_its_notes_in_their_own_lane() {
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 5)])]).unwrap();
    let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
    let second = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(1),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_note(second, string(3), Fret::new(7).unwrap())
        .unwrap();
    let _ = song
        .add_track_sound(
            TrackIndex::new(0),
            SoundEntry {
                name: "Lead".to_owned(),
                path: String::new(),
                role: None,
                program: Some(30),
            },
        )
        .unwrap();
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .unwrap();

    let performance = Performance::new(&song, None).unwrap();
    let track = &performance.tracks[0];
    assert_eq!(track.lanes.len(), 2);
    assert_eq!(track.lanes[0].sound.program, track.sound.program);
    assert_eq!(track.lanes[1].sound.program, 30);
    assert_eq!(track.sound_changes.len(), 1);
    assert_eq!(track.sound_changes[0].lane, 1);
    let lanes: Vec<usize> = performance.notes.iter().map(|note| note.lane).collect();
    assert_eq!(
        lanes,
        [0, 1],
        "the second bar's note plays the second sound"
    );
}

/// The mixer is told which of a drum track's sounds plays, wherever playback starts.
#[test]
fn a_drum_tracks_change_of_sound_reaches_the_mixer() {
    use gscore_play::{MidiEvent, Sequence, controller};
    let mut song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 3).unwrap();
    let track = TrackIndex::new(1);
    let _ = song.set_track_drums(track, true).unwrap();
    let second = SoundEntry {
        name: "Jazz".to_owned(),
        path: String::new(),
        role: None,
        program: Some(32),
    };
    let told = |sequence: &Sequence, from: u64| {
        let setup = sequence.setup_at(from);
        let value = setup.filter_map(|timed| match timed.event {
            MidiEvent::Control {
                controller: controller::DRUM_SOUND,
                value,
                ..
            } => Some(value),
            _ => None,
        });
        value.last()
    };
    let one = Sequence::new(&song, None).unwrap();
    assert_eq!(told(&one, 0), None, "one sound needs no telling");
    let _ = song.add_track_sound(track, second).unwrap();
    let switch = SoundSwitch::new(0.5, 1, None);
    let _ = song
        .set_sound_switch(track, MeasureIndex::new(1), switch)
        .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let lane = u8::try_from(sequence.performance.tracks[1].lanes[1].id).unwrap();
    let change = sequence.measures[1].start + u64::from(PPQ) * 2;
    assert_eq!(told(&sequence, 0), Some(1), "its own is on the track's key");
    assert_eq!(told(&sequence, change - 1), Some(1));
    assert_eq!(told(&sequence, change), Some(lane));
    let playing = sequence.events.iter().any(|timed| {
        timed.tick == change
            && matches!(timed.event, MidiEvent::Control { controller: controller::DRUM_SOUND, value, .. } if value == lane)
    });
    assert!(playing);
}

#[test]
fn notes_carry_their_string_fret_and_pitch() {
    let performance = Performance::new(&two_notes(), None).unwrap();
    let track = &performance.tracks[0];
    assert_eq!(track.kind, InstrumentKind::Strings);
    assert_eq!(
        track.strings,
        [64, 59, 55, 50, 45, 40],
        "E standard, string 1 first"
    );
    let quarter = u64::from(PPQ);
    let played: Vec<(u8, Option<u8>, u8, u64, u64, Attack)> = performance
        .notes
        .iter()
        .map(|n| (n.string, n.fret, n.key, n.start, n.end, n.attack))
        .collect();
    assert_eq!(
        played,
        [
            (3, Some(5), 60, 0, quarter, Attack::Picked),
            (3, Some(7), 62, quarter, 2 * quarter, Attack::Picked),
        ]
    );
}

#[test]
fn a_hammer_on_reaches_the_next_note_without_a_pick() {
    let mut song = two_notes();
    let _ = song
        .set_note_effect(at(0), string(3), NoteEffect::Hammer(true))
        .unwrap();
    let played = notes(&song);
    assert_eq!(played[0].attack, Attack::Picked);
    assert_eq!(played[1].attack, Attack::Legato);
    let mut tapped = two_notes();
    let _ = tapped
        .set_note_effect(at(1), string(3), NoteEffect::LeftHandTap(true))
        .unwrap();
    assert_eq!(notes(&tapped)[1].attack, Attack::LeftHandTap);
}

#[test]
fn a_trill_hammers_between_its_two_frets() {
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 5)])]).unwrap();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Trill(Some(Trill {
                fret: Some(7),
                speed: TrillSpeed::Sixteenth,
            })),
        )
        .unwrap();
    let played = notes(&song);
    let frets: Vec<Option<u8>> = played.iter().map(|n| n.fret).collect();
    assert_eq!(frets, [Some(5), Some(7), Some(5), Some(7)]);
    let attacks: Vec<Attack> = played.iter().map(|n| n.attack).collect();
    assert_eq!(
        attacks,
        [
            Attack::Picked,
            Attack::Legato,
            Attack::Legato,
            Attack::Legato
        ]
    );
}

#[test]
fn techniques_are_marked_on_the_notes() {
    let mut song = testing::song_with_notes(&[
        (4, &[TestNote::new(6, 3), TestNote::new(5, 5)]),
        (4, &[TestNote::new(3, 12)]),
        (4, &[TestNote::new(3, 5)]),
    ])
    .unwrap();
    for on in [5, 6] {
        let _ = song
            .set_note_effect(at(0), string(on), NoteEffect::PalmMute(true))
            .unwrap();
    }
    let _ = song
        .set_beat_effect(at(0), BeatEffect::PickStroke(Some(StrokeDirection::Up)))
        .unwrap();
    let _ = song
        .set_note_effect(
            at(1),
            string(3),
            NoteEffect::Harmonic(Some(gscore_model::Harmonic {
                kind: HarmonicKind::Natural,
                node: None,
            })),
        )
        .unwrap();
    let _ = song
        .set_beat_effect(at(2), BeatEffect::Slap(Some(SlapKind::Popping)))
        .unwrap();
    let played = notes(&song);
    // The palm mute keeps the written quarter (the stroke only delays its start) and is
    // not stopped dead: the modelled strings damp it themselves (only the SoundFont path
    // shortens it).
    assert!(played[..2].iter().all(|n| n.palm_mute && !n.damped));
    assert!(played[..2].iter().all(|n| n.end == u64::from(PPQ)));
    assert!(
        played[..2]
            .iter()
            .all(|n| n.stroke == Some(StrokeDirection::Up))
    );
    assert_eq!(played[2].harmonic, Some(HarmonicKind::Natural));
    assert_eq!(played[3].attack, Attack::Popped);
}

#[test]
fn a_bend_reaches_its_target_in_cents() {
    let song = testing::song_with_notes(&[(2, &[TestNote::new(3, 7).with_bend(4)])]).unwrap();
    let played = notes(&song);
    let shape = played[0].pitch.unwrap();
    assert!(shape.cents_at(0).abs() < 1e-9, "starts unbent");
    let held = shape.cents_at(u64::from(PPQ) + 10);
    assert!(
        (held - 200.0).abs() < 1e-9,
        "a whole step after a beat: {held}"
    );
    assert_eq!(shape.reach_cents(), 200);
}

/// Two quarters of fret 7 on string 3, the second tied to the first.
fn tied_quarters() -> Song {
    let note = || TestNote::new(3, 7);
    let mut song = testing::song_with_notes(&[(4, &[note()]), (4, &[note()])]).unwrap();
    let _ = song.set_note_tie(at(1), string(3), true).unwrap();
    song
}

/// A bend over a held note plays as one: the first quarter rises half way, the tied one
/// goes on to the whole step.
#[test]
fn a_bend_over_a_tied_note_rises_through_both_pieces() {
    let mut song = tied_quarters();
    let _ = song
        .set_held_bend(at(0), string(3), Some(&BendShape::up(4).unwrap()))
        .unwrap();
    let played = notes(&song);
    assert_eq!(played.len(), 1, "the tie holds the note: {played:?}");
    let shape = played[0].pitch.unwrap();
    let quarter = u64::from(PPQ);
    assert!(shape.cents_at(0).abs() < 1e-9);
    assert!((shape.cents_at(quarter) - 100.0).abs() < 1.0);
    assert!((shape.cents_at(2 * quarter) - 200.0).abs() < 1.0);
}

/// A bend on the first piece alone is done by its end and held through the tied note, as
/// Guitar Pro plays it (it is not stretched over the tied note).
#[test]
fn a_bend_on_the_struck_piece_is_held_through_the_tie() {
    let mut song = tied_quarters();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        )
        .unwrap();
    let shape = notes(&song)[0].pitch.unwrap();
    let quarter = u64::from(PPQ);
    assert!((shape.cents_at(quarter) - 200.0).abs() < 1.0);
    assert!((shape.cents_at(quarter * 3 / 2) - 200.0).abs() < 1.0);
}

/// A tied note that holds a bent pitch and slides out ends the held note with the slide,
/// down from the bent pitch (a slide down from a bend, 2026-12-15).
#[test]
fn a_slide_out_of_a_held_bend_goes_down_from_the_bent_pitch() {
    let mut song = tied_quarters();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        )
        .unwrap();
    let _ = song
        .set_note_effect(
            at(1),
            string(3),
            NoteEffect::Slide(SlideKind::OutDownwards, true),
        )
        .unwrap();
    let played = notes(&song);
    assert_eq!(played.len(), 1, "the tie holds the note: {played:?}");
    let shape = played[0].pitch.unwrap();
    let quarter = u64::from(PPQ);
    // Held at the bent pitch through the tied quarter, then down from there at its end.
    assert!((shape.cents_at(quarter * 3 / 2) - 200.0).abs() < 1.0);
    let end = shape.cents_at(quarter * 2 - 1);
    assert!(end < 50.0, "slid down from the bent pitch: {end}");
}

/// A vibrato on a tied note that holds a bend shakes the held note on the bent pitch,
/// from where that tied note starts; the bent note before it does not shake.
#[test]
fn a_vibrato_on_a_tied_note_shakes_the_held_bend_from_there() {
    let mut song = tied_quarters();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        )
        .unwrap();
    let _ = song
        .set_note_effect(at(1), string(3), NoteEffect::Vibrato(Some(Vibrato::Wide)))
        .unwrap();
    let played = notes(&song);
    assert_eq!(played.len(), 1, "the tie holds the note: {played:?}");
    let shape = played[0].pitch.unwrap();
    let quarter = u64::from(PPQ);
    // The first quarter only bends up, without a swing.
    let plain = {
        let mut song = tied_quarters();
        let _ = song
            .set_note_effect(
                at(0),
                string(3),
                NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
            )
            .unwrap();
        notes(&song)[0].pitch.unwrap()
    };
    for t in (0..quarter).step_by(11) {
        assert!(
            (shape.cents_at(t) - plain.cents_at(t)).abs() < 1e-9,
            "no swing at {t}"
        );
    }
    // The tied quarter swings around the bent pitch.
    let swings: Vec<f64> = (quarter..quarter * 2).map(|t| shape.cents_at(t)).collect();
    let high = swings.iter().copied().fold(f64::MIN, f64::max);
    let low = swings.iter().copied().fold(f64::MAX, f64::min);
    assert!(high > 230.0 && low < 170.0, "{low}..{high}");
}

/// A struck note bent and slid out keeps its bend until the slide takes it down.
#[test]
fn a_bent_note_that_slides_out_keeps_its_bend() {
    let mut song = testing::song_with_notes(&[(2, &[TestNote::new(3, 7)])]).unwrap();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        )
        .unwrap();
    let _ = song
        .set_note_effect(
            at(0),
            string(3),
            NoteEffect::Slide(SlideKind::OutDownwards, true),
        )
        .unwrap();
    let shape = notes(&song)[0].pitch.unwrap();
    let half = u64::from(PPQ) * 2;
    // The bend rises over the whole note: three quarters of a whole step at 3/4.
    assert!((shape.cents_at(half * 3 / 4) - 150.0).abs() < 1.0, "bent");
    assert!(shape.cents_at(half - 1) < 50.0, "then slid down");
}

#[test]
fn a_vibrato_swings_around_the_pitch() {
    let mut song = testing::song_with_notes(&[(2, &[TestNote::new(3, 7)])]).unwrap();
    let _ = song
        .set_note_effect(at(0), string(3), NoteEffect::Vibrato(Some(Vibrato::Wide)))
        .unwrap();
    let shape = notes(&song)[0].pitch.unwrap();
    let swings: Vec<f64> = (0..u64::from(PPQ)).map(|t| shape.cents_at(t)).collect();
    let high = swings.iter().copied().fold(f64::MIN, f64::max);
    let low = swings.iter().copied().fold(f64::MAX, f64::min);
    // A wide vibrato swings ±50 cents.
    assert!(high > 45.0 && low < -45.0, "{low}..{high}");
    assert!(high <= 50.0 && low >= -50.0, "{low}..{high}");
}

/// A vibrato on a bent note starts once the bend has arrived: on the way up the pitch only
/// rises (2026-12-02: bending and shaking at once sounded wrong), then it
/// swings around the bent pitch.
#[test]
fn a_vibrato_on_a_bend_waits_for_the_bend_to_arrive() {
    let mut song = testing::song_with_notes(&[(2, &[TestNote::new(3, 7).with_bend(4)])]).unwrap();
    let plain = notes(&song)[0].pitch.unwrap();
    let _ = song
        .set_note_effect(at(0), string(3), NoteEffect::Vibrato(Some(Vibrato::Wide)))
        .unwrap();
    let shape = notes(&song)[0].pitch.unwrap();
    let rising: Vec<f64> = (0..u64::from(PPQ)).map(|t| shape.cents_at(t)).collect();
    assert!(
        rising.windows(2).all(|pair| pair[1] >= pair[0] - 1e-9),
        "only rising while bending"
    );
    for t in (0..u64::from(PPQ)).step_by(7) {
        assert!(
            (shape.cents_at(t) - plain.cents_at(t)).abs() < 1e-9,
            "no swing at {t}"
        );
    }
    let held: Vec<f64> = (u64::from(PPQ)..2 * u64::from(PPQ))
        .map(|t| shape.cents_at(t))
        .collect();
    let high = held.iter().copied().fold(f64::MIN, f64::max);
    let low = held.iter().copied().fold(f64::MAX, f64::min);
    assert!(
        high > 240.0 && low < 160.0,
        "swings around the bend: {low}..{high}"
    );
    // It grows in from the bent pitch: no jump where the bend arrives.
    assert!((held[0] - 200.0).abs() < 1.0, "{}", held[0]);
}

/// Every note of the performance is one note-on of the MIDI sequence, at the same time and
/// pitch: both engines play the same notes (a palm mute softer on the SoundFont, which has
/// no palm-muted samples).
#[test]
fn the_midi_sequence_plays_the_notes_of_its_performance() {
    for name in ["ornaments", "advanced_ornaments", "multi_staff"] {
        let song = open(&format!("basic/{name}.gp"));
        let sequence = Sequence::new(&song, None).unwrap();
        let mut from_notes: Vec<(u64, u8, u8)> = sequence
            .performance
            .notes
            .iter()
            .map(|n| {
                let velocity = if n.palm_mute && !n.dead {
                    (u32::from(n.velocity) * 85 / 100).clamp(1, 127) as u8
                } else {
                    n.velocity
                };
                (n.start, n.key, velocity)
            })
            .collect();
        let mut from_midi: Vec<(u64, u8, u8)> = sequence
            .events
            .iter()
            .filter_map(|e| match e.event {
                MidiEvent::NoteOn { key, velocity, .. } => Some((e.tick, key, velocity)),
                _ => None,
            })
            .collect();
        from_notes.sort_unstable();
        from_midi.sort_unstable();
        assert_eq!(from_notes, from_midi, "{name}");
        assert_eq!(sequence.performance.end, sequence.end);
    }
}

#[test]
fn an_excerpt_and_a_lead_in_move_their_notes_with_their_events() {
    let song = two_notes();
    let excerpt = Sequence::beat_excerpt(&song, at(1)).unwrap().unwrap();
    let notes = &excerpt.performance.notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].start, notes[0].onset, notes[0].fret),
        (0, 0, Some(7))
    );

    let sequence = Sequence::new(&song, None).unwrap();
    let clicks = count_in(
        &song,
        at(1),
        gscore_play::CountIn::default(),
        Click::default(),
    )
    .unwrap();
    assert!(clicks.performance.notes.is_empty());
    let quarter = u64::from(PPQ);
    let led = lead_in(&sequence, &clicks, quarter);
    let moved: Vec<(u64, Option<u8>)> = led
        .performance
        .notes
        .iter()
        .map(|n| (n.start, n.fret))
        .collect();
    assert_eq!(
        moved,
        [(clicks.end, Some(7))],
        "the first note is before the start"
    );
    assert_eq!(led.performance.end, led.end);
}

/// The browser's worklet receives the performance with the events: every note, technique
/// and pitch shape arrives as it was sent.
#[test]
fn the_performance_travels_to_the_worklet_intact() {
    for name in ["ornaments", "advanced_ornaments", "multi_staff"] {
        let sequence = Sequence::new(&open(&format!("basic/{name}.gp")), None).unwrap();
        let bytes = gscore_play::encode_sequence(&sequence);
        let decoded = gscore_play::decode_sequence(&bytes).unwrap();
        assert_eq!(
            decoded.performance.tracks, sequence.performance.tracks,
            "{name}"
        );
        assert_eq!(
            decoded.performance.notes, sequence.performance.notes,
            "{name}"
        );
        assert_eq!(decoded.events, sequence.events, "{name}");
        // A cut anywhere is an error, never a panic.
        for cut in (0..bytes.len()).step_by(97) {
            assert!(gscore_play::decode_sequence(&bytes[..cut]).is_err());
        }
    }
}

#[test]
fn guitar_and_bass_tracks_can_be_played_by_the_modelled_strings() {
    use gscore_play::{StringKind, TrackEngine};
    let song = open("basic/multi_staff.gp");
    let plain = Sequence::new(&song, None).unwrap();
    assert!(
        plain
            .performance
            .tracks
            .iter()
            .all(|t| t.engine == TrackEngine::SoundFont)
    );
    let modelled = plain.clone().with_modelled_guitars();
    // Only the level of their dynamics behind the tone is added, for our own mixer.
    let mut events = modelled.events.clone();
    events.retain(|event| {
        !matches!(
            event.event,
            MidiEvent::Control {
                controller: gscore_play::controller::DYNAMICS,
                ..
            }
        )
    });
    assert_eq!(events, plain.events, "the MIDI stays");
    for track in &modelled.performance.tracks {
        let expected = match StringKind::for_program(track.sound.program) {
            Some(kind) if !track.sound.percussion && track.kind == InstrumentKind::Strings => {
                TrackEngine::Modelled(kind)
            }
            _ => TrackEngine::SoundFont,
        };
        assert_eq!(track.engine, expected, "{}", track.name);
    }
    assert!(
        modelled
            .performance
            .tracks
            .iter()
            .any(|t| matches!(t.engine, TrackEngine::Modelled(_))),
        "the test file has a guitar"
    );
    let decoded = gscore_play::decode_sequence(&gscore_play::encode_sequence(&modelled)).unwrap();
    assert_eq!(decoded.performance.tracks, modelled.performance.tracks);
    assert_eq!(decoded.performance.by_start, modelled.performance.by_start);
    // The index walks the notes in time.
    let starts: Vec<u64> = modelled
        .performance
        .by_start
        .iter()
        .map(|&i| modelled.performance.notes[i].start)
        .collect();
    assert!(starts.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(starts.len(), modelled.performance.notes.len());
}

/// A switch holds into the bars after it: a beat heard on its own there (an excerpt, as
/// entering a note plays it) sounds in the switched-to sound, while lane 0 stays the
/// track's own sound.
#[test]
fn a_beat_after_a_switch_is_heard_in_the_switched_sound() {
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 5)])]).unwrap();
    let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
    let _ = song.insert_measure(MeasureIndex::new(2)).unwrap();
    let third = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(2),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_note(third, string(3), Fret::new(7).unwrap())
        .unwrap();
    let _ = song
        .add_track_sound(
            TrackIndex::new(0),
            SoundEntry {
                name: "Lead".to_owned(),
                path: String::new(),
                role: None,
                program: Some(30),
            },
        )
        .unwrap();
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .unwrap();

    let excerpt = Sequence::beat_excerpt(&song, third).unwrap().unwrap();
    let track = &excerpt.performance.tracks[0];
    assert_eq!(
        track.sound.program, 30,
        "the excerpt starts in the second sound"
    );
    assert_eq!(
        track.lanes[0].sound_index, 0,
        "lane 0 stays the track's own"
    );
    let lane = excerpt.performance.notes[0].lane;
    assert_eq!(track.lanes[lane].sound_index, 1);
    assert_eq!(track.lanes[lane].sound.program, 30);
}

/// Two bars of one note each (the second bent when `bent`), the second in a sound of
/// program 30.
fn song_with_a_second_sound(bent: bool) -> Song {
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 5)])]).unwrap();
    let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
    let second = BeatPosition {
        measure: MeasureIndex::new(1),
        ..at(0)
    };
    let fret = Fret::new(7).unwrap();
    let _ = song.set_note(second, string(3), fret).unwrap();
    if bent {
        let bend = NoteEffect::Bend(Some(BendShape::up(4).unwrap()));
        let _ = song.set_note_effect(second, string(3), bend).unwrap();
    }
    let lead = SoundEntry {
        name: "Lead".to_owned(),
        program: Some(30),
        ..SoundEntry::default()
    };
    let track = TrackIndex::new(0);
    let _ = song.add_track_sound(track, lead).unwrap();
    let switch = SoundSwitch::new(0.0, 1, None);
    let _ = song
        .set_sound_switch(track, MeasureIndex::new(1), switch)
        .unwrap();
    song
}

#[test]
fn starting_after_a_sound_change_plays_the_new_sound() {
    let sequence = Sequence::new(&song_with_a_second_sound(false), None).unwrap();
    let second = sequence.measures[1].start;
    let programs = |tick| -> Vec<u8> {
        let mut scheduler = gscore_play::Scheduler::new(std::sync::Arc::new(sequence.clone()));
        let sent = scheduler.seek(tick, 0);
        sent.iter()
            .filter_map(|event| match event.event {
                MidiEvent::ProgramChange { program, .. } => Some(program),
                _ => None,
            })
            .collect()
    };
    assert_ne!(programs(PPQ.into()).last(), Some(&30));
    assert_eq!(programs(second + 1).last(), Some(&30));
}

#[test]
fn the_sound_in_force_is_known_at_every_tick() {
    let song = song_with_a_second_sound(false);
    let sequence = Sequence::new(&song, None).unwrap();
    let second = sequence.measures[1].start;
    let sound = |tick| sequence.sound_index_at(&song, TrackIndex::new(0), tick);
    assert_eq!([sound(0), sound(second - 1), sound(second)], [0, 0, 1]);
    assert_eq!(sound(sequence.end + 1), 1);
    // A song that begins with its second sound, without a change there.
    let pinned = song.with_sounds_pinned(&[(TrackIndex::new(0), 1)]);
    let sequence = Sequence::new(&pinned, None).unwrap();
    assert_eq!(sequence.sound_index_at(&pinned, TrackIndex::new(0), 0), 1);
}

/// The sound each note of `song` plays, by its index in the track.
fn sounds_heard(song: &Song) -> Vec<usize> {
    let performance = Sequence::new(song, None).unwrap().performance;
    let lanes = &performance.tracks[0].lanes;
    let notes = performance.notes.iter();
    notes.map(|note| lanes[note.lane].sound_index).collect()
}

/// A song that names no sound at its start (GP3-5, a new one) kept the last pass's sound
/// when it came back to the first bar; saved as `.gp`, which names it, it did not.
#[test]
fn back_at_the_first_bar_the_track_plays_its_first_sound() {
    let mut song = song_with_a_second_sound(false);
    let once = Repeat {
        end_repeats: Some(1),
        ..Repeat::default()
    };
    let _ = song.set_repeat(MeasureIndex::new(1), once).unwrap();
    assert_eq!(sounds_heard(&song), [0, 1, 0, 1]);
}

/// A riff, a solo in another sound as its first ending, and a second ending: the riff has
/// its own sound again when repeated, and the second ending goes on in it.
#[test]
fn a_repeated_riff_has_its_own_sound_after_a_solo_in_the_first_ending() {
    let mut song = song_with_a_second_sound(false);
    let track = TrackIndex::new(0);
    let fret = Fret::new(3).unwrap();
    // An intro before it in the riff's sound, so the riff is not the song's first bar.
    let _ = song.insert_measure(MeasureIndex::new(0)).unwrap();
    let _ = song.insert_measure(MeasureIndex::new(3)).unwrap();
    for measure in [0, 3] {
        let place = BeatPosition {
            measure: MeasureIndex::new(measure),
            ..at(0)
        };
        let _ = song.set_note(place, string(3), fret).unwrap();
    }
    let repeats = [
        (1, true, None, 0),
        (2, false, Some(1), 0b1),
        (3, false, None, 0b10),
    ];
    for (measure, start, end_repeats, endings) in repeats {
        let repeat = Repeat {
            start,
            end_repeats,
            endings,
        };
        let _ = song.set_repeat(MeasureIndex::new(measure), repeat).unwrap();
    }
    assert_eq!(song.sound_switches(track, MeasureIndex::new(2)).len(), 1);
    // Intro, riff, solo, riff, second ending.
    assert_eq!(sounds_heard(&song), [0, 0, 1, 0, 0]);
}

#[test]
fn a_change_at_a_bars_start_wins_over_one_at_the_end_of_the_bar_before() {
    let mut song = song_with_a_second_sound(false);
    let end = SoundSwitch::new(1.0, 0, None);
    let _ = song
        .set_sound_switch(TrackIndex::new(0), MeasureIndex::new(0), end)
        .unwrap();
    assert_eq!(sounds_heard(&song), [0, 1]);
}

#[test]
fn a_bent_note_after_a_sound_change_plays_the_new_sound() {
    let sequence = Sequence::new(&song_with_a_second_sound(true), None).unwrap();
    let own = sequence.tracks[0].channel;
    let borrowed: Vec<u8> = sequence
        .events
        .iter()
        .filter(|event| event.event.channel() != own)
        .filter_map(|event| match event.event {
            MidiEvent::ProgramChange { program, .. } => Some(program),
            _ => None,
        })
        .collect();
    assert_eq!(borrowed, [30], "the bend's own channel");
}

#[test]
fn a_count_in_after_a_sound_change_starts_with_the_new_sound() {
    let song = song_with_a_second_sound(false);
    let sequence = Sequence::new(&song, None).unwrap();
    let clicks = count_in(
        &song,
        BeatPosition {
            measure: MeasureIndex::new(1),
            ..at(0)
        },
        gscore_play::CountIn::default(),
        Click::default(),
    )
    .unwrap();
    let second = sequence.measures[1].start;
    let track = TrackIndex::new(0);
    // From the change's own bar and from inside it; also for a later pause and resume.
    for start in [second, second + 1] {
        let lead = lead_in(&sequence, &clicks, start);
        assert_eq!(lead.sound_at(track, 0).unwrap().program, 30);
        let programs: Vec<u8> = lead
            .setup_at(0)
            .filter_map(|event| match event.event {
                MidiEvent::ProgramChange { program, .. } => Some(program),
                _ => None,
            })
            .collect();
        assert_eq!(programs.last(), Some(&30));
    }
}

fn volume(position: f32, value: u8, gradual: bool) -> gscore_model::MixPoint {
    gscore_model::MixPoint {
        position,
        target: gscore_model::MixTarget::Volume,
        value,
        gradual,
    }
}

#[test]
fn a_volume_change_is_played_again_in_a_repeat_and_known_when_starting_after_it() {
    let track = TrackIndex::new(0);
    let mut song = song_with_a_second_sound(true);
    let _ = song.set_track_volume(track, 100).unwrap();
    // Down over the first bar's second half; the second bar is loud again near its end.
    let points = [
        (0, 0, volume(0.5, 100, true)),
        (0, 1, volume(0.0, 40, false)),
        (0, 1, volume(0.75, 120, false)),
    ];
    let song = testing::with_mix_points(&song, &points);
    let repeated = Repeat {
        start: true,
        end_repeats: None,
        endings: 0,
    };
    let mut song = song;
    let _ = song.set_repeat(MeasureIndex::new(0), repeated).unwrap();
    let back = Repeat {
        start: false,
        end_repeats: Some(1),
        endings: 0,
    };
    let _ = song.set_repeat(MeasureIndex::new(1), back).unwrap();

    let sequence = Sequence::new(&song, None).unwrap();
    let bar = 4 * u64::from(PPQ);
    assert_eq!(sequence.measures.len(), 4);
    let volume_at = |tick| sequence.sound_at(track, tick).unwrap().volume;
    // The second pass plays what the first did; the jump back brings the start's volume.
    for pass in [0, 2 * bar] {
        assert_eq!(volume_at(pass), 100);
        assert_eq!(volume_at(pass + bar * 3 / 4), 70);
        assert_eq!(volume_at(pass + bar), 40);
        assert_eq!(volume_at(pass + 2 * bar - 1), 120);
    }
    // The program changes with the second bar's sound, and the volume stays the bar's.
    assert_eq!(sequence.sound_at(track, bar).unwrap().program, 30);
    let own = sequence.tracks[0].channel;
    let sent = |tick| {
        let volume = |event: gscore_play::TimedEvent| match event.event {
            MidiEvent::Control {
                channel,
                controller: 7,
                value,
            } if channel == own => Some(value),
            _ => None,
        };
        sequence.setup_at(tick).filter_map(volume).last()
    };
    assert_eq!(
        [sent(0), sent(bar + 1), sent(2 * bar - 1)],
        [100, 40, 120].map(Some)
    );
    // The bent note's own channel starts with the bar's volume and follows the change.
    let borrowed: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter(|event| event.event.channel() != own && event.tick < 2 * bar)
        .filter_map(|event| match event.event {
            MidiEvent::Control {
                controller: 7,
                value,
                ..
            } => Some((event.tick, value)),
            _ => None,
        })
        .collect();
    assert_eq!(borrowed.first(), Some(&(bar, 40)), "{borrowed:?}");
}

#[test]
fn a_gradual_tempo_change_moves_step_by_step_and_plays_with_its_track_muted() {
    let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 3).unwrap();
    // From 120 to 60 over the second bar, then 90 at the third bar's start.
    let song = testing::with_tempo_changes(&song, &[(0, 1, 0, 60, 4), (1, 2, 0, 90, 0)]);
    let bar = 4 * u64::from(PPQ);
    let check = |song: &Song, what: &str| {
        let tempo = Sequence::new(song, None).unwrap().tempo;
        let at = [0, bar, bar + bar / 4, bar + bar / 2, 2 * bar - 1, 2 * bar];
        assert_eq!(
            at.map(|tick| tempo.bpm_at(tick)),
            [120, 120, 105, 90, 62, 90],
            "{what}"
        );
        let timeline = gscore_play::Timeline::new(song).unwrap();
        assert_eq!(timeline.tempo, tempo, "{what}: the timeline agrees");
    };
    check(&song, "as it is");
    for track in 0..2 {
        let mut muted = song.clone();
        let _ = muted.set_track_mute(TrackIndex::new(track), true).unwrap();
        check(&muted, "muted");
    }
    let tempos: Vec<u32> = (0..3)
        .map(|bar| song.tempo_at(MeasureIndex::new(bar)))
        .collect();
    assert_eq!(tempos, [120, 120, 90]);
}

/// A voice heard alone sounds as if the other was never written, also where both strike the
/// same string at once; the other tracks keep all of theirs.
#[test]
fn one_voice_is_heard_alone() {
    use gscore_model::{Fret, NoteValue, StaffIndex, StringNumber, VoiceIndex, testing};
    use gscore_play::OneVoice;
    let guitar = testing::GUITAR_6;
    let put = |song: &mut Song, track: usize, voice: usize, string: u8, fret: u8| {
        let at = BeatPosition {
            track: TrackIndex::new(track),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(voice),
            beat: BeatIndex::new(0),
        };
        let string = StringNumber::new(string).unwrap();
        let _ = song.set_note(at, string, Fret::new(fret).unwrap()).unwrap();
    };
    let mut song = testing::song(&[guitar, guitar], 1).unwrap();
    put(&mut song, 0, 0, 3, 5);
    put(&mut song, 0, 0, 1, 5);
    put(&mut song, 1, 0, 2, 1);
    let alone = Performance::new(&song, None).unwrap();
    for (track, string, fret) in [(0, 3, 9), (1, 6, 0)] {
        let first = BeatPosition {
            track: TrackIndex::new(track),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(1),
            beat: BeatIndex::new(0),
        };
        let quarter = NoteValue::new(4, 0, None).unwrap();
        let _ = song.insert_beat(first, quarter).unwrap();
        put(&mut song, track, 1, string, fret);
    }
    let only = OneVoice {
        track: TrackIndex::new(0),
        voice: VoiceIndex::new(0),
    };
    let heard = Performance::with_one_voice(&song, None, Some(only)).unwrap();
    let of = |performance: &Performance, track: usize| -> Vec<_> {
        let notes = performance.notes.iter().filter(|note| note.track == track);
        notes.cloned().collect()
    };
    assert_eq!(of(&heard, 0), of(&alone, 0));
    assert_eq!(of(&heard, 1).len(), 2);
}
