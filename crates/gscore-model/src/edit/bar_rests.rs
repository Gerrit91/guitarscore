//! Bars whose beats do not add up to their time signature, and their repair with rests: a
//! bar that is too short gets rests at its end, one that is too long loses those it ends
//! with. The notes always stay; a bar whose notes alone are too long is only reported.

use gscore_gp::{Beat as GpBeat, BeatStatus};

use super::Change;
use crate::duration::{Duration, NoteValue, TimeSignature};
use crate::error::ModelError;
use crate::issues::IssueKind;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, TrackIndex};
use crate::song::Song;

/// More rests than this never fill a bar sensibly.
const MAX_RESTS: usize = 64;

/// One voice of a bar whose beats do not add up to the time signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongBar {
    /// The voice's first beat.
    pub at: BeatPosition,
    /// The bar's time signature.
    pub signature: TimeSignature,
    /// How long its beats are together.
    pub actual: Duration,
    /// The rests that make it right.
    repair: Option<Repair>,
}

/// Beats to take off the end of a voice, and rests to put there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Repair {
    /// The beats that stay.
    keep: usize,
    /// How many are there now.
    count: usize,
    rests: Vec<NoteValue>,
}

impl WrongBar {
    /// Whether the beats are longer than the bar.
    pub fn is_too_long(&self) -> bool {
        self.actual > self.signature.measure_length()
    }

    /// Whether rests alone can make it right.
    pub fn can_fix(&self) -> bool {
        self.repair.is_some()
    }
}

impl Song {
    /// Every voice of a bar whose beats are shorter or longer than its time signature, in
    /// track, staff, bar and voice order. Unused voices and a pickup bar are not wrong.
    pub fn wrong_bars(&self) -> Vec<WrongBar> {
        let issues = self.issues().into_iter();
        let wrong = issues.filter_map(|issue| {
            let (IssueKind::Underfull { actual, .. } | IssueKind::Overfull { actual, .. }) =
                issue.kind
            else {
                return None;
            };
            let at = BeatPosition {
                track: issue.track,
                staff: issue.staff,
                measure: issue.measure,
                voice: issue.voice,
                beat: BeatIndex::new(0),
            };
            let measure = self.staff(at.track, at.staff)?.measure(at.measure)?;
            let signature = measure.time_signature().ok()?;
            Some(WrongBar {
                at,
                signature,
                actual,
                repair: self.repair(at, signature),
            })
        });
        wrong.collect()
    }

    /// Makes every bar of `bars` right that rests can make right, as one change.
    pub fn fix_bars(&mut self, bars: &[WrongBar]) -> Result<Change, ModelError> {
        let repairs: Vec<_> = bars
            .iter()
            .filter_map(|bar| Some((bar.at, bar.repair.as_ref()?)))
            .collect();
        if repairs.is_empty() {
            return Err(ModelError::Invalid(
                "no bar there that rests can make right".to_owned(),
            ));
        }
        self.keep_sync_points(|song| {
            let mut changes = Vec::new();
            for (at, repair) in repairs {
                if let Err(error) = song.make_repair(at, repair, &mut changes) {
                    song.undo_all(&changes);
                    return Err(error);
                }
            }
            Ok(Change::batch(changes))
        })
    }

    fn make_repair(
        &mut self,
        at: BeatPosition,
        repair: &Repair,
        changes: &mut Vec<Change>,
    ) -> Result<(), ModelError> {
        let beat = |index| BeatPosition {
            beat: BeatIndex::new(index),
            ..at
        };
        for index in (repair.keep..repair.count).rev() {
            changes.push(self.delete_beat(beat(index))?);
        }
        for (index, rest) in (repair.keep..).zip(&repair.rests) {
            changes.push(self.insert_beat(beat(index), *rest)?);
        }
        // The place holder of a voice that was unused has no time: no file keeps it.
        let empty = self.beat_statuses(at).into_iter().enumerate().rev();
        for (index, _) in empty.filter(|(_, status)| *status == BeatStatus::Empty) {
            changes.push(self.delete_beat(beat(index))?);
        }
        Ok(())
    }

    /// What each beat of the voice at `at` is.
    fn beat_statuses(&self, at: BeatPosition) -> Vec<BeatStatus> {
        let voice = self
            .bar_of(at)
            .and_then(|bar| bar.voices.get(at.voice.get()));
        voice.map_or_else(Vec::new, |voice| {
            voice.beats.iter().map(|beat| beat.status.clone()).collect()
        })
    }

    /// The rests that fill `measure` from `from` to `to`, as they are written by hand.
    /// `tuplets` are notes of the tuplets played there. `None` when no rests fit.
    pub fn rests_between(
        &self,
        measure: MeasureIndex,
        from: Duration,
        to: Duration,
        tuplets: &[NoteValue],
    ) -> Option<Vec<NoteValue>> {
        let bar = self.track(TrackIndex::new(0))?.measure(measure)?;
        rests_between(from, to, bar.time_signature().ok()?, tuplets)
    }

    /// The bar `at` is in, as it is stored.
    pub(super) fn bar_of(&self, at: BeatPosition) -> Option<&gscore_gp::Measure> {
        let track = self.inner().tracks.get(at.track.get())?;
        let measures = match at.staff.get().checked_sub(1) {
            None => &track.measures,
            Some(more) => &track.staves.get(more)?.measures,
        };
        measures.get(at.measure.get())
    }

    /// How rests make the voice at `at` as long as its bar, if they can.
    fn repair(&self, at: BeatPosition, signature: TimeSignature) -> Option<Repair> {
        let track = self.inner().tracks.get(at.track.get())?;
        let measures = match at.staff.get().checked_sub(1) {
            None => &track.measures,
            Some(more) => &track.staves.get(more)?.measures,
        };
        let voice = measures.get(at.measure.get())?.voices.get(at.voice.get())?;
        let bar = signature.measure_length();
        // Where each beat ends.
        let mut ends = Vec::with_capacity(voice.beats.len());
        let mut end = Duration::ZERO;
        for beat in &voice.beats {
            if beat.status != BeatStatus::Empty && !beat.grace {
                end = end
                    .checked_add(Duration::from_gp(&beat.duration).ok()?)
                    .ok()?;
            }
            ends.push(end);
        }
        let mut keep = voice.beats.len();
        while end > bar {
            let last = keep.checked_sub(1)?;
            if !voice.beats.get(last).is_some_and(is_bare_rest) {
                return None;
            }
            keep = last;
            end = last
                .checked_sub(1)
                .and_then(|before| ends.get(before))
                .copied()
                .unwrap_or(Duration::ZERO);
        }
        // The tuplets played, the last one first.
        let mut tuplets: Vec<NoteValue> = Vec::new();
        for beat in voice.beats.iter().take(keep).rev() {
            let length = NoteValue::from_gp(&beat.duration).ok()?;
            if length.tuplet().is_some() && !tuplets.contains(&length) {
                tuplets.push(length);
            }
        }
        Some(Repair {
            keep,
            count: voice.beats.len(),
            rests: rests_between(end, bar, signature, &tuplets)?,
        })
    }
}

/// Whether `beat` is a rest that holds nothing else, so nothing is lost with it.
pub(super) fn is_bare_rest(beat: &GpBeat) -> bool {
    beat.status == BeatStatus::Rest
        && !beat.grace
        && beat.text.is_empty()
        && beat.lyrics.iter().all(String::is_empty)
        && beat.chord_diagram.is_none()
        && beat.effect.chord.is_none()
        && beat.effect.mix_table_change.is_none()
}

/// The rests from `from` to `to`, the end of a bar or of a gap in it. An unfinished tuplet is finished first; each
/// of `tuplets` is a note of one played there.
pub(super) fn rests_between(
    from: Duration,
    to: Duration,
    signature: TimeSignature,
    tuplets: &[NoteValue],
) -> Option<Vec<NoteValue>> {
    if let Some(rests) = plain_rests(from, to, signature) {
        return Some(rests);
    }
    tuplets.iter().find_map(|unit| {
        let (enters, times) = unit.tuplet()?;
        // Where the group ends when it began on the beat: one longer rest leads there, or a
        // few of one length. Else as many of its own notes as lead back to the plain grid.
        let group = Duration::new(times.into(), unit.value().into()).ok()?;
        let own = [unit.value()];
        let any = [1_u16, 2, 4, 8, 16, 32, 64, 128];
        [(&any[..], true), (&own[..], false)]
            .into_iter()
            .find_map(|(values, to_group)| {
                (1..enters).find_map(|count| {
                    values.iter().find_map(|&value| {
                        let rest = NoteValue::new(value, 0, Some((enters, times))).ok()?;
                        let length = rest.duration().ok()?;
                        let mut end = from;
                        for _ in 0..count {
                            end = end.checked_add(length).ok()?;
                        }
                        let inside = end <= to;
                        let gap = end.checked_sub(from).ok()?;
                        if !inside || (to_group && !(is_multiple(end, group) && gap < group)) {
                            return None;
                        }
                        let mut rests = vec![rest; usize::from(count)];
                        rests.extend(plain_rests(end, to, signature)?);
                        Some(rests)
                    })
                })
            })
    })
}

/// The rests without tuplets from `from` to `to`, as they are written by hand:
/// short ones up to the next beat, then longer ones. In 6/8, 9/8 and 12/8 none crosses a
/// dotted beat.
fn plain_rests(from: Duration, to: Duration, signature: TimeSignature) -> Option<Vec<NoteValue>> {
    let upper = signature.numerator();
    let compound = upper > 3 && upper.is_multiple_of(3) && signature.denominator() >= 8;
    let beat = compound
        .then(|| {
            let value = signature.denominator().checked_div(2)?;
            let beat = NoteValue::new(value, 1, None).ok()?;
            Some((beat, beat.duration().ok()?))
        })
        .flatten();
    let mut rests = Vec::new();
    let mut at = from;
    while at < to {
        if rests.len() >= MAX_RESTS {
            return None;
        }
        // The end of the beat a rest has to stay in.
        let mut limit = to;
        if let Some((beat, length)) = beat {
            let end = at.checked_add(length).ok()?;
            if is_multiple(at, length) && end <= to {
                rests.push(beat);
                at = end;
                continue;
            }
            let mut end = Duration::ZERO;
            while end <= at {
                end = end.checked_add(length).ok()?;
            }
            limit = limit.min(end);
        }
        let fitting = [1_u16, 2, 4, 8, 16, 32, 64, 128]
            .into_iter()
            .find_map(|value| {
                let rest = NoteValue::new(value, 0, None).ok()?;
                let length = rest.duration().ok()?;
                let end = at.checked_add(length).ok()?;
                (is_multiple(at, length) && end <= limit).then_some((rest, end))
            });
        let (rest, end) = fitting?;
        rests.push(rest);
        at = end;
    }
    Some(rests)
}

/// Whether `at` is a whole number of `length`s from the start of the bar.
fn is_multiple(at: Duration, length: Duration) -> bool {
    let whole = u128::from(at.numerator()).saturating_mul(u128::from(length.denominator()));
    let part = u128::from(at.denominator()).saturating_mul(u128::from(length.numerator()));
    whole.is_multiple_of(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rests(from: (u64, u64), signature: (u8, u16), tuplets: &[NoteValue]) -> String {
        let from = Duration::new(from.0, from.1).unwrap();
        let signature = TimeSignature::new(signature.0, signature.1).unwrap();
        rests_between(from, signature.measure_length(), signature, tuplets).map_or(
            "none".to_owned(),
            |rests| {
                let rests: Vec<_> = rests.iter().map(ToString::to_string).collect();
                rests.join(" ")
            },
        )
    }

    #[test]
    fn rests_lead_to_the_next_beat_before_they_get_longer() {
        assert_eq!(rests((1, 8), (4, 4), &[]), "1/8 1/4 1/2");
        assert_eq!(rests((3, 4), (4, 4), &[]), "1/4");
        assert_eq!(rests((1, 16), (2, 4), &[]), "1/16 1/8 1/4");
        assert_eq!(rests((0, 1), (4, 4), &[]), "1/1");
        assert_eq!(rests((1, 4), (3, 4), &[]), "1/4 1/4");
    }

    #[test]
    fn rests_in_compound_time_keep_to_the_dotted_beats() {
        assert_eq!(rests((1, 8), (6, 8), &[]), "1/8 1/8 1/4.");
        assert_eq!(rests((3, 8), (12, 8), &[]), "1/4. 1/4. 1/4.");
        assert_eq!(rests((1, 8), (3, 8), &[]), "1/8 1/8");
    }

    #[test]
    fn an_unfinished_triplet_is_finished_first() {
        let triplet = &[NoteValue::new(8, 0, Some((3, 2))).unwrap()];
        // One and two eighths of a triplet.
        assert_eq!(rests((1, 12), (4, 4), triplet), "1/4*3:2 1/4 1/2");
        assert_eq!(rests((1, 6), (4, 4), triplet), "1/8*3:2 1/4 1/2");
        assert_eq!(rests((5, 6), (4, 4), triplet), "1/4*3:2");
        assert_eq!(rests((1, 12), (4, 4), &[]), "none");
    }

    #[test]
    fn a_short_pickup_bar_is_not_wrong() {
        use crate::testing::{self, TestNote};
        let note = [TestNote::new(6, 0)];
        let mut song = testing::song_with_notes(&[(4, &note)]).unwrap();
        assert_eq!(song.wrong_bars().len(), 1);
        song.inner_mut().anacrusis = true;
        assert!(song.wrong_bars().is_empty());
    }
}
