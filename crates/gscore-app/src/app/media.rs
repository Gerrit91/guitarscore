//! The song's linked recording and video (M27): its typed state, read from and written to
//! the opaque media payload the model keeps (`Song::media_state`), and handed to playback
//! as sync points.
//!
//! The payload is JSON. Reading it is tolerant: unknown fields are ignored, missing ones
//! take their defaults, and out-of-range values are clamped or dropped, so a hand-edited
//! or newer block never stops a song from opening. A payload that does not parse at all
//! means no linked media.
//!
//! A song is synced to a recording (a local file or a Guitar Pro 8 file's own backing
//! track). A YouTube video is an optional layer over that sync: its time is the recording's
//! time plus one offset, set by pinning one moment. The video's sound is an option too: a
//! share link carries the video but not the recording, and its recipient hears the video.

// The browser build has no media playback (M27 is desktop only): a song keeps its media
// state as the opaque string it is saved as, so the helpers below are never called there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use crate::chain_settings::ChainSetting;
use std::path::{Component, Path, PathBuf};

use gscore_model::{BeatIndex, MeasureIndex, Song, TrackColor};
use gscore_play::{MAX_MEDIA_MICROS, MAX_SYNC_POINTS, SyncPoint};

/// How far before the recording a bar may start (a pickup's rests).
pub(crate) const MAX_LEAD_MICROS: i64 = 30_000_000;
use serde::{Deserialize, Serialize};

/// Longest path or file name kept for a local recording.
const MAX_PATH_BYTES: usize = 4096;
/// A YouTube video id's length.
const YOUTUBE_ID_LENGTH: usize = 11;
/// Most components a stored song-relative path may have (a bound on hostile input).
const MAX_PATH_COMPONENTS: usize = 64;
/// Most `..` steps a song-relative path may take: the audio lies under the song's folder
/// or in a folder beside it.
const MAX_PATH_UPS: usize = 1;

/// What a linked recording's path is relative to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PathBase {
    /// The path is absolute, as picked (old songs: the serde default).
    #[default]
    Absolute,
    /// The path is relative to the song's folder, so the two can move together.
    Song,
}

impl PathBase {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if"
    )]
    fn is_absolute(&self) -> bool {
        *self == PathBase::Absolute
    }
}

/// Where the recording comes from. A local source keeps its path and name, never the
/// recording's bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum MediaSource {
    /// An audio file on this machine (or picked in the browser: then only its name).
    Local {
        /// The file's path, as picked (empty in the browser).
        #[serde(default)]
        path: String,
        /// The file's name, shown and used to ask for the file again.
        #[serde(default)]
        name: String,
    },
    /// The backing track a Guitar Pro 8 file embeds (`media_gp8`): its own GP8 sync points
    /// are written back from ours on Save.
    Embedded {
        /// The asset's file name, shown.
        #[serde(default)]
        name: String,
    },
}

impl MediaSource {
    /// The source with an over-long path or name cut, or `None` if it cannot be used (a
    /// local file without path and name).
    fn sanitized(self) -> Option<Self> {
        match self {
            MediaSource::Local { path, name } => {
                let path = truncated(path, MAX_PATH_BYTES);
                let name = truncated(name, MAX_PATH_BYTES);
                (!path.is_empty() || !name.is_empty()).then_some(MediaSource::Local { path, name })
            }
            MediaSource::Embedded { name } => Some(MediaSource::Embedded {
                name: truncated(name, MAX_PATH_BYTES),
            }),
        }
    }
}

/// One media source's level in the mixer: its volume, mute and solo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Level {
    /// The level, 0 to 1.
    #[serde(default = "unity_volume")]
    pub volume: f32,
    /// Silent, the level kept for unmuting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Heard alone (among the sources), whatever else is chosen.
    #[serde(default, skip_serializing_if = "is_false")]
    pub soloed: bool,
}

fn unity_volume() -> f32 {
    1.0
}

impl Default for Level {
    fn default() -> Self {
        Level {
            volume: 1.0,
            muted: false,
            soloed: false,
        }
    }
}

impl Level {
    /// Mutes or unmutes the source. A muted source cannot stay soloed: that would keep the
    /// other sources silent for nothing.
    pub(crate) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if self.muted {
            self.soloed = false;
        }
    }

    /// Solos or unsolos the source. A soloed source cannot stay muted.
    pub(crate) fn toggle_solo(&mut self) {
        self.soloed = !self.soloed;
        if self.soloed {
            self.muted = false;
        }
    }

    /// The level with its volume inside 0..=1.
    fn sanitized(mut self) -> Self {
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self
    }

    /// Whether this is the default level (nothing to write for it).
    fn is_default(&self) -> bool {
        *self == Level::default()
    }
}

/// How far the recording is transposed. Its own, whatever the song's transposition: a
/// recording is often tuned a semitone or some cents from the tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Pitch {
    #[serde(skip_serializing_if = "is_zero_step")]
    pub semitones: i32,
    /// Hundredths of a semitone on top.
    #[serde(skip_serializing_if = "is_zero_step")]
    pub cents: i32,
    /// Switched off for now, its value kept (the tuning fork).
    #[serde(skip_serializing_if = "is_false")]
    pub off: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
fn is_zero_step(value: &i32) -> bool {
    *value == 0
}

impl Pitch {
    /// The most semitones either way.
    pub(crate) const MAX_SEMITONES: i32 = 12;
    /// The most cents either way.
    pub(crate) const MAX_CENTS: i32 = 50;

    /// What is heard: both together in semitones, 0 while it is switched off.
    pub(crate) fn total(self) -> f32 {
        if self.off {
            return 0.0;
        }
        self.semitones as f32 + self.cents as f32 / 100.0
    }

    /// Whether the recording plays as it is.
    pub(crate) fn is_default(&self) -> bool {
        *self == Pitch::default()
    }

    /// `-1 semitone`, `+2 semitones, -15 cents`; empty for none.
    pub(crate) fn text(self) -> String {
        let mut parts = Vec::new();
        if self.semitones != 0 {
            let plural = if self.semitones.abs() == 1 { "" } else { "s" };
            parts.push(format!("{:+} semitone{plural}", self.semitones));
        }
        if self.cents != 0 {
            let plural = if self.cents.abs() == 1 { "" } else { "s" };
            parts.push(format!("{:+} cent{plural}", self.cents));
        }
        parts.join(", ")
    }

    fn sanitized(self) -> Self {
        Pitch {
            semitones: (self.semitones).clamp(-Self::MAX_SEMITONES, Self::MAX_SEMITONES),
            cents: self.cents.clamp(-Self::MAX_CENTS, Self::MAX_CENTS),
            off: self.off && (self.semitones, self.cents) != (0, 0),
        }
    }
}

/// A YouTube video played beside the recording, with the one offset that puts it in time:
/// the video's time is the recording's time plus this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VideoLink {
    /// The video's id (11 characters of `A-Z a-z 0-9 - _`).
    pub video: String,
    /// The video's title, once the player reported it (empty until then).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Where the video's time is relative to the recording's, in microseconds: positive
    /// when the video starts after the recording does, negative when it starts before.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub offset_micros: i64,
}

impl VideoLink {
    /// The link with an over-long or malformed id dropped and its offset inside the media
    /// limit.
    fn sanitized(self) -> Option<Self> {
        let limit = i64::try_from(MAX_MEDIA_MICROS).unwrap_or(i64::MAX);
        let offset_micros = self.offset_micros.clamp(-limit, limit);
        youtube_id(&self.video).then_some(VideoLink {
            video: self.video,
            title: truncated(self.title, 200),
            offset_micros,
        })
    }
}

/// What is heard while media is linked: the recording, the video, or the song's own tracks.
///
/// The three source toggles of older payloads (`hear`) only choose what their builds played;
/// since the Audio and Video rows, the rows' mute and solo decide, together with the song's
/// own track mute and solo. `hear` is still written for older builds and read to migrate
/// their choice into the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AudioSource {
    /// The video if one is linked, else the recording if one is available, else the song.
    #[default]
    Auto,
    /// The local or embedded recording (the video is silent).
    Recording,
    /// The recording and the song's own tracks together (the video is silent).
    Both,
    /// The recording and the video together (the song is silent).
    RecordingVideo,
    /// The recording, the video and the song's own tracks together.
    RecordingVideoSong,
    /// The YouTube video (the recording and the song are silent).
    Video,
    /// The video and the song's own tracks together (the recording is silent).
    VideoSong,
    /// The song's synthesized tracks (the recording and the video are silent).
    Song,
    /// Nothing: neither the media nor the song's tracks are heard.
    Silent,
}

impl AudioSource {
    fn is_auto(&self) -> bool {
        *self == AudioSource::Auto
    }
}

/// The three source toggles in the strip: the recording, the video, and the score. They
/// mirror the rows and the score's global mute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceToggle {
    Recording,
    Video,
    Song,
}

/// What [`MediaState::heard`] actually resolves to: the media sources and/or the song.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    pub(crate) recording: bool,
    pub(crate) video: bool,
    pub(crate) song: bool,
}

impl Heard {
    /// Nothing is heard.
    pub(crate) fn silent() -> Self {
        Heard::default()
    }

    /// Only the recording.
    pub(crate) fn recording() -> Self {
        Heard {
            recording: true,
            ..Heard::default()
        }
    }

    /// Only the video.
    pub(crate) fn video() -> Self {
        Heard {
            video: true,
            ..Heard::default()
        }
    }

    /// Only the song's own tracks.
    pub(crate) fn song() -> Self {
        Heard {
            song: true,
            ..Heard::default()
        }
    }

    /// The recording and the song together.
    pub(crate) fn recording_and_song() -> Self {
        Heard {
            recording: true,
            song: true,
            ..Heard::default()
        }
    }

    /// The video and the song together.
    pub(crate) fn video_and_song() -> Self {
        Heard {
            video: true,
            song: true,
            ..Heard::default()
        }
    }

    /// The recording and the video together.
    pub(crate) fn recording_and_video() -> Self {
        Heard {
            recording: true,
            video: true,
            ..Heard::default()
        }
    }
}

/// What is actually heard of `media` when a chosen source cannot play: a recording that is
/// linked but not read (a file from another computer, or one still decoding) and a video
/// this build cannot show fall back to the score, so a song opened elsewhere is never
/// silent. A Master mute is the user's own choice and stays.
pub(crate) fn heard_playable(
    media: &MediaState,
    recording_loaded: bool,
    video_available: bool,
) -> Heard {
    let mut heard = media.heard();
    let mut unplayable = false;
    if heard.recording && !recording_loaded {
        heard.recording = false;
        unplayable = true;
    }
    if heard.video && !video_available {
        heard.video = false;
        unplayable = true;
    }
    if unplayable && !media.song_muted && !heard.song && !heard.recording && !heard.video {
        heard.song = true;
    }
    heard
}

/// One sync point: a beat of the score pinned to a time in the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MediaPoint {
    /// The measure, zero-based (shown one-based).
    pub measure: usize,
    /// The beat in voice 1 of the first track, zero-based.
    #[serde(default)]
    pub beat: usize,
    /// Which played pass of the measure, zero for its first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub occurrence: usize,
    /// The time in the recording, in microseconds; negative when the bar starts before the
    /// recording does (a pickup bar's rests, not recorded).
    pub media_micros: i64,
    /// Placed by the automatic sync (not by hand): a new automatic sync may move it, while
    /// the points placed by hand guide it and stay.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto: bool,
}

impl MediaPoint {
    /// The point on the piece's clock, which starts `lead` microseconds before the
    /// recording.
    fn sync_point(self, lead: u64) -> SyncPoint {
        SyncPoint {
            measure: MeasureIndex::new(self.measure),
            beat: BeatIndex::new(self.beat),
            occurrence: self.occurrence,
            media_micros: u64::try_from(self.media_micros.saturating_add_unsigned(lead))
                .unwrap_or(0),
        }
    }
}

/// The song's linked media: the recording it is synced to, an optional video layer, what is
/// heard, and how the score follows.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(from = "RawMediaState")]
pub(crate) struct MediaState {
    /// The recording, if one is linked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<MediaSource>,
    /// Whether [`MediaState::source`]'s path is the song's-relative or absolute.
    #[serde(default, skip_serializing_if = "PathBase::is_absolute")]
    pub source_base: PathBase,
    /// The absolute path kept beside a song-relative one, to find the file when the song's
    /// folder did not move with it. Empty for an absolute source.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_absolute: String,
    /// The YouTube videos played beside the recording; one is active at a time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<VideoLink>,
    /// Which of [`MediaState::videos`] is shown and heard (its offset applies).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub active_video: usize,
    /// Whether the score's own tracks are muted as a whole (the Master row's mute).
    #[serde(default, skip_serializing_if = "is_false")]
    pub song_muted: bool,
    /// Whether only the score is heard (the Master row's solo): both media rows go silent.
    #[serde(default, skip_serializing_if = "is_false")]
    pub song_soloed: bool,
    /// Whether the song plays in its start tempo throughout (the tempo lane's switch).
    /// Guitar Pro has no such switch: there the changes always play.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tempo_off: bool,
    /// What is heard while the media is linked.
    #[serde(skip_serializing_if = "AudioSource::is_auto")]
    pub hear: AudioSource,
    /// Playback follows the media; off, the score plays at its own tempo.
    pub enabled: bool,
    /// The recording's level (the Audio row), and its old top-level `volume`/`mute`.
    pub recording: Level,
    /// How far the recording is transposed.
    #[serde(default, skip_serializing_if = "Pitch::is_default")]
    pub pitch: Pitch,
    /// The recording's effects (an EQ, a compressor…), before its level. `None`: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<Box<ChainSetting>>,
    /// The video's level (the Video row).
    #[serde(default, skip_serializing_if = "Level::is_default")]
    pub video_level: Level,
    /// The band kept to a click: Sync Automatically spaces the bars between those placed
    /// by hand by the written tempo, instead of where the music puts them.
    #[serde(skip_serializing_if = "is_false")]
    pub steady: bool,
    /// The colors of the Audio, Video and Master rows.
    #[serde(default, skip_serializing_if = "RowColors::is_default")]
    pub colors: RowColors,
    /// Whether Save puts a recording linked from a file of its own into the song's file, as
    /// its Guitar Pro 8 backing track. `None`: never chosen, the file keeps what it has;
    /// `Some(false)`: the file is to hold no recording.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_file: Option<bool>,
    /// The sync points, in the order they are heard (recording time).
    pub points: Vec<MediaPoint>,
}

/// A row of the grid that is no track of the song, but has a color all the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColorRow {
    Audio,
    Video,
    Master,
}

/// The colors chosen for those rows (`rrggbb`); a row without one has the usual look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct RowColors {
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    master: Option<u32>,
}

impl RowColors {
    pub(crate) fn get(self, row: ColorRow) -> Option<TrackColor> {
        let color = match row {
            ColorRow::Audio => self.audio,
            ColorRow::Video => self.video,
            ColorRow::Master => self.master,
        };
        color.map(TrackColor::new)
    }

    pub(crate) fn set(&mut self, row: ColorRow, color: Option<TrackColor>) {
        let own = match row {
            ColorRow::Audio => &mut self.audio,
            ColorRow::Video => &mut self.video,
            ColorRow::Master => &mut self.master,
        };
        *own = color.map(TrackColor::rgb);
    }

    fn is_default(&self) -> bool {
        *self == RowColors::default()
    }
}

/// The payload as it is read, including the old `volume`/`mute` and `muted` forms;
/// [`MediaState`] is built from it so both forms are understood.
#[derive(Debug, Deserialize)]
#[serde(default)]
struct RawMediaState {
    source: Option<MediaSource>,
    source_base: PathBase,
    source_absolute: String,
    video: Option<VideoLink>,
    videos: Vec<VideoLink>,
    active_video: usize,
    /// The score's global mute, and whether a newer build wrote the rows (then their
    /// levels are authoritative; older payloads are migrated from `hear`).
    #[serde(default)]
    song_muted: bool,
    #[serde(default)]
    song_soloed: bool,
    #[serde(default)]
    tempo_off: bool,
    #[serde(default)]
    rows: bool,
    hear: Option<AudioSource>,
    /// The old "hear the song" switch (`muted` in old payloads).
    muted: Option<bool>,
    /// The recording's and video's old shared mute.
    #[serde(default)]
    mute: bool,
    /// The recording's level in the new shape (it overrides the top-level fields).
    recording: Option<Level>,
    pitch: Pitch,
    chain: Option<Box<ChainSetting>>,
    /// The video's level.
    video_level: Option<Level>,
    enabled: bool,
    volume: f32,
    steady: bool,
    colors: RowColors,
    in_file: Option<bool>,
    points: Vec<MediaPoint>,
    /// The points as a share link writes them ([`pack_points`]), when `points` is empty.
    packed_points: Vec<Vec<i64>>,
}

impl Default for RawMediaState {
    fn default() -> Self {
        RawMediaState {
            source: None,
            source_base: PathBase::Absolute,
            source_absolute: String::new(),
            video: None,
            videos: Vec::new(),
            active_video: 0,
            song_muted: false,
            song_soloed: false,
            tempo_off: false,
            hear: None,
            muted: None,
            mute: false,
            rows: false,
            recording: None,
            pitch: Pitch::default(),
            chain: None,
            video_level: None,
            enabled: true,
            volume: 1.0,
            steady: false,
            colors: RowColors::default(),
            in_file: None,
            points: Vec::new(),
            packed_points: Vec::new(),
        }
    }
}

impl From<RawMediaState> for MediaState {
    fn from(raw: RawMediaState) -> Self {
        // The old switch: `muted` meant "hear the song's tracks".
        let hear = raw.hear.unwrap_or(if raw.muted == Some(true) {
            AudioSource::Song
        } else {
            AudioSource::Auto
        });
        let videos = if raw.videos.is_empty() {
            raw.video.into_iter().collect()
        } else {
            raw.videos
        };
        let active_video = raw.active_video.min(videos.len().saturating_sub(1));
        let has_source = raw.source.is_some();
        let has_video = !videos.is_empty();
        let mut recording = raw.recording.unwrap_or(Level {
            volume: raw.volume,
            muted: raw.mute,
            soloed: false,
        });
        let mut video_level = raw.video_level.unwrap_or_default();
        let mut song_muted = raw.song_muted;
        if !raw.rows {
            // An older payload chose with `hear` (its source toggles). Turn that choice into
            // the rows' mute states, so the rows control playback from now on. A score the
            // old choice left out starts globally muted; the notes toggle re-enables it.
            let chosen = MediaState {
                source: raw.source.clone(),
                videos: videos.clone(),
                hear,
                ..MediaState::default()
            }
            .chosen();
            if has_source && !chosen.recording {
                recording.muted = true;
            }
            if has_video && (!chosen.video || raw.mute) {
                video_level.muted = true;
            }
            song_muted |= !chosen.song;
        }
        MediaState {
            source: raw.source,
            source_base: raw.source_base,
            source_absolute: raw.source_absolute,
            videos,
            active_video,
            song_muted,
            song_soloed: raw.song_soloed,
            tempo_off: raw.tempo_off,
            hear,
            enabled: raw.enabled,
            // The old top-level volume/mute were the recording's and the video's shared
            // level; they now belong to the recording's row.
            recording,
            pitch: raw.pitch,
            chain: raw.chain,
            video_level,
            steady: raw.steady,
            colors: raw.colors,
            in_file: raw.in_file,
            points: if raw.points.is_empty() {
                unpack_points(&raw.packed_points)
                    .into_iter()
                    .map(|(point, _)| point)
                    .collect()
            } else {
                raw.points
            },
        }
    }
}

/// The most points a packed list is read for (as many as playback takes).
const MAX_PACKED_POINTS: usize = MAX_SYNC_POINTS;

/// A packed point's flag: placed by the automatic sync.
const PACKED_AUTO: i64 = 1;
/// A packed point's flag: the automatic points between it and the one before were left
/// out, to be rebuilt ([`super::media_link`]).
const PACKED_FILLED: i64 = 2;

/// `micros` as a share link sends it: whole milliseconds.
fn link_millis(micros: i64) -> i64 {
    micros.saturating_add(500).div_euclid(1000)
}

/// `points` as a share link writes them (each with whether the points before it were left
/// out), a few small numbers each: `[measure step, time step]`, then the flags
/// ([`PACKED_AUTO`], [`PACKED_FILLED`]), then the beat and the pass when either is not 0 (or more follows). A
/// step is the difference to the point before (the first counts from 0), and the time is
/// in milliseconds: a fifth of the characters of the points as saved, at most half a
/// millisecond off. The last two points say how fast the rest of the song goes, where that
/// half would add up from beat to beat: they end with the microseconds the milliseconds
/// leave out (an older build does not read them).
fn pack_points(points: &[(MediaPoint, bool)]) -> Vec<Vec<i64>> {
    let mut previous = (0_i64, 0_i64);
    let exact_from = points.len().saturating_sub(2);
    points
        .iter()
        .enumerate()
        .map(|(index, &(point, filled))| {
            let measure = i64::try_from(point.measure).unwrap_or(i64::MAX);
            let millis = link_millis(point.media_micros);
            let mut packed = vec![
                measure.saturating_sub(previous.0),
                millis.saturating_sub(previous.1),
            ];
            previous = (measure, millis);
            let left_out = point
                .media_micros
                .saturating_sub(millis.saturating_mul(1000));
            let exact = index >= exact_from && left_out != 0;
            let place = point.beat != 0 || point.occurrence != 0 || exact;
            let flags =
                if point.auto { PACKED_AUTO } else { 0 } | if filled { PACKED_FILLED } else { 0 };
            if flags != 0 || place {
                packed.push(flags);
            }
            if place {
                packed.push(i64::try_from(point.beat).unwrap_or(i64::MAX));
                packed.push(i64::try_from(point.occurrence).unwrap_or(i64::MAX));
            }
            if exact {
                packed.push(left_out);
            }
            packed
        })
        .collect()
}

/// The points of a packed list ([`pack_points`]), each with whether the points before it
/// were left out; a point that does not read (a measure below 0, too few numbers) is
/// skipped.
fn unpack_points(packed: &[Vec<i64>]) -> Vec<(MediaPoint, bool)> {
    let mut previous = (0_i64, 0_i64);
    packed
        .iter()
        .take(MAX_PACKED_POINTS)
        .filter_map(|numbers| {
            let (&measure_step, &time_step) = (numbers.first()?, numbers.get(1)?);
            previous = (
                previous.0.saturating_add(measure_step),
                previous.1.saturating_add(time_step),
            );
            let number = |at: usize| {
                numbers
                    .get(at)
                    .and_then(|value| usize::try_from(*value).ok())
                    .unwrap_or(0)
            };
            let flags = numbers.get(2).copied().unwrap_or(0);
            let left_out = numbers.get(5).copied().unwrap_or(0).clamp(-500, 500);
            Some((
                MediaPoint {
                    measure: usize::try_from(previous.0).ok()?,
                    beat: number(3),
                    occurrence: number(4),
                    media_micros: previous.1.saturating_mul(1000).saturating_add(left_out),
                    auto: flags & PACKED_AUTO != 0,
                },
                flags & PACKED_FILLED != 0,
            ))
        })
        .collect()
}

impl Default for MediaState {
    fn default() -> Self {
        MediaState {
            source: None,
            source_base: PathBase::Absolute,
            source_absolute: String::new(),
            videos: Vec::new(),
            active_video: 0,
            song_muted: false,
            song_soloed: false,
            tempo_off: false,
            hear: AudioSource::Auto,
            enabled: true,
            recording: Level::default(),
            pitch: Pitch::default(),
            chain: None,
            video_level: Level::default(),
            steady: false,
            colors: RowColors::default(),
            in_file: None,
            points: Vec::new(),
        }
    }
}

/// The payload as it is written: the recording's level stays in the old top-level
/// `volume`/`mute` while they can express it, and the new per-source shape is written only
/// when it differs (the recording is soloed, or the video's level is not the default), so a
/// song that never used the new rows keeps the payload it had.
#[derive(Serialize)]
struct WrittenMediaState<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    source: &'a Option<MediaSource>,
    #[serde(skip_serializing_if = "PathBase::is_absolute")]
    source_base: PathBase,
    #[serde(skip_serializing_if = "String::is_empty")]
    source_absolute: &'a String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    videos: &'a Vec<VideoLink>,
    #[serde(skip_serializing_if = "is_zero")]
    active_video: usize,
    #[serde(skip_serializing_if = "is_false")]
    song_muted: bool,
    #[serde(skip_serializing_if = "is_false")]
    song_soloed: bool,
    #[serde(skip_serializing_if = "is_false")]
    tempo_off: bool,
    #[serde(skip_serializing_if = "AudioSource::is_auto")]
    hear: AudioSource,
    /// Always true: this build wrote the Audio and Video rows.
    rows: bool,
    enabled: bool,
    volume: f32,
    #[serde(skip_serializing_if = "is_false")]
    mute: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<&'a Level>,
    #[serde(skip_serializing_if = "Pitch::is_default")]
    pitch: Pitch,
    #[serde(skip_serializing_if = "Option::is_none")]
    chain: Option<&'a ChainSetting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_level: Option<&'a Level>,
    #[serde(skip_serializing_if = "is_false")]
    steady: bool,
    #[serde(skip_serializing_if = "RowColors::is_default")]
    colors: RowColors,
    #[serde(skip_serializing_if = "Option::is_none")]
    in_file: Option<bool>,
    points: &'a Vec<MediaPoint>,
}

impl Serialize for MediaState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        WrittenMediaState {
            source: &self.source,
            source_base: self.source_base,
            source_absolute: &self.source_absolute,
            videos: &self.videos,
            active_video: self.active_video,
            song_muted: self.song_muted,
            song_soloed: self.song_soloed,
            tempo_off: self.tempo_off,
            hear: self.hear,
            rows: true,
            enabled: self.enabled,
            volume: self.recording.volume,
            mute: self.recording.muted,
            // The old fields express the recording while it is not soloed.
            recording: self.recording.soloed.then_some(&self.recording),
            pitch: self.pitch,
            chain: self.chain.as_deref(),
            video_level: (!self.video_level.is_default()).then_some(&self.video_level),
            steady: self.steady,
            colors: self.colors,
            in_file: self.in_file,
            points: &self.points,
        }
        .serialize(serializer)
    }
}

/// The media state a share link carries, of `json` as the song keeps it: the video, its
/// offset and what is heard go along with the sync points; a local recording (its path may
/// name the sender's folders) or an embedded backing track (the link holds no audio) does
/// not. A link therefore carries the YouTube video and the sync, so a recipient can hear the
/// video without owning the recording the points were made against.
/// `song` is the song the link sends: the automatic points it plays where they are anyway
/// are left out ([`super::media_link`]).
pub(crate) fn shareable(json: Option<String>, song: &Song) -> Option<String> {
    let state = MediaState::from_json(json.as_deref()?)?;
    if state.videos.is_empty() && state.points.is_empty() && !state.tempo_off {
        return None;
    }
    let mut state = MediaState {
        source: None,
        source_base: PathBase::Absolute,
        source_absolute: String::new(),
        in_file: None,
        // Older builds read `hear`; the video is what a share link can carry now.
        hear: AudioSource::Auto,
        ..state
    };
    // The recording does not travel: its row is silent and the video's is heard.
    state.recording.muted = true;
    state.recording.soloed = false;
    state.pitch = Pitch::default();
    state.chain = None;
    state.video_level.muted = false;
    // A score solo would silence the video the link carries.
    state.song_soloed = false;
    Some(state.to_share_json(song))
}

/// `json` with only the videos `keep` flags (one per video; a video past its end is kept);
/// the active video stays active when kept, else the first video kept is. `None` when
/// `json` is no media state.
pub(crate) fn with_videos(json: &str, keep: &[bool]) -> Option<String> {
    let mut state = MediaState::from_json(json)?;
    let active = state.active_video;
    let kept: Vec<(usize, VideoLink)> = std::mem::take(&mut state.videos)
        .into_iter()
        .enumerate()
        .filter(|(index, _)| keep.get(*index).copied().unwrap_or(true))
        .collect();
    state.active_video = kept
        .iter()
        .position(|(index, _)| *index == active)
        .unwrap_or(0);
    state.videos = kept.into_iter().map(|(_, video)| video).collect();
    Some(state.to_json())
}

/// The media payload of a song opened from a link, with the sync points the link left out
/// rebuilt from `song`; `None` when it left none out (or `json` is no link's payload).
pub(crate) fn with_rebuilt_link_points(json: &str, song: &Song) -> Option<String> {
    let mut value: serde_json::Value = serde_json::from_str(json).ok()?;
    let object = value.as_object_mut()?;
    let packed: Vec<Vec<i64>> =
        serde_json::from_value(object.get("packed_points")?.clone()).ok()?;
    let sent = unpack_points(&packed);
    if !sent.iter().any(|(_, filled)| *filled) {
        return None;
    }
    let points = super::media_link::expanded(&sent, song);
    let _ = object.remove("packed_points");
    let _ = object.insert("points".to_owned(), serde_json::to_value(points).ok()?);
    Some(value.to_string())
}

/// Where in the video the recording's `recording_micros` lies, if it has reached the video;
/// `None` while it is before the video's start (a negative offset).
pub(crate) fn video_micros_at(recording_micros: i64, offset_micros: i64) -> Option<i64> {
    let at = recording_micros.saturating_add(offset_micros);
    let limit = i64::try_from(MAX_MEDIA_MICROS).unwrap_or(i64::MAX);
    (at >= 0 && at <= limit).then_some(at)
}

/// The offset that puts the video's `video_micros` at the recording's `recording_micros`,
/// inside the media limit.
pub(crate) fn offset_for_pin(video_micros: i64, recording_micros: i64) -> i64 {
    let limit = i64::try_from(MAX_MEDIA_MICROS).unwrap_or(i64::MAX);
    video_micros
        .saturating_sub(recording_micros)
        .clamp(-limit, limit)
}

impl MediaState {
    /// The active video, if the song links any.
    pub(crate) fn active_video(&self) -> Option<&VideoLink> {
        self.videos.get(self.active_video)
    }

    /// The active video, to change its offset or make another link active.
    pub(crate) fn active_video_mut(&mut self) -> Option<&mut VideoLink> {
        let index = self.active_video;
        self.videos.get_mut(index)
    }

    /// Whether the song links any video.
    pub(crate) fn has_video(&self) -> bool {
        !self.videos.is_empty()
    }

    /// Whether the recording is the song file's own backing track.
    pub(crate) fn embedded(&self) -> bool {
        matches!(self.source, Some(MediaSource::Embedded { .. }))
    }

    /// Whether Save puts the linked recording into the song's file.
    pub(crate) fn saved_in_file(&self) -> bool {
        self.in_file == Some(true) && matches!(self.source, Some(MediaSource::Local { .. }))
    }

    /// The media state `song` carries, or `None` when it has none (or one that does not
    /// read).
    pub(crate) fn of_song(song: &Song) -> Option<Self> {
        Self::from_json(song.media_state()?)
    }

    /// Reads and sanitizes a payload; `None` if it is not a media state at all.
    pub(crate) fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str::<MediaState>(json)
            .ok()
            .map(MediaState::sanitized)
    }

    /// The payload a share link carries: as [`MediaState::to_json`], the points packed
    /// ([`pack_points`]).
    fn to_share_json(&self, song: &Song) -> String {
        let Ok(mut value) = serde_json::to_value(self) else {
            return "{}".to_owned();
        };
        if let Some(object) = value.as_object_mut() {
            // No recording travels, so its level means nothing to the recipient; following
            // the media is what a reader assumes when `enabled` is missing.
            let _ = object.remove("volume");
            let _ = object.remove("mute");
            if self.enabled {
                let _ = object.remove("enabled");
            }
            // The player reports a video's title once it loads it: the link needs only ids.
            if let Some(videos) = object.get_mut("videos").and_then(|v| v.as_array_mut()) {
                for video in videos.iter_mut().filter_map(|video| video.as_object_mut()) {
                    let _ = video.remove("title");
                }
            }
            let _ = object.remove("points");
            if !self.points.is_empty() {
                let _ = object.insert(
                    "packed_points".to_owned(),
                    serde_json::json!(pack_points(&super::media_link::thinned(
                        &self.points,
                        song,
                        |micros| link_millis(micros).saturating_mul(1000),
                    ))),
                );
            }
        }
        value.to_string()
    }

    /// The payload saved for this state.
    pub(crate) fn to_json(&self) -> String {
        // Serializing plain data cannot fail; an empty object reads back as the default.
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// The state with every value inside its bounds: the volume clamped, a broken source or
    /// video dropped, points past the media limit dropped, the points sorted and at most
    /// [`MAX_SYNC_POINTS`] of them.
    fn sanitized(mut self) -> Self {
        self.source = self.source.and_then(MediaSource::sanitized);
        self.source_absolute = truncated(std::mem::take(&mut self.source_absolute), MAX_PATH_BYTES);
        // Only a local recording can be song-relative; nothing else keeps a fallback.
        if !matches!(self.source, Some(MediaSource::Local { .. })) {
            self.source_base = PathBase::Absolute;
            self.source_absolute.clear();
        } else if self.source_base == PathBase::Absolute {
            self.source_absolute.clear();
        }
        self.videos = self
            .videos
            .into_iter()
            .filter_map(VideoLink::sanitized)
            .collect();
        self.active_video = self.active_video.min(self.videos.len().saturating_sub(1));
        self.recording = self.recording.sanitized();
        self.pitch = self.pitch.sanitized();
        if let Some(chain) = &mut self.chain {
            chain.sanitize();
        }
        self.chain = self
            .chain
            .filter(|chain| **chain != ChainSetting::default());
        self.video_level = self.video_level.sanitized();
        self.points.retain(|point| {
            (-MAX_LEAD_MICROS..=MAX_MEDIA_MICROS as i64).contains(&point.media_micros)
        });
        self.points.truncate(MAX_SYNC_POINTS);
        self.points.sort_by_key(|point| {
            (
                point.media_micros,
                point.measure,
                point.occurrence,
                point.beat,
            )
        });
        self
    }

    /// What is heard: the Audio and Video rows' mute and solo, and the score's own tracks
    /// and Master row. A soloed source is heard alone. A solo only counts while its source
    /// is unmuted, so muting every source if nothing else is soloed brings the score back.
    /// With the audio switched off, only the score plays.
    pub(crate) fn heard(&self) -> Heard {
        if !self.enabled {
            return Heard {
                song: !self.song_muted,
                ..Heard::default()
            };
        }
        let recording = self.source.is_some();
        let video = !self.videos.is_empty();
        // A mute wins over a solo: a muted source with its solo still set (an old payload)
        // does not keep the others silent.
        let recording_solo = recording && self.recording.soloed && !self.recording.muted;
        let video_solo = video && self.video_level.soloed && !self.video_level.muted;
        let song_solo = self.song_soloed && !self.song_muted;
        let soloed = recording_solo || video_solo || song_solo;
        Heard {
            recording: recording && !self.recording.muted && (!soloed || recording_solo),
            video: video && !self.video_level.muted && (!soloed || video_solo),
            song: !self.song_muted && (!soloed || song_solo),
        }
    }

    /// Why the score's tracks are silent, when they are: what to tell the user hovering a
    /// track that is greyed as if muted. `None` while the score is heard.
    pub(crate) fn song_silence(&self) -> Option<&'static str> {
        if self.song_muted {
            return Some("Master is muted");
        }
        if !self.enabled {
            return None;
        }
        let recording = self.source.is_some() && self.recording.soloed && !self.recording.muted;
        let video = !self.videos.is_empty() && self.video_level.soloed && !self.video_level.muted;
        match (recording, video) {
            (true, true) => Some("Audio and Video are soloed"),
            (true, false) => Some("Audio is soloed"),
            (false, true) => Some("Video is soloed"),
            (false, false) => None,
        }
    }

    /// The state after the Master row's mute: the score's notes go silent (their own mute
    /// and solo are kept), or come back. A muted score cannot stay soloed.
    pub(crate) fn song_mute_toggled(&self) -> Self {
        let mut next = self.clone();
        next.song_muted = !next.song_muted;
        if next.song_muted {
            next.song_soloed = false;
        }
        next
    }

    /// What stays when the song has no recording and no video any more: the rows' colors, the
    /// tempo switch, and that the file is to hold no recording. `None` when that is nothing.
    pub(crate) fn without_media(&self) -> Option<Self> {
        let kept = MediaState {
            tempo_off: self.tempo_off,
            colors: self.colors,
            in_file: self.in_file,
            ..MediaState::default()
        };
        (kept != MediaState::default()).then_some(kept)
    }

    /// The state with the song's tempo changes heard or not.
    pub(crate) fn with_tempo(&self, on: bool) -> Self {
        MediaState {
            tempo_off: !on,
            ..self.clone()
        }
    }

    /// The state after the Master row's solo: only the score is heard (both media rows go
    /// silent without losing their levels), or the other sources come back.
    pub(crate) fn song_solo_toggled(&self) -> Self {
        let mut next = self.clone();
        next.song_soloed = !next.song_soloed;
        if next.song_soloed {
            next.song_muted = false;
        }
        next
    }

    /// The choice an older payload's `hear` made, before the rows existed: what its source
    /// toggles were on for. Read to migrate `hear` into the rows.
    fn chosen(&self) -> Heard {
        let recording = self.source.is_some();
        let video = !self.videos.is_empty();
        let auto = automatic(recording, video);
        match self.hear {
            AudioSource::Auto => auto,
            AudioSource::Recording if recording => Heard::recording(),
            AudioSource::Both if recording => Heard::recording_and_song(),
            AudioSource::RecordingVideo => match (recording, video) {
                (true, true) => Heard::recording_and_video(),
                (true, false) => Heard::recording(),
                (false, true) => Heard::video(),
                (false, false) => auto,
            },
            AudioSource::RecordingVideoSong => match (recording, video) {
                (true, true) => Heard {
                    recording: true,
                    video: true,
                    song: true,
                },
                (true, false) => Heard::recording_and_song(),
                (false, true) => Heard::video_and_song(),
                (false, false) => Heard::song(),
            },
            AudioSource::Video if video => Heard::video(),
            AudioSource::VideoSong if video => Heard::video_and_song(),
            AudioSource::Song => Heard::song(),
            AudioSource::Silent => Heard::silent(),
            // A choice whose source is not there falls back to what is.
            AudioSource::Recording
            | AudioSource::Both
            | AudioSource::Video
            | AudioSource::VideoSong => auto,
        }
    }

    /// The state after clicking one of the three source toggles. They mirror the rows: a
    /// source that is heard turns off, one that is not turns on, and a solo ends.
    pub(crate) fn source_toggle(&self, toggle: SourceToggle) -> Self {
        let heard = self.heard();
        let mut next = self.clone();
        next.recording.soloed = false;
        next.video_level.soloed = false;
        next.song_soloed = false;
        match toggle {
            SourceToggle::Recording => next.recording.muted = heard.recording,
            SourceToggle::Video => next.video_level.muted = heard.video,
            SourceToggle::Song => next.song_muted = heard.song,
        }
        next
    }

    /// The sync points playback follows, on the piece's clock (see [`MediaState::lead`]):
    /// none while the link is off or no point is set.
    pub(crate) fn sync_points(&self) -> Vec<SyncPoint> {
        if !self.enabled {
            return Vec::new();
        }
        let lead = self.lead();
        self.points
            .iter()
            .map(|point| point.sync_point(lead))
            .collect()
    }

    /// How long the piece plays before the recording starts, in microseconds: as far as
    /// the earliest point lies before it (a pickup bar), else 0. The piece's clock is the
    /// recording's moved by this.
    pub(crate) fn lead(&self) -> u64 {
        self.points
            .iter()
            .map(|point| point.media_micros)
            .min()
            .filter(|earliest| *earliest < 0)
            .map_or(0, i64::unsigned_abs)
    }

    /// The local recording's paths: the song-relative candidate (with `song_dir`) and the
    /// absolute fallback. Only one of the two may be there. `None` when no local recording
    /// is linked.
    pub(crate) fn local_paths(
        &self,
        song_dir: Option<&Path>,
    ) -> Option<(Option<PathBuf>, Option<PathBuf>)> {
        let Some(MediaSource::Local { path, .. }) = &self.source else {
            return None;
        };
        let absolute = PathBuf::from(&self.source_absolute);
        let absolute = (!absolute.as_os_str().is_empty()).then_some(absolute);
        match self.source_base {
            PathBase::Absolute => {
                let path = PathBuf::from(path);
                (!path.as_os_str().is_empty()).then_some((None, Some(path)))
            }
            PathBase::Song => {
                let relative = song_dir.and_then(|dir| resolve_song_path(dir, path));
                (relative.is_some() || absolute.is_some()).then_some((relative, absolute))
            }
        }
    }
}

/// The automatic choice: the video if one is linked, else the recording, else the song.
fn automatic(recording: bool, video: bool) -> Heard {
    if video {
        Heard::video()
    } else if recording {
        Heard::recording()
    } else {
        Heard::song()
    }
}

/// `stored`, a path written relative to a song's folder, joined onto `song_dir`; `None`
/// for an empty, over-long or absolute path, a network path, or a drive. Both separators
/// are accepted, so a song written on Windows resolves on Linux and the other way round.
pub(crate) fn resolve_song_path(song_dir: &Path, stored: &str) -> Option<PathBuf> {
    let components = stored_components(stored)?;
    if components.is_empty() || components.len() > MAX_PATH_COMPONENTS {
        return None;
    }
    // A drive (`C:`) is absolute, never relative to the song.
    if components
        .first()
        .is_some_and(|part| part.len() == 2 && part.ends_with(':'))
    {
        return None;
    }
    let mut path = song_dir.to_path_buf();
    let mut ups = 0_usize;
    for part in components {
        if part == ".." {
            ups = ups.saturating_add(1);
            if ups > MAX_PATH_UPS || !path.pop() {
                return None;
            }
        } else if part.is_empty() {
            return None;
        } else {
            path.push(part);
        }
    }
    Some(path)
}

/// `audio` written relative to `song_dir` (an absolute folder), with `/` separators, when
/// it lies under that folder or in one beside it; `None` otherwise (another drive, a
/// network path, a folder further away, or a path that is not absolute).
pub(crate) fn relative_between(song_dir: &Path, audio: &Path) -> Option<String> {
    let song = components_of(song_dir)?;
    let sound = components_of(audio)?;
    if song.is_empty()
        || sound.is_empty()
        || song.len() > MAX_PATH_COMPONENTS
        || sound.len() > MAX_PATH_COMPONENTS
        || sound.iter().any(|part| part == "..")
    {
        return None;
    }
    // The roots (a Unix `/`, a Windows drive) must be the same.
    if song.first() != sound.first() {
        return None;
    }
    let common = song
        .iter()
        .zip(&sound)
        .take_while(|(mine, theirs)| mine == theirs)
        .count();
    let ups = song.len().checked_sub(common)?;
    if ups > MAX_PATH_UPS {
        return None;
    }
    let mut parts: Vec<&str> = std::iter::repeat_n("..", ups).collect();
    parts.extend(sound.get(common..)?.iter().map(String::as_str));
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The components of a stored relative path, split on both `/` and `\`. `None` for a
/// network path (`\\server\share`, never resolved on Linux).
fn stored_components(stored: &str) -> Option<Vec<String>> {
    let stored = stored.replace('\\', "/");
    if stored.starts_with("//") || stored.starts_with('/') {
        return None;
    }
    let mut components = Vec::new();
    for part in stored.split('/') {
        match part {
            "" | "." => {}
            ".." => components.push("..".to_owned()),
            _ if components.len() >= MAX_PATH_COMPONENTS => return None,
            _ => components.push(part.to_owned()),
        }
    }
    Some(components)
}

/// The string form of every component of an absolute path, its root or drive first.
fn components_of(path: &Path) -> Option<Vec<String>> {
    if !path.is_absolute() {
        return None;
    }
    Some(
        path.components()
            .filter_map(|component| match component {
                Component::Prefix(prefix) => {
                    Some(format!("prefix:{}", prefix.as_os_str().to_string_lossy()))
                }
                Component::RootDir => Some("root".to_owned()),
                Component::CurDir => None,
                Component::ParentDir => Some("..".to_owned()),
                Component::Normal(name) => name.to_str().map(str::to_owned),
            })
            .collect::<Vec<String>>(),
    )
}

/// `text` cut to at most `max` bytes, at a character boundary.
fn truncated(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        text.truncate(end);
    }
    text
}

/// Whether `id` has the form of a YouTube video id.
fn youtube_id(id: &str) -> bool {
    id.len() == YOUTUBE_ID_LENGTH
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song as Save and Share Link write it: `media` in the app's state block of its
    /// notes.
    pub(super) fn shared_song(media: Option<String>) -> Song {
        use super::super::song_state::{SongState, encode};
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("a song");
        let state = SongState::new(
            Vec::new(),
            Default::default(),
            Vec::new(),
            shareable(media, &song),
        );
        song.with_notes(encode(None, state.as_ref()))
    }

    /// The song a share link opens as (decoded and its state block applied, as Open does).
    pub(super) fn through_a_link(song: &Song) -> Song {
        let payload = gscore_io::share_bytes(song).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        super::super::files::with_song_state(read)
    }

    /// A short song with no media, for the tests that share a state.
    pub(super) fn test_song() -> Song {
        gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("a song")
    }

    pub(super) fn point(measure: usize, beat: usize, media_micros: i64) -> MediaPoint {
        MediaPoint {
            measure,
            beat,
            occurrence: 0,
            media_micros,
            auto: false,
        }
    }

    pub(super) fn video(offset_micros: i64) -> VideoLink {
        VideoLink {
            video: "aB3_dE5-gH7".to_owned(),
            title: String::new(),
            offset_micros,
        }
    }

    /// A share link packs the points into a few small numbers each and reads them back,
    /// at most half a millisecond off, the last two exactly; a damaged packed point is
    /// skipped.
    #[test]
    fn a_share_link_packs_the_points() {
        let points = vec![
            MediaPoint {
                measure: 0,
                beat: 0,
                occurrence: 0,
                media_micros: -250_400,
                auto: false,
            },
            MediaPoint {
                measure: 4,
                beat: 2,
                occurrence: 0,
                media_micros: 8_000_499,
                auto: true,
            },
            // A repeat plays measure 1 again: the measure steps back.
            MediaPoint {
                measure: 1,
                beat: 0,
                occurrence: 1,
                media_micros: 12_345_678,
                auto: false,
            },
        ];
        let packed = pack_points(
            &points
                .iter()
                .map(|point| (*point, false))
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            packed,
            vec![
                vec![0, -250],
                vec![4, 8250, 1, 2, 0, 499],
                vec![-3, 4346, 0, 0, 1, -322]
            ]
        );
        let read: Vec<MediaPoint> = unpack_points(&packed)
            .into_iter()
            .map(|(point, _)| point)
            .collect();
        assert_eq!(read.len(), points.len());
        for (read, written) in read.iter().zip(&points) {
            assert_eq!(
                (read.measure, read.beat, read.occurrence, read.auto),
                (
                    written.measure,
                    written.beat,
                    written.occurrence,
                    written.auto
                )
            );
            assert!((read.media_micros - written.media_micros).abs() <= 500);
        }
        assert_eq!(read[1..], points[1..]);
        // A step below measure 0 and a point with one number do not read.
        assert_eq!(unpack_points(&[vec![-1, 5], vec![3]]).len(), 0);
        // The link's payload has the packed form and reads as a state with the points.
        let state = MediaState {
            videos: vec![video(0)],
            points,
            ..MediaState::default()
        };
        let json = shareable(Some(state.to_json()), &test_song()).expect("shareable");
        assert!(json.contains("packed_points") && !json.contains("\"points\""));
        assert_eq!(MediaState::from_json(&json).expect("a state").points, read);
    }

    #[test]
    fn a_share_link_keeps_the_video_and_points_but_never_the_recording() {
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/home/someone/Music/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![video(-1_500_000)],
            hear: AudioSource::Recording,
            points: vec![point(0, 0, 1_500_000), point(2, 0, 5_000_000)],
            ..MediaState::default()
        };
        let opened = through_a_link(&shared_song(Some(state.to_json())));
        let shared = MediaState::of_song(&opened).expect("media travels");
        // The recording does not travel; the video, its offset and the points do, and the
        // video's row stays audible while the recording's has no source.
        assert_eq!(shared.source, None);
        assert_eq!(shared.videos, vec![video(-1_500_000)]);
        assert_eq!(shared.points, state.points);
        assert_eq!(shared.hear, AudioSource::Auto);
        assert_eq!(shared.heard(), Heard::video_and_song());
        assert!(
            !shared_song(Some(state.to_json()))
                .notes()
                .any(|notes| notes.contains("someone"))
        );

        // A recording with only sync points shares the points, and no media.
        let points = MediaState {
            source: Some(MediaSource::Embedded {
                name: "backing.mp3".to_owned(),
            }),
            points: vec![point(0, 0, 1_500_000)],
            ..MediaState::default()
        };
        let opened = through_a_link(&shared_song(Some(points.to_json())));
        let shared = MediaState::of_song(&opened).expect("the points travel");
        assert_eq!(shared.source, None);
        assert!(shared.videos.is_empty());
        assert_eq!(shared.points, points.points);
        assert_eq!(shared.heard(), Heard::song());

        // A recording without points or video has nothing to share.
        let only_recording = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            ..MediaState::default()
        };
        assert_eq!(
            shareable(Some(only_recording.to_json()), &test_song()),
            None
        );
    }

    #[test]
    fn the_old_muted_flag_is_read_as_the_song() {
        let song = MediaState::from_json(r#"{"muted":true,"source":{"kind":"local","path":"/x"}}"#)
            .expect("a state");
        assert_eq!(song.hear, AudioSource::Song);
        assert_eq!(song.heard(), Heard::song());
        // The old "hear the song" switch becomes a muted recording row.
        assert!(song.recording.muted);
        let state = MediaState::from_json(r#"{"muted":false}"#).expect("a state");
        assert_eq!(state.hear, AudioSource::Auto);
        assert_eq!(state.heard(), Heard::song());
    }

    #[test]
    fn the_recordings_transposition_is_kept_with_the_song_and_not_shared() {
        let mut state = MediaState::default();
        assert!(
            !state.to_json().contains("pitch"),
            "nothing written for none"
        );
        state.pitch = Pitch {
            semitones: -1,
            cents: 20,
            off: false,
        };
        state.videos.push(video(0));
        let json = state.to_json();
        assert_eq!(MediaState::from_json(&json).unwrap().pitch, state.pitch);
        assert_eq!(state.pitch.text(), "-1 semitone, +20 cents");
        assert!((state.pitch.total() + 0.8).abs() < 1e-6);
        let off = Pitch {
            off: true,
            ..state.pitch
        };
        assert_eq!(off.total(), 0.0);
        // A share link carries no recording, so nothing of how it is played either.
        let song = Song::new_score().unwrap();
        assert!(!shareable(Some(json), &song).unwrap().contains("pitch"));
        let wild = MediaState::from_json(r#"{"pitch":{"semitones":99,"cents":-700}}"#).unwrap();
        assert_eq!((wild.pitch.semitones, wild.pitch.cents), (12, -50));
    }

    #[test]
    fn the_recordings_effects_are_kept_with_the_song_and_not_shared() {
        use crate::chain_settings::{BlockChoice, BlockSetting};
        let mut state = MediaState::default();
        state.videos.push(video(0));
        let mut chain = ChainSetting::default();
        chain.blocks[1] = BlockSetting::of(BlockChoice::Eq);
        state.chain = Some(Box::new(chain));
        let json = state.to_json();
        assert_eq!(MediaState::from_json(&json).unwrap(), state);
        let song = Song::new_score().unwrap();
        assert!(!shareable(Some(json), &song).unwrap().contains("chain"));
        // Nothing is kept for an empty one.
        state.chain = Some(Box::default());
        let read = MediaState::from_json(&state.to_json()).unwrap();
        assert_eq!(read.chain, None);
        assert!(!read.to_json().contains("chain"));
    }

    #[test]
    fn the_old_volume_and_mute_are_read_into_the_recording() {
        let state = MediaState::from_json(
            r#"{"source":{"kind":"local","path":"/x"},"volume":0.5,"mute":true}"#,
        )
        .expect("a state");
        assert_eq!(state.recording.volume, 0.5);
        assert!(state.recording.muted);
        assert!(!state.recording.soloed);
        assert_eq!(state.video_level, Level::default());
        // A song that never used the new rows keeps the payload it had: no new keys.
        let json = state.to_json();
        assert!(!json.contains("\"recording\""), "{json}");
        assert!(!json.contains("\"video_level\""), "{json}");
        assert!(json.contains("\"volume\":0.5"), "{json}");
        assert!(json.contains("\"mute\":true"), "{json}");
    }

    #[test]
    fn per_source_levels_round_trip_in_the_new_shape() {
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![video(0)],
            recording: Level {
                volume: 0.25,
                muted: true,
                soloed: true,
            },
            pitch: Pitch::default(),
            video_level: Level {
                volume: 0.75,
                muted: false,
                soloed: true,
            },
            ..MediaState::default()
        };
        let json = state.to_json();
        // The recording is soloed, so the new shape carries it; the video's level differs
        // from the default.
        assert!(json.contains("\"recording\""), "{json}");
        assert!(json.contains("\"video_level\""), "{json}");
        let back = MediaState::from_json(&json).expect("a state");
        assert_eq!(back.recording, state.recording);
        assert_eq!(back.video_level, state.video_level);
        // The new shape wins over the old top-level fields it is written beside.
        let mixed = MediaState::from_json(
            r#"{"volume":1.0,"mute":false,
                "recording":{"volume":0.2,"muted":true,"soloed":true},
                "video_level":{"volume":0.4,"soloed":true}}"#,
        )
        .expect("a state");
        assert_eq!(
            mixed.recording,
            Level {
                volume: 0.2,
                muted: true,
                soloed: true
            }
        );
        assert_eq!(
            mixed.video_level,
            Level {
                volume: 0.4,
                muted: false,
                soloed: true
            }
        );
        // A video level without its own volume takes unity; out-of-range volumes clamp.
        let clamped =
            MediaState::from_json(r#"{"recording":{"volume":7.5},"video_level":{"volume":-2.0}}"#)
                .expect("a state");
        assert_eq!(clamped.recording.volume, 1.0);
        assert_eq!(clamped.video_level.volume, 0.0);
    }

    #[test]
    fn video_offsets_and_ids_are_kept_only_when_they_make_sense() {
        let read = |json: &str| {
            MediaState::from_json(json).and_then(|state| state.active_video().cloned())
        };
        assert_eq!(
            read(
                r#"{"source":{"kind":"local","path":"/x"},"video":{"video":"aB3_dE5-gH7","offset_micros":-1500000}}"#
            ),
            Some(video(-1_500_000))
        );
        // A malformed id drops the video; an over-long offset is clamped.
        assert_eq!(
            read(r#"{"video":{"video":"no<script>","offset_micros":1}}"#),
            None
        );
        let far = read(&format!(
            r#"{{"video":{{"video":"aB3_dE5-gH7","offset_micros":{}}}}}"#,
            MAX_MEDIA_MICROS + 1
        ))
        .expect("a video");
        assert_eq!(far.offset_micros, MAX_MEDIA_MICROS as i64);
    }

    /// A state linking a recording, and optionally a video.
    fn recording(hear: AudioSource, video: Option<VideoLink>) -> MediaState {
        MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: video.into_iter().collect(),
            hear,
            ..MediaState::default()
        }
    }

    #[test]
    fn the_rows_decide_what_is_heard_and_the_score_plays_along() {
        let video = Some(video(0));
        let all = Heard {
            recording: true,
            video: true,
            song: true,
        };
        // Every linked source is heard by default, and the score always joins them; the
        // old `hear` choice no longer silences anything.
        assert_eq!(recording(AudioSource::Auto, video.clone()).heard(), all);
        assert_eq!(recording(AudioSource::Video, video.clone()).heard(), all);
        assert_eq!(
            recording(AudioSource::RecordingVideo, video.clone()).heard(),
            all
        );
        assert_eq!(MediaState::default().heard(), Heard::song());
        // Muting a row silences only that source.
        let mut muted = recording(AudioSource::Auto, video.clone());
        muted.recording.muted = true;
        assert_eq!(muted.heard(), Heard::video_and_song());
        let mut muted = recording(AudioSource::Auto, video.clone());
        muted.video_level.muted = true;
        assert_eq!(muted.heard(), Heard::recording_and_song());
        let mut both_muted = recording(AudioSource::Auto, video.clone());
        both_muted.recording.muted = true;
        both_muted.video_level.muted = true;
        assert_eq!(both_muted.heard(), Heard::song());
        // Soloing a media row is "only that source": the score is silent.
        let mut solo = recording(AudioSource::Auto, video.clone());
        solo.recording.soloed = true;
        assert_eq!(solo.heard(), Heard::recording());
        let mut solo = recording(AudioSource::Auto, video.clone());
        solo.video_level.soloed = true;
        assert_eq!(solo.heard(), Heard::video());
        let mut both_soloed = recording(AudioSource::Auto, video.clone());
        both_soloed.recording.soloed = true;
        both_soloed.video_level.soloed = true;
        assert_eq!(
            both_soloed.heard(),
            Heard {
                recording: true,
                video: true,
                song: false
            }
        );
        // A mute wins over a solo: the source is silent, and its stale solo does not keep
        // the others silent. Muting both media rows therefore brings the score back.
        let mut muted_solo = recording(AudioSource::Auto, video.clone());
        muted_solo.recording.soloed = true;
        muted_solo.recording.muted = true;
        assert_eq!(muted_solo.heard(), Heard::video_and_song());
        let mut both_muted_soloed = recording(AudioSource::Auto, video.clone());
        both_muted_soloed.recording.soloed = true;
        both_muted_soloed.recording.muted = true;
        both_muted_soloed.video_level.soloed = true;
        both_muted_soloed.video_level.muted = true;
        assert_eq!(both_muted_soloed.heard(), Heard::song());
        // The Master row mutes or solos the score as a source.
        let mut score_muted = recording(AudioSource::Auto, video.clone());
        score_muted.song_muted = true;
        assert_eq!(score_muted.heard(), Heard::recording_and_video());
        let mut score_soloed = recording(AudioSource::Auto, video.clone());
        score_soloed.song_soloed = true;
        assert_eq!(score_soloed.heard(), Heard::song());
        // The Master mute toggles its state and ends a solo; the solo ends a mute.
        let muted = score_soloed.song_mute_toggled();
        assert!(muted.song_muted);
        assert!(!muted.song_soloed);
        let soloed = muted.song_solo_toggled();
        assert!(soloed.song_soloed);
        assert!(!soloed.song_muted);
        // A stale muted solo on the score does not keep the media silent.
        let mut silent_score = recording(AudioSource::Auto, video.clone());
        silent_score.song_soloed = true;
        silent_score.song_muted = true;
        assert_eq!(silent_score.heard(), Heard::recording_and_video());
        // The audio power switch leaves the score alone.
        let mut off = recording(AudioSource::Auto, video.clone());
        off.enabled = false;
        assert_eq!(off.heard(), Heard::song());
        // A source that is not there is not heard, and its row has nothing to mute.
        let only_video = recording(AudioSource::Auto, video).with_no_source();
        assert_eq!(only_video.heard(), Heard::video_and_song());
    }

    #[test]
    fn a_source_that_cannot_play_gives_the_score_its_sound_back() {
        let mut solo = recording(AudioSource::Auto, Some(video(0)));
        solo.recording.soloed = true;
        // The recording is soloed but has not been read (a file from another computer, or
        // one still decoding): the score plays instead of silence.
        assert_eq!(heard_playable(&solo, false, true), Heard::song());
        // Once it is read, the solo is honored.
        assert_eq!(heard_playable(&solo, true, true), Heard::recording());
        // A video this build cannot show falls back the same way.
        let mut video_solo = recording(AudioSource::Auto, Some(video(0)));
        video_solo.video_level.soloed = true;
        assert_eq!(heard_playable(&video_solo, true, false), Heard::song());
        // A Master mute is the user's own choice: a missing recording does not undo it.
        let mut master_muted = solo;
        master_muted.song_muted = true;
        assert_eq!(heard_playable(&master_muted, false, true), Heard::silent());
        // A soloed video that stops playing while the linked recording is missing too: the
        // score, never silence (the video's own fallback once picked the missing recording).
        assert_eq!(heard_playable(&video_solo, false, false), Heard::song());
        // A video that stops playing never undoes a Master mute either.
        let mut video_only = recording(AudioSource::Auto, Some(video(0)));
        video_only.source = None;
        video_only.song_muted = true;
        assert_eq!(heard_playable(&video_only, false, false), Heard::silent());
    }

    #[test]
    fn the_reason_the_score_is_silent_names_the_source() {
        let video = Some(video(0));
        let heard = recording(AudioSource::Auto, video.clone());
        assert_eq!(heard.song_silence(), None);
        let mut muted = heard.clone();
        muted.song_muted = true;
        assert_eq!(muted.song_silence(), Some("Master is muted"));
        let mut recording_soloed = heard.clone();
        recording_soloed.recording.soloed = true;
        assert_eq!(recording_soloed.song_silence(), Some("Audio is soloed"));
        let mut video_soloed = heard.clone();
        video_soloed.video_level.soloed = true;
        assert_eq!(video_soloed.song_silence(), Some("Video is soloed"));
        let mut both_soloed = heard;
        both_soloed.recording.soloed = true;
        both_soloed.video_level.soloed = true;
        assert_eq!(
            both_soloed.song_silence(),
            Some("Audio and Video are soloed")
        );
        // A muted solo does not silence the score, so there is no reason to give.
        let mut muted_solo = both_soloed;
        muted_solo.video_level.muted = true;
        assert_eq!(muted_solo.song_silence(), Some("Audio is soloed"));
        muted_solo.recording.muted = true;
        assert_eq!(muted_solo.song_silence(), None);
    }

    #[test]
    fn the_source_toggles_mirror_the_rows_and_clear_a_solo() {
        let state = recording(AudioSource::Auto, Some(video(0)));
        assert_eq!(
            state.heard(),
            Heard {
                recording: true,
                video: true,
                song: true
            }
        );
        // The video toggle mutes it; clicking it again unmutes it.
        let no_video = state.source_toggle(SourceToggle::Video);
        assert!(no_video.video_level.muted);
        assert_eq!(no_video.heard(), Heard::recording_and_song());
        let video_back = no_video.source_toggle(SourceToggle::Video);
        assert_eq!(video_back.heard(), state.heard());
        // Soloing the recording and then clicking the score toggle ends the solo and brings
        // the score back.
        let mut solo = state.clone();
        solo.recording.soloed = true;
        assert_eq!(solo.heard(), Heard::recording());
        let with_score = solo.source_toggle(SourceToggle::Song);
        assert!(!with_score.recording.soloed);
        assert!(!with_score.song_muted);
        assert_eq!(with_score.heard(), state.heard());
        // The score toggle off mutes the score alone.
        let no_score = state.source_toggle(SourceToggle::Song);
        assert!(no_score.song_muted);
        assert_eq!(no_score.heard(), Heard::recording_and_video());
    }

    #[test]
    fn an_old_hear_choice_becomes_the_rows_mute_state() {
        let read = |json: &str| MediaState::from_json(json).expect("a state");
        // The video was chosen: the recording's row starts muted, the video's does not.
        let video = read(
            r#"{"source":{"kind":"local","path":"/x"},"videos":[{"video":"aB3_dE5-gH7"}],
                "hear":"video"}"#,
        );
        assert!(video.recording.muted);
        assert!(!video.video_level.muted);
        assert_eq!(video.heard(), Heard::video());
        // The recording was chosen: the video's row starts muted, and the score was off.
        let recording = read(
            r#"{"source":{"kind":"local","path":"/x"},"videos":[{"video":"aB3_dE5-gH7"}],
                "hear":"recording"}"#,
        );
        assert!(!recording.recording.muted);
        assert!(recording.video_level.muted);
        assert_eq!(recording.heard(), Heard::recording());
        // Silent muted both media rows and the score.
        let silent = read(
            r#"{"source":{"kind":"local","path":"/x"},"videos":[{"video":"aB3_dE5-gH7"}],
                "hear":"silent"}"#,
        );
        assert!(silent.recording.muted);
        assert!(silent.video_level.muted);
        assert_eq!(silent.heard(), Heard::silent());
        // A payload written with the rows keeps their levels as they are, whatever `hear`
        // says (the rows are authoritative now).
        let rows = read(
            r#"{"source":{"kind":"local","path":"/x"},"videos":[{"video":"aB3_dE5-gH7"}],
                "hear":"video","rows":true,
                "recording":{"volume":1.0,"muted":false,"soloed":true}}"#,
        );
        assert!(!rows.recording.muted);
        assert_eq!(rows.heard(), Heard::recording());
        // The new choices still read back from an old payload.
        assert_eq!(
            MediaState::from_json(r#"{"hear":"recording_video"}"#).map(|state| state.hear),
            Some(AudioSource::RecordingVideo)
        );
        assert_eq!(
            MediaState::from_json(r#"{"hear":"silent"}"#).map(|state| state.hear),
            Some(AudioSource::Silent)
        );
    }

    /// The same state with its recording removed (as a share link leaves it).
    trait WithoutSource {
        fn with_no_source(self) -> Self;
    }
    impl WithoutSource for MediaState {
        fn with_no_source(mut self) -> Self {
            self.source = None;
            self
        }
    }

    #[test]
    fn a_bar_before_the_recording_moves_the_piece_clock_by_a_lead() {
        let state = MediaState {
            points: vec![point(0, 0, -1_500_000), point(4, 0, 6_000_000)],
            ..MediaState::default()
        };
        assert_eq!(state.lead(), 1_500_000);
        let times: Vec<u64> = state.sync_points().iter().map(|p| p.media_micros).collect();
        assert_eq!(times, vec![0, 7_500_000]);
        // It reads back, and a point too far before the start is dropped.
        let json = state.to_json();
        assert_eq!(MediaState::from_json(&json), Some(state));
        let far = MediaState::from_json(
            r#"{"points":[{"measure":0,"media_micros":-40000000},{"measure":1,"media_micros":5}]}"#,
        )
        .unwrap();
        assert_eq!(far.points.len(), 1);
        assert_eq!(far.lead(), 0);
    }

    #[test]
    fn the_colors_stay_without_a_recording() {
        let mut state = recording(AudioSource::Auto, None);
        assert_eq!(state.without_media(), None);
        let blue = TrackColor::new(0x1E_88E5);
        state.colors.set(ColorRow::Master, Some(blue));
        let kept = state.without_media().unwrap();
        assert_eq!(kept.colors.get(ColorRow::Master), Some(blue));
        assert!(kept.source.is_none());
    }

    #[test]
    fn a_state_round_trips_through_its_payload() {
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/music/take 1.ogg".to_owned(),
                name: "take 1.ogg".to_owned(),
            }),
            source_base: PathBase::Absolute,
            source_absolute: String::new(),
            videos: vec![video(2_500_000)],
            active_video: 0,
            song_muted: false,
            song_soloed: false,
            tempo_off: true,
            colors: RowColors {
                audio: Some(0x1E_88E5),
                ..RowColors::default()
            },
            hear: AudioSource::Video,
            enabled: true,
            chain: None,
            pitch: Pitch {
                semitones: 2,
                cents: 0,
                off: true,
            },
            recording: Level {
                volume: 0.5,
                muted: true,
                soloed: false,
            },
            video_level: Level {
                volume: 0.8,
                muted: false,
                soloed: true,
            },
            steady: true,
            in_file: Some(true),
            points: vec![
                point(0, 0, 1_500_000),
                MediaPoint {
                    occurrence: 1,
                    auto: true,
                    ..point(3, 2, 9_000_000)
                },
            ],
        };
        assert_eq!(MediaState::from_json(&state.to_json()), Some(state));
    }

    #[test]
    fn points_keep_their_played_order_across_repeats() {
        // A repeat: bar 7's first pass (measure 6, occurrence 0) plays at 9 s, then bar 6's
        // second pass (measure 5, occurrence 1) at 20 s. Sorting by score position would put
        // the second pass first and the strip would lose the first pass's flags; the points
        // stay in the order they are heard.
        let state = MediaState::from_json(
            r#"{"points":[
                {"measure":5,"occurrence":1,"media_micros":20000000},
                {"measure":6,"occurrence":0,"media_micros":9000000}
            ],"rows":true}"#,
        )
        .expect("a state");
        assert_eq!(state.points[0].measure, 6);
        assert_eq!(state.points[0].occurrence, 0);
        assert_eq!(state.points[1].measure, 5);
        assert_eq!(state.points[1].occurrence, 1);
    }

    #[test]
    fn missing_and_unknown_fields_are_tolerated() {
        let state =
            MediaState::from_json(r#"{"future":[1,2],"points":[{"measure":2,"media_micros":5}]}"#)
                .expect("a state");
        assert!(state.enabled);
        assert_eq!(state.recording.volume, 1.0);
        assert_eq!(state.hear, AudioSource::Auto);
        assert_eq!(state.points, vec![point(2, 0, 5)]);
        assert_eq!(MediaState::from_json("not json"), None);
        assert_eq!(MediaState::from_json(r#"{"source":"recording.wav"}"#), None);
    }

    #[test]
    fn out_of_range_values_are_clamped_or_dropped() {
        let json = format!(
            r#"{{"video":{{"video":"no<script>"}},"volume":7.5,
                "points":[{{"measure":4,"media_micros":2}},{{"measure":1,"media_micros":{}}},
                          {{"measure":0,"beat":3,"media_micros":1}}]}}"#,
            MAX_MEDIA_MICROS + 1
        );
        let state = MediaState::from_json(&json).expect("a state");
        assert!(state.videos.is_empty());
        assert_eq!(state.recording.volume, 1.0);
        assert_eq!(state.points, vec![point(0, 3, 1), point(4, 0, 2)]);

        let long = "é".repeat(MAX_PATH_BYTES);
        let local = MediaState {
            source: Some(MediaSource::Local {
                path: long.clone(),
                name: String::new(),
            }),
            ..MediaState::default()
        };
        let back = MediaState::from_json(&local.to_json()).expect("a state");
        let Some(MediaSource::Local { path, .. }) = back.source else {
            panic!("a local source");
        };
        assert!(path.len() <= MAX_PATH_BYTES && long.starts_with(&path));
    }

    #[test]
    fn playback_follows_only_an_enabled_link() {
        let mut state = MediaState {
            points: vec![point(1, 0, 2_000_000)],
            ..MediaState::default()
        };
        assert_eq!(
            state.sync_points(),
            vec![SyncPoint {
                measure: MeasureIndex::new(1),
                beat: BeatIndex::new(0),
                occurrence: 0,
                media_micros: 2_000_000,
            }]
        );
        state.enabled = false;
        assert!(state.sync_points().is_empty());
    }

    #[test]
    fn old_songs_keep_their_absolute_recording_path() {
        // A song saved before paths could be relative: no base, no fallback.
        let state = MediaState::from_json(
            r#"{"source":{"kind":"local","path":"/music/take.wav","name":"take.wav"}}"#,
        )
        .expect("a state");
        assert_eq!(state.source_base, PathBase::Absolute);
        assert!(state.source_absolute.is_empty());
        assert_eq!(
            state.local_paths(None),
            Some((None, Some(PathBuf::from("/music/take.wav"))))
        );
        // It reads back unchanged (no new keys for an absolute path).
        assert!(
            !state.to_json().contains("source_base"),
            "{}",
            state.to_json()
        );
    }

    #[test]
    fn a_song_relative_path_resolves_from_the_song_and_falls_back() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "gscore-relative-audio-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let song_dir = root.join("Song Folder");
        let audio_dir = song_dir.join("Audio");
        std::fs::create_dir_all(&audio_dir).expect("a folder");
        let audio = audio_dir.join("take.wav");
        std::fs::write(&audio, b"not audio").expect("written");
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "Audio/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            source_base: PathBase::Song,
            source_absolute: audio.to_string_lossy().into_owned(),
            ..MediaState::default()
        };
        let (relative, absolute) = state
            .local_paths(Some(&song_dir))
            .expect("a local recording");
        assert_eq!(relative, Some(audio.clone()));
        assert_eq!(absolute, Some(audio.clone()));
        // The whole folder moves: the relative path finds the file there.
        let moved = root.join("Moved Song");
        std::fs::rename(&song_dir, &moved).expect("moved");
        let (relative, _) = state.local_paths(Some(&moved)).expect("a local recording");
        assert_eq!(relative, Some(moved.join("Audio/take.wav")));
        // The relative path reads back from the payload.
        assert_eq!(MediaState::from_json(&state.to_json()), Some(state));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_relative_path_is_bounded_and_handles_windows_separators() {
        let dir = Path::new("/music/band");
        assert_eq!(
            resolve_song_path(dir, "audio/take.wav"),
            Some(PathBuf::from("/music/band/audio/take.wav"))
        );
        // A path written on Windows (separators and a `.`).
        assert_eq!(
            resolve_song_path(dir, "audio\\take.wav"),
            Some(PathBuf::from("/music/band/audio/take.wav"))
        );
        assert_eq!(
            resolve_song_path(dir, ".\\audio\\..\\take.wav"),
            Some(PathBuf::from("/music/band/take.wav"))
        );
        // A sibling folder is allowed, a folder further away is not.
        assert_eq!(
            resolve_song_path(dir, "../takes/take.wav"),
            Some(PathBuf::from("/music/takes/take.wav"))
        );
        assert_eq!(resolve_song_path(dir, "../../takes/take.wav"), None);
        // Absolute, network and drive paths are never song-relative.
        assert_eq!(resolve_song_path(dir, "/music/take.wav"), None);
        assert_eq!(resolve_song_path(dir, "\\\\server\\share\\take.wav"), None);
        assert_eq!(resolve_song_path(dir, "C:/music/take.wav"), None);
        assert_eq!(resolve_song_path(dir, ""), None);
        let long = vec!["a"; MAX_PATH_COMPONENTS + 1].join("/");
        assert_eq!(resolve_song_path(dir, &long), None);
    }

    #[test]
    fn a_recording_beside_the_song_is_stored_relative_to_it() {
        let folder = Path::new("/music/band");
        assert_eq!(
            relative_between(folder, Path::new("/music/band/audio/take.wav")),
            Some("audio/take.wav".to_owned())
        );
        // A folder beside the song's own.
        assert_eq!(
            relative_between(folder, Path::new("/music/takes/take.wav")),
            Some("../takes/take.wav".to_owned())
        );
        // Further away, another root, or not absolute: kept absolute.
        assert_eq!(
            relative_between(folder, Path::new("/music/other/band/take.wav")),
            Some("../other/band/take.wav".to_owned())
        );
        assert_eq!(
            relative_between(folder, Path::new("/other/take.wav")),
            None,
            "two folders up is not a sibling"
        );
        assert_eq!(
            relative_between(folder, Path::new("music/band/take.wav")),
            None,
            "a relative audio path cannot be made song-relative"
        );
    }

    #[test]
    fn the_video_time_is_the_recording_time_plus_one_offset() {
        // The recording starts 1.5 s into the video.
        assert_eq!(video_micros_at(0, 1_500_000), Some(1_500_000));
        assert_eq!(video_micros_at(2_000_000, 1_500_000), Some(3_500_000));
        // The video starts before the recording: it waits at its start.
        assert_eq!(video_micros_at(0, -1_500_000), None);
        assert_eq!(video_micros_at(2_000_000, -1_500_000), Some(500_000));
        // Pinning the current pair gives the offset back.
        assert_eq!(offset_for_pin(3_500_000, 2_000_000), 1_500_000);
        assert_eq!(offset_for_pin(500_000, 2_000_000), -1_500_000);
    }

    #[test]
    fn a_media_edit_and_its_undo_reach_playback() {
        use std::path::PathBuf;

        use crate::document::Document;
        use crate::settings::Settings;
        use gscore_edit::Keymap;

        let ctx = egui::Context::default();
        let mut app = super::super::GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("a song");
        app.push_tab(Document::new(
            PathBuf::from("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        assert!(!app.playback.media_linked());
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/music/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![video(0)],
            points: vec![point(0, 0, 500_000), point(1, 0, 2_500_000)],
            ..MediaState::default()
        };
        app.apply_command(
            gscore_edit::Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        assert!(app.playback.media_linked());
        let read = app
            .tabs
            .first()
            .and_then(|tab| MediaState::of_song(tab.document.song()));
        assert_eq!(read, Some(state));
        app.apply_command(gscore_edit::Command::Undo, false);
        assert!(!app.playback.media_linked());
        app.apply_command(gscore_edit::Command::Redo, false);
        assert!(app.playback.media_linked());
    }
}

#[cfg(test)]
mod alternative_video_tests {
    use super::tests::{point, shared_song, test_song, through_a_link, video};
    use super::*;

    #[test]
    fn an_old_single_video_reads_as_a_one_item_list() {
        let state =
            MediaState::from_json(r#"{"video":{"video":"aB3_dE5-gH7","offset_micros":-1500000}}"#)
                .expect("a state");
        assert_eq!(state.videos, vec![video(-1_500_000)]);
        assert_eq!(state.active_video, 0);
        // The list is what is written now.
        let json = state.to_json();
        assert!(json.contains("\"videos\""), "{json}");
        assert!(!json.contains("\"video\":{"), "{json}");
        let back = MediaState::from_json(&json).expect("a state");
        assert_eq!(back.videos, state.videos);
    }

    #[test]
    fn a_list_of_videos_keeps_the_active_one_and_drops_broken_links() {
        let read = MediaState::from_json(
            r#"{"videos":[
                    {"video":"aB3_dE5-gH7","offset_micros":1000000},
                    {"video":"zY9_xW8-vU6","offset_micros":2000000}],
                "active_video":1}"#,
        )
        .expect("a state");
        assert_eq!(read.videos.len(), 2);
        assert_eq!(read.active_video, 1);
        assert_eq!(
            read.active_video().map(|video| video.offset_micros),
            Some(2_000_000)
        );
        // A malformed id is dropped; an active index past the list falls back to the first.
        let broken = MediaState::from_json(
            r#"{"videos":[{"video":"bad"},{"video":"aB3_dE5-gH7"}],"active_video":9}"#,
        )
        .expect("a state");
        assert_eq!(broken.videos.len(), 1);
        assert_eq!(broken.active_video, 0);
        assert_eq!(
            broken.videos.first().map(|video| video.video.as_str()),
            Some("aB3_dE5-gH7")
        );
    }

    #[test]
    fn switching_the_active_video_keeps_the_sync_and_applies_its_own_offset() {
        let mut state = MediaState {
            videos: vec![
                video(0),
                VideoLink {
                    video: "zY9_xW8-vU6".to_owned(),
                    title: String::new(),
                    offset_micros: 2_000_000,
                },
            ],
            active_video: 0,
            points: vec![point(0, 0, 1_000_000), point(4, 0, 8_000_000)],
            ..MediaState::default()
        };
        let points = state.points.clone();
        state.active_video = 1;
        assert_eq!(state.points, points, "the score's sync did not move");
        assert_eq!(
            state.active_video().map(|video| video.offset_micros),
            Some(2_000_000)
        );
        assert_eq!(
            video_micros_at(
                1_000_000,
                state.active_video().map_or(0, |v| v.offset_micros)
            ),
            Some(3_000_000)
        );
        // It reads back with the same active link.
        let back = MediaState::from_json(&state.to_json()).expect("a state");
        assert_eq!(back.active_video, 1);
        assert_eq!(back.videos, state.videos);
    }

    #[test]
    fn a_video_only_share_carries_every_alternative_and_keeps_the_active_one() {
        let state = MediaState {
            videos: vec![
                video(0),
                VideoLink {
                    video: "zY9_xW8-vU6".to_owned(),
                    title: String::new(),
                    offset_micros: 2_000_000,
                },
            ],
            active_video: 1,
            points: vec![point(0, 0, 1_000_000)],
            ..MediaState::default()
        };
        let shared =
            shareable(Some(state.to_json()), &test_song()).expect("a video-only song shares");
        let read = MediaState::from_json(&shared).expect("a state");
        assert_eq!(read.videos, state.videos);
        assert_eq!(read.active_video, 1);
        assert_eq!(read.points, state.points);
        assert_eq!(read.heard(), Heard::video_and_song());
    }

    #[test]
    fn a_share_link_leaves_the_video_titles_to_the_player() {
        let state = MediaState {
            videos: vec![VideoLink {
                video: "zY9_xW8-vU6".to_owned(),
                title: "Some Band - Some Song (Official Video)".to_owned(),
                offset_micros: 2_000_000,
            }],
            ..MediaState::default()
        };
        let shared = shareable(Some(state.to_json()), &test_song()).expect("shared");
        assert!(!shared.contains("Official"), "{shared}");
        let read = MediaState::from_json(&shared).expect("a state");
        assert_eq!(read.videos[0].video, "zY9_xW8-vU6");
        assert_eq!(read.videos[0].offset_micros, 2_000_000);
        assert!(read.videos[0].title.is_empty());
    }

    #[test]
    fn a_share_link_carries_every_video_and_the_active_one() {
        let state = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![
                video(0),
                VideoLink {
                    video: "zY9_xW8-vU6".to_owned(),
                    title: String::new(),
                    offset_micros: 2_000_000,
                },
            ],
            active_video: 1,
            points: vec![point(0, 0, 1_000_000)],
            ..MediaState::default()
        };
        let opened = through_a_link(&shared_song(Some(state.to_json())));
        let shared = MediaState::of_song(&opened).expect("the videos travel");
        assert!(shared.source.is_none(), "the recording stays home");
        assert_eq!(shared.videos, state.videos);
        assert_eq!(shared.active_video, 1);
        assert_eq!(shared.points, state.points);
        assert_eq!(shared.heard(), Heard::video_and_song());
    }
}
