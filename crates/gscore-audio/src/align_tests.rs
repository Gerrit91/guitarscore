#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use gscore_play::{MediaSync, PPQ, TickAnchor, TimedEvent};

use super::*;

const RATE: u32 = 44_100;

/// A twelve-bar score with a melody of quarter notes (a different pitch on most beats,
/// from a fixed pseudo-random walk), at the song's own tempo (120 bpm).
fn melody() -> Sequence {
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 12).unwrap();
    let mut sequence = Sequence::new(&song, None).unwrap();
    let channel = sequence.tracks[0].channel;
    let quarter = u64::from(PPQ);
    let mut state = 12_345_u32;
    let mut events = Vec::new();
    for span in sequence.measures.clone() {
        for beat in 0..4 {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let key = 48 + ((state >> 16) % 25) as u8;
            let tick = span.start + beat * quarter;
            events.push(TimedEvent {
                tick,
                track: 0,
                event: MidiEvent::NoteOn {
                    channel,
                    key,
                    velocity: if beat == 0 { 110 } else { 80 },
                },
            });
            events.push(TimedEvent {
                tick: tick + quarter * 9 / 10,
                track: 0,
                event: MidiEvent::NoteOff { channel, key },
            });
        }
    }
    events.sort_by_key(|event| event.tick);
    sequence.events = events;
    sequence
}

/// The score played as `sequence` with the tempo map `tempo`: plucked tones (a fundamental
/// and two overtones, decaying) over a little noise, mono at 44.1 kHz, `length` seconds.
fn played(sequence: &Sequence, tempo: &gscore_play::TempoMap, length: f64) -> Vec<i16> {
    played_in_noise(sequence, tempo, length, 0.004)
}

/// [`played`] over noise of `noise` (peak to peak, 1 full scale).
fn played_in_noise(
    sequence: &Sequence,
    tempo: &gscore_play::TempoMap,
    length: f64,
    noise: f32,
) -> Vec<i16> {
    let mut out = vec![0.0_f32; (length * f64::from(RATE)) as usize];
    for timed in &sequence.events {
        let MidiEvent::NoteOn { key, velocity, .. } = timed.event else {
            continue;
        };
        let start = tempo.micros_at(timed.tick) as f64 / 1e6;
        let hz = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
        let level = f64::from(velocity) / 127.0 * 0.25;
        let first = (start * f64::from(RATE)) as usize;
        for (i, sample) in out.iter_mut().skip(first).take(RATE as usize).enumerate() {
            let t = i as f64 / f64::from(RATE);
            let phase = 2.0 * std::f64::consts::PI * hz * t;
            let tone = phase.sin() + 0.4 * (2.0 * phase).sin() + 0.2 * (3.0 * phase).sin();
            *sample += (level * (-t / 0.35).exp() * tone) as f32;
        }
    }
    let mut state = 1_u32;
    out.iter()
        .map(|sample| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * noise;
            ((sample + hiss).clamp(-1.0, 1.0) * 32_000.0) as i16
        })
        .collect()
}

fn never() -> bool {
    false
}

#[test]
fn the_fft_finds_a_bins_sine() {
    let fft = Fft::new(64);
    let mut re: Vec<f32> = (0..64)
        .map(|i| (2.0 * std::f32::consts::PI * 5.0 * i as f32 / 64.0).cos())
        .collect();
    let mut im = vec![0.0; 64];
    fft.forward(&mut re, &mut im);
    let magnitude = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
    assert!((magnitude(5) - 32.0).abs() < 1e-3, "{}", magnitude(5));
    assert!(magnitude(4) < 1e-3 && magnitude(6) < 1e-3);
}

#[test]
fn a_slower_recording_with_an_intro_is_found_bar_by_bar() {
    let sequence = melody();
    // The recording: 3 s before bar 1, the first half 15 % slower than written, the second
    // 5 % faster.
    let bars = &sequence.measures;
    let two_bars = 4.0;
    let middle = 3.0 + 6.0 * two_bars / 2.0 * 1.15;
    let last = middle + 5.0 * two_bars / 2.0 * 0.95;
    let anchors = [
        TickAnchor {
            tick: 0,
            media_micros: 3_000_000,
        },
        TickAnchor {
            tick: bars[6].start,
            media_micros: (middle * 1e6) as u64,
        },
        TickAnchor {
            tick: bars[11].start,
            media_micros: (last * 1e6) as u64,
        },
    ];
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played(&warped, &warped.tempo, last + 4.0);

    let found = align_recording(&sequence, &samples, 1, RATE, &never).unwrap();
    assert!(found.cost < 0.6, "cost {}", found.cost);
    assert_eq!(found.bars.first().map(|b| b.0), Some(0));
    assert!(found.bars.len() >= 11, "{:?}", found.bars);
    for &(index, micros) in &found.bars {
        let expected = warped.tempo.micros_at(bars[index].start);
        let error = micros.abs_diff(expected as i64);
        // Within 20 ms: the overall tempo lies between the halves', and each half pays a
        // little for its own.
        assert!(
            error < 20_000,
            "bar {}: {micros} µs, expected {expected} µs",
            index + 1
        );
    }
}

#[test]
fn silence_does_not_match_and_cancelling_stops() {
    let sequence = melody();
    let silence = vec![0_i16; RATE as usize * 20];
    assert!(align_recording(&sequence, &silence, 1, RATE, &never).is_err());
    let samples = played(&sequence, &sequence.tempo, 26.0);
    assert_eq!(
        align_recording(&sequence, &samples, 1, RATE, &|| true),
        Err(AlignError::Cancelled)
    );
    // A score without notes has nothing to sync with.
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).unwrap();
    let empty = Sequence::new(&song, None).unwrap();
    assert!(matches!(
        align_recording(&empty, &samples, 1, RATE, &never),
        Err(AlignError::Empty(_))
    ));
}

#[test]
fn a_long_recording_takes_the_coarse_and_fine_passes() {
    // Forty-eight bars (the melody four times) against a recording 10 % faster: enough
    // frames for the coarse pass to group them.
    let mut sequence = melody();
    let one = sequence.clone();
    let length = one.end;
    for copy in 1..4_u64 {
        for event in &one.events {
            sequence.events.push(TimedEvent {
                tick: event.tick + copy * length,
                ..*event
            });
        }
        for span in &one.measures {
            let mut span = span.clone();
            span.start += copy * length;
            span.end += copy * length;
            sequence.measures.push(span);
        }
    }
    sequence.events.sort_by_key(|event| event.tick);
    sequence.end = length * 4;
    let anchors = [
        TickAnchor {
            tick: 0,
            media_micros: 1_000_000,
        },
        TickAnchor {
            tick: sequence.measures[47].start,
            media_micros: (1.0 + 47.0 * 2.0 / 1.1) as u64 * 1_000_000,
        },
    ];
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let seconds = warped.micros() as f64 / 1e6 + 3.0;
    let samples = played(&warped, &warped.tempo, seconds);
    let found = align_recording(&sequence, &samples, 1, RATE, &never).unwrap();
    for &(index, micros) in &found.bars {
        let expected = warped.tempo.micros_at(sequence.measures[index].start);
        assert!(
            micros.abs_diff(expected as i64) < 25_000,
            "bar {}",
            index + 1
        );
    }
}

#[test]
fn bars_placed_by_hand_guide_the_search_and_stay() {
    let sequence = melody();
    let bars = &sequence.measures;
    // Played 10 % slower, 3 s in.
    let anchors = [
        TickAnchor {
            tick: 0,
            media_micros: 3_000_000,
        },
        TickAnchor {
            tick: bars[11].start,
            media_micros: 3_000_000 + (11.0 * 2.0 * 1.1 * 1e6) as u64,
        },
    ];
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played(&warped, &warped.tempo, 3.0 + 11.0 * 2.2 + 4.0);
    let expected = |index: usize| warped.tempo.micros_at(bars[index].start) as i64;
    // Bar 1 placed exactly, bar 7 roughly (60 ms late): it snaps onto its notes.
    let guides = [(0, expected(0)), (6, expected(6) + 60_000)];
    let found =
        align_recording_near(&sequence, &samples, 1, RATE, &guides, Timing::Free, &never).unwrap();
    assert!(found.bars.len() >= 11, "{:?}", found.bars);
    for &(index, micros) in &found.bars {
        assert!(
            micros.abs_diff(expected(index)) < 15_000,
            "bar {}: {micros} µs, expected {}",
            index + 1,
            expected(index)
        );
    }
    // A guide wins over found bars it would put out of order.
    let mut placed = vec![
        (0, 1_000_000),
        (1, 3_000_000),
        (2, 5_000_000),
        (3, 7_000_000),
    ];
    keep_guides(&mut placed, &[(2, 2_000_000)]);
    assert_eq!(placed, vec![(0, 1_000_000), (2, 2_000_000), (3, 7_000_000)]);
}

#[test]
fn a_pickup_bar_starts_before_the_recording() {
    // Bar 1 is a pickup: only its last beat is played, and the recording starts on it,
    // its rests not recorded. The sync puts bar 1 that far before the recording's start.
    let mut sequence = melody();
    let last_beat = sequence.measures[0].start + 3 * u64::from(PPQ);
    sequence.events.retain(|event| event.tick >= last_beat);
    let rests = 1.5;
    let full = played(&sequence, &sequence.tempo, 26.0);
    let cut = (rests * f64::from(RATE)) as usize;
    let samples = &full[cut..];
    let found = align_recording(&sequence, samples, 1, RATE, &never).unwrap();
    let first = found.bars.first().copied().unwrap();
    assert_eq!(first.0, 0, "{:?}", found.bars);
    assert!(
        (first.1 + 1_500_000).abs() < 30_000,
        "bar 1 at {} µs",
        first.1
    );
    // And the bars after it where they are played.
    for &(index, micros) in found.bars.iter().skip(1) {
        let expected = sequence.tempo.micros_at(sequence.measures[index].start) as i64 - 1_500_000;
        assert!(micros.abs_diff(expected) < 20_000, "bar {}", index + 1);
    }
}

/// The melody four times (48 bars).
fn long_melody() -> Sequence {
    let mut sequence = melody();
    let one = sequence.clone();
    let length = one.end;
    for copy in 1..4_u64 {
        for event in &one.events {
            sequence.events.push(TimedEvent {
                tick: event.tick + copy * length,
                ..*event
            });
        }
        for span in &one.measures {
            let mut span = span.clone();
            span.start += copy * length;
            span.end += copy * length;
            sequence.measures.push(span);
        }
    }
    sequence.events.sort_by_key(|event| event.tick);
    sequence.end = length * 4;
    sequence
}

#[test]
fn a_band_without_a_click_is_followed_between_bars_placed_by_hand() {
    // Every bar at its own tempo, drifting between 15 % slower and 15 % faster (no click),
    // 1 s in; a bar placed by hand every eight bars. The bars between them follow the
    // music, not a straight line between the placed ones.
    let sequence = long_melody();
    let mut state = 777_u32;
    let mut factor = 1.0_f64;
    let mut at = 1.0_f64;
    let mut anchors = Vec::new();
    for span in &sequence.measures {
        anchors.push(TickAnchor {
            tick: span.start,
            media_micros: (at * 1e6) as u64,
        });
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let step = ((state >> 16) % 1000) as f64 / 1000.0 - 0.5;
        factor = (factor + step * 0.12).clamp(0.85, 1.15);
        at += 2.0 * factor;
    }
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    // Under loud noise, as the notes are in a dense mix.
    let samples = played_in_noise(&warped, &warped.tempo, at + 3.0, 0.3);
    let expected = |index: usize| warped.tempo.micros_at(sequence.measures[index].start) as i64;
    let guides: Vec<(usize, i64)> = (0..48)
        .step_by(8)
        .map(|index| (index, expected(index)))
        .collect();
    let found =
        align_recording_near(&sequence, &samples, 1, RATE, &guides, Timing::Free, &never).unwrap();
    assert!(found.bars.len() >= 46, "{:?}", found.bars);
    let errors: Vec<i64> = found
        .bars
        .iter()
        .map(|&(index, micros)| micros - expected(index))
        .collect();
    let worst = errors.iter().map(|e| e.abs()).max().unwrap();
    assert!(worst < 30_000, "errors {errors:?}");
}

#[test]
fn a_band_to_a_click_has_its_bars_spaced_evenly_between_bars_placed_by_hand() {
    // A steady 10 % slower, 1 s in, but bars 9 to 15 sound nothing like the score (played
    // otherwise than written: only noise there); a bar placed by hand every eight. Between
    // them the bars are spaced by the written tempo, where the music cannot tell.
    let sequence = long_melody();
    let anchors: Vec<TickAnchor> = sequence
        .measures
        .iter()
        .enumerate()
        .map(|(index, span)| TickAnchor {
            tick: span.start,
            media_micros: 1_000_000 + index as u64 * 2_200_000,
        })
        .collect();
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let expected = |index: usize| 1_000_000 + index as i64 * 2_200_000;
    let mut samples = played(&warped, &warped.tempo, 1.0 + 48.0 * 2.2 + 3.0);
    let sample_at = |micros: i64| (micros as f64 / 1e6 * f64::from(RATE)) as usize;
    let mut state = 99_u32;
    for sample in &mut samples[sample_at(expected(9))..sample_at(expected(16))] {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *sample = ((state >> 16) as i16).wrapping_sub(i16::MAX / 2) / 3;
    }
    let guides: Vec<(usize, i64)> = (0..48)
        .step_by(8)
        .map(|index| (index, expected(index)))
        .collect();
    let error = |timing| {
        let found =
            align_recording_near(&sequence, &samples, 1, RATE, &guides, timing, &never).unwrap();
        found
            .bars
            .iter()
            .filter(|bar| (9..16).contains(&bar.0))
            .map(|&(index, micros)| (micros - expected(index)).abs())
            .max()
    };
    let steady = error(Timing::Steady);
    assert!(steady.is_some_and(|worst| worst < 5_000), "{steady:?}");
    let free = error(Timing::Free);
    assert!(free.is_none_or(|worst| worst > 20_000), "{free:?}");
}

#[test]
fn a_band_to_a_click_follows_the_line_beyond_the_first_and_last_bar_placed() {
    // A steady 10 % slower, 1 s in; the first six bars and the last eight sound nothing like
    // the score (noise). Only bars 10 and 30 are placed by hand: the bars before and after
    // them go on at the tempo between the two, as do the ones the music cannot tell.
    let sequence = long_melody();
    let anchors: Vec<TickAnchor> = sequence
        .measures
        .iter()
        .enumerate()
        .map(|(index, span)| TickAnchor {
            tick: span.start,
            media_micros: 1_000_000 + index as u64 * 2_200_000,
        })
        .collect();
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let expected = |index: usize| 1_000_000 + index as i64 * 2_200_000;
    let mut samples = played(&warped, &warped.tempo, 1.0 + 48.0 * 2.2 + 3.0);
    let sample_at = |micros: i64| (micros as f64 / 1e6 * f64::from(RATE)) as usize;
    let mut state = 7_u32;
    for range in [
        0..sample_at(expected(6)),
        sample_at(expected(40))..samples.len(),
    ] {
        for sample in &mut samples[range] {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *sample = ((state >> 16) as i16).wrapping_sub(i16::MAX / 2) / 3;
        }
    }
    let guides = [(10, expected(10)), (30, expected(30))];
    let found = align_recording_near(
        &sequence,
        &samples,
        1,
        RATE,
        &guides,
        Timing::Steady,
        &never,
    )
    .unwrap();
    assert_eq!(found.bars.len(), 48, "every bar: {:?}", found.bars);
    let worst = found
        .bars
        .iter()
        .map(|&(index, micros)| (micros - expected(index)).abs())
        .max();
    assert!(worst.is_some_and(|worst| worst < 5_000), "{worst:?}");

    // One bar placed: the line goes on at the overall tempo the search found.
    let found = align_recording_near(
        &sequence,
        &samples,
        1,
        RATE,
        &guides[..1],
        Timing::Steady,
        &never,
    )
    .unwrap();
    let steps: Vec<i64> = found
        .bars
        .windows(2)
        .map(|pair| pair[1].1 - pair[0].1)
        .collect();
    assert!(
        steps.windows(2).all(|pair| (pair[1] - pair[0]).abs() <= 1),
        "evenly spaced: {steps:?}"
    );
}

#[test]
fn a_band_whose_tempo_against_the_tab_changes_by_section_is_followed_past_the_bars_placed() {
    // The first 24 bars 5 % faster than written, the last 24 bars 3 % slower, under noise;
    // only the first two bars placed by hand. The bars are found in both halves. (A clean
    // melody is followed even at one overall tempo; on a dense real mix it drifted by a
    // beat within bars until the tempo was heard section by section.)
    let sequence = long_melody();
    let mut at = 0.7_f64;
    let anchors: Vec<TickAnchor> = sequence
        .measures
        .iter()
        .enumerate()
        .map(|(index, span)| {
            let anchor = TickAnchor {
                tick: span.start,
                media_micros: (at * 1e6) as u64,
            };
            at += if index < 24 { 2.0 * 0.95 } else { 2.0 * 1.03 };
            anchor
        })
        .collect();
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played_in_noise(&warped, &warped.tempo, at + 3.0, 0.3);
    let expected = |index: usize| warped.tempo.micros_at(sequence.measures[index].start) as i64;
    let guides = [(0, expected(0)), (1, expected(1))];
    let found =
        align_recording_near(&sequence, &samples, 1, RATE, &guides, Timing::Free, &never).unwrap();
    assert!(found.bars.len() >= 46, "{:?}", found.bars);
    let errors: Vec<i64> = found
        .bars
        .iter()
        .map(|&(index, micros)| micros - expected(index))
        .collect();
    let worst = errors.iter().map(|e| e.abs()).max().unwrap();
    assert!(worst < 40_000, "errors {errors:?}");
}

/// Twenty-four bars: one guitar alone and quiet for twelve, then the band (two guitars
/// and a bass, loud) for twelve; the same one-bar riff of quarter notes throughout, so
/// nothing but the entry tells one bar from the next.
fn band_entering() -> Sequence {
    use gscore_model::testing::{BASS_4, GUITAR_6};
    let song = gscore_model::testing::song(&[GUITAR_6, GUITAR_6, BASS_4], 24).unwrap();
    let mut sequence = Sequence::new(&song, None).unwrap();
    let channels: Vec<Channel> = sequence.tracks.iter().map(|track| track.channel).collect();
    let quarter = u64::from(PPQ);
    let riff = [52_u8, 55, 59, 57];
    let mut events = Vec::new();
    for (bar, span) in sequence.measures.clone().into_iter().enumerate() {
        for (beat, &key) in (0_u64..).zip(&riff) {
            let tick = span.start + beat * quarter;
            let parts: &[(usize, i8)] = if bar < 12 {
                &[(0, 0)]
            } else {
                &[(0, 0), (1, 7), (2, -24)]
            };
            for &(track, interval) in parts {
                let key = (i16::from(key) + i16::from(interval)) as u8;
                let channel = channels[track];
                let velocity = if bar < 12 { 35 } else { 120 };
                events.push(TimedEvent {
                    tick,
                    track,
                    event: MidiEvent::NoteOn {
                        channel,
                        key,
                        velocity,
                    },
                });
                events.push(TimedEvent {
                    tick: tick + quarter * 9 / 10,
                    track,
                    event: MidiEvent::NoteOff { channel, key },
                });
            }
        }
    }
    events.sort_by_key(|event| event.tick);
    sequence.events = events;
    sequence
}

#[test]
fn the_band_entering_is_a_landmark_in_the_score_and_in_the_recording() {
    let sequence = band_entering();
    let entry = sequence.measures[12].start;
    let found = landmarks::score_landmarks(&sequence);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].tick, entry);
    assert_eq!(found[0].kind, landmarks::Kind::Entry);
    // Played 2 s late; the recording is louder from then on.
    let anchors = [
        TickAnchor {
            tick: 0,
            media_micros: 2_000_000,
        },
        TickAnchor {
            tick: sequence.measures[23].end,
            media_micros: 50_000_000,
        },
    ];
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played(&warped, &warped.tempo, 52.0);
    let analysis = Analysis::new(RATE);
    let mono = analysis.mono(&samples, 1);
    let heard = landmarks::recording_landmarks(&mono, analysis.rate);
    let at = warped.tempo.micros_at(entry) as f64 / 1e6;
    assert!(
        heard
            .iter()
            .any(|landmark| (landmark.seconds - at).abs() <= 0.06),
        "{at} {heard:?}"
    );
}

#[test]
fn a_band_entering_is_placed_where_it_is_heard_though_the_tempo_drifts() {
    // The quiet half 12 % slower than written, the band 6 % faster: one overall tempo is
    // off in both halves, and a riff that repeats every bar does not say which bar is
    // which; the entry is where it is heard.
    let sequence = band_entering();
    let mut at = 1.5_f64;
    let anchors: Vec<TickAnchor> = sequence
        .measures
        .iter()
        .enumerate()
        .map(|(index, span)| {
            let anchor = TickAnchor {
                tick: span.start,
                media_micros: (at * 1e6) as u64,
            };
            at += if index < 12 { 2.0 * 1.12 } else { 2.0 * 0.94 };
            anchor
        })
        .collect();
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played_in_noise(&warped, &warped.tempo, at + 2.0, 0.1);
    let found = align_recording(&sequence, &samples, 1, RATE, &never).unwrap();
    let expected = |index: usize| warped.tempo.micros_at(sequence.measures[index].start) as i64;
    let entry = found.bars.iter().find(|bar| bar.0 == 12).unwrap();
    eprintln!(
        "ERR {:?}",
        found
            .bars
            .iter()
            .map(|&(i, m)| (i, (m - expected(i)) / 1000))
            .collect::<Vec<_>>()
    );
    assert!(
        (entry.1 - expected(12)).abs() < 30_000,
        "entry at {} instead of {}",
        entry.1,
        expected(12)
    );
    // The bars around it follow (the first bar, after silence, has nothing to go by).
    let worst = found
        .bars
        .iter()
        .filter(|bar| bar.0 > 0)
        .map(|&(index, micros)| (micros - expected(index)).abs())
        .max()
        .unwrap();
    assert!(worst < 60_000, "{:?}", found.bars);
}

#[test]
fn a_bar_placed_by_hand_does_not_move_the_bars_past_the_next_landmark() {
    let sequence = band_entering();
    let mut at = 1.5_f64;
    let anchors: Vec<TickAnchor> = sequence
        .measures
        .iter()
        .enumerate()
        .map(|(index, span)| {
            let anchor = TickAnchor {
                tick: span.start,
                media_micros: (at * 1e6) as u64,
            };
            at += if index < 12 { 2.0 * 1.12 } else { 2.0 * 0.94 };
            anchor
        })
        .collect();
    let warped = MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let samples = played_in_noise(&warped, &warped.tempo, at + 2.0, 0.1);
    let without = align_recording(&sequence, &samples, 1, RATE, &never).unwrap();
    // Bar 4 placed a little off: it stays there, and from the entry (bar 13) on nothing
    // moves.
    let placed = without.bars.iter().find(|bar| bar.0 == 3).unwrap().1 + 120_000;
    let found = align_recording_near(
        &sequence,
        &samples,
        1,
        RATE,
        &[(3, placed)],
        Timing::Free,
        &never,
    )
    .unwrap();
    let bar = |bars: &[(usize, i64)], index: usize| bars.iter().find(|bar| bar.0 == index).copied();
    assert!((bar(&found.bars, 3).unwrap().1 - placed).abs() <= 80_000);
    for index in 12..24 {
        assert_eq!(
            bar(&found.bars, index),
            bar(&without.bars, index),
            "bar {}",
            index + 1
        );
    }
}

/// A bar line found a little late (one bar slow, the next equally fast, the music around
/// steady) goes onto the line between its neighbours; a real slowing, one long bar and a
/// bar placed by hand stay as they are.
#[test]
fn a_lone_kink_goes_onto_the_line_between_its_neighbours() {
    let sequence = melody();
    let bar = sequence.tempo.micros_at(sequence.measures[1].start) as i64;
    let steady: Vec<(usize, i64)> = (0..12).map(|i| (i, 500_000 + i as i64 * bar)).collect();

    // Bar 6's line 4 % of a bar late.
    let mut bars = steady.clone();
    bars[6].1 += bar / 25;
    even_out_lone_kinks(&sequence, &mut bars, &[]);
    assert_eq!(bars, steady);

    // Placed by hand: it stays.
    let mut placed = steady.clone();
    placed[6].1 += bar / 25;
    let before = placed.clone();
    even_out_lone_kinks(&sequence, &mut placed, &[6]);
    assert_eq!(placed, before);

    // The band slows down from bar 6 on: nothing moves.
    let slowing: Vec<(usize, i64)> = (0..12)
        .map(|i| {
            let later = (i as i64 - 6).max(0);
            (i, 500_000 + i as i64 * bar + later * bar / 5)
        })
        .collect();
    let mut bars = slowing.clone();
    even_out_lone_kinks(&sequence, &mut bars, &[]);
    assert_eq!(bars, slowing);

    // Bar 5 held a third longer (a held chord), the others steady: nothing moves.
    let held: Vec<(usize, i64)> = (0..12)
        .map(|i| {
            (
                i,
                500_000 + i as i64 * bar + if i > 5 { bar / 3 } else { 0 },
            )
        })
        .collect();
    let mut bars = held.clone();
    even_out_lone_kinks(&sequence, &mut bars, &[]);
    assert_eq!(bars, held);
}
