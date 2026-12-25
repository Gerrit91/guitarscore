//! How the notes of a MIDI file move in pitch. A file only has the pitch wheel of a channel;
//! what a guitar does to sound like it is chosen here: a bend, a slide to the next note, into
//! a note or out of it, a vibrato, or the whammy bar for what goes below the note.

use craft_midi::{CtrlEvent, CtrlKind, Note as MidiNote};
use fraction::ToPrimitive;

use crate::model::{BEND_EFFECT_MAX_POSITION, BendEffect, BendPoint, BendType};

/// Closer to the note's pitch than this, in quarter tones, is not moved.
const STILL: f64 = 0.4;
/// A slide moves at least this far, in quarter tones.
const LEAST_SLIDE: f64 = 1.5;
/// A slide takes at most this long, in ticks (a sixteenth note), and half the note.
const LONGEST_SLIDE: i64 = 242;
/// A vibrato swings at least this often, each swing at most this many quarter tones wide.
const VIBRATO_SWINGS: usize = 4;
const WIDEST_SWING: f64 = 3.0;
/// How often a movement freed of its vibrato is written down, in ticks.
const FINE: usize = 30;
/// When the note a slide goes to may start, in ticks from the slid note's end: with a rest of
/// up to a whole note between them.
const NEXT: std::ops::RangeInclusive<i64> = -30..=3840;

/// Whether a note at `start` can be the one a slide ending at `end` goes to.
pub(super) fn follows(start: i64, end: i64) -> bool {
    NEXT.contains(&start.saturating_sub(end))
}

/// Where the pitch wheel of each channel is, in quarter tones from the note.
pub(super) struct Wheel {
    /// By channel, in order: from when, and where.
    channels: Vec<Vec<(i64, f64)>>,
}

impl Wheel {
    /// Follows the wheels and their ranges (a semitone's worth is set by each file).
    pub(super) fn of(ctrls: &[CtrlEvent]) -> Self {
        let mut ctrls: Vec<&CtrlEvent> = ctrls.iter().collect();
        ctrls.sort_by_key(|ctrl| ctrl.tick);
        let channels = (0..16_u8).map(|channel| {
            let mut points = Vec::new();
            let mut parameter = (127, 127);
            // Two semitones when the file says nothing.
            let (mut semitones, mut cents) = (2, 0);
            for ctrl in ctrls.iter().filter(|ctrl| ctrl.channel == channel) {
                match ctrl.kind {
                    CtrlKind::Cc(101) => parameter.0 = ctrl.value,
                    CtrlKind::Cc(100) => parameter.1 = ctrl.value,
                    CtrlKind::Cc(6) if parameter == (0, 0) => semitones = ctrl.value,
                    CtrlKind::Cc(38) if parameter == (0, 0) => cents = ctrl.value,
                    CtrlKind::PitchBend => {
                        let range = f64::from(semitones) + f64::from(cents) / 100.0;
                        points.push((ctrl.tick, f64::from(ctrl.value) / 8192.0 * range * 2.0));
                    }
                    _ => {}
                }
            }
            points
        });
        Wheel {
            channels: channels.collect(),
        }
    }

    /// How `note` moves, if it does; `others` are the notes it may slide to.
    pub(super) fn movement(&self, note: &MidiNote, others: &[&MidiNote]) -> Option<Movement> {
        let wheel = self.channels.get(usize::from(note.channel))?;
        let first = wheel.partition_point(|(tick, _)| *tick <= note.start);
        let at_start = first.checked_sub(1).and_then(|at| wheel.get(at));
        let mut points = vec![(0, at_start.map_or(0.0, |(_, value)| *value))];
        let rest = wheel.iter().skip(first);
        points.extend(
            rest.take_while(|(tick, _)| *tick < note.end())
                .map(|(tick, value)| (tick.saturating_sub(note.start), *value)),
        );
        let steady = without_vibrato(&points);
        let mut movement = Movement {
            vibrato: steady.is_some(),
            points: steady.unwrap_or(points),
            length: note.length.max(1),
            kind: None,
        };
        movement.kind = movement.kind(note, others);
        (movement.vibrato || movement.kind.is_some()).then_some(movement)
    }
}

/// What a guitarist does to move a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Bend,
    Whammy,
    /// To the next note, of this pitch.
    SlideTo(u8),
    SlideOut {
        up: bool,
    },
    SlideIn {
        above: bool,
    },
}

/// How a note moves in pitch while it sounds.
#[derive(Debug, Clone)]
pub(super) struct Movement {
    /// In order: from when, in ticks since the note's start, and where, in quarter tones.
    points: Vec<(i64, f64)>,
    length: i64,
    /// `None` when it only shakes.
    pub(super) kind: Option<Kind>,
    pub(super) vibrato: bool,
}

/// The movement `points` without the vibrato on it, along the middle of its swings; `None`
/// when they have none.
fn without_vibrato(points: &[(i64, f64)]) -> Option<Vec<(i64, f64)>> {
    let mut turns: Vec<(i64, f64)> = Vec::new();
    for &point in points {
        // Going on in the same direction, the pitch has not turned yet.
        if let [.., before, last] = turns.as_slice()
            && (last.1 - before.1) * (point.1 - last.1) >= 0.0
        {
            turns.pop();
        }
        turns.push(point);
    }
    let mut middle: Vec<(i64, f64)> = Vec::new();
    let mut swings = 0_usize;
    for turn in turns.windows(2) {
        let [(from, low), (to, high)] = turn else {
            continue;
        };
        let before = middle.last().map(|(_, value)| *value);
        if (high - low).abs() <= WIDEST_SWING {
            swings = swings.saturating_add(1);
            let value = (low + high) / 2.0;
            if before.is_none() {
                middle.push((*from, value));
            }
            middle.push((from.saturating_add(*to) / 2, value));
        } else {
            // A bend or slide of its own: from where it leaves the vibrato.
            let before = before.unwrap_or(*low);
            let [first, end] = [*from, to.saturating_add(1)]
                .map(|tick| points.partition_point(|(at, _)| *at < tick));
            let run = points.get(first..end).unwrap_or_default().iter();
            middle.extend(run.map(|&(tick, value)| {
                let left = (value - before).abs() > WIDEST_SWING / 2.0;
                (tick, if left { value } else { before })
            }));
        }
    }
    if swings <= VIBRATO_SWINGS {
        return None;
    }
    let mut fine = Vec::new();
    for pair in middle.windows(2) {
        let [(from, low), (to, high)] = pair else {
            continue;
        };
        let across = to.saturating_sub(*from).max(1) as f64;
        fine.extend((*from..*to).step_by(FINE).map(|tick| {
            let share = tick.saturating_sub(*from) as f64 / across;
            (tick, low + (high - low) * share)
        }));
    }
    fine.extend(middle.last());
    Some(fine)
}

impl Movement {
    fn at(&self, tick: i64) -> f64 {
        let after = self.points.partition_point(|(at, _)| *at <= tick);
        let point = after.checked_sub(1).and_then(|at| self.points.get(at));
        point.map_or(0.0, |(_, value)| *value)
    }

    /// Whether the note keeps its pitch from `from` until `to`.
    fn still(&self, from: i64, to: i64) -> bool {
        let inside = self.points.iter().filter(|(at, _)| (from..to).contains(at));
        self.at(from).abs() < STILL && inside.into_iter().all(|(_, value)| value.abs() < STILL)
    }

    fn kind(&self, note: &MidiNote, others: &[&MidiNote]) -> Option<Kind> {
        let values = self.points.iter().map(|(_, value)| *value);
        let (low, high) = values.fold((0.0_f64, 0.0_f64), |(low, high), value| {
            (low.min(value), high.max(value))
        });
        if low > -STILL && high < STILL {
            return None;
        }
        let slide = LONGEST_SLIDE.min(self.length / 2);
        let [first, last] = [0, self.length].map(|tick| self.at(tick));
        if last.abs() >= LEAST_SLIDE && self.still(0, self.length.saturating_sub(slide)) {
            let semitones = (last / 2.0).round();
            let pitch = f64::from(note.pitch) + semitones;
            let exact = (last - semitones * 2.0).abs() < STILL;
            let next = others.iter().find(|other| {
                exact && follows(other.start, note.end()) && Some(other.pitch) == pitch.to_u8()
            });
            return Some(match next {
                Some(next) => Kind::SlideTo(next.pitch),
                None => Kind::SlideOut { up: last > 0.0 },
            });
        }
        if first.abs() >= LEAST_SLIDE && self.still(slide, self.length) {
            return Some(Kind::SlideIn { above: first > 0.0 });
        }
        // A string bends up only; what goes lower is the whammy bar's.
        Some(if low <= -STILL {
            Kind::Whammy
        } else {
            Kind::Bend
        })
    }

    /// Makes a slide to a note that is on another string one out of this note.
    pub(super) fn ends_free(&mut self) {
        if matches!(self.kind, Some(Kind::SlideTo(_))) {
            let up = self.at(self.length) > 0.0;
            self.kind = Some(Kind::SlideOut { up });
        }
    }

    /// The movement over the part of the note from share `from` to share `to` as a drawn
    /// curve; `None` where the pitch stays where a `tie` holds it (or the note has it).
    pub(super) fn piece(&self, from: f64, to: f64, tie: bool) -> Option<BendEffect> {
        let last = self.length.saturating_sub(1);
        let value = |share: f64| {
            let tick = (share * self.length as f64).round().to_i64().unwrap_or(0);
            self.at(tick.min(last)).round().clamp(-48.0, 48.0).to_i8()
        };
        let mut points = Vec::new();
        for position in 0..=BEND_EFFECT_MAX_POSITION {
            let share = f64::from(position) / f64::from(BEND_EFFECT_MAX_POSITION);
            points.push(BendPoint {
                position,
                value: value(from + (to - from) * share)?,
                vibrato: false,
            });
        }
        let held = if tie { value(from)? } else { 0 };
        if points.iter().all(|point| point.value == held) {
            return None;
        }
        let points = drawn(points);
        let first = points.first()?.value;
        let last = points.last()?.value;
        let highest = points.iter().map(|point| point.value).max()?;
        let extreme = points.iter().max_by_key(|p| p.value.unsigned_abs())?.value;
        let kind = match (first, last) {
            _ if points.iter().any(|point| point.value < 0) => BendType::Dive,
            (1.., _) if last < first => BendType::PrebendRelease,
            (1.., _) => BendType::Prebend,
            _ if highest > last => BendType::BendRelease,
            _ => BendType::Bend,
        };
        Some(BendEffect {
            kind,
            value: i16::from(extreme),
            max_value: extreme.unsigned_abs(),
            points,
            ..BendEffect::default()
        })
    }
}

/// `points` without those on the line between the ones around them.
fn drawn(points: Vec<BendPoint>) -> Vec<BendPoint> {
    let mut kept: Vec<BendPoint> = Vec::new();
    let mut rest = points.as_slice();
    while let Some((first, after)) = rest.split_first() {
        kept.push(first.clone());
        // The farthest point a straight line reaches without missing one between.
        let reached = (1..=after.len()).rev().find(|&count| {
            let Some((last, between)) = after.get(..count).and_then(<[BendPoint]>::split_last)
            else {
                return false;
            };
            let across = f64::from(last.position) - f64::from(first.position);
            let up = f64::from(last.value) - f64::from(first.value);
            between.iter().all(|point| {
                let share = (f64::from(point.position) - f64::from(first.position)) / across;
                let line = f64::from(first.value) + up * share;
                (line - f64::from(point.value)).abs() <= 0.6
            })
        });
        let Some(next) = reached.and_then(|count| after.get(count.saturating_sub(1)..)) else {
            break;
        };
        rest = next;
    }
    kept
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

    use super::*;

    fn note(pitch: u8, start: i64, length: i64) -> MidiNote {
        MidiNote {
            pitch,
            velocity: 90,
            release_velocity: 64,
            channel: 0,
            start,
            length,
        }
    }

    /// A wheel with a range of 12 semitones at `(tick, cents)`.
    fn wheel(points: &[(i64, i32)]) -> Wheel {
        let ctrl = |tick, kind, value| CtrlEvent {
            tick,
            channel: 0,
            kind,
            value,
        };
        let range = [(101, 0), (100, 0), (6, 12), (38, 0)];
        let range = range.map(|(kind, value)| ctrl(0, CtrlKind::Cc(kind), value));
        let points = points.iter();
        let points = points.map(|&(at, cents)| ctrl(at, CtrlKind::PitchBend, cents * 8192 / 1200));
        Wheel::of(&range.into_iter().chain(points).collect::<Vec<_>>())
    }

    fn ramp(from: i64, to: i64, cents: (i32, i32)) -> Vec<(i64, i32)> {
        let step = |index: i32| {
            let at = from + (to - from) * i64::from(index) / 12;
            (at, cents.0 + (cents.1 - cents.0) * index / 12)
        };
        (0..=12).map(step).collect()
    }

    fn drawn_points(effect: &BendEffect) -> Vec<(u8, i8)> {
        let points = effect.points.iter();
        points.map(|point| (point.position, point.value)).collect()
    }

    #[test]
    fn a_bend_is_drawn_with_few_points() {
        let up = wheel(&ramp(0, 480, (0, 200)));
        let movement = up.movement(&note(60, 0, 960), &[]).unwrap();
        assert_eq!(movement.kind, Some(Kind::Bend));
        let whole = movement.piece(0.0, 1.0, false).unwrap();
        assert_eq!(whole.kind, BendType::Bend);
        assert_eq!(drawn_points(&whole).first(), Some(&(0, 0)));
        assert_eq!(drawn_points(&whole).last(), Some(&(12, 4)));
        assert!(whole.points.len() <= 4, "{whole:?}");
        // Tied over the middle, the second part holds what the first reached.
        assert!(movement.piece(0.5, 1.0, true).is_none());
        assert!(movement.piece(0.0, 0.5, false).is_some());
        assert!(up.movement(&note(60, 0, 1), &[]).is_none(), "not moved yet");
    }

    #[test]
    fn a_late_movement_is_a_slide_to_the_note_it_reaches_or_out() {
        let down = wheel(&ramp(840, 959, (0, -300)));
        let slid = note(60, 0, 960);
        let next = note(57, 960, 960);
        let movement = down.movement(&slid, &[&slid, &next]).unwrap();
        assert_eq!(movement.kind, Some(Kind::SlideTo(57)));
        let other = note(59, 960, 960);
        let movement = down.movement(&slid, &[&other]).unwrap();
        assert_eq!(movement.kind, Some(Kind::SlideOut { up: false }));
        let into = wheel(&ramp(0, 120, (-300, 0)));
        let movement = into.movement(&slid, &[]).unwrap();
        assert_eq!(movement.kind, Some(Kind::SlideIn { above: false }));
    }

    #[test]
    fn a_vibrato_and_a_dive_are_told_from_a_bend() {
        let shake: Vec<_> = (0..16)
            .map(|step| (step * 60, if step % 4 < 2 { 40 } else { -40 }))
            .collect();
        let movement = wheel(&shake).movement(&note(60, 0, 960), &[]).unwrap();
        assert_eq!((movement.kind, movement.vibrato), (None, true));
        // The same shake on a bend up a whole step.
        let bent = shake.iter().map(|(at, cents)| {
            (
                *at,
                cents + i32::try_from((at * 200 / 480).min(200)).unwrap(),
            )
        });
        let movement = wheel(&bent.collect::<Vec<_>>())
            .movement(&note(60, 0, 960), &[])
            .unwrap();
        assert_eq!((movement.kind, movement.vibrato), (Some(Kind::Bend), true));
        let bend = movement.piece(0.0, 1.0, false).unwrap();
        assert!(
            (3..=5).contains(&bend.points.last().unwrap().value),
            "{bend:?}"
        );

        let dive = wheel(&ramp(0, 900, (0, -500)));
        let movement = dive.movement(&note(60, 0, 960), &[]).unwrap();
        assert_eq!(movement.kind, Some(Kind::Whammy));
        assert_eq!(movement.piece(0.0, 1.0, false).unwrap().value, -10);
    }
}
