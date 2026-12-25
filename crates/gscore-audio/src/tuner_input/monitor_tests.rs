//! The monitor's callback side, fed from a capture ring without devices.

use super::*;

#[test]
fn monitor_buffer_overrides_device_defaults_only_when_requested() {
    use cpal::BufferSize;
    let pulse = Some("pulseaudio:example");
    assert_eq!(
        output_buffer(None, 48_000, None).unwrap(),
        BufferSize::Default
    );
    assert_eq!(
        output_buffer(pulse, 48_000, None).unwrap(),
        BufferSize::Fixed(480)
    );
    for output in [None, pulse, Some("alsa:device")] {
        assert_eq!(
            output_buffer(output, 48_000, Some(128)).unwrap(),
            BufferSize::Fixed(128)
        );
        assert!(output_buffer(output, 48_000, Some(u32::MAX)).is_err());
    }
}
struct Rig {
    writer: crate::capture::Capture,
    engine: Engine,
    apply: SyncSender<Apply>,
    retired: Receiver<Box<Chain>>,
    controls: Arc<Controls>,
}

fn rig(settings: MonitorSettings) -> Rig {
    let (writer, reader) = crate::capture::prepare(1, 1).unwrap();
    let controls = Arc::new(Controls::new(settings));
    let (apply, applies) = mpsc::sync_channel(APPLIES);
    let (retire, retired) = mpsc::sync_channel(RETIRED);
    let engine = Engine::new(
        reader.live(),
        48_000,
        Arc::new(AtomicU8::new(0)),
        Arc::new(AtomicBool::new(false)),
        Arc::clone(&controls),
        applies,
        retire,
    );
    Rig {
        writer,
        engine,
        apply,
        retired,
        controls,
    }
}

/// An empty chain at `db`: only its output level acts.
fn gain_chain(db: f32) -> Option<Box<Chain>> {
    let knobs = ChainKnobs {
        output_db: db,
        ..ChainKnobs::default()
    };
    prepare_chain(&ChainSpec::default(), &knobs, 48_000)
}

fn block(rig: &mut Rig) -> Vec<(f32, f32)> {
    (0..BLOCK).map(|_| rig.engine.frame()).collect()
}

#[test]
fn live_cabinet_and_room_pass_the_first_frame_on_both_paths() {
    use gscore_guitar::{BlockKind, ImpulseResponse};
    let response = Arc::new(ImpulseResponse::from_samples(&[1.0], 48_000).unwrap());
    let spec = ChainSpec {
        blocks: [
            Some(BlockKind::Impulse(Arc::clone(&response))),
            Some(BlockKind::room(response, 1.0)),
            None,
            None,
            None,
        ],
    };
    for mix in [0.0, 0.5, 1.0] {
        let mut rig = rig(MonitorSettings::default());
        let mut knobs = ChainKnobs::default();
        knobs.settings[0].impulse.mix = mix;
        knobs.settings[1].room.mix = mix;
        let live = prepare_chain(&spec, &knobs, 48_000);
        rig.apply.send(Apply::Chain(0, live)).unwrap();
        let mut input = [0.0; BLOCK];
        input[0] = 0.1;
        rig.writer.push(&input).unwrap();
        let (left, right) = rig.engine.frame();
        assert!(left > 0.0 && right > 0.0, "mix {mix}");
        if mix == 0.0 {
            assert_eq!((left, right), (0.1, 0.1));
        }
    }
}

#[test]
fn live_reverb_keeps_the_attack_and_rings_out_after_the_send_closes() {
    let mut rig = rig(MonitorSettings::default());
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    let mut send = MonitorSend {
        bus: crate::Bus::Reverb,
        amount: 127,
        level: 127,
        muted: false,
        block: Default::default(),
    };
    send.block.reverb.mix = 1.0;
    send.block.reverb.pre_delay = 20.0;
    let spec = ChainSpec {
        blocks: [
            Some(gscore_guitar::BlockKind::Reverb),
            None,
            None,
            None,
            None,
        ],
    };
    rig.apply
        .send(Apply::Bus(BusUpdate::prepare(send, Some(spec), 48_000)))
        .unwrap();
    rig.writer.push(&[0.1; BLOCK]).unwrap();
    assert_eq!(block(&mut rig)[0], (0.1, 0.1));
    send.amount = 0;
    rig.apply
        .send(Apply::Bus(BusUpdate::prepare(send, None, 48_000)))
        .unwrap();
    let mut peak = 0.0_f32;
    for _ in 0..180 {
        rig.writer.push(&[0.0; BLOCK]).unwrap();
        for (l, r) in block(&mut rig) {
            peak = peak.max(l.abs()).max(r.abs());
        }
    }
    assert!(peak > 1e-5);
    send.muted = true;
    rig.apply
        .send(Apply::Bus(BusUpdate::prepare(send, None, 48_000)))
        .unwrap();
    rig.writer.push(&[0.1; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&s| s == (0.1, 0.1)));
}

#[test]
fn live_boost_is_bounded_and_still_goes_through_the_limiter() {
    let mut rig = rig(MonitorSettings::default());
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    rig.controls.set_level(2.0);
    rig.writer.push(&[0.1; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&s| s == (0.2, 0.2)));
    rig.controls.set_level(99.0);
    rig.writer.push(&[0.1; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&s| s == (0.4, 0.4)));
    rig.writer.push(&[0.5; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&(l, r)| l <= 1.0 && r <= 1.0));
}

#[test]
fn silent_until_a_chain_arrives_then_an_empty_chain_passes_the_input_dry() {
    let mut rig = rig(MonitorSettings {
        level: 0.5,
        ..MonitorSettings::default()
    });
    rig.writer.push(&[0.2; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&s| s == (0.0, 0.0)));
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    rig.writer.push(&[0.2; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&(l, r)| l == 0.1 && r == 0.1));
}

#[test]
fn the_chain_shapes_the_sound_and_a_new_one_replaces_it_off_the_audio_thread() {
    let mut rig = rig(MonitorSettings::default());
    rig.apply
        .send(Apply::Chain(0, gain_chain(-6.0206)))
        .unwrap();
    rig.writer.push(&[0.2; BLOCK * 8]).unwrap();
    for _ in 0..7 {
        block(&mut rig);
    }
    let (left, _) = *block(&mut rig).last().unwrap();
    assert!((left - 0.1).abs() < 0.002, "{left}");
    rig.apply.send(Apply::Chain(0, gain_chain(6.0206))).unwrap();
    rig.writer.push(&[0.2; BLOCK * 8]).unwrap();
    for _ in 0..7 {
        block(&mut rig);
    }
    let (left, _) = *block(&mut rig).last().unwrap();
    assert!((left - 0.4).abs() < 0.004, "{left}");
    assert!(
        rig.retired.try_recv().is_ok(),
        "the replaced chain goes back"
    );
}

#[test]
fn removing_a_plugin_clears_its_delay_even_if_an_amp_remains() {
    use gscore_guitar::{BlockKind, External, ExternalBlock, ExternalSource};

    struct Plugin;
    impl ExternalBlock for Plugin {
        fn process(&mut self, _: &mut [f32], _: &mut [f32]) {}
        fn reset(&mut self) {}
        fn latency(&self) -> u32 {
            96
        }
    }
    impl ExternalSource for Plugin {
        fn key(&self) -> &str {
            "test-latency"
        }
        fn instance(&self, _: u32) -> Option<Box<dyn ExternalBlock>> {
            Some(Box::new(Plugin))
        }
    }

    let mut rig = rig(MonitorSettings::default());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Amp);
    spec.blocks[1] = Some(BlockKind::External(External(Arc::new(Plugin))));
    for expected in [96, 0] {
        let chain = prepare_chain(&spec, &ChainKnobs::default(), 48_000);
        rig.apply.send(Apply::Chain(0, chain)).unwrap();
        rig.writer.push(&[0.0; BLOCK]).unwrap();
        block(&mut rig);
        assert_eq!(rig.engine.chain().unwrap().latency(), expected);
        spec.blocks[1] = None;
    }
}

#[test]
fn trim_raises_the_input_and_passthrough_off_silences_it_without_tripping_the_guard() {
    let mut rig = rig(MonitorSettings {
        trim_db: 6.0206,
        ..MonitorSettings::default()
    });
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    rig.writer.push(&[0.1; BLOCK]).unwrap();
    let (left, _) = block(&mut rig)[0];
    assert!((left - 0.2).abs() < 0.001, "{left}");
    rig.controls.passthrough.store(false, Relaxed);
    for _ in 0..200 {
        rig.writer.push(&[0.9; BLOCK]).unwrap();
        assert!(block(&mut rig).iter().all(|&s| s == (0.0, 0.0)));
    }
    assert_eq!(rig.engine.state.load(Relaxed), 0);
}

#[test]
fn loud_signal_trips_and_stays_muted() {
    let mut rig = rig(MonitorSettings::default());
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    rig.writer.push(&[0.9; 8192]).unwrap();
    for _ in 0..4800 {
        let (left, right) = rig.engine.frame();
        assert!(left.abs() <= crate::limiter::CEILING && right.abs() <= crate::limiter::CEILING);
    }
    assert_eq!(rig.engine.state.load(Relaxed), LOUD);
    assert_eq!(rig.engine.frame(), (0.0, 0.0));
}

#[test]
fn latency_that_built_up_between_the_clocks_is_shed() {
    let mut rig = rig(MonitorSettings::default());
    rig.apply.send(Apply::Chain(0, None)).unwrap();
    // The input ran 40 blocks ahead, then both keep pace.
    rig.writer.push(&[0.0; BLOCK * 40]).unwrap();
    for _ in 0..(48_000 / BLOCK + 2) {
        rig.writer.push(&[0.0; BLOCK]).unwrap();
        block(&mut rig);
    }
    assert!(
        rig.engine.source.pending() <= SLACK + 1,
        "{}",
        rig.engine.source.pending()
    );
}

#[test]
fn trim_and_level_refuse_what_is_not_a_number() {
    let controls = Controls::new(MonitorSettings {
        level: f32::NAN,
        buffer_frames: None,
        trim_db: f32::INFINITY,
        passthrough: true,
    });
    assert_eq!(f32::from_bits(controls.level.load(Relaxed)), 0.0);
    assert_eq!(f32::from_bits(controls.trim.load(Relaxed)), 1.0);
    controls.set_trim_db(100.0);
    assert!((f32::from_bits(controls.trim.load(Relaxed)) - 15.849).abs() < 0.01);
}

/// Sends the chain of the sound `sound` and lets the engine take it.
fn give(rig: &mut Rig, sound: usize, chain: Option<Box<Chain>>) {
    rig.apply.send(Apply::Chain(sound, chain)).unwrap();
    rig.writer.push(&[0.0; BLOCK]).unwrap();
    block(rig);
}

#[test]
fn the_input_moves_to_another_sound_without_a_gap_or_a_click() {
    let mut rig = rig(MonitorSettings::default());
    give(&mut rig, 0, None);
    // Chosen before its chain is there: the first sound plays on.
    rig.controls.sound.store(1, Relaxed);
    rig.writer.push(&[0.2; BLOCK]).unwrap();
    assert!(block(&mut rig).iter().all(|&s| s == (0.2, 0.2)));
    rig.apply.send(Apply::Chain(1, gain_chain(6.0206))).unwrap();
    rig.writer.push(&[0.2; BLOCK * 20]).unwrap();
    let mut last = 0.2;
    for _ in 0..20 {
        for (left, _) in block(&mut rig) {
            assert!((left - last).abs() < 0.02, "a step from {last} to {left}");
            assert!(left > 0.19, "a gap: {left}");
            last = left;
        }
    }
    assert!((last - 0.4).abs() < 0.004, "{last}");
    // And back, to the chain that is still there.
    rig.controls.sound.store(0, Relaxed);
    rig.writer.push(&[0.2; BLOCK * 2]).unwrap();
    block(&mut rig);
    let (left, _) = *block(&mut rig).last().unwrap();
    assert!((left - 0.2).abs() < 0.01, "{left}");
}

#[test]
fn a_synced_delay_follows_the_songs_tempo_and_rings_out_after_a_change_of_sound() {
    let mut rig = rig(MonitorSettings::default());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(gscore_guitar::BlockKind::Delay);
    let mut knobs = ChainKnobs::default();
    knobs.settings[0].delay.note = gscore_guitar::DelayNote::Eighth;
    knobs.settings[0].delay.level = 1.0;
    // An eighth at 200 a minute: 150 ms (at the default 120 it would be 250).
    rig.controls.set_tempo(200.0);
    give(&mut rig, 0, prepare_chain(&spec, &knobs, 48_000));
    give(&mut rig, 1, None);
    for _ in 0..400 {
        rig.writer.push(&[0.0; BLOCK]).unwrap();
        block(&mut rig);
    }
    // A short note, then another sound at once: the echo still comes, on time.
    rig.writer.push(&[0.2; BLOCK]).unwrap();
    block(&mut rig);
    rig.controls.sound.store(1, Relaxed);
    let mut heard = Vec::new();
    for _ in 0..180 {
        rig.writer.push(&[0.0; BLOCK]).unwrap();
        heard.extend(block(&mut rig).iter().map(|(left, _)| left.abs()));
    }
    let first = heard.iter().position(|&x| x > 0.02).unwrap() + BLOCK;
    assert!(first.abs_diff(7_200) < 100, "{first} frames");
}
