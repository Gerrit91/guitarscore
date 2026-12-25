//! A plugin as a block of a sound chain (M24, native builds only): [`PluginSource`] is the
//! chain's [`ExternalSource`], starting one plugin host process for each chain it is placed
//! in ([`gscore_plugin::remote`]); [`PluginControl`] is what the app keeps to change the
//! plugin's parameters while it plays and to hear back how it is doing.
//!
//! The same source plays a plugin instrument ([`PluginSource::instrument`]): a track's
//! sound source, fed its notes ([`crate::InstrumentSource`]).
//!
//! A plugin that crashes or hangs takes only its host process down: its place then passes
//! the sound unchanged, and the control says why. Making the chain again restarts it.

use std::hash::Hasher as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gscore_guitar::{ExternalBlock, ExternalSource};
use gscore_plugin::AudioConfig;
use gscore_plugin::remote::{RemoteEffect, Status};

/// The app's side of a plugin block: parameter values to play with, and what the plugin
/// reported. Shared by every chain the block is placed in.
#[derive(Debug, Default)]
pub struct PluginControl {
    /// The parameters set away from the plugin's saved settings: (id, value).
    values: Mutex<Vec<(u32, f64)>>,
    /// Bumped on every change of `values`, so the audio thread looks only then.
    version: AtomicU64,
    /// Why the plugin could not be started (the place then plays the sound unchanged).
    error: Mutex<Option<String>>,
    /// The hosts running it, for why one stopped.
    hosts: Mutex<Vec<Status>>,
    /// Frames its sound comes out late (its own latency and its host's).
    latency: AtomicU32,
}

impl PluginControl {
    /// A control with these parameter values.
    pub fn new(values: Vec<(u32, f64)>) -> Self {
        Self {
            values: Mutex::new(values),
            ..Self::default()
        }
    }

    /// Plays with `values` from the next block on (every instance of the block).
    pub fn set_values(&self, values: &[(u32, f64)]) {
        let mut held = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        if held.as_slice() != values {
            held.clear();
            held.extend_from_slice(values);
            self.version.fetch_add(1, Ordering::Release);
        }
    }

    /// Why the plugin does not play: it could not start, or it crashed or hung.
    pub fn problem(&self) -> Option<String> {
        if let Some(failure) = self
            .hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find_map(Status::failure)
        {
            return Some(failure);
        }
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Frames its sound comes out late (0 until it has started).
    pub fn latency(&self) -> u32 {
        self.latency.load(Ordering::Acquire)
    }

    /// The host that plays the plugin now (the latest still running).
    fn live(&self) -> Option<Status> {
        self.hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .find(|status| status.alive())
            .cloned()
    }

    /// Whether a host plays the plugin now (its editor can open).
    pub fn running(&self) -> bool {
        self.live().is_some()
    }

    /// Opens the plugin's own editor in a floating window, above the app's native window
    /// `parent` when given. False while no host plays it (plugins off, not started yet, or
    /// stopped).
    pub fn open_editor(&self, title: &str, scale: f64, parent: Option<u64>) -> bool {
        match self.live() {
            Some(status) => {
                status.open_editor(title, scale, parent);
                true
            }
            None => false,
        }
    }

    /// Closes the editor.
    pub fn close_editor(&self) {
        if let Some(status) = self.live() {
            status.close_editor();
        }
    }

    /// Whether the editor is open, or why it could not open.
    pub fn editor(&self) -> Result<bool, String> {
        self.live().map_or(Ok(false), |status| status.editor())
    }

    /// Asks the host that plays the plugin for its settings now (they come in
    /// [`Self::take_state`]): the request to wait on, if a host plays it.
    pub fn request_state(&self) -> Option<StateRequest> {
        let status = self.live()?;
        let ticket = status.request_state();
        Some(StateRequest { status, ticket })
    }

    /// Settings the plugin sent and the app has not taken yet.
    pub fn take_state(&self) -> Option<Vec<u8>> {
        self.hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .find_map(Status::take_state)
    }
}

/// Settings asked for with [`PluginControl::request_state`].
#[derive(Debug)]
pub struct StateRequest {
    status: Status,
    ticket: u64,
}

impl StateRequest {
    /// Whether they came (or will not: the host stopped).
    pub fn answered(&self) -> bool {
        self.status.state_answered(self.ticket)
    }
}

/// A plugin and its saved settings, as a chain block.
pub struct PluginSource {
    key: String,
    library: PathBuf,
    id: String,
    state: Vec<u8>,
    control: Arc<PluginControl>,
}

impl std::fmt::Debug for PluginSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginSource")
            .field("key", &self.key)
            .finish()
    }
}

impl PluginSource {
    /// Plugin `id` of the library at `library`, started with the settings `state` (empty:
    /// its defaults), playing with the parameter values `control` holds.
    pub fn new(library: &Path, id: &str, state: Vec<u8>, control: Arc<PluginControl>) -> Self {
        Self::made(library, id, state, control, "")
    }

    /// Plugin `id` of `library` as a track's instrument (see [`crate::InstrumentSource`]),
    /// started with the settings `state`, playing with the values `control` holds.
    pub fn instrument(
        library: &Path,
        id: &str,
        state: Vec<u8>,
        control: Arc<PluginControl>,
    ) -> Arc<dyn crate::InstrumentSource> {
        Arc::new(Self::made(library, id, state, control, "instrument#"))
    }

    fn made(
        library: &Path,
        id: &str,
        state: Vec<u8>,
        control: Arc<PluginControl>,
        prefix: &str,
    ) -> Self {
        // The same plugin with the same settings is the same block: no new chain for it.
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        hash.write(&state);
        let key = format!("{prefix}{}#{id}#{:016x}", library.display(), hash.finish());
        Self {
            key,
            library: library.to_owned(),
            id: id.to_owned(),
            state,
            control,
        }
    }
}

impl ExternalSource for PluginSource {
    fn key(&self) -> &str {
        &self.key
    }

    fn instance(&self, sample_rate: u32) -> Option<Box<dyn ExternalBlock>> {
        let remote = self.start(sample_rate, false)?;
        Some(Box::new(PluginBlock {
            remote,
            control: Arc::clone(&self.control),
            seen: u64::MAX,
            log_blocks: 0,
            log_lines: LOG_LINES,
        }))
    }
}

impl crate::InstrumentSource for PluginSource {
    fn key(&self) -> &str {
        &self.key
    }

    fn instance(&self, sample_rate: u32) -> Option<Box<dyn crate::Instrument>> {
        let remote = self.start(sample_rate, true)?;
        Some(Box::new(PluginBlock {
            remote,
            control: Arc::clone(&self.control),
            seen: u64::MAX,
            log_blocks: 0,
            log_lines: LOG_LINES,
        }))
    }
}

impl PluginSource {
    /// Starts a host for the plugin (as an instrument or an effect), noting its latency,
    /// host or failure in the control. Off the audio thread: starting may take a while.
    fn start(&self, sample_rate: u32, instrument: bool) -> Option<RemoteEffect> {
        let config = AudioConfig {
            sample_rate,
            max_frames: gscore_plugin::remote::BLOCK as u32,
        };
        let started = if instrument {
            RemoteEffect::start_instrument(&self.library, &self.id, &self.state, config)
        } else {
            RemoteEffect::start(&self.library, &self.id, &self.state, config)
        };
        match started {
            Ok(remote) => {
                log::info!(
                    target: "gscore_audio::plugin",
                    "loaded {} '{}' from {} (latency {} samples)",
                    if instrument { "instrument" } else { "effect" },
                    self.id,
                    self.library.display(),
                    remote.latency()
                );
                self.control
                    .latency
                    .store(remote.latency(), Ordering::Release);
                *self
                    .control
                    .error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = None;
                let mut hosts = self
                    .control
                    .hosts
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                // Hosts of chains dropped since (or failed) are forgotten.
                hosts.retain(Status::alive);
                hosts.push(remote.status());
                drop(hosts);
                Some(remote)
            }
            Err(error) => {
                log::warn!(
                    target: "gscore_audio::plugin",
                    "cannot load '{}' from {}: {error}",
                    self.id,
                    self.library.display()
                );
                *self
                    .control
                    .error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(error.to_string());
                None
            }
        }
    }
}

/// One running plugin in one chain (on the audio thread).
struct PluginBlock {
    remote: RemoteEffect,
    control: Arc<PluginControl>,
    /// The parameter version played with now.
    seen: u64,
    /// The host log (`GSCORE_PLUGIN_LOG`): blocks still to log after a note, and how many
    /// lines are left (what the app gets back from an instrument's host, 2026-12-02:
    /// Groove Agent sounded in its host and was not heard).
    log_blocks: u32,
    log_lines: u32,
}

/// The app's own log lines for one instrument: enough for a few dozen notes.
const LOG_LINES: u32 = 400;
/// Blocks logged after each note.
const LOG_BLOCKS: u32 = 24;

impl PluginBlock {
    /// How much the device asks for at once: the sound is at least that late.
    fn follow_asked(&mut self, frames: usize) {
        self.remote.set_asked(frames);
        self.control
            .latency
            .store(self.remote.latency(), Ordering::Release);
    }

    /// Takes the parameter values changed since the last block.
    fn follow_values(&mut self) {
        let version = self.control.version.load(Ordering::Acquire);
        // Never wait for the lock here: a change missed now is taken on the next block.
        if version != self.seen
            && let Ok(values) = self.control.values.try_lock()
        {
            for &(id, value) in values.iter() {
                self.remote.set_param(id, value);
            }
            self.seen = version;
        }
    }
}

/// The plugin host's transport for the engine's.
fn transport_of(transport: gscore_guitar::Transport) -> gscore_plugin::Transport {
    gscore_plugin::Transport {
        tempo: f64::from(transport.bpm),
        playing: transport.playing,
        beats: transport.beats,
        bar_start: transport.bar_start,
        bar: i32::try_from(transport.bar).unwrap_or(i32::MAX),
        numerator: u16::from(transport.numerator),
        denominator: transport.denominator,
    }
}

impl crate::Instrument for PluginBlock {
    fn set_transport(&mut self, transport: gscore_guitar::Transport) {
        self.follow_asked(transport.asked);
        self.remote.set_transport(transport_of(transport));
    }

    fn note(&mut self, at: usize, note: crate::InstrumentNote) {
        use crate::InstrumentEvent;
        use gscore_plugin::NoteKind;
        if self.log_lines > 0 && gscore_plugin::log::enabled() {
            self.log_lines -= 1;
            self.log_blocks = LOG_BLOCKS;
            gscore_plugin::log::line(&format!(
                "app: instrument note {:?} key {} at {at}",
                note.event, note.key
            ));
        }
        let kind = match note.event {
            InstrumentEvent::On { velocity } => NoteKind::On { velocity },
            InstrumentEvent::Off => NoteKind::Off,
            InstrumentEvent::Tuning { semitones } => NoteKind::Tuning { semitones },
        };
        self.remote.note(
            at,
            gscore_plugin::Note {
                at: 0,
                id: note.id,
                key: note.key,
                kind,
            },
        );
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.follow_values();
        // An instrument's sound is its own: a stopped one is silent (not the input).
        if self.remote.failed() {
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        self.remote.process(left, right);
        if self.log_blocks > 0 && self.log_lines > 0 {
            self.log_blocks -= 1;
            self.log_lines -= 1;
            let peak = |samples: &[f32]| samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            gscore_plugin::log::line(&format!(
                "app: instrument block back: {} frames, peak {:.4} / {:.4}, latency {}",
                left.len(),
                peak(left),
                peak(right),
                self.remote.latency()
            ));
        }
    }

    fn latency(&self) -> u32 {
        if self.remote.failed() {
            0
        } else {
            self.remote.latency()
        }
    }

    fn set_offline(&mut self, offline: bool) {
        self.remote.set_offline(offline);
    }
}

impl ExternalBlock for PluginBlock {
    fn set_asked(&mut self, frames: usize) {
        self.follow_asked(frames);
    }

    fn set_transport(&mut self, transport: gscore_guitar::Transport) {
        self.remote.set_transport(transport_of(transport));
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.follow_values();
        self.remote.process(left, right);
    }

    fn reset(&mut self) {
        self.remote.reset();
    }

    fn set_offline(&mut self, offline: bool) {
        self.remote.set_offline(offline);
    }

    fn latency(&self) -> u32 {
        // A plugin that stopped is bypassed: its sound is no longer late.
        if self.remote.failed() {
            0
        } else {
            self.remote.latency()
        }
    }
}
