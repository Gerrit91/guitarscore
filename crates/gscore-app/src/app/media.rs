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

use std::path::{Component, Path, PathBuf};

use gscore_model::{BeatIndex, MeasureIndex, Song};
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
    /// Heard alone (among the media sources), whatever else is chosen.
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

/// A YouTube video played beside the recording, with the one offset that puts it in time:
/// the video's time is the recording's time plus this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VideoLink {
    /// The video's id (11 characters of `A-Z a-z 0-9 - _`).
    pub video: String,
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
            offset_micros,
        })
    }
}

/// What is heard while media is linked: the recording, the video, or the song's own tracks.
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

/// The three source toggles in the strip: the recording, the video, and the song.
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
    /// What is heard while the media is linked.
    #[serde(skip_serializing_if = "AudioSource::is_auto")]
    pub hear: AudioSource,
    /// Playback follows the media; off, the score plays at its own tempo.
    pub enabled: bool,
    /// The recording's level (the Audio row), and its old top-level `volume`/`mute`.
    pub recording: Level,
    /// The video's level (the Video row).
    #[serde(default, skip_serializing_if = "Level::is_default")]
    pub video_level: Level,
    /// The band kept to a click: Sync Automatically spaces the bars between those placed
    /// by hand by the written tempo, instead of where the music puts them.
    #[serde(skip_serializing_if = "is_false")]
    pub steady: bool,
    /// The sync points, in score order.
    pub points: Vec<MediaPoint>,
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
    hear: Option<AudioSource>,
    /// The old "hear the song" switch (`muted` in old payloads).
    muted: Option<bool>,
    /// The recording's and video's old shared mute.
    #[serde(default)]
    mute: bool,
    /// The recording's level in the new shape (it overrides the top-level fields).
    recording: Option<Level>,
    /// The video's level.
    video_level: Option<Level>,
    enabled: bool,
    volume: f32,
    steady: bool,
    points: Vec<MediaPoint>,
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
            hear: None,
            muted: None,
            mute: false,
            recording: None,
            video_level: None,
            enabled: true,
            volume: 1.0,
            steady: false,
            points: Vec::new(),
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
        MediaState {
            source: raw.source,
            source_base: raw.source_base,
            source_absolute: raw.source_absolute,
            videos,
            active_video,
            hear,
            enabled: raw.enabled,
            // The old top-level volume/mute were the recording's and the video's shared
            // level; they now belong to the recording's row.
            recording: raw.recording.unwrap_or(Level {
                volume: raw.volume,
                muted: raw.mute,
                soloed: false,
            }),
            video_level: raw.video_level.unwrap_or_default(),
            steady: raw.steady,
            points: raw.points,
        }
    }
}

impl Default for MediaState {
    fn default() -> Self {
        MediaState {
            source: None,
            source_base: PathBase::Absolute,
            source_absolute: String::new(),
            videos: Vec::new(),
            active_video: 0,
            hear: AudioSource::Auto,
            enabled: true,
            recording: Level::default(),
            video_level: Level::default(),
            steady: false,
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
    #[serde(skip_serializing_if = "AudioSource::is_auto")]
    hear: AudioSource,
    enabled: bool,
    volume: f32,
    #[serde(skip_serializing_if = "is_false")]
    mute: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording: Option<&'a Level>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video_level: Option<&'a Level>,
    #[serde(skip_serializing_if = "is_false")]
    steady: bool,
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
            hear: self.hear,
            enabled: self.enabled,
            volume: self.recording.volume,
            mute: self.recording.muted,
            // The old fields express the recording while it is not soloed.
            recording: self.recording.soloed.then_some(&self.recording),
            video_level: (!self.video_level.is_default()).then_some(&self.video_level),
            steady: self.steady,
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
pub(crate) fn shareable(json: Option<String>) -> Option<String> {
    let state = MediaState::from_json(json.as_deref()?)?;
    if state.videos.is_empty() && state.points.is_empty() {
        return None;
    }
    let hear = if state.source.is_some()
        && matches!(state.hear, AudioSource::Recording | AudioSource::Both)
    {
        // The recording does not travel; let the video be heard instead.
        AudioSource::Auto
    } else {
        state.hear
    };
    Some(
        MediaState {
            source: None,
            source_base: PathBase::Absolute,
            source_absolute: String::new(),
            hear,
            ..state
        }
        .to_json(),
    )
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
        self.video_level = self.video_level.sanitized();
        self.points.retain(|point| {
            (-MAX_LEAD_MICROS..=MAX_MEDIA_MICROS as i64).contains(&point.media_micros)
        });
        self.points.truncate(MAX_SYNC_POINTS);
        self.points
            .sort_by_key(|point| (point.measure, point.occurrence, point.beat));
        self
    }

    /// What is heard: the explicit choice when its source exists, else the automatic one,
    /// with the media rows' mute and solo applied.
    pub(crate) fn heard(&self) -> Heard {
        let recording = self.source.is_some();
        let video = !self.videos.is_empty();
        let auto = automatic(recording, video);
        let mut heard = match self.hear {
            AudioSource::Auto => auto,
            AudioSource::Recording => {
                if recording {
                    Heard::recording()
                } else {
                    auto
                }
            }
            AudioSource::Both => {
                if recording {
                    Heard::recording_and_song()
                } else {
                    auto
                }
            }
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
            AudioSource::Video => {
                if video {
                    Heard::video()
                } else {
                    auto
                }
            }
            AudioSource::VideoSong => {
                if video {
                    Heard::video_and_song()
                } else {
                    auto
                }
            }
            AudioSource::Song => Heard::song(),
            AudioSource::Silent => Heard::silent(),
        };
        // A soloed media row is heard alone; a muted one never is. The song's tracks are
        // not a media row: they stay as the choice had them.
        if self.recording.soloed || self.video_level.soloed {
            heard.recording = self.recording.soloed && recording && !self.recording.muted;
            heard.video = self.video_level.soloed && video && !self.video_level.muted;
        } else {
            heard.recording &= recording && !self.recording.muted;
            heard.video &= video && !self.video_level.muted;
        }
        heard
    }

    /// The choice the three source toggles show, before the rows' levels: what the strip's
    /// buttons are on for.
    pub(crate) fn chosen(&self) -> Heard {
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

    /// The state after clicking one of the three source toggles: each source is added or
    /// removed on its own, so the recording and the video can both be heard.
    pub(crate) fn toggling(&self, toggle: SourceToggle) -> Self {
        let mut chosen = self.chosen();
        let recording = self.source.is_some();
        let video = !self.videos.is_empty();
        match toggle {
            SourceToggle::Recording => chosen.recording = recording && !chosen.recording,
            SourceToggle::Video => chosen.video = video && !chosen.video,
            SourceToggle::Song => chosen.song = !chosen.song,
        }
        let hear = if chosen.recording {
            if chosen.video {
                if chosen.song {
                    AudioSource::RecordingVideoSong
                } else {
                    AudioSource::RecordingVideo
                }
            } else if chosen.song {
                AudioSource::Both
            } else {
                AudioSource::Recording
            }
        } else if chosen.video {
            if chosen.song {
                AudioSource::VideoSong
            } else {
                AudioSource::Video
            }
        } else if chosen.song {
            AudioSource::Song
        } else {
            AudioSource::Silent
        };
        MediaState {
            hear,
            ..self.clone()
        }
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
        let state = SongState::new(Vec::new(), Default::default(), Vec::new(), shareable(media));
        song.with_notes(encode(None, state.as_ref()))
    }

    /// The song a share link opens as (decoded and its state block applied, as Open does).
    pub(super) fn through_a_link(song: &Song) -> Song {
        let payload = gscore_io::share_bytes(song).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        super::super::files::as_written(read)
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
            offset_micros,
        }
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
        // The recording does not travel; the video, its offset and the points do, and a
        // recording-only choice falls back to the automatic one so the video is heard.
        assert_eq!(shared.source, None);
        assert_eq!(shared.videos, vec![video(-1_500_000)]);
        assert_eq!(shared.points, state.points);
        assert_eq!(shared.hear, AudioSource::Auto);
        assert_eq!(shared.heard(), Heard::video());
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
        assert_eq!(shareable(Some(only_recording.to_json())), None);
    }

    #[test]
    fn the_old_muted_flag_is_read_as_the_song() {
        let song = MediaState::from_json(r#"{"muted":true,"source":{"kind":"local","path":"/x"}}"#)
            .expect("a state");
        assert_eq!(song.hear, AudioSource::Song);
        assert_eq!(song.heard(), Heard::song());
        // The old key is not the new mute (which serializes as `mute`).
        assert!(!song.recording.muted);
        let state = MediaState::from_json(r#"{"muted":false}"#).expect("a state");
        assert_eq!(state.hear, AudioSource::Auto);
        assert_eq!(state.heard(), Heard::song());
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
    fn heard_covers_every_combination_of_the_three_sources() {
        let video = Some(video(0));
        // Auto prefers the video, then the recording, then the song.
        assert_eq!(
            recording(AudioSource::Auto, video.clone()).heard(),
            Heard::video()
        );
        assert_eq!(
            recording(AudioSource::Auto, None).heard(),
            Heard::recording()
        );
        assert_eq!(MediaState::default().heard(), Heard::song());
        // Every explicit combination, while its sources exist.
        assert_eq!(
            recording(AudioSource::Recording, video.clone()).heard(),
            Heard::recording()
        );
        assert_eq!(
            recording(AudioSource::Both, video.clone()).heard(),
            Heard::recording_and_song()
        );
        assert_eq!(
            recording(AudioSource::Video, video.clone()).heard(),
            Heard::video()
        );
        assert_eq!(
            recording(AudioSource::VideoSong, video.clone()).heard(),
            Heard::video_and_song()
        );
        assert_eq!(
            recording(AudioSource::Song, video.clone()).heard(),
            Heard::song()
        );
        assert_eq!(
            recording(AudioSource::Silent, video.clone()).heard(),
            Heard::silent()
        );
        let both = Heard {
            recording: true,
            video: true,
            song: false,
        };
        assert_eq!(
            recording(AudioSource::RecordingVideo, video.clone()).heard(),
            both
        );
        assert_eq!(
            recording(AudioSource::RecordingVideoSong, video.clone()).heard(),
            Heard {
                recording: true,
                video: true,
                song: true
            }
        );
        // A missing choice falls back to what is there.
        assert_eq!(
            recording(AudioSource::Video, None).heard(),
            Heard::recording()
        );
        assert_eq!(
            recording(AudioSource::Recording, video.clone())
                .with_no_source()
                .heard(),
            Heard::video()
        );
        assert_eq!(
            recording(AudioSource::Both, video.clone())
                .with_no_source()
                .heard(),
            Heard::video()
        );
        // The combined choices degrade to the sources that are present, not to silence.
        assert_eq!(
            recording(AudioSource::RecordingVideo, None).heard(),
            Heard::recording()
        );
        assert_eq!(
            recording(AudioSource::RecordingVideoSong, None).heard(),
            Heard::recording_and_song()
        );
        let only_video = recording(AudioSource::RecordingVideoSong, video.clone()).with_no_source();
        assert_eq!(only_video.heard(), Heard::video_and_song());
    }

    #[test]
    fn the_rows_mute_and_solo_resolve_what_is_heard() {
        let state = recording(AudioSource::RecordingVideoSong, Some(video(0)));
        // Mute one: it alone falls silent.
        let mut muted = state.clone();
        muted.video_level.muted = true;
        assert_eq!(muted.heard(), Heard::recording_and_song());
        let mut muted = state.clone();
        muted.recording.muted = true;
        assert_eq!(muted.heard(), Heard::video_and_song());
        // Solo one: it is heard alone among the media, also when the choice did not
        // include it (the Auto choice hears the video; soloing the recording switches it).
        let mut solo = state.clone();
        solo.recording.soloed = true;
        assert_eq!(solo.heard(), Heard::recording_and_song());
        let mut solo = state.clone();
        solo.video_level.soloed = true;
        assert_eq!(solo.heard(), Heard::video_and_song());
        let auto = recording(AudioSource::Auto, Some(video(0)));
        let mut solo_recording = auto.clone();
        solo_recording.recording.soloed = true;
        assert_eq!(solo_recording.heard(), Heard::recording());
        // Both soloed: both are heard.
        let mut both = state.clone();
        both.recording.soloed = true;
        both.video_level.soloed = true;
        assert_eq!(
            both.heard(),
            Heard {
                recording: true,
                video: true,
                song: true
            }
        );
        // A mute wins over a solo: the media fall silent, the song stays as chosen.
        let mut muted_solo = state.clone();
        muted_solo.recording.soloed = true;
        muted_solo.recording.muted = true;
        assert_eq!(muted_solo.heard(), Heard::song());
        // The source toggles show the choice before the levels.
        let mut chosen = state.clone();
        chosen.recording.muted = true;
        assert!(chosen.chosen().recording);
        assert_eq!(chosen.heard(), Heard::video_and_song());
    }

    #[test]
    fn the_three_source_toggles_add_and_remove_each_source() {
        let linked = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            videos: vec![video(0)],
            ..MediaState::default()
        };
        // Auto hears the video (it is preferred over the recording).
        assert_eq!(linked.heard(), Heard::video());
        // The recording is added beside the video: the explicit both combination.
        let recording = linked.toggling(SourceToggle::Recording);
        assert_eq!(recording.hear, AudioSource::RecordingVideo);
        assert_eq!(
            recording.heard(),
            Heard {
                recording: true,
                video: true,
                song: false
            }
        );
        // Clicking the video off leaves the recording, not the song.
        let recording_only = recording.toggling(SourceToggle::Video);
        assert_eq!(recording_only.hear, AudioSource::Recording);
        assert_eq!(recording_only.heard(), Heard::recording());
        // The song adds to either; clicking that source off again leaves the media.
        let with_song = recording_only.toggling(SourceToggle::Song);
        assert_eq!(with_song.hear, AudioSource::Both);
        assert_eq!(with_song.heard(), Heard::recording_and_song());
        assert_eq!(
            with_song.toggling(SourceToggle::Recording).heard(),
            Heard::song()
        );
        // Recording and video and song together, from the video-and-song state.
        let off = recording_only.toggling(SourceToggle::Recording);
        assert_eq!(off.hear, AudioSource::Silent);
        let video_only = off.toggling(SourceToggle::Video);
        assert_eq!(video_only.hear, AudioSource::Video);
        let with_song = video_only.toggling(SourceToggle::Song);
        assert_eq!(with_song.hear, AudioSource::VideoSong);
        let all = with_song.toggling(SourceToggle::Recording);
        assert_eq!(all.hear, AudioSource::RecordingVideoSong);
        assert_eq!(
            all.heard(),
            Heard {
                recording: true,
                video: true,
                song: true
            }
        );
        // Clicking the only heard source off leaves nothing heard.
        assert_eq!(off.hear, AudioSource::Silent);
        assert_eq!(off.heard(), Heard::silent());
        // The new choices read back from the song.
        assert_eq!(
            MediaState::from_json(r#"{"hear":"recording_video"}"#).map(|state| state.hear),
            Some(AudioSource::RecordingVideo)
        );
        assert_eq!(
            MediaState::from_json(r#"{"hear":"recording_video_song"}"#).map(|state| state.hear),
            Some(AudioSource::RecordingVideoSong)
        );
        assert_eq!(
            MediaState::from_json(r#"{"hear":"video_song"}"#).map(|state| state.hear),
            Some(AudioSource::VideoSong)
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
            hear: AudioSource::Video,
            enabled: true,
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
    use super::tests::{point, shared_song, through_a_link, video};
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
                    offset_micros: 2_000_000,
                },
            ],
            active_video: 1,
            points: vec![point(0, 0, 1_000_000)],
            ..MediaState::default()
        };
        let shared = shareable(Some(state.to_json())).expect("a video-only song shares");
        let read = MediaState::from_json(&shared).expect("a state");
        assert_eq!(read.videos, state.videos);
        assert_eq!(read.active_video, 1);
        assert_eq!(read.points, state.points);
        assert_eq!(read.heard(), Heard::video());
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
        assert_eq!(shared.heard(), Heard::video());
    }
}
