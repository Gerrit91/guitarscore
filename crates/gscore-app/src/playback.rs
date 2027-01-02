//! Playback in the app: the output (built-in synthesizer or a MIDI port), the player, and
//! the sequence of the open song. The player runs on its own thread (`gscore-audio`); this
//! only sends it commands, so the UI never waits for the device or the SoundFont.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::Instant;

#[cfg(target_arch = "wasm32")]
use gscore_audio::WebPlayer;
#[cfg(not(target_arch = "wasm32"))]
use gscore_audio::{MidiOutPlayer, MidiSent, SynthPlayer, midi_output_ports};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, NoteKind, Song, StringNumber, TimeSignature, TrackIndex,
    VoiceIndex,
};

/// The connected synthesizer that takes the song's sound (string models, chains, buses,
/// drum parts): the built-in one on the desktop, the AudioWorklet's in a browser; `None`
/// for a MIDI port or nothing connected. Both take the same calls. A macro, not a method,
/// so only the `player` field is borrowed and the caller may still note what it sent.
macro_rules! sound_player {
    ($playback:expr) => {
        match &$playback.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some($crate::playback::Active::Synth(player)) => Some(player),
            #[cfg(target_arch = "wasm32")]
            Some($crate::playback::Active::Web(player)) => Some(player),
            _ => None,
        }
    };
}

mod chains;

pub(crate) use chains::ExportTones;
mod demo;
#[cfg(not(target_arch = "wasm32"))]
mod loops;
pub(crate) mod media;
mod monitor;
mod preview;

pub use preview::Heard;

use gscore_play::{
    Channel, Click, ClickSound, CountIn, MidiEvent, PPQ, PlayState, Player, Sequence, sound_events,
};

/// How long an entered note sounds.
const AUDITION_LENGTH: Duration = Duration::from_millis(450);
/// The slowest and fastest fixed tempo (quarters per minute).
pub(crate) const FIXED_TEMPO_RANGE: (u32, u32) = (20, 400);
/// A track's sound: the track, and the sound's place among its sounds.
pub(crate) type SoundOf = (usize, usize);

/// The channel entered notes sound on (drums use the percussion channel). Playback is
/// stopped while a note is auditioned, and playing sends every channel's setup first.
const AUDITION_CHANNEL: u8 = 15;

/// A note sounding because it was just entered.
// The browser has no MIDI-out port to read back.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone)]
struct Audition {
    channel: Channel,
    /// The entered note's key.
    key: u8,
    /// Every key sounding: the entered note's and the other notes of its beat.
    keys: Vec<u8>,
    until: Instant,
    /// The MIDI-out port that plays it (`None`: the main output).
    port: Option<Option<String>>,
}

pub(crate) use gscore_audio::SAMPLE_RATES;

/// Every kind of modelled string.
pub(crate) const STRING_KINDS: [gscore_play::StringKind; 4] = [
    gscore_play::StringKind::Nylon,
    gscore_play::StringKind::Steel,
    gscore_play::StringKind::Electric,
    gscore_play::StringKind::Bass,
];

/// Where playback goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The built-in synthesizer, with this SoundFont.
    Synth(PathBuf),
    /// A MIDI output port; `None` picks the first port that makes sound.
    Midi(Option<String>),
}

impl Default for Output {
    fn default() -> Self {
        // A browser has no MIDI ports; the site ships (or its owner chose) a SoundFont for
        // the built-in synthesizer, so that is the output. The path is only a label there.
        #[cfg(target_arch = "wasm32")]
        {
            Output::Synth(PathBuf::from(BROWSER_SOUNDFONT_NAME))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Output::Midi(None)
        }
    }
}

/// The bundled browser SoundFont's name, as the toolbar and the settings show it.
#[cfg(target_arch = "wasm32")]
pub const BROWSER_SOUNDFONT_NAME: &str = "GeneralUser GS 2.0.3";

pub(crate) use gscore_sound_state::playback::{MidiOutRoute, TrackDrumPart};

/// What each MIDI-out port plays, by the port requested ([`MidiOutRoute::port`]).
type MidiSequences = Vec<(Option<String>, Arc<Sequence>)>;

/// A drum kit's one shared room and the kit's own send into it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DrumRoomChoice {
    pub room: crate::chain_settings::BlockSetting,
    /// 0-127, 127 the whole kit (after the parts' levels).
    pub send: u8,
}

/// What a drum part was last given: its chain, and its level, pan, mute, solo and room
/// send.
type SentPart = (
    crate::chain_settings::ChainSetting,
    (u8, u8, bool, bool, u8),
);

/// One MIDI output port that plays MIDI-out tracks.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct MidiOutConnection {
    /// The port requested (`None`: the first that makes sound), which routes match.
    requested: Option<String>,
    player: MidiOutPlayer,
}

/// The connected player.
#[derive(Debug)]
enum Active {
    #[cfg(not(target_arch = "wasm32"))]
    Midi(MidiOutPlayer),
    #[cfg(not(target_arch = "wasm32"))]
    Synth(SynthPlayer),
    /// The browser's AudioWorklet synthesizer.
    #[cfg(target_arch = "wasm32")]
    Web(WebPlayer),
    /// A player for playback tests: no device, its loading and calls counted.
    #[cfg(test)]
    Test(TestPlayer),
}

impl Active {
    fn player(&self) -> &dyn Player {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Active::Midi(p) => p,
            #[cfg(not(target_arch = "wasm32"))]
            Active::Synth(p) => p,
            #[cfg(target_arch = "wasm32")]
            Active::Web(p) => p,
            #[cfg(test)]
            Active::Test(p) => p,
        }
    }

    fn player_mut(&mut self) -> &mut dyn Player {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Active::Midi(p) => p,
            #[cfg(not(target_arch = "wasm32"))]
            Active::Synth(p) => p,
            #[cfg(target_arch = "wasm32")]
            Active::Web(p) => p,
            #[cfg(test)]
            Active::Test(p) => p,
        }
    }

    fn error(&self) -> Option<String> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Active::Midi(p) => p.error(),
            #[cfg(not(target_arch = "wasm32"))]
            Active::Synth(p) => p.error(),
            #[cfg(target_arch = "wasm32")]
            Active::Web(p) => p.error(),
            #[cfg(test)]
            Active::Test(p) => p.error.clone(),
        }
    }
}

/// How long the "the synthesizer is not keeping up" notice waits before it may be shown
/// again: a real dropout must not fill the screen, but the first one is told.
const KEEP_UP_NOTICE_GAP: Duration = Duration::from_secs(5);

/// A Play pressed while the SoundFont was loading, started once it is ready.
#[derive(Debug, Clone, Copy)]
struct PendingPlay {
    /// Where it starts (the cursor or the selection), `None` for the beginning.
    from: Option<BeatPosition>,
    /// The exact tick a fresh start plays from, if one was asked for.
    exact: Option<u64>,
}

/// A count-in bar played as one sequence with the song after it ([`gscore_play::lead_in`]),
/// so the song follows the last click without a gap. The player's tick `t` past the bar
/// is the song's tick `t - bar + start`.
#[derive(Debug)]
struct Lead {
    /// The count-in's clicks.
    clicks: Arc<Sequence>,
    /// Where the song starts (its tick).
    start: u64,
    /// How long the count-in is, in the player's ticks.
    bar: u64,
    /// The time signature of the bar being counted in.
    signature: TimeSignature,
    /// Whether the player has been seen inside the count-in (its position from before
    /// the load is not trusted until then).
    armed: bool,
    /// Whether the count-in is over and the song plays.
    passed: bool,
}

/// The light on the toolbar's metronome or count-in button right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeatBlink {
    /// Whether the count-in's button blinks instead of the metronome's.
    pub count_in: bool,
    /// Whether it is lit.
    pub light: BeatLight,
    /// How long until it goes on or off.
    pub left: Duration,
}

/// A light that is on for the first part of every beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeatLight {
    /// Between two beats.
    Off,
    /// On a beat.
    Beat,
    /// On the first beat of a bar.
    First,
}

/// The speeds the toolbar offers; any other is typed.
pub const SPEED_CHOICES: [f32; 8] = [0.25, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1];

/// The slowest and fastest playback speed (any speed in between can be typed).
pub const SPEED_RANGE: (f32, f32) = (0.25, 1.5);

/// A playback speed trainer: practise a loop slowly, and raise the speed every few passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedTrainer {
    /// Whether it is on.
    pub enabled: bool,
    /// Passes between two speed steps (1 or more).
    pub every: u8,
    /// How much faster each step is, in percent (1 to 20).
    pub step: u8,
    /// The top speed it may reach.
    pub target: f32,
}

impl Default for SpeedTrainer {
    fn default() -> Self {
        SpeedTrainer {
            enabled: false,
            every: 2,
            step: 5,
            target: 1.0,
        }
    }
}

impl SpeedTrainer {
    /// Makes the values safe and usable.
    pub fn sanitize(&mut self) {
        self.every = self.every.clamp(1, 32);
        self.step = self.step.clamp(1, 20);
        self.target = if self.target.is_finite() {
            self.target.clamp(SPEED_RANGE.0, SPEED_RANGE.1)
        } else {
            1.0
        };
    }
}

/// The app's playback state.
#[derive(Debug)]
pub struct Playback {
    /// Only device-free players, also after another output is chosen.
    #[cfg(test)]
    test_player: bool,
    /// MIDI output ports, as last listed.
    ports: Vec<String>,
    /// The chosen output.
    output: Output,
    /// The SoundFont found or chosen, offered in the menu even while MIDI is chosen.
    soundfont: Option<PathBuf>,
    /// Connected on the first play, dropped when the output changes.
    player: Option<Active>,
    /// Whether the score's tracks were left out of the built sequence because the Master
    /// row is muted.
    score_silent: bool,
    /// Whether the sequence built last leaves the song's tempo changes out.
    tempo_off: bool,
    /// The open song's sequence, built on the first play.
    sequence: Option<Arc<Sequence>>,
    /// The output error last reported to the user, so it is reported once.
    reported: Option<String>,
    /// Where the cursor was when playback paused: playing on from the same place resumes,
    /// from anywhere else starts there.
    paused_at: Option<BeatPosition>,
    /// Whether it played and where, while the tracks change ([`Playback::hold`]).
    held: Option<(PlayState, u64)>,
    /// The exact tick the next fresh start plays from instead of its beat's (a place
    /// clicked on a recording's waveform, between beats).
    exact_start: Option<u64>,
    /// Stop was pressed since playback last started. The player acknowledges a stop on its
    /// own thread, so for a moment it says Stopped with the old position: past a loop's
    /// end, that must not read as the song ending there (which plays the loop again).
    stopped: bool,
    /// Whether the metronome clicks on every beat while playing.
    metronome: bool,
    /// Whether guitar and bass tracks are played by the modelled strings.
    modelled_guitars: bool,
    /// What plays the tracks the user chose for (by track index), over the default.
    track_engines: Vec<(usize, gscore_play::TrackEngine)>,
    /// Each sound's engine choice: (track, sound index, engine).
    lane_engines: Vec<(usize, usize, gscore_play::TrackEngine)>,
    /// Tracks pinned to one of their sounds (track, sound index): they play only that
    /// sound, ignoring the song's switches (the Sound section's speaker).
    pinned_sounds: Vec<(usize, usize)>,
    /// The one voice heard of a track ("Hear only this voice"); exports play them all.
    one_voice: Option<gscore_play::OneVoice>,
    /// The tempo (quarters per minute) heard for the whole song instead of its written
    /// changes; `None`: the written tempo. Not saved.
    fixed_tempo: Option<u32>,
    /// The linked media's sync points, its map once built and why it could not be (M27;
    /// see `playback/media.rs`).
    media: media::MediaLink,
    /// Each track's MIDI-out port and channel, by the song's track index.
    midi_routes: Vec<(usize, MidiOutRoute)>,
    /// The player's MIDI device, if one is chosen, what each sound sends it, and whether the
    /// song sends it anything at all.
    device: Option<String>,
    device_messages: Vec<(usize, usize, Vec<gscore_model::MidiMessage>)>,
    device_used: bool,
    /// What the main output plays: the song's sequence without its MIDI-out tracks.
    primary_sequence: Option<Arc<Sequence>>,
    /// What each MIDI-out port plays, by the requested port.
    midi_sequences: MidiSequences,
    /// The MIDI-out players that are connected, by the port they were asked for.
    #[cfg(not(target_arch = "wasm32"))]
    midi_outs: Vec<MidiOutConnection>,
    /// What every MIDI player sent.
    #[cfg(not(target_arch = "wasm32"))]
    midi_sent: Arc<MidiSent>,
    /// A MIDI-out problem not reported to the user yet.
    midi_error: Option<String>,
    /// The sample rate asked of the device; `None`: its own.
    sample_rate: Option<u32>,
    /// The audio output's id (`gscore_audio::OutputDevice`); `None`: the default.
    output_device: Option<String>,
    /// The hardware effects of Send blocks (M32).
    #[cfg(not(target_arch = "wasm32"))]
    loops: loops::Loops,
    /// How each kind of modelled string sounds on a track without a tone of its own.
    string_sounds: crate::settings::StringSounds,
    /// The effect chain after each kind of string on a track without a tone of its own.
    string_chains: crate::chain_settings::StringChains,
    /// The user's saved tones (the Sound chain window's list).
    string_presets: Vec<crate::settings::ChainPreset>,
    /// The tones set for the parts of a drum kit (kick, snare, ...), local to this machine.
    drum_parts: Vec<crate::settings::DrumPartTone>,
    /// The drum parts a song gives a drum track of its own, by (track, sound index): each
    /// part's chain and mixing level, over this machine's kit.
    track_drum_parts: std::collections::BTreeMap<(usize, usize), Vec<TrackDrumPart>>,
    /// The tones that came with the open song, by its track index (they win over the
    /// preset's: a shared song keeps its sound).
    tones: std::collections::BTreeMap<usize, crate::chain_settings::Tone>,
    /// The tones of further sounds, by (track, sound index).
    lane_tones: std::collections::BTreeMap<(usize, usize), crate::chain_settings::Tone>,
    /// The built-in tone the tone library maps a track's Guitar Pro sound to, by the
    /// song's track index and by the tone's name: that track's default, ahead of its
    /// program's.
    rse_tones: std::collections::BTreeMap<usize, String>,
    /// Each track's send into the compressor bus (0-127), by the song's track index.
    comp_sends: Vec<(usize, u8)>,
    /// The input trim before each sound's chain, in dB (only those that have one).
    trims: Vec<(SoundOf, f32)>,
    /// Each drum kit's room and the kit's own send into it, by (track, sound index).
    drum_rooms: std::collections::BTreeMap<(usize, usize), DrumRoomChoice>,
    /// What the synthesizer was given of each kit's room, by its engine key.
    sent_rooms: std::collections::BTreeMap<usize, DrumRoomChoice>,
    /// How the open song's drum tracks are played, by (track, sound index), and what the
    /// player has, by engine key.
    drum_kits: std::collections::BTreeMap<(usize, usize), gscore_play::DrumPlaying>,
    sent_kits: std::collections::BTreeMap<usize, gscore_play::DrumPlaying>,
    /// The modelled tracks of the sequence the synthesizer has, and what each place of it
    /// was given (see `chains`).
    tone_targets: Vec<chains::ToneTarget>,
    /// Those of the whole song for the live input, silent ones too. An excerpt being heard
    /// does not change them.
    monitor_targets: Vec<chains::ToneTarget>,
    sent_tones: std::collections::BTreeMap<usize, chains::SentTone>,
    /// What each drum track's parts were given (by song track and part), so a part's
    /// chain is prepared again only when its blocks change.
    sent_parts: std::collections::BTreeMap<(usize, usize), SentPart>,
    /// The plugin instrument of each track a plugin plays (M24, by song track), and the
    /// tracks the synthesizer was given one for.
    instruments: std::collections::BTreeMap<usize, crate::chain_settings::PluginBlock>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // no plugins in the browser
    instruments_sent: std::collections::BTreeSet<usize>,
    /// The mixer's reverb bus (a computed reverb or a room, all wet), its compressor bus
    /// (parallel compression) and its chorus bus, and what the synthesizer was last given
    /// for each.
    reverb_bus: crate::settings::ReverbBus,
    compressor_bus: crate::settings::CompressorBus,
    chorus_bus: crate::settings::ChorusBus,
    reverb_sent: chains::SentBus,
    compressor_sent: chains::SentBus,
    chorus_sent: chains::SentBus,
    /// The master's chain and what the synthesizer was last given for it.
    master_chain: crate::chain_settings::ChainSetting,
    master_sent: Option<crate::chain_settings::ChainSetting>,
    /// The effects of the recording played along, and those the synthesizer has.
    recording_chain: crate::chain_settings::ChainSetting,
    recording_chain_sent: Option<crate::chain_settings::ChainSetting>,
    /// The impulse responses read so far (by file).
    impulses: std::collections::HashMap<PathBuf, Arc<gscore_guitar::ImpulseResponse>>,
    /// Messages about the chains (an impulse response that cannot be read), shown once.
    chain_notices: Vec<String>,
    /// The metronome's volume, 0 to 1 (1 is full).
    metronome_volume: f32,
    /// The built-in synthesizer's click sound.
    click_sound: ClickSound,
    /// What the count-in counts.
    count_in_kind: CountIn,
    /// Whether a looped selection is counted in again each time it starts over.
    count_in_loops: bool,
    /// Whether clicks are played before playback starts.
    count_in: bool,
    /// Playback speed relative to the written tempo (1 is normal).
    speed: f32,
    /// The speed trainer's settings.
    trainer: SpeedTrainer,
    /// Loop passes completed since the trainer last went back to the starting speed.
    passes: u32,
    /// While the player holds a count-in joined to the song (see [`Lead`]).
    lead: Option<Lead>,
    /// Whether playback loops the selected measures.
    loop_selection: bool,
    /// The song's ticks to loop, the same as the players were told it (in their own ticks),
    /// and the loop's passes seen so far.
    looped: Option<(u64, u64)>,
    told_loop: Option<(u64, u64)>,
    loops_seen: u64,
    /// The entered note that is sounding, until its note-off is due.
    audition: Option<Audition>,
    /// While a beat excerpt plays (a palette click is heard): the position the song was
    /// at before, reported meanwhile, as the song itself is stopped.
    preview: Option<u64>,
    /// The beat excerpt last played.
    preview_sequence: Option<Arc<Sequence>>,
    /// The track a monitored MIDI input sounds through, with the note-less excerpt loaded
    /// for it (while it is still the loaded excerpt, live notes play on its strings).
    monitor: Option<(TrackIndex, Arc<Sequence>)>,
    /// A beat to play once the synthesizer has loaded its SoundFont (it was chosen while
    /// it loaded).
    pending_preview: Option<Arc<Sequence>>,
    /// A play pressed while the synthesizer loaded its SoundFont: started once it is ready,
    /// never a queue of them.
    pending_play: Option<PendingPlay>,
    /// When the "not keeping up" notice was last shown, so a repeat waits a moment.
    keep_up_shown_at: Option<Instant>,
    /// Plugins in the chains (M24, experimental).
    plugins: crate::plugins::Plugins,
    /// The open song's loudness gain (dB) before the master's chain, for playback and
    /// export (see `app::song_loudness`).
    loudness_db: f32,
}

impl Default for Playback {
    fn default() -> Self {
        Playback {
            #[cfg(test)]
            test_player: false,
            ports: Vec::new(),
            output: Output::default(),
            soundfont: None,
            player: None,
            score_silent: false,
            tempo_off: false,
            sequence: None,
            reported: None,
            paused_at: None,
            held: None,
            exact_start: None,
            stopped: false,
            metronome: false,
            modelled_guitars: true,
            track_engines: Vec::new(),
            lane_engines: Vec::new(),
            pinned_sounds: Vec::new(),
            one_voice: None,
            fixed_tempo: None,
            media: media::MediaLink::default(),
            midi_routes: Vec::new(),
            primary_sequence: None,
            device: None,
            device_messages: Vec::new(),
            device_used: false,
            midi_sequences: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            midi_outs: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            midi_sent: Arc::default(),
            midi_error: None,
            sample_rate: None,
            output_device: None,
            #[cfg(not(target_arch = "wasm32"))]
            loops: loops::Loops::default(),
            string_sounds: crate::settings::StringSounds::default(),
            string_chains: crate::chain_settings::StringChains::default(),
            string_presets: Vec::new(),
            drum_parts: Vec::new(),
            track_drum_parts: std::collections::BTreeMap::new(),
            tones: std::collections::BTreeMap::new(),
            lane_tones: std::collections::BTreeMap::new(),
            rse_tones: std::collections::BTreeMap::new(),
            comp_sends: Vec::new(),
            trims: Vec::new(),
            drum_rooms: std::collections::BTreeMap::new(),
            sent_rooms: std::collections::BTreeMap::new(),
            drum_kits: std::collections::BTreeMap::new(),
            sent_kits: std::collections::BTreeMap::new(),
            tone_targets: Vec::new(),
            monitor_targets: Vec::new(),
            sent_tones: std::collections::BTreeMap::new(),
            sent_parts: std::collections::BTreeMap::new(),
            instruments: std::collections::BTreeMap::new(),
            instruments_sent: std::collections::BTreeSet::new(),
            reverb_bus: crate::settings::ReverbBus::default(),
            compressor_bus: crate::settings::CompressorBus::default(),
            chorus_bus: crate::settings::ChorusBus::default(),
            reverb_sent: chains::SentBus::default(),
            compressor_sent: chains::SentBus::default(),
            chorus_sent: chains::SentBus::default(),
            master_chain: crate::chain_settings::default_master_chain(),
            master_sent: None,
            recording_chain: crate::chain_settings::ChainSetting::default(),
            recording_chain_sent: None,
            impulses: std::collections::HashMap::new(),
            chain_notices: Vec::new(),
            metronome_volume: 1.0,
            click_sound: ClickSound::default(),
            count_in_kind: CountIn::default(),
            count_in_loops: false,
            count_in: false,
            speed: 1.0,
            trainer: SpeedTrainer::default(),
            passes: 0,
            lead: None,
            loop_selection: false,
            looped: None,
            told_loop: None,
            loops_seen: 0,
            audition: None,
            preview: None,
            preview_sequence: None,
            monitor: None,
            pending_preview: None,
            pending_play: None,
            keep_up_shown_at: None,
            // The browser's `Plugins` is a unit struct; the desktop's is not.
            #[cfg_attr(
                target_arch = "wasm32",
                allow(clippy::default_constructed_unit_structs)
            )]
            plugins: crate::plugins::Plugins::default(),
            loudness_db: 0.0,
        }
    }
}

impl Playback {
    /// Lists the MIDI output ports again.
    pub fn refresh_ports(&mut self) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.ports = midi_output_ports().map_err(|e| e.to_string())?;
        }
        // A browser has no MIDI port list; the worklet is the only output.
        #[cfg(target_arch = "wasm32")]
        {
            self.ports.clear();
        }
        Ok(())
    }

    /// The MIDI output ports, as last listed.
    pub fn ports(&self) -> &[String] {
        &self.ports
    }

    /// The chosen output.
    pub fn output(&self) -> &Output {
        &self.output
    }

    /// The chosen MIDI port, if a port was chosen.
    pub fn port(&self) -> Option<&str> {
        match &self.output {
            Output::Midi(port) => port.as_deref(),
            Output::Synth(_) => None,
        }
    }

    /// The MIDI port the player is connected to, if it is.
    pub fn connected_port(&self) -> Option<&str> {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Midi(p)) => Some(p.port()),
            _ => None,
        }
    }

    /// The SoundFont the built-in synthesizer uses when chosen.
    pub fn soundfont(&self) -> Option<&Path> {
        self.soundfont.as_deref()
    }

    /// Downloaded and announced SoundFont bytes, while the browser loads it.
    pub fn load_progress(&self) -> Option<(u64, u64)> {
        #[cfg(target_arch = "wasm32")]
        {
            match &self.player {
                Some(Active::Web(player)) => player.load_progress(),
                _ => None,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// How far the browser's worklet is in preparing the downloaded SoundFont (0 to 1)
    /// and what it does now.
    pub fn prepare_progress(&self) -> Option<(f32, String)> {
        #[cfg(target_arch = "wasm32")]
        {
            match &self.player {
                Some(Active::Web(player)) => player.prepare_progress(),
                _ => None,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// Why the browser's audio output failed, if it did (not consumed like `new_error`).
    pub fn browser_error(&self) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            match &self.player {
                Some(Active::Web(player)) => player.error(),
                _ => None,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// The loaded browser SoundFont's name, if it is known.
    pub fn soundfont_name(&self) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            match &self.player {
                Some(Active::Web(player)) => player.soundfont_name(),
                _ => None,
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.soundfont
                .as_deref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
        }
    }

    /// Whether the metronome clicks on every beat.
    pub fn metronome(&self) -> bool {
        self.metronome
    }

    /// The metronome's volume, 0 to 1.
    pub fn metronome_volume(&self) -> f32 {
        self.metronome_volume
    }

    /// Sets the metronome's volume without rebuilding a sequence (used when the settings
    /// load, before any song is open).
    pub fn store_metronome_volume(&mut self, volume: f32) {
        self.metronome_volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }

    /// Sets the metronome's volume (0 to 1), heard at once while playing.
    pub fn set_metronome_volume(&mut self, song: &Song, volume: f32) -> Result<(), String> {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if (self.metronome_volume - volume).abs() < f32::EPSILON {
            return Ok(());
        }
        self.metronome_volume = volume;
        self.rebuild_sequence(song)
    }

    /// The metronome's click: its volume and sound.
    fn click(&self) -> Click {
        Click {
            volume: self.metronome_volume,
            sound: self.click_sound,
        }
    }

    /// The built-in synthesizer's click sound.
    pub fn click_sound(&self) -> ClickSound {
        self.click_sound
    }

    /// Chooses the click sound, heard at once while playing.
    pub fn set_click_sound(&mut self, song: &Song, sound: ClickSound) -> Result<(), String> {
        if self.click_sound == sound {
            return Ok(());
        }
        self.click_sound = sound;
        self.rebuild_sequence(song)
    }

    /// How the modelled strings sound, kind by kind, on tracks without a tone of their own.
    pub fn string_sounds(&self) -> crate::settings::StringSounds {
        self.string_sounds
    }

    /// The string models to render with, for audio export.
    pub fn string_models(&self) -> Vec<(gscore_play::StringKind, gscore_guitar::StringModel)> {
        STRING_KINDS
            .iter()
            .map(|&kind| (kind, self.string_sounds.get(kind).model()))
            .collect()
    }

    /// Makes the modelled strings of `kind` sound as `sound` on tracks without a tone of
    /// their own (the kind's default), heard at once while playing.
    pub fn set_string_sound(
        &mut self,
        kind: gscore_play::StringKind,
        sound: crate::settings::StringSound,
    ) {
        self.string_sounds.set(kind, sound);
        self.send_string_model(kind);
    }

    /// Takes the dialed-in sounds without sending them (when the settings load).
    pub fn store_string_sounds(&mut self, sounds: crate::settings::StringSounds) {
        self.string_sounds = sounds;
    }

    /// Sends the model of `kind` to the running synthesizer, if any.
    fn send_string_model(&self, kind: gscore_play::StringKind) {
        if let Some(player) = sound_player!(self) {
            let _ = player.set_string_model(kind, self.string_sounds.get(kind).model());
        }
    }

    /// The sample rate chosen for the built-in synthesizer (`None`: the device's own).
    pub fn sample_rate(&self) -> Option<u32> {
        self.sample_rate
    }

    /// Chooses the synthesizer's sample rate; a running synthesizer is restarted at the
    /// next play (it stops now).
    pub fn set_sample_rate(&mut self, rate: Option<u32>) {
        let rate = rate.filter(|rate| SAMPLE_RATES.contains(rate));
        if rate == self.sample_rate {
            return;
        }
        self.sample_rate = rate;
        self.restart_synth();
    }

    /// The audio output chosen for the built-in synthesizer and the tuner: a
    /// [`gscore_audio::OutputDevice`]'s id (`None`: the system's default).
    pub fn output_device(&self) -> Option<&str> {
        self.output_device.as_deref()
    }

    /// Chooses the audio output; a running synthesizer is restarted at the next play (it
    /// stops now). A device that is gone plays through the default output, with a notice.
    pub fn set_output_device(&mut self, device: Option<String>) {
        let device = device.filter(|id| !id.is_empty());
        if device == self.output_device {
            return;
        }
        self.output_device = device;
        self.restart_synth();
    }

    /// Stops a running built-in synthesizer so the next play starts it again with the
    /// current sample rate and output device.
    fn restart_synth(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self.player, Some(Active::Synth(_))) {
            if let Some(active) = &mut self.player {
                let _ = active.player_mut().stop();
            }
            self.stop_midi_outs();
            self.player = None;
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            self.reported = None;
            self.lead = None;
        }
    }

    /// The name of the device the synthesizer plays through, once it runs.
    pub fn device_name(&self) -> Option<String> {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Synth(player)) => player.device(),
            _ => None,
        }
    }

    /// The rate the synthesizer's device plays at, once it runs.
    pub fn device_sample_rate(&self) -> Option<u32> {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Synth(player)) => player.sample_rate(),
            _ => None,
        }
    }

    /// The mixer's real meters (every track's level after its fader, the reverb bus's and
    /// the master's), while the built-in synthesizer runs. `None` for MIDI output and in a
    /// browser: the mixer then shows levels estimated from the notes.
    pub fn meters(&self) -> Option<Arc<gscore_audio::Meters>> {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Synth(player)) => player.meters(),
            _ => None,
        }
    }

    /// How busy the synthesizer's audio thread is (1: all of each buffer's time), once it
    /// runs. `None` for MIDI output and in a browser.
    pub fn audio_load(&self) -> Option<f32> {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Synth(player)) => player.audio_load(),
            _ => None,
        }
    }

    /// Whether guitar and bass tracks are played by the modelled strings.
    pub fn modelled_guitars(&self) -> bool {
        self.modelled_guitars
    }

    /// Plays guitar and bass tracks with the modelled strings (or the SoundFont again),
    /// heard at once while playing.
    pub fn set_modelled_guitars(&mut self, song: &Song, modelled: bool) -> Result<(), String> {
        if self.modelled_guitars == modelled {
            return Ok(());
        }
        self.modelled_guitars = modelled;
        self.rebuild_sequence(song)
    }

    /// Like [`Self::set_modelled_guitars`] without rebuilding (when the settings load).
    pub fn store_modelled_guitars(&mut self, modelled: bool) {
        self.modelled_guitars = modelled;
    }

    /// Chooses the click sound without rebuilding a sequence (when the settings load).
    pub fn store_click_sound(&mut self, sound: ClickSound) {
        self.click_sound = sound;
    }

    /// What the count-in counts.
    pub fn count_in_kind(&self) -> CountIn {
        self.count_in_kind
    }

    /// Sets what the count-in counts; the next one uses it.
    pub fn set_count_in_kind(&mut self, kind: CountIn) {
        self.count_in_kind = kind;
    }

    /// Whether a looped selection is counted in again each time it starts over.
    pub fn count_in_loops(&self) -> bool {
        self.count_in_loops
    }

    /// Counts a loop in again each time it starts over (with the count-in on), or not.
    pub fn set_count_in_loops(&mut self, enabled: bool) {
        self.count_in_loops = enabled;
    }

    /// Playback speed relative to the written tempo (1 is normal).
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Slows down or speeds up playback, heard at once while it plays.
    pub fn set_speed(&mut self, speed: f32) -> Result<(), String> {
        let speed = if speed.is_finite() {
            speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1)
        } else {
            1.0
        };
        if (self.speed - speed).abs() < f32::EPSILON {
            return Ok(());
        }
        self.speed = speed;
        self.passes = 0;
        self.transport_all(|player| player.set_tempo_scale(speed))
    }

    /// One tempo heard for the whole song, in quarters per minute (`None`: the written
    /// tempo changes); not saved and not an edit.
    pub fn fixed_tempo(&self) -> Option<u32> {
        self.fixed_tempo
    }

    /// Sets the fixed tempo (or `None`, the written tempo), heard at once while playing
    /// and going on from the same position. While a recording or video plays in sync, the
    /// sync keeps setting the tempo; the fixed tempo applies again after.
    pub fn set_fixed_tempo(&mut self, song: &Song, bpm: Option<u32>) -> Result<(), String> {
        let bpm = bpm.map(|bpm| bpm.clamp(FIXED_TEMPO_RANGE.0, FIXED_TEMPO_RANGE.1));
        if self.fixed_tempo == bpm {
            return Ok(());
        }
        self.fixed_tempo = bpm;
        if self.sequence.is_none() {
            return Ok(());
        }
        self.rebuild_sequence(song)
    }

    /// The speed trainer's settings.
    pub fn trainer(&self) -> SpeedTrainer {
        self.trainer
    }

    /// Sets the speed trainer. Turning it on, or changing its steps, starts the pass count
    /// again at the current speed.
    pub fn set_trainer(&mut self, mut trainer: SpeedTrainer) {
        trainer.sanitize();
        if trainer != self.trainer {
            self.passes = 0;
        }
        self.trainer = trainer;
    }

    /// How many loop passes the trainer has counted since it started.
    pub fn trainer_passes(&self) -> u32 {
        self.passes
    }

    /// Counts one completed loop pass; every `every`th pass, raises the speed by `step`
    /// percent until the trainer's target. Returns whether the speed changed.
    pub fn trainer_pass(&mut self) -> Result<bool, String> {
        if !self.trainer.enabled {
            return Ok(false);
        }
        self.passes = self.passes.saturating_add(1);
        let every = u32::from(self.trainer.every.max(1));
        if !self.passes.is_multiple_of(every) {
            return Ok(false);
        }
        let target = self.trainer.target.max(SPEED_RANGE.0);
        if self.speed >= target - f32::EPSILON {
            return Ok(false);
        }
        let step = f32::from(self.trainer.step.max(1)) / 100.0;
        let next = (self.speed + step).min(target).min(SPEED_RANGE.1);
        self.set_speed(next)?;
        Ok(true)
    }

    /// Starts the speed trainer over at `speed` (a fresh practice run).
    fn reset_trainer(&mut self) {
        self.passes = 0;
    }

    /// Plays one bar of the metronome alone, to hear its sound and volume. Only while the
    /// song is stopped (as a beat preview); `song` gives the tempo.
    pub fn preview_click(&mut self, song: &Song) -> Result<(), String> {
        if self.state() == PlayState::Playing || self.count_in_pending() {
            return Ok(());
        }
        let bar = gscore_play::count_in(song, first_beat(), CountIn::default(), self.click())
            .map_err(|e| e.to_string())?;
        self.connect()?;
        if self.is_loading() {
            return Ok(());
        }
        self.play_excerpt(Arc::new(bar))
    }

    /// Whether clicks are played before playback starts.
    pub fn count_in(&self) -> bool {
        self.count_in
    }

    /// Sets the metronome and count-in switches before a song plays (at startup, from the
    /// settings); nothing is rebuilt.
    pub fn store_switches(&mut self, metronome: bool, count_in: bool) {
        self.metronome = metronome;
        self.count_in = count_in;
    }

    /// Whether the count-in is playing right now.
    pub fn count_in_pending(&self) -> bool {
        self.lead.as_ref().is_some_and(|lead| !lead.passed)
    }

    /// Turns the metronome on or off. While a sequence is loaded it is rebuilt and swapped
    /// in where playback is, so the change is heard without a stop.
    pub fn set_metronome(&mut self, song: &Song, enabled: bool) -> Result<(), String> {
        if self.metronome == enabled {
            return Ok(());
        }
        self.metronome = enabled;
        self.rebuild_sequence(song)
    }

    /// Turns the count-in on or off. Turning it off during the count-in starts the song at
    /// once instead of waiting for the bar of clicks to finish.
    pub fn set_count_in(&mut self, _song: &Song, enabled: bool) -> Result<(), String> {
        self.count_in = enabled;
        if !enabled
            && let Some(lead) = &mut self.lead
            && !lead.passed
        {
            // Skip the rest of the clicks: the song starts now.
            lead.passed = true;
            let bar = lead.bar;
            return self.transport_all(|player| player.seek(bar));
        }
        Ok(())
    }

    /// Starts the built-in synthesizer now, so its SoundFont is already loaded when the
    /// first note sounds: a song opening calls this. Nothing happens for MIDI output. A
    /// synthesizer that failed before (a SoundFont or device problem) is started afresh,
    /// since the problem may have been fixed meanwhile; a failure is not reported here
    /// (pressing Play reports it, and tries again).
    pub fn preload_synth(&mut self) {
        if !matches!(self.output, Output::Synth(_)) {
            return;
        }
        if matches!(&self.player, Some(active) if active.error().is_some()) {
            self.player = None;
            self.reported = None;
        }
        if self.player.is_none() {
            let _ = self.connect();
        }
    }

    /// Whether an output is connected (the synthesizer has been started and may still be
    /// loading its SoundFont, or a MIDI port is open).
    pub fn is_connected(&self) -> bool {
        self.player.is_some()
    }

    /// Connects the output if nothing is connected yet (the synthesizer then loads its
    /// SoundFont in the background).
    fn connect(&mut self) -> Result<(), String> {
        #[cfg(test)]
        if self.player.is_none() && self.test_player {
            self.use_test_player();
        }
        if self.player.is_none() {
            #[cfg(not(target_arch = "wasm32"))]
            let loops = self.new_loop_board();
            #[cfg(not(target_arch = "wasm32"))]
            let active = match &self.output {
                Output::Synth(path) => Active::Synth(
                    SynthPlayer::start_with_loops(
                        path,
                        self.sample_rate,
                        self.output_device.clone(),
                        loops,
                    )
                    .map_err(|e| e.to_string())?,
                ),
                Output::Midi(port) => Active::Midi(
                    MidiOutPlayer::connect_counted(port.as_deref(), Arc::clone(&self.midi_sent))
                        .map_err(|e| e.to_string())?,
                ),
            };
            // A browser always plays through the AudioWorklet; the chosen output only
            // names the SoundFont to use once the worklet is started.
            #[cfg(target_arch = "wasm32")]
            let active = {
                let _ = &self.output;
                Active::Web(WebPlayer::start().map_err(|e| e.to_string())?)
            };
            self.player = Some(active);
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            self.midi_error = None;
            // A track may be played by a hardware synthesizer: one player per port it
            // needs.
            self.connect_midi_outs();
            // A new synthesizer starts with the presets: give it each kind's default sound;
            // the tracks' tones follow with the first sequence it loads.
            for kind in STRING_KINDS {
                self.send_string_model(kind);
            }
            self.forget_sent_tones();
            // The buses too (a new synthesizer starts without them).
            self.reverb_sent = chains::SentBus::default();
            self.compressor_sent = chains::SentBus::default();
            self.chorus_sent = chains::SentBus::default();
            self.master_sent = None;
            self.recording_chain_sent = None;
            self.send_reverb_bus();
            self.send_compressor_bus();
            self.send_chorus_bus();
            self.send_master_chain();
            self.send_recording_chain();
            self.send_comp_sends();
            self.send_trims();
            self.send_loudness_gain();
            self.send_recording();
        }
        Ok(())
    }

    /// Sounds the note on `string` of the beat at `at`, as just entered, together with the
    /// beat's other notes (a chord is heard whole): briefly, with the track's sound, on its
    /// own channel. Nothing happens while the song plays, is paused
    /// or counts in (the music is not interrupted), for a muted track, or while the
    /// synthesizer is still loading (a note queued behind the SoundFont would sound late);
    /// the first entered note starts the output, so the next ones are heard.
    pub fn audition(
        &mut self,
        song: &Song,
        at: BeatPosition,
        string: StringNumber,
    ) -> Result<(), String> {
        if self.state() != PlayState::Stopped || self.count_in_pending() {
            return Ok(());
        }
        let Some(track) = song.track(at.track) else {
            return Ok(());
        };
        if track.is_muted() {
            return Ok(());
        }
        let note = track
            .measure(at.measure)
            .and_then(|measure| measure.voice(at.voice))
            .and_then(|voice| voice.beat(at.beat))
            .and_then(|beat| beat.notes().find(|note| note.string().ok() == Some(string)));
        let Some(note) =
            note.filter(|note| matches!(note.kind(), NoteKind::Normal | NoteKind::Dead))
        else {
            return Ok(());
        };
        let (Ok(pitch), Some(sound)) = (track.sounding_pitch(&note), song.played_sound(at.track))
        else {
            return Ok(());
        };
        // The beat's other notes sound with it (a chord is heard as a chord); a tied note
        // only holds on, so it is not struck again.
        let chord: Vec<(u8, u8)> = track
            .measure(at.measure)
            .and_then(|measure| measure.voice(at.voice))
            .and_then(|voice| voice.beat(at.beat))
            .map(|beat| {
                beat.notes()
                    .filter(|other| matches!(other.kind(), NoteKind::Normal | NoteKind::Dead))
                    .filter_map(|other| {
                        let key = track.sounding_pitch(&other).ok()?.get();
                        Some((key, other.velocity()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let keys: Vec<u8> = chord.iter().map(|&(key, _)| key).collect();
        // Auditioning is a convenience: an output that cannot be started (no MIDI port,
        // no usable device) leaves the note silent instead of raising the same error on
        // every typed note. Pressing Play reports it.
        if self.connect().is_err() {
            return Ok(());
        }
        if self.is_loading() || self.error().is_some() {
            return Ok(());
        }
        self.end_audition();
        let route = self
            .track_is_midi_out(at.track.get())
            .then(|| self.midi_route(at.track.get()));
        // On the modelled strings the note is played as the song plays it: on its string,
        // struck as its tone strikes, through the chain the track has now. (A bare note on
        // the audition channel was the SoundFont's, through whichever strip owned that
        // channel: an edited chain was never heard.)
        if route.is_none()
            && matches!(self.output, Output::Synth(_))
            && let Some(excerpt) = Sequence::beat_excerpt(song, at).map_err(|e| e.to_string())?
            && self
                .engines(excerpt.clone())
                .performance
                .tracks
                .first()
                .is_some_and(|entry| {
                    // A drum track with several sounds: on the kit in force there.
                    matches!(entry.engine, gscore_play::TrackEngine::Modelled(_))
                        || (entry.sound.percussion && entry.lanes.len() > 1)
                })
        {
            self.hear(excerpt)?;
            // Shown as sounding for as long as an entered note is (its note-off on the
            // audition channel finds nothing there; the excerpt ends on its own).
            self.audition = Some(Audition {
                channel: Channel::new(AUDITION_CHANNEL).unwrap_or(Channel::PERCUSSION),
                key: pitch.get(),
                keys: Vec::new(),
                until: Instant::now() + AUDITION_LENGTH,
                port: None,
            });
            return Ok(());
        }
        let port = route.as_ref().map(|route| route.port.clone());
        let channel = match &route {
            Some(route) => route
                .channel
                .and_then(Channel::new)
                .unwrap_or_else(|| Channel::new(AUDITION_CHANNEL).unwrap_or(Channel::PERCUSSION)),
            None if sound.percussion => Channel::PERCUSSION,
            None => Channel::new(AUDITION_CHANNEL).unwrap_or(Channel::PERCUSSION),
        };
        let events = sound_events(channel, sound)
            .into_iter()
            .chain(chord.iter().map(|&(key, velocity)| MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            }));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(port) = &port {
            let Some(player) = self.midi_player_mut(port) else {
                return Ok(());
            };
            for event in events {
                player.send_event(event).map_err(|e| e.to_string())?;
            }
            self.audition = Some(Audition {
                channel,
                key: pitch.get(),
                keys,
                until: Instant::now() + AUDITION_LENGTH,
                port: Some(port.clone()),
            });
            return Ok(());
        }
        let player = self.player_mut()?;
        for event in events {
            player.send_event(event).map_err(|e| e.to_string())?;
        }
        self.audition = Some(Audition {
            channel,
            key: pitch.get(),
            keys,
            until: Instant::now() + AUDITION_LENGTH,
            port,
        });
        Ok(())
    }

    /// The key of the entered note that is sounding, if one is.
    pub fn auditioning(&self) -> Option<u8> {
        self.audition.as_ref().map(|audition| audition.key)
    }

    /// Ends an auditioned note whose time is up. Returns how long the sounding one still
    /// has, so the UI can wake up for it.
    pub fn poll_audition(&mut self) -> Option<Duration> {
        let until = self.audition.as_ref()?.until;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.end_audition();
            return None;
        }
        Some(left)
    }

    /// Stops the auditioned note now, if one sounds.
    fn end_audition(&mut self) {
        let Some(audition) = self.audition.take() else {
            return;
        };
        let events = audition.keys.iter().map(|&key| MidiEvent::NoteOff {
            channel: audition.channel,
            key,
        });
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(port) = &audition.port {
            if let Some(player) = self.midi_player_mut(port) {
                for event in events {
                    // A failed note-off only means the output is gone; nothing is left
                    // sounding.
                    let _ = player.send_event(event);
                }
            }
            return;
        }
        if let Some(active) = &mut self.player {
            for event in events {
                // A failed note-off only means the output is gone; nothing is left sounding.
                let _ = active.player_mut().send_event(event);
            }
        }
    }

    /// Whether playback loops the selected measures.
    pub fn loop_selection(&self) -> bool {
        self.loop_selection
    }

    /// Turns looping of the selected measures on or off.
    pub fn set_loop_selection(&mut self, enabled: bool) {
        self.loop_selection = enabled;
    }

    /// Keeps playback inside `range` (first and last tick) when the loop is on. The players
    /// start it over themselves, in time; this gives them the range, jumps to its start
    /// from outside it, and catches what they could not do (a range chosen behind the
    /// position, the first count-in of a loop). Does nothing more while paused or stopped
    /// (except to restart at the song's end, where playback stops).
    ///
    /// `first` is the loop's first beat: with the count-in on and
    /// [`Playback::count_in_loops`], each new pass is counted in there.
    pub fn poll_loop(
        &mut self,
        song: &Song,
        range: Option<(u64, u64)>,
        first: BeatPosition,
    ) -> Result<(), String> {
        let range = range.filter(|&(start, end)| self.loop_selection && start < end);
        self.set_looped(range)?;
        let Some((start, end)) = range else {
            return Ok(());
        };
        self.take_passes()?;
        if self.count_in_pending() {
            return Ok(());
        }
        let position = self.position();
        match self.state() {
            PlayState::Playing if position >= end && self.counts_in() && self.count_in_loops => {
                let _ = self.trainer_pass()?;
                self.start_count_in(song, Some(first))
            }
            PlayState::Playing if position < start || position >= end => {
                if position >= end {
                    let _ = self.trainer_pass()?;
                }
                self.seek_song(start)
            }
            PlayState::Stopped if position >= end && !self.stopped => {
                // The song ended at the loop's end: play the loop again.
                let _ = self.trainer_pass()?;
                self.seek_song(start)?;
                self.play_rate_limited()
            }
            _ => Ok(()),
        }
    }

    /// Moves the player to `tick` while playing or paused, keeping its state.
    pub fn seek_tick(&mut self, tick: u64) -> Result<(), String> {
        if self.count_in_pending() || self.state() == PlayState::Stopped {
            return Ok(());
        }
        self.seek_song(tick)
    }

    /// Moves the player to the song's `tick`. Behind a count-in, that tick is a bar later
    /// in the player; a tick before the count-in's song start leaves the joined sequence for
    /// the song's own (in the same state).
    fn seek_song(&mut self, tick: u64) -> Result<(), String> {
        let Some(lead) = &self.lead else {
            return self.transport_all(|player| player.seek(tick));
        };
        if tick >= lead.start {
            let at = tick.saturating_sub(lead.start).saturating_add(lead.bar);
            return self.transport_all(|player| player.seek(at));
        }
        let playing = self.state() == PlayState::Playing;
        self.drop_lead()?;
        self.transport_all(|player| player.seek(tick))?;
        if playing {
            self.play_rate_limited()?;
        }
        Ok(())
    }

    /// Ends a count-in joined to the song: the players get the song's own sequences again
    /// (stopped at their start).
    fn drop_lead(&mut self) -> Result<(), String> {
        if self.lead.take().is_none() {
            return Ok(());
        }
        if self.sequence.is_none() {
            return Ok(());
        }
        if self.player.is_some() {
            self.transport_all(|player| player.stop())?;
            self.load_song()?;
        }
        Ok(())
    }

    /// Chooses the output; the player reconnects on the next play.
    pub fn choose_output(&mut self, output: Output) {
        if output != self.output {
            log::info!(target: "gscore_app::playback", "output: {output:?}");
            if let Some(active) = &mut self.player {
                let _ = active.player_mut().stop();
            }
            self.stop_midi_outs();
            self.player = None;
            #[cfg(not(target_arch = "wasm32"))]
            self.midi_outs.clear();
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            self.midi_error = None;
            self.reported = None;
            self.lead = None;
            self.output = output;
        }
    }

    /// Chooses a MIDI port (`None`: the first that makes sound).
    pub fn choose_port(&mut self, port: Option<String>) {
        self.choose_output(Output::Midi(port));
    }

    /// Plays with the built-in synthesizer and `soundfont` from now on.
    pub fn use_soundfont(&mut self, soundfont: PathBuf) {
        log::info!(
            target: "gscore_app::playback",
            "SoundFont: {}",
            soundfont.display()
        );
        self.soundfont = Some(soundfont.clone());
        self.choose_output(Output::Synth(soundfont));
    }

    /// Whether the built-in synthesizer is still loading its SoundFont.
    pub fn is_loading(&self) -> bool {
        match &self.player {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Active::Synth(p)) => p.is_loading(),
            #[cfg(target_arch = "wasm32")]
            Some(Active::Web(p)) => p.is_loading(),
            #[cfg(test)]
            Some(Active::Test(p)) => p.loading.load(std::sync::atomic::Ordering::Acquire),
            _ => false,
        }
    }

    /// Stops waiting for a SoundFont that is loading: the player is dropped and the next
    /// play starts it again.
    pub fn cancel_loading(&mut self) {
        if self.is_loading() {
            self.stop_midi_outs();
            self.player = None;
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            self.reported = None;
            self.lead = None;
            self.pending_play = None;
        }
    }

    /// A short description of the chosen output, for the toolbar.
    pub fn output_label(&self) -> String {
        match &self.output {
            // In a browser, the name the site's manifest gives once it is known.
            Output::Synth(path) => format!(
                "Synthesizer ({})",
                if cfg!(target_arch = "wasm32") {
                    self.soundfont_name().unwrap_or_else(|| file_name(path))
                } else {
                    file_name(path)
                }
            ),
            Output::Midi(port) => match self.connected_port().or(port.as_deref()) {
                Some(port) => format!("MIDI: {port}"),
                None => "MIDI (automatic)".to_owned(),
            },
        }
    }

    /// The song's tracks are about to have other numbers, or others came or went: holds
    /// playback where it is until the sounds kept by track number are handed over too
    /// ([`Self::play_on`]). Bars and times are the same, so it goes on at its place.
    pub(crate) fn hold(&mut self) -> Result<(), String> {
        let ended = self.end_preview();
        if let Some(active) = self.player.as_ref().filter(|_| !ended)
            && self.sequence.is_some()
            && self.held.is_none()
        {
            let (state, tick) = (active.player().state(), active.player().position());
            if state != PlayState::Stopped {
                self.held = Some((state, tick));
                self.transport_all(|player| player.stop())?;
            }
        }
        // Built for the old numbers: rebuilt now, or on the next play.
        self.sequence = None;
        self.primary_sequence = None;
        self.midi_sequences.clear();
        Ok(())
    }

    /// Goes on with `song` where [`Self::hold`] found playback: playing or paused.
    pub(crate) fn play_on(&mut self, song: &Song) -> Result<(), String> {
        let Some((state, tick)) = self.held.take() else {
            return Ok(());
        };
        let sequence = self.build_sequence(song)?;
        self.load_song()?;
        self.sequence = Some(sequence);
        self.transport_all(|player| player.seek(tick))?;
        if state == PlayState::Playing {
            self.play_rate_limited()?;
        }
        Ok(())
    }

    /// A different song is open: stop and forget the old sequence.
    pub fn song_changed(&mut self) {
        if let Some(active) = &mut self.player {
            let _ = active.player_mut().stop();
        }
        self.stop_midi_outs();
        self.sequence = None;
        self.primary_sequence = None;
        self.midi_sequences.clear();
        self.paused_at = None;
        self.lead = None;
        self.held = None;
        self.pending_play = None;
        self.fixed_tempo = None;
        self.reset_trainer();
    }

    /// Whether the open song's Master row mutes the score: its sequence then leaves the
    /// tracks out, so the mute reaches every output (MIDI too), not just the synthesizer.
    fn score_silent(song: &Song) -> bool {
        crate::app::MediaState::of_song(song).is_some_and(|state| state.song_muted)
    }

    /// The Master row's mute or the tempo lane's switch changed: while a sequence is loaded,
    /// rebuild it so they take effect at the same position.
    pub fn score_mute_changed(&mut self, song: &Song) -> Result<(), String> {
        let silent = Self::score_silent(song);
        let tempo_off = tempo_is_off(song);
        if (silent, tempo_off) == (self.score_silent, self.tempo_off) {
            return Ok(());
        }
        self.score_silent = silent;
        self.tempo_off = tempo_off;
        if self.sequence.is_none() {
            return Ok(());
        }
        self.heard_tracks_changed(song)
    }

    /// Tracks were muted, soloed or are heard again: only they stop or come in, the others'
    /// notes ring on.
    pub fn heard_tracks_changed(&mut self, song: &Song) -> Result<(), String> {
        if self.end_preview() {
            return Ok(());
        }
        self.rebuild_sequence(song)
    }

    /// What the song's tracks play changed (notes, tuning, drum kit): rebuild the sequence.
    /// While it is playing or paused, it goes on at the same position; what sounded ends.
    pub fn mix_changed(&mut self, song: &Song) -> Result<(), String> {
        if self.end_preview() {
            return Ok(());
        }
        let sequence = self.build_sequence(song)?;
        let Some(active) = &self.player else {
            // Nothing is connected: the next play builds the sequence again.
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            return Ok(());
        };
        let state = active.player().state();
        let position = active.player().position();
        self.transport_all(|player| player.stop())?;
        if let Err(error) = self.load_song() {
            self.sequence = None;
            return Err(error);
        }
        self.sequence = Some(sequence);
        if state != PlayState::Stopped {
            self.transport_all(|player| player.seek(position))?;
        }
        if state == PlayState::Playing {
            self.play_rate_limited()?;
        }
        Ok(())
    }

    /// The next fresh start plays from `tick` exactly, not from the start of its beat.
    pub fn set_exact_start(&mut self, tick: Option<u64>) {
        self.exact_start = tick;
    }

    /// Plays `song` from where it was paused or stopped, or pauses it if it is playing.
    ///
    /// Playing starts at `from` (the cursor's beat, at its measure's first pass), unless
    /// playback is paused and the cursor has not moved since: then it resumes. Without
    /// `from` it resumes, or starts at the beginning.
    pub fn play_pause(&mut self, song: &Song, from: Option<BeatPosition>) -> Result<(), String> {
        // Ending an excerpt stops the player, but it may still report Playing for a moment
        // (the stop is on its way to the audio thread): then this is a fresh start.
        let ended_preview = self.end_preview();
        if !ended_preview && self.state() == PlayState::Playing {
            self.paused_at = from;
            return self.transport_all(|player| player.pause());
        }
        // A synthesizer that failed (SoundFont, device) is started afresh: the problem
        // may have been fixed meanwhile, and it is reported again if not.
        if self
            .player
            .as_ref()
            .is_some_and(|active| active.error().is_some())
        {
            self.player = None;
            self.reported = None;
        }
        self.end_audition();
        self.connect()?;
        self.connect_midi_outs();
        self.sync_midi_delay();
        // Starting a sequence before the SoundFont is ready would report "the synthesizer
        // is not keeping up": wait for it instead, and start once (a later press replaces
        // this one). The loading indicator in the status bar says why nothing happens yet.
        if self.is_loading() {
            self.pending_play = Some(PendingPlay {
                from,
                exact: self.exact_start.take(),
            });
            return Ok(());
        }
        self.pending_play = None;
        self.stopped = false;
        // An interrupted count-in starts again from its first click, at the place asked for
        // now (the cursor may have moved): half a bar of clicks is no count-in.
        if self.count_in_pending() && self.state() == PlayState::Paused {
            self.drop_lead()?;
        }
        let resume =
            self.sequence.is_some() && self.state() == PlayState::Paused && self.paused_at == from;
        self.paused_at = None;
        if !resume {
            // A fresh start: whatever count-in came before is over.
            self.drop_lead()?;
            self.reset_trainer();
        }
        // A fresh start with the count-in on: one bar of clicks, then the song, played as
        // one sequence so the song follows the last click exactly.
        if !resume && self.counts_in() {
            return self.start_count_in(song, from);
        }
        let sequence = match &self.sequence {
            Some(sequence) => Arc::clone(sequence),
            None => {
                let sequence = self.build_sequence(song)?;
                self.load_song()?;
                self.sequence = Some(Arc::clone(&sequence));
                sequence
            }
        };
        let exact = self.exact_start.take();
        if !resume
            && let Some(tick) = exact.or_else(|| from.and_then(|at| sequence.tick_of(song, at)))
        {
            self.transport_all(|player| player.seek(tick))?;
        }
        self.play_rate_limited()
    }

    /// Reads `song`'s tracks and tones (what plays each one), without loading or playing
    /// anything, when nothing is loaded: the input monitor takes a track's chain from them
    /// before the first play. While a sequence is loaded or previewed it already has them.
    pub fn follow_song(&mut self, song: &Song) -> Result<(), String> {
        if self.sequence.is_some() || self.preview.is_some() || self.lead.is_some() {
            return Ok(());
        }
        self.build_sequence(song)?;
        // As after a mix change with nothing connected: the next play builds it again.
        self.primary_sequence = None;
        self.midi_sequences.clear();
        Ok(())
    }

    /// Gives the synthesizer the song's chains now, without playing, so the plugins in
    /// them start: a plugin's editor asked for before the first play needs it running.
    /// The sequence is loaded stopped at its start, as after Stop. Nothing happens with
    /// plugins off, for MIDI output, or while something is loaded, playing or previewed.
    pub fn start_plugins(&mut self, song: &Song) -> Result<(), String> {
        if !self.plugins_enabled() || !matches!(self.output, Output::Synth(_)) {
            return Ok(());
        }
        self.connect()?;
        if self.sequence.is_some()
            || self.preview.is_some()
            || self.lead.is_some()
            || self.state() != PlayState::Stopped
        {
            return Ok(());
        }
        let sequence = self.build_sequence(song)?;
        self.load_song()?;
        self.sequence = Some(sequence);
        Ok(())
    }

    /// Plays the count-in, then the song from `from` (its start without), as one
    /// sequence so the song follows the last click exactly.
    fn start_count_in(&mut self, song: &Song, from: Option<BeatPosition>) -> Result<(), String> {
        self.stopped = false;
        let at = from.unwrap_or_else(first_beat);
        let count = self.count_in_kind;
        let signature = count.signature(song, at).map_err(|e| e.to_string())?;
        let clicks = gscore_play::count_in(song, at, count, self.click())
            .map(Arc::new)
            .map_err(|e| e.to_string())?;
        let sequence = match &self.sequence {
            Some(sequence) => Arc::clone(sequence),
            None => self.build_sequence(song)?,
        };
        let start = from.and_then(|at| sequence.tick_of(song, at)).unwrap_or(0);
        self.lead = Some(Lead {
            bar: clicks.end,
            clicks,
            start,
            signature,
            armed: false,
            passed: false,
        });
        self.sequence = Some(sequence);
        self.transport_all(|player| player.stop())?;
        self.load_song()?;
        self.play_rate_limited()
    }

    /// Notes when the count-in has given way to the song (the readout then follows the
    /// player). Call it every frame while [`Playback::count_in_pending`] is set; the song
    /// itself already follows the clicks in the player.
    pub fn poll_count_in(&mut self, _song: &Song) -> Result<(), String> {
        let position = self.output_position();
        let playing = self.state() == PlayState::Playing;
        let loading = self.is_loading();
        let Some(lead) = &mut self.lead else {
            return Ok(());
        };
        if lead.passed || loading {
            return Ok(());
        }
        if !lead.armed {
            lead.armed = playing && position < lead.bar;
        } else if position >= lead.bar {
            lead.passed = true;
        }
        Ok(())
    }

    /// Starts a play that was pressed while the SoundFont loaded, once it is ready. Call it
    /// every frame; returns whether one is still waiting. A font that failed is not
    /// started: the error is reported as usual, and the next press tries again.
    pub fn poll_pending_play(&mut self, song: &Song) -> Result<bool, String> {
        if self.pending_play.is_none() {
            return Ok(false);
        }
        if self.is_loading() {
            return Ok(true);
        }
        let Some(pending) = self.pending_play.take() else {
            return Ok(false);
        };
        if self.error().is_some() {
            return Ok(false);
        }
        self.set_exact_start(pending.exact);
        let started = self.play_pause(song, pending.from);
        self.set_exact_start(None);
        started?;
        Ok(false)
    }

    /// Starts the players, holding back a repeated "not keeping up" notice (the first one
    /// still fails so it is shown; see [`Playback::repeating_keep_up`]).
    fn play_rate_limited(&mut self) -> Result<(), String> {
        match self.transport_all(|player| player.play()) {
            Err(message) if self.repeating_keep_up(&message) => Ok(()),
            other => other,
        }
    }

    /// Builds the song's sequence with the current metronome setting and volume (and
    /// makes sure the synthesizer's chains are made for as many tracks as it has). The
    /// MIDI-out tracks are split off: the main output gets the others, each MIDI port its
    /// own tracks.
    fn build_sequence(&mut self, song: &Song) -> Result<Arc<Sequence>, String> {
        self.score_silent = Self::score_silent(song);
        self.tempo_off = tempo_is_off(song);
        let sequence = self.sequence_of(song)?;
        let (primary, midi) = self.route_sequences(&sequence);
        let (primary, midi) = self.with_device(song, &sequence, primary, midi);
        self.sync_chains(&primary);
        self.monitor_targets = chains::monitor_targets(&sequence);
        self.primary_sequence = Some(primary);
        self.midi_sequences = midi;
        Ok(sequence)
    }

    /// What `song` plays, on every output together.
    fn sequence_of(&mut self, song: &Song) -> Result<Arc<Sequence>, String> {
        // A pinned track plays only its pinned sound.
        let pinned;
        let song = if self.pinned_sounds.is_empty() {
            song
        } else {
            let pins: Vec<(TrackIndex, usize)> = self
                .pinned_sounds
                .iter()
                .map(|&(track, sound)| (TrackIndex::new(track), sound))
                .collect();
            pinned = song.with_sounds_pinned(&pins);
            &pinned
        };
        let silent = Self::score_silent(song);
        // Sync points set the tempo themselves, spaced by the written one between them.
        let level;
        let song = if tempo_is_off(song) && !self.follows_media() {
            level = with_heard_tempo(song);
            &level
        } else {
            song
        };
        let fixed = self.fixed_tempo.filter(|_| !self.follows_media());
        let click = self.metronome.then(|| self.click());
        let sequence = Sequence::with_one_voice(song, None, click, self.one_voice)
            .map(|sequence| self.engines(sequence))
            .map(|sequence| {
                if silent {
                    sequence.with_tracks(|_| false)
                } else {
                    sequence
                }
            })
            .map(|sequence| self.synchronized(song, sequence))
            .map(|sequence| match fixed {
                Some(bpm) => sequence.with_fixed_tempo(bpm),
                None => sequence,
            })
            .map(Arc::new)
            .map_err(|e| e.to_string())?;
        #[cfg(not(target_arch = "wasm32"))]
        if gscore_plugin::log::enabled() {
            for (position, track) in sequence.performance.tracks.iter().enumerate() {
                gscore_plugin::log::line(&format!(
                    "app: sequence track {position}: song track {}, engine {:?}, drums {}",
                    track.track.get(),
                    track.engine,
                    track.sound.percussion
                ));
            }
        }
        Ok(sequence)
    }

    /// `sequence` with the engines chosen: the settings' default for guitar and bass
    /// tracks, then each track's own choice (modelled strings only for string tracks).
    pub(crate) fn engines(&self, sequence: Sequence) -> Sequence {
        with_lane_engines(
            sequence,
            self.modelled_guitars,
            &self.track_engines,
            &self.lane_engines,
        )
    }

    /// What plays each sound: (track, sound index, engine).
    pub(crate) fn lane_engines(&self) -> Vec<(usize, usize, gscore_play::TrackEngine)> {
        self.lane_engines.clone()
    }

    /// The engine keys of the tracks' further sounds in the loaded sequence.
    pub(crate) fn further_lanes(&self) -> Vec<(usize, SoundOf)> {
        let Some(sequence) = &self.primary_sequence else {
            return Vec::new();
        };
        let tracks = sequence.performance.tracks.iter();
        let lanes = tracks.flat_map(|track| {
            let own = track.track.get();
            let lanes = track.lanes.iter().filter(|lane| lane.sound_index > 0);
            lanes.map(move |lane| (lane.id, (own, lane.sound_index)))
        });
        lanes.collect()
    }

    /// Each track's MIDI-out route (by the song's track index).
    pub fn midi_routes(&self) -> &[(usize, MidiOutRoute)] {
        &self.midi_routes
    }

    /// The MIDI-out route of `track` (automatic when none was chosen).
    pub fn midi_route(&self, track: usize) -> MidiOutRoute {
        self.midi_routes
            .iter()
            .find(|(index, _)| *index == track)
            .map(|(_, route)| route.clone())
            .unwrap_or_default()
    }

    /// Whether `track` of the open song is played by a hardware synthesizer.
    pub fn track_is_midi_out(&self, track: usize) -> bool {
        !cfg!(target_arch = "wasm32")
            && self.track_engines.iter().any(|&(index, engine)| {
                index == track && engine == gscore_play::TrackEngine::MidiOut
            })
    }

    /// The tracks' own engine choices (by track index); a change is heard at once.
    pub fn set_track_engines(
        &mut self,
        song: &Song,
        engines: Vec<(usize, gscore_play::TrackEngine)>,
    ) -> Result<(), String> {
        if self.track_engines == engines {
            return Ok(());
        }
        self.track_engines = engines;
        if self.player.is_some() {
            self.connect_midi_outs();
        }
        self.rebuild_sequence(song)
    }

    /// Hands each sound's engine to playback: `(track, sound index, engine)`. A change
    /// rebuilds the sequence, which routes every lane's notes to its own engine.
    pub(crate) fn set_lane_engines(
        &mut self,
        song: &Song,
        engines: Vec<(usize, usize, gscore_play::TrackEngine)>,
    ) -> Result<(), String> {
        if self.lane_engines == engines {
            return Ok(());
        }
        self.lane_engines = engines;
        self.track_engines = self
            .lane_engines
            .iter()
            .filter(|&&(_, sound, _)| sound == 0)
            .map(|&(track, _, engine)| (track, engine))
            .collect();
        if self.player.is_some() {
            self.connect_midi_outs();
        }
        self.rebuild_sequence(song)
    }

    /// Lets a track be heard with one of its voices, or every track with all of them. While
    /// it plays, it goes on at the same position.
    pub(crate) fn set_one_voice(
        &mut self,
        song: &Song,
        only: Option<gscore_play::OneVoice>,
    ) -> Result<(), String> {
        if self.one_voice == only {
            return Ok(());
        }
        self.one_voice = only;
        if self.sequence.is_none() {
            return Ok(());
        }
        self.mix_changed(song)
    }

    /// Pins tracks to one of their sounds, `(track, sound index)`: each plays only that
    /// sound, ignoring the song's switches. A change is heard at once.
    pub(crate) fn set_pinned_sounds(
        &mut self,
        song: &Song,
        pins: Vec<(usize, usize)>,
    ) -> Result<(), String> {
        if self.pinned_sounds == pins {
            return Ok(());
        }
        self.pinned_sounds = pins;
        self.rebuild_sequence(song)
    }

    /// The engine key of sound `sound` of `track` in the loaded sequence.
    pub fn lane_id(&self, track: usize, sound: usize) -> Option<usize> {
        self.primary_sequence
            .as_ref()?
            .performance
            .tracks
            .iter()
            .find(|entry| entry.track.get() == track)?
            .lanes
            .iter()
            .find(|lane| lane.sound_index == sound)
            .map(|lane| lane.id)
    }

    /// Each track's MIDI-out port and channel (by the song's track index); a change is
    /// heard at once.
    pub fn set_midi_routes(
        &mut self,
        song: &Song,
        routes: Vec<(usize, MidiOutRoute)>,
    ) -> Result<(), String> {
        let routes: Vec<(usize, MidiOutRoute)> = routes
            .into_iter()
            .map(|(track, route)| (track, route.sanitized()))
            .collect();
        if self.midi_routes == routes {
            return Ok(());
        }
        self.midi_routes = routes;
        if self.player.is_some() {
            self.connect_midi_outs();
        }
        self.rebuild_sequence(song)
    }

    /// What the main output plays (the song without its MIDI-out tracks).
    #[cfg(test)]
    pub(crate) fn primary_sequence(&self) -> Option<&Arc<Sequence>> {
        self.primary_sequence.as_ref()
    }

    /// What each MIDI-out port plays, by the requested port.
    #[cfg(test)]
    pub(crate) fn midi_sequences(&self) -> &[(Option<String>, Arc<Sequence>)] {
        &self.midi_sequences
    }

    /// The song's full sequence, split into what the main output plays and what each MIDI
    /// port plays.
    fn route_sequences(&self, full: &Arc<Sequence>) -> (Arc<Sequence>, MidiSequences) {
        let midi_tracks: Vec<usize> = full
            .performance
            .tracks
            .iter()
            .filter(|track| track.engine == gscore_play::TrackEngine::MidiOut)
            .map(|track| track.track.get())
            .collect();
        // A port whose tracks are all muted gets a sequence too: it must stop playing them.
        let mut groups: Vec<(Option<String>, Vec<TrackIndex>)> = self
            .required_midi_ports()
            .into_iter()
            .map(|port| (port, Vec::new()))
            .collect();
        if midi_tracks.is_empty() && groups.is_empty() {
            return (Arc::clone(full), Vec::new());
        }
        let primary = Arc::new(full.with_tracks(|track| !midi_tracks.contains(&track.get())));
        for &track in &midi_tracks {
            let port = self.midi_route(track).port;
            match groups.iter_mut().find(|(other, _)| *other == port) {
                Some((_, tracks)) => tracks.push(TrackIndex::new(track)),
                None => groups.push((port, vec![TrackIndex::new(track)])),
            }
        }
        let midi = groups
            .into_iter()
            .map(|(port, tracks)| {
                let mut sequence = full.with_tracks(|track| tracks.contains(&track));
                // The click is the app's, not the hardware synthesizer's.
                sequence
                    .events
                    .retain(|event| event.track != gscore_play::CLICK_TRACK);
                for &track in &tracks {
                    if let Some(channel) =
                        self.midi_route(track.get()).channel.and_then(Channel::new)
                    {
                        set_track_channel(&mut sequence, track, channel);
                    }
                }
                (port, Arc::new(sequence))
            })
            .collect();
        (primary, midi)
    }

    /// The ports the MIDI-out tracks need, each once.
    fn required_midi_ports(&self) -> Vec<Option<String>> {
        let mut ports = Vec::new();
        for &(track, ref route) in &self.midi_routes {
            if self.track_is_midi_out(track) && !ports.contains(&route.port) {
                ports.push(route.port.clone());
            }
        }
        ports
    }

    /// Chooses the player's MIDI device and what the song sends it: each sound's messages
    /// as `(track, sound index, messages)`, beside the song's own points.
    pub(crate) fn set_device(
        &mut self,
        song: &Song,
        device: Option<String>,
        messages: Vec<(usize, usize, Vec<gscore_model::MidiMessage>)>,
    ) -> Result<(), String> {
        let used = device.is_some() && gscore_play::sends_to_device(song, &messages);
        // The points are the song's: an edit of them rebuilds the sequence by itself.
        let same = self.device == device && self.device_messages == messages;
        if same && self.device_used == used {
            return Ok(());
        }
        self.device = device;
        self.device_messages = messages;
        self.device_used = used;
        if self.player.is_some() {
            self.connect_midi_outs();
        }
        self.rebuild_sequence(song)
    }

    /// Sends `messages` to the player's MIDI device now.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn send_to_device(
        &mut self,
        messages: &[gscore_model::MidiMessage],
    ) -> Result<(), String> {
        let Some(device) = self.device.clone() else {
            return Ok(());
        };
        let port = self.device_port(&device);
        let open = self.midi_outs.iter();
        let mut open = open.filter(|connection| connection.requested == port);
        let opened;
        let player = match (open.next(), &self.player) {
            (Some(connection), _) => &connection.player,
            (None, Some(Active::Midi(player))) if player.port() == device => player,
            _ => {
                // Only for these messages: playback opens its own.
                opened = MidiOutPlayer::connect_counted(Some(&device), Arc::clone(&self.midi_sent))
                    .map_err(|e| e.to_string())?;
                &opened
            }
        };
        for event in messages
            .iter()
            .flat_map(|one| gscore_play::device_event(*one))
        {
            player.send_to_device(event).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// How many MIDI messages were sent, and the last one to the player's device in words.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn midi_sent(&self) -> (u64, Option<String>) {
        let last = self.midi_sent.last_to_device();
        let last = last.and_then(|(event, channels)| {
            let action = gscore_play::device_message(event)?.action;
            if channels == u16::MAX {
                return Some(format!("{action} on every channel"));
            }
            let on = (0..16_u8).filter(|bit| channels & (1 << bit) != 0);
            let on: Vec<String> = on.map(|bit| bit.saturating_add(1).to_string()).collect();
            Some(format!("{action} on channel {}", on.join(", ")))
        });
        (self.midi_sent.count(), last)
    }

    /// The MIDI ports open for sending. Not the one that plays only because there is no
    /// SoundFont: nobody chose MIDI then.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn midi_out_ports(&self) -> Vec<&str> {
        let chosen = self.output != Output::Midi(None) || self.soundfont.is_some();
        let main = self.connected_port().filter(|_| chosen).into_iter();
        let outs = self.midi_outs.iter();
        main.chain(outs.map(|connection| connection.player.port()))
            .collect()
    }

    /// Why a MIDI port could not be opened or sent to.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn midi_out_error(&self) -> Option<String> {
        let main = match &self.player {
            Some(Active::Midi(player)) => player.error(),
            _ => None,
        };
        let mut failed = self.midi_outs.iter().filter_map(|one| one.player.error());
        main.or_else(|| failed.next())
            .or_else(|| self.midi_error.clone())
    }

    /// Whether the main output is the device's port: it then sends the messages, as a port
    /// may be opened only once (Windows).
    fn device_is_main(&self, device: &str) -> bool {
        self.connected_port() == Some(device)
    }

    /// The name the device's port is asked for with: that of a MIDI-out track's that is on
    /// the same port already.
    fn device_port(&self, device: &str) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(open) = self
            .midi_outs
            .iter()
            .find(|connection| connection.player.port() == device)
        {
            return open.requested.clone();
        }
        Some(device.to_owned())
    }

    /// The outputs' sequences with what the song sends the player's MIDI device.
    fn with_device(
        &self,
        song: &Song,
        full: &Arc<Sequence>,
        primary: Arc<Sequence>,
        mut midi: MidiSequences,
    ) -> (Arc<Sequence>, MidiSequences) {
        let Some(device) = self.device.as_ref().filter(|_| self.device_used) else {
            return (primary, midi);
        };
        let pins: Vec<(TrackIndex, usize)> = self
            .pinned_sounds
            .iter()
            .map(|&(track, sound)| (TrackIndex::new(track), sound))
            .collect();
        let pinned = (!pins.is_empty()).then(|| song.with_sounds_pinned(&pins));
        let events = gscore_play::device_events(
            pinned.as_ref().unwrap_or(song),
            &full.measures,
            &self.device_messages,
        );
        let with = |sequence: &Sequence| Arc::new(sequence.clone().with_device_events(&events));
        if self.device_is_main(device) {
            return (with(&primary), midi);
        }
        let port = self.device_port(device);
        match midi.iter_mut().find(|(other, _)| *other == port) {
            Some((_, sequence)) => *sequence = with(sequence),
            None => {
                let mut alone = full.with_tracks(|_| false);
                alone.events.clear();
                midi.push((port, with(&alone)));
            }
        }
        (primary, midi)
    }

    /// Connects a player for every port the MIDI-out tracks need, and drops those no
    /// track uses any more. A port that cannot be opened is reported once; the other
    /// tracks still play.
    fn connect_midi_outs(&mut self) {
        #[cfg(test)]
        if self.test_player {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let needed = self.required_midi_ports();
            let device = self.device.clone().filter(|_| self.device_used);
            let device = device.filter(|device| !self.device_is_main(device));
            let own = device.as_ref().map(|device| Some(device.clone()));
            // A port that failed is opened again: the problem may have been fixed.
            self.midi_outs.retain(|connection| {
                let used = needed.contains(&connection.requested)
                    || own.as_ref() == Some(&connection.requested);
                used && connection.player.error().is_none()
            });
            let mut error = None;
            for port in needed {
                error = self.open_midi_out(port).err().or(error);
            }
            // After the tracks' ports: the device may be on one of them.
            if let Some(device) = device {
                let port = self.device_port(&device);
                error = self.open_midi_out(port).err().or(error);
            }
            self.midi_error = error;
        }
        // A browser has no MIDI ports; its MIDI-out choices fall back to the SoundFont.
        #[cfg(target_arch = "wasm32")]
        let _ = self.required_midi_ports();
    }

    /// Connects a player to `port`, if none is.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_midi_out(&mut self, port: Option<String>) -> Result<(), String> {
        if self.midi_player_mut(&port).is_some() {
            return Ok(());
        }
        let player = MidiOutPlayer::connect_counted(port.as_deref(), Arc::clone(&self.midi_sent))
            .map_err(|e| e.to_string())?;
        if let Some(latency) = self.latency() {
            player.set_delay(latency);
        }
        self.midi_outs.push(MidiOutConnection {
            requested: port,
            player,
        });
        Ok(())
    }

    /// How late the main output's sound reaches the ears, for holding the MIDI-out tracks
    /// back by the same time.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn latency(&self) -> Option<Duration> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match &self.player {
                Some(Active::Synth(player)) => player.latency(),
                _ => None,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Stops every MIDI-out player.
    fn stop_midi_outs(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        for connection in &mut self.midi_outs {
            let _ = connection.player.stop();
        }
    }

    /// Holds the MIDI-out players back by the main output's latency, now that the device
    /// may have reported it.
    fn sync_midi_delay(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(latency) = self.latency() {
            for connection in &mut self.midi_outs {
                connection.player.set_delay(latency);
            }
        }
    }

    /// The MIDI-out player for `port`.
    #[cfg(not(target_arch = "wasm32"))]
    fn midi_player_mut(&mut self, port: &Option<String>) -> Option<&mut MidiOutPlayer> {
        self.midi_outs
            .iter_mut()
            .find(|connection| connection.requested == *port)
            .map(|connection| &mut connection.player)
    }

    /// The count-in clicks as they are heard: with the fixed tempo when one is set.
    fn heard_clicks(&self, clicks: &Arc<Sequence>) -> Arc<Sequence> {
        match self.fixed_tempo.filter(|_| !self.follows_media()) {
            Some(bpm) => Arc::new(clicks.as_ref().clone().with_fixed_tempo(bpm)),
            None => Arc::clone(clicks),
        }
    }

    /// The sequences to load: the main output's and each MIDI port's, behind a count-in
    /// when one runs (the MIDI outputs hear its timing but not its clicks).
    fn loading_sequences(&self) -> (Option<Arc<Sequence>>, MidiSequences) {
        let Some(primary) = &self.primary_sequence else {
            return (None, Vec::new());
        };
        let (primary, midi_clicks, start) = match &self.lead {
            Some(lead) => {
                let clicks = self.heard_clicks(&lead.clicks);
                (
                    Arc::new(gscore_play::lead_in(primary, &clicks, lead.start)),
                    Some(silent_clicks(&clicks)),
                    lead.start,
                )
            }
            None => (Arc::clone(primary), None, 0),
        };
        let midi = self
            .midi_sequences
            .iter()
            .map(|(port, sequence)| {
                let sequence = match &midi_clicks {
                    Some(clicks) => Arc::new(gscore_play::lead_in(sequence, clicks, start)),
                    None => Arc::clone(sequence),
                };
                (port.clone(), sequence)
            })
            .collect();
        (Some(primary), midi)
    }

    /// Loads the song's sequences (stopped at their start), to be played at the chosen
    /// speed: a player takes every sequence at its written one.
    fn load_song(&mut self) -> Result<(), String> {
        let (primary, midi) = self.loading_sequences();
        self.load_sequences(primary, &midi)?;
        let speed = self.speed;
        self.transport_all(|player| player.set_tempo_scale(speed))?;
        self.send_loop()
    }

    /// Lets the players loop the song's ticks `looped` (`None`: they play on), if they do
    /// not already.
    fn set_looped(&mut self, looped: Option<(u64, u64)>) -> Result<(), String> {
        self.looped = looped;
        if self.player_loop() == self.told_loop {
            return Ok(());
        }
        self.send_loop()
    }

    /// Tells the players their loop, in their own ticks.
    fn send_loop(&mut self) -> Result<(), String> {
        let looped = self.player_loop();
        self.told_loop = looped;
        self.transport_all(|player| player.set_loop(looped))
    }

    /// The loop in the players' ticks. With a count-in before every pass, its clicks are
    /// part of the loop; `None` until such a count-in is loaded, and for a preview.
    fn player_loop(&self) -> Option<(u64, u64)> {
        let (start, end) = self.looped.filter(|_| self.preview.is_none())?;
        let counted = self.counts_in() && self.count_in_loops;
        match &self.lead {
            None => (!counted).then_some((start, end)),
            Some(lead) if start < lead.start => None,
            Some(lead) => {
                let at = |tick: u64| tick.saturating_sub(lead.start).saturating_add(lead.bar);
                match counted {
                    true => (start == lead.start).then_some((0, at(end))),
                    false => Some((at(start), at(end))),
                }
            }
        }
    }

    /// Takes the loop passes the player finished since the last look: the trainer counts
    /// them, and a count-in that is part of the loop runs again.
    fn take_passes(&mut self) -> Result<(), String> {
        let passes = self.player.as_ref().map_or(0, |a| a.player().loop_passes());
        // A new player counts from 0.
        let new = passes.saturating_sub(self.loops_seen);
        self.loops_seen = passes;
        if new == 0 {
            return Ok(());
        }
        let counted = self.player_loop().is_some_and(|(start, _)| start == 0);
        if let Some(lead) = self.lead.as_mut().filter(|_| counted) {
            lead.passed = false;
            lead.armed = false;
        }
        for _ in 0..new {
            let _ = self.trainer_pass()?;
        }
        Ok(())
    }

    /// Loads the sequences for the main output and the MIDI ports (stopped at their
    /// start).
    fn load_sequences(
        &mut self,
        primary: Option<Arc<Sequence>>,
        midi: &[(Option<String>, Arc<Sequence>)],
    ) -> Result<(), String> {
        let Some(primary) = primary else {
            return Ok(());
        };
        self.player_mut()?
            .load(primary)
            .map_err(|e| e.to_string())?;
        #[cfg(not(target_arch = "wasm32"))]
        for (port, sequence) in midi {
            if let Some(player) = self.midi_player_mut(port) {
                player
                    .load(Arc::clone(sequence))
                    .map_err(|e| e.to_string())?;
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = midi;
        Ok(())
    }

    /// Swaps in rebuilt sequences where playback is, without stopping.
    fn replace_sequences(
        &mut self,
        primary: Option<Arc<Sequence>>,
        midi: &[(Option<String>, Arc<Sequence>)],
    ) -> Result<(), String> {
        let Some(primary) = primary else {
            return Ok(());
        };
        self.player_mut()?
            .replace(primary)
            .map_err(|e| e.to_string())?;
        #[cfg(not(target_arch = "wasm32"))]
        for (port, sequence) in midi {
            if let Some(player) = self.midi_player_mut(port) {
                player
                    .replace(Arc::clone(sequence))
                    .map_err(|e| e.to_string())?;
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = midi;
        Ok(())
    }

    /// Carries out `action` on the main output and every MIDI-out player.
    fn transport_all(
        &mut self,
        mut action: impl FnMut(&mut dyn Player) -> Result<(), gscore_play::PlayError>,
    ) -> Result<(), String> {
        if let Some(active) = &mut self.player {
            action(active.player_mut()).map_err(|e| e.to_string())?;
        }
        #[cfg(not(target_arch = "wasm32"))]
        for connection in &mut self.midi_outs {
            action(&mut connection.player).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Swaps in a sequence rebuilt with the current settings at the position playback is,
    /// without stopping or silencing.
    fn rebuild_sequence(&mut self, song: &Song) -> Result<(), String> {
        if self.player.is_none() || self.sequence.is_none() {
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            return Ok(());
        }
        let sequence = self.build_sequence(song)?;
        let (primary, midi) = self.loading_sequences();
        self.replace_sequences(primary, &midi)?;
        self.sequence = Some(sequence);
        Ok(())
    }

    /// While playing, continues from `at` (a beat the user clicked), at its measure's first
    /// pass, without stopping; with the count-in on, after a new bar of clicks. Paused or stopped, nothing happens here: the next play
    /// starts at the cursor anyway.
    pub fn jump_to(&mut self, song: &Song, at: BeatPosition) -> Result<(), String> {
        if self.state() != PlayState::Playing {
            return Ok(());
        }
        // With the count-in on, a new place is counted in again.
        if self.counts_in() {
            self.paused_at = None;
            return self.start_count_in(song, Some(at));
        }
        let Some(tick) = self
            .sequence
            .as_ref()
            .and_then(|sequence| sequence.tick_of(song, at))
        else {
            return Ok(());
        };
        self.seek_song(tick)
    }

    /// Stops and goes back to the start.
    pub fn stop(&mut self) -> Result<(), String> {
        let _ = self.end_preview();
        self.stopped = true;
        self.paused_at = None;
        self.lead = None;
        self.pending_play = None;
        self.reset_trainer();
        self.transport_all(|player| player.stop())
    }

    /// Playing, paused or stopped.
    pub fn state(&self) -> PlayState {
        if self.preview.is_some() {
            // A heard beat is not the song playing.
            return PlayState::Stopped;
        }
        self.player
            .as_ref()
            .map_or(PlayState::Stopped, |a| a.player().state())
    }

    /// Whether playback stopped by itself at the song's end (not by Stop, which goes back
    /// to the start, and not during a count-in).
    pub fn at_song_end(&self) -> bool {
        if self.state() != PlayState::Stopped || self.count_in_pending() {
            return false;
        }
        self.sequence()
            .is_some_and(|sequence| sequence.end > 0 && self.position() >= sequence.end)
    }

    /// The position in the song, in ticks: during the count-in, where the song will start.
    pub fn position(&self) -> u64 {
        self.song_position(self.output_position())
    }

    /// What each track's volume and pan changes have reached where playback is (playing or
    /// paused); empty when stopped: the mixer shows its own values then.
    pub fn automated_mix(&self, song: &Song) -> gscore_play::AutomatedSong {
        match &self.sequence {
            Some(sequence) if self.state() != PlayState::Stopped => {
                sequence.automated_mix(song, self.display_position())
            }
            _ => gscore_play::AutomatedSong::default(),
        }
    }

    /// Like [`Self::position`], moving smoothly from frame to frame: for the cursor on the
    /// screen, never for timing decisions (loops, count-ins).
    pub fn display_position(&self) -> u64 {
        let output = self
            .player
            .as_ref()
            .map_or(0, |a| a.player().display_position());
        self.song_position(output)
    }

    /// The light of the toolbar's metronome (or, during a count-in, its count-in) button for
    /// the beat heard right now, or `None` when nothing plays or blinking is switched off. It
    /// follows the player's display position, as the cursor does.
    pub fn beat_blink(&self, enabled: bool) -> Option<BeatBlink> {
        if !enabled || self.state() != PlayState::Playing {
            return None;
        }
        let output = self
            .player
            .as_ref()
            .map_or(0, |a| a.player().display_position());
        let until = |tempo: &gscore_play::TempoMap, tick: u64, ticks: u64| {
            let end = tempo.micros_at(tick.saturating_add(ticks));
            let micros = end.saturating_sub(tempo.micros_at(tick)) as f64;
            // A little more, so that the light has changed when the time is over.
            Duration::from_micros((micros / f64::from(self.speed.max(0.01))) as u64 + 500)
        };
        if let Some(lead) = self.lead.as_ref().filter(|lead| !lead.passed) {
            // Each of its bars starts anew.
            let (_, bar) = beat_and_bar(lead.signature);
            let output = output.min(lead.bar.saturating_sub(1));
            let tick = output.checked_rem(bar).unwrap_or(0);
            let (light, ticks) = beat_light(lead.signature, tick);
            let clicks = self.heard_clicks(&lead.clicks);
            return Some(BeatBlink {
                count_in: true,
                light,
                left: until(&clicks.tempo, output, ticks),
            });
        }
        let sequence = self.sequence.as_ref()?;
        let tick = self.song_position(output);
        let span = sequence.measure_at(tick)?;
        let within = tick.saturating_sub(span.start).saturating_add(span.lead);
        let (light, ticks) = beat_light(span.signature, within);
        Some(BeatBlink {
            count_in: false,
            light,
            left: until(&sequence.tempo, tick, ticks),
        })
    }

    /// The song's position for the player's own `position` (which runs through a count-in
    /// bar first).
    fn song_position(&self, position: u64) -> u64 {
        if let Some(tick) = self.preview {
            return tick;
        }
        match &self.lead {
            Some(lead) if !lead.passed || position < lead.bar => lead.start,
            Some(lead) => position.saturating_sub(lead.bar).saturating_add(lead.start),
            None => position,
        }
    }

    /// The player's own position in ticks (the count-in's bar while it runs).
    fn output_position(&self) -> u64 {
        self.player.as_ref().map_or(0, |a| a.player().position())
    }

    /// The measure being played (1-based), while playing or paused.
    pub fn current_measure(&self) -> Option<usize> {
        if self.state() == PlayState::Stopped {
            return None;
        }
        let sequence = self.sequence()?;
        let span = sequence.measure_at(self.position())?;
        Some(span.measure.get().saturating_add(1))
    }

    /// An approximate output level of `track` (0.0 to 1.0) for the mixer meter: recent
    /// note velocities scaled by the channel gain of the track's played volume (master
    /// included) and decaying over a quarter note. This
    /// is note activity, not measured audio, so it also works with MIDI output.
    pub fn track_level(&self, track: TrackIndex) -> f32 {
        if self.state() != PlayState::Playing {
            return 0.0;
        }
        let (Some(sequence), position) = (&self.sequence, self.position()) else {
            return 0.0;
        };
        let Some((entry_index, entry)) = sequence
            .tracks
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.track == track)
        else {
            return 0.0;
        };
        let window = u64::from(PPQ);
        let start = position.saturating_sub(window);
        let events = &sequence.events;
        let first = events.partition_point(|event| event.tick < start);
        let last = events.partition_point(|event| event.tick <= position);
        let mut peak = 0.0_f32;
        for event in events.get(first..last).unwrap_or_default() {
            if event.track != entry_index {
                continue;
            }
            if let MidiEvent::NoteOn { velocity, .. } = event.event {
                let age = position.saturating_sub(event.tick) as f32 / window as f32;
                let strength = f32::from(velocity) / 127.0 * (1.0 - age).max(0.0);
                peak = peak.max(strength);
            }
        }
        // The synthesizer's channel gain is (volume / 127)²; the sequence's volumes already
        // include the master.
        let sound = sequence.sound_at(track, position).unwrap_or(entry.sound);
        let gain = f32::from(sound.volume) / 127.0;
        peak * gain * gain
    }

    /// How loud the metronome sounds right now (0 to 1), for the mixer's meter: its
    /// clicks during the count-in and, with the metronome on, during the song.
    pub fn metronome_level(&self) -> f32 {
        if self.state() != PlayState::Playing {
            return 0.0;
        }
        let (sequence, position) = if let Some(lead) = self.lead.as_ref().filter(|l| !l.passed) {
            (Some(&lead.clicks), self.output_position())
        } else {
            (self.sequence.as_ref(), self.position())
        };
        let Some(sequence) = sequence else {
            return 0.0;
        };
        // A click is short: its meter falls over an eighth note.
        let window = u64::from(PPQ) / 2;
        let start = position.saturating_sub(window);
        let events = &sequence.events;
        let first = events.partition_point(|event| event.tick < start);
        let last = events.partition_point(|event| event.tick <= position);
        events
            .get(first..last)
            .unwrap_or_default()
            .iter()
            .filter(|event| event.track == gscore_play::CLICK_TRACK)
            .filter_map(|event| match event.event {
                MidiEvent::NoteOn { velocity, .. } => {
                    let age = position.saturating_sub(event.tick) as f32 / window as f32;
                    Some(f32::from(velocity) / 127.0 * (1.0 - age).max(0.0))
                }
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    /// A track's volume, pan or program changed. The new values are sent to the player at
    /// once, so a slider or preset is heard while it changes; then the sequence is rebuilt
    /// and swapped in where playback is (no stop, no silence), so its setup holds the new
    /// values too: playing from the start, seeking, and the borrowed channels of bends and
    /// slides use them.
    pub fn send_track_sound(&mut self, song: &Song, track: TrackIndex) -> Result<(), String> {
        self.send_sounds(song, [track])
    }

    /// The master volume or pan changed: every track's sound is sent, as
    /// [`Playback::send_track_sound`] does for one.
    pub fn send_all_sounds(&mut self, song: &Song) -> Result<(), String> {
        self.send_sounds(song, (0..song.track_count()).map(TrackIndex::new))
    }

    /// Sends the played sound (with the master mix) of `tracks`, then swaps in a rebuilt
    /// sequence.
    fn send_sounds(
        &mut self,
        song: &Song,
        tracks: impl IntoIterator<Item = TrackIndex>,
    ) -> Result<(), String> {
        if self.player.is_none() {
            // Nothing is connected: the next play builds the sequence again.
            self.sequence = None;
            self.primary_sequence = None;
            self.midi_sequences.clear();
            return Ok(());
        }
        let rebuilt = if self.sequence.is_some() {
            Some(self.build_sequence(song)?)
        } else {
            None
        };
        let position = self.position();
        for track in tracks {
            // The one in force where playback is: the song may have changed it before.
            let in_force = rebuilt
                .as_ref()
                .and_then(|sequence| sequence.sound_at(track, position));
            let Some(sound) = in_force.or_else(|| song.played_sound(track)) else {
                continue;
            };
            if self.track_is_midi_out(track.get()) {
                let port = self.midi_route(track.get()).port;
                let channel = self
                    .midi_sequences
                    .iter()
                    .find(|(other, _)| *other == port)
                    .and_then(|(_, sequence)| sequence.channel_of(track));
                let Some(channel) = channel else {
                    continue;
                };
                #[cfg(target_arch = "wasm32")]
                let _ = channel;
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(player) = self.midi_player_mut(&port) {
                    for event in sound_events(channel, sound) {
                        player.send_event(event).map_err(|e| e.to_string())?;
                    }
                }
            } else if let Some(channel) = self
                .primary_sequence
                .as_ref()
                .and_then(|sequence| sequence.channel_of(track))
            {
                for event in sound_events(channel, sound) {
                    self.player_mut()?
                        .send_event(event)
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        let Some(sequence) = rebuilt else {
            return Ok(());
        };
        let (primary, midi) = self.loading_sequences();
        self.replace_sequences(primary, &midi)?;
        self.sequence = Some(sequence);
        Ok(())
    }

    /// The song's sequence (also while a count-in plays before it).
    pub fn sequence(&self) -> Option<&Arc<Sequence>> {
        self.sequence.as_ref()
    }

    /// The last output error, if playback stopped because of one (a main output's or a
    /// MIDI-out port's).
    pub fn error(&self) -> Option<String> {
        if let Some(error) = self.player.as_ref().and_then(Active::error) {
            return Some(error);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(error) = self
            .midi_outs
            .iter()
            .find_map(|connection| connection.player.error())
        {
            return Some(error);
        }
        self.midi_error.clone()
    }

    /// An output error that has not been reported yet.
    pub fn new_error(&mut self) -> Option<String> {
        if let Some(notice) = self.chain_notice() {
            return Some(notice);
        }
        // A notice (the chosen sample rate was not available) is shown like an error, once.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(Active::Synth(player)) = &self.player
            && let Some(notice) = player.notice()
        {
            return Some(notice);
        }
        let error = self.error();
        if error == self.reported {
            return None;
        }
        if error
            .as_deref()
            .is_some_and(|message| self.repeating_keep_up(message))
        {
            self.reported.clone_from(&error);
            return None;
        }
        self.reported.clone_from(&error);
        error
    }

    /// Whether `message` is a "not keeping up" notice that was shown too recently to say
    /// again (a real dropout may repeat); the first one is recorded and returns `false`.
    fn repeating_keep_up(&mut self, message: &str) -> bool {
        if !message.contains("not keeping up") {
            return false;
        }
        let now = Instant::now();
        if self.keep_up_shown_at.is_some_and(|shown| {
            now.checked_duration_since(shown)
                .is_some_and(|elapsed| elapsed < KEEP_UP_NOTICE_GAP)
        }) {
            return true;
        }
        self.keep_up_shown_at = Some(now);
        false
    }

    fn player_mut(&mut self) -> Result<&mut dyn Player, String> {
        self.player
            .as_mut()
            .map(Active::player_mut)
            .ok_or_else(|| "no output is connected".to_owned())
    }
}

/// Gives `track` of `sequence` `channel`: its own events move there (a borrowed channel
/// stays borrowed, so a bending note keeps its independent pitch).
fn set_track_channel(sequence: &mut Sequence, track: TrackIndex, channel: Channel) {
    let Some(position) = sequence
        .tracks
        .iter()
        .position(|entry| entry.track == track)
    else {
        return;
    };
    let old = sequence
        .tracks
        .get(position)
        .map(|entry| entry.channel)
        .unwrap_or(channel);
    if old == channel {
        return;
    }
    if let Some(entry) = sequence.tracks.get_mut(position) {
        entry.channel = channel;
    }
    for event in &mut sequence.events {
        if event.track == position && event.event.channel() == old {
            event.event = event.event.on_channel(channel);
        }
    }
}

/// The count-in clicks without their sound: its timing (the bar's length and tempo) for a
/// MIDI-out player, which must not make the clicks itself.
fn silent_clicks(clicks: &Sequence) -> Arc<Sequence> {
    let mut silent = clicks.clone();
    silent.events.clear();
    Arc::new(silent)
}

/// The first beat of the song, for a count-in without a cursor position.
fn first_beat() -> BeatPosition {
    BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    }
}

/// How many ticks a beat of `signature`, as the metronome clicks it, and a bar have.
fn beat_and_bar(signature: TimeSignature) -> (u64, u64) {
    let whole = u64::from(PPQ).saturating_mul(4);
    let beat = whole
        .checked_div(u64::from(signature.denominator()))
        .unwrap_or(0);
    (beat, beat.saturating_mul(u64::from(signature.numerator())))
}

/// The light at `tick` of a bar in `signature`, and for how many ticks it stays so: on for the
/// first third of every beat, off for the rest.
fn beat_light(signature: TimeSignature, tick: u64) -> (BeatLight, u64) {
    let (beat, bar) = beat_and_bar(signature);
    let tick = tick.min(bar.saturating_sub(1));
    let (Some(index), Some(within)) = (tick.checked_div(beat), tick.checked_rem(beat)) else {
        return (BeatLight::Off, 0);
    };
    let lit = beat / 3;
    if within >= lit {
        (BeatLight::Off, beat.saturating_sub(within))
    } else {
        let light = if index == 0 {
            BeatLight::First
        } else {
            BeatLight::Beat
        };
        (light, lit.saturating_sub(within))
    }
}

/// The file name of `path`, or the whole path if it has none.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Whether the tempo changes of `song` are switched off (GuitarScore's own switch).
pub(crate) fn tempo_is_off(song: &Song) -> bool {
    crate::app::MediaState::of_song(song).is_some_and(|state| state.tempo_off)
}

/// `song` with the tempo changes that are heard: none while they are switched off.
pub(crate) fn with_heard_tempo(song: &Song) -> Cow<'_, Song> {
    if tempo_is_off(song) {
        // Only a change that is not there could fail; the song then plays as written.
        song.without_tempo_changes()
            .map_or(Cow::Borrowed(song), Cow::Owned)
    } else {
        Cow::Borrowed(song)
    }
}

/// `sequence` with its engines: modelled strings for guitar and bass tracks when
/// `modelled`, then each sound's own choice in `engines` (track, sound index, engine;
/// modelled strings only for string tracks).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // audio export is desktop only
pub(crate) fn with_engines(
    sequence: Sequence,
    modelled: bool,
    engines: &[(usize, usize, gscore_play::TrackEngine)],
) -> Sequence {
    with_lane_engines(sequence, modelled, &[], engines)
}

/// [`with_engines`] with the per-sound engine choices `(track, sound index, engine)`.
pub(crate) fn with_lane_engines(
    sequence: Sequence,
    modelled: bool,
    engines: &[(usize, gscore_play::TrackEngine)],
    lane_engines: &[(usize, usize, gscore_play::TrackEngine)],
) -> Sequence {
    let mut sequence = if modelled {
        sequence.with_modelled_guitars()
    } else {
        sequence
    };
    if engines.is_empty() && lane_engines.is_empty() {
        return sequence;
    }
    let performance = Arc::make_mut(&mut sequence.performance);
    for track in performance.tracks.iter_mut().chain(&mut performance.silent) {
        let chosen = engines
            .iter()
            .find(|(index, _)| *index == track.track.get())
            .map(|&(_, engine)| engine);
        for lane in &mut track.lanes {
            let chosen = lane_engines
                .iter()
                .find(|&&(index, sound, _)| index == track.track.get() && sound == lane.sound_index)
                .map(|&(_, _, engine)| engine)
                .or_else(|| (lane.sound_index == 0).then_some(chosen).flatten());
            let strings =
                track.kind == gscore_model::InstrumentKind::Strings && !lane.sound.percussion;
            match chosen {
                Some(engine @ gscore_play::TrackEngine::Modelled(_)) if strings => {
                    lane.engine = engine;
                }
                // Any track can be played by a hardware synthesizer; a browser has none, so
                // it plays such a track with the SoundFont.
                Some(gscore_play::TrackEngine::MidiOut) => {
                    lane.engine = if cfg!(target_arch = "wasm32") {
                        gscore_play::TrackEngine::SoundFont
                    } else {
                        gscore_play::TrackEngine::MidiOut
                    };
                }
                Some(gscore_play::TrackEngine::SoundFont) => {
                    lane.engine = gscore_play::TrackEngine::SoundFont;
                }
                // Any track can be played by a plugin instrument. The synthesizer keeps it
                // on the SoundFont until the instrument runs (plugins off, missing, still
                // starting); a browser has no plugins.
                Some(gscore_play::TrackEngine::Plugin) => {
                    lane.engine = if cfg!(target_arch = "wasm32") {
                        gscore_play::TrackEngine::SoundFont
                    } else {
                        gscore_play::TrackEngine::Plugin
                    };
                }
                _ => {}
            }
        }
        track.engine = track
            .lanes
            .first()
            .map_or(gscore_play::TrackEngine::SoundFont, |lane| lane.engine);
    }
    Arc::make_mut(&mut sequence.performance).index_engine_notes();
    sequence.refresh_midi();
    sequence
}

/// A player with no device, for playback tests: it reports whether it is loading and
/// counts what it is asked to do, so the Play queue can be tested without audio.
#[cfg(test)]
#[derive(Debug)]
struct TestPlayer {
    loaded: Option<Arc<Sequence>>,
    tick: u64,
    speed: f32,
    loading: Arc<AtomicBool>,
    state: PlayState,
    looped: Option<(u64, u64)>,
    passes: u64,
    loads: usize,
    plays: usize,
    error: Option<String>,
}

#[cfg(test)]
impl TestPlayer {
    fn new(loading: Arc<AtomicBool>) -> Self {
        TestPlayer {
            loaded: None,
            tick: 0,
            speed: 1.0,
            loading,
            state: PlayState::Stopped,
            looped: None,
            passes: 0,
            loads: 0,
            plays: 0,
            error: None,
        }
    }
}

#[cfg(test)]
impl Player for TestPlayer {
    fn load(&mut self, sequence: Arc<Sequence>) -> Result<(), gscore_play::PlayError> {
        self.loaded = Some(sequence);
        self.tick = 0;
        // As the real players: a loaded sequence starts at its written speed.
        self.speed = 1.0;
        self.looped = None;
        self.loads = self.loads.saturating_add(1);
        self.state = PlayState::Stopped;
        Ok(())
    }

    fn play(&mut self) -> Result<(), gscore_play::PlayError> {
        self.plays = self.plays.saturating_add(1);
        self.state = PlayState::Playing;
        Ok(())
    }

    fn pause(&mut self) -> Result<(), gscore_play::PlayError> {
        self.state = PlayState::Paused;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), gscore_play::PlayError> {
        self.state = PlayState::Stopped;
        Ok(())
    }

    fn seek(&mut self, tick: u64) -> Result<(), gscore_play::PlayError> {
        self.tick = tick;
        // As the real players do (`transport.rs`).
        if self.state == PlayState::Stopped {
            self.state = PlayState::Paused;
        }
        Ok(())
    }

    fn set_tempo_scale(&mut self, scale: f32) -> Result<(), gscore_play::PlayError> {
        self.speed = scale;
        Ok(())
    }

    fn set_loop(&mut self, looped: Option<(u64, u64)>) -> Result<(), gscore_play::PlayError> {
        self.looped = looped;
        Ok(())
    }

    fn loop_passes(&self) -> u64 {
        self.passes
    }

    fn send_event(&mut self, _event: MidiEvent) -> Result<(), gscore_play::PlayError> {
        Ok(())
    }

    fn replace(&mut self, sequence: Arc<Sequence>) -> Result<(), gscore_play::PlayError> {
        self.loaded = Some(sequence);
        self.loads = self.loads.saturating_add(1);
        Ok(())
    }

    fn position(&self) -> u64 {
        self.tick
    }

    fn state(&self) -> PlayState {
        self.state
    }
}

#[cfg(test)]
impl Playback {
    /// Where what is loaded does not sound like `song` now: `None` with nothing loaded, or
    /// a preview or a count-in.
    pub(crate) fn plays_song(&mut self, song: &Song) -> Option<Result<(), String>> {
        if self.preview.is_some() || self.lead.is_some() {
            return None;
        }
        let mut loaded = Sequence::clone(self.sequence.as_ref()?);
        let mut wanted = Sequence::clone(&*self.sequence_of(song).ok()?);
        // A new name is not heard, so it waits for the next time something is loaded.
        for sequence in [&mut loaded, &mut wanted] {
            for track in &mut sequence.tracks {
                track.name.clear();
            }
            for track in &mut Arc::make_mut(&mut sequence.performance).tracks {
                track.name.clear();
            }
        }
        if loaded == wanted {
            return Some(Ok(()));
        }
        let (loaded, wanted) = (format!("{loaded:#?}"), format!("{wanted:#?}"));
        let mut lines = loaded.lines().zip(wanted.lines()).enumerate();
        let first = lines.find(|(_, (loaded, wanted))| loaded != wanted);
        Some(Err(format!("{first:?}")))
    }

    /// Connect a device-free player before opening a test score.
    pub(crate) fn use_test_player(&mut self) {
        self.test_player = true;
        self.player = Some(Active::Test(TestPlayer::new(Arc::new(AtomicBool::new(
            false,
        )))));
    }

    /// The test player goes on by `ticks`, as a real one does while it plays.
    pub(crate) fn test_advance(&mut self, ticks: u64) {
        if let Some(Active::Test(player)) = &mut self.player
            && player.state == PlayState::Playing
        {
            player.tick = player.tick.saturating_add(ticks);
            if player
                .loaded
                .as_ref()
                .is_some_and(|loaded| player.tick >= loaded.end)
            {
                player.state = PlayState::Stopped;
            }
        }
    }

    /// What reached the output, including the requested start position.
    pub(crate) fn test_playing(&self) -> Option<(&Sequence, u64)> {
        match self.player.as_ref()? {
            Active::Test(player) if player.state == PlayState::Playing => {
                Some((player.loaded.as_deref()?, player.tick))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::Ordering;

    use super::*;

    /// A playback with `player` connected, as if the synchronizer had started it.
    fn playback_with(player: TestPlayer) -> Playback {
        Playback {
            output: Output::Synth(PathBuf::from("test.sf2")),
            player: Some(Active::Test(player)),
            ..Playback::default()
        }
    }

    #[test]
    fn play_pressed_while_loading_starts_once_when_ready() {
        let song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let loading = Arc::new(AtomicBool::new(true));
        let mut playback = playback_with(TestPlayer::new(Arc::clone(&loading)));
        playback.play_pause(&song, None).unwrap();
        // Queued, not started: nothing tried to play the SoundFont's sequence yet.
        assert!(
            playback.pending_play.is_some(),
            "the play waits for the font"
        );
        assert_eq!(playback.state(), PlayState::Stopped, "nothing is playing");
        assert!(
            playback.new_error().is_none(),
            "loading must not be reported as a playback error"
        );
        assert!(playback.poll_pending_play(&song).unwrap(), "still loading");
        // The font is ready: the queued play starts, once.
        loading.store(false, Ordering::Release);
        assert!(!playback.poll_pending_play(&song).unwrap());
        assert_eq!(playback.state(), PlayState::Playing);
        if let Some(Active::Test(player)) = &playback.player {
            assert_eq!(player.loads, 1, "the sequence loaded once");
            assert_eq!(player.plays, 1, "play started once");
        }
        playback.poll_pending_play(&song).unwrap();
        if let Some(Active::Test(player)) = &playback.player {
            assert_eq!(player.plays, 1, "polling again starts nothing");
        }
    }

    #[test]
    fn the_loading_indicator_follows_the_synthesizer() {
        let loading = Arc::new(AtomicBool::new(true));
        let playback = playback_with(TestPlayer::new(Arc::clone(&loading)));
        assert!(playback.is_loading(), "the indicator is shown");
        loading.store(false, Ordering::Release);
        assert!(!playback.is_loading(), "the indicator goes away");
    }

    #[test]
    fn a_queued_play_is_forgotten_when_the_song_changes_or_the_load_is_cancelled() {
        let song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let loading = Arc::new(AtomicBool::new(true));
        let mut playback = playback_with(TestPlayer::new(Arc::clone(&loading)));
        playback.play_pause(&song, None).unwrap();
        playback.song_changed();
        assert!(playback.pending_play.is_none());
        playback.player = Some(Active::Test(TestPlayer::new(Arc::clone(&loading))));
        playback.play_pause(&song, None).unwrap();
        assert!(playback.pending_play.is_some());
        playback.cancel_loading();
        assert!(playback.pending_play.is_none(), "Cancel drops the play too");
    }

    #[test]
    fn a_real_not_keeping_up_message_waits_before_it_repeats() {
        let loading = Arc::new(AtomicBool::new(false));
        let mut player = TestPlayer::new(loading);
        player.error = Some("the synthesizer is not keeping up".to_owned());
        let mut playback = playback_with(player);
        assert!(playback.new_error().is_some(), "the first dropout is told");
        // A reconnected player forgets what was reported: the same message at once is held.
        playback.reported = None;
        assert!(
            playback.new_error().is_none(),
            "the same message is rate-limited"
        );
    }

    #[test]
    fn plugins_off_nothing_is_started_for_an_editor() {
        let song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let mut playback = Playback::default();
        playback.start_plugins(&song).unwrap();
        assert!(!playback.is_connected(), "no synthesizer started");
        assert!(playback.sequence.is_none());
    }

    #[test]
    fn a_track_can_be_played_by_another_kind_of_string_or_the_soundfont() {
        use gscore_play::{StringKind, TrackEngine};
        let song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let mut playback = Playback::default();
        let engine = |playback: &mut Playback| {
            playback.build_sequence(&song).unwrap().performance.tracks[0].engine
        };
        // A steel-guitar preset, played by nylon strings.
        playback
            .set_track_engines(&song, vec![(0, TrackEngine::Modelled(StringKind::Nylon))])
            .unwrap();
        assert_eq!(
            engine(&mut playback),
            TrackEngine::Modelled(StringKind::Nylon)
        );
        // With modelled guitars on, the SoundFont can still be chosen for it.
        playback.set_modelled_guitars(&song, true).unwrap();
        playback
            .set_track_engines(&song, vec![(0, TrackEngine::SoundFont)])
            .unwrap();
        assert_eq!(engine(&mut playback), TrackEngine::SoundFont);
        // A plugin instrument (the synthesizer plays it once it runs); before, the track
        // kept its modelled strings and the instrument was never heard.
        playback
            .set_track_engines(&song, vec![(0, TrackEngine::Plugin)])
            .unwrap();
        assert_eq!(engine(&mut playback), TrackEngine::Plugin);
        playback.set_track_engines(&song, Vec::new()).unwrap();
        assert_eq!(
            engine(&mut playback),
            TrackEngine::Modelled(StringKind::Steel)
        );
    }

    #[test]
    fn a_slowed_song_stays_slow_whatever_loads_it_again() {
        let speed = |playback: &Playback| match &playback.player {
            Some(Active::Test(player)) => player.speed,
            _ => panic!("the test player"),
        };
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        let mut song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        playback.set_speed(0.5).unwrap();
        playback.play_pause(&song, None).unwrap();
        assert_eq!(speed(&playback), 0.5);

        // Muting a track changes the song in place; a new tuning loads it again.
        let _ = song.set_track_mute(TrackIndex::new(0), true).unwrap();
        playback.heard_tracks_changed(&song).unwrap();
        assert_eq!(playback.state(), PlayState::Playing);
        assert_eq!(speed(&playback), 0.5, "after a mute");
        playback.mix_changed(&song).unwrap();
        assert_eq!(playback.state(), PlayState::Playing);
        assert_eq!(speed(&playback), 0.5, "after a rebuild");

        // A loop that starts before the place that was counted in leaves the count-in.
        playback.stop().unwrap();
        playback.set_count_in(&song, true).unwrap();
        playback.play_pause(&song, None).unwrap();
        assert_eq!(speed(&playback), 0.5, "counted in");
        playback.drop_lead().unwrap();
        assert_eq!(speed(&playback), 0.5, "after the count-in");
    }

    /// A point moved in the automation lane while the song plays: it plays on, with the value
    /// the change gives the place playback is at.
    #[test]
    fn a_volume_change_within_the_song_is_heard_without_a_stop() {
        use gscore_edit::Command;
        use gscore_model::{MeasureIndex, MixTarget};
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        let mut song = gscore_model::testing::song(&[&[64], &[59], &[55]], 4).unwrap();
        playback.play_pause(&song, None).unwrap();
        let track = TrackIndex::new(0);
        let set = Command::SetMixPoint {
            track,
            measure: MeasureIndex::new(1),
            position: 0,
            target: MixTarget::Volume,
            value: 30,
            gradual: false,
        };
        let moved = Command::Batch {
            commands: vec![
                Command::RemoveMixPoint {
                    track,
                    measure: MeasureIndex::new(1),
                    position: 0,
                    target: MixTarget::Volume,
                },
                set.clone(),
            ],
        };
        for command in [set, moved] {
            // What the app sends to the player for it (`EditEffect::of`).
            assert_eq!(command.mix_track(), Some(track));
            let _ = command.apply(&mut song).unwrap();
            playback.send_track_sound(&song, track).unwrap();
            assert_eq!(playback.state(), PlayState::Playing);
            assert!(playback.automated_mix(&song).tracks[0].volume.is_some());
            let sequence = playback.sequence().unwrap();
            let volume = |tick| sequence.sound_at(track, tick).unwrap().volume;
            assert_ne!(volume(0), 30);
            assert_eq!(volume(u64::MAX), 30);
        }
        // Stopped, the mixer shows its own values.
        playback.stop().unwrap();
        assert!(playback.automated_mix(&song).tracks.is_empty());
    }

    /// The metronome is heard whatever plays the guitars.
    #[test]
    fn the_metronome_clicks_with_every_engine() {
        let song = gscore_model::testing::song(&[&[64, 59, 55, 50, 45, 40]], 4).unwrap();
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        playback.metronome = true;
        for modelled in [false, true] {
            playback.modelled_guitars = modelled;
            let sequence = playback.build_sequence(&song).unwrap();
            let clicks = sequence.events.iter().filter(|event| {
                matches!(event.event, MidiEvent::NoteOn { channel, .. }
                    if channel == Channel::PERCUSSION)
            });
            assert!(clicks.count() >= 4, "modelled guitars: {modelled}");
        }
    }

    /// The metronome's light goes on and off with the beat heard, also through a time
    /// signature change, a count-in and at half speed.
    #[test]
    fn the_metronome_blinks_on_the_beat_heard() {
        use BeatLight::{Beat, First, Off};
        fn light(playback: &mut Playback, at: u64) -> BeatBlink {
            match &mut playback.player {
                Some(Active::Test(player)) => player.tick = at,
                _ => panic!("the test player"),
            }
            playback.beat_blink(true).unwrap()
        }
        let new = || playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        let quarter = u64::from(PPQ);
        let eighth = quarter / 2;
        let mut song = gscore_model::testing::song(&[&[64, 59, 55, 50, 45, 40]], 3).unwrap();
        let _ = song
            .set_time_signature_here(MeasureIndex::new(1), 6, 8)
            .unwrap();
        let mut playback = new();
        playback.play_pause(&song, None).unwrap();
        let bar = quarter * 4;
        for (at, expected) in [
            (0, First),
            (quarter / 3 - 1, First),
            (quarter / 3, Off),
            (quarter - 1, Off),
            (quarter, Beat),
            (quarter * 3 + 10, Beat),
            // Six eighths from here.
            (bar - 1, Off),
            (bar, First),
            (bar + eighth, Beat),
            (bar + eighth * 5, Beat),
            (bar + eighth * 6, First),
        ] {
            let blink = light(&mut playback, at);
            assert_eq!((blink.light, blink.count_in), (expected, false), "at {at}");
        }
        // The screen is drawn again when the light changes: at 120 BPM after a third of half
        // a second, at half speed after twice that.
        let near = |blink: BeatBlink, millis: u64| {
            let off = blink.left.as_micros().abs_diff(u128::from(millis) * 1000);
            assert!(off < 1500, "{:?} for {millis} ms", blink.left);
        };
        near(light(&mut playback, 0), 167);
        near(light(&mut playback, quarter / 3), 333);
        playback.set_speed(0.5).unwrap();
        near(light(&mut playback, 0), 333);
        // Stopped, or switched off, nothing blinks.
        assert_eq!(playback.beat_blink(false), None);
        playback.stop().unwrap();
        assert_eq!(playback.beat_blink(true), None);

        // During a count-in its own button blinks, in every bar.
        let mut playback = new();
        playback.set_count_in_kind(CountIn {
            length: gscore_play::CountInLength::Bars(2),
            four_four: false,
        });
        playback.set_count_in(&song, true).unwrap();
        playback.play_pause(&song, None).unwrap();
        for (beat, expected) in [(0, First), (1, Beat), (4, First), (5, Beat), (7, Beat)] {
            let blink = light(&mut playback, quarter * beat);
            assert_eq!((blink.light, blink.count_in), (expected, true), "{beat}");
            near(blink, 167);
            assert_eq!(light(&mut playback, quarter * beat + eighth).light, Off);
        }
    }

    /// The players loop by themselves: they get the range in their own ticks (a count-in
    /// before every pass is part of it), and what they did is taken over.
    #[test]
    fn the_players_get_the_loop_and_their_passes_count() {
        fn player(playback: &mut Playback) -> &mut TestPlayer {
            match &mut playback.player {
                Some(Active::Test(player)) => player,
                _ => panic!("the test player"),
            }
        }
        let song = gscore_model::testing::song(&[&[64, 59, 55, 50, 45, 40]], 4).unwrap();
        let first = first_beat();
        let bar = 4 * u64::from(PPQ);
        let range = Some((0, bar));
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        playback.set_loop_selection(true);
        playback.set_trainer(SpeedTrainer {
            enabled: true,
            every: 2,
            ..SpeedTrainer::default()
        });
        playback.set_speed(0.5).unwrap();
        playback.play_pause(&song, None).unwrap();
        playback.poll_loop(&song, range, first).unwrap();
        assert_eq!(player(&mut playback).looped, range);

        // Two passes: the trainer's step. A rebuilt song is looped again.
        player(&mut playback).passes = 1;
        playback.poll_loop(&song, range, first).unwrap();
        assert_eq!(playback.trainer_passes(), 1);
        assert_eq!(playback.speed(), 0.5);
        player(&mut playback).passes = 2;
        playback.poll_loop(&song, range, first).unwrap();
        assert!(playback.speed() > 0.5);
        playback.mix_changed(&song).unwrap();
        assert_eq!(player(&mut playback).looped, range);

        // Counted in before every pass: the clicks are looped with the bar.
        playback.set_count_in(&song, true).unwrap();
        playback.set_count_in_loops(true);
        playback.poll_loop(&song, range, first).unwrap();
        assert_eq!(player(&mut playback).looped, None, "no count-in loaded yet");
        player(&mut playback).tick = bar;
        playback.poll_loop(&song, range, first).unwrap();
        playback.poll_loop(&song, range, first).unwrap();
        assert_eq!(player(&mut playback).looped, Some((0, 2 * bar)));
        playback.poll_count_in(&song).unwrap();
        player(&mut playback).tick = bar + 10;
        playback.poll_count_in(&song).unwrap();
        assert!(!playback.count_in_pending());
        assert_eq!(playback.position(), 10);
        player(&mut playback).passes = 3;
        player(&mut playback).tick = 5;
        playback.poll_loop(&song, range, first).unwrap();
        assert!(playback.count_in_pending(), "the next pass is counted in");
        assert_eq!(playback.position(), 0);

        // The loop turned off: played on.
        playback.set_count_in(&song, false).unwrap();
        playback.set_loop_selection(false);
        playback.poll_loop(&song, None, first).unwrap();
        assert_eq!(player(&mut playback).looped, None);
    }

    #[test]
    fn a_muted_master_leaves_the_scores_notes_out_of_the_sequence() {
        let mut song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let mut playback = Playback::default();
        assert_eq!(
            playback
                .build_sequence(&song)
                .unwrap()
                .performance
                .tracks
                .len(),
            1
        );
        // The Master row's mute is a media-state flag; the sequence leaves the tracks out,
        // so it silences MIDI output as much as the synthesizer.
        let _ = song
            .set_media_state(Some(r#"{"song_muted":true,"rows":true}"#.to_owned()))
            .unwrap();
        let silent = playback.build_sequence(&song).unwrap();
        assert!(silent.performance.tracks.is_empty());
        // Unmuted, the tracks return.
        let _ = song
            .set_media_state(Some(r#"{"song_muted":false,"rows":true}"#.to_owned()))
            .unwrap();
        assert_eq!(
            playback
                .build_sequence(&song)
                .unwrap()
                .performance
                .tracks
                .len(),
            1
        );
    }

    #[test]
    fn switched_off_tempo_changes_are_not_played() {
        let notes: &[gscore_model::testing::TestNote] =
            &[gscore_model::testing::TestNote::new(3, 2)];
        let mut song = gscore_model::testing::song_with_notes(&[(1, notes), (1, notes)]).unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(0), 0.5, 200, false)
            .unwrap();
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        let written = playback.build_sequence(&song).unwrap();
        assert_eq!(written.tempo.bpm_at(4 * 960), 200);
        let _ = song
            .set_media_state(Some(r#"{"tempo_off":true,"rows":true}"#.to_owned()))
            .unwrap();
        let level = playback.build_sequence(&song).unwrap();
        assert_eq!(level.tempo.bpm_at(4 * 960), song.tempo());
        assert_eq!(song.tempo_changes().len(), 1, "they stay in the song");
        // Switched while the song is loaded, it goes on in the other tempo.
        playback.sequence = Some(level);
        let _ = song.set_media_state(None).unwrap();
        playback.score_mute_changed(&song).unwrap();
        assert_eq!(playback.sequence().unwrap().tempo.bpm_at(4 * 960), 200);
    }

    #[test]
    fn a_fixed_tempo_plays_jumps_and_gradual_changes_in_even_time() {
        use gscore_model::testing::song_with_fermatas;
        let mut song = song_with_fermatas(4, &[(0, gscore_model::Fermata::Medium)]).unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(0), 0.0, 120, false)
            .unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(1), 0.0, 60, false)
            .unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(2), 0.0, 60, true)
            .unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(3), 0.0, 120, false)
            .unwrap();
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        playback.set_fixed_tempo(&song, Some(100)).unwrap();
        let sequence = playback.build_sequence(&song).unwrap();
        let bar = 4 * u64::from(PPQ);
        assert_eq!(sequence.tempo.points().len(), 1);
        for tick in [0, bar + bar / 3, 2 * bar + bar / 2, 3 * bar + 17] {
            assert_eq!(sequence.tempo.bpm_at(tick), 100, "at {tick}");
        }
        // Fermatas still hold their pause, now a quarter at 100 BPM (600 ms).
        assert_eq!(sequence.tempo.pauses(), [(u64::from(PPQ), 600_000)]);
        assert_eq!(sequence.performance.tempo, sequence.tempo);
        // Every bar takes the same time, without the jump or the gradual change.
        let quarter = 600_000;
        let bar_micros = quarter * 4;
        assert_eq!(sequence.tempo.micros_at(bar), bar_micros + 600_000);
        assert_eq!(
            sequence.tempo.micros_at(bar * 2) - sequence.tempo.micros_at(bar),
            bar_micros
        );
        assert_eq!(
            sequence.tempo.micros_at(bar * 3) - sequence.tempo.micros_at(bar * 2),
            bar_micros
        );
    }

    #[test]
    fn switching_a_fixed_tempo_while_playing_keeps_the_beat_and_off_restores_written() {
        use gscore_model::testing::song;
        let mut song = song(&[&[64, 59, 55, 50, 45, 40]], 3).unwrap();
        let _ = song
            .set_tempo_point(MeasureIndex::new(1), 0.0, 200, false)
            .unwrap();
        let quarter = u64::from(PPQ);
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        playback.play_pause(&song, None).unwrap();
        let tick = |playback: &mut Playback| match &mut playback.player {
            Some(Active::Test(player)) => player.tick,
            _ => panic!("the test player"),
        };
        let at = quarter + 123;
        if let Some(Active::Test(player)) = &mut playback.player {
            player.tick = at;
        }
        playback.set_fixed_tempo(&song, Some(90)).unwrap();
        assert_eq!(playback.state(), PlayState::Playing);
        assert_eq!(tick(&mut playback), at, "the same beat goes on");
        assert_eq!(
            playback.sequence().unwrap().tempo.bpm_at(4 * quarter),
            90,
            "the jump is left aside"
        );
        playback.set_fixed_tempo(&song, None).unwrap();
        assert_eq!(playback.fixed_tempo(), None);
        assert_eq!(
            playback.sequence().unwrap().tempo.bpm_at(4 * quarter),
            200,
            "the written tempo is back"
        );
        assert_eq!(tick(&mut playback), at, "still the same beat");
    }

    #[test]
    fn a_media_sync_sets_the_tempo_while_a_fixed_one_waits() {
        use gscore_model::BeatIndex;
        use gscore_model::testing::song;
        let mut song = song(&[&[64, 59, 55, 50, 45, 40]], 3).unwrap();
        let bar = 4 * u64::from(PPQ);
        let _ = song
            .set_tempo_point(MeasureIndex::new(1), 0.0, 200, false)
            .unwrap();
        let mut playback = playback_with(TestPlayer::new(Arc::new(AtomicBool::new(false))));
        playback.set_fixed_tempo(&song, Some(90)).unwrap();
        let point = |measure: usize, media_micros: u64| gscore_play::SyncPoint {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(0),
            occurrence: 0,
            media_micros,
        };
        playback
            .set_media_points(&song, vec![point(0, 0), point(2, 5_000_000)])
            .unwrap();
        assert!(playback.follows_media());
        let synced = playback.build_sequence(&song).unwrap();
        assert_ne!(
            synced.tempo.bpm_at(bar),
            90,
            "the recording's sync sets the tempo, not the fixed one"
        );
        playback.set_media_followed(&song, false).unwrap();
        assert!(!playback.follows_media());
        let fixed = playback.build_sequence(&song).unwrap();
        assert_eq!(fixed.tempo.bpm_at(bar), 90, "the fixed tempo waits");
        assert_eq!(playback.fixed_tempo(), Some(90));
    }

    #[test]
    fn midi_out_tracks_are_split_off_with_their_own_port_and_channel() {
        use gscore_play::{StringKind, TrackEngine};
        let song = gscore_model::testing::song_with_notes_on_tracks(
            2,
            &[(1, &[gscore_model::testing::TestNote::new(3, 2)])],
        )
        .unwrap();
        let mut playback = Playback::default();
        playback
            .set_midi_routes(
                &song,
                vec![(
                    0,
                    MidiOutRoute {
                        port: Some("Hardware".to_owned()),
                        channel: Some(5),
                    },
                )],
            )
            .unwrap();
        playback
            .set_track_engines(&song, vec![(0, TrackEngine::MidiOut)])
            .unwrap();
        let full = playback.build_sequence(&song).unwrap();
        assert_eq!(full.tracks.len(), 2);
        assert_eq!(full.performance.tracks[0].engine, TrackEngine::MidiOut);
        // The main output has the other track only.
        let primary = playback.primary_sequence().unwrap();
        assert_eq!(primary.tracks.len(), 1);
        assert_eq!(primary.tracks[0].track, TrackIndex::new(1));
        assert!(
            primary
                .performance
                .tracks
                .iter()
                .all(|track| track.engine != TrackEngine::MidiOut)
        );
        // The hardware synthesizer gets its track, on the chosen channel.
        let midi = playback.midi_sequences();
        assert_eq!(midi.len(), 1);
        assert_eq!(midi[0].0.as_deref(), Some("Hardware"));
        assert_eq!(midi[0].1.tracks.len(), 1);
        assert_eq!(midi[0].1.tracks[0].track, TrackIndex::new(0));
        assert_eq!(midi[0].1.tracks[0].channel.get(), 5);
        assert!(
            midi[0]
                .1
                .events
                .iter()
                .all(|event| event.track != gscore_play::CLICK_TRACK),
            "the hardware synthesizer does not click"
        );
        // A modelled track still works in the main output; the MIDI-out route wins over
        // the string choice.
        playback.set_midi_routes(&song, Vec::new()).unwrap();
        playback
            .set_track_engines(&song, vec![(0, TrackEngine::Modelled(StringKind::Steel))])
            .unwrap();
        playback.build_sequence(&song).unwrap();
        assert_eq!(playback.midi_sequences().len(), 0);
        assert_eq!(playback.primary_sequence().unwrap().tracks.len(), 2);
    }

    /// A muted track's hardware synthesizer must hear of it: it plays nothing then.
    #[test]
    fn a_port_whose_only_track_is_muted_plays_nothing() {
        let note = [gscore_model::testing::TestNote::new(3, 2)];
        let mut song =
            gscore_model::testing::song_with_notes_on_tracks(2, &[(1, &note[..])]).unwrap();
        let mut playback = Playback::default();
        let route = MidiOutRoute {
            port: Some("Hardware".to_owned()),
            channel: Some(5),
        };
        playback.set_midi_routes(&song, vec![(0, route)]).unwrap();
        playback
            .set_track_engines(&song, vec![(0, gscore_play::TrackEngine::MidiOut)])
            .unwrap();
        for muted in [false, true, false] {
            let _ = song.set_track_mute(TrackIndex::new(0), muted).unwrap();
            playback.build_sequence(&song).unwrap();
            let [(_, sequence)] = playback.midi_sequences() else {
                panic!("the port's sequence, muted: {muted}");
            };
            assert_eq!(sequence.events.is_empty(), muted);
        }
    }

    /// The player's device gets its messages on its own port, or along with a track that is
    /// played there.
    #[test]
    fn the_players_device_gets_the_songs_messages() {
        use gscore_model::MidiAction::{Control, Program};
        let on_one = |action| gscore_model::MidiMessage::new(1, action);
        let note = [gscore_model::testing::TestNote::new(3, 2)];
        let mut song = gscore_model::testing::song_with_notes(&[(1, &note[..])]).unwrap();
        let bar = MeasureIndex::new(0);
        let track = TrackIndex::new(0);
        let _ = song
            .set_midi_point(track, bar, 0.5, Some(&[on_one(Control(69, 2))]))
            .unwrap();
        let mut playback = Playback::default();
        let sent = |playback: &Playback| -> Vec<(Option<String>, usize)> {
            let midi = playback.midi_sequences().iter();
            midi.map(|(port, sequence)| {
                let events = sequence.events.iter();
                let sent = events.filter(|event| event.track == gscore_play::DEVICE_TRACK);
                (port.clone(), sent.count())
            })
            .collect()
        };
        playback.build_sequence(&song).unwrap();
        assert_eq!(sent(&playback), [], "no device is chosen");
        let device = "Amp".to_owned();
        let messages = vec![(0, 0, vec![on_one(Program(4))])];
        playback.set_device(&song, Some(device), messages).unwrap();
        playback.build_sequence(&song).unwrap();
        assert_eq!(sent(&playback), [(Some("Amp".to_owned()), 2)]);
        let primary = playback.primary_sequence().unwrap().events.iter();
        let mut primary = primary.filter(|event| event.track == gscore_play::DEVICE_TRACK);
        assert!(
            primary.next().is_none(),
            "the built-in sounds hear none of it"
        );
        let route = MidiOutRoute {
            port: Some("Amp".to_owned()),
            channel: None,
        };
        playback.set_midi_routes(&song, vec![(0, route)]).unwrap();
        playback
            .set_track_engines(&song, vec![(0, gscore_play::TrackEngine::MidiOut)])
            .unwrap();
        playback.build_sequence(&song).unwrap();
        assert_eq!(sent(&playback), [(Some("Amp".to_owned()), 2)]);
        // One sound heard alone: the song's changes are left out.
        playback.set_pinned_sounds(&song, vec![(0, 0)]).unwrap();
        playback.build_sequence(&song).unwrap();
        assert_eq!(sent(&playback), [(Some("Amp".to_owned()), 1)]);
    }

    #[test]
    fn only_offered_sample_rates_are_kept() {
        let mut playback = Playback::default();
        assert_eq!(playback.sample_rate(), None, "the device's own by default");
        playback.set_sample_rate(Some(96_000));
        assert_eq!(playback.sample_rate(), Some(96_000));
        playback.set_sample_rate(Some(12_345));
        assert_eq!(playback.sample_rate(), None, "an odd rate means automatic");
        assert_eq!(playback.audio_load(), None, "no synthesizer runs");
    }

    #[test]
    fn the_modelled_guitars_setting_chooses_the_engine_of_guitar_tracks() {
        let song = gscore_model::testing::song_with_notes(&[(
            1,
            &[gscore_model::testing::TestNote::new(3, 2)],
        )])
        .unwrap();
        let mut playback = Playback::default();
        let engine = |playback: &mut Playback| {
            playback.build_sequence(&song).unwrap().performance.tracks[0].engine
        };
        assert!(matches!(
            engine(&mut playback),
            gscore_play::TrackEngine::Modelled(_)
        ));
        playback.set_modelled_guitars(&song, false).unwrap();
        assert!(!playback.modelled_guitars());
        assert_eq!(engine(&mut playback), gscore_play::TrackEngine::SoundFont);
    }

    #[test]
    fn the_speed_is_clamped_and_kept_between_plays() {
        let mut playback = Playback::default();
        assert_eq!(playback.speed(), 1.0);
        playback.set_speed(0.7).unwrap();
        assert_eq!(playback.speed(), 0.7);
        playback.set_speed(0.1).unwrap();
        assert_eq!(playback.speed(), SPEED_RANGE.0);
        playback.set_speed(9.0).unwrap();
        assert_eq!(playback.speed(), SPEED_RANGE.1);
        playback.set_speed(f32::NAN).unwrap();
        assert_eq!(playback.speed(), 1.0);
    }

    #[test]
    fn the_speed_trainer_raises_the_speed_every_few_passes_up_to_its_target() {
        let mut playback = Playback::default();
        playback.set_speed(0.8).unwrap();
        playback.set_trainer(SpeedTrainer {
            enabled: true,
            every: 2,
            step: 5,
            target: 1.0,
        });
        assert!(!playback.trainer_pass().unwrap(), "the first pass waits");
        assert!(playback.trainer_pass().unwrap());
        assert!((playback.speed() - 0.85).abs() < 1e-6);
        while playback.speed() < 1.0 {
            let _ = playback.trainer_pass().unwrap();
        }
        assert!((playback.speed() - 1.0).abs() < 1e-6);
        assert!(!playback.trainer_pass().unwrap(), "the target is the top");
        assert_eq!(playback.speed(), 1.0);

        // A disabled trainer never changes the speed.
        playback.set_speed(0.6).unwrap();
        playback.set_trainer(SpeedTrainer {
            enabled: false,
            ..playback.trainer()
        });
        for _ in 0..10 {
            assert!(!playback.trainer_pass().unwrap());
        }
        assert!((playback.speed() - 0.6).abs() < 1e-6);
    }
}
