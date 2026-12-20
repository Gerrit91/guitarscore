//! Synthetic capture and lifecycle checks without opening a microphone.

use super::*;

#[test]
fn stereo_integer_callbacks_track_the_selected_channel_then_go_silent() {
    let (mut writer, reader) = capture::prepare(2, 2).unwrap();
    let mut analysis = Analysis::new(reader, 48_000, 442.0).unwrap();
    assert!(analysis.update().is_none());
    for frame in 0..8 {
        let samples: Vec<_> = (0..512)
            .flat_map(|i| {
                let phase = std::f64::consts::TAU * 442.0 * f64::from(frame * 512 + i) / 48_000.0;
                [i16::MAX, (phase.sin() * 16384.0) as i16]
            })
            .collect();
        writer.push_converted(&samples, f32::from_sample).unwrap();
        let meter = analysis.update().unwrap();
        assert!((meter.peak - 0.5).abs() < 0.001);
        assert_eq!(meter.dropped, 0);
        if frame == 7 {
            let reading = meter.reading.unwrap();
            assert_eq!(reading.note, 69);
            assert!(reading.cents.abs() < 1.0);
        } else {
            assert!(meter.reading.is_none());
        }
    }
    writer.push(&[0.0; 8192]).unwrap();
    let meter = analysis.update().unwrap();
    assert_eq!(meter.peak, 0.0);
    assert!(meter.reading.is_none());
}

#[test]
fn dropping_the_listener_requests_worker_shutdown() {
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, updates) = mpsc::sync_channel(1);
    let listener = Listener {
        stop: Arc::clone(&stop),
        updates,
    };
    assert!(listener.poll().unwrap().is_none());
    drop(listener);
    assert!(stop.load(Relaxed));
    assert!(sender.try_send(Err("late".into())).is_err());
}

#[test]
fn invalid_device_never_opens_the_default_input() {
    let listener = Listener::start(Request {
        device: "invalid".into(),
        channel: 1,
        rate: None,
        output_rate: None,
        frames: None,
        reference: 440.0,
    })
    .unwrap();
    let result = listener
        .updates
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(result.is_err());
}

#[test]
fn denial_explains_where_to_grant_access() {
    let message = explain(cpal::Error::new(ErrorKind::PermissionDenied));
    assert!(message.contains("denied"));
    assert!(message.contains("Check"));
}
