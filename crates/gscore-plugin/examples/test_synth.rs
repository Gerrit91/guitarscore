//! GuitarScore's test instrument: a CLAP library the tests open as they would a user's
//! synthesizer. A sine voice per note, stereo out and no audio input, played by note-on
//! and note-off events and retuned by the tuning note expression, so plugin instruments can
//! be tested without any plugin installed. One parameter, "Level" (0 to 1).
//!
//! UNSAFE EXCEPTION (project decision, 2026-11-26, design note
//! `docs/milestones/m24-design-plugin-hosting.md`): a CLAP library must export its entry symbol
//! `clap_entry` unmangled, which Rust counts as unsafe code. The symbol comes from clack's
//! `clack_export_entry!`; nothing else here is unsafe. Built by `cargo test` as a cdylib example,
//! never shipped.
#![allow(unsafe_code)]

// An example sees all of its package's dependencies; the plugin uses only the plugin side.
use clack_host as _;
use gscore_plugin as _;
use thiserror as _;
// The host side's dependencies (VST3, X11), used by the library, not by this plugin.
#[cfg(all(unix, not(target_os = "macos")))]
use libc as _;
use libloading as _;
use vst3 as _;
#[cfg(all(unix, not(target_os = "macos")))]
use x11rb as _;

use std::ffi::CStr;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPorts,
    PluginAudioPortsImpl,
};
use clack_extensions::note_ports::{
    NoteDialect, NoteDialects, NotePortInfo, NotePortInfoWriter, PluginNotePorts,
    PluginNotePortsImpl,
};
use clack_extensions::params::{
    ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, PluginAudioProcessorParams,
    PluginMainThreadParams, PluginParams,
};
use clack_plugin::events::event_types::{
    NoteExpressionEvent, NoteExpressionType, NoteOffEvent, NoteOnEvent, ParamValueEvent,
};
use clack_plugin::prelude::*;

/// The plugin's id, as the tests look for it.
const ID: &str = "org.guitarscore.test.synth";
/// The level parameter's id.
const LEVEL: u32 = 1;
/// Notes sounding at once.
const VOICES: usize = 16;

struct TestSynth;

impl Plugin for TestSynth {
    type AudioProcessor<'a> = Processor<'a>;
    type Shared<'a> = Shared;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&Shared>) {
        builder
            .register::<PluginParams>()
            .register::<PluginAudioPorts>()
            .register::<PluginNotePorts>();
    }
}

impl DefaultPluginFactory for TestSynth {
    fn get_descriptor() -> PluginDescriptor {
        use clack_plugin::plugin::features::{INSTRUMENT, STEREO, SYNTHESIZER};
        PluginDescriptor::new(ID, "GuitarScore Test Synth")
            .with_vendor("GuitarScore")
            .with_version("1.0.0")
            .with_features([INSTRUMENT, SYNTHESIZER, STEREO])
    }

    fn new_shared(_host: HostSharedHandle<'_>) -> Result<Shared, PluginError> {
        Ok(Shared {
            level: AtomicU64::new(0.5_f64.to_bits()),
        })
    }

    fn new_main_thread<'a>(
        _host: HostMainThreadHandle<'a>,
        shared: &'a Shared,
    ) -> Result<MainThread<'a>, PluginError> {
        Ok(MainThread { shared })
    }
}

struct Shared {
    level: AtomicU64,
}

impl Shared {
    fn level(&self) -> f64 {
        f64::from_bits(self.level.load(Ordering::Relaxed))
    }

    fn set_level(&self, value: f64) {
        self.level
            .store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

impl PluginShared<'_> for Shared {}

struct MainThread<'a> {
    shared: &'a Shared,
}

impl<'a> PluginMainThread<'a, Shared> for MainThread<'a> {}

impl PluginMainThreadParams for MainThread<'_> {
    fn count(&self) -> u32 {
        1
    }

    fn get_info(&self, index: u32, info: &mut ParamInfoWriter) {
        if index == 0 {
            info.set(&ParamInfo {
                id: ClapId::new(LEVEL),
                flags: ParamInfoFlags::IS_AUTOMATABLE,
                cookie: Default::default(),
                name: b"Level",
                module: b"",
                min_value: 0.0,
                max_value: 1.0,
                default_value: 0.5,
            });
        }
    }

    fn get_value(&self, id: ClapId) -> Option<f64> {
        (id.get() == LEVEL).then(|| self.shared.level())
    }

    fn value_to_text(
        &self,
        _id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        write!(writer, "{value:.2}")
    }

    fn text_to_value(&self, _id: ClapId, text: &CStr) -> Option<f64> {
        text.to_str().ok()?.parse().ok()
    }

    fn flush(&self, input: &InputEvents, _output: &mut OutputEvents) {
        for event in input {
            if let Some(change) = event.as_event::<ParamValueEvent>()
                && change.param_id().map(|id| id.get()) == Some(LEVEL)
            {
                self.shared.set_level(change.value());
            }
        }
    }
}

impl PluginAudioPortsImpl for MainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(!is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        if index == 0 && !is_input {
            writer.set(&AudioPortInfo {
                id: ClapId::new(0),
                name: b"Out",
                channel_count: 2,
                flags: AudioPortFlags::IS_MAIN,
                port_type: Some(AudioPortType::STEREO),
                in_place_pair: None,
            });
        }
    }
}

impl PluginNotePortsImpl for MainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut NotePortInfoWriter) {
        if index == 0 && is_input {
            writer.set(&NotePortInfo {
                id: ClapId::new(0),
                name: b"Notes",
                supported_dialects: NoteDialects::CLAP,
                preferred_dialect: Some(NoteDialect::Clap),
            });
        }
    }
}

/// One sounding note.
#[derive(Clone, Copy)]
struct Voice {
    id: i32,
    key: u16,
    velocity: f64,
    tuning: f64,
    phase: f64,
}

struct Processor<'a> {
    shared: &'a Shared,
    rate: f64,
    voices: [Option<Voice>; VOICES],
}

impl Processor<'_> {
    fn handle(&mut self, event: &UnknownEvent) {
        if let Some(on) = event.as_event::<NoteOnEvent>() {
            let key = on.pckn().key.into_specific().unwrap_or(60);
            let id = on.pckn().note_id.into_specific().map_or(-1, |id| id as i32);
            if let Some(slot) = self.voices.iter_mut().find(|voice| voice.is_none()) {
                *slot = Some(Voice {
                    id,
                    key,
                    velocity: on.velocity(),
                    tuning: 0.0,
                    phase: 0.0,
                });
            }
        } else if let Some(off) = event.as_event::<NoteOffEvent>() {
            let key = off.pckn().key.into_specific();
            let id = off.pckn().note_id.into_specific().map(|id| id as i32);
            for slot in &mut self.voices {
                if slot.is_some_and(|voice| match id {
                    Some(id) => voice.id == id,
                    None => Some(voice.key) == key,
                }) {
                    *slot = None;
                }
            }
        } else if let Some(expression) = event.as_event::<NoteExpressionEvent>()
            && expression.expression_type() == Some(NoteExpressionType::Tuning)
        {
            let id = expression
                .pckn()
                .note_id
                .into_specific()
                .map(|id| id as i32);
            for voice in self.voices.iter_mut().flatten() {
                if Some(voice.id) == id {
                    voice.tuning = expression.value();
                }
            }
        } else if let Some(change) = event.as_event::<ParamValueEvent>()
            && change.param_id().map(|id| id.get()) == Some(LEVEL)
        {
            self.shared.set_level(change.value());
        }
    }

    /// One frame of every voice.
    fn frame(&mut self) -> f32 {
        let level = self.shared.level();
        let mut sum = 0.0;
        for voice in self.voices.iter_mut().flatten() {
            let hz = 440.0 * ((f64::from(voice.key) + voice.tuning - 69.0) / 12.0).exp2();
            sum += (voice.phase * std::f64::consts::TAU).sin() * voice.velocity * level;
            voice.phase = (voice.phase + hz / self.rate).fract();
        }
        sum as f32
    }
}

impl<'a> PluginAudioProcessor<'a, Shared, MainThread<'a>> for Processor<'a> {
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        _main_thread: &MainThread<'a>,
        shared: &'a Shared,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        Ok(Self {
            shared,
            rate: config.sample_rate.max(1.0),
            voices: [None; VOICES],
        })
    }

    fn process(
        &mut self,
        _process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let frames = audio.frames_count() as usize;
        let mut output = [[0.0_f32; 1024]; 2];
        let mut pending = events.input.iter().peekable();
        for index in 0..frames.min(1024) {
            while let Some(event) = pending.next_if(|e| e.header().time() as usize <= index) {
                self.handle(event);
            }
            let sample = self.frame();
            for side in &mut output {
                if let Some(slot) = side.get_mut(index) {
                    *slot = sample;
                }
            }
        }
        for event in pending {
            self.handle(event);
        }
        for mut port in &mut audio {
            let Some(channels) = port.channels()?.into_f32() else {
                continue;
            };
            for (channel, pair) in channels.into_iter().enumerate() {
                let [left, right] = &output;
                let source = if channel == 0 { left } else { right };
                match pair {
                    ChannelPair::OutputOnly(out) | ChannelPair::InputOutput(_, out) => {
                        for (o, s) in out.iter_mut().zip(source.iter()) {
                            *o = *s;
                        }
                    }
                    ChannelPair::InPlace(buffer) => {
                        for (o, s) in buffer.iter_mut().zip(source.iter()) {
                            *o = *s;
                        }
                    }
                    ChannelPair::InputOnly(_) => {}
                }
            }
        }
        Ok(ProcessStatus::Continue)
    }

    fn reset(&mut self) {
        self.voices = [None; VOICES];
    }
}

impl PluginAudioProcessorParams for Processor<'_> {
    fn flush(&mut self, input: &InputEvents, _output: &mut OutputEvents) {
        for event in input {
            self.handle(event);
        }
    }
}

clack_export_entry!(SinglePluginEntry<TestSynth>);
