//! The song's linked recording or video (M27): its typed state, read from and written to
//! the opaque media payload the model keeps (`Song::media_state`), and handed to playback
//! as sync points.
//!
//! The payload is JSON. Reading it is tolerant: unknown fields are ignored, missing ones
//! take their defaults, and out-of-range values are clamped or dropped, so a hand-edited
//! or newer block never stops a song from opening. A payload that does not parse at all
//! means no linked media.

// The browser build has no media playback (M27 is desktop only): a song keeps its media
// state as the opaque string it is saved as, so the helpers below are never called there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use gscore_model::{BeatIndex, MeasureIndex, Song};
use gscore_play::{MAX_MEDIA_MICROS, MAX_SYNC_POINTS, SyncPoint};

/// How far before the recording a bar may start (a pickup's rests).
pub(crate) const MAX_LEAD_MICROS: i64 = 30_000_000;
use serde::{Deserialize, Serialize};

/// Longest path or file name kept for a local recording.
const MAX_PATH_BYTES: usize = 4096;
/// A YouTube video id's length.
const YOUTUBE_ID_LENGTH: usize = 11;

/// Where the linked media comes from. A local source keeps its path and name, never the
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
    /// A YouTube video, played by the official embedded player (media only: the tab's own
    /// tracks are muted while it plays).
    #[serde(rename = "youtube")]
    YouTube {
        /// The video's id (11 characters of `A-Z a-z 0-9 - _`).
        video: String,
        /// Where the song starts and ends in the video, in microseconds, when it is one
        /// part of a longer video (a concert): taken from the link's `t=`, changeable in
        /// the link dialog. The strip shows that part.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end: Option<i64>,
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
    /// malformed video id, a local file without path and name).
    fn sanitized(self) -> Option<Self> {
        match self {
            MediaSource::Local { path, name } => {
                let path = truncated(path, MAX_PATH_BYTES);
                let name = truncated(name, MAX_PATH_BYTES);
                (!path.is_empty() || !name.is_empty()).then_some(MediaSource::Local { path, name })
            }
            MediaSource::YouTube { video, start, end } => {
                let time = |micros: Option<i64>| {
                    micros.filter(|micros| (0..=MAX_MEDIA_MICROS as i64).contains(micros))
                };
                let (start, end) = (time(start), time(end));
                // An end before the start is dropped.
                let end = end.filter(|end| start.is_none_or(|start| *end > start));
                youtube_id(&video).then_some(MediaSource::YouTube { video, start, end })
            }
            MediaSource::Embedded { name } => Some(MediaSource::Embedded {
                name: truncated(name, MAX_PATH_BYTES),
            }),
        }
    }
}

/// One sync point: a beat of the score pinned to a time in the media.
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
    /// The time in the media, in microseconds; negative when the bar starts before the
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

/// The song's linked media: where it comes from, how it is heard and how the score follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MediaState {
    /// The recording or video, if one is linked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<MediaSource>,
    /// Playback follows the media; off, the score plays at its own tempo.
    pub enabled: bool,
    /// The recording is not heard (the score still follows it).
    pub muted: bool,
    /// The recording's level, 0 to 1.
    pub volume: f32,
    /// The band kept to a click: Sync Automatically spaces the bars between those placed
    /// by hand by the written tempo, instead of where the music puts them.
    #[serde(skip_serializing_if = "is_false")]
    pub steady: bool,
    /// The sync points, in score order.
    pub points: Vec<MediaPoint>,
}

impl Default for MediaState {
    fn default() -> Self {
        MediaState {
            source: None,
            enabled: true,
            muted: false,
            volume: 1.0,
            steady: false,
            points: Vec::new(),
        }
    }
}

/// The media state a share link carries, of `json` as the song keeps it: a YouTube video
/// and its sync points go along; a local recording (its path may name the sender's
/// folders) or an embedded backing track (the link holds no audio) does not.
pub(crate) fn shareable(json: Option<String>) -> Option<String> {
    json.filter(|json| {
        MediaState::from_json(json)
            .is_some_and(|state| matches!(state.source, Some(MediaSource::YouTube { .. })))
    })
}

impl MediaState {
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

    /// The state with every value inside its bounds: the volume clamped, a broken source
    /// dropped, points past the media limit dropped, the points sorted and at most
    /// [`MAX_SYNC_POINTS`] of them.
    fn sanitized(mut self) -> Self {
        self.source = self.source.and_then(MediaSource::sanitized);
        self.volume = if self.volume.is_finite() {
            self.volume.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.points.retain(|point| {
            (-MAX_LEAD_MICROS..=MAX_MEDIA_MICROS as i64).contains(&point.media_micros)
        });
        self.points.truncate(MAX_SYNC_POINTS);
        self.points
            .sort_by_key(|point| (point.measure, point.occurrence, point.beat));
        self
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
    fn shared_song(media: Option<String>) -> Song {
        use super::super::song_state::{SongState, encode};
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("a song");
        let state = SongState::new(Vec::new(), Default::default(), Vec::new(), shareable(media));
        song.with_notes(encode(None, state.as_ref()))
    }

    /// The song a share link opens as (decoded and its state block applied, as Open does).
    fn through_a_link(song: &Song) -> Song {
        let payload = gscore_io::share_bytes(song).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        super::super::files::as_written(read)
    }

    #[test]
    fn a_share_link_keeps_a_video_but_never_a_local_recording() {
        let video = MediaState {
            source: Some(MediaSource::YouTube {
                video: "aB3_dE5-gH7".to_owned(),
                start: Some(60_000_000),
                end: Some(300_000_000),
            }),
            points: vec![point(0, 0, 1_500_000), point(2, 0, 5_000_000)],
            ..MediaState::default()
        };
        let opened = through_a_link(&shared_song(Some(video.to_json())));
        assert_eq!(MediaState::of_song(&opened), Some(video));
        // The desktop opens it without the video (browser version only).
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(
            MediaState::of_song(&super::super::files::with_song_state(opened)),
            None
        );

        for source in [
            MediaSource::Local {
                path: "/home/someone/Music/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            },
            MediaSource::Embedded {
                name: "backing.mp3".to_owned(),
            },
        ] {
            let local = MediaState {
                source: Some(source),
                ..MediaState::default()
            };
            let song = shared_song(Some(local.to_json()));
            assert!(!song.notes().any(|notes| notes.contains("someone")));
            assert_eq!(through_a_link(&song).media_state(), None);
        }
    }

    #[test]
    fn a_videos_song_times_are_kept_only_when_they_make_sense() {
        let read = |start: i64, end: i64| {
            let json = format!(
                r#"{{"source":{{"kind":"youtube","video":"aB3_dE5-gH7","start":{start},"end":{end}}}}}"#
            );
            match MediaState::from_json(&json).and_then(|state| state.source) {
                Some(MediaSource::YouTube { start, end, .. }) => (start, end),
                _ => panic!("not a video"),
            }
        };
        assert_eq!(
            read(60_000_000, 300_000_000),
            (Some(60_000_000), Some(300_000_000))
        );
        // An end before the start, a time before the video: dropped.
        assert_eq!(read(300_000_000, 60_000_000), (Some(300_000_000), None));
        assert_eq!(read(-5, 300_000_000), (None, Some(300_000_000)));
    }

    fn point(measure: usize, beat: usize, media_micros: i64) -> MediaPoint {
        MediaPoint {
            measure,
            beat,
            occurrence: 0,
            media_micros,
            auto: false,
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
            enabled: true,
            muted: true,
            volume: 0.5,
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

        let video = MediaState {
            source: Some(MediaSource::YouTube {
                video: "dQw4w9WgXcQ".to_owned(),
                start: None,
                end: None,
            }),
            ..MediaState::default()
        };
        let json = video.to_json();
        assert!(json.contains(r#""kind":"youtube""#), "{json}");
        assert_eq!(MediaState::from_json(&json), Some(video));
    }

    #[test]
    fn missing_and_unknown_fields_are_tolerated() {
        let state =
            MediaState::from_json(r#"{"future":[1,2],"points":[{"measure":2,"media_micros":5}]}"#)
                .expect("a state");
        assert!(state.enabled);
        assert_eq!(state.volume, 1.0);
        assert_eq!(state.points, vec![point(2, 0, 5)]);
        assert_eq!(MediaState::from_json("not json"), None);
        assert_eq!(MediaState::from_json(r#"{"source":"recording.wav"}"#), None);
    }

    #[test]
    fn out_of_range_values_are_clamped_or_dropped() {
        let json = format!(
            r#"{{"source":{{"kind":"youtube","video":"no<script>"}},"volume":7.5,
                "points":[{{"measure":4,"media_micros":2}},{{"measure":1,"media_micros":{}}},
                          {{"measure":0,"beat":3,"media_micros":1}}]}}"#,
            MAX_MEDIA_MICROS + 1
        );
        let state = MediaState::from_json(&json).expect("a state");
        assert_eq!(state.source, None);
        assert_eq!(state.volume, 1.0);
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
