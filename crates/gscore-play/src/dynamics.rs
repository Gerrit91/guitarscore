//! How loud a track's dynamics make it after its tone. A dynamic sets how hard the strings
//! are struck, but an amp or a compressor evens most of that out (measured on the built-in
//! tones: mf to f was 2 dB on a clean guitar, 0.2 dB on a distorted one), so the modelled
//! strings also get a level that follows the dynamics and hairpins behind their tone.

use crate::line::STEP;
use crate::performance::PerformanceLevelChange;

/// The level of a dynamic that changes nothing (mezzo-forte).
pub const NEUTRAL_LEVEL: u8 = 64;
/// How many levels are one decibel.
const LEVELS_PER_DB: f64 = 4.0;
/// How much louder each dynamic is than the one below it, behind the tone.
const DB_PER_DYNAMIC: f64 = 2.0;
/// The MIDI velocity of mezzo-forte, and the velocities from one dynamic to the next.
const NEUTRAL_VELOCITY: f64 = 79.0;
const VELOCITIES_PER_DYNAMIC: f64 = 16.0;

/// The gain in decibels of a level.
pub fn level_db(level: u8) -> f32 {
    (f32::from(level) - f32::from(NEUTRAL_LEVEL)) / LEVELS_PER_DB as f32
}

/// The level of notes written at `velocity`.
fn level(velocity: f64) -> u8 {
    let dynamics = (velocity - NEUTRAL_VELOCITY) / VELOCITIES_PER_DYNAMIC;
    let level = f64::from(NEUTRAL_LEVEL) + dynamics * DB_PER_DYNAMIC * LEVELS_PER_DB;
    level.round().clamp(0.0, 127.0) as u8
}

/// The notes of a voice struck together: when they sound and their written velocity where
/// they start and end (a hairpin moves it).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stretch {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) from: i32,
    pub(crate) to: i32,
}

impl Stretch {
    fn at(&self, tick: u64) -> f64 {
        let length = self.end.saturating_sub(self.start).max(1) as f64;
        let along = tick.saturating_sub(self.start) as f64 / length;
        f64::from(self.from) + f64::from(self.to.saturating_sub(self.from)) * along
    }
}

/// Where the level of a track that plays `stretches` changes. The loudest voice decides, and
/// a rest keeps the level, so what still rings does not jump. Empty where everything is
/// mezzo-forte.
pub(crate) fn level_changes(mut stretches: Vec<Stretch>) -> Vec<PerformanceLevelChange> {
    stretches.sort_by_key(|stretch| stretch.start);
    let mut ticks: Vec<u64> = Vec::with_capacity(stretches.len());
    for stretch in &stretches {
        ticks.extend([stretch.start, stretch.end]);
        if stretch.from != stretch.to {
            ticks.extend((stretch.start..stretch.end).step_by(STEP as usize));
        }
    }
    ticks.sort_unstable();
    ticks.dedup();
    let mut waiting = stretches.into_iter().peekable();
    let mut sounding: Vec<Stretch> = Vec::new();
    let mut current = NEUTRAL_LEVEL;
    let mut changes = Vec::new();
    for tick in ticks {
        sounding.retain(|stretch| stretch.end > tick);
        while let Some(stretch) = waiting.next_if(|stretch| stretch.start <= tick) {
            sounding.push(stretch);
        }
        let loudest = sounding.iter().map(|stretch| stretch.at(tick));
        let Some(loudest) = loudest.reduce(f64::max).map(level) else {
            continue;
        };
        if loudest != current {
            current = loudest;
            changes.push(PerformanceLevelChange {
                tick,
                level: loudest,
            });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stretch(start: u64, end: u64, from: i32, to: i32) -> Stretch {
        Stretch {
            start,
            end,
            from,
            to,
        }
    }

    fn changes(stretches: Vec<Stretch>) -> Vec<(u64, f32)> {
        let changes = level_changes(stretches).into_iter();
        changes
            .map(|change| (change.tick, level_db(change.level)))
            .collect()
    }

    #[test]
    fn each_dynamic_is_two_decibels_and_mezzo_forte_changes_nothing() {
        assert_eq!(changes(vec![stretch(0, 960, 79, 79)]), []);
        let written = vec![
            stretch(0, 960, 79, 79),
            stretch(960, 1920, 95, 95),
            // A rest keeps the forte.
            stretch(2880, 3840, 47, 47),
        ];
        assert_eq!(changes(written), [(960, 2.0), (2880, -4.0)]);
    }

    #[test]
    fn the_loudest_voice_decides_and_a_held_note_grows() {
        let voices = vec![stretch(0, 1920, 95, 95), stretch(960, 2880, 63, 63)];
        assert_eq!(changes(voices), [(0, 2.0), (1920, -2.0)]);
        let held = changes(vec![stretch(0, 960, 79, 95)]);
        assert!(held.len() > 4, "{held:?}");
        assert!(held.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1), "{held:?}");
    }
}
