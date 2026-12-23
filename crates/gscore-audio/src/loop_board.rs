//! The hardware loops of one player (M32): what the app and the player's own thread share.
//!
//! The app says which channels each loop uses and builds chains with [`LoopBoard::source`],
//! also before the device is open. The player's thread opens the streams and the loops with
//! them ([`LoopBoard::open`]). Nothing here runs on the audio thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use gscore_guitar::{ExternalBlock, ExternalSource};
use gscore_play::PlayError;

use crate::hardware_loop::{
    HardwareLoop, LoopInput, LoopLevels, LoopMode, LoopOutput, LoopRoute, LoopUser, MeasuredDelay,
};
use crate::interface::Interface;
use crate::loop_probe::for_format;

/// Loops playing at a time.
pub const LOOPS: usize = 4;
/// The loop that measures: apart from the others, so no chain plays into it.
const MEASURE: usize = LOOPS;
/// How long a measurement may take (it needs about three seconds).
const PATIENCE: Duration = Duration::from_secs(10);

/// How far the streams are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BoardStatus {
    /// The device is not open yet.
    #[default]
    Closed,
    Open {
        rate: u32,
    },
    /// No loop can run; the reason for the user.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    route: Option<LoopRoute>,
    delay_ms: f32,
}

#[derive(Debug, Default)]
struct State {
    status: BoardStatus,
    /// Empty until the device is open.
    loops: Vec<HardwareLoop>,
    channels: (u16, u16),
    places: [Option<Place>; LOOPS],
    /// Why nothing comes back, though the outputs work.
    no_input: Option<String>,
    measured: Option<Result<MeasuredDelay, String>>,
}

/// See the module's comment.
#[derive(Debug, Default)]
pub struct LoopBoard {
    state: Mutex<State>,
    measuring: AtomicBool,
    /// The input stream broke.
    broken: Arc<AtomicBool>,
}

fn frames(ms: f32, rate: u32) -> u32 {
    if ms.is_finite() {
        (f64::from(ms.clamp(0.0, 1000.0)) * f64::from(rate) / 1000.0).round() as u32
    } else {
        0
    }
}

impl State {
    /// Hands loop `index` its channels and delay, if it is open.
    fn apply(&self, index: usize) {
        let (Some(hardware), BoardStatus::Open { rate }) = (self.loops.get(index), &self.status)
        else {
            return;
        };
        let place = self.places.get(index).copied().flatten();
        let (outputs, inputs) = self.channels;
        hardware.set_route(
            place
                .and_then(|place| place.route)
                .filter(|route| route.check(outputs, inputs).is_ok()),
        );
        hardware.set_interface_delay(frames(place.map_or(0.0, |place| place.delay_ms), *rate));
    }
}

impl LoopBoard {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> BoardStatus {
        self.state().status.clone()
    }

    /// Why nothing comes back, if the input is missing or broke.
    pub fn no_input(&self) -> Option<String> {
        if self.broken.load(Ordering::Relaxed) {
            return Some("The interface's input stopped.".to_owned());
        }
        self.state().no_input.clone()
    }

    /// The channels of loop `index` and the delay outside the app, heard at once.
    pub fn set(&self, index: usize, route: Option<LoopRoute>, delay_ms: f32) {
        let place = Some(Place { route, delay_ms });
        let mut state = self.state();
        if let Some(slot) = state.places.get_mut(index)
            && *slot != place
        {
            *slot = place;
            state.apply(index);
        }
    }

    /// Why `route` cannot run on the open interface.
    pub fn problem(&self, route: LoopRoute) -> Option<String> {
        let state = self.state();
        let (outputs, inputs) = state.channels;
        matches!(state.status, BoardStatus::Open { .. })
            .then(|| route.check(outputs, inputs).err())
            .flatten()
    }

    /// Whether loop `index` hears nothing from its input.
    pub fn is_down(&self, index: usize) -> bool {
        self.state()
            .loops
            .get(index)
            .is_none_or(HardwareLoop::is_down)
    }

    /// Loop `index` as a block of a chain. It is asked for its instance when the player
    /// prepares the chain, after the streams are open.
    pub fn source(
        self: &Arc<Self>,
        index: usize,
        mode: LoopMode,
        levels: Arc<LoopLevels>,
    ) -> Arc<dyn ExternalSource> {
        Arc::new(BoardSource {
            key: format!("loop board {:p} {index} {mode:?}", Arc::as_ptr(self)),
            board: Arc::clone(self),
            index,
            mode,
            levels,
        })
    }

    /// Measures the delay of `route` with a few quiet clicks, on a thread of its own; the
    /// result comes with [`Self::take_measured`].
    pub fn measure(self: &Arc<Self>, route: LoopRoute) -> Result<(), String> {
        if let Some(problem) = self.no_input().or_else(|| self.problem(route)) {
            return Err(problem);
        }
        let hardware = self.state().loops.get(MEASURE).cloned();
        let hardware = hardware.ok_or("The interface is not open.")?;
        if self.measuring.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let board = Arc::clone(self);
        let run = move || {
            hardware.set_route(Some(route));
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wait_for_clicks(&hardware)
            }))
            .unwrap_or_else(|_| Err("The measurement failed.".to_owned()));
            hardware.set_route(None);
            board.state().measured = Some(found);
            board.measuring.store(false, Ordering::Release);
        };
        std::thread::Builder::new()
            .name("gscore-loop-measure".to_owned())
            .spawn(run)
            .map(|_| ())
            .map_err(|error| {
                self.measuring.store(false, Ordering::Release);
                format!("Cannot measure: {error}")
            })
    }

    /// The last measurement's result, once.
    pub fn take_measured(&self) -> Option<Result<MeasuredDelay, String>> {
        self.state().measured.take()
    }

    /// Opens the loops for an output of `interface` running at `rate`, and its input. Returns
    /// the ends for the engine and the input's stream, to be kept while they play.
    pub(crate) fn open(
        &self,
        interface: Result<Interface, PlayError>,
        rate: u32,
        channels: u16,
    ) -> (Vec<LoopOutput>, Option<cpal::Stream>) {
        let interface = match interface {
            Ok(interface) if channels > 2 => interface,
            Ok(_) => {
                self.fail("The interface shows only the outputs of the main mix.");
                return (Vec::new(), None);
            }
            Err(PlayError::Device(reason)) => {
                self.fail(&reason);
                return (Vec::new(), None);
            }
            Err(error) => {
                self.fail(&error.to_string());
                return (Vec::new(), None);
            }
        };
        // Four callbacks of 10 ms: one of each direction, and room for one that is late.
        let ends = HardwareLoop::group(rate, rate / 25, LOOPS.saturating_add(1));
        let (mut loops, mut outputs, mut inputs) = (Vec::new(), Vec::new(), Vec::new());
        for (hardware, output, input) in ends {
            loops.push(hardware);
            outputs.push(output);
            inputs.push(input);
        }
        let opened = match &interface.input {
            None => Err("No input of this interface was found.".to_owned()),
            Some((id, shown)) => open_input(id, *shown, rate, inputs, &self.broken)
                .map_err(|error| format!("The interface's input does not open: {error}")),
        };
        let mut state = self.state();
        let (stream, back) = match opened {
            Ok((stream, back)) => (Some(stream), back),
            Err(reason) => {
                log::warn!(target: "gscore_audio::output", "hardware loops: {reason}");
                state.no_input = Some(reason);
                (None, 0)
            }
        };
        state.loops = loops;
        state.channels = (channels, back);
        state.status = BoardStatus::Open { rate };
        for index in 0..LOOPS {
            state.apply(index);
        }
        (outputs, stream)
    }

    pub(crate) fn fail(&self, reason: &str) {
        log::warn!(target: "gscore_audio::output", "hardware loops: {reason}");
        self.state().status = BoardStatus::Failed(reason.to_owned());
    }
}

/// Plays the clicks and waits for the result.
fn wait_for_clicks(hardware: &HardwareLoop) -> Result<MeasuredDelay, String> {
    let mut running = hardware
        .measure()
        .ok_or("A measurement is running already.")?;
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = running.poll() {
            return found;
        }
        if Instant::now() > deadline {
            return Err("The interface plays no sound.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The input `id` at `rate`, feeding `ends`; the stream and its channels.
fn open_input(
    id: &str,
    shown: u16,
    rate: u32,
    ends: Vec<LoopInput>,
    broken: &Arc<AtomicBool>,
) -> Result<(cpal::Stream, u16), PlayError> {
    let failed = |e: cpal::Error| PlayError::Device(e.to_string());
    let device = crate::loop_probe::open(id, true)?;
    let default = device.default_input_config().map_err(failed)?;
    let supported = if default.sample_rate() == rate {
        default
    } else {
        let format = default.sample_format();
        let width = default.channels();
        device
            .supported_input_configs()
            .map_err(failed)?
            .filter(|range| range.sample_format() == format && range.channels() == width)
            .find_map(|range| range.try_with_sample_rate(rate))
            .ok_or_else(|| {
                PlayError::Device(format!(
                    "it runs at {} Hz and the output at {rate} Hz. Set both to one rate.",
                    default.sample_rate()
                ))
            })?
    };
    let mut config = supported.config();
    config.buffer_size = buffer(id, rate);
    config.channels = crate::interface::stream_width(id, shown).ok_or_else(names)?;
    let stream = for_format!(
        supported.sample_format(),
        build_input(&device, config, ends, broken)
    )
    .map_err(failed)?;
    stream.play().map_err(failed)?;
    Ok((stream, shown))
}

/// The channels cannot be told apart by their names.
fn names() -> PlayError {
    PlayError::Device(
        "its channels have loudspeaker names. Choose the interface's Pro Audio profile in the \
         system's sound settings."
            .into(),
    )
}

/// The buffer the streams of a loop ask for: a sound server's own are large, and what they
/// add is delay.
pub(crate) fn buffer(id: &str, rate: u32) -> cpal::BufferSize {
    if id.starts_with("pulseaudio:") {
        cpal::BufferSize::Fixed(rate / 100)
    } else {
        cpal::BufferSize::Default
    }
}

fn build_input<T: SizedSample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut ends: Vec<LoopInput>,
    broken: &Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let width = usize::from(config.channels).max(1);
    let broken = Arc::clone(broken);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            for end in &mut ends {
                end.push(data, width, |sample| <f32 as Sample>::from_sample(sample));
            }
        },
        move |error| {
            if !matches!(
                error.kind(),
                cpal::ErrorKind::Xrun
                    | cpal::ErrorKind::RealtimeDenied
                    | cpal::ErrorKind::DeviceChanged
            ) {
                broken.store(true, Ordering::Relaxed);
            }
        },
        None,
    )
}

/// A loop of a board, found when the chain is prepared.
struct BoardSource {
    key: String,
    board: Arc<LoopBoard>,
    index: usize,
    mode: LoopMode,
    levels: Arc<LoopLevels>,
}

impl ExternalSource for BoardSource {
    fn key(&self) -> &str {
        &self.key
    }

    /// The app gives a loop to one track at a time; the track that had it before may still
    /// hold its chain for a moment. So both are one user, and the newest one plays.
    fn instance(&self, sample_rate: u32) -> Option<Box<dyn ExternalBlock>> {
        let hardware = self.board.state().loops.get(self.index).cloned()?;
        hardware
            .source(LoopUser(0), self.mode, Arc::clone(&self.levels))
            .instance(sample_rate)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::hardware_loop::LoopChannels;

    const ROUTE: LoopRoute = LoopRoute {
        send: LoopChannels::Mono(3),
        back: Some(LoopChannels::Mono(2)),
    };

    fn box_without_input() -> Result<Interface, PlayError> {
        Ok(Interface {
            id: "test:box".into(),
            name: "Box".into(),
            outputs: 4,
            input: None,
        })
    }

    #[test]
    fn a_board_that_is_not_open_lets_the_sound_pass() {
        let board = Arc::new(LoopBoard::default());
        board.set(0, Some(ROUTE), 70.0);
        let source = board.source(0, LoopMode::Return, Arc::default());
        assert!(source.instance(48_000).is_none());
        assert!(board.measure(ROUTE).is_err());
        assert!(board.is_down(0));
    }

    #[test]
    fn an_interface_without_an_input_still_sends() {
        let board = Arc::new(LoopBoard::default());
        let (outputs, stream) = board.open(box_without_input(), 48_000, 4);
        assert_eq!(outputs.len(), LOOPS + 1);
        assert!(stream.is_none());
        assert_eq!(board.status(), BoardStatus::Open { rate: 48_000 });
        assert!(board.no_input().is_some());
        assert!(board.measure(ROUTE).is_err());
        assert!(
            board
                .source(0, LoopMode::SendOnly, Arc::default())
                .instance(48_000)
                .is_some()
        );
    }

    #[test]
    fn two_outputs_are_no_loop() {
        let board = LoopBoard::default();
        let (outputs, _) = board.open(box_without_input(), 48_000, 2);
        assert!(outputs.is_empty());
        assert!(matches!(board.status(), BoardStatus::Failed(_)));
    }

    #[test]
    fn a_delay_in_milliseconds_becomes_frames() {
        assert_eq!(frames(70.625, 48_000), 3390);
        assert_eq!(frames(-5.0, 48_000), 0);
        assert_eq!(frames(f32::NAN, 48_000), 0);
    }
}
