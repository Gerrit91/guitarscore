//! The modelled guitars inside the synth engine (M22): the tracks whose
//! [`TrackEngine`] is `Modelled` are played string by string from the sequence's
//! [`Performance`] by `gscore-guitar`'s string voices, mixed with the SoundFont's output.
//! The SoundFont still plays every other track (drums, keys, vocals), and the MIDI notes of
//! a modelled track are not sent to it.
//!
//! The voices are made once, with the engine: [`SLOTS`] tracks of [`STRINGS`] strings,
//! each long enough for the lowest bass note bent down. Nothing here allocates or waits,
//! so it runs in the audio callback; notes start at the block in which they are due, like
//! the SoundFont's MIDI events.

use std::sync::Arc;

use gscore_guitar::{
    Attack as StrikeKind, GuitarModel, Pluck, Release, StringModel, StringVoice, frequency,
};
use gscore_play::{Attack, Fade, Held, Performance, PlayedNote, Sequence, StringKind, TrackEngine};

use crate::chains::MAX_TONES;
use crate::note_cursor::NoteCursor;
use crate::synth::BLOCK;
use crate::transport::Place;

mod recorded;
pub(crate) use recorded::PRE_MICROS;

pub(crate) use recorded::prepare as prepare_recorded;

/// How many tracks the modelled strings play at once; further modelled tracks stay on
/// the SoundFont.
pub(crate) const SLOTS: usize = 16;
/// Strings per track (higher strings share voices, which a guitar never needs).
pub(crate) const STRINGS: usize = 8;
/// The lowest pitch a voice is made for, in Hz: below a five-string bass's low B (31 Hz)
/// with room to bend.
const LOWEST: f32 = 16.0;

/// One track's place in the modelled strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Slot {
    /// The track's index in the sequence (and its performance).
    track: usize,
    /// Which lane of the track it plays (an index of its performance track's lanes).
    lane: usize,
    /// The engine key of the lane: its own string model and chain.
    tone: usize,
    kind: StringKind,
}

impl Slot {
    /// Whether both are the same sound of the same track, wherever it is in its sequence.
    fn same(one: Option<Slot>, other: Option<Slot>) -> bool {
        one.map(|slot| (slot.tone, slot.kind)) == other.map(|slot| (slot.tone, slot.kind))
    }
}

/// Most performance tracks the mixer can play (each needs a strip).
const MAX_TRACKS: usize = 128;

/// The modelled guitars of one synth engine.
pub(crate) struct Guitars {
    voices: Vec<StringVoice>,
    /// The note each voice plays now, if any.
    playing: Vec<Option<PlayedNote>>,
    slots: [Option<Slot>; SLOTS],
    /// The modelled slots of each performance track, by its index, for the mixer.
    slots_by_track: [[(usize, usize); SLOTS]; MAX_TRACKS],
    slot_counts: [u8; MAX_TRACKS],
    /// How many lanes each performance track has (a sound change makes more than one).
    lane_totals: [u8; MAX_TRACKS],
    /// How each kind of string sounds (nylon, steel, electric, bass) on a track without a
    /// string model of its own.
    models: [StringModel; 4],
    /// Each track's own string model, by the song's track index (`None`: its kind's).
    track_models: Vec<Option<StringModel>>,
    /// The sequence the slots were set up for (by address; the transport owns it).
    sequence: usize,
    cursor: NoteCursor,
    /// Each slot's strings this block (mono), for the mixer.
    outputs: [[f32; BLOCK]; SLOTS],
    /// The recorded plucks, and the notes started early with one.
    recorded: recorded::Recorded,
    /// Whether each song track's chain plays the measured acoustic body (its strokes then
    /// bring their air, see `gscore_guitar::StrokeAir`), by the song's track index.
    air_tracks: Vec<bool>,
    /// The beat of each slot's last stroke that brought its air (a stroke's first string
    /// carries it).
    last_stroke: [Option<u64>; SLOTS],
    /// How many strummed plucks have been taken (they go through the strong plucks by
    /// turns).
    strums: usize,
    /// The performance tracks another engine sounds (a render split over cores): their
    /// notes are followed here, but their strings are not computed.
    elsewhere: [bool; MAX_TRACKS],
}

impl std::fmt::Debug for Guitars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Guitars")
            .field("slots", &self.slots)
            .field("cursor", &self.cursor)
            .finish_non_exhaustive()
    }
}

/// The place of `kind` in [`Guitars::models`].
fn kind_index(kind: StringKind) -> usize {
    match kind {
        StringKind::Nylon => 0,
        StringKind::Steel => 1,
        StringKind::Electric => 2,
        StringKind::Bass => 3,
    }
}

/// The preset of `kind`.
pub(crate) fn default_model(kind: StringKind) -> StringModel {
    model_of(kind).strings()
}

fn model_of(kind: StringKind) -> GuitarModel {
    match kind {
        StringKind::Nylon => GuitarModel::Nylon,
        StringKind::Steel => GuitarModel::Steel,
        StringKind::Electric => GuitarModel::Electric,
        StringKind::Bass => GuitarModel::Bass,
    }
}

fn strike_of(attack: Attack) -> StrikeKind {
    match attack {
        Attack::Picked => StrikeKind::Pick,
        Attack::Legato => StrikeKind::Legato,
        Attack::LeftHandTap | Attack::Tapped => StrikeKind::Tap,
        Attack::Slapped => StrikeKind::Slap,
        Attack::Popped => StrikeKind::Pop,
        Attack::Scrape => StrikeKind::Scrape,
    }
}

/// How many notes of its track start on the beat of the note at `position` of
/// `performance.by_start`, itself included (a stroke spreads them, within a beat).
fn chord_size(performance: &Performance, position: usize) -> usize {
    let Some(note) = performance
        .by_start
        .get(position)
        .and_then(|&index| performance.notes.get(index))
    else {
        return 0;
    };
    let near = |other: &PlayedNote| other.start.abs_diff(note.start) <= u64::from(gscore_play::PPQ);
    let same = |other: &PlayedNote| other.track == note.track && other.onset == note.onset;
    let notes = |positions: &mut dyn Iterator<Item = usize>| {
        positions
            .map_while(|at| {
                performance
                    .by_start
                    .get(at)
                    .and_then(|&index| performance.notes.get(index))
                    .filter(|other| near(other))
            })
            .filter(|other| same(other))
            .count()
    };
    let after = notes(&mut (position..performance.by_start.len()));
    let before = notes(&mut (0..position).rev());
    after.saturating_add(before)
}

/// How far a note has played, 0 to 1, at `tick`.
fn progress(note: &PlayedNote, tick: u64) -> f32 {
    let length = note.end.saturating_sub(note.start).max(1);
    (tick.saturating_sub(note.start) as f32 / length as f32).clamp(0.0, 1.0)
}

impl Guitars {
    /// The voices for an engine at `sample_rate`.
    pub(crate) fn new(sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        let model = GuitarModel::Electric.strings();
        let count = SLOTS.saturating_mul(STRINGS);
        Guitars {
            voices: (0..count)
                .map(|_| StringVoice::new(rate, LOWEST, model))
                .collect(),
            playing: vec![None; count],
            slots: [None; SLOTS],
            slots_by_track: [[(usize::MAX, usize::MAX); SLOTS]; MAX_TRACKS],
            slot_counts: [0; MAX_TRACKS],
            lane_totals: [0; MAX_TRACKS],
            models: [
                StringKind::Nylon,
                StringKind::Steel,
                StringKind::Electric,
                StringKind::Bass,
            ]
            .map(default_model),
            sequence: 0,
            cursor: NoteCursor::new(),
            outputs: [[0.0; BLOCK]; SLOTS],
            track_models: vec![None; MAX_TONES],
            recorded: recorded::Recorded::new(sample_rate),
            air_tracks: vec![false; MAX_TONES],
            last_stroke: [None; SLOTS],
            strums: 0,
            elsewhere: [false; MAX_TRACKS],
        }
    }

    /// Whether the chain of the song's track `track` plays the measured acoustic body
    /// (see `gscore_guitar::Chain::hears_air`).
    pub(crate) fn set_air(&mut self, track: usize, air: bool) {
        if let Some(slot) = self.air_tracks.get_mut(track) {
            *slot = air;
        }
    }

    /// Whether the modelled strings play `track` (an index of `sequence`'s tracks): then
    /// its MIDI notes must not reach the SoundFont.
    pub(crate) fn plays(&self, track: usize) -> bool {
        self.slots.iter().flatten().any(|slot| slot.track == track)
    }

    /// Whether the performance track `position` has more than one lane.
    pub(crate) fn separate_lanes(&self, position: usize) -> bool {
        self.lane_totals.get(position).copied().unwrap_or(0) > 1
    }

    /// The modelled slots of the performance track `position`, for the mixer.
    pub(crate) fn slots_of(&self, position: usize) -> &[(usize, usize)] {
        let count = usize::from(self.slot_counts.get(position).copied().unwrap_or(0));
        self.slots_by_track
            .get(position)
            .and_then(|slots| slots.get(..count))
            .unwrap_or_default()
    }

    /// The string model `slot`'s track plays with: its own, or its kind's.
    fn model_for(&self, slot: Slot) -> StringModel {
        self.track_models
            .get(slot.tone)
            .copied()
            .flatten()
            .unwrap_or_else(|| {
                self.models
                    .get(kind_index(slot.kind))
                    .copied()
                    .unwrap_or_else(|| default_model(slot.kind))
            })
    }

    /// Gives the voices of every slot that `matches` the model its track plays with now.
    fn refresh_models(&mut self, matches: impl Fn(Slot) -> bool) {
        for index in 0..SLOTS {
            let Some(slot) = self.slots.get(index).copied().flatten() else {
                continue;
            };
            if !matches(slot) {
                continue;
            }
            let model = self.model_for(slot);
            let first = index.saturating_mul(STRINGS);
            for voice in self
                .voices
                .get_mut(first..first.saturating_add(STRINGS))
                .unwrap_or_default()
            {
                voice.set_model(model);
            }
        }
    }

    /// Makes the strings of `kind` sound as `model` on the tracks without a model of their
    /// own, at once for those sounding.
    pub(crate) fn set_model(&mut self, kind: StringKind, model: StringModel) {
        if let Some(slot) = self.models.get_mut(kind_index(kind)) {
            *slot = model;
        }
        self.refresh_models(|slot| slot.kind == kind);
    }

    /// Gives `track` its own string model (`None`: its kind's again), at once.
    pub(crate) fn set_track_model(&mut self, track: usize, model: Option<StringModel>) {
        if let Some(slot) = self.track_models.get_mut(track) {
            *slot = model;
        }
        self.refresh_models(|slot| slot.tone == track);
    }

    /// Stops every string quickly (stop, pause, seek, a new sequence).
    pub(crate) fn silence(&mut self) {
        for voice in &mut self.voices {
            voice.silence();
        }
        self.playing.fill(None);
        self.cursor.silence();
        // Set the slots up again on the next block: a new sequence may live where a freed
        // one did.
        self.sequence = 0;
    }

    /// The loop `looped` starts over: its strings stop, except those whose recorded pluck
    /// already began for the next pass ([`Guitars::look_ahead`]).
    pub(crate) fn wrap(&mut self, looped: (u64, u64)) {
        let (start, end) = looped;
        let length = end.saturating_sub(start);
        for (voice, playing) in self.voices.iter_mut().zip(&mut self.playing) {
            *playing = playing
                .filter(|note| note.start >= end)
                .map(|note| note.earlier(length));
            if playing.is_none() {
                voice.silence();
            }
        }
        for stroke in self.last_stroke.iter_mut().flatten() {
            if *stroke >= end {
                *stroke = stroke.saturating_sub(length);
            }
        }
        self.recorded.wrap();
        self.cursor.wrap(start);
    }

    /// The loop `looped` was left: the plucks begun for its next pass stop.
    pub(crate) fn unloop(&mut self, looped: (u64, u64)) {
        self.recorded.wrapped = None;
        for (voice, playing) in self.voices.iter_mut().zip(&mut self.playing) {
            if playing.is_some_and(|note| note.start >= looped.1) {
                voice.silence();
                *playing = None;
            }
        }
    }

    /// Strikes the notes `held` at the position with the next block.
    pub(crate) fn restrike(&mut self, held: Held) {
        self.cursor.restrike(held);
    }

    /// Sets the slots up for `sequence` if it is not the one they are set up for. A track
    /// that was there keeps its slot and goes on sounding (another one was muted); the
    /// others take the free ones.
    pub(crate) fn follow(&mut self, sequence: &Arc<Sequence>) {
        let address = Arc::as_ptr(sequence) as usize;
        if address == self.sequence {
            return;
        }
        self.sequence = address;
        self.cursor.swap();
        let mut slots = [None; SLOTS];
        let modelled = sequence
            .performance
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(track, entry)| {
                entry
                    .lanes
                    .iter()
                    .enumerate()
                    .filter_map(move |(lane, sound)| match sound.engine {
                        TrackEngine::Modelled(kind) => Some(Slot {
                            track,
                            lane,
                            tone: sound.id,
                            kind,
                        }),
                        // A hardware synthesizer plays a MIDI-out track, a plugin a plugin
                        // track; the strings do not.
                        TrackEngine::SoundFont | TrackEngine::MidiOut | TrackEngine::Plugin => None,
                    })
            });
        // First those that stay, then the new ones.
        for slot in modelled.clone() {
            let before = self
                .slots
                .iter()
                .position(|old| Slot::same(*old, Some(slot)));
            if let Some(place) = before.and_then(|index| slots.get_mut(index)) {
                *place = Some(slot);
            }
        }
        for slot in modelled {
            if !slots.contains(&Some(slot))
                && let Some(place) = slots.iter_mut().find(|place| place.is_none())
            {
                *place = Some(slot);
            }
        }
        self.slot_counts = [0; MAX_TRACKS];
        self.lane_totals = [0; MAX_TRACKS];
        for (position, entry) in sequence.performance.tracks.iter().enumerate() {
            if let Some(total) = self.lane_totals.get_mut(position) {
                *total = u8::try_from(entry.lanes.len()).unwrap_or(u8::MAX);
            }
        }
        for index in 0..SLOTS {
            let Some(slot) = slots.get(index).copied().flatten() else {
                continue;
            };
            let count = usize::from(self.slot_counts.get(slot.track).copied().unwrap_or(0));
            if let Some(list) = self.slots_by_track.get_mut(slot.track)
                && let Some(place) = list.get_mut(count)
            {
                *place = (index, slot.tone);
                if let Some(total) = self.slot_counts.get_mut(slot.track) {
                    *total = u8::try_from(count.saturating_add(1)).unwrap_or(u8::MAX);
                }
            }
        }
        for (index, (old, new)) in self.slots.iter().zip(&slots).enumerate() {
            if Slot::same(*old, *new) {
                continue;
            }
            let model = new.map(|slot| self.model_for(slot));
            let first = index.saturating_mul(STRINGS);
            for string in first..first.saturating_add(STRINGS) {
                if let Some(voice) = self.voices.get_mut(string) {
                    voice.silence();
                    if let Some(model) = model {
                        voice.set_model(model);
                    }
                }
                if let Some(note) = self.playing.get_mut(string) {
                    *note = None;
                }
            }
        }
        self.slots = slots;
    }

    /// Computes only the strings of the performance tracks in `share` from now on; the
    /// others stay silent here.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn sound_only(&mut self, share: &[usize]) {
        for (track, elsewhere) in self.elsewhere.iter_mut().enumerate() {
            *elsewhere = !share.contains(&track);
        }
    }

    /// Starts and ends the notes due at `place` (while it plays), moves the pitches and
    /// fades, and renders `frames` (at most [`BLOCK`]) of each slot's strings, mono, for
    /// the mixer ([`crate::mixer::Strings`]).
    pub(crate) fn render(&mut self, sequence: Option<&Arc<Sequence>>, place: Place, frames: usize) {
        if let Some(sequence) = sequence
            && place.playing
        {
            self.advance(&sequence.performance, place);
        }
        let frames = frames.min(BLOCK);
        for (index, output) in self.outputs.iter_mut().enumerate() {
            let output = output.get_mut(..frames).unwrap_or_default();
            output.fill(0.0);
            let Some(slot) = self.slots.get(index).copied().flatten() else {
                continue;
            };
            if self.elsewhere.get(slot.track).copied().unwrap_or(false) {
                continue;
            }
            let first = index.saturating_mul(STRINGS);
            for voice in self
                .voices
                .get_mut(first..first.saturating_add(STRINGS))
                .unwrap_or_default()
            {
                voice.render(output);
            }
        }
    }

    /// Starts or ends a note played live on the string of a track the strings play (a
    /// monitored MIDI input). Allocates nothing: it runs in the audio callback.
    pub(crate) fn live(&mut self, note: gscore_play::LiveNote) {
        let Some(slot) = self
            .slots
            .iter()
            .position(|slot| slot.is_some_and(|slot| slot.track == note.track))
        else {
            return;
        };
        let string = usize::from(note.string.max(1).saturating_sub(1)) % STRINGS;
        let index = slot.saturating_mul(STRINGS).saturating_add(string);
        let Some(voice) = self.voices.get_mut(index) else {
            return;
        };
        if note.velocity > 0 {
            voice.set_level(1.0);
            // A live note's fret is not known: it counts as an open string.
            voice.set_open(0.0);
            // Struck as the song's notes are: with a recorded pluck where the strings take
            // them.
            let slot_kind = self
                .slots
                .get(slot)
                .copied()
                .flatten()
                .map(|slot| (self.model_for(slot), model_of(slot.kind)));
            if let Some((model, instrument)) = slot_kind
                && let Some((pluck, amplitude, speed)) =
                    self.recorded
                        .live_pluck(&model, instrument, note.key, note.velocity)
            {
                let colour = recorded::Recorded::colour(instrument, false);
                if let Some(voice) = self.voices.get_mut(index) {
                    voice.pluck_recorded_live(
                        frequency(note.key, 0.0),
                        amplitude,
                        speed,
                        pluck,
                        colour,
                    );
                }
                if let Some(playing) = self.playing.get_mut(index) {
                    *playing = None;
                }
                return;
            }
            let Some(voice) = self.voices.get_mut(index) else {
                return;
            };
            voice.pluck(Pluck {
                frequency: frequency(note.key, 0.0),
                velocity: f32::from(note.velocity.min(127)) / 127.0,
                attack: strike_of(Attack::Picked),
                palm_mute: false,
                dead: false,
                harmonic: false,
            });
        } else {
            voice.release(Release::Natural);
        }
        // The sequence's own note on that string is over.
        if let Some(playing) = self.playing.get_mut(index) {
            *playing = None;
        }
    }

    fn voice_index(&self, note: &PlayedNote) -> Option<usize> {
        let slot = self.slots.iter().position(|slot| {
            slot.is_some_and(|slot| slot.track == note.track && slot.lane == note.lane)
        })?;
        let string = usize::from(note.string.max(1).saturating_sub(1)) % STRINGS;
        Some(slot.saturating_mul(STRINGS).saturating_add(string))
    }

    /// Strikes `note` with its recorded pluck now (at `tick`, maybe before the note:
    /// the pluck starts early), if it takes one. Returns whether it did.
    /// `chord` is how many notes of its track start on its beat with it.
    fn start_recorded(&mut self, note: &PlayedNote, tick: u64, chord: usize) -> bool {
        let Some(index) = self.voice_index(note) else {
            return false;
        };
        let Some((slot_index, slot)) = self.slots.iter().enumerate().find_map(|(at, slot)| {
            slot.filter(|slot| slot.track == note.track && slot.lane == note.lane)
                .map(|s| (at, s))
        }) else {
            return false;
        };
        let model = self.model_for(slot);
        // Strummed: a brush stroke, or a chord struck at once without a stroke written (an
        // arpeggio rolls it slowly: no strum).
        let strummed = note.brushed || (note.stroke.is_none() && chord >= recorded::STRUM_NOTES);
        let strum = strummed.then_some(self.strums);
        if let Some((takes, speed)) = self.recorded.palm_plucks(&model, model_of(slot.kind), note) {
            let Some(voice) = self.voices.get_mut(index) else {
                return false;
            };
            voice.set_level(fade_level(note, tick));
            voice.set_open(note.fret.map_or(0.0, |fret| {
                frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2()
            }));
            voice.pluck_recorded_onset_palm_pair(
                frequency(note.key, 0.0),
                speed,
                takes,
                recorded::Recorded::colour(model_of(slot.kind), strummed),
            );
            return true;
        }
        let Some((pluck, amplitude, speed, tone)) =
            self.recorded
                .pluck_for(&model, model_of(slot.kind), note, strum)
        else {
            return false;
        };
        if strummed {
            self.strums = self.strums.wrapping_add(1);
        }
        let Some(voice) = self.voices.get_mut(index) else {
            return false;
        };
        voice.set_level(fade_level(note, tick));
        voice.set_open(note.fret.map_or(0.0, |fret| {
            frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2()
        }));
        // Lined up on where its attack was measured to be.
        let colour = gscore_guitar::PluckColour {
            tone,
            ..recorded::Recorded::colour(model_of(slot.kind), strummed)
        };
        if note.dead {
            voice.pluck_recorded_onset_dead(
                frequency(note.key, 0.0),
                amplitude,
                speed,
                pluck,
                colour,
            );
        } else if note.palm_mute {
            voice.pluck_recorded_onset_palm(
                frequency(note.key, 0.0),
                amplitude,
                speed,
                pluck,
                colour,
            );
        } else {
            voice.pluck_recorded_onset(frequency(note.key, 0.0), amplitude, speed, pluck, colour);
        }
        // On an acoustic heard through its measured body: a written brush stroke's first
        // string carries the stroke's recorded pick noise. A chord struck at once without a
        // brush is no sweep through the air; a single note plays none either (on a
        // fingerpicked part at mp and p its clip was heard as a rattling "shh" on every
        // note, most of the sound above 4 kHz, 2026-11-29; the strings' own overtones are the
        // air wanted).
        if note.brushed
            && model_of(slot.kind) == GuitarModel::Steel
            && self.air_tracks.get(slot.tone).copied().unwrap_or(false)
            && let Some(last) = self.last_stroke.get_mut(slot_index)
            && *last != Some(note.onset)
        {
            *last = Some(note.onset);
            if let Some((air, gain)) = self.recorded.air_for(note.stroke, note.velocity, chord) {
                voice.add_air(air, gain);
            }
        }
        // The pluck takes the string over at once: the pick touching it ends what it played.
        if let Some(playing) = self.playing.get_mut(index) {
            *playing = Some(*note);
        }
        true
    }

    /// Strikes `note`, the one at `position` of `performance.by_start`, on its string: with
    /// its recorded pluck if it takes one, else a computed one.
    fn strike(&mut self, performance: &Performance, position: usize, note: PlayedNote, tick: u64) {
        if self.start_recorded(&note, tick, chord_size(performance, position)) {
            return;
        }
        let Some(index) = self.voice_index(&note) else {
            return;
        };
        if let Some(voice) = self.voices.get_mut(index) {
            voice.set_level(fade_level(&note, tick));
            // The open string's pitch: the note's, less its fret.
            voice.set_open(note.fret.map_or(0.0, |fret| {
                frequency(note.key, 0.0) / (f32::from(fret) / 12.0).exp2()
            }));
            voice.pluck(Pluck {
                frequency: frequency(note.key, 0.0),
                velocity: f32::from(note.velocity.min(127)) / 127.0,
                attack: strike_of(note.attack),
                palm_mute: note.palm_mute,
                dead: note.dead,
                harmonic: note.harmonic.is_some(),
            });
        }
        if let Some(slot) = self.playing.get_mut(index) {
            *slot = Some(note);
        }
    }

    /// Whether the string of `note` plays it already: its recorded pluck starts early.
    fn started(&self, note: &PlayedNote) -> bool {
        let playing = self.voice_index(note).and_then(|at| self.playing.get(at));
        playing
            .copied()
            .flatten()
            .is_some_and(|playing| (playing.start, playing.key) == (note.start, note.key))
    }

    /// Strikes the notes `held` at `tick`.
    fn strike_held(&mut self, performance: &Performance, tick: u64, held: Held) {
        for position in 0..self.cursor.next() {
            let note = performance
                .by_start
                .get(position)
                .and_then(|&index| performance.notes.get(index))
                .filter(|note| note.struck_at(tick, held));
            if let Some(note) = note {
                self.strike(performance, position, note.restruck(), tick);
            }
        }
    }

    /// Recorded plucks start before their notes (the pick loading the string): the notes
    /// due within the look-ahead start theirs now. Behind a loop's end those are the ones
    /// at its start.
    fn look_ahead(&mut self, performance: &Performance, place: Place) {
        let ahead = recorded::Ahead::of(performance, place);
        let from = self.recorded.ahead.max(self.cursor.next());
        if let Some(until) = ahead.until {
            self.recorded.ahead = self.start_early(performance, place.tick, from, until, None);
        }
        if let (Some((start, end)), Some(until)) = (place.looped, ahead.next_pass) {
            let from = self.recorded.wrapped.unwrap_or_else(|| {
                performance.by_start.partition_point(|&index| {
                    let note = performance.notes.get(index);
                    note.is_some_and(|note| note.start < start)
                })
            });
            let reached =
                self.start_early(performance, place.tick, from, until, Some((start, end)));
            self.recorded.wrapped = Some(reached);
        }
    }

    /// Starts the recorded plucks of the notes from place `from` of `by_start` up to the
    /// tick `until`, of the next pass of the loop `next_pass` if given. Returns the place
    /// it came to.
    fn start_early(
        &mut self,
        performance: &Performance,
        tick: u64,
        from: usize,
        until: u64,
        next_pass: Option<(u64, u64)>,
    ) -> usize {
        let notes = |places: std::ops::Range<usize>| {
            let places = performance.by_start.get(places).unwrap_or_default();
            places
                .iter()
                .filter_map(|&index| performance.notes.get(index))
        };
        let mut place = from;
        while let Some(note) = notes(place..place.saturating_add(1)).next().copied() {
            if note.start > until {
                break;
            }
            // Not while an earlier note on its string is still to come: that one would
            // end the pluck before its note (the note then starts on time).
            let string = self.voice_index(&note);
            let on_string = |other: &PlayedNote| self.voice_index(other) == string;
            let due = self.cursor.next();
            let taken = match next_pass {
                None => notes(due..place).any(on_string),
                Some((start, end)) => {
                    notes(due..performance.by_start.len())
                        .take_while(|other| other.start < end)
                        .any(on_string)
                        || notes(0..place)
                            .rev()
                            .take_while(|other| other.start >= start)
                            .any(on_string)
                }
            };
            let length = next_pass.map_or(0, |(start, end)| end.saturating_sub(start));
            let note = note.later(length);
            if !taken && !self.started(&note) {
                let _ = self.start_recorded(&note, tick, chord_size(performance, place));
            }
            place = place.saturating_add(1);
        }
        place
    }

    fn advance(&mut self, performance: &Performance, place: Place) {
        let tick = place.tick;
        if place.waits() {
            if self.cursor.wait(performance, tick) {
                self.recorded.resync(self.cursor.next());
            }
            self.look_ahead(performance, place);
            return;
        }
        let found = self.cursor.find(performance, tick);
        if found.moved {
            self.recorded.resync(self.cursor.next());
        }
        if let Some(held) = found.restrike {
            self.strike_held(performance, tick, held);
        }
        // Notes that are over end first, so the next note on their string follows.
        for (voice, slot) in self.voices.iter_mut().zip(self.playing.iter_mut()) {
            if let Some(note) = slot
                && tick >= note.end
            {
                voice.release(if note.damped {
                    Release::Damped
                } else {
                    Release::Natural
                });
                *slot = None;
            }
        }
        while let Some((position, note)) = self.cursor.due(performance, tick) {
            // Its recorded pluck may have started already, ahead of it.
            if self.started(&note) {
                continue;
            }
            self.strike(performance, position, note, tick);
        }
        self.look_ahead(performance, place);
        // Bends, slides, vibrato and whammy follow the note's pitch shape; fades its level.
        for (index, (voice, note)) in self.voices.iter_mut().zip(&self.playing).enumerate() {
            let Some(note) = note else {
                continue;
            };
            if let Some(shape) = note.pitch {
                let cents = shape.cents_at(tick.saturating_sub(note.start)) as f32;
                let slot = self.slots.get(index / STRINGS).copied().flatten();
                if shape.slides_up() && slot.is_some_and(|slot| slot.kind == StringKind::Bass) {
                    voice.set_slide(cents);
                } else {
                    voice.set_bend(cents);
                }
            }
            if note.fade.is_some() {
                voice.set_level(fade_level(note, tick));
            }
        }
    }
}

impl crate::mixer::Strings for Guitars {
    fn separate_lanes(&self, position: usize) -> bool {
        self.separate_lanes(position)
    }

    fn slots_of(&self, position: usize) -> &[(usize, usize)] {
        self.slots_of(position)
    }

    fn output(&self, slot: usize) -> &[f32] {
        self.outputs.get(slot).map_or(&[], |output| &output[..])
    }
}

/// The level a note's fade has reached at `tick` (1 without a fade).
fn fade_level(note: &PlayedNote, tick: u64) -> f32 {
    let share = progress(note, tick);
    match note.fade {
        None => 1.0,
        Some(Fade::In) => share,
        Some(Fade::Out) => 1.0 - share,
        Some(Fade::Swell) => 1.0 - (2.0 * share - 1.0).abs(),
    }
}
