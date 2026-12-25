//! Input monitoring through a track's sound chain (M28 step 5).
//!
//! Each monitor reads the input from its live edge, runs it through the chain the app
//! sends (the monitored track's amp, cabinet, effects and plugin blocks) and plays it on
//! an output stream of its own. Chains are prepared on the monitor's worker and swapped
//! in whole; the one replaced goes back to the worker to be freed. Trim, level and the
//! tuner's passthrough are atomics. The callback does not allocate, lock or wait.
//!
//! A sustained loud input mutes the monitor for good (feedback guard). Latency that
//! builds up between the two device clocks is shed by skipping input blocks.

use super::{CaptureReader, Listener};
use crate::BLOCK;
use crate::chains::{ChainKnobs, prepare_monitor_chain as prepare_chain};
use crate::limiter::Limiter;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use gscore_guitar::{Chain, ChainSpec};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

mod buses;
pub use buses::MonitorSend;
use buses::{BusUpdate, Return};

const MUTED: u8 = 1;
const LOUD: u8 = 2;
const FAILED: u8 = 3;

/// Chain requests waiting for the worker; a full queue refuses the newest.
const REQUESTS: usize = 16;
/// Prepared chains and knob changes waiting for the callback.
const APPLIES: usize = 4;
/// Replaced chains waiting to be freed by the worker.
const RETIRED: usize = 4;
/// Blocks of input kept as slack before older ones are skipped (clock drift).
const SLACK: usize = 2;

/// How the monitor starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorSettings {
    /// Requested output callback size in frames. None keeps the host's automatic policy.
    pub buffer_frames: Option<u32>,
    /// Linear output gain after the chain, 0 to 4 (1 is unity).
    pub level: f32,
    /// Gain before the chain, in dB (−24 to +24).
    pub trim_db: f32,
    /// Whether the input reaches the chain (the tuner closes it while it listens).
    pub passthrough: bool,
}

impl Default for MonitorSettings {
    fn default() -> Self {
        Self {
            buffer_frames: None,
            level: 1.0,
            trim_db: 0.0,
            passthrough: true,
        }
    }
}

/// The atomics the callback reads.
#[derive(Debug)]
struct Controls {
    level: AtomicU32,
    trim: AtomicU32,
    passthrough: AtomicBool,
    /// Frames late beyond the input stream: ring, chain and output, in µs.
    latency_us: AtomicU32,
    /// Frames the chain adds (its plugins).
    chain_frames: AtomicU32,
    output_frames: AtomicU32,
}

impl Controls {
    fn new(settings: MonitorSettings) -> Self {
        let controls = Self {
            level: AtomicU32::new(0),
            trim: AtomicU32::new(0),
            passthrough: AtomicBool::new(settings.passthrough),
            latency_us: AtomicU32::new(0),
            chain_frames: AtomicU32::new(0),
            output_frames: AtomicU32::new(0),
        };
        controls.set_level(settings.level);
        controls.set_trim_db(settings.trim_db);
        controls
    }

    fn set_level(&self, level: f32) {
        let level = if level.is_finite() {
            level.clamp(0.0, 4.0)
        } else {
            0.0
        };
        self.level.store(level.to_bits(), Relaxed);
    }

    fn set_trim_db(&self, db: f32) {
        let db = if db.is_finite() {
            db.clamp(-24.0, 24.0)
        } else {
            0.0
        };
        self.trim.store(10.0_f32.powf(db / 20.0).to_bits(), Relaxed);
    }
}

/// What the app asks the worker for.
enum Request {
    Chain(ChainSpec, ChainKnobs),
    Knobs(ChainKnobs),
    Bus(MonitorSend, Option<ChainSpec>),
}

/// What the worker hands the callback. Knobs travel unboxed: a box would be freed on the
/// audio thread.
#[allow(clippy::large_enum_variant)]
enum Apply {
    /// A prepared chain (`None`: the chain is empty, the input passes dry).
    Chain(Option<Box<Chain>>),
    Knobs(ChainKnobs),
    Bus(BusUpdate),
}

/// How the monitor is doing, for the Mixer's Input strip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorLatency {
    /// Input device to callback.
    pub input: Duration,
    /// Ring, chain (plugins) and output.
    pub after: Duration,
    /// The chain's own share (plugins), in frames.
    pub chain_frames: u32,
    /// Frames in the most recent output callback, which may differ from the request.
    pub output_frames: u32,
}

impl MonitorLatency {
    /// From the string being struck to the speaker, as far as the devices tell.
    pub fn total(&self) -> Duration {
        self.input.saturating_add(self.after)
    }
}

/// Dropping this handle mutes playback. Input analysis continues independently.
#[derive(Debug)]
pub struct Monitor {
    state: Arc<AtomicU8>,
    error: Arc<OnceLock<String>>,
    controls: Arc<Controls>,
    input_latency: Arc<super::Feed>,
    requests: SyncSender<Request>,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Request::Chain(..) => "Chain",
            Request::Knobs(_) => "Knobs",
            Request::Bus(..) => "Bus",
        })
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.state.store(MUTED, Relaxed);
    }
}

impl Monitor {
    /// Reason playback was muted automatically.
    pub fn error(&self) -> Option<&str> {
        match self.state.load(Relaxed) {
            LOUD => Some(
                "The input stayed too loud. Turn down the input gain, then click the speaker to try again. If you’re using a microphone, headphones can help prevent feedback.",
            ),
            FAILED => Some(
                self.error
                    .get()
                    .map_or("Monitor stopped. Check the output device.", String::as_str),
            ),
            _ => None,
        }
    }

    /// Plays the input through `spec` with `knobs` from when it is prepared on.
    pub fn set_chain(&self, spec: ChainSpec, knobs: ChainKnobs) -> Result<(), String> {
        self.requests
            .try_send(Request::Chain(spec, knobs))
            .map_err(|_| "The monitor is not keeping up.".to_owned())
    }

    /// New knob values for the chain playing now.
    pub fn set_knobs(&self, knobs: ChainKnobs) {
        let _ = self.requests.try_send(Request::Knobs(knobs));
    }

    /// Linear output gain after the chain, 0 to 4.
    pub fn set_level(&self, level: f32) {
        self.controls.set_level(level);
    }

    /// Gain before the chain, in dB.
    pub fn set_trim_db(&self, db: f32) {
        self.controls.set_trim_db(db);
    }

    /// Whether the input reaches the chain.
    pub fn set_passthrough(&self, on: bool) {
        self.controls.passthrough.store(on, Relaxed);
    }

    /// The latency, once the output has played.
    pub fn latency(&self) -> Option<MonitorLatency> {
        let after = self.controls.latency_us.load(Relaxed);
        (after != 0).then(|| MonitorLatency {
            input: Duration::from_micros(self.input_latency.latency_us.load(Relaxed).into()),
            after: Duration::from_micros(after.into()),
            chain_frames: self.controls.chain_frames.load(Relaxed),
            output_frames: self.controls.output_frames.load(Relaxed),
        })
    }
}

impl Listener {
    /// Starts monitoring on `output` (no fallback to another device). The input is
    /// silent until the first chain from [`Monitor::set_chain`] is prepared.
    pub fn monitor(
        &self,
        output: Option<String>,
        settings: MonitorSettings,
    ) -> Result<Monitor, String> {
        let (source, rate) = self
            .feed
            .source
            .get()
            .ok_or("Wait for the input to start.")?;
        let state = Arc::new(AtomicU8::new(0));
        let error = Arc::new(OnceLock::new());
        let controls = Arc::new(Controls::new(settings));
        let (requests, wanted) = mpsc::sync_channel(REQUESTS);
        let (apply, applies) = mpsc::sync_channel(APPLIES);
        let (retire, retired) = mpsc::sync_channel(RETIRED);
        let engine = Engine::new(
            source.live(),
            *rate,
            Arc::clone(&state),
            Arc::clone(&self.stop),
            Arc::clone(&controls),
            applies,
            retire,
        );
        let worker = Worker {
            rate: *rate,
            state: Arc::clone(&state),
            stopped: Arc::clone(&self.stop),
            requests: wanted,
            apply,
            retired,
        };
        let report = Arc::clone(&error);
        let status = Arc::clone(&state);
        std::thread::Builder::new()
            .name("gscore-input-monitor".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    play(engine, worker, output.as_deref(), settings.buffer_frames)
                }))
                .unwrap_or_else(|_| Err("Monitor failed. Check the audio output.".into()));
                if let Err(message) = result {
                    let _ = report.set(message);
                    status.store(FAILED, Relaxed);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Monitor {
            state,
            error,
            controls,
            input_latency: Arc::clone(&self.feed),
            requests,
        })
    }
}

/// The monitor's own thread: prepares chains, frees replaced ones.
struct Worker {
    rate: u32,
    state: Arc<AtomicU8>,
    stopped: Arc<AtomicBool>,
    requests: Receiver<Request>,
    apply: SyncSender<Apply>,
    retired: Receiver<Box<Chain>>,
}

impl Worker {
    fn running(&self) -> bool {
        self.state.load(Relaxed) == 0 && !self.stopped.load(Relaxed)
    }

    /// Until muted or the input stops: chains as they are asked for, the newest wins.
    fn serve(&self) {
        while self.running() {
            let first = match self.requests.recv_timeout(Duration::from_millis(10)) {
                Ok(request) => Some(request),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let mut chain = None;
            let mut knobs = None;
            let mut buses = crate::Bus::ALL.map(|bus| (bus, None, None));
            for request in first
                .into_iter()
                .chain(self.requests.try_iter())
                .take(REQUESTS)
            {
                match request {
                    Request::Chain(spec, k) => {
                        chain = Some((spec, k));
                        knobs = None;
                    }
                    Request::Knobs(k) => knobs = Some(k),
                    Request::Bus(send, spec) => {
                        if let Some((_, controls, replacement)) =
                            buses.iter_mut().find(|(bus, ..)| *bus == send.bus)
                        {
                            *controls = Some(send);
                            if spec.is_some() {
                                *replacement = spec;
                            }
                        }
                    }
                }
            }
            if let Some((spec, k)) = chain {
                let prepared = prepare_chain(&spec, &k, self.rate);
                if !self.deliver(Apply::Chain(prepared)) {
                    break;
                }
            }
            if let Some(k) = knobs
                && !self.deliver(Apply::Knobs(k))
            {
                break;
            }
            for (_, send, spec) in buses {
                if let Some(send) = send
                    && !self.deliver(Apply::Bus(BusUpdate::prepare(send, spec, self.rate)))
                {
                    return;
                }
            }
            while self.retired.try_recv().is_ok() {}
        }
    }

    // Both queues can fill during rapid replacements. Free retired effects while
    // waiting so the callback can always hand back the next replaced chain.
    fn deliver(&self, mut update: Apply) -> bool {
        while self.running() {
            match self.apply.try_send(update) {
                Ok(()) => return true,
                Err(mpsc::TrySendError::Disconnected(_)) => return false,
                Err(mpsc::TrySendError::Full(pending)) => update = pending,
            }
            while self.retired.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }
}

fn output_buffer(
    output: Option<&str>,
    rate: u32,
    frames: Option<u32>,
) -> Result<cpal::BufferSize, String> {
    match frames {
        Some(n) if (32..=crate::capture::MAX_FRAMES).contains(&n) && n.is_power_of_two() => {
            Ok(cpal::BufferSize::Fixed(n))
        }
        Some(_) => Err("Invalid monitor buffer. Choose Automatic in Audio I/O.".into()),
        None if output.is_some_and(|id| id.starts_with("pulseaudio:")) => {
            Ok(cpal::BufferSize::Fixed(rate / 100))
        }
        None => Ok(cpal::BufferSize::Default),
    }
}

fn play(
    engine: Engine,
    worker: Worker,
    output: Option<&str>,
    frames: Option<u32>,
) -> Result<(), String> {
    let (device, missing) = crate::output_device::open_output(output).map_err(|e| e.to_string())?;
    if missing.is_some() {
        return Err("Selected output unavailable. Choose a connected output.".into());
    }
    let rate = engine.rate;
    let default = device.default_output_config().map_err(|e| e.to_string())?;
    let supported = if default.sample_rate() == rate {
        default
    } else {
        device
            .supported_output_configs()
            .map_err(|e| e.to_string())?
            .take(512)
            .filter(|c| c.channels() == default.channels())
            .find_map(|c| c.try_with_sample_rate(rate))
            .ok_or("Select matching input and output sample rates for monitoring.")?
    };
    let mut cfg = supported.config();
    if !(1..=64).contains(&cfg.channels) {
        return Err("Invalid output channel count.".into());
    }
    cfg.buffer_size = output_buffer(output, rate, frames)?;
    let explain = |error: cpal::Error| match frames {
        Some(n) => {
            format!("Monitor output with {n} frames failed. Try Automatic in Audio I/O. {error}")
        }
        None => error.to_string(),
    };
    let stream = match supported.sample_format() {
        SampleFormat::F32 => engine.build::<f32>(&device, cfg),
        SampleFormat::F64 => engine.build::<f64>(&device, cfg),
        SampleFormat::I16 => engine.build::<i16>(&device, cfg),
        SampleFormat::I24 => engine.build::<cpal::I24>(&device, cfg),
        SampleFormat::I32 => engine.build::<i32>(&device, cfg),
        SampleFormat::U16 => engine.build::<u16>(&device, cfg),
        SampleFormat::U8 => engine.build::<u8>(&device, cfg),
        other => return Err(format!("Unsupported monitor output format {other}.")),
    }
    .map_err(explain)?;
    if worker.running() {
        stream.play().map_err(explain)?;
    }
    worker.serve();
    Ok(())
}

/// The callback's side.
struct Engine {
    source: CaptureReader,
    state: Arc<AtomicU8>,
    stopped: Arc<AtomicBool>,
    controls: Arc<Controls>,
    applies: Receiver<Apply>,
    retire: SyncSender<Box<Chain>>,
    /// A replaced chain the worker had no room for yet.
    held: Option<Box<Chain>>,
    rate: u32,
    /// The frames the device asked for at once, the last two times.
    asked: [usize; 2],
    /// No chain arrived yet: silence, not a dry surprise.
    ready: bool,
    chain: Option<Box<Chain>>,
    buses: [Return; 3],
    send_delay: crate::compensation::Delay,
    input: [f32; BLOCK],
    left: [f32; BLOCK],
    right: [f32; BLOCK],
    index: usize,
    loud: u32,
    limiter: Limiter,
    /// The fewest pending blocks seen in this window, and how many blocks it has run.
    least: usize,
    window: usize,
    /// Pending blocks, smoothed, for the latency.
    backlog: f32,
}

impl Engine {
    fn new(
        source: CaptureReader,
        rate: u32,
        state: Arc<AtomicU8>,
        stopped: Arc<AtomicBool>,
        controls: Arc<Controls>,
        applies: Receiver<Apply>,
        retire: SyncSender<Box<Chain>>,
    ) -> Self {
        Self {
            source,
            state,
            stopped,
            controls,
            applies,
            retire,
            held: None,
            rate,
            ready: false,
            chain: None,
            buses: crate::Bus::ALL.map(Return::new),
            send_delay: crate::compensation::Delay::default(),
            input: [0.0; BLOCK],
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
            index: BLOCK,
            asked: [0; 2],
            loud: 0,
            limiter: Limiter::new(rate),
            least: usize::MAX,
            window: 0,
            backlog: 0.0,
        }
    }

    fn build<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> Result<cpal::Stream, cpal::Error> {
        let failed = Arc::clone(&self.state);
        let channels = usize::from(config.channels).max(1);
        let rate = f64::from(config.sample_rate.max(1));
        self.source = self.source.live();
        // A test run is not heard.
        let silent = crate::silent_output();
        device.build_output_stream(
            config,
            move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
                let stamp = info.timestamp();
                let output = stamp.playback.duration_since(stamp.callback);
                self.begin(data.len() / channels);
                for frame in data.chunks_mut(channels) {
                    let (left, right) = match self.frame() {
                        _ if silent => (0.0, 0.0),
                        heard => heard,
                    };
                    match frame {
                        [mono] => *mono = T::from_sample(0.5 * (left + right)),
                        [l, r, rest @ ..] => {
                            *l = T::from_sample(left);
                            *r = T::from_sample(right);
                            rest.fill(T::from_sample(0.0));
                        }
                        [] => {}
                    }
                }
                let chain = self.chain.as_deref().map_or(0, Chain::latency);
                self.controls.chain_frames.store(chain, Relaxed);
                let frames = f64::from(chain) + f64::from(self.backlog) * BLOCK as f64;
                let micros = output.as_secs_f64().mul_add(1e6, frames / rate * 1e6);
                self.controls
                    .latency_us
                    .store((micros as u32).max(1), Relaxed);
            },
            move |e| {
                if !matches!(
                    e.kind(),
                    cpal::ErrorKind::RealtimeDenied
                        | cpal::ErrorKind::Xrun
                        | cpal::ErrorKind::DeviceChanged
                ) {
                    failed.store(FAILED, Relaxed);
                }
            },
            None,
        )
    }

    /// The device asks for `frames` at once: as many calls of [`Self::frame`] follow.
    fn begin(&mut self, frames: usize) {
        self.controls
            .output_frames
            .store(u32::try_from(frames).unwrap_or(u32::MAX), Relaxed);
        self.asked = [self.asked[1], frames];
    }

    /// The next output frame.
    fn frame(&mut self) -> (f32, f32) {
        if self.state.load(Relaxed) != 0 || self.stopped.load(Relaxed) {
            return (0.0, 0.0);
        }
        if self.index >= BLOCK {
            self.render();
            self.index = 0;
        }
        let at = self.index;
        self.index = self.index.saturating_add(1);
        (
            self.left.get(at).copied().unwrap_or_default(),
            self.right.get(at).copied().unwrap_or_default(),
        )
    }

    /// Takes what the worker prepared; hands back what it replaces.
    fn take_applies(&mut self) {
        if let Some(old) = self.held.take()
            && let Err(mpsc::TrySendError::Full(old) | mpsc::TrySendError::Disconnected(old)) =
                self.retire.try_send(old)
        {
            self.held = Some(old);
        }
        while self.held.is_none()
            && let Ok(apply) = self.applies.try_recv()
        {
            let old = match apply {
                Apply::Chain(chain) => {
                    self.ready = true;
                    self.send_delay.clear();
                    std::mem::replace(&mut self.chain, chain)
                }
                Apply::Bus(update) => update.install(&mut self.buses),
                Apply::Knobs(knobs) => {
                    if let Some(chain) = &mut self.chain {
                        chain.set_settings(&knobs.settings);
                        chain.set_output_db(knobs.output_db);
                        if chain.send_tap().is_none() {
                            self.send_delay.clear();
                        }
                    }
                    None
                }
            };
            if let Some(old) = old
                && let Err(mpsc::TrySendError::Full(old) | mpsc::TrySendError::Disconnected(old)) =
                    self.retire.try_send(old)
            {
                self.held = Some(old);
            }
        }
    }

    /// Sheds latency that built up: the fewest blocks waiting over about a second is
    /// slack the clocks drifted in, not jitter.
    fn shed_backlog(&mut self) {
        let pending = self.source.pending();
        self.backlog = 0.99 * self.backlog + 0.01 * pending as f32;
        self.least = self.least.min(pending);
        self.window = self.window.saturating_add(1);
        if self.window >= self.rate as usize / BLOCK {
            if self.least != usize::MAX && self.least > SLACK {
                self.source.skip(self.least - SLACK);
            }
            self.least = usize::MAX;
            self.window = 0;
        }
    }

    /// One block: input, trim, guard, passthrough, chain, sends, level, limiter.
    fn render(&mut self) {
        self.take_applies();
        self.shed_backlog();
        // Not what a device asks for once (as it starts).
        let asked = self.asked[0].min(self.asked[1]);
        let returns = self.buses.iter_mut().filter_map(Return::chain);
        for chain in self.chain.as_deref_mut().into_iter().chain(returns) {
            chain.set_asked(asked);
        }
        let block = self.source.read();
        let trim = f32::from_bits(self.controls.trim.load(Relaxed));
        let through = self.controls.passthrough.load(Relaxed);
        let mut power = 0.0;
        for (dest, &sample) in self.input.iter_mut().zip(&block) {
            let x = if sample.is_finite() {
                sample * trim
            } else {
                0.0
            };
            power += x * x;
            *dest = if through { x } else { 0.0 };
        }
        // Trip after about 100 ms above -12 dB RMS. Decay across short gaps so zero
        // crossings and occasional underruns don't reset it. Only what is heard counts.
        let power = power / BLOCK as f32;
        if through && power >= 0.0625 {
            self.loud = self.loud.saturating_add(BLOCK as u32);
        } else if power < 0.04 {
            self.loud = self.loud.saturating_sub(BLOCK as u32);
        }
        if self.loud >= self.rate / 10 {
            self.state.store(LOUD, Relaxed);
            self.left = [0.0; BLOCK];
            self.right = [0.0; BLOCK];
            return;
        }
        if !self.ready {
            self.left = [0.0; BLOCK];
            self.right = [0.0; BLOCK];
            return;
        }
        match &mut self.chain {
            Some(chain) => chain.process(&self.input, &mut self.left, &mut self.right),
            None => {
                self.left = self.input;
                self.right = self.input;
            }
        }
        let tap = self.chain.as_deref_mut().and_then(Chain::send_tap);
        buses::mix(
            &mut self.buses,
            &mut self.left,
            &mut self.right,
            tap,
            &mut self.send_delay,
        );
        let level = f32::from_bits(self.controls.level.load(Relaxed));
        for sample in self.left.iter_mut().chain(self.right.iter_mut()) {
            *sample = if sample.is_finite() {
                *sample * level
            } else {
                0.0
            };
        }
        self.limiter.process(&mut self.left, &mut self.right);
    }
}

/// Drives the monitor's callback side without devices (feature `test-support`), for
/// the no-allocation test, which needs a test binary of its own.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub struct TestRig {
    writer: crate::capture::Capture,
    engine: Engine,
    apply: SyncSender<Apply>,
    retired: Receiver<Box<Chain>>,
}

#[cfg(feature = "test-support")]
impl std::fmt::Debug for TestRig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TestRig")
    }
}

#[cfg(feature = "test-support")]
impl TestRig {
    /// A monitor at 48 kHz on a mono capture ring.
    pub fn new(settings: MonitorSettings) -> Option<Self> {
        let (writer, reader) = crate::capture::prepare(1, 1).ok()?;
        let (apply, applies) = mpsc::sync_channel(APPLIES);
        let (retire, retired) = mpsc::sync_channel(RETIRED);
        let engine = Engine::new(
            reader.live(),
            48_000,
            Arc::new(AtomicU8::new(0)),
            Arc::new(AtomicBool::new(false)),
            Arc::new(Controls::new(settings)),
            applies,
            retire,
        );
        Some(Self {
            writer,
            engine,
            apply,
            retired,
        })
    }

    /// Captured input.
    pub fn push(&mut self, samples: &[f32]) {
        let _ = self.writer.push(samples);
    }

    /// Prepares a chain here (as the worker does) and queues it for the callback.
    pub fn set_chain(&self, spec: &ChainSpec, knobs: &ChainKnobs) {
        let _ = self
            .apply
            .try_send(Apply::Chain(prepare_chain(spec, knobs, 48_000)));
    }

    /// Queues a bus effect prepared off the callback.
    pub fn set_bus(&self, send: MonitorSend, spec: ChainSpec) {
        let _ = self
            .apply
            .try_send(Apply::Bus(BusUpdate::prepare(send, Some(spec), 48_000)));
    }

    /// Queues knob values for the callback.
    pub fn set_knobs(&self, knobs: ChainKnobs) {
        let _ = self.apply.try_send(Apply::Knobs(knobs));
    }

    /// Renders `frames` as the output callback would; returns their summed magnitude.
    pub fn render(&mut self, frames: usize) -> f32 {
        self.engine.begin(frames);
        (0..frames)
            .map(|_| {
                let (left, right) = self.engine.frame();
                left.abs() + right.abs()
            })
            .sum()
    }

    /// Frees the chains the callback handed back (the worker's job).
    pub fn free_retired(&self) {
        while self.retired.try_recv().is_ok() {}
    }
}

#[cfg(test)]
#[path = "monitor_tests.rs"]
mod tests;
