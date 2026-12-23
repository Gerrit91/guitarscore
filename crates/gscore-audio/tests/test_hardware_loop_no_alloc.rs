//! A hardware loop's audio path never allocates: the block, both streams' ends, a lost
//! return and its way back, and dropping the block.
//!
//! One test only: the counter sees every thread, so nothing may run beside it.

#![allow(clippy::unwrap_used)]
#![allow(unused_crate_dependencies)]

use std::alloc::System;
use std::sync::Arc;

use gscore_audio::hardware_loop::{
    HardwareLoop, LoopChannels, LoopLevels, LoopMode, LoopRoute, LoopUser,
};
use gscore_guitar::ExternalSource;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

#[test]
fn a_hardware_loop_never_allocates_while_it_plays() {
    let route = LoopRoute {
        send: LoopChannels::Mono(3),
        back: Some(LoopChannels::Mono(1)),
    };
    let (hardware, mut output, mut input) = HardwareLoop::new(48_000, route, 128);
    let levels = Arc::new(LoopLevels::default());
    let source = hardware.source(LoopUser(1), LoopMode::Return, Arc::clone(&levels));
    let mut block = source.instance(48_000).unwrap();
    let region = Region::new(GLOBAL);
    let mut heard = 0.0_f32;
    for round in 0..2000 {
        let (mut left, mut right) = ([0.2_f32; 64], [0.2_f32; 64]);
        block.process(&mut left, &mut right);
        output.take(64);
        // Unplugged for a while in the middle.
        if !(500..1000).contains(&round) {
            let back: [f32; 64] = std::array::from_fn(|at| output.sample(at, 3));
            assert!(input.push(&back, 1, |x| x));
        }
        heard = heard.max(left[0]);
        levels.set(0.5, 2.0);
    }
    block.reset();
    drop(block);
    let stats = region.change();
    assert_eq!(
        (stats.allocations, stats.reallocations),
        (0, 0),
        "{stats:?}"
    );
    assert_eq!(hardware.alignments(), 2);
    assert!(heard > 0.1);
}
