//! Tests of the offline render and the WAV files it writes.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::testing::sine_soundfont;

#[test]
fn a_rendered_song_is_a_readable_wav_with_the_expected_sizes() {
    use gscore_model::testing::{self, TestNote};
    use gscore_play::Sequence;

    let bytes = sine_soundfont("Sine");
    let bank = SoundBank::from_bytes(&bytes).unwrap();
    let song =
        testing::song_with_notes(&[(4, &[TestNote::new(1, 5)]), (4, &[]), (4, &[]), (4, &[])])
            .unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let mut out = Vec::new();
    let info = write_wav_at(&mut out, &sequence, &bank, 16_000).unwrap();
    assert_eq!(info.sample_rate, 16_000);
    assert_eq!(&out[0..4], b"RIFF");
    assert_eq!(&out[8..12], b"WAVE");
    assert_eq!(&out[12..16], b"fmt ");
    assert_eq!(out.len(), 44 + usize::try_from(info.frames).unwrap() * 4);
    let chunk = u32::from_le_bytes(out[4..8].try_into().unwrap());
    assert_eq!(u64::from(chunk), out.len() as u64 - 8);
    let data = u32::from_le_bytes(out[40..44].try_into().unwrap());
    assert_eq!(u64::from(data), info.frames * 4);
    // Two seconds of a bar at 120 BPM, plus the two-second tail.
    assert_eq!(info.frames, 4 * 16_000);
    // Something was rendered (a sine SoundFont plays it).
    assert!(out[44..].iter().any(|&byte| byte != 0));
}

#[test]
fn a_late_plugin_does_not_shift_the_rendered_song() {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use gscore_guitar::{BlockKind, ChainSpec, External, ExternalBlock, ExternalSource};
    use gscore_model::testing::{self, TestNote};
    use gscore_play::Sequence;

    /// A plugin stand-in: hands its sound back `frames` late, and says so.
    struct Late {
        frames: usize,
        line: VecDeque<(f32, f32)>,
    }
    impl ExternalBlock for Late {
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                self.line.push_back((*l, *r));
                let (out_l, out_r) = if self.line.len() > self.frames {
                    self.line.pop_front().unwrap_or_default()
                } else {
                    (0.0, 0.0)
                };
                *l = out_l;
                *r = out_r;
            }
        }

        fn reset(&mut self) {
            self.line.clear();
        }

        fn latency(&self) -> u32 {
            u32::try_from(self.frames).unwrap_or(u32::MAX)
        }
    }
    struct LateSource(usize);
    impl ExternalSource for LateSource {
        fn key(&self) -> &str {
            "late"
        }

        fn instance(&self, _rate: u32) -> Option<Box<dyn ExternalBlock>> {
            Some(Box::new(Late {
                frames: self.0,
                line: VecDeque::with_capacity(self.0.saturating_add(64)),
            }))
        }
    }

    let bank = SoundBank::from_bytes(&sine_soundfont("Sine")).unwrap();
    let song = testing::song_with_notes(&[(4, &[TestNote::new(1, 5)])]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let render_with = |chains: &[ChainChoice], buses: &BusChoices| {
        let mut out = Vec::new();
        write_wav_with(
            &mut out,
            &sequence,
            &bank,
            16_000,
            &crate::RenderChoices {
                chains,
                ..crate::RenderChoices::plain(buses)
            },
        )
        .unwrap();
        out
    };
    let render = |chains: &[ChainChoice]| render_with(chains, &BusChoices::default());
    // The first sample that is not silence, in frames.
    let onset = |bytes: &[u8]| {
        bytes
            .get(44..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .position(|pair| *pair != [0, 0])
            .unwrap_or(0)
    };
    let plain = render(&[]);
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::External(External(Arc::new(LateSource(300)))));
    let late = render(&[(0, spec.clone(), ChainKnobs::default())]);
    assert_eq!(late.len(), plain.len(), "the file is as long as without it");
    assert!(
        onset(&late).abs_diff(onset(&plain)) <= 2,
        "the note starts where it does without the plugin: {} against {}",
        onset(&late),
        onset(&plain)
    );
    // A late plugin on a bus holds the dry mix back to its return; the file still
    // starts with the song.
    let late_bus = BusChoices {
        compressor: Some(BusChoice {
            spec,
            knobs: ChainKnobs::default(),
            level: 127,
            muted: false,
        }),
        ..BusChoices::default()
    };
    let bus = render_with(&[], &late_bus);
    assert_eq!(bus.len(), plain.len());
    assert!(
        onset(&bus).abs_diff(onset(&plain)) <= 2,
        "a bus plugin does not shift the song: {} against {}",
        onset(&bus),
        onset(&plain)
    );
}

#[test]
fn a_bus_stem_carries_only_what_the_bus_returns() {
    use gscore_guitar::{BlockKind, ChainSpec};
    use gscore_model::TrackIndex;
    use gscore_model::testing::{self, TestNote};
    use gscore_play::Sequence;

    let bytes = sine_soundfont("Sine");
    let bank = SoundBank::from_bytes(&bytes).unwrap();
    let mut song = testing::song_with_notes(&[(1, &[TestNote::new(1, 5)]), (4, &[])]).unwrap();
    // The track sends into the reverb bus.
    let _ = song.set_track_reverb(TrackIndex::new(0), 100).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let reverb = BusChoices {
        reverb: Some(BusChoice {
            spec: ChainSpec {
                blocks: [Some(BlockKind::Reverb), None, None, None, None],
            },
            knobs: ChainKnobs::default(),
            level: 127,
            muted: false,
        }),
        ..BusChoices::default()
    };
    let render = |buses: &BusChoices, part| {
        let mut out = Vec::new();
        write_wav_watched(
            &mut out,
            &sequence,
            &bank,
            16_000,
            &crate::RenderChoices::plain(buses),
            part,
            WavFormat::default(),
            &mut |_| ControlFlow::Continue(()),
        )
        .unwrap();
        out[44..].iter().any(|&byte| byte != 0)
    };
    // The track's stem has the note; without a bus the bus stem is silence (the dry
    // signal is left out), and with one it carries the reverb's return.
    assert!(render(&BusChoices::default(), StemPart::Tracks));
    assert!(!render(&BusChoices::default(), StemPart::Buses));
    assert!(render(&reverb, StemPart::Buses));
}

/// Six tracks strumming chords: two miked acoustics (they take the recorded pick noise by
/// turns), an electric, two of the SoundFont's and a drum kit, each sending into the buses.
#[cfg(not(target_arch = "wasm32"))]
fn band() -> Sequence {
    use gscore_model::testing::{self, TestNote};
    use gscore_model::{
        BeatEffect, BeatIndex, BeatPosition, MeasureIndex, StaffIndex, Stroke, StrokeDirection,
        TrackIndex, VoiceIndex,
    };
    use gscore_play::{StringKind, TrackEngine};

    let chord = [
        TestNote::new(6, 0),
        TestNote::new(5, 2),
        TestNote::new(4, 2),
    ];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(8, &chord); 8];
    let mut song = testing::song_with_notes_on_tracks(6, &beats).unwrap();
    for track in (0..6).map(TrackIndex::new) {
        let _ = song.set_track_reverb(track, 60).unwrap();
        for beat in (0..8).map(BeatIndex::new) {
            let at = BeatPosition {
                staff: StaffIndex::new(0),
                track,
                measure: MeasureIndex::new(0),
                voice: VoiceIndex::new(0),
                beat,
            };
            let brush = BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Down)));
            let _ = song.set_beat_effect(at, brush).unwrap();
        }
    }
    let _ = song.set_track_drums(TrackIndex::new(5), true).unwrap();
    let mut sequence = Sequence::new(&song, None).unwrap().with_modelled_guitars();
    let performance = std::sync::Arc::make_mut(&mut sequence.performance);
    for (track, engine) in [
        (2, TrackEngine::Modelled(StringKind::Electric)),
        (3, TrackEngine::SoundFont),
        (4, TrackEngine::SoundFont),
    ] {
        performance.tracks[track].engine = engine;
        performance.tracks[track].lanes[0].engine = engine;
    }
    for note in &mut performance.notes {
        if note.track == 5 {
            note.key = 36;
        }
    }
    performance.index_engine_notes();
    sequence.refresh_midi();
    sequence
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_render_spread_over_cores_has_the_samples_of_one_engine() {
    use gscore_guitar::{BlockKind, ChainSpec, measured_body_response};

    const RATE: u32 = 22_050;
    let bank = SoundBank::from_bytes(&sine_soundfont("Sine")).unwrap();
    let sequence = std::sync::Arc::new(band());
    let spec = |kind| {
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(kind);
        spec
    };
    let knobs = ChainKnobs::default();
    let body = || spec(BlockKind::Impulse(measured_body_response()));
    let chains = [
        (0, body(), knobs),
        (1, body(), knobs),
        (2, spec(BlockKind::Compressor), knobs),
        (4, spec(BlockKind::Compressor), knobs),
    ];
    let rooms = [(5, crate::drum_room_spec(), crate::drum_room_knobs(), 90)];
    let parts = [(5, 0, 110, 50, 70, spec(BlockKind::Compressor), knobs)];
    let bus = |kind| {
        Some(BusChoice {
            spec: spec(kind),
            knobs,
            level: 110,
            muted: false,
        })
    };
    let reverb = BusChoices {
        reverb: bus(BlockKind::Reverb),
        comp_sends: (0..6).map(|track| (track, 80)).collect(),
        loudness_db: 3.0,
        ..BusChoices::default()
    };
    let compressor = BusChoices {
        reverb: None,
        compressor: bus(BlockKind::Compressor),
        ..reverb.clone()
    };
    let whole = BusChoices {
        compressor: compressor.compressor.clone(),
        master: bus(BlockKind::Compressor),
        ..reverb.clone()
    };
    let base = crate::RenderChoices {
        models: &[],
        track_models: &[],
        chains: &chains,
        trims: &[(1, -3.0), (3, 2.0)],
        rooms: &rooms,
        kits: &[],
        parts: &parts,
        buses: &whole,
    };
    fn through<'a>(
        base: crate::RenderChoices<'a>,
        buses: &'a BusChoices,
    ) -> crate::RenderChoices<'a> {
        crate::RenderChoices { buses, ..base }
    }
    let one = |buses, part| {
        let mut frames = Vec::new();
        render_part_with(
            &sequence,
            &bank,
            RATE,
            &through(base, buses),
            part,
            Cores::One,
            &mut |_| ControlFlow::Continue(()),
            &mut |l, r| {
                frames.push((l.to_bits(), r.to_bits()));
                Ok(())
            },
        )
        .unwrap();
        frames
    };
    let spread = |buses: &[&BusChoices], part, cores| {
        let choices: Vec<_> = buses.iter().map(|buses| through(base, buses)).collect();
        let mut files = vec![Vec::new(); buses.len()];
        render_spread(
            &sequence,
            &bank,
            RATE,
            &choices,
            part,
            cores,
            &mut |_| ControlFlow::Continue(()),
            &mut |file, l, r| {
                files[file].push((l.to_bits(), r.to_bits()));
                Ok(())
            },
        )
        .unwrap();
        files
    };
    // Few cores put the SoundFont's tracks into one share, more into several.
    let mix = one(&whole, StemPart::Tracks);
    assert!(mix.iter().any(|frame| *frame != (0, 0)));
    for cores in [2, 12] {
        let files = spread(&[&whole], StemPart::Tracks, cores);
        assert!(files[0] == mix, "the mix on {cores} cores");
    }
    // The bus stems of one pass are those of a pass each.
    let files = spread(&[&reverb, &compressor], StemPart::Buses, 4);
    let alone = [&reverb, &compressor].map(|buses| one(buses, StemPart::Buses));
    assert!(files[0] == alone[0], "the reverb's stem");
    assert!(files[1] == alone[1], "the compressor's stem");
    assert!(alone[0] != alone[1]);

    // Ending early, by the watcher or a full disk, ends every engine.
    let stopped = |watch: Watch<'_>, full: bool| {
        render_spread(
            &sequence,
            &bank,
            RATE,
            &[base],
            StemPart::Tracks,
            4,
            watch,
            &mut |_, _, _| {
                if full {
                    Err(PlayError::Device("the disk is full".to_owned()))
                } else {
                    Ok(())
                }
            },
        )
    };
    assert!(matches!(
        stopped(&mut |_| ControlFlow::Break(()), false),
        Err(PlayError::Cancelled)
    ));
    assert!(matches!(
        stopped(&mut |_| ControlFlow::Continue(()), true),
        Err(PlayError::Device(message)) if message == "the disk is full"
    ));
}

#[test]
fn a_bad_sample_rate_is_an_error() {
    use gscore_model::testing::{self, GUITAR_6};
    use gscore_play::Sequence;

    let bytes = sine_soundfont("Sine");
    let bank = SoundBank::from_bytes(&bytes).unwrap();
    let song = testing::song(&[GUITAR_6], 1).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    assert!(write_wav_at(Vec::new(), &sequence, &bank, 0).is_err());
}

/// `frames` written as `format`, and the file's bytes.
fn wav_of(format: WavFormat, frames: &[(f32, f32)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut file = WavFile::start(&mut out, frames.len() as u64, 48_000, format).unwrap();
    for &(left, right) in frames {
        file.put(left, right).unwrap();
    }
    file.finish().unwrap();
    out
}

#[test]
fn every_depth_and_channel_count_reads_back_as_it_was_written() {
    let frames = [(0.5, -0.25), (1.0, 0.0), (-1.0, -1.0)];
    for depth in WavDepth::ALL {
        for mono in [false, true] {
            let bytes = wav_of(WavFormat { depth, mono }, &frames);
            let what = format!("{depth:?}, mono {mono}");
            // The outer size counts what follows it, and every chunk ends on an even byte.
            let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
            assert_eq!(size as usize, bytes.len() - 8, "{what}");
            assert_eq!(bytes.len() % 2, 0, "{what}");
            let number = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let float = depth == WavDepth::Float32;
            assert_eq!(number(20), if float { 3 } else { 1 }, "{what}");
            assert_eq!(number(22), if mono { 1 } else { 2 }, "{what}");
            assert_eq!(number(34), depth.bits(), "{what}");
            let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
            let wide = usize::from(depth.bits() / 8);
            let read = |index: usize| {
                let at = data + index * wide;
                let sample = &bytes[at..at + wide];
                match depth {
                    WavDepth::Int16 => {
                        f32::from(i16::from_le_bytes(sample.try_into().unwrap())) / 32_767.0
                    }
                    WavDepth::Int24 => {
                        let whole = i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8;
                        whole as f32 / 8_388_607.0
                    }
                    WavDepth::Float32 => f32::from_le_bytes(sample.try_into().unwrap()),
                }
            };
            for (index, &(left, right)) in frames.iter().enumerate() {
                let wanted = if mono {
                    vec![(left + right) / 2.0]
                } else {
                    vec![left, right]
                };
                for (channel, wanted) in wanted.iter().enumerate() {
                    let got = read(index * if mono { 1 } else { 2 } + channel);
                    assert!((got - wanted).abs() < 1e-4, "{what}: {got} for {wanted}");
                }
            }
        }
    }
}

#[test]
fn only_floating_point_keeps_what_is_above_full_level() {
    let loud = [(1.5, f32::NAN)];
    let bytes = wav_of(
        WavFormat {
            depth: WavDepth::Float32,
            mono: false,
        },
        &loud,
    );
    assert_eq!(
        bytes[bytes.len() - 8..bytes.len() - 4],
        1.5_f32.to_le_bytes()
    );
    assert_eq!(bytes[bytes.len() - 4..], 0.0_f32.to_le_bytes());
    let bytes = wav_of(WavFormat::default(), &loud);
    assert_eq!(
        bytes[bytes.len() - 4..bytes.len() - 2],
        i16::MAX.to_le_bytes()
    );
}
