//! A plugin used as an effect, whichever format it is: its main-thread side ([`Effect`]:
//! parameters, settings, activation, editor) and its audio side ([`Processor`]: stereo
//! sound in, stereo sound out).
//!
//! CLAP and VST3 differ in almost every call, so each format keeps its own implementation
//! (`crate::clap`, `crate::vst3`) and this file only chooses between them. Thread rules:
//! an [`Effect`] stays on the thread that made it (it is not `Send`); the [`Processor`]
//! goes to the audio thread and comes back to [`Effect::deactivate`].

use std::fmt;

use crate::{Library, Note, PluginError, PluginInfo, clap, vst3};

/// The sound a plugin is activated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioConfig {
    pub sample_rate: u32,
    /// The longest block [`Processor::process`] hands the plugin at once; longer buffers
    /// are split.
    pub max_frames: u32,
}

/// One of a plugin's parameters, as its own description says.
///
/// Values are plain values for CLAP and normalized ones (0 to 1) for VST3: either way the
/// plugin takes them as they are, and the parameter view shows them as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub id: u32,
    pub name: String,
    /// The group the plugin puts it in ("Filter/Low"), empty for none.
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Whole steps only (a switch, a choice).
    pub stepped: bool,
    /// Not for users (the plugin's own bookkeeping).
    pub hidden: bool,
    pub read_only: bool,
}

/// A plugin's description as a host answers it: the plugin, its parameters, their values,
/// the plugin's own text for each value, and its latency.
pub type Description = (PluginInfo, Vec<Param>, Vec<f64>, Vec<String>, u32);

/// What a plugin asked its owner for (see [`Effect::idle`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requests {
    /// Deactivate and activate it again.
    pub restart: bool,
    /// Its settings changed since they were last saved.
    pub changed: bool,
    /// Its parameters' list or ranges changed: read [`Effect::params`] again.
    pub params_changed: bool,
    /// Its latency changed: read [`Effect::latency`] again.
    pub latency_changed: bool,
    /// Lines it logged.
    pub log: Vec<String>,
}

/// A plugin made from a library, used as an effect. Drop it on the thread that made it.
pub struct Effect {
    id: String,
    pub(crate) kind: Kind,
    /// Its editor is open (see `editor.rs`).
    pub(crate) editor_open: bool,
}

pub(crate) enum Kind {
    Clap(clap::Effect),
    Vst3(vst3::Effect),
}

impl fmt::Debug for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Effect")
            .field("id", &self.id)
            .field("editor_open", &self.editor_open)
            .finish_non_exhaustive()
    }
}

impl Effect {
    /// Makes the plugin `id` of `library`. Fails for a plugin without a stereo or mono
    /// input and output (an instrument, an analyzer).
    pub fn new(library: &Library, id: &str) -> Result<Self, PluginError> {
        let kind = match library.format() {
            crate::Format::Clap => Kind::Clap(clap::Effect::new(library.clap()?, id)?),
            crate::Format::Vst3 => Kind::Vst3(vst3::Effect::new(library.vst3()?, id)?),
        };
        Ok(Self {
            id: id.to_owned(),
            kind,
            editor_open: false,
        })
    }

    /// Makes the plugin `id` of `library` an instrument: a sound source played by notes
    /// ([`Processor::process_notes`]). Its audio input, if it has one, gets silence. Fails
    /// for a plugin without an audio output.
    pub fn new_instrument(library: &Library, id: &str) -> Result<Self, PluginError> {
        let kind = match library.format() {
            crate::Format::Clap => Kind::Clap(clap::Effect::new_instrument(library.clap()?, id)?),
            crate::Format::Vst3 => Kind::Vst3(vst3::Effect::new_instrument(library.vst3()?, id)?),
        };
        Ok(Self {
            id: id.to_owned(),
            kind,
            editor_open: false,
        })
    }

    /// The plugin's id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Starts the plugin for `config`; its sound runs through the [`Processor`] returned.
    /// One processor at a time: give it back to [`Self::deactivate`] before activating
    /// again (a new sample rate, a restart the plugin asked for).
    pub fn activate(&mut self, config: AudioConfig) -> Result<Processor, PluginError> {
        let inner = match &mut self.kind {
            Kind::Clap(effect) => Inner::Clap(effect.activate(config)?),
            Kind::Vst3(effect) => Inner::Vst3(effect.activate(config)?),
        };
        Ok(Processor { inner })
    }

    /// Stops the plugin: `processor` must be the one [`Self::activate`] returned.
    pub fn deactivate(&mut self, processor: Processor) {
        match (&mut self.kind, processor.inner) {
            (Kind::Clap(effect), Inner::Clap(processor)) => effect.deactivate(processor),
            (Kind::Vst3(effect), Inner::Vst3(processor)) => effect.deactivate(processor),
            // A processor of another plugin: nothing it could stop safely.
            _ => {}
        }
    }

    /// The plugin's parameters.
    pub fn params(&mut self) -> Vec<Param> {
        match &mut self.kind {
            Kind::Clap(effect) => effect.params(),
            Kind::Vst3(effect) => effect.params(),
        }
    }

    /// A parameter's current value.
    pub fn value(&mut self, id: u32) -> Option<f64> {
        match &mut self.kind {
            Kind::Clap(effect) => effect.value(id),
            Kind::Vst3(effect) => effect.value(id),
        }
    }

    /// The plugin's own text for `value` of parameter `id` ("-6.0 dB").
    pub fn value_text(&mut self, id: u32, value: f64) -> Option<String> {
        match &mut self.kind {
            Kind::Clap(effect) => effect.value_text(id, value),
            Kind::Vst3(effect) => effect.value_text(id, value),
        }
    }

    /// The plugin's settings, as its own opaque blob (kept with the tone or the song).
    /// VST3 blobs are tagged with their format; CLAP's are the plugin's own bytes.
    pub fn save_state(&mut self) -> Result<Vec<u8>, PluginError> {
        match &mut self.kind {
            Kind::Clap(effect) => effect.save_state(),
            Kind::Vst3(effect) => effect.save_state(),
        }
    }

    /// Gives the plugin back settings that [`Self::save_state`] made.
    pub fn load_state(&mut self, blob: &[u8]) -> Result<(), PluginError> {
        match &mut self.kind {
            Kind::Clap(effect) => effect.load_state(blob),
            Kind::Vst3(effect) => effect.load_state(blob),
        }
    }

    /// How many frames late the plugin's sound comes out (to be made up for).
    pub fn latency(&mut self) -> u32 {
        match &mut self.kind {
            Kind::Clap(effect) => effect.latency(),
            Kind::Vst3(effect) => effect.latency(),
        }
    }

    /// Handles what the plugin asked for since the last call (its main-thread callback);
    /// call it regularly on the effect's thread. Returns what needs the owner's action.
    pub fn idle(&mut self) -> Requests {
        match &mut self.kind {
            Kind::Clap(effect) => effect.idle(),
            Kind::Vst3(effect) => effect.idle(),
        }
    }
}

/// The audio side of an active [`Effect`]. Every buffer it needs is made when the effect
/// is activated: processing allocates nothing (unless the plugin itself does).
pub struct Processor {
    inner: Inner,
}

enum Inner {
    Clap(clap::Processor),
    Vst3(vst3::Processor),
}

impl fmt::Debug for Processor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.inner {
            Inner::Clap(processor) => f.debug_tuple("Clap").field(processor).finish(),
            Inner::Vst3(processor) => f.debug_tuple("Vst3").field(processor).finish(),
        }
    }
}

impl Processor {
    /// Sets parameter `id` to `value` from the next block on.
    pub fn set_param(&mut self, id: u32, value: f64) {
        match &mut self.inner {
            Inner::Clap(processor) => processor.set_param(id, value),
            Inner::Vst3(processor) => processor.set_param(id, value),
        }
    }

    /// Forgets the sound so far (a stop, a jump): tails and delay lines are cleared.
    pub fn reset(&mut self) {
        match &mut self.inner {
            Inner::Clap(processor) => processor.reset(),
            Inner::Vst3(processor) => processor.reset(),
        }
    }

    /// Whether the plugin failed while processing: it is bypassed from then on.
    pub fn failed(&self) -> bool {
        match &self.inner {
            Inner::Clap(processor) => processor.failed(),
            Inner::Vst3(processor) => processor.failed(),
        }
    }

    /// Where the song is from the next block on (tempo, position, time signature).
    pub fn set_transport(&mut self, transport: crate::Transport) {
        match &mut self.inner {
            Inner::Clap(processor) => processor.set_transport(transport),
            Inner::Vst3(processor) => processor.set_transport(transport),
        }
    }

    /// Renders faster than real time (an export): the plugin is told it runs offline.
    pub fn set_offline(&mut self, offline: bool) {
        match &mut self.inner {
            Inner::Clap(processor) => processor.set_offline(offline),
            Inner::Vst3(processor) => processor.set_offline(offline),
        }
    }

    /// Runs `left` and `right` through the plugin, in place. Equally long slices; a mono
    /// plugin gets their mix and its sound goes to both. After a failure the sound passes
    /// unchanged.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), PluginError> {
        self.process_notes(left, right, &[])
    }

    /// As [`Self::process`], with `notes` played in the block (their `at` frames count from
    /// the start of `left`; sorted by frame, as [`Note`]s come from the host's wire). An
    /// instrument's sound replaces what `left` and `right` held.
    pub fn process_notes(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        notes: &[Note],
    ) -> Result<(), PluginError> {
        match &mut self.inner {
            Inner::Clap(processor) => processor.process(left, right, notes),
            Inner::Vst3(processor) => processor.process(left, right, notes),
        }
    }
}
