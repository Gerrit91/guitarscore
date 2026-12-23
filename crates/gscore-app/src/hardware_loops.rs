//! Where the hardware loops of Send blocks (M32) leave and enter this computer's interface.
//! Local settings: a song carries only the loop's id.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The loops of all songs, by [`crate::chain_settings::ExternalSend::id`].
pub type HardwareLoops = BTreeMap<String, LoopChannelSettings>;

/// Loops kept: far more than anybody patches, and a bound for a damaged file.
const MOST: usize = 512;

/// One loop's channels, from 1: one for mono, two for left and right, none until chosen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LoopChannelSettings {
    /// The interface they were chosen on (its output's id).
    pub device: Option<String>,
    pub send: Vec<u16>,
    pub back: Vec<u16>,
    /// How long the sound takes out of the interface, through the effect and back, in
    /// milliseconds: measured or set by hand, 0 until then.
    pub delay_ms: f32,
    /// The sample rate the delay was set at, if it was known.
    pub delay_rate: Option<u32>,
}

/// The longest delay to set, in milliseconds.
pub(crate) const MAX_DELAY_MS: f32 = 250.0;

/// How the loop of a Send block does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LoopState {
    /// It starts with the next playback.
    #[default]
    Waiting,
    Running,
    /// Channels are not chosen yet.
    Incomplete,
    /// Another track (by index) uses the channels.
    Taken(usize),
    /// So many loops play already.
    Full(usize),
    /// The song plays, but the input delivers nothing.
    NothingBack,
    Problem(String),
}

/// What the editor of a Send block shows of its loop.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoopView {
    pub state: LoopState,
    pub measuring: bool,
    /// Why the last measurement found nothing.
    pub failed: Option<String>,
    /// The rate the interface runs at.
    pub rate: Option<u32>,
}

/// Makes loaded values safe: channels that can exist, and never the main mix as a send.
pub(crate) fn sanitize(loops: &mut HardwareLoops) {
    loops.retain(|id, _| !id.is_empty() && id.len() <= 64);
    while loops.len() > MOST {
        loops.pop_last();
    }
    for channels in loops.values_mut() {
        let usable = |list: &[u16], first: u16| {
            list.len() <= 2
                && list.iter().all(|c| (first..=64).contains(c))
                && (list.len() < 2 || list.first() != list.last())
        };
        if !usable(&channels.send, 3) {
            channels.send.clear();
        }
        if !usable(&channels.back, 1) {
            channels.back.clear();
        }
        channels.delay_ms = if channels.delay_ms.is_finite() {
            channels.delay_ms.clamp(0.0, MAX_DELAY_MS)
        } else {
            0.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_never_sends_to_the_main_outputs() {
        let entry = |send: &[u16], back: &[u16]| LoopChannelSettings {
            device: None,
            send: send.to_vec(),
            back: back.to_vec(),
            ..LoopChannelSettings::default()
        };
        let mut loops: HardwareLoops = [
            ("good".to_owned(), entry(&[3, 4], &[2])),
            ("main".to_owned(), entry(&[1], &[1, 1])),
            ("odd".to_owned(), entry(&[3, 4, 5], &[0])),
            (String::new(), entry(&[3], &[1])),
        ]
        .into();
        sanitize(&mut loops);
        assert_eq!(loops.len(), 3);
        assert_eq!(loops["good"], entry(&[3, 4], &[2]));
        assert_eq!(loops["main"], entry(&[], &[]));
        assert_eq!(loops["odd"], entry(&[], &[]));
    }

    #[test]
    fn a_damaged_delay_becomes_one_that_can_be() {
        for (loaded, usable) in [
            (70.6, 70.6),
            (-3.0, 0.0),
            (1e9, MAX_DELAY_MS),
            (f32::NAN, 0.0),
        ] {
            let entry = LoopChannelSettings {
                delay_ms: loaded,
                ..LoopChannelSettings::default()
            };
            let mut loops: HardwareLoops = [("a".to_owned(), entry)].into();
            sanitize(&mut loops);
            assert_eq!(loops["a"].delay_ms, usable);
        }
    }
}
