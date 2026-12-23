//! Route one sound at a time, before adding it to the other sounds on its track.
use super::{Bus, BusState, Chain, Delay};

pub(super) struct Sends<'a> {
    pub buses: &'a mut [BusState; 3],
    pub delays: &'a mut [Delay],
    pub levels: [u8; 3],
    pub gain: [f32; 2],
}

impl Sends<'_> {
    pub(super) fn holds(&self, lane: usize, latency: usize) -> bool {
        self.delays
            .get(lane)
            .is_some_and(|delay| delay.holds(latency))
    }

    /// An override takes the signal at the Sends block. Every other bus hears
    /// the chain output. Both follow track fader and pan, exactly once.
    pub(super) fn feed(
        &mut self,
        left: &[f32],
        right: &[f32],
        chain: Option<&mut Chain>,
        lane: usize,
        wait: usize,
    ) {
        let mut levels = [None; 3];
        let (tap_l, tap_r): (&[f32], &[f32]) = if let Some(tap) = chain.and_then(Chain::send_tap) {
            levels = tap.levels;
            let delay = wait.saturating_add(tap.latency as usize);
            let (l, r) = tap.samples();
            if delay > 0
                && let Some(line) = self.delays.get_mut(lane)
            {
                line.process(l, r, delay);
            }
            (l, r)
        } else {
            (&[], &[])
        };
        let [gain_l, gain_r] = self.gain;
        for (((bus, state), base), level) in Bus::ALL
            .into_iter()
            .zip(&mut *self.buses)
            .zip(self.levels)
            .zip(levels)
        {
            let amount = level.unwrap_or(base).min(127);
            if amount == 0 || state.chain.is_none() {
                continue;
            }
            let (l, r) = if level.is_some() {
                (tap_l, tap_r)
            } else {
                (left, right)
            };
            let scale = f32::from(amount) / 127.0;
            let [to_l, to_r] = &mut state.input;
            for ((a, b), (&x, &y)) in to_l.iter_mut().zip(to_r).zip(l.iter().zip(r)) {
                if bus == Bus::Compressor {
                    *a += x * gain_l * scale;
                    *b += y * gain_r * scale;
                } else {
                    *a += 0.5 * (x * gain_l + y * gain_r) * scale;
                }
            }
        }
    }
}
