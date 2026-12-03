//! GuitarScore addition: a new Guitar Pro 8 backing track for a song (a recording linked in
//! GuitarScore, embedded when the song is saved). A backing track read from a file is kept
//! verbatim instead (`gpif_backing_track`, `gpif_assets`).
//!
//! The elements follow what Guitar Pro 8 reads: `<BackingTrack>` names the asset and its
//! frame padding (44,100 Hz frames, subtracted from the sync points' frame offsets), and
//! `<Assets>` names the audio's place in the archive, under `Content/Assets/`.

use crate::model::song::Song;

/// The asset's id; a song has one backing track.
const ASSET_ID: u32 = 0;
/// The audio's name in the archive, without its extension.
const ASSET_NAME: &str = "Content/Assets/backing-track";
/// The backing track's mixer strip as Guitar Pro 8 starts one: every control centred,
/// its level a little below the top.
const CHANNEL_STRIP: &str = "0.500000 0.500000 0.500000 0.500000 0.500000 0.500000 0.500000 \
                             0.500000 0.500000 0.000000 0.500000 0.500000 0.800000 0.500000 \
                             0.500000 0.500000";

impl Song {
    /// Makes `audio` (a file of `extension`, such as `mp3`) the song's backing track,
    /// enabled or not, with `frame_padding`, replacing the one it had. Its sync points are
    /// left as they are.
    pub fn set_backing_track(
        &mut self,
        audio: Vec<u8>,
        extension: Option<&str>,
        enabled: bool,
        frame_padding: i64,
    ) {
        // Only a plain extension: the name must stay inside `Content/Assets/`.
        let path = match extension.filter(|extension| {
            !extension.is_empty()
                && extension.len() <= 8
                && extension.chars().all(|c| c.is_ascii_alphanumeric())
        }) {
            Some(extension) => format!("{ASSET_NAME}.{}", extension.to_ascii_lowercase()),
            None => ASSET_NAME.to_owned(),
        };
        self.gpif_backing_track = Some(format!(
            "<BackingTrack><IconId>21</IconId><Color>0 0 0</Color>\
             <Name><![CDATA[Audio Track]]></Name><ShortName><![CDATA[a.track]]></ShortName>\
             <PlaybackState>Default</PlaybackState><Enabled>{enabled}</Enabled>\
             <Source>Local</Source><AssetId>{ASSET_ID}</AssetId>\
             <ChannelStrip><Parameters>{CHANNEL_STRIP}</Parameters>\
             <YouTubeVideoUrl></YouTubeVideoUrl><Filter>6</Filter>\
             <FramesPerPixel>400</FramesPerPixel></ChannelStrip>\
             <FramePadding>{frame_padding}</FramePadding><Semitones>0</Semitones>\
             <Cents>0</Cents></BackingTrack>"
        ));
        self.gpif_assets = Some(format!(
            "<Assets><Asset id=\"{ASSET_ID}\"><EmbeddedFilePath><![CDATA[{path}]]>\
             </EmbeddedFilePath></Asset></Assets>"
        ));
        self.backing_track_audio = Some(audio);
        self.backing_track_audio_path = Some(path);
        self.backing_track_enabled = Some(enabled);
        self.backing_track_frame_padding = frame_padding;
    }
}
