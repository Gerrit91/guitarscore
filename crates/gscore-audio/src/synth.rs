//! The internal synthesizer: plays sequences with a SoundFont through `rustysynth` (our
//! fork, each MIDI channel rendered apart) and the modelled strings, every track through
//! its strip of the [`crate::mixer`], without an audio device. [`SynthEngine`] renders samples on request; the [`crate::SynthPlayer`]
//! calls it from the audio callback, tests and offline rendering call it directly.
//!
//! The engine's clock is the number of frames rendered, so event timing is exact to one
//! rendering block (64 frames, about 1.5 ms at 44.1 kHz) whatever the device's buffer size.

#[cfg(not(target_arch = "wasm32"))]
mod shares;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use shares::render_shared;

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Arc;

use gscore_guitar::{Chain, StringModel};

use gscore_play::{
    Channel, MidiEvent, PlayError, PlayState, Sequence, StringKind, TimedEvent, controller,
};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::chains::ChainKnobs;
use crate::click::ClickVoice;
use crate::drum_kit::{DrumKit, KitPlayer};
use crate::guitars::Guitars;
use crate::hardware_loop::LoopOutput;
use crate::instruments::{Instruments, Player};
use crate::limiter::Limiter;
use crate::mixer::{CHANNELS as MIXER_CHANNELS, Mixer};
use crate::transport::{Command, Sink, Transport};

/// Something the engine no longer uses, handed back so it is freed off the audio thread.
#[derive(Debug)]
pub(crate) enum Retired {
    Sequence(Arc<Sequence>),
    // Only held until it is dropped elsewhere.
    #[allow(dead_code)]
    Chain(Box<Chain>),
    #[allow(dead_code)]
    Bus(Box<Chain>),
    #[allow(dead_code)]
    Instrument(Box<Player>),
    #[allow(dead_code)]
    Clip(Arc<crate::Clip>),
}

/// Frames rendered between two looks at the schedule.
pub const BLOCK: usize = 64;
/// MIDI channels of the synthesizer.
const CHANNELS: u8 = 16;
/// The synthesizer's own volume and pan on every channel: full and centred, since the
/// mixer's strips apply the tracks' (see `mixer`).
const FULL_VOLUME: i32 = 127;
const CENTRE: i32 = 64;
/// MIDI's "reset all controllers".
const RESET_CONTROLLERS: u8 = 121;
/// The synthesizer's own volume (rustysynth's default is 0.5); the output also goes through
/// the safety limiter, so several loud tracks never clip or wrap around.
const MASTER_VOLUME: f32 = 0.5;
/// How many SoundFont voices sound at once, the synthesizer's most. A stereo sample takes
/// two, and drums ring out (a cymbal for seconds): at RustySynth's default of 64 the
/// band songs ran out in busy passages, and a stolen voice is a missing hit or
/// one side of a stereo drum gone. Only sounding voices cost time.
const POLYPHONY: usize = 256;
/// The pitch bend wheel at rest, as MIDI data bytes (LSB, MSB).
const BEND_CENTER: (i32, i32) = (0, 64);

/// A loaded SoundFont (`.sf2`), shareable between synthesizers.
#[derive(Clone)]
pub struct SoundBank {
    font: Arc<SoundFont>,
    name: String,
    /// The recorded kit that plays the drums it has.
    kit: Option<Arc<DrumKit>>,
}

impl std::fmt::Debug for SoundBank {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoundBank")
            .field("name", &self.name)
            .field("presets", &self.preset_count())
            .finish()
    }
}

impl SoundBank {
    /// Reads the SoundFont file at `path`.
    pub fn open(path: &Path) -> Result<Self, PlayError> {
        let file = File::open(path)
            .map_err(|e| PlayError::Device(format!("cannot open {}: {e}", path.display())))?;
        SoundBank::read(&mut BufReader::new(file)).map_err(|e| match e {
            PlayError::Device(e) => PlayError::Device(format!("{}: {e}", path.display())),
            other => other,
        })
    }

    /// Reads a SoundFont from bytes (a browser fetch or the file a user picked).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PlayError> {
        SoundBank::read(&mut &bytes[..])
    }

    /// [`SoundBank::from_bytes`], calling `progress` (0 to 1) while an SF3's samples are
    /// decoded, the slow part of reading one; an SF2 reports nothing.
    pub fn from_bytes_with_progress(
        bytes: &[u8],
        progress: impl FnMut(f32),
    ) -> Result<Self, PlayError> {
        if crate::sf3::is_sf3(bytes) {
            let expanded = crate::sf3::expand_with_progress(bytes, progress).map_err(|e| {
                PlayError::Device(format!("not a usable SoundFont (.sf3) file: {e}"))
            })?;
            return SoundBank::from_bytes(&expanded);
        }
        SoundBank::from_bytes(bytes)
    }

    /// Reads a SoundFont (SF2, or SF3 with compressed samples) from `reader`.
    pub fn read(reader: &mut impl Read) -> Result<Self, PlayError> {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| PlayError::Device(format!("cannot read the SoundFont: {e}")))?;
        if crate::sf3::is_sf3(&bytes) {
            bytes = crate::sf3::expand(&bytes).map_err(|e| {
                PlayError::Device(format!("not a usable SoundFont (.sf3) file: {e}"))
            })?;
        }
        let font = SoundFont::new(&mut &bytes[..])
            .map_err(|e| PlayError::Device(format!("not a usable SoundFont (.sf2) file: {e}")))?;
        let name = font.get_info().get_bank_name().trim().to_owned();
        Ok(SoundBank {
            font: Arc::new(font),
            name,
            kit: None,
        })
    }

    /// The name stored in the SoundFont (may be empty).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The same SoundFont with its drums played by `kit` (`None`: by itself).
    #[must_use]
    pub fn with_kit(mut self, kit: Option<Arc<DrumKit>>) -> Self {
        self.kit = kit;
        self
    }

    /// How many presets (instruments) it has.
    pub fn preset_count(&self) -> usize {
        self.font.get_presets().len()
    }
}

/// Plays sequences into sample buffers. All methods are cheap and never block; `render`
/// does not allocate, so it may run in an audio callback.
pub struct SynthEngine {
    synth: Synthesizer,
    /// The recorded drum kit, in place of the SoundFont's drums.
    kit: KitPlayer,
    transport: Transport,
    sample_rate: u32,
    /// Frames rendered so far: the engine's clock.
    frames: u64,
    /// The frames asked for at once, the last two times.
    asked: [usize; 2],
    /// The metronome's own click (keys 33 and 34 on the percussion channel).
    click: ClickVoice,
    /// The click held back as the mix is, for the plugins' latency.
    click_delay: crate::compensation::Delay,
    /// The modelled strings, for tracks the sequence gives to them.
    guitars: Guitars,
    /// The plugin instruments, for tracks the app gave one.
    instruments: Instruments,
    /// The recording played along with (M27), and its hold for the plugins' latency.
    recording: crate::recording_voice::RecordingVoice,
    recording_delay: crate::compensation::Delay,
    /// The tracks are not heard while the recording plays ([`Command::TracksSilent`]).
    tracks_silent: bool,
    /// Every track's strip: chain, fader, pan, sends; the buses and the meters.
    mixer: Mixer,
    /// Keeps the finished mix below full scale (instead of the device clipping it).
    limiter: Limiter,
    /// The end of a hardware loop this engine's output stream feeds (M32).
    loop_outputs: Vec<LoopOutput>,
    /// One block of samples per side, rendered before interleaving.
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl std::fmt::Debug for SynthEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SynthEngine")
            .field("sample_rate", &self.sample_rate)
            .field("frames", &self.frames)
            .field("state", &self.transport.state())
            .finish_non_exhaustive()
    }
}

impl SynthEngine {
    /// An engine playing with `bank` at `sample_rate` (16 000 to 192 000 Hz).
    pub fn new(bank: &SoundBank, sample_rate: u32) -> Result<Self, PlayError> {
        let rate = i32::try_from(sample_rate)
            .map_err(|_| PlayError::Device(format!("sample rate {sample_rate} is too high")))?;
        let mut settings = SynthesizerSettings::new(rate);
        settings.block_size = BLOCK;
        settings.split_channels = true;
        settings.enable_reverb_and_chorus = false;
        settings.maximum_polyphony = POLYPHONY;
        let mut synth = Synthesizer::new(&bank.font, &settings)
            .map_err(|e| PlayError::Device(format!("cannot start the synthesizer: {e}")))?;
        synth.set_master_volume(MASTER_VOLUME);
        neutral_channels(&mut synth);
        Ok(SynthEngine {
            synth,
            kit: KitPlayer::new(bank.kit.clone(), sample_rate),
            transport: Transport::default(),
            sample_rate,
            frames: 0,
            asked: [0; 2],
            click: ClickVoice::new(sample_rate),
            click_delay: crate::compensation::Delay::default(),
            guitars: Guitars::new(sample_rate),
            instruments: Instruments::new(),
            recording: crate::recording_voice::RecordingVoice::new(sample_rate),
            recording_delay: crate::compensation::Delay::default(),
            tracks_silent: false,
            mixer: Mixer::new(sample_rate),
            limiter: Limiter::new(sample_rate),
            loop_outputs: Vec::new(),
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
        })
    }

    /// Readies what an engine at `sample_rate` loads with (the recorded plucks: seconds on
    /// a phone), telling `progress` how far it is (0 to 1) and what it does now, so
    /// [`SynthEngine::new`] at that rate is quick afterwards.
    pub fn prepare(sample_rate: u32, progress: impl FnMut(f32, &str)) {
        crate::guitars::prepare_recorded(sample_rate, progress);
    }

    /// The sample rate it renders at.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Makes `sequence` the one to play, stopped at its start. Returns the sequence it
    /// replaces, so an audio callback can hand it elsewhere to be freed.
    pub fn load(&mut self, sequence: Arc<Sequence>) -> Option<Arc<Sequence>> {
        match self.apply(Command::Load(sequence)) {
            Some(Retired::Sequence(old)) => Some(old),
            _ => None,
        }
    }

    /// Starts or resumes playing.
    pub fn play(&mut self) {
        let _ = self.apply(Command::Play);
    }

    /// Pauses, keeping the position.
    pub fn pause(&mut self) {
        let _ = self.apply(Command::Pause);
    }

    /// Stops and goes back to the start.
    pub fn stop(&mut self) {
        let _ = self.apply(Command::Stop);
    }

    /// Moves to `tick`.
    pub fn seek(&mut self, tick: u64) {
        let _ = self.apply(Command::Seek(tick));
    }

    /// Plays faster (above 1) or slower (below 1) than written.
    pub fn set_tempo_scale(&mut self, scale: f32) {
        let _ = self.apply(Command::TempoScale(scale));
    }

    /// Plays from `looped`'s first tick again whenever its last is reached (`None`: plays
    /// on). A loaded sequence is not looped until told again.
    pub fn set_loop(&mut self, looped: Option<(u64, u64)>) {
        let _ = self.apply(Command::Loop(looped));
    }

    /// How often a loop has started over.
    pub fn loop_passes(&self) -> u64 {
        self.transport.passes()
    }

    /// Swaps in a rebuilt sequence where playback is (a live mixer change).
    pub fn replace(&mut self, sequence: Arc<Sequence>) {
        let _ = self.apply(Command::Replace(sequence));
    }

    /// Sends one MIDI message now (a live mixer change).
    pub fn send_event(&mut self, event: MidiEvent) {
        let _ = self.apply(Command::Send(event));
    }

    /// Starts or ends a note played live (a monitored MIDI input): on its string when the
    /// modelled strings play the track, else as a note on its channel.
    pub fn live_note(&mut self, note: gscore_play::LiveNote) {
        let _ = self.apply(Command::Live(note));
    }

    /// The current position in ticks.
    pub fn position(&self) -> u64 {
        self.transport.position()
    }

    /// Playing, paused or stopped.
    pub fn state(&self) -> PlayState {
        self.transport.state()
    }

    /// The tempo it plays at now (with the playback speed), if a sequence is loaded.
    pub fn bpm(&self) -> Option<f32> {
        self.transport.bpm()
    }

    /// Renders the next `left.len()` frames (sounds keep ringing out after a stop). The
    /// slices must be equally long; extra samples of the longer one are set to silence.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        self.asked = [self.asked[1], frames];
        let (left, rest_left) = left.split_at_mut(frames);
        let (right, rest_right) = right.split_at_mut(frames);
        rest_left.fill(0.0);
        rest_right.fill(0.0);
        let (mut left, mut right) = (left, right);
        while !left.is_empty() {
            let len = self.next_block(left.len());
            let (l, rest_left) = left.split_at_mut(len);
            let (r, rest_right) = right.split_at_mut(len);
            (left, right) = (rest_left, rest_right);
            self.render_block(len);
            l.copy_from_slice(self.left.get(..len).unwrap_or_default());
            r.copy_from_slice(self.right.get(..len).unwrap_or_default());
        }
    }

    /// Renders into an interleaved buffer of `channels` per frame: left and right go to the
    /// first two channels (mono gets their mix), a hardware loop's send to its own, silence
    /// to the rest. Samples are clipped to -1..1 and converted with `convert`.
    pub fn render_interleaved<T>(
        &mut self,
        output: &mut [T],
        channels: usize,
        convert: impl Fn(f32) -> T,
    ) {
        let channels = channels.max(1);
        self.asked = [self.asked[1], output.len() / channels];
        let mut output = output;
        while !output.is_empty() {
            let count = self.next_block(output.len().div_ceil(channels));
            let samples = count.saturating_mul(channels).min(output.len());
            let (frames, rest) = output.split_at_mut(samples);
            output = rest;
            self.render_block(count);
            for output in &mut self.loop_outputs {
                output.take(count);
            }
            for (index, frame) in frames.chunks_mut(channels).enumerate() {
                let l = self
                    .left
                    .get(index)
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0);
                let r = self
                    .right
                    .get(index)
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(-1.0, 1.0);
                match frame {
                    [mono] => *mono = convert(0.5 * (l + r)),
                    [first, second, rest @ ..] => {
                        *first = convert(l);
                        *second = convert(r);
                        for (channel, sample) in (3..).zip(rest) {
                            let sent = self.loop_outputs.iter();
                            let sent: f32 = sent.map(|o| o.sample(index, channel)).sum();
                            *sample = convert(sent.clamp(-1.0, 1.0));
                        }
                    }
                    [] => {}
                }
            }
        }
    }

    /// Feeds the hardware loops `outputs` from now on: only [`Self::render_interleaved`] has
    /// the channels for them. Returns those they replace, to be freed elsewhere when this
    /// runs in an audio callback.
    pub fn set_loop_outputs(&mut self, outputs: Vec<LoopOutput>) -> Vec<LoopOutput> {
        std::mem::replace(&mut self.loop_outputs, outputs)
    }

    /// Makes the modelled strings of `kind` sound as `model` (heard at once).
    pub fn set_string_model(&mut self, kind: StringKind, model: StringModel) {
        self.guitars.set_model(kind, model);
    }

    /// Gives `track` (an index of the song's tracks) its own string model (`None`:
    /// its kind's again), heard at once.
    pub fn set_track_model(&mut self, track: usize, model: Option<StringModel>) {
        self.guitars.set_track_model(track, model);
    }

    /// Gives the song's track `track` a plugin instrument (`None`: none; the SoundFont plays
    /// it), heard from its next note on. Returns the one it replaces, to be freed elsewhere
    /// when this runs in an audio callback.
    pub fn set_instrument(
        &mut self,
        track: usize,
        player: Option<Box<Player>>,
    ) -> Option<Box<Player>> {
        // The SoundFont's notes of the track still end (note-offs go through).
        self.instruments.set(track, player)
    }

    /// Gives `track` the effect chain `chain` (`None`: none, see
    /// [`crate::prepare_chain`]) with the knob values `settings`, heard at once. Returns
    /// the chain it replaces, to be freed elsewhere when this runs in an audio callback.
    pub fn set_chain(
        &mut self,
        track: usize,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        let old = self.mixer.set_chain(track, chain, knobs);
        let air = self.mixer.hears_air(track);
        self.guitars.set_air(track, air);
        old
    }

    /// New knob values for the effect chain of `track`, heard at once.
    pub fn set_chain_settings(&mut self, track: usize, knobs: ChainKnobs) {
        self.mixer.set_chain_settings(track, knobs);
        let air = self.mixer.hears_air(track);
        self.guitars.set_air(track, air);
    }

    /// Gives the tracks a reverb bus (`None`: none), a prepared chain that runs all wet.
    /// Returns the one it replaces, to be freed elsewhere.
    pub fn set_reverb_bus(&mut self, chain: Option<Box<Chain>>) -> Option<Box<Chain>> {
        self.set_bus(crate::Bus::Reverb, chain)
    }

    /// New knob values, level and mute for the reverb bus, heard at once.
    pub fn set_reverb_bus_settings(&mut self, knobs: ChainKnobs, level: u8, muted: bool) {
        self.set_bus_settings(crate::Bus::Reverb, knobs, level, muted);
    }

    /// Gives the tracks a chorus bus (`None`: none), a prepared chain that runs all wet.
    /// Returns the one it replaces, to be freed elsewhere.
    pub fn set_chorus_bus(&mut self, chain: Option<Box<Chain>>) -> Option<Box<Chain>> {
        self.set_bus(crate::Bus::Chorus, chain)
    }

    /// New knob values, level and mute for the chorus bus, heard at once.
    pub fn set_chorus_bus_settings(&mut self, knobs: ChainKnobs, level: u8, muted: bool) {
        self.set_bus_settings(crate::Bus::Chorus, knobs, level, muted);
    }

    /// Gives the master the chain `chain` (`None`: none) with its knob values, heard at
    /// once. Returns the one it replaces, to be freed elsewhere.
    pub fn set_master_chain(
        &mut self,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        self.mixer.set_master_chain(chain, knobs)
    }

    /// New knob values for the master's chain, heard at once.
    pub fn set_master_chain_settings(&mut self, knobs: ChainKnobs) {
        self.mixer.set_master_chain_settings(knobs);
    }

    /// The song's loudness gain in dB (within [`crate::LOUDNESS_RANGE_DB`]) on the mix
    /// before the master's chain: gliding there with `glide`, else at once.
    pub fn set_loudness_gain(&mut self, db: f32, glide: bool) {
        self.mixer.set_loudness_gain(db, glide);
    }

    /// Plays `clip` along with the song where the piece is (`None`: none). Returns the clip
    /// it replaces, so an audio callback can hand it elsewhere to be freed.
    pub fn set_recording(&mut self, clip: Option<Arc<crate::Clip>>) -> Option<Arc<crate::Clip>> {
        self.recording.set_clip(clip)
    }

    /// How far into the piece the recording starts, in microseconds.
    pub fn set_recording_lead(&mut self, micros: u64) {
        self.recording.set_lead(micros);
    }

    /// Whether the tracks are silent while the recording plays.
    pub fn set_tracks_silent(&mut self, silent: bool) {
        self.tracks_silent = silent;
    }

    /// How far the recording is transposed, in semitones (0: played as it is).
    pub fn set_recording_pitch(&mut self, semitones: f32) {
        self.recording.set_pitch(semitones);
    }

    /// Gives the recording the effects `chain` (`None`: none) with its knob values, before
    /// its level. Returns the chain it replaces, to be freed off the audio thread.
    pub fn set_recording_chain(
        &mut self,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        self.recording.set_chain(chain, knobs)
    }

    /// New knob values for the recording's effects, heard at once.
    pub fn set_recording_chain_settings(&mut self, knobs: ChainKnobs) {
        self.recording.set_chain_settings(knobs);
    }

    /// The recording's level, 0 to 1 (0: muted).
    pub fn set_recording_gain(&mut self, gain: f32) {
        self.recording.set_gain(gain);
    }

    /// Mutes or unmutes `part` of the song's drum track `track`, heard at once.
    pub fn set_part_mute(&mut self, track: usize, part: usize, muted: bool) {
        self.mixer.set_part_mute(track, part, muted);
    }

    /// Soloes or un-soloes `part` of the song's drum track `track`, heard at once.
    pub fn set_part_solo(&mut self, track: usize, part: usize, soloed: bool) {
        self.mixer.set_part_solo(track, part, soloed);
    }

    /// Gives `part` of the song's drum track `track` a prepared chain (`None`: none).
    /// Returns the one it replaces, to be freed elsewhere.
    pub fn set_part_chain(
        &mut self,
        track: usize,
        part: usize,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        self.mixer.set_part_chain(track, part, chain, knobs)
    }

    /// New knob values for `part` of the song's drum track `track`, heard at once.
    pub fn set_part_chain_settings(&mut self, track: usize, part: usize, knobs: ChainKnobs) {
        self.mixer.set_part_chain_settings(track, part, knobs);
    }

    /// The mixing level of `part` of the song's drum track `track` (0-127, 127 unity).
    pub fn set_part_level(&mut self, track: usize, part: usize, level: u8) {
        self.mixer.set_part_level(track, part, level);
    }

    /// The pan of `part` of the song's drum track `track` (0 left, 64 centre, 127 right),
    /// heard at once.
    pub fn set_part_pan(&mut self, track: usize, part: usize, pan: u8) {
        self.mixer.set_part_pan(track, part, pan);
    }

    /// Gives `bus` a prepared chain (`None`: none). Returns the one it replaces, to be
    /// freed elsewhere.
    pub fn set_bus(&mut self, bus: crate::Bus, chain: Option<Box<Chain>>) -> Option<Box<Chain>> {
        self.mixer.set_bus(bus, chain, ChainKnobs::default())
    }

    /// New knob values, level and mute for `bus`, heard at once.
    pub fn set_bus_settings(&mut self, bus: crate::Bus, knobs: ChainKnobs, level: u8, muted: bool) {
        self.mixer.set_bus_settings(bus, knobs, level, muted);
    }

    /// The song's track `track` sends `value` (0-127) into the compressor bus.
    /// Sets the input trim of the song's track `track`, in dB, before its chain.
    pub fn set_trim(&mut self, track: usize, db: f32) {
        self.mixer.set_trim(track, db);
    }

    /// Gives the song's drum track `track` its room (`None`: none). Returns the chain it
    /// replaces, to be freed off the audio thread.
    pub fn set_track_room(
        &mut self,
        track: usize,
        chain: Option<Box<Chain>>,
    ) -> Option<Box<Chain>> {
        self.mixer.set_track_room(track, chain)
    }

    /// New knob values for the song's drum kit `track`'s room.
    pub fn set_track_room_settings(&mut self, track: usize, knobs: ChainKnobs) {
        self.mixer.set_track_room_settings(track, knobs);
    }

    /// The song's drum track `track` is played as `drums` says (`None`: by the SoundFont, as
    /// written) from its next hit; by a recorded kit once that is read
    /// ([`crate::load_drum_kit`]).
    pub fn set_drum_kit(&mut self, track: usize, drums: Option<gscore_play::DrumPlaying>) {
        self.kit.set_drums(track, drums);
    }

    /// The song's drum kit `track` sends `value` (0-127) of the whole kit into its room.
    pub fn set_track_room_send(&mut self, track: usize, value: u8) {
        self.mixer.set_track_room_send(track, value);
    }

    /// The song's drum part `part` of track `track` sends `value` (0-127) into the kit's
    /// room.
    pub fn set_part_room(&mut self, track: usize, part: usize, value: u8) {
        self.mixer.set_part_room(track, part, value);
    }

    /// Whether the tracks' own sound goes to the output (`true`) or is left out so only the
    /// buses' returns are rendered (`false`, a bus stem).
    pub fn set_dry(&mut self, dry: bool) {
        self.mixer.set_dry(dry);
    }

    /// Whether the chain of `track`, which another engine runs, plays the measured acoustic
    /// body (see [`Chain::hears_air`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_air(&mut self, track: usize, air: bool) {
        self.guitars.set_air(track, air);
    }

    /// Which buses another engine runs for this one's strips ([`crate::Bus::ALL`]'s order):
    /// they send into them all the same.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_buses_elsewhere(&mut self, on: [bool; 3]) {
        self.mixer.set_buses_elsewhere(on);
    }

    pub fn set_comp_send(&mut self, track: usize, value: u8) {
        self.mixer.set_comp_send(track, value);
    }

    /// The mixer's meters: every track's level, the reverb bus's and the master's, to be
    /// read from another thread.
    pub fn meters(&self) -> Arc<crate::Meters> {
        self.mixer.meters()
    }

    /// Carries out a player command now. What it replaces comes back, to be freed off
    /// the audio thread.
    pub(crate) fn apply(&mut self, command: Command) -> Option<Retired> {
        match command {
            Command::StringModel(kind, model) => {
                self.set_string_model(kind, model);
                return None;
            }
            Command::TrackModel(track, model) => {
                self.set_track_model(track, model);
                return None;
            }
            Command::Chain(track, chain, knobs) => {
                return self.set_chain(track, chain, *knobs).map(Retired::Chain);
            }
            Command::ChainSettings(track, knobs) => {
                self.set_chain_settings(track, knobs);
                return None;
            }
            Command::PartChain(track, part, chain, knobs) => {
                return self
                    .set_part_chain(track, part, chain, *knobs)
                    .map(Retired::Chain);
            }
            Command::PartChainSettings(track, part, knobs) => {
                self.set_part_chain_settings(track, part, knobs);
                return None;
            }
            Command::PartLevel(track, part, level) => {
                self.set_part_level(track, part, level);
                return None;
            }
            Command::PartPan(track, part, pan) => {
                self.set_part_pan(track, part, pan);
                return None;
            }
            Command::PartMute(track, part, muted) => {
                self.set_part_mute(track, part, muted);
                return None;
            }
            Command::PartSolo(track, part, soloed) => {
                self.set_part_solo(track, part, soloed);
                return None;
            }
            Command::MasterChain(chain, knobs) => {
                return self.set_master_chain(chain, *knobs).map(Retired::Chain);
            }
            Command::MasterChainSettings(knobs) => {
                self.set_master_chain_settings(knobs);
                return None;
            }
            Command::RecordingChain(chain, knobs) => {
                return self.set_recording_chain(chain, *knobs).map(Retired::Chain);
            }
            Command::RecordingChainSettings(knobs) => {
                self.set_recording_chain_settings(knobs);
                return None;
            }
            Command::Bus(bus, chain) => {
                return self.set_bus(bus, chain).map(Retired::Bus);
            }
            Command::BusSettings(bus, knobs, level, muted) => {
                self.set_bus_settings(bus, knobs, level, muted);
                return None;
            }
            Command::CompSend(track, value) => {
                self.set_comp_send(track, value);
                return None;
            }
            Command::Trim(track, db) => {
                self.set_trim(track, db);
                return None;
            }
            Command::TrackRoom(track, chain) => {
                return self.set_track_room(track, chain).map(Retired::Chain);
            }
            Command::TrackRoomSettings(track, knobs) => {
                self.set_track_room_settings(track, knobs);
                return None;
            }
            Command::DrumKit(track, kit) => {
                self.set_drum_kit(track, kit);
                return None;
            }
            Command::TrackRoomSend(track, value) => {
                self.set_track_room_send(track, value);
                return None;
            }
            Command::PartRoom(track, part, value) => {
                self.mixer.set_part_room(track, part, value);
                return None;
            }
            Command::LoudnessGain(db) => {
                self.set_loudness_gain(db, true);
                return None;
            }
            // A monitored note on a track the strings play goes to its string; any other
            // is a note for the SoundFont (below).
            Command::Live(note) if self.guitars.plays(note.track) => {
                self.guitars.live(note);
                return None;
            }
            Command::Live(note) if self.instruments.plays(note.track) => {
                self.instruments.live(note);
                return None;
            }
            Command::Instrument(track, player) => {
                return self.set_instrument(track, player).map(Retired::Instrument);
            }
            Command::Recording(clip) => {
                return self.recording.set_clip(clip).map(Retired::Clip);
            }
            Command::RecordingGain(gain) => {
                self.recording.set_gain(gain);
                return None;
            }
            Command::RecordingPitch(semitones) => {
                self.recording.set_pitch(semitones);
                return None;
            }
            Command::TracksSilent(silent) => {
                self.tracks_silent = silent;
                return None;
            }
            Command::RecordingLead(micros) => {
                self.recording.set_lead(micros);
                return None;
            }
            _ => {}
        }
        let now = self.now();
        self.transport
            .handle(
                command,
                now,
                &mut SynthSink(
                    &mut self.synth,
                    &mut self.click,
                    &mut self.guitars,
                    &mut self.instruments,
                    &mut self.mixer,
                    &[],
                    &mut self.kit,
                ),
            )
            .map(Retired::Sequence)
    }

    /// Stops playing where it is, after the output failed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // the worklet stops via `stop`
    pub(crate) fn fail(&mut self) {
        self.transport.fail(&mut SynthSink(
            &mut self.synth,
            &mut self.click,
            &mut self.guitars,
            &mut self.instruments,
            &mut self.mixer,
            &[],
            &mut self.kit,
        ));
    }

    /// Where the loaded song is: its tempo as played, whether it plays, and its position
    /// and bar in quarter notes.
    fn song_transport(&self) -> Option<gscore_guitar::Transport> {
        let bpm = self.transport.bpm()?;
        let tick = self.transport.position();
        let quarters = |ticks: u64| ticks as f64 / f64::from(gscore_play::PPQ);
        let measure = self
            .transport
            .sequence()
            .and_then(|sequence| sequence.measure_at(tick));
        let (bar_start, bar, numerator, denominator) = match measure {
            Some(span) => (
                quarters(span.start),
                u32::try_from(span.measure.get()).unwrap_or(u32::MAX),
                span.signature.numerator(),
                span.signature.denominator(),
            ),
            None => (0.0, 0, 4, 4),
        };
        Some(gscore_guitar::Transport {
            bpm,
            playing: self.transport.state() == PlayState::Playing,
            beats: quarters(tick),
            bar_start,
            bar,
            numerator,
            denominator,
            // Not what a device asks for once (as it starts).
            asked: self.asked[0].min(self.asked[1]),
        })
    }

    /// The clock: microseconds of rendered audio.
    fn now(&self) -> u64 {
        self.micros_of(self.frames)
    }

    /// When the clock has rendered `frames` frames.
    fn micros_of(&self, frames: u64) -> u64 {
        let micros = u128::from(frames) * 1_000_000 / u128::from(self.sample_rate.max(1));
        u64::try_from(micros).unwrap_or(u64::MAX)
    }

    /// How many of the next `frames` to render as one block: at most [`BLOCK`], and none
    /// after the start of a note, so that it starts with a block, on its very sample.
    pub(crate) fn next_block(&self, frames: usize) -> usize {
        let most = frames.clamp(1, BLOCK);
        let last = self.micros_of(self.frames.saturating_add(most as u64));
        let start = self
            .transport
            .next_start(self.now(), last, crate::guitars::PRE_MICROS);
        let Some(start) = start else {
            return most;
        };
        // The first frame at or after it.
        let frame = (u128::from(start) * u128::from(self.sample_rate)).div_ceil(1_000_000);
        let until = frame.saturating_sub(u128::from(self.frames));
        usize::try_from(until).unwrap_or(most).clamp(1, most)
    }

    /// Plays from the start, `frames` frames from now: until then only what must start
    /// before its note does (the recorded plucks' run-up). For a file, which leaves those
    /// frames out.
    pub(crate) fn play_after(&mut self, frames: u64) {
        let begins = self.micros_of(self.frames.saturating_add(frames));
        self.follow_sequence();
        self.transport.play_at(
            begins,
            &mut SynthSink(
                &mut self.synth,
                &mut self.click,
                &mut self.guitars,
                &mut self.instruments,
                &mut self.mixer,
                &[],
                &mut self.kit,
            ),
        );
    }

    /// Tells everything that plays notes which sequence is played.
    fn follow_sequence(&mut self) {
        if let Some(sequence) = self.transport.sequence() {
            self.guitars.follow(sequence);
            self.instruments.follow(sequence);
            self.mixer.follow(sequence);
        }
    }

    /// Sends what is due at `now`: the first part of each block.
    fn advance(&mut self, now: u64) {
        self.follow_sequence();
        let sequence = self.transport.sequence().cloned();
        let engine_notes = sequence.as_ref().map_or(&[][..], |sequence| {
            sequence.performance.engine_notes.as_slice()
        });
        self.transport.advance(
            now,
            &mut SynthSink(
                &mut self.synth,
                &mut self.click,
                &mut self.guitars,
                &mut self.instruments,
                &mut self.mixer,
                engine_notes,
                &mut self.kit,
            ),
        );
        // Synced delays and plugins follow the song as played (kept when nothing is
        // loaded).
        if let Some(transport) = self.song_transport() {
            self.mixer.set_transport(transport);
            self.recording.set_transport(transport);
            self.instruments.set_transport(transport);
        }
    }

    /// Renders `frames` of the SoundFont's voices, each channel apart, for the strips.
    fn render_soundfont(&mut self, frames: usize) {
        let buffers = self.mixer.channel_buffers();
        let mut lefts: [&mut [f32]; MIXER_CHANNELS] = Default::default();
        let mut rights: [&mut [f32]; MIXER_CHANNELS] = Default::default();
        for ((channel, left), right) in buffers
            .iter_mut()
            .zip(lefts.iter_mut())
            .zip(rights.iter_mut())
        {
            let [channel_left, channel_right] = channel;
            *left = channel_left.get_mut(..frames).unwrap_or_default();
            *right = channel_right.get_mut(..frames).unwrap_or_default();
        }
        self.synth.render_channels(&mut lefts, &mut rights);
        self.kit
            .render(&self.synth, self.mixer.channel_buffers(), frames);
    }

    /// Renders `frames` of the modelled strings, for the strips.
    fn render_strings(&mut self, frames: usize) {
        self.guitars.render(
            self.transport.sequence(),
            self.transport.place(self.now()),
            frames,
        );
    }

    /// Sends what is due, then renders `frames` (at most [`BLOCK`]) into the block buffers.
    fn render_block(&mut self, frames: usize) {
        let frames = frames.min(BLOCK);
        let now = self.now();
        self.advance(now);
        while let Some(event) = self.kit.due(frames) {
            play_soundfont(&mut self.synth, event);
        }
        self.render_soundfont(frames);
        self.render_strings(frames);
        let place = self.transport.place(now);
        if let (Some(l), Some(r)) = (self.left.get_mut(..frames), self.right.get_mut(..frames)) {
            self.instruments
                .render(self.transport.sequence(), place, frames);
            let sources = Sources {
                guitars: &self.guitars,
                instruments: &self.instruments,
            };
            let drums = self.kit.parts(&self.synth);
            self.mixer.mix(frames, &sources, &drums, l, r);
        }
        // The notes of a track just muted have faded out: end them.
        for channel in 0..MIXER_CHANNELS {
            if self.mixer.take_faded(channel) {
                self.kit.silence_channel(channel);
                let channel = i32::try_from(channel).unwrap_or(0);
                self.synth.note_off_all_channel(channel, true);
            }
        }
        self.finish_block(frames, now);
    }

    /// What comes after the mix in each block: the recording, the click and the limiter.
    fn finish_block(&mut self, frames: usize, now: u64) {
        if let (Some(l), Some(r)) = (self.left.get_mut(..frames), self.right.get_mut(..frames)) {
            // The tracks are silent while a recording (or a video, played outside) is heard
            // instead; the app asks for it only then.
            if self.tracks_silent {
                l.fill(0.0);
                r.fill(0.0);
            }
            // The recording and the click, as late as the mix (a plugin's latency holds
            // every track back).
            let latency = self.mixer.latency();
            if self.recording.has_clip() {
                let piece = self.transport.piece_micros(now);
                let speed = self.transport.tempo_scale();
                if latency == 0 && !self.recording_delay.holds(BLOCK) {
                    self.recording.render(piece, speed, l, r);
                } else {
                    let mut rec_left = [0.0_f32; BLOCK];
                    let mut rec_right = [0.0_f32; BLOCK];
                    if let (Some(rl), Some(rr)) =
                        (rec_left.get_mut(..frames), rec_right.get_mut(..frames))
                    {
                        self.recording.render(piece, speed, rl, rr);
                        self.recording_delay.process(rl, rr, latency);
                        for (out, sample) in l.iter_mut().zip(rl.iter()) {
                            *out += sample;
                        }
                        for (out, sample) in r.iter_mut().zip(rr.iter()) {
                            *out += sample;
                        }
                    }
                }
            }
            if latency == 0 && !self.click_delay.holds(BLOCK) {
                self.click.add(l, r);
            } else {
                let mut click_left = [0.0_f32; BLOCK];
                let mut click_right = [0.0_f32; BLOCK];
                if let (Some(cl), Some(cr)) =
                    (click_left.get_mut(..frames), click_right.get_mut(..frames))
                {
                    self.click.add(cl, cr);
                    self.click_delay.process(cl, cr, latency);
                    for (out, sample) in l.iter_mut().zip(cl.iter()) {
                        *out += sample;
                    }
                    for (out, sample) in r.iter_mut().zip(cr.iter()) {
                        *out += sample;
                    }
                }
            }
            // The meter shows the mix as it is, overs included; the limiter then keeps
            // what is heard below full scale.
            self.mixer.meter_master(l, r);
            self.limiter.process(l, r);
        }
        self.frames = self.frames.saturating_add(frames as u64);
    }
}

/// Sends events to the synthesizer; the metronome's keys go to its own click, the notes of
/// tracks the modelled strings play go nowhere (the strings play them), and the tracks'
/// volume, pan and reverb send go to their strips in the mixer.
struct SynthSink<'a>(
    &'a mut Synthesizer,
    &'a mut ClickVoice,
    &'a mut Guitars,
    &'a mut Instruments,
    &'a mut Mixer,
    &'a [(usize, u64, u8)],
    &'a mut KitPlayer,
);

/// What plays a track besides the SoundFont: the modelled strings and the plugin
/// instruments, as the mixer sees them.
struct Sources<'a> {
    guitars: &'a Guitars,
    instruments: &'a Instruments,
}

impl crate::mixer::Strings for Sources<'_> {
    fn separate_lanes(&self, position: usize) -> bool {
        self.guitars.separate_lanes(position) || !self.instruments.lanes_of(position).is_empty()
    }

    fn slots_of(&self, position: usize) -> &[(usize, usize)] {
        self.guitars.slots_of(position)
    }

    fn output(&self, slot: usize) -> &[f32] {
        self.guitars.output(slot)
    }

    fn instrument_lanes(&self, position: usize) -> &[usize] {
        self.instruments.lanes_of(position)
    }

    fn instrument_output(&self, lane: usize) -> Option<(&[f32], &[f32])> {
        self.instruments.output(lane)
    }

    fn lane_latency(&self, lane: usize) -> u32 {
        self.instruments.latency(lane)
    }
}

/// Every channel of `synth` at full volume and centred: the mixer applies the tracks'.
fn neutral_channels(synth: &mut Synthesizer) {
    for channel in 0..i32::from(CHANNELS) {
        synth.process_midi_message(channel, 0xB0, i32::from(controller::VOLUME), FULL_VOLUME);
        synth.process_midi_message(channel, 0xB0, i32::from(controller::PAN), CENTRE);
    }
}

impl Sink for SynthSink<'_> {
    fn follow(&mut self, sequence: &Arc<Sequence>) {
        // Before the sequence's setup is sent, so a pan (or volume) on a channel reaches
        // the strip of the track it belongs to; otherwise a rebuilt sequence (solo, then
        // unsolo) puts one track's setup on another's strip, and the strip that follows
        // the track's own sound keeps the wrong pan.
        self.2.follow(sequence);
        self.3.follow(sequence);
        self.4.follow(sequence);
        // Each drum track plays on a channel of its own: those channels play drums.
        for (channel, drums) in sequence.drum_channels().into_iter().enumerate() {
            self.0.set_percussion_channel(channel, drums);
        }
    }

    fn restrike(&mut self, held: gscore_play::Held) {
        self.2.restrike(held);
        self.3.restrike(held);
    }

    fn send_timed(&mut self, event: &TimedEvent) {
        // Note-offs still go through: a note the SoundFont began before the track was
        // given to the strings (switched while playing) must end.
        let note = matches!(
            event.event,
            MidiEvent::NoteOn { .. } | MidiEvent::PitchBend { .. }
        );
        if note
            && (self.2.plays(event.track) || self.3.plays(event.track))
            && self
                .5
                .binary_search(&(event.track, event.tick, key_of(&event.event)))
                .is_ok()
        {
            return;
        }
        if self.4.take(&event.event, Some(event.track)) {
            self.forward(event.event);
        }
    }

    fn send(&mut self, event: MidiEvent) {
        if self.4.take(&event, None) {
            self.forward(event);
        }
    }

    fn silence(&mut self, _: &Sequence) {
        self.2.silence();
        self.3.silence();
        end_notes(self.0);
        self.6.silence();
    }

    fn wrap(&mut self, _: &Sequence, looped: (u64, u64)) {
        self.2.wrap(looped);
        self.3.wrap(looped.0);
        end_notes(self.0);
        self.6.silence();
    }

    fn unloop(&mut self, looped: (u64, u64)) {
        self.2.unloop(looped);
    }
}

/// Ends every note of `synth`: they fade out with their release instead of clicking off.
/// Every channel: this allocates nothing, unlike collecting the sequence's channels.
fn end_notes(synth: &mut Synthesizer) {
    synth.note_off_all(false);
    for channel in 0..CHANNELS {
        synth.process_midi_message(i32::from(channel), 0xE0, BEND_CENTER.0, BEND_CENTER.1);
    }
}

/// The key of a note event (0 for another message).
fn key_of(event: &MidiEvent) -> u8 {
    match event {
        MidiEvent::NoteOn { key, .. } | MidiEvent::NoteOff { key, .. } => *key,
        _ => 0,
    }
}

impl SynthSink<'_> {
    /// An event for the synthesizer (or the metronome's click).
    fn forward(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn {
                channel: Channel::PERCUSSION,
                key,
                velocity,
            } if ClickVoice::plays(key) => {
                self.1.trigger(key, velocity);
            }
            MidiEvent::NoteOff {
                channel: Channel::PERCUSSION,
                key,
            } if ClickVoice::plays(key) => {}
            MidiEvent::Control {
                channel: Channel::PERCUSSION,
                controller,
                value,
            } if ClickVoice::chooses(controller) => {
                self.1.choose(value);
            }
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 && self.0.is_percussion_channel(usize::from(channel.get())) => {
                let mix = self.4.kit_mix(usize::from(channel.get()));
                if let Some(event) = self.6.strike(mix, channel, key, velocity) {
                    play_soundfont(self.0, event);
                }
            }
            MidiEvent::NoteOff { channel, key }
            | MidiEvent::NoteOn {
                channel,
                key,
                velocity: 0,
            } if self.0.is_percussion_channel(usize::from(channel.get())) => {
                if let Some(event) = self.6.end(channel, key) {
                    play_soundfont(self.0, event);
                }
            }
            event => play_soundfont(self.0, event),
        }
    }
}

/// Hands `event` to the SoundFont's synthesizer.
fn play_soundfont(synth: &mut Synthesizer, event: MidiEvent) {
    let (channel, command, data1, data2) = match event {
        MidiEvent::NoteOn {
            channel,
            key,
            velocity,
        } => (channel, 0x90, key, velocity),
        MidiEvent::NoteOff { channel, key } => (channel, 0x80, key, 0),
        MidiEvent::ProgramChange { channel, program } => (channel, 0xC0, program, 0),
        MidiEvent::Control {
            channel,
            controller,
            value,
        } => (channel, 0xB0, controller, value),
        MidiEvent::PitchBend { channel, value } => {
            let value = value.min(0x3FFF);
            let lsb = u8::try_from(value & 0x7F).unwrap_or(0);
            let msb = u8::try_from(value >> 7).unwrap_or(64);
            (channel, 0xE0, lsb, msb)
        }
    };
    synth.process_midi_message(
        i32::from(channel.get()),
        command,
        i32::from(data1 & 0x7F),
        i32::from(data2 & 0x7F),
    );
    // A reset of all controllers takes the synthesizer's volume and pan back to its
    // defaults: full and centred again (the strips keep the tracks').
    if command == 0xB0 && data1 == RESET_CONTROLLERS {
        let channel = i32::from(channel.get());
        synth.process_midi_message(channel, 0xB0, i32::from(controller::VOLUME), FULL_VOLUME);
        synth.process_midi_message(channel, 0xB0, i32::from(controller::PAN), CENTRE);
    }
}
