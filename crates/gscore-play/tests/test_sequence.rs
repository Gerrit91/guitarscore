//! Sequencing the test files, compared with Guitar Pro's own MIDI export of the same
//! songs (`testdata/basic/*.mid`), plus repeats, ties, bends and slides on borrowed channels,
//! and the `.mid` writer.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;

use gscore_model::testing::{self, GUITAR_6, TestNote};
use gscore_model::{
    BeatIndex, BeatPosition, Feel, Fret, MeasureIndex, NoteValue, SlideKind, Song, StringNumber,
    TrackIndex, VoiceIndex,
};
use gscore_play::{Channel, MidiEvent, PPQ, Sequence, Timeline, sound_events, to_smf};

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn open(relative: &str) -> Song {
    let bytes = std::fs::read(testdata(relative)).unwrap();
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song
}

/// A parsed Standard MIDI File: resolution and, per track, `(tick, status, data)`.
struct Smf {
    ppq: u16,
    tracks: Vec<Vec<(u64, u8, Vec<u8>)>>,
    /// Each tempo's tick and microseconds per quarter note.
    tempos: Vec<(u64, u32)>,
}

/// A small SMF reader for the tests (running status, meta events but tempos and sysex events skipped).
fn parse_smf(bytes: &[u8]) -> Smf {
    assert_eq!(&bytes[..4], b"MThd");
    let count = u16::from_be_bytes([bytes[10], bytes[11]]);
    let ppq = u16::from_be_bytes([bytes[12], bytes[13]]);
    let mut pos = 14;
    let (mut tracks, mut tempos) = (Vec::new(), Vec::new());
    let vlq = |data: &[u8], i: &mut usize| {
        let mut value = 0_u64;
        loop {
            let byte = data[*i];
            *i += 1;
            value = (value << 7) | u64::from(byte & 0x7F);
            if byte < 0x80 {
                return value;
            }
        }
    };
    for _ in 0..count {
        assert_eq!(&bytes[pos..pos + 4], b"MTrk");
        let len = u32::from_be_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let data = &bytes[pos + 8..pos + 8 + len];
        pos += 8 + len;
        let (mut i, mut tick, mut status) = (0, 0_u64, 0_u8);
        let mut events = Vec::new();
        while i < data.len() {
            tick += vlq(data, &mut i);
            if data[i] == 0xFF {
                let kind = data[i + 1];
                i += 2;
                let len = vlq(data, &mut i) as usize;
                if kind == 0x51 {
                    let rate = [0, data[i], data[i + 1], data[i + 2]];
                    tempos.push((tick, u32::from_be_bytes(rate)));
                }
                i += len;
                continue;
            }
            if data[i] == 0xF0 || data[i] == 0xF7 {
                i += 1;
                let len = vlq(data, &mut i) as usize;
                i += len;
                continue;
            }
            if data[i] & 0x80 != 0 {
                status = data[i];
                i += 1;
            }
            let n = if matches!(status & 0xF0, 0xC0 | 0xD0) {
                1
            } else {
                2
            };
            events.push((tick, status, data[i..i + n].to_vec()));
            i += n;
        }
        tracks.push(events);
    }
    Smf {
        ppq,
        tracks,
        tempos,
    }
}

/// Note starts as `(time in 1/480 quarter notes, key)`, sorted, from a parsed file.
fn note_starts(smf: &Smf) -> Vec<(u64, u8)> {
    let mut starts: Vec<(u64, u8)> = smf
        .tracks
        .iter()
        .flatten()
        .filter(|(_, status, data)| status & 0xF0 == 0x90 && data[1] > 0)
        .map(|(tick, _, data)| (tick * 480 / u64::from(smf.ppq), data[0]))
        .collect();
    starts.sort_unstable();
    starts
}

fn our_note_starts(sequence: &Sequence) -> Vec<(u64, u8)> {
    let mut starts: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|e| match e.event {
            MidiEvent::NoteOn { key, .. } => Some((e.tick * 480 / u64::from(PPQ), key)),
            _ => None,
        })
        .collect();
    starts.sort_unstable();
    starts
}

/// The same notes, allowing one tick (of 480 per quarter) of rounding: Guitar Pro
/// truncates tuplet positions where we round.
fn assert_same_notes(ours: &[(u64, u8)], theirs: &[(u64, u8)], what: &str) {
    assert_eq!(ours.len(), theirs.len(), "{what}: {ours:?}\n{theirs:?}");
    for (a, b) in ours.iter().zip(theirs) {
        assert!(
            a.1 == b.1 && a.0.abs_diff(b.0) <= 1,
            "{what}: {a:?} vs {b:?}"
        );
    }
}

#[test]
fn a_sequence_can_keep_only_some_of_its_tracks_and_their_notes() {
    let song = testing::song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
    let full = Sequence::with_metronome(&song, None, true).unwrap();
    assert_eq!(full.tracks.len(), 2);

    // The first track, its position unchanged; the metronome stays.
    let first = full.with_tracks(|track| track == TrackIndex::new(0));
    assert_eq!(first.tracks.len(), 1);
    assert_eq!(first.tracks[0].track, TrackIndex::new(0));
    assert!(
        first
            .events
            .iter()
            .all(|event| event.track == 0 || event.track == gscore_play::CLICK_TRACK)
    );
    assert!(
        first
            .events
            .iter()
            .any(|event| event.track == gscore_play::CLICK_TRACK),
        "the clicks are kept"
    );
    assert_eq!(first.performance.tracks.len(), 1);
    assert!(first.performance.notes.iter().all(|note| note.track == 0));
    assert_eq!(
        first.performance.by_start.len(),
        first.performance.notes.len()
    );

    // The second track moves to position 0 in events and notes, so an engine that plays
    // the notes (the modelled strings) still finds them.
    let second = full.with_tracks(|track| track == TrackIndex::new(1));
    assert_eq!(second.tracks.len(), 1);
    assert_eq!(second.tracks[0].track, TrackIndex::new(1));
    assert!(
        second
            .events
            .iter()
            .all(|event| event.track == 0 || event.track == gscore_play::CLICK_TRACK)
    );
    assert_eq!(second.performance.tracks[0].track, TrackIndex::new(1));
    assert!(second.performance.notes.iter().all(|note| note.track == 0));
    assert_eq!(
        second.performance.notes.len(),
        first.performance.notes.len()
    );
}

#[test]
fn notes_and_programs_match_guitar_pros_midi_export() {
    // Including ornaments: ties are held, harmonics sound at their harmonic pitch.
    for name in ["steel_guitar_dadgad", "note_lengths", "ornaments"] {
        let song = open(&format!("basic/{name}.gp"));
        let sequence = Sequence::new(&song, None).unwrap();
        let reference = parse_smf(&std::fs::read(testdata(&format!("basic/{name}.mid"))).unwrap());
        assert_same_notes(&our_note_starts(&sequence), &note_starts(&reference), name);
        let program = reference.tracks[1]
            .iter()
            .find(|(_, status, _)| status & 0xF0 == 0xC0)
            .map(|(_, _, data)| data[0]);
        assert_eq!(Some(sequence.tracks[0].sound.program), program, "{name}");
        assert_eq!(sequence.skipped_notes, 0);
    }
}

#[test]
fn bends_and_slides_in_a_real_song_use_borrowed_channels() {
    let sequence = Sequence::new(&open("basic/ornaments.gp"), None).unwrap();
    assert_eq!(sequence.degraded_pitch_bends, 0);
    let base = sequence.tracks[0].channel;
    let bends = pitch_bends(&sequence);
    assert!(bends.len() > 10, "ornaments has bends and slides");
    assert!(bends.iter().all(|(_, channel, _)| *channel != base));
    assert!(
        note_ons(&sequence)
            .iter()
            .any(|&(_, channel, _)| channel != base),
        "the bent and sliding notes move to their own channels"
    );
}

#[test]
fn tied_notes_are_held_and_dead_notes_are_short() {
    // Ornaments, measure 1: a half note tied to a half note; measure 2: a dead note.
    let sequence = Sequence::new(&open("basic/ornaments.gp"), None).unwrap();
    let whole = 4 * u64::from(PPQ);
    let notes: Vec<(u64, MidiEvent)> = sequence
        .events
        .iter()
        .filter(|e| e.event.is_note() && e.tick <= whole + whole / 8)
        .map(|e| (e.tick, e.event))
        .collect();
    let channel = sequence.tracks[0].channel;
    let off = |key| MidiEvent::NoteOff { channel, key };
    assert!(matches!(notes[0], (0, MidiEvent::NoteOn { key: 40, .. })));
    assert_eq!(notes[1], (whole, off(40)), "held through the tie");
    assert!(matches!(notes[2], (t, MidiEvent::NoteOn { key: 40, .. }) if t == whole));
    assert_eq!(
        notes[3],
        (whole + whole / 32, off(40)),
        "dead notes are short"
    );
}

#[test]
fn a_tie_across_a_barline_is_held() {
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let string = StringNumber::new(1).unwrap();
    // A quarter note on the last beat of bar 1, tied to the first beat of bar 2.
    let _ = song
        .set_note(at(0, 3), string, Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1, 0), string, Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 0), string, true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ppq = u64::from(PPQ);
    let key = 69; // string 1, fret 5 (A4)
    let ons: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    let offs: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOff { key, .. } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    assert_eq!(ons, [(3 * ppq, key)], "the note starts once");
    assert_eq!(offs, [(5 * ppq, key)], "held through the barline");
}

#[test]
fn a_note_tied_from_far_back_is_held_through_the_filled_beats() {
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let string = StringNumber::new(1).unwrap();
    // A note on beat 1 of bar 1, tied from beat 2 of bar 2: the rests in between become
    // ties, as Guitar Pro writes it, so the note sounds once and is held to the end.
    let _ = song
        .set_note(at(0, 0), string, Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 1), string, true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ppq = u64::from(PPQ);
    let key = 69; // string 1, fret 5 (A4)
    let notes: Vec<(u64, bool)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key: k, .. } if k == key => Some((event.tick, true)),
            MidiEvent::NoteOff { key: k, .. } if k == key => Some((event.tick, false)),
            _ => None,
        })
        .collect();
    assert_eq!(notes, [(0, true), (6 * ppq, false)], "struck once, held");
}

#[test]
fn every_voice_plays() {
    let at = |voice: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(0),
    };
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    let _ = song
        .set_note(at(0), StringNumber::new(1).unwrap(), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .insert_beat(at(1), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1), StringNumber::new(6).unwrap(), Fret::new(3).unwrap())
        .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let mut keys: Vec<u8> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } if event.tick == 0 => Some(key),
            _ => None,
        })
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, [43, 69], "one note per voice at the start");
}

#[test]
fn a_tie_does_not_extend_another_voice_s_note() {
    let at = |measure: usize, beat: usize, voice: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(beat),
    };
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let string = StringNumber::new(1).unwrap();
    // Voice 1 sounds the last beat of bar 1.
    let _ = song
        .set_note(at(0, 3, 0), string, Fret::new(5).unwrap())
        .unwrap();
    // Voice 2 has a tie at the start of bar 2 with no note before it in its own voice; it
    // must be struck, not held on from voice 1's note.
    let _ = song
        .insert_beat(at(1, 0, 1), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1, 0, 1), string, Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 0, 1), string, true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ppq = u64::from(PPQ);
    let ons: Vec<u64> = sequence
        .events
        .iter()
        .filter(|event| matches!(event.event, MidiEvent::NoteOn { .. }))
        .map(|event| event.tick)
        .collect();
    assert_eq!(ons, [3 * ppq, 4 * ppq], "both voices strike their note");
}

#[test]
fn grace_notes_sound_with_their_beat_and_take_no_time() {
    let song = testing::song_with_grace_beat().unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ppq = u64::from(PPQ);
    assert_eq!(sequence.end, 4 * ppq, "the grace beat takes no time");
    let ons: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    // The song starts with the grace note (string 1, fret 5): there is no time before
    // the beat, so it takes the beat's start and the main note (fret 3) follows it.
    let grace = ons.iter().find(|(_, key)| *key == 69).copied();
    let main = ons.iter().find(|(_, key)| *key == 67).copied();
    assert_eq!(
        grace.map(|(tick, _)| tick),
        Some(0),
        "the grace note: {ons:?}"
    );
    let main = main.map(|(tick, _)| tick).unwrap();
    assert!(
        main > 0 && main <= ppq / 4,
        "the main note follows soon: {ons:?}"
    );
    let grace_off = sequence.events.iter().any(|event| {
        event.tick == main && matches!(event.event, MidiEvent::NoteOff { key: 69, .. })
    });
    assert!(grace_off, "the grace note ends as the main note starts");
}

/// The note-on and note-off ticks of `key` in `sequence`.
fn spans_of(sequence: &Sequence, key: u8) -> Vec<(u64, u64)> {
    let mut ons = Vec::new();
    let mut spans = Vec::new();
    for event in &sequence.events {
        match event.event {
            MidiEvent::NoteOn { key: k, .. } if k == key => ons.push(event.tick),
            MidiEvent::NoteOff { key: k, .. } if k == key && !ons.is_empty() => {
                spans.push((ons.remove(0), event.tick));
            }
            _ => {}
        }
    }
    spans
}

#[test]
fn a_grace_note_cuts_the_note_ringing_on_its_string() {
    // Beat 1: string 1 open (E4, 64). Beat 2: grace at fret 2 (66), then fret 4 (68).
    let song = testing::song_with_graces(&[(&[], &[(1, 0)]), (&[(1, 2)], &[(1, 4)])]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ppq = u64::from(PPQ);
    let grace = spans_of(&sequence, 66);
    assert_eq!(grace.len(), 1, "{:?}", sequence.events);
    let (grace_on, grace_off) = grace[0];
    assert_eq!(grace_off, ppq, "the grace note ends on the beat");
    assert!(
        grace_off - grace_on >= ppq / 8,
        "long enough to hear: {grace:?}"
    );
    assert_eq!(
        spans_of(&sequence, 64),
        [(0, grace_on)],
        "the open string stops when the grace note is struck"
    );
    assert_eq!(
        spans_of(&sequence, 68)[0].0,
        ppq,
        "the main note is on the beat"
    );
}

#[test]
fn a_beat_excerpt_plays_its_grace_notes_first() {
    let song = testing::song_with_graces(&[(&[], &[(1, 0)]), (&[(1, 2)], &[(1, 4)])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        // Beat 0 is the first quarter, beat 1 the grace beat, beat 2 its main note.
        beat: BeatIndex::new(2),
    };
    let excerpt = Sequence::beat_excerpt(&song, at).unwrap().unwrap();
    let ons: Vec<(u64, u8)> = excerpt
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    assert_eq!(ons.first(), Some(&(0, 66)), "the grace note first: {ons:?}");
    assert!(
        ons.iter().any(|&(tick, key)| key == 68 && tick > 0),
        "then the main note: {ons:?}"
    );
    assert!(
        !ons.iter().any(|&(_, key)| key == 64),
        "not the beat before"
    );
}

#[test]
fn an_attached_grace_note_sounds() {
    let song = testing::song_with_attached_grace().unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let ons: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    assert!(ons.contains(&(0, 69)), "the grace note: {ons:?}");
    assert!(
        ons.iter().any(|&(tick, key)| key == 67 && tick > 0),
        "the main note after it: {ons:?}"
    );
}

#[test]
fn every_note_on_has_a_later_note_off() {
    for file in [
        "basic/steel_guitar_dadgad.gp5",
        "basic/note_lengths.gpx",
        "basic/ornaments.gp",
        "basic/advanced_ornaments.gp",
    ] {
        let sequence = Sequence::new(&open(file), None).unwrap();
        let mut open_notes = std::collections::HashMap::new();
        let mut last_tick = 0;
        for event in &sequence.events {
            assert!(event.tick >= last_tick, "{file}: events are sorted");
            last_tick = event.tick;
            match event.event {
                MidiEvent::NoteOn { channel, key, .. } => {
                    *open_notes.entry((channel, key)).or_insert(0) += 1;
                }
                MidiEvent::NoteOff { channel, key } => {
                    *open_notes.entry((channel, key)).or_insert(0) -= 1;
                }
                _ => {}
            }
        }
        assert!(
            open_notes.values().all(|&n| n == 0),
            "{file}: {open_notes:?}"
        );
        assert!(last_tick <= sequence.end, "{file}");
    }
}

#[test]
fn repeats_play_measures_again_in_time() {
    // |: 1 2 :| 3 in 4/4: five bars of 3840 ticks.
    let song = testing::song_with_repeats(3, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let measures: Vec<(usize, u64)> = sequence
        .measures
        .iter()
        .map(|m| (m.measure.get(), m.start))
        .collect();
    assert_eq!(
        measures,
        [(0, 0), (1, 3840), (0, 7680), (1, 11_520), (2, 15_360)]
    );
    assert_eq!(sequence.end, 19_200);
    assert_eq!(sequence.measure_at(8000).unwrap().measure.get(), 0);
    assert_eq!(sequence.measure_at(u64::MAX).unwrap().measure.get(), 2);
}

#[test]
fn beats_map_to_the_tick_of_their_first_pass() {
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    // Measures 1-2 repeat; every measure holds four quarter rests (960 ticks each).
    let song = testing::song_with_repeats(3, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.tick_of(&song, at(0, 0)), Some(0));
    assert_eq!(sequence.tick_of(&song, at(1, 2)), Some(3840 + 2 * 960));
    // After the repeat: the second pass is skipped, measure 3 starts at 15360.
    assert_eq!(sequence.tick_of(&song, at(2, 1)), Some(15_360 + 960));
    // Past the last beat (a cursor in an empty measure): at most the measure's end.
    assert_eq!(sequence.tick_of(&song, at(2, 99)), Some(19_200));
    assert_eq!(sequence.tick_of(&song, at(3, 0)), None, "no such measure");

    // Mixed lengths: an eighth, then a quarter, then the third beat.
    let song = testing::song_with_notes(&[
        (8, &[TestNote::new(1, 0)][..]),
        (4, &[TestNote::new(1, 2)][..]),
        (4, &[TestNote::new(1, 3)][..]),
    ])
    .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.tick_of(&song, at(0, 2)), Some(480 + 960));
    // A track that does not exist still finds its measure's start.
    let mut other = at(0, 2);
    other.track = TrackIndex::new(7);
    assert_eq!(sequence.tick_of(&song, other), Some(0));
}

#[test]
fn a_tick_maps_back_to_the_beat_playing_there() {
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    // Measures 1-2 repeat; every measure holds four quarter rests (960 ticks each).
    let song = testing::song_with_repeats(3, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    // The repeat: measure 1 plays at 0 and again at 7680.
    assert_eq!(sequence.beat_at(&song, at(0, 0), 0), Some(at(0, 0)));
    assert_eq!(sequence.beat_at(&song, at(0, 0), 959), Some(at(0, 0)));
    assert_eq!(sequence.beat_at(&song, at(0, 0), 960), Some(at(0, 1)));
    assert_eq!(sequence.beat_at(&song, at(0, 0), 7680), Some(at(0, 0)));
    // Past the last beat: the last beat of the last measure.
    assert_eq!(sequence.beat_at(&song, at(0, 0), u64::MAX), Some(at(2, 3)));
    // A track that does not exist has no beats.
    let mut missing = at(0, 0);
    missing.track = TrackIndex::new(7);
    assert_eq!(sequence.beat_at(&song, missing, 0), None);
    // A measure without the cursor's voice (Guitar Pro stores an empty bar without any)
    // still takes the cursor: its first beat, so the cursor follows over empty bars.
    let mut voice = at(0, 0);
    voice.voice = VoiceIndex::new(3);
    let mut expected = at(2, 0);
    expected.voice = VoiceIndex::new(3);
    assert_eq!(
        sequence.beat_at(&song, voice, 15_360 + 1000),
        Some(expected)
    );
}

/// Each staff of a grand staff has its own rhythm: the cursor on the lower one glides by the
/// lower one's beats.
#[test]
fn the_playing_beat_is_that_of_the_cursors_staff() {
    let (low, high) = ([TestNote::new(6, 0)], [TestNote::new(1, 5)]);
    let mut song =
        testing::song_with_notes(&[(2, &low), (8, &high), (8, &high), (4, &high)]).unwrap();
    let _ = song.set_grand_staff(TrackIndex::new(0), true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let track = song.track(TrackIndex::new(0)).unwrap();
    let mut rhythms = Vec::new();
    for staff in [0, 1].map(gscore_model::StaffIndex::new) {
        let at = BeatPosition {
            staff,
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let bar = track.on_staff(staff).unwrap();
        let bar = bar.measure(at.measure).unwrap();
        let mut start = 0;
        let mut rhythm = Vec::new();
        for beat in bar.voice(at.voice).unwrap().beats() {
            let length = beat.duration().unwrap();
            let end = start + 3840 * length.numerator() / length.denominator();
            for tick in [start, (start + end) / 2, end - 1] {
                let span = sequence.beat_span_at(&song, at, tick).unwrap();
                let own = BeatPosition {
                    beat: beat.index(),
                    ..at
                };
                assert_eq!((span.at, span.start, span.end), (own, start, end));
            }
            rhythm.push(end - start);
            start = end;
        }
        rhythms.push(rhythm);
    }
    assert_ne!(rhythms[0], rhythms[1]);
}

#[test]
fn the_playing_beat_knows_where_it_starts_and_ends() {
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let song = testing::song_with_repeats(3, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let span = sequence.beat_span_at(&song, at(0, 0), 1200).unwrap();
    assert_eq!((span.at, span.start, span.end), (at(0, 1), 960, 1920));
    assert_eq!(span.progress(960), 0.0);
    assert_eq!(span.progress(1440), 0.5);
    assert_eq!(span.progress(5000), 1.0);
    // The second pass of the repeat has its own ticks.
    let again = sequence.beat_span_at(&song, at(0, 0), 7680 + 10).unwrap();
    assert_eq!((again.at, again.start, again.end), (at(0, 0), 7680, 8640));
    // An empty measure (no such voice) spans the whole measure.
    let mut voice = at(0, 0);
    voice.voice = VoiceIndex::new(3);
    let whole = sequence.beat_span_at(&song, voice, 15_360 + 1000).unwrap();
    assert_eq!((whole.start, whole.end), (15_360, 19_200));
}

#[test]
fn tracks_get_their_own_channels_and_drums_channel_ten() {
    let song = testing::song(&[GUITAR_6, GUITAR_6, GUITAR_6], 1).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let channels: Vec<u8> = sequence.tracks.iter().map(|t| t.channel.get()).collect();
    assert_eq!(channels, [0, 1, 2]);
    let only_second = Sequence::new(&song, Some(&[TrackIndex::new(1)])).unwrap();
    assert_eq!(only_second.tracks.len(), 1);
    assert!(Sequence::new(&song, Some(&[TrackIndex::new(7)])).is_err());
}

#[test]
fn the_midi_file_reads_back_with_the_same_notes() {
    let song = open("basic/note_lengths.gp");
    let sequence = Sequence::new(&song, None).unwrap();
    let bytes = to_smf(&sequence, &song).unwrap().bytes;
    let smf = parse_smf(&bytes);
    assert_eq!(u32::from(smf.ppq), PPQ);
    assert_eq!(smf.tracks.len(), 2, "conductor plus one track");
    assert_eq!(note_starts(&smf), our_note_starts(&sequence));
}

#[test]
fn the_advanced_ornaments_play_all_their_repeats_and_hits() {
    let sequence = Sequence::new(&open("basic/advanced_ornaments.gp"), None).unwrap();
    let note_ons = sequence
        .events
        .iter()
        .filter(|event| matches!(event.event, MidiEvent::NoteOn { .. }))
        .count();
    // The file writes 82 notes; trills, tremolo picking, the rasgueado, the pick slides and
    // the dead slapped beat all add more.
    assert!(note_ons > 82, "{note_ons} note-ons");
    assert_eq!(sequence.degraded_pitch_bends, 0);
}

#[test]
fn songs_without_tracks_or_measures_give_empty_sequences() {
    let empty = Sequence::new(&testing::empty(), None).unwrap();
    assert!(empty.events.is_empty() && empty.measures.is_empty());
    assert!(to_smf(&empty, &testing::empty()).is_ok());
    let no_measures = Sequence::new(&testing::song(&[GUITAR_6], 0).unwrap(), None).unwrap();
    assert_eq!(no_measures.end, 0);
}

/// Note starts as `(tick, channel, key)`.
fn note_ons(sequence: &Sequence) -> Vec<(u64, Channel, u8)> {
    sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { channel, key, .. } => Some((event.tick, channel, key)),
            _ => None,
        })
        .collect()
}

/// Pitch bends as `(tick, channel, value)`.
fn pitch_bends(sequence: &Sequence) -> Vec<(u64, Channel, u16)> {
    sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::PitchBend { channel, value } => Some((event.tick, channel, value)),
            _ => None,
        })
        .collect()
}

/// A whole-step bend (2 semitones) with the six-semitone range.
const WHOLE_STEP: u16 = 8192 + 2730;

/// A drum track's kit is chosen by a program change on the percussion channel: the
/// SoundFont's percussion bank holds one kit per program (0 Standard, 8 Room, 25 TR-808).
#[test]
fn a_drum_tracks_kit_is_a_program_change() {
    let sound = gscore_model::TrackSound {
        program: 8,
        volume: 100,
        pan: 64,
        reverb: 0,
        chorus: 0,
        percussion: true,
    };
    let events = sound_events(Channel::PERCUSSION, sound);
    assert!(
        events.iter().any(|event| matches!(
            event,
            MidiEvent::ProgramChange {
                channel,
                program
            } if *channel == Channel::PERCUSSION && *program == 8
        )),
        "{events:?}"
    );
    // A melodic track still gets its program, and the same setup otherwise.
    let melodic = gscore_model::TrackSound {
        program: 25,
        volume: 100,
        pan: 64,
        reverb: 0,
        chorus: 0,
        percussion: false,
    };
    let events = sound_events(Channel::new(0).expect("channel 0"), melodic);
    assert!(events.iter().any(|event| matches!(
        event,
        MidiEvent::ProgramChange { program, .. } if *program == 25
    )));
}

#[test]
fn a_bend_borrows_a_channel_and_moves_the_pitch() {
    let song = testing::song_with_notes(&[(1, &[TestNote::new(6, 3).with_bend(4)])]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.degraded_pitch_bends, 0);

    let base = sequence.tracks[0].channel;
    let ons = note_ons(&sequence);
    assert_eq!(ons.len(), 1);
    let (start, channel, key) = ons[0];
    assert_eq!((start, key), (0, 43));
    assert_ne!(channel, base, "the bent note gets its own channel");
    assert!(sequence.channels().contains(&channel));

    // The borrowed channel gets the track's setup and the bend range.
    assert!(sequence.events.iter().any(|event| {
        event.tick == 0
            && matches!(event.event, MidiEvent::ProgramChange { channel: c, .. } if c == channel)
    }));
    assert!(sequence.events.iter().any(|event| {
        event.tick == 0
            && matches!(
                event.event,
                MidiEvent::Control {
                    channel: c,
                    controller: 101,
                    ..
                } if c == channel
            )
    }));

    let bends = pitch_bends(&sequence);
    assert!(
        bends
            .iter()
            .any(|(tick, c, value)| { *c == channel && *tick > 0 && *tick < 480 && *value > 8192 })
    );
    assert!(
        bends
            .iter()
            .any(|(_, c, value)| *c == channel && *value == WHOLE_STEP),
        "the bend reaches a whole step"
    );
    assert!(
        bends
            .iter()
            .all(|(tick, c, _)| *c != channel || *tick < sequence.end),
        "no pitch change after the note: its release keeps the bent pitch"
    );
}

#[test]
fn a_release_bend_starts_bent_and_returns_to_center() {
    let song =
        testing::song_with_notes(&[(1, &[TestNote::new(6, 3).with_release_bend(4)])]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let base = sequence.tracks[0].channel;
    let channel = note_ons(&sequence)[0].1;
    assert_ne!(channel, base);

    let bends = pitch_bends(&sequence);
    let starts: Vec<u16> = bends
        .iter()
        .filter(|(tick, c, _)| *tick == 0 && *c == channel)
        .map(|(_, _, value)| *value)
        .collect();
    assert!(starts.contains(&WHOLE_STEP), "starts bent: {starts:?}");
    // It comes back down during the note, not after it.
    assert!(
        bends
            .iter()
            .any(|(tick, c, value)| *c == channel && *tick < sequence.end && *value < 8192 + 200)
    );
    assert!(
        bends
            .iter()
            .all(|(tick, c, _)| *c != channel || *tick < sequence.end)
    );
}

#[test]
fn a_chord_bends_on_a_channel_for_each_bend() {
    for (second, wanted) in [(2, 2), (4, 1)] {
        let song = testing::song_with_notes(&[(
            1,
            &[
                TestNote::new(6, 3).with_bend(4),
                TestNote::new(5, 3).with_bend(second),
            ],
        )])
        .unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        assert_eq!(sequence.degraded_pitch_bends, 0);
        let base = sequence.tracks[0].channel;
        let mut channels: Vec<Channel> = note_ons(&sequence).iter().map(|&(_, c, _)| c).collect();
        assert_eq!(channels.len(), 2);
        channels.dedup();
        // Notes that bend alike share one.
        assert_eq!(channels.len(), wanted, "bent by 4 and {second}");
        assert!(channels.iter().all(|&channel| channel != base));
        assert!(
            channels
                .iter()
                .all(|channel| sequence.channels().contains(channel))
        );
    }
}

#[test]
fn the_note_slid_to_is_not_struck_again() {
    // Shift or legato: the sliding finger reaches the next note, the pick does not strike
    // it (the modelled strings play it legato, the SoundFont softer like a hammer-on).
    for kind in [SlideKind::ShiftSlideTo, SlideKind::LegatoSlideTo] {
        let song = testing::song_with_notes(&[
            (2, &[TestNote::new(6, 3).with_slides(&[kind])]),
            (2, &[TestNote::new(6, 5)]),
            (2, &[TestNote::new(6, 5)]),
        ])
        .unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        let mut notes = sequence.performance.notes.clone();
        notes.sort_by_key(|note| note.start);
        let attacks: Vec<_> = notes.iter().map(|note| note.attack).collect();
        assert_eq!(
            attacks,
            [
                gscore_play::Attack::Picked,
                gscore_play::Attack::Legato,
                gscore_play::Attack::Picked
            ],
            "{kind:?}"
        );
    }
}

#[test]
fn a_shift_slide_bends_to_the_next_note() {
    let song = testing::song_with_notes(&[
        (
            2,
            &[TestNote::new(6, 3).with_slides(&[SlideKind::ShiftSlideTo])],
        ),
        (2, &[TestNote::new(6, 5)]),
    ])
    .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.degraded_pitch_bends, 0);
    let base = sequence.tracks[0].channel;
    let ons = note_ons(&sequence);
    assert_eq!(ons.len(), 2);
    let (first_tick, slide_channel, first_key) = ons[0];
    let (second_tick, second_channel, second_key) = ons[1];
    assert_eq!((first_tick, first_key), (0, 43));
    assert_eq!((second_tick, second_key), (1920, 45));
    assert_ne!(slide_channel, base);
    assert_eq!(second_channel, base, "only the sliding note borrows");

    let bends = pitch_bends(&sequence);
    assert!(bends.iter().any(|(tick, c, value)| {
        *c == slide_channel && *tick > 0 && *tick < second_tick && *value == WHOLE_STEP
    }));
    // The slide's release is not pulled back when the next note starts.
    assert!(
        bends
            .iter()
            .all(|(tick, c, _)| *c != slide_channel || *tick < second_tick)
    );
}

#[test]
fn a_slide_in_starts_a_whole_step_away_whatever_came_before() {
    // The string's previous note lies eight frets below: a slide in from below still
    // starts only a whole step under its note (2026-12-02, a riff: slid from
    // the previous notes, a chord's strings swept 4-9 semitones, too aggressive).
    let song = testing::song_with_notes(&[
        (2, &[TestNote::new(6, 0)]),
        (
            2,
            &[TestNote::new(6, 8).with_slides(&[SlideKind::IntoFromBelow])],
        ),
    ])
    .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let base = sequence.tracks[0].channel;
    let ons = note_ons(&sequence);
    assert_eq!(ons.len(), 2);
    let (start, channel, key) = ons[1];
    assert_eq!((start, key), (1920, 48));
    assert_ne!(channel, base);

    let bends = pitch_bends(&sequence);
    let starts: Vec<u16> = bends
        .iter()
        .filter(|(tick, c, _)| *tick == start && *c == channel)
        .map(|(_, _, value)| *value)
        .collect();
    assert!(
        starts.contains(&(8192 - 2730)),
        "starts a whole step below: {starts:?}"
    );
    assert!(bends.iter().any(|(tick, c, value)| {
        *c == channel && *tick > start && *tick < sequence.end && *value == 8192
    }));
}

#[test]
fn bends_degrade_when_every_channel_is_in_use() {
    let bent = [TestNote::new(6, 3).with_bend(4)];
    let song = testing::song_with_notes_on_tracks(15, &[(1, &bent)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.tracks.len(), 15);
    assert_eq!(sequence.degraded_pitch_bends, 15);
    let channels: Vec<Channel> = note_ons(&sequence).iter().map(|&(_, c, _)| c).collect();
    for (track, channel) in sequence.tracks.iter().zip(channels) {
        assert_eq!(
            track.channel, channel,
            "a degraded note stays on its track channel"
        );
    }
    assert!(pitch_bends(&sequence).is_empty());
    // In a file each may bend on its track's own channel, where nothing else plays.
    let file = to_smf(&sequence, &song).unwrap();
    assert_eq!(file.lost_bends, 0);
    let bends = |track: &Vec<(u64, u8, Vec<u8>)>| track.iter().any(|e| e.1 & 0xF0 == 0xE0);
    assert_eq!(
        parse_smf(&file.bytes)
            .tracks
            .iter()
            .filter(|t| bends(t))
            .count(),
        15
    );
}

#[test]
fn the_midi_file_contains_pitch_bends_and_the_range_setup() {
    let song = testing::song_with_notes(&[(1, &[TestNote::new(6, 3).with_bend(4)])]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let bytes = to_smf(&sequence, &song).unwrap().bytes;
    let smf = parse_smf(&bytes);
    let mut bends = 0;
    let mut range_setup = 0;
    for track in &smf.tracks {
        for (_, status, data) in track {
            if status & 0xF0 == 0xE0 {
                bends += 1;
            }
            if status & 0xF0 == 0xB0 && data.first() == Some(&101) && data.get(1) == Some(&0) {
                range_setup += 1;
            }
        }
    }
    assert!(bends > 0, "pitch bends are written");
    assert!(range_setup > 0, "the borrowed channel gets a bend range");
}

#[test]
fn a_slide_wider_than_the_bend_range_widens_its_channel_range() {
    // Fret 5 to fret 12 on the low E: seven semitones, beyond the usual six.
    let song = testing::song_with_notes(&[
        (
            2,
            &[TestNote::new(6, 5).with_slides(&[SlideKind::ShiftSlideTo])],
        ),
        (2, &[TestNote::new(6, 12)]),
    ])
    .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let (_, slide_channel, _) = note_ons(&sequence)[0];
    let range: Vec<u8> = sequence
        .events
        .iter()
        .filter_map(|e| match e.event {
            MidiEvent::Control {
                channel,
                controller: 6,
                value,
            } if channel == slide_channel => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(range, [7], "RPN 0,0 data entry sets seven semitones");
    let bends = pitch_bends(&sequence);
    assert!(
        bends
            .iter()
            .any(|(_, c, value)| *c == slide_channel && *value == 0x3FFF),
        "the slide reaches the target pitch: {bends:?}"
    );
}

#[test]
fn muted_tracks_do_not_play_and_solo_silences_the_rest() {
    let notes = [TestNote::new(6, 5)];
    let mut song = testing::song_with_notes_on_tracks(3, &[(4, &notes)]).unwrap();
    let tracks = |sequence: &Sequence| -> Vec<TrackIndex> {
        sequence.tracks.iter().map(|track| track.track).collect()
    };

    assert_eq!(
        tracks(&Sequence::new(&song, None).unwrap()),
        [TrackIndex::new(0), TrackIndex::new(1), TrackIndex::new(2)]
    );
    let _ = song.set_track_mute(TrackIndex::new(1), true).unwrap();
    assert_eq!(
        tracks(&Sequence::new(&song, None).unwrap()),
        [TrackIndex::new(0), TrackIndex::new(2)]
    );

    let _ = song.set_track_solo(TrackIndex::new(2), true).unwrap();
    let soloed = Sequence::new(&song, None).unwrap();
    assert_eq!(tracks(&soloed), [TrackIndex::new(2)]);
    assert!(
        soloed
            .events
            .iter()
            .all(|event| !matches!(event.event, MidiEvent::NoteOn { .. }) || event.track == 0),
        "no note comes from a silenced track"
    );

    // Muting the soloed track ends its solo: what is not muted plays again.
    let _ = song.set_track_mute(TrackIndex::new(2), true).unwrap();
    assert_eq!(
        tracks(&Sequence::new(&song, None).unwrap()),
        [TrackIndex::new(0)]
    );
}

#[test]
fn a_sequence_reports_the_channel_each_track_plays_on() {
    let notes = [TestNote::new(6, 5)];
    let mut song = testing::song_with_notes_on_tracks(2, &[(4, &notes)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    for entry in &sequence.tracks {
        assert_eq!(sequence.channel_of(entry.track), Some(entry.channel));
        assert_eq!(entry.channel, sequence.tracks[entry.track.get()].channel);
    }
    assert_eq!(sequence.channel_of(TrackIndex::new(9)), None);

    let _ = song.set_track_mute(TrackIndex::new(0), true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.channel_of(TrackIndex::new(0)), None);
    assert!(sequence.channel_of(TrackIndex::new(1)).is_some());
}

#[test]
fn every_drum_track_plays_on_a_channel_of_its_own_and_on_ten_for_general_midi() {
    // Kick and snare as two drum tracks around a guitar: each its own channel (the
    // built-in synthesizer plays both as drums, each with its own mixer strip)...
    let notes = [TestNote::new(6, 5)];
    let mut song = testing::song_with_notes_on_tracks(3, &[(4, &notes)]).unwrap();
    let _ = song.set_track_drums(TrackIndex::new(0), true).unwrap();
    let _ = song.set_track_drums(TrackIndex::new(2), true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let [kick, guitar, snare] = [0, 1, 2].map(|track| sequence.tracks[track].channel);
    assert_eq!(kick, Channel::PERCUSSION);
    assert!(
        snare != kick && snare != guitar,
        "{kick:?} {guitar:?} {snare:?}"
    );
    let drums = sequence.drum_channels();
    assert!(drums[usize::from(kick.get())] && drums[usize::from(snare.get())]);
    assert!(!drums[usize::from(guitar.get())]);
    assert!(
        sequence
            .events
            .iter()
            .any(|event| event.track == 2 && event.event.channel() == snare)
    );
    // ...and a MIDI port or file gets both on channel 10, the guitar unchanged.
    let general = sequence.general_midi().unwrap();
    assert_eq!(general.tracks[2].channel, Channel::PERCUSSION);
    assert_eq!(general.tracks[1].channel, guitar);
    for event in &general.events {
        let expected = if event.track == 1 {
            guitar
        } else {
            Channel::PERCUSSION
        };
        assert_eq!(event.event.channel(), expected, "{event:?}");
    }
    assert_eq!(
        Sequence::general_midi_event(
            &drums,
            MidiEvent::Control {
                channel: snare,
                controller: 7,
                value: 90
            }
        )
        .channel(),
        Channel::PERCUSSION,
        "a live fader move on the snare goes to 10"
    );
    // One drum track: nothing to change.
    let _ = song.set_track_drums(TrackIndex::new(2), false).unwrap();
    assert!(Sequence::new(&song, None).unwrap().general_midi().is_none());
}

#[test]
fn swing_feel_moves_the_off_beats() {
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    let at = |beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let string = StringNumber::new(1).unwrap();
    let fret = Fret::new(3).unwrap();
    let set_length = |song: &mut Song, value: u16| {
        let length = NoteValue::new(value, 0, None).unwrap();
        for beat in 0..4 {
            let _ = song.set_duration(at(beat), length).unwrap();
            let _ = song.set_note(at(beat), string, fret).unwrap();
        }
    };
    let starts = |song: &Song| {
        let sequence = Sequence::new(song, None).unwrap();
        let mut ticks: Vec<u64> = sequence
            .events
            .iter()
            .filter_map(|event| match event.event {
                MidiEvent::NoteOn { .. } => Some(event.tick),
                _ => None,
            })
            .collect();
        ticks.sort_unstable();
        ticks
    };

    // Four eighth notes: straight, then two triplet pairs.
    set_length(&mut song, 8);
    assert_eq!(starts(&song), vec![0, 480, 960, 1440]);
    let _ = song.set_feel(MeasureIndex::new(0), Feel::Eighth).unwrap();
    assert_eq!(starts(&song), vec![0, 640, 960, 1600]);

    // The cursor and the time readout use the same warped positions.
    let sequence = Sequence::new(&song, None).unwrap();
    let timeline = Timeline::new(&song).unwrap();
    assert_eq!(sequence.tick_of(&song, at(1)), Some(640));
    assert_eq!(timeline.tick_of(&song, at(1)), Some(640));
    assert_eq!(sequence.beat_at(&song, at(1), 650), Some(at(1)));

    // A dotted feel uses a three-to-one pair.
    let _ = song
        .set_feel(MeasureIndex::new(0), Feel::DottedEighth)
        .unwrap();
    assert_eq!(starts(&song), vec![0, 720, 960, 1680]);

    // Sixteenths swing inside each eighth.
    set_length(&mut song, 16);
    let _ = song
        .set_feel(MeasureIndex::new(0), Feel::Sixteenth)
        .unwrap();
    assert_eq!(starts(&song), vec![0, 320, 480, 800]);
}

#[test]
fn the_setup_sends_each_tracks_reverb_and_chorus() {
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    let track = TrackIndex::new(0);
    let _reverb = song.set_track_reverb(track, 64).unwrap();
    let _chorus = song.set_track_chorus(track, 20).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let channel = sequence.channel_of(track).unwrap();
    let setup: Vec<MidiEvent> = sequence
        .events
        .iter()
        .take_while(|event| event.tick == 0)
        .map(|event| event.event)
        .collect();
    for (controller, value) in [
        (gscore_play::controller::REVERB, 64),
        (gscore_play::controller::CHORUS, 20),
    ] {
        assert!(
            setup.contains(&MidiEvent::Control {
                channel,
                controller,
                value
            }),
            "controller {controller} = {value} in {setup:?}"
        );
    }
}

/// Each melodic track's program (from its first program change), in track order. The
/// drum channel is left out: Guitar Pro sends kit 0 there, we send no program for drums.
fn programs(smf: &Smf) -> Vec<u8> {
    smf.tracks
        .iter()
        .filter_map(|track| {
            track
                .iter()
                .find(|(_, status, _)| status & 0xF0 == 0xC0 && status & 0x0F != 9)
                .map(|(_, _, data)| data[0])
        })
        .collect()
}

#[test]
fn the_exported_midi_file_matches_guitar_pros_for_every_reference() {
    // What File › Export › MIDI writes, read back, against Guitar Pro's own export.
    for name in [
        "steel_guitar_dadgad",
        "note_lengths",
        "ornaments",
        "advanced_ornaments",
        "multi_staff",
        "staff",
    ] {
        for extension in ["gp", "gpx"] {
            // GP6 drum notes (element and variation) are not read yet: docs/gaps.md.
            if name == "multi_staff" && extension == "gpx" {
                continue;
            }
            let song = open(&format!("basic/{name}.{extension}"));
            let name = format!("{name}.{extension}");
            let sequence = Sequence::new(&song, None).unwrap();
            let ours = parse_smf(&to_smf(&sequence, &song).unwrap().bytes);
            let theirs = parse_smf(
                &std::fs::read(testdata(&format!(
                    "basic/{}.mid",
                    name.split('.').next().unwrap_or_default()
                )))
                .unwrap(),
            );
            assert_eq!(programs(&ours), programs(&theirs), "{name}: programs");
            if name.starts_with("advanced_ornaments") {
                // We play pick slides, trills and tremolo picking as extra notes where Guitar
                // Pro bends one note, so every note of theirs must be among ours; and we strum
                // brushes and pick strokes (here over up to an eighth, 240 of 480 ticks) where
                // Guitar Pro's export strikes the chord at once.
                let ours = note_starts(&ours);
                for (tick, key) in note_starts(&theirs) {
                    assert!(
                        ours.iter()
                            .any(|&(t, k)| k == key && t >= tick && t - tick <= 240),
                        "{name}: Guitar Pro's {key} at {tick} is missing"
                    );
                }
            } else if name.starts_with("staff") {
                // The same notes (the bar repeats play the bars they stand for), but we
                // roll the arpeggio Guitar Pro's export strikes at once.
                let (ours, theirs) = (note_starts(&ours), note_starts(&theirs));
                assert_eq!(ours.len(), theirs.len(), "{name}: note count");
                for (&(tick, key), &(their_tick, their_key)) in ours.iter().zip(&theirs) {
                    assert!(
                        key == their_key && tick >= their_tick && tick - their_tick <= 240,
                        "{name}: ({tick}, {key}) vs Guitar Pro's ({their_tick}, {their_key})"
                    );
                }
            } else {
                assert_same_notes(&note_starts(&ours), &note_starts(&theirs), &name);
            }
        }
    }
}

#[test]
fn a_note_excerpt_plays_the_one_note_of_its_beat() {
    // A chord on strings 1 and 3: an entered note is heard alone, as the song plays it.
    let song =
        testing::song_with_notes(&[(4, &[TestNote::new(1, 0), TestNote::new(3, 2)])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let beat = Sequence::beat_excerpt(&song, at).unwrap().unwrap();
    assert_eq!(beat.performance.notes.len(), 2);
    let string = StringNumber::new(3).unwrap();
    let note = Sequence::note_excerpt(&song, at, string).unwrap().unwrap();
    assert_eq!(note.performance.notes.len(), 1);
    assert_eq!(note.performance.notes[0].string, 3);
    assert_eq!(
        note.performance.notes[0].key, 57,
        "the G string's second fret"
    );
    let empty = StringNumber::new(2).unwrap();
    assert!(Sequence::note_excerpt(&song, at, empty).unwrap().is_none());
}

/// A fermata's hold is a slower tempo in a MIDI file: every bar comes at its tick and at the
/// time it has in the exported audio.
#[test]
fn a_fermata_takes_its_time_in_the_midi_file() {
    let mut song = open("basic/note_lengths.gp");
    let bar = MeasureIndex::new;
    let fourth = gscore_model::Duration::new(3, 4).unwrap();
    let _ = song
        .set_fermata(bar(2), fourth, Some(gscore_model::Fermata::Long))
        .unwrap();
    let _ = song.set_measure_tempo(bar(4), 77).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.tempo.pauses().len(), 1);
    let smf = parse_smf(&to_smf(&sequence, &song).unwrap().bytes);
    let micros = |end: u64| {
        let ends = smf
            .tempos
            .iter()
            .skip(1)
            .map(|&(tick, _)| tick)
            .chain([u64::MAX]);
        let spans = smf.tempos.iter().zip(ends);
        let spans = spans.map(|(&(tick, rate), next)| {
            next.min(end).saturating_sub(tick.min(end)) * u64::from(rate)
        });
        spans.sum::<u64>() / u64::from(PPQ)
    };
    for span in &sequence.measures {
        let wanted = sequence.tempo.micros_at(span.start);
        assert!(micros(span.start).abs_diff(wanted) <= 5, "{}", span.start);
    }
}

/// Three eighth notes in the first bar, and a note on the next one's first beat.
fn upbeat() -> Song {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 2).unwrap();
    let at = |measure: usize, beat: usize| BeatPosition {
        track: TrackIndex::new(0),
        staff: gscore_model::StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let string = StringNumber::new(1).unwrap();
    let eighth = NoteValue::new(8, 0, None).unwrap();
    for beat in 0..3 {
        let _ = song.insert_beat(at(0, beat), eighth).unwrap();
        let fret = Fret::new(u8::try_from(beat).unwrap()).unwrap();
        let _ = song.set_note(at(0, beat), string, fret).unwrap();
    }
    // The rests the bar had.
    for _ in 0..4 {
        let _ = song.delete_beat(at(0, 3)).unwrap();
    }
    let _ = song
        .set_note(at(1, 0), string, Fret::new(5).unwrap())
        .unwrap();
    song
}

#[test]
fn the_bar_after_a_pickup_follows_at_once() {
    // What `our_note_starts` counts in.
    let quarter = 480;
    let mut song = upbeat();
    let starts = |song: &Song| -> Vec<u64> {
        let sequence = Sequence::new(song, None).unwrap();
        let starts = our_note_starts(&sequence);
        starts.into_iter().map(|(tick, _)| tick).collect()
    };
    let eighth = quarter / 2;
    let whole = [0, eighth, 2 * eighth, 4 * quarter];
    assert_eq!(starts(&song), whole);
    let change = song.set_pickup(true).unwrap();
    assert_eq!(starts(&song), [0, eighth, 2 * eighth, 3 * eighth]);
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.end, u64::from(PPQ) * 11 / 2);

    // The pairs of swing are the whole bar's: the off-beat comes first.
    let _ = song.set_feel(MeasureIndex::new(0), Feel::Eighth).unwrap();
    let swung = starts(&song);
    assert_eq!(swung[1], quarter / 3);
    assert_eq!(swung[2], quarter / 3 + quarter * 2 / 3);
    assert_eq!(swung[3], quarter / 3 + quarter);

    song.revert(&change).unwrap();
    assert!(!song.pickup());
    assert_eq!(starts(&song)[3], 4 * quarter);
}

#[test]
fn the_metronome_counts_a_pickup_to_the_next_bar() {
    let quarter = u64::from(PPQ);
    let mut song = upbeat();
    let _ = song.set_pickup(true).unwrap();
    let click = gscore_play::Click::default();
    let sequence = Sequence::with_click(&song, None, Some(click)).unwrap();
    let clicks: Vec<(u64, u8)> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn {
                channel: Channel::PERCUSSION,
                key,
                ..
            } => Some((event.tick, key)),
            _ => None,
        })
        .collect();
    // Beat 4 on the second eighth, then the accent on the next bar's first beat.
    let bar = quarter * 3 / 2;
    assert_eq!(clicks[0].0, quarter / 2);
    assert_eq!(clicks[1].0, bar);
    assert_ne!(clicks[0].1, clicks[1].1, "only the bar's start is accented");
    assert_eq!(clicks.len(), 5);
}

#[test]
fn a_midi_file_gives_a_pickup_its_own_time_signature() {
    let mut song = upbeat();
    let _ = song.set_pickup(true).unwrap();
    let bytes = to_smf(&Sequence::new(&song, None).unwrap(), &song)
        .unwrap()
        .bytes;
    let signatures: Vec<[u8; 2]> = bytes
        .windows(5)
        .filter(|meta| meta[..3] == [0xFF, 0x58, 0x04])
        .map(|meta| [meta[3], meta[4]])
        .collect();
    // 3/8, then 4/4 (the lower number as a power of two).
    assert_eq!(signatures, [[3, 3], [4, 2]]);
}

#[test]
fn a_pickup_without_notes_is_a_whole_bar() {
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let _ = song.set_pickup(true).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert_eq!(sequence.measures[0].end, 4 * u64::from(PPQ));
}
