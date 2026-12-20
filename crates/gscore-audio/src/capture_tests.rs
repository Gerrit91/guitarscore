//! A fake stereo interface sends arbitrary callback sizes without an audio device.

use super::*;

fn stereo(frames: usize) -> Vec<f32> {
    [0.25, -0.75].repeat(frames)
}

#[test]
fn selected_channel_and_mix_survive_callback_boundaries() {
    for (channel, expected) in [(0, -0.25_f32), (1, 0.25), (2, -0.75)] {
        let (mut capture, mut reader) = prepare(2, channel).unwrap();
        assert_eq!(capture.push(&stereo(5)), Some(expected.abs()));
        assert_eq!(reader.read(), [0.0; BLOCK]);
        assert_eq!(reader.underruns(), 1);
        assert_eq!(capture.push(&stereo(2 * BLOCK - 5)), Some(expected.abs()));
        assert_eq!(reader.read(), [expected; BLOCK]);
        assert_eq!(reader.read(), [expected; BLOCK]);
        assert_eq!(reader.dropped(), 0);
    }
}

#[test]
fn invalid_configuration_or_callback_never_redirects_or_inserts_audio() {
    for (width, channel) in [(0, 0), (1, 2), (u16::MAX, 1)] {
        assert!(prepare(width, channel).is_err());
    }
    let (mut capture, mut reader) = prepare(2, 1).unwrap();
    assert_eq!(capture.push(&[]), Some(0.0));
    assert_eq!(capture.push(&[1.0; 3]), None);
    assert_eq!(capture.push(&stereo(MAX_FRAMES as usize + 1)), None);
    assert_eq!(reader.read(), [0.0; BLOCK]);
}

#[test]
fn sanitize_before_mixing_and_measuring() {
    let (mut capture, mut reader) = prepare(2, 0).unwrap();
    let input = [f32::NAN, f32::MAX, f32::NEG_INFINITY, f32::INFINITY].repeat(BLOCK / 2);
    assert_eq!(capture.push(&input), Some(0.5));
    assert_eq!(reader.read().as_slice(), [0.5, 0.0].repeat(BLOCK / 2));
}

#[test]
fn slow_reader_loses_only_the_oldest_blocks_even_across_counter_wrap() {
    let (mut capture, mut reader) = prepare(1, 1).unwrap();
    reader.next = usize::MAX - 1;
    capture.ring.finished.store(reader.next, SeqCst);
    capture.push(&[-1.0; BLOCK]);
    capture.push(&[0.5; BLOCK * BLOCKS]);
    for _ in 0..BLOCKS {
        assert_eq!(reader.read(), [0.5; BLOCK]);
    }
    assert_eq!(reader.dropped(), 1);
    assert_eq!(reader.underruns(), 0);
}

#[test]
fn an_overwrite_in_progress_silences_only_the_affected_block() {
    let (mut capture, mut reader) = prepare(1, 1).unwrap();
    capture.push(&[0.5; BLOCK * BLOCKS]);
    // Pause just after the producer announces reuse of slot zero.
    capture.ring.started.store(BLOCKS + 1, SeqCst);
    assert_eq!(reader.read(), [0.0; BLOCK]);
    assert_eq!(reader.dropped(), 1);
    assert_eq!(reader.read(), [0.5; BLOCK]);
}

#[test]
fn overlapping_reads_never_mix_two_blocks() {
    let (mut capture, mut reader) = prepare(1, 1).unwrap();
    let writer = std::thread::spawn(move || {
        for i in 0..4096 {
            // Reverse polarity on every lap so a torn copy changes sign.
            let positive = (i / BLOCKS).is_multiple_of(2);
            capture.push(&[if positive { 1.0 } else { -1.0 }; BLOCK]);
        }
    });
    for _ in 0..4096 {
        let block = reader.read();
        assert!(block.iter().all(|sample| *sample == block[0]));
    }
    writer.join().unwrap();
}
