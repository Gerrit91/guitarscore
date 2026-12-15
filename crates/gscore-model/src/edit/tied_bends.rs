//! A bend over a held note: one note struck and held through ties, possibly over a
//! barline, bent as one.
//!
//! Guitar Pro stores a bend per written note, each over its own length, and holds the
//! bent pitch through a tied note without a bend of its own. A bend over the whole held
//! note is therefore stored in pieces: each written note gets the part of the curve that
//! falls in its time, from 0 to 12 over its own length. A piece that only holds the pitch
//! the piece before it ended on gets no bend at all, as Guitar Pro writes it.

use super::Change;
use crate::effects::{
    BEND_MAX_POSITION, BendKind, BendPoint, BendShape, MAX_BEND_POINTS, NoteEffect,
};
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StringNumber};
use crate::song::Song;
use crate::views::{BeatKind, NoteKind};

/// One written note of a held note: where it is and how long it lasts (in whole notes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldPiece {
    pub at: BeatPosition,
    pub length: f64,
}

impl Song {
    /// The written notes the note on `string` at `at` is held through: from the note that
    /// is struck to the last note tied to it, in order, over barlines. Just the note itself
    /// when it is not tied; empty when there is no note on `string` at `at`.
    pub fn held_note(&self, at: BeatPosition, string: StringNumber) -> Vec<HeldPiece> {
        if self.note_kind(at, string).is_none() {
            return Vec::new();
        }
        // Back to the note that is struck.
        let mut first = at;
        while self.note_kind(first, string) == Some(NoteKind::Tie) {
            match self.beat_beside(first, false) {
                Some(before) if self.note_kind(before, string).is_some() => first = before,
                _ => break,
            }
        }
        let mut pieces = Vec::new();
        let mut current = Some(first);
        while let Some(position) = current {
            let length = self
                .beat(position)
                .and_then(|beat| beat.duration().ok())
                .map_or(0.0, |duration| {
                    duration.numerator() as f64 / duration.denominator().max(1) as f64
                });
            pieces.push(HeldPiece {
                at: position,
                length,
            });
            current = self
                .beat_beside(position, true)
                .filter(|next| self.note_kind(*next, string) == Some(NoteKind::Tie));
        }
        pieces
    }

    /// The bend over the whole held note the note on `string` at `at` belongs to (see
    /// [`Song::held_note`]): the pieces' bends joined, from 0 to 12 over the held note's
    /// length. A tied note without a bend of its own holds the pitch the note before it
    /// ended on. `None` when the held note is not bent anywhere.
    pub fn held_bend(&self, at: BeatPosition, string: StringNumber) -> Option<BendShape> {
        let pieces = self.held_note(at, string);
        let total: f64 = pieces.iter().map(|piece| piece.length).sum();
        if total <= 0.0 {
            return None;
        }
        let mut kind = None;
        let mut points: Vec<(f64, i8)> = Vec::new();
        let mut offset = 0.0;
        let mut held = 0_i8;
        for piece in &pieces {
            let shape = self
                .beat(piece.at)
                .and_then(|beat| beat.notes().find(|note| note.string().ok() == Some(string)))
                .and_then(|note| note.bend_shape());
            let scale = |position: u8| {
                (offset + f64::from(position) / f64::from(BEND_MAX_POSITION) * piece.length) / total
                    * f64::from(BEND_MAX_POSITION)
            };
            match shape {
                Some(shape) if !shape.points.is_empty() => {
                    kind.get_or_insert(shape.kind);
                    for point in &shape.points {
                        points.push((scale(point.position), point.value));
                    }
                    held = shape.points.last().map_or(held, |point| point.value);
                }
                _ => {
                    points.push((scale(0), held));
                    points.push((scale(BEND_MAX_POSITION), held));
                }
            }
            offset += piece.length;
        }
        let kind = kind?;
        // The pieces' values are whole quarter tones: where they meet, a point off the
        // line by no more than that rounding is not a corner of the bend.
        let points = simplify(&points, ROUNDING);
        if points.iter().all(|point| point.value == 0) {
            return None;
        }
        BendShape::new(kind, points).ok()
    }

    /// Bends the whole held note the note on `string` at `at` belongs to with `shape`
    /// (from 0 to 12 over the held note's length), or removes every piece's bend (`None`).
    /// Each written note gets the part of the curve in its own time; one that only holds
    /// the pitch the note before it ended on gets none. One undoable change.
    pub fn set_held_bend(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        shape: Option<&BendShape>,
    ) -> Result<Change, ModelError> {
        if let Some(shape) = shape {
            shape.validate()?;
        }
        let pieces = self.held_note(at, string);
        if pieces.is_empty() {
            return Err(ModelError::Invalid(format!("{at}: no note on {string}")));
        }
        let parts = match shape {
            Some(shape) => split(shape, &pieces),
            None => vec![None; pieces.len()],
        };
        let mut changes = Vec::new();
        for (piece, part) in pieces.iter().zip(parts) {
            match self.set_note_effect(piece.at, string, NoteEffect::Bend(part)) {
                Ok(change) => changes.push(change),
                Err(error) => {
                    self.undo_all(&changes);
                    return Err(error);
                }
            }
        }
        Ok(Change::batch(changes))
    }

    /// The kind of the note on `string` at `at`, if there is one.
    fn note_kind(&self, at: BeatPosition, string: StringNumber) -> Option<NoteKind> {
        self.beat(at)?
            .notes()
            .find(|note| note.string().ok() == Some(string))
            .map(|note| note.kind())
    }

    /// The beat after `at` (`forward`) or before it in the same voice, over barlines,
    /// passing grace beats and placeholders; `None` at the track's start or end.
    fn beat_beside(&self, at: BeatPosition, forward: bool) -> Option<BeatPosition> {
        let staff = self.staff(at.track, at.staff)?;
        let mut measure = at.measure.get();
        let mut index = Some(at.beat.get());
        loop {
            let voice = staff.measure(MeasureIndex::new(measure))?.voice(at.voice);
            let count = voice.as_ref().map_or(0, |voice| voice.beats().len());
            let mut candidate = match (index, forward) {
                (Some(index), true) => index.checked_add(1),
                (Some(index), false) => index.checked_sub(1),
                (None, true) => Some(0),
                (None, false) => count.checked_sub(1),
            };
            while let Some(found) = candidate.filter(|&found| found < count) {
                let beat = voice
                    .as_ref()
                    .and_then(|voice| voice.beat(BeatIndex::new(found)))?;
                if !beat.is_grace() && beat.kind() != BeatKind::Empty {
                    return Some(BeatPosition {
                        measure: MeasureIndex::new(measure),
                        beat: BeatIndex::new(found),
                        ..at
                    });
                }
                candidate = if forward {
                    found.checked_add(1)
                } else {
                    found.checked_sub(1)
                };
            }
            measure = if forward {
                let next = measure.checked_add(1)?;
                if next >= self.measure_count() {
                    return None;
                }
                next
            } else {
                measure.checked_sub(1)?
            };
            index = None;
        }
    }
}

/// The parts of `shape` (over the whole held note) in each of `pieces`, each from 0 to 12
/// over its own length: `None` for a piece that holds the pitch the piece before it ended
/// on (or stays unbent).
fn split(shape: &BendShape, pieces: &[HeldPiece]) -> Vec<Option<BendShape>> {
    // A note that is not tied keeps the shape as drawn, its kind included.
    if pieces.len() == 1 {
        return vec![Some(shape.clone())];
    }
    let total: f64 = pieces.iter().map(|piece| piece.length).sum();
    let end = f64::from(BEND_MAX_POSITION);
    let curve: Vec<(f64, f64)> = shape
        .points
        .iter()
        .map(|point| (f64::from(point.position), f64::from(point.value)))
        .collect();
    let mut parts = Vec::with_capacity(pieces.len());
    let mut offset = 0.0;
    for piece in pieces {
        let (from, to) = if total > 0.0 {
            (offset / total * end, (offset + piece.length) / total * end)
        } else {
            (0.0, end)
        };
        offset += piece.length;
        // The curve's value at the piece's edges, and its own points in between.
        let mut points = vec![(from, value_at(&curve, from))];
        points.extend(
            curve
                .iter()
                .copied()
                .filter(|&(at, _)| at > from && at < to),
        );
        points.push((to, value_at(&curve, to)));
        let span = (to - from).max(f64::EPSILON);
        let local: Vec<(f64, i8)> = points
            .into_iter()
            .map(|(at, value)| ((at - from) / span * end, round_value(value)))
            .collect();
        let local = simplify(&local, EXACT);
        let first = local.first().map_or(0, |point| point.value);
        let flat = local.iter().all(|point| point.value == first);
        // The struck note keeps a flat nonzero bend (a pre-bend); a tied piece that only
        // holds needs nothing: Guitar Pro holds the pitch through it.
        let holds = flat && (first == 0 || !parts.is_empty());
        parts.push(if holds {
            None
        } else {
            // A piece that ends lower than it starts releases the bend.
            let last = local.last().map_or(first, |point| point.value);
            let kind = if last < first {
                BendKind::Release
            } else {
                BendKind::Up
            };
            BendShape::new(kind, local).ok()
        });
    }
    parts
}

/// The curve through `points` (position, value) at `position`: straight lines between
/// the points, the first and last value held beyond them.
fn value_at(points: &[(f64, f64)], position: f64) -> f64 {
    let Some(&(first_at, first)) = points.first() else {
        return 0.0;
    };
    if position <= first_at {
        return first;
    }
    for pair in points.windows(2) {
        let [(a_at, a), (b_at, b)] = pair else {
            continue;
        };
        if position <= *b_at {
            let t = if b_at > a_at {
                (position - a_at) / (b_at - a_at)
            } else {
                1.0
            };
            return a + (b - a) * t;
        }
    }
    points.last().map_or(0.0, |&(_, value)| value)
}

#[allow(clippy::cast_possible_truncation)]
fn round_value(value: f64) -> i8 {
    if value.is_finite() {
        value.round().clamp(f64::from(i8::MIN), f64::from(i8::MAX)) as i8
    } else {
        0
    }
}

/// Marks in `keep` the points strictly between `from` and `to` that stand off the line
/// between those two by more than `tolerance`, the farthest first, then within each side.
fn mark_corners(points: &[(f64, i8)], from: usize, to: usize, tolerance: f64, keep: &mut [bool]) {
    let (Some(&(a_at, a)), Some(&(b_at, b))) = (points.get(from), points.get(to)) else {
        return;
    };
    let line = |at: f64| {
        if (b_at - a_at).abs() < f64::EPSILON {
            f64::from(a)
        } else {
            f64::from(a) + (f64::from(b) - f64::from(a)) * (at - a_at) / (b_at - a_at)
        }
    };
    let mut farthest: Option<(usize, f64)> = None;
    for index in from.saturating_add(1)..to {
        let Some(&(at, value)) = points.get(index) else {
            continue;
        };
        let off = (f64::from(value) - line(at)).abs();
        if farthest.is_none_or(|(_, most)| off > most) {
            farthest = Some((index, off));
        }
    }
    if let Some((index, off)) = farthest
        && off > tolerance
    {
        if let Some(slot) = keep.get_mut(index) {
            *slot = true;
        }
        mark_corners(points, from, index, tolerance, keep);
        mark_corners(points, index, to, tolerance, keep);
    }
}

/// How far off the line a point may lie and still be dropped: on it, or off by the
/// rounding of a piece's value to a whole quarter tone.
const EXACT: f64 = 0.01;
const ROUNDING: f64 = 0.5;

/// Points at fractional positions (0 to 12) as bend points: positions rounded, a point
/// that lands on its neighbour's position replacing it, points in the middle of a level
/// or straight stretch (within `tolerance` quarter tones of it) dropped, at most
/// [`MAX_BEND_POINTS`].
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn simplify(points: &[(f64, i8)], tolerance: f64) -> Vec<BendPoint> {
    let end = f64::from(BEND_MAX_POSITION);
    // First the corners: a point stays when it stands off the line between the points
    // kept around it by more than `tolerance` (at its own, unrounded position).
    let mut keep = vec![false; points.len()];
    if let Some(first) = keep.first_mut() {
        *first = true;
    }
    if let Some(last) = keep.last_mut() {
        *last = true;
    }
    mark_corners(
        points,
        0,
        points.len().saturating_sub(1),
        tolerance,
        &mut keep,
    );
    let mut out: Vec<BendPoint> = Vec::new();
    for (&(at, value), _) in points.iter().zip(&keep).filter(|(_, keep)| **keep) {
        let position = if at.is_finite() {
            at.round().clamp(0.0, end) as u8
        } else {
            0
        };
        // Two points on one position: the later one says where the curve goes, except
        // that the very first point keeps where the note starts.
        let several = out.len() > 1;
        match out.last_mut() {
            Some(last) if last.position == position => {
                if several {
                    last.value = value;
                }
            }
            _ => out.push(BendPoint { position, value }),
        }
    }
    // A point between two of the same value, or on the straight line between its
    // neighbours, adds nothing.
    let mut index = 1_usize;
    while index.saturating_add(1) < out.len() {
        let (Some(a), Some(b), Some(c)) = (
            out.get(index.saturating_sub(1)),
            out.get(index),
            out.get(index.saturating_add(1)),
        ) else {
            break;
        };
        let (a_at, b_at, c_at) = (
            f64::from(a.position),
            f64::from(b.position),
            f64::from(c.position),
        );
        let expected = f64::from(a.value)
            + (f64::from(c.value) - f64::from(a.value)) * (b_at - a_at)
                / (c_at - a_at).max(f64::EPSILON);
        if (expected - f64::from(b.value)).abs() <= tolerance {
            out.remove(index);
        } else {
            index = index.saturating_add(1);
        }
    }
    out.truncate(MAX_BEND_POINTS);
    out
}
