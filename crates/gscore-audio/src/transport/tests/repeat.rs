//! Exercise a repeated score through the transport with a manual clock.

use super::*;
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, StaffIndex, StringNumber, TrackIndex, VoiceIndex,
    testing,
};

fn repeated_sequence() -> Arc<Sequence> {
    let mut song = testing::song_with_repeats(2, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let _ = song.set_tempo(120).unwrap();
    for bar in 0..2 {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(bar),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let _ = song
            .set_note(
                at,
                StringNumber::new(if bar == 0 { 1 } else { 2 }).unwrap(),
                Fret::new(0).unwrap(),
            )
            .unwrap();
    }
    Arc::new(Sequence::new(&song, None).unwrap())
}

fn note(event: MidiEvent) -> Option<(u8, bool)> {
    match event {
        MidiEvent::NoteOn { key, .. } => Some((key, true)),
        MidiEvent::NoteOff { key, .. } => Some((key, false)),
        _ => None,
    }
}

#[test]
fn a_second_pass_resumes_once_unless_a_seek_moved_past_the_note() {
    let sequence = repeated_sequence();
    let notes: Vec<_> = sequence
        .events
        .iter()
        .filter_map(|e| note(e.event).map(|(key, on)| (e.tick, key, on)))
        .collect();
    // Two 4/4 bars twice. Each open string occupies the first quarter of its bar.
    assert_eq!(
        notes,
        [
            (0, 64, true),
            (960, 64, false),
            (3840, 59, true),
            (4800, 59, false),
            (7680, 64, true),
            (8640, 64, false),
            (11520, 59, true),
            (12480, 59, false),
        ]
    );

    for seek in [false, true] {
        let mut transport = Transport::default();
        let mut out = Recorder::default();
        let _ = transport.handle(Command::Load(Arc::clone(&sequence)), 0, &mut out);
        let _ = transport.handle(Command::Play, 0, &mut out);
        transport.advance(4_250_000, &mut out);
        assert_eq!(transport.position(), 8160);
        let _ = transport.handle(Command::Pause, 4_250_000, &mut out);
        out.events.clear();
        if seek {
            let _ = transport.handle(Command::Seek(9600), 5_000_000, &mut out);
        }
        transport.advance(6_000_000, &mut out);
        assert!(!out.events.iter().any(|e| e.is_note()));
        let _ = transport.handle(Command::Play, 6_000_000, &mut out);
        let attacks = |out: &Recorder| {
            out.events
                .iter()
                .copied()
                .filter_map(note)
                .collect::<Vec<_>>()
        };
        let mut expected = Vec::new();
        if !seek {
            expected.push((64, true));
        }
        assert_eq!(attacks(&out), expected, "on resume, seek={seek}");
        transport.advance(6_249_000, &mut out);
        assert_eq!(attacks(&out), expected, "at tick {}", transport.position());
        transport.advance(6_250_000, &mut out);
        if !seek {
            assert_eq!(transport.position(), 8640);
            expected.push((64, false));
        }
        assert_eq!(attacks(&out), expected, "at tick {}", transport.position());
        transport.advance(if seek { 7_000_000 } else { 7_750_000 }, &mut out);
        expected.push((59, true));
        assert_eq!(
            attacks(&out),
            expected,
            "next bar, tick {}",
            transport.position()
        );
    }
}
