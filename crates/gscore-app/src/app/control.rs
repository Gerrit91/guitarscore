//! The automation channel's app side (M26): the method table that turns a JSON request
//! into an action on the open app, and the replies.
//!
//! Requests arrive in [`gscore_automation::Link`]'s channel (a thread per connection, so
//! the socket never blocks the UI) and are drained at the top of every frame. Anything
//! that takes longer than a frame — opening a song, rendering audio, reading back a
//! screenshot — becomes a [`Pending`] entry and is answered when it settles, so a slow
//! request never stalls drawing. The methods are documented in `docs/automation.md`.
//!
//! Split by job: `navigation` (open, cursor, play) and `media` (screenshot, audio render);
//! this file holds the channel, the dispatch table and the state the methods report.
//!
//! Development only: [`GuitarScoreApp::attach_control`] is called by the binary only when
//! `--control` was given, and the binary refuses that flag in a release build.

mod access;
mod input;
mod media;
mod navigation;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gscore_automation::{Inbound, Link, Reply};
use gscore_play::PlayState;
use serde_json::{Value, json};

use super::GuitarScoreApp;

/// How long opening a song may take before the request fails.
const OPEN_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a screenshot may take.
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the tail of a rendered bar range keeps ringing.
const AUDIO_TAIL_SECONDS: f64 = 0.25;
/// The largest PNG returned as base64 without a path: a reply line is capped at 8 MiB,
/// and base64 grows by a third. A bigger screenshot must be written to a file.
const MAX_INLINE_PNG: usize = 5 * 1024 * 1024;

/// What an agent can call, for `app.info`.
const METHODS: &[(&str, &str)] = &[
    ("app.info", "The protocol version and every method."),
    (
        "app.state",
        "The open songs, the active one, its cursor, playback and meters.",
    ),
    (
        "app.issues",
        "The active song's model issues: bars that are not filled, a string with two notes, and so on.",
    ),
    (
        "song.open",
        "Open a song file and make it active: {\"path\": \"...\"}.",
    ),
    (
        "cursor.set",
        "Move the cursor: {\"measure\": 11, \"track\": 1, \"beat\": 0, \"string\": 1}.",
    ),
    (
        "play",
        "Play from a bar, optionally looping a range: {\"from_measure\": 11, \"to_measure\": 12}.",
    ),
    ("stop", "Stop playback."),
    (
        "screenshot",
        "The window as a PNG: {\"path\": \"...\"} writes it, without a path returns base64.",
    ),
    (
        "audio.render",
        "Render a bar range to a WAV file: {\"from_measure\": 11, \"to_measure\": 12, \"path\": \"...\"}.",
    ),
    (
        "ui.click",
        "Click in the window: {\"x\": 100, \"y\": 60, \"button\": \"left\", \"count\": 1}, or on a control: {\"name\": \"Play\", \"role\"?, \"within\"?, \"index\"?}.",
    ),
    (
        "ui.key",
        "Press a key: {\"key\": \"A\", \"text\": \"a\", \"shift\": true}; egui's key names.",
    ),
    (
        "ui.find",
        "Find a control by its accessible name: {\"name\": \"Play\", \"role\": \"Button\", \"within\": \"...\", \"index\": 0}; its rect is in points.",
    ),
    (
        "ui.drag",
        "Drag with a button down: {\"from\": {\"x\": 10, \"y\": 10}, \"to\": {\"x\": 80, \"y\": 10}, \"steps\": 8}.",
    ),
];

/// The app's control channel, once one was attached.
#[derive(Debug)]
pub(super) struct Control {
    link: Link,
    connection_path: Option<PathBuf>,
    /// Requests that need more than one frame to answer.
    pending: Vec<Pending>,
    /// The number of the last one ([`Pending::ticket`]).
    tickets: u64,
    /// What finished on another thread (audio, a screenshot).
    completions: Receiver<Completion>,
    completion_tx: Sender<Completion>,
    /// Synthetic input waiting for the next frame to start.
    queued_input: Option<QueuedInput>,
    /// The input the running frame injected, and the request to answer when it has drawn.
    injected_reply: Option<(u64, Sender<Reply>)>,
    /// The named controls of the last frame drawn, for `ui.find` and clicks by name.
    controls: Option<Vec<access::Named>>,
}

/// One `ui.*` request's events, before the next frame processes them.
#[derive(Debug)]
struct QueuedInput {
    id: u64,
    events: Vec<egui::Event>,
    modifiers: egui::Modifiers,
    reply: Sender<Reply>,
}

/// One request waiting for its answer.
#[derive(Debug)]
struct Pending {
    /// The client's number for the request: two clients may use the same one.
    id: u64,
    /// This app's own number for it.
    ticket: u64,
    /// Where the reply goes; the connection thread is waiting for it.
    reply: Sender<Reply>,
    deadline: crate::Instant,
    kind: PendingKind,
}

/// What the request is waiting for.
#[derive(Debug)]
enum PendingKind {
    /// A song being opened, and the file it must appear as.
    Open(PathBuf),
    /// A screenshot being read back from the renderer.
    Screenshot,
    /// Audio being rendered on a worker thread.
    Audio,
}

/// A request that finished off the UI thread.
#[derive(Debug)]
struct Completion {
    ticket: u64,
    result: Result<Value, String>,
}

/// Where work off the UI thread reports: it sends its [`Completion`] and asks for a frame,
/// since neither the renderer's screenshot callback nor a worker thread repaints an idle
/// window, and the reply would otherwise wait for the next mouse move.
#[derive(Debug, Clone)]
struct Completer {
    sender: Sender<Completion>,
    waker: gscore_automation::server::Waker,
}

impl Completer {
    /// Reports `result` for the pending request `ticket` and wakes the app to answer it.
    fn finish(&self, ticket: u64, result: Result<Value, String>) {
        let _ = self.sender.send(Completion { ticket, result });
        self.waker.wake();
    }
}

impl Control {
    /// Parks request `id` for at most `wait`; its ticket.
    fn park(&mut self, id: u64, reply: Sender<Reply>, wait: Duration, kind: PendingKind) -> u64 {
        self.tickets = self.tickets.wrapping_add(1);
        let now = crate::Instant::now();
        self.pending.push(Pending {
            id,
            ticket: self.tickets,
            reply,
            deadline: now.checked_add(wait).unwrap_or(now),
            kind,
        });
        self.tickets
    }

    /// A handle for work that finishes off the UI thread.
    fn completer(&self) -> Completer {
        Completer {
            sender: self.completion_tx.clone(),
            waker: self.link.waker().clone(),
        }
    }

    fn new(link: Link, connection_path: Option<PathBuf>) -> Self {
        let (completion_tx, completions) = mpsc::channel();
        Control {
            link,
            connection_path,
            pending: Vec::new(),
            tickets: 0,
            completions,
            completion_tx,
            queued_input: None,
            injected_reply: None,
            controls: None,
        }
    }
}

impl GuitarScoreApp {
    /// Starts answering control requests from `link` (M26). The link has been listening
    /// since `--control`, so requests may already be waiting; they are answered from the
    /// next frame. `connection_path` is where the app published its address and token.
    pub fn attach_control(&mut self, link: Link, connection_path: Option<PathBuf>) {
        // eframe repaints only on input: a request that arrives while the window is idle
        // must ask for a frame, or it would wait for the next mouse move. The context is
        // set on the first frame (`poll_control`), when it is known.
        self.control = Some(Control::new(link, connection_path));
    }

    /// The control channel's address while it listens.
    pub fn control_address(&self) -> Option<SocketAddr> {
        self.control.as_ref().map(|control| control.link.addr())
    }

    /// The control channel's token while it listens (for the app to publish).
    pub fn control_token(&self) -> Option<&str> {
        self.control.as_ref().map(|control| control.link.token())
    }

    /// The file the app published its channel in, if any (removed on exit).
    pub fn control_connection_path(&self) -> Option<&Path> {
        self.control
            .as_ref()
            .and_then(|control| control.connection_path.as_deref())
    }

    /// Drains requests and finished work; called at the top of every frame.
    pub(super) fn poll_control(&mut self, ctx: &egui::Context) {
        // Keep the waker current: the context exists only once the app runs.
        if let Some(control) = self.control.as_ref()
            && !control.link.waker().is_set()
        {
            let ctx = ctx.clone();
            control.link.waker().set(move || ctx.request_repaint());
        }
        let Some(control) = self.control.as_ref() else {
            return;
        };
        // Named controls come from egui's AccessKit tree, built only while it is on.
        ctx.enable_accesskit();
        let completed: Vec<Completion> = control.completions.try_iter().collect();
        let received: Vec<Inbound> = std::iter::from_fn(|| control.link.try_recv()).collect();
        for completion in completed {
            self.finish_control(completion);
        }
        for inbound in received {
            self.start_control(inbound, ctx);
        }
        self.poll_control_pending();
    }

    /// Answers a request that already ran on another thread.
    fn finish_control(&mut self, completion: Completion) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        let Some(index) = control
            .pending
            .iter()
            .position(|pending| pending.ticket == completion.ticket)
        else {
            return;
        };
        let pending = control.pending.remove(index);
        let reply = match completion.result {
            Ok(value) => Reply::ok(pending.id, value),
            Err(message) => Reply::failed(pending.id, "failed", message),
        };
        let _ = pending.reply.send(reply);
    }

    /// Runs one request now, or parks it until it can be answered.
    fn start_control(&mut self, inbound: Inbound, ctx: &egui::Context) {
        let Inbound { request, reply } = inbound;
        let id = request.id;
        let method = request.method.as_str();
        let params = &request.params;
        let result = match method {
            "app.info" => Ok(Some(json!({
                "protocol": 1,
                "version": gscore_version::VERSION,
                "release": gscore_version::RELEASE,
                "methods": METHODS.iter().map(|(name, description)| json!({
                    "name": name,
                    "description": description,
                })).collect::<Vec<_>>(),
            }))),
            "app.state" => Ok(Some(self.control_state())),
            "app.issues" => Ok(Some(self.control_issues())),
            "song.open" => {
                self.start_control_open(id, reply, params, ctx);
                return;
            }
            "cursor.set" => self.control_set_cursor(params).map(|()| None),
            "play" => self.control_play(params).map(|()| None),
            "stop" => {
                self.stop_playback();
                Ok(None)
            }
            "screenshot" => {
                self.start_control_screenshot(id, reply, params, ctx);
                return;
            }
            "audio.render" => {
                self.start_control_audio(id, reply, params);
                return;
            }
            "ui.find" => self.control_find(params).map(Some),
            "ui.click" | "ui.key" | "ui.drag" => {
                let input = match method {
                    "ui.click" => match self.control_click_params(params) {
                        Ok(params) => input::click(&params),
                        Err((code, message)) => {
                            let _ = reply.send(Reply::failed(id, code, message));
                            return;
                        }
                    },
                    "ui.key" => input::key(params),
                    _ => input::drag(params),
                };
                self.queue_control_input(id, reply, input, ctx);
                return;
            }
            other => Err((
                "unknown-method".to_owned(),
                format!("{other} is not a method; app.info lists them"),
            )),
        };
        match result {
            Ok(Some(value)) => {
                let _ = reply.send(Reply::ok(id, value));
            }
            Ok(None) => {
                let _ = reply.send(Reply::ok(id, self.control_state()));
            }
            Err((code, message)) => {
                let _ = reply.send(Reply::failed(id, code, message));
            }
        }
    }

    /// Answers open, screenshot and audio requests that have settled or timed out.
    fn poll_control_pending(&mut self) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        let now = crate::Instant::now();
        let mut pending = std::mem::take(&mut control.pending);
        let mut staying = Vec::with_capacity(pending.len());
        let mut open_done: Vec<usize> = Vec::new();
        for (index, entry) in pending.iter().enumerate() {
            if let PendingKind::Open(path) = &entry.kind {
                // A tab appearing is the success; the app's own open runs in the
                // background and pushes the tab when it is done. Without a tab and with
                // nothing running, the open failed (its message is behind the bell).
                let arrived = self.find_open_tab(path).is_some();
                let failed = !arrived
                    && (now > entry.deadline
                        || (!self.tasks.busy() && self.tasks.opening_path().is_none()));
                if arrived || failed {
                    open_done.push(index);
                }
            } else if now > entry.deadline {
                open_done.push(index);
            }
        }
        for (index, entry) in pending.drain(..).enumerate() {
            if !open_done.contains(&index) {
                staying.push(entry);
                continue;
            }
            let reply = match &entry.kind {
                PendingKind::Open(path) => {
                    if let Some(tab) = self.find_open_tab(path) {
                        self.switch_tab(tab);
                        Reply::ok(entry.id, self.control_state())
                    } else {
                        let message = self
                            .notice
                            .clone()
                            .unwrap_or_else(|| format!("{} could not be opened", path.display()));
                        Reply::failed(entry.id, "failed", message)
                    }
                }
                PendingKind::Screenshot => Reply::failed(
                    entry.id,
                    "timeout",
                    "the window did not produce a screenshot",
                ),
                PendingKind::Audio => {
                    Reply::failed(entry.id, "timeout", "the audio was not rendered in time")
                }
            };
            let _ = entry.reply.send(reply);
        }
        if let Some(control) = self.control.as_mut() {
            control.pending = staying;
        }
    }

    /// Parks a synthetic input for the next frame; a bad parameter is answered at once.
    fn queue_control_input(
        &mut self,
        id: u64,
        reply: Sender<Reply>,
        input: Result<input::Injected, String>,
        ctx: &egui::Context,
    ) {
        let input = match input {
            Ok(input) => input,
            Err(message) => {
                let _ = reply.send(Reply::failed(id, "bad-params", message));
                return;
            }
        };
        let Some(control) = self.control.as_mut() else {
            let _ = reply.send(Reply::failed(
                id,
                "failed",
                "the control channel is not attached",
            ));
            return;
        };
        if control.queued_input.is_some() || control.injected_reply.is_some() {
            let _ = reply.send(Reply::failed(
                id,
                "busy",
                "another synthetic input is still waiting for its frame",
            ));
            return;
        }
        control.queued_input = Some(QueuedInput {
            id,
            events: input.events,
            modifiers: input.modifiers,
            reply,
        });
        // The window may be idle: ask for the frame the input goes into.
        ctx.request_repaint();
    }

    /// Hands a waiting `ui.click`/`ui.key`/`ui.drag` to egui, at the start of the frame
    /// (`eframe::App::raw_input_hook`), as a person's input would have arrived.
    pub(super) fn inject_control_input(
        &mut self,
        ctx: &egui::Context,
        raw_input: &mut egui::RawInput,
    ) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        let Some(queued) = control.queued_input.take() else {
            return;
        };
        // The held modifiers, then the events that use them (egui tracks the modifiers
        // from their own event).
        raw_input
            .events
            .push(egui::Event::ModifiersChanged(queued.modifiers));
        raw_input.events.extend(queued.events);
        control.injected_reply = Some((queued.id, queued.reply));
        // A copy this frame makes stays off the system clipboard.
        super::set_synthetic_input(ctx, true);
    }

    /// `ui.find`: the control `params` name, from the last frame drawn.
    fn control_find(&self, params: &Value) -> Result<Value, (String, String)> {
        let target = access::Target::from_params(params)
            .map_err(|message| ("bad-params".to_owned(), message))?
            .ok_or_else(|| {
                (
                    "bad-params".to_owned(),
                    "\"name\" must name the control".to_owned(),
                )
            })?;
        let controls = self.control.as_ref().and_then(|c| c.controls.as_deref());
        target
            .find(controls)
            .map(access::Named::describe)
            .map_err(|missed| (missed.code.to_owned(), missed.message))
    }

    /// A `ui.click`'s parameters with a named control turned into its centre (`x`, `y`);
    /// without a `name` they stay as they are.
    fn control_click_params(&self, params: &Value) -> Result<Value, (String, String)> {
        let target = access::Target::from_params(params)
            .map_err(|message| ("bad-params".to_owned(), message))?;
        let Some(target) = target else {
            return Ok(params.clone());
        };
        if params.get("x").is_some() || params.get("y").is_some() {
            return Err((
                "bad-params".to_owned(),
                "give either \"name\" or \"x\" and \"y\"".to_owned(),
            ));
        }
        let controls = self.control.as_ref().and_then(|c| c.controls.as_deref());
        let point = target
            .find(controls)
            .and_then(access::Named::click_point)
            .map_err(|missed| (missed.code.to_owned(), missed.message))?;
        let mut params = params.clone();
        if let Some(object) = params.as_object_mut() {
            object.insert("x".to_owned(), json!(point.x));
            object.insert("y".to_owned(), json!(point.y));
        }
        Ok(params)
    }

    /// Answers the request whose input this frame processed, after the frame has drawn, so
    /// its reply describes the state the click or key produced. Keeps the frame's named
    /// controls first: egui takes its AccessKit tree away when the frame ends.
    pub(super) fn answer_control_input(&mut self, ctx: &egui::Context) {
        let Some(control) = self.control.as_mut() else {
            return;
        };
        if let Some(controls) = access::snapshot(ctx) {
            control.controls = Some(controls);
        }
        let Some((id, reply)) = control.injected_reply.take() else {
            return;
        };
        super::set_synthetic_input(ctx, false);
        let _ = reply.send(Reply::ok(id, self.control_state()));
    }

    /// The state `app.state` reports.
    fn control_state(&self) -> Value {
        let songs: Vec<Value> = (0..self.tab_count())
            .filter_map(|index| {
                let document = self.tab_document(index)?;
                let song = document.song();
                Some(json!({
                    "index": index,
                    "path": document.path().to_string_lossy(),
                    "title": song.title(),
                    "measures": song.measure_count(),
                    "tracks": song.track_count(),
                    "dirty": document.is_dirty(),
                }))
            })
            .collect();
        let active = self.active_tab();
        let cursor = self.document().map(|document| {
            let cursor = document.editor().cursor();
            json!({
                "track": cursor.track.get().saturating_add(1),
                "measure": cursor.measure.get().saturating_add(1),
                "beat": cursor.beat.get(),
                "string": cursor.string,
            })
        });
        let selection = self.selection().map(|selection| {
            json!({
                "from_measure": selection.start().saturating_add(1),
                "to_measure": selection.end().saturating_add(1),
                "track": selection.track.map(|track| track.saturating_add(1)),
            })
        });
        let playing = match self.playback.state() {
            PlayState::Playing => "playing",
            PlayState::Paused => "paused",
            PlayState::Stopped => "stopped",
        };
        let output = match self.playback.output() {
            crate::playback::Output::Synth(_) => "synth",
            crate::playback::Output::Midi(_) => "midi",
        };
        let mut audio = json!({
            "output": output,
            "soundfont": self.playback.soundfont_name(),
            "device": self.playback.device_name().map(|name| name.to_owned()),
            "modelled_guitars": self.playback.modelled_guitars(),
            "sample_rate": self.playback.sample_rate(),
        });
        if let Some(meters) = self.playback.meters() {
            let tracks: Vec<Value> = (0..self
                .document()
                .map_or(0, |document| document.song().track_count()))
                .map(|track| level(&meters.track(track)))
                .collect();
            if let Some(object) = audio.as_object_mut() {
                object.insert(
                    "meters".to_owned(),
                    json!({
                        "master": level(&meters.master()),
                        "reverb": level(&meters.reverb()),
                        "compressor": level(&meters.compressor()),
                        "chorus": level(&meters.chorus()),
                        "tracks": tracks,
                    }),
                );
            }
        }
        json!({
            "version": gscore_version::VERSION,
            "active": active,
            "songs": songs,
            "cursor": cursor,
            "selection": selection,
            "playback": {
                "state": playing,
                "tick": self.playback.position(),
                "measure": self.playback.current_measure(),
                "loop": self.playback.loop_selection(),
                "speed": self.playback.speed(),
            },
            "audio": audio,
            "notice": self.notice.clone(),
        })
    }

    /// The active song's model issues, with their place (1-based for people).
    fn control_issues(&self) -> Value {
        let Some(document) = self.document() else {
            return json!({
                "path": Value::Null,
                "count": 0,
                "issues": Vec::<Value>::new(),
            });
        };
        let issues: Vec<Value> = document
            .song()
            .issues()
            .iter()
            .map(|issue| {
                json!({
                    "text": issue.to_string(),
                    "track": issue.track.get().saturating_add(1),
                    "measure": issue.measure.get().saturating_add(1),
                    "voice": issue.voice.get().saturating_add(1),
                    "beat": issue.beat.map(|beat| beat.get()),
                })
            })
            .collect();
        json!({
            "path": document.path().to_string_lossy(),
            "count": issues.len(),
            "issues": issues,
        })
    }
}

/// A meter reading as JSON.
fn level(level: &gscore_audio::Level) -> Value {
    json!({
        "left": level.left,
        "right": level.right,
        "mark_left": level.mark_left,
        "mark_right": level.mark_right,
    })
}

/// A whole-number parameter; negative, fractional or non-numeric values are errors.
fn number(params: &Value, name: &str) -> Result<Option<usize>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| format!("\"{name}\" must be a whole number of at least 0")),
    }
}

/// A true/false parameter.
fn boolean(params: &Value, name: &str) -> Result<Option<bool>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("\"{name}\" must be true or false")),
    }
}

/// A text parameter.
fn text<'a>(params: &'a Value, name: &str) -> Result<Option<&'a str>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("\"{name}\" must be text")),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )]

    use super::*;

    #[test]
    fn parameters_are_checked_and_named() {
        let params = json!({"measure": 11, "loop": false, "path": "/tmp/x"});
        assert_eq!(number(&params, "measure").unwrap(), Some(11));
        assert_eq!(number(&params, "beat").unwrap(), None);
        assert_eq!(boolean(&params, "loop").unwrap(), Some(false));
        assert_eq!(text(&params, "path").unwrap(), Some("/tmp/x"));

        let error = number(&json!({"measure": -1}), "measure").unwrap_err();
        assert!(error.contains("measure"), "{error}");
        assert!(number(&json!({"measure": 1.5}), "measure").is_err());
        assert!(number(&json!({"measure": "11"}), "measure").is_err());
        assert!(boolean(&json!({"loop": 1}), "loop").is_err());
        assert!(text(&json!({"path": 3}), "path").is_err());
    }
}
