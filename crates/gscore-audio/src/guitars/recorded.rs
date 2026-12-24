//! Recorded plucks in playback: which notes are struck with one, which one, and when.
//!
//! A picked note (not dead or a harmonic) on strings whose model plucks with recorded
//! plucks ([`gscore_guitar::StringModel::pluck`]) takes the nearest pluck of its
//! instrument's set. Its pluck starts [`PRE_SECONDS`] before the note (the pick or finger
//! loading the string), so a look-ahead starts it early and the note itself is then left
//! alone. A palm mute on an acoustic takes the recorded pluck too, with the palm's damping;
//! on the electric it takes the recorded palm mutes, light and heavy blended by the
//! palm-mute knob ([`Recorded::palm_plucks`]). The sets are loaded with the engine, at its
//! rate; nothing here allocates.

use gscore_guitar::{
    AirKind, GuitarModel, PRE_SECONDS, Pickup, PluckBank, PluckColour, PluckSet, RecordedPluck,
    StringModel, StrokeAir, frequency,
};
use gscore_play::StrokeDirection;
use std::sync::Arc;

use gscore_play::{Attack, Performance, PlayedNote};

use crate::transport::Place;

/// How many notes may wait started early at once (a few dozen notes fit in the look-ahead
/// even in a fast chord passage; one more simply starts on time).
const EARLY: usize = 64;
/// The acoustic's lift on every recorded pluck, and the extra on a strummed note, dB (see
/// [`Recorded::colour`]).
const STEEL_LIFT: f32 = 6.0;
const STEEL_STROKE_LIFT: f32 = 2.0;
/// The acoustic's presence (see [`Recorded::colour`]), dB.
const STEEL_PRESENCE: f32 = -6.0;
/// How loud a stroke's air is against the recording's balance with its strings: the
/// strummed strings play louder than they were recorded (their lift), so does their air.
const AIR_GAIN: f32 = 2.5;
/// A smaller stroke makes less air: measured on the reference strums, a four-string D
/// stroke's 2.8 dB under a six-string G's, its energy about as the strings' count to the
/// power 1.5 (so its amplitude to this power).
const AIR_STRINGS_POWER: f32 = 0.75;
/// How many notes struck together make a strum even without a brush stroke written. Three
/// are a fingerpicked pinch (thumb and two fingers), not a pick sweeping the strings: as a
/// strum each played the stroke's recorded pick noise, a "shh" on every pinch of a
/// fingerpicked intro (2026-11-29).
pub(super) const STRUM_NOTES: usize = 4;

/// The recorded plucks of one engine and the notes started early.
pub(super) struct Recorded {
    banks: [Option<Arc<PluckBank>>; PluckSet::ALL.len()],
    /// The acoustic's stroke air, and the next clip of each direction.
    air: Option<Arc<StrokeAir>>,
    turns: [usize; 2],
    /// The next entry of the performance's `by_start` the look-ahead looks at.
    pub(super) ahead: usize,
    /// The same for the next pass of the loop, near its end.
    pub(super) wrapped: Option<usize>,
    /// The `by_start` entries started early that the cursor has not reached yet, and
    /// whether that was for the loop's next pass.
    early: [(usize, bool); EARLY],
    early_len: usize,
}

/// Loads every recorded pluck set and the stroke air at `sample_rate` into their shared
/// caches: an engine made afterwards at that rate starts at once. The browser's worklet
/// does this while its loading screen shows. `progress` is told how far it is (0 to 1)
/// and what it does now, before each step, and (1, "") at the end.
pub(crate) fn prepare(sample_rate: u32, mut progress: impl FnMut(f32, &str)) {
    let sets = PluckSet::ALL.len();
    let steps = (sets + 1) as f32;
    for (done, set) in PluckSet::ALL.into_iter().enumerate() {
        progress(done as f32 / steps, "Loading plucks…");
        let _ = PluckBank::shared(set, sample_rate);
    }
    progress(sets as f32 / steps, "Loading strum noises…");
    let _ = StrokeAir::shared(sample_rate);
    progress(1.0, "");
}

impl Recorded {
    /// The sets at `sample_rate` (made once, with the engine: this allocates).
    pub(super) fn new(sample_rate: u32) -> Self {
        Recorded {
            banks: PluckSet::ALL.map(|set| PluckBank::shared(set, sample_rate)),
            air: StrokeAir::shared(sample_rate),
            turns: [0; 2],
            ahead: 0,
            wrapped: None,
            early: [(0, false); EARLY],
            early_len: 0,
        }
    }

    /// Forgets the notes started early (after a seek, stop or new sequence); the look-ahead
    /// goes on from `cursor`.
    pub(super) fn resync(&mut self, cursor: usize) {
        self.ahead = cursor;
        self.wrapped = None;
        self.early_len = 0;
    }

    /// The loop starts over: what was started for its next pass is this one's now.
    pub(super) fn wrap(&mut self) {
        self.ahead = self.wrapped.take().unwrap_or(0);
        self.keep(true);
        for (_, next_pass) in &mut self.early {
            *next_pass = false;
        }
    }

    /// Forgets what was started for a loop's next pass; whether there was any.
    pub(super) fn forget_wrapped(&mut self) -> bool {
        self.wrapped = None;
        let before = self.early_len;
        self.keep(false);
        self.early_len != before
    }

    /// Keeps only the notes started for the next pass, or only the others.
    fn keep(&mut self, wanted: bool) {
        let mut kept = 0_usize;
        for at in 0..self.early_len {
            if self.early.get(at).is_some_and(|&(_, next)| next == wanted) {
                self.early.swap(kept, at);
                kept = kept.saturating_add(1);
            }
        }
        self.early_len = kept;
    }

    /// The pluck `note` is struck with on strings of `model` (an `instrument`), its
    /// amplitude, its speed and its tone ([`gscore_guitar::PluckColour::tone`]), if it
    /// takes a recorded one.
    ///
    /// A strummed note (`strum`: the how-manyth strummed pluck this is) takes the strong
    /// plucks by turns (see [`PluckBank::choose_strong`]).
    pub(super) fn pluck_for(
        &self,
        model: &StringModel,
        instrument: GuitarModel,
        note: &PlayedNote,
        strum: Option<usize>,
    ) -> Option<(&RecordedPluck, f32, f32, f32)> {
        // A magnetic pickup's dead notes keep their fitted computed strike; on a string
        // heard at the bridge that strike is a near full-scale click, so the acoustic's take
        // the recorded pluck with the hand's damping.
        if note.attack != Attack::Picked
            || note.harmonic.is_some()
            || (note.dead && model.pickup != Pickup::None)
        {
            return None;
        }
        let set = model.pluck.set(instrument)?;
        let fret = note.fret?;
        let open = frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2();
        let velocity = f32::from(note.velocity.min(127)) / 127.0;
        // A magnetic pickup's palm mutes take the set's recorded palm mutes (see
        // [`Recorded::palm_plucks`]), or its computed strike where it has none.
        if note.palm_mute && model.pickup != Pickup::None {
            return None;
        }
        let bank = self.bank(set)?;
        let (pluck, amplitude, speed) = match strum {
            Some(turn) => bank.choose_strong(open, fret, velocity, turn),
            None => bank.choose(open, fret, velocity),
        }?;
        // Evened along the fretboard: a take borrowed for another fret as bright as that
        // fret should be (see [`PluckBank::tone`]).
        let tone = bank.tone(bank.fret_for(open, fret, velocity), velocity, pluck, speed);
        Some((pluck, amplitude, speed, tone))
    }

    /// The two takes a palm-muted `note` on a magnetic pickup's strings plays, the set's
    /// light and heavy palm mute, each with its amplitude, and their speed: blended as the
    /// string model's palm-mute knob says (light at its light end, heavy at its heavy end;
    /// the two do not cancel each other, measured within 2 dB on every string). `None`
    /// where the set has no recorded palm mutes: the computed strike plays.
    /// (2026-12-10: the computed chugs were 7-11 dB weaker than the recorded ones on the
    /// low E, heard as "pathetic" on Modern Metal Rhythm.)
    pub(super) fn palm_plucks(
        &self,
        model: &StringModel,
        instrument: GuitarModel,
        note: &PlayedNote,
    ) -> Option<([(&RecordedPluck, f32); 2], f32)> {
        if note.attack != Attack::Picked
            || note.harmonic.is_some()
            || note.dead
            || !note.palm_mute
            || model.pickup == Pickup::None
        {
            return None;
        }
        let (light, heavy) = model.pluck.set(instrument)?.palm()?;
        let fret = note.fret?;
        let open = frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2();
        let velocity = f32::from(note.velocity.min(127)) / 127.0;
        let (light, light_amplitude, speed) = self.bank(light)?.choose(open, fret, velocity)?;
        let (heavy, heavy_amplitude, _) = self.bank(heavy)?.choose(open, fret, velocity)?;
        let weight = if model.palm_mute.is_finite() {
            model.palm_mute.clamp(0.0, 1.0)
        } else {
            0.5
        };
        Some((
            [
                (light, light_amplitude * (1.0 - weight)),
                (heavy, heavy_amplitude * weight),
            ],
            speed,
        ))
    }

    /// The pluck a note played live (a monitored MIDI input) is struck with: its fret is
    /// not known, so it counts as an open string at its own pitch, as the strings play it.
    /// So a live note sounds as the variant does in the song (2026-11-29: a variant sounds
    /// the same throughout).
    pub(super) fn live_pluck(
        &self,
        model: &StringModel,
        instrument: GuitarModel,
        key: u8,
        velocity: u8,
    ) -> Option<(&RecordedPluck, f32, f32)> {
        let set = model.pluck.set(instrument)?;
        self.bank(set)?
            .choose(frequency(key, 0.0), 0, f32::from(velocity.min(127)) / 127.0)
    }

    /// The loaded `set`, if it read.
    fn bank(&self, set: PluckSet) -> Option<&PluckBank> {
        self.banks
            .get(PluckSet::ALL.iter().position(|each| *each == set)?)?
            .as_deref()
    }

    /// How a recorded pluck on an `instrument` is coloured (see
    /// [`gscore_guitar::PluckColour`]). On the acoustic, fitted to the reference microphone
    /// (2026-11-28): its top lifted on every note, a little more on a strummed one
    /// (strumming puts more into the strings than an aimed note: the pick is not held
    /// back, and it leaves each string brighter; the extra energy is the acoustic's, its
    /// tones run through a compressor), its presence around 4 kHz taken down (the
    /// recorded plucks through the measured body came out 6-9 dB strong there against the
    /// microphone, on single notes, chords and strums alike).
    pub(super) fn colour(instrument: GuitarModel, strummed: bool) -> PluckColour {
        match instrument {
            GuitarModel::Steel => PluckColour {
                lift: STEEL_LIFT + if strummed { STEEL_STROKE_LIFT } else { 0.0 },
                presence: STEEL_PRESENCE,
                tone: 0.0,
            },
            GuitarModel::Nylon | GuitarModel::Electric | GuitarModel::Bass => {
                PluckColour::default()
            }
        }
    }

    /// The air of a stroke going `direction` (down when none is written) over `strings`
    /// strings at `velocity` (1-127), and its gain: the next clip of that direction (taken
    /// in turn).
    pub(super) fn air_for(
        &mut self,
        direction: Option<StrokeDirection>,
        velocity: u8,
        strings: usize,
    ) -> Option<(&[f32], f32)> {
        let (direction, turn) = match direction {
            Some(StrokeDirection::Down) | None => (AirKind::Down, 0),
            Some(StrokeDirection::Up) => (AirKind::Up, 1),
        };
        let at = self.turns.get_mut(turn)?;
        let index = *at;
        *at = at.wrapping_add(1);
        let (samples, recorded) = self.air.as_deref()?.choose(direction, index)?;
        let velocity = f32::from(velocity.min(127)) / 127.0;
        let size = (strings.clamp(1, 6) as f32 / 6.0).powf(AIR_STRINGS_POWER);
        Some((samples, AIR_GAIN * size * velocity / recorded.max(0.01)))
    }

    /// Whether another note can be started early.
    pub(super) fn has_room(&self) -> bool {
        self.early_len < EARLY
    }

    /// Remembers that the `by_start` entry `position` was started early, for the loop's
    /// next pass or this one.
    pub(super) fn remember(&mut self, position: usize, next_pass: bool) {
        if let Some(slot) = self.early.get_mut(self.early_len) {
            *slot = (position, next_pass);
            self.early_len = self.early_len.saturating_add(1);
        }
    }

    /// Whether the `by_start` entry `position` was started early (it is forgotten then).
    pub(super) fn started_early(&mut self, position: usize) -> bool {
        let waiting = self.early.get(..self.early_len).unwrap_or_default();
        let Some(found) = waiting.iter().position(|each| *each == (position, false)) else {
            return false;
        };
        let last = self.early_len.saturating_sub(1);
        self.early.swap(found, last);
        self.early_len = last;
        true
    }
}

/// [`PRE_SECONDS`] in microseconds.
pub(crate) const PRE_MICROS: u64 = (PRE_SECONDS * 1_000_000.0) as u64;

/// How far the look-ahead sees: notes starting by then start their recorded pluck now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ahead {
    /// `None`: before the song's start.
    pub(super) until: Option<u64>,
    /// Where a loop's next pass is seen up to, once its end is.
    pub(super) next_pass: Option<u64>,
}

impl Ahead {
    /// [`PRE_SECONDS`] from `place`, as fast as it plays.
    pub(super) fn of(performance: &Performance, place: Place) -> Self {
        let tempo = &performance.tempo;
        // To the nearest microsecond: the engine starts a block just then.
        let ahead = (PRE_MICROS as f64 * f64::from(place.speed)).round() as i64;
        let Ok(seen) = u64::try_from(place.micros.saturating_add(ahead)) else {
            return Ahead {
                until: None,
                next_pass: None,
            };
        };
        let until = tempo.tick_at(seen);
        let Some((start, end)) = place.looped.filter(|&(_, end)| until >= end) else {
            return Ahead {
                until: Some(until),
                next_pass: None,
            };
        };
        let past = seen.saturating_sub(tempo.micros_at(end));
        let next = tempo.tick_at(tempo.micros_at(start).saturating_add(past));
        let last = end.saturating_sub(1);
        Ahead {
            until: Some(last),
            next_pass: Some(next.min(last)),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// The browser's loading screen fills its bar and names the step from this: a step per
    /// set and one for the air, rising to the end, and an engine made afterwards finds
    /// every set ready.
    #[test]
    fn preparing_reports_a_step_per_set_and_fills_the_caches() {
        let rate = 22_050;
        let mut seen = Vec::new();
        let mut steps = Vec::new();
        prepare(rate, |fraction, step| {
            seen.push(fraction);
            steps.push(step.to_owned());
        });
        assert_eq!(seen.len(), PluckSet::ALL.len() + 2);
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{seen:?}");
        assert_eq!(seen.first().copied(), Some(0.0));
        assert_eq!(seen.last().copied(), Some(1.0));
        // Each step says what it does.
        assert_eq!(steps.first().map(String::as_str), Some("Loading plucks…"));
        assert!(
            steps.iter().rev().skip(1).all(|step| !step.is_empty()),
            "{steps:?}"
        );
        let recorded = Recorded::new(rate);
        for (set, bank) in PluckSet::ALL.iter().zip(&recorded.banks) {
            assert!(
                bank.as_ref()
                    .zip(PluckBank::shared(*set, rate))
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, &b)),
                "{set:?} was not taken from the cache"
            );
        }
    }

    /// The palm-mute knob blends the electric's light and heavy palm mutes: only the light
    /// take at its light end, only the heavy one at its heavy end, both between.
    #[test]
    fn the_palm_mute_knob_blends_the_light_and_heavy_takes() {
        let recorded = Recorded::new(48_000);
        let note = PlayedNote {
            track: 0,
            lane: 0,
            string: 6,
            fret: Some(0),
            key: 40,
            velocity: 79,
            start: 0,
            end: 960,
            onset: 0,
            attack: Attack::Picked,
            stroke: None,
            palm_mute: true,
            dead: false,
            harmonic: None,
            let_ring: false,
            damped: false,
            grace: false,
            brushed: false,
            pitch: None,
            fade: None,
        };
        let electric = GuitarModel::Electric;
        let at = |knob: f32| {
            let model = StringModel {
                palm_mute: knob,
                ..electric.strings()
            };
            let ([(_, light), (_, heavy)], speed) =
                recorded.palm_plucks(&model, electric, &note).unwrap();
            assert!((speed - 1.0).abs() < 1e-3, "the low E's own take");
            (light, heavy)
        };
        let (light, heavy) = at(0.0);
        assert!(light > 0.0 && heavy == 0.0, "{light} {heavy}");
        let (light, heavy) = at(1.0);
        assert!(light == 0.0 && heavy > 0.0, "{light} {heavy}");
        let (light, heavy) = at(0.5);
        assert!(light > 0.0 && heavy > 0.0, "{light} {heavy}");
        // Not palm-muted, on the computed strike, or a dead note: no palm takes.
        let model = electric.strings();
        let ringing = PlayedNote {
            palm_mute: false,
            ..note
        };
        assert!(recorded.palm_plucks(&model, electric, &ringing).is_none());
        let computed = StringModel {
            pluck: gscore_guitar::PluckStyle::Computed,
            ..model
        };
        assert!(recorded.palm_plucks(&computed, electric, &note).is_none());
        let dead = PlayedNote { dead: true, ..note };
        assert!(recorded.palm_plucks(&model, electric, &dead).is_none());
    }

    #[test]
    fn a_strummed_acoustic_note_is_lifted_most() {
        let single = Recorded::colour(GuitarModel::Steel, false);
        let strummed = Recorded::colour(GuitarModel::Steel, true);
        assert!(single.lift > 0.0 && single.presence < 0.0);
        assert!(strummed.lift > single.lift);
        // The bass's and the electric's plucks play as recorded.
        for instrument in [GuitarModel::Electric, GuitarModel::Bass] {
            assert_eq!(Recorded::colour(instrument, true), PluckColour::default());
        }
        // A strum takes the recorded pick noise of its size: a smaller stroke less of it.
        let mut recorded = Recorded::new(48_000);
        let six = recorded
            .air_for(Some(StrokeDirection::Down), 79, 6)
            .unwrap()
            .1;
        let four = recorded
            .air_for(Some(StrokeDirection::Down), 79, 4)
            .unwrap()
            .1;
        assert!(four < six && 20.0 * (six / four).log10() > 1.0);
    }

    #[test]
    fn notes_started_early_are_remembered_until_reached() {
        let mut recorded = Recorded {
            banks: Default::default(),
            air: None,
            turns: [0; 2],
            ahead: 0,
            wrapped: None,
            early: [(0, false); EARLY],
            early_len: 0,
        };
        recorded.remember(4, false);
        recorded.remember(7, false);
        assert!(!recorded.started_early(5));
        assert!(recorded.started_early(7));
        assert!(!recorded.started_early(7), "forgotten once reached");
        assert!(recorded.started_early(4));
        for position in 0..EARLY {
            recorded.remember(position, false);
        }
        assert!(!recorded.has_room());
        recorded.resync(10);
        assert!(recorded.has_room() && recorded.ahead == 10);
    }
}
