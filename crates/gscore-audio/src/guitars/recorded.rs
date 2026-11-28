//! Recorded plucks in playback: which notes are struck with one, which one, and when.
//!
//! A picked note (not palm muted, dead or a harmonic) on strings whose model plucks with
//! recorded plucks ([`gscore_guitar::StringModel::pluck`]) takes the nearest pluck of its
//! instrument's set. Its pluck starts [`PRE_SECONDS`] before the note (the pick or finger
//! loading the string), so a look-ahead starts it early and the note itself is then left
//! alone. The sets are loaded with the engine, at its rate; nothing here allocates.

use gscore_guitar::{
    AirDirection, GuitarModel, PRE_SECONDS, PluckBank, PluckSet, RecordedPluck, StringModel,
    StrokeAir, frequency,
};
use gscore_play::StrokeDirection;
use std::sync::Arc;

use gscore_play::{Attack, Performance, PlayedNote};

/// How many notes may wait started early at once (a few dozen notes fit in the look-ahead
/// even in a fast chord passage; one more simply starts on time).
const EARLY: usize = 64;
/// The acoustic's lift on every recorded pluck, and the extra on a strummed note, dB (see
/// [`Recorded::lift`]).
const STEEL_LIFT: f32 = 3.0;
const STEEL_STROKE_LIFT: f32 = 6.0;
/// How loud a stroke's air is against the recording's balance with its strings: the
/// strummed strings play louder than they were recorded (their lift), so does their air.
const AIR_GAIN: f32 = 2.5;

/// The recorded plucks of one engine and the notes started early.
pub(super) struct Recorded {
    banks: [Option<Arc<PluckBank>>; PluckSet::ALL.len()],
    /// The acoustic's stroke air, and the next clip of each direction.
    air: Option<Arc<StrokeAir>>,
    turns: [usize; 2],
    /// The next entry of the performance's `by_start` the look-ahead looks at.
    pub(super) ahead: usize,
    /// The `by_start` entries started early that the cursor has not reached yet.
    early: [usize; EARLY],
    early_len: usize,
}

impl Recorded {
    /// The sets at `sample_rate` (made once, with the engine: this allocates).
    pub(super) fn new(sample_rate: u32) -> Self {
        Recorded {
            banks: PluckSet::ALL.map(|set| PluckBank::shared(set, sample_rate)),
            air: StrokeAir::shared(sample_rate),
            turns: [0; 2],
            ahead: 0,
            early: [0; EARLY],
            early_len: 0,
        }
    }

    /// Forgets the notes started early (after a seek, stop or new sequence); the look-ahead
    /// goes on from `cursor`.
    pub(super) fn resync(&mut self, cursor: usize) {
        self.ahead = cursor;
        self.early_len = 0;
    }

    /// The pluck `note` is struck with on strings of `model` (an `instrument`), its
    /// amplitude and its speed, if it takes a recorded one.
    pub(super) fn pluck_for(
        &self,
        model: &StringModel,
        instrument: GuitarModel,
        note: &PlayedNote,
    ) -> Option<(&RecordedPluck, f32, f32)> {
        if note.attack != Attack::Picked || note.palm_mute || note.dead || note.harmonic.is_some() {
            return None;
        }
        let set = model.pluck.set(instrument)?;
        let bank = self
            .banks
            .get(PluckSet::ALL.iter().position(|each| *each == set)?)?
            .as_ref()?;
        let fret = note.fret?;
        let open = frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2();
        bank.choose(open, fret, f32::from(note.velocity.min(127)) / 127.0)
    }

    /// How much `note`'s recorded pluck on an `instrument` has its highs lifted, dB (see
    /// [`gscore_guitar::StringVoice::pluck_recorded_onset`]). On the acoustic: a little on
    /// every note, more on a strummed one. Measured on the owner's acoustic (2026-11-28):
    /// played back as recorded, single notes came out about 4 dB short above 2.5 kHz
    /// against its pickup, strummed chords 8-9 dB short against their body (strumming
    /// puts more into the strings than an aimed note: the pick is not held back, and it
    /// leaves each string brighter). The extra energy is the acoustic's: its tones run
    /// through a compressor.
    pub(super) fn lift(instrument: GuitarModel, note: &PlayedNote) -> f32 {
        match instrument {
            GuitarModel::Steel => STEEL_LIFT + if note.brushed { STEEL_STROKE_LIFT } else { 0.0 },
            GuitarModel::Nylon | GuitarModel::Electric | GuitarModel::Bass => 0.0,
        }
    }

    /// The air of a stroke going `direction` at `velocity` (1-127), and its gain: the next
    /// clip of that direction (taken in turn).
    pub(super) fn air_for(
        &mut self,
        direction: StrokeDirection,
        velocity: u8,
    ) -> Option<(&[f32], f32)> {
        let (direction, turn) = match direction {
            StrokeDirection::Down => (AirDirection::Down, 0),
            StrokeDirection::Up => (AirDirection::Up, 1),
        };
        let at = self.turns.get_mut(turn)?;
        let index = *at;
        *at = at.wrapping_add(1);
        let (samples, recorded) = self.air.as_deref()?.choose(direction, index)?;
        let velocity = f32::from(velocity.min(127)) / 127.0;
        Some((samples, AIR_GAIN * velocity / recorded.max(0.01)))
    }

    /// Whether another note can be started early.
    pub(super) fn has_room(&self) -> bool {
        self.early_len < EARLY
    }

    /// Remembers that the `by_start` entry `position` was started early.
    pub(super) fn remember(&mut self, position: usize) {
        if let Some(slot) = self.early.get_mut(self.early_len) {
            *slot = position;
            self.early_len = self.early_len.saturating_add(1);
        }
    }

    /// Whether the `by_start` entry `position` was started early (it is forgotten then).
    pub(super) fn started_early(&mut self, position: usize) -> bool {
        let waiting = self.early.get(..self.early_len).unwrap_or_default();
        let Some(found) = waiting.iter().position(|each| *each == position) else {
            return false;
        };
        let last = self.early_len.saturating_sub(1);
        self.early.swap(found, last);
        self.early_len = last;
        true
    }
}

/// The tick [`PRE_SECONDS`] after `tick`: notes starting by then start their recorded
/// pluck now.
pub(super) fn ahead_of(performance: &Performance, tick: u64) -> u64 {
    let tempo = &performance.tempo;
    let micros = (PRE_SECONDS * 1_000_000.0) as u64;
    tempo.tick_at(tempo.micros_at(tick).saturating_add(micros))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_strummed_acoustic_note_is_lifted_most() {
        let note = PlayedNote {
            track: 0,
            string: 4,
            fret: Some(0),
            key: 50,
            velocity: 79,
            start: 0,
            end: 960,
            onset: 0,
            attack: Attack::Picked,
            stroke: None,
            palm_mute: false,
            dead: false,
            harmonic: None,
            let_ring: false,
            damped: false,
            grace: false,
            brushed: false,
            pitch: None,
            fade: None,
        };
        let strummed = PlayedNote {
            stroke: Some(StrokeDirection::Down),
            brushed: true,
            ..note
        };
        // A pick stroke's direction on a single note is no strum.
        let picked_down = PlayedNote {
            stroke: Some(StrokeDirection::Down),
            ..note
        };
        let single = Recorded::lift(GuitarModel::Steel, &note);
        assert!(single > 0.0);
        assert!((Recorded::lift(GuitarModel::Steel, &picked_down) - single).abs() < 1e-6);
        assert!(Recorded::lift(GuitarModel::Steel, &strummed) > single + 3.0);
        // The bass's and the electric's plucks play as recorded.
        for instrument in [GuitarModel::Electric, GuitarModel::Bass] {
            assert!(Recorded::lift(instrument, &strummed).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn notes_started_early_are_remembered_until_reached() {
        let mut recorded = Recorded {
            banks: Default::default(),
            air: None,
            turns: [0; 2],
            ahead: 0,
            early: [0; EARLY],
            early_len: 0,
        };
        recorded.remember(4);
        recorded.remember(7);
        assert!(!recorded.started_early(5));
        assert!(recorded.started_early(7));
        assert!(!recorded.started_early(7), "forgotten once reached");
        assert!(recorded.started_early(4));
        for position in 0..EARLY {
            recorded.remember(position);
        }
        assert!(!recorded.has_room());
        recorded.resync(10);
        assert!(recorded.has_room() && recorded.ahead == 10);
    }
}
