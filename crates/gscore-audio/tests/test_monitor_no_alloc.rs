//! The input monitor's callback never allocates: reading the input, running the chain,
//! taking a new chain or new knob values, moving to another sound, and handing the old chain back.
//!
//! One test only: the counter sees every thread, so nothing may run beside it.

#![allow(clippy::unwrap_used)]

use std::alloc::System;

use gscore_audio::tuner_input::{MonitorSend, MonitorSettings, TestRig};
use gscore_audio::{Bus, ChainKnobs};
use gscore_guitar::{BlockKind, ChainSpec};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

#[test]
fn monitoring_through_a_chain_never_allocates() {
    let mut rig = TestRig::new(MonitorSettings::default()).unwrap();
    let spec = ChainSpec {
        blocks: [
            Some(BlockKind::Drive),
            Some(BlockKind::Amp),
            Some(BlockKind::Impulse(gscore_guitar::built_in_cabinet())),
            Some(BlockKind::Delay),
            Some(BlockKind::Reverb),
        ],
    };
    let input: Vec<f32> = (0..64 * 64)
        .map(|i| 0.3 * (i as f32 * 0.05).sin())
        .collect();
    rig.set_chain(&spec, &ChainKnobs::default());
    rig.push(&input);
    rig.render(64 * 8);
    // The next chain is prepared before the region, as the worker does.
    rig.set_chain(&spec, &ChainKnobs::default());
    rig.set_sound_chain(1, &spec, &ChainKnobs::default());
    rig.set_sound(1);
    rig.set_knobs(ChainKnobs {
        output_db: -3.0,
        ..ChainKnobs::default()
    });
    rig.set_bus(
        MonitorSend {
            bus: Bus::Reverb,
            amount: 80,
            level: 100,
            muted: false,
            block: Default::default(),
        },
        ChainSpec {
            blocks: [Some(BlockKind::Reverb), None, None, None, None],
        },
    );
    let region = Region::new(GLOBAL);
    let heard = rig.render(64 * 48);
    let stats = region.change();
    assert_eq!(
        (stats.allocations, stats.reallocations, stats.deallocations),
        (0, 0, 0),
        "{stats:?}"
    );
    assert!(heard > 0.0);
    rig.free_retired();
}
