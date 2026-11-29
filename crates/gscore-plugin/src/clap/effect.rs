//! A plugin used as an effect: its main-thread side ([`Effect`]: parameters, settings,
//! activation) and its audio side ([`Processor`]: stereo sound in, stereo sound out).
//!
//! CLAP's thread rules: an [`Effect`] stays on the thread that made it (it is not `Send`);
//! the [`Processor`] goes to the audio thread and comes back to [`Effect::deactivate`].

use std::fmt;
use std::sync::atomic::Ordering;

use clack_extensions::audio_ports::AudioPortInfoBuffer;
use clack_extensions::note_ports::{NoteDialects, NotePortInfoBuffer};
use clack_extensions::params::{ParamInfoBuffer, ParamInfoFlags};
use clack_host::events::event_types::{
    MidiEvent, NoteExpressionEvent, NoteExpressionType, NoteOffEvent, NoteOnEvent, ParamValueEvent,
    TransportEvent, TransportFlags,
};
use clack_host::events::{EventFlags, EventHeader};
use clack_host::prelude::*;
use clack_host::utils::{BeatTime, SecondsTime};

use crate::clap::Library;
use crate::clap::host::{GsHost, MainThread, Shared};
use crate::effect::Requests;
use crate::{AudioConfig, MAX_NOTES, Note, NoteKind, Param, Transport};
use crate::{HOST_NAME, PluginError};

/// A plugin's ports are capped at this many (a hostile plugin must not make us allocate
/// without bounds)...
const MAX_PORTS: u32 = 16;
/// ...each with at most this many channels.
const MAX_CHANNELS: u32 = 32;
/// Parameter changes queued between two blocks; more are dropped (the latest wins on the
/// next change).
const MAX_PENDING: usize = 256;
/// The longest settings blob read back from a plugin (64 MiB).
const MAX_STATE: usize = 64 << 20;

/// The channels of each audio port, main port first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Ports {
    inputs: Vec<u32>,
    outputs: Vec<u32>,
}

/// A plugin made from a library, used as an effect. Drop it on the thread that made it.
pub(crate) struct Effect {
    id: String,
    pub(crate) instance: PluginInstance<GsHost>,
    ports: Ports,
    /// An instrument that takes only MIDI: its notes go as MIDI, bends as pitch bend.
    midi: bool,
    /// While its editor's window is looked for to be kept above the app (no parent window:
    /// Wayland), until when, and the last look.
    pub(crate) keep_above: Option<(std::time::Instant, std::time::Instant)>,
}

impl fmt::Debug for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Effect")
            .field("id", &self.id)
            .field("ports", &self.ports)
            .finish_non_exhaustive()
    }
}

impl Effect {
    /// Makes the plugin `id` of `library`. Fails for a plugin without a stereo or mono
    /// input and output (an instrument, an analyzer).
    pub(crate) fn new(library: &Library, id: &str) -> Result<Self, PluginError> {
        Self::make(library, id, false)
    }

    /// Makes the plugin `id` of `library` an instrument: notes in, sound out (an audio
    /// input, if it has one, gets silence). Fails for a plugin without an audio output.
    pub(crate) fn new_instrument(library: &Library, id: &str) -> Result<Self, PluginError> {
        Self::make(library, id, true)
    }

    fn make(library: &Library, id: &str, instrument: bool) -> Result<Self, PluginError> {
        let start = |reason: String| PluginError::Start {
            id: id.to_owned(),
            reason,
        };
        let c_id = std::ffi::CString::new(id).map_err(|_| PluginError::NotFound(id.to_owned()))?;
        if !library.plugins().iter().any(|p| p.id == id) {
            return Err(PluginError::NotFound(id.to_owned()));
        }
        let info = HostInfo::new(
            HOST_NAME,
            HOST_NAME,
            "https://github.com/Gerrit91/guitarscore",
            gscore_version_text(),
        )
        .map_err(|e| start(e.to_string()))?;
        let mut instance = PluginInstance::<GsHost>::new(
            |_| Shared::default(),
            |shared| MainThread::new(shared),
            library.entry(),
            &c_id,
            &info,
        )
        .map_err(|e| start(e.to_string()))?;
        let ports = ports(&mut instance);
        let usable = |channels: &[u32]| channels.first().is_some_and(|&c| c > 0);
        if instrument && !usable(&ports.outputs) {
            return Err(PluginError::Unsupported {
                id: id.to_owned(),
                reason: "it has no audio output to play a track with".into(),
            });
        }
        if !instrument && (!usable(&ports.inputs) || !usable(&ports.outputs)) {
            return Err(PluginError::Unsupported {
                id: id.to_owned(),
                reason: "it has no audio input and output to put in a sound chain".into(),
            });
        }
        let midi = instrument && takes_only_midi(&mut instance);
        Ok(Self {
            id: id.to_owned(),
            instance,
            ports,
            midi,
            keep_above: None,
        })
    }

    /// The plugin's id.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    /// Starts the plugin for `config`; its sound runs through the [`Processor`] returned.
    /// One processor at a time: give it back to [`Self::deactivate`] before activating
    /// again (a new sample rate, a restart the plugin asked for).
    pub(crate) fn activate(&mut self, config: AudioConfig) -> Result<Processor, PluginError> {
        let max_frames = config.max_frames.clamp(1, 1 << 16);
        let configuration = PluginAudioConfiguration {
            sample_rate: f64::from(config.sample_rate),
            min_frames_count: 1,
            max_frames_count: max_frames,
        };
        let stopped = self
            .instance
            .activate(|_, _| (), configuration)
            .map_err(|e| PluginError::Start {
                id: self.id.clone(),
                reason: e.to_string(),
            })?;
        let frames = max_frames as usize;
        let buffers = |channels: &[u32]| -> Vec<Vec<Vec<f32>>> {
            channels
                .iter()
                .map(|&c| (0..c).map(|_| vec![0.0; frames]).collect())
                .collect()
        };
        let total = |channels: &[u32]| channels.iter().map(|&c| c as usize).sum::<usize>();
        self.instance.access_shared_handler(|h| {
            h.restart.store(false, Ordering::Release);
        });
        Ok(Processor {
            audio: stopped.into(),
            inputs: buffers(&self.ports.inputs),
            outputs: buffers(&self.ports.outputs),
            input_ports: AudioPorts::with_capacity(
                total(&self.ports.inputs),
                self.ports.inputs.len(),
            ),
            output_ports: AudioPorts::with_capacity(
                total(&self.ports.outputs),
                self.ports.outputs.len(),
            ),
            events: EventBuffer::with_capacity(MAX_PENDING + MAX_NOTES),
            output_events: EventBuffer::with_capacity(MAX_PENDING),
            pending: Vec::with_capacity(MAX_PENDING),
            max_frames: frames,
            steady_time: 0,
            failed: false,
            transport: Transport::default(),
            midi: self.midi,
            bent: false,
        })
    }

    /// Stops the plugin: `processor` must be the one [`Self::activate`] returned.
    pub(crate) fn deactivate(&mut self, processor: Processor) {
        let stopped = processor.audio.into_stopped();
        if stopped.matches(&self.instance) {
            self.instance.deactivate(stopped);
        }
    }

    /// The plugin's parameters.
    pub(crate) fn params(&mut self) -> Vec<Param> {
        let Some(params) = self
            .instance
            .access_shared_handler(|h| h.params.get().copied().flatten())
        else {
            return Vec::new();
        };
        let handle = self.instance.plugin_handle();
        let mut buffer = ParamInfoBuffer::new();
        let text = |bytes: &[u8]| {
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(bytes.get(..end).unwrap_or_default()).into_owned()
        };
        (0..params.count(&handle))
            .filter_map(|index| {
                let info = params.get_info(&handle, index, &mut buffer)?;
                Some(Param {
                    id: info.id.get(),
                    name: text(info.name),
                    module: text(info.module),
                    min: info.min_value,
                    max: info.max_value,
                    default: info.default_value,
                    stepped: info.flags.contains(ParamInfoFlags::IS_STEPPED),
                    hidden: info.flags.contains(ParamInfoFlags::IS_HIDDEN),
                    read_only: info.flags.contains(ParamInfoFlags::IS_READONLY),
                })
            })
            .collect()
    }

    /// A parameter's current value.
    pub(crate) fn value(&mut self, id: u32) -> Option<f64> {
        let params = self
            .instance
            .access_shared_handler(|h| h.params.get().copied().flatten())?;
        params.get_value(&self.instance.plugin_handle(), ClapId::new(id))
    }

    /// The plugin's own text for `value` of parameter `id` ("-6.0 dB").
    pub(crate) fn value_text(&mut self, id: u32, value: f64) -> Option<String> {
        let params = self
            .instance
            .access_shared_handler(|h| h.params.get().copied().flatten())?;
        let mut buffer = [0_u8; 128];
        let text = params
            .value_to_text(
                &self.instance.plugin_handle(),
                ClapId::new(id),
                value,
                &mut buffer,
            )
            .ok()?;
        Some(String::from_utf8_lossy(text).into_owned())
    }

    /// The plugin's settings, as its own opaque blob (kept with the tone or the song).
    pub(crate) fn save_state(&mut self) -> Result<Vec<u8>, PluginError> {
        let fail = |reason: String| PluginError::State {
            action: "saved",
            reason,
        };
        let state = self
            .instance
            .access_shared_handler(|h| h.state.get().copied().flatten())
            .ok_or_else(|| fail("the plugin cannot save its settings".into()))?;
        let mut blob = Capped(Vec::new());
        state
            .save(&self.instance.plugin_handle(), &mut blob)
            .map_err(|e| fail(e.to_string()))?;
        self.instance
            .access_shared_handler(|h| h.dirty.store(false, Ordering::Release));
        Ok(blob.0)
    }

    /// Gives the plugin back settings that [`Self::save_state`] made.
    pub(crate) fn load_state(&mut self, blob: &[u8]) -> Result<(), PluginError> {
        let fail = |reason: String| PluginError::State {
            action: "loaded",
            reason,
        };
        let state = self
            .instance
            .access_shared_handler(|h| h.state.get().copied().flatten())
            .ok_or_else(|| fail("the plugin cannot load settings".into()))?;
        state
            .load(
                &self.instance.plugin_handle(),
                &mut std::io::Cursor::new(blob),
            )
            .map_err(|e| fail(e.to_string()))
    }

    /// How many frames late the plugin's sound comes out (to be made up for).
    pub(crate) fn latency(&mut self) -> u32 {
        self.instance.access_shared_handler(|h| {
            h.latency_changed.store(false, Ordering::Release);
        });
        let Some(latency) = self
            .instance
            .access_shared_handler(|h| h.latency.get().copied().flatten())
        else {
            return 0;
        };
        latency.get(&self.instance.plugin_handle())
    }

    /// Handles what the plugin asked for since the last call (its main-thread callback);
    /// call it regularly on the effect's thread. Returns what needs the owner's action.
    pub(crate) fn idle(&mut self) -> Requests {
        let callback = self
            .instance
            .access_shared_handler(|h| h.callback.swap(false, Ordering::AcqRel));
        if callback {
            self.instance.call_on_main_thread_callback();
        }
        self.instance.access_shared_handler(|h| Requests {
            restart: h.restart.load(Ordering::Acquire),
            changed: h.dirty.load(Ordering::Acquire),
            params_changed: h.rescan.swap(false, Ordering::AcqRel),
            latency_changed: h.latency_changed.load(Ordering::Acquire),
            log: h.take_log(),
        })
    }
}

/// The audio side of an active [`Effect`]. Every buffer it needs is made when the effect
/// is activated: processing allocates nothing (unless the plugin itself does).
pub(crate) struct Processor {
    audio: PluginAudioProcessor<GsHost>,
    /// Per port, per channel, `max_frames` samples.
    inputs: Vec<Vec<Vec<f32>>>,
    outputs: Vec<Vec<Vec<f32>>>,
    input_ports: AudioPorts,
    output_ports: AudioPorts,
    events: EventBuffer,
    output_events: EventBuffer,
    pending: Vec<(u32, f64)>,
    max_frames: usize,
    steady_time: u64,
    failed: bool,
    /// Where the song is, told to the plugin with each block.
    transport: Transport,
    /// Notes go as MIDI (see [`Effect`]); the pitch wheel is away from its centre.
    midi: bool,
    bent: bool,
}

impl fmt::Debug for Processor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Processor")
            .field("max_frames", &self.max_frames)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl Processor {
    /// Sets parameter `id` to `value` from the next block on.
    pub(crate) fn set_param(&mut self, id: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        if let Some(slot) = self.pending.iter_mut().find(|(pending, _)| *pending == id) {
            slot.1 = value;
        } else if self.pending.len() < MAX_PENDING {
            self.pending.push((id, value));
        }
    }

    /// Forgets the sound so far (a stop, a jump): tails and delay lines are cleared.
    pub(crate) fn reset(&mut self) {
        if let Ok(started) = self.audio.as_started_mut() {
            started.reset();
        }
    }

    /// Rendering faster than real time: CLAP has no offline flag in its transport; a
    /// plugin renders the same either way.
    pub(crate) fn set_offline(&mut self, _offline: bool) {}

    /// Where the song is from the next block on.
    pub(crate) fn set_transport(&mut self, transport: Transport) {
        self.transport = transport;
    }

    /// Whether the plugin failed while processing: it is bypassed from then on.
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// Runs `left` and `right` through the plugin, in place. Equally long slices; a mono
    /// plugin gets their mix and its sound goes to both. After a failure the sound passes
    /// unchanged.
    /// `notes` (sorted by frame, counted from the start of `left`) are played in it.
    pub(crate) fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        notes: &[Note],
    ) -> Result<(), PluginError> {
        if self.failed {
            return Ok(());
        }
        let frames = left.len().min(right.len());
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(self.max_frames);
            let end = done + n;
            let (Some(l), Some(r)) = (left.get_mut(done..end), right.get_mut(done..end)) else {
                break;
            };
            // The notes of this part; those past the end of the sound go in its last part.
            let last = end >= frames;
            let part = notes.iter().filter(|note| {
                let at = note.at as usize;
                at >= done && (at < end || last)
            });
            if let Err(error) = self.block(l, r, part, done) {
                self.failed = true;
                return Err(error);
            }
            done = end;
        }
        Ok(())
    }

    fn block<'n>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        notes: impl Iterator<Item = &'n Note>,
        offset: usize,
    ) -> Result<(), PluginError> {
        let n = left.len();
        // The main input gets the sound (a mono one both sides' mix); further channels
        // and side-chain ports get silence.
        for (port, channels) in self.inputs.iter_mut().enumerate() {
            let mono = channels.len() == 1;
            for (index, channel) in channels.iter_mut().enumerate() {
                let samples = channel.get_mut(..n).unwrap_or_default();
                match (port, index) {
                    (0, 0) if mono => {
                        for ((m, l), r) in samples.iter_mut().zip(left.iter()).zip(right.iter()) {
                            *m = (l + r) * 0.5;
                        }
                    }
                    (0, 0) => samples.copy_from_slice(left),
                    (0, 1) => samples.copy_from_slice(right),
                    _ => samples.fill(0.0),
                }
            }
        }
        self.events.clear();
        for (id, value) in self.pending.drain(..) {
            self.events.push(&ParamValueEvent::new(
                0,
                ClapId::new(id),
                Pckn::match_all(),
                value,
            ));
        }
        let last = u32::try_from(n.saturating_sub(1)).unwrap_or(u32::MAX);
        for note in notes {
            let time = u32::try_from((note.at as usize).saturating_sub(offset))
                .unwrap_or(last)
                .min(last);
            if self.midi {
                midi_events(&mut self.events, &mut self.bent, time, note);
                continue;
            }
            // CLAP note ids are non-negative `i32`s.
            let pckn = Pckn::new(0u16, 0u16, u16::from(note.key), note.id & 0x7FFF_FFFF);
            match note.kind {
                NoteKind::On { velocity } => {
                    self.events
                        .push(&NoteOnEvent::new(time, pckn, f64::from(velocity)));
                }
                NoteKind::Off => self.events.push(&NoteOffEvent::new(time, pckn, 0.0)),
                NoteKind::Tuning { semitones } => self.events.push(&NoteExpressionEvent::new(
                    time,
                    pckn,
                    NoteExpressionType::Tuning,
                    f64::from(semitones),
                )),
            }
        }
        self.output_events.clear();
        let input = self
            .input_ports
            .with_input_buffers(self.inputs.iter_mut().map(|port| AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_input_only(port.iter_mut().map(|channel| {
                    InputChannel::variable(channel.get_mut(..n).unwrap_or_default())
                })),
            }));
        let mut output = self
            .output_ports
            .with_output_buffers(self.outputs.iter_mut().map(|port| {
                AudioPortBuffer {
                    latency: 0,
                    channels: AudioPortBufferType::f32_output_only(
                        port.iter_mut()
                            .map(|channel| channel.get_mut(..n).unwrap_or_default()),
                    ),
                }
            }));
        let transport = transport_event(&self.transport);
        let started = self
            .audio
            .ensure_processing_started()
            .map_err(|e| PluginError::Process(e.to_string()))?;
        started
            .process(
                &input,
                &mut output,
                &InputEvents::from_buffer(&self.events),
                &mut OutputEvents::from_buffer(&mut self.output_events),
                Some(self.steady_time),
                Some(&transport),
            )
            .map_err(|e| PluginError::Process(e.to_string()))?;
        self.steady_time = self.steady_time.saturating_add(n as u64);
        let main = self.outputs.first();
        let first = main.and_then(|port| port.first());
        let second = main.and_then(|port| port.get(1)).or(first);
        if let (Some(a), Some(b)) = (first, second) {
            left.copy_from_slice(a.get(..n).unwrap_or_default());
            right.copy_from_slice(b.get(..n).unwrap_or_default());
        }
        Ok(())
    }
}

/// MIDI's pitch bend range assumed for a MIDI-only instrument, in semitones (MIDI's
/// default; the plugin's own setting decides).
const MIDI_BEND_RANGE: f32 = 2.0;

/// `note` as MIDI on channel 1 for a plugin that takes only MIDI: note on and off, and a
/// pitch move as the pitch wheel (the whole channel's, MIDI has no other). A note started
/// after a bend gets the wheel back to its centre first.
fn midi_events(events: &mut EventBuffer, bent: &mut bool, time: u32, note: &Note) {
    let key = note.key.min(127);
    let wheel = |events: &mut EventBuffer, semitones: f32| {
        let value = (8192.0 + semitones / MIDI_BEND_RANGE * 8192.0)
            .round()
            .clamp(0.0, 16383.0);
        let value = value as u16;
        let (lsb, msb) = ((value & 0x7F) as u8, (value >> 7) as u8);
        events.push(&MidiEvent::new(time, 0, [0xE0, lsb, msb]));
    };
    match note.kind {
        NoteKind::On { velocity } => {
            if *bent {
                wheel(events, 0.0);
                *bent = false;
            }
            let velocity = (velocity.clamp(0.0, 1.0) * 127.0).round().max(1.0) as u8;
            events.push(&MidiEvent::new(time, 0, [0x90, key, velocity]));
        }
        NoteKind::Off => events.push(&MidiEvent::new(time, 0, [0x80, key, 0])),
        NoteKind::Tuning { semitones } => {
            wheel(events, semitones);
            *bent = semitones.abs() > 1e-3;
        }
    }
}

/// Whether the instrument's first note input takes MIDI and not CLAP's own notes.
fn takes_only_midi(instance: &mut PluginInstance<GsHost>) -> bool {
    let Some(note_ports) =
        instance.access_shared_handler(|h| h.note_ports.get().copied().flatten())
    else {
        return false;
    };
    let handle = instance.plugin_handle();
    if note_ports.count(&handle, true) == 0 {
        return false;
    }
    let mut buffer = NotePortInfoBuffer::new();
    note_ports
        .get(&handle, 0, true, &mut buffer)
        .is_some_and(|info| {
            !info.supported_dialects.contains(NoteDialects::CLAP)
                && info.supported_dialects.contains(NoteDialects::MIDI)
        })
}

/// CLAP's transport for `transport`: tempo, the beat timeline and the time signature (no
/// seconds timeline, no loop).
fn transport_event(transport: &Transport) -> TransportEvent {
    let mut flags = TransportFlags::HAS_TEMPO
        | TransportFlags::HAS_BEATS_TIMELINE
        | TransportFlags::HAS_TIME_SIGNATURE;
    if transport.playing {
        flags |= TransportFlags::IS_PLAYING;
    }
    TransportEvent {
        header: EventHeader::new_core(0, EventFlags::empty()),
        flags,
        song_pos_beats: BeatTime::from_float(transport.beats),
        song_pos_seconds: SecondsTime::from_int(0),
        tempo: transport.tempo,
        tempo_inc: 0.0,
        loop_start_beats: BeatTime::from_int(0),
        loop_end_beats: BeatTime::from_int(0),
        loop_start_seconds: SecondsTime::from_int(0),
        loop_end_seconds: SecondsTime::from_int(0),
        bar_start: BeatTime::from_float(transport.bar_start),
        bar_number: transport.bar,
        time_signature_numerator: transport.numerator,
        time_signature_denominator: transport.denominator,
    }
}

/// The ports of a plugin (one stereo port each way if it does not say).
fn ports(instance: &mut PluginInstance<GsHost>) -> Ports {
    let Some(audio_ports) =
        instance.access_shared_handler(|h| h.audio_ports.get().copied().flatten())
    else {
        return Ports {
            inputs: vec![2],
            outputs: vec![2],
        };
    };
    let handle = instance.plugin_handle();
    let mut buffer = AudioPortInfoBuffer::new();
    let mut side = |is_input: bool| -> Vec<u32> {
        let count = audio_ports.count(&handle, is_input).min(MAX_PORTS);
        (0..count)
            .map(|index| {
                audio_ports
                    .get(&handle, index, is_input, &mut buffer)
                    .map_or(0, |info| info.channel_count.min(MAX_CHANNELS))
            })
            .collect()
    };
    Ports {
        inputs: side(true),
        outputs: side(false),
    }
}

/// The version text plugins see.
fn gscore_version_text() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A settings blob being written, refused past [`MAX_STATE`].
struct Capped(Vec<u8>);

impl std::io::Write for Capped {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.0.len().saturating_add(data.len()) > MAX_STATE {
            return Err(std::io::Error::other("the settings are too large"));
        }
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn midi(events: &EventBuffer) -> Vec<[u8; 3]> {
        events
            .iter()
            .filter_map(|event| event.as_event::<MidiEvent>().map(|midi| midi.data()))
            .collect()
    }

    #[test]
    fn a_midi_only_instrument_gets_notes_and_bends_as_midi() {
        let mut events = EventBuffer::with_capacity(16);
        let mut bent = false;
        let note = |kind| Note {
            at: 0,
            id: 1,
            key: 45,
            kind,
        };
        midi_events(
            &mut events,
            &mut bent,
            0,
            &note(NoteKind::On { velocity: 1.0 }),
        );
        // A whole tone up: the wheel's top at MIDI's 2 semitones.
        midi_events(
            &mut events,
            &mut bent,
            3,
            &note(NoteKind::Tuning { semitones: 2.0 }),
        );
        midi_events(&mut events, &mut bent, 5, &note(NoteKind::Off));
        // The next note starts with the wheel centred again.
        midi_events(
            &mut events,
            &mut bent,
            9,
            &note(NoteKind::On { velocity: 0.5 }),
        );
        assert_eq!(
            midi(&events),
            vec![
                [0x90, 45, 127],
                [0xE0, 0x7F, 0x7F],
                [0x80, 45, 0],
                [0xE0, 0x00, 0x40],
                [0x90, 45, 64],
            ]
        );
        assert!(!bent);
    }
}
