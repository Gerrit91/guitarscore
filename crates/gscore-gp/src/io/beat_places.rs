//! GuitarScore addition: where the beats of a bar lie in it. A beat's own `start` is set
//! only by the GP3-5 reader (from GP7 and for a new beat there is none) and there from
//! wherever the reader was, so a place is counted from the lengths of the beats before.

use crate::io::ToPrimitiveGp;
use crate::model::{Beat, BeatStatus, DURATION_QUARTER_TIME, Measure, Voice};

/// How long `beat` takes, in ticks: a grace beat and an empty one take no time.
fn ticks(beat: &Beat) -> i64 {
    if beat.grace || beat.status == BeatStatus::Empty {
        return 0;
    }
    let time = beat.duration.time().unwrap_or(0);
    time.to_i64_gp("beat duration time").unwrap_or(0)
}

/// The beats of `voice`, each with its first tick in the bar.
pub(crate) fn placed_beats(voice: &Voice) -> impl Iterator<Item = (i64, &Beat)> {
    voice.beats.iter().scan(0_i64, |next, beat| {
        let start = *next;
        *next = start.saturating_add(ticks(beat));
        Some((start, beat))
    })
}

/// [`placed_beats`], to change the beats (not their lengths).
pub(crate) fn placed_beats_mut(voice: &mut Voice) -> impl Iterator<Item = (i64, &mut Beat)> {
    voice.beats.iter_mut().scan(0_i64, |next, beat| {
        let start = *next;
        *next = start.saturating_add(ticks(beat));
        Some((start, beat))
    })
}

/// The beat of a bar's `voices` that starts nearest `tick` in the bar (the first of
/// several): where GP3-5 keep a change that happens there.
pub(crate) fn nearest_beat(voices: &mut [Voice], tick: i64) -> Option<&mut Beat> {
    voices
        .iter_mut()
        .flat_map(placed_beats_mut)
        .filter(|(_, beat)| !beat.grace)
        .min_by_key(|(start, _)| start.abs_diff(tick))
        .map(|(_, beat)| beat)
}

/// The length of `measure` in ticks, from its time signature (GP3-5 headers do not carry
/// a usable start, so the bars' lengths cannot be read from them).
pub(crate) fn measure_ticks(measure: &Measure) -> i64 {
    let numerator = i64::from(measure.time_signature.numerator.max(1));
    let denominator = i64::from(measure.time_signature.denominator.value.max(1));
    numerator
        .saturating_mul(4_i64.saturating_mul(DURATION_QUARTER_TIME))
        .checked_div(denominator)
        .unwrap_or(0)
        .max(0)
}
