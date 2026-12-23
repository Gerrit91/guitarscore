//! Route one sound at a time, before adding it to the other sounds on its track.
use super::{BLOCK, Bus, Chain, Delay, add};

/// What one strip gives the mix in one block: its own sound after fader and pan, and what
/// it sends into each bus. The mixer adds the strips up in their order, whichever engine
/// worked them out.
#[derive(Debug, Clone)]
pub(crate) struct StripSound {
    /// Its own sound, left and right, where `sounding` is set.
    dry: [[f32; BLOCK]; 2],
    sounding: bool,
    /// What each bus gets ([`Bus::index`]), where `fed` is set.
    sent: [[[f32; BLOCK]; 2]; 3],
    fed: [bool; 3],
}

impl Default for StripSound {
    fn default() -> Self {
        StripSound {
            dry: [[0.0; BLOCK]; 2],
            sounding: false,
            sent: [[[0.0; BLOCK]; 2]; 3],
            fed: [false; 3],
        }
    }
}

impl StripSound {
    /// Silence, sending nothing (the buffers are cleared when they are next used).
    pub(super) fn clear(&mut self) {
        self.sounding = false;
        self.fed = [false; 3];
    }

    /// The buffers for the strip's own sound, to be overwritten: it sounds this block.
    pub(super) fn dry_mut(&mut self) -> &mut [[f32; BLOCK]; 2] {
        self.sounding = true;
        &mut self.dry
    }

    /// What `bus` gets, to add to.
    fn sent_mut(&mut self, bus: Bus) -> Option<&mut [[f32; BLOCK]; 2]> {
        let sent = self.sent.get_mut(bus.index())?;
        let fed = self.fed.get_mut(bus.index())?;
        if !*fed {
            *fed = true;
            *sent = [[0.0; BLOCK]; 2];
        }
        Some(sent)
    }

    /// Adds its own sound to `left` and `right`.
    pub(super) fn add_dry(&self, left: &mut [f32], right: &mut [f32]) {
        if self.sounding {
            let [from_left, from_right] = &self.dry;
            add(left, from_left);
            add(right, from_right);
        }
    }

    /// Adds what it sends into `bus` to the bus's `input`.
    pub(super) fn add_sent(&self, bus: Bus, input: &mut [[f32; BLOCK]; 2]) {
        if self.fed.get(bus.index()).copied().unwrap_or(false)
            && let Some([from_left, from_right]) = self.sent.get(bus.index())
        {
            let [left, right] = input;
            add(left, from_left);
            add(right, from_right);
        }
    }
}

pub(super) struct Sends<'a> {
    /// Where the sends go, and which buses there are ([`Bus::index`]).
    pub sound: &'a mut StripSound,
    pub on: [bool; 3],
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
        for (((bus, on), base), level) in Bus::ALL
            .into_iter()
            .zip(self.on)
            .zip(self.levels)
            .zip(levels)
        {
            let amount = level.unwrap_or(base).min(127);
            if amount == 0 || !on {
                continue;
            }
            let (l, r) = if level.is_some() {
                (tap_l, tap_r)
            } else {
                (left, right)
            };
            let scale = f32::from(amount) / 127.0;
            let Some([to_l, to_r]) = self.sound.sent_mut(bus) else {
                continue;
            };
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
