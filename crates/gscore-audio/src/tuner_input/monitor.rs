//! Optional dry input monitoring. Each unmute creates a new live reader.
//! Muting trips the callback's silence flag before the worker closes the output.

use super::{CaptureReader, Listener};
use crate::BLOCK;
use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const MUTED: u8 = 1;
const LOUD: u8 = 2;
const FAILED: u8 = 3;

/// Dropping this handle mutes playback. Input analysis continues independently.
#[derive(Debug)]
pub struct Monitor {
    state: Arc<AtomicU8>,
    error: Arc<OnceLock<String>>,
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
            LOUD => {
                Some("Muted after sustained loud input. Lower the input gain and use headphones.")
            }
            FAILED => Some(
                self.error
                    .get()
                    .map_or("Monitor stopped. Check the output device.", String::as_str),
            ),
            _ => None,
        }
    }
}

impl Listener {
    /// Start direct monitoring after the user acknowledges the feedback risk.
    /// No fallback to a different device when the chosen output is unavailable.
    pub fn monitor(&self, output: Option<String>, level: f32) -> Result<Monitor, String> {
        let (source, rate) = self.feed.get().ok_or("Wait for the input to start.")?;
        if !(0.0..=1.0).contains(&level) || level == 0.0 {
            return Err("Raise the monitor level in Audio I/O settings.".into());
        }
        let state = Arc::new(AtomicU8::new(0));
        let error = Arc::new(OnceLock::new());
        let report = Arc::clone(&error);
        let parts = Parts {
            state: Arc::clone(&state),
            stopped: Arc::clone(&self.stop),
            source: source.live(),
            rate: *rate,
            level,
            samples: [0.0; BLOCK],
            index: BLOCK,
            loud: 0,
        };
        let status = Arc::clone(&state);
        std::thread::Builder::new()
            .name("gscore-input-monitor".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    parts.play(output.as_deref())
                }))
                .unwrap_or_else(|_| Err("Monitor failed. Check the audio output.".into()));
                if let Err(message) = result {
                    let _ = report.set(message);
                    status.store(FAILED, Relaxed);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Monitor { state, error })
    }
}

struct Parts {
    source: CaptureReader,
    state: Arc<AtomicU8>,
    stopped: Arc<AtomicBool>,
    rate: u32,
    level: f32,
    samples: [f32; BLOCK],
    index: usize,
    loud: u32,
}

impl Parts {
    fn play(self, output: Option<&str>) -> Result<(), String> {
        let (device, missing) =
            crate::output_device::open_output(output).map_err(|e| e.to_string())?;
        if missing.is_some() {
            return Err("Selected output unavailable. Choose a connected output.".into());
        }
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        let supported = if default.sample_rate() == self.rate {
            default
        } else {
            device
                .supported_output_configs()
                .map_err(|e| e.to_string())?
                .take(512)
                .filter(|c| c.channels() == default.channels())
                .find_map(|c| c.try_with_sample_rate(self.rate))
                .ok_or("Select matching input and output sample rates for monitoring.")?
        };
        let state = Arc::clone(&self.state);
        let stopped = Arc::clone(&self.stopped);
        let mut cfg = supported.config();
        if !(1..=64).contains(&cfg.channels) {
            return Err("Invalid output channel count.".into());
        }
        if output.is_some_and(|id| id.starts_with("pulseaudio:")) {
            cfg.buffer_size = cpal::BufferSize::Fixed(cfg.sample_rate / 100);
        }
        let stream = match supported.sample_format() {
            SampleFormat::F32 => self.build::<f32>(&device, cfg),
            SampleFormat::F64 => self.build::<f64>(&device, cfg),
            SampleFormat::I16 => self.build::<i16>(&device, cfg),
            SampleFormat::I24 => self.build::<cpal::I24>(&device, cfg),
            SampleFormat::I32 => self.build::<i32>(&device, cfg),
            SampleFormat::U16 => self.build::<u16>(&device, cfg),
            SampleFormat::U8 => self.build::<u8>(&device, cfg),
            other => return Err(format!("Unsupported monitor output format {other}.")),
        }
        .map_err(|e| e.to_string())?;
        if state.load(Relaxed) == 0 && !stopped.load(Relaxed) {
            stream.play().map_err(|e| e.to_string())?;
        }
        while state.load(Relaxed) == 0 && !stopped.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    fn build<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: cpal::StreamConfig,
    ) -> Result<cpal::Stream, cpal::Error> {
        let failed = Arc::clone(&self.state);
        let channels = usize::from(config.channels);
        self.source = self.source.live();
        device.build_output_stream(
            config,
            move |data: &mut [T], _| {
                for frame in data.chunks_mut(channels.max(1)) {
                    frame.fill(T::from_sample(self.sample()));
                }
            },
            move |e| {
                if !matches!(
                    e.kind(),
                    cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::Xrun
                ) {
                    failed.store(FAILED, Relaxed);
                }
            },
            None,
        )
    }

    fn sample(&mut self) -> f32 {
        if self.state.load(Relaxed) != 0 || self.stopped.load(Relaxed) {
            return 0.0;
        }
        if self.index == BLOCK {
            self.samples = self.source.read();
            self.index = 0;
            // Trip after about 100 ms above -12 dB RMS. Decay across short
            // gaps so zero crossings and occasional underruns don't reset it.
            let power = self.samples.iter().map(|x| x * x).sum::<f32>() / BLOCK as f32;
            if power >= 0.0625 {
                self.loud = self.loud.saturating_add(BLOCK as u32);
            } else if power < 0.04 {
                self.loud = self.loud.saturating_sub(BLOCK as u32);
            }
            if self.loud >= self.rate / 10 {
                self.state.store(LOUD, Relaxed);
                return 0.0;
            }
        }
        let sample = self.samples.get(self.index).copied().unwrap_or_default();
        self.index = self.index.saturating_add(1);
        // Keep 12 dB headroom even at the maximum setting.
        sample * self.level * 0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_starts_live_and_mutes_without_affecting_the_tuner() {
        let (mut writer, mut tuner) = crate::capture::prepare(1, 1).unwrap();
        writer.push(&[0.4; BLOCK]).unwrap();
        let mut output = Parts {
            source: tuner.live(),
            state: Arc::new(AtomicU8::new(0)),
            stopped: Arc::new(AtomicBool::new(false)),
            rate: 48_000,
            level: 0.5,
            samples: [0.0; BLOCK],
            index: BLOCK,
            loud: 0,
        };
        let handle = Monitor {
            state: Arc::clone(&output.state),
            error: Arc::new(OnceLock::new()),
        };
        writer.push(&[0.2; BLOCK]).unwrap();
        assert_eq!(output.sample(), 0.025);
        assert_eq!(tuner.read(), [0.4; BLOCK]);
        assert_eq!(tuner.read(), [0.2; BLOCK]);
        drop(handle);
        assert_eq!(output.sample(), 0.0);
    }

    #[test]
    fn loud_signal_trips_and_stays_muted() {
        let (mut writer, source) = crate::capture::prepare(1, 1).unwrap();
        writer.push(&[0.9; 8192]).unwrap();
        let mut output = Parts {
            source,
            state: Arc::new(AtomicU8::new(0)),
            stopped: Arc::new(AtomicBool::new(false)),
            rate: 48_000,
            level: 1.0,
            samples: [0.0; BLOCK],
            index: BLOCK,
            loud: 0,
        };
        for _ in 0..4800 {
            assert!(output.sample().abs() <= 0.25);
        }
        assert_eq!(output.state.load(Relaxed), LOUD);
        assert_eq!(output.sample(), 0.0);
    }
}
