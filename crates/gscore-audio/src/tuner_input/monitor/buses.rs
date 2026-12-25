//! Parallel returns for live input. The dry path never waits for a playback buffer
//! or a plugin on a return. A Sends block can replace each post-chain source.

use super::{BLOCK, Chain, ChainKnobs, ChainSpec, Monitor, Request, prepare_chain};
use crate::Bus;
use gscore_guitar::BlockSettings;

/// One track send and its bus controls, independent of the playback engine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorSend {
    /// Which parallel effect receives the input.
    pub bus: Bus,
    /// Track send, from 0 to 127.
    pub amount: u8,
    /// Bus return fader, from 0 to 127.
    pub level: u8,
    /// Whether to silence the return.
    pub muted: bool,
    /// The bus's single block.
    pub block: BlockSettings,
}

impl Monitor {
    /// Replace the effect with a new specification, or pass None to update just
    /// its controls and keep the current tail. A full queue can be retried.
    pub fn set_bus(&self, send: MonitorSend, spec: Option<ChainSpec>) -> Result<(), String> {
        self.requests
            .try_send(Request::Bus(send, spec))
            .map_err(|_| "The monitor is not keeping up.".to_owned())
    }
}

impl MonitorSend {
    fn knobs(self) -> ChainKnobs {
        let mut knobs = ChainKnobs::default();
        if let Some(first) = knobs.settings.first_mut() {
            *first = self.block;
        }
        knobs
    }
}

pub(super) struct BusUpdate {
    send: MonitorSend,
    replacement: Option<Option<Box<Chain>>>,
    rate: u32,
    gain: f32,
}

impl BusUpdate {
    pub(super) fn prepare(send: MonitorSend, spec: Option<ChainSpec>, rate: u32) -> Self {
        let replacement = spec.map(|spec| prepare_chain(&spec, &send.knobs(), rate));
        Self {
            send,
            replacement,
            rate,
            gain: send.bus.return_gain(send.level, send.muted),
        }
    }

    pub(super) fn install(self, returns: &mut [Return; 3]) -> Option<Box<Chain>> {
        let Some(bus) = returns.iter_mut().find(|r| r.bus == self.send.bus) else {
            return self.replacement.flatten();
        };
        // A fully wet room can still be in pre-delay when a send closes.
        // Chain::ringing only knows about samples that have already come out.
        if bus.amount > 0.0 && self.send.amount == 0 {
            bus.hold = self.rate / 2;
        }
        bus.amount = f32::from(self.send.amount.min(127)) / 127.0;
        bus.gain = self.gain;
        if let Some(chain) = self.replacement {
            return std::mem::replace(&mut bus.chain, chain);
        }
        if let Some(chain) = &mut bus.chain {
            chain.set_settings(&self.send.knobs().settings);
        }
        None
    }
}

pub(super) struct Return {
    bus: Bus,
    chain: Option<Box<Chain>>,
    amount: f32,
    hold: u32,
    gain: f32,
}

impl Return {
    pub(super) fn chain(&mut self) -> Option<&mut Chain> {
        self.chain.as_deref_mut()
    }

    pub(super) fn new(bus: Bus) -> Self {
        Self {
            bus,
            chain: None,
            amount: 0.0,
            hold: 0,
            gain: 0.0,
        }
    }
}

pub(super) fn mix(
    returns: &mut [Return; 3],
    left: &mut [f32; BLOCK],
    right: &mut [f32; BLOCK],
    tap: Option<&mut gscore_guitar::SendTap>,
    delay: &mut crate::compensation::Delay,
) {
    let dry = (*left, *right);
    let mut source = dry;
    let mut levels = [None; 3];
    if let Some(tap) = tap {
        let latency = tap.latency as usize;
        let amounts = tap.levels;
        let (l, r) = tap.samples();
        if l.len() == BLOCK && r.len() == BLOCK {
            if latency > 0 {
                delay.process(l, r, latency);
            }
            source.0.copy_from_slice(l);
            source.1.copy_from_slice(r);
            levels = amounts;
        }
    }
    for (bus, level) in returns.iter_mut().zip(levels) {
        let dry = if level.is_some() { &source } else { &dry };
        let Some(chain) = &mut bus.chain else {
            continue;
        };
        if bus.amount == 0.0 && bus.hold == 0 && !chain.ringing() {
            continue;
        }
        bus.hold = bus.hold.saturating_sub(BLOCK as u32);
        let mut l = [0.0; BLOCK];
        let mut r = [0.0; BLOCK];
        match bus.bus {
            Bus::Compressor => {
                l = dry.0.map(|x| x * bus.amount);
                r = dry.1.map(|x| x * bus.amount);
                chain.process_stereo(&mut l, &mut r);
            }
            Bus::Reverb | Bus::Chorus => {
                let mut mono = [0.0; BLOCK];
                for (out, (a, b)) in mono.iter_mut().zip(dry.0.iter().zip(&dry.1)) {
                    *out = (a + b) * 0.5 * bus.amount;
                }
                chain.process(&mono, &mut l, &mut r);
            }
        }
        for (out, wet) in left
            .iter_mut()
            .chain(right.iter_mut())
            .zip(l.iter().chain(&r))
        {
            if wet.is_finite() {
                *out += wet * bus.gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_monitor_taps_only_the_overridden_bus_before_the_output_level() {
        let mut returns = Bus::ALL.map(Return::new);
        for bus in &mut returns {
            bus.chain = Some(Box::new(
                ChainSpec::default()
                    .prepare(48_000)
                    .instance(&ChainKnobs::default().settings, 0.0),
            ));
            bus.amount = 1.0;
            bus.gain = 1.0;
        }
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(gscore_guitar::BlockKind::Sends);
        let mut settings = ChainKnobs::default().settings;
        settings[0].sends = [Some(127), None, None];
        let mut chain = spec.prepare(48_000).instance(&settings, -6.0);
        let mut left = [0.25; BLOCK];
        let mut right = left;
        chain.process_stereo(&mut left, &mut right);
        let expected = 0.25 + 3.0 * left[0];
        mix(
            &mut returns,
            &mut left,
            &mut right,
            chain.send_tap(),
            &mut crate::compensation::Delay::default(),
        );
        assert!((left[0] - expected).abs() < 1e-6);
        assert_eq!(left, right);
    }

    #[test]
    fn parallel_sends_take_the_same_dry_signal_and_keep_the_compressor_stereo() {
        let mut buses = Bus::ALL.map(Return::new);
        // Unity chains isolate the routing from the effects themselves.
        for bus in &mut buses {
            bus.chain = Some(Box::new(
                ChainSpec::default()
                    .prepare(48_000)
                    .instance(&ChainKnobs::default().settings, 0.0),
            ));
            bus.amount = 0.5;
            bus.gain = 1.0;
        }
        let mut left = [0.25; BLOCK];
        let mut right = [0.0; BLOCK];
        mix(
            &mut buses,
            &mut left,
            &mut right,
            None,
            &mut crate::compensation::Delay::default(),
        );
        // Two mono returns of 0.0625 per side, plus 0.125 on the left only.
        assert_eq!(left, [0.5; BLOCK]);
        assert_eq!(right, [0.125; BLOCK]);
    }
}
