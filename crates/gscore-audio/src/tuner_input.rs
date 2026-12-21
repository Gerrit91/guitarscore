//! Native tuner input. The worker owns the device, stream and pitch analysis.
//! Only sample conversion and bounded ring writes run on the capture callback.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample};

use crate::capture::{self, Capture, CaptureReader};
use crate::pitch_detector::{self, Reading};

mod monitor;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use monitor::TestRig;
pub use monitor::{Monitor, MonitorLatency, MonitorSend, MonitorSettings};

/// What a monitor needs from the open input.
#[derive(Debug, Default)]
struct Feed {
    /// A reader at the live edge and the input rate, once the stream plays.
    source: std::sync::OnceLock<(CaptureReader, u32)>,
    /// How long the newest captured frames took to reach the callback, in µs.
    latency_us: AtomicU32,
    /// Frames the newest callback delivered (the buffer the device chose), 0 before one.
    frames: AtomicU32,
}

/// Requested input. A missing device never falls back to another microphone.
#[derive(Debug)]
pub struct Request {
    /// Host-qualified device identifier.
    pub device: String,
    /// One-based channel or zero for a mono mix.
    pub channel: u16,
    /// Explicit input rate, if selected.
    pub rate: Option<u32>,
    /// Preferred rate when input rate is automatic.
    pub output_rate: Option<u32>,
    /// Optional hardware buffer size in frames.
    pub frames: Option<u32>,
    /// Reference A4 in Hz.
    pub reference: f32,
}

/// Most recent analysis of the mono input.
#[derive(Debug, Clone, Copy)]
pub struct Meter {
    /// Stream sample rate in Hz.
    pub rate: u32,
    /// Peak amplitude, 0 to 1.
    pub peak: f32,
    /// Detected pitch, absent for silence or unclear input.
    pub reading: Option<Reading>,
    /// Blocks overwritten since opening the device.
    pub dropped: usize,
}

/// Why a tuner session ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// One line for the user.
    pub message: String,
    /// The device went away, stopped sending or is busy: opening the same input
    /// again may succeed. Permission, settings and format problems are not lost.
    pub lost: bool,
}

impl Stopped {
    fn lost(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: true,
        }
    }

    fn fatal(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            lost: false,
        }
    }
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for Stopped {
    fn from(message: String) -> Self {
        Self::fatal(message)
    }
}

impl From<&str> for Stopped {
    fn from(message: &str) -> Self {
        Self::fatal(message)
    }
}

/// A live tuner session. Dropping it requests shutdown without waiting for device I/O.
#[derive(Debug)]
pub struct Listener {
    stop: Arc<AtomicBool>,
    feed: Arc<Feed>,
    updates: mpsc::Receiver<Result<Meter, Stopped>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

impl Listener {
    /// Start opening the selected input on a worker.
    pub fn start(request: Request) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let feed = Arc::new(Feed::default());
        let published = Arc::clone(&feed);
        let (sender, updates) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("gscore-tuner-input".into())
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    run(request, &cancelled, &sender, &published)
                }))
                .unwrap_or_else(|_| {
                    Err(Stopped::fatal(
                        "Audio input failed. Check the device and retry.",
                    ))
                });
                if let Err(error) = result {
                    // The stream has already closed. Never discard an error behind a meter update.
                    let _ = sender.send(Err(error));
                }
            })
            .map_err(|e| format!("Cannot start the tuner: {e}"))?;
        Ok(Self {
            stop,
            updates,
            feed,
        })
    }

    /// The rate the stream runs at and the frames per callback it delivers (the buffer
    /// size), once it plays: what "Match output" and "Automatic" turned out to be.
    pub fn stream_info(&self) -> Option<(u32, Option<u32>)> {
        let (_, rate) = self.feed.source.get()?;
        let frames = self.feed.frames.load(Relaxed);
        Some((*rate, (frames != 0).then_some(frames)))
    }

    /// Whether the stream plays (a monitor can start).
    pub fn ready(&self) -> bool {
        self.feed.source.get().is_some()
    }

    /// Take a pending update without blocking the UI.
    pub fn poll(&self) -> Result<Option<Meter>, Stopped> {
        match self.updates.try_recv() {
            Ok(result) => result.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(Stopped::lost("Audio input stopped. Reconnect and retry."))
            }
        }
    }
}

fn denied() -> String {
    let place = if cfg!(target_os = "macos") {
        "System Settings → Privacy & Security → Microphone"
    } else if cfg!(target_os = "windows") {
        "Settings → Privacy & security → Microphone (desktop apps)"
    } else {
        "your system or sandbox microphone permissions"
    };
    format!("Microphone access denied. Check {place}.")
}

fn explain(error: cpal::Error) -> Stopped {
    match error.kind() {
        ErrorKind::PermissionDenied => Stopped::fatal(denied()),
        ErrorKind::UnsupportedConfig => {
            Stopped::fatal("Unsupported input settings. Try automatic buffer size and sample rate.")
        }
        ErrorKind::DeviceNotAvailable | ErrorKind::DeviceBusy | ErrorKind::HostUnavailable => {
            Stopped::lost(format!("Input unavailable. {error}"))
        }
        _ => Stopped::fatal(format!("Check the selected audio input. {error}")),
    }
}

fn config(
    device: &cpal::Device,
    request: &Request,
) -> Result<cpal::SupportedStreamConfig, Stopped> {
    let default = device.default_input_config().map_err(explain)?;
    let usable = |c: &cpal::SupportedStreamConfig| {
        c.channels() >= request.channel
            && (1..=capture::MAX_CHANNELS).contains(&c.channels())
            && pitch_detector::window_size(c.sample_rate()).is_some()
    };
    let preferred = request.rate.or(request.output_rate);
    if usable(&default) && preferred.is_none_or(|rate| rate == default.sample_rate()) {
        return Ok(default);
    }
    let mut fallback = usable(&default).then_some(default);
    for range in device.supported_input_configs().map_err(explain)?.take(512) {
        for rate in crate::SAMPLE_RATES {
            if let Some(candidate) = range.try_with_sample_rate(rate).filter(usable) {
                if Some(rate) == preferred {
                    return Ok(candidate);
                }
                fallback.get_or_insert(candidate);
            }
        }
    }
    if request.rate.is_none()
        && let Some(config) = fallback
    {
        return Ok(config);
    }
    Err("This input cannot use the chosen rate or channel. Check Audio I/O settings.".into())
}

const FAILED: u8 = 1;
const DENIED: u8 = 2;
const BAD_BUFFER: u8 = 3;

fn build<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut writer: Capture,
    fault: Arc<AtomicU8>,
    feed: Arc<Feed>,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let errors = Arc::clone(&fault);
    let channels = usize::from(config.channels).max(1);
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            let stamp = info.timestamp();
            let late = stamp.callback.duration_since(stamp.capture);
            feed.latency_us
                .store(u32::try_from(late.as_micros()).unwrap_or(u32::MAX), Relaxed);
            feed.frames.store(
                u32::try_from(data.len() / channels).unwrap_or(u32::MAX),
                Relaxed,
            );
            if fault.load(Relaxed) == 0
                && !matches!(
                    catch_unwind(AssertUnwindSafe(
                        || writer.push_converted(data, f32::from_sample)
                    )),
                    Ok(Some(_))
                )
            {
                fault.store(BAD_BUFFER, Relaxed);
            }
        },
        move |error| match error.kind() {
            // A stream on a named device keeps running after a route change.
            ErrorKind::RealtimeDenied | ErrorKind::Xrun | ErrorKind::DeviceChanged => {}
            ErrorKind::PermissionDenied => errors.store(DENIED, Relaxed),
            _ => errors.store(FAILED, Relaxed),
        },
        None,
    )
}

fn run(
    request: Request,
    stop: &AtomicBool,
    sender: &mpsc::SyncSender<Result<Meter, Stopped>>,
    feed: &Arc<Feed>,
) -> Result<(), Stopped> {
    if request
        .frames
        .is_some_and(|n| !(1..=capture::MAX_FRAMES).contains(&n))
        || !(415.0..=466.0).contains(&request.reference)
    {
        return Err("Check the input buffer and reference A in Audio I/O settings.".into());
    }
    let id = request.device.parse::<cpal::DeviceId>().map_err(explain)?;
    let host = cpal::host_from_id(id.host()).map_err(explain)?;
    let device = host
        .input_devices()
        .map_err(explain)?
        .find(|d| d.id().ok().as_ref() == Some(&id))
        .ok_or_else(|| Stopped::lost("Input unavailable. Reconnect it or choose another input."))?;
    let supported = config(&device, &request)?;
    let mut cfg = supported.config();
    if let Some(frames) = request.frames {
        cfg.buffer_size = cpal::BufferSize::Fixed(frames);
    } else if request.device.starts_with("pulseaudio:") {
        // Server defaults can deliver large, infrequent fragments. Ask for
        // roughly 10 ms so the meter and optional monitor stay responsive.
        cfg.buffer_size = cpal::BufferSize::Fixed(cfg.sample_rate / 100);
    }
    let (writer, reader) = capture::prepare(cfg.channels, request.channel)
        .map_err(|e| Stopped::fatal(e.to_string()))?;
    let fault = Arc::new(AtomicU8::new(0));
    if stop.load(Relaxed) {
        return Ok(());
    }
    let errors = Arc::clone(&fault);
    let late = Arc::clone(feed);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, cfg, writer, errors, late),
        SampleFormat::F64 => build::<f64>(&device, cfg, writer, errors, late),
        SampleFormat::I16 => build::<i16>(&device, cfg, writer, errors, late),
        SampleFormat::I24 => build::<cpal::I24>(&device, cfg, writer, errors, late),
        SampleFormat::I32 => build::<i32>(&device, cfg, writer, errors, late),
        SampleFormat::U16 => build::<u16>(&device, cfg, writer, errors, late),
        SampleFormat::U8 => build::<u8>(&device, cfg, writer, errors, late),
        format => {
            return Err(Stopped::fatal(format!(
                "Unsupported input format {format}. Choose another input."
            )));
        }
    }
    .map_err(explain)?;
    if stop.load(Relaxed) {
        return Ok(());
    }
    stream.play().map_err(explain)?;
    let _ = feed.source.set((reader.live(), cfg.sample_rate));
    let mut analysis = Analysis::new(reader, cfg.sample_rate, request.reference)?;
    let mut last = Instant::now();
    while !stop.load(Relaxed) {
        match fault.load(Relaxed) {
            0 => {}
            DENIED => return Err(Stopped::fatal(denied())),
            BAD_BUFFER => {
                return Err("Invalid audio buffer. Try a smaller buffer in Audio I/O.".into());
            }
            _ => return Err(Stopped::lost("Audio input stopped. Reconnect the device.")),
        }
        if let Some(meter) = analysis.update() {
            last = Instant::now();
            let _ = sender.try_send(Ok(meter));
        } else if last.elapsed() > Duration::from_secs(2) {
            return Err(Stopped::lost("No data from this input. Check the device."));
        }
        std::thread::sleep(Duration::from_millis(32));
    }
    Ok(())
}

#[cfg(test)]
#[path = "tuner_input_tests.rs"]
mod tests;

struct Analysis {
    previous: Option<Reading>,
    reader: CaptureReader,
    samples: VecDeque<f32>,
    size: usize,
    reference: f32,
    rate: u32,
}

impl Analysis {
    fn new(reader: CaptureReader, rate: u32, reference: f32) -> Result<Self, String> {
        let size = pitch_detector::window_size(rate).ok_or("Unsupported input rate")?;
        Ok(Self {
            previous: None,
            reader,
            samples: VecDeque::with_capacity(size),
            size,
            reference,
            rate,
        })
    }

    fn update(&mut self) -> Option<Meter> {
        let mut peak = 0.0_f32;
        let mut received = false;
        for _ in 0..capture::MAX_FRAMES as usize / crate::BLOCK {
            let dropped = self.reader.dropped();
            let Some(block) = self.reader.poll() else {
                break;
            };
            if self.reader.dropped() != dropped {
                self.samples.clear();
                self.previous = None;
            }
            received = true;
            for sample in block {
                peak = peak.max(sample.abs());
                if self.samples.len() == self.size {
                    self.samples.pop_front();
                }
                self.samples.push_back(sample);
            }
        }
        if !received {
            return None;
        }
        let reading = pitch_detector::track(
            self.samples.make_contiguous(),
            self.rate,
            self.reference,
            self.previous,
        );
        self.previous = reading;
        Some(Meter {
            rate: self.rate,
            peak,
            reading,
            dropped: self.reader.dropped(),
        })
    }
}
