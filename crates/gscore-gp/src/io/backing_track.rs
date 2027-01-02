//! GuitarScore addition: a new Guitar Pro 8 backing track for a song (a recording linked in
//! GuitarScore that is saved in the file). A backing track read from a file is kept verbatim
//! instead (`gpif_backing_track`, `gpif_assets`).
//!
//! The elements are those Guitar Pro 8 writes, in its order: `<BackingTrack>` names the asset
//! and its frame padding (44,100 Hz frames, subtracted from the sync points' frame offsets),
//! and `<Assets>` names the audio's place in the archive, under `Content/Assets/`. The audio
//! is stored as it is: Guitar Pro 8 keeps MP3, Ogg and M4A files unchanged too.

use crate::model::song::Song;

/// The backing track's mixer strip as Guitar Pro 8 starts one: every control centred,
/// its level a little below the top.
const CHANNEL_STRIP: &str = "0.500000 0.500000 0.500000 0.500000 0.500000 0.500000 0.500000 \
                             0.500000 0.500000 0.000000 0.500000 0.500000 0.800000 0.500000 \
                             0.500000 0.500000";

/// A recording to become a song's backing track.
#[derive(Debug, Clone, PartialEq)]
pub struct NewBackingTrack {
    /// The audio file's bytes.
    pub audio: Vec<u8>,
    /// The file's name, without folders.
    pub name: String,
    /// What the bytes are, such as `mp3`.
    pub extension: String,
    pub enabled: bool,
    pub muted: bool,
    pub soloed: bool,
    pub frame_padding: i64,
}

impl Song {
    /// Makes `track` the song's backing track, replacing the one it had. Its sync points are
    /// left as they are.
    pub fn set_backing_track(&mut self, track: NewBackingTrack) {
        let id = asset_id(&track.audio);
        // Only a plain extension: the name must stay inside `Content/Assets/`.
        let extension = track.extension.to_ascii_lowercase();
        let plain = (1..=8).contains(&extension.len())
            && extension.chars().all(|c| c.is_ascii_alphanumeric());
        let path = if plain {
            format!("Content/Assets/{id}.{extension}")
        } else {
            format!("Content/Assets/{id}")
        };
        let playback = match (track.soloed, track.muted) {
            (true, _) => "Solo",
            (false, true) => "Mute",
            (false, false) => "Default",
        };
        let (enabled, padding) = (track.enabled, track.frame_padding);
        self.gpif_backing_track = Some(format!(
            "<BackingTrack><IconId>21</IconId><Color>0 0 0</Color>\
             <Name><![CDATA[Audio Track]]></Name><ShortName><![CDATA[a.track]]></ShortName>\
             <PlaybackState>{playback}</PlaybackState>\
             <ChannelStrip><Parameters>{CHANNEL_STRIP}</Parameters></ChannelStrip>\
             <Enabled>{enabled}</Enabled><Source>Local</Source><AssetId>0</AssetId>\
             <YouTubeVideoUrl></YouTubeVideoUrl><Filter>6</Filter>\
             <FramesPerPixel>400</FramesPerPixel><FramePadding>{padding}</FramePadding>\
             <Semitones>0</Semitones><Cents>0</Cents></BackingTrack>"
        ));
        // The name alone: the folders on this computer are nobody else's business. CDATA
        // ends at `]]>`, and XML has no control characters.
        let name: String = track.name.chars().filter(|c| !c.is_control()).collect();
        let name = name.replace("]]>", "");
        self.gpif_assets = Some(format!(
            "<Assets><Asset id=\"0\"><OriginalFilePath><![CDATA[{name}]]></OriginalFilePath>\
             <OriginalFileSha1><![CDATA[{id}]]></OriginalFileSha1>\
             <EmbeddedFilePath><![CDATA[{path}]]></EmbeddedFilePath></Asset></Assets>"
        ));
        self.backing_track_audio = Some(track.audio);
        self.backing_track_audio_path = Some(path);
        self.backing_track_enabled = Some(enabled);
        self.backing_track_frame_padding = padding;
    }

    /// Takes the backing track and its sync points away.
    pub fn remove_backing_track(&mut self) {
        self.gpif_backing_track = None;
        self.gpif_assets = None;
        self.backing_track_audio = None;
        self.backing_track_audio_path = None;
        self.backing_track_enabled = None;
        self.backing_track_frame_padding = 0;
        self.sync_points.clear();
    }
}

/// The asset's name, in the shape Guitar Pro gives it (a UUID): made from the audio (FNV-1a),
/// so the same recording is always saved as the same file.
fn asset_id(audio: &[u8]) -> String {
    let hash = audio
        .iter()
        .fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |hash, b| {
            (hash ^ u128::from(*b)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        });
    // Version 8 (made by the program's own rule), variant 1.
    let id = hash & !(0xf000 << 64) & !(0xc000 << 48) | (0x8000 << 64) | (0x8000 << 48);
    let hex = format!("{id:032x}");
    let part = |from: usize, to: usize| hex.get(from..to).unwrap_or_default();
    format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}
