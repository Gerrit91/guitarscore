//! The plugin host process's side (`guitarscore-plugin-host`, or the app started with
//! `--plugin-host`): reads [`ToHost`] messages from stdin and answers on stdout. One process
//! runs one plugin (or answers one describe or scan request), so a plugin that crashes takes
//! only its own process down.
//!
//! Three threads: a reader for the app's messages; the main thread, which owns the plugin
//! (CLAP's main thread) and keeps its editor alive; and the audio thread, which runs the
//! sound. While the editor is open, the plugin's saved settings are sent back whenever they
//! changed, so the app keeps what was set there.

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::log::plog;
use crate::wire::{FromHost, ToHost, read_frame, write_frame};
use crate::{Effect, Library, PluginError, Processor};

/// How often the main thread looks after an open editor...
const EDITOR_TICK: Duration = Duration::from_millis(10);
/// ...and after the plugin otherwise.
const IDLE_TICK: Duration = Duration::from_millis(50);

/// The answers' way out, shared by the main and the audio thread.
type Output = Arc<Mutex<Box<dyn Write + Send>>>;

fn send(output: &Output, answer: &FromHost) -> bool {
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    write_frame(&mut *output, &answer.encode()).is_ok()
}

/// What the reader hands the main thread: a message, or the end of the input.
enum Inbox {
    Message(ToHost),
    Ended(i32),
}

/// Answers requests from `input` on `output` until `Quit` or the end of `input`. Returns the
/// process's exit code: 0, or 1 when the app's side sent something unreadable.
pub fn serve(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> i32 {
    // Before any plugin library loads (see `pump::scale_aware`).
    crate::pump::scale_aware();
    let output: Output = Arc::new(Mutex::new(Box::new(output)));
    let (to_main, inbox) = mpsc::channel();
    let mut host = Host::default();
    let work = Arc::clone(&host.work);
    let reader = std::thread::Builder::new()
        .name("host input".into())
        .spawn(move || read_input(input, &to_main, &work));
    if reader.is_err() {
        return 1;
    }
    let code = loop {
        let wait = if host.editor_open() {
            EDITOR_TICK
        } else {
            IDLE_TICK
        };
        match inbox.recv_timeout(wait) {
            Ok(Inbox::Message(ToHost::Quit)) => break 0,
            Ok(Inbox::Message(message)) => {
                if let Some(answer) = host.handle(message, &output)
                    && !send(&output, &answer)
                {
                    break 0;
                }
            }
            Ok(Inbox::Ended(code)) => break code,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break 0,
        }
        host.look_after(&output);
    };
    plog!("host ends ({code})");
    host.finish();
    plog!("host ended");
    code
}

fn read_input(
    mut input: impl Read,
    to_main: &Sender<Inbox>,
    work: &Arc<Mutex<Option<Sender<Work>>>>,
) {
    loop {
        let ended = match read_frame(&mut input) {
            Ok(Some(frame)) => match ToHost::decode(&frame) {
                Ok(message) => {
                    // Sound blocks go straight to the audio thread: the main thread may be
                    // busy opening an editor or running its window, and the sound must not
                    // wait for it. Before a plugin started (or after it stopped) the main
                    // thread answers.
                    let backlog = {
                        let mut queue = work.lock().unwrap_or_else(PoisonError::into_inner);
                        match queue.as_mut() {
                            Some(queue) => match message {
                                ToHost::Process {
                                    params,
                                    notes,
                                    transport,
                                    left,
                                    right,
                                    offline,
                                } => {
                                    let _ = queue.send(Work::Block {
                                        params,
                                        notes,
                                        transport,
                                        left,
                                        right,
                                        offline,
                                    });
                                    None
                                }
                                ToHost::Reset => {
                                    let _ = queue.send(Work::Reset);
                                    None
                                }
                                other => Some(other),
                            },
                            None => Some(message),
                        }
                    };
                    if let Some(message) = backlog
                        && to_main.send(Inbox::Message(message)).is_err()
                    {
                        return;
                    }
                    continue;
                }
                Err(_) => 1,
            },
            Ok(None) => 0,
            Err(_) => 1,
        };
        let _ = to_main.send(Inbox::Ended(ended));
        return;
    }
}

/// The audio thread's work: one block, or a reset.
enum Work {
    Block {
        params: Vec<(u32, f64)>,
        notes: Vec<crate::Note>,
        transport: crate::Transport,
        left: Vec<f32>,
        right: Vec<f32>,
        offline: bool,
    },
    Reset,
}

/// The plugin running, and its audio thread.
struct Running {
    effect: Effect,
    work: Sender<Work>,
    audio: JoinHandle<Processor>,
    /// What it was activated with, and the latency last told the app.
    config: crate::AudioConfig,
    latency: u32,
    /// The settings last sent to the app (first: those it started with).
    sent_state: Vec<u8>,
}

#[derive(Default)]
struct Host {
    running: Option<Running>,
    /// The audio thread's work queue once a plugin runs: the reader forwards blocks to it
    /// directly, so opening an editor (which can take a while on the plugin's main thread)
    /// never starves the sound.
    work: Arc<Mutex<Option<Sender<Work>>>>,
}

impl Host {
    fn editor_open(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| running.effect.editor_open())
    }

    fn handle(&mut self, message: ToHost, output: &Output) -> Option<FromHost> {
        match message {
            ToHost::Start {
                library,
                id,
                state,
                config,
                instrument,
            } => {
                plog!(
                    "host {} start '{id}' of {}: instrument {instrument}, {} bytes of settings",
                    crate::HOST_NAME,
                    library.display(),
                    state.len()
                );
                let started = self
                    .start(&library, &id, &state, config, instrument, output)
                    .map_err(|e| e.to_string());
                plog!("host started: {started:?}");
                Some(FromHost::Started(started))
            }
            ToHost::Process {
                params,
                notes,
                transport,
                left,
                right,
                offline,
            } => match &self.running {
                Some(running) => {
                    let _ = running.work.send(Work::Block {
                        params,
                        notes,
                        transport,
                        left,
                        right,
                        offline,
                    });
                    None
                }
                None => Some(FromHost::Processed(Err("no plugin is running".into()))),
            },
            ToHost::Reset => {
                if let Some(running) = &self.running {
                    let _ = running.work.send(Work::Reset);
                }
                None
            }
            ToHost::OpenEditor {
                title,
                scale,
                parent,
            } => Some(FromHost::EditorOpened(match &mut self.running {
                Some(running) => {
                    let opened = running.effect.open_editor(&title, scale, parent);
                    plog!("host editor opened: {opened:?}");
                    opened.map_err(|e| e.to_string())
                }
                None => Err("no plugin is running".into()),
            })),
            ToHost::CloseEditor => {
                let running = self.running.as_mut()?;
                if !running.effect.editor_open() {
                    return None;
                }
                running.effect.close_editor();
                send_state(running, output);
                Some(FromHost::EditorClosed)
            }
            ToHost::Describe { library, id, state } => {
                Some(FromHost::Described(describe(&library, &id, &state)))
            }
            ToHost::Scan { library } => Some(FromHost::Scanned(
                Library::open(&library)
                    .map(|library| library.plugins())
                    .map_err(|e| e.to_string()),
            )),
            ToHost::GetState => {
                // Even unchanged: the app waits for the answer before it saves. A plugin that
                // cannot give them keeps those it had.
                let running = self.running.as_mut()?;
                let saved = running.effect.save_state();
                plog!("host settings asked: {:?}", saved.as_ref().map(Vec::len));
                if let Ok(state) = saved {
                    running.sent_state = state;
                }
                Some(FromHost::State(running.sent_state.clone()))
            }
            ToHost::Quit => None,
        }
    }

    fn start(
        &mut self,
        library: &std::path::Path,
        id: &str,
        state: &[u8],
        config: crate::AudioConfig,
        instrument: bool,
        output: &Output,
    ) -> Result<u32, PluginError> {
        let library = Library::open(library)?;
        let mut effect = if instrument {
            Effect::new_instrument(&library, id)?
        } else {
            Effect::new(&library, id)?
        };
        if !state.is_empty() {
            effect.load_state(state)?;
        }
        // After activation: a VST3 plugin reports its latency once it is set up.
        let processor = effect.activate(config)?;
        let latency = effect.latency();
        let (work, jobs) = mpsc::channel();
        let output = Arc::clone(output);
        let audio = std::thread::Builder::new()
            .name("host audio".into())
            .spawn(move || run_audio(processor, &jobs, &output))
            .map_err(|e| PluginError::Process(e.to_string()))?;
        // Only once the audio thread runs: a sender to a thread that never started would
        // swallow every sound block without an answer.
        *self.work.lock().unwrap_or_else(PoisonError::into_inner) = Some(work.clone());
        self.running = Some(Running {
            effect,
            work,
            audio,
            config,
            latency,
            sent_state: state.to_vec(),
        });
        Ok(latency)
    }

    /// The plugin's main-thread requests, its editor's timers and window events, and its
    /// settings sent back when its editor closes. Not while it is open: the app asks for
    /// them (`GetState`) before it saves, as DAWs take a plugin's state.
    fn look_after(&mut self, output: &Output) {
        let Some(running) = &mut self.running else {
            return;
        };
        let requests = running.effect.idle();
        if requests.restart || requests.latency_changed {
            plog!(
                "host restarts the plugin: restart asked {}, latency changed {}",
                requests.restart,
                requests.latency_changed
            );
            self.restart(output);
        }
        let Some(running) = &mut self.running else {
            return;
        };
        if !running.effect.editor_open() {
            return;
        }
        if running.effect.tick() {
            // The user closed the window.
            send_state(running, output);
            let _ = send(output, &FromHost::EditorClosed);
        }
    }

    /// Deactivates the plugin and activates it again (it asked to, or its latency changed
    /// while it plays), between two blocks: the blocks sent meanwhile wait in the queue.
    /// The app is told its new latency (its mixer makes up the new amount).
    fn restart(&mut self, output: &Output) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        // The reader waits while the queue is swapped (blocks keep their order).
        let mut queue = self.work.lock().unwrap_or_else(PoisonError::into_inner);
        *queue = None;
        drop(running.work);
        let Ok(processor) = running.audio.join() else {
            drop(queue);
            let _ = send(
                output,
                &FromHost::Processed(Err("the plugin's sound stopped while restarting".into())),
            );
            return;
        };
        running.effect.deactivate(processor);
        let processor = match running.effect.activate(running.config) {
            Ok(processor) => processor,
            Err(error) => {
                drop(queue);
                let _ = send(output, &FromHost::Processed(Err(error.to_string())));
                return;
            }
        };
        let latency = running.effect.latency();
        let (work, jobs) = mpsc::channel();
        let audio_output = Arc::clone(output);
        let Ok(audio) = std::thread::Builder::new()
            .name("host audio".into())
            .spawn(move || run_audio(processor, &jobs, &audio_output))
        else {
            drop(queue);
            let _ = send(
                output,
                &FromHost::Processed(Err("the plugin's sound could not start again".into())),
            );
            return;
        };
        *queue = Some(work.clone());
        drop(queue);
        if latency != running.latency {
            let _ = send(output, &FromHost::Latency(latency));
        }
        self.running = Some(Running {
            work,
            audio,
            latency,
            ..running
        });
    }

    fn finish(&mut self) {
        *self.work.lock().unwrap_or_else(PoisonError::into_inner) = None;
        if let Some(mut running) = self.running.take() {
            running.effect.close_editor();
            drop(running.work);
            if let Ok(processor) = running.audio.join() {
                running.effect.deactivate(processor);
            }
        }
    }
}

/// Sends the plugin's settings if they differ from those last sent.
fn send_state(running: &mut Running, output: &Output) {
    if let Ok(state) = running.effect.save_state()
        && running.sent_state != state
    {
        let _ = send(output, &FromHost::State(state.clone()));
        running.sent_state = state;
    }
}

fn run_audio(mut processor: Processor, jobs: &Receiver<Work>, output: &Output) -> Processor {
    while let Ok(job) = jobs.recv() {
        match job {
            Work::Reset => processor.reset(),
            Work::Block {
                params,
                mut notes,
                transport,
                mut left,
                mut right,
                offline,
            } => {
                processor.set_offline(offline);
                processor.set_transport(transport);
                for (id, value) in params {
                    processor.set_param(id, value);
                }
                // In time order, ends before starts at the same frame (the app sends them
                // so; a host never trusts it).
                notes.sort_unstable_by_key(crate::Note::order);
                let result = processor
                    .process_notes(&mut left, &mut right, &notes)
                    .map(|()| (left, right))
                    .map_err(|e| e.to_string());
                if let Err(why) = &result {
                    plog!("host block failed: {why}");
                }
                if !send(output, &FromHost::Processed(result)) {
                    break;
                }
            }
        }
    }
    processor
}

type Described = Result<
    (
        crate::PluginInfo,
        Vec<crate::Param>,
        Vec<f64>,
        Vec<String>,
        u32,
    ),
    String,
>;

fn describe(library: &std::path::Path, id: &str, state: &[u8]) -> Described {
    let described = (|| {
        let library = Library::open(library)?;
        let info = library
            .plugins()
            .into_iter()
            .find(|info| info.id == id)
            .ok_or_else(|| PluginError::NotFound(id.to_owned()))?;
        // An instrument without an audio input is not an effect, but is described alike.
        let mut effect = match Effect::new(&library, id) {
            Ok(effect) => effect,
            Err(PluginError::Unsupported { .. }) => Effect::new_instrument(&library, id)?,
            Err(error) => return Err(error),
        };
        if !state.is_empty() {
            effect.load_state(state)?;
        }
        let params = effect.params();
        let values: Vec<f64> = params
            .iter()
            .map(|param| effect.value(param.id).unwrap_or(param.default))
            .collect();
        // The plugin's own text for each value ("250 Hz", "-6.0 dB"), when it has one.
        let texts = params
            .iter()
            .zip(values.iter())
            .map(|(param, value)| effect.value_text(param.id, *value).unwrap_or_default())
            .collect();
        Ok::<_, PluginError>((info, params, values, texts, effect.latency()))
    })();
    described.map_err(|e| e.to_string())
}
