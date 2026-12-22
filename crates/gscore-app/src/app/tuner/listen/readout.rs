//! Slow the visible tuner without delaying capture, monitoring or device errors.

use gscore_audio::{input_reading::Meter, pitch_detector::Reading};

const REFRESH: f64 = 0.15;
const HOLD: f64 = 0.65;

#[derive(Debug, Default)]
pub(super) struct Readout {
    pub(super) meter: Option<Meter>,
    pub(super) dot: Option<Dot>,
    recent: [Option<Reading>; 3],
    stable: Option<Reading>,
    last_pitch: f64,
    next_refresh: f64,
    peak: f32,
}

/// Interpolate only the painted dot, finishing before the next text refresh.
#[derive(Debug)]
pub(super) struct Dot {
    target: (u8, f32),
    from: f32,
    to: f32,
    start: f64,
}

impl Dot {
    fn position(&self, now: f64) -> f32 {
        let t = ((now - self.start) / 0.125).clamp(0.0, 1.0) as f32;
        self.from + (self.to - self.from) * t * (2.0 - t)
    }

    /// Return the visible cents and whether another animation frame is needed.
    pub(super) fn sample(
        dot: &mut Option<Self>,
        now: f64,
        target: (u8, f32),
        cents: f32,
    ) -> (f32, bool) {
        let to = cents.clamp(-50.0, 50.0);
        let motion = dot.get_or_insert(Self {
            target,
            from: to,
            to,
            start: now,
        });
        if motion.target != target || motion.to != to {
            // A new note or tuning reference starts a fresh scale.
            let from = if motion.target == target {
                motion.position(now)
            } else {
                to
            };
            *motion = Self {
                target,
                from,
                to,
                start: now,
            };
        }
        let position = motion.position(now);
        if (position - to).abs() < 0.01 {
            (to, false)
        } else {
            (position, true)
        }
    }
}

impl Readout {
    pub(super) fn update(&mut self, now: f64, incoming: Option<Meter>) {
        if self.stable.is_some() && now - self.last_pitch >= HOLD {
            self.stable = None;
            self.recent = [None; 3];
        }
        if let Some(meter) = incoming {
            self.peak = self.peak.max(meter.peak);
            let [_, b, c] = self.recent;
            self.recent = [b, c, meter.reading];
            if let Some(reading) = consensus(self.recent) {
                self.last_pitch = now;
                // Ignore sub-cent changes, including across a note boundary.
                if self.stable.is_none_or(|old| distance(old, reading) >= 1.0) {
                    self.stable = Some(reading);
                }
            }
            if self.meter.is_none() || now >= self.next_refresh {
                self.meter = Some(Meter {
                    peak: std::mem::take(&mut self.peak),
                    reading: self.stable,
                    ..meter
                });
                self.next_refresh = now + REFRESH;
            }
        }
        // A stalled stream also stops producing readings.
        if self.stable.is_none()
            && let Some(meter) = &mut self.meter
        {
            meter.reading = None;
        }
    }
}

fn distance(a: Reading, b: Reading) -> f32 {
    super::offset(a, Some((b.note, b.cents))).abs()
}

// Require two nearby estimates. A stray octave or a missing frame shouldn't
// replace a plucked note. Keep the actual reading so Hz and cents agree.
fn consensus(recent: [Option<Reading>; 3]) -> Option<Reading> {
    let [a, b, c] = recent;
    let current = c?;
    let previous = b
        .filter(|&r| distance(r, current) <= 40.0)
        .or_else(|| a.filter(|&r| distance(r, current) <= 40.0))?;
    if let (Some(first), Some(second)) = (a, b) {
        let mut pitches = [first, second, current];
        pitches.sort_unstable_by(|x, y| x.frequency.total_cmp(&y.frequency));
        let [_, median, _] = pitches;
        Some(median)
    } else {
        Some(previous)
    }
}
