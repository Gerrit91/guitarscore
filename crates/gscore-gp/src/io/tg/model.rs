//! Mapping a TuxGuitar song into the GuitarScore song model.

use super::track::measure;
use super::*;

// Mapping into the song model
// ---------------------------------------------------------------------------

/// A header's data that the model keeps per measure (the TG header is song-wide).
pub(super) struct Header {
    pub(super) time_signature: TimeSignature,
    pub(super) tempo: i32,
    pub(super) triplet_feel: TripletFeel,
    /// A system break after this measure.
    pub(super) line_break: bool,
}

pub(super) fn fill_song(song: &mut Song, tg: TgSong) {
    song.version = Version {
        data: "TuxGuitar 2.0".to_owned(),
        number: (2, 0, 0),
        clipboard: false,
    };
    song.name = text(tg.name);
    song.artist = text(tg.artist);
    song.album = text(tg.album);
    song.author = text(tg.author);
    song.date = text(tg.date);
    song.copyright = text(tg.copyright);
    song.writer = text(tg.writer);
    song.transcriber = text(tg.transcriber);
    let comments = text(tg.comments);
    song.comments.clone_from(&comments);
    song.instructions = comments;

    fill_channels(song, &tg.channels);
    let headers = fill_headers(song, &tg.headers);
    let info = measure_infos(song);
    fill_tracks(song, &tg.tracks, &headers, &info, &tg.channels);

    song.tempo = i16::try_from(headers.first().map_or(120, |header| header.tempo)).unwrap_or(120);
    song.triplet_feel = headers
        .first()
        .map_or(TripletFeel::None, |header| header.triplet_feel.clone());
    // A TG channel id is 1-based; make sure `channels` covers every track's index.
    let highest = song
        .tracks
        .iter()
        .map(|track| track.channel_index)
        .max()
        .unwrap_or(0);
    while song.channels.len() <= highest {
        song.channels.push(MidiChannel::default());
    }
}

fn fill_channels(song: &mut Song, channels: &[TgChannel]) {
    song.channels.clear();
    for (index, channel) in channels.iter().enumerate() {
        let midi = i32::try_from(index).unwrap_or(0);
        song.channels.push(MidiChannel {
            channel: low_u8(midi),
            effect_channel: low_u8(midi.saturating_add(1)),
            instrument: channel.program.unwrap_or(25).clamp(0, 127),
            volume: low_i8(channel.volume.unwrap_or(104)),
            balance: low_i8(channel.balance.unwrap_or(64)),
            chorus: low_i8(channel.chorus.unwrap_or(0)),
            reverb: low_i8(channel.reverb.unwrap_or(0)),
            phaser: low_i8(channel.phaser.unwrap_or(0)),
            tremolo: low_i8(channel.tremolo.unwrap_or(0)),
            bank: low_u8(channel.bank.unwrap_or(0)),
        });
    }
}

/// The index of the channel whose `<id>` is `id` (1-based), or `id - 1` when the file's
/// channels are not numbered as expected.
fn channel_index(channels: &[TgChannel], id: Option<i32>) -> usize {
    let Some(id) = id else {
        return 0;
    };
    channels
        .iter()
        .position(|channel| channel.id == Some(id))
        .or_else(|| {
            usize::try_from(id)
                .ok()
                .filter(|index| *index > 0)
                .map(|index| index.saturating_sub(1))
        })
        .unwrap_or(0)
}

fn fill_headers(song: &mut Song, headers: &[TgHeader]) -> Vec<Header> {
    let mut current = Header {
        time_signature: TimeSignature::default(),
        tempo: 120,
        triplet_feel: TripletFeel::None,
        line_break: false,
    };
    song.measure_headers.clear();
    let mut start = DURATION_QUARTER_TIME;
    let mut built = Vec::with_capacity(headers.len());
    for (index, header) in headers.iter().enumerate() {
        if let Some(signature) = &header.time_signature {
            current.time_signature.numerator = low_i8(signature.numerator.unwrap_or(4));
            current.time_signature.denominator.value = low_u16(signature.denominator.unwrap_or(4));
        }
        if let Some(tempo) = &header.tempo {
            current.tempo = quarter_bpm(tempo);
        }
        current.triplet_feel = match header.triplet_feel.as_deref() {
            Some("eighth") => TripletFeel::Eighth,
            Some("sixteenth") => TripletFeel::Sixteenth,
            _ => TripletFeel::None,
        };
        current.line_break = header.line_break.is_some();

        let mut measure = MeasureHeader {
            number: u16::try_from(index.saturating_add(1)).unwrap_or(u16::MAX),
            start,
            time_signature: current.time_signature.clone(),
            tempo: current.tempo,
            triplet_feel: current.triplet_feel.clone(),
            ..Default::default()
        };
        measure.repeat_open = header.repeat_open.is_some();
        if let Some(close) = header.repeat_close.filter(|close| *close > 0) {
            // TuxGuitar counts the plays (2 for a plain repeat); the model counts the jumps
            // back, as GPIF does after reading.
            measure.repeat_close = i8::try_from(close.saturating_sub(1)).unwrap_or(i8::MAX);
        }
        if let Some(alternative) = &header.repeat_alternative {
            measure.repeat_alternative =
                alternative.alternatives.iter().fold(0_u8, |mask, ending| {
                    let bit = ending.saturating_sub(1).clamp(0, 7);
                    mask | 1_u8
                        .checked_shl(u32::try_from(bit).unwrap_or(0))
                        .unwrap_or(0)
                });
        }
        if let Some(marker) = &header.marker {
            measure.marker = Some(Marker {
                title: text(marker.title.clone()),
                color: rgb(marker.r, marker.g, marker.b),
                letter: None,
                ..Marker::default()
            });
        }
        start = start.saturating_add(measure_length(&current.time_signature));

        song.measure_headers.push(measure);
        built.push(Header {
            time_signature: current.time_signature.clone(),
            tempo: current.tempo,
            triplet_feel: current.triplet_feel.clone(),
            line_break: current.line_break,
        });
    }
    built
}

/// What each measure needs from its header, copied out before the tracks are built.
pub(super) struct MeasureInfo {
    pub(super) number: usize,
    pub(super) start: i64,
    pub(super) key_signature: KeySignature,
}

fn measure_infos(song: &Song) -> Vec<MeasureInfo> {
    song.measure_headers
        .iter()
        .enumerate()
        .map(|(index, header)| MeasureInfo {
            number: index.saturating_add(1),
            start: header.start,
            key_signature: header.key_signature.clone(),
        })
        .collect()
}

fn fill_tracks(
    song: &mut Song,
    tracks: &[TgTrack],
    headers: &[Header],
    info: &[MeasureInfo],
    channels: &[TgChannel],
) {
    let mut built = Vec::with_capacity(tracks.len());
    for (index, source) in tracks.iter().enumerate() {
        let channel = channel_index(channels, source.channel_id);
        let bank = channels
            .get(channel)
            .and_then(|channel| channel.bank)
            .unwrap_or(0);
        let mut track = Track {
            number: i32::try_from(index.saturating_add(1)).unwrap_or(i32::MAX),
            name: text(source.name.clone()),
            channel_index: channel,
            offset: source.offset.unwrap_or(0),
            color: rgb(
                source.color.as_ref().and_then(|color| color.r),
                source.color.as_ref().and_then(|color| color.g),
                source.color.as_ref().and_then(|color| color.b),
            ),
            fret_count: u8::try_from(source.max_fret.unwrap_or(24).clamp(1, 48)).unwrap_or(24),
            percussion_track: bank == i32::from(PERCUSSION_BANK),
            ..Default::default()
        };
        track.strings = source
            .strings
            .iter()
            .enumerate()
            .map(|(string, pitch)| {
                (
                    i8::try_from(string.saturating_add(1)).unwrap_or(i8::MAX),
                    low_i8(*pitch),
                )
            })
            .collect();
        track.has_tuning = !track.strings.is_empty();
        if let Some(solo_mute) = source.solo_mute.as_deref() {
            track.solo = solo_mute == "solo";
            track.mute = solo_mute == "mute";
        }
        if let Some(lyric) = &source.lyric {
            let from = u16::try_from(lyric.from.unwrap_or(1).max(1)).unwrap_or(1);
            let lyrics = text(lyric.text.clone());
            track.gpif_lyrics.push((0, from, lyrics.clone()));
            if song.lyrics.lines.is_empty() {
                song.lyrics.lines.push((0, from, lyrics));
                song.lyrics.track_choice = u8::try_from(index).unwrap_or(0);
            }
        }
        track.measures = source
            .measures
            .iter()
            .enumerate()
            .map(|(number, source)| {
                measure(source, number, index, headers.get(number), info.get(number))
            })
            .collect();
        built.push(track);
    }
    song.tracks = built;
}

const PERCUSSION_BANK: u8 = 128;
