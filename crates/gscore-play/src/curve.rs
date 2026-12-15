//! A bend or whammy curve as Guitar Pro draws it: points over the note's length, each
//! with a pitch in quarter tones, joined by straight lines.
//!
//! Guitar Pro places points from 0 to 12 over a written note. A note held through ties
//! plays the pieces' curves one after the other over its whole length, which needs finer
//! places: a curve keeps its positions in [`STEPS`]-ths of Guitar Pro's, 0 to
//! [`END_POSITION`].

/// Most points a curve keeps (as many as the model allows).
const MAX_POINTS: usize = 16;
/// Positions per Guitar Pro position.
const STEPS: u8 = 20;
/// The last position of a curve (the note's end): Guitar Pro's 12.
pub(crate) const END_POSITION: u8 = 12 * STEPS;
const END: f64 = END_POSITION as f64;

/// A bend or whammy curve. Fixed-size, so the shapes holding it stay `Copy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Curve {
    points: [(u8, i8); MAX_POINTS],
    len: usize,
}

impl Curve {
    /// The curve through Guitar Pro's `points` (position 0-12, quarter tones), in order;
    /// `None` when there are none or the curve stays at 0 throughout.
    pub(crate) fn new(points: impl IntoIterator<Item = (u8, i8)>) -> Option<Self> {
        Self::from_fine(
            points
                .into_iter()
                .map(|(position, value)| (position.min(12).saturating_mul(STEPS), value)),
        )
    }

    /// The curve through `points` at the curve's own positions (0 to [`END_POSITION`]).
    pub(crate) fn from_fine(points: impl IntoIterator<Item = (u8, i8)>) -> Option<Self> {
        let mut curve = Curve {
            points: [(0, 0); MAX_POINTS],
            len: 0,
        };
        for point in points.into_iter().take(MAX_POINTS) {
            if let Some(slot) = curve.points.get_mut(curve.len) {
                *slot = point;
                curve.len = curve.len.saturating_add(1);
            }
        }
        curve
            .points()
            .iter()
            .any(|&(_, value)| value != 0)
            .then_some(curve)
    }

    /// The points: position 0 to [`END_POSITION`] and quarter tones.
    pub(crate) fn points(&self) -> &[(u8, i8)] {
        self.points.get(..self.len).unwrap_or_default()
    }

    /// The pitch in quarter tones at `share` (0 at the note's start, 1 at its end): before
    /// the first point it holds the first value, after the last the last.
    pub(crate) fn at(&self, share: f64) -> f64 {
        let position = share.clamp(0.0, 1.0) * END;
        let points = self.points();
        let Some(&(first_at, first)) = points.first() else {
            return 0.0;
        };
        if position <= f64::from(first_at) {
            return f64::from(first);
        }
        for pair in points.windows(2) {
            let [(a_at, a), (b_at, b)] = pair else {
                continue;
            };
            let (a_at, b_at) = (f64::from(*a_at), f64::from(*b_at));
            if position <= b_at {
                let t = if b_at > a_at {
                    (position - a_at) / (b_at - a_at)
                } else {
                    1.0
                };
                return f64::from(*a) + (f64::from(*b) - f64::from(*a)) * t;
            }
        }
        points.last().map_or(0.0, |&(_, value)| f64::from(value))
    }

    /// A note held through a tie: `first` over the note so far (`first_ticks` long), then
    /// `piece` over the tied note (`piece_ticks`), as one curve over both. A missing curve
    /// is the unbent pitch for the first note, and for the tied one the pitch the first
    /// ended on (Guitar Pro holds a bend through a tie). `None` when it stays unbent.
    pub(crate) fn held(
        first: Option<Curve>,
        first_ticks: u64,
        piece: Option<Curve>,
        piece_ticks: u64,
    ) -> Option<Curve> {
        let total = first_ticks.saturating_add(piece_ticks);
        if total == 0 {
            return first;
        }
        let total = total as f64;
        let first_share = first_ticks as f64 / total;
        let mut points: Vec<(f64, i8)> = Vec::new();
        match first {
            Some(curve) => points.extend(
                curve
                    .points()
                    .iter()
                    .map(|&(at, value)| (f64::from(at) * first_share, value)),
            ),
            None => points.extend([(0.0, 0), (END * first_share, 0)]),
        }
        let held = points.last().map_or(0, |&(_, value)| value);
        let place = |at: u8| END * first_share + f64::from(at) / END * (END - END * first_share);
        match piece {
            Some(curve) => {
                points.extend(curve.points().iter().map(|&(at, value)| (place(at), value)))
            }
            None => points.push((END, held)),
        }
        Self::from_fine(fine_points(&points))
    }

    /// The farthest the curve goes from 0, in quarter tones.
    pub(crate) fn reach(&self) -> u32 {
        self.points()
            .iter()
            .map(|&(_, value)| u32::from(value.unsigned_abs()))
            .max()
            .unwrap_or(0)
    }
}

/// Points at fractional positions as curve points: rounded, a later point on the same
/// position replacing the one before (except the first, where the note starts), points
/// on the straight line between their neighbours dropped, and at most [`MAX_POINTS`]
/// (the last kept).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn fine_points(points: &[(f64, i8)]) -> Vec<(u8, i8)> {
    let mut out: Vec<(u8, i8)> = Vec::new();
    for &(at, value) in points {
        let position = if at.is_finite() {
            at.round().clamp(0.0, END) as u8
        } else {
            0
        };
        let several = out.len() > 1;
        match out.last_mut() {
            Some(last) if last.0 == position => {
                if several {
                    last.1 = value;
                }
            }
            _ => out.push((position, value)),
        }
    }
    let mut index = 1_usize;
    while index.saturating_add(1) < out.len() {
        let (Some(&(a_at, a)), Some(&(b_at, b)), Some(&(c_at, c))) = (
            out.get(index.saturating_sub(1)),
            out.get(index),
            out.get(index.saturating_add(1)),
        ) else {
            break;
        };
        let span = (f64::from(c_at) - f64::from(a_at)).max(f64::EPSILON);
        let expected = f64::from(a)
            + (f64::from(c) - f64::from(a)) * (f64::from(b_at) - f64::from(a_at)) / span;
        if (expected - f64::from(b)).abs() < 0.01 {
            out.remove(index);
        } else {
            index = index.saturating_add(1);
        }
    }
    if out.len() > MAX_POINTS
        && let Some(&last) = out.last()
    {
        out.truncate(MAX_POINTS.saturating_sub(1));
        out.push(last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_joins_its_points_with_lines() {
        // A bend up a whole step by the middle, released by the end.
        let curve = Curve::new([(0, 0), (6, 4), (12, 0)]).unwrap();
        assert!((curve.at(0.0)).abs() < 1e-9);
        assert!((curve.at(0.25) - 2.0).abs() < 1e-9);
        assert!((curve.at(0.5) - 4.0).abs() < 1e-9);
        assert!((curve.at(1.0)).abs() < 1e-9);
        assert_eq!(curve.reach(), 4);
        // A prebend holds its first value; a flat curve is no curve.
        let prebend = Curve::new([(3, 4), (12, 4)]).unwrap();
        assert!((prebend.at(0.0) - 4.0).abs() < 1e-9);
        assert!(Curve::new([(0, 0), (12, 0)]).is_none());
    }

    #[test]
    fn a_tied_note_goes_on_with_its_own_curve_or_holds() {
        // A quarter rising half a step, tied to a quarter rising on to a whole step.
        let first = Curve::new([(0, 0), (12, 2)]);
        let second = Curve::new([(0, 2), (12, 4)]);
        let held = Curve::held(first, 960, second, 960).unwrap();
        assert!((held.at(0.25) - 1.0).abs() < 1e-9);
        assert!((held.at(0.5) - 2.0).abs() < 1e-9);
        assert!((held.at(1.0) - 4.0).abs() < 1e-9);
        // A sixteenth bent a whole step and tied to a quarter without a bend: the bend is
        // done after the sixteenth and held through the quarter.
        let quick = Curve::held(Curve::new([(0, 0), (12, 4)]), 240, None, 960).unwrap();
        assert!((quick.at(0.1) - 2.0).abs() < 1e-9);
        assert!((quick.at(0.2) - 4.0).abs() < 1e-9);
        assert!((quick.at(0.9) - 4.0).abs() < 1e-9);
        // Nothing bent, nothing held.
        assert!(Curve::held(None, 960, None, 960).is_none());
    }
}
