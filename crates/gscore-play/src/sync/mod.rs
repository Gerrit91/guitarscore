//! Score-to-recording synchronization: anchors become a piecewise [`TempoMap`].
//!
//! The map retimes the notes too, not only the displayed cursor. Written tempo changes and
//! holds inside an anchored segment keep their relative sizes; the segment is scaled to meet
//! its next anchor exactly (up to integer-microsecond rounding).

use std::collections::BTreeMap;
use std::sync::Arc;

use gscore_model::{
    BeatIndex, BeatPosition, EmbeddedSyncPoint, MeasureIndex, Song, StaffIndex, TrackIndex,
    VoiceIndex,
};

use crate::{PPQ, Sequence, TempoMap};

/// Most user or imported sync points. This bounds sorting and tempo-map construction.
pub const MAX_SYNC_POINTS: usize = 4096;
/// Latest accepted media time: seven days in microseconds.
pub const MAX_MEDIA_MICROS: u64 = 7 * 24 * 60 * 60 * 1_000_000;
const MICROS_PER_SECOND: u128 = 1_000_000;

/// A user sync point: one beat pinned to an absolute recording time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncPoint {
    /// The measure (zero-based).
    pub measure: MeasureIndex,
    /// The beat in voice 1 of the first track (zero-based).
    pub beat: BeatIndex,
    /// Which played pass of the measure (zero for its first; repeats and jumps play a
    /// measure more than once).
    pub occurrence: usize,
    /// Absolute time in the recording.
    pub media_micros: u64,
}

/// A sync point after its score position has been resolved to a played tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickAnchor {
    /// Tick in the played sequence (repeats included).
    pub tick: u64,
    /// Absolute time in the recording.
    pub media_micros: u64,
}

/// Why a media time map cannot be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncError(String);

impl SyncError {
    fn new(message: impl Into<String>) -> Self {
        SyncError(message.into())
    }
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SyncError {}

/// A reversible score-tick ↔ recording-time map.
#[derive(Debug, Clone)]
pub struct MediaSync {
    tempo: TempoMap,
    anchors: Vec<TickAnchor>,
}

impl MediaSync {
    /// Resolves user `points` against the played passes of their measures in `sequence`. A
    /// point without a place there (its beat was deleted, or the repeat it was on) is left
    /// out; only when none has one is that an error.
    pub fn new(song: &Song, sequence: &Sequence, points: &[SyncPoint]) -> Result<Self, SyncError> {
        if points.is_empty() {
            return Err(SyncError::new("place at least one sync point"));
        }
        if points.len() > MAX_SYNC_POINTS {
            return Err(SyncError::new(format!(
                "at most {MAX_SYNC_POINTS} sync points are supported"
            )));
        }
        let mut anchors = Vec::with_capacity(points.len());
        let mut unplaced = None;
        for point in points {
            match resolve_point(song, sequence, point) {
                Ok(tick) => anchors.push(TickAnchor {
                    tick,
                    media_micros: point.media_micros,
                }),
                Err(error) => unplaced = Some(error),
            }
        }
        match unplaced {
            Some(error) if anchors.is_empty() => Err(error),
            _ => Self::from_ticks(sequence, &anchors),
        }
    }

    /// Converts GP8's bar-fraction/frame-offset anchors. GP8 frame offsets and
    /// `frame_padding` are in 44,100 Hz units, regardless of the audio's own sample rate.
    pub fn from_gp8(
        sequence: &Sequence,
        points: &[EmbeddedSyncPoint],
        frame_padding: i64,
    ) -> Result<Self, SyncError> {
        if points.is_empty() {
            return Err(SyncError::new("the GP8 file has no sync points"));
        }
        if points.len() > MAX_SYNC_POINTS {
            return Err(SyncError::new("the GP8 file has too many sync points"));
        }
        let mut anchors = Vec::with_capacity(points.len());
        for point in points {
            if point.bar_index < 0 || point.bar_occurrence < 0 {
                return Err(SyncError::new("a GP8 sync point has a negative bar"));
            }
            if !point.position.is_finite() || !(0.0..=1.0).contains(&point.position) {
                return Err(SyncError::new(
                    "a GP8 sync point has an invalid bar position",
                ));
            }
            let measure = usize::try_from(point.bar_index)
                .map_err(|_| SyncError::new("a GP8 sync point has an invalid master bar"))?;
            let occurrence = usize::try_from(point.bar_occurrence)
                .map_err(|_| SyncError::new("a GP8 sync point has an invalid occurrence"))?;
            let span = sequence
                .measures
                .iter()
                .filter(|span| span.measure.get() == measure)
                .nth(occurrence)
                .ok_or_else(|| SyncError::new("a GP8 sync point names an unplayed bar"))?;
            let offset = point
                .frame_offset
                .and_then(|offset| offset.checked_sub(frame_padding))
                .filter(|offset| *offset >= 0)
                .ok_or_else(|| SyncError::new("a GP8 sync point has no valid frame offset"))?;
            let frame = u128::try_from(offset)
                .map_err(|_| SyncError::new("a GP8 sync point has an invalid frame offset"))?;
            let media = frame
                .saturating_mul(MICROS_PER_SECOND)
                .checked_div(44_100)
                .unwrap_or(u128::MAX);
            let media_micros = u64::try_from(media)
                .map_err(|_| SyncError::new("a GP8 sync point is too far into the recording"))?;
            let length = span.end.saturating_sub(span.start);
            if length > (1_u64 << 53) {
                return Err(SyncError::new("a GP8 sync point's bar is too long"));
            }
            let within = ((length as f64) * f64::from(point.position)).round();
            let within = if within.is_finite() && within >= 0.0 && within <= u64::MAX as f64 {
                within as u64
            } else {
                return Err(SyncError::new("a GP8 sync point has an invalid position"));
            };
            anchors.push(TickAnchor {
                tick: span.start.saturating_add(within).min(span.end),
                media_micros,
            });
        }
        Self::from_ticks(sequence, &anchors)
    }

    /// Builds a map from already resolved `anchors`, in any order. If the first is not at
    /// tick zero, score time zero maps to recording time zero.
    pub fn from_ticks(sequence: &Sequence, anchors: &[TickAnchor]) -> Result<Self, SyncError> {
        if anchors.is_empty() || anchors.len() > MAX_SYNC_POINTS {
            return Err(SyncError::new("the sync point count is invalid"));
        }
        let mut anchors = anchors.to_vec();
        anchors.sort_by_key(|anchor| anchor.tick);
        for anchor in &anchors {
            if anchor.tick > sequence.end || anchor.media_micros > MAX_MEDIA_MICROS {
                return Err(SyncError::new(
                    "a sync point lies outside the score or media limit",
                ));
            }
        }
        if anchors.first().is_some_and(|anchor| anchor.tick > 0) {
            anchors.insert(
                0,
                TickAnchor {
                    tick: 0,
                    media_micros: 0,
                },
            );
        }
        for pair in anchors.windows(2) {
            let [first, second] = pair else {
                return Err(SyncError::new("invalid sync points"));
            };
            if first.tick == second.tick || first.media_micros >= second.media_micros {
                return Err(SyncError::new(
                    "sync points must have increasing score and media times",
                ));
            }
        }
        let tempo = warped_tempo(&sequence.tempo, &anchors)?;
        Ok(MediaSync { tempo, anchors })
    }

    /// The resolved anchors, including the implicit `(0, 0)` one when needed.
    pub fn anchors(&self) -> &[TickAnchor] {
        &self.anchors
    }

    /// Recording time at a played score tick.
    pub fn media_micros_at(&self, tick: u64) -> u64 {
        self.tempo.micros_at(tick)
    }

    /// Played score tick at a recording time.
    pub fn tick_at(&self, media_micros: u64) -> u64 {
        self.tempo.tick_at(media_micros)
    }

    /// A copy of `sequence` whose notes and measures use this media time map.
    pub fn synchronize(&self, sequence: &Sequence) -> Sequence {
        let mut synchronized = sequence.clone();
        synchronized.tempo = self.tempo.clone();
        Arc::make_mut(&mut synchronized.performance).tempo = self.tempo.clone();
        synchronized
    }
}

/// The sequence a recording is matched against: every track of `song`, muted and soloed
/// ones alike. A recording holds the whole band whatever the mixer says (a track muted in
/// the file, say the one that plays the intro alone, still sounds in it).
pub fn sync_sequence(song: &Song) -> Result<Sequence, gscore_model::ModelError> {
    let mut every = song.clone();
    for index in 0..every.track_count() {
        let track = TrackIndex::new(index);
        let _ = every.set_track_mute(track, false)?;
        let _ = every.set_track_solo(track, false)?;
    }
    Sequence::new(&every, None)
}

/// The played tick of `point`'s beat in `sequence` (its pass of a repeated measure), or why
/// it has none. Ticks do not change when a sequence is synchronized, so either serves.
pub fn resolve_point(
    song: &Song,
    sequence: &Sequence,
    point: &SyncPoint,
) -> Result<u64, SyncError> {
    if song.track_count() == 0 || point.measure.get() >= song.measure_count() {
        return Err(SyncError::new(format!(
            "measure {} does not exist",
            point.measure.get().saturating_add(1)
        )));
    }
    let at = BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: point.measure,
        voice: VoiceIndex::new(0),
        beat: point.beat,
    };
    let valid_beat = song.beat(at).is_some()
        || (point.beat.get() == 0
            && song
                .measure_at(at)
                .is_some_and(|measure| measure.voices().len() == 0));
    if !valid_beat {
        return Err(SyncError::new(format!(
            "beat {} of measure {} does not exist",
            point.beat.get().saturating_add(1),
            point.measure.get().saturating_add(1)
        )));
    }
    let not_played = || {
        SyncError::new(format!(
            "measure {} is not in the playback order",
            point.measure.get().saturating_add(1)
        ))
    };
    let first = sequence.tick_of(song, at).ok_or_else(not_played)?;
    let mut passes = sequence
        .measures
        .iter()
        .filter(|span| span.measure == point.measure);
    let first_pass = passes.next().ok_or_else(not_played)?;
    let tick = if point.occurrence == 0 {
        first
    } else {
        let pass = passes
            .nth(point.occurrence.saturating_sub(1))
            .ok_or_else(|| {
                SyncError::new(format!(
                    "measure {} is not played {} times",
                    point.measure.get().saturating_add(1),
                    point.occurrence.saturating_add(1)
                ))
            })?;
        // The beat lies as far into every pass (a pass of a measure has its length).
        pass.start
            .saturating_add(first.saturating_sub(first_pass.start))
            .min(pass.end)
    };
    Ok(tick)
}

/// Builds the piecewise-scaled tempo map. Each finite segment gets a tiny correction hold at
/// its end, so integer rounding never accumulates across anchors.
fn warped_tempo(base: &TempoMap, anchors: &[TickAnchor]) -> Result<TempoMap, SyncError> {
    let first = anchors
        .first()
        .ok_or_else(|| SyncError::new("no sync points"))?;
    let mut points = BTreeMap::new();
    let mut holds = BTreeMap::new();
    if first.media_micros > 0 {
        holds.insert(0, first.media_micros);
    }
    let mut last_scale = 1.0;
    for pair in anchors.windows(2) {
        let [start, end] = pair else {
            return Err(SyncError::new("invalid sync points"));
        };
        let base_micros = base
            .micros_at(end.tick)
            .saturating_sub(base.micros_at(start.tick));
        if base_micros == 0 {
            return Err(SyncError::new("a sync segment has no written duration"));
        }
        let desired = end.media_micros.saturating_sub(start.media_micros);
        let scale = desired as f64 / base_micros as f64;
        add_segment(
            base,
            start.tick,
            Some(end.tick),
            scale,
            &mut points,
            &mut holds,
        )?;
        let made = segment_micros(base, start.tick, end.tick, scale, &points, &holds)?;
        if made > desired {
            return Err(SyncError::new("a sync segment cannot be represented"));
        }
        add_hold(&mut holds, end.tick, desired.saturating_sub(made));
        last_scale = scale;
    }
    if let Some(last) = anchors.last() {
        add_segment(base, last.tick, None, last_scale, &mut points, &mut holds)?;
    }
    let points = points.into_iter().collect();
    let holds = holds.into_iter().collect();
    TempoMap::from_parts(points, holds)
        .ok_or_else(|| SyncError::new("the synchronized tempo map is invalid"))
}

/// Adds one scaled segment, ending just before `end` (or continuing after the last anchor).
fn add_segment(
    base: &TempoMap,
    start: u64,
    end: Option<u64>,
    scale: f64,
    points: &mut BTreeMap<u64, u32>,
    holds: &mut BTreeMap<u64, u64>,
) -> Result<(), SyncError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(SyncError::new("a sync segment has an invalid tempo"));
    }
    let mut cuts = vec![start];
    cuts.extend(
        base.points()
            .iter()
            .map(|&(tick, _)| tick)
            .filter(|tick| *tick > start && end.is_none_or(|end| *tick < end)),
    );
    cuts.extend(end);
    let initial_rate = scaled_rate(rate_at(base, start), scale)?;
    points.insert(start, initial_rate);
    for pair in cuts.windows(2) {
        let [from, to] = pair else {
            return Err(SyncError::new("invalid tempo segment"));
        };
        points.insert(*from, scaled_rate(rate_at(base, *from), scale)?);
        let _ = to;
    }
    for &(tick, pause) in base.pauses() {
        if tick > start && end.is_none_or(|end| tick <= end) {
            add_hold(holds, tick, scaled_micros(pause, scale)?);
        }
    }
    Ok(())
}

/// The scaled duration of a finite segment as the maps being built represent it.
fn segment_micros(
    base: &TempoMap,
    start: u64,
    end: u64,
    scale: f64,
    points: &BTreeMap<u64, u32>,
    holds: &BTreeMap<u64, u64>,
) -> Result<u64, SyncError> {
    let mut total = 0_u128;
    let mut cuts = vec![start];
    cuts.extend(
        base.points()
            .iter()
            .map(|&(tick, _)| tick)
            .filter(|tick| *tick > start && *tick < end),
    );
    cuts.push(end);
    for pair in cuts.windows(2) {
        let [from, to] = pair else {
            return Err(SyncError::new("invalid tempo segment"));
        };
        let rate = points
            .get(from)
            .copied()
            .ok_or_else(|| SyncError::new("the synchronized tempo map has a missing segment"))?;
        total = total.saturating_add(u128::from(span_micros(to.saturating_sub(*from), rate)));
    }
    for (&_tick, &pause) in holds.range((
        std::ops::Bound::Excluded(start),
        std::ops::Bound::Included(end),
    )) {
        // A correction from an earlier segment ends at `start` and is not part of this one.
        let _ = scale;
        total = total.saturating_add(u128::from(pause));
    }
    u64::try_from(total).map_err(|_| SyncError::new("a sync segment is too long"))
}

fn rate_at(tempo: &TempoMap, tick: u64) -> u32 {
    let at = tempo.points().partition_point(|&(start, _)| start <= tick);
    at.checked_sub(1)
        .and_then(|index| tempo.points().get(index))
        .or_else(|| tempo.points().first())
        .map_or(1, |&(_, rate)| rate.max(1))
}

fn scaled_rate(rate: u32, scale: f64) -> Result<u32, SyncError> {
    let scaled = (f64::from(rate) * scale).floor();
    if !scaled.is_finite() || scaled < 1.0 || scaled > f64::from(u32::MAX) {
        return Err(SyncError::new(
            "sync points imply a tempo outside the supported range",
        ));
    }
    Ok(scaled as u32)
}

fn scaled_micros(micros: u64, scale: f64) -> Result<u64, SyncError> {
    let scaled = (micros as f64 * scale).floor();
    if !scaled.is_finite() || scaled < 0.0 || scaled > u64::MAX as f64 {
        return Err(SyncError::new("a scaled hold is too long"));
    }
    Ok(scaled as u64)
}

fn span_micros(ticks: u64, rate: u32) -> u64 {
    let micros = u128::from(ticks)
        .saturating_mul(u128::from(rate))
        .checked_div(u128::from(PPQ))
        .unwrap_or(0);
    u64::try_from(micros).unwrap_or(u64::MAX)
}

fn add_hold(holds: &mut BTreeMap<u64, u64>, tick: u64, micros: u64) {
    if micros == 0 {
        return;
    }
    holds
        .entry(tick)
        .and_modify(|existing| *existing = existing.saturating_add(micros))
        .or_insert(micros);
}

#[cfg(test)]
mod tests;
