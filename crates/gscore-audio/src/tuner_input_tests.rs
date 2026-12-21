//! Synthetic capture and lifecycle checks, plus opt-in native diagnostics.

use super::*;

#[test]
fn a_quiet_pluck_remains_in_tune_as_it_decays_into_background_noise() {
    let (mut writer, reader) = capture::prepare(1, 1).unwrap();
    let mut analysis = Analysis::new(reader, 48_000, 440.0).unwrap();
    let mut seed = 12_u32;
    // 32 ms callbacks. The low E decays below the initial detection level
    // while still periodic enough to measure. Its second harmonic fades faster.
    for frame in 0..36 {
        let samples: Vec<_> = (0..1536)
            .map(|i| {
                let t = f64::from(frame * 1536 + i) / 48_000.0;
                let phase = std::f64::consts::TAU * 82.4069 * t;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = f64::from(seed) / f64::from(u32::MAX) - 0.5;
                (0.003 * (-2.2 * t).exp() * phase.sin()
                    + 0.001 * (-4.0 * t).exp() * (2.0 * phase).sin()
                    + 0.00004 * noise) as f32
            })
            .collect();
        writer.push(&samples).unwrap();
        let meter = analysis.update().unwrap();
        if frame >= 2 {
            let pitch = meter
                .reading
                .unwrap_or_else(|| panic!("lost note at {} ms", (frame + 1) * 32));
            assert_eq!(pitch.note, 40);
            assert!(pitch.cents.abs() < 5.0, "frame {frame}: {pitch:?}");
        }
    }
    // A different, equally quiet periodic signal must not inherit the low E's confidence.
    let quiet_a: Vec<_> = (0..4096)
        .map(|i| 0.0004 * (std::f32::consts::TAU * 110.0 * i as f32 / 48000.0).sin())
        .collect();
    writer.push(&quiet_a).unwrap();
    assert!(analysis.update().unwrap().reading.is_none());
}

#[test]
fn quiet_right_only_audio_has_a_meter_even_without_a_pitch() {
    let (mut writer, reader) = capture::prepare(2, 0).unwrap();
    let mut analysis = Analysis::new(reader, 48_000, 440.0).unwrap();
    writer.push(&[0.0, 0.0002].repeat(4096)).unwrap();
    let meter = analysis.update().unwrap();
    assert_eq!(meter.peak, 0.0001);
    assert!(meter.reading.is_none());
}

#[test]
fn a_missing_or_busy_device_is_lost_but_a_refusal_is_not() {
    for kind in [
        ErrorKind::DeviceNotAvailable,
        ErrorKind::DeviceBusy,
        ErrorKind::HostUnavailable,
    ] {
        assert!(explain(cpal::Error::new(kind)).lost, "{kind:?}");
    }
    for kind in [ErrorKind::PermissionDenied, ErrorKind::UnsupportedConfig] {
        assert!(!explain(cpal::Error::new(kind)).lost, "{kind:?}");
    }
}

#[test]
fn an_unplugged_device_is_reported_as_lost() {
    let listener = Listener::start(Request {
        device: "alsa:gscore-no-such-device".into(),
        channel: 0,
        rate: None,
        output_rate: None,
        frames: None,
        reference: 440.0,
    })
    .unwrap();
    let started = Instant::now();
    let stopped = loop {
        match listener.poll() {
            Err(stopped) => break stopped,
            Ok(_) if started.elapsed() < Duration::from_secs(20) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(_) => panic!("no answer for a missing device"),
        }
    };
    // Without ALSA at all the host is unavailable, which is lost as well.
    assert!(stopped.lost, "{stopped:?}");
}

#[test]
fn settings_out_of_range_are_not_retried() {
    let listener = Listener::start(Request {
        device: "alsa:default".into(),
        channel: 0,
        rate: None,
        output_rate: None,
        frames: None,
        reference: 500.0,
    })
    .unwrap();
    let started = Instant::now();
    let stopped = loop {
        if let Err(stopped) = listener.poll() {
            break stopped;
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(!stopped.lost);
}

/// Run only on an isolated Pulse server with two null sinks. Feed a quiet tone
/// to gs-sine and observe the gs-output sink through its own loopback.
#[test]
#[ignore = "requires an isolated server with gs-sine and gs-output null sinks"]
fn virtual_monitor_round_trip() {
    if std::env::var("GSCORE_VIRTUAL_AUDIO").as_deref() != Ok("1") {
        return;
    }
    let listen = |sink: &str| {
        Listener::start(Request {
            device: format!("pulseaudio:{sink}.monitor"),
            channel: 0,
            rate: None,
            output_rate: None,
            frames: None,
            reference: 440.0,
        })
        .unwrap()
    };
    let source = listen("gs-sine");
    let probe = listen("gs-output");
    let measure = || {
        let mut peak = 0.0_f32;
        let mut count = 0;
        for i in 0..80 {
            std::thread::sleep(Duration::from_millis(10));
            let _ = source.poll().unwrap();
            if let Some(meter) = probe.poll().unwrap()
                && i >= 40
            {
                peak = peak.max(meter.peak);
                count += 1;
            }
        }
        assert!(count > 0);
        peak
    };
    assert_eq!(measure(), 0.0);
    let monitor = source
        .monitor(
            Some("pulseaudio:gs-output".into()),
            MonitorSettings::default(),
        )
        .unwrap();
    let audible = measure();
    assert_eq!(monitor.error(), None);
    assert!(audible > 0.001 && audible <= 0.25, "peak {audible}");
    drop(monitor);
    assert_eq!(measure(), 0.0);
}

/// Opt-in local diagnostic. Only print aggregate levels, never samples or pitches.
#[test]
#[ignore = "opens the GSCORE_TEST_INPUT device for three seconds"]
fn live_input_level() {
    let Ok(device) = std::env::var("GSCORE_TEST_INPUT") else {
        return;
    };
    let listener = Listener::start(Request {
        device,
        channel: 0,
        rate: None,
        output_rate: None,
        frames: None,
        reference: 440.0,
    })
    .unwrap();
    let mut peak = 0.0_f32;
    let mut count = 0;
    let mut dropped = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if let Some(meter) = listener.poll().unwrap() {
            count += 1;
            peak = peak.max(meter.peak);
            dropped = meter.dropped;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(listener);
    eprintln!("{count} readings, peak {peak:.7}, {dropped} dropped blocks");
    assert!(count > 0);
}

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
        feed: Arc::new(Feed::default()),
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
    let message = explain(cpal::Error::new(ErrorKind::PermissionDenied)).message;
    assert!(message.contains("denied"));
    assert!(message.contains("Check"));
}
