//! Average the driver's timing jitter for the Mixer and Settings readouts.

use super::MonitorLatency;
use std::time::Duration;

#[derive(Debug, Default)]
pub(super) struct Readout {
    pub(super) shown: Option<MonitorLatency>,
    next: f64,
    input: Duration,
    after: Duration,
    count: u32,
}

impl Readout {
    pub(super) fn update(&mut self, now: f64, sample: Option<MonitorLatency>) {
        let Some(sample) = sample else {
            *self = Self::default();
            return;
        };
        // Never mix two plugin delays in a single breakdown.
        if self
            .shown
            .is_none_or(|old| old.chain_frames != sample.chain_frames)
        {
            *self = Self {
                shown: Some(sample),
                next: now + 0.5,
                ..Self::default()
            };
        }
        self.input = self.input.saturating_add(sample.input);
        self.after = self.after.saturating_add(sample.after);
        self.count = self.count.saturating_add(1);
        if now >= self.next {
            let average = MonitorLatency {
                input: self.input.checked_div(self.count).unwrap_or(sample.input),
                after: self.after.checked_div(self.count).unwrap_or(sample.after),
                chain_frames: sample.chain_frames,
                output_frames: sample.output_frames,
            };
            *self = Self {
                shown: Some(average),
                next: now + 0.5,
                ..Self::default()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_jitter_and_resets_on_chain_change_or_stop() {
        let mut display = Readout::default();
        let sample = |ms| MonitorLatency {
            input: Duration::from_millis(ms),
            after: Duration::from_millis(10),
            chain_frames: 0,
            output_frames: 128,
        };
        display.update(0.0, Some(sample(2)));
        display.update(0.2, Some(sample(6)));
        assert_eq!(display.shown, Some(sample(2)));
        display.update(0.5, Some(sample(4)));
        assert_eq!(display.shown, Some(sample(4)));
        let plugin = MonitorLatency {
            chain_frames: 64,
            ..sample(3)
        };
        display.update(0.6, Some(plugin));
        assert_eq!(display.shown, Some(plugin));
        display.update(0.65, Some(sample(2)));
        assert_eq!(display.shown, Some(sample(2)));
        display.update(0.7, None);
        assert_eq!(display.shown, None);
    }
}
