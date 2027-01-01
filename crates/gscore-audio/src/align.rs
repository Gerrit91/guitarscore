//! Automatic sync (M27): where the score's bars lie in a recording of it, found by
//! matching the two, so the song can follow the recording without placing a marker.
//!
//! Both are turned into a sequence of feature frames, every [`HOP_SECONDS`]:
//!
//! - **Chroma**: how strong each of the twelve pitch classes sounds. In the recording from a
//!   short-time spectrum (65 Hz to 2 kHz, each bin to its nearest semitone); in the score
//!   from its notes, each sounding with a decay and a little of its fifth and third
//!   overtones, as a plucked string does. Drums are left out.
//! - **Onsets**: how much starts in the frame. In the recording the spectral flux (the rise
//!   in log magnitude); in the score the velocities of the notes that start there, drums
//!   included.
//!
//! Frames are compared by the cosine distance of their chroma plus a part of their onset
//! difference. Dynamic time warping then finds the cheapest path through the score's frames
//! along the recording's: the whole score is matched, but the recording may start and end
//! anywhere (an intro, applause), and the path may run between half and twice the score's
//! speed; each change of speed costs a little ([`STEP_PENALTY`]), so the tempo stays
//! steady where the music does not clearly say otherwise. To stay fast and small for long recordings, the path is first found on frames
//! averaged in groups, then refined at full resolution in a band around it.
//!
//! Every frame weighs alike, so on a dense riff that repeats every beat the path drifts,
//! and the band entering after a quiet passage counts no more than any half second of
//! riffing. So the moments that cannot be mistaken (an entry, a stop and on) are found in
//! both first and paired (see [`landmarks`]); where the search on its own puts their bars
//! elsewhere, they guide a second search as bars placed by hand do.
//!
//! Bars in which no note starts are left out: the sync places them between their
//! neighbours as written. The path gives each played bar's time in the recording (between frames, linearly), kept
//! in order. Every score frame pays for one cell, the one the step from two frames back
//! passes too, or the path would start late and hurry to catch up (fewer cells would cost
//! less).
//!
//! References: M. Müller, "Fundamentals of Music Processing" (Springer, 2015), chapters 3
//! (chroma features, DTW and its step-size conditions) and 7 (subsequence DTW); S. Salvador
//! and P. Chan, "FastDTW" (2007), for the coarse-to-fine band.

use gscore_play::{Channel, MidiEvent, Sequence};

#[path = "align_landmarks.rs"]
mod landmarks;

/// The time between two feature frames, about. The exact hop is a whole number of samples.
const HOP_SECONDS: f64 = 0.05;
/// The rate the recording is analysed at, about (enough for the pitches that make chroma).
const ANALYSIS_RATE: u32 = 11_025;
/// The spectrum's window, in samples at the analysis rate (about 190 ms).
const WINDOW: usize = 2048;
/// The onset curve's step and window (about 46 ms).
const FINE_HOP_SECONDS: f64 = 0.005;
const ONSET_WINDOW: usize = 512;
/// How far a bar may move when its onsets are lined up.
const REFINE_SECONDS: f64 = 0.08;
/// The score around a bar whose onsets are lined up: before it and after it.
const REFINE_BEFORE: f64 = 0.5;
const REFINE_AFTER: f64 = 1.5;
/// How much earlier than a note the onset curve rises (its window sees the note coming).
const ONSET_LEAD: f64 = 0.008;
/// The pitches the recording's chroma is taken from, in Hz.
const LOWEST_HZ: f32 = 65.0;
const HIGHEST_HZ: f32 = 2000.0;
/// What a step that changes the speed costs: a steady tempo is likelier. Without it, a
/// real mix (distorted guitars give weak chroma) made the path race and lag by up to half
/// the speed from bar to bar; with it, a song recorded to a click keeps its tempo, and real
/// changes (a ritardando) still show.
const STEP_PENALTY: f32 = 0.4;
/// How much the onset difference counts against the chroma distance.
const ONSET_WEIGHT: f32 = 0.5;
/// Most cells of the coarse matrix (frames are averaged in larger groups beyond).
const COARSE_CELLS: usize = 2_000_000;
/// The fine pass's band on each side of the coarse path, in fine frames.
const BAND: usize = 12;
/// A match worse than this (mean cost along the path, 0 perfect) is not used.
const WORST_COST: f32 = 0.8;
/// Bars this close together in the recording are pulled apart (sync points must increase).
const MIN_BAR_MICROS: i64 = 20_000;

/// Where the played bars lie in a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoSync {
    /// Each played bar of the sequence that lies in the recording: its index in
    /// `Sequence::measures` and its time in the recording, in playing order. A bar can
    /// start before the recording does (negative): a pickup, its rests not recorded.
    pub bars: Vec<(usize, i64)>,
    /// How well the two matched: the mean cost along the path, 0 (perfect) to about 1.5.
    pub cost: f32,
}

/// How the band keeps time, for the bars between those placed by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Timing {
    /// Without a click: the bars between placed ones are where the music says (the band
    /// speeds up and slows down in between).
    #[default]
    Free,
    /// To a click: the bars between placed ones are spaced by the written tempo, a straight
    /// line from one placed bar to the next. Exact when the band kept to the click, and
    /// untroubled by a dense mix.
    Steady,
}

/// Why no sync was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlignError {
    /// The score or the recording has nothing to compare (no notes, silence, too short).
    Empty(String),
    /// They do not match well enough to trust.
    NoMatch,
    /// Asked to stop.
    Cancelled,
}

impl std::fmt::Display for AlignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AlignError::Empty(what) => write!(f, "{what}"),
            AlignError::NoMatch => write!(
                f,
                "the recording does not sound enough like the score to sync it; place the \
                 bars by hand (right-click the waveform)"
            ),
            AlignError::Cancelled => write!(f, "the sync was cancelled"),
        }
    }
}

impl std::error::Error for AlignError {}

/// Finds where `sequence`'s played bars lie in the recording `samples` (16-bit, `channels`
/// interleaved, at `sample_rate`). `sequence` is the song at its own tempo. `cancel` is
/// asked now and then; when it says yes, the search stops.
pub fn align_recording(
    sequence: &Sequence,
    samples: &[i16],
    channels: usize,
    sample_rate: u32,
    cancel: &dyn Fn() -> bool,
) -> Result<AutoSync, AlignError> {
    align_recording_near(
        sequence,
        samples,
        channels,
        sample_rate,
        &[],
        Timing::Free,
        cancel,
    )
}

/// Like [`align_recording`], guided by bars placed by hand: `guides` are (index into
/// `sequence.measures`, time in the recording). The path passes through them, the other
/// bars are searched for only within [`GUIDE_SECONDS`] of the path they give and are drawn
/// toward it ([`GUIDE_PULL`]); the guides themselves only snap to the nearest onsets (up to
/// [`REFINE_SECONDS`]). Without guides, the whole recording is searched. `timing` says how
/// the bars between two guides are placed.
pub fn align_recording_near(
    sequence: &Sequence,
    samples: &[i16],
    channels: usize,
    sample_rate: u32,
    guides: &[(usize, i64)],
    timing: Timing,
    cancel: &dyn Fn() -> bool,
) -> Result<AutoSync, AlignError> {
    let analysis = Analysis::new(sample_rate);
    let mono = analysis.mono(samples, channels.max(1));
    let recording = analysis.recording_features(&mono, cancel)?;
    if recording.len() < 4 {
        return Err(AlignError::Empty(
            "the recording is too short to sync".to_owned(),
        ));
    }
    let hop = analysis.hop_seconds;
    let first = score_features(sequence, hop);
    if first.len() < 4 || first.chroma.iter().all(|c| c.iter().all(|v| *v == 0.0)) {
        return Err(AlignError::Empty(
            "the score has no notes to sync with".to_owned(),
        ));
    }
    // A first path, free to change speed anywhere, gives the recording's overall tempo
    // against the score; the score is then stretched to it, so only changes of tempo
    // against it pay [`STEP_PENALTY`].
    // The score is matched from its first note: rests before it are not in the recording
    // (a pickup bar starts before the recording does).
    let onsets = analysis.onset_curve(&mono, cancel)?;
    let free = {
        let skip = skip_rows(first_note_seconds(sequence), hop, first.len());
        let path = shifted(warp(&first.after(skip), &recording, 0.0, cancel)?, skip);
        bar_times(
            sequence,
            &from_start(recording_frame_of(&path, first.len()), skip),
            hop,
            hop,
            recording.len(),
        )
    };
    let guess = tempo_ratio(sequence, &free);
    let first_note = first_note_seconds(sequence);
    // The moments that cannot be mistaken (the band entering, a stop) are paired first and
    // placed as if by hand; the bars in between are then searched for near them.
    let found = landmark_guides(
        sequence,
        (&mono, analysis.rate),
        (&onsets, analysis.fine_seconds),
        &free,
        guides,
        guess,
    );
    // Without bars placed by hand, the search on its own goes first: where it agrees with
    // every landmark, it stands (it follows a slowing ending better than a search bound to
    // the landmarks would); where it does not, the landmarks guide a second search.
    let unguided = if guides.is_empty() {
        let score_hop = hop / guess;
        let score = score_features(sequence, score_hop);
        let skip = skip_rows(first_note, score_hop, score.len());
        let path = shifted(
            warp(&score.after(skip), &recording, STEP_PENALTY, cancel)?,
            skip,
        );
        let along = from_start(recording_frame_of(&path, score.len()), skip);
        let bars = bar_times(sequence, &along, score_hop, hop, recording.len());
        let agrees = found.iter().all(|&(index, micros)| {
            bars.iter()
                .find(|bar| bar.0 == index)
                .is_some_and(|bar| (bar.1 - micros).abs() <= LANDMARK_AGREEMENT_MICROS)
        });
        agrees.then_some((score_hop, score, path, skip))
    } else {
        None
    };
    let found = if unguided.is_some() {
        Vec::new()
    } else {
        found
    };
    let mut all_guides: Vec<(usize, i64)> = guides.iter().copied().chain(found).collect();
    all_guides.sort_by_key(|guide| guide.0);
    let placed = guides;
    let guides = all_guides.as_slice();
    let mut guide = Guide::new(sequence, guides, timing);
    if let Some(guide) = guide.as_mut()
        && !guide.measured
    {
        guide.ratio = guess;
    }
    let (score_hop, score, path, skip) = match (unguided, &guide) {
        (Some(unguided), _) => unguided,
        (None, Some(guide)) => {
            // The guides give the tempo, and a band around their path the search.
            let score_hop = hop / guide.ratio;
            let score = score_features(sequence, score_hop);
            let skip = skip_rows(first_note, score_hop, score.len());
            let reach = (GUIDE_SECONDS / hop).ceil() as usize;
            let columns = recording.len();
            let guided: Vec<f64> = (0..score.len())
                .map(|row| guide.media_seconds(row as f64 * score_hop) / hop)
                .collect();
            // The path passes through the placed bars themselves (a frame either way).
            let pinned: Vec<usize> = guide
                .points
                .iter()
                .map(|point| (point.0 / score_hop).round() as usize)
                .collect();
            let windows: Vec<(usize, usize)> = guided
                .iter()
                .enumerate()
                .map(|(row, &at)| {
                    let at = at.clamp(0.0, columns as f64) as usize;
                    // Wider away from the placed bars: the path they give is less sure
                    // there (an unsteady band drifts off it).
                    let reach = if pinned.contains(&row) {
                        1
                    } else {
                        let away = guide.distance(row as f64 * score_hop);
                        reach + (away * GUIDE_WIDENING / hop) as usize
                    };
                    let low = at.saturating_sub(reach).min(columns.saturating_sub(1));
                    (low, (at + reach + 1).min(columns).max(low + 1))
                })
                .collect();
            let pulls: Vec<f32> = (0..score.len())
                .map(|row| GUIDE_PULL * guide.weight(row as f64 * score_hop) / reach as f32)
                .collect();
            let path = dtw(
                score.len() - skip,
                windows.get(skip..).unwrap_or_default(),
                &|a, b| {
                    let a = a + skip;
                    let off = guided.get(a).map_or(0.0, |at| (b as f64 - at).abs()) as f32;
                    cost(&score, &recording, a, b) + pulls.get(a).copied().unwrap_or(0.0) * off
                },
                match timing {
                    Timing::Free if !placed.is_empty() => GUIDED_PENALTY,
                    _ => STEP_PENALTY,
                },
                cancel,
            )?;
            (score_hop, score, shifted(path, skip), skip)
        }
        (None, None) => {
            let score_hop = hop / guess;
            let score = score_features(sequence, score_hop);
            let skip = skip_rows(first_note, score_hop, score.len());
            let path = warp(&score.after(skip), &recording, STEP_PENALTY, cancel)?;
            (score_hop, score, shifted(path, skip), skip)
        }
    };
    let cost = path_cost(&score, &recording, &path);
    // Bars placed by hand say the recording is this song, however poor the match.
    if !cost.is_finite() || (placed.is_empty() && cost > WORST_COST) {
        return Err(AlignError::NoMatch);
    }
    let along = from_start(recording_frame_of(&path, score.len()), skip);
    let mut bars = bar_times(sequence, &along, score_hop, hop, recording.len());
    // Bars placed by hand take their place, then snap to the onsets like the others (they
    // were placed roughly, by eye).
    if guide.is_some() {
        keep_guides(&mut bars, guides);
    }
    refine(sequence, &mut bars, &onsets, analysis.fine_seconds);
    place_pickup(sequence, &mut bars, first_note);
    keep_heard_bars(sequence, &mut bars);
    if guide.is_some() {
        let snapped: Vec<(usize, i64)> = bars
            .iter()
            .copied()
            .filter(|bar| guides.iter().any(|guide| guide.0 == bar.0))
            .collect();
        keep_guides(&mut bars, &snapped);
    }
    // A bar placed by hand corrects its neighbourhood only: up to the nearest landmark or
    // other placed bar on each side, the bars are where the search near it puts them;
    // beyond, where they are without it (placing a bar must not move good bars far away).
    if !placed.is_empty()
        && let Ok(without) = align_recording_near(
            sequence,
            samples,
            channels,
            sample_rate,
            &[],
            timing,
            cancel,
        )
    {
        bars = near_placed(&bars, &without.bars, guides, placed);
    }
    // A lone bar line a little off (a riff that sounds the same on every beat gives the
    // match nothing to tell a sixteenth apart) goes onto the line between its neighbours.
    // The bars placed by hand and the landmarks stay.
    let fixed: Vec<usize> = guides.iter().map(|guide| guide.0).collect();
    even_out_lone_kinks(sequence, &mut bars, &fixed);
    // To a click, every bar is on the line through the bars placed by hand (as they
    // snapped), before the first and after the last too: what was heard only placed them.
    if timing == Timing::Steady {
        let snapped: Vec<(usize, i64)> = bars
            .iter()
            .copied()
            .filter(|bar| placed.iter().any(|guide| guide.0 == bar.0))
            .collect();
        let end = (mono.len() as f64 / f64::from(analysis.rate) * 1e6) as i64;
        if let Some(line) = steady_line(sequence, &snapped, guess, end) {
            bars = line;
        }
    }
    if bars.len() < 2 {
        return Err(AlignError::NoMatch);
    }
    Ok(AutoSync { bars, cost })
}

/// How far each of the two bars on either side of a bar line must be off the pace of the
/// two together, one slow and one fast, for the line to count as misplaced
/// ([`even_out_lone_kinks`]).
const KINK_MIN: f64 = 0.03;
/// The bars before and after those two keep within this share of the kink of that pace:
/// the music around is steady, so the kink is the bar line's, not the band's.
const KINK_STEADY_SHARE: f64 = 0.5;

/// Moves each bar line that makes the bar before it slow and the bar after it equally fast
/// (by at least [`KINK_MIN`]), while the bars around keep the pace of those two together
/// ([`KINK_STEADY_SHARE`]), onto the line between its neighbours, in the proportion of the
/// written time. The band kept time there; the match was off by a little (in a riff that
/// sounds the same on every beat it has nothing to tell a sixteenth apart). A real change
/// of tempo (a slowing, a held chord) leaves the bars around off that pace and stays.
/// `fixed` (bars placed by hand, landmarks) never move. Each line is judged on the bars as
/// found, not as moved.
fn even_out_lone_kinks(sequence: &Sequence, bars: &mut [(usize, i64)], fixed: &[usize]) {
    let written = |index: usize| {
        sequence
            .measures
            .get(index)
            .map(|span| sequence.tempo.micros_at(span.start) as f64)
    };
    let found: Vec<(usize, i64)> = bars.to_vec();
    // The recording's time over the written time from bar `a` to bar `b` (positions in
    // `found`).
    let pace = |a: usize, b: usize| -> Option<f64> {
        let (from, to) = (found.get(a)?, found.get(b)?);
        let span = written(to.0)? - written(from.0)?;
        (span > 0.0 && to.1 > from.1).then(|| (to.1 - from.1) as f64 / span)
    };
    for at in 2..found.len().saturating_sub(2) {
        let Some(&(index, _)) = found.get(at) else {
            continue;
        };
        if fixed.contains(&index) {
            continue;
        }
        let (Some(before), Some(after), Some(both), Some(earlier), Some(later)) = (
            pace(at - 1, at),
            pace(at, at + 1),
            pace(at - 1, at + 1),
            pace(at - 2, at - 1),
            pace(at + 1, at + 2),
        ) else {
            continue;
        };
        let (slow, fast) = (before / both - 1.0, after / both - 1.0);
        let kink = slow.abs().min(fast.abs());
        if slow * fast >= 0.0 || kink < KINK_MIN {
            continue;
        }
        let steady = kink * KINK_STEADY_SHARE;
        if (earlier / both - 1.0).abs() > steady || (later / both - 1.0).abs() > steady {
            continue;
        }
        let (Some(&(previous, start)), Some(&(next, end))) = (found.get(at - 1), found.get(at + 1))
        else {
            continue;
        };
        let (Some(from), Some(here), Some(to)) = (written(previous), written(index), written(next))
        else {
            continue;
        };
        let share = (here - from) / (to - from);
        if let Some(bar) = bars.get_mut(at) {
            bar.1 = start + ((end - start) as f64 * share).round() as i64;
        }
    }
}

/// `guided` (the bars found near all `anchors`: the bars `placed` by hand and the
/// landmarks) between each placed bar and the anchors next to it, `without` (found with
/// no bar placed by hand) elsewhere; in order.
fn near_placed(
    guided: &[(usize, i64)],
    without: &[(usize, i64)],
    anchors: &[(usize, i64)],
    placed: &[(usize, i64)],
) -> Vec<(usize, i64)> {
    let mut indices: Vec<usize> = anchors.iter().map(|anchor| anchor.0).collect();
    indices.sort_unstable();
    indices.dedup();
    // Between the anchors next to each placed bar; the anchors themselves (landmarks) stay
    // as they were.
    let spans: Vec<(Option<usize>, Option<usize>)> = placed
        .iter()
        .map(|&(index, _)| {
            let before = indices.iter().copied().filter(|i| *i < index).max();
            let after = indices.iter().copied().filter(|i| *i > index).min();
            (before, after)
        })
        .collect();
    let near = |index: usize| {
        placed.iter().any(|guide| guide.0 == index)
            || spans.iter().any(|&(low, high)| {
                low.is_none_or(|low| low < index) && high.is_none_or(|high| index < high)
            })
    };
    let mut bars: Vec<(usize, i64)> = guided
        .iter()
        .copied()
        .filter(|bar| near(bar.0))
        .chain(without.iter().copied().filter(|bar| !near(bar.0)))
        .collect();
    bars.sort_by_key(|bar| bar.0);
    let kept: Vec<(usize, i64)> = guided
        .iter()
        .copied()
        .filter(|bar| placed.iter().any(|guide| guide.0 == bar.0))
        .collect();
    keep_guides(&mut bars, &kept);
    bars
}

/// The bars the landmarks place (see [`landmarks`]): (index into `sequence.measures`,
/// recording micros), none where `guides` (placed by hand) already place a bar. `free` is
/// the first path, `ratio` the recording's tempo against `sequence` (as written).
fn landmark_guides(
    sequence: &Sequence,
    (mono, rate): (&[f32], f32),
    (curve, fine_seconds): (&[f32], f64),
    free: &[(usize, i64)],
    guides: &[(usize, i64)],
    ratio: f64,
) -> Vec<(usize, i64)> {
    let written = |index: usize| {
        sequence
            .measures
            .get(index)
            .map(|span| sequence.tempo.micros_at(span.start) as f64 / 1e6)
    };
    let points = |bars: &[(usize, i64)]| -> Vec<(f64, f64)> {
        let mut points: Vec<(f64, f64)> = bars
            .iter()
            .filter_map(|&(index, micros)| Some((written(index)?, micros as f64 / 1e6)))
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points
    };
    let placed = points(guides);
    // Where to look: the first path, with or without bars placed by hand, so that placing
    // one does not pair the landmarks anew far from it.
    let path = points(free);
    let predict = |at: f64| {
        let after = path.partition_point(|point| point.0 <= at);
        match (
            after.checked_sub(1).and_then(|i| path.get(i)),
            path.get(after),
        ) {
            (Some(a), Some(b)) if b.0 > a.0 => a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0),
            (Some(a), _) => a.1 + (at - a.0) * ratio,
            (None, Some(b)) => b.1 - (b.0 - at) * ratio,
            (None, None) => at * ratio,
        }
    };
    let pairs = landmarks::pair(
        &landmarks::score_landmarks(sequence),
        &landmarks::recording_landmarks(mono, rate),
        &placed,
        &predict,
        ratio,
    );
    pairs
        .into_iter()
        .filter_map(|(tick, heard)| {
            let index = sequence
                .measures
                .iter()
                .position(|span| span.start <= tick && tick < span.end)?;
            if guides.iter().any(|guide| guide.0 == index) {
                return None;
            }
            let heard = settle(sequence, tick, heard, ratio, curve, fine_seconds);
            // A landmark after the bar's start puts the start a little before it.
            let into = sequence.tempo.micros_at(tick) as f64 / 1e6 - written(index)?;
            Some((index, ((heard - into * ratio) * 1e6).round() as i64))
        })
        .collect()
}

/// Where the landmark at `tick` of `sequence`, paired with `heard` seconds of the
/// recording, lies exactly: the shift within [`SETTLE_SECONDS`] at which the notes
/// around it (the nearer, the more) best meet the recording's onset `curve`. A landmark is
/// found to a twentieth of a second only, and the score's and the recording's kinds of it
/// (more parts sounding, louder) need not rise at the same note.
fn settle(
    sequence: &Sequence,
    tick: u64,
    heard: f64,
    ratio: f64,
    curve: &[f32],
    fine_seconds: f64,
) -> f64 {
    let seconds = |tick: u64| sequence.tempo.micros_at(tick) as f64 / 1e6;
    let at = seconds(tick);
    let near: Vec<(f64, f32)> = sequence
        .events
        .iter()
        .filter_map(|timed| match timed.event {
            MidiEvent::NoteOn { velocity, .. } if velocity > 0 => {
                let offset = seconds(timed.tick) - at;
                (offset.abs() <= SETTLE_REACH_SECONDS).then(|| {
                    let nearness = (-offset.abs() / (SETTLE_REACH_SECONDS / 3.0)).exp();
                    (offset, f32::from(velocity) / 127.0 * nearness as f32)
                })
            }
            _ => None,
        })
        .collect();
    let curve_at = |time: f64| -> f32 {
        let position = time / fine_seconds;
        if position < 0.0 {
            return 0.0;
        }
        let low = position.floor() as usize;
        let a = curve.get(low).copied().unwrap_or(0.0);
        let b = curve.get(low + 1).copied().unwrap_or(a);
        a + (b - a) * (position - low as f64) as f32
    };
    let steps = (SETTLE_SECONDS / fine_seconds).round() as i64;
    let best = (-steps..=steps)
        .map(|step| {
            let shift = step as f64 * fine_seconds;
            let fit: f32 = near
                .iter()
                .map(|(offset, weight)| {
                    weight * curve_at(heard + shift + offset * ratio - ONSET_LEAD)
                })
                .sum();
            (shift, fit)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.abs().total_cmp(&a.0.abs())));
    match best {
        Some((shift, fit)) if fit > 0.0 => heard + shift,
        _ => heard,
    }
}

/// How far the search on its own may place a landmark's bar from the landmark and still
/// stand (see [`align_recording_near`]).
const LANDMARK_AGREEMENT_MICROS: i64 = 40_000;

/// How far [`settle`] moves a landmark at most: less than a beat at a usual tempo.
const SETTLE_SECONDS: f64 = 0.25;
/// The notes [`settle`] lines up, before and after the landmark.
const SETTLE_REACH_SECONDS: f64 = 1.5;

/// A first bar that starts with rests (a pickup) has too few notes near its start to be
/// lined up with the onsets: it is put where the bar after it, lined up, says, at the
/// tempo of the two bars after it.
fn place_pickup(sequence: &Sequence, bars: &mut [(usize, i64)], first_note: f64) {
    let written = |index: usize| {
        sequence
            .measures
            .get(index)
            .map(|span| sequence.tempo.micros_at(span.start) as f64)
    };
    let [first, second, third, ..] = bars else {
        return;
    };
    let (Some(at_first), Some(at_second), Some(at_third)) =
        (written(first.0), written(second.0), written(third.0))
    else {
        return;
    };
    // Only when the first note is in the first bar's second half.
    if first_note * 1e6 < (at_first + at_second) / 2.0 || at_third <= at_second {
        return;
    }
    let rate = (third.1 - second.1) as f64 / (at_third - at_second);
    if !(0.5..=2.0).contains(&rate) {
        return;
    }
    first.1 = second.1 - ((at_second - at_first) * rate) as i64;
}

/// When the score's first note starts, in seconds at its own tempo (0 without notes).
fn first_note_seconds(sequence: &Sequence) -> f64 {
    sequence
        .events
        .iter()
        .find(|timed| matches!(timed.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0))
        .map_or(0.0, |timed| {
            sequence.tempo.micros_at(timed.tick) as f64 / 1e6
        })
}

/// How many score frames of `hop` seconds lie before the first note (a frame is kept before
/// it, for its onset), leaving at least four of `rows`.
fn skip_rows(first_note: f64, hop: f64, rows: usize) -> usize {
    ((first_note / hop).floor() as usize)
        .saturating_sub(1)
        .min(rows.saturating_sub(4))
}

/// `path` of a score cut `skip` frames in, in the whole score's frames.
fn shifted(path: Vec<(usize, usize)>, skip: usize) -> Vec<(usize, usize)> {
    path.into_iter()
        .map(|(row, column)| (row + skip, column))
        .collect()
}

/// `along` with the `skip` frames before the matched ones filled in: one recording frame
/// each (the score is at the recording's tempo), going back from the first matched, before
/// the recording's start if need be.
fn from_start(mut along: Vec<f64>, skip: usize) -> Vec<f64> {
    if let Some(&first) = along.get(skip)
        && first.is_finite()
    {
        for (row, slot) in along.iter_mut().enumerate().take(skip) {
            *slot = first - (skip - row) as f64;
        }
    }
    along
}

/// How far from the bars placed by hand the others are searched for.
const GUIDE_SECONDS: f64 = 2.0;
/// What lying [`GUIDE_SECONDS`] off the path the placed bars give costs a frame.
const GUIDE_PULL: f32 = 0.3;
/// How much wider the search around the guides' path gets per second away from them.
const GUIDE_WIDENING: f64 = 0.2;
/// How far from a placed bar its pull has halved. Short: between two placed bars the music
/// says where the others are, not a straight line (a band without a click speeds up and
/// slows down in between).
const GUIDE_FADE_SECONDS: f64 = 2.0;
/// [`GUIDE_FADE_SECONDS`] for a band that kept to a click ([`Timing::Steady`]): the path the
/// placed bars give holds far from them (beyond the last one, say).
const STEADY_FADE_SECONDS: f64 = 30.0;
/// What a change of speed costs when bars are placed by hand: less than without
/// ([`STEP_PENALTY`]), as the placed bars hold the overall tempo and the music may move
/// freely between them.
const GUIDED_PENALTY: f32 = 0.2;

/// The path the bars placed by hand give: straight between them, and at their tempo before
/// the first and after the last.
struct Guide {
    /// (written seconds, recording seconds), increasing in both.
    points: Vec<(f64, f64)>,
    /// The recording's overall tempo against the score (recording seconds per written).
    ratio: f64,
    /// Whether the guides span enough of the score to give that tempo (else it is found
    /// by a free first pass).
    measured: bool,
    /// How far from a placed bar its pull has halved.
    fade: f64,
}

impl Guide {
    fn new(sequence: &Sequence, guides: &[(usize, i64)], timing: Timing) -> Option<Self> {
        let mut points: Vec<(f64, f64)> = guides
            .iter()
            .filter_map(|&(index, micros)| {
                let span = sequence.measures.get(index)?;
                Some((
                    sequence.tempo.micros_at(span.start) as f64 / 1e6,
                    micros as f64 / 1e6,
                ))
            })
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.dedup_by(|b, a| b.0 <= a.0 || b.1 <= a.1);
        let (first, last) = (*points.first()?, *points.last()?);
        let measured = last.0 - first.0 >= 4.0;
        let ratio = if measured {
            ((last.1 - first.1) / (last.0 - first.0)).clamp(0.5, 2.0)
        } else {
            1.0
        };
        Some(Guide {
            points,
            ratio,
            measured,
            fade: match timing {
                Timing::Free => GUIDE_FADE_SECONDS,
                Timing::Steady => STEADY_FADE_SECONDS,
            },
        })
    }

    /// How far `written` seconds into the score are from the nearest placed bar.
    fn distance(&self, written: f64) -> f64 {
        self.points
            .iter()
            .map(|point| (point.0 - written).abs())
            .fold(f64::INFINITY, f64::min)
    }

    /// How strongly a frame `written` seconds into the score is drawn to the guides' path:
    /// fully at a placed bar, less the farther from all of them.
    fn weight(&self, written: f64) -> f32 {
        let nearest = self.distance(written);
        (1.0 / (1.0 + nearest / self.fade)) as f32
    }

    /// Where the score's `written` second lies in the recording, by the guides.
    fn media_seconds(&self, written: f64) -> f64 {
        let after = self.points.partition_point(|point| point.0 <= written);
        match (
            after.checked_sub(1).and_then(|i| self.points.get(i)),
            self.points.get(after),
        ) {
            (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (written - a.0) / (b.0 - a.0),
            (Some(a), None) => a.1 + (written - a.0) * self.ratio,
            (None, Some(b)) => b.1 - (b.0 - written) * self.ratio,
            (None, None) => written * self.ratio,
        }
    }
}

/// A band that kept to a click ([`Timing::Steady`]): every heard bar of `sequence` on the
/// line through the bars placed by hand (`placed`, index and recording time), by the
/// written tempo. Between two placed bars the line joins them; before the first and after
/// the last it goes on at the tempo of the nearest two, or with one placed bar at `ratio`
/// (the recording's overall tempo against the score). Bars past the recording's `end` are
/// left out. `None` without a placed bar.
fn steady_line(
    sequence: &Sequence,
    placed: &[(usize, i64)],
    ratio: f64,
    end: i64,
) -> Option<Vec<(usize, i64)>> {
    let written = |index: usize| {
        sequence
            .measures
            .get(index)
            .map(|span| sequence.tempo.micros_at(span.start) as f64)
    };
    let mut points: Vec<(f64, f64)> = placed
        .iter()
        .filter_map(|&(index, micros)| Some((written(index)?, micros as f64)))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|b, a| b.0 <= a.0);
    let first = *points.first()?;
    let slope = |a: (f64, f64), b: (f64, f64)| (b.1 - a.1) / (b.0 - a.0);
    let at = |time: f64| {
        let after = points.partition_point(|point| point.0 <= time);
        let (a, b) = match (after.checked_sub(1), points.get(after)) {
            // Between two placed bars, or before the first: the line of the first two.
            (Some(before), Some(&b)) => (points.get(before).copied().unwrap_or(first), b),
            (None, Some(&b)) => (b, points.get(1).copied().unwrap_or(b)),
            // After the last: the line of the last two.
            (Some(last), None) => (
                last.checked_sub(1)
                    .and_then(|i| points.get(i))
                    .copied()
                    .unwrap_or(first),
                points.get(last).copied().unwrap_or(first),
            ),
            (None, None) => (first, first),
        };
        let rate = if b.0 > a.0 { slope(a, b) } else { ratio };
        a.1 + rate * (time - a.0)
    };
    let mut bars: Vec<(usize, i64)> = (0..sequence.measures.len())
        .filter_map(|index| Some((index, at(written(index)?).round() as i64)))
        .collect();
    keep_heard_bars(sequence, &mut bars);
    bars.retain(|bar| bar.1 <= end);
    Some(bars)
}

/// The bars placed by hand replace what was found for them, and found bars that would now
/// be out of order around them are left out.
fn keep_guides(bars: &mut Vec<(usize, i64)>, guides: &[(usize, i64)]) {
    let mut all: Vec<(usize, i64, bool)> = bars
        .iter()
        .filter(|bar| !guides.iter().any(|guide| guide.0 == bar.0))
        .map(|&(index, micros)| (index, micros, false))
        .chain(guides.iter().map(|&(index, micros)| (index, micros, true)))
        .collect();
    all.sort_by_key(|bar| bar.0);
    let mut kept: Vec<(usize, i64, bool)> = Vec::with_capacity(all.len());
    for bar in all {
        let fits = |before: &(usize, i64, bool)| bar.1 >= before.1 + MIN_BAR_MICROS;
        if kept.last().is_none_or(fits) {
            kept.push(bar);
        } else if bar.2 {
            while kept.last().is_some_and(|before| !before.2 && !fits(before)) {
                kept.pop();
            }
            if kept.last().is_none_or(fits) {
                kept.push(bar);
            }
        }
    }
    *bars = kept
        .into_iter()
        .map(|(index, micros, _)| (index, micros))
        .collect();
}

/// Feature frames: twelve pitch classes and an onset strength each.
#[derive(Debug, Default)]
struct Features {
    chroma: Vec<[f32; 12]>,
    onset: Vec<f32>,
}

impl Features {
    fn len(&self) -> usize {
        self.chroma.len()
    }

    /// Log-compressed, unit-length chroma and onsets scaled to about 0–1.
    fn normalize(&mut self) {
        for frame in &mut self.chroma {
            for value in frame.iter_mut() {
                *value = (1.0 + 10.0 * *value).ln();
            }
            let length = frame.iter().map(|v| v * v).sum::<f32>().sqrt();
            if length > 1e-6 {
                for value in frame.iter_mut() {
                    *value /= length;
                }
            } else {
                *frame = [0.0; 12];
            }
        }
        for value in &mut self.onset {
            *value = (1.0 + *value).ln();
        }
        let mut sorted: Vec<f32> = self.onset.iter().copied().filter(|v| *v > 0.0).collect();
        sorted.sort_by(f32::total_cmp);
        let high = sorted
            .get(sorted.len().saturating_mul(95) / 100)
            .copied()
            .unwrap_or(1.0)
            .max(1e-6);
        for value in &mut self.onset {
            *value = (*value / high).min(1.0);
        }
    }

    /// Frames averaged in groups of `group`.
    /// The frames from `skip` on.
    fn after(&self, skip: usize) -> Features {
        Features {
            chroma: self.chroma.get(skip..).unwrap_or_default().to_vec(),
            onset: self.onset.get(skip..).unwrap_or_default().to_vec(),
        }
    }

    fn coarse(&self, group: usize) -> Features {
        let group = group.max(1);
        let mut coarse = Features::default();
        for (chroma, onset) in self.chroma.chunks(group).zip(self.onset.chunks(group)) {
            let mut sum = [0.0_f32; 12];
            for frame in chroma {
                for (total, value) in sum.iter_mut().zip(frame) {
                    *total += value;
                }
            }
            let length = sum.iter().map(|v| v * v).sum::<f32>().sqrt();
            if length > 1e-6 {
                for value in &mut sum {
                    *value /= length;
                }
            }
            coarse.chroma.push(sum);
            coarse.onset.push(onset.iter().copied().fold(0.0, f32::max));
        }
        coarse
    }
}

/// The cost of matching score frame `a` with recording frame `b`.
fn cost(score: &Features, recording: &Features, a: usize, b: usize) -> f32 {
    let (Some(x), Some(y)) = (score.chroma.get(a), recording.chroma.get(b)) else {
        return 2.0;
    };
    let silent_x = x.iter().all(|v| *v == 0.0);
    let silent_y = y.iter().all(|v| *v == 0.0);
    let chroma = match (silent_x, silent_y) {
        (true, true) => 0.0,
        // A rest (or only drums) in the score says little about the pitch heard then.
        (true, false) => 0.5,
        (false, true) => 1.0,
        (false, false) => 1.0 - x.iter().zip(y).map(|(p, q)| p * q).sum::<f32>(),
    };
    let onset = (score.onset.get(a).copied().unwrap_or(0.0)
        - recording.onset.get(b).copied().unwrap_or(0.0))
    .abs();
    chroma + ONSET_WEIGHT * onset
}

/// The analysis of one recording's rate.
struct Analysis {
    /// Samples averaged into one analysis sample.
    decimate: usize,
    rate: f32,
    hop: usize,
    hop_seconds: f64,
    /// The onset curve's step.
    fine_hop: usize,
    fine_seconds: f64,
}

impl Analysis {
    fn new(sample_rate: u32) -> Self {
        let decimate = (sample_rate as usize)
            .checked_div(ANALYSIS_RATE as usize)
            .unwrap_or(1)
            .max(1);
        let rate = sample_rate as f32 / decimate as f32;
        let hop = ((f64::from(rate) * HOP_SECONDS).round() as usize).max(1);
        let fine_hop = ((f64::from(rate) * FINE_HOP_SECONDS).round() as usize).max(1);
        Analysis {
            decimate,
            rate,
            hop,
            hop_seconds: hop as f64 / f64::from(rate),
            fine_hop,
            fine_seconds: fine_hop as f64 / f64::from(rate),
        }
    }

    /// The recording's chroma and spectral flux.
    /// The recording in mono at the analysis rate (an average over `decimate` samples is its
    /// own low-pass filter, good enough for chroma and onsets).
    fn mono(&self, samples: &[i16], channels: usize) -> Vec<f32> {
        let step = channels.saturating_mul(self.decimate).max(1);
        samples
            .chunks(step)
            .map(|chunk| {
                chunk.iter().map(|&s| f32::from(s)).sum::<f32>() / (chunk.len() as f32 * 32768.0)
            })
            .collect()
    }

    /// How much starts in the recording every [`FINE_HOP_SECONDS`]: the spectral flux of a
    /// short window, above its local average (so a steady noise floor counts nothing).
    fn onset_curve(&self, mono: &[f32], cancel: &dyn Fn() -> bool) -> Result<Vec<f32>, AlignError> {
        let fft = Fft::new(ONSET_WINDOW);
        let window: Vec<f32> = (0..ONSET_WINDOW)
            .map(|i| {
                0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / ONSET_WINDOW as f32).cos()
            })
            .collect();
        let mut re = vec![0.0_f32; ONSET_WINDOW];
        let mut im = vec![0.0_f32; ONSET_WINDOW];
        let mut previous = vec![0.0_f32; ONSET_WINDOW / 2];
        let frames = mono.len().div_ceil(self.fine_hop);
        let mut flux = Vec::with_capacity(frames);
        for frame in 0..frames {
            if frame % 2048 == 0 && cancel() {
                return Err(AlignError::Cancelled);
            }
            let centre = frame * self.fine_hop;
            for (i, (r, w)) in re.iter_mut().zip(&window).enumerate() {
                let at = (centre + i).checked_sub(ONSET_WINDOW / 2);
                *r = at.and_then(|at| mono.get(at)).copied().unwrap_or(0.0) * w;
            }
            im.fill(0.0);
            fft.forward(&mut re, &mut im);
            let mut rise = 0.0_f32;
            for (bin, before) in previous.iter_mut().enumerate().skip(1) {
                let (Some(r), Some(i)) = (re.get(bin), im.get(bin)) else {
                    continue;
                };
                let level = (1.0 + (r * r + i * i).sqrt()).ln();
                rise += (level - *before).max(0.0);
                *before = level;
            }
            flux.push(rise);
        }
        // Above the average of the half second around.
        let reach = ((0.25 / self.fine_seconds) as usize).max(1);
        let mut sums = Vec::with_capacity(flux.len() + 1);
        sums.push(0.0_f64);
        for value in &flux {
            let last = sums.last().copied().unwrap_or(0.0);
            sums.push(last + f64::from(*value));
        }
        Ok(flux
            .iter()
            .enumerate()
            .map(|(i, value)| {
                let low = i.saturating_sub(reach);
                let high = (i + reach + 1).min(flux.len());
                let mean = (sums.get(high).copied().unwrap_or(0.0)
                    - sums.get(low).copied().unwrap_or(0.0))
                    / (high - low).max(1) as f64;
                (value - mean as f32).max(0.0)
            })
            .collect())
    }

    fn recording_features(
        &self,
        mono: &[f32],
        cancel: &dyn Fn() -> bool,
    ) -> Result<Features, AlignError> {
        let fft = Fft::new(WINDOW);
        let window: Vec<f32> = (0..WINDOW)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos())
            .collect();
        // Each spectrum bin's pitch class, for the bins in range.
        let bins: Vec<(usize, usize)> = (1..WINDOW / 2)
            .filter_map(|bin| {
                let hz = bin as f32 * self.rate / WINDOW as f32;
                (LOWEST_HZ..=HIGHEST_HZ).contains(&hz).then(|| {
                    let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                    (bin, (midi.round() as i64).rem_euclid(12) as usize)
                })
            })
            .collect();
        let mut features = Features::default();
        let mut re = vec![0.0_f32; WINDOW];
        let mut im = vec![0.0_f32; WINDOW];
        let mut previous = vec![0.0_f32; WINDOW / 2];
        let frames = mono.len().div_ceil(self.hop);
        for frame in 0..frames {
            if frame % 256 == 0 && cancel() {
                return Err(AlignError::Cancelled);
            }
            // The window is centred on the frame's time.
            let centre = frame * self.hop;
            for (i, (r, w)) in re.iter_mut().zip(&window).enumerate() {
                let at = (centre + i).checked_sub(WINDOW / 2);
                *r = at.and_then(|at| mono.get(at)).copied().unwrap_or(0.0) * w;
            }
            im.fill(0.0);
            fft.forward(&mut re, &mut im);
            let mut chroma = [0.0_f32; 12];
            let mut flux = 0.0_f32;
            for &(bin, class) in &bins {
                let (Some(r), Some(i)) = (re.get(bin), im.get(bin)) else {
                    continue;
                };
                let magnitude = (r * r + i * i).sqrt();
                if let Some(slot) = chroma.get_mut(class) {
                    *slot += magnitude;
                }
                let level = (1.0 + magnitude).ln();
                if let Some(before) = previous.get_mut(bin) {
                    flux += (level - *before).max(0.0);
                    *before = level;
                }
            }
            // Silence (below about -60 dB) has no pitch.
            let energy: f32 = chroma.iter().sum();
            if energy < 1e-3 * WINDOW as f32 * 0.001 {
                chroma = [0.0; 12];
            }
            features.chroma.push(chroma);
            features.onset.push(flux);
        }
        features.normalize();
        Ok(features)
    }
}

/// The score's chroma and onsets, from its notes at its own tempo.
fn score_features(sequence: &Sequence, hop_seconds: f64) -> Features {
    let frames = ((sequence.micros() as f64 / 1e6 / hop_seconds).ceil() as usize).saturating_add(1);
    let mut features = Features {
        chroma: vec![[0.0; 12]; frames],
        onset: vec![0.0; frames],
    };
    let drums = sequence.drum_channels();
    let is_drum = |channel: Channel| {
        drums
            .get(usize::from(channel.get()))
            .copied()
            .unwrap_or(false)
    };
    // When each sounding note started: (channel, key) → (seconds, velocity).
    let mut sounding: std::collections::HashMap<(u8, u8), (f64, f32)> =
        std::collections::HashMap::new();
    let mut notes: Vec<(f64, f64, u8, f32)> = Vec::new();
    let seconds = |tick: u64| sequence.tempo.micros_at(tick) as f64 / 1e6;
    for timed in &sequence.events {
        match timed.event {
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 => {
                let at = seconds(timed.tick);
                let strength = f32::from(velocity) / 127.0;
                if let Some(slot) = features.onset.get_mut((at / hop_seconds) as usize) {
                    *slot += strength;
                }
                if is_drum(channel) {
                    continue;
                }
                if let Some((start, level)) = sounding.insert((channel.get(), key), (at, strength))
                {
                    notes.push((start, at, key, level));
                }
            }
            MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key } => {
                if let Some((start, level)) = sounding.remove(&(channel.get(), key)) {
                    notes.push((start, seconds(timed.tick), key, level));
                }
            }
            _ => {}
        }
    }
    let end = sequence.micros() as f64 / 1e6;
    notes.extend(
        sounding
            .into_iter()
            .map(|((_, key), (start, level))| (start, end, key, level)),
    );
    // A plucked note: its pitch class, a little of its fifth and third overtones; decaying.
    const OVERTONES: [(usize, f32); 3] = [(0, 1.0), (7, 0.3), (4, 0.15)];
    for (start, stop, key, level) in notes {
        let stop = stop.min(start + 2.0).max(start + hop_seconds);
        let first = (start / hop_seconds) as usize;
        let last = (stop / hop_seconds).ceil() as usize;
        for frame in first..last.min(frames) {
            let since = (frame as f64 * hop_seconds - start).max(0.0);
            let strength = level * (-since / 0.6).exp() as f32;
            if let Some(chroma) = features.chroma.get_mut(frame) {
                for (interval, weight) in OVERTONES {
                    if let Some(slot) = chroma.get_mut((usize::from(key) + interval) % 12) {
                        *slot += strength * weight;
                    }
                }
            }
        }
    }
    features.normalize();
    features
}

/// The warping path: (score frame, recording frame) pairs from the score's first frame to
/// its last, the recording's frames increasing.
fn warp(
    score: &Features,
    recording: &Features,
    penalty: f32,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(usize, usize)>, AlignError> {
    let (rows, columns) = (score.len(), recording.len());
    // Coarse: groups small enough for the matrix to stay within its budget.
    let mut group = 1;
    while (rows / group).saturating_mul(columns / group) > COARSE_CELLS {
        group *= 2;
    }
    if group == 1 {
        let windows = vec![(0, columns); rows];
        return dtw(
            rows,
            &windows,
            &|a, b| cost(score, recording, a, b),
            penalty,
            cancel,
        );
    }
    let coarse_score = score.coarse(group);
    let coarse_recording = recording.coarse(group);
    let coarse_rows = coarse_score.len();
    let windows = vec![(0, coarse_recording.len()); coarse_rows];
    let coarse = dtw(
        coarse_rows,
        &windows,
        &|a, b| cost(&coarse_score, &coarse_recording, a, b),
        penalty,
        cancel,
    )?;
    // Fine: each row within a band around where the coarse path has it.
    let mut windows = vec![(usize::MAX, 0); rows];
    for &(a, b) in &coarse {
        let low = (b * group).saturating_sub(BAND);
        let high = ((b + 1) * group + BAND).min(columns);
        for row in (a * group)..((a + 1) * group).min(rows) {
            if let Some(window) = windows.get_mut(row) {
                window.0 = window.0.min(low);
                window.1 = window.1.max(high);
            }
        }
    }
    // Rows the coarse path skipped (it may step two at a time) take their neighbours' band.
    for row in 1..rows {
        if windows.get(row).is_some_and(|w| w.0 == usize::MAX)
            && let Some(&before) = windows.get(row - 1)
            && let Some(window) = windows.get_mut(row)
        {
            *window = before;
        }
    }
    for window in &mut windows {
        if window.0 == usize::MAX {
            *window = (0, columns);
        }
        // The band must reach the rows next to it (steps are at most two columns).
        window.1 = window.1.max(window.0 + 1);
    }
    dtw(
        rows,
        &windows,
        &|a, b| cost(score, recording, a, b),
        penalty,
        cancel,
    )
}

/// Subsequence dynamic time warping with steps (1, 1), (2, 1) and (1, 2), each score row
/// paying its cell once (the (2, 1) step also the row it passes): every row is
/// matched from the first to the last, the columns may start and end anywhere. Row `r` may
/// use the columns `windows[r].0..windows[r].1`.
fn dtw(
    rows: usize,
    windows: &[(usize, usize)],
    cost: &dyn Fn(usize, usize) -> f32,
    penalty: f32,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(usize, usize)>, AlignError> {
    // Accumulated cost and the step that reached each cell (0 diagonal, 1 two rows, 2 two
    // columns, 3 a start), per row within its window.
    let mut total: Vec<Vec<f32>> = Vec::with_capacity(rows);
    let mut steps: Vec<Vec<u8>> = Vec::with_capacity(rows);
    let at = |total: &Vec<Vec<f32>>, row: Option<usize>, column: Option<usize>| -> f32 {
        let (Some(row), Some(column)) = (row, column) else {
            return f32::INFINITY;
        };
        let (Some(values), Some(&(start, _))) = (total.get(row), windows.get(row)) else {
            return f32::INFINITY;
        };
        column
            .checked_sub(start)
            .and_then(|index| values.get(index))
            .copied()
            .unwrap_or(f32::INFINITY)
    };
    for row in 0..rows {
        if row % 64 == 0 && cancel() {
            return Err(AlignError::Cancelled);
        }
        let (start, end) = windows.get(row).copied().unwrap_or((0, 0));
        let mut values = Vec::with_capacity(end.saturating_sub(start));
        let mut chosen = Vec::with_capacity(end.saturating_sub(start));
        for column in start..end {
            let here = cost(row, column);
            if row == 0 {
                values.push(here);
                chosen.push(3);
                continue;
            }
            let options = [
                at(&total, row.checked_sub(1), column.checked_sub(1)) + here,
                at(&total, row.checked_sub(2), column.checked_sub(1))
                    + cost(row.saturating_sub(1), column)
                    + here
                    + penalty,
                at(&total, row.checked_sub(1), column.checked_sub(2)) + here + penalty,
            ];
            let (step, best) = options
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))
                .map_or((0, f32::INFINITY), |(step, value)| (step, *value));
            values.push(best);
            chosen.push(step as u8);
        }
        total.push(values);
        steps.push(chosen);
    }
    // The cheapest end in the last row, then back along the steps.
    let last = rows.checked_sub(1).ok_or(AlignError::NoMatch)?;
    let (start, _) = windows.get(last).copied().unwrap_or((0, 0));
    let (end_index, _) = total
        .get(last)
        .and_then(|values| {
            values
                .iter()
                .enumerate()
                .filter(|(_, v)| v.is_finite())
                .min_by(|a, b| a.1.total_cmp(b.1))
        })
        .ok_or(AlignError::NoMatch)?;
    let mut path = Vec::with_capacity(rows);
    let (mut row, mut column) = (last, start + end_index);
    loop {
        path.push((row, column));
        let (window_start, _) = windows.get(row).copied().unwrap_or((0, 0));
        let step = steps
            .get(row)
            .and_then(|s| s.get(column.saturating_sub(window_start)))
            .copied()
            .unwrap_or(3);
        let (back_row, back_column) = match step {
            0 => (1, 1),
            1 => (2, 1),
            2 => (1, 2),
            _ => break,
        };
        match (row.checked_sub(back_row), column.checked_sub(back_column)) {
            (Some(r), Some(c)) => (row, column) = (r, c),
            _ => break,
        }
    }
    path.reverse();
    Ok(path)
}

/// The recording's overall tempo against the score: the median of the tempos between bars
/// at least [`TEMPO_SPAN_SECONDS`] (a third of a short song) apart as written (1 when there are too few), between a
/// half and twice. Long spans hold where the free path does not: on a dense mix it races
/// and lags from bar to bar, and its ends can be off (an intro taken for the first bar).
fn tempo_ratio(sequence: &Sequence, bars: &[(usize, i64)]) -> f64 {
    let written: Vec<(f64, f64)> = bars
        .iter()
        .filter_map(|&(index, heard)| {
            let span = sequence.measures.get(index)?;
            Some((
                sequence.tempo.micros_at(span.start) as f64 / 1e6,
                heard as f64 / 1e6,
            ))
        })
        .collect();
    // A third of the song when it is short.
    let whole = match (written.first(), written.last()) {
        (Some(first), Some(last)) => last.0 - first.0,
        _ => 0.0,
    };
    let span = TEMPO_SPAN_SECONDS.min(whole / 3.0).max(1.0);
    let mut ratios = Vec::new();
    let mut later = 0;
    for (index, &(at, heard)) in written.iter().enumerate() {
        later = later.max(index + 1);
        while written
            .get(later)
            .is_some_and(|&(other, _)| other - at < span)
        {
            later += 1;
        }
        // Every pair from here to a span twice as long.
        for &(other, other_heard) in written.get(later..).unwrap_or_default() {
            if other - at > 2.0 * span {
                break;
            }
            ratios.push((other_heard - heard) / (other - at));
        }
    }
    if ratios.len() < 3 {
        return 1.0;
    }
    ratios.sort_by(f64::total_cmp);
    ratios
        .get(ratios.len() / 2)
        .copied()
        .unwrap_or(1.0)
        .clamp(0.5, 2.0)
}

/// How far apart, as written, two bars are for their tempo to count in the overall one.
const TEMPO_SPAN_SECONDS: f64 = 30.0;

/// The mean cost along `path`.
fn path_cost(score: &Features, recording: &Features, path: &[(usize, usize)]) -> f32 {
    let sum: f32 = path
        .iter()
        .map(|&(a, b)| cost(score, recording, a, b))
        .sum();
    sum / path.len().max(1) as f32
}

/// For every score frame, the recording frame it plays at (between the path's points,
/// linearly).
fn recording_frame_of(path: &[(usize, usize)], rows: usize) -> Vec<f64> {
    let mut along = vec![f64::NAN; rows];
    for &(row, column) in path {
        if let Some(slot) = along.get_mut(row) {
            *slot = column as f64;
        }
    }
    let mut last: Option<(usize, f64)> = None;
    for row in 0..rows {
        let Some(&value) = along.get(row) else {
            continue;
        };
        if value.is_nan() {
            continue;
        }
        if let Some((from, before)) = last {
            for gap in (from + 1)..row {
                let fraction = (gap - from) as f64 / (row - from) as f64;
                if let Some(slot) = along.get_mut(gap) {
                    *slot = before + (value - before) * fraction;
                }
            }
        }
        last = Some((row, value));
    }
    along
}

/// Each played bar's time in the recording, increasing.
fn bar_times(
    sequence: &Sequence,
    along: &[f64],
    score_hop: f64,
    hop_seconds: f64,
    columns: usize,
) -> Vec<(usize, i64)> {
    let lookup = |frame: f64| -> Option<f64> {
        let low = frame.floor().max(0.0) as usize;
        let a = *along.get(low)?;
        let b = along.get(low + 1).copied().unwrap_or(a);
        let value = a + (b - a) * (frame - low as f64);
        value.is_finite().then_some(value)
    };
    let raw: Vec<(usize, f64, f64)> = sequence
        .measures
        .iter()
        .enumerate()
        .filter_map(|(index, span)| {
            let score_seconds = sequence.tempo.micros_at(span.start) as f64 / 1e6;
            let column = lookup(score_seconds / score_hop)?;
            (column < columns as f64).then_some((index, score_seconds, column * hop_seconds))
        })
        .collect();
    // In order, and a little apart (a frame's error could put two bars together).
    let mut bars = Vec::with_capacity(raw.len());
    let mut previous: Option<i64> = None;
    for (index, _, seconds) in raw {
        let mut micros = (seconds * 1e6) as i64;
        if let Some(previous) = previous {
            micros = micros.max(previous + MIN_BAR_MICROS);
        }
        previous = Some(micros);
        bars.push((index, micros));
    }
    bars
}

/// Lines each bar's notes up with the recording's onsets: the score's note starts around the
/// bar, at the local tempo the bars give, are slid over the onset curve up to
/// [`REFINE_SECONDS`] either way, and the bar moves to where they fit best. The chroma path
/// finds the right place; this finds the right moment.
fn refine(sequence: &Sequence, bars: &mut [(usize, i64)], curve: &[f32], fine_seconds: f64) {
    let seconds = |tick: u64| sequence.tempo.micros_at(tick) as f64 / 1e6;
    let starts: Vec<(f64, f32)> = sequence
        .events
        .iter()
        .filter_map(|timed| match timed.event {
            MidiEvent::NoteOn { velocity, .. } if velocity > 0 => {
                Some((seconds(timed.tick), f32::from(velocity) / 127.0))
            }
            _ => None,
        })
        .collect();
    let score_at = |index: usize| sequence.measures.get(index).map(|span| seconds(span.start));
    let curve_at = |time: f64| -> f32 {
        let position = time / fine_seconds;
        if position < 0.0 {
            return 0.0;
        }
        let low = position.floor() as usize;
        let a = curve.get(low).copied().unwrap_or(0.0);
        let b = curve.get(low + 1).copied().unwrap_or(a);
        a + (b - a) * (position - low as f64) as f32
    };
    let original: Vec<(usize, i64)> = bars.to_vec();
    for (position, bar) in bars.iter_mut().enumerate() {
        let Some(score) = score_at(bar.0) else {
            continue;
        };
        let here = bar.1 as f64 / 1e6;
        // The local tempo on each side, from the neighbouring bars as the path placed them
        // (a tempo change at the bar is then right on both sides).
        let rate_to = |other: Option<&(usize, i64)>| -> Option<f64> {
            let (index, time) = *other?;
            let span = score_at(index)? - score;
            (span.abs() > 1e-6)
                .then_some((time as f64 / 1e6 - here) / span)
                .filter(|rate| (0.4..=2.5).contains(rate))
        };
        let rate_before = rate_to(position.checked_sub(1).and_then(|p| original.get(p)));
        let rate_after = rate_to(original.get(position + 1));
        let rate_before = rate_before.or(rate_after).unwrap_or(1.0);
        let rate_after = rate_after.unwrap_or(rate_before);
        let near: Vec<(f64, f32)> = starts
            .iter()
            .filter(|(at, _)| (score - REFINE_BEFORE..=score + REFINE_AFTER).contains(at))
            .copied()
            .collect();
        if near.len() < 2 {
            continue;
        }
        let steps = (REFINE_SECONDS / fine_seconds).round() as i64;
        let fit = |shift: f64| -> f32 {
            near.iter()
                .map(|(at, strength)| {
                    let rate = if *at >= score {
                        rate_after
                    } else {
                        rate_before
                    };
                    strength * curve_at(here + shift + (at - score) * rate - ONSET_LEAD)
                })
                .sum()
        };
        let (best, best_fit) = (-steps..=steps)
            .map(|step| {
                let shift = step as f64 * fine_seconds;
                (shift, fit(shift))
            })
            .max_by(|a, b| {
                a.1.total_cmp(&b.1)
                    // A tie keeps the bar nearer where it was.
                    .then(b.0.abs().total_cmp(&a.0.abs()))
            })
            .unwrap_or((0.0, 0.0));
        if best_fit > 0.0 {
            bar.1 = ((here + best) * 1e6) as i64;
        }
    }
    let mut previous: Option<i64> = None;
    for bar in bars.iter_mut() {
        if let Some(previous) = previous {
            bar.1 = bar.1.max(previous + MIN_BAR_MICROS);
        }
        previous = Some(bar.1);
    }
}

/// Leaves out the bars in which no note starts: nothing in the recording says where they
/// are (a rest, a held note), and the sync places them between their neighbours as written.
fn keep_heard_bars(sequence: &Sequence, bars: &mut Vec<(usize, i64)>) {
    let starts: Vec<u64> = sequence
        .events
        .iter()
        .filter(|timed| matches!(timed.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0))
        .map(|timed| timed.tick)
        .collect();
    bars.retain(|&(index, _)| {
        sequence.measures.get(index).is_some_and(|span| {
            let first = starts.partition_point(|&tick| tick < span.start);
            starts
                .get(first)
                .is_some_and(|&tick| tick < span.end.max(span.start + 1))
        })
    });
}

/// A radix-2 complex FFT of one power-of-two size.
struct Fft {
    size: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    fn new(size: usize) -> Self {
        let size = size.next_power_of_two().max(2);
        let angle = |k: usize| -2.0 * std::f64::consts::PI * k as f64 / size as f64;
        Fft {
            size,
            cos: (0..size / 2).map(|k| angle(k).cos() as f32).collect(),
            sin: (0..size / 2).map(|k| angle(k).sin() as f32).collect(),
        }
    }

    /// The forward transform of `re` + i·`im` in place (both of the planned size).
    fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.size;
        if re.len() != n || im.len() != n {
            return;
        }
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let stride = n / (half * 2);
            for start in (0..n).step_by(half * 2) {
                for k in 0..half {
                    let (Some(&wr), Some(&wi)) =
                        (self.cos.get(k * stride), self.sin.get(k * stride))
                    else {
                        continue;
                    };
                    let (a, b) = (start + k, start + k + half);
                    let (Some(&br), Some(&bi)) = (re.get(b), im.get(b)) else {
                        continue;
                    };
                    let (Some(&ar), Some(&ai)) = (re.get(a), im.get(a)) else {
                        continue;
                    };
                    let tr = br * wr - bi * wi;
                    let ti = br * wi + bi * wr;
                    if let (Some(x), Some(y)) = (re.get_mut(b), im.get_mut(b)) {
                        *x = ar - tr;
                        *y = ai - ti;
                    }
                    if let (Some(x), Some(y)) = (re.get_mut(a), im.get_mut(a)) {
                        *x = ar + tr;
                        *y = ai + ti;
                    }
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
#[path = "align_tests.rs"]
mod tests;
