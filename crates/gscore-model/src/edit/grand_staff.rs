//! A track on two staves, as a piano is written: the notes below middle C go to a lower staff
//! of their own, and come back to the first one when the track is written on one staff again.
//!
//! Every note keeps its time, its length and its pitch. What is written at a beat once (text,
//! lyrics, chords, sound changes) stays on the first staff.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{
    Beat as GpBeat, BeatStatus, HarmonicType, Measure as GpMeasure, MeasureClef, Note as GpNote,
    Staff as GpStaff, Voice as GpVoice,
};

use super::bar_rests::is_bare_rest;
use super::beats::MAX_VOICES;
use super::measures::rests_for;
use super::strings::Place;
use super::voices::{Placed, assemble, has_music, part, placed, rest, with_beats};
use super::{Change, ChangeKind, track_mut};
use crate::duration::{Duration, NoteValue, TimeSignature};
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
use crate::song::Song;
use crate::views::NoteKind;

/// The lowest note that stays on the upper staff, as it is written: middle C.
const MIDDLE_C: i32 = 60;
/// The strings a keyboard's lower staff's notes are stored on, highest first: Guitar Pro has a
/// five-string bass there. The sixth keeps every string of the upper staff in its place.
const LOWER_STRINGS: [i8; 6] = [43, 38, 33, 28, 23, 18];

/// The staves of a track as they were, for undo.
#[derive(Debug, Clone)]
pub(super) struct StavesBefore {
    pub(super) measures: Vec<GpMeasure>,
    strings: Vec<(i8, i8)>,
    staves: Vec<GpStaff>,
    capo: i32,
    has_tuning: bool,
    tuning_label: Option<String>,
    /// Its type and its name.
    instrument: (Option<String>, Option<String>),
}

impl StavesBefore {
    pub(super) fn of(track: &gscore_gp::Track) -> Self {
        StavesBefore {
            measures: track.measures.clone(),
            strings: track.strings.clone(),
            staves: track.staves.clone(),
            capo: track.offset,
            has_tuning: track.has_tuning,
            tuning_label: track.tuning_label.clone(),
            instrument: (track.instrument_type.clone(), track.instrument_name.clone()),
        }
    }

    /// Every bar of every staff.
    pub(super) fn bars(&self) -> impl Iterator<Item = &GpMeasure> {
        let staves = self.staves.iter().flat_map(|staff| &staff.measures);
        self.measures.iter().chain(staves)
    }

    /// Puts the staves back.
    pub(super) fn restore(&self, track: &mut gscore_gp::Track) {
        track.measures.clone_from(&self.measures);
        track.strings.clone_from(&self.strings);
        track.staves.clone_from(&self.staves);
        track.offset = self.capo;
        track.has_tuning = self.has_tuning;
        track.tuning_label.clone_from(&self.tuning_label);
        track.instrument_type.clone_from(&self.instrument.0);
        track.instrument_name.clone_from(&self.instrument.1);
    }
}

impl Song {
    /// Writes the track on a grand staff (`on`), or on one staff again.
    ///
    /// On a grand staff the notes written below middle C are on the lower staff, in the bass
    /// clef; notes joined by a tie, a hammer-on or a slide stay together. On one staff again
    /// they join the notes of the upper staff, or go to a voice that is free where the two
    /// hands play other rhythms. A track that is written so already stays as it is. A drum
    /// kit has no grand staff.
    ///
    /// Both staves show the kinds the track shows. A string instrument, or a track with a tab,
    /// has its own strings on both, so that every note keeps its fret.
    pub fn set_grand_staff(&mut self, at: TrackIndex, on: bool) -> Result<Change, ModelError> {
        let tracks = self.track_count();
        let track = self
            .track(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has {tracks} track(s)")))?;
        if on && track.is_percussion() {
            return Err(ModelError::Invalid(format!("{at} is a drum kit")));
        }
        let staves = track.staff_count();
        let new = match on {
            true if staves == 1 => Some(self.on_two_staves(at)?),
            false if staves > 1 => Some(self.on_one_staff(at)?),
            _ => None,
        };
        self.keep_sync_points(|song| {
            let change = song.edit_track_settings(|inner| {
                let track = track_mut(inner, at)?;
                let previous = Box::new(StavesBefore::of(track));
                if let Some(new) = new {
                    track.measures = new.measures;
                    track.strings = new.strings;
                    track.staves = new.lower.into_iter().collect();
                }
                Ok(Change {
                    kind: ChangeKind::Staves { at, previous },
                })
            })?;
            song.touch_all_measures();
            if at.get() == 0 {
                super::beat_anchors::first_track_changed(song);
            }
            Ok(change)
        })
    }

    /// The capo of the track's first staff, whose strings a lower staff's are compared with.
    fn capo_of(&self, at: TrackIndex) -> i32 {
        let track = self.inner().tracks.get(at.get());
        track.map_or(0, |track| track.offset)
    }

    /// The bar's time signature, and how long it lasts (a pickup bar is shorter).
    fn time_of(&self, bar: &GpMeasure, at: MeasureIndex) -> Result<Time, ModelError> {
        let signature = TimeSignature::from_gp(&bar.time_signature)?;
        let whole = signature.measure_length();
        Ok(Time {
            signature,
            length: self.bar_length(at).unwrap_or(whole),
        })
    }

    fn on_two_staves(&self, at: TrackIndex) -> Result<Staves, ModelError> {
        let missing = || ModelError::Invalid(format!("{at}: no such track"));
        let track = self.inner().tracks.get(at.get()).ok_or_else(missing)?;
        let low = self.low_notes(at);
        let fretted = track.settings.tablature
            || crate::instrument::classify(track) == InstrumentKind::Strings;
        let strings = if fretted {
            track.strings.clone()
        } else {
            lower_strings(&track.strings)
        };
        // A keyboard's lower voices are counted anew: the second of two becomes its first. A
        // guitar's keep theirs, so that they come back as they were.
        let used: BTreeSet<usize> = low.keys().map(|bar| bar.voice.get()).collect();
        let voices: Vec<usize> = if track.settings.tablature {
            (0..=used.last().copied().unwrap_or(0)).collect()
        } else {
            used.into_iter().collect()
        };
        let mut upper = track.measures.clone();
        let mut lower = Vec::with_capacity(upper.len());
        for (index, bar) in upper.iter_mut().enumerate() {
            let measure = MeasureIndex::new(index);
            let mut below = below(bar)?;
            for (to, from) in voices.iter().enumerate() {
                let here = BeatPosition {
                    voice: VoiceIndex::new(*from),
                    ..bar_at(at, 0, measure)
                };
                let (Some(moved), Some(voice)) = (low.get(&here), bar.voices.get(*from)) else {
                    continue;
                };
                let time = self.time_of(bar, measure)?;
                let (own, mut others) = divided(voice, moved, time)?;
                for note in others.iter_mut().flat_map(|beat| &mut beat.notes) {
                    refret(note, &track.strings, &strings);
                }
                write(bar, *from, own)?;
                write(&mut below, to, others)?;
            }
            lower.push(below);
        }
        Ok(Staves {
            measures: upper,
            strings: track.strings.clone(),
            lower: Some(GpStaff {
                measures: lower,
                strings,
                has_tuning: track.has_tuning,
                tuning_label: track.tuning_label.clone().filter(|_| fretted),
                offset: track.offset,
                fret_count: track.fret_count,
                ..GpStaff::default()
            }),
        })
    }

    /// The notes of the track's first staff that go to a lower one: the strings by beat, by bar
    /// and voice. Joined notes go where most of them belong.
    fn low_notes(&self, at: TrackIndex) -> BTreeMap<BeatPosition, BTreeMap<usize, BTreeSet<i8>>> {
        let mut low: BTreeMap<_, BTreeMap<usize, BTreeSet<i8>>> = BTreeMap::new();
        let Some(track) = self.track(at) else {
            return low;
        };
        let shift = track.staff_shift();
        // Every note: whether it is written below middle C, and `None` for one that says
        // nothing about it (a tied note).
        let mut notes: BTreeMap<Place, Option<bool>> = BTreeMap::new();
        let mut fixed: BTreeSet<Place> = BTreeSet::new();
        // Grace notes and the chord they lead to are played one after the other.
        let mut chords: BTreeMap<Place, Vec<Place>> = BTreeMap::new();
        for measure in track.measures() {
            for voice in measure.voices() {
                let mut run: Vec<Place> = Vec::new();
                for beat in voice.beats() {
                    let place = BeatPosition {
                        voice: voice.index(),
                        beat: beat.index(),
                        ..bar_at(at, 0, measure.index())
                    };
                    let mut graced = beat.is_grace() || !run.is_empty();
                    for note in beat.notes() {
                        let Ok(string) = note.string() else {
                            continue;
                        };
                        let own = (place, string);
                        let pitch = track.written_pitch(&note).ok();
                        let below = pitch
                            .map(|pitch| i32::from(pitch.get()).saturating_add(shift) < MIDDLE_C);
                        let _ = notes.insert(own, below.filter(|_| note.kind() != NoteKind::Tie));
                        let harmonic = note.inner.effect.harmonic.as_ref();
                        // A slap across all strings is one sound, and stays whole.
                        if beat.is_dead_slapped()
                            || harmonic.is_some_and(|own| own.kind == HarmonicType::Natural)
                        {
                            let _ = fixed.insert(own);
                        }
                        graced |= note.inner.effect.grace.is_some();
                        run.push(own);
                    }
                    if beat.is_grace() {
                        continue;
                    }
                    let run = std::mem::take(&mut run);
                    if graced {
                        chords.extend(run.iter().map(|own| (*own, run.clone())));
                    }
                }
            }
        }
        let mut done: BTreeSet<Place> = BTreeSet::new();
        for first in notes.keys() {
            let mut open = vec![*first];
            let mut joined = Vec::new();
            while let Some(own) = open.pop() {
                if !done.insert(own) {
                    continue;
                }
                joined.push(own);
                open.extend(self.joined_notes(&[own]));
                open.extend(chords.get(&own).into_iter().flatten());
            }
            let says = joined.iter().filter_map(|own| *notes.get(own)?);
            let (below, above): (Vec<bool>, Vec<bool>) = says.partition(|below| *below);
            if below.len() <= above.len() || joined.iter().any(|own| fixed.contains(own)) {
                continue;
            }
            for (place, string) in joined {
                let bar = BeatPosition {
                    beat: BeatIndex::new(0),
                    ..place
                };
                let string = i8::try_from(string.get()).unwrap_or(i8::MAX);
                let beats = low.entry(bar).or_default();
                let _ = beats.entry(place.beat.get()).or_default().insert(string);
            }
        }
        low
    }

    fn on_one_staff(&self, at: TrackIndex) -> Result<Staves, ModelError> {
        let missing = || ModelError::Invalid(format!("{at}: no such track"));
        let track = self.inner().tracks.get(at.get()).ok_or_else(missing)?;
        let mut strings = track.strings.clone();
        let mut measures = track.measures.clone();
        for (index, staff) in track.staves.iter().enumerate() {
            // A string only the lower staff has.
            for (number, pitch) in &staff.strings {
                if !strings.iter().any(|(own, _)| own == number) {
                    strings.push((*number, *pitch));
                }
            }
            // Its strings as they sound beside the upper staff's, which may have another capo.
            let capo = i8::try_from(staff.offset.saturating_sub(track.offset)).unwrap_or(0);
            let sounding = staff.strings.iter();
            let sounding = sounding.map(|(number, pitch)| (*number, pitch.saturating_add(capo)));
            let mut sounding: Vec<(i8, i8)> = sounding.collect();
            let mut upper_strings = strings.clone();
            if track.percussion_track {
                // A drum is the same on every string.
                for (_, pitch) in sounding.iter_mut().chain(&mut upper_strings) {
                    *pitch = 0;
                }
            }
            // A bar that repeats the one before it has no notes of its own.
            let mut bars = (1..).zip(track.measures.iter().zip(&staff.measures));
            let differs = |(_, (upper, lower)): &(usize, (&GpMeasure, &GpMeasure))| {
                upper.simile_mark != lower.simile_mark
            };
            if let Some((bar, _)) = bars.find(differs) {
                return Err(ModelError::Invalid(format!(
                    "bar {bar}: only one of the two staves repeats the bar before; take the \
                     repeat sign away first"
                )));
            }
            let index = index.saturating_add(1);
            let voices = staff.measures.iter().map(|bar| bar.voices.len()).max();
            for voice in 0..voices.unwrap_or(0) {
                let mut next = 0;
                while next < staff.measures.len() {
                    let from = BeatPosition {
                        voice: VoiceIndex::new(voice),
                        ..bar_at(at, index, MeasureIndex::new(next))
                    };
                    let last =
                        self.join_voice(from, staff, [&sounding, &upper_strings], &mut measures)?;
                    next = last.max(next).saturating_add(1);
                }
            }
        }
        Ok(Staves {
            measures,
            strings,
            lower: None,
        })
    }

    /// Puts the voice at `from` of a lower staff, whose strings are the first of the two, into
    /// `upper`: its bar, and those after it that
    /// joined notes reach into, all into the same voice. Returns the last of them.
    fn join_voice(
        &self,
        from: BeatPosition,
        staff: &GpStaff,
        [own_strings, strings]: [&[(i8, i8)]; 2],
        upper: &mut [GpMeasure],
    ) -> Result<usize, ModelError> {
        let (first, last) = self.joined_bars(from, from.measure, [from.voice; 2]);
        let bars = from.measure.max(first).get()..=last.get();
        let mut own: Vec<(usize, Vec<Joining>)> = Vec::new();
        for bar in bars {
            let voice = staff.measures.get(bar);
            let voice = voice.and_then(|bar| bar.voices.get(from.voice.get()));
            let Some(voice) = voice.filter(|voice| has_music(&voice.beats)) else {
                continue;
            };
            let here = BeatPosition {
                measure: MeasureIndex::new(bar),
                ..from
            };
            own.push((bar, self.joining(here, voice, own_strings, strings)?));
        }
        if own.is_empty() {
            return Ok(last.get());
        }
        let free = |voice: &usize| {
            own.iter().all(|(bar, _)| {
                let voice = upper.get(*bar).and_then(|bar| bar.voices.get(*voice));
                !voice.is_some_and(|voice| has_music(&voice.beats))
            })
        };
        // Its own voice, then the free ones, then whichever has room.
        let mut order = vec![from.voice.get()];
        order.extend((0..MAX_VOICES).filter(free));
        order.extend(0..MAX_VOICES);
        for to in order {
            let written = own.iter().map(|(bar, beats)| {
                let measure = upper.get(*bar)?;
                let there = measure.voices.get(to);
                if !there.is_some_and(|voice| has_music(&voice.beats)) {
                    // Nothing is in the way: as it is, with its own rests.
                    let beats = beats.iter().map(|Joining { own, joined }| {
                        let mut beat = own.beat.clone();
                        free_strings(&mut beat, &[], joined, strings);
                        beat
                    });
                    return Some((*bar, beats.collect()));
                }
                let time = self.time_of(measure, MeasureIndex::new(*bar)).ok()?;
                Some((*bar, chords(there, beats, strings, time)?))
            });
            let Some(written) = written.collect::<Option<Vec<_>>>() else {
                continue;
            };
            for (bar, beats) in written {
                if let Some(bar) = upper.get_mut(bar) {
                    write(bar, to, beats)?;
                }
            }
            return Ok(last.get());
        }
        Err(ModelError::Invalid(format!(
            "{}: the notes of the lower staff need a voice of their own, and all \
             {MAX_VOICES} are in use",
            from.measure
        )))
    }

    /// The beats of `voice` (at `from`), their notes on the strings `to` instead of `strings`.
    fn joining(
        &self,
        from: BeatPosition,
        voice: &GpVoice,
        strings: &[(i8, i8)],
        to: &[(i8, i8)],
    ) -> Result<Vec<Joining>, ModelError> {
        let beats = voice.beats.iter().enumerate();
        let numbers = beats.filter(|(_, beat)| beat.status != BeatStatus::Empty);
        let numbers: Vec<usize> = numbers.map(|(number, _)| number).collect();
        let mut graced = false;
        let mut all = Vec::new();
        for (number, mut own) in numbers.into_iter().zip(placed(Some(voice))?) {
            let at = BeatPosition {
                beat: BeatIndex::new(number),
                ..from
            };
            graced |= own.beat.grace;
            let mut joined = BTreeSet::new();
            let views = self.beat(at);
            let track = self
                .track(at.track)
                .and_then(|track| track.on_staff(at.staff));
            for note in &mut own.beat.notes {
                let mut notes = views.iter().flat_map(|beat| beat.notes());
                let view = notes.find(|view| view.inner.string == note.string);
                let string = view.as_ref().and_then(|view| view.string().ok());
                let alone = string
                    .is_some_and(|string| !graced && self.joined_notes(&[(at, string)]).len() == 1);
                if !alone {
                    let _ = joined.insert(note.string);
                }
                let harmonic = note.effect.harmonic.as_ref();
                let harmonic = harmonic.is_some_and(|own| own.kind == HarmonicType::Natural);
                if harmonic && let (Some(track), Some(view)) = (&track, &view) {
                    // It sounds only on its own string: written as the note it is heard as.
                    if let Ok(pitch) = track.written_pitch(view) {
                        let open = open_of(strings, note.string).unwrap_or(0);
                        let capo = self.capo_of(at.track);
                        let fret = i32::from(pitch.get()).saturating_sub(open);
                        let fret = fret.saturating_sub(capo);
                        note.value = i16::try_from(fret).unwrap_or(note.value);
                        note.effect.harmonic = None;
                    }
                }
                refret(note, strings, to);
            }
            if !own.beat.grace {
                graced = false;
            }
            all.push(Joining { own, joined });
        }
        Ok(all)
    }
}

#[derive(Debug, Clone, Copy)]
struct Time {
    signature: TimeSignature,
    length: Duration,
}

/// The new staves of a track.
struct Staves {
    measures: Vec<GpMeasure>,
    strings: Vec<(i8, i8)>,
    lower: Option<GpStaff>,
}

/// A beat on its way to the upper staff, and the strings of its notes that must stay on them
/// because other notes are joined to them.
struct Joining {
    own: Placed,
    joined: BTreeSet<i8>,
}

/// The first beat of the first voice of a bar.
fn bar_at(track: TrackIndex, staff: usize, measure: MeasureIndex) -> BeatPosition {
    BeatPosition {
        track,
        staff: StaffIndex::new(staff),
        measure,
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    }
}

pub(super) fn open_of(strings: &[(i8, i8)], string: i8) -> Option<i32> {
    let own = strings.iter().find(|(number, _)| *number == string);
    own.map(|(_, pitch)| i32::from(*pitch))
}

/// The lower staff's strings: as many as the upper one has, so a note keeps its string.
fn lower_strings(upper: &[(i8, i8)]) -> Vec<(i8, i8)> {
    let mut lowest = i8::MAX;
    let pitches = LOWER_STRINGS
        .iter()
        .copied()
        .map(Some)
        .chain(std::iter::repeat(None));
    let strings = upper.iter().zip(pitches).map(|((number, _), pitch)| {
        lowest = pitch.unwrap_or_else(|| lowest.saturating_sub(5)).max(1);
        (*number, lowest)
    });
    strings.collect()
}

/// `note`, from the strings `from`, at the same pitch on its string of `to`.
pub(super) fn refret(note: &mut GpNote, from: &[(i8, i8)], to: &[(i8, i8)]) {
    let (Some(before), Some(now)) = (open_of(from, note.string), open_of(to, note.string)) else {
        return;
    };
    move_frets(note, before.saturating_sub(now));
}

/// Moves the frets of `note` by `step`, when its string sounds that much lower than before.
pub(super) fn move_frets(note: &mut GpNote, step: i32) {
    let moved = |fret: i32| fret.saturating_add(step);
    note.value = i16::try_from(moved(note.value.into())).unwrap_or(note.value);
    if note.kind == gscore_gp::NoteType::Dead {
        note.value = note.value.max(0);
    }
    if let Some(grace) = &mut note.effect.grace {
        grace.fret = i8::try_from(moved(grace.fret.into())).unwrap_or(grace.fret);
    }
    if let Some(trill) = &mut note.effect.trill {
        trill.fret = i8::try_from(moved(trill.fret.into())).unwrap_or(trill.fret);
    }
    // The spelling is that of the pitch, which stays.
    if let Some(kept) = note.gpif_pitch.as_deref_mut() {
        let step = i16::try_from(step).unwrap_or(0);
        kept.fret = kept.fret.saturating_add(step);
        kept.open = kept.open.map(|open| open.saturating_sub(step));
    }
}

/// An empty bar for the lower staff, below `bar`. What the track does in the bar (sound
/// changes, volume, the pedal) is written once, on the first staff.
fn below(bar: &GpMeasure) -> Result<GpMeasure, ModelError> {
    let beats = rests_for(&bar.time_signature)?;
    Ok(GpMeasure {
        clef: MeasureClef::Bass,
        has_clef: true,
        clef_ottava: None,
        voices: vec![GpVoice {
            beats,
            ..GpVoice::default()
        }],
        x_properties: Vec::new(),
        sound_changes: Vec::new(),
        sound_switches: Vec::new(),
        mix_points: Vec::new(),
        pedals: Vec::new(),
        midi_points: Vec::new(),
        ..bar.clone()
    })
}

/// Gives the voice `index` of `bar` new beats. Without music it becomes unused, or a bar of
/// rests when it is the first.
fn write(bar: &mut GpMeasure, index: usize, mut beats: Vec<GpBeat>) -> Result<(), ModelError> {
    if !has_music(&beats) {
        beats = if index == 0 {
            rests_for(&bar.time_signature)?
        } else {
            Vec::new()
        };
    }
    if index >= bar.voices.len() {
        if beats.is_empty() {
            return Ok(());
        }
        let count = index.saturating_add(1);
        bar.voices.resize_with(count, GpVoice::default);
    }
    if let Some(voice) = bar.voices.get_mut(index) {
        voice.beats = beats;
    }
    Ok(())
}

/// The beats of `voice` without the notes `moved` (the strings by beat), and those notes, with
/// rests between them.
fn divided(
    voice: &GpVoice,
    moved: &BTreeMap<usize, BTreeSet<i8>>,
    time: Time,
) -> Result<(Vec<GpBeat>, Vec<GpBeat>), ModelError> {
    // Beat numbers count placeholders, which `placed` leaves out.
    let beats = voice.beats.iter().enumerate();
    let numbers = beats.filter(|(_, beat)| beat.status != BeatStatus::Empty);
    let numbers = numbers.map(|(number, _)| number);
    let old = placed(Some(voice))?;
    let (mut stay, mut go) = (Vec::new(), Vec::new());
    let mut gone = Vec::new();
    for (number, own) in numbers.zip(&old) {
        let strings = moved.get(&number);
        let goes = |note: &GpNote| strings.is_some_and(|own| own.contains(&note.string));
        let mut left = own.clone();
        if own.beat.notes.iter().any(goes) {
            go.push(Placed {
                beat: part(&own.beat, goes),
                ..own.clone()
            });
            left.beat.notes.retain(|note| !goes(note));
            if !own.beat.grace {
                gone.push((own.from, own.to));
            }
            if left.beat.notes.is_empty() {
                if own.beat.grace {
                    continue;
                }
                left.beat = written_only(&own.beat);
            }
        }
        if !is_bare_rest(&left.beat) {
            stay.push(left);
        }
    }
    // Where no rests fit, every beat that is not there is a rest of its own.
    let singly = |beats: &[Placed]| {
        let mut all: Vec<Placed> = beats.to_vec();
        for own in old.iter().filter(|own| !own.beat.grace) {
            if beats
                .iter()
                .any(|there| there.from == own.from && !there.beat.grace)
            {
                continue;
            }
            let mut beat = own.beat.clone();
            if !is_bare_rest(&beat)
                && let Ok(length) = NoteValue::from_gp(&own.beat.duration)
            {
                beat = rest(length);
            }
            all.push(Placed {
                beat,
                ..own.clone()
            });
        }
        all.sort_by_key(|own| (own.from, !own.beat.grace));
        all.into_iter().map(|own| own.beat).collect::<Vec<_>>()
    };
    let Time { signature, length } = time;
    let own = assemble(stay.clone(), &old, &gone, signature, length);
    let others = assemble(go.clone(), &old, &[], signature, length);
    Ok((
        own.unwrap_or_else(|| singly(&stay)),
        others.unwrap_or_else(|| singly(&go)),
    ))
}

/// A rest as long as `beat`, with what is written at it once.
fn written_only(beat: &GpBeat) -> GpBeat {
    let mut only = GpBeat {
        duration: beat.duration.clone(),
        status: BeatStatus::Rest,
        text: beat.text.clone(),
        lyrics: beat.lyrics.clone(),
        chord_diagram: beat.chord_diagram.clone(),
        ..GpBeat::default()
    };
    only.effect.chord.clone_from(&beat.effect.chord);
    only.effect
        .mix_table_change
        .clone_from(&beat.effect.mix_table_change);
    only.kept
        .chord_reference
        .clone_from(&beat.kept.chord_reference);
    only.kept.timer.clone_from(&beat.kept.timer);
    only
}

/// The voice `there` with `beats` in it, as chords where it plays at the same time. `None` when
/// they do not fit.
fn chords(
    there: Option<&GpVoice>,
    beats: &[Joining],
    strings: &[(i8, i8)],
    time: Time,
) -> Option<Vec<GpBeat>> {
    let there = there.cloned().unwrap_or_default();
    let mut placed_there = placed(Some(&there)).ok()?;
    let mut go = Vec::new();
    let beats = beats
        .iter()
        .filter(|joining| !is_bare_rest(&joining.own.beat));
    for Joining { own, joined } in beats {
        let mut own = own.clone();
        let same = |other: &&mut Placed| {
            !other.beat.grace && !own.beat.grace && (other.from, other.to) == (own.from, own.to)
        };
        if let Some(other) = placed_there.iter_mut().find(same) {
            if other.beat.status == BeatStatus::Rest
                && !is_bare_rest(&other.beat)
                && own.beat.status == BeatStatus::Normal
            {
                // Only what is written there was left of the beat: the notes come back to it.
                let written = written_only(&other.beat);
                let mut beat = part(&own.beat, |_| false);
                beat.effect.chord = written.effect.chord;
                beat.effect.mix_table_change = written.effect.mix_table_change;
                beat.kept.chord_reference = written.kept.chord_reference;
                beat.kept.timer = written.kept.timer;
                (beat.text, beat.lyrics) = (written.text, written.lyrics);
                beat.chord_diagram = written.chord_diagram;
                other.beat = beat;
            }
            free_strings(&mut own.beat, &other.beat.notes, joined, strings);
        } else {
            free_strings(&mut own.beat, &[], joined, strings);
        }
        go.push(own);
    }
    let there = GpVoice {
        beats: placed_there.into_iter().map(|own| own.beat).collect(),
        ..there
    };
    with_beats(Some(&there), go, time.signature, time.length).ok()
}

/// Moves the notes of `beat` that share a string with `there`, or are below the open string they
/// are on, to free strings that have them, at the same pitch. The strings of a keyboard are only
/// where its notes are stored.
fn free_strings(beat: &mut GpBeat, there: &[GpNote], joined: &BTreeSet<i8>, strings: &[(i8, i8)]) {
    let theirs: BTreeSet<i8> = there.iter().map(|note| note.string).collect();
    let mut taken = theirs.clone();
    taken.extend(beat.notes.iter().map(|note| note.string));
    for note in &mut beat.notes {
        let grace = note.effect.grace.as_ref().map(|grace| grace.fret.into());
        let lowest = grace.map_or(note.value, |grace| note.value.min(grace));
        let clash = theirs.contains(&note.string);
        if joined.contains(&note.string) || (!clash && lowest >= 0) {
            continue;
        }
        let Some(open) = open_of(strings, note.string) else {
            continue;
        };
        let pitch = open.saturating_add(lowest.into());
        let free = strings.iter().filter(|(number, _)| !taken.contains(number));
        let fitting = free.filter(|(_, own)| i32::from(*own) <= pitch);
        let Some((number, now)) = fitting.max_by_key(|(_, own)| *own) else {
            continue;
        };
        if let Some(kept) = note.gpif_pitch.as_deref_mut() {
            let from = kept.string.saturating_add(note.string);
            kept.string = from.saturating_sub(*number);
        }
        if !clash {
            let _ = taken.remove(&note.string);
        }
        note.string = *number;
        let _ = taken.insert(*number);
        move_frets(note, open.saturating_sub((*now).into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::StringNumber;
    use crate::testing::{self, TestNote};
    use crate::{NoteEffect, SlideKind, differences};

    fn at(staff: usize, measure: usize, voice: usize, beat: usize) -> BeatPosition {
        BeatPosition {
            voice: VoiceIndex::new(voice),
            beat: BeatIndex::new(beat),
            ..bar_at(TrackIndex::new(0), staff, MeasureIndex::new(measure))
        }
    }

    /// What a voice of a staff plays: the pitches, a rest as `-`, and `/length`.
    fn shown(song: &Song, staff: usize, measure: usize, voice: usize) -> String {
        let place = at(staff, measure, voice, 0);
        let track = song.track(place.track).unwrap();
        let track = track.on_staff(place.staff).unwrap();
        let bar = track.measure(place.measure).unwrap();
        let Some(voice) = bar.voice(place.voice) else {
            return String::new();
        };
        let beats = voice.beats().map(|beat| {
            let mut notes: Vec<_> = beat
                .notes()
                .map(|note| {
                    let tie = if note.kind() == NoteKind::Tie {
                        "~"
                    } else {
                        ""
                    };
                    (track.written_pitch(&note).unwrap(), tie)
                })
                .collect();
            notes.sort();
            let notes = notes.iter().map(|(pitch, tie)| format!("{tie}{pitch}"));
            let notes = notes.collect::<Vec<_>>().join("+");
            let notes = if notes.is_empty() { "-" } else { &notes };
            let length = beat.note_value().unwrap().to_string();
            format!("{notes}{}", length.trim_start_matches('1'))
        });
        beats.collect::<Vec<_>>().join(" ")
    }

    /// A piano, written as it sounds: quarters C3 and E4 together, G4, C3 and E4, C3.
    fn piano() -> Song {
        let both = [TestNote::new(5, 3), TestNote::new(1, 0)];
        let (high, low) = ([TestNote::new(1, 3)], [TestNote::new(5, 3)]);
        let song = testing::song_with_notes(&[(4, &both), (4, &high), (4, &both), (4, &low)]);
        let mut song = song.unwrap();
        let _ = song
            .set_notation_transposition(TrackIndex::new(0), 0, 0)
            .unwrap();
        song
    }

    fn grand(song: &mut Song, on: bool) -> Change {
        song.set_grand_staff(TrackIndex::new(0), on).unwrap()
    }

    #[test]
    fn notes_below_middle_c_go_to_the_lower_staff_and_come_back() {
        let before = piano();
        let mut song = before.clone();
        let change = grand(&mut song, true);
        assert_eq!(shown(&song, 0, 0, 0), "E4/4 G4/4 E4/4 -/4");
        assert_eq!(shown(&song, 1, 0, 0), "C3/4 -/4 C3/4 C3/4");
        let lower = song.measure_at(at(1, 0, 0, 0)).unwrap();
        assert_eq!(lower.clef(), Some(crate::style::Clef::Bass));
        let mut undone = song.clone();
        undone.revert(&change).unwrap();
        assert!(differences(&before, &undone).is_empty());

        let _ = grand(&mut song, false);
        assert_eq!(song.track(TrackIndex::new(0)).unwrap().staff_count(), 1);
        assert_eq!(shown(&song, 0, 0, 0), shown(&before, 0, 0, 0));
        assert_eq!(shown(&song, 0, 0, 1), "");
    }

    /// The lower staff of a guitar has the guitar's strings: its tab says where to play.
    #[test]
    fn a_guitars_frets_stay_on_the_lower_staff() {
        let before = piano();
        let mut song = before.clone();
        let track = TrackIndex::new(0);
        let _ = song
            .set_track_staves(track, crate::TrackStaves::NOTATION_ONLY)
            .unwrap();
        let _ = grand(&mut song, true);
        let own = |song: &Song, staff| {
            let view = song.track(track).unwrap();
            view.on_staff(StaffIndex::new(staff))
                .unwrap()
                .tuning()
                .unwrap()
        };
        assert_eq!(own(&song, 1), own(&before, 0));
        let beat = song.beat(at(1, 0, 0, 0)).unwrap();
        let notes: Vec<_> = beat
            .notes()
            .map(|note| (note.inner.string, note.inner.value))
            .collect();
        assert_eq!(notes, [(5, 3)]);
    }

    #[test]
    fn a_slap_stays_whole() {
        let mut song = piano();
        let slap = crate::BeatEffect::DeadSlapped(true);
        let _ = song.set_beat_effect(at(0, 0, 0, 0), slap).unwrap();
        let _ = grand(&mut song, true);
        assert!(shown(&song, 0, 0, 0).starts_with("C3+E4/4 G4/4 E4/4"));
        assert_eq!(shown(&song, 1, 0, 0), "-/2 C3/4 C3/4");
    }

    #[test]
    fn joined_notes_stay_on_one_staff() {
        // B3 slides to C4 and on to D4: most of it belongs above.
        let notes = [
            [TestNote::new(2, 0)],
            [TestNote::new(2, 1)],
            [TestNote::new(2, 3)],
        ];
        let beats: Vec<(u16, &[TestNote])> = notes.iter().map(|own| (4, &own[..])).collect();
        let mut song = testing::song_with_notes(&beats).unwrap();
        let _ = song
            .set_notation_transposition(TrackIndex::new(0), 0, 0)
            .unwrap();
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let string = StringNumber::new(2).unwrap();
        for beat in 0..2 {
            let _ = song
                .set_note_effect(at(0, 0, 0, beat), string, slide.clone())
                .unwrap();
        }
        let _ = grand(&mut song, true);
        assert!(shown(&song, 0, 0, 0).starts_with("B3/4 C4/4 D4/4"));
        assert_eq!(shown(&song, 1, 0, 0), "-/1");
    }

    #[test]
    fn another_rhythm_below_comes_back_as_a_voice_of_its_own() {
        let mut song = piano();
        let _ = grand(&mut song, true);
        // A long note below the quarters.
        let place = at(1, 0, 0, 0);
        for beat in (1..4).rev() {
            let _ = song.delete_beat(at(1, 0, 0, beat)).unwrap();
        }
        let whole = NoteValue::new(1, 0, None).unwrap();
        let _ = song.set_duration(place, whole).unwrap();
        let _ = grand(&mut song, false);
        assert_eq!(shown(&song, 0, 0, 0), "E4/4 G4/4 E4/4 -/4");
        assert_eq!(shown(&song, 0, 0, 1), "C3/1");
    }

    #[test]
    fn notes_on_the_same_string_are_put_on_free_ones() {
        let mut song = testing::song_with_two_staves().unwrap();
        // Both staves play their first string.
        let _ = grand(&mut song, false);
        assert_eq!(shown(&song, 0, 0, 0), "G2+E4/1");
        assert_eq!(shown(&song, 0, 0, 1), "");
    }

    #[test]
    fn what_is_written_at_a_beat_stays_above() {
        let mut song = piano();
        let _ = song.set_beat_text(at(0, 0, 0, 3), "low").unwrap();
        let before = shown(&song, 0, 0, 0);
        let text = |song: &Song, staff| {
            let beat = song.beat(at(staff, 0, 0, 3)).unwrap();
            beat.text().to_owned()
        };
        let _ = grand(&mut song, true);
        assert_eq!(text(&song, 0), "low");
        assert_eq!(text(&song, 1), "");
        let _ = grand(&mut song, false);
        assert_eq!(text(&song, 0), "low");
        assert_eq!(shown(&song, 0, 0, 0), before);
    }

    #[test]
    fn a_repeat_sign_on_one_staff_is_not_lost() {
        let mut song = testing::song_with_two_staves().unwrap();
        let track = TrackIndex::new(0);
        let mark = Some(crate::style::SimileMark::Simple);
        let bar = MeasureIndex::new(0);
        let _ = song.set_simile_mark(track, bar, mark).unwrap();
        let error = song.set_grand_staff(track, false).unwrap_err().to_string();
        assert!(error.contains("repeats the bar before"), "{error}");
    }

    #[test]
    fn a_drum_kit_has_no_grand_staff() {
        let mut song = piano();
        let track = TrackIndex::new(0);
        let _ = song.set_track_drums(track, true).unwrap();
        assert!(song.set_grand_staff(track, true).is_err());
        assert!(song.set_grand_staff(TrackIndex::new(7), true).is_err());
    }
}
