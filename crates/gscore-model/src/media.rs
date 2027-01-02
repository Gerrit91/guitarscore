//! Embedded backing audio and GP8 synchronization data.
//!
//! The types here keep the `gscore-gp` model behind the document boundary. GuitarScore's own,
//! editable media state is an opaque JSON payload on [`crate::Song`], just like its sound state.

use crate::song::Song;

/// A GP8 `SyncPoint` automation: a place in the score pinned to an audio frame.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedSyncPoint {
    /// The automation's zero-based bar (`<Bar>`).
    pub bar: i32,
    /// Its fraction through that bar (`<Position>`, normally 0 to 1).
    pub position: f32,
    /// The master-bar index used for synchronization (it supersedes the outer `bar`).
    pub bar_index: i32,
    /// Which played occurrence of the bar, zero for its first pass.
    pub bar_occurrence: i32,
    /// Guitar Pro's modified tempo at the anchor, when present.
    pub modified_tempo: Option<f64>,
    /// The written tempo at the anchor, when present.
    pub original_tempo: Option<f64>,
    /// Absolute frame in the backing audio; divide by its sample rate for seconds.
    pub frame_offset: Option<i64>,
}

/// Backing audio embedded in a GP8 file.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedAudio<'a> {
    /// The encoded audio bytes (for example Ogg Vorbis or MP3).
    pub bytes: &'a [u8],
    /// Their asset path inside the GP archive, when the file carried one.
    pub asset_path: Option<&'a str>,
    /// Whether the backing track is enabled (true when the file does not say).
    pub enabled: bool,
    /// Whether the backing track is muted in Guitar Pro's mixer.
    pub muted: bool,
    /// Whether it is soloed there: heard without the score.
    pub soloed: bool,
    /// Signed padding in 44,100 Hz frames, subtracted from sync-point frame offsets.
    pub frame_padding: i64,
}

impl Song {
    /// Backing audio embedded in the opened GP8 file, if there is any.
    pub fn embedded_audio(&self) -> Option<EmbeddedAudio<'_>> {
        let inner = self.inner();
        let element = inner.gpif_backing_track.as_deref();
        let state = element
            .and_then(|element| element.split_once("<PlaybackState>"))
            .and_then(|(_, rest)| rest.split_once('<'))
            .map(|(state, _)| state.trim());
        Some(EmbeddedAudio {
            muted: state == Some("Mute"),
            soloed: state == Some("Solo"),
            bytes: inner.backing_track_audio.as_deref()?,
            asset_path: inner.backing_track_audio_path.as_deref(),
            enabled: inner.backing_track_enabled.unwrap_or(true),
            frame_padding: inner.backing_track_frame_padding,
        })
    }

    /// GP8's score-to-audio anchors, in file order. Invalid values are left for
    /// `gscore-play` to reject when a map is built; opening and editing stay available.
    pub fn embedded_sync_points(&self) -> impl Iterator<Item = EmbeddedSyncPoint> + '_ {
        self.inner()
            .sync_points
            .iter()
            .map(|point| EmbeddedSyncPoint {
                bar: point.bar,
                position: point.position,
                bar_index: point.bar_index,
                bar_occurrence: point.bar_occurrence,
                modified_tempo: point.modified_tempo,
                original_tempo: point.original_tempo,
                frame_offset: point.frame_offset,
            })
    }

    /// A copy whose GP8 sync points are `points` (for saving: Guitar Pro 8 then plays the
    /// embedded backing track with the sync GuitarScore edited). Only a song that embeds a
    /// backing track takes them; any other comes back unchanged.
    pub fn with_embedded_sync_points(&self, points: &[EmbeddedSyncPoint]) -> Self {
        let mut song = self.clone();
        if self.embedded_audio().is_none() {
            return song;
        }
        song.set_sync_points(points);
        song
    }

    /// A copy with `track` as its embedded backing track and `points` as its sync points,
    /// replacing any it had.
    pub fn with_new_backing_track(
        &self,
        track: gscore_gp::NewBackingTrack,
        points: &[EmbeddedSyncPoint],
    ) -> Self {
        let mut song = self.clone();
        song.inner_mut().set_backing_track(track);
        song.set_sync_points(points);
        song
    }

    /// A copy without an embedded backing track, its name and its sync points.
    pub fn without_backing_track(&self) -> Self {
        let mut song = self.clone();
        song.inner_mut().remove_backing_track();
        song
    }

    /// A copy whose GP8 sync points are `points`, whether or not the song embeds audio.
    /// Share links carry a song's sync points this way, so a recipient can use them even
    /// though the link holds no recording.
    pub fn with_share_sync_points(&self, points: &[EmbeddedSyncPoint]) -> Self {
        let mut song = self.clone();
        song.set_sync_points(points);
        song
    }

    fn set_sync_points(&mut self, points: &[EmbeddedSyncPoint]) {
        self.inner_mut().sync_points = points
            .iter()
            .map(|point| gscore_gp::model::song::SyncPoint {
                bar: point.bar,
                position: point.position,
                bar_index: point.bar_index,
                bar_occurrence: point.bar_occurrence,
                modified_tempo: point.modified_tempo,
                original_tempo: point.original_tempo,
                frame_offset: point.frame_offset,
            })
            .collect();
    }

    /// GuitarScore's own editable media state (source, volume and sync points), an opaque
    /// payload saved in the song's GuitarScore notes block rather than a Guitar Pro field.
    pub fn media_state(&self) -> Option<&str> {
        self.media_state.as_deref()
    }

    /// Replaces the media state and returns the previous one for undo.
    pub(crate) fn replace_media_state(&mut self, state: Option<String>) -> Option<String> {
        std::mem::replace(&mut self.media_state, state)
    }
}
