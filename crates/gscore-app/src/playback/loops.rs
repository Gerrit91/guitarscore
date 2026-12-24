//! The Send blocks that play through a hardware effect (M32): which loop each gets, and the
//! measurement of a loop's delay. The loops themselves are `gscore_audio::loop_board`'s.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gscore_audio::hardware_loop::{LoopChannels, LoopLevels, LoopMode, LoopRoute};
use gscore_audio::loop_board::{BoardStatus, LOOPS, LoopBoard};
use gscore_guitar::{BlockKind, External};

use super::Playback;
use crate::chain_settings::{ExternalMode, ExternalSend, Tone};
use crate::hardware_loops::{HardwareLoops, LoopChannelSettings, LoopState, LoopView};

/// What a Send block got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The board's loop with this number.
    Loop(usize),
    /// Channels are missing, or were chosen on another interface.
    Incomplete,
    /// This song track has the channels.
    Taken(usize),
    /// Every loop is in use.
    Full,
}

/// A Send block that wants a loop: the engine key of its track or sound, the song track it
/// belongs to, and its settings.
struct Wanted {
    key: usize,
    song_track: usize,
    send: ExternalSend,
}

#[derive(Debug, Clone, PartialEq)]
struct Placed {
    id: String,
    place: Place,
    route: Option<LoopRoute>,
    returns: bool,
}

#[derive(Debug)]
struct Measuring {
    id: String,
    route: LoopRoute,
    asked: bool,
}

/// A measured delay: milliseconds, and the sample rate it was measured at.
pub(crate) type LoopDelay = (f32, u32);

#[derive(Debug, Default)]
pub(super) struct Loops {
    settings: HardwareLoops,
    /// By engine key.
    placed: BTreeMap<usize, Placed>,
    /// The loop, and whether it returns, that each track's running chain was made with.
    sent: BTreeMap<usize, (usize, bool)>,
    levels: [Arc<LoopLevels>; LOOPS],
    /// The running player's loops, if it was started with any.
    pub(super) board: Option<Arc<LoopBoard>>,
    measuring: Option<Measuring>,
    failed: Option<(String, String)>,
}

fn channels(list: &[u16]) -> Option<LoopChannels> {
    match list {
        [only] => Some(LoopChannels::Mono(*only)),
        [left, right] => Some(LoopChannels::Stereo(*left, *right)),
        _ => None,
    }
}

/// The route `settings` give on the interface `device`; `None` while something is missing.
fn route(
    settings: Option<&LoopChannelSettings>,
    device: Option<&str>,
    returns: bool,
) -> Option<LoopRoute> {
    let settings =
        settings.filter(|loops| device.is_some() && loops.device.as_deref() == device)?;
    let back = channels(&settings.back);
    (back.is_some() || !returns).then_some(LoopRoute {
        send: channels(&settings.send)?,
        back: back.filter(|_| returns),
    })
}

fn numbers(side: Option<LoopChannels>) -> Vec<u16> {
    match side {
        None => Vec::new(),
        Some(LoopChannels::Mono(only)) => vec![only],
        Some(LoopChannels::Stereo(left, right)) => vec![left, right],
    }
}

/// Whether two routes share a socket.
fn meet(a: LoopRoute, b: LoopRoute) -> bool {
    let share = |a: Option<LoopChannels>, b: Option<LoopChannels>| {
        let b = numbers(b);
        numbers(a).iter().any(|channel| b.contains(channel))
    };
    share(Some(a.send), Some(b.send)) || share(a.back, b.back)
}

/// Gives each block a loop, in the order of the tracks: channels have one user at a time. A
/// block keeps the loop it had.
fn assign(
    wanted: &[Wanted],
    settings: &HardwareLoops,
    device: Option<&str>,
    before: &BTreeMap<usize, Placed>,
) -> BTreeMap<usize, Placed> {
    let mut placed: BTreeMap<usize, Placed> = BTreeMap::new();
    let kept: BTreeSet<usize> = wanted
        .iter()
        .filter_map(|want| match before.get(&want.key)?.place {
            Place::Loop(index) => Some(index),
            _ => None,
        })
        .collect();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut users: Vec<(LoopRoute, usize)> = Vec::new();
    for want in wanted {
        let returns = want.send.mode != ExternalMode::SendOnly;
        let route = route(settings.get(&want.send.id), device, returns);
        let place = match route {
            None => Place::Incomplete,
            Some(route) => match users.iter().find(|(other, _)| meet(*other, route)) {
                Some((_, track)) => Place::Taken(*track),
                None => {
                    let had = match before.get(&want.key).map(|placed| placed.place) {
                        Some(Place::Loop(index)) if !used.contains(&index) => Some(index),
                        _ => None,
                    };
                    let free = |skip: &BTreeSet<usize>| {
                        (0..LOOPS).find(|index| !used.contains(index) && !skip.contains(index))
                    };
                    match had
                        .or_else(|| free(&kept))
                        .or_else(|| free(&BTreeSet::new()))
                    {
                        Some(index) => {
                            used.insert(index);
                            users.push((route, want.song_track));
                            Place::Loop(index)
                        }
                        None => Place::Full,
                    }
                }
            },
        };
        placed.insert(
            want.key,
            Placed {
                id: want.send.id.clone(),
                place,
                route,
                returns,
            },
        );
    }
    placed
}

/// The external Send block of `chain` that plays (a bypassed one leaves its loop free).
fn external(chain: &crate::chain_settings::ChainSetting) -> Option<&ExternalSend> {
    chain
        .blocks
        .iter()
        .find(|block| block.is_external() && !block.bypass)
        .and_then(|block| block.external.as_deref())
}

fn linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

impl Playback {
    /// This computer's channels and delays, heard at once. A player that runs without loops
    /// stops when one is needed: the next play opens the interface's input too.
    pub(crate) fn set_hardware_loops(&mut self, settings: &HardwareLoops) {
        if self.loops.settings == *settings {
            return;
        }
        self.loops.settings = settings.clone();
        self.open_loops();
        self.send_tones();
    }

    /// Whether the open song plays through a loop on the chosen interface.
    fn loops_needed(&self) -> bool {
        let device = self.output_device.as_deref();
        let plays = |tone: &Tone| {
            external(&tone.chain).is_some_and(|send| {
                let returns = send.mode != ExternalMode::SendOnly;
                route(self.loops.settings.get(&send.id), device, returns).is_some()
            })
        };
        self.loops.measuring.is_some()
            || self.tones.values().any(plays)
            || self.lane_tones.values().any(plays)
    }

    /// Restarts a player that runs without the loops the song needs.
    pub(super) fn open_loops(&mut self) {
        if self.synth_running() && self.loops.board.is_none() && self.loops_needed() {
            self.restart_synth();
        }
    }

    /// The board for a player about to start.
    pub(super) fn new_loop_board(&mut self) -> Option<Arc<LoopBoard>> {
        self.loops.board = self.loops_needed().then(Arc::default);
        self.loops.board.clone()
    }

    pub(super) fn forget_sent_loops(&mut self) {
        self.loops.sent.clear();
    }

    /// Works out who has which loop, and hands the board their channels and levels.
    pub(super) fn place_loops(&mut self) {
        let mut wanted = Vec::new();
        for target in &self.tone_targets {
            if let Some(send) = external(&self.wanted_tone(target).chain) {
                wanted.push(Wanted {
                    key: target.track,
                    song_track: target.song_track,
                    send: send.sanitized(),
                });
            }
        }
        let loops = &mut self.loops;
        loops.placed = assign(
            &wanted,
            &loops.settings,
            self.output_device.as_deref(),
            &loops.placed,
        );
        for want in &wanted {
            let Some(placed) = loops.placed.get(&want.key) else {
                continue;
            };
            let Place::Loop(index) = placed.place else {
                continue;
            };
            if let Some(levels) = loops.levels.get(index) {
                levels.set(linear(want.send.send_db), linear(want.send.return_db));
            }
            if let Some(board) = &loops.board {
                let delay = loops
                    .settings
                    .get(&want.send.id)
                    .map_or(0.0, |settings| settings.delay_ms);
                board.set(index, placed.route, delay);
            }
        }
    }

    fn placed_loop(&self, key: usize) -> Option<(usize, bool)> {
        let placed = self.loops.placed.get(&key)?;
        match placed.place {
            Place::Loop(index) => Some((index, placed.returns)),
            _ => None,
        }
    }

    /// Whether the chain `key` runs has the loop it should have.
    pub(super) fn loop_is_sent(&self, key: usize) -> bool {
        self.loops.sent.get(&key).copied() == self.placed_loop(key)
    }

    pub(super) fn note_loop_sent(&mut self, key: usize) {
        match self.placed_loop(key) {
            Some(placed) => self.loops.sent.insert(key, placed),
            None => self.loops.sent.remove(&key),
        };
    }

    /// The engine's block for the external Send in the chain of `key`; `None`: the sound
    /// passes.
    pub(super) fn loop_block(&self, key: usize) -> Option<BlockKind> {
        let (index, returns) = self.placed_loop(key)?;
        let mode = if returns {
            LoopMode::Return
        } else {
            LoopMode::SendOnly
        };
        let levels = Arc::clone(self.loops.levels.get(index)?);
        let source = self.loops.board.as_ref()?.source(index, mode, levels);
        Some(BlockKind::External(External(source)))
    }

    /// How the loop of the Send block `id` does, for its editor; `returns`: not send only.
    pub(crate) fn loop_view(&self, id: &str, returns: bool) -> LoopView {
        let status = self.loops.board.as_ref().map(|board| board.status());
        LoopView {
            state: self.loop_state(id, returns, status.as_ref()),
            measuring: self
                .loops
                .measuring
                .as_ref()
                .is_some_and(|measuring| measuring.id == id),
            failed: self
                .loops
                .failed
                .as_ref()
                .filter(|(failed, _)| failed == id)
                .map(|(_, reason)| reason.clone()),
            rate: match status {
                Some(BoardStatus::Open { rate }) => Some(rate),
                _ => None,
            },
        }
    }

    fn loop_state(&self, id: &str, returns: bool, status: Option<&BoardStatus>) -> LoopState {
        let Some(placed) = self.loops.placed.values().find(|placed| placed.id == id) else {
            // Nothing was played yet, or the block is bypassed.
            let device = self.output_device.as_deref();
            return match route(self.loops.settings.get(id), device, returns) {
                Some(_) => LoopState::Waiting,
                None => LoopState::Incomplete,
            };
        };
        let index = match placed.place {
            Place::Incomplete => return LoopState::Incomplete,
            Place::Taken(track) => return LoopState::Taken(track),
            Place::Full => return LoopState::Full(LOOPS),
            Place::Loop(index) => index,
        };
        let Some(board) = &self.loops.board else {
            return LoopState::Waiting;
        };
        match status {
            Some(BoardStatus::Failed(reason)) => return LoopState::Problem(reason.clone()),
            Some(BoardStatus::Open { .. }) => {}
            Some(BoardStatus::Closed) | None => return LoopState::Waiting,
        }
        let problem = placed
            .route
            .and_then(|route| board.problem(route))
            .or_else(|| placed.returns.then(|| board.no_input()).flatten());
        if let Some(problem) = problem {
            LoopState::Problem(problem)
        } else if placed.returns
            && self.state() == gscore_play::PlayState::Playing
            && board.is_down(index)
        {
            LoopState::NothingBack
        } else {
            LoopState::Running
        }
    }

    /// Stops playback and measures the delay of the loop `id` with a few quiet clicks. The
    /// result comes with [`Self::poll_loop_delay`].
    pub(crate) fn measure_loop(&mut self, id: &str) -> Result<(), String> {
        self.loops.failed = None;
        let device = self.output_device.as_deref();
        let Some(route) = route(self.loops.settings.get(id), device, true) else {
            return Err("Choose the effect's output and input first.".to_owned());
        };
        let _ = self.stop();
        self.loops.measuring = Some(Measuring {
            id: id.to_owned(),
            route,
            asked: false,
        });
        self.open_loops();
        let connected = self.connect();
        if connected.is_err() {
            self.loops.measuring = None;
        }
        connected
    }

    /// Notes why a measurement failed, for the editor of the loop `id`.
    pub(crate) fn loop_failed(&mut self, id: String, reason: String) {
        self.loops.failed = Some((id, reason));
    }

    pub(crate) fn is_measuring_loop(&self) -> bool {
        self.loops.measuring.is_some()
    }

    /// Moves a measurement on; its loop and result when it is done.
    pub(crate) fn poll_loop_delay(&mut self) -> Option<(String, Result<LoopDelay, String>)> {
        let step = self.measure_step()?;
        let measuring = self.loops.measuring.take()?;
        Some((measuring.id, step))
    }

    fn measure_step(&mut self) -> Option<Result<LoopDelay, String>> {
        self.loops.measuring.as_ref()?;
        if let Some(error) = self.error() {
            return Some(Err(error));
        }
        if self.is_loading() {
            return None;
        }
        let Some(board) = self.loops.board.clone().filter(|_| self.synth_running()) else {
            return Some(Err(
                "A hardware effect needs the built-in synthesizer.".to_owned()
            ));
        };
        let measuring = self.loops.measuring.as_mut()?;
        if measuring.asked {
            return board.take_measured().map(|found| {
                found.map(|found| {
                    let ms = f64::from(found.frames) * 1000.0 / f64::from(found.rate.max(1));
                    (ms as f32, found.rate)
                })
            });
        }
        match board.status() {
            BoardStatus::Failed(reason) => return Some(Err(reason)),
            BoardStatus::Closed => return Some(Err("The interface is not open.".to_owned())),
            BoardStatus::Open { .. } => {}
        }
        measuring.asked = true;
        board.measure(measuring.route).err().map(Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: Option<&str> = Some("test:box");

    fn wanted(key: usize, id: &str, mode: ExternalMode) -> Wanted {
        Wanted {
            key,
            song_track: key,
            send: ExternalSend {
                mode,
                ..ExternalSend::new(id.to_owned())
            },
        }
    }

    fn patched(send: &[u16], back: &[u16]) -> LoopChannelSettings {
        LoopChannelSettings {
            device: DEVICE.map(str::to_owned),
            send: send.to_vec(),
            back: back.to_vec(),
            ..LoopChannelSettings::default()
        }
    }

    fn places(
        wanted: &[Wanted],
        settings: &HardwareLoops,
        before: &BTreeMap<usize, Placed>,
    ) -> Vec<Place> {
        assign(wanted, settings, DEVICE, before)
            .values()
            .map(|placed| placed.place)
            .collect()
    }

    #[test]
    fn channels_have_one_user_and_the_next_one_learns_who() {
        let settings: HardwareLoops = [
            ("a".to_owned(), patched(&[3, 4], &[1])),
            ("b".to_owned(), patched(&[4], &[2])),
            ("c".to_owned(), patched(&[5], &[2])),
        ]
        .into();
        let all = [
            wanted(0, "a", ExternalMode::Insert),
            wanted(1, "b", ExternalMode::Insert),
            wanted(2, "c", ExternalMode::Parallel),
        ];
        assert_eq!(
            places(&all, &settings, &BTreeMap::new()),
            [Place::Loop(0), Place::Taken(0), Place::Loop(1)]
        );
        // Without the first the second plays, and the third keeps its loop.
        let before = assign(&all, &settings, DEVICE, &BTreeMap::new());
        let [_, rest @ ..] = all;
        assert_eq!(
            places(&rest, &settings, &before),
            [Place::Loop(0), Place::Taken(1)]
        );
    }

    #[test]
    fn a_block_keeps_its_loop_when_another_one_comes_before_it() {
        let settings: HardwareLoops = [
            ("a".to_owned(), patched(&[3], &[1])),
            ("b".to_owned(), patched(&[4], &[2])),
        ]
        .into();
        let second = [wanted(1, "b", ExternalMode::Insert)];
        let before = assign(&second, &settings, DEVICE, &BTreeMap::new());
        let both = [
            wanted(0, "a", ExternalMode::Insert),
            wanted(1, "b", ExternalMode::Insert),
        ];
        assert_eq!(
            places(&both, &settings, &before),
            [Place::Loop(1), Place::Loop(0)]
        );
    }

    #[test]
    fn missing_channels_and_another_interface_leave_the_loop_off() {
        let settings: HardwareLoops = [("a".to_owned(), patched(&[3], &[]))].into();
        let off = |mode, id: &str, device| {
            assign(&[wanted(0, id, mode)], &settings, device, &BTreeMap::new())
                .remove(&0)
                .map(|placed| placed.place)
        };
        let insert = ExternalMode::Insert;
        let only = ExternalMode::SendOnly;
        assert_eq!(off(insert, "a", DEVICE), Some(Place::Incomplete));
        assert_eq!(off(only, "a", DEVICE), Some(Place::Loop(0)));
        assert_eq!(off(only, "a", Some("test:other")), Some(Place::Incomplete));
        assert_eq!(off(only, "a", None), Some(Place::Incomplete));
        // Somebody else's song: this computer knows nothing of its loop.
        assert_eq!(off(only, "foreign", DEVICE), Some(Place::Incomplete));
    }

    #[test]
    fn measuring_needs_both_channels() {
        let mut playback = Playback::default();
        assert!(playback.measure_loop("a").is_err());
        assert!(!playback.is_measuring_loop());
    }
}
