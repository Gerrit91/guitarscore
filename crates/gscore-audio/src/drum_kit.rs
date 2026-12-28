//! A recorded drum kit, played in place of the SoundFont's drums.
//!
//! Each drum has a few loudness levels and several takes of each: a drum struck again never
//! plays the take it played last, so fast hits do not sound like a machine. The kit is
//! mixed to stereo from its microphones when its file is made. A drum the kit does not
//! have stays with the SoundFont.
//!
//! The file: [`MAGIC`], the length of the text (u32, little-endian), the text, then the
//! takes as Ogg Vorbis streams one after the other. The text has a line for each fact:
//!
//! ```text
//! name Example Kit
//! credit Who recorded it
//! choke 46 42          key 46 (open hi-hat) is stopped by key 42
//! take 38 100 5120 0.8 key, loudest velocity of its level, bytes, gain
//! same 43 41 1.12      key 43 is the drum of key 41, tuned 1.12 times as high
//! ```

use std::collections::VecDeque;
use std::io::Cursor;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gscore_play::{Channel, DrumPlaying, Humanize, MidiEvent, PlayError, RecordedKit};
use rustysynth::{PARTS, drum_part};

use crate::BLOCK;
use crate::chains::MAX_TONES;
use crate::mixer::{CHANNELS, DrumParts};

/// How a kit file starts.
const MAGIC: &[u8; 4] = b"GSDK";
/// The longest text a kit file may have, in bytes.
const MAX_TEXT: usize = 1 << 20;
/// How many hits ring at once; the oldest gives way.
const VOICES: usize = 96;
/// How many hits of one drum ring at once.
const SAME_DRUM: usize = 4;
/// How fast a stopped hit fades (a hi-hat closed, a hit given up), in seconds.
const CHOKE_SECONDS: f32 = 0.06;
/// How strongly the loudness follows the velocity inside one level.
const VELOCITY_POWER: f32 = 1.4;

/// Where to look for the kit files besides the usual folders.
const KITS_ENV: &str = "GSCORE_DRUM_KITS";
/// The folder of the kit files.
const FOLDER: &str = "drum-kits";

/// The kits read so far: each is read once and stays, so the audio callback finds it
/// without waiting and never frees it.
static LOADED: [OnceLock<Arc<DrumKit>>; RecordedKit::ALL.len()] =
    [const { OnceLock::new() }; RecordedKit::ALL.len()];

/// `kit`, if it has been read ([`load_drum_kit`]).
pub(crate) fn loaded(kit: RecordedKit) -> Option<&'static Arc<DrumKit>> {
    LOADED.get(kit.index()).and_then(OnceLock::get)
}

/// Reads `kit` from its file unless that was done; until then (and when it fails) the
/// SoundFont plays the drums of its tracks. Takes a second: not for an audio callback.
pub fn load_drum_kit(kit: RecordedKit) -> Result<(), PlayError> {
    if loaded(kit).is_some() {
        return Ok(());
    }
    let path = kit_folders()
        .into_iter()
        .map(|folder| folder.join(kit.file_name()))
        .find(|path| path.is_file())
        .ok_or_else(|| PlayError::Device(format!("{} is not installed", kit.name())))?;
    keep(kit, DrumKit::open(&path)?);
    Ok(())
}

/// Reads `kit` from its file's bytes a little at a time, where the reading shares a thread
/// with the sound (a browser's audio thread).
#[derive(Debug)]
pub struct DrumKitLoading {
    kit: RecordedKit,
    reading: Option<Reading>,
}

impl DrumKitLoading {
    /// Starts reading `kit` from its file's `bytes`.
    pub fn new(kit: RecordedKit, bytes: Vec<u8>) -> Result<Self, String> {
        let reading = Some(Reading::new(bytes)?);
        Ok(DrumKitLoading { kit, reading })
    }

    /// Which kit it reads.
    pub fn kit(&self) -> RecordedKit {
        self.kit
    }

    /// Reads on for up to `packets` packets, of about 20 ms of a drum's sound each. True
    /// once the kit is read: its tracks play with it from their next hit.
    pub fn step(&mut self, packets: usize) -> Result<bool, String> {
        let Some(reading) = &mut self.reading else {
            return Ok(true);
        };
        if !reading.step(packets)? {
            return Ok(false);
        }
        if let Some(reading) = self.reading.take() {
            keep(self.kit, reading.finish());
        }
        Ok(true)
    }
}

fn keep(kit: RecordedKit, read: DrumKit) {
    if let Some(place) = LOADED.get(kit.index()) {
        // Read twice at once: the first one stays.
        let _ = place.set(Arc::new(read));
    }
}

/// The folders a kit file may be in: named by the environment, beside the executable (a
/// release; in a macOS app its resources), in the source checkout it was built in, and the
/// user's own.
fn kit_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::env::var_os(KITS_ENV)
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(exe) = std::env::current_exe().ok().as_deref() {
        let above: Vec<&Path> = exe.ancestors().skip(1).take(5).collect();
        folders.extend(above.first().map(|folder| folder.join(FOLDER)));
        folders.extend(
            above
                .get(1)
                .map(|folder| folder.join("Resources").join(FOLDER)),
        );
        folders.extend(
            above
                .iter()
                .skip(1)
                .map(|folder| folder.join("assets").join(FOLDER)),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(
            PathBuf::from(home)
                .join(".local/share/guitarscore")
                .join(FOLDER),
        );
    }
    folders
}

/// One recorded hit.
#[derive(Debug)]
struct Take {
    /// Left and right by turns, or one side only (`stereo` false).
    samples: Vec<i16>,
    stereo: bool,
    rate: f32,
    /// What a sample is multiplied with, the format's full scale taken in.
    gain: f32,
}

impl Take {
    fn frame(&self, at: usize) -> Option<[f32; 2]> {
        let (left, right) = if self.stereo {
            let left = at.checked_mul(2)?;
            (*self.samples.get(left)?, *self.samples.get(left | 1)?)
        } else {
            let both = *self.samples.get(at)?;
            (both, both)
        };
        Some([f32::from(left), f32::from(right)])
    }
}

/// The takes of one drum at one loudness.
#[derive(Debug)]
struct Level {
    /// The loudest velocity it is for.
    top: u8,
    takes: Vec<Take>,
}

/// A recorded kit.
#[derive(Debug)]
pub struct DrumKit {
    name: String,
    credit: String,
    /// By MIDI key, the softest level first.
    drums: Vec<Vec<Level>>,
    /// The drum each key plays, and how much higher it is tuned (1: as recorded).
    same: Vec<(u8, f32)>,
    /// Which key stops which: (the one stopped, the one struck).
    chokes: Vec<(u8, u8)>,
}

impl DrumKit {
    /// Reads the kit file at `path`.
    pub fn open(path: &Path) -> Result<Self, PlayError> {
        let failed = |e: String| PlayError::Device(format!("drum kit {}: {e}", path.display()));
        let bytes = std::fs::read(path).map_err(|e| failed(e.to_string()))?;
        DrumKit::read(bytes).map_err(failed)
    }

    /// Reads a kit from its file's `bytes`.
    pub fn read(bytes: Vec<u8>) -> Result<Self, String> {
        let mut reading = Reading::new(bytes)?;
        while !reading.step(usize::MAX)? {}
        Ok(reading.finish())
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Who recorded it, as its licence asks to be named (may be empty).
    pub fn credit(&self) -> &str {
        &self.credit
    }

    /// Whether it has the drum of MIDI `key`.
    pub fn has(&self, key: u8) -> bool {
        !self.levels(key).0.is_empty()
    }

    /// The levels of the drum `key` plays, and how much higher it is tuned.
    fn levels(&self, key: u8) -> (&[Level], f32) {
        let same = self.same.get(usize::from(key));
        let (drum, tuned) = same.copied().unwrap_or((key, 1.0));
        let levels = self.drums.get(usize::from(drum));
        (levels.map_or(&[][..], Vec::as_slice), tuned)
    }

    /// The level of `key` for `velocity`, by its place: the softest that reaches it.
    fn level(&self, key: u8, velocity: u8) -> Option<(usize, &Level)> {
        let mut levels = self.levels(key).0.iter().enumerate();
        let last = levels.clone().next_back();
        levels.find(|(_, level)| level.top >= velocity).or(last)
    }
}

fn parsed<T: std::str::FromStr>(value: Option<&str>) -> Option<T> {
    value?.parse().ok()
}

/// A take not read yet.
#[derive(Debug)]
struct Waiting {
    key: usize,
    top: u8,
    /// Its stream's place in the file.
    stream: Range<usize>,
    gain: f32,
}

/// The take being read.
struct Decoding {
    key: usize,
    top: u8,
    reader: lewton::inside_ogg::OggStreamReader<Cursor<Vec<u8>>>,
    take: Take,
}

/// A kit file being read.
struct Reading {
    bytes: Vec<u8>,
    kit: DrumKit,
    takes: VecDeque<Waiting>,
    stream: Option<Decoding>,
}

impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reading({}, {} left)", self.kit.name, self.takes.len())
    }
}

impl Reading {
    /// Checks the file and reads its text.
    fn new(bytes: Vec<u8>) -> Result<Self, String> {
        let damaged = || "the file is damaged".to_owned();
        let rest = bytes.strip_prefix(MAGIC).ok_or("not a drum kit file")?;
        let (length, rest) = rest.split_first_chunk::<4>().ok_or_else(damaged)?;
        let length = usize::try_from(u32::from_le_bytes(*length)).map_err(|_| damaged())?;
        if length > MAX_TEXT {
            return Err(damaged());
        }
        let (text, streams) = rest.split_at_checked(length).ok_or_else(damaged)?;
        let text = std::str::from_utf8(text).map_err(|_| damaged())?;
        let mut kit = DrumKit {
            name: String::new(),
            credit: String::new(),
            drums: (0..128).map(|_| Vec::new()).collect(),
            same: (0..128).map(|key| (key, 1.0)).collect(),
            chokes: Vec::new(),
        };
        let mut at = bytes.len().saturating_sub(streams.len());
        let mut takes = VecDeque::new();
        for line in text.lines() {
            let (word, value) = line.split_once(' ').unwrap_or((line, ""));
            let mut values = value.split_whitespace();
            match word {
                "name" => value.clone_into(&mut kit.name),
                "credit" => value.clone_into(&mut kit.credit),
                "choke" => {
                    let mut key = || values.next()?.parse::<u8>().ok();
                    let pair = key().zip(key()).ok_or_else(damaged)?;
                    kit.chokes.push(pair);
                }
                "same" => {
                    let key: usize = parsed(values.next()).ok_or_else(damaged)?;
                    let drum: u8 = parsed(values.next()).ok_or_else(damaged)?;
                    let tuned: f32 = parsed(values.next()).ok_or_else(damaged)?;
                    if !(0.25..=4.0).contains(&tuned) {
                        return Err(damaged());
                    }
                    *kit.same.get_mut(key).ok_or_else(damaged)? = (drum, tuned);
                }
                "take" => {
                    let key: usize = parsed(values.next()).ok_or_else(damaged)?;
                    let top: u8 = parsed(values.next()).ok_or_else(damaged)?;
                    let size: usize = parsed(values.next()).ok_or_else(damaged)?;
                    let gain: f32 = parsed(values.next()).ok_or_else(damaged)?;
                    if !gain.is_finite() {
                        return Err(damaged());
                    }
                    let end = at.checked_add(size).ok_or_else(damaged)?;
                    if end > bytes.len() || key >= kit.drums.len() {
                        return Err(damaged());
                    }
                    takes.push_back(Waiting {
                        key,
                        top,
                        stream: at..end,
                        gain,
                    });
                    at = end;
                }
                // A newer file may say more.
                _ => {}
            }
        }
        Ok(Reading {
            bytes,
            kit,
            takes,
            stream: None,
        })
    }

    /// Decodes up to `packets` packets of the drums. True when nothing is left.
    fn step(&mut self, packets: usize) -> Result<bool, String> {
        let bad = |e: lewton::VorbisError| format!("a drum cannot be read: {e}");
        for _ in 0..packets {
            let Some(stream) = &mut self.stream else {
                let Some(next) = self.takes.pop_front() else {
                    return Ok(true);
                };
                self.stream = Some(self.open(next)?);
                continue;
            };
            if let Some(packet) = stream.reader.read_dec_packet_itl().map_err(bad)? {
                stream.take.samples.extend_from_slice(&packet);
                continue;
            }
            let Some(Decoding { key, top, take, .. }) = self.stream.take() else {
                continue;
            };
            if take.samples.is_empty() {
                return Err("a drum has no sound".to_owned());
            }
            if let Some(levels) = self.kit.drums.get_mut(key) {
                match levels.iter_mut().find(|level| level.top == top) {
                    Some(level) => level.takes.push(take),
                    None => levels.push(Level {
                        top,
                        takes: vec![take],
                    }),
                }
            }
        }
        Ok(self.stream.is_none() && self.takes.is_empty())
    }

    fn open(&self, next: Waiting) -> Result<Decoding, String> {
        let stream = self.bytes.get(next.stream).unwrap_or_default().to_vec();
        let reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(stream))
            .map_err(|e| format!("a drum cannot be read: {e}"))?;
        let stereo = match reader.ident_hdr.audio_channels {
            1 => false,
            2 => true,
            _ => return Err("a drum has too many channels".to_owned()),
        };
        let rate = reader.ident_hdr.audio_sample_rate as f32;
        if rate < 1.0 {
            return Err("a drum has no sound".to_owned());
        }
        Ok(Decoding {
            key: next.key,
            top: next.top,
            reader,
            take: Take {
                samples: Vec::new(),
                stereo,
                rate,
                gain: next.gain / 32768.0,
            },
        })
    }

    /// The kit, once every drum is read.
    fn finish(mut self) -> DrumKit {
        for levels in &mut self.kit.drums {
            levels.sort_by_key(|level| level.top);
        }
        self.kit
    }
}

/// A hit that sounds.
#[derive(Debug, Clone)]
struct Voice {
    kit: Arc<DrumKit>,
    channel: usize,
    key: u8,
    velocity_level: usize,
    take: usize,
    /// The frames until it starts.
    wait: usize,
    /// Where it is in the take, in the take's frames.
    at: f64,
    gain: f32,
    /// Fading out: what is left (1 to 0).
    fade: Option<f32>,
    /// When it was struck, counted in hits.
    struck: u64,
}

/// Plays a kit, for every drum channel. Rendering allocates nothing.
pub(crate) struct KitPlayer {
    /// The kit every track plays with, whatever its own is (one the SoundFont was given).
    every: Option<Arc<DrumKit>>,
    /// How each song track is played.
    tracks: [Option<DrumPlaying>; MAX_TONES],
    /// Whether anything rang in the last block: else the parts are the SoundFont's alone.
    sounding: bool,
    rate: f32,
    voices: [Option<Voice>; VOICES],
    struck: u64,
    /// The take last played, by key.
    last: [usize; 128],
    /// The state of the dice that choose the next take: the same for every run, so an
    /// export sounds like the last one.
    dice: u32,
    /// The dice of the humanized hits, apart from the takes'.
    humanizing: u32,
    /// The SoundFont's humanized hits, and the ends of their notes, that are still to come.
    late: [Option<LateEvent>; LATE_EVENTS],
    /// The frames rendered so far, and each drum's last hit.
    clock: u64,
    hands: [Hand; 128],
    /// Each channel's parts, left and right: the SoundFont's own added in.
    parts: Vec<[[[f32; BLOCK]; 2]; PARTS]>,
}

/// When a drum was last struck, and whether with the weaker hand.
#[derive(Debug, Clone, Copy, Default)]
struct Hand {
    at: u64,
    weak: bool,
}

/// Fully humanized hits: how far their velocity strays, how much weaker the second of two
/// quick hits is, and how close together those are.
const STRENGTH: f32 = 24.0;
const WEAK_HAND: f32 = 24.0;
const HANDS_SECONDS: f32 = 0.18;

/// How many of the SoundFont's drum events can wait at once; one more is played at once.
const LATE_EVENTS: usize = 64;

/// An event for the SoundFont's drums that is played `wait` frames from now.
#[derive(Debug, Clone, Copy)]
struct LateEvent {
    event: MidiEvent,
    wait: usize,
    /// How late it was made.
    late: usize,
}

/// Where the dice start.
const DICE: u32 = 0x9E37_79B9;

impl KitPlayer {
    pub(crate) fn new(every: Option<Arc<DrumKit>>, sample_rate: u32) -> Self {
        KitPlayer {
            every,
            tracks: [None; MAX_TONES],
            sounding: false,
            rate: sample_rate as f32,
            voices: std::array::from_fn(|_| None),
            struck: 0,
            last: [usize::MAX; 128],
            dice: DICE,
            humanizing: DICE,
            late: [None; LATE_EVENTS],
            // Not 0, which is a drum not struck yet.
            clock: 1,
            hands: [Hand::default(); 128],
            parts: vec![[[[0.0; BLOCK]; 2]; PARTS]; CHANNELS],
        }
    }

    /// The song's drum track `track` is played as `drums` says (`None`: by the SoundFont, as
    /// written).
    pub(crate) fn set_drums(&mut self, track: usize, drums: Option<DrumPlaying>) {
        if let Some(own) = self.tracks.get_mut(track) {
            *own = drums;
        }
    }

    /// The kit that plays `key` on the song's drum track `track`; `None`: the SoundFont.
    fn kit(&self, track: Option<usize>, key: u8) -> Option<Arc<DrumKit>> {
        let own = || loaded(self.tracks.get(track?).copied().flatten()?.kit?);
        let kit = self.every.as_ref().or_else(own)?;
        kit.has(key).then(|| Arc::clone(kit))
    }

    /// Strikes the drum of `key` on `channel`, on the song's track `track`. What it returns is
    /// for the SoundFont to play now.
    pub(crate) fn strike(
        &mut self,
        track: Option<usize>,
        channel: Channel,
        key: u8,
        velocity: u8,
    ) -> Option<MidiEvent> {
        let drums = track.and_then(|track| self.tracks.get(track).copied().flatten());
        let humanize = drums.map_or_else(Humanize::default, |drums| drums.humanize);
        let (velocity, wait) = self.humanized(key, velocity, humanize.sanitized());
        if let Some(kit) = self.kit(track, key) {
            self.hit(kit, usize::from(channel.get()), key, velocity, wait);
            return None;
        }
        let event = MidiEvent::NoteOn {
            channel,
            key,
            velocity,
        };
        self.delayed(event, wait)
    }

    /// Ends the SoundFont's note of `key`: as late as its hit, if that is still to come.
    pub(crate) fn end(&mut self, channel: Channel, key: u8) -> Option<MidiEvent> {
        let hits = self.late.iter().flatten().filter(|late| {
            matches!(late.event, MidiEvent::NoteOn { channel: on, key: struck, .. }
                if on == channel && struck == key)
        });
        let late = hits.map(|hit| hit.late).max().unwrap_or(0);
        self.delayed(MidiEvent::NoteOff { channel, key }, late)
    }

    /// Keeps `event` for `wait` frames; returned if it is due (or nothing more can wait).
    fn delayed(&mut self, event: MidiEvent, wait: usize) -> Option<MidiEvent> {
        if wait == 0 {
            return Some(event);
        }
        let Some(free) = self.late.iter_mut().find(|place| place.is_none()) else {
            return Some(event);
        };
        *free = Some(LateEvent {
            event,
            wait,
            late: wait,
        });
        None
    }

    /// The next event of the SoundFont's drums that is due in the block of `frames` about to
    /// be rendered, the earliest first; [`KitPlayer::render`] moves the time on.
    pub(crate) fn due(&mut self, frames: usize) -> Option<MidiEvent> {
        let waiting = self
            .late
            .iter_mut()
            .filter(|place| place.as_ref().is_some_and(|late| late.wait < frames.max(1)));
        let next = waiting.min_by_key(|place| place.as_ref().map_or(0, |late| late.wait))?;
        next.take().map(|late| late.event)
    }

    /// How a drummer's hit of `key` comes out: its strength, and how many frames late it is.
    /// Never early, as it is struck when it is due; a few milliseconds are not heard as late.
    fn humanized(&mut self, key: u8, velocity: u8, humanize: Humanize) -> (u8, usize) {
        let place = usize::from(key);
        let before = self.hands.get(place).copied().unwrap_or_default();
        let since = self.clock.saturating_sub(before.at) as f32 / self.rate.max(1.0);
        // A quick repeat is the other hand's, the weaker one after the stronger.
        let weak = before.at > 0 && since < HANDS_SECONDS && !before.weak;
        if let Some(hand) = self.hands.get_mut(place) {
            *hand = Hand {
                at: self.clock,
                weak,
            };
        }
        if humanize == Humanize::default() {
            return (velocity, 0);
        }
        let share = |percent: u8| f32::from(percent) / 100.0;
        let weaker = if weak { WEAK_HAND } else { 0.0 };
        let change = self.near_middle() * STRENGTH * share(humanize.strength)
            - weaker * share(humanize.hands);
        let strength = (f32::from(velocity) + change).round().clamp(1.0, 127.0) as u8;
        let late = (self.near_middle() + 1.0) * 0.5 * f32::from(humanize.timing) / 1000.0;
        (strength, (late * self.rate).max(0.0) as usize)
    }

    /// A throw of the dice from -1 to 1, the middle more often than the ends.
    fn near_middle(&mut self) -> f32 {
        let mut sum = 0.0;
        for _ in 0..2 {
            self.humanizing ^= self.humanizing << 13;
            self.humanizing ^= self.humanizing >> 17;
            self.humanizing ^= self.humanizing << 5;
            sum += (self.humanizing >> 8) as f32 / 16_777_216.0;
        }
        sum - 1.0
    }

    /// `wait`: the frames until it is heard.
    fn hit(&mut self, kit: Arc<DrumKit>, channel: usize, key: u8, velocity: u8, wait: usize) {
        let velocity = velocity.clamp(1, 127);
        let Some((velocity_level, level)) = kit.level(key, velocity) else {
            return;
        };
        let count = level.takes.len();
        let last = self.last.get(usize::from(key)).copied();
        let take = self.next_take(count, last.unwrap_or(usize::MAX));
        let Some(gain) = level.takes.get(take).map(|take| take.gain) else {
            return;
        };
        if let Some(last) = self.last.get_mut(usize::from(key)) {
            *last = take;
        }
        // What this drum stops, and its own hits beyond a few.
        let own =
            |voice: &Voice| voice.channel == channel && voice.key == key && voice.fade.is_none();
        let ringing = self.voices.iter().flatten().filter(|v| own(v)).count();
        let oldest = self.voices.iter().flatten().filter(|v| own(v));
        let oldest = oldest.map(|v| v.struck).min();
        for voice in self.voices.iter_mut().flatten() {
            let stopped = voice.channel == channel && kit.chokes.contains(&(voice.key, key));
            let crowded = ringing >= SAME_DRUM && own(voice) && Some(voice.struck) == oldest;
            if (stopped || crowded) && voice.fade.is_none() {
                voice.fade = Some(1.0);
            }
        }
        self.struck = self.struck.saturating_add(1);
        let softer = f32::from(velocity) / f32::from(level.top.max(1));
        let voice = Voice {
            kit,
            channel,
            key,
            velocity_level,
            take,
            wait,
            at: 0.0,
            gain: gain * softer.min(1.0).powf(VELOCITY_POWER),
            fade: None,
            struck: self.struck,
        };
        // A free place, else the oldest hit's.
        let place = self
            .voices
            .iter_mut()
            .min_by_key(|place| place.as_ref().map_or(0, |voice| voice.struck));
        if let Some(place) = place {
            *place = Some(voice);
        }
    }

    /// Another take than `last` of `count`.
    fn next_take(&mut self, count: usize, last: usize) -> usize {
        if count < 2 {
            return 0;
        }
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        let dice = usize::try_from(self.dice >> 8).unwrap_or(0);
        if last >= count {
            return dice.checked_rem(count).unwrap_or(0);
        }
        // One of the others: a step of 1 to count - 1 from the last.
        let step = dice.checked_rem(count.saturating_sub(1)).unwrap_or(0);
        let next = last.saturating_add(step).saturating_add(1);
        next.checked_rem(count).unwrap_or(0)
    }

    /// Fades out all that rings (playback stopped, a loop starts over).
    pub(crate) fn silence(&mut self) {
        self.late = [None; LATE_EVENTS];
        for voice in self.voices.iter_mut().flatten() {
            voice.fade.get_or_insert(1.0);
        }
    }

    /// Fades out what rings on `channel`.
    pub(crate) fn silence_channel(&mut self, channel: usize) {
        for place in &mut self.late {
            let on = place.as_ref().map(|late| late.event.channel().get());
            if on.is_some_and(|on| usize::from(on) == channel) {
                *place = None;
            }
        }
        for voice in self.voices.iter_mut().flatten() {
            if voice.channel == channel {
                voice.fade.get_or_insert(1.0);
            }
        }
    }

    /// Renders `frames` (at most [`BLOCK`]) into `channels`, which hold the SoundFont's,
    /// and keeps each drum channel's parts with `soundfont`'s own added.
    pub(crate) fn render(
        &mut self,
        soundfont: &impl DrumParts,
        channels: &mut [[[f32; BLOCK]; 2]; CHANNELS],
        frames: usize,
    ) {
        self.clock = self
            .clock
            .saturating_add(u64::try_from(frames).unwrap_or(0));
        for late in self.late.iter_mut().flatten() {
            late.wait = late.wait.saturating_sub(frames);
        }
        self.sounding = self.voices.iter().any(Option::is_some);
        if !self.sounding {
            return;
        }
        for (channel, parts) in self.parts.iter_mut().enumerate() {
            for (part, sides) in parts.iter_mut().enumerate() {
                for (side, block) in sides.iter_mut().enumerate() {
                    block.fill(0.0);
                    let own = soundfont.part(channel, part, side);
                    for (out, sample) in block.iter_mut().zip(own) {
                        *out = *sample;
                    }
                }
            }
        }
        let falling = 1.0 / (CHOKE_SECONDS * self.rate).max(1.0);
        for place in &mut self.voices {
            let Some(voice) = place else { continue };
            let (levels, tuned) = voice.kit.levels(voice.key);
            let take = levels
                .get(voice.velocity_level)
                .and_then(|level| level.takes.get(voice.take));
            let channel = channels.get_mut(voice.channel);
            let part = drum_part(i32::from(voice.key));
            let part = self
                .parts
                .get_mut(voice.channel)
                .and_then(|parts| parts.get_mut(part));
            let (Some(take), Some([left, right]), Some([part_left, part_right])) =
                (take, channel, part)
            else {
                *place = None;
                continue;
            };
            let step = f64::from(tuned * take.rate / self.rate.max(1.0));
            let mut over = false;
            let sums = left.iter_mut().zip(right.iter_mut());
            let parts = part_left.iter_mut().zip(part_right.iter_mut());
            let quiet = voice.wait.min(frames);
            voice.wait = voice.wait.saturating_sub(quiet);
            for ((l, r), (pl, pr)) in sums.zip(parts).take(frames).skip(quiet) {
                let Some(sample) = between(take, voice.at) else {
                    over = true;
                    break;
                };
                let fade = voice.fade.unwrap_or(1.0);
                let gain = voice.gain * fade * fade;
                let [sample_left, sample_right] = sample.map(|sample| sample * gain);
                *l += sample_left;
                *r += sample_right;
                *pl += sample_left;
                *pr += sample_right;
                voice.at += step;
                if let Some(fade) = &mut voice.fade {
                    *fade -= falling;
                    if *fade <= 0.0 {
                        over = true;
                        break;
                    }
                }
            }
            if over {
                *place = None;
            }
        }
    }

    /// The parts, for the mixer: `soundfont`'s own while no kit sounds.
    pub(crate) fn parts<'a, P: DrumParts>(&'a self, soundfont: &'a P) -> KitParts<'a, P> {
        KitParts {
            soundfont,
            kit: self.sounding.then_some(self),
        }
    }
}

/// The take between its frames at `at` (a cubic through the four around it).
fn between(take: &Take, at: f64) -> Option<[f32; 2]> {
    let whole = at as usize;
    let part = (at - whole as f64) as f32;
    let here = take.frame(whole)?;
    if part == 0.0 {
        return Some(here);
    }
    let before = whole.checked_sub(1).and_then(|at| take.frame(at));
    let before = before.unwrap_or(here);
    let next = take.frame(whole.saturating_add(1)).unwrap_or([0.0; 2]);
    let after = take.frame(whole.saturating_add(2)).unwrap_or(next);
    let mut out = [0.0; 2];
    let sides = before.into_iter().zip(here).zip(next).zip(after);
    for (out, (((p0, p1), p2), p3)) in out.iter_mut().zip(sides) {
        let a = 0.5 * (3.0 * (p1 - p2) + p3 - p0);
        let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
        let c = 0.5 * (p2 - p0);
        *out = ((a * part + b) * part + c) * part + p1;
    }
    Some(out)
}

/// A drum channel's parts as the mixer reads them.
pub(crate) struct KitParts<'a, P> {
    soundfont: &'a P,
    kit: Option<&'a KitPlayer>,
}

impl<P: DrumParts> DrumParts for KitParts<'_, P> {
    fn part(&self, channel: usize, part: usize, side: usize) -> &[f32] {
        match self.kit {
            Some(kit) => kit
                .parts
                .get(channel)
                .and_then(|parts| parts.get(part))
                .and_then(|sides| sides.get(side))
                .map_or(&[][..], |block| &block[..]),
            None => self.soundfont.part(channel, part, side),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    /// A quarter second of a tone, as Ogg Vorbis.
    const TONE: &[u8] = include_bytes!("../../../testdata/audio/sine-a4.ogg");

    /// A SoundFont's drums that are silent.
    struct Silent;

    impl DrumParts for Silent {
        fn part(&self, _: usize, _: usize, _: usize) -> &[f32] {
            &[]
        }
    }

    fn file(text: &str, takes: usize) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
        bytes.extend(text.as_bytes());
        for _ in 0..takes {
            bytes.extend(TONE);
        }
        bytes
    }

    /// A kit with two takes of a soft snare, three of a loud one and an open hi-hat that
    /// the closed one stops.
    fn kit() -> DrumKit {
        let size = TONE.len();
        let mut text =
            "name Test Kit\ncredit Somebody\nchoke 46 42\nsame 40 38 2\nlater words\n".to_owned();
        for (key, top) in [
            (38, 60),
            (38, 60),
            (38, 127),
            (38, 127),
            (38, 127),
            (46, 127),
            (42, 127),
        ] {
            text.push_str(&format!("take {key} {top} {size} 0.5\n"));
        }
        DrumKit::read(file(&text, 7)).unwrap()
    }

    fn player() -> KitPlayer {
        KitPlayer::new(Some(Arc::new(kit())), RATE)
    }

    /// The loudest sample of `channel` in the next block.
    fn block(player: &mut KitPlayer, channel: usize) -> f32 {
        let mut channels = [[[0.0; BLOCK]; 2]; CHANNELS];
        player.render(&Silent, &mut channels, BLOCK);
        channels[channel][0]
            .iter()
            .fold(0.0, |most: f32, sample| most.max(sample.abs()))
    }

    #[test]
    fn a_kit_says_what_it_is_and_which_drums_it_has() {
        let kit = kit();
        assert_eq!((kit.name(), kit.credit()), ("Test Kit", "Somebody"));
        assert!(kit.has(38) && kit.has(42) && !kit.has(56));
        assert!(kit.has(40), "the other snare is the same drum");
        assert_eq!(kit.level(38, 1).unwrap().0, 0);
        assert_eq!(kit.level(38, 60).unwrap().0, 0);
        assert_eq!(kit.level(38, 61).unwrap().0, 1);
    }

    #[test]
    fn a_damaged_kit_is_an_error_not_a_panic() {
        let good = file(&format!("take 38 127 {} 1\n", TONE.len()), 1);
        assert!(DrumKit::read(good.clone()).is_ok());
        for length in 0..good.len() {
            let _ = DrumKit::read(good[..length].to_vec());
        }
        for text in [
            "take 38",
            "take 200 1 0 1",
            "take 38 127 9 NaN",
            "choke 1",
            "same 40 38 0",
        ] {
            assert!(DrumKit::read(file(text, 1)).is_err(), "{text}");
        }
    }

    #[test]
    fn a_drum_never_plays_the_same_take_twice_in_a_row() {
        let mut player = player();
        let mut seen = std::collections::HashSet::new();
        let mut last = None;
        for _ in 0..200 {
            player.strike(None, Channel::PERCUSSION, 38, 120);
            let take = player.last[38];
            assert_ne!(Some(take), last);
            last = Some(take);
            seen.insert(take);
        }
        assert_eq!(seen.len(), 3, "every take comes up");
    }

    #[test]
    fn a_harder_hit_is_louder_and_an_equal_one_sounds_the_same_every_time() {
        let hit = |velocity| {
            let mut player = player();
            player.strike(None, Channel::PERCUSSION, 38, velocity);
            (0..8).map(|_| block(&mut player, 9)).fold(0.0, f32::max)
        };
        assert!(hit(127) > hit(100) && hit(100) > hit(70), "one level");
        assert!(hit(70) > 0.0);
        assert_eq!(hit(100).to_bits(), hit(100).to_bits());
    }

    #[test]
    fn a_closed_hi_hat_stops_the_open_one_on_its_own_channel_only() {
        let mut player = player();
        player.strike(None, Channel::PERCUSSION, 46, 120);
        player.strike(None, Channel::new(5).unwrap(), 46, 120);
        block(&mut player, 9);
        player.strike(None, Channel::PERCUSSION, 42, 1);
        let fading = |player: &KitPlayer, channel| {
            let voices = player.voices.iter().flatten();
            let open = voices.filter(|v| v.key == 46 && v.channel == channel);
            open.map(|v| v.fade.is_some()).collect::<Vec<_>>()
        };
        assert_eq!(fading(&player, 9), [true]);
        assert_eq!(fading(&player, 5), [false]);
    }

    #[test]
    fn hits_end_and_a_part_holds_what_its_channel_does() {
        let mut player = player();
        for _ in 0..300 {
            player.strike(None, Channel::PERCUSSION, 38, 120);
        }
        let mut channels = [[[0.0; BLOCK]; 2]; CHANNELS];
        player.render(&Silent, &mut channels, BLOCK);
        let snare = drum_part(38);
        let parts = player.parts(&Silent);
        assert_eq!(parts.part(9, snare, 0), &channels[9][0][..]);
        assert!(parts.part(9, drum_part(36), 0).iter().all(|s| *s == 0.0));
        for _ in 0..RATE as usize / BLOCK {
            block(&mut player, 9);
        }
        assert!(player.voices.iter().all(Option::is_none));
    }

    #[test]
    fn humanized_hits_stray_a_little_in_strength_and_time() {
        let hits = |timing, strength| {
            let humanize = Humanize {
                timing,
                strength,
                hands: 100,
            };
            let mut player = player();
            let mut hits = Vec::new();
            for _ in 0..200 {
                hits.push(player.humanized(38, 90, humanize));
                // Half a second apart: one hand is enough.
                player.clock += u64::from(RATE / 2);
            }
            hits
        };
        assert!(hits(0, 0).iter().all(|hit| *hit == (90, 0)), "as written");
        let spread = |timing, strength| {
            let hits = hits(timing, strength);
            let far = hits.iter().map(|hit| hit.0.abs_diff(90)).max().unwrap();
            let late = hits.iter().map(|hit| hit.1).max().unwrap();
            (far, late)
        };
        let (full, half) = (spread(30, 100), spread(15, 50));
        assert!(full.0 <= 24 && full.0 > half.0 && half.0 > 2, "{full:?}");
        assert!(full.1 > half.1 && half.1 > 0);
        assert!(full.1 <= RATE as usize * 30 / 1000);
        // Each knob does only its own.
        assert_eq!(spread(30, 0).0, 0);
        assert_eq!(spread(0, 100).1, 0);
        assert_eq!(
            hits(30, 100),
            hits(30, 100),
            "an export sounds like the last one"
        );
    }

    #[test]
    fn quick_repeats_alternate_the_hands() {
        let mut player = player();
        let hands = Humanize {
            hands: 50,
            ..Humanize::default()
        };
        for hit in 0..20 {
            let strength = if hit % 2 == 0 { 90 } else { 78 };
            assert_eq!(player.humanized(38, 90, hands), (strength, 0));
            player.clock += u64::from(RATE / 10);
        }
    }

    #[test]
    fn a_late_hit_starts_where_it_should() {
        let mut player = player();
        let snare = Arc::new(kit());
        player.hit(snare, 9, 38, 120, BLOCK + 10);
        assert_eq!(block(&mut player, 9), 0.0);
        let mut channels = [[[0.0; BLOCK]; 2]; CHANNELS];
        player.render(&Silent, &mut channels, BLOCK);
        assert!(channels[9][0][..10].iter().all(|sample| *sample == 0.0));
        assert!(channels[9][0][10..].iter().any(|sample| *sample != 0.0));
    }

    #[test]
    fn a_soundfont_hit_waits_and_its_end_with_it() {
        let mut player = KitPlayer::new(None, RATE);
        let channel = Channel::PERCUSSION;
        let hit = |player: &mut KitPlayer| player.strike(Some(3), channel, 38, 90);
        let written = MidiEvent::NoteOn {
            channel,
            key: 38,
            velocity: 90,
        };
        assert_eq!(hit(&mut player), Some(written), "at once, as written");
        let humanize = Humanize {
            timing: 30,
            ..Humanize::default()
        };
        player.set_drums(
            3,
            Some(DrumPlaying {
                kit: None,
                humanize,
            }),
        );
        let end = MidiEvent::NoteOff { channel, key: 38 };
        for _ in 0..50 {
            assert_eq!(hit(&mut player), None);
            // The note ends before its hit was heard.
            block(&mut player, 9);
            assert_eq!(player.end(channel, 38), None);
            let mut played = Vec::new();
            for number in 0..RATE as usize * 40 / 1000 / BLOCK {
                while let Some(event) = player.due(BLOCK) {
                    played.push((number, event));
                }
                block(&mut player, 9);
            }
            let events: Vec<_> = played.iter().map(|played| played.1).collect();
            assert_eq!(events, [written, end]);
            assert!(played[1].0 > played[0].0 || played[0].0 == 0, "{played:?}");
            assert_eq!(player.end(channel, 38), Some(end), "nothing waits");
        }
        assert_eq!(hit(&mut player), None);
        player.silence();
        assert_eq!(player.due(RATE as usize), None);
    }

    #[test]
    fn a_kit_read_in_small_steps_is_the_same_kit() {
        let text = format!("take 38 60 {0} 1\ntake 38 127 {0} 1\n", TONE.len());
        let whole = DrumKit::read(file(&text, 2)).unwrap();
        let mut reading = Reading::new(file(&text, 2)).unwrap();
        let mut steps = 0;
        while !reading.step(3).unwrap() {
            steps += 1;
        }
        assert!(steps > 3, "{steps} steps");
        let kit = reading.finish();
        for (read, all) in kit.levels(38).0.iter().zip(whole.levels(38).0) {
            assert_eq!(read.top, all.top);
            assert_eq!(read.takes[0].samples, all.takes[0].samples);
        }
        assert_eq!(kit.levels(38).0.len(), 2);
    }
}
