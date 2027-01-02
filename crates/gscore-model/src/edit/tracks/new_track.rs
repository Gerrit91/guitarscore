//! Building a new track: its channel, tuning, name and rest-filled measures.

use gscore_gp::{
    Measure as GpMeasure, MeasureHeader as GpMeasureHeader, MidiChannel, Song as GpSong,
    Track as GpTrack, Voice as GpVoice, is_drum_entry,
};

use crate::error::ModelError;
use crate::style::TrackColor;

/// Appends a channel for a new track, copied from `template` (or a default one), and
/// returns its index. A non-drum track never lands on channel 9 of a port: that is MIDI's
/// percussion channel, and the reader would make the track a drum kit. The slot is left
/// empty for a drum track (as Guitar Pro's own channel table generator does).
pub(super) fn append_channel(
    song: &mut GpSong,
    template: Option<usize>,
    percussion: bool,
) -> usize {
    while !percussion && is_drum_entry(song.channels.len()) {
        song.channels.push(MidiChannel::default());
    }
    let mut channel = template
        .and_then(|index| song.channels.get(index))
        .copied()
        .unwrap_or_default();
    let effect_channel = channel.effect_channel;
    channel = channel.at_entry(song.channels.len());
    channel.effect_channel = effect_channel;
    song.channels.push(channel);
    song.channels.len().saturating_sub(1)
}

/// A track with `name`, `channel` and rest-filled measures matching the song.
pub(super) fn fresh_track(
    song: &GpSong,
    template: Option<&GpTrack>,
    name: String,
    channel: usize,
) -> Result<GpTrack, ModelError> {
    let mut track = template.cloned().unwrap_or_default();
    track.name = name;
    track.short_name = String::new();
    track.number = 1; // renumbered
    track.solo = false;
    track.mute = false;
    track.visible = true;
    track.settings.auto_let_ring = false;
    track.session_key = crate::score_views::new_track_key();
    track.channel_index = channel;
    track.color = TrackColor::DEFAULT.rgb() as i32;
    // A new track starts with its kind's default sound, not the neighbour's tone.
    track.sound_state = None;
    // Nor the neighbour's GP7 sound (Guitar Pro would play it for the new instrument).
    track.gpif_sounds = None;
    track.gpif_audio_engine = None;
    // Nor its second staff.
    track.staves = Vec::new();
    track.measures = empty_measures(song)?;
    Ok(track)
}

/// One rest-filled measure per measure header.
fn empty_measures(song: &GpSong) -> Result<Vec<GpMeasure>, ModelError> {
    song.measure_headers
        .iter()
        .enumerate()
        .map(|(index, header)| empty_measure(header, index))
        .collect()
}

fn empty_measure(header: &GpMeasureHeader, index: usize) -> Result<GpMeasure, ModelError> {
    // A signature that cannot be filled with rests (only hostile or unwritable ones) still
    // gets a valid, empty measure: the editor can add beats to it.
    let rests = crate::edit::measures::rests_for(&header.time_signature).unwrap_or_default();
    let voices = if rests.is_empty() {
        Vec::new()
    } else {
        vec![GpVoice {
            beats: rests,
            ..GpVoice::default()
        }]
    };
    Ok(GpMeasure {
        number: index.saturating_add(1),
        track_index: 0, // renumbered
        header_index: index,
        time_signature: header.time_signature.clone(),
        key_signature: header.key_signature.clone(),
        voices,
        ..GpMeasure::default()
    })
}

/// `base`, or `base 2`, `base 3`, ...: the first name no track has yet.
pub(super) fn unique_name(song: &GpSong, base: &str) -> String {
    free_name(base, |name| {
        song.tracks.iter().any(|track| track.name == name)
    })
}

/// `base`, or with the first number from 2 on that makes it a name not `taken`.
pub(in crate::edit) fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    (2_usize..)
        .map(|number| {
            let number = format!(" {number}");
            let room = super::MAX_TRACK_NAME_CHARS.saturating_sub(number.len());
            let base: String = base.chars().take(room).collect();
            base + &number
        })
        // Ends at the first free number: a song has few tracks and sounds.
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_owned())
}
