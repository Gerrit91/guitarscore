//! Audio and MIDI output backends implementing `gscore_play::Player`. Only this crate may
//! use device crates: `midir` for MIDI output, `cpal` and `rustysynth` for the internal
//! synthesizer.
//!
//! Every backend runs on its own thread; the UI talks to it through a bounded channel, so a
//! slow or failing device never blocks editing (AGENTS.md section 2 and section 5,
//! decision 9). If output fails, playback stops with an error and editing continues.

// Native device backends. In a browser, `gscore-audio`'s synth engine is compiled into an
// AudioWorklet (see `docs/web.md`) and there is no MIDI port list.
#[cfg(not(target_arch = "wasm32"))]
mod midi_in;
#[cfg(not(target_arch = "wasm32"))]
mod midi_out;
// The metronome's own click (the synth engine plays it in a browser too).
pub mod capture;
mod chains;
mod click;
mod compensation;
mod drum_kit;
pub use drum_kit::{DrumKit, DrumKitLoading, load_drum_kit};
#[cfg(not(target_arch = "wasm32"))]
mod cores;
mod guitars;
pub mod hardware_loop;
mod instruments;
#[cfg(not(target_arch = "wasm32"))]
mod interface;
#[cfg(not(target_arch = "wasm32"))]
pub mod loop_board;
mod loop_click;
#[cfg(not(target_arch = "wasm32"))]
pub mod loop_probe;
pub use instruments::{Instrument, InstrumentEvent, InstrumentNote, InstrumentSource, Player};
#[cfg(not(target_arch = "wasm32"))]
pub use interface::{Interface, interface};
mod limiter;
mod loudness;
pub use loudness::{LoudnessMeter, RenderChoices, integrated_loudness, measure_loudness};
mod meters;
mod mixer;
mod note_cursor;
mod spectrum;
pub use mixer::{Bus, LOUDNESS_RANGE_DB};
pub use spectrum::{SPECTRUM_BANDS, SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB};

/// The kit part a General MIDI drum note is mixed in: 0 kick, 1 snare, 2 hi-hat, 3 toms,
/// 4 cymbals, 5 the rest (the order of a drum track's parts).
pub fn drum_part(key: u8) -> usize {
    rustysynth::drum_part(i32::from(key))
}
#[cfg(not(target_arch = "wasm32"))]
mod clock;
mod sf3;
#[cfg(any(target_arch = "wasm32", test))]
mod web_clock;
pub use sf3::{expand as expand_sf3, expand_with_progress as expand_sf3_with_progress, is_sf3};
#[cfg(not(target_arch = "wasm32"))]
mod side_by_side;
mod sound_wire;
mod soundfont;
mod stem_names;
#[cfg(not(target_arch = "wasm32"))]
pub use side_by_side::side_by_side;
pub use stem_names::{
    BUS_STEM_NAMES, STEM_PATTERN, STEM_PATTERN_WORDS, StemName, distinct_file_names, stem_names,
};
#[cfg(not(target_arch = "wasm32"))]
mod output_device;
#[cfg(not(target_arch = "wasm32"))]
mod plugin_block;
// The recording played along with, as a voice of the synth engine (M27).
mod recording_pitch;
mod recording_voice;
pub use recording_pitch::MAX_RECORDING_PITCH;
pub use recording_voice::Clip;
mod align;
pub use align::{AlignError, AutoSync, Timing, align_recording, align_recording_near};
// Audio export in FLAC, MP3, Ogg Vorbis and M4A (craft-audio's encoders) besides WAV.
mod audio_file;
pub use audio_file::AudioFileFormat;
#[cfg(not(target_arch = "wasm32"))]
pub use audio_file::{compressed_recording, write_audio_file};
// Recordings to play along with (M27); the browser decodes them with its own decoder.
mod recording;
#[cfg(not(target_arch = "wasm32"))]
pub use plugin_block::{PluginControl, PluginSource, StateRequest};
pub use recording::{
    MAX_RECORDING_BYTES, MAX_RECORDING_RATE, MAX_RECORDING_SECONDS, PEAK_FRAMES,
    RECORDING_EXTENSIONS, Recording, RecordingError, check_size as check_recording_size,
    recording_from_channels,
};
#[cfg(not(target_arch = "wasm32"))]
pub use recording::{decode_recording, decode_recording_bytes};
mod synth;
#[cfg(not(target_arch = "wasm32"))]
pub use output_device::{InputDevice, OutputDevice, input_devices, output_devices};
pub mod input_reading;
#[cfg(target_arch = "wasm32")]
mod microphone_web;
pub mod pitch_detector;
#[cfg(not(target_arch = "wasm32"))]
mod synth_player;
#[cfg(feature = "test-support")]
pub mod testing;
mod transport;
#[cfg(not(target_arch = "wasm32"))]
pub mod tuner;
#[cfg(not(target_arch = "wasm32"))]
pub mod tuner_input;
#[cfg(target_arch = "wasm32")]
mod tuner_web;
#[cfg(target_arch = "wasm32")]
pub use microphone_web::{BrowserInput, BrowserInputs, Microphone, MicrophoneInfo, MicrophoneList};
mod wav;

pub use chains::{
    MAX_TONES, chain_is_empty, drum_room_knobs, drum_room_spec, prepare_chain, prepare_drum_room,
};
pub use meters::{Level, Meters};
#[cfg(not(target_arch = "wasm32"))]
pub use midi_in::{MidiIn, midi_input_ports};
#[cfg(not(target_arch = "wasm32"))]
pub use midi_out::{MidiOutPlayer, MidiSent, midi_output_ports};
pub use sound_wire::{SoundMessage, decode_sound, encode_sound};
pub use soundfont::{
    SOUNDFONT_ENV, SavedSoundFont, available_soundfonts, available_soundfonts_in, find_soundfont,
    find_soundfont_in, resolve_saved_soundfont, resolve_saved_soundfont_in,
};
pub use synth::{BLOCK, SoundBank, SynthEngine};
#[cfg(not(target_arch = "wasm32"))]
pub use synth_player::SynthPlayer;

/// The sample rates the settings offer for the built-in synthesizer and audio export.
pub const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];
#[cfg(target_arch = "wasm32")]
mod web_player;
#[cfg(target_arch = "wasm32")]
mod web_soundfont;
#[cfg(target_arch = "wasm32")]
pub use web_player::WebPlayer;

pub use chains::ChainKnobs;
#[cfg(not(target_arch = "wasm32"))]
pub use tuner::TunerPlayer;
#[cfg(target_arch = "wasm32")]
pub use tuner_web::TunerPlayer;
#[cfg(not(target_arch = "wasm32"))]
pub use wav::write_wav_bus_stems;
pub use wav::{
    BusChoice, BusChoices, ChainChoice, InstrumentChoice, PartChoice, RenderStep, RoomChoice,
    StemPart, WAV_SAMPLE_RATE, Watch, WavDepth, WavFormat, WavInfo, write_wav, write_wav_at,
    write_wav_watched, write_wav_with,
};

/// The preset string model of `kind`, before the user turns any knob.
pub fn default_string_model(kind: gscore_play::StringKind) -> gscore_guitar::StringModel {
    guitars::default_model(kind)
}

/// Whether `path` is a test binary: cargo places the executables of `cargo test` in a
/// `deps` folder beside the program.
#[cfg(not(target_arch = "wasm32"))]
fn is_test_binary(path: &std::path::Path) -> bool {
    use std::path::Component;
    let mut parts = path.components().rev();
    let _file = parts.next();
    let folder = parts.next();
    let named = |part: Option<Component<'_>>, name: &str| matches!(part, Some(Component::Normal(folder)) if folder == name);
    // `target/debug/deps/test_app-...`, or a harness whose binary is built into
    // `target/debug/build/<crate>/<hash>/out/test_app-...`.
    if named(folder, "deps") {
        return true;
    }
    let mut parts = path.components().rev();
    let _file = parts.next();
    let out = parts.next();
    let _hash = parts.next();
    let _crate = parts.next();
    let build = parts.next();
    named(out, "out") && named(build, "build")
}

/// Whether this process is a test: the internal synthesizer then renders every callback
/// exactly as the app does (the engine, clock, meters and timing stay exercised) but writes
/// silence to the device, so a test run does not play through the speakers.
/// Whether this process is a test binary (`cargo test`): the app then leaves out work
/// that only a person needs and that would slow every test down (measuring each song's
/// loudness), unless a test asks for it.
#[cfg(not(target_arch = "wasm32"))]
pub fn in_test_binary() -> bool {
    silent_output()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn silent_output() -> bool {
    std::env::current_exe().is_ok_and(|path| is_test_binary(&path))
}

// The integration test builds songs with `gscore-model`'s test support; this marks the
// test-only dependency for the library test target's unused-dependency check.
#[cfg(test)]
use gscore_model as _;
// The integration tests use this crate with `test-support` (a dev-dependency on itself).
#[cfg(test)]
use gscore_audio as _;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_cargo_test_binary_is_silent() {
        assert!(super::is_test_binary(std::path::Path::new(
            "/tmp/target/debug/deps/test_app-0f1e"
        )));
        assert!(super::is_test_binary(std::path::Path::new(
            "/tmp/target/release/deps/test_app"
        )));
        assert!(super::is_test_binary(std::path::Path::new(
            "/tmp/target/debug/build/gscore-audio/0123/out/gscore_audio-0123"
        )));
        assert!(!super::is_test_binary(std::path::Path::new(
            "/usr/bin/guitarscore"
        )));
        // The library tests themselves run from `target/*/deps`, so the synthesizer
        // renders into silence here while everything else still runs.
        assert!(super::silent_output());
    }
}
