//! GuitarScore's own per-track state, kept in the song's free-text notes ("Notices" in
//! Guitar Pro) under a marked block.
//!
//! The block is the compact JSON of [`SongState`], deflated and base64-encoded, split into
//! short ASCII lines (see [`codec`]):
//!
//! ```text
//! ::GS1:1/2:8f3a1c02:eyJ0cmFja3MiOlt7InRyYWNrIjowLCJjb21wX3NlbmQiOjk2fV19
//! ::GS1:2/2:8f3a1c02:...
//! ```
//!
//! A line is plain ASCII on purpose: GP3-5 store notices in a single-byte code page, so
//! the state survives a round trip through Guitar Pro (which keeps the notes when it
//! saves) and through programs that never heard of it. Base64 also keeps every line under
//! the 255 bytes a GP3-5 notice can hold.
//!
//! The older one-line block `[GuitarScore 1]{json}[/GuitarScore]` is still read and is
//! replaced by the new form on save. Everything here is tolerant of hand-edited and
//! foreign files: a block that does not read completely is dropped as a whole, and a file
//! without one simply has no state. The user's own notes keep their order.

use gscore_model::{Song, TrackIndex};

use crate::codec;
use gscore_play::{Humanize, RecordedKit, StringKind, TrackEngine};
use serde::{Deserialize, Serialize};

use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting, DrumPart, default_drum_room};
use crate::highlights::{HighlightState, apply_highlights, clear_highlights};
use crate::lines::LinesState;
use crate::midi::{MidiState, apply_midi};
use crate::moved::{MovedState, PutBack, apply_moved, clear_moved};
use crate::playback::{MidiOutRoute, TrackDrumPart};
use crate::settings::{ChorusBus, CompressorBus, PresetTone, ReverbBus};

/// The old block's opening marker; the version follows, then `]` and the JSON.
const LEGACY_OPEN: &str = "[GuitarScore ";
/// The old block's closing marker.
const LEGACY_CLOSE: &str = "[/GuitarScore]";
/// The version of the old block written by earlier versions.
const LEGACY_VERSION: u8 = 1;

/// The message shown when a song's sound block cannot be decoded.
pub const UNREADABLE_MESSAGE: &str = "GuitarScore sound settings unreadable";

/// A sound block that is present in a song but cannot be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadableSoundSettings;

impl std::fmt::Display for UnreadableSoundSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(UNREADABLE_MESSAGE)
    }
}

impl std::error::Error for UnreadableSoundSettings {}

/// What GuitarScore keeps in a song's notes, per track. The block's marker carries the
/// version, so a future one can read this and newer forms apart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SongState {
    #[serde(default)]
    pub tracks: Vec<TrackState>,
    /// The song's own mixer buses. A bus the song does not set follows the program's
    /// settings; editing it in the mixer gives the song its own copy.
    #[serde(default, skip_serializing_if = "Buses::is_default")]
    pub buses: Buses,
    /// The song's score views (see [`gscore_model::ScoreView`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewState>,
    /// The linked recording/video and its sync points, serialized by `app::media`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    /// The marks moved by hand in the design mode.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<MovedState>,
    /// The layout arranger's rules (see [`gscore_model::LineRules`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<LinesState>,
    /// Where the song sends messages to the player's MIDI device.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi: Vec<MidiState>,
    /// The colors behind beats and notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<HighlightState>,
}

/// One score view in the block: its name, whether empty staves are hidden, and its tracks
/// in order, each recognised as the sound entries are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_empty: bool,
    pub tracks: Vec<ViewTrackState>,
}

/// One track of a view in the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewTrackState {
    /// The track in the song.
    pub track: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrackIdentity>,
    /// Its staves in the view, as the command language names them (`both`, `tab`, ...).
    pub staves: String,
}

impl ViewState {
    /// The views of `song` as the block keeps them.
    pub fn of_song(song: &Song) -> Vec<ViewState> {
        song.score_views()
            .into_iter()
            .map(|view| ViewState {
                name: view.name,
                hide_empty: view.hide_empty_staves,
                tracks: view
                    .tracks
                    .iter()
                    .map(|entry| ViewTrackState {
                        track: entry.track.get(),
                        identity: TrackIdentity::of(song, entry.track.get()),
                        staves: entry.staves.id().to_owned(),
                    })
                    .collect(),
            })
            .collect()
    }
}

/// The mixer's song-wide buses: the shared reverb and the parallel compressor. Each is
/// `None` when the song follows the program's settings for it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Buses {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverb: Option<ReverbBus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compressor: Option<CompressorBus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chorus: Option<ChorusBus>,
    /// The master's effect chain (after the tracks and buses), when the song has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub master: Option<ChainSetting>,
}

impl Buses {
    /// The buses the document keeps for `song` (a payload that does not read counts as
    /// none, so a damaged file never stops a song from opening).
    pub fn of_song(song: &Song) -> Self {
        song.sound_state()
            .and_then(|json| serde_json::from_str::<Buses>(json).ok())
            .map(Buses::sanitized)
            .unwrap_or_default()
    }

    /// A copy with values the rest of the program can rely on (a broken file may hold
    /// anything).
    fn sanitized(mut self) -> Self {
        self.reverb = self.reverb.map(ReverbBus::sanitized);
        self.compressor = self.compressor.map(CompressorBus::sanitized);
        self.chorus = self.chorus.map(ChorusBus::sanitized);
        self
    }

    /// The JSON the document keeps for these buses, or `None` when neither is the song's.
    pub fn json(&self) -> Option<String> {
        if *self == Buses::default() {
            return None;
        }
        serde_json::to_string(self).ok()
    }

    /// Whether the song follows the program's settings for both buses (nothing to keep).
    pub fn is_default(&self) -> bool {
        *self == Buses::default()
    }
}

/// One track's state in the block: its position and identity in the song, and the sound
/// settings GuitarScore adds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackState {
    /// The track in the song.
    pub track: usize,
    /// How the track was recognised when the block was written. `None` in a block from a
    /// version before this existed: then only the number can be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrackIdentity>,
    /// Its sound settings, flat in the entry (an old block stored `comp_send` and `tone`
    /// at this level, which is where they still read from).
    #[serde(flatten)]
    pub sound: TrackSound,
}

/// Everything GuitarScore knows about a track's sound that the Guitar Pro format has no
/// field for: what plays it, its tone and chain, its compressor send, the MIDI-out route.
///
/// The same JSON is kept on the track in the document (so track edits carry it) and in the
/// song's notes block (so it travels with the file).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackSound {
    /// Optional performer for the whole track, independent of sound changes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub performer: String,
    /// What plays it, when it is not the default for its preset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<SoundEngine>,
    /// The hardware synthesizer's port and channel, for a track played by MIDI out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_out: Option<MidiOutRoute>,
    /// The plugin instrument that plays it (M24): kept while another engine plays it, so
    /// switching back finds it again. Its settings blob is the plugin's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<Box<crate::chain_settings::PluginBlock>>,
    /// Its send into the mixer's compressor bus (0-127).
    #[serde(skip_serializing_if = "is_zero")]
    pub comp_send: u8,
    /// The tone it plays, when it is not the built-in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<PresetTone>,
    /// The parts of a drum kit the song gives a tone or mixing level of their own; a part
    /// missing here plays this machine's kit setting (or the built-in tone) at unity.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drum_parts: Vec<DrumPartSound>,
    /// What the track sounds like relative to what is written, in semitones (0 when it is
    /// not transposed). It changes playback only: the notes, the tablature and the score
    /// stay as they are.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub transpose: i32,
    /// Its input trim before the effect chain, in dB (unset: where its player starts, see
    /// [`crate::chain_settings::default_trim_db`]): how hard
    /// an amp or a compressor is driven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_db: Option<f32>,
    /// What a drum track is struck with, when it is not its General MIDI kit's own choice
    /// ([`RecordedKit::for_program`]): a recorded kit's id, or [`SOUNDFONT_KIT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_kit: Option<String>,
    /// How the hits of a recorded kit differ from the written ones.
    #[serde(
        rename = "drum_feel",
        default,
        skip_serializing_if = "is_as_written",
        with = "HumanizeState"
    )]
    pub humanize: Humanize,
    /// A drum kit's one shared room, when it is not the built-in short one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_room: Option<BlockSetting>,
    /// The kit's own send into that room (0-127, 0: dry).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drum_room_send: u8,
    /// What the player's MIDI device is sent when the song changes to this sound.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "crate::midi::write_messages",
        deserialize_with = "crate::midi::read_messages"
    )]
    pub midi: Vec<gscore_model::MidiMessage>,
    /// The settings of the track's further sounds (sound 1 is the track's own; each entry
    /// here is the next one). Their names, programs and RSE paths live on the track in the
    /// document; this is what plays them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sounds: Vec<SoundSettings>,
}

/// How a [`Humanize`] is written.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Humanize")]
struct HumanizeState {
    #[serde(default)]
    timing: u8,
    #[serde(default)]
    strength: u8,
    #[serde(default)]
    hands: u8,
}

/// Whether the drums are played exactly as written.
pub(crate) fn is_as_written(humanize: &Humanize) -> bool {
    *humanize == Humanize::default()
}

/// What a [`Humanize`] is called.
pub(crate) fn humanize_label(humanize: Humanize) -> String {
    if is_as_written(&humanize) {
        return "off".to_owned();
    }
    let Humanize {
        timing,
        strength,
        hands,
    } = humanize;
    format!("timing {timing} ms, strength {strength} %, hands {hands} %")
}

/// [`TrackSound::drum_kit`] of a track whose drums the SoundFont plays.
pub(crate) const SOUNDFONT_KIT: &str = "soundfont";

/// What a [`TrackSound::drum_kit`] is called.
pub(crate) fn drum_kit_label(id: Option<&str>) -> String {
    match id {
        None => "default".to_owned(),
        Some(SOUNDFONT_KIT) => "SoundFont".to_owned(),
        Some(id) => {
            RecordedKit::from_id(id).map_or_else(|| id.to_owned(), |kit| kit.name().to_owned())
        }
    }
}

/// Everything that plays one of a track's further sounds. The same fields as
/// [`TrackSound`] except the transposition, which is the track's, and the sound list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<SoundEngine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub midi_out: Option<MidiOutRoute>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<Box<crate::chain_settings::PluginBlock>>,
    #[serde(skip_serializing_if = "is_zero")]
    pub comp_send: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<PresetTone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drum_parts: Vec<DrumPartSound>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_kit: Option<String>,
    /// How the hits of a recorded kit differ from the written ones.
    #[serde(
        rename = "drum_feel",
        default,
        skip_serializing_if = "is_as_written",
        with = "HumanizeState"
    )]
    pub humanize: Humanize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drum_room: Option<BlockSetting>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub drum_room_send: u8,
    /// What the player's MIDI device is sent when the song changes to this sound.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "crate::midi::write_messages",
        deserialize_with = "crate::midi::read_messages"
    )]
    pub midi: Vec<gscore_model::MidiMessage>,
}

impl SoundSettings {
    /// The settings of `sound` as one of a track's further sounds.
    pub fn of(sound: &TrackSound) -> Self {
        SoundSettings {
            engine: sound.engine,
            midi_out: sound.midi_out.clone(),
            instrument: sound.instrument.clone(),
            comp_send: sound.comp_send,
            tone: sound.tone.clone(),
            drum_parts: sound.drum_parts.clone(),
            trim_db: sound.trim_db,
            drum_kit: sound.drum_kit.clone(),
            humanize: sound.humanize,
            drum_room: sound.drum_room.clone(),
            drum_room_send: sound.drum_room_send,
            midi: sound.midi.clone(),
        }
    }

    /// The sound these settings play (with the track's transposition and no further
    /// sounds).
    pub fn to_track_sound(&self) -> TrackSound {
        TrackSound {
            performer: String::new(),
            engine: self.engine,
            midi_out: self.midi_out.clone(),
            instrument: self.instrument.clone(),
            comp_send: self.comp_send,
            tone: self.tone.clone(),
            drum_parts: self.drum_parts.clone(),
            transpose: 0,
            trim_db: self.trim_db,
            drum_kit: self.drum_kit.clone(),
            humanize: self.humanize,
            drum_room: self.drum_room.clone(),
            drum_room_send: self.drum_room_send,
            midi: self.midi.clone(),
            sounds: Vec::new(),
        }
    }

    /// A copy with values the rest of the program can rely on.
    fn sanitized(mut self) -> Self {
        self.comp_send = self.comp_send.min(127);
        self.midi_out = self.midi_out.map(MidiOutRoute::sanitized);
        self.trim_db = self
            .trim_db
            .filter(|db| db.is_finite())
            .map(|db| db.clamp(-24.0, 24.0));
        if let Some(room) = &mut self.drum_room {
            if room.choice != BlockChoice::Reverb {
                *room = default_drum_room();
            }
            room.mix = 1.0;
        }
        self.drum_room_send = self.drum_room_send.min(127);
        self.humanize = self.humanize.sanitized();
        for part in &mut self.drum_parts {
            part.level = part.level.min(127);
        }
        self
    }
}

/// One drum part's own tone in a song: its chain and its mixing level in the drum track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumPartSound {
    /// The part's id (`kick`, `snare`, `hi_hat`, `toms`, `cymbals`, `percussion`).
    pub part: String,
    /// Its blocks and knobs.
    #[serde(default)]
    pub chain: ChainSetting,
    /// Its mixing level (0-127, 127 unity).
    #[serde(default = "unity_level", skip_serializing_if = "is_unity")]
    pub level: u8,
    /// Its pan inside the kit (0 left, 64 centre, 127 right).
    #[serde(default = "centre_pan", skip_serializing_if = "is_centre")]
    pub pan: u8,
    /// Whether the part is muted inside the kit.
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Its send into the kit's one short room (0-127, 0: dry).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub room: u8,
    /// Whether the part is soloed inside the kit.
    #[serde(default, skip_serializing_if = "is_false")]
    pub soloed: bool,
}

/// `true` for `false`, so a default flag is not written.
fn is_false(value: &bool) -> bool {
    !*value
}

/// The level of a part the song's payload leaves out.
fn unity_level() -> u8 {
    127
}

/// The pan of a part the song's payload leaves out: the middle.
fn centre_pan() -> u8 {
    64
}

/// `true` for the middle, so a default pan is not written.
fn is_centre(pan: &u8) -> bool {
    *pan == 64
}

/// `true` for the unity level, so a default number is not written.
fn is_unity(level: &u8) -> bool {
    *level == 127
}

impl DrumPartSound {
    /// The state of `part` as playback has it: its chain, level, pan, mute and solo.
    pub fn of(part: &TrackDrumPart) -> Self {
        DrumPartSound {
            part: part.part.id().to_owned(),
            chain: part.chain.clone(),
            level: part.level.min(127),
            pan: part.pan.min(127),
            muted: part.muted,
            soloed: part.soloed,
            room: part.room.min(127),
        }
    }

    /// The part it is for (an unknown id from a newer version is ignored).
    pub fn part(&self) -> Option<DrumPart> {
        DrumPart::from_id(&self.part)
    }

    /// The part as playback takes it.
    pub fn track_part(&self) -> Option<TrackDrumPart> {
        Some(TrackDrumPart {
            part: self.part()?,
            chain: self.chain.clone(),
            level: self.level.min(127),
            pan: self.pan.min(127),
            muted: self.muted,
            soloed: self.soloed,
            room: self.room.min(127),
        })
    }
}

/// `true` for 0, so a default number is not written.
/// Serde helper: `true` for 0, so a default setting is left out of the JSON.
fn is_zero_i32(value: &i32) -> bool {
    *value == 0
}

fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// What plays a track, as the block writes it: a plain word, not an enum's variant name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundEngine {
    /// The General MIDI path (a SoundFont or a MIDI device).
    SoundFont,
    /// Modelled nylon-string guitar.
    Nylon,
    /// Modelled steel-string guitar.
    Steel,
    /// Modelled electric guitar.
    Electric,
    /// Modelled bass.
    Bass,
    /// A hardware synthesizer on a MIDI output port.
    MidiOut,
    /// A plugin instrument (M24, desktop): [`TrackSound::instrument`].
    Plugin,
}

impl SoundEngine {
    /// The block's word for `engine`.
    pub fn of(engine: TrackEngine) -> Self {
        match engine {
            TrackEngine::SoundFont => SoundEngine::SoundFont,
            TrackEngine::MidiOut => SoundEngine::MidiOut,
            TrackEngine::Plugin => SoundEngine::Plugin,
            TrackEngine::Modelled(StringKind::Nylon) => SoundEngine::Nylon,
            TrackEngine::Modelled(StringKind::Steel) => SoundEngine::Steel,
            TrackEngine::Modelled(StringKind::Electric) => SoundEngine::Electric,
            TrackEngine::Modelled(StringKind::Bass) => SoundEngine::Bass,
        }
    }

    /// The playback engine this word means.
    pub fn engine(self) -> TrackEngine {
        match self {
            SoundEngine::SoundFont => TrackEngine::SoundFont,
            SoundEngine::MidiOut => TrackEngine::MidiOut,
            SoundEngine::Plugin => TrackEngine::Plugin,
            SoundEngine::Nylon => TrackEngine::Modelled(StringKind::Nylon),
            SoundEngine::Steel => TrackEngine::Modelled(StringKind::Steel),
            SoundEngine::Electric => TrackEngine::Modelled(StringKind::Electric),
            SoundEngine::Bass => TrackEngine::Modelled(StringKind::Bass),
        }
    }

    /// How the engine reads to a person in the diff and the sound text.
    pub fn label(self) -> &'static str {
        match self {
            SoundEngine::SoundFont => "SoundFont",
            SoundEngine::Nylon => "Nylon",
            SoundEngine::Steel => "Steel",
            SoundEngine::Electric => "Electric",
            SoundEngine::Bass => "Bass",
            SoundEngine::MidiOut => "MIDI out",
            SoundEngine::Plugin => "Plugin",
        }
    }
}

impl TrackSound {
    /// Maximum length of the performer name in Unicode characters.
    pub const MAX_PERFORMER_CHARS: usize = 80;

    /// One track's state, from the document (a payload that does not read counts as none,
    /// so a damaged file never stops a song from opening).
    pub fn of_song(song: &Song, track: usize) -> Self {
        let mut state = song
            .track(TrackIndex::new(track))
            .and_then(|view| view.sound_state())
            .and_then(|json| serde_json::from_str::<TrackSound>(json).ok())
            .map(TrackSound::sanitized)
            .unwrap_or_default();
        // The transposition itself lives in the document (playback reads it there); the
        // payload keeps it so it travels with the file.
        state.transpose = song
            .track(TrackIndex::new(track))
            .map_or(0, |view| view.transposition());
        // A GP7 file's sounds that the block has no settings for keep their defaults.
        let count = song.sound_count(TrackIndex::new(track));
        if count > 1 {
            state
                .sounds
                .resize(count.saturating_sub(1), SoundSettings::default());
        } else {
            state.sounds.clear();
        }
        state
    }

    /// A copy of one of the track's sounds: sound 0 is its own, further ones come from the
    /// sound list. `None` when the song has no such sound.
    pub fn sound(&self, index: usize) -> Option<TrackSound> {
        if index == 0 {
            let mut sound = self.clone();
            sound.sounds = Vec::new();
            return Some(sound);
        }
        Some(self.sounds.get(index.saturating_sub(1))?.to_track_sound())
    }

    /// The state with its sounds in `order` (their old indices; one missing is dropped):
    /// what a sound moved or deleted leaves. The track's own settings that belong to no
    /// sound (transposition and performer) stay.
    pub fn reordered(&self, order: &[usize]) -> TrackSound {
        let sounds: Vec<TrackSound> = order
            .iter()
            .filter_map(|&index| self.sound(index))
            .collect();
        let mut out = self.clone();
        out.sounds.clear();
        for (index, sound) in sounds.iter().enumerate() {
            out.set_sound(index, sound);
        }
        out.transpose = self.transpose;
        out
    }

    /// Replaces the settings of one of the track's sounds (see [`Self::sound`]).
    pub fn set_sound(&mut self, index: usize, sound: &TrackSound) {
        if index == 0 {
            self.engine = sound.engine;
            self.midi_out.clone_from(&sound.midi_out);
            self.instrument.clone_from(&sound.instrument);
            self.comp_send = sound.comp_send;
            self.tone.clone_from(&sound.tone);
            self.drum_parts.clone_from(&sound.drum_parts);
            self.transpose = sound.transpose;
            self.trim_db = sound.trim_db;
            self.drum_kit.clone_from(&sound.drum_kit);
            self.humanize = sound.humanize;
            self.drum_room.clone_from(&sound.drum_room);
            self.drum_room_send = sound.drum_room_send;
            self.midi.clone_from(&sound.midi);
            return;
        }
        let settings = SoundSettings::of(sound);
        let at = index.saturating_sub(1);
        if let Some(slot) = self.sounds.get_mut(at) {
            *slot = settings;
        } else if at == self.sounds.len() {
            self.sounds.push(settings);
        }
    }

    /// The number of sounds the song gives this track's state (at least one).
    pub fn sound_count(&self) -> usize {
        self.sounds.len().saturating_add(1)
    }

    /// A copy with values the rest of the program can rely on (a broken file may hold
    /// anything).
    fn sanitized(mut self) -> Self {
        self.performer = self
            .performer
            .chars()
            .filter(|c| !c.is_control())
            .take(Self::MAX_PERFORMER_CHARS)
            .collect();
        self.comp_send = self.comp_send.min(127);
        self.midi_out = self.midi_out.map(MidiOutRoute::sanitized);
        self.transpose = self
            .transpose
            .clamp(-gscore_model::MAX_TRANSPOSE, gscore_model::MAX_TRANSPOSE);
        // A broken value falls back to where the track's player starts.
        self.trim_db = self
            .trim_db
            .filter(|db| db.is_finite())
            .map(|db| db.clamp(-24.0, 24.0));
        // A kit's room is a reverb, always all wet (the sends decide how much reaches it).
        if let Some(room) = &mut self.drum_room {
            if room.choice != BlockChoice::Reverb {
                *room = default_drum_room();
            }
            room.mix = 1.0;
        }
        self.drum_room_send = self.drum_room_send.min(127);
        self.humanize = self.humanize.sanitized();
        for part in &mut self.drum_parts {
            part.level = part.level.min(127);
        }
        for sound in &mut self.sounds {
            *sound = std::mem::take(sound).sanitized();
        }
        self
    }

    /// The JSON the document keeps for this state, or `None` when it is all defaults.
    pub fn json(&self) -> Option<String> {
        if *self == TrackSound::default() {
            return None;
        }
        serde_json::to_string(self).ok()
    }

    /// The recorded kit a drum track with this sound plays, `program` being its General
    /// MIDI kit; `None`: the SoundFont's drums. A kit only a newer version knows is not
    /// played, but kept. A song with a mix of its own and no kit named was mixed on the
    /// SoundFont, before there were recorded kits.
    pub fn recorded_kit(&self, program: u8) -> Option<RecordedKit> {
        match self.drum_kit.as_deref() {
            Some(SOUNDFONT_KIT) => None,
            Some(id) if RecordedKit::from_id(id).is_some() => RecordedKit::from_id(id),
            None if self.has_drum_mix() => None,
            _ => RecordedKit::for_program(program),
        }
    }

    /// Whether every setting is at its default (nothing to keep).
    pub fn is_default(&self) -> bool {
        *self == TrackSound::default()
    }
}

/// How the block recognises a track after someone reordered or deleted tracks in another
/// program and kept the notes: its name and instrument.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrackIdentity {
    /// The track's name.
    #[serde(default)]
    pub name: String,
    /// Its General MIDI program (0-127).
    #[serde(default)]
    pub program: u8,
    /// Whether it is a drum kit.
    #[serde(default)]
    pub drums: bool,
}

impl TrackIdentity {
    /// The identity of track `track` of `song`, or `None` if the song has no such track.
    pub fn of(song: &Song, track: usize) -> Option<Self> {
        let index = TrackIndex::new(track);
        let view = song.track(index)?;
        let sound = song.track_sound(index)?;
        Some(TrackIdentity {
            name: view.name().to_owned(),
            program: sound.program,
            drums: sound.percussion,
        })
    }

    /// Whether `track` (a track of the song as it is now) is the one this identity was
    /// written for. Names are also compared as GP3-5 keep them: a save to those formats
    /// cuts a long name and replaces characters their code page lacks, and the track is
    /// still the same.
    fn fits(&self, track: &TrackIdentity) -> bool {
        self.program == track.program
            && self.drums == track.drums
            && (self.name == track.name
                || gscore_model::track_name_in_binary_formats(&self.name)
                    == gscore_model::track_name_in_binary_formats(&track.name))
    }
}

impl SongState {
    /// The state of `track`, if the song has one.
    pub fn track(&self, track: usize) -> Option<&TrackState> {
        self.tracks.iter().find(|state| state.track == track)
    }

    /// The song's decoded sound block, read-only and without any app settings.
    ///
    /// A block in the song's notes (the current `::GS1:` form or the old
    /// `[GuitarScore 1]` form) is decoded and normalised to the song's tracks. A song the
    /// app has opened carries the same state on its tracks and song instead (the notes
    /// block was taken out): it is read from there. A block that is present but cannot be
    /// read returns [`UnreadableSoundSettings`] rather than a silently empty state.
    pub fn of_song(song: &Song) -> Result<Option<Self>, UnreadableSoundSettings> {
        let (_, state, had_block) = split_checked(song.notes().map(str::to_owned));
        if had_block {
            let Some(state) = state else {
                return Err(UnreadableSoundSettings);
            };
            return Ok(Some(state.normalized_from_block(song)));
        }
        state_from_document(song)
    }

    /// The state with its track entries resolved to `song`'s tracks and its sound values
    /// in safe ranges, as the app would read them after applying the block.
    fn normalized_from_block(self, song: &Song) -> Self {
        let tracks: Vec<TrackState> = self
            .resolve(song)
            .into_iter()
            .map(|(track, entry)| {
                let mut entry = entry.clone();
                entry.track = track;
                let mut sound = entry.sound.sanitized();
                let count = song.sound_count(TrackIndex::new(track));
                if count > 1 {
                    sound
                        .sounds
                        .resize(count.saturating_sub(1), SoundSettings::default());
                } else {
                    sound.sounds.clear();
                }
                entry.sound = sound;
                entry
            })
            .collect();
        SongState {
            tracks,
            buses: self.buses.sanitized(),
            views: self.views,
            media: self.media,
            moved: self.moved,
            lines: self.lines,
            midi: self.midi,
            highlights: self.highlights,
        }
    }

    /// `state` with the marks moved by hand, or `None` when there is nothing at all.
    pub fn with_moved(state: Option<Self>, moved: Vec<MovedState>) -> Option<Self> {
        if state.is_none() && moved.is_empty() {
            return None;
        }
        Some(SongState {
            moved,
            ..state.unwrap_or_default()
        })
    }

    /// `state` with the rules of the song's lines, or `None` when there is nothing at all.
    pub fn with_lines(state: Option<Self>, lines: Option<LinesState>) -> Option<Self> {
        if state.is_none() && lines.is_none() {
            return None;
        }
        Some(SongState {
            lines,
            ..state.unwrap_or_default()
        })
    }

    /// `state` with the highlights, or `None` when there is nothing at all.
    pub fn with_highlights(state: Option<Self>, highlights: Vec<HighlightState>) -> Option<Self> {
        if state.is_none() && highlights.is_empty() {
            return None;
        }
        Some(SongState {
            highlights,
            ..state.unwrap_or_default()
        })
    }

    /// `state` with the messages for the MIDI device, or `None` when there is nothing at all.
    pub fn with_midi(state: Option<Self>, midi: Vec<MidiState>) -> Option<Self> {
        if state.is_none() && midi.is_empty() {
            return None;
        }
        Some(SongState {
            midi,
            ..state.unwrap_or_default()
        })
    }

    /// The state of `tracks`, `buses`, `views` and linked `media`, or `None` when empty.
    pub fn new(
        tracks: Vec<TrackState>,
        buses: Buses,
        views: Vec<ViewState>,
        media: Option<String>,
    ) -> Option<Self> {
        let tracks: Vec<TrackState> = tracks
            .into_iter()
            .filter(|track| !track.sound.is_default())
            .collect();
        (!tracks.is_empty() || !buses.is_default() || !views.is_empty() || media.is_some())
            .then_some(SongState {
                tracks,
                buses,
                views,
                media,
                moved: Vec::new(),
                lines: None,
                midi: Vec::new(),
                highlights: Vec::new(),
            })
    }

    /// Writes the state into `song`: each track's entry on the track it belongs to (see
    /// [`Self::resolve`]) and the buses on the song. Called once when a song opens, before
    /// it can be edited. Returns the moved marks that could not keep their place.
    pub fn apply_to_song(&self, song: &mut Song) -> PutBack {
        for (track, state) in self.resolve(song) {
            let at = TrackIndex::new(track);
            let _ = song.set_track_sound_state(at, state.sound.json());
            // The transposition travels in the block but is applied to the document, where
            // playback reads it (switched on, so the song plays as it was saved).
            if state.sound.transpose != 0 {
                let _ = song.transpose_track_to(at, state.sound.transpose);
            }
        }
        if let Some(json) = self.buses.json() {
            let _ = song.set_sound_state(Some(json));
        }
        if let Some(media) = &self.media {
            let _ = song.set_media_state(Some(media.clone()));
        }
        self.apply_views(song);
        if let Some(lines) = &self.lines {
            lines.apply(song);
        }
        apply_midi(&self.midi, song);
        let mut back = apply_moved(&self.moved, song);
        back.highlights = apply_highlights(&self.highlights, song);
        back
    }

    /// The block's score views with each track on the one of `song` it belongs to (as
    /// [`Self::resolve`] finds them). A track that is not found is left out, and a view left
    /// with none.
    pub(crate) fn views_in(&self, song: &Song) -> Vec<ViewState> {
        let tracks: Vec<TrackIdentity> = (0..song.track_count())
            .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
            .collect();
        let found = |state: &ViewState| {
            let entries: Vec<(usize, Option<&TrackIdentity>)> = state
                .tracks
                .iter()
                .map(|entry| (entry.track, entry.identity.as_ref()))
                .collect();
            let tracks = match_tracks(&entries, &tracks)
                .into_iter()
                .zip(&state.tracks)
                .filter_map(|(track, entry)| {
                    Some(ViewTrackState {
                        track: track?,
                        ..entry.clone()
                    })
                })
                .collect();
            ViewState {
                tracks,
                ..state.clone()
            }
        };
        self.views
            .iter()
            .map(found)
            .filter(|view| !view.tracks.is_empty())
            .collect()
    }

    /// Gives `song` the block's score views. One the song refuses (a name given twice in a
    /// hand-edited block) is skipped.
    fn apply_views(&self, song: &mut Song) {
        let mut views: Vec<gscore_model::ScoreView> = Vec::new();
        for state in self.views_in(song) {
            let tracks = state
                .tracks
                .iter()
                .map(|entry| gscore_model::ViewTrack {
                    track: TrackIndex::new(entry.track),
                    staves: gscore_model::TrackStaves::from_id(&entry.staves).unwrap_or_default(),
                })
                .collect();
            let candidate = gscore_model::ScoreView {
                name: state.name,
                tracks,
                hide_empty_staves: state.hide_empty,
            };
            let mut with = views.clone();
            with.push(candidate.clone());
            if song.set_score_views(&with).is_ok() {
                views.push(candidate);
            }
        }
        let _ = song.set_score_views(&views);
    }

    /// The entries with the track of `song` each belongs to, in the block's order.
    ///
    /// An entry goes to the track with its number when that is still the same track;
    /// otherwise to the one remaining track with the same name and instrument; otherwise
    /// it is dropped rather than applied to the wrong track. A block written before
    /// identities existed can only rely on the number.
    pub fn resolve<'a>(&'a self, song: &Song) -> Vec<(usize, &'a TrackState)> {
        // Every track of the song, so a missing one can never shift the indices.
        let tracks: Vec<TrackIdentity> = (0..song.track_count())
            .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
            .collect();
        self.resolve_in(&tracks)
    }

    /// [`Self::resolve`] with the tracks given as identities (what the matching sees).
    fn resolve_in<'a>(&'a self, tracks: &[TrackIdentity]) -> Vec<(usize, &'a TrackState)> {
        let entries: Vec<(usize, Option<&TrackIdentity>)> = self
            .tracks
            .iter()
            .map(|state| (state.track, state.identity.as_ref()))
            .collect();
        match_tracks(&entries, tracks)
            .into_iter()
            .zip(self.tracks.iter())
            .filter_map(|(track, state)| track.map(|track| (track, state)))
            .collect()
    }
}

/// The sound state a song opened by the app keeps on its tracks, song, views and media.
fn state_from_document(song: &Song) -> Result<Option<SongState>, UnreadableSoundSettings> {
    let mut tracks = Vec::new();
    for index in 0..song.track_count() {
        let at = TrackIndex::new(index);
        let Some(view) = song.track(at) else {
            continue;
        };
        let mut sound = match view.sound_state() {
            Some(json) => serde_json::from_str::<TrackSound>(json)
                .map_err(|_| UnreadableSoundSettings)?
                .sanitized(),
            None => TrackSound::default(),
        };
        sound.transpose = view.transposition();
        let count = song.sound_count(at);
        if count > 1 {
            sound
                .sounds
                .resize(count.saturating_sub(1), SoundSettings::default());
        } else {
            sound.sounds.clear();
        }
        if !sound.is_default() {
            tracks.push(TrackState {
                track: index,
                identity: TrackIdentity::of(song, index),
                sound,
            });
        }
    }
    let buses = match song.sound_state() {
        Some(json) => serde_json::from_str::<Buses>(json)
            .map_err(|_| UnreadableSoundSettings)?
            .sanitized(),
        None => Buses::default(),
    };
    let state = SongState::new(
        tracks,
        buses,
        ViewState::of_song(song),
        song.media_state().map(str::to_owned),
    );
    let state = SongState::with_moved(state, MovedState::of_song(song));
    let state = SongState::with_lines(state, LinesState::of_song(song));
    let state = SongState::with_midi(state, MidiState::of_song(song));
    Ok(SongState::with_highlights(
        state,
        HighlightState::of_song(song),
    ))
}

/// The track of the song (as `tracks`, their identities now) each entry belongs to: an
/// entry `(number, identity)` goes to the track with its number when that is still the same
/// track; otherwise to the one remaining track with the same name and instrument; otherwise
/// to none rather than to the wrong track. An entry without an identity (a block from
/// before identities existed) can only rely on the number. Each track takes one entry.
pub(crate) fn match_tracks(
    entries: &[(usize, Option<&TrackIdentity>)],
    tracks: &[TrackIdentity],
) -> Vec<Option<usize>> {
    let mut taken = vec![false; tracks.len()];
    let mut matched: Vec<Option<usize>> = vec![None; entries.len()];

    // First by number, so two reordered tracks cannot take each other's place.
    for (entry_index, &(number, identity)) in entries.iter().enumerate() {
        let fits = match identity {
            Some(identity) => tracks.get(number).is_some_and(|track| identity.fits(track)),
            None => tracks.get(number).is_some(),
        };
        if !fits || taken.get(number).copied().unwrap_or(true) {
            continue;
        }
        if let Some(slot) = taken.get_mut(number) {
            *slot = true;
        }
        if let Some(slot) = matched.get_mut(entry_index) {
            *slot = Some(number);
        }
    }

    // Then by the one remaining track with the same name and instrument.
    for (entry_index, &(_, identity)) in entries.iter().enumerate() {
        if matched.get(entry_index).is_some_and(Option::is_some) {
            continue;
        }
        let Some(identity) = identity else {
            continue;
        };
        let mut found = None;
        let mut found_count = 0_usize;
        for (track, candidate) in tracks.iter().enumerate() {
            if taken.get(track).copied().unwrap_or(true) || !identity.fits(candidate) {
                continue;
            }
            found_count = found_count.saturating_add(1);
            found = Some(track);
        }
        // None or several: dropping the entry beats applying it to the wrong track.
        if found_count != 1 {
            continue;
        }
        if let Some(track) = found {
            if let Some(slot) = taken.get_mut(track) {
                *slot = true;
            }
            if let Some(slot) = matched.get_mut(entry_index) {
                *slot = Some(track);
            }
        }
    }
    matched
}

/// The notes a song is saved with: the user's own, and our block when there is state.
/// An older block is replaced, wherever it sits.
pub fn encode(notes: impl IntoIterator<Item = String>, state: Option<&SongState>) -> Vec<String> {
    encode_checked(notes, state).0
}

/// The notes a share link carries: the user's own and the state as one plain line
/// ([`codec::encode_plain`]), which the link compresses better than the saved form.
pub fn encode_for_link(
    notes: impl IntoIterator<Item = String>,
    state: Option<&SongState>,
) -> Vec<String> {
    let mut notes: Vec<String> = notes.into_iter().filter(|note| !is_ours(note)).collect();
    let line = state
        .and_then(|state| serde_json::to_vec(state).ok())
        .and_then(|json| codec::encode_plain(&json));
    match line {
        Some(line) => {
            notes.push(line);
            notes
        }
        // A state the plain form cannot hold goes in the saved form.
        None => encode(notes, state),
    }
}

/// As [`encode`], and whether the state had to be left out (too large to store): a save
/// must say so rather than lose the tones and plugin settings without a word.
pub fn encode_checked(
    notes: impl IntoIterator<Item = String>,
    state: Option<&SongState>,
) -> (Vec<String>, bool) {
    encode_within(notes, state, usize::MAX)
}

/// As [`encode_checked`], with at most `max_payload` deflated bytes of state.
fn encode_within(
    notes: impl IntoIterator<Item = String>,
    state: Option<&SongState>,
    max_payload: usize,
) -> (Vec<String>, bool) {
    let mut notes: Vec<String> = notes.into_iter().filter(|note| !is_ours(note)).collect();
    let Some(state) = state else {
        return (notes, false);
    };
    match serde_json::to_vec(state)
        .ok()
        .and_then(|json| codec::encode_within(&json, max_payload))
    {
        Some(lines) => {
            notes.extend(lines);
            (notes, false)
        }
        None => (notes, true),
    }
}

/// `song`, read from a file or merged, with the state in its notes also on its tracks and
/// the song, where playback reads it. The notes keep it: a comparison or merge reads it
/// there and is saved with it.
pub fn with_state_applied(mut song: Song) -> Song {
    if !song.notes().any(is_state_line) {
        return song;
    }
    // What the notes do not say is not the song's (a merge took the other side).
    for track in 0..song.track_count() {
        let _ = song.set_track_sound_state(TrackIndex::new(track), None);
    }
    let _ = song.set_sound_state(None);
    let _ = song.set_media_state(None);
    let _ = song.set_score_views(&[]);
    clear_moved(&mut song);
    song.clear_line_rules();
    song.clear_midi_points();
    clear_highlights(&mut song);
    if let Ok(Some(state)) = SongState::of_song(&song) {
        state.apply_to_song(&mut song);
    }
    song
}

/// `song`, just read from a file, to be edited: its state is on its tracks, where edits
/// carry it along, and no longer in its notes. A state that does not read stays there. What
/// is edited is saved with [`for_saving`].
pub fn for_editing(song: Song) -> Song {
    if SongState::of_song(&song).is_err() {
        return song;
    }
    let song = with_state_applied(song);
    let (notes, _) = split(song.notes().map(str::to_owned));
    song.with_notes(notes)
}

/// `song` as it is saved, its state in its notes again (Guitar Pro has no place for it),
/// and whether the state had to be left out as too large.
pub fn for_saving(song: Song) -> (Song, bool) {
    if song.notes().any(is_state_line) {
        return (song, false);
    }
    let state = SongState::of_song(&song).ok().flatten();
    let (notes, dropped) = encode_checked(song.notes().map(str::to_owned), state.as_ref());
    (song.with_notes(notes), dropped)
}

/// The user's notes and the state, from a song's notes. A block that cannot be read is
/// dropped (it is ours, not the user's text).
pub fn split(notes: impl IntoIterator<Item = String>) -> (Vec<String>, Option<SongState>) {
    let (kept, state, _) = split_checked(notes);
    (kept, state)
}

/// As [`split`], also saying whether any block of ours (current or legacy) was present,
/// so the decoder can tell "no block" from "a block that does not read".
fn split_checked(
    notes: impl IntoIterator<Item = String>,
) -> (Vec<String>, Option<SongState>, bool) {
    let mut kept = Vec::new();
    let mut ours = Vec::new();
    let mut legacy = None;
    let mut had_block = false;
    for note in notes {
        if codec::is_ours(&note) {
            had_block = true;
            ours.push(note);
        } else if is_legacy(&note) {
            had_block = true;
            // Two old blocks: the first one wins (the second is dropped either way).
            if legacy.is_none() {
                legacy = Some(note);
            }
        } else {
            kept.push(note);
        }
    }
    // A new block is authoritative when present: if it is broken, the song has no state
    // rather than a stale one from an old block that was left next to it.
    let state = if ours.is_empty() {
        legacy.as_deref().and_then(parse_legacy)
    } else {
        codec::decode(ours.iter().map(String::as_str))
            .and_then(|json| serde_json::from_slice(&json).ok())
    };
    (kept, state, had_block)
}

/// Whether `note` is ours: a line of the current block (any version) or an old block.
fn is_ours(note: &str) -> bool {
    codec::is_ours(note) || is_legacy(note)
}

/// Whether a notes line is part of GuitarScore's own stored sound block (current or old
/// form). Used when another tool merges the user's notes separately from the sound state.
pub fn is_state_line(note: &str) -> bool {
    is_ours(note)
}

impl SongState {
    /// Whether the state holds nothing worth storing (all tracks default, buses default,
    /// no views or media).
    pub fn is_empty(&self) -> bool {
        self.tracks.iter().all(|track| track.sound.is_default())
            && self.buses.is_default()
            && self.views.is_empty()
            && self.media.is_none()
            && self.moved.is_empty()
            && self.lines.is_none()
            && self.midi.is_empty()
            && self.highlights.is_empty()
    }
}

/// Whether `note` is the old one-line block.
fn is_legacy(note: &str) -> bool {
    note.trim_start().starts_with(LEGACY_OPEN) && note.trim_end().ends_with(LEGACY_CLOSE)
}

/// The state in an old block line, if it reads.
fn parse_legacy(note: &str) -> Option<SongState> {
    let note = note.trim();
    let rest = note.strip_prefix(LEGACY_OPEN)?;
    // The version and its `]`, then the JSON up to the closing marker.
    let (version, rest) = rest.split_once(']')?;
    if version.trim().parse::<u8>().ok()? > LEGACY_VERSION {
        return None;
    }
    let json = rest.strip_suffix(LEGACY_CLOSE)?;
    serde_json::from_str(json).ok()
}

/// The decoded sound block as stable, sorted `key = value` lines per track, with the
/// song's buses, master chain and score views after the tracks. A block that does not
/// read is reported as [`UNREADABLE_MESSAGE`]. Used by `gscore-cli diff-text`.
pub fn sound_text(song: &Song) -> Vec<String> {
    let state = match SongState::of_song(song) {
        Ok(Some(state)) => state,
        Ok(None) => return Vec::new(),
        Err(_) => return vec![UNREADABLE_MESSAGE.to_owned()],
    };
    let mut lines = Vec::new();
    for entry in &state.tracks {
        let prefix = format!("track {}", entry.track);
        if let Some(identity) = &entry.identity
            && !identity.name.is_empty()
        {
            lines.push(format!("{prefix} name = {}", identity.name));
        }
        push_track_sound_lines(&prefix, &entry.sound, &mut lines);
    }
    push_buses_lines(&state.buses, &mut lines);
    for (index, view) in state.views.iter().enumerate() {
        let prefix = format!("view {index}");
        lines.push(format!("{prefix} name = {}", view.name));
        lines.push(format!(
            "{prefix} hide empty = {}",
            crate::describe::flag(view.hide_empty)
        ));
        let mut view_tracks: Vec<usize> = (0..view.tracks.len()).collect();
        view_tracks.sort_by_key(|&i| view.tracks.get(i).map_or(usize::MAX, |track| track.track));
        for i in view_tracks {
            if let Some(track) = view.tracks.get(i) {
                let track_prefix = format!("{prefix} track {}", track.track);
                if let Some(identity) = &track.identity
                    && !identity.name.is_empty()
                {
                    lines.push(format!("{track_prefix} name = {}", identity.name));
                }
                lines.push(format!("{track_prefix} staves = {}", track.staves));
            }
        }
    }
    lines.sort();
    lines
}

fn push_preset_tone_lines(prefix: &str, tone: &PresetTone, lines: &mut Vec<String>) {
    lines.push(format!("{prefix} tone = {}", tone.kind));
    let kind = crate::settings::kind_from_id(&tone.kind);
    let sound = match kind {
        Some(kind) => tone.sound.for_kind(kind),
        None => tone.sound,
    };
    for (key, value) in crate::describe::string_sound_entries(&sound) {
        lines.push(format!("{prefix} string {key} = {value}"));
    }
    crate::describe::chain_lines(&format!("{prefix} chain"), &tone.chain, lines);
}

fn push_sound_settings_lines(prefix: &str, sound: &SoundSettings, lines: &mut Vec<String>) {
    if let Some(engine) = sound.engine {
        lines.push(format!("{prefix} engine = {}", engine.label()));
    }
    if let Some(route) = &sound.midi_out {
        lines.push(format!("{prefix} midi out = {}", route.label()));
    }
    if let Some(plugin) = &sound.instrument {
        for (key, value) in crate::describe::plugin_entries(plugin) {
            lines.push(format!("{prefix} {key} = {value}"));
        }
    }
    lines.push(format!("{prefix} compressor send = {}", sound.comp_send));
    if let Some(tone) = &sound.tone {
        push_preset_tone_lines(prefix, tone, lines);
    }
    if !sound.drum_parts.is_empty() {
        for part in &sound.drum_parts {
            lines.push(format!("{prefix} drum part {} = set", part.part));
        }
    }
    if let Some(trim) = sound.trim_db {
        lines.push(format!(
            "{prefix} input trim = {}",
            crate::describe::with_unit(trim, crate::describe::Unit::Db)
        ));
    }
    if sound.drum_kit.is_some() {
        let kit = drum_kit_label(sound.drum_kit.as_deref());
        lines.push(format!("{prefix} recorded drums = {kit}"));
    }
    if !is_as_written(&sound.humanize) {
        lines.push(format!(
            "{prefix} humanize = {}",
            humanize_label(sound.humanize)
        ));
    }
    if let Some(room) = &sound.drum_room {
        crate::describe::block_lines(&format!("{prefix} drum room"), room, lines);
    }
    lines.push(format!(
        "{prefix} drum room send = {}",
        sound.drum_room_send
    ));
}

fn push_track_sound_lines(prefix: &str, sound: &TrackSound, lines: &mut Vec<String>) {
    if !sound.performer.is_empty() {
        lines.push(format!("{prefix} played by = {}", sound.performer));
    }
    let engine = sound.engine.unwrap_or(SoundEngine::SoundFont);
    lines.push(format!("{prefix} engine = {}", engine.label()));
    if let Some(route) = &sound.midi_out {
        lines.push(format!("{prefix} midi out = {}", route.label()));
    }
    if let Some(instrument) = &sound.instrument {
        for (key, value) in crate::describe::plugin_entries(instrument) {
            lines.push(format!("{prefix} instrument {key} = {value}"));
        }
    }
    lines.push(format!("{prefix} compressor send = {}", sound.comp_send));
    if let Some(tone) = &sound.tone {
        push_preset_tone_lines(prefix, tone, lines);
    } else {
        lines.push(format!("{prefix} tone = default"));
    }
    lines.push(format!("{prefix} transpose = {}", sound.transpose));
    if let Some(trim) = sound.trim_db {
        lines.push(format!(
            "{prefix} input trim = {}",
            crate::describe::with_unit(trim, crate::describe::Unit::Db)
        ));
    }
    if sound.drum_kit.is_some() {
        let kit = drum_kit_label(sound.drum_kit.as_deref());
        lines.push(format!("{prefix} recorded drums = {kit}"));
    }
    if !is_as_written(&sound.humanize) {
        lines.push(format!(
            "{prefix} humanize = {}",
            humanize_label(sound.humanize)
        ));
    }
    if let Some(room) = &sound.drum_room {
        crate::describe::block_lines(&format!("{prefix} drum room"), room, lines);
    }
    lines.push(format!(
        "{prefix} drum room send = {}",
        sound.drum_room_send
    ));
    let mut parts: Vec<(&str, &DrumPartSound)> = sound
        .drum_parts
        .iter()
        .map(|part| (part.part.as_str(), part))
        .collect();
    parts.sort_by(|a, b| a.0.cmp(b.0));
    for (id, part) in parts {
        let part_prefix = format!("{prefix} drum part {id}");
        lines.push(format!("{part_prefix} level = {}", part.level));
        lines.push(format!("{part_prefix} pan = {}", part.pan));
        lines.push(format!(
            "{part_prefix} muted = {}",
            crate::describe::flag(part.muted)
        ));
        lines.push(format!(
            "{part_prefix} soloed = {}",
            crate::describe::flag(part.soloed)
        ));
        lines.push(format!("{part_prefix} room = {}", part.room));
        crate::describe::chain_lines(&format!("{part_prefix} chain"), &part.chain, lines);
    }
    for (index, extra) in sound.sounds.iter().enumerate() {
        let sound_number = index.saturating_add(2);
        push_sound_settings_lines(&format!("{prefix} sound {sound_number}"), extra, lines);
    }
}

fn push_buses_lines(buses: &Buses, lines: &mut Vec<String>) {
    if let Some(reverb) = &buses.reverb {
        lines.push(format!("buses reverb level = {}", reverb.level));
        lines.push(format!(
            "buses reverb muted = {}",
            crate::describe::flag(reverb.muted)
        ));
        crate::describe::block_lines("buses reverb block", &reverb.block, lines);
    }
    if let Some(compressor) = &buses.compressor {
        lines.push(format!("buses compressor level = {}", compressor.level));
        lines.push(format!(
            "buses compressor muted = {}",
            crate::describe::flag(compressor.muted)
        ));
        crate::describe::block_lines("buses compressor block", &compressor.block, lines);
    }
    if let Some(chorus) = &buses.chorus {
        lines.push(format!("buses chorus level = {}", chorus.level));
        lines.push(format!(
            "buses chorus muted = {}",
            crate::describe::flag(chorus.muted)
        ));
        crate::describe::block_lines("buses chorus block", &chorus.block, lines);
    }
    if let Some(master) = &buses.master {
        crate::describe::chain_lines("buses master chain", master, lines);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::chain_settings::{
        BlockChoice, BlockSetting, ChainSetting, DrumPart, Tone, default_drum_part_chain,
    };
    use crate::settings::StringSound;
    use gscore_play::StringKind;

    #[test]
    fn a_plugin_instrument_is_kept_with_the_track_and_old_tracks_load_without_one() {
        let sound = TrackSound {
            engine: Some(SoundEngine::Plugin),
            instrument: Some(Box::new(crate::chain_settings::PluginBlock {
                library: std::path::PathBuf::from("/plugins/Synth.clap"),
                id: "com.example.synth".into(),
                name: "Synth".into(),
                vendor: "Example".into(),
                state: "AAEC".into(),
                values: vec![(3, 0.25)],
            })),
            ..TrackSound::default()
        };
        let json = serde_json::to_string(&sound).unwrap();
        assert!(json.contains("\"engine\":\"plugin\""), "{json}");
        let back: TrackSound = serde_json::from_str(&json).unwrap();
        assert_eq!(back, sound);
        assert_eq!(SoundEngine::Plugin.engine(), TrackEngine::Plugin);
        assert_eq!(SoundEngine::of(TrackEngine::Plugin), SoundEngine::Plugin);
        // A track saved before plugin instruments has none.
        let old: TrackSound = serde_json::from_str(r#"{"engine":"sound_font"}"#).unwrap();
        assert_eq!(old.instrument, None);
    }

    /// The state of `tracks`, with no song-wide buses (most tests).
    fn state_of(tracks: Vec<TrackState>) -> Option<SongState> {
        SongState::new(tracks, Buses::default(), Vec::new(), None)
    }

    fn tone() -> PresetTone {
        PresetTone::of(
            27,
            &Tone {
                kind: StringKind::Steel,
                sound: StringSound::from(crate::settings::default_string_model(StringKind::Steel)),
                chain: ChainSetting {
                    blocks: [
                        BlockSetting::of(BlockChoice::Compressor),
                        BlockSetting::default(),
                        BlockSetting::default(),
                        BlockSetting::default(),
                        BlockSetting::default(),
                    ],
                    output_db: 0.0,
                    lowest: None,
                },
            },
        )
    }

    /// `count` tracks whose tones carry a distinct, barely compressible IR path, so the
    /// state needs more than one line.
    fn long_state(count: usize) -> SongState {
        let tracks = (0..count)
            .map(|index| {
                let mut tone = tone();
                let mut cabinet = BlockSetting::of(BlockChoice::Cabinet);
                cabinet.file = Some(std::path::PathBuf::from(format!(
                    "/impulse responses/{index}/{:x}{index}/cabinet-{index}.wav",
                    index.wrapping_mul(2_654_435_761)
                )));
                tone.chain.blocks[0] = cabinet;
                TrackState {
                    track: index,
                    identity: None,
                    sound: TrackSound {
                        comp_send: u8::try_from(index % 128).unwrap_or(0),
                        tone: Some(tone),
                        ..TrackSound::default()
                    },
                }
            })
            .collect();
        SongState::new(tracks, Buses::default(), Vec::new(), None).expect("tracks have state")
    }

    /// A song of named guitar tracks.
    fn named_song(names: &[&str]) -> Song {
        let tunings = vec![gscore_model::testing::GUITAR_6; names.len()];
        let mut song = gscore_model::testing::song(&tunings, 1).expect("a song");
        for (index, name) in names.iter().enumerate() {
            let _ = song
                .rename_track(TrackIndex::new(index), name)
                .expect("renamed");
        }
        song
    }

    #[test]
    fn score_views_travel_in_the_block_and_find_their_tracks_after_a_reorder() {
        use gscore_model::{ScoreView, TrackStaves, ViewTrack};
        let mut song = named_song(&["Violin", "Viola", "Bass", "Drums"]);
        let views = vec![
            ScoreView {
                name: "Strings".to_owned(),
                tracks: vec![
                    ViewTrack {
                        track: TrackIndex::new(2),
                        staves: TrackStaves::NOTATION_ONLY,
                    },
                    ViewTrack {
                        track: TrackIndex::new(0),
                        staves: TrackStaves::NOTATION_AND_TAB,
                    },
                ],
                hide_empty_staves: true,
            },
            ScoreView {
                name: "Kit".to_owned(),
                tracks: vec![ViewTrack {
                    track: TrackIndex::new(3),
                    staves: TrackStaves::TAB_ONLY,
                }],
                hide_empty_staves: false,
            },
        ];
        let _ = song.set_score_views(&views).expect("views");
        let state = SongState::new(
            Vec::new(),
            Buses::default(),
            ViewState::of_song(&song),
            None,
        )
        .expect("the views are kept");
        let notes = encode(Vec::new(), Some(&state));
        let (_, back) = split(notes);
        let back = back.expect("the state is read");
        assert_eq!(back, state);

        // Opened as it was: the same views.
        let mut same = named_song(&["Violin", "Viola", "Bass", "Drums"]);
        back.apply_to_song(&mut same);
        assert_eq!(same.score_views(), views);

        // Someone moved the drums to the top in Guitar Pro: the views follow by name.
        let mut moved = named_song(&["Drums", "Violin", "Viola", "Bass"]);
        back.apply_to_song(&mut moved);
        let tracks: Vec<Vec<usize>> = moved
            .score_views()
            .iter()
            .map(|view| view.tracks.iter().map(|entry| entry.track.get()).collect())
            .collect();
        assert_eq!(tracks, [vec![3, 1], vec![0]]);

        // A track that is gone leaves its view; a view left empty is dropped.
        let mut fewer = named_song(&["Violin", "Viola", "Bass"]);
        back.apply_to_song(&mut fewer);
        let names: Vec<String> = fewer.score_views().into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["Strings"]);
    }

    #[test]
    fn a_songs_state_round_trips_in_its_notes() {
        let state = state_of(vec![
            TrackState {
                track: 0,
                identity: None,
                sound: TrackSound {
                    comp_send: 96,
                    tone: None,
                    ..TrackSound::default()
                },
            },
            TrackState {
                track: 2,
                identity: None,
                sound: TrackSound {
                    comp_send: 0,
                    tone: Some(tone()),
                    ..TrackSound::default()
                },
            },
            // Nothing to keep: dropped.
            TrackState {
                track: 3,
                identity: None,
                sound: TrackSound {
                    comp_send: 0,
                    tone: None,
                    ..TrackSound::default()
                },
            },
        ])
        .expect("two tracks have state");
        let notes = encode(
            vec!["A song by the band".to_owned(), "Tune down".to_owned()],
            Some(&state),
        );
        assert_eq!(notes[0], "A song by the band");
        assert_eq!(notes[1], "Tune down");
        assert!(notes.len() > 2, "the state is kept");
        for line in &notes[2..] {
            assert!(line.starts_with("::GS1:"), "{line}");
            assert!(line.is_ascii() && line.len() <= 200, "{}", line.len());
        }
        let (kept, back) = split(notes.clone());
        assert_eq!(kept, vec!["A song by the band", "Tune down"]);
        let back = back.expect("the state is read");
        assert_eq!(back, state);
        assert_eq!(back.track(0).map(|track| track.sound.comp_send), Some(96));
        assert_eq!(
            back.track(2).and_then(|track| track.sound.tone.clone()),
            Some(tone())
        );
        // Saving again replaces the block instead of piling up.
        let again = encode(kept, Some(&state));
        assert_eq!(again, notes);
        // Without state the notes are just the user's.
        assert_eq!(encode(again.clone(), None).len(), 2);
    }

    #[test]
    fn the_songs_buses_travel_in_the_block() {
        let reverb = ReverbBus {
            level: 96,
            muted: true,
            ..ReverbBus::default()
        }
        .sanitized();
        let compressor = CompressorBus {
            level: 64,
            muted: true,
            ..CompressorBus::default()
        }
        .sanitized();
        let mut master = ChainSetting::default();
        master.blocks[0] = BlockSetting::of(BlockChoice::Eq);
        let buses = Buses {
            reverb: Some(reverb.clone()),
            compressor: Some(compressor.clone()),
            chorus: Some(ChorusBus::default()),
            master: Some(master),
        };
        let state = SongState::new(Vec::new(), buses.clone(), Vec::new(), None)
            .expect("the buses are kept");
        let notes = encode([], Some(&state));
        assert!(!notes.is_empty());
        let (kept, back) = split(notes);
        assert!(kept.is_empty());
        let back = back.expect("the state is read");
        assert_eq!(back.buses, buses);

        // Only the bus the song sets is kept.
        let only = Buses {
            reverb: Some(reverb),
            compressor: None,
            chorus: None,
            master: None,
        };
        let state =
            SongState::new(Vec::new(), only.clone(), Vec::new(), None).expect("the reverb is kept");
        assert_eq!(state.buses, only);

        // Applying the state gives the song its own buses (the model's payload).
        let mut song = Song::default();
        assert_eq!(Buses::of_song(&song), Buses::default());
        state.apply_to_song(&mut song);
        assert_eq!(Buses::of_song(&song), only);

        // Buses alone are enough for a state; when everything is default there is none.
        assert!(SongState::new(Vec::new(), Buses::default(), Vec::new(), None).is_none());
    }

    #[test]
    fn linked_media_travels_in_the_block() {
        let payload = r#"{"source":"recording.wav","volume":0.8,"points":[{"measure":0,"beat":0,"media_micros":12000000}]}"#;
        let state = SongState::new(
            Vec::new(),
            Buses::default(),
            Vec::new(),
            Some(payload.to_owned()),
        )
        .expect("media alone is a state");
        let notes = encode(Vec::new(), Some(&state));
        let (_, back) = split(notes);
        let back = back.expect("the media state reads");
        assert_eq!(back.media.as_deref(), Some(payload));

        let mut song = Song::default();
        back.apply_to_song(&mut song);
        assert_eq!(song.media_state(), Some(payload));
    }

    #[test]
    fn a_drum_track_keeps_its_kit_only_when_it_is_not_its_programs_own() {
        let mut sound = TrackSound::default();
        assert_eq!(sound.recorded_kit(0), Some(RecordedKit::Muldjord));
        assert_eq!(sound.recorded_kit(32), Some(RecordedKit::Virtuosity));
        assert_eq!(sound.recorded_kit(25), None, "a TR-808 stays one");
        for program in [0, 25, 32] {
            for kit in [
                None,
                Some(RecordedKit::Muldjord),
                Some(RecordedKit::Virtuosity),
            ] {
                sound.drum_kit = Some(kit.map_or(SOUNDFONT_KIT, RecordedKit::id).to_owned());
                assert_eq!(sound.recorded_kit(program), kit);
                let further = SoundSettings::of(&sound).to_track_sound();
                assert_eq!(further.recorded_kit(program), kit);
            }
        }
        sound.drum_kit = Some("a newer kit".to_owned());
        assert_eq!(sound.recorded_kit(0), Some(RecordedKit::Muldjord));
        let json = sound.json().unwrap();
        assert_eq!(serde_json::from_str::<TrackSound>(&json).unwrap(), sound);
    }

    #[test]
    fn a_tracks_drum_parts_travel_in_the_block() {
        let mut chain = default_drum_part_chain(DrumPart::Kick);
        if let Some(block) = chain.blocks.first_mut() {
            *block = BlockSetting::of(BlockChoice::Eq);
            block.low_cut = 45.0;
        }
        let sound = TrackSound {
            drum_parts: vec![
                DrumPartSound::of(&TrackDrumPart {
                    part: DrumPart::Kick,
                    chain: chain.clone(),
                    level: 96,
                    pan: 30,
                    muted: false,
                    soloed: false,
                    room: 40,
                }),
                DrumPartSound::of(&TrackDrumPart {
                    part: DrumPart::Snare,
                    chain: default_drum_part_chain(DrumPart::Snare),
                    level: 127,
                    pan: 64,
                    muted: true,
                    soloed: false,
                    room: 0,
                }),
            ],
            ..TrackSound::default()
        };
        let state = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound,
        }])
        .expect("the drum parts are state");
        let notes = encode([], Some(&state));
        let (kept, back) = split(notes);
        assert!(kept.is_empty());
        let back = back.expect("the state is read");
        let part = back
            .track(0)
            .and_then(|track| track.sound.drum_parts.first())
            .cloned()
            .expect("the kick");
        assert_eq!(part.part(), Some(DrumPart::Kick));
        assert_eq!((part.level, part.pan), (96, 30));
        assert_eq!(part.chain, chain);
        // A part at the unity level in the middle writes no level or pan, and comes back
        // at unity in the middle (older blocks have no pan either).
        let text = serde_json::to_string(&state.tracks).unwrap_or_default();
        assert_eq!(text.matches("\"pan\"").count(), 1, "{text}");
        let snare = back
            .track(0)
            .and_then(|track| track.sound.drum_parts.get(1))
            .cloned()
            .expect("the snare");
        assert_eq!((snare.level, snare.pan), (127, 64));
        assert_eq!(back, state);
    }

    #[test]
    fn the_block_survives_every_format_we_write() {
        use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};

        // A state long enough for several lines, with a non-ASCII tone name, and the
        // user's own (ASCII) notes around it.
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let mut state = long_state(60);
        if let Some(track) = state.tracks.first_mut()
            && let Some(tone) = &mut track.sound.tone
        {
            tone.kind = "Grüße & Saiten".to_owned();
        }
        let user = vec!["A song by the band".to_owned(), "Tune down".to_owned()];
        let song = song.with_notes(encode(user.clone(), Some(&state)));
        for format in [
            FileFormat::Gp,
            FileFormat::Gpx,
            FileFormat::Gp5,
            FileFormat::Gp4,
            FileFormat::Gp3,
        ] {
            let bytes = export_to_bytes(&song, format).expect("the song is written");
            let reread = import_guitar_pro_from_bytes(&bytes)
                .expect("the song is read back")
                .song;
            let (kept, back) = split(reread.notes().map(str::to_owned));
            assert_eq!(kept, user, "{format:?} lost the user's notes");
            assert_eq!(back, Some(state.clone()), "{format:?} lost the block");
        }
    }

    #[test]
    fn a_state_too_large_to_store_is_reported_not_dropped_silently() {
        // Review A-1: the block was left out and the save said nothing.
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let state = SongState::new(
            vec![TrackState {
                track: 0,
                identity: TrackIdentity::of(&song, 0),
                sound: TrackSound {
                    instrument: Some(Box::new(crate::chain_settings::PluginBlock {
                        name: "Synth".into(),
                        ..crate::chain_settings::PluginBlock::default()
                    })),
                    ..TrackSound::default()
                },
            }],
            Buses::default(),
            Vec::new(),
            None,
        )
        .expect("a state");
        let user = vec!["My own note".to_owned()];
        let (notes, dropped) = encode_within(user.clone(), Some(&state), usize::MAX);
        assert!(!dropped);
        assert!(notes.len() > 1);
        // Room for no state at all: the user's notes stay, and the caller is told.
        let (notes, dropped) = encode_within(user.clone(), Some(&state), 1);
        assert!(dropped);
        assert_eq!(notes, user);
        // No state is nothing to drop.
        assert_eq!(encode_checked(user.clone(), None), (user, false));
    }

    #[test]
    fn a_plugins_large_settings_survive_every_format_we_write() {
        use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};

        // Groove Agent saved 570 kB of settings (2026-12-02): the block took more lines
        // than it was allowed, and the state was not saved at all. Settings barely
        // compress: these do not.
        let mut seed = 0x9E37_79B9_u32;
        let settings: Vec<u8> = (0..600_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed.to_le_bytes()[0]
            })
            .collect();
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let state = SongState::new(
            vec![TrackState {
                track: 0,
                identity: TrackIdentity::of(&song, 0),
                sound: TrackSound {
                    instrument: Some(Box::new(crate::chain_settings::PluginBlock {
                        name: "Groove Agent".into(),
                        state: crate::base64::encode(&settings),
                        ..crate::chain_settings::PluginBlock::default()
                    })),
                    ..TrackSound::default()
                },
            }],
            Buses::default(),
            Vec::new(),
            None,
        )
        .expect("a state");
        let song = song.with_notes(encode(Vec::new(), Some(&state)));
        for format in [
            FileFormat::Gp,
            FileFormat::Gpx,
            FileFormat::Gp5,
            FileFormat::Gp4,
            FileFormat::Gp3,
        ] {
            let bytes = export_to_bytes(&song, format).expect("written");
            let reread = import_guitar_pro_from_bytes(&bytes).expect("read").song;
            let (_, back) = split(reread.notes().map(str::to_owned));
            let back = back.unwrap_or_else(|| panic!("{format:?} lost the block"));
            let kept = back
                .tracks
                .first()
                .and_then(|track| track.sound.instrument.as_ref());
            assert_eq!(
                kept.map(|plugin| plugin.state_bytes()),
                Some(settings.clone()),
                "{format:?} kept the plugin's settings"
            );
        }
    }

    #[test]
    fn a_track_keeps_its_state_when_an_older_format_cuts_or_recodes_its_name() {
        use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};

        // GP3-5 cut a name to 40 bytes and keep only what Windows-1252 can hold; the
        // entry must still find its track after such a save.
        for name in [
            "Lead guitar, verse and chorus, double-tracked",
            "Гитара",
            "Gitarre ä",
        ] {
            let mut song =
                gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("song");
            let _ = song
                .rename_track(TrackIndex::new(0), name)
                .expect("renamed");
            let state = SongState::new(
                vec![TrackState {
                    track: 0,
                    identity: TrackIdentity::of(&song, 0),
                    sound: TrackSound {
                        comp_send: 90,
                        ..TrackSound::default()
                    },
                }],
                Buses::default(),
                Vec::new(),
                None,
            )
            .expect("a state");
            let song = song.with_notes(encode(Vec::new(), Some(&state)));
            for format in [
                FileFormat::Gp,
                FileFormat::Gpx,
                FileFormat::Gp5,
                FileFormat::Gp4,
                FileFormat::Gp3,
            ] {
                let bytes = export_to_bytes(&song, format).expect("written");
                let reread = import_guitar_pro_from_bytes(&bytes).expect("read").song;
                let (_, back) = split(reread.notes().map(str::to_owned));
                let back = back.expect("the block reads");
                let resolved: Vec<usize> = back
                    .resolve(&reread)
                    .into_iter()
                    .map(|(track, _)| track)
                    .collect();
                assert_eq!(resolved, vec![0], "{name:?} through {format:?}");
            }
        }
        // A different name still does not fit, however it is stored.
        let written = identity("Lead guitar, verse and chorus, double-tracked", 27, false);
        assert!(!written.fits(&identity("Rhythm", 27, false)));
        assert!(written.fits(&identity(
            "Lead guitar, verse and chorus, double-tr",
            27,
            false
        )));
        assert!(!written.fits(&identity(
            "Lead guitar, verse and chorus, double-tr",
            33,
            false
        )));
    }

    #[test]
    fn a_block_from_before_the_sound_record_still_reads() {
        // The first form of the compact block kept `comp_send` and `tone` at the entry's
        // own level; the flat sound record still reads them there.
        let json = format!(
            r#"{{"tracks":[{{"track":1,"comp_send":42,"tone":{}}}]}}"#,
            serde_json::to_string(&tone()).expect("a tone")
        );
        let notes = codec::encode(json.as_bytes()).expect("a block");
        let (kept, state) = split(notes);
        assert!(kept.is_empty());
        let state = state.expect("the old form is read");
        let track = state.track(1).expect("the track");
        assert_eq!(track.sound.comp_send, 42);
        assert_eq!(track.sound.tone, Some(tone()));
        assert!(track.identity.is_none());
    }

    #[test]
    fn a_long_state_uses_several_short_ascii_lines_after_the_users_notes() {
        let state = long_state(60);
        let notes = encode(
            vec!["First note".to_owned(), "Second note".to_owned()],
            Some(&state),
        );
        assert_eq!(notes[0], "First note");
        assert_eq!(notes[1], "Second note");
        let block = &notes[2..];
        assert!(block.len() > 1, "{} lines", block.len());
        for line in block {
            assert!(line.starts_with("::GS1:"), "{line}");
            assert!(line.is_ascii(), "base64 keeps the line ASCII");
            assert!(line.len() <= 200, "{} chars", line.len());
        }
        // Every line names the same part count and checksum.
        let header = |line: &str| {
            let rest = line.strip_prefix("::GS1:").unwrap();
            let (part_count, rest) = rest.split_once(':').unwrap();
            let (_part, _count) = part_count.split_once('/').unwrap();
            let (crc, _chunk) = rest.split_once(':').unwrap();
            crc.to_owned()
        };
        let first = header(&block[0]);
        assert!(block.iter().all(|line| header(line) == first));
        let (kept, back) = split(notes);
        assert_eq!(kept.len(), 2);
        assert_eq!(back, Some(state));
    }

    #[test]
    fn a_foreign_or_broken_block_does_not_lose_the_users_notes() {
        // No block at all: every line is the user's.
        let (kept, state) = split(vec!["Just notes".to_owned()]);
        assert_eq!(kept, vec!["Just notes"]);
        assert!(state.is_none());

        let state = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound: TrackSound {
                comp_send: 1,
                tone: None,
                ..TrackSound::default()
            },
        }])
        .unwrap();
        let good = encode([], Some(&state));

        // A block from a future version, a wrong checksum, a broken body and a missing
        // line: dropped as a whole, the user's notes kept.
        let mut cases: Vec<Vec<String>> = Vec::new();
        cases.push(
            good.iter()
                .map(|line| line.replace("::GS1:", "::GS9:"))
                .collect(),
        );
        {
            let mut edited = good.clone();
            let line = edited.first_mut().unwrap();
            let last = line.pop().unwrap();
            line.push(if last == 'A' { 'B' } else { 'A' });
            cases.push(edited);
        }
        // A part number outside the count.
        cases.push(
            good.iter()
                .map(|line| line.replacen(":1/", ":0/", 1))
                .collect(),
        );
        if good.len() > 1 {
            cases.push(good.iter().skip(1).cloned().collect());
        }
        for block in cases {
            let mut notes = vec!["Just notes".to_owned()];
            notes.extend(block);
            let (kept, state) = split(notes);
            assert_eq!(kept, vec!["Just notes"]);
            assert!(state.is_none());
        }

        // A line that only looks like one (no closing marker) is the user's text: kept.
        let (kept, state) = split(vec!["[GuitarScore".to_owned()]);
        assert_eq!(kept, vec!["[GuitarScore"]);
        assert!(state.is_none());
        // A user note that merely starts with `::GS` is ours by convention.
        let (kept, state) = split(vec!["::GS is how we store state".to_owned()]);
        assert!(kept.is_empty());
        assert!(state.is_none());

        // Two blocks would double every part, which is as unreadable as a broken line:
        // no state is applied rather than one of them at random.
        let one = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound: TrackSound {
                comp_send: 1,
                tone: None,
                ..TrackSound::default()
            },
        }])
        .unwrap();
        let two = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound: TrackSound {
                comp_send: 2,
                tone: None,
                ..TrackSound::default()
            },
        }])
        .unwrap();
        let notes = [encode([], Some(&one)), encode([], Some(&two))].concat();
        let (kept, state) = split(notes);
        assert!(kept.is_empty());
        assert!(state.is_none());
    }

    #[test]
    fn non_ascii_state_travels_as_ascii_lines() {
        // A tone name with an umlaut would be mangled in a GP3-5 code page; base64 keeps
        // it intact.
        let mut named = tone();
        named.kind = "Grüße & Saiten".to_owned();
        let state = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound: TrackSound {
                comp_send: 0,
                tone: Some(named.clone()),
                ..TrackSound::default()
            },
        }])
        .unwrap();
        let notes = encode(["Notizen für die Band".to_owned()], Some(&state));
        assert_eq!(notes[0], "Notizen für die Band");
        for line in &notes[1..] {
            assert!(line.is_ascii(), "{line}");
        }
        let (kept, back) = split(notes);
        assert_eq!(kept, vec!["Notizen für die Band"]);
        assert_eq!(
            back.and_then(|state| state.tracks.first().cloned())
                .and_then(|track| track.sound.tone),
            Some(named)
        );
    }

    #[test]
    fn the_old_block_is_still_read_and_replaced_on_save() {
        let state = state_of(vec![TrackState {
            track: 0,
            identity: None,
            sound: TrackSound {
                comp_send: 96,
                tone: None,
                ..TrackSound::default()
            },
        }])
        .unwrap();
        let json = serde_json::to_string(&state).unwrap();
        let old = format!("{LEGACY_OPEN}{LEGACY_VERSION}]{json}{LEGACY_CLOSE}");
        let notes = vec!["A song by the band".to_owned(), old];
        let (kept, back) = split(notes);
        assert_eq!(kept, vec!["A song by the band"]);
        assert_eq!(back, Some(state.clone()));
        // Saving replaces it with the new form.
        let saved = encode(kept, back.as_ref());
        assert_eq!(saved.len(), 2);
        assert!(saved[1].starts_with("::GS1:"), "{}", saved[1]);
        assert!(!saved.iter().any(|note| is_legacy(note)));
        // An old block from the future is dropped like any unreadable one.
        let future = format!("{LEGACY_OPEN}9]{{}}{LEGACY_CLOSE}");
        let (kept, back) = split(vec!["Just notes".to_owned(), future]);
        assert_eq!(kept, vec!["Just notes"]);
        assert!(back.is_none());
    }

    /// A track as the matching sees it: name, GM program, drum or not.
    fn identity(name: &str, program: u8, drums: bool) -> TrackIdentity {
        TrackIdentity {
            name: name.to_owned(),
            program,
            drums,
        }
    }

    fn entry(track: usize, comp_send: u8, identity: Option<TrackIdentity>) -> TrackState {
        TrackState {
            track,
            identity,
            sound: TrackSound {
                comp_send,
                ..TrackSound::default()
            },
        }
    }

    /// The track each entry went to.
    fn resolved(state: &SongState, tracks: &[TrackIdentity]) -> Vec<(usize, u8)> {
        state
            .resolve_in(tracks)
            .into_iter()
            .map(|(track, state)| (track, state.sound.comp_send))
            .collect()
    }

    #[test]
    fn entries_follow_their_track_when_the_order_changed() {
        let guitar = identity("Guitar", 25, false);
        let bass = identity("Bass", 33, false);
        let state = state_of(vec![
            entry(0, 10, Some(guitar.clone())),
            entry(1, 20, Some(bass.clone())),
        ])
        .unwrap();
        // Unchanged: by number.
        assert_eq!(
            resolved(&state, &[guitar.clone(), bass.clone()]),
            [(0, 10), (1, 20)]
        );

        // The guitar moved down: each keeps its own settings.
        assert_eq!(
            resolved(&state, &[bass.clone(), guitar.clone()]),
            [(1, 10), (0, 20)]
        );

        // A track inserted in between shifts both.
        assert_eq!(
            resolved(
                &state,
                &[identity("Drums", 0, true), guitar.clone(), bass.clone()]
            ),
            [(1, 10), (2, 20)]
        );
    }

    #[test]
    fn an_entry_dropped_or_changed_in_guitar_pro_is_not_applied_to_the_wrong_track() {
        let guitar = identity("Guitar", 25, false);

        // The guitar was deleted and the piano moved into its place: the entry is dropped.
        let state = state_of(vec![entry(0, 10, Some(guitar.clone()))]).unwrap();
        assert!(resolved(&state, &[identity("Piano", 0, false)]).is_empty());

        // The instrument changed after we saved (same name, now a piano): a guitar tone
        // must not land on a piano.
        assert!(resolved(&state, &[identity("Guitar", 0, false)]).is_empty());
        assert!(resolved(&state, &[identity("Guitar", 25, true)]).is_empty());

        // The number's track is a different one, but the guitar is still there under
        // another number: it is found by name and instrument.
        let tracks = [identity("Piano", 0, false), guitar.clone()];
        assert_eq!(resolved(&state, &tracks), [(1, 10)]);

        // Two tracks named like it and the number no longer pointing at either: no way
        // to tell, so the entry is dropped. (When the number still fits, it wins.)
        let moved = state_of(vec![entry(5, 10, Some(guitar.clone()))]).unwrap();
        let tracks = [guitar.clone(), guitar.clone()];
        assert!(resolved(&moved, &tracks).is_empty());
        assert_eq!(
            resolved(&state, &[guitar.clone(), guitar]),
            [(0, 10)],
            "the number still points at a track with that identity"
        );
    }

    #[test]
    fn a_block_from_before_identities_keeps_going_by_number() {
        let state = state_of(vec![entry(1, 40, None)]).unwrap();
        // Same number: applied as before.
        assert_eq!(
            resolved(&state, &[identity("A", 0, false), identity("B", 30, false)]),
            [(1, 40)]
        );
        // Gone: dropped (there is nothing to match it by).
        assert!(resolved(&state, &[identity("A", 0, false)]).is_empty());
    }

    #[test]
    fn two_entries_never_land_on_the_same_track() {
        // A hand-edited block with the same number twice: the first one wins.
        let guitar = identity("Guitar", 25, false);
        let state = state_of(vec![
            entry(0, 10, Some(guitar.clone())),
            entry(0, 20, Some(guitar.clone())),
        ])
        .unwrap();
        assert_eq!(resolved(&state, &[guitar]), [(0, 10)]);
    }

    #[test]
    fn an_identity_survives_the_block() {
        let state = state_of(vec![entry(
            0,
            5,
            Some(TrackIdentity {
                name: "Grüße & Saiten".to_owned(),
                program: 30,
                drums: false,
            }),
        )])
        .unwrap();
        let notes = encode([], Some(&state));
        let (_, back) = split(notes);
        assert_eq!(back, Some(state));
    }

    /// The encoded `::GS1:` block for a fixed state: locks the JSON field order, defaults
    /// and codec byte for byte for files and share links written before task B2.
    #[test]
    fn the_encoded_block_is_byte_for_byte_unchanged() {
        let state = SongState {
            tracks: vec![TrackState {
                track: 0,
                identity: Some(TrackIdentity {
                    name: "Lead".to_owned(),
                    program: 27,
                    drums: false,
                }),
                sound: TrackSound {
                    engine: Some(SoundEngine::Nylon),
                    comp_send: 96,
                    transpose: -2,
                    ..TrackSound::default()
                },
            }],
            buses: Buses {
                reverb: Some(ReverbBus {
                    level: 100,
                    ..ReverbBus::default()
                }),
                ..Buses::default()
            },
            views: Vec::new(),
            media: None,
            moved: Vec::new(),
            lines: None,
            midi: Vec::new(),
            highlights: Vec::new(),
        };
        let notes = encode(["A note".to_owned()], Some(&state));
        assert_eq!(notes[0], "A note");
        assert_eq!(
            &notes[1..],
            &[
                "::GS1:1/5:2d765fe2:eJxdVFlu4zAMvYu+3cJx6gT1GeYGRWHIFm0L1eJIcjqZIHcfkl7iNkAQ8fGR4vKiu0hBtl9RVB/3+SiqPBNagUs63UR1F05aEJX4A1KJTIzB90FaURXnTKgwWQztpInwyAS4XjviupvxDsmtt2MdwSlRvZ8yyu/i6CNSXorHZyaaKUKkOwJcI".to_owned(),
                "::GS1:2/5:2d765fe2:TR0MngyojrkWIWdEqglPZKNp+ruoh28bumaJSoTnTZou8kYpN1GGeMWZfVf7Oi1yEQvtatVQxbmNv67bqeEN5VsD7ofZuCc54x8a5UG9NM56n9Age/YM7QS51ISPAaoFRiyjxxjvZqMTBq7R3aJbGlH7Xqy3vBSnNCW87p00YbJtYOgaeorLH".to_owned(),
                "::GS1:3/5:2d765fe2:EN98BHq5UyK54CNE/Du/XIsXXCJtIP5EvT8IXHQc3pVwdmIQ9TtRun9ByNTAl1UFsu4JjhmA3ICAwc59nwYgM1isk7P4V12TgAWp/oIK2Q0VanbR8MpSFAHLxRfOnLoaCcKIbfKQmaq0HMxkO+YEtFCMopeQThUjfSqboLcEEpHwqq8o1rLUr".to_owned(),
                "::GS1:4/5:2d765fe2:+OfFWP59UkgNSybf77ggX9p7zc0brOrAfrR0jDnLEIj5YTHEA01F9YMzzh2U1uzAQlRvmLnlvpw1RMJIujjQHFlQdb64VVQoTrIjzFCWAdsxyYZSXMkt4BjoA1cz/49djSbJP8HvgJ+azZ7/cGUaJWW/8UmW5h5YyWTTjgGFh6+VtQzbSeYP2".to_owned(),
                "::GS1:5/5:2d765fe2:NSGxM9L1u9iifGJLNCtixfbhSG1lg89MogeAXgS8xUw9LZMegAd+/gPOvIfC".to_owned(),
            ]
        );
        let (kept, back) = split(notes);
        assert_eq!(kept, vec!["A note"]);
        assert_eq!(back, Some(state));
    }

    fn sound_song(state: &SongState) -> Song {
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        song.with_notes(encode(Vec::new(), Some(state)))
    }

    fn readable_state() -> SongState {
        let mut chain = ChainSetting::default();
        if let Some(first) = chain.blocks.first_mut() {
            *first = BlockSetting::of(BlockChoice::Compressor);
        }
        SongState {
            tracks: vec![TrackState {
                track: 0,
                identity: None,
                sound: TrackSound {
                    engine: Some(SoundEngine::Electric),
                    comp_send: 64,
                    tone: Some(PresetTone {
                        program: 27,
                        kind: "steel".to_owned(),
                        sound: StringSound::default(),
                        chain,
                    }),
                    ..TrackSound::default()
                },
            }],
            buses: Buses {
                reverb: Some(ReverbBus {
                    level: 96,
                    muted: false,
                    ..ReverbBus::default()
                }),
                ..Buses::default()
            },
            views: Vec::new(),
            media: None,
            moved: Vec::new(),
            lines: None,
            midi: Vec::new(),
            highlights: Vec::new(),
        }
    }

    #[test]
    fn performer_and_a_second_sounds_sends_survive_a_gp7_save_and_reopen() {
        let mut lead = tone();
        let mut sends = BlockSetting::of(BlockChoice::Sends);
        sends.sends = [Some(32), None, Some(0)];
        sends.external = Some(Box::new(crate::chain_settings::ExternalSend {
            mode: crate::chain_settings::ExternalMode::Parallel,
            send_db: -3.0,
            mix: 0.25,
            ..crate::chain_settings::ExternalSend::new("a1b2".into())
        }));
        lead.chain.blocks[1] = sends;
        let mut state = readable_state();
        state.tracks[0].sound.performer = "Dénis".into();
        state.tracks[0].sound.set_sound(
            1,
            &TrackSound {
                tone: Some(lead.clone()),
                ..TrackSound::default()
            },
        );
        let mut song = sound_song(&state);
        let track = TrackIndex::new(0);
        let mut entry = song.sound_entries(track)[0].clone();
        entry.name = "Lead".into();
        let _ = song.add_track_sound(track, entry).unwrap();
        let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
        let saved = gscore_io::import_guitar_pro_from_bytes(&bytes)
            .unwrap()
            .song;
        let back = SongState::of_song(&saved).unwrap().unwrap();
        let sounds = &back.track(0).unwrap().sound;
        assert_eq!(sounds.performer, "Dénis");
        assert_eq!(sounds.reordered(&[1, 0]).performer, "Dénis");
        assert_eq!(sounds.sound(1).unwrap().tone, Some(lead));
        assert_eq!(sounds.sound(0), state.tracks[0].sound.sound(0));
    }

    #[test]
    fn of_song_reads_both_the_notes_block_and_an_opened_songs_track_state() {
        let state = readable_state();
        let raw = sound_song(&state);
        let decoded = SongState::of_song(&raw)
            .expect("reads")
            .expect("the block is there");
        assert_eq!(
            decoded.track(0).map(|track| track.sound.comp_send),
            Some(64)
        );

        // The app takes the block out and puts the state on the track and song.
        let mut opened =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        decoded.apply_to_song(&mut opened);
        assert!(opened.notes().next().is_none());
        let back = SongState::of_song(&opened)
            .expect("reads")
            .expect("the state is on the track");
        assert_eq!(
            back.track(0).map(|track| &track.sound),
            decoded.track(0).map(|track| &track.sound)
        );
        assert_eq!(back.buses, decoded.buses);
    }

    #[test]
    fn an_unreadable_block_is_reported_not_treated_as_no_state() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1)
            .expect("a song")
            .with_notes(vec![
                "My note".to_owned(),
                "::GS1:1/1:00000000:AAAA".to_owned(),
            ]);
        assert!(SongState::of_song(&song).is_err());
        assert_eq!(sound_text(&song), vec![UNREADABLE_MESSAGE.to_owned()]);
    }

    #[test]
    fn sound_text_is_sorted_and_stable() {
        let state = readable_state();
        let song = sound_song(&state);
        let lines = sound_text(&song);
        assert!(!lines.is_empty());
        assert!(lines.windows(2).all(|pair| pair[0] <= pair[1]), "{lines:?}");
        assert_eq!(lines, sound_text(&song));
        assert!(
            lines.iter().any(|line| line == "track 0 engine = Electric"),
            "{lines:?}"
        );
        assert!(
            lines.iter().any(|line| line == "buses reverb level = 96"),
            "{lines:?}"
        );
        // No block at all: no lines.
        let plain =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        assert!(sound_text(&plain).is_empty());
    }
}
