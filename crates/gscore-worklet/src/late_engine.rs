//! The engine behind the page's [`Synth`](crate::Synth), without any JavaScript.
//!
//! The SoundFont can arrive after a song and after what was asked of it. Everything asked
//! before there is an engine is kept and carried out, in order, by the engine that comes:
//! it then stands where one that was there from the start would.

use std::sync::Arc;

use gscore_audio::{SoundBank, SoundMessage, SynthEngine};
use gscore_play::{MidiEvent, PPQ, PlayState, Sequence};

/// How much of the SoundFont's preparing is decoding an SF3; readying the recorded plucks
/// is the rest (about a second against three, measured natively for GeneralUser GS).
const DECODE_SHARE: f32 = 0.25;

/// Something asked of the playback.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Request {
    Play,
    Pause,
    Stop,
    Seek(u64),
    TempoScale(f32),
    Loop(Option<(u64, u64)>),
    /// A live volume or pan change.
    Midi(MidiEvent),
}

/// A synthesizer that may still be waiting for its SoundFont.
pub(crate) struct LateEngine {
    sample_rate: u32,
    engine: Option<SynthEngine>,
    /// The song last loaded: it waits for the first SoundFont and is loaded again into
    /// the engine of a SoundFont that replaces the previous one.
    sequence: Option<Arc<Sequence>>,
    /// What was asked of the loaded song before there was an engine.
    waiting: Vec<Request>,
    /// The sound so far (string models, chains, buses, ...), in the order it came: a new
    /// engine (the first SoundFont, or one that replaces it) is given all of it again.
    /// Knob changes are folded into what they change, so it does not grow while a knob
    /// is dragged.
    sounds: Vec<SoundMessage>,
    /// The recording played along (M27) and how: kept, like `sounds`, for a later engine.
    recording: RecordingSetting,
}

impl std::fmt::Debug for LateEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LateEngine")
            .field("sample_rate", &self.sample_rate)
            .field("loaded", &self.engine.is_some())
            .finish()
    }
}

impl LateEngine {
    /// Silent until a SoundFont is loaded.
    pub(crate) fn new(sample_rate: f32) -> Self {
        let rate = if sample_rate.is_finite() && sample_rate > 0.0 {
            // The browser's rate is sane; the clamp only guards nonsense.
            sample_rate.clamp(8_000.0, 192_000.0)
        } else {
            44_100.0
        };
        LateEngine {
            sample_rate: rate as u32,
            engine: None,
            sequence: None,
            waiting: Vec::new(),
            sounds: Vec::new(),
            recording: RecordingSetting::default(),
        }
    }

    /// Starts an engine with the SoundFont `bytes` (SF2 or SF3), in place of a previous
    /// one. `report` hears how far the slow steps are (0 to 1) and what is done now.
    pub(crate) fn load_soundfont(
        &mut self,
        bytes: &[u8],
        mut report: impl FnMut(f32, &str),
    ) -> Result<(), String> {
        let bank = SoundBank::from_bytes_with_progress(bytes, |fraction| {
            report(DECODE_SHARE * fraction, "Unpacking the sounds…");
        })
        .map_err(|error| error.to_string())?;
        SynthEngine::prepare(self.sample_rate, |fraction, step| {
            report(DECODE_SHARE + (1.0 - DECODE_SHARE) * fraction, step);
        });
        let mut engine =
            SynthEngine::new(&bank, self.sample_rate).map_err(|error| error.to_string())?;
        for sound in &self.sounds {
            engine.apply_sound(sound.clone());
        }
        self.recording.apply(&mut engine);
        if let Some(sequence) = &self.sequence {
            let _ = engine.load(Arc::clone(sequence));
        }
        for request in std::mem::take(&mut self.waiting) {
            carry_out(&mut engine, request);
        }
        self.engine = Some(engine);
        Ok(())
    }

    /// Makes `sequence` the one to play, stopped at its start.
    pub(crate) fn load(&mut self, sequence: Arc<Sequence>) {
        self.sequence = Some(Arc::clone(&sequence));
        match &mut self.engine {
            Some(engine) => drop(engine.load(sequence)),
            // What was asked of the song before is void.
            None => self.waiting.clear(),
        }
    }

    /// Swaps in a rebuilt sequence (a live mixer change), keeping the position.
    pub(crate) fn replace(&mut self, sequence: Arc<Sequence>) {
        self.sequence = Some(Arc::clone(&sequence));
        match &mut self.engine {
            Some(engine) => engine.replace(sequence),
            // It brings its own volumes.
            None => (self.waiting).retain(|request| !matches!(request, Request::Midi(_))),
        }
    }

    /// Does what is asked, or keeps it for the engine to come.
    pub(crate) fn ask(&mut self, request: Request) {
        match &mut self.engine {
            Some(engine) => carry_out(engine, request),
            None => self.waiting.push(request),
        }
    }

    /// Takes one change to the sound, heard at once.
    pub(crate) fn sound(&mut self, message: SoundMessage) {
        if let Some(engine) = &mut self.engine {
            engine.apply_sound(message.clone());
        }
        remember(&mut self.sounds, message);
    }

    /// Plays `clip` along with the song (`None`: nothing).
    pub(crate) fn set_recording(&mut self, clip: Option<gscore_audio::Clip>) {
        self.recording.clip = clip.map(Arc::new);
        if let Some(engine) = &mut self.engine {
            drop(engine.set_recording(self.recording.clip.clone()));
        }
    }

    /// The recording's level (0 to 1), how far into the piece it starts (microseconds),
    /// whether the song's tracks are silent meanwhile and its transposition (semitones).
    pub(crate) fn set_recording_mix(
        &mut self,
        gain: f32,
        lead: u64,
        tracks_silent: bool,
        pitch: f32,
    ) {
        self.recording.gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.recording.lead = lead;
        self.recording.tracks_silent = tracks_silent;
        self.recording.pitch = pitch;
        if let Some(engine) = &mut self.engine {
            self.recording.apply_mix(engine);
        }
    }

    /// Renders the next `left.len()` frames: silence while there is no engine.
    pub(crate) fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        match &mut self.engine {
            Some(engine) => engine.render(left, right),
            None => {
                left.fill(0.0);
                right.fill(0.0);
            }
        }
    }

    /// How often a loop has started over.
    pub(crate) fn loop_passes(&self) -> u64 {
        self.engine.as_ref().map_or(0, SynthEngine::loop_passes)
    }

    /// The position in ticks.
    pub(crate) fn position(&self) -> u64 {
        self.engine.as_ref().map_or(0, SynthEngine::position)
    }

    /// How fast the position moves, in ticks a second (0 when it does not play).
    pub(crate) fn rate(&self) -> f64 {
        self.engine
            .as_ref()
            .filter(|engine| engine.state() == PlayState::Playing)
            .and_then(SynthEngine::bpm)
            .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
            .map_or(0.0, |bpm| f64::from(bpm) / 60.0 * f64::from(PPQ))
    }

    /// Playing, paused or stopped.
    pub(crate) fn state(&self) -> PlayState {
        (self.engine.as_ref()).map_or(PlayState::Stopped, SynthEngine::state)
    }
}

fn carry_out(engine: &mut SynthEngine, request: Request) {
    match request {
        Request::Play => engine.play(),
        Request::Pause => engine.pause(),
        Request::Stop => engine.stop(),
        Request::Seek(tick) => engine.seek(tick),
        Request::TempoScale(scale) => engine.set_tempo_scale(scale),
        Request::Loop(looped) => engine.set_loop(looped),
        Request::Midi(event) => engine.send_event(event),
    }
}

/// The recording played along with the song and how it is heard.
#[derive(Debug)]
struct RecordingSetting {
    clip: Option<Arc<gscore_audio::Clip>>,
    gain: f32,
    lead: u64,
    tracks_silent: bool,
    pitch: f32,
}

impl Default for RecordingSetting {
    fn default() -> Self {
        RecordingSetting {
            clip: None,
            gain: 1.0,
            lead: 0,
            tracks_silent: false,
            pitch: 0.0,
        }
    }
}

impl RecordingSetting {
    /// Gives `engine` the recording and its settings.
    fn apply(&self, engine: &mut SynthEngine) {
        drop(engine.set_recording(self.clip.clone()));
        self.apply_mix(engine);
    }

    fn apply_mix(&self, engine: &mut SynthEngine) {
        engine.set_recording_gain(self.gain);
        engine.set_recording_lead(self.lead);
        engine.set_tracks_silent(self.tracks_silent);
        engine.set_recording_pitch(self.pitch);
    }
}

/// Keeps `message` in `sounds` for a later engine: it takes the place of an earlier one
/// for the same thing (the same track's chain, the same bus), so the list holds one entry
/// per thing, not one per knob step.
fn remember(sounds: &mut Vec<SoundMessage>, message: SoundMessage) {
    use SoundMessage as M;
    // What a message is about: its kind and the track, part or bus it names.
    fn key(message: &SoundMessage) -> (u8, usize, usize) {
        match message {
            M::StringModel(kind, _) => (0, *kind as usize, 0),
            M::TrackModel(track, _) => (1, *track, 0),
            M::Chain(track, ..) => (2, *track, 0),
            M::ChainSettings(track, _) => (3, *track, 0),
            M::PartChain(track, part, ..) => (4, *track, *part),
            M::PartChainSettings(track, part, _) => (5, *track, *part),
            M::PartLevel(track, part, _) => (6, *track, *part),
            M::PartPan(track, part, _) => (7, *track, *part),
            M::PartMute(track, part, _) => (8, *track, *part),
            M::PartSolo(track, part, _) => (9, *track, *part),
            M::MasterChain(..) => (10, 0, 0),
            M::MasterChainSettings(_) => (11, 0, 0),
            M::Bus(bus, ..) => (12, *bus as usize, 0),
            M::BusSettings(bus, ..) => (13, *bus as usize, 0),
            M::CompSend(track, _) => (14, *track, 0),
            M::Trim(track, _) => (15, *track, 0),
            M::DrumRoom(track, ..) => (16, *track, 0),
            M::PartRoom(track, part, _) => (17, *track, *part),
            M::DrumRoomSettings(track, _) => (18, *track, 0),
            M::TrackRoomSend(track, _) => (19, *track, 0),
            M::DrumKit(track, _) => (20, *track, 0),
            M::RecordingChain(..) => (21, 0, 0),
            M::RecordingChainSettings(_) => (22, 0, 0),
        }
    }
    let new = key(&message);
    // A new chain makes the knob values sent for the old one void (it brings its own).
    let voided = match new.0 {
        2 => Some(3),
        4 => Some(5),
        10 => Some(11),
        12 => Some(13),
        16 => Some(18),
        21 => Some(22),
        _ => None,
    };
    sounds.retain(|old| {
        let old = key(old);
        old != new && Some(old) != voided.map(|kind| (kind, new.1, new.2))
    });
    sounds.push(message);
}

#[cfg(test)]
mod tests;
