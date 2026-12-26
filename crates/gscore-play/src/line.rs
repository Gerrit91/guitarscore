//! A value that changes along the written song, at once or gradually: a track's volume or
//! pan, the tempo.

use crate::tempo::PPQ;

/// How often a gradual change moves: every 32nd note.
pub(crate) const STEP: u64 = PPQ as u64 / 8;

pub(crate) struct Line {
    /// In force until the first point.
    start: f64,
    /// In order: each point's tick in the written song, its value and whether the value
    /// moves gradually to the next.
    points: Vec<(u64, f64, bool)>,
}

impl Line {
    pub(crate) fn new(start: f64, points: Vec<(u64, f64, bool)>) -> Self {
        Line { start, points }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub(crate) fn at(&self, tick: u64) -> f64 {
        let after = self.points.partition_point(|&(at, ..)| at <= tick);
        let from = after.checked_sub(1).and_then(|last| self.points.get(last));
        match (from, self.points.get(after)) {
            (None, _) => self.start,
            (Some(&(from, a, true)), Some(&(to, b, _))) => {
                let done = tick.saturating_sub(from) as f64 / to.saturating_sub(from).max(1) as f64;
                a + (b - a) * done
            }
            (Some(&(_, value, _)), _) => value,
        }
    }

    /// The ticks from `start` up to `end` where the value may change, in order: the points
    /// there, and every step if it moves gradually.
    pub(crate) fn ticks_between(&self, start: u64, end: u64) -> Vec<u64> {
        let own = self.points.iter().map(|&(tick, ..)| tick);
        let mut ticks: Vec<u64> = own.filter(|tick| (start..end).contains(tick)).collect();
        let mut pairs = self.points.iter().zip(self.points.iter().skip(1));
        if pairs.any(|(&(from, _, gradual), &(to, ..))| gradual && from < end && to > start) {
            ticks.extend((start..end).step_by(STEP as usize));
        }
        ticks.sort_unstable();
        ticks.dedup();
        ticks
    }
}

#[cfg(test)]
mod tests {
    use super::Line;

    #[test]
    fn a_line_holds_its_values_and_moves_evenly_where_it_is_gradual() {
        let points = vec![(960, 40.0, false), (1920, 40.0, true), (2880, 80.0, false)];
        let line = Line::new(100.0, points);
        let values = [0, 959, 960, 1919, 1920, 2400, 2880, 9999].map(|tick| line.at(tick));
        assert_eq!(values, [100.0, 100.0, 40.0, 40.0, 40.0, 60.0, 80.0, 80.0]);
        assert_eq!(line.ticks_between(0, 1920), [960]);
        assert_eq!(line.ticks_between(2880, 4000), [2880]);
        assert_eq!(line.ticks_between(1920, 2200), [1920, 2040, 2160]);
    }
}
