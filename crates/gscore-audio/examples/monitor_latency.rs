//! Device-free monitor onset and callback cost at 48 kHz. Run with
//! `cargo run --release -p gscore-audio --example monitor_latency`.
//! The input is already captured. Driver, device and queue delays are excluded.

#![allow(unused_crate_dependencies)]

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use gscore_audio::ChainKnobs;
use gscore_audio::tuner_input::{MonitorSettings, TestRig};
use gscore_guitar::{BlockKind, ChainSpec, ImpulseResponse, built_in_cabinet};

const BLOCK: usize = 64;
const THRESHOLD: f32 = 1e-7;

fn main() -> Result<(), String> {
    let tail: Vec<_> = (0..96_000)
        .map(|i| (i as f32 * 0.37).cos() * (-(i as f32) / 12_000.0).exp())
        .collect();
    let room = Arc::new(ImpulseResponse::from_samples(&tail, 48_000).map_err(|e| e.to_string())?);
    for (name, last) in [
        ("amp + cabinet", None),
        (
            "amp + cabinet + two-second room",
            Some(BlockKind::room(room, 1.0)),
        ),
    ] {
        let spec = ChainSpec {
            blocks: [
                Some(BlockKind::Amp),
                Some(BlockKind::Impulse(built_in_cabinet())),
                last,
                None,
                None,
            ],
        };
        let mut rig = TestRig::new(MonitorSettings::default()).ok_or("monitor setup failed")?;
        let knobs = ChainKnobs::default();
        rig.set_chain(&spec, &knobs);
        let mut pulse = [0.0; BLOCK * 4];
        pulse[0] = 0.1;
        // The same impulse through the ordinary playback chain, before device I/O.
        let mut reference =
            gscore_audio::prepare_chain(&spec, &knobs, 48_000).ok_or("missing playback chain")?;
        let mut left = [0.0; BLOCK * 4];
        let mut right = left;
        reference.process(&pulse, &mut left, &mut right);
        let playback = left
            .iter()
            .zip(right)
            .position(|(l, r)| l.abs() + r.abs() > THRESHOLD)
            .ok_or("no signal from the playback chain")?;
        rig.push(&pulse);
        let mut onset = None;
        for frame in 0..pulse.len() {
            if rig.render(1) > THRESHOLD && onset.is_none() {
                onset = Some(frame);
            }
        }
        let onset = onset.ok_or("no signal from the monitor")?;
        let input: Vec<_> = (0..BLOCK).map(|i| 0.1 * (i as f32 * 0.1).sin()).collect();
        let mut costs = Vec::with_capacity(7500);
        for _ in 0..7500 {
            rig.push(&input);
            let start = Instant::now();
            black_box(rig.render(BLOCK));
            costs.push(start.elapsed());
        }
        costs.sort_unstable();
        let p99 = costs.get(7424).ok_or("missing callback timing")?;
        println!(
            "{name}: first frame above threshold, playback {playback}, monitor {onset}. Monitor p99 {p99:?} per 64 frames (1.33 ms available)"
        );
        rig.free_retired();
    }
    Ok(())
}
