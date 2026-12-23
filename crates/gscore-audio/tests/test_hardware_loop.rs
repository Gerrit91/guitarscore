//! Hardware loops (M32) on a simulated interface: four outputs, two inputs, and a cable (or
//! a pedal) between them with a known delay and gain. The engine's real output code fills
//! the outputs, in callbacks whose sizes differ from the inputs'.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::VecDeque;
use std::sync::Arc;

use gscore_audio::hardware_loop::{
    HardwareLoop, LoopChannels, LoopInput, LoopLevels, LoopMode, LoopRoute, LoopUser,
};
use gscore_audio::testing::sine_soundfont;
use gscore_audio::{ChainKnobs, SoundBank, SynthEngine, prepare_chain};
use gscore_guitar::{BlockKind, Chain, ChainSpec, External, ExternalSource};
use gscore_model::TrackIndex;
use gscore_model::testing::{self, TestNote};
use gscore_play::Sequence;

const RATE: u32 = 48_000;
const OUTPUTS: usize = 4;
const INPUTS: usize = 2;
const MARGIN: u32 = 1024;
/// The cable's delay in frames, and what the effect on it does to the level.
const CABLE: usize = 200;
const GAIN: f32 = 0.5;
/// What plays on an input nobody chose.
const STRAY: f32 = 0.9;
/// Output callbacks, in frames: none a multiple of the engine's 64.
const CALLBACKS: [usize; 4] = [480, 37, 511, 100];
const USER: LoopUser = LoopUser(1);

const MONO: LoopRoute = LoopRoute {
    send: LoopChannels::Mono(3),
    back: Some(LoopChannels::Mono(2)),
};
const STEREO: LoopRoute = LoopRoute {
    send: LoopChannels::Stereo(3, 4),
    back: Some(LoopChannels::Stereo(1, 2)),
};

/// Two tracks, the first panned left, the second right (its chain has the loop), on a
/// simulated interface.
struct Rig {
    engine: SynthEngine,
    hardware: HardwareLoop,
    input: LoopInput,
    levels: Arc<LoopLevels>,
    route: LoopRoute,
    cable: VecDeque<[f32; INPUTS]>,
    /// Input frames not delivered yet: the inputs' callbacks are 128 frames.
    waiting: Vec<f32>,
    plugged: bool,
    callback: usize,
    /// Everything played, by output.
    out: [Vec<f32>; OUTPUTS],
}

impl Rig {
    fn new(route: LoopRoute) -> Self {
        Self::with_first_track(route, 100)
    }

    fn with_first_track(route: LoopRoute, volume: u8) -> Self {
        route.check(OUTPUTS as u16, INPUTS as u16).unwrap();
        let mut song =
            testing::song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
        let _ = song.set_track_pan(TrackIndex::new(0), 0).unwrap();
        let _ = song.set_track_volume(TrackIndex::new(0), volume).unwrap();
        let _ = song.set_track_pan(TrackIndex::new(1), 127).unwrap();
        let bank = SoundBank::read(&mut sine_soundfont("Test Sine").as_slice()).unwrap();
        let mut engine = SynthEngine::new(&bank, RATE).unwrap();
        engine.load(Arc::new(Sequence::new(&song, None).unwrap()));
        let (hardware, output, input) = HardwareLoop::new(RATE, route, MARGIN);
        assert!(engine.set_loop_outputs(vec![output]).is_empty());
        Rig {
            engine,
            hardware,
            input,
            levels: Arc::default(),
            route,
            cable: VecDeque::from(vec![[0.0; INPUTS]; CABLE]),
            waiting: Vec::new(),
            plugged: true,
            callback: 0,
            out: Default::default(),
        }
    }

    fn chain(&self, mode: LoopMode, knobs: &ChainKnobs, after: Option<BlockKind>) -> Box<Chain> {
        let source = self.hardware.source(USER, mode, Arc::clone(&self.levels));
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(BlockKind::External(External(Arc::new(source))));
        spec.blocks[1] = after;
        prepare_chain(&spec, knobs, RATE).unwrap()
    }

    /// Gives the second track the loop in `mode`, mixed by `mix`.
    fn install(&mut self, mode: LoopMode, mix: f32) {
        let mut knobs = ChainKnobs::default();
        knobs.settings[0].impulse.mix = mix;
        let chain = self.chain(mode, &knobs, None);
        drop(self.engine.set_chain(1, Some(chain), knobs));
    }

    /// One output callback, and what it makes arrive at the inputs.
    fn callback(&mut self) {
        let frames = CALLBACKS[self.callback % CALLBACKS.len()];
        self.callback += 1;
        let mut data = vec![0.0_f32; frames * OUTPUTS];
        self.engine.render_interleaved(&mut data, OUTPUTS, |x| x);
        for frame in data.chunks(OUTPUTS) {
            for (all, sample) in self.out.iter_mut().zip(frame) {
                all.push(*sample);
            }
            let back = match self.route.send {
                LoopChannels::Mono(_) => [STRAY, frame[2] * GAIN],
                LoopChannels::Stereo(..) => [frame[2] * GAIN, frame[3] * GAIN],
            };
            self.cable.push_back(back);
            self.waiting.extend(self.cable.pop_front().unwrap());
        }
        while self.waiting.len() >= 128 * INPUTS {
            let rest = self.waiting.split_off(128 * INPUTS);
            let block = std::mem::replace(&mut self.waiting, rest);
            if self.plugged {
                assert!(self.input.push(&block, INPUTS, |x| x));
            }
        }
    }

    fn run(&mut self, callbacks: usize) {
        for _ in 0..callbacks {
            self.callback();
        }
    }

    /// The loop up and its delay measured, as the app will: the frames from the send's first
    /// sound to the return's. Playback starts from the beginning after it.
    fn calibrate(&mut self) -> usize {
        self.install(LoopMode::Return, 1.0);
        self.rehearse();
        assert!(!self.hardware.is_down());
        let delay = onset(&self.out[1]) - onset(&self.out[2]);
        self.hardware.set_latency(delay as u32);
        self.rest();
        delay
    }

    /// Plays twice: the loop comes up on a sounding chain, then the first note is a clean
    /// start.
    fn rehearse(&mut self) {
        self.engine.play();
        self.run(12);
        self.rest();
        self.engine.play();
        self.run(40);
    }

    /// Stops until everything has rung out.
    fn rest(&mut self) {
        self.engine.stop();
        self.run(120);
        self.clear();
    }

    fn clear(&mut self) {
        self.out = Default::default();
    }
}

fn onset(samples: &[f32]) -> usize {
    samples.iter().position(|s| s.abs() > 1e-4).unwrap()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

/// The right output of the same song and callbacks without a loop. Notes start on the
/// engine's blocks, so a run after [`Rig::calibrate`] compares with one that `rehearsed`.
fn dry(rehearsed: bool) -> Vec<f32> {
    let mut rig = Rig::new(MONO);
    if rehearsed {
        rig.rehearse();
        rig.rest();
    }
    rig.engine.play();
    rig.run(40);
    std::mem::take(&mut rig.out[1])
}

/// The largest difference between `heard` and `gain` × `reference`, `late` frames later.
fn difference(heard: &[f32], reference: &[f32], late: usize, gain: f32) -> f32 {
    heard[late..]
        .iter()
        .zip(reference)
        .fold(0.0, |most, (h, r)| most.max((h - gain * r).abs()))
}

#[test]
fn only_routes_the_interface_has_are_accepted() {
    let route = |send, back| LoopRoute { send, back };
    use LoopChannels::{Mono, Stereo};
    assert!(MONO.check(4, 2).is_ok());
    assert!(STEREO.check(4, 2).is_ok());
    // The main pair, also as one half; an interface that shows two outputs has no send.
    assert!(route(Mono(1), None).check(4, 2).is_err());
    assert!(route(Stereo(2, 3), None).check(4, 2).is_err());
    assert!(MONO.check(2, 2).is_err());
    assert!(MONO.check(4, 1).is_err());
    assert!(route(Mono(3), Some(Mono(0))).check(4, 2).is_err());
    assert!(route(Stereo(3, 3), None).check(4, 2).is_err());
}

#[test]
fn send_only_plays_the_track_on_the_send_and_leaves_the_mix_alone() {
    let mut rig = Rig::new(LoopRoute { back: None, ..MONO });
    rig.levels.set(0.5, 1.0);
    rig.install(LoopMode::SendOnly, 1.0);
    rig.engine.play();
    rig.run(40);
    let dry = dry(false);
    assert_eq!(rig.out[1], dry, "the mix is the one without a loop");
    assert_eq!(rig.engine.meters().compensation(), 0);
    assert!(peak(&rig.out[2]) > 0.01);
    assert_eq!(
        peak(&rig.out[3]),
        0.0,
        "an output nobody chose stays silent"
    );
}

#[test]
fn an_insert_hears_the_return_in_step_with_the_other_tracks() {
    let mut rig = Rig::new(MONO);
    let delay = rig.calibrate();
    assert!(delay > CABLE, "cable and buffers: {delay}");
    rig.engine.play();
    rig.run(40);
    let dry = dry(true);
    let start = onset(&rig.out[1]) - onset(&dry);
    assert!(
        start.abs_diff(delay) <= 1,
        "{start} frames late, not {delay}"
    );
    let off = difference(&rig.out[1], &dry, delay, GAIN);
    assert!(off < 1e-3, "the track is the return, off by {off}");
    // The first track waits, so notes written together are heard together.
    assert!(onset(&rig.out[0]).abs_diff(onset(&rig.out[1])) <= 2);
    assert_eq!(rig.hardware.missed(), 0);
    assert_eq!(rig.hardware.alignments(), 1, "one measurement lasts");
}

#[test]
fn the_main_mix_never_reaches_the_send() {
    // The first track silent and loud, the master turned down: the send is the same.
    let play = |first: u8, master_db: f32| {
        let mut rig = Rig::with_first_track(MONO, first);
        rig.install(LoopMode::SendOnly, 1.0);
        let knobs = ChainKnobs {
            output_db: master_db,
            ..ChainKnobs::default()
        };
        let master = prepare_chain(&ChainSpec::default(), &knobs, RATE);
        drop(rig.engine.set_master_chain(master, knobs));
        rig.engine.play();
        rig.run(40);
        rig.out
    };
    let quiet = play(0, 0.0);
    let loud = play(127, 0.0);
    let turned_down = play(127, -20.0);
    assert!(peak(&loud[0]) > 2.0 * peak(&quiet[0]) + 0.01);
    assert!(peak(&loud[1]) > 5.0 * peak(&turned_down[1]));
    assert!(peak(&loud[2]) > 0.01);
    assert_eq!(quiet[2], loud[2]);
    assert_eq!(turned_down[2], loud[2]);
}

#[test]
fn parallel_blends_the_return_with_the_dry_sound_in_step() {
    for (mix, gain) in [(0.0, 1.0), (0.5, 0.5 + 0.5 * GAIN), (1.0, GAIN)] {
        let mut rig = Rig::new(MONO);
        let delay = rig.calibrate();
        rig.install(LoopMode::Return, mix);
        rig.engine.play();
        rig.run(40);
        // Out of step, dry and return would comb instead of adding up to one gain.
        let off = difference(&rig.out[1], &dry(true), delay, gain);
        assert!(off < 1e-3, "mix {mix}: off by {off}");
        assert!(peak(&rig.out[2]) > 0.01, "the send does not follow the mix");
    }
}

#[test]
fn stereo_keeps_left_and_right_apart() {
    let (hardware, mut output, mut input) = HardwareLoop::new(RATE, STEREO, 64);
    let mut block = hardware
        .source(USER, LoopMode::Return, Arc::default())
        .instance(RATE)
        .unwrap();
    assert!(input.push(&[0.0_f32; 128], 2, |x| x));
    let (mut left, mut right) = ([0.25_f32; 64], [-0.5_f32; 64]);
    block.process(&mut left, &mut right);
    output.take(64);
    let sent: Vec<f32> = (1..=4).map(|channel| output.sample(10, channel)).collect();
    assert_eq!(sent, [0.0, 0.0, 0.25, -0.5]);
    let back: Vec<f32> = (0..64)
        .flat_map(|at| [output.sample(at, 3), output.sample(at, 4)])
        .collect();
    assert!(input.push(&back, 2, |x| x));
    let (mut left, mut right) = ([0.0_f32; 64], [0.0_f32; 64]);
    block.process(&mut left, &mut right);
    assert_eq!((left, right), ([0.25; 64], [-0.5; 64]));
}

#[test]
fn a_block_after_the_loop_hears_the_return() {
    let mut rig = Rig::new(MONO);
    rig.calibrate();
    let knobs = ChainKnobs::default();
    let chain = rig.chain(LoopMode::Return, &knobs, Some(BlockKind::Drive));
    drop(rig.engine.set_chain(1, Some(chain), knobs));
    rig.engine.play();
    rig.run(40);
    let driven = std::mem::take(&mut rig.out[1]);
    // Without a return level the drive has nothing to work on.
    rig.engine.stop();
    rig.run(120);
    rig.levels.set(1.0, 0.0);
    rig.clear();
    rig.engine.play();
    rig.run(40);
    assert!(peak(&driven) > 0.01);
    assert!(peak(&rig.out[1]) < 1e-3, "{}", peak(&rig.out[1]));
}

#[test]
fn bypass_stops_the_send_and_passes_the_sound() {
    let mut rig = Rig::new(MONO);
    rig.calibrate();
    let mut knobs = ChainKnobs::default();
    knobs.settings[0].bypass = true;
    let chain = rig.chain(LoopMode::Return, &knobs, None);
    drop(rig.engine.set_chain(1, Some(chain), knobs));
    rig.engine.play();
    rig.run(40);
    assert_eq!(peak(&rig.out[2]), 0.0);
    assert!(difference(&rig.out[1], &dry(true), 0, 1.0) < 1e-3);
    assert_eq!(rig.engine.meters().compensation(), 0);
}

#[test]
fn a_lost_return_stops_the_send_and_passes_the_sound_until_it_is_back() {
    let mut rig = Rig::new(MONO);
    rig.calibrate();
    rig.engine.play();
    rig.run(10);
    rig.plugged = false;
    rig.run(60);
    assert!(rig.hardware.is_down());
    assert!(rig.hardware.missed() > 0);
    rig.clear();
    rig.run(8);
    assert_eq!(peak(&rig.out[2]), 0.0, "nothing is sent into nowhere");
    assert!(peak(&rig.out[1]) > 0.01, "the track plays on");
    assert_eq!(rig.engine.meters().compensation(), 0);
    rig.plugged = true;
    rig.run(20);
    assert!(!rig.hardware.is_down());
    assert_eq!(
        rig.hardware.alignments(),
        2,
        "the delay must be measured again"
    );
}

#[test]
fn a_loop_has_one_user_at_a_time() {
    let (hardware, mut output, _input) = HardwareLoop::new(RATE, MONO, 64);
    let source = |user| hardware.source(user, LoopMode::SendOnly, Arc::default());
    assert_eq!(hardware.user(), None);
    let mut first = source(USER).instance(RATE).unwrap();
    assert_eq!(hardware.user(), Some(USER));
    assert!(source(LoopUser(2)).instance(RATE).is_none());
    assert!(source(USER).instance(44_100).is_none(), "another rate");
    // The same user's chain is prepared again: the old instance plays until the new does.
    let mut second = source(USER).instance(RATE).unwrap();
    let send = |block: &mut Box<dyn gscore_guitar::ExternalBlock>, level: f32| {
        block.process(&mut [level; 64], &mut [level; 64]);
    };
    send(&mut first, 0.1);
    output.take(64);
    assert_eq!(output.sample(0, 3), 0.1);
    send(&mut second, 0.2);
    send(&mut first, 0.1);
    output.take(64);
    assert_eq!(output.sample(0, 3), 0.2);
    drop(first);
    assert!(source(LoopUser(2)).instance(RATE).is_none());
    drop(second);
    assert_eq!(hardware.user(), None);
    assert!(source(LoopUser(2)).instance(RATE).is_some());
}

#[test]
fn an_export_passes_the_sound_and_sends_nothing() {
    let (hardware, mut output, _input) = HardwareLoop::new(RATE, MONO, 64);
    let mut block = hardware
        .source(USER, LoopMode::Return, Arc::default())
        .instance(RATE)
        .unwrap();
    block.set_offline(true);
    let (mut left, mut right) = ([0.3_f32; 64], [0.3_f32; 64]);
    block.process(&mut left, &mut right);
    output.take(64);
    assert_eq!(left, [0.3; 64]);
    assert_eq!(output.sample(0, 3), 0.0);
}

#[test]
fn broken_samples_and_buffers_go_nowhere() {
    let (hardware, mut output, mut input) = HardwareLoop::new(RATE, MONO, 64);
    let mut block = hardware
        .source(USER, LoopMode::Return, Arc::default())
        .instance(RATE)
        .unwrap();
    assert!(!input.push(&[0.0_f32; 3], 2, |x| x), "half a frame");
    assert!(!input.push(&[0.0_f32; 4], 1, |x| x), "no second input");
    assert!(!input.push(&[0.0_f32; 4], 0, |x| x));
    assert!(input.push(&[f32::NAN; 128], 2, |x| x));
    let (mut left, mut right) = ([f32::INFINITY; 64], [9.0_f32; 64]);
    block.process(&mut left, &mut right);
    assert_eq!(left, [0.0; 64]);
    output.take(64);
    assert_eq!(output.sample(0, 3), 0.5, "left dropped, right clipped to 1");
}

/// Polls a measurement while the interface runs.
fn measured(rig: &mut Rig) -> Result<gscore_audio::hardware_loop::MeasuredDelay, String> {
    let mut running = rig.hardware.measure().unwrap();
    assert!(rig.hardware.measure().is_none(), "one at a time");
    for _ in 0..1000 {
        rig.callback();
        if let Some(found) = running.poll() {
            return found;
        }
    }
    Err("the measurement never ends".to_owned())
}

#[test]
fn a_measured_delay_puts_the_return_in_step() {
    let mut rig = Rig::new(MONO);
    let found = measured(&mut rig).unwrap();
    // The cable, and at most one callback of each direction.
    assert!(
        (CABLE as u32..CABLE as u32 + 700).contains(&found.frames),
        "{found:?}"
    );
    assert!(
        (found.gain_db - 20.0 * GAIN.log10()).abs() < 0.2,
        "{found:?}"
    );
    assert_eq!(
        peak(&rig.out[0]).max(peak(&rig.out[1])),
        0.0,
        "only the send clicks"
    );
    rig.hardware.set_interface_delay(found.frames);
    let by_ear = {
        let mut other = Rig::new(MONO);
        other.calibrate() as u32
    };
    assert!(
        by_ear.abs_diff(found.frames + MARGIN) <= 511,
        "{by_ear} {found:?}"
    );
    // What was measured is where this loop's return really is.
    rig.rest();
    rig.install(LoopMode::Return, 1.0);
    rig.rehearse();
    let delay = onset(&rig.out[1]) - onset(&rig.out[2]);
    assert!(
        (delay as i64 - i64::from(found.frames + MARGIN)).abs() <= 2,
        "{delay} {found:?}"
    );
}

#[test]
fn a_measurement_without_a_cable_says_so_and_ends_the_clicks() {
    let mut rig = Rig::new(MONO);
    rig.plugged = false;
    assert!(measured(&mut rig).unwrap_err().contains("Nothing arrives"));
    rig.plugged = true;
    rig.route.send = LoopChannels::Stereo(3, 4);
    // The input runs, but brings something else.
    rig.hardware.set_route(Some(LoopRoute {
        send: LoopChannels::Mono(4),
        back: Some(LoopChannels::Mono(1)),
    }));
    assert!(
        measured(&mut rig)
            .unwrap_err()
            .contains("did not come back")
    );
    rig.run(20);
    rig.clear();
    rig.run(20);
    assert_eq!(peak(&rig.out[3]), 0.0);
}

#[test]
fn the_loops_of_one_interface_share_one_delay() {
    let mut ends = HardwareLoop::group(RATE, MARGIN, 2);
    let (second, mut second_out, mut second_in) = ends.pop().unwrap();
    let (first, mut first_out, mut first_in) = ends.pop().unwrap();
    first.set_route(Some(MONO));
    second.set_route(Some(STEREO));
    let mut step = |frames: usize| {
        let sound = vec![0.0_f32; frames * INPUTS];
        assert!(first_in.push(&sound, INPUTS, |x| x));
        assert!(second_in.push(&sound, INPUTS, |x| x));
    };
    let source = |hardware: &HardwareLoop| {
        hardware
            .source(USER, LoopMode::Return, Arc::default())
            .instance(RATE)
            .unwrap()
    };
    let (mut one, mut two) = (source(&first), source(&second));
    let (mut left, mut right) = ([0.0; 64], [0.0; 64]);
    step(2000);
    one.process(&mut left, &mut right);
    for _ in 0..3 {
        first_out.take(64);
        second_out.take(64);
    }
    // The second lines up when the input has come 100 frames further than the output.
    step(292);
    two.process(&mut left, &mut right);
    assert!(!first.is_down() && !second.is_down());
    assert_eq!(first.distance(), second.distance());
}

#[test]
fn a_loop_without_channels_passes_the_sound() {
    let mut rig = Rig::new(MONO);
    rig.hardware.set_route(None);
    rig.install(LoopMode::Return, 1.0);
    rig.engine.play();
    rig.run(60);
    assert!(rig.hardware.is_down());
    assert!(peak(&rig.out[1]) > 0.01);
    assert_eq!(peak(&rig.out[2]).max(peak(&rig.out[3])), 0.0);
}
