//! Plugins in host processes (M24 step 3): the app's side of `guitarscore-plugin-host`.
//!
//! [`RemoteEffect::start`] starts a host for one plugin and waits (with a time limit) until
//! it runs. The audio thread then hands it sound through [`RemoteEffect::process`], which
//! never waits: blocks of [`BLOCK`] frames go to a writer thread that sends them to the
//! host, a reader thread puts what comes back on a queue, and the audio thread takes each
//! block [`PIPELINE`] blocks after it sent it, or later when the sound device asks for more
//! than that at once ([`RemoteEffect::set_asked`]). That delay is added to the plugin's
//! latency, which the mixer makes up. A block that is not back in time is silence, and is
//! dropped when it comes, so the delay stays as it is.
//!
//! When the host dies, hangs (no answer for [`WATCHDOG`] while blocks wait) or answers
//! garbage, it is stopped and the effect is bypassed: the sound passes unchanged, and
//! [`RemoteEffect::failure`] says why. Editing and playback go on.
//!
//! [`describe`] and [`scan`] run a short-lived host of their own each.

use std::io::{BufReader, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::wire::{FromHost, ToHost, read_frame, write_frame};
use crate::{
    AudioConfig, Description, MAX_NOTES, Note, NoteKind, PluginError, PluginInfo, Transport,
};

/// Frames in one block sent to a host.
pub const BLOCK: usize = 64;
/// Blocks in flight: a block's sound comes back this many blocks after it was sent, while
/// the sound device asks for no more than that at once.
pub const PIPELINE: usize = 8;
/// The most blocks in flight, for a device that asks for 4096 frames at once (or more: then
/// some sound is lost).
const MAX_PIPELINE: usize = 65;
/// The latency the host process adds, in frames (at the least).
pub const PROCESS_LATENCY: u32 = (BLOCK * PIPELINE) as u32;
/// A host that does not answer for this long while blocks wait is stopped.
pub const WATCHDOG: Duration = Duration::from_secs(2);
/// How long starting a plugin, describing it or scanning a library may take.
pub const START_WAIT: Duration = Duration::from_secs(20);
/// Packets there are for one host: those in flight, those of one more turn of the device,
/// and some for a host that is behind.
const PACKETS: usize = MAX_PIPELINE * 2 + PIPELINE;
/// Messages waiting for the writer: every packet, and what the app asks for besides.
const MAX_OUTGOING: usize = PACKETS * 2;
/// Parameter changes carried with one block.
const MAX_PARAMS: usize = 256;
/// Notes waiting for their block (an instrument's): a few blocks' worth.
const MAX_WAITING_NOTES: usize = MAX_NOTES * 4;
/// The host program's name.
const HOST: &str = "guitarscore-plugin-host";
/// Started with this argument, the GuitarScore app serves as a plugin host itself (see
/// [`crate::serve`]), so a release needs no program of its own for it.
pub const HOST_FLAG: &str = "--plugin-host";

/// The dedicated host program, if there is one: `GSCORE_PLUGIN_HOST` if set, else next to
/// the running program (or a few folders up, where `cargo test` runs from).
///
/// The app and `gscore-cli` do not use it: they serve plugin requests themselves (see
/// [`host_command`]), so a host binary from another build (whose wire format differs) can
/// never be used by them.
pub fn host_program() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GSCORE_PLUGIN_HOST") {
        return Some(PathBuf::from(path));
    }
    let name = format!("{HOST}{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .skip(1)
        .take(5)
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
}

/// Started with this argument, the dedicated host prints [`wire_id`] and exits.
pub const WIRE_ID_FLAG: &str = "--wire-id";

/// A fingerprint of the messages between the app and a host (their code): a host built
/// from other code answers [`WIRE_ID_FLAG`] with another (or, older, not at all).
pub fn wire_id() -> u64 {
    let code: [&[u8]; 2] = [include_bytes!("wire.rs"), include_bytes!("serve.rs")];
    // FNV-1a.
    code.iter()
        .flat_map(|part| part.iter())
        .fold(0xcbf2_9ce4_8422_2325, |hash: u64, &byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// The dedicated host program ([`host_program`]), if it is built from this code; else why
/// not. `cargo test -p` of a package other than `gscore-plugin` does not build the host:
/// one left from an earlier build may not read today's messages (and seems to crash).
pub fn current_host_program() -> Result<PathBuf, String> {
    let program = host_program().ok_or_else(|| format!("the plugin host ({HOST}) is not built"))?;
    let output = Command::new(&program)
        .arg(WIRE_ID_FLAG)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("cannot start {}: {e}", program.display()))?;
    if String::from_utf8_lossy(&output.stdout).trim() == wire_id().to_string() {
        Ok(program)
    } else {
        Err(format!("{} is from an older build", program.display()))
    }
}

/// Whether `exe` is a program that serves plugin requests itself when started with
/// [`HOST_FLAG`]: the app and `gscore-cli`. A test binary has a dedicated host instead.
fn self_serves(exe: &Path) -> bool {
    exe.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .is_some_and(|stem| stem == "guitarscore" || stem == "gscore-cli")
}

/// How a host is started.
///
/// `GSCORE_PLUGIN_HOST` wins (tests and a deliberate choice). Otherwise the app and
/// `gscore-cli` serve the request themselves: a `guitarscore-plugin-host` next to them may
/// be from an older build, and an old host cannot read a new wire message (it would look
/// like "the plugin did not answer in time"). Tests and other tools use the dedicated host
/// beside them, or the current program with [`HOST_FLAG`].
fn host_command() -> Result<Command, String> {
    if let Some(program) = std::env::var_os("GSCORE_PLUGIN_HOST") {
        return Ok(Command::new(program));
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot find the program to host plugins: {e}"))?;
    if self_serves(&exe) {
        let mut command = Command::new(exe);
        command.arg(HOST_FLAG);
        return Ok(command);
    }
    if let Some(program) = host_program() {
        return Ok(Command::new(program));
    }
    let mut command = Command::new(exe);
    command.arg(HOST_FLAG);
    Ok(command)
}

/// One block on its way: sound and the parameter changes to apply before it.
#[derive(Debug)]
struct Packet {
    seq: u64,
    left: Vec<f32>,
    right: Vec<f32>,
    params: Vec<(u32, f64)>,
    /// The notes played in it (an instrument's), their frames counted from its start.
    notes: Vec<Note>,
    /// Where the song is at its start.
    transport: Transport,
    /// The plugin forgets its sound before this block.
    reset: bool,
    /// The block is rendered offline (an export).
    offline: bool,
}

impl Packet {
    fn empty() -> Self {
        Self {
            seq: 0,
            left: Vec::with_capacity(BLOCK),
            right: Vec::with_capacity(BLOCK),
            params: Vec::with_capacity(MAX_PARAMS),
            notes: Vec::with_capacity(MAX_NOTES),
            transport: Transport::default(),
            reset: false,
            offline: false,
        }
    }
}

/// What the threads and the audio side share.
#[derive(Debug)]
struct Health {
    failed: AtomicBool,
    why: Mutex<Option<String>>,
    /// Blocks sent and blocks answered, for the watchdog.
    sent: AtomicU64,
    answered: AtomicU64,
    /// The effect is being dropped: the watchdog ends.
    closing: AtomicBool,
    /// The plugin's editor: open, and why it could not open.
    editor_open: AtomicBool,
    editor_error: Mutex<Option<String>>,
    /// Settings the plugin sent, not taken by the app yet.
    state: Mutex<Option<Vec<u8>>>,
    /// How many settings answers came (for [`Status::state_answered`]).
    states: AtomicU64,
    /// The plugin's own latency after a restart in its host (`u32::MAX`: as it started).
    latency: std::sync::atomic::AtomicU32,
}

/// What the writer thread sends.
#[derive(Debug)]
enum Outgoing {
    Block(Packet),
    /// A request from the app (the editor).
    Command(ToHost),
    /// The effect is dropped: ask the host to quit and end.
    Stop,
}

impl Default for Health {
    fn default() -> Self {
        Self {
            failed: AtomicBool::new(false),
            why: Mutex::new(None),
            sent: AtomicU64::new(0),
            answered: AtomicU64::new(0),
            closing: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            editor_error: Mutex::new(None),
            state: Mutex::new(None),
            states: AtomicU64::new(0),
            latency: std::sync::atomic::AtomicU32::new(u32::MAX),
        }
    }
}

impl Health {
    fn fail(&self, why: String) {
        crate::log::plog!("app: a plugin host failed: {why}");
        let mut held = self.why.lock().unwrap_or_else(PoisonError::into_inner);
        if held.is_none() {
            *held = Some(why);
        }
        self.failed.store(true, Ordering::Release);
    }
}

/// How a host is doing, readable from any thread, and its editor (see
/// [`RemoteEffect::status`]).
#[derive(Debug, Clone)]
pub struct Status(Arc<Health>, SyncSender<Outgoing>);

impl Status {
    /// Asks the host to open the plugin's editor in a floating window (the answer shows
    /// in [`Self::editor`]), above the app's window `parent` when given (its X11 window id
    /// on Linux, its `HWND` on Windows).
    pub fn open_editor(&self, title: &str, scale: f64, parent: Option<u64>) {
        *self
            .0
            .editor_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let _ = self.1.try_send(Outgoing::Command(ToHost::OpenEditor {
            title: title.to_owned(),
            scale,
            parent,
        }));
    }

    /// Asks the host to close the editor.
    pub fn close_editor(&self) {
        let _ = self.1.try_send(Outgoing::Command(ToHost::CloseEditor));
    }

    /// Asks the host for the plugin's settings now (they come in [`Self::take_state`]).
    /// Returns the ticket [`Self::state_answered`] tells the answer by.
    pub fn request_state(&self) -> u64 {
        let ticket = self.0.states.load(Ordering::Acquire);
        let _ = self.1.try_send(Outgoing::Command(ToHost::GetState));
        ticket
    }

    /// Whether the settings asked for with `ticket` came (or will not: the host stopped).
    pub fn state_answered(&self, ticket: u64) -> bool {
        self.0.states.load(Ordering::Acquire) > ticket || !self.alive()
    }

    /// Whether the editor is open, or why it could not open.
    pub fn editor(&self) -> Result<bool, String> {
        match self
            .0
            .editor_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            Some(error) => Err(error),
            None => Ok(self.0.editor_open.load(Ordering::Acquire)),
        }
    }

    /// Whether the host still runs the plugin (it did not fail and was not dropped).
    pub fn alive(&self) -> bool {
        !self.0.failed.load(Ordering::Acquire) && !self.0.closing.load(Ordering::Acquire)
    }

    /// The settings the editor changed since the last call, if it changed any.
    pub fn take_state(&self) -> Option<Vec<u8>> {
        self.0
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Why the plugin stopped playing, if it did.
    pub fn failure(&self) -> Option<String> {
        if !self.0.failed.load(Ordering::Acquire) {
            return None;
        }
        Some(
            self.0
                .why
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
                .unwrap_or_else(|| "the plugin stopped".into()),
        )
    }
}

/// A plugin running in a host process: the audio thread's side.
#[derive(Debug)]
pub struct RemoteEffect {
    outgoing: SyncSender<Outgoing>,
    /// Blocks back from the host.
    incoming: Receiver<Packet>,
    /// Packets to fill. A block sent takes one, a block that came back gives one, so there
    /// are never more than [`PACKETS`] and this side needs nobody to go on.
    spare: Vec<Packet>,
    health: Arc<Health>,
    child: Arc<Mutex<Child>>,
    threads: Vec<JoinHandle<()>>,
    latency: u32,
    /// The block being gathered.
    gather: Packet,
    next_seq: u64,
    /// The block being played out, where in it, and the sequence number expected next.
    playing: Option<Packet>,
    played: usize,
    expected: u64,
    /// Silence still to play before the next block is due.
    lead: usize,
    /// Blocks in flight now ([`PIPELINE`] or more).
    pipeline: usize,
    /// Parameter changes for the next block.
    pending: Vec<(u32, f64)>,
    /// The next block sent asks the plugin to forget its sound first.
    reset: bool,
    /// A block that came back before its turn (one before it was lost).
    early: Option<Packet>,
    /// Rendering offline: each block is waited for instead of played as silence.
    offline: bool,
    /// Frames handed to [`Self::process`] so far: where the notes waiting are due.
    frames_in: u64,
    /// Notes not sent yet, each with the frame (of `frames_in`) it is due at.
    notes: Vec<(u64, Note)>,
    /// Where the song is, for the next block gathered.
    transport: Transport,
}

impl RemoteEffect {
    /// Starts a host for plugin `id` of `library` with the settings `state` and waits for
    /// it to run (at most [`START_WAIT`]).
    pub fn start(
        library: &Path,
        id: &str,
        state: &[u8],
        config: AudioConfig,
    ) -> Result<Self, PluginError> {
        Self::start_as(library, id, state, config, false)
    }

    /// As [`Self::start`], with the plugin played as an instrument: notes given with
    /// [`Self::note`] come back as its sound, [`Self::latency`] late.
    pub fn start_instrument(
        library: &Path,
        id: &str,
        state: &[u8],
        config: AudioConfig,
    ) -> Result<Self, PluginError> {
        Self::start_as(library, id, state, config, true)
    }

    fn start_as(
        library: &Path,
        id: &str,
        state: &[u8],
        config: AudioConfig,
        instrument: bool,
    ) -> Result<Self, PluginError> {
        let config = AudioConfig {
            sample_rate: config.sample_rate,
            max_frames: BLOCK as u32,
        };
        let fail = |reason: String| {
            crate::log::plog!("app: '{id}' could not be started: {reason}");
            PluginError::Start {
                id: id.to_owned(),
                reason,
            }
        };
        crate::log::plog!(
            "app: starts '{id}' of {} (instrument {instrument}, {} Hz)",
            library.display(),
            config.sample_rate
        );
        let (mut child, mut stdin, stdout) = spawn().map_err(fail)?;
        let start = ToHost::Start {
            library: library.to_owned(),
            id: id.to_owned(),
            state: state.to_owned(),
            config,
            instrument,
        };
        // The first answer comes on a thread of its own, so it can be waited for with a
        // time limit.
        let answer = request(&mut stdin, stdout, &start);
        let (latency, stdout) = match answer.recv_timeout(START_WAIT) {
            Ok((Ok(FromHost::Started(Ok(latency))), stdout)) => (latency, stdout),
            Ok((Ok(FromHost::Started(Err(why))), _)) => {
                stop(&mut child);
                return Err(fail(why));
            }
            Ok((Ok(_), _)) => {
                stop(&mut child);
                return Err(fail("the plugin host answered out of turn".into()));
            }
            Ok((Err(why), _)) => {
                let reason = unreadable(&mut child, &why);
                stop(&mut child);
                return Err(fail(reason));
            }
            Err(_) => {
                stop(&mut child);
                return Err(fail(died_or_late(&mut child)));
            }
        };
        let health = Arc::new(Health::default());
        let child = Arc::new(Mutex::new(child));
        let (outgoing, to_writer) = mpsc::sync_channel::<Outgoing>(MAX_OUTGOING);
        let (to_audio, incoming) = mpsc::sync_channel::<Packet>(PACKETS);
        let (sent_seqs, seqs) = mpsc::channel::<u64>();
        // The writer: blocks to the host, and the watchdog.
        let writer = {
            let health = Arc::clone(&health);
            let child = Arc::clone(&child);
            std::thread::Builder::new()
                .name("plugin host writer".into())
                .spawn(move || write_blocks(stdin, &to_writer, &sent_seqs, &health, &child))
                .map_err(|e| fail(e.to_string()))?
        };
        // The reader: answers from the host to the audio side.
        let reader = {
            let health = Arc::clone(&health);
            std::thread::Builder::new()
                .name("plugin host reader".into())
                .spawn(move || {
                    read_blocks(stdout, &seqs, &to_audio, &health);
                })
                .map_err(|e| fail(e.to_string()))?
        };
        let watchdog = {
            let health = Arc::clone(&health);
            let child = Arc::clone(&child);
            std::thread::Builder::new()
                .name("plugin host watchdog".into())
                .spawn(move || watch(&health, &child))
                .map_err(|e| fail(e.to_string()))?
        };
        Ok(Self {
            outgoing,
            incoming,
            spare: std::iter::repeat_with(Packet::empty)
                .take(PACKETS)
                .collect(),
            health,
            child,
            threads: vec![writer, reader, watchdog],
            latency,
            gather: Packet::empty(),
            next_seq: 0,
            playing: None,
            played: 0,
            expected: 0,
            lead: BLOCK * PIPELINE,
            pipeline: PIPELINE,
            pending: Vec::with_capacity(MAX_PARAMS),
            reset: false,
            early: None,
            offline: false,
            frames_in: 0,
            notes: Vec::with_capacity(MAX_WAITING_NOTES),
            transport: Transport::default(),
        })
    }

    /// Where the song is (tempo, position, time signature): sent with the next block.
    pub fn set_transport(&mut self, transport: Transport) {
        self.transport = transport;
    }

    /// Plays `note` (an instrument's) `at` frames after the start of the sound the next
    /// [`Self::process`] is given; its `at` field is set when its block is sent. Never
    /// waits or allocates: past [`MAX_WAITING_NOTES`] waiting, notes are dropped.
    pub fn note(&mut self, at: usize, note: Note) {
        if self.notes.len() < MAX_WAITING_NOTES {
            let due = self.frames_in.saturating_add(at as u64);
            self.notes.push((due, note));
        }
    }

    /// The frames its sound comes back late: the plugin's own latency and the pipeline's
    /// (the plugin's new one after its host restarted it with another).
    pub fn latency(&self) -> u32 {
        let own = match self.health.latency.load(Ordering::Acquire) {
            u32::MAX => self.latency,
            own => own,
        };
        own.saturating_add((BLOCK * self.pipeline) as u32)
    }

    /// The sound device asks for `frames` at once: [`Self::process`] is called for them all
    /// in one go, so a block must not be due in the turn it is sent in. A larger device
    /// buffer makes [`Self::latency`] longer from here on (a smaller one leaves it).
    pub fn set_asked(&mut self, frames: usize) {
        // Turns that end inside a block can put its start and end a block further apart.
        let blocks = if frames.is_multiple_of(BLOCK) {
            frames / BLOCK
        } else {
            frames / BLOCK + 2
        };
        let blocks = blocks.min(MAX_PIPELINE);
        if blocks > self.pipeline && !self.offline {
            self.lead += (blocks - self.pipeline) * BLOCK;
            self.pipeline = blocks;
        }
    }

    /// Why the plugin stopped playing (it crashed, hung or failed), if it did.
    pub fn failure(&self) -> Option<String> {
        self.status().failure()
    }

    /// Whether the plugin stopped playing (cheap; for the audio thread).
    pub fn failed(&self) -> bool {
        self.health.failed.load(Ordering::Acquire)
    }

    /// A handle to how the host is doing, to be read on another thread.
    pub fn status(&self) -> Status {
        Status(Arc::clone(&self.health), self.outgoing.clone())
    }

    /// Rendering offline (an export, faster than real time): [`Self::process`] waits for
    /// each block (up to [`WATCHDOG`]) instead of playing silence for one not back yet.
    /// Not for the audio thread.
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// Sets parameter `id` to `value` from the next block sent on.
    pub fn set_param(&mut self, id: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        if let Some(slot) = self.pending.iter_mut().find(|(pending, _)| *pending == id) {
            slot.1 = value;
        } else if self.pending.len() < MAX_PARAMS {
            self.pending.push((id, value));
        }
    }

    /// Runs `left` and `right` through the plugin, in place, [`Self::latency`] late. Never
    /// waits or allocates. Once the host failed, the sound passes unchanged.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.health.failed.load(Ordering::Acquire) {
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.gather.left.push(*l);
            self.gather.right.push(*r);
            self.frames_in = self.frames_in.wrapping_add(1);
            if self.gather.left.len() >= BLOCK {
                self.send_gathered();
            }
            let (out_l, out_r) = self.next_frame();
            *l = out_l;
            *r = out_r;
        }
    }

    /// Forgets the sound so far (the host's plugin too).
    pub fn reset(&mut self) {
        // The blocks in flight play out; the plugin forgets its tails before the next
        // block it gets.
        self.reset = true;
    }

    fn send_gathered(&mut self) {
        // The block covers the frames up to `frames_in`.
        let end = self.frames_in;
        let start = end.saturating_sub(self.gather.left.len() as u64);
        let Some(mut packet) = self.spare.pop() else {
            // No packet free (the host is far behind): this block is lost. The ends of
            // notes and the knobs turned in it wait for the next block.
            self.notes
                .retain(|(due, note)| *due >= end || !matches!(note.kind, NoteKind::On { .. }));
            self.gather.left.clear();
            self.gather.right.clear();
            self.next_seq = self.next_seq.wrapping_add(1);
            return;
        };
        packet.notes.clear();
        let notes = &mut packet.notes;
        self.notes.retain(|(due, note)| {
            if *due >= end || notes.len() >= MAX_NOTES {
                return true;
            }
            let at = u32::try_from(due.saturating_sub(start)).unwrap_or(0);
            notes.push(Note { at, ..*note });
            false
        });
        packet.seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        packet.left.clear();
        packet.right.clear();
        packet.left.extend_from_slice(&self.gather.left);
        packet.right.extend_from_slice(&self.gather.right);
        packet.params.clear();
        packet.params.append(&mut self.pending);
        packet.transport = self.transport;
        packet.reset = std::mem::take(&mut self.reset);
        packet.offline = self.offline;
        self.gather.left.clear();
        self.gather.right.clear();
        if let Err(
            mpsc::TrySendError::Full(Outgoing::Block(packet))
            | mpsc::TrySendError::Disconnected(Outgoing::Block(packet)),
        ) = self.outgoing.try_send(Outgoing::Block(packet))
        {
            // The writer has ended with the host.
            self.keep(packet);
        }
    }

    /// Keeps `packet` to be filled again.
    fn keep(&mut self, packet: Packet) {
        if self.spare.len() < self.spare.capacity() {
            self.spare.push(packet);
        }
    }

    /// The next frame of sound back from the host, or silence.
    fn next_frame(&mut self) -> (f32, f32) {
        if self.lead > 0 {
            self.lead -= 1;
            return (0.0, 0.0);
        }
        // Looked for once, as its turn begins: started later, it and all after it would stay
        // late.
        if self.played == 0 {
            self.playing = self.take_expected();
        }
        let frame = match &self.playing {
            Some(packet) => (
                packet.left.get(self.played).copied().unwrap_or(0.0),
                packet.right.get(self.played).copied().unwrap_or(0.0),
            ),
            // Not back in time: silence for this block.
            None => (0.0, 0.0),
        };
        self.played += 1;
        if self.played >= BLOCK {
            if let Some(packet) = self.playing.take() {
                self.keep(packet);
            }
            self.expected = self.expected.wrapping_add(1);
            self.played = 0;
        }
        frame
    }

    /// The block expected now, if it came; blocks older than it (too late) are dropped.
    fn take_expected(&mut self) -> Option<Packet> {
        loop {
            let packet = match self.early.take() {
                Some(packet) => packet,
                None if self.offline => match self.incoming.recv_timeout(WATCHDOG) {
                    Ok(packet) => packet,
                    Err(_) => return None,
                },
                None => match self.incoming.try_recv() {
                    Ok(packet) => packet,
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => return None,
                },
            };
            match packet.seq.cmp(&self.expected) {
                std::cmp::Ordering::Equal => return Some(packet),
                std::cmp::Ordering::Greater => {
                    // Early, as the pipeline intends: it waits for its turn.
                    self.early = Some(packet);
                    return None;
                }
                std::cmp::Ordering::Less => {}
            }
            // Too late for its turn.
            self.keep(packet);
        }
    }
}

impl Drop for RemoteEffect {
    fn drop(&mut self) {
        // Ending the channel ends the writer, which asks the host to quit; the host
        // closing its output ends the reader. A host that does not go is stopped.
        self.health.closing.store(true, Ordering::Release);
        // Handles the app holds keep the channel open: the writer is told to stop.
        let _ = self.outgoing.try_send(Outgoing::Stop);
        // The waiting happens beside: every host dropped together (the app quitting, a
        // chain made again) stops at once, not one after another, each up to its
        // deadlines (2026-12-02: quitting took seconds and grew with the plugins).
        let child = Arc::clone(&self.child);
        let threads = std::mem::take(&mut self.threads);
        let stopper = std::thread::Builder::new()
            .name("plugin host stop".into())
            .spawn({
                let child = Arc::clone(&child);
                move || finish_host(&child, threads)
            });
        match stopper {
            Ok(stopper) => {
                let mut stopping = STOPPING.lock().unwrap_or_else(PoisonError::into_inner);
                stopping.retain(|stopper| !stopper.is_finished());
                stopping.push(stopper);
            }
            // No thread to spare: stopped here, as before.
            Err(_) => finish_host(&child, Vec::new()),
        }
    }
}

/// The threads stopping hosts that were dropped (see [`wait_for_stopping_hosts`]).
static STOPPING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Waits for a dropped host to end (stopping it after a while), then for its threads.
fn finish_host(child: &Mutex<Child>, threads: Vec<JoinHandle<()>>) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let done = child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .try_wait()
            .map_or(true, |status| status.is_some());
        if done || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    stop(&mut child.lock().unwrap_or_else(PoisonError::into_inner));
    // The threads end once the host's pipes close. On Windows a plugin's own helper
    // processes may hold them open after the host is gone (Steinberg's did: the app froze
    // on quit, 2026-12-02), so they are waited for a moment, then let go: they end with
    // the app, and the host itself is already stopped.
    let deadline = Instant::now() + Duration::from_secs(1);
    for thread in threads {
        while !thread.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            crate::log::plog!("app: a plugin host's pipe stays open; its thread is let go");
        }
    }
}

/// Waits, at most `longest`, for the hosts dropped so far to be stopped (they stop
/// together, each within about three seconds). The app calls it as it quits, so no host
/// it started outlives it.
pub fn wait_for_stopping_hosts(longest: Duration) {
    let stoppers = std::mem::take(&mut *STOPPING.lock().unwrap_or_else(PoisonError::into_inner));
    let deadline = Instant::now() + longest;
    for stopper in stoppers {
        while !stopper.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if stopper.is_finished() {
            let _ = stopper.join();
        }
    }
}

/// The watchdog: stops a host that leaves blocks unanswered for [`WATCHDOG`] (which also
/// frees the writer, blocked on a full pipe, and the reader).
fn watch(health: &Health, child: &Mutex<Child>) {
    let mut answered = health.answered.load(Ordering::Relaxed);
    let mut since = Instant::now();
    while !health.closing.load(Ordering::Acquire) && !health.failed.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(50));
        let now_answered = health.answered.load(Ordering::Relaxed);
        if now_answered != answered {
            answered = now_answered;
            since = Instant::now();
        } else if health.sent.load(Ordering::Relaxed) > answered && since.elapsed() > WATCHDOG {
            health.fail("the plugin stopped answering and was stopped".into());
            stop(&mut child.lock().unwrap_or_else(PoisonError::into_inner));
            return;
        } else if health.sent.load(Ordering::Relaxed) <= answered {
            // Nothing waits for an answer (not playing): nothing to hold against it.
            since = Instant::now();
        }
    }
}

/// The writer thread: sends each block.
fn write_blocks(
    stdin: ChildStdin,
    blocks: &Receiver<Outgoing>,
    sent_seqs: &Sender<u64>,
    health: &Health,
    child: &Mutex<Child>,
) {
    let mut stdin = BufWriter::new(stdin);
    while let Ok(next) = blocks.recv() {
        let mut packet = match next {
            Outgoing::Block(packet) => packet,
            Outgoing::Command(command) => {
                if write_frame(&mut stdin, &command.encode()).is_err() {
                    health.fail(died(child));
                    return;
                }
                continue;
            }
            Outgoing::Stop => break,
        };
        if packet.reset && write_frame(&mut stdin, &ToHost::Reset.encode()).is_err() {
            health.fail(died(child));
            return;
        }
        let message = ToHost::Process {
            params: std::mem::take(&mut packet.params),
            notes: std::mem::take(&mut packet.notes),
            transport: packet.transport,
            left: std::mem::take(&mut packet.left),
            right: std::mem::take(&mut packet.right),
            offline: packet.offline,
        };
        // The reader labels the answers in the order the blocks went out.
        let _ = sent_seqs.send(packet.seq);
        health.sent.fetch_add(1, Ordering::Relaxed);
        if write_frame(&mut stdin, &message.encode()).is_err() {
            health.fail(died(child));
            return;
        }
    }
    let _ = write_frame(&mut stdin, &ToHost::Quit.encode());
    let _ = stdin.flush();
}

/// The reader thread: each answer on to the audio side.
fn read_blocks(
    stdout: BufReader<ChildStdout>,
    sent_seqs: &Receiver<u64>,
    to_audio: &SyncSender<Packet>,
    health: &Health,
) {
    let mut stdout = stdout;
    loop {
        let frame = match read_frame(&mut stdout) {
            Ok(Some(frame)) => frame,
            Ok(None) | Err(_) => {
                // A host stopped on purpose (its block was replaced or dropped) ends its
                // output too: that is no crash (2026-12-02: every replaced instrument
                // showed "crashed" beside the new one that played).
                if !health.failed.load(Ordering::Acquire) && !health.closing.load(Ordering::Acquire)
                {
                    health.fail("the plugin crashed and is bypassed".into());
                }
                return;
            }
        };
        let (left, right) = match FromHost::decode(&frame) {
            Ok(FromHost::Processed(Ok(block))) => {
                health.answered.fetch_add(1, Ordering::Relaxed);
                block
            }
            Ok(FromHost::EditorOpened(result)) => {
                health.editor_open.store(result.is_ok(), Ordering::Release);
                *health
                    .editor_error
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = result.err();
                continue;
            }
            Ok(FromHost::EditorClosed) => {
                health.editor_open.store(false, Ordering::Release);
                continue;
            }
            Ok(FromHost::State(state)) => {
                *health.state.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
                health.states.fetch_add(1, Ordering::Release);
                continue;
            }
            Ok(FromHost::Latency(latency)) => {
                health
                    .latency
                    .store(latency.min(u32::MAX - 1), Ordering::Release);
                continue;
            }
            Ok(FromHost::Processed(Err(why))) => {
                health.fail(format!("the plugin failed: {why}"));
                return;
            }
            Ok(_) | Err(_) => {
                health.fail("the plugin host answered nonsense and was stopped".into());
                return;
            }
        };
        let Ok(seq) = sent_seqs.recv() else {
            return;
        };
        // A new packet for the answer (this thread may allocate), for the one the writer
        // took apart.
        let packet = Packet {
            seq,
            left,
            right,
            params: Vec::with_capacity(MAX_PARAMS),
            notes: Vec::with_capacity(MAX_NOTES),
            transport: Transport::default(),
            reset: false,
            offline: false,
        };
        // There is room for every packet there is.
        let _ = to_audio.try_send(packet);
    }
}

/// Starts a host program.
fn spawn() -> Result<(Child, ChildStdin, BufReader<ChildStdout>), String> {
    let mut child = host_command()?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the plugin host: {e}"))?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        stop(&mut child);
        return Err("the plugin host has no pipes".into());
    };
    Ok((child, stdin, BufReader::new(stdout)))
}

type Answer = (Result<FromHost, String>, BufReader<ChildStdout>);

/// Sends `message` and reads the answer on a thread of its own (handing the pipe back).
fn request(
    stdin: &mut ChildStdin,
    mut stdout: BufReader<ChildStdout>,
    message: &ToHost,
) -> Receiver<Answer> {
    let (reply, answer) = mpsc::sync_channel(1);
    if write_frame(stdin, &message.encode()).is_err() {
        // The answer thread below reads the end of the stream and says so.
    }
    let _ = std::thread::Builder::new()
        .name("plugin host answer".into())
        .spawn(move || {
            let decoded = match read_frame(&mut stdout) {
                Ok(Some(frame)) => FromHost::decode(&frame),
                Ok(None) => Err("the plugin host ended".to_owned()),
                Err(e) => Err(e.to_string()),
            };
            let _ = reply.send((decoded, stdout));
        });
    answer
}

/// Why a short-lived host gave no answer.
struct ShotError {
    reason: String,
    /// The host crashed or stopped answering (as opposed to failing to start).
    crashed: bool,
}

/// Runs one request in a host of its own and returns its answer.
fn one_shot(message: &ToHost) -> Result<FromHost, ShotError> {
    let (mut child, mut stdin, stdout) = spawn().map_err(|reason| ShotError {
        reason,
        crashed: false,
    })?;
    let answer = request(&mut stdin, stdout, message);
    let result = match answer.recv_timeout(START_WAIT) {
        Ok((Ok(answer), _)) => Ok(answer),
        Ok((Err(_), _)) => Err(ShotError {
            reason: died_or_late(&mut child),
            crashed: true,
        }),
        Err(_) => Err(ShotError {
            reason: died_or_late(&mut child),
            crashed: true,
        }),
    };
    let _ = write_frame(&mut stdin, &ToHost::Quit.encode());
    drop(stdin);
    std::thread::sleep(Duration::from_millis(1));
    stop(&mut child);
    result
}

/// The plugin `id` of `library` with the settings `state` loaded: its description, its
/// parameters, their values and its latency (in a host of its own).
pub fn describe(library: &Path, id: &str, state: &[u8]) -> Result<Description, PluginError> {
    let message = ToHost::Describe {
        library: library.to_owned(),
        id: id.to_owned(),
        state: state.to_owned(),
    };
    let fail = |reason: String| PluginError::Start {
        id: id.to_owned(),
        reason,
    };
    match one_shot(&message).map_err(|error| fail(error.reason))? {
        FromHost::Described(Ok(description)) => Ok(description),
        FromHost::Described(Err(why)) => Err(fail(why)),
        _ => Err(fail("the plugin host answered nonsense".into())),
    }
}

/// The plugins of `library` (in a host of its own: a library that crashes while it is
/// opened takes only that host, and is reported).
pub fn scan(library: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    let fail = |reason: String| PluginError::Open {
        path: library.to_owned(),
        reason,
    };
    match one_shot(&ToHost::Scan {
        library: library.to_owned(),
    })
    .map_err(|error| {
        if error.crashed {
            PluginError::Crashed {
                path: library.to_owned(),
                reason: error.reason,
            }
        } else {
            fail(error.reason)
        }
    })? {
        FromHost::Scanned(Ok(plugins)) => Ok(plugins),
        FromHost::Scanned(Err(why)) => Err(fail(why)),
        _ => Err(fail("the plugin host answered nonsense".into())),
    }
}

/// Why a host gave no answer: it ended (crashed), or it is still running (too slow).
fn died_or_late(child: &mut Child) -> String {
    match child.try_wait() {
        Ok(Some(status)) => format!("the plugin crashed ({status})"),
        _ => "the plugin did not answer in time".into(),
    }
}

/// Why a host's first answer could not be read (`why`): it ended while starting the
/// plugin (a crash, with its exit status), or it wrote something that is not a message of
/// ours; a plugin printing to the host's output does that (2026-12-01: EZdrummer 3 on
/// Windows was "answered nonsense", which said neither).
fn unreadable(child: &mut Child, why: &str) -> String {
    // The read ends as the process does; its exit status follows a moment later.
    for _ in 0..20 {
        if let Ok(Some(status)) = child.try_wait() {
            return format!("the plugin crashed while starting ({status})");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    format!(
        "the plugin host's answer could not be read ({why}): the plugin may write to the \
         host's output"
    )
}

fn died(child: &Mutex<Child>) -> String {
    died_or_late(&mut child.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Ends a host process (killed if it still runs) and collects it.
fn stop(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_that_ended_while_starting_is_a_crash_not_nonsense() {
        // This test binary itself, asked for a test that does not exist: it ends at once.
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "no such test"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let _ = child.wait();
        let reason = unreadable(&mut child, "the plugin host ended");
        assert!(reason.contains("crashed while starting"), "{reason}");
    }

    #[test]
    fn the_app_and_cli_serve_their_own_plugin_requests() {
        assert!(self_serves(Path::new("/opt/guitarscore")));
        assert!(self_serves(Path::new("/opt/gscore-cli")));
        assert!(!self_serves(Path::new("/opt/guitarscore-plugin-host")));
        assert!(!self_serves(Path::new("/tmp/test_remote-abc")));
    }
}
