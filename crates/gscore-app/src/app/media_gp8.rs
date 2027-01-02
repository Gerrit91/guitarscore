//! Guitar Pro 8's backing track (M27): a GP8 file that embeds its recording opens linked to
//! it, with the file's sync points, and Save writes the sync points edited here back as GP8
//! `SyncPoint` automations, so Guitar Pro 8 plays the same sync.
//!
//! GP8 pins a fraction of a bar's pass to an audio frame counted at 44,100 Hz whatever the
//! recording's own rate, less the backing track's frame padding. GuitarScore pins a beat; a
//! GP8 point inside a beat goes to that beat's start (moved by the written tempo). GP8 also
//! keeps the tempo each anchor plays on with (`ModifiedTempo`): after the last anchor the
//! song plays on at it, which GuitarScore expresses as one more point at the last bar.
//!
//! The file's own backing-track element and audio are written back as they were read. A
//! recording linked from a separate file goes into the song's file only when the person
//! chose so ([`to_embed`]); the link stays, and the copy plays where the file is missing.

use std::path::PathBuf;

use gscore_model::{
    BeatIndex, BeatPosition, EmbeddedSyncPoint, MeasureIndex, Song, StaffIndex, TrackIndex,
    VoiceIndex,
};
use gscore_play::{MAX_MEDIA_MICROS, Sequence, SyncPoint, TempoMap, resolve_point};

use super::media::{Level, MAX_LEAD_MICROS, MediaPoint, MediaSource, MediaState};

/// GP8's frame rate for sync points.
const GP8_FRAMES_PER_SECOND: i128 = 44_100;
/// Tempos closer than this (a share) are the same.
const SAME_TEMPO: f64 = 0.001;

/// The media state a song that embeds a backing track opens with: linked to it, enabled as
/// the file says, its GP8 sync points as points placed by hand. `None` for a song without
/// one.
pub(crate) fn imported(song: &Song) -> Option<MediaState> {
    let audio = song.embedded_audio()?;
    let name = audio
        .asset_path
        .and_then(|path| path.rsplit('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or("Backing track")
        .to_owned();
    let gp8: Vec<EmbeddedSyncPoint> = song.embedded_sync_points().collect();
    let points = Sequence::new(song, None)
        .map(|sequence| imported_points(song, &sequence, &gp8, audio.frame_padding))
        .unwrap_or_default();
    Some(MediaState {
        source: Some(MediaSource::Embedded { name }),
        enabled: audio.enabled,
        recording: Level {
            muted: audio.muted,
            soloed: audio.soloed,
            ..Level::default()
        },
        points,
        ..MediaState::default()
    })
}

/// `gp8`'s points as GuitarScore's, in playing order; one that does not fit the score or
/// the recording, or would put the points out of order, is left out.
fn imported_points(
    song: &Song,
    sequence: &Sequence,
    gp8: &[EmbeddedSyncPoint],
    padding: i64,
) -> Vec<MediaPoint> {
    // (tick, point), and the GP8 point's tempo share for the tail.
    let mut placed: Vec<(u64, MediaPoint, Option<f64>)> = gp8
        .iter()
        .filter_map(|point| imported_point(song, sequence, point, padding))
        .collect();
    placed.sort_by_key(|(tick, ..)| *tick);
    // Later in the score must be later in the recording (and one point per beat).
    let mut kept: Vec<(u64, MediaPoint, Option<f64>)> = Vec::with_capacity(placed.len());
    for entry in placed {
        let in_order = kept
            .last()
            .is_none_or(|last| entry.0 > last.0 && entry.1.media_micros > last.1.media_micros);
        if in_order {
            kept.push(entry);
        }
    }
    // After the last anchor GP8 plays on at its modified tempo, playback here at the last
    // stretch's: where they differ, one more point at the last bar's start says GP8's.
    let continued = match kept.as_slice() {
        [.., before, last] => share_between(
            sequence,
            (before.0, before.1.media_micros),
            (last.0, last.1.media_micros),
        ),
        [only] if only.0 > 0 => share_between(sequence, (0, 0), (only.0, only.1.media_micros)),
        _ => 1.0,
    };
    if let (Some(&(tick, last, Some(share))), Some(end)) = (kept.last(), sequence.measures.last())
        && (share / continued - 1.0).abs() > SAME_TEMPO
        && end.start > tick
    {
        let written =
            sequence.tempo.micros_at(end.start) as f64 - sequence.tempo.micros_at(tick) as f64;
        let media = last.media_micros as f64 + written / share;
        if media.is_finite() && media < MAX_MEDIA_MICROS as f64 {
            let occurrence = sequence
                .measures
                .iter()
                .filter(|span| span.measure == end.measure)
                .count()
                .saturating_sub(1);
            kept.push((
                end.start,
                MediaPoint {
                    measure: end.measure.get(),
                    beat: 0,
                    occurrence,
                    media_micros: media.round() as i64,
                    auto: true,
                },
                None,
            ));
        }
    }
    kept.into_iter().map(|(_, point, _)| point).collect()
}

/// One GP8 point as GuitarScore's, with its played tick and its tempo share (modified over
/// written), if it fits.
fn imported_point(
    song: &Song,
    sequence: &Sequence,
    point: &EmbeddedSyncPoint,
    padding: i64,
) -> Option<(u64, MediaPoint, Option<f64>)> {
    let measure = usize::try_from(point.bar_index).ok()?;
    let occurrence = usize::try_from(point.bar_occurrence).ok()?;
    if !point.position.is_finite() || !(0.0..=1.0).contains(&point.position) {
        return None;
    }
    let span = sequence
        .measures
        .iter()
        .filter(|span| span.measure.get() == measure)
        .nth(occurrence)?;
    let frames = i128::from(point.frame_offset?) - i128::from(padding);
    let micros = i64::try_from(frames * 1_000_000 / GP8_FRAMES_PER_SECOND).ok()?;
    let length = span.end.saturating_sub(span.start);
    let tick = span
        .start
        .saturating_add((length as f64 * f64::from(point.position)).round() as u64)
        .min(span.end);
    // The beat the place is in (on the first track's first voice), and its start.
    let at = BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: span.measure,
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let beat = sequence
        .beat_span_at(song, at, tick)
        .filter(|beat| beat.at.measure == span.measure)
        .map_or((0, span.start), |beat| (beat.at.beat.get(), beat.start));
    // Moved to the beat's start by the written tempo.
    let before = sequence.tempo.micros_at(tick) as i64 - sequence.tempo.micros_at(beat.1) as i64;
    let micros = micros.saturating_sub(before);
    if !(-MAX_LEAD_MICROS..=MAX_MEDIA_MICROS as i64).contains(&micros) {
        return None;
    }
    let share = match (point.modified_tempo, point.original_tempo) {
        (Some(modified), Some(original)) if modified > 0.0 && original > 0.0 => {
            Some(modified / original)
        }
        _ => None,
    };
    Some((
        beat.1,
        MediaPoint {
            measure,
            beat: beat.0,
            occurrence,
            media_micros: micros,
            auto: false,
        },
        share,
    ))
}

/// `song` as it is saved, its recording not read yet: our points are those of the backing
/// track it embeds (its own, or the copy of the linked recording an earlier save put there),
/// and a recording that is to leave the file is out of it.
pub(crate) fn for_saving(song: Song) -> Song {
    let Some(state) = MediaState::of_song(&song) else {
        return song;
    };
    if state.in_file == Some(false) && !state.embedded() {
        return if song.embedded_audio().is_some() {
            song.without_backing_track()
        } else {
            song
        };
    }
    match exported(&song, &state) {
        Some(points) => song.with_embedded_sync_points(&points),
        None => song,
    }
}

/// A recording to put into the saved file; the save reads it, not the UI.
#[derive(Debug, Clone)]
pub(crate) struct ToEmbed {
    /// Where it is, as the song links it.
    pub path: PathBuf,
    /// Its file's name.
    pub name: String,
    pub enabled: bool,
    pub level: Level,
    /// The backing track's frame padding, and the sync points counted from it.
    pub padding: i64,
    pub points: Vec<EmbeddedSyncPoint>,
}

/// What a save of `song` puts into the file: the recording linked at `path`, when the person
/// chose to have it there.
pub(crate) fn to_embed(song: &Song, path: Option<PathBuf>) -> Option<ToEmbed> {
    let state = MediaState::of_song(song).filter(MediaState::saved_in_file)?;
    let Some(MediaSource::Local { name, .. }) = &state.source else {
        return None;
    };
    let padding = new_padding(&state);
    Some(ToEmbed {
        path: path?,
        name: name.clone(),
        enabled: state.enabled,
        level: state.recording,
        padding,
        points: gp8_points(song, &state, padding).unwrap_or_default(),
    })
}

/// The frame padding of a new backing track: as Guitar Pro 8 counts, the frames start where
/// bar 1 is pinned (its padding the negative of that place), or at the recording's start when
/// it is not pinned.
fn new_padding(state: &MediaState) -> i64 {
    state
        .points
        .iter()
        .find(|point| point.measure == 0 && point.beat == 0 && point.occurrence == 0)
        .and_then(|point| {
            i64::try_from(i128::from(point.media_micros) * GP8_FRAMES_PER_SECOND / 1_000_000).ok()
        })
        .map_or(0, i64::saturating_neg)
}

/// `state`'s points as GP8 sync points for `song`, when its media is the backing track the
/// song embeds; `None` otherwise (the file keeps what it has).
pub(crate) fn exported(song: &Song, state: &MediaState) -> Option<Vec<EmbeddedSyncPoint>> {
    let audio = song.embedded_audio()?;
    if !state.embedded() && !state.saved_in_file() {
        return None;
    }
    gp8_points(song, state, audio.frame_padding)
}

/// `state`'s points as GP8 sync points, their frames counted from `padding` frames into the
/// recording (the backing track's own frame padding).
pub(crate) fn gp8_points(
    song: &Song,
    state: &MediaState,
    padding: i64,
) -> Option<Vec<EmbeddedSyncPoint>> {
    let sequence = Sequence::new(song, None).ok()?;
    // Every point that fits, as (tick, media time, the point), in playing order.
    let mut anchors: Vec<(u64, i64, MediaPoint)> = state
        .points
        .iter()
        .filter_map(|point| {
            let tick = resolve_point(
                song,
                &sequence,
                &SyncPoint {
                    measure: MeasureIndex::new(point.measure),
                    beat: BeatIndex::new(point.beat),
                    occurrence: point.occurrence,
                    media_micros: 0,
                },
            )
            .ok()?;
            Some((tick, point.media_micros, *point))
        })
        .collect();
    anchors.sort_by_key(|anchor| anchor.0);
    // The tempo share (written over recorded time) from each anchor to the next; the last
    // keeps the one before it, as playback does.
    let shares: Vec<f64> = anchors
        .windows(2)
        .filter_map(|pair| match pair {
            [from, to] => Some(share_between(&sequence, (from.0, from.1), (to.0, to.1))),
            _ => None,
        })
        .collect();
    let points = anchors
        .iter()
        .enumerate()
        .filter_map(|(index, &(tick, micros, point))| {
            let span = sequence
                .measures
                .iter()
                .filter(|span| span.measure.get() == point.measure)
                .nth(point.occurrence)?;
            let length = span.end.saturating_sub(span.start).max(1);
            let position = (tick.saturating_sub(span.start) as f64 / length as f64) as f32;
            let original = bpm_at(&sequence.tempo, tick);
            let share = shares
                .get(index)
                .or_else(|| shares.last())
                .copied()
                .unwrap_or(1.0);
            let frames = i128::from(micros) * GP8_FRAMES_PER_SECOND / 1_000_000;
            let frame_offset = i64::try_from(frames.saturating_add(i128::from(padding))).ok()?;
            let measure = i32::try_from(point.measure).ok()?;
            Some(EmbeddedSyncPoint {
                bar: measure,
                position,
                bar_index: measure,
                bar_occurrence: i32::try_from(point.occurrence).ok()?,
                modified_tempo: Some(rounded(original * share)),
                original_tempo: Some(rounded(original)),
                frame_offset: Some(frame_offset),
            })
        })
        .collect();
    Some(points)
}

/// How much faster than written the recording plays from one (tick, media time) to the
/// next; 1 where that cannot be said.
fn share_between(sequence: &Sequence, from: (u64, i64), to: (u64, i64)) -> f64 {
    let written = sequence.tempo.micros_at(to.0) as f64 - sequence.tempo.micros_at(from.0) as f64;
    let recorded = (to.1 - from.1) as f64;
    if written > 0.0 && recorded > 0.0 {
        written / recorded
    } else {
        1.0
    }
}

/// The written tempo at `tick`, in quarter notes per minute (not rounded to whole beats).
fn bpm_at(tempo: &TempoMap, tick: u64) -> f64 {
    let micros = tempo
        .points()
        .iter()
        .take_while(|(at, _)| *at <= tick)
        .last()
        .map_or(500_000, |(_, micros)| *micros);
    60_000_000.0 / f64::from(micros.max(1))
}

/// `value` to three decimals, as Guitar Pro writes tempos.
fn rounded(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// Whether playback of `state` would follow `song` as GP8 does: the map built from the
/// exported points equals the one from the state's own (for the tests).
#[cfg(test)]
fn same_map(song: &Song, sequence: &Sequence, state: &MediaState) -> bool {
    use gscore_play::MediaSync;
    let ours = MediaSync::new(song, sequence, &state.sync_points());
    let gp8 = exported(song, state).map(|points| {
        MediaSync::from_gp8(
            sequence,
            &points,
            song.embedded_audio().map_or(0, |audio| audio.frame_padding),
        )
    });
    match (ours, gp8) {
        (Ok(ours), Some(Ok(gp8))) => {
            let end = sequence.end;
            (0..=10).all(|step| {
                let tick = end * step / 10;
                ours.media_micros_at(tick)
                    .abs_diff(gp8.media_micros_at(tick))
                    < 100
            })
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "media_gp8_tests.rs"]
mod tests;
