//! Landmarks (M27): the moments of a song a sync cannot mistake, found in the score and in
//! the recording and paired before the bars in between are searched for.
//!
//! The matcher weighs every moment alike, so on a dense riff that repeats every beat it
//! drifts, and a band entering after a quiet passage counts no more than any half second
//! of riffing. Two kinds of moments stand out in almost any song:
//!
//! - **Entry**: the band comes in. In the score, more parts sound at once after a stretch
//!   where fewer did (drums, bass and guitars after one guitar alone); in the recording,
//!   it gets clearly louder at once. (Loudness alone is not compared: a held chord of one
//!   guitar is as loud in a render as the whole band, but not in the recording.)
//! - **After a gap**: everything stops for a moment, then plays on. In the score no part
//!   sounds for at least [`GAP_SECONDS`]; in the recording the level drops far below what
//!   follows.
//!
//! The landmarks of both are paired by the chain that pairs the most of them with a tempo
//! close to the recording's overall tempo against the score (a band without a click
//! drifts a few per cent, so a chain may bend a little), through the bars placed by hand.
//! A repeated passage of entries (four times the same break) is then taken as a whole and
//! not shifted by one. Each pair becomes a bar placed as if by hand.

use gscore_play::{MidiEvent, Sequence};

/// The step of the parts count and of the recording's level.
const HOP: f64 = 0.05;
/// How long before a moment is compared with what follows.
const BEFORE_SECONDS: f64 = 1.5;
/// How long after a moment it must last.
const AFTER_SECONDS: f64 = 0.4;
/// The shortest stop that counts as a gap.
const GAP_SECONDS: f64 = 0.25;
/// How many more parts must sound, on average, for an entry in the score.
const MIN_PART_RISE: f64 = 1.5;
/// How much louder (dB) a recording must get for an entry.
const MIN_LOUDNESS_RISE: f64 = 5.0;
/// How far (dB) below what follows a recording's gap must be.
const MIN_GAP_DEPTH: f64 = 20.0;
/// Of landmarks of one kind closer than this, only the strongest counts.
const PEAK_REACH_SECONDS: f64 = 1.0;
/// How long a drum hit counts as sounding.
const DRUM_SOUND_SECONDS: f64 = 0.3;
/// How long a held note counts as sounding at most.
const LONGEST_NOTE_SECONDS: f64 = 3.0;
/// How far from where the first path says a landmark of the score may be paired: at
/// least this, or [`SEARCH_SHARE`] of its time into the song.
const SEARCH_SECONDS: f64 = 6.0;
const SEARCH_SHARE: f64 = 0.08;
/// How far the tempo between two pairs may be from the overall tempo, as a factor.
const MAX_BEND: f64 = 1.1;
/// What bending the tempo between two pairs costs, per unit of its log.
const BEND_COST: f64 = 4.0;
/// The shortest time between two pairs of a chain (written seconds).
const MIN_PAIR_GAP: f64 = 1.0;
/// The shortest chain (written seconds) whose own tempo is trusted over the first path's.
const LONG_CHAIN_SECONDS: f64 = 60.0;
/// What a bar placed by hand is worth in the chain: it is always part of it.
const PLACED_GAIN: f64 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Entry,
    AfterGap,
}

/// One moment that stands out: when (written or recording seconds), what kind, how
/// strongly (0 to 1).
#[derive(Debug, Clone, Copy)]
pub(super) struct Landmark {
    pub seconds: f64,
    pub kind: Kind,
    pub strength: f64,
    /// The played tick it lies at (the score's only).
    pub tick: u64,
}

/// The landmarks of `sequence` (played as written): where more parts start sounding at
/// once, or everything plays on after a stop.
pub(super) fn score_landmarks(sequence: &Sequence) -> Vec<Landmark> {
    let seconds = |tick: u64| sequence.tempo.micros_at(tick) as f64 / 1e6;
    let length = sequence.micros() as f64 / 1e6;
    let frames = ((length / HOP).ceil() as usize).saturating_add(2);
    let drums = sequence.drum_channels();
    let is_drum = |channel: gscore_play::Channel| {
        drums
            .get(usize::from(channel.get()))
            .copied()
            .unwrap_or(false)
    };
    // Which parts (tracks) sound in each frame, and the first note starting in it.
    let parts = sequence.tracks.len().max(1);
    let mut sounding = vec![vec![false; parts]; frames];
    let mut first_start: Vec<Option<u64>> = vec![None; frames];
    let mut held: std::collections::HashMap<(usize, u8, u8), f64> =
        std::collections::HashMap::new();
    let mut mark = |part: usize, from: f64, to: f64| {
        let first = (from / HOP) as usize;
        let last = ((to / HOP) as usize).min(frames.saturating_sub(1));
        for frame in sounding.get_mut(first..=last).unwrap_or_default() {
            if let Some(slot) = frame.get_mut(part.min(parts - 1)) {
                *slot = true;
            }
        }
    };
    for timed in &sequence.events {
        let part = timed.track;
        match timed.event {
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 => {
                let at = seconds(timed.tick);
                if let Some(slot) = first_start.get_mut((at / HOP) as usize)
                    && slot.is_none_or(|tick| timed.tick < tick)
                {
                    *slot = Some(timed.tick);
                }
                if is_drum(channel) {
                    mark(part, at, at + DRUM_SOUND_SECONDS);
                } else if let Some(start) = held.insert((part, channel.get(), key), at) {
                    mark(part, start, at.min(start + LONGEST_NOTE_SECONDS));
                }
            }
            MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key } => {
                if let Some(start) = held.remove(&(part, channel.get(), key)) {
                    let end = seconds(timed.tick);
                    mark(part, start, end.min(start + LONGEST_NOTE_SECONDS));
                }
            }
            _ => {}
        }
    }
    for ((part, _, _), start) in held {
        mark(part, start, length.min(start + LONGEST_NOTE_SECONDS));
    }
    let count: Vec<f64> = sounding
        .iter()
        .map(|frame| frame.iter().filter(|on| **on).count() as f64)
        .collect();
    let (before, after, gap) = (
        frames_of(BEFORE_SECONDS),
        frames_of(AFTER_SECONDS),
        frames_of(GAP_SECONDS),
    );
    let mut found = Vec::new();
    let mut played_before = false;
    for (frame, start) in first_start.iter().enumerate() {
        let Some(tick) = *start else { continue };
        let starts_song = !played_before;
        played_before = true;
        if starts_song || frame < gap || frame + after > count.len() {
            continue;
        }
        let pre = mean(count.get(frame.saturating_sub(before)..frame));
        let post = mean(count.get(frame..frame + after));
        let silent_before = count
            .get(frame - gap..frame)
            .is_some_and(|counts| counts.iter().all(|c| *c == 0.0));
        let at = seconds(tick);
        if silent_before && post >= 1.0 {
            found.push(Landmark {
                seconds: at,
                kind: Kind::AfterGap,
                strength: (post / parts as f64).min(1.0),
                tick,
            });
        } else if post - pre >= MIN_PART_RISE {
            found.push(Landmark {
                seconds: at,
                kind: Kind::Entry,
                strength: ((post - pre) / parts as f64).min(1.0),
                tick,
            });
        }
    }
    strongest(found)
}

/// The landmarks of a recording (`mono`, at `rate`): where it gets clearly louder at once,
/// or plays on after a stop.
pub(super) fn recording_landmarks(mono: &[f32], rate: f32) -> Vec<Landmark> {
    let hop = ((f64::from(rate) * HOP).round() as usize).max(1);
    let level: Vec<f64> = mono
        .chunks(hop)
        .map(|chunk| {
            let power = chunk
                .iter()
                .map(|s| f64::from(*s) * f64::from(*s))
                .sum::<f64>()
                / chunk.len().max(1) as f64;
            10.0 * (power + 1e-10).log10()
        })
        .collect();
    let (before, after, gap) = (
        frames_of(BEFORE_SECONDS),
        frames_of(AFTER_SECONDS),
        frames_of(GAP_SECONDS),
    );
    // (rise, depth) of each frame that has a whole stretch before and after it.
    let measures: Vec<(f64, f64)> = (before..level.len().saturating_sub(after))
        .map(|frame| {
            let pre = mean(level.get(frame - before..frame));
            let post = mean(level.get(frame..frame + after));
            let low = level
                .get(frame - gap..frame)
                .unwrap_or_default()
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min);
            (post - pre, post - low)
        })
        .collect();
    // Only where a measure peaks: not on the slope at the edge of the frames measured
    // (music right from the start rises there, and has no moment to place).
    let peak = |index: usize, value: fn(&(f64, f64)) -> f64| {
        let here = measures.get(index).map_or(f64::NEG_INFINITY, value);
        index > 0
            && measures.get(index - 1).is_some_and(|m| value(m) < here)
            && measures.get(index + 1).is_none_or(|m| value(m) <= here)
    };
    let mut found = Vec::new();
    for (index, &(rise, depth)) in measures.iter().enumerate() {
        let seconds = (index + before) as f64 * HOP;
        if depth >= MIN_GAP_DEPTH && peak(index, |m| m.1) {
            found.push(Landmark {
                seconds,
                kind: Kind::AfterGap,
                strength: (depth / (2.0 * MIN_GAP_DEPTH)).min(1.0),
                tick: 0,
            });
        }
        if rise >= MIN_LOUDNESS_RISE && peak(index, |m| m.0) {
            found.push(Landmark {
                seconds,
                kind: Kind::Entry,
                strength: (rise / (3.0 * MIN_LOUDNESS_RISE)).min(1.0),
                tick: 0,
            });
        }
    }
    strongest(found)
}

/// Of landmarks of one kind within [`PEAK_REACH_SECONDS`] of each other, the strongest.
fn strongest(found: Vec<Landmark>) -> Vec<Landmark> {
    let mut kept: Vec<Landmark> = found
        .iter()
        .filter(|landmark| {
            !found.iter().any(|other| {
                other.kind == landmark.kind
                    && (other.seconds - landmark.seconds).abs() <= PEAK_REACH_SECONDS
                    && (other.strength > landmark.strength
                        || (other.strength == landmark.strength
                            && other.seconds < landmark.seconds))
            })
        })
        .copied()
        .collect();
    kept.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    kept
}

/// The pairs of `score` and `recording` landmarks (written seconds of the score's, its
/// tick, recording seconds) on the best chain: through every bar placed by hand
/// (`placed`, written and recording seconds), each pair within reach of where `predict`
/// puts the score's landmark, the tempo between pairs within [`MAX_BEND`] of `ratio`
/// (recording seconds per written second).
pub(super) fn pair(
    score: &[Landmark],
    recording: &[Landmark],
    placed: &[(f64, f64)],
    predict: &dyn Fn(f64) -> f64,
    ratio: f64,
) -> Vec<(u64, f64)> {
    // The first path's tempo can be a few per cent off on a dense mix; a long chain tells
    // it better, and the chain is then looked for again at that tempo.
    let first = chain(score, recording, placed, predict, ratio);
    match (first.first(), first.last()) {
        (Some(a), Some(b)) if b.0 - a.0 >= LONG_CHAIN_SECONDS => {
            let better = ((b.2 - a.2) / (b.0 - a.0)).clamp(ratio / MAX_BEND, ratio * MAX_BEND);
            chain(score, recording, placed, predict, better)
                .into_iter()
                .map(|(_, tick, heard)| (tick, heard))
                .collect()
        }
        _ => first
            .into_iter()
            .map(|(_, tick, heard)| (tick, heard))
            .collect(),
    }
}

/// [`pair`] at the tempo `ratio`: (written seconds, tick, recording seconds) of each pair.
fn chain(
    score: &[Landmark],
    recording: &[Landmark],
    placed: &[(f64, f64)],
    predict: &dyn Fn(f64) -> f64,
    ratio: f64,
) -> Vec<(f64, u64, f64)> {
    // (written, recording, gain, tick of a landmark or none for a placed bar)
    let mut nodes: Vec<(f64, f64, f64, Option<u64>)> = placed
        .iter()
        .map(|&(written, heard)| (written, heard, PLACED_GAIN, None))
        .collect();
    for landmark in score {
        let expected = predict(landmark.seconds);
        let reach = SEARCH_SECONDS.max(SEARCH_SHARE * landmark.seconds);
        for heard in recording {
            let off = (heard.seconds - expected).abs();
            // A gap in the score is heard as a gap or as an entry; an entry as an entry
            // or as a gap (a band that stopped dead before it).
            if off > reach {
                continue;
            }
            let same = heard.kind == landmark.kind;
            let gain = 1.0 + 0.5 * landmark.strength.min(heard.strength)
                - 0.3 * off / reach
                - if same { 0.0 } else { 0.5 };
            nodes.push((landmark.seconds, heard.seconds, gain, Some(landmark.tick)));
        }
    }
    nodes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut best: Vec<(f64, Option<usize>)> = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let mut value = (node.2, None);
        for (earlier, before) in nodes.iter().enumerate().take(index) {
            let (written, heard) = (node.0 - before.0, node.1 - before.1);
            if written < MIN_PAIR_GAP || heard <= 0.0 {
                continue;
            }
            let bend = (heard / written / ratio).ln().abs();
            if bend > MAX_BEND.ln() {
                continue;
            }
            let total = best.get(earlier).map_or(0.0, |b| b.0) + node.2 - BEND_COST * bend;
            if total > value.0 {
                value = (total, Some(earlier));
            }
        }
        best.push(value);
    }
    let Some(mut at) = best
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.0.total_cmp(&b.1.0))
        .map(|(index, _)| index)
    else {
        return Vec::new();
    };
    let mut chain = Vec::new();
    loop {
        if let Some(node) = nodes.get(at)
            && let Some(tick) = node.3
        {
            chain.push((node.0, tick, node.1));
        }
        match best.get(at).and_then(|b| b.1) {
            Some(earlier) => at = earlier,
            None => break,
        }
    }
    chain.reverse();
    chain
}

fn frames_of(seconds: f64) -> usize {
    (seconds / HOP).round() as usize
}

fn mean(values: Option<&[f64]>) -> f64 {
    let values = values.unwrap_or_default();
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}
