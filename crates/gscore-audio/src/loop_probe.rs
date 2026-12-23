//! Measures a hardware loop (M32): plays a short quiet click on one output, finds it on one
//! input, and tells whether the delay is the same each time the streams open. That decides
//! whether one measurement lasts (`docs/milestones/m32-design-external-sends.md`, risk 1).
//!
//! Each start gives two delays. **Counted**: as [`crate::hardware_loop`] lines the streams
//! up, from what had arrived when the output asked for sound. **Timed**: the same click by
//! the devices' own timestamps, which would correct for streams that open at another moment.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use gscore_play::PlayError;

use crate::capture::{self, Capture, CaptureReader};

/// The click's length in frames: noise, which is found at one place only.
const CLICK: usize = 256;
/// Clicks per start, to see whether the delay moves while the streams run.
const CLICKS: usize = 3;
/// The longest delay looked for, in seconds.
const LONGEST: f32 = 0.5;
/// How alike the click and what came back must be (1: the same shape).
const ALIKE: f32 = 0.5;
/// Callback times kept per stream and start.
const TIMES: usize = 8192;

/// What to measure.
#[derive(Debug, Clone)]
pub struct ProbeRequest {
    /// The interface's output and input, by id ([`crate::output_devices`]).
    pub output: String,
    pub input: String,
    /// The channels the cable joins, from 1.
    pub send: u16,
    pub back: u16,
    /// The click's peak in dBFS (-60 to -6).
    pub level_db: f32,
}

/// One start of the streams.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeStart {
    pub rate: u32,
    /// Frames from output to input as the loop counts them, without its margin.
    pub counted: i64,
    /// The same by the devices' timestamps, in frames.
    pub timed: f64,
    /// How far the delay moved between the first and the last click, in frames.
    pub moved: i64,
    /// The level the click came back with, against how it went out.
    pub gain_db: f32,
}

/// A device and the channels it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeDevice {
    pub id: String,
    pub name: String,
    pub channels: u16,
}

fn failed(what: &str) -> impl Fn(cpal::Error) -> PlayError {
    move |e| PlayError::Device(format!("{what}: {e}"))
}

fn open(id: &str, input: bool) -> Result<cpal::Device, PlayError> {
    let what = if input { "input" } else { "output" };
    let missing = || PlayError::Device(format!("The {what} {id} is not available."));
    let id = id.parse::<cpal::DeviceId>().map_err(|_| missing())?;
    let host = cpal::host_from_id(id.host()).map_err(|_| missing())?;
    let mut devices = if input {
        host.input_devices()
    } else {
        host.output_devices()
    }
    .map_err(|_| missing())?;
    devices
        .find(|device| device.id().ok().as_ref() == Some(&id))
        .ok_or_else(missing)
}

/// The outputs, then the inputs, with the channels each shows (0: it does not say).
pub fn probe_devices() -> Result<(Vec<ProbeDevice>, Vec<ProbeDevice>), PlayError> {
    let with_channels = |devices: Vec<crate::output_device::AudioDevice>, input: bool| {
        devices
            .into_iter()
            .map(|device| ProbeDevice {
                channels: open(&device.id, input)
                    .ok()
                    .and_then(|opened| {
                        if input {
                            opened.default_input_config().ok()
                        } else {
                            opened.default_output_config().ok()
                        }
                    })
                    .map_or(0, |config| config.channels()),
                id: device.id,
                name: device.name,
            })
            .collect()
    };
    Ok((
        with_channels(crate::output_devices(), false),
        with_channels(crate::input_devices()?, true),
    ))
}

/// The click at full level: the same noise every time.
fn click() -> Vec<f32> {
    let mut state = 0x2545_f491_u32;
    (0..CLICK)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (f64::from(state) / f64::from(u32::MAX)).mul_add(2.0, -1.0) as f32
        })
        .collect()
}

/// Where `click` is in `heard`, and at what gain (either polarity); `None` if nothing there
/// is like it.
fn find(heard: &[f32], click: &[f32]) -> Option<(usize, f32)> {
    let own: f32 = click.iter().map(|c| c * c).sum();
    let mut best = (0, 0.0_f32, 0.0_f32);
    for (at, window) in heard.windows(click.len()).enumerate() {
        let (mut product, mut power) = (0.0_f32, 0.0_f32);
        for (h, c) in window.iter().zip(click) {
            product += h * c;
            power += h * h;
        }
        // Rounding noise is not a click.
        if power < 1e-9 {
            continue;
        }
        let alike = product.abs() / (own * power).sqrt();
        if alike > best.1 {
            best = (at, alike, product.abs() / own);
        }
    }
    (best.1 >= ALIKE).then_some((best.0, best.2))
}

/// A stream's frame and the time (ns) the device gives for it.
type Time = (u64, f64);

/// The time of the stream's frame 0: the middle of what its callbacks say.
fn zero_time(times: &[Time], rate: f64) -> Option<f64> {
    let mut zeros: Vec<f64> = times
        .iter()
        .map(|(frame, ns)| ns - *frame as f64 * 1e9 / rate)
        .collect();
    zeros.sort_by(f64::total_cmp);
    zeros.get(zeros.len() / 2).copied()
}

/// What the callbacks tell the measuring thread. Bounded: a full queue drops a time.
struct Ears {
    broken: Arc<AtomicBool>,
    /// Frames the input has written.
    written: Arc<AtomicU64>,
}

fn build_output<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channel: usize,
    sound: Vec<f32>,
    ears: &Ears,
    (times, lined_up): (SyncSender<Time>, SyncSender<(u64, u64)>),
) -> Result<cpal::Stream, cpal::Error> {
    let width = usize::from(config.channels).max(1);
    let settled = u64::from(config.sample_rate / 10);
    let written = Arc::clone(&ears.written);
    let broken = Arc::clone(&ears.broken);
    let mut frame = 0_u64;
    device.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let arrived = written.load(Ordering::Acquire);
            if arrived >= settled {
                // The first one counts; the queue holds one.
                let _ = lined_up.try_send((frame, arrived));
            }
            let _ = times.try_send((frame, info.timestamp().playback.as_nanos() as f64));
            for samples in data.chunks_mut(width) {
                samples.fill(T::EQUILIBRIUM);
                let sample = usize::try_from(frame).ok().and_then(|at| sound.get(at));
                if let (Some(slot), Some(&sample)) = (samples.get_mut(channel), sample) {
                    *slot = T::from_sample(sample);
                }
                frame = frame.saturating_add(1);
            }
        },
        move |error| note(&broken, &error),
        None,
    )
}

fn build_input<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut capture: Capture,
    ears: &Ears,
    times: SyncSender<Time>,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let width = usize::from(config.channels).max(1);
    let written = Arc::clone(&ears.written);
    let (broken, errors) = (Arc::clone(&ears.broken), Arc::clone(&ears.broken));
    let mut frame = 0_u64;
    device.build_input_stream(
        config,
        move |data: &[T], info: &cpal::InputCallbackInfo| {
            let _ = times.try_send((frame, info.timestamp().capture.as_nanos() as f64));
            if capture.push_converted(data, f32::from_sample).is_none() {
                broken.store(true, Ordering::Relaxed);
            }
            frame = frame.saturating_add((data.len() / width) as u64);
            written.store(frame, Ordering::Release);
        },
        move |error| note(&errors, &error),
        None,
    )
}

/// Marks the measurement as broken, except for what a stream survives.
fn note(broken: &AtomicBool, error: &cpal::Error) {
    if !matches!(
        error.kind(),
        cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged
    ) {
        broken.store(true, Ordering::Relaxed);
    }
}

/// `$build::<T>(…)` for the stream's sample format.
macro_rules! for_format {
    ($format:expr, $build:ident ( $($argument:expr),* $(,)? )) => {
        match $format {
            SampleFormat::F32 => $build::<f32>($($argument),*),
            SampleFormat::F64 => $build::<f64>($($argument),*),
            SampleFormat::I16 => $build::<i16>($($argument),*),
            SampleFormat::I24 => $build::<cpal::I24>($($argument),*),
            SampleFormat::I32 => $build::<i32>($($argument),*),
            SampleFormat::U16 => $build::<u16>($($argument),*),
            SampleFormat::U8 => $build::<u8>($($argument),*),
            other => {
                return Err(PlayError::Device(format!("Unsupported sample format {other}.")));
            }
        }
    };
}

/// Opens the streams once, plays the clicks (about two seconds) and measures. Blocks.
pub fn probe(request: &ProbeRequest) -> Result<ProbeStart, PlayError> {
    let output = open(&request.output, false)?;
    let input = open(&request.input, true)?;
    let out_default = output
        .default_output_config()
        .map_err(failed("The output does not open"))?;
    let in_default = input
        .default_input_config()
        .map_err(failed("The input does not open"))?;
    for (what, channel, shown) in [
        ("Output", request.send, out_default.channels()),
        ("Input", request.back, in_default.channels()),
    ] {
        if channel == 0 || channel > shown {
            return Err(PlayError::Device(format!(
                "{what} {channel} is not available: the device shows {shown}."
            )));
        }
    }
    let rate = out_default.sample_rate();
    if in_default.sample_rate() != rate {
        return Err(PlayError::Device(format!(
            "Output and input run at {rate} and {} Hz. Set both to one rate.",
            in_default.sample_rate()
        )));
    }
    let mut out_config = out_default.config();
    let mut in_config = in_default.config();
    // As the monitor asks for them: the sound server's own buffers are large.
    for (id, config) in [
        (&request.output, &mut out_config),
        (&request.input, &mut in_config),
    ] {
        if id.starts_with("pulseaudio:") {
            config.buffer_size = cpal::BufferSize::Fixed(rate / 100);
        }
    }

    let level = 10.0_f32.powf(request.level_db.clamp(-60.0, -6.0) / 20.0);
    let shape = click();
    let gap = (rate as usize / 2).max(CLICK);
    let starts: Vec<usize> = (1..=CLICKS).map(|n| n.saturating_mul(gap)).collect();
    let mut sound = vec![0.0; gap.saturating_mul(CLICKS).saturating_add(CLICK)];
    for start in &starts {
        for (slot, sample) in sound.iter_mut().skip(*start).zip(&shape) {
            *slot = sample * level;
        }
    }
    let wanted = sound.len().saturating_add((rate as f32 * LONGEST) as usize);

    let ears = Ears {
        broken: Arc::default(),
        written: Arc::default(),
    };
    let (capture, mut reader) = capture::prepare(in_config.channels, request.back)?;
    let (out_times, out_heard) = sync_channel(TIMES);
    let (in_times, in_heard) = sync_channel(TIMES);
    let (lined_up, line) = sync_channel(1);
    let in_stream = for_format!(
        in_default.sample_format(),
        build_input(&input, in_config, capture, &ears, in_times)
    )
    .map_err(failed("The input does not open"))?;
    let channel = usize::from(request.send).saturating_sub(1);
    let out_stream = for_format!(
        out_default.sample_format(),
        build_output(
            &output,
            out_config,
            channel,
            sound,
            &ears,
            (out_times, lined_up)
        )
    )
    .map_err(failed("The output does not open"))?;
    in_stream
        .play()
        .map_err(failed("The input does not start"))?;
    out_stream
        .play()
        .map_err(failed("The output does not start"))?;
    // The input may run ahead of the output by as much as it takes to open.
    let heard = listen(&mut reader, wanted.saturating_add(rate as usize / 2), rate)?;
    drop((out_stream, in_stream));
    if ears.broken.load(Ordering::Relaxed) || reader.dropped() > 0 {
        return Err(PlayError::Device(
            "The streams dropped sound while measuring. Try again.".into(),
        ));
    }
    let (frame, arrived) = line
        .try_recv()
        .map_err(|_| PlayError::Device("The output never asked for sound.".into()))?;
    let base = signed(arrived).saturating_sub(signed(frame));
    let found = delays(&heard, &shape, &starts, base, rate)?;
    let times =
        |heard: Receiver<Time>| zero_time(&heard.try_iter().collect::<Vec<_>>(), rate.into());
    let (Some(&(first, gain)), Some(&(last, _))) = (found.first(), found.last()) else {
        return Err(not_heard());
    };
    let (Some(out_zero), Some(in_zero)) = (times(out_heard), times(in_heard)) else {
        return Err(PlayError::Device("The streams gave no times.".into()));
    };
    Ok(ProbeStart {
        rate,
        counted: first.saturating_sub(base),
        timed: (in_zero - out_zero).mul_add(f64::from(rate) / 1e9, first as f64),
        moved: last.saturating_sub(first),
        gain_db: 20.0 * (gain / level).max(1e-6).log10(),
    })
}

fn signed(frames: u64) -> i64 {
    i64::try_from(frames).unwrap_or(i64::MAX)
}

fn not_heard() -> PlayError {
    PlayError::Device(
        "The click did not come back. Check the cable, the channels and the input's gain.".into(),
    )
}

/// `frames` of input from the stream's first on.
fn listen(reader: &mut CaptureReader, frames: usize, rate: u32) -> Result<Vec<f32>, PlayError> {
    let mut heard = Vec::with_capacity(frames.saturating_add(crate::BLOCK));
    let seconds = frames as f32 / rate.max(1) as f32;
    let deadline = Instant::now() + Duration::from_secs_f32(seconds) + Duration::from_secs(3);
    while heard.len() < frames {
        while let Some(block) = reader.poll() {
            heard.extend_from_slice(&block);
        }
        if Instant::now() > deadline {
            return Err(PlayError::Device("The input delivers no sound.".into()));
        }
        // The ring holds 40 ms at the highest rate.
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(heard)
}

/// For every click its delay (input frame less output frame) and gain. `base` is the input
/// frame that had arrived at output frame 0: nothing sent can come back before it.
fn delays(
    heard: &[f32],
    shape: &[f32],
    starts: &[usize],
    base: i64,
    rate: u32,
) -> Result<Vec<(i64, f32)>, PlayError> {
    let room = (rate as f32 * LONGEST) as usize;
    starts
        .iter()
        .map(|&start| {
            let sent = i64::try_from(start).unwrap_or(i64::MAX);
            let from = usize::try_from(sent.saturating_add(base)).unwrap_or(0);
            let end = heard.len().min(from.saturating_add(room));
            let (at, gain) = heard
                .get(from..end)
                .and_then(|part| find(part, shape))
                .ok_or_else(not_heard)?;
            let at = i64::try_from(from.saturating_add(at)).unwrap_or(i64::MAX);
            Ok((at.saturating_sub(sent), gain))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound with `clicks` at a gain, and hum and hiss under them.
    fn room(clicks: &[usize], gain: f32) -> Vec<f32> {
        let mut heard: Vec<f32> = (0..60_000)
            .map(|i| 0.002 * (i as f32 * 0.0065).sin() + 0.0005 * (i as f32 * 1.7).sin())
            .collect();
        for &at in clicks {
            for (slot, sample) in heard.iter_mut().skip(at).zip(click()) {
                *slot += sample * gain;
            }
        }
        heard
    }

    #[test]
    fn a_click_is_found_on_its_frame_quiet_and_with_either_polarity() {
        for gain in [0.1, 0.01, -0.05] {
            let (at, heard) = find(&room(&[1234], gain), &click()).unwrap();
            assert_eq!(at, 1234);
            assert!((heard - gain.abs()).abs() < 0.002, "{heard}");
        }
    }

    #[test]
    fn silence_and_hum_are_no_click() {
        assert!(find(&vec![0.0; 4000], &click()).is_none());
        assert!(find(&room(&[], 0.0)[..4000], &click()).is_none());
        assert!(find(&[], &click()).is_none());
    }

    #[test]
    fn delays_are_counted_from_what_had_arrived() {
        // The input was 700 frames ahead when the output began; the cable takes 300.
        let starts = [10_000, 30_000];
        let heard = room(&[11_000, 31_002], 0.1);
        let found = delays(&heard, &click(), &starts, 700, 48_000).unwrap();
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [1000, 1002]);
        assert!(delays(&heard, &click(), &[50_000], 700, 48_000).is_err());
    }

    #[test]
    fn a_streams_start_is_the_middle_of_what_its_callbacks_say() {
        let exact = |frame: u64| 5e9 + frame as f64 * 1e9 / 48_000.0;
        let mut times: Vec<Time> = (0..99).map(|n| (n * 480, exact(n * 480))).collect();
        // One callback came late.
        times[50].1 += 9e6;
        let zero = zero_time(&times, 48_000.0).unwrap();
        assert!((zero - 5e9).abs() < 100.0, "{zero}");
        assert!(zero_time(&[], 48_000.0).is_none());
    }

    #[test]
    fn a_device_that_is_not_there_is_an_error_not_the_default() {
        let request = ProbeRequest {
            output: "pulseaudio:no-such-sink".into(),
            input: "pulseaudio:no-such-source".into(),
            send: 3,
            back: 2,
            level_db: -20.0,
        };
        assert!(probe(&request).is_err());
    }
}
