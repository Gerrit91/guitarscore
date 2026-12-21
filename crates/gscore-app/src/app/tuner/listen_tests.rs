//! Meter display and fixed-string target checks with simulated readings.

use super::*;
use gscore_audio::pitch_detector::Reading;

fn meter(note: u8, cents: f32) -> Meter {
    let frequency = super::super::frequency(note) * 2.0_f32.powf(cents / 1200.0);
    Meter {
        rate: 48_000,
        peak: 0.1,
        reading: Some(Reading {
            frequency,
            note,
            cents,
        }),
        dropped: 0,
    }
}

#[test]
fn readout_rejects_an_octave_spike_and_holds_through_short_gaps() {
    let mut display = readout::Readout::default();
    let e = meter(40, -4.0);
    display.update(0.0, Some(e));
    display.update(0.04, Some(e));
    display.update(0.08, Some(meter(52, 0.0)));
    display.update(0.16, Some(e));
    assert_eq!(display.meter.unwrap().reading, e.reading);
    let silent = Meter {
        peak: 0.0,
        reading: None,
        ..e
    };
    display.update(0.62, Some(silent));
    assert_eq!(display.meter.unwrap().reading, e.reading);
    display.update(0.85, Some(silent));
    assert_eq!(display.meter.unwrap().reading, None);
    assert_eq!(display.meter.unwrap().peak, 0.0);
}

#[test]
fn readout_limits_updates_but_follows_a_new_string() {
    let mut display = readout::Readout::default();
    let e = meter(40, -4.0);
    let a = meter(45, 1.0);
    for now in [0.0, 0.04, 0.08, 0.16] {
        display.update(now, Some(e));
    }
    for now in [0.20, 0.24, 0.28] {
        display.update(now, Some(a));
        assert_eq!(display.meter.unwrap().reading, e.reading);
    }
    display.update(0.32, Some(a));
    assert_eq!(display.meter.unwrap().reading, a.reading);
    for now in [0.36, 0.40, 0.48] {
        display.update(now, Some(meter(45, 1.5)));
    }
    assert_eq!(display.meter.unwrap().reading, a.reading);
    display.update(1.20, None);
    assert_eq!(display.meter.unwrap().reading, None);
}

#[test]
fn a_fixed_string_keeps_the_offset_when_the_nearest_note_changes() {
    let reading = Reading {
        note: 41,
        frequency: 86.0,
        cents: -25.0,
    };
    assert_eq!(offset(reading, None), -25.0);
    assert_eq!(offset(reading, Some((40, 0.0))), 75.0);
    assert_eq!(offset(reading, Some((40, 2.5))), 72.5);
    assert_eq!(offset(reading, Some((41, -25.0))), 0.0);
}

fn snapshot(name: &str, reading: Option<Reading>) {
    let _gpu = crate::test_support::lock_gpu();
    let meter = Meter {
        rate: 48_000,
        peak: if reading.is_some() { 0.25 } else { 0.0 },
        reading,
        dropped: 0,
    };
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(396.0, 174.0))
        .wgpu()
        .build_ui(|ui| display(ui, Some(meter), Some((40, 0.0)), true, false));
    harness.run();
    harness.snapshot(name);
}

#[test]
fn tuner_meter_no_signal() {
    snapshot("tuner_no_signal", None);
}

#[test]
fn tuner_meter_listening() {
    snapshot(
        "tuner_listening",
        Some(Reading {
            frequency: 81.68,
            note: 40,
            cents: -15.3,
        }),
    );
}

#[test]
fn a_lost_input_is_opened_again_every_two_seconds_but_an_error_waits_for_retry() {
    let mut listening = Listening::default();
    assert!(listening.due(0.0), "entering Listen opens the input");
    listening.lost = Some((10.0, "Input unavailable.".into()));
    assert!(!listening.due(11.0));
    assert!(listening.due(12.0));
    listening.lost = None;
    listening.error = Some("Microphone access denied.".into());
    assert!(!listening.due(100.0), "a refusal is not retried by itself");
}

#[test]
fn a_capo_raises_the_string_target_and_a_reading_at_the_capo_is_in_tune() {
    // Low E with a capo on fret 3 sounds G2.
    assert_eq!(capoed(40, 3), 43);
    assert_eq!(capoed(40, 0), 40);
    assert_eq!(capoed(126, 5), 127);
    let g = meter(43, 1.5).reading.unwrap();
    assert!((offset(g, Some((capoed(40, 3), 0.0))) - 1.5).abs() < 0.001);
    assert!((offset(g, Some((40, 0.0))) - 301.5).abs() < 0.001);
}

#[test]
fn tuner_meter_waiting_for_a_lost_input() {
    let _gpu = crate::test_support::lock_gpu();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(396.0, 174.0))
        .wgpu()
        .build_ui(|ui| display(ui, None, Some((40, 0.0)), false, true));
    harness.run();
    harness.snapshot("tuner_waiting");
}
