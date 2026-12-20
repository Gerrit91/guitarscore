//! Meter display and fixed-string target checks with simulated readings.

use super::*;
use gscore_audio::pitch_detector::Reading;

#[test]
fn a_fixed_string_keeps_the_offset_when_the_nearest_note_changes() {
    let reading = Reading {
        note: 41,
        frequency: 86.0,
        cents: -25.0,
    };
    assert_eq!(offset(reading, None), -25.0);
    assert_eq!(offset(reading, Some(40)), 75.0);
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
        .build_ui(|ui| display(ui, Some(meter), Some(40), true));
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
