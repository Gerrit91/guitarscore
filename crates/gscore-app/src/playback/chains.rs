//! The tones of the modelled tracks in playback: the song's own, else its program's
//! built-in tone from the library, else the plain strings of its kind.
//! What the synthesizer has been given is remembered per track (by the song's track index,
//! which a beat excerpt keeps too), so a change sends only what differs: a new block or file prepares that track's chain
//! again (on the synthesizer's own thread); a knob only sends its value, so a reverb's
//! tail is not cut while it is turned. Impulse responses are read from disk once.

use std::path::Path;
use std::sync::Arc;

use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, ImpulseResponse, StringModel};
use gscore_play::{Sequence, StringKind, TrackEngine};

use super::{Playback, SoundOf};
use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting, StringChains, Tone};
use crate::plugins::Owner;
use crate::settings::StringSound;

/// Which chain `chain_spec` prepares, beyond a track's own: its plugin controls are keyed
/// by [`Owner`], so a bus, a drum part and the master each keep their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChainOwner {
    Track(usize),
    DrumPart(usize, usize),
    Master,
    /// The recording played along.
    Recording,
}

impl ChainOwner {
    fn owner(self, place: usize) -> Owner {
        match self {
            ChainOwner::Track(track) => Owner::track(track, place),
            ChainOwner::DrumPart(track, part) => Owner::drum_part(track, part, place),
            ChainOwner::Master => Owner::master(place),
            ChainOwner::Recording => Owner::Recording { place },
        }
    }
}

/// A modelled track of the loaded sequence: the song's track it plays (as the
/// synthesizer knows its tone), its preset and its kind of string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ToneTarget {
    /// The engine key (a lane's, or the song track for its own sound).
    pub(super) track: usize,
    /// The song track it belongs to (for its tone and mixer settings).
    pub(super) song_track: usize,
    /// The sound's index in the track's sounds (0 is the track's own).
    sound_index: usize,
    /// The kind of string that plays it; `None`: the SoundFont plays it (the mixer runs
    /// its chain too).
    kind: Option<StringKind>,
    /// The General MIDI program of its preset, whose tone it plays.
    program: u8,
    /// Whether it is a drum track (its sound is split into the kit's parts).
    drums: bool,
    /// Its lowest open string as it sounds (MIDI note, capo included).
    lowest: Option<u8>,
}

/// The chain of one of a track's sounds, for the live input.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorChain {
    /// The sound's index in the track's sounds (0 is the track's own).
    pub sound: usize,
    /// The engine key of the lane that plays it.
    pub lane: usize,
    pub setting: ChainSetting,
}

/// What the synthesizer was given for one mixer bus: whether it was prepared, and what it
/// runs (another kind of block or another impulse response prepares it again).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct SentBus {
    sent: bool,
    structure: Option<(BlockChoice, Option<std::path::PathBuf>)>,
}

/// What the synthesizer was given for one track.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SentTone {
    /// The track's own string sound (`None`: its kind's).
    sound: Option<StringSound>,
    pub(super) chain: ChainSetting,
}

/// The tracks of `sequence`, with what plays them.
fn targets(sequence: &Sequence) -> Vec<ToneTarget> {
    targets_of(sequence.performance.tracks.iter())
}

/// The same for the live input: the silent tracks (muted, not soloed) too.
pub(super) fn monitor_targets(sequence: &Sequence) -> Vec<ToneTarget> {
    let performance = &sequence.performance;
    targets_of(performance.tracks.iter().chain(&performance.silent))
}

fn targets_of<'a>(
    tracks: impl Iterator<Item = &'a gscore_play::PerformanceTrack>,
) -> Vec<ToneTarget> {
    tracks
        .flat_map(|track| {
            let song_track = track.track.get();
            track.lanes.iter().filter_map(move |lane| {
                let kind = match lane.engine {
                    TrackEngine::Modelled(kind) => Some(kind),
                    // A MIDI-out track's sound is made by the device, not the mixer.
                    TrackEngine::SoundFont | TrackEngine::MidiOut | TrackEngine::Plugin => None,
                };
                // A SoundFont lane past the track's own has no chain of its own: the
                // track's strip runs its chain. A drum track has a mix for each sound.
                let shared = lane.engine == TrackEngine::SoundFont && lane.sound_index != 0;
                if shared && !track.sound.percussion {
                    return None;
                }
                Some(ToneTarget {
                    track: lane.id,
                    song_track,
                    sound_index: lane.sound_index,
                    kind,
                    program: lane.sound.program,
                    drums: track.sound.percussion,
                    lowest: (track.kind == gscore_play::InstrumentKind::Strings)
                        .then(|| track.strings.iter().copied().min())
                        .flatten(),
                })
            })
        })
        .collect()
}

/// The chain of a kit's room: a reverb, always all wet (the parts' and the kit's sends
/// decide how much reaches it).
fn drum_room_chain(room: &BlockSetting) -> (ChainSpec, gscore_audio::ChainKnobs) {
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Reverb);
    let mut settings = [BlockSettings::default(); BLOCKS];
    if let Some(slot) = settings.first_mut() {
        *slot = room.knobs();
    }
    if let Some(slot) = settings.first_mut() {
        slot.reverb.mix = 1.0;
    }
    (
        spec,
        gscore_audio::ChainKnobs {
            settings,
            output_db: 0.0,
        },
    )
}

/// The tones to render an audio export with: the song's own, the programs' built-in ones
/// and each kind's plain strings, resolved against the export's sequence once it is built.
// Desktop only: the browser build has no audio export, MIDI out or tone tool.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone, Default)]
pub(crate) struct ExportTones {
    /// The tones that came with the song, by track and sound.
    own: Vec<(
        SoundOf,
        StringKind,
        StringModel,
        ChainSpec,
        gscore_audio::ChainKnobs,
    )>,
    defaults: Vec<(StringKind, StringModel, ChainSpec, gscore_audio::ChainKnobs)>,
    /// The same for a program that brings its own built-in tone (an electric guitar
    /// program's is not the generic electric one).
    program_defaults: Vec<(
        u8,
        StringKind,
        StringModel,
        ChainSpec,
        gscore_audio::ChainKnobs,
    )>,
    /// The same for a track whose Guitar Pro sound the tone library maps to a tone, by
    /// track: ahead of its program's.
    rse_defaults: Vec<(
        usize,
        StringKind,
        StringModel,
        ChainSpec,
        gscore_audio::ChainKnobs,
    )>,
    /// The drum bus a drum track without a tone of its own runs, as in playback.
    drum_bus: (ChainSpec, gscore_audio::ChainKnobs),
    /// The built-in chain of every General MIDI program, for a SoundFont track without a
    /// tone of its own, as in playback (by program).
    soundfont: Vec<(ChainSpec, gscore_audio::ChainKnobs)>,
}

impl ExportTones {
    /// The own string models and the chains of `sequence`'s modelled tracks, by the song's
    /// track index.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn resolve(
        &self,
        sequence: &Sequence,
    ) -> (Vec<(usize, StringModel)>, Vec<gscore_audio::ChainChoice>) {
        let mut models = Vec::new();
        let mut chains = Vec::new();
        for target in targets(sequence) {
            let sound = (target.song_track, target.sound_index);
            let chain = match target.kind {
                // The SoundFont plays it: only the chain the song gave it (the defaults
                // are the modelled strings').
                None => self
                    .own
                    .iter()
                    .find(|(of, ..)| *of == sound)
                    .map(|(_, _, _, spec, knobs)| (spec.clone(), *knobs))
                    // A drum track without one runs the drum bus, any other track its
                    // program's built-in chain, as playback does.
                    .or_else(|| target.drums.then(|| self.drum_bus.clone()))
                    .or_else(|| self.soundfont.get(usize::from(target.program)).cloned()),
                Some(kind) => {
                    // The song's own tone for this track first.
                    let own = self
                        .own
                        .iter()
                        .find(|(of, own, ..)| *of == sound && *own == kind)
                        .map(|(_, _, model, spec, knobs)| (*model, spec.clone(), *knobs));
                    match own {
                        Some((model, spec, knobs)) => {
                            models.push((target.track, model));
                            Some((spec, knobs))
                        }
                        None => self
                            .rse_defaults
                            .iter()
                            .find(|(track, default_kind, ..)| {
                                *track == target.song_track && *default_kind == kind
                            })
                            .map(|(_, _, model, spec, knobs)| (*model, spec.clone(), *knobs))
                            .or_else(|| {
                                self.program_defaults
                                    .iter()
                                    .find(|(program, default_kind, ..)| {
                                        *program == target.program && *default_kind == kind
                                    })
                                    .map(|(_, _, model, spec, knobs)| {
                                        (*model, spec.clone(), *knobs)
                                    })
                            })
                            .or_else(|| {
                                self.defaults
                                    .iter()
                                    .find(|(default_kind, ..)| *default_kind == kind)
                                    .map(|(_, model, spec, knobs)| (*model, spec.clone(), *knobs))
                            })
                            .map(|(model, spec, knobs)| {
                                models.push((target.track, model));
                                (spec, knobs)
                            }),
                    }
                }
            };
            // Without a block it can still have an output level, as in playback.
            if let Some((spec, knobs)) = chain
                && (!gscore_audio::chain_is_empty(&spec) || knobs.output_db.abs() > 1e-4)
            {
                let lowest = target
                    .lowest
                    .map_or(0.0, |key| gscore_guitar::frequency(key, 0.0));
                chains.push((target.track, spec, knobs.tuned(lowest)));
            }
        }
        (models, chains)
    }
}

impl Playback {
    /// Each kind's default chain (what a track without a tone of its own plays).
    pub fn string_chains(&self) -> &StringChains {
        &self.string_chains
    }

    /// Takes the default chains without sending them (when the settings load).
    pub fn store_string_chains(&mut self, chains: StringChains) {
        self.string_chains = chains;
    }

    /// The user's saved tones, which the default of a program without a tone of its own
    /// starts on.
    pub fn string_presets(&self) -> &[crate::settings::ChainPreset] {
        &self.string_presets
    }

    /// Takes the user's saved tones (after one was saved or deleted).
    pub fn store_string_presets(&mut self, presets: Vec<crate::settings::ChainPreset>) {
        self.string_presets = presets;
    }

    /// The tone the song's track `track` (whose preset is `program`) plays as `kind`: the
    /// tone that came with the song, otherwise the program's default.
    pub fn tone(&self, track: usize, program: u8, kind: StringKind) -> Tone {
        self.tones
            .get(&track)
            .filter(|tone| tone.kind == kind)
            .cloned()
            .unwrap_or_else(|| self.track_default_tone(track, program, kind))
    }

    /// The built-in tones the tone library maps the open song's Guitar Pro sounds to (by
    /// its track index, by the tone's name), heard at once. Such a tone is the track's
    /// default, ahead of its program's.
    pub fn set_track_rse_tones(&mut self, tones: std::collections::BTreeMap<usize, String>) {
        if self.rse_tones == tones {
            return;
        }
        self.rse_tones = tones;
        self.send_tones();
    }

    /// The built-in tone `track` (whose preset is `program`) starts on as `kind`: the one
    /// its Guitar Pro sound is mapped to, else its program's. A tone of another kind does
    /// not count.
    fn track_built_in(
        &self,
        track: usize,
        program: u8,
        kind: StringKind,
    ) -> Option<&'static crate::tone_library::BuiltInTone> {
        self.rse_tones
            .get(&track)
            .and_then(|name| crate::tone_library::find(name))
            .filter(|tone| tone.tone.kind == kind)
            .or_else(|| crate::tone_library::for_program(program, kind))
    }

    /// The default tone of `track` (whose preset is `program`) for strings of `kind`: the
    /// built-in tone its Guitar Pro sound is mapped to, else its program's default (see
    /// [`Self::default_tone_for`]).
    pub fn track_default_tone(&self, track: usize, program: u8, kind: StringKind) -> Tone {
        self.track_built_in(track, program, kind).map_or_else(
            || self.default_tone_for(program, kind),
            |built_in| built_in.tone.clone(),
        )
    }

    /// The name of the built-in tone `track` starts on as `kind`, if it has one, for the
    /// picker's "default" marker.
    pub fn track_default_tone_name(
        &self,
        track: usize,
        program: u8,
        kind: StringKind,
    ) -> Option<String> {
        self.track_built_in(track, program, kind)
            .map(|tone| tone.name.clone())
    }

    /// The tones that came with the open song (by its track index), heard at once: only
    /// what changed is sent.
    pub fn set_track_tones(&mut self, tones: &std::collections::BTreeMap<usize, Tone>) {
        if &self.tones == tones {
            return;
        }
        self.tones = tones.clone();
        #[cfg(not(target_arch = "wasm32"))]
        self.open_loops();
        self.send_tones();
    }

    /// The tones of further sounds, by `(track, sound index)`.
    pub fn set_lane_tones(&mut self, tones: std::collections::BTreeMap<(usize, usize), Tone>) {
        if self.lane_tones == tones {
            return;
        }
        self.lane_tones = tones;
        #[cfg(not(target_arch = "wasm32"))]
        self.open_loops();
        self.send_tones();
    }

    /// The tones that came with the open song (by its track index).
    pub fn track_tones(&self) -> &std::collections::BTreeMap<usize, Tone> {
        &self.tones
    }

    /// The tracks' sends into the compressor bus (by the song's track index), heard at
    /// once.
    pub fn set_comp_sends(&mut self, sends: Vec<(usize, u8)>) {
        if self.comp_sends == sends {
            return;
        }
        self.comp_sends = sends;
        self.send_comp_sends();
    }

    /// The tracks' sends into the compressor bus (by the song's track index).
    pub fn comp_sends(&self) -> &[(usize, u8)] {
        &self.comp_sends
    }

    /// Gives the running synthesizer every track's comp send (a new one starts with none).
    pub(super) fn send_comp_sends(&mut self) {
        if let Some(player) = sound_player!(self) {
            for &(track, value) in &self.comp_sends {
                let _ = player.set_comp_send(track, value);
            }
        }
    }

    /// The tracks' input trims (0 dB where none is given), heard at once.
    pub fn set_trims(&mut self, trims: Vec<(SoundOf, f32)>) {
        if self.trims == trims {
            return;
        }
        self.trims = trims;
        self.send_trims();
    }

    /// The input trims before the sounds' chains (only those that have one).
    pub fn trims(&self) -> &[(SoundOf, f32)] {
        &self.trims
    }

    /// Gives the running synthesizer every track's input trim (a new one starts at 0 dB).
    pub(super) fn send_trims(&mut self) {
        let trims: Vec<(usize, f32)> = self
            .trims
            .iter()
            .filter_map(|&(sound, db)| Some((self.target_lane(sound)?, db)))
            .collect();
        if let Some(player) = sound_player!(self) {
            for (lane, db) in trims {
                let _ = player.set_trim(lane, db);
            }
        }
    }

    /// The kind's default tone: the sound and chain from the settings (what a preset
    /// without a tone of its own plays).
    pub fn default_tone(&self, kind: StringKind) -> Tone {
        Tone {
            kind,
            sound: self.string_sounds.get(kind),
            chain: self.string_chains.get(kind).clone(),
        }
    }

    /// The default tone of `program` for strings of `kind`: the built-in library's tone
    /// when the program has one of that kind, else the plain strings of the kind (their
    /// sound from the settings, no effects). A built-in tone is as it was imported (so the
    /// pickers recognise it); playback normalizes a default's loudness just before it
    /// builds the chain (see `send_tones`).
    pub fn default_tone_for(&self, program: u8, kind: StringKind) -> Tone {
        crate::tone_library::for_program(program, kind).map_or_else(
            || Tone {
                kind,
                sound: self.string_sounds.get(kind),
                chain: ChainSetting::default(),
            },
            |built_in| built_in.tone.clone(),
        )
    }

    /// Prepares `track`'s chain again with the blocks as they are set now, for a change
    /// that alters a prepared response rather than a knob value: a room's length. The
    /// window calls it when the length knob is let go, so a drag does not rebuild the room
    /// on every step (each rebuilding resamples the whole tail).
    pub fn rebuild_chain(&mut self, track: usize) {
        self.sent_tones.remove(&track);
        self.send_tones();
    }

    /// Reads the impulse response at `path` (once; later calls use the copy read).
    pub fn impulse(&mut self, path: &Path) -> Result<Arc<ImpulseResponse>, String> {
        if let Some(response) = self.impulses.get(path) {
            return Ok(Arc::clone(response));
        }
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let bytes = read_impulse_file(path).map_err(|e| format!("cannot read {name}: {e}"))?;
        let response =
            Arc::new(ImpulseResponse::from_wav(&bytes).map_err(|e| format!("{name}: {e}"))?);
        self.impulses
            .insert(path.to_path_buf(), Arc::clone(&response));
        Ok(response)
    }

    /// The engine's chain for `setting`: its blocks (an impulse response that cannot be
    /// read leaves its place empty, and says why once). `track`: the track it plays on,
    /// whose plugins the parameter view then reaches while they play.
    fn chain_spec(&mut self, owner: Option<ChainOwner>, setting: &ChainSetting) -> ChainSpec {
        let mut spec = ChainSpec::default();
        for (index, (place, block)) in spec.blocks.iter_mut().zip(&setting.blocks).enumerate() {
            *place = match (block.choice, &block.file) {
                (BlockChoice::Empty, _) => None,
                (BlockChoice::Plugin, _) => block.plugin.as_ref().and_then(|plugin| {
                    self.plugins
                        .block_kind(plugin, owner.map(|owner| owner.owner(index)))
                }),
                (BlockChoice::Reverb, _) => Some(BlockKind::Reverb),
                (BlockChoice::Amp, _) => Some(BlockKind::Amp),
                (BlockChoice::Drive, _) => Some(BlockKind::Drive),
                (BlockChoice::Compressor, _) => Some(BlockKind::Compressor),
                (BlockChoice::Eq, _) => Some(BlockKind::Eq),
                (BlockChoice::Chorus, _) => Some(BlockKind::Chorus),
                (BlockChoice::Delay, _) => Some(BlockKind::Delay),
                (BlockChoice::Gate, _) => Some(BlockKind::Gate),
                (BlockChoice::Tremolo, _) => Some(BlockKind::Tremolo),
                (BlockChoice::Phaser, _) => Some(BlockKind::Phaser),
                (BlockChoice::Flanger, _) => Some(BlockKind::Flanger),
                (BlockChoice::Wah, _) => Some(BlockKind::Wah),
                (BlockChoice::Pitch, _) => Some(BlockKind::Pitch),
                (BlockChoice::Spectrum, _) => Some(BlockKind::Spectrum),
                // A hardware effect plays in a track's own chain; elsewhere (an export, a
                // drum part) the sound passes. The buses get the track's own sends at the
                // chain's end, as without the block.
                (BlockChoice::Sends, _) if block.is_external() => match owner {
                    #[cfg(not(target_arch = "wasm32"))]
                    Some(ChainOwner::Track(track)) => self.loop_block(track),
                    _ => None,
                },
                (BlockChoice::Sends, _) => Some(BlockKind::Sends),
                // A cabinet without a file of its own plays the built-in one.
                (BlockChoice::Cabinet, None) => block.built_in_cabinet().map(BlockKind::Impulse),
                // A room without a file plays the built-in one.
                (BlockChoice::Room, None) => block.built_in_room(),
                (choice, Some(file)) => match self.impulse(file) {
                    Ok(response) if choice == BlockChoice::Room => {
                        Some(BlockKind::room(response, block.room_length()))
                    }
                    Ok(response) => Some(BlockKind::Impulse(response)),
                    Err(error) => {
                        self.chain_notices.push(error);
                        None
                    }
                },
            };
        }
        spec
    }

    /// Whether the built-in synthesizer is connected (the tones play only there).
    pub(super) fn synth_running(&self) -> bool {
        sound_player!(self).is_some()
    }

    /// Follows the sequence the synthesizer has loaded: its modelled tracks get their
    /// tones (only what differs from what they had is sent).
    pub(super) fn sync_chains(&mut self, sequence: &Sequence) {
        if !self.reverb_sent.sent {
            self.send_reverb_bus();
        }
        if !self.compressor_sent.sent {
            self.send_compressor_bus();
        }
        if !self.chorus_sent.sent {
            self.send_chorus_bus();
        }
        if self.master_sent.is_none() {
            self.send_master_chain();
        }
        if self.recording_chain_sent.is_none() {
            self.send_recording_chain();
        }
        let before = std::mem::replace(&mut self.tone_targets, targets(sequence));
        if before != self.tone_targets {
            self.send_trims();
        }
        self.send_tones();
        self.send_drum_parts();
        self.send_drum_rooms();
        self.send_drum_kits();
        self.send_instruments();
    }

    /// The plugin instrument of each track a plugin plays (by song track); a change is
    /// heard from the track's next note on. A track left out goes back to the SoundFont.
    pub fn set_track_instruments(
        &mut self,
        instruments: std::collections::BTreeMap<usize, crate::chain_settings::PluginBlock>,
    ) {
        if self.instruments == instruments {
            return;
        }
        self.instruments = instruments;
        self.send_instruments();
    }

    /// The instrument of `track` changed its settings in its own editor: the engine
    /// already plays them, so they are noted as sent (no restart when the song keeps them).
    pub(crate) fn accept_instrument_state(&mut self, track: usize, state: &str) {
        let Some(plugin) = self.instruments.get_mut(&track) else {
            return;
        };
        plugin.state = state.to_owned();
        plugin.values.clear();
        // The synthesizer knows the running instrument by the settings it started with:
        // it learns the new ones, so the next handover keeps it instead of starting it
        // again.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let block = plugin.clone();
            if let Some(source) = self
                .plugins
                .instrument_source(&block, Some(Owner::instrument(track)))
                && let Some(player) = sound_player!(self)
            {
                player.keep_instrument(track, source.as_ref());
            }
        }
    }

    /// Gives the synthesizer each track's plugin instrument (it keeps one it already has),
    /// and takes it from the tracks that no longer have one.
    fn send_instruments(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.synth_running() {
                return;
            }
            let mut sources = Vec::new();
            for (&track, block) in &self.instruments.clone() {
                let source = self
                    .plugins
                    .instrument_source(block, Some(Owner::instrument(track)));
                if gscore_plugin::log::enabled() {
                    gscore_plugin::log::line(&format!(
                        "app: instrument for track {track}: '{}' ({}), plugins on {}",
                        block.name,
                        block.id,
                        source.is_some()
                    ));
                }
                sources.push((track, source));
            }
            let gone: Vec<usize> = self
                .instruments_sent
                .iter()
                .copied()
                .filter(|track| !self.instruments.contains_key(track))
                .collect();
            if let Some(player) = sound_player!(self) {
                for (track, source) in sources {
                    if let Err(error) = player.set_instrument(track, source) {
                        chain_failed(&mut self.chain_notices, &error);
                    }
                }
                for track in gone {
                    let _ = player.set_instrument(track, None);
                }
            }
            self.instruments_sent = self.instruments.keys().copied().collect();
        }
    }

    /// Sends each drum track of the loaded sequence what differs between its parts'
    /// chains and levels and what they were last given: a new chain when its blocks
    /// changed, else only the knob values and the level (so a rebuilt sequence - a mixer
    /// change, a beat preview - does not prepare every part's room again and cut its
    /// tail).
    fn send_drum_parts(&mut self) {
        if !self.synth_running() {
            return;
        }
        let mut prepare = Vec::new();
        let mut knobs = Vec::new();
        let mut levels = Vec::new();
        for target in self.tone_targets.clone() {
            if !target.drums {
                continue;
            }
            for part in crate::chain_settings::DrumPart::ALL {
                let chain = self.track_drum_part_chain(target.song_track, target.sound_index, part);
                let (level, pan, muted, soloed, room) =
                    self.track_drum_part_mix(target.song_track, target.sound_index, part);
                let key = (target.track, part.index());
                let sent = self.sent_parts.get(&key).cloned();
                let chain_same = sent.as_ref().is_some_and(|(sent, ..)| *sent == chain);
                let mix_same = sent
                    .as_ref()
                    .is_some_and(|(_, sent_mix)| *sent_mix == (level, pan, muted, soloed, room));
                if chain_same && mix_same {
                    continue;
                }
                match sent {
                    Some((sent, ..)) if sent.same_structure(&chain) => {
                        knobs.push((key, chain.chain_knobs()));
                    }
                    _ => {
                        let spec = self.chain_spec(
                            Some(ChainOwner::DrumPart(target.track, part.index())),
                            &chain,
                        );
                        prepare.push((key, spec, chain.chain_knobs()));
                    }
                }
                if !mix_same {
                    levels.push((key, level, pan, muted, soloed, room));
                }
                self.sent_parts
                    .insert(key, (chain, (level, pan, muted, soloed, room)));
            }
        }
        if let Some(player) = sound_player!(self) {
            for ((track, part), spec, settings) in prepare {
                if let Err(error) = player.set_part_chain(track, part, spec, settings) {
                    chain_failed(&mut self.chain_notices, &error);
                }
            }
            for ((track, part), settings) in knobs {
                let _ = player.set_part_chain_settings(track, part, settings);
            }
            for ((track, part), level, pan, muted, soloed, room) in levels {
                let _ = player.set_part_level(track, part, level);
                let _ = player.set_part_pan(track, part, pan);
                let _ = player.set_part_mute(track, part, muted);
                let _ = player.set_part_solo(track, part, soloed);
                let _ = player.set_part_room(track, part, room);
            }
        }
    }

    /// Forgets what the synthesizer was given (a new one starts with nothing).
    /// Whether chains may hold plugins (M24, experimental).
    pub fn plugins_enabled(&self) -> bool {
        self.plugins.enabled()
    }

    /// The plugins in the chains (M24).
    pub(crate) fn plugins(&mut self) -> &mut crate::plugins::Plugins {
        &mut self.plugins
    }

    /// Lets chains hold plugins, or plays them without (their places pass the sound):
    /// every track's chain is made again.
    pub fn set_plugins_enabled(&mut self, enabled: bool) {
        if self.plugins.enabled() == enabled {
            return;
        }
        self.plugins.set_enabled(enabled);
        self.sent_tones.clear();
        self.send_tones();
        self.send_instruments();
    }

    /// Starts the plugin instrument of `track` again (it crashed, or asked to restart).
    pub(crate) fn rebuild_instrument(&mut self, track: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(player) = sound_player!(self) {
            let _ = player.set_instrument(track, None);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = track;
        self.send_instruments();
    }

    /// The plugin at `place` of `track`'s chain changed its settings in its own editor:
    /// the engine already plays them, so the chain sent is noted with them (the track's
    /// tone, set next, then needs no new chain, which would restart the plugin).
    /// Keeps the master's running chain in step with a plugin's settings changed in its
    /// own editor, so saving them does not make the chain again (which would close it).
    /// Keeps a drum part's running chain in step with a plugin's settings changed in its
    /// own editor (as `accept_plugin_state` does for a track).
    pub(crate) fn accept_drum_part_plugin_state(
        &mut self,
        track: usize,
        part: usize,
        place: usize,
        state: &str,
    ) {
        if let Some(plugin) = self
            .sent_parts
            .get_mut(&(track, part))
            .and_then(|(chain, _)| chain.blocks.get_mut(place))
            .and_then(|block| block.plugin.as_mut())
        {
            plugin.state = state.to_owned();
            plugin.values.clear();
        }
    }

    /// Makes a drum part's chain again (a plugin that crashed, or asked to restart).
    pub(crate) fn rebuild_drum_part(&mut self, track: usize, part: usize) {
        self.sent_parts.remove(&(track, part));
        self.send_drum_parts();
    }

    /// The plugin at `place` of the recording's effects reported the settings `state`: it
    /// has them already.
    pub(crate) fn accept_recording_plugin_state(&mut self, place: usize, state: &str) {
        if let Some(plugin) = self
            .recording_chain_sent
            .as_mut()
            .and_then(|sent| sent.blocks.get_mut(place))
            .and_then(|block| block.plugin.as_mut())
        {
            plugin.state = state.to_owned();
            plugin.values.clear();
        }
    }

    pub(crate) fn accept_master_plugin_state(&mut self, place: usize, state: &str) {
        if let Some(plugin) = self
            .master_sent
            .as_mut()
            .and_then(|sent| sent.blocks.get_mut(place))
            .and_then(|block| block.plugin.as_mut())
        {
            plugin.state = state.to_owned();
            plugin.values.clear();
        }
    }

    pub(crate) fn accept_plugin_state(&mut self, track: usize, place: usize, state: &str) {
        if let Some(plugin) = self
            .sent_tones
            .get_mut(&track)
            .and_then(|sent| sent.chain.blocks.get_mut(place))
            .and_then(|block| block.plugin.as_mut())
        {
            plugin.state = state.to_owned();
            plugin.values.clear();
        }
    }

    pub(super) fn forget_sent_tones(&mut self) {
        self.sent_tones.clear();
        self.sent_parts.clear();
        self.sent_rooms.clear();
        self.sent_kits.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.forget_sent_loops();
    }

    /// The recorded kits of the song's drum tracks, heard from their next hits.
    pub(crate) fn set_drum_kits(
        &mut self,
        kits: std::collections::BTreeMap<(usize, usize), gscore_play::DrumPlaying>,
    ) {
        if self.drum_kits != kits {
            self.drum_kits = kits;
            self.send_drum_kits();
        }
    }

    /// Gives the running synthesizer the kits it does not have yet.
    pub(super) fn send_drum_kits(&mut self) {
        if !self.synth_running() {
            return;
        }
        let kits: std::collections::BTreeMap<usize, gscore_play::DrumPlaying> = self
            .drum_kits
            .iter()
            .filter_map(|(&sound, &kit)| Some((self.target_lane(sound)?, kit)))
            .collect();
        let tracks: std::collections::BTreeSet<usize> =
            self.sent_kits.keys().chain(kits.keys()).copied().collect();
        for track in tracks {
            let kit = kits.get(&track).copied();
            if self.sent_kits.get(&track).copied() != kit
                && let Some(player) = sound_player!(self)
            {
                let _ = player.set_drum_kit(track, kit);
            }
        }
        self.sent_kits = kits;
    }

    /// The engine key of a track's sound in the sequence the synthesizer has.
    fn target_lane(&self, (track, sound): (usize, usize)) -> Option<usize> {
        if sound == 0 {
            return Some(track);
        }
        let mut targets = self.tone_targets.iter();
        targets
            .find(|target| (target.song_track, target.sound_index) == (track, sound))
            .map(|target| target.track)
    }

    /// The recorded kits to render audio export with.
    pub fn export_kits(&self) -> Vec<(SoundOf, gscore_play::DrumPlaying)> {
        self.drum_kits
            .iter()
            .map(|(&sound, &kit)| (sound, kit))
            .collect()
    }

    /// The drum kits' rooms and their own sends, heard at once.
    pub(crate) fn set_drum_rooms(
        &mut self,
        rooms: std::collections::BTreeMap<(usize, usize), super::DrumRoomChoice>,
    ) {
        if self.drum_rooms == rooms {
            return;
        }
        self.drum_rooms = rooms;
        self.send_drum_rooms();
    }

    /// Gives the running synthesizer each kit's room and own send: a room it has not
    /// received yet is prepared, a changed one only gets its new knobs (so its tail is not
    /// cut while a knob turns).
    pub(super) fn send_drum_rooms(&mut self) {
        if !self.synth_running() {
            return;
        }
        let rooms: Vec<(usize, super::DrumRoomChoice)> = self
            .drum_rooms
            .iter()
            .filter_map(|(&sound, choice)| Some((self.target_lane(sound)?, choice.clone())))
            .collect();
        for (track, choice) in rooms {
            let (spec, knobs) = drum_room_chain(&choice.room);
            let sent = self.sent_rooms.get(&track).cloned();
            let room_changed = sent.as_ref().map(|sent| &sent.room) != Some(&choice.room);
            if room_changed {
                let player = sound_player!(self);
                if let Some(player) = player {
                    let result = if sent.is_some() {
                        player.set_track_room_settings(track, knobs)
                    } else {
                        player.set_track_room(track, spec, knobs)
                    };
                    if let Err(error) = result {
                        chain_failed(&mut self.chain_notices, &error);
                    }
                }
            }
            if sent.as_ref().map(|sent| sent.send) != Some(choice.send)
                && let Some(player) = sound_player!(self)
            {
                let _ = player.set_track_room_send(track, choice.send);
            }
            self.sent_rooms.insert(track, choice);
        }
    }

    /// Takes the tracks of `sequence` as the ones to render, for the tone tool's offline
    /// mix (playback does this when the synthesizer loads a sequence).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn follow_for_export(&mut self, sequence: &Sequence) {
        self.tone_targets = targets(sequence);
    }

    /// What plays the song's track `track` in `sequence` with `rse_tones` mapped: the
    /// built-in tone's name, the kind's plain strings or the SoundFont, for the tone tool.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn export_label(
        &self,
        sequence: &Sequence,
        rse_tones: &std::collections::BTreeMap<usize, String>,
        track: usize,
    ) -> String {
        let Some(target) = targets(sequence).into_iter().find(|t| t.track == track) else {
            return String::new();
        };
        if target.drums {
            return "drums".to_owned();
        }
        let Some(kind) = target.kind else {
            return format!("SoundFont program {}", target.program);
        };
        rse_tones
            .get(&track)
            .and_then(|name| crate::tone_library::find(name))
            .filter(|tone| tone.tone.kind == kind)
            .or_else(|| crate::tone_library::for_program(target.program, kind))
            .map_or_else(
                || format!("{kind:?} strings (program {})", target.program),
                |tone| format!("{} (program {})", tone.name, target.program),
            )
    }

    /// The drum kits' rooms to render audio export with.
    pub fn export_rooms(&self) -> Vec<(SoundOf, gscore_audio::RoomChoice)> {
        self.drum_rooms
            .iter()
            .map(|(&sound, choice)| {
                let (spec, knobs) = drum_room_chain(&choice.room);
                (sound, (sound.0, spec, knobs, choice.send))
            })
            .collect()
    }

    /// What `target` should play: the tone the song gave it, or its kind's default (a
    /// SoundFont track: only its chain).
    pub(super) fn wanted_tone(&self, target: &ToneTarget) -> SentTone {
        // The tone that came with the song, if it is for the strings that play it.
        let own = if target.sound_index == 0 {
            self.tones.get(&target.song_track)
        } else {
            self.lane_tones
                .get(&(target.song_track, target.sound_index))
        }
        .filter(|tone| Some(tone.kind) == target.kind)
        .cloned();
        let mut wanted = match target.kind {
            // The SoundFont plays it: only the chain the song gave it (the defaults
            // are the modelled strings'); no string sound.
            None => SentTone {
                sound: None,
                chain: if target.sound_index == 0 {
                    self.tones.get(&target.song_track)
                } else {
                    self.lane_tones
                        .get(&(target.song_track, target.sound_index))
                }
                .map(|tone| tone.chain.clone())
                .unwrap_or_else(|| {
                    // A drum track with no tone of its own runs the drum bus: a
                    // light compressor that glues the kit together.
                    // Any other track the SoundFont plays runs its program's
                    // built-in chain.
                    if target.drums {
                        self.drum_bus_chain()
                    } else {
                        crate::chain_settings::default_soundfont_chain(target.program)
                    }
                }),
            },
            Some(kind) => {
                let default = own.is_none();
                let mut tone = own.unwrap_or_else(|| {
                    self.track_default_tone(target.song_track, target.program, kind)
                });
                if default {
                    // The tone's loudness is part of the tone (its output level was
                    // measured when it was added); only the machine's string level
                    // for the kind is matched, so a tone saved on other strings is
                    // not weak or loud beside the rest.
                    let target_level = self.string_sounds.get(kind).level;
                    crate::tone_library::normalize_string_level(&mut tone, target_level);
                }
                // Every tone brings its own string sound (a built-in one may differ
                // from the kind's settings); only a SoundFont track stays without one.
                SentTone {
                    sound: Some(tone.sound),
                    chain: tone.chain,
                }
            }
        };
        wanted.chain.lowest = target.lowest;
        wanted
    }

    /// Sends each modelled track of the loaded sequence what differs between its tone and
    /// what it was last given.
    pub(super) fn send_tones(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.place_loops();
        if !self.synth_running() {
            return;
        }
        for target in self.tone_targets.clone() {
            let wanted = self.wanted_tone(&target);
            let sent = self.sent_tones.get(&target.track).cloned();
            #[cfg(not(target_arch = "wasm32"))]
            let same_loop = self.loop_is_sent(target.track);
            #[cfg(target_arch = "wasm32")]
            let same_loop = true;
            if same_loop && sent.as_ref() == Some(&wanted) {
                continue;
            }
            if sent.as_ref().map(|sent| sent.sound) != Some(wanted.sound) {
                self.send_track_model(target.track, wanted.sound);
            }
            match &sent {
                Some(sent) if same_loop && sent.chain.same_structure(&wanted.chain) => {
                    self.send_chain_knobs(target.track, &wanted.chain);
                }
                _ => self.send_chain(target.track, &wanted.chain),
            }
            self.sent_tones.insert(target.track, wanted);
            #[cfg(not(target_arch = "wasm32"))]
            self.note_loop_sent(target.track);
        }
    }

    /// The chains the live input can play through on `track`: one for each of its sounds
    /// that has its own, whether the track is heard or silent (muted, not soloed). Empty
    /// before the track's tone is known.
    pub fn monitor_chains(&self, track: usize) -> Vec<MonitorChain> {
        let targets = self.monitor_targets.iter();
        targets
            .filter(|target| target.song_track == track)
            .map(|target| {
                // What the running synthesizer has (a plugin's state it reported back), else
                // the tone: without the synthesizer, or while the track is silent, nothing is
                // sent, so what was sent may be old.
                let sent = (self.synth_running() && self.tone_targets.contains(target))
                    .then(|| self.sent_tones.get(&target.track))
                    .flatten();
                MonitorChain {
                    sound: target.sound_index,
                    lane: target.track,
                    setting: sent
                        .map_or_else(|| self.wanted_tone(target), Clone::clone)
                        .chain,
                }
            })
            .collect()
    }

    /// The engine's chain for the monitor's `setting` of the lane `track`. Its plugins are
    /// started on their own and share the track's parameter values.
    pub fn monitor_spec(
        &mut self,
        track: usize,
        setting: &ChainSetting,
    ) -> (ChainSpec, gscore_audio::ChainKnobs) {
        // Playback has the hardware effects: the monitor passes the sound there.
        let mut setting = setting.clone();
        for block in &mut setting.blocks {
            if block.is_external() {
                *block = BlockSetting::default();
            }
        }
        (
            self.chain_spec(Some(ChainOwner::Track(track)), &setting),
            setting.chain_knobs(),
        )
    }

    /// Gives `track` its own string sound (`None`: its kind's).
    fn send_track_model(&mut self, track: usize, sound: Option<StringSound>) {
        if let Some(player) = sound_player!(self)
            && let Err(error) = player.set_track_model(track, sound.map(|sound| sound.model()))
        {
            chain_failed(&mut self.chain_notices, &error);
        }
    }

    /// Sends the chain `setting` for `track`, to be prepared on the synthesizer's thread.
    fn send_chain(&mut self, track: usize, setting: &ChainSetting) {
        let spec = self.chain_spec(Some(ChainOwner::Track(track)), setting);
        let knobs = setting.chain_knobs();
        if let Some(player) = sound_player!(self)
            && let Err(error) = player.set_chain(track, spec, knobs)
        {
            chain_failed(&mut self.chain_notices, &error);
        }
    }

    /// Sends the knob values of `setting` for `track`.
    fn send_chain_knobs(&mut self, track: usize, setting: &ChainSetting) {
        // A plugin's parameters go to it directly (they are not knobs of the engine).
        for (place, block) in setting.blocks.iter().enumerate() {
            if let Some(plugin) = &block.plugin {
                self.plugins
                    .set_values(Owner::track(track, place), &plugin.values);
            }
        }
        let knobs = setting.chain_knobs();
        if let Some(player) = sound_player!(self) {
            let _ = player.set_chain_settings(track, knobs);
        }
    }

    /// The tones to render audio export with.
    pub(crate) fn export_tones(&mut self) -> ExportTones {
        let first = self.tones.iter();
        let first = first.map(|(&track, tone)| ((track, 0), tone.clone()));
        let further = self.lane_tones.iter();
        let track_tones: Vec<(SoundOf, Tone)> = first
            .chain(further.map(|(&sound, tone)| (sound, tone.clone())))
            .collect();
        let own = track_tones
            .into_iter()
            .map(|(sound, tone)| {
                let spec = self.chain_spec(None, &tone.chain);
                (
                    sound,
                    tone.kind,
                    tone.sound.model(),
                    spec,
                    tone.chain.chain_knobs(),
                )
            })
            .collect();
        let defaults = super::STRING_KINDS
            .iter()
            .map(|&kind| {
                let mut tone = self.default_tone_for(0, kind);
                let target_level = self.string_sounds.get(kind).level;
                crate::tone_library::normalize_string_level(&mut tone, target_level);
                let spec = self.chain_spec(None, &tone.chain);
                (kind, tone.sound.model(), spec, tone.chain.chain_knobs())
            })
            .collect();
        // The guitar and bass programs, each with the library's tone of its own; a track
        // switched to another kind falls back to that kind's default above.
        let program_defaults = (24..=39_u8)
            .filter_map(|program| {
                let kind = StringKind::for_program(program)?;
                let mut tone = self.default_tone_for(program, kind);
                let target_level = self.string_sounds.get(kind).level;
                crate::tone_library::normalize_string_level(&mut tone, target_level);
                let spec = self.chain_spec(None, &tone.chain);
                Some((
                    program,
                    kind,
                    tone.sound.model(),
                    spec,
                    tone.chain.chain_knobs(),
                ))
            })
            .collect();
        let mapped: Vec<(usize, Tone)> = self
            .rse_tones
            .iter()
            .filter_map(|(&track, name)| {
                Some((track, crate::tone_library::find(name)?.tone.clone()))
            })
            .collect();
        let rse_defaults = mapped
            .into_iter()
            .map(|(track, mut tone)| {
                let target_level = self.string_sounds.get(tone.kind).level;
                crate::tone_library::normalize_string_level(&mut tone, target_level);
                let spec = self.chain_spec(None, &tone.chain);
                (
                    track,
                    tone.kind,
                    tone.sound.model(),
                    spec,
                    tone.chain.chain_knobs(),
                )
            })
            .collect();
        let drum_chain = self.drum_bus_chain();
        let drum_bus = (self.chain_spec(None, &drum_chain), drum_chain.chain_knobs());
        let soundfont = (0..=127_u8)
            .map(|program| {
                let chain = crate::chain_settings::default_soundfont_chain(program);
                (self.chain_spec(None, &chain), chain.chain_knobs())
            })
            .collect();
        ExportTones {
            own,
            defaults,
            program_defaults,
            rse_defaults,
            drum_bus,
            soundfont,
        }
    }

    /// A message about the chains, once.
    pub(super) fn chain_notice(&mut self) -> Option<String> {
        (!self.chain_notices.is_empty()).then(|| self.chain_notices.remove(0))
    }
}

impl Playback {
    /// The mixer's reverb bus as it is set.
    pub fn reverb_bus(&self) -> crate::settings::ReverbBus {
        self.reverb_bus.clone()
    }

    /// Takes the reverb bus without sending it (when the settings load).
    pub fn store_reverb_bus(&mut self, bus: crate::settings::ReverbBus) {
        self.reverb_bus = bus.sanitized();
    }

    /// Sets the reverb bus, heard at once: prepared the first time, otherwise only its
    /// knobs, level and mute are sent (so its tail is not cut while a knob turns).
    pub fn set_reverb_bus(&mut self, bus: crate::settings::ReverbBus) {
        self.reverb_bus = bus.sanitized();
        self.send_reverb_bus();
    }

    /// The mixer's compressor bus as it is set.
    pub fn compressor_bus(&self) -> crate::settings::CompressorBus {
        self.compressor_bus.clone()
    }

    /// Takes the compressor bus without sending it (when the settings load).
    pub fn store_compressor_bus(&mut self, bus: crate::settings::CompressorBus) {
        self.compressor_bus = bus.sanitized();
    }

    /// Sets the compressor bus, heard at once (a new block prepares it, knobs go straight
    /// to the running one).
    pub fn set_compressor_bus(&mut self, bus: crate::settings::CompressorBus) {
        self.compressor_bus = bus.sanitized();
        self.send_compressor_bus();
    }

    /// The mixer's chorus bus as it is set.
    pub fn chorus_bus(&self) -> crate::settings::ChorusBus {
        self.chorus_bus.clone()
    }

    /// Takes the chorus bus without sending it (when the settings load).
    pub fn store_chorus_bus(&mut self, bus: crate::settings::ChorusBus) {
        self.chorus_bus = bus.sanitized();
    }

    /// Sets the chorus bus, heard at once (a new block prepares it, knobs go straight to
    /// the running one).
    pub fn set_chorus_bus(&mut self, bus: crate::settings::ChorusBus) {
        self.chorus_bus = bus.sanitized();
        self.send_chorus_bus();
    }

    /// The master's chain as the synthesizer has it (the song's, else this machine's).
    pub fn master_chain(&self) -> ChainSetting {
        self.master_chain.clone()
    }

    /// Takes the master's chain without sending it (when the settings load).
    pub fn store_master_chain(&mut self, chain: ChainSetting) {
        self.master_chain = chain;
    }

    /// Sets the master's chain, heard at once (a new block prepares it, knobs go straight
    /// to the running one).
    pub fn set_master_chain(&mut self, chain: ChainSetting) {
        self.master_chain = chain;
        self.send_master_chain();
    }

    /// An independent instance of the playback bus for low-latency monitoring.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn monitor_bus_spec(&mut self, block: &BlockSetting) -> ChainSpec {
        self.bus_parts(block, None).0
    }

    /// The chain a bus runs, as the engine takes it, and its knob values. A bus runs one
    /// block: a reverb or a room, a compressor, or nothing.
    fn bus_parts(
        &mut self,
        block: &BlockSetting,
        owner: Option<Owner>,
    ) -> (ChainSpec, [BlockSettings; BLOCKS]) {
        let mut settings = [BlockSettings::default(); BLOCKS];
        if let Some(slot) = settings.first_mut() {
            *slot = block.knobs();
        }
        let mut spec = ChainSpec::default();
        let prepared = match block.choice {
            BlockChoice::Empty => None,
            BlockChoice::Reverb => Some(BlockKind::Reverb),
            BlockChoice::Chorus => Some(BlockKind::Chorus),
            BlockChoice::Compressor => Some(BlockKind::Compressor),
            // A bus never runs a display: it holds a reverb, a room, a compressor or
            // nothing (see the buses' `sanitized`).
            BlockChoice::Spectrum | BlockChoice::Sends => None,
            // A room without a file plays the built-in one.
            BlockChoice::Room => match block.file.as_ref() {
                None => block.built_in_room(),
                Some(file) => match self.impulse(file) {
                    Ok(response) => Some(BlockKind::room(response, block.room_length())),
                    Err(error) => {
                        self.chain_notices.push(error);
                        None
                    }
                },
            },
            BlockChoice::Cabinet => block
                .file
                .as_ref()
                .and_then(|file| match self.impulse(file) {
                    Ok(response) => Some(BlockKind::Impulse(response)),
                    Err(error) => {
                        self.chain_notices.push(error);
                        None
                    }
                }),
            // A bus never runs an amp, a drive pedal, an EQ, a delay or a modulation
            // block: `sanitized` keeps them out.
            BlockChoice::Amp
            | BlockChoice::Drive
            | BlockChoice::Eq
            | BlockChoice::Delay
            | BlockChoice::Gate
            | BlockChoice::Tremolo
            | BlockChoice::Phaser
            | BlockChoice::Flanger
            | BlockChoice::Wah
            | BlockChoice::Pitch => None,
            BlockChoice::Plugin => block
                .plugin
                .as_ref()
                .and_then(|plugin| self.plugins.block_kind(plugin, owner)),
        };
        if let Some(slot) = spec.blocks.first_mut() {
            *slot = prepared;
        }
        (spec, settings)
    }

    /// Prepares `which` on the synthesizer's thread (once per player, or when what it runs
    /// changes), otherwise sends only its knob values, level and mute.
    fn send_bus(&mut self, which: gscore_audio::Bus, block: &BlockSetting, level: u8, muted: bool) {
        if !self.synth_running() {
            return;
        }
        let structure = (block.choice, block.file.clone());
        let (spec, settings) = self.bus_parts(block, Some(Owner::bus(which, 0)));
        let knobs = gscore_audio::ChainKnobs {
            settings,
            output_db: 0.0,
        };
        let sent = match which {
            gscore_audio::Bus::Reverb => &mut self.reverb_sent,
            gscore_audio::Bus::Compressor => &mut self.compressor_sent,
            gscore_audio::Bus::Chorus => &mut self.chorus_sent,
        };
        if let Some(player) = sound_player!(self) {
            if sent.sent && sent.structure.as_ref() == Some(&structure) {
                let _ = player.set_bus_settings(which, knobs, level, muted);
            } else if let Err(error) = player.set_bus(which, spec, knobs, level, muted) {
                chain_failed(&mut self.chain_notices, &error);
            } else {
                sent.sent = true;
                sent.structure = Some(structure);
            }
        }
    }

    /// Prepares the reverb bus on the synthesizer's thread (or sends its knobs).
    pub(super) fn send_reverb_bus(&mut self) {
        let bus = self.reverb_bus.clone();
        self.send_bus(gscore_audio::Bus::Reverb, &bus.block, bus.level, bus.muted);
    }

    /// Prepares the compressor bus on the synthesizer's thread (or sends its knobs).
    pub(super) fn send_compressor_bus(&mut self) {
        let bus = self.compressor_bus.clone();
        self.send_bus(
            gscore_audio::Bus::Compressor,
            &bus.block,
            bus.level,
            bus.muted,
        );
    }

    /// Prepares the chorus bus on the synthesizer's thread (or sends its knobs).
    pub(super) fn send_chorus_bus(&mut self) {
        let bus = self.chorus_bus.clone();
        self.send_bus(gscore_audio::Bus::Chorus, &bus.block, bus.level, bus.muted);
    }

    /// Makes the master's chain again (a plugin that crashed, or asked to restart).
    /// Makes a bus's chain again (a plugin that crashed, or asked to restart).
    pub(crate) fn restart_bus(&mut self, which: gscore_audio::Bus) {
        match which {
            gscore_audio::Bus::Reverb => self.reverb_sent.sent = false,
            gscore_audio::Bus::Compressor => self.compressor_sent.sent = false,
            gscore_audio::Bus::Chorus => self.chorus_sent.sent = false,
        }
        match which {
            gscore_audio::Bus::Reverb => self.send_reverb_bus(),
            gscore_audio::Bus::Compressor => self.send_compressor_bus(),
            gscore_audio::Bus::Chorus => self.send_chorus_bus(),
        }
    }

    pub(crate) fn restart_master_chain(&mut self) {
        self.master_sent = None;
        self.send_master_chain();
    }

    /// Prepares the master's chain on the synthesizer's thread, or sends only its knob
    /// values when it still holds the same blocks. An empty chain removes it.
    pub(super) fn send_master_chain(&mut self) {
        if !self.synth_running() {
            return;
        }
        let chain = self.master_chain.clone();
        if self.master_sent.as_ref() == Some(&chain) {
            return;
        }
        let spec = self.chain_spec(Some(ChainOwner::Master), &chain);
        if let Some(player) = sound_player!(self) {
            match &self.master_sent {
                Some(sent) if sent.same_structure(&chain) => {
                    let _ = player.set_master_chain_settings(chain.chain_knobs());
                }
                _ => {
                    if let Err(error) = player.set_master_chain(spec, chain.chain_knobs()) {
                        chain_failed(&mut self.chain_notices, &error);
                    }
                }
            }
            self.master_sent = Some(chain);
        }
    }

    /// Makes the recording's effects again (a plugin that crashed, or asked to restart).
    pub(crate) fn restart_recording_chain(&mut self) {
        self.recording_chain_sent = None;
        self.send_recording_chain();
    }

    /// Sets the effects of the recording played along, heard at once.
    pub fn set_recording_chain(&mut self, chain: ChainSetting) {
        if self.recording_chain != chain {
            self.recording_chain = chain;
            self.send_recording_chain();
        }
    }

    /// The effects of the recording played along.
    #[cfg(test)]
    pub(crate) fn recording_chain(&self) -> &ChainSetting {
        &self.recording_chain
    }

    /// Prepares the recording's effects on the synthesizer's thread, or sends only their
    /// knob values when it still holds the same blocks. An empty chain removes them.
    pub(super) fn send_recording_chain(&mut self) {
        if !self.synth_running()
            || self.recording_chain_sent.as_ref() == Some(&self.recording_chain)
        {
            return;
        }
        let chain = self.recording_chain.clone();
        let knobs = chain.chain_knobs();
        let same = self
            .recording_chain_sent
            .as_ref()
            .is_some_and(|sent| sent.same_structure(&chain));
        let spec = (!same).then(|| self.chain_spec(Some(ChainOwner::Recording), &chain));
        if let Some(player) = sound_player!(self) {
            let sent = match spec {
                None => player.set_recording_chain_settings(knobs),
                Some(spec) => player.set_recording_chain(spec, knobs),
            };
            if let Err(error) = sent {
                chain_failed(&mut self.chain_notices, &error);
            }
            self.recording_chain_sent = Some(chain);
        }
    }

    /// The chain a drum track with no tone of its own runs: the drum bus (a light
    /// compressor that glues the kit together).
    pub fn drum_bus_chain(&self) -> ChainSetting {
        crate::chain_settings::default_drum_bus_chain()
    }

    /// The tones set for the drum kit's parts (by part), local to this machine.
    pub fn drum_parts(&self) -> &[crate::settings::DrumPartTone] {
        &self.drum_parts
    }

    /// Takes the drum part tones without sending them (when the settings load).
    pub fn store_drum_parts(&mut self, parts: Vec<crate::settings::DrumPartTone>) {
        self.drum_parts = parts;
    }

    /// The tone `part` of a drum kit plays on this machine, without the song's own: the
    /// one dialed in, else the built-in default.
    pub fn kit_drum_part_chain(&self, part: crate::chain_settings::DrumPart) -> ChainSetting {
        self.drum_parts
            .iter()
            .find(|tone| tone.part() == Some(part))
            .map(|tone| tone.chain.clone())
            .unwrap_or_else(|| crate::chain_settings::default_drum_part_chain(part))
    }

    /// The drum parts the open song gives sound `sound` of `track` of its own, if any.
    pub fn track_drum_parts(&self, track: usize, sound: usize) -> Option<&[super::TrackDrumPart]> {
        self.track_drum_parts
            .get(&(track, sound))
            .map(Vec::as_slice)
    }

    /// The chain `part` of `track` plays: the song's own, else this machine's kit's.
    pub fn track_drum_part_chain(
        &self,
        track: usize,
        sound: usize,
        part: crate::chain_settings::DrumPart,
    ) -> ChainSetting {
        self.track_drum_parts(track, sound)
            .and_then(|parts| parts.iter().find(|own| own.part == part))
            .map(|own| own.chain.clone())
            .unwrap_or_else(|| self.kit_drum_part_chain(part))
    }

    /// The mixing level `part` of `track` plays (0-127, 127 unity).
    pub fn track_drum_part_level(
        &self,
        track: usize,
        sound: usize,
        part: crate::chain_settings::DrumPart,
    ) -> u8 {
        self.track_drum_part(track, sound, part).level
    }

    /// `part` of a drum track as it is mixed: its level (0-127, 127 unity), its mute and
    /// its solo inside the kit.
    pub fn track_drum_part(
        &self,
        track: usize,
        sound: usize,
        part: crate::chain_settings::DrumPart,
    ) -> super::TrackDrumPart {
        self.track_drum_parts(track, sound)
            .and_then(|parts| parts.iter().find(|own| own.part == part))
            .cloned()
            .unwrap_or(super::TrackDrumPart {
                part,
                chain: ChainSetting::default(),
                level: 127,
                pan: 64,
                muted: false,
                soloed: false,
                room: 0,
            })
    }

    /// The mixing level, pan, mute, solo and room send of `part` of `track`.
    pub fn track_drum_part_mix(
        &self,
        track: usize,
        sound: usize,
        part: crate::chain_settings::DrumPart,
    ) -> (u8, u8, bool, bool, u8) {
        let own = self.track_drum_part(track, sound, part);
        (
            own.level.min(127),
            own.pan.min(127),
            own.muted,
            own.soloed,
            own.room.min(127),
        )
    }

    /// Hands the open song's per-track drum parts to playback, heard at once.
    pub fn set_track_drum_parts(
        &mut self,
        parts: std::collections::BTreeMap<(usize, usize), Vec<super::TrackDrumPart>>,
    ) {
        if self.track_drum_parts == parts {
            return;
        }
        self.track_drum_parts = parts;
        self.send_drum_parts();
    }

    /// Gives `part` of the kit `chain`, heard at once on every drum track (kept in the
    /// settings). `None`: the built-in tone again.
    pub fn set_drum_part_chain(
        &mut self,
        part: crate::chain_settings::DrumPart,
        chain: Option<ChainSetting>,
    ) {
        self.drum_parts.retain(|tone| tone.part() != Some(part));
        if let Some(chain) = chain {
            self.drum_parts
                .push(crate::settings::DrumPartTone::of(part, &chain));
        }
        self.send_drum_parts();
    }

    /// The drum parts' chains and levels to render audio export with.
    pub fn export_parts(&mut self) -> Vec<(SoundOf, gscore_audio::PartChoice)> {
        let mut parts = Vec::new();
        // The song's, also when nothing was played yet, and those of the tone tool.
        let targets = self.tone_targets.iter().filter(|target| target.drums);
        let targets = targets.map(|target| (target.song_track, target.sound_index));
        let sounds: std::collections::BTreeSet<SoundOf> =
            targets.chain(self.drum_rooms.keys().copied()).collect();
        for (track, sound) in sounds {
            for part in crate::chain_settings::DrumPart::ALL {
                let chain = self.track_drum_part_chain(track, sound, part);
                let (level, pan, _, _, room) = self.track_drum_part_mix(track, sound, part);
                let spec = self.chain_spec(None, &chain);
                parts.push((
                    (track, sound),
                    (
                        track,
                        part.index(),
                        level,
                        pan,
                        room,
                        spec,
                        chain.chain_knobs(),
                    ),
                ));
            }
        }
        parts
    }

    /// The buses to render audio export with.
    pub fn export_buses(&mut self) -> gscore_audio::BusChoices {
        let reverb = self.reverb_bus.clone();
        let compressor = self.compressor_bus.clone();
        let chorus = self.chorus_bus.clone();
        let master = self.master_chain.clone();
        let (reverb_spec, reverb_settings) = self.bus_parts(&reverb.block, None);
        let (comp_spec, comp_settings) = self.bus_parts(&compressor.block, None);
        let (chorus_spec, chorus_settings) = self.bus_parts(&chorus.block, None);
        let master_spec = self.chain_spec(None, &master);
        // Each plugin instrument with a host of its own, rendered offline.
        let instruments = self
            .instruments
            .clone()
            .into_iter()
            .filter_map(|(track, block)| {
                Some(gscore_audio::InstrumentChoice {
                    track,
                    source: self.plugins.instrument_source(&block, None)?,
                })
            })
            .collect();
        let master_settings = {
            let mut settings = [BlockSettings::default(); BLOCKS];
            for (slot, block) in settings.iter_mut().zip(&master.blocks) {
                *slot = block.knobs();
            }
            settings
        };
        gscore_audio::BusChoices {
            reverb: Some(gscore_audio::BusChoice {
                spec: reverb_spec,
                knobs: gscore_audio::ChainKnobs {
                    settings: reverb_settings,
                    output_db: 0.0,
                },
                level: reverb.level,
                muted: reverb.muted,
            }),
            compressor: Some(gscore_audio::BusChoice {
                spec: comp_spec,
                knobs: gscore_audio::ChainKnobs {
                    settings: comp_settings,
                    output_db: 0.0,
                },
                level: compressor.level,
                muted: compressor.muted,
            }),
            chorus: Some(gscore_audio::BusChoice {
                spec: chorus_spec,
                knobs: gscore_audio::ChainKnobs {
                    settings: chorus_settings,
                    output_db: 0.0,
                },
                level: chorus.level,
                muted: chorus.muted,
            }),
            master: (!gscore_audio::chain_is_empty(&master_spec) || master.output_db.abs() > 1e-4)
                .then_some(gscore_audio::BusChoice {
                    spec: master_spec,
                    knobs: gscore_audio::ChainKnobs {
                        settings: master_settings,
                        output_db: master.output_db,
                    },
                    level: 127,
                    muted: false,
                }),
            // Each track's Comp send, once the mixer has them (step 5).
            comp_sends: Vec::new(),
            loudness_db: self.loudness_db,
            instruments,
        }
    }

    /// Sets the open song's loudness gain (dB) before the master's chain: playback glides
    /// there, and audio export renders with it.
    pub fn set_loudness_gain(&mut self, db: f32) {
        let db = if db.is_finite() { db } else { 0.0 };
        if (db - self.loudness_db).abs() > 1e-3 {
            self.loudness_db = db;
            self.send_loudness_gain();
        }
    }

    /// The loudness gain playback has (dB).
    pub fn loudness_gain(&self) -> f32 {
        self.loudness_db
    }

    /// Gives the synthesizer the loudness gain (the browser's worklet has none yet).
    pub(super) fn send_loudness_gain(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(super::Active::Synth(player)) = &self.player {
            let _ = player.set_loudness_gain(self.loudness_db);
        }
    }

    /// A fingerprint of everything outside the song that shapes how it sounds (the
    /// engines, string sounds and chains, drum parts, rooms and buses; not the master's
    /// chain, which comes after the loudness gain): when it changes, the song is measured
    /// again.
    pub fn sound_fingerprint(&self) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        format!(
            "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}",
            self.soundfont,
            self.modelled_guitars,
            self.track_engines,
            self.string_sounds,
            self.string_chains,
            self.drum_parts,
            self.track_drum_parts,
            self.tones,
            self.rse_tones,
            self.comp_sends,
            self.trims,
            self.drum_rooms,
            self.drum_kits,
            self.reverb_bus,
            self.compressor_bus,
            self.chorus_bus,
            self.plugins_enabled(),
        )
        .hash(&mut hash);
        hash.finish()
    }
}

/// Reports a chain, room or bus the player would not take in `notices`. A player that has
/// stopped says nothing new: why it stopped (a SoundFont that would not load, a lost
/// device) is reported where it is noticed, and must not be replaced by "the player
/// stopped unexpectedly".
fn chain_failed(notices: &mut Vec<String>, error: &gscore_play::PlayError) {
    if *error != gscore_play::PlayError::Disconnected {
        notices.push(error.to_string());
    }
}

/// The most bytes an impulse response file may have: a ten-second stereo room at 96 kHz in
/// 32-bit floats is under 8 MB.
const MAX_IMPULSE_BYTES: u64 = 32 * 1024 * 1024;

/// The bytes of the impulse response file at `path`. The path comes from a song, so it may
/// name anything: only a regular file of at most [`MAX_IMPULSE_BYTES`] is read (a FIFO or
/// `/dev/zero` would block or fill the memory), and the read is capped as well, in case
/// the file grows meanwhile.
fn read_impulse_file(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;

    let too_large = || format!("it is larger than {} MB", MAX_IMPULSE_BYTES / (1024 * 1024));
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("it is not a file".to_owned());
    }
    if metadata.len() > MAX_IMPULSE_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_IMPULSE_BYTES.saturating_add(1))
                .read_to_end(&mut bytes)
        })
        .map_err(|e| e.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_IMPULSE_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::chain_settings::BlockSetting;

    #[test]
    fn a_stopped_player_is_not_reported_again_by_a_chain() {
        // Why the player stopped (a SoundFont that would not load) is the notice; a chain
        // sent to it afterwards must not replace that with "stopped unexpectedly".
        let mut notices = Vec::new();
        chain_failed(&mut notices, &gscore_play::PlayError::Disconnected);
        assert!(notices.is_empty());
        chain_failed(
            &mut notices,
            &gscore_play::PlayError::Device("no room".to_owned()),
        );
        assert_eq!(notices.len(), 1);
    }

    #[test]
    fn a_tracks_plugin_instrument_is_exported_only_while_plugins_are_on() {
        use crate::chain_settings::PluginBlock;
        let mut playback = Playback::default();
        let synth = PluginBlock {
            library: std::path::PathBuf::from("/plugins/synth.clap"),
            id: "com.example.synth".into(),
            ..PluginBlock::default()
        };
        playback.set_track_instruments([(2, synth)].into_iter().collect());
        assert!(
            playback.export_buses().instruments.is_empty(),
            "plugins are off"
        );
        playback.plugins().set_enabled(true);
        let instruments = playback.export_buses().instruments;
        assert_eq!(instruments.len(), 1);
        assert_eq!(instruments[0].track, 2);
        assert!(instruments[0].source.key().starts_with("instrument#"));
        playback.set_track_instruments(std::collections::BTreeMap::new());
        assert!(playback.export_buses().instruments.is_empty());
    }

    #[test]
    fn the_default_chorus_bus_prepares_a_chorus() {
        let mut playback = Playback::default();
        let block = playback.chorus_bus().block;
        let (spec, _) = playback.bus_parts(&block, None);
        assert!(matches!(spec.blocks.first(), Some(Some(BlockKind::Chorus))));
    }

    #[test]
    fn a_master_or_part_chain_runs_its_plugin_block() {
        use crate::chain_settings::PluginBlock;
        let mut playback = Playback::default();
        playback.plugins().set_enabled(true);
        let mut chain = ChainSetting::default();
        if let Some(slot) = chain.blocks.first_mut() {
            *slot = BlockSetting::of(BlockChoice::Plugin);
            slot.plugin = Some(Box::new(PluginBlock {
                library: std::path::PathBuf::from("/plugins/reverb.clap"),
                id: "com.example.reverb".into(),
                ..PluginBlock::default()
            }));
        }
        for owner in [
            ChainOwner::Master,
            ChainOwner::Recording,
            ChainOwner::DrumPart(2, 1),
        ] {
            let spec = playback.chain_spec(Some(owner), &chain);
            assert!(
                matches!(spec.blocks.first(), Some(Some(BlockKind::External(_)))),
                "{owner:?}"
            );
        }
        // A mixer bus holds one block, prepared apart from a track's chain.
        let Some(block) = chain.blocks.first() else {
            return;
        };
        let (spec, _) = playback.bus_parts(block, Some(Owner::bus(gscore_audio::Bus::Reverb, 0)));
        assert!(matches!(
            spec.blocks.first(),
            Some(Some(BlockKind::External(_)))
        ));
    }

    #[test]
    fn an_export_runs_a_soundfont_tracks_built_in_chain_as_playback_does() {
        // A vocal track (Voice Oohs) without a tone of its own: the export runs its
        // program's built-in chain, an OC-3 and its level, as playback sends it.
        use gscore_model::testing::{TestNote, song_with_notes};
        let mut song = song_with_notes(&[(4, &[TestNote::new(1, 3)])]).unwrap();
        let _ = song
            .set_track_program(gscore_model::TrackIndex::new(0), 53)
            .unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        let (_, chains) = Playback::default().export_tones().resolve(&sequence);
        let (track, spec, knobs) = chains.first().expect("the track has a chain");
        assert_eq!(*track, 0);
        assert_eq!(spec.blocks[0], Some(BlockKind::Compressor));
        let expected = crate::chain_settings::default_soundfont_chain(53);
        assert_eq!(knobs.output_db, expected.output_db);
        // With the track's lowest string, for a pitch block.
        let expected = expected
            .chain_knobs()
            .tuned(gscore_guitar::frequency(40, 0.0));
        assert_eq!(*knobs, expected);
    }

    /// A pitch block is as late as the track's lowest string takes: playback, the live input
    /// and an export all tell it which that is.
    #[test]
    fn the_chains_know_the_tracks_lowest_string() {
        let six: &[i8] = &[64, 59, 55, 50, 45, 40];
        let seven: &[i8] = &[64, 59, 55, 50, 45, 40, 35];
        let song = gscore_model::testing::song(&[six, seven], 1).unwrap();
        let sequence = Sequence::new(&song, None).unwrap().with_modelled_guitars();
        let mut playback = Playback {
            monitor_targets: monitor_targets(&sequence),
            ..Playback::default()
        };
        let (_, exported) = playback.export_tones().resolve(&sequence);
        for (track, key) in [(0, 40), (1, 35)] {
            let hz = gscore_guitar::frequency(key, 0.0);
            let heard = playback.monitor_chains(track)[0].setting.chain_knobs();
            assert_eq!(heard.settings[0].pitch.lowest, hz);
            let (_, _, knobs) = exported.iter().find(|(own, ..)| *own == track).unwrap();
            assert_eq!(knobs.settings[0].pitch.lowest, hz);
        }
        let mut chain = playback.monitor_chains(0)[0].setting.clone();
        chain.blocks[0] = crate::chain_settings::BlockSetting::of(BlockChoice::Pitch);
        chain.blocks[0].pitch = Some(crate::chain_settings::PitchSetting {
            semitones: -12.0,
            ..Default::default()
        });
        let after = chain.chain_knobs().settings[1].pitch.lowest;
        assert!((after - 41.2).abs() < 0.1, "behind an octave down: {after}");
        // The capo raises it.
        let mut editor = gscore_edit::TabEditor::new(song, gscore_model::TrackIndex::new(0));
        let line = gscore_edit::parse_line("set_track_capo track=1 capo=2");
        let _ = editor.execute_command(line.unwrap().unwrap()).unwrap();
        let sequence = Sequence::new(editor.song(), None).unwrap();
        assert_eq!(monitor_targets(&sequence)[0].lowest, Some(42));
    }

    /// A short mono 16-bit WAV file.
    fn wav() -> Vec<u8> {
        let samples: Vec<i16> = (0..400)
            .map(|i| ((i as f32 * 0.3).sin() * (-(i as f32) / 80.0).exp() * 30_000.0) as i16)
            .collect();
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16_u32.to_le_bytes());
        out.extend(1_u16.to_le_bytes());
        out.extend(1_u16.to_le_bytes());
        out.extend(48_000_u32.to_le_bytes());
        out.extend(96_000_u32.to_le_bytes());
        out.extend(2_u16.to_le_bytes());
        out.extend(16_u16.to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn a_cabinet_without_a_file_plays_the_built_in_one_and_a_file_replaces_it() {
        let mut playback = Playback::default();
        let mut setting = ChainSetting::default();
        setting.blocks[0] = BlockSetting::of(BlockChoice::Cabinet);
        setting.blocks[1] = BlockSetting::of(BlockChoice::Room);
        let spec = playback.chain_spec(None, &setting);
        match &spec.blocks[0] {
            Some(BlockKind::Impulse(response)) => {
                assert!(Arc::ptr_eq(response, &gscore_guitar::built_in_cabinet()))
            }
            other => panic!("the built-in cabinet, not {other:?}"),
        }
        match &spec.blocks[1] {
            Some(BlockKind::Room { response, .. }) => {
                assert!(Arc::ptr_eq(response, &gscore_guitar::built_in_room()))
            }
            other => panic!("a room without a file plays the built-in room, not {other:?}"),
        }
        // The other built-in responses: the acoustic bodies, each a structure of its own.
        let mut acoustic = setting.clone();
        acoustic.blocks[0].cabinet = crate::chain_settings::CabinetSetting::Classical;
        assert!(
            !acoustic.same_structure(&setting),
            "another response, prepared again"
        );
        match &playback.chain_spec(None, &acoustic).blocks[0] {
            Some(BlockKind::Impulse(response)) => assert!(Arc::ptr_eq(
                response,
                &gscore_guitar::body_response(gscore_guitar::BodyKind::Classical).unwrap()
            )),
            other => panic!("the classical body, not {other:?}"),
        }
        acoustic.blocks[0].cabinet = crate::chain_settings::CabinetSetting::Miked;
        match &playback.chain_spec(None, &acoustic).blocks[0] {
            Some(BlockKind::Impulse(response)) => assert!(Arc::ptr_eq(
                response,
                &gscore_guitar::measured_body_response()
            )),
            other => panic!("the measured body, not {other:?}"),
        }
        // A loaded file replaces it.
        let dir = std::env::temp_dir().join(format!("gscore-cab-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cab.wav");
        std::fs::write(&file, wav()).unwrap();
        setting.blocks[0].file = Some(file);
        match &playback.chain_spec(None, &setting).blocks[0] {
            Some(BlockKind::Impulse(response)) => {
                assert!(!Arc::ptr_eq(response, &gscore_guitar::built_in_cabinet()))
            }
            other => panic!("the file, not {other:?}"),
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_track_without_its_own_tone_plays_its_programs_built_in_one_or_plain_strings() {
        let playback = Playback::default();
        for program in 24..=39_u8 {
            let kind = StringKind::for_program(program).unwrap();
            let tone = playback.tone(0, program, kind);
            assert_eq!(tone, playback.default_tone_for(program, kind));
            match crate::tone_library::for_program(program, kind) {
                Some(built_in) => {
                    assert_eq!(tone, built_in.tone, "program {program}");
                    assert_eq!(
                        playback
                            .track_default_tone_name(0, program, kind)
                            .as_deref(),
                        Some(built_in.name.as_str())
                    );
                }
                // No built-in tone: the kind's strings as the settings have them, and
                // no effects.
                None => {
                    assert_eq!(tone.sound, playback.string_sounds().get(kind));
                    assert_eq!(tone.chain, ChainSetting::default(), "program {program}");
                    assert_eq!(playback.track_default_tone_name(0, program, kind), None);
                }
            }
        }
        // A program that is no guitar or bass has no built-in tone either.
        assert_eq!(
            playback.tone(0, 0, StringKind::Steel).chain,
            ChainSetting::default()
        );
        // A track switched to another kind gets that kind's tone, never the old kind's.
        assert_eq!(
            playback.tone(0, 30, StringKind::Bass).kind,
            StringKind::Bass
        );
    }

    #[test]
    fn a_track_whose_guitar_pro_sound_is_mapped_starts_on_that_tone() {
        // Whatever the library holds: every tone, mapped to track 2, is that track's
        // default on the tone's kind of string, ahead of the program's; other tracks and
        // other kinds keep the program's.
        for built_in in crate::tone_library::all() {
            let kind = built_in.tone.kind;
            let mut playback = Playback::default();
            playback.set_track_rse_tones(std::collections::BTreeMap::from([(
                2,
                built_in.name.clone(),
            )]));
            for program in 24..=39_u8 {
                assert_eq!(playback.tone(2, program, kind), built_in.tone);
                assert_eq!(
                    playback
                        .track_default_tone_name(2, program, kind)
                        .as_deref(),
                    Some(built_in.name.as_str())
                );
                assert_eq!(
                    playback.tone(1, program, kind),
                    playback.default_tone_for(program, kind)
                );
                let other = if kind == StringKind::Bass {
                    StringKind::Electric
                } else {
                    StringKind::Bass
                };
                assert_eq!(
                    playback.tone(2, program, other),
                    playback.default_tone_for(program, other)
                );
            }
            // The song's own tone still wins, on a bass too.
            let mut own = built_in.tone.clone();
            own.sound.level *= 0.5;
            playback.tones.insert(2, own.clone());
            assert_eq!(playback.tone(2, 30, kind), own);
        }
        // A mapping to a tone that is gone changes nothing.
        let mut playback = Playback::default();
        playback.set_track_rse_tones(std::collections::BTreeMap::from([(
            0,
            "No such tone".to_owned(),
        )]));
        assert_eq!(
            playback.tone(0, 30, StringKind::Electric),
            playback.default_tone_for(30, StringKind::Electric)
        );
    }

    #[test]
    fn a_bass_plays_the_tone_its_song_carries_like_any_track() {
        let mut playback = Playback::default();
        let mut carried = playback.default_tone_for(33, StringKind::Bass);
        carried.chain.blocks[0] = BlockSetting::of(BlockChoice::Drive);
        carried.sound.level *= 0.5;
        playback.tones.insert(4, carried.clone());
        for program in 32..=39_u8 {
            assert_eq!(
                playback.tone(4, program, StringKind::Bass),
                carried,
                "bass program {program}"
            );
            // A bass track without a tone of its own plays its program's.
            assert_eq!(
                playback.tone(5, program, StringKind::Bass),
                playback.default_tone_for(program, StringKind::Bass),
                "bass program {program}"
            );
        }
    }

    /// Review UI-2: a song's tone may name any path, and it was read whole on the UI
    /// thread; a device or a huge file is refused at once.
    #[test]
    fn an_impulse_path_to_a_device_or_a_huge_file_is_refused_fast() {
        let dir = std::env::temp_dir().join(format!("gscore-chains-big-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let huge = dir.join("huge.wav");
        // Sparse: a gigabyte that takes no disk.
        std::fs::File::create(&huge)
            .unwrap()
            .set_len(1024 * 1024 * 1024)
            .unwrap();
        let mut playback = Playback::default();
        let error = playback.impulse(&huge).unwrap_err();
        assert!(error.contains("larger than"), "{error}");
        #[cfg(unix)]
        {
            let error = playback.impulse(Path::new("/dev/zero")).unwrap_err();
            assert!(error.contains("not a file"), "{error}");
        }
        let error = playback.impulse(&dir).unwrap_err();
        assert!(error.contains("not a file"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn impulse_files_are_read_once_and_used_for_export() {
        let dir = std::env::temp_dir().join(format!("gscore-chains-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("body.wav");
        std::fs::write(&file, wav()).unwrap();
        let broken = dir.join("broken.wav");
        std::fs::write(&broken, b"RIFF....WAVE").unwrap();

        let mut playback = Playback::default();
        let first = playback.impulse(&file).unwrap();
        // The copy read is used again, even once the file is gone.
        std::fs::remove_file(&file).unwrap();
        assert!(Arc::ptr_eq(&first, &playback.impulse(&file).unwrap()));
        assert!(
            playback
                .impulse(&broken)
                .unwrap_err()
                .contains("broken.wav")
        );

        let mut chain = ChainSetting::default();
        chain.blocks[0] = BlockSetting::of(BlockChoice::Cabinet);
        chain.blocks[0].file = Some(file.clone());
        chain.blocks[1] = BlockSetting::of(BlockChoice::Room);
        chain.blocks[1].file = Some(broken);
        // A room at three times its recorded length: the chain is prepared with it.
        chain.blocks[2] = BlockSetting::of(BlockChoice::Room);
        chain.blocks[2].file = Some(file);
        chain.blocks[2].length = 3.0;
        // An amp needs no file.
        chain.blocks[3] = BlockSetting::of(BlockChoice::Amp);
        chain.blocks[4] = BlockSetting::of(BlockChoice::Drive);
        // Three steel-string tracks: the first carries this chain and a sound of its own,
        // the second a tone dialed in on nylon strings (so on steel it plays its program's
        // default), the third none. Every track gets the model of the tone it plays.
        let mut sound = playback.string_sounds().get(StringKind::Steel);
        sound.level *= 0.5;
        playback.tones.insert(
            0,
            Tone {
                kind: StringKind::Steel,
                sound,
                chain,
            },
        );
        playback.tones.insert(
            1,
            Tone {
                kind: StringKind::Nylon,
                sound,
                chain: ChainSetting::default(),
            },
        );
        assert_eq!(playback.tone(0, 0, StringKind::Steel).sound, sound);
        assert_eq!(
            playback.tone(1, 0, StringKind::Steel),
            playback.tone(2, 0, StringKind::Steel),
            "a tone of another kind does not play on steel"
        );
        let song = gscore_model::testing::song_with_notes_on_tracks(
            3,
            &[(1, &[gscore_model::testing::TestNote::new(3, 2)])],
        )
        .unwrap();
        let mut sequence = Sequence::new(&song, None).unwrap();
        {
            let performance = Arc::make_mut(&mut sequence.performance);
            for (index, track) in performance.tracks.iter_mut().enumerate() {
                // Programs without a built-in tone (a piano, say): plain strings.
                track.sound.program = u8::try_from(index).unwrap_or(0);
                for lane in &mut track.lanes {
                    lane.sound.program = u8::try_from(index).unwrap_or(0);
                }
            }
        }
        let sequence = super::super::with_engines(
            sequence,
            false,
            &[0, 1, 2].map(|track| (track, 0, TrackEngine::Modelled(StringKind::Steel))),
        );
        let (models, choices) = playback.export_tones().resolve(&sequence);
        assert_eq!(models.len(), 3, "{models:?}");
        assert_eq!(
            models.iter().map(|(track, _)| *track).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert!(
            models[0].1.level < models[1].1.level,
            "the first keeps its own sound"
        );
        assert_eq!(
            models[1].1, models[2].1,
            "the second falls back to plain steel"
        );
        assert_eq!(choices.len(), 1, "plain strings have no chain");
        let (_, spec, _) = choices
            .iter()
            .find(|(track, ..)| *track == 0)
            .expect("the first track");
        assert!(matches!(spec.blocks[0], Some(BlockKind::Impulse(_))));
        assert!(
            spec.blocks[1].is_none(),
            "a file that cannot be read leaves its place empty"
        );
        assert!(
            matches!(spec.blocks[2], Some(BlockKind::Room { length, .. }) if (length - 3.0).abs() < 1e-6),
            "{:?}",
            spec.blocks[2]
        );
        assert_eq!(spec.blocks[3], Some(BlockKind::Amp));
        assert_eq!(spec.blocks[4], Some(BlockKind::Drive));
        assert!(playback.chain_notice().unwrap().contains("broken.wav"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A further sound's tone, trim and engine used to be left out of every export.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_export_plays_every_sound_with_its_own_settings() {
        use gscore_model::testing::{GUITAR_6, song};
        use gscore_model::{SoundEntry, TrackIndex};
        let mut song = song(&[GUITAR_6, GUITAR_6, GUITAR_6], 2).unwrap();
        let track = TrackIndex::new(1);
        let lead = SoundEntry {
            name: "Lead".to_owned(),
            program: Some(30),
            ..SoundEntry::default()
        };
        // The first track's further sound has the key before it.
        let first = TrackIndex::new(0);
        let _ = song.add_track_sound(first, lead.clone()).unwrap();
        let _ = song.add_track_sound(track, lead).unwrap();
        let mut playback = Playback::default();
        let mut tone = playback.default_tone(StringKind::Electric);
        tone.chain.output_db = -7.5;
        playback.set_lane_tones([((1, 1), tone)].into_iter().collect());
        playback.set_trims(vec![((1, 0), -1.0), ((1, 1), -2.0), ((2, 0), -3.0)]);
        let audio = crate::tasks::AudioExport {
            tones: playback.export_tones(),
            trims: playback.trims().to_vec(),
            ..Default::default()
        };
        let mut stem = song.clone();
        for other in [0, 2] {
            let _ = stem.set_track_mute(TrackIndex::new(other), true).unwrap();
        }
        for song in [&song, &stem] {
            let sequence = Sequence::new(song, None).unwrap().with_modelled_guitars();
            let tracks = &sequence.performance.tracks;
            let own = tracks.iter().find(|entry| entry.track == track).unwrap();
            let key = own.lanes[1].id;
            let sounds = audio.sounds(&sequence);
            let choices = sounds.choices(&sounds.buses);
            let chain = choices.chains.iter().find(|(lane, ..)| *lane == key);
            assert_eq!(chain.map(|(.., knobs)| knobs.output_db), Some(-7.5));
            assert!(choices.trims.contains(&(1, -1.0)));
            assert!(choices.trims.contains(&(key, -2.0)));
        }
    }
}
