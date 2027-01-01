//! Notes in another voice: two voices of a bar swapped, or single notes moved to another
//! voice at the same time and with the same length.
//!
//! Nothing is lost. Notes joined by a tie, hammer-on or slide move together, and where the
//! other voice plays another rhythm at that time, nothing moves at all.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{Beat as GpBeat, BeatStatus, Note as GpNote, Voice as GpVoice};

use super::bar_rests::{is_bare_rest, rests_between};
use super::beats::MAX_VOICES;
use super::measures::rests_for;
use super::strings::Place;
use super::{Change, ChangeKind};
use crate::duration::{Duration, NoteValue, TimeSignature};
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, VoiceIndex};
use crate::song::Song;
use crate::views::{BeatKind, NoteKind};

/// A beat and where it starts and ends in its bar.
#[derive(Debug, Clone)]
pub(super) struct Placed {
    pub(super) from: Duration,
    pub(super) to: Duration,
    pub(super) beat: GpBeat,
}

/// The beats of a voice with their times; placeholders are left out.
pub(super) fn placed(voice: Option<&GpVoice>) -> Result<Vec<Placed>, ModelError> {
    let mut at = Duration::ZERO;
    let mut beats = Vec::new();
    for beat in voice.into_iter().flat_map(|voice| &voice.beats) {
        if beat.status == BeatStatus::Empty {
            continue;
        }
        let from = at;
        if !beat.grace {
            at = at.checked_add(Duration::from_gp(&beat.duration)?)?;
        }
        beats.push(Placed {
            from,
            to: at,
            beat: beat.clone(),
        });
    }
    Ok(beats)
}

pub(super) fn rest(length: NoteValue) -> GpBeat {
    GpBeat {
        duration: length.to_gp(),
        status: BeatStatus::Rest,
        ..GpBeat::default()
    }
}

/// The voice made of `beats` in time order, in a bar that lasts `length`. Where a gap between
/// them meets one of `changed`, rests are written anew; every other rest of `old` stays.
pub(super) fn assemble(
    mut beats: Vec<Placed>,
    old: &[Placed],
    changed: &[(Duration, Duration)],
    signature: TimeSignature,
    length: Duration,
) -> Option<Vec<GpBeat>> {
    // A grace beat starts where the beat it ornaments does, before it.
    beats.sort_by_key(|own| (own.from, !own.beat.grace));
    let mut tuplets: Vec<NoteValue> = Vec::new();
    for own in beats.iter().chain(old) {
        let length = NoteValue::from_gp(&own.beat.duration).ok()?;
        if length.tuplet().is_some() && !tuplets.contains(&length) {
            tuplets.push(length);
        }
    }
    let rests = old.iter().filter(|own| is_bare_rest(&own.beat));
    let rests: Vec<&Placed> = rests.collect();
    let old_end = old.last().map_or(Duration::ZERO, |own| own.to);
    let own_end = beats.last().map_or(Duration::ZERO, |own| own.to);
    let end = length.max(own_end);
    let mut out = Vec::new();
    let mut at = Duration::ZERO;
    let fill = |from: Duration, to: Duration, last: bool, out: &mut Vec<GpBeat>| {
        let touched = changed
            .iter()
            .any(|(start, stop)| *start < to && from < *stop);
        let kept = rests.iter().filter(|own| from <= own.from && own.from < to);
        // The rests that were there stay when they fill the gap: up to the next note, or at
        // the end of the bar as far as the voice went before.
        let until = if last { old_end } else { to };
        let mut reached = from;
        let whole = kept.clone().all(|own| {
            let next = own.from == reached;
            reached = own.to;
            next
        });
        if touched || !whole || reached != until {
            let rests = rests_between(from, to.max(from), signature, &tuplets);
            out.extend(rests?.into_iter().map(rest));
        } else {
            out.extend(kept.map(|own| own.beat.clone()));
        }
        Some(())
    };
    for own in beats {
        if at < own.from {
            fill(at, own.from, false, &mut out)?;
        }
        at = own.to.max(at);
        out.push(own.beat);
    }
    if at < end || at < old_end {
        fill(at, end, true, &mut out)?;
    }
    Some(out)
}

/// `beat` with only the notes `goes` takes: how it sounds goes with them (fades, strokes, the
/// whammy bar), what is written at it once (text, lyrics, a chord, a sound change) does not.
pub(super) fn part(beat: &GpBeat, goes: impl Fn(&GpNote) -> bool) -> GpBeat {
    let mut effect = beat.effect.clone();
    effect.chord = None;
    effect.mix_table_change = None;
    let mut kept = beat.kept.clone();
    kept.chord_reference = None;
    kept.timer = None;
    GpBeat {
        notes: beat
            .notes
            .iter()
            .filter(|note| goes(note))
            .cloned()
            .collect(),
        duration: beat.duration.clone(),
        effect,
        octave: beat.octave.clone(),
        status: BeatStatus::Normal,
        grace: beat.grace,
        highlight: beat.highlight,
        kept,
        ..GpBeat::default()
    }
}

/// Puts `own` into `go`, into `stay`, or the notes on `strings` into `go` and the others into
/// `stay`. A beat left without anything becomes a gap.
fn split(
    mut own: Placed,
    strings: &BTreeSet<i8>,
    whole: bool,
    stay: &mut Vec<Placed>,
    go: &mut Vec<Placed>,
) {
    let goes = |note: &GpNote| strings.contains(&note.string);
    if whole {
        go.push(own);
        return;
    }
    if own.beat.notes.iter().any(goes) {
        go.push(Placed {
            beat: part(&own.beat, goes),
            ..own.clone()
        });
        own.beat.notes.retain(|note| !goes(note));
        if own.beat.grace && own.beat.notes.is_empty() {
            return;
        }
    }
    if !is_bare_rest(&own.beat) {
        stay.push(own);
    }
}

/// What of a beat is heard for all its notes together.
fn sound(beat: &GpBeat) -> (gscore_gp::BeatEffects, [Option<String>; 5], [bool; 2]) {
    let part = part(beat, |_| false);
    let kept = part.kept;
    (
        part.effect,
        [
            kept.hairpin,
            kept.wah,
            kept.variation,
            kept.rasgueado,
            kept.golpe,
        ],
        [kept.whammy_extend, kept.flat_whammy],
    )
}

/// Joins `own` with `there`, a beat at the same time and of the same length. The error says
/// what of it would be lost.
fn join(there: &mut GpBeat, own: GpBeat) -> Result<(), String> {
    let taken: BTreeSet<i8> = there.notes.iter().map(|note| note.string).collect();
    if let Some(note) = own.notes.iter().find(|note| taken.contains(&note.string)) {
        return Err(format!("has a note on string {} there", note.string));
    }
    if sound(there) != sound(&own) {
        return Err("has a beat with other effects there".to_owned());
    }
    // Of two colors the one there stays: nothing is lost by it.
    there.highlight = there.highlight.or(own.highlight);
    let notes = take_written(there, own)?;
    there.notes.extend(notes);
    Ok(())
}

/// Gives `there` what is written once at `own` (a text, a chord, a sound change), and returns
/// the notes of `own`. The error says that both have one.
fn take_written(there: &mut GpBeat, own: GpBeat) -> Result<Vec<GpNote>, String> {
    /// Takes `from` where `to` has nothing; whether both had something else.
    fn take<T: Default + PartialEq>(to: &mut T, from: T) -> bool {
        let none = T::default();
        if *to == none {
            *to = from;
            return false;
        }
        from != none && from != *to
    }
    let mut clash = take(&mut there.text, own.text);
    clash |= take(&mut there.lyrics, own.lyrics);
    clash |= take(&mut there.chord_diagram, own.chord_diagram);
    clash |= take(&mut there.effect.chord, own.effect.chord);
    clash |= take(
        &mut there.effect.mix_table_change,
        own.effect.mix_table_change,
    );
    clash |= take(&mut there.kept.chord_reference, own.kept.chord_reference);
    clash |= take(&mut there.kept.timer, own.kept.timer);
    if clash {
        return Err("has a beat with another text or chord there".to_owned());
    }
    Ok(own.notes)
}

/// A rest with something written at it makes room for `own`: what is before `own` of it stays
/// in `beats`, else `own` takes what is written.
fn give_way(
    rest: Placed,
    own: &mut Placed,
    signature: TimeSignature,
    beats: &mut Vec<Placed>,
) -> Result<(), String> {
    if rest.from >= own.from {
        return take_written(&mut own.beat, rest.beat).map(|_| ());
    }
    let no_room = || "has no room for rests between the notes there".to_owned();
    let units = [&rest, &*own].map(|beat| NoteValue::from_gp(&beat.beat.duration).ok());
    let units: Vec<NoteValue> = units
        .into_iter()
        .flatten()
        .filter(|unit| unit.tuplet().is_some())
        .collect();
    let lengths = rests_between(rest.from, own.from, signature, &units).ok_or_else(no_room)?;
    let length = lengths.first().ok_or_else(no_room)?.to_gp();
    let lasts = Duration::from_gp(&length).and_then(|lasts| rest.from.checked_add(lasts));
    beats.push(Placed {
        from: rest.from,
        to: lasts.map_err(|error| error.to_string())?,
        beat: GpBeat {
            duration: length,
            ..rest.beat
        },
    });
    Ok(())
}

/// The voice `there` of a bar that lasts `length`, with the beats `go` put in at their times:
/// in place of its rests, or as chords with its beats of the same length. The error says what
/// is in the way.
pub(super) fn with_beats(
    there: Option<&GpVoice>,
    go: Vec<Placed>,
    signature: TimeSignature,
    length: Duration,
) -> Result<Vec<GpBeat>, String> {
    let mut target = placed(there).map_err(|error| error.to_string())?;
    // Without notes a voice's rests may be longer than the bar lasts.
    if !there.is_some_and(|voice| has_music(&voice.beats)) {
        target.retain(|own| own.to <= length);
    }
    let mut beats: Vec<Placed> = target
        .iter()
        .filter(|own| !is_bare_rest(&own.beat))
        .cloned()
        .collect();
    let moved_graces: BTreeSet<Duration> = go
        .iter()
        .filter(|own| own.beat.grace)
        .map(|own| own.from)
        .collect();
    let mut new = Vec::new();
    for mut own in go {
        if own.beat.grace {
            beats.push(own);
            continue;
        }
        let (from, to) = (own.from, own.to);
        let overlaps = |other: &Placed| !other.beat.grace && other.from < to && from < other.to;
        // A rest is no rhythm of its own, whatever is written at it.
        while let Some(rest) = beats
            .iter()
            .position(|other| overlaps(other) && other.beat.status == BeatStatus::Rest)
        {
            let rest = beats.remove(rest);
            new.push((rest.from, rest.to));
            give_way(rest, &mut own, signature, &mut beats)?;
        }
        let Some(there) = beats.iter_mut().find(|other| overlaps(other)) else {
            new.push((own.from, own.to));
            beats.push(own);
            continue;
        };
        if (there.from, there.to) != (own.from, own.to) || there.beat.status != BeatStatus::Normal {
            return Err("has another rhythm there".to_owned());
        }
        join(&mut there.beat, own.beat)?;
    }
    // Two beats' grace notes would play one after the other instead of together, and
    // those before a rest, which are not heard, would lead to the new note.
    let graces = target.iter().filter(|own| own.beat.grace);
    let mut graces = graces.map(|own| own.from);
    if graces.any(|at| moved_graces.contains(&at) || new.iter().any(|(from, _)| *from == at)) {
        return Err("has grace notes there".to_owned());
    }
    assemble(beats, &target, &new, signature, length)
        .ok_or_else(|| "has no room for rests between the notes there".to_owned())
}

pub(super) fn has_music(beats: &[GpBeat]) -> bool {
    beats
        .iter()
        .any(|beat| !is_bare_rest(beat) && beat.status != BeatStatus::Empty)
}

impl Song {
    /// Swaps voice `at.voice` with `other` in every bar from `at.measure` to `last`, and in the
    /// bars beside them that a tie, a hammer-on or a slide of either voice joins to them. A first
    /// voice left without music gets rests, another one becomes unused.
    pub fn swap_voices(
        &mut self,
        at: BeatPosition,
        last: MeasureIndex,
        other: VoiceIndex,
    ) -> Result<Change, ModelError> {
        if let Some(problem) = self.voice_swap_problem(at, last, other) {
            return Err(problem);
        }
        let pair = [at.voice, other];
        let (first, last) = self.joined_bars(at, last, pair);
        let at = BeatPosition {
            measure: first,
            ..at
        };
        // What each tied note holds, to tell those that lose it at the edges.
        let held = self.held_frets(at, last, pair);
        self.keep_sync_points(|song| {
            let mut changes = Vec::new();
            for measure in at.measure.get()..=last.get() {
                let bar = BeatPosition {
                    measure: MeasureIndex::new(measure),
                    ..at
                };
                let Some(stored) = song.bar_of(bar) else {
                    continue;
                };
                let beats = |voice: VoiceIndex| {
                    let voice = stored.voices.get(voice.get());
                    let beats = voice.map_or(&[][..], |voice| &voice.beats);
                    if has_music(beats) {
                        beats.to_vec()
                    } else {
                        Vec::new()
                    }
                };
                let [own, others] = pair.map(beats);
                if own.is_empty() && others.is_empty() {
                    continue;
                }
                let written = vec![(at.voice, others), (other, own)];
                match song.write_voices(bar, written) {
                    Ok(change) => changes.push(change),
                    Err(error) => {
                        song.undo_all(&changes);
                        return Err(error);
                    }
                }
            }
            let struck = song.lost_ties(&held, at, last, pair);
            if !struck.is_empty() {
                match song.replace_notes(struck) {
                    Ok(change) => changes.push(change),
                    Err(error) => {
                        song.undo_all(&changes);
                        return Err(error);
                    }
                }
            }
            Ok(Change::batch(changes))
        })
    }

    /// The first and the last bar that must be swapped along with the bars `at.measure` to
    /// `last` for no joined notes of `voices` to be cut apart.
    pub(super) fn joined_bars(
        &self,
        at: BeatPosition,
        last: MeasureIndex,
        voices: [VoiceIndex; 2],
    ) -> (MeasureIndex, MeasureIndex) {
        let mut reach = (at.measure, last);
        let mut open: Vec<usize> = (at.measure.get()..=last.get()).collect();
        while !open.is_empty() {
            let mut notes: Vec<Place> = Vec::new();
            for measure in open.drain(..) {
                for voice in voices {
                    let bar = BeatPosition {
                        measure: MeasureIndex::new(measure),
                        voice,
                        ..at
                    };
                    let beats = self.measure_at(bar).and_then(|bar| bar.voice(voice));
                    for beat in beats.iter().flat_map(|voice| voice.beats()) {
                        let place = BeatPosition {
                            beat: beat.index(),
                            ..bar
                        };
                        let strings = beat.notes().filter_map(|note| note.string().ok());
                        notes.extend(strings.map(|string| (place, string)));
                    }
                }
            }
            let (from, to) = reach;
            for (place, _) in self.joined_notes(&notes) {
                reach.0 = reach.0.min(place.measure);
                reach.1 = reach.1.max(place.measure);
            }
            open.extend(reach.0.get()..from.get());
            open.extend(to.get().saturating_add(1)..=reach.1.get());
        }
        reach
    }

    /// Why [`Self::swap_voices`] would do nothing, if it would.
    pub fn voice_swap_problem(
        &self,
        at: BeatPosition,
        last: MeasureIndex,
        other: VoiceIndex,
    ) -> Option<ModelError> {
        let problem = |text: String| Some(ModelError::Invalid(text));
        if at.voice == other || at.voice.get().max(other.get()) >= MAX_VOICES {
            return problem(format!(
                "two different voices from 1 to {MAX_VOICES} are swapped"
            ));
        }
        let music = (at.measure.get()..=last.get()).any(|measure| {
            let bar = BeatPosition {
                measure: MeasureIndex::new(measure),
                ..at
            };
            self.bar_of(bar).is_some_and(|bar| {
                [at.voice, other].iter().any(|voice| {
                    let voice = bar.voices.get(voice.get());
                    voice.is_some_and(|voice| has_music(&voice.beats))
                })
            })
        });
        if music {
            return None;
        }
        let (first, last) = (
            at.measure.get().saturating_add(1),
            last.get().saturating_add(1),
        );
        let bars = if first == last {
            format!("bar {first}")
        } else {
            format!("bars {first} to {last}")
        };
        problem(format!(
            "neither {} nor {other} has notes in {bars}",
            at.voice
        ))
    }

    /// Moves `notes` to the voice `to`, where they keep their time and their length; rests
    /// take their places. Notes joined with them by a tie, a hammer-on, a pull-off or a slide
    /// move along. Where `to` has a beat of the same length at that time, they join it as a
    /// chord. Where it plays anything else, or a string is taken, nothing moves.
    pub fn move_to_voice(&mut self, notes: &[Place], to: VoiceIndex) -> Result<Change, ModelError> {
        let bars = self.voice_move(notes, to)?;
        self.keep_sync_points(|song| {
            let mut changes = Vec::new();
            for (bar, written) in bars {
                match song.write_voices(bar, written) {
                    Ok(change) => changes.push(change),
                    Err(error) => {
                        song.undo_all(&changes);
                        return Err(error);
                    }
                }
            }
            Ok(Change::batch(changes))
        })
    }

    /// Merges `voices` into the first voice in the bars from `at.measure` to `last` of one
    /// staff: their notes go there as with [`Self::move_to_voice`], and the rests they leave
    /// disappear. Where a bar is in the way nothing changes, and the error names every one.
    pub fn clear_voices(
        &mut self,
        at: BeatPosition,
        last: MeasureIndex,
        voices: &[VoiceIndex],
    ) -> Result<Change, ModelError> {
        let first = VoiceIndex::new(0);
        let last = last.min(MeasureIndex::new(self.measure_count().saturating_sub(1)));
        self.keep_sync_points(|song| {
            let mut changes = Vec::new();
            for &voice in voices.iter().filter(|voice| **voice != first) {
                let notes = song.notes_of_voice(at, last, voice);
                let moved = if notes.is_empty() {
                    Ok(None)
                } else {
                    song.move_to_voice(&notes, first).map(Some)
                };
                let done = moved.and_then(|change| {
                    changes.extend(change);
                    for measure in at.measure.get()..=last.get() {
                        let bar = BeatPosition {
                            measure: MeasureIndex::new(measure),
                            ..at
                        };
                        changes.extend(song.drop_rests(bar, voice)?);
                    }
                    Ok(())
                });
                if let Err(error) = done {
                    song.undo_all(&changes);
                    return Err(song.bars_in_the_way(at, last, voices).unwrap_or(error));
                }
            }
            if changes.is_empty() {
                return Err(ModelError::Invalid("only voice 1 is used there".to_owned()));
            }
            Ok(Change::batch(changes))
        })
    }

    /// The notes of `voice` in the bars from `at.measure` to `last`.
    fn notes_of_voice(
        &self,
        at: BeatPosition,
        last: MeasureIndex,
        voice: VoiceIndex,
    ) -> Vec<Place> {
        let mut notes = Vec::new();
        for measure in at.measure.get()..=last.get() {
            let bar = BeatPosition {
                measure: MeasureIndex::new(measure),
                voice,
                ..at
            };
            let beats = self.measure_at(bar).and_then(|bar| bar.voice(voice));
            for beat in beats.iter().flat_map(|voice| voice.beats()) {
                let place = BeatPosition {
                    beat: beat.index(),
                    ..bar
                };
                let strings = beat.notes().filter_map(|note| note.string().ok());
                notes.extend(strings.map(|string| (place, string)));
            }
        }
        notes
    }

    /// Takes the beats without notes of `voice` out of a bar. A sound or tempo change at one
    /// goes to the first voice's beat at that time; `None` when the voice is unused there.
    fn drop_rests(
        &mut self,
        bar: BeatPosition,
        voice: VoiceIndex,
    ) -> Result<Option<Change>, ModelError> {
        let Some(stored) = self.bar_of(bar) else {
            return Ok(None);
        };
        let left = placed(stored.voices.get(voice.get()))?;
        if left.is_empty() || left.iter().any(|own| !own.beat.notes.is_empty()) {
            return Ok(None);
        }
        let mut written = vec![(voice, Vec::new())];
        let mut beats = placed(stored.voices.first())?;
        let mut given = false;
        for own in left {
            let Some(change) = own.beat.effect.mix_table_change else {
                continue;
            };
            let free = beats.iter_mut().find(|there| {
                let effect = &there.beat.effect;
                there.from == own.from
                    && !there.beat.grace
                    && effect
                        .mix_table_change
                        .as_ref()
                        .is_none_or(|own| *own == change)
            });
            let Some(there) = free else {
                return Err(ModelError::Invalid(format!(
                    "{}: {voice} has a sound or tempo change at a rest, and voice 1 no beat for it",
                    bar.measure
                )));
            };
            there.beat.effect.mix_table_change = Some(change);
            given = true;
        }
        if given {
            let beats = beats.into_iter().map(|own| own.beat).collect();
            written.push((VoiceIndex::new(0), beats));
        }
        self.write_voices(bar, written).map(Some)
    }

    /// Every bar whose notes in one of `voices` cannot go to the first voice: why the first
    /// one cannot, and the numbers of the others.
    fn bars_in_the_way(
        &self,
        at: BeatPosition,
        last: MeasureIndex,
        voices: &[VoiceIndex],
    ) -> Option<ModelError> {
        let first = VoiceIndex::new(0);
        let mut found: Option<String> = None;
        let mut others: Vec<String> = Vec::new();
        for measure in at.measure.get()..=last.get() {
            let bar = BeatPosition {
                measure: MeasureIndex::new(measure),
                ..at
            };
            let problem = voices.iter().find_map(|&voice| {
                let notes = self.notes_of_voice(bar, bar.measure, voice);
                let notes = Some(notes).filter(|notes| !notes.is_empty() && voice != first)?;
                self.voice_move_problem(&notes, first)
            });
            match (problem, &found) {
                (Some(ModelError::Invalid(why)), None) => found = Some(why),
                (Some(_), Some(_)) => others.push(measure.saturating_add(1).to_string()),
                _ => {}
            }
        }
        let why = found?;
        Some(ModelError::Invalid(match others.as_slice() {
            [] => why,
            [one] => format!("{why}, also in bar {one}"),
            several => format!("{why}, also in bars {}", several.join(", ")),
        }))
    }

    /// Why [`Self::move_to_voice`] would fail, if it would.
    pub fn voice_move_problem(&self, notes: &[Place], to: VoiceIndex) -> Option<ModelError> {
        self.voice_move(notes, to).err()
    }

    /// The bars [`Self::move_to_voice`] writes, each with its new voices.
    #[allow(clippy::type_complexity)]
    fn voice_move(
        &self,
        notes: &[Place],
        to: VoiceIndex,
    ) -> Result<Vec<(BeatPosition, Vec<(VoiceIndex, Vec<GpBeat>)>)>, ModelError> {
        if to.get() >= MAX_VOICES {
            return Err(ModelError::Invalid(format!(
                "a bar has the voices 1 to {MAX_VOICES}"
            )));
        }
        // By bar and voice: the strings that go, by beat.
        let mut bars: BTreeMap<BeatPosition, BTreeMap<usize, BTreeSet<i8>>> = BTreeMap::new();
        for (at, string) in self.joined_notes(notes) {
            if at.voice == to {
                continue;
            }
            let bar = BeatPosition {
                beat: BeatIndex::new(0),
                ..at
            };
            let string = i8::try_from(string.get()).unwrap_or(i8::MAX);
            let beats = bars.entry(bar).or_default();
            beats.entry(at.beat.get()).or_default().insert(string);
        }
        if bars.is_empty() {
            return Err(ModelError::Invalid(format!(
                "no note there to move to {to}"
            )));
        }
        let mut written: BTreeMap<BeatPosition, Vec<(VoiceIndex, Vec<GpBeat>)>> = BTreeMap::new();
        for (from, beats) in bars {
            let bar = BeatPosition {
                voice: VoiceIndex::new(0),
                ..from
            };
            let voices = written.entry(bar).or_default();
            let before = voices.iter().find(|(voice, _)| *voice == to);
            let before = before.map(|(_, beats)| GpVoice {
                beats: beats.clone(),
                ..GpVoice::default()
            });
            let (own, others) = self.moved_in_bar(from, &beats, to, before)?;
            voices.retain(|(voice, _)| *voice != to);
            voices.extend([(from.voice, own), (to, others)]);
        }
        Ok(written.into_iter().collect())
    }

    /// The voice `from.voice` of a bar without the notes on the strings of `moved`, and `to`
    /// (as it is in `before`, when it was written already) with them.
    fn moved_in_bar(
        &self,
        from: BeatPosition,
        moved: &BTreeMap<usize, BTreeSet<i8>>,
        to: VoiceIndex,
        before: Option<GpVoice>,
    ) -> Result<(Vec<GpBeat>, Vec<GpBeat>), ModelError> {
        let missing = || ModelError::Invalid(format!("{from}: no such beat"));
        let bar = self.bar_of(from).ok_or_else(missing)?;
        let signature = TimeSignature::from_gp(&bar.time_signature)?;
        // A pickup bar lasts as long as its longest voice with notes: rests up to the time
        // signature would make it longer, and everything after it later.
        let whole = signature.measure_length();
        let length = self.bar_length(from.measure).unwrap_or(whole);
        let source = bar.voices.get(from.voice.get()).ok_or_else(missing)?;
        // Beat numbers count placeholders, which `placed` leaves out.
        let numbers: Vec<usize> = (0..)
            .zip(&source.beats)
            .filter(|(_, beat)| beat.status != BeatStatus::Empty)
            .map(|(number, _)| number)
            .collect();
        let old = placed(Some(source))?;
        let mut stay: Vec<Placed> = Vec::new();
        let mut go: Vec<Placed> = Vec::new();
        // Grace notes go with the note of the beat they lead to, and take it along.
        let mut graces: Vec<(Placed, BTreeSet<i8>)> = Vec::new();
        for (number, own) in numbers.into_iter().zip(&old) {
            let asked = moved.get(&number).cloned().unwrap_or_default();
            if own.beat.grace {
                graces.push((own.clone(), asked));
                continue;
            }
            let has: BTreeSet<i8> = own.beat.notes.iter().map(|note| note.string).collect();
            let mut strings = asked;
            for string in graces.iter().flat_map(|(_, strings)| strings) {
                if has.contains(string) {
                    strings.insert(*string);
                } else {
                    strings.extend(&has);
                }
            }
            let whole = !strings.is_empty() && has.is_subset(&strings);
            // Grace notes are played one after the other, so those of a beat stay together:
            // the ones in beats of their own, and the ones written on its notes (GP5).
            let run = graces.iter().flat_map(|(grace, _)| &grace.beat.notes);
            let own_run = own
                .beat
                .notes
                .iter()
                .filter(|note| note.effect.grace.is_some());
            let run = run
                .chain(own_run)
                .map(|note| strings.contains(&note.string));
            let run: BTreeSet<bool> = run.collect();
            if !whole && run.len() > 1 {
                return Err(ModelError::Invalid(format!(
                    "{}: the grace notes there belong to the whole chord",
                    from.measure
                )));
            }
            for (grace, _) in std::mem::take(&mut graces) {
                split(grace, &strings, whole, &mut stay, &mut go);
            }
            split(own.clone(), &strings, whole, &mut stay, &mut go);
        }
        stay.extend(graces.into_iter().map(|(grace, _)| grace));
        if go.is_empty() {
            return Err(ModelError::Invalid(format!(
                "{from}: no note there to move to {to}"
            )));
        }
        let gone: Vec<(Duration, Duration)> = go
            .iter()
            .filter(|own| !own.beat.grace)
            .map(|own| (own.from, own.to))
            .collect();
        let no_rests = || {
            ModelError::Invalid(format!(
                "{}: no rests fit between the notes there",
                from.measure
            ))
        };
        let own = assemble(stay, &old, &gone, signature, length).ok_or_else(no_rests)?;

        let there = before.as_ref().or_else(|| bar.voices.get(to.get()));
        let others = with_beats(there, go, signature, length)
            .map_err(|why| ModelError::Invalid(format!("{}: {to} {why}", from.measure)))?;
        Ok((own, others))
    }

    /// Gives voices of the bar at `at` new beats. One without music becomes unused, the first
    /// one a bar of rests.
    fn write_voices(
        &mut self,
        at: BeatPosition,
        voices: Vec<(VoiceIndex, Vec<GpBeat>)>,
    ) -> Result<Change, ModelError> {
        let change = self.edit_measure_at(at, |measure| {
            let previous = measure.voices.clone();
            for (voice, mut beats) in voices {
                let index = voice.get();
                if !has_music(&beats) {
                    beats = if index == 0 {
                        rests_for(&measure.time_signature)?
                    } else {
                        Vec::new()
                    };
                }
                if index >= measure.voices.len() {
                    if beats.is_empty() {
                        continue;
                    }
                    let count = index.saturating_add(1);
                    measure.voices.resize_with(count, GpVoice::default);
                }
                if let Some(slot) = measure.voices.get_mut(index) {
                    slot.beats = beats;
                }
            }
            Ok(Change {
                kind: ChangeKind::BarVoices { at, previous },
            })
        })?;
        let first = BeatPosition {
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
            ..at
        };
        super::beat_anchors::rewritten(self, first);
        Ok(change)
    }

    /// What every tied note of two voices holds, in the bars from `at` to one after `last`.
    fn held_frets(
        &self,
        at: BeatPosition,
        last: MeasureIndex,
        voices: [VoiceIndex; 2],
    ) -> BTreeMap<Place, Option<i16>> {
        let mut held = BTreeMap::new();
        for measure in at.measure.get()..=last.get().saturating_add(1) {
            for voice in voices {
                let bar = BeatPosition {
                    measure: MeasureIndex::new(measure),
                    voice,
                    ..at
                };
                let beats = self.measure_at(bar).and_then(|bar| bar.voice(voice));
                for beat in beats.iter().flat_map(|voice| voice.beats()) {
                    let place = BeatPosition {
                        beat: beat.index(),
                        ..bar
                    };
                    for note in beat.notes().filter(|note| note.kind() == NoteKind::Tie) {
                        if let Ok(string) = note.string() {
                            held.insert((place, string), self.held_fret((place, string)));
                        }
                    }
                }
            }
        }
        held
    }

    /// The fret of the struck note the tied note at `place` holds. `None` when the beat
    /// before has no note on its string, or when the voice is not used in the bar before: it
    /// is then played by itself, at its own fret.
    fn held_fret(&self, (at, string): Place) -> Option<i16> {
        let mut before = self.beat_before(at);
        let mut bar = at.measure.get();
        while let Some(here) = before {
            let beat = self.beat(here)?;
            if !beat.is_grace() && beat.kind() != BeatKind::Empty {
                if bar > here.measure.get().saturating_add(1) {
                    return None;
                }
                bar = here.measure.get();
                let note = self.note_on(here, string)?;
                if note.kind() != NoteKind::Tie {
                    return note.fret().ok().map(|fret| fret.get().into());
                }
            }
            before = self.beat_before(here);
        }
        None
    }

    /// After a swap: the beats whose tied notes no longer hold what they held, with those
    /// notes struck.
    fn lost_ties(
        &self,
        held: &BTreeMap<Place, Option<i16>>,
        at: BeatPosition,
        last: MeasureIndex,
        [one, other]: [VoiceIndex; 2],
    ) -> Vec<(BeatPosition, Vec<GpNote>)> {
        let mut struck: BTreeMap<BeatPosition, Vec<GpNote>> = BTreeMap::new();
        for (&(place, string), &fret) in held {
            let mut now = place;
            if (at.measure..=last).contains(&place.measure) {
                now.voice = if place.voice == one { other } else { one };
            }
            if self.held_fret((now, string)) == fret {
                continue;
            }
            let stored = self.bar_of(now).and_then(|bar| {
                let voice = bar.voices.get(now.voice.get())?;
                voice.beats.get(now.beat.get())
            });
            let Some(beat) = stored else {
                continue;
            };
            let notes = struck.entry(now).or_insert_with(|| beat.notes.clone());
            let string = i8::try_from(string.get()).unwrap_or(i8::MAX);
            for note in notes.iter_mut().filter(|note| note.string == string) {
                note.kind = gscore_gp::NoteType::Normal;
                note.value = fret.unwrap_or(note.value);
            }
        }
        struck.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::{Fret, StringNumber, TrackIndex};
    use crate::testing::{self, TestNote};
    use crate::{NoteEffect, StaffIndex, differences};

    fn at(measure: usize, voice: usize, beat: usize) -> BeatPosition {
        BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(measure),
            voice: VoiceIndex::new(voice),
            beat: BeatIndex::new(beat),
        }
    }

    fn string(number: u8) -> StringNumber {
        StringNumber::new(number).unwrap()
    }

    fn voice(number: usize) -> VoiceIndex {
        VoiceIndex::new(number)
    }

    /// A voice of a bar: `6:3+1:5/4` for a chord of quarter length, `-/4` for a rest, `~`
    /// before a tied note.
    fn shown(song: &Song, measure: usize, voice: usize) -> String {
        let bar = song.measure_at(at(measure, voice, 0)).unwrap();
        let Some(view) = bar.voice(VoiceIndex::new(voice)) else {
            return String::new();
        };
        let beats = view.beats().map(|beat| {
            let notes: Vec<String> = beat
                .notes()
                .map(|note| {
                    let tie = if note.kind() == NoteKind::Tie {
                        "~"
                    } else {
                        ""
                    };
                    let string = note.string().unwrap().get();
                    format!("{tie}{string}:{}", note.fret().unwrap().get())
                })
                .collect();
            let notes = if notes.is_empty() {
                "-".to_owned()
            } else {
                notes.join("+")
            };
            let value = beat.note_value().unwrap().to_string();
            format!("{notes}{}", value.trim_start_matches('1'))
        });
        beats.collect::<Vec<_>>().join(" ")
    }

    fn eighths_over_bass() -> Song {
        let both = [TestNote::new(6, 3), TestNote::new(1, 5)];
        let high = [TestNote::new(1, 7)];
        testing::song_with_notes(&[(4, &both), (4, &high), (4, &both), (4, &high)]).unwrap()
    }

    fn undone(before: &Song, song: &mut Song, change: &Change) {
        song.revert(change).unwrap();
        assert!(differences(before, song).is_empty());
    }

    #[test]
    fn the_bass_of_chords_goes_to_the_second_voice_with_rests_between() {
        let mut song = eighths_over_bass();
        let before = song.clone();
        let bass = [(at(0, 0, 0), string(6)), (at(0, 0, 2), string(6))];
        let change = song.move_to_voice(&bass, voice(1)).unwrap();
        assert_eq!(shown(&song, 0, 0), "1:5/4 1:7/4 1:5/4 1:7/4");
        assert_eq!(shown(&song, 0, 1), "6:3/4 -/4 6:3/4 -/4");
        // Back again they join as chords, and the second voice is unused.
        let mut back = song.clone();
        let bass = [(at(0, 1, 0), string(6)), (at(0, 1, 2), string(6))];
        let _ = back.move_to_voice(&bass, voice(0)).unwrap();
        assert_eq!(shown(&back, 0, 1), "");
        assert_eq!(shown(&back, 0, 0), "1:5+6:3/4 1:7/4 1:5+6:3/4 1:7/4");
        undone(&before, &mut song, &change);
    }

    #[test]
    fn whole_beats_leave_rests_and_all_of_them_a_bar_of_rest() {
        let mut song = eighths_over_bass();
        let _ = song
            .move_to_voice(&[(at(0, 0, 3), string(1))], voice(2))
            .unwrap();
        assert_eq!(shown(&song, 0, 0), "6:3+1:5/4 1:7/4 6:3+1:5/4 -/4");
        assert_eq!(shown(&song, 0, 1), "");
        assert_eq!(shown(&song, 0, 2), "-/2 -/4 1:7/4");
        let one = [TestNote::new(1, 5)];
        let mut song = testing::song_with_notes(&[(4, &one), (4, &one), (2, &one)]).unwrap();
        let all = [0, 1, 2].map(|beat| (at(0, 0, beat), string(1)));
        let _ = song.move_to_voice(&all, voice(1)).unwrap();
        assert_eq!(shown(&song, 0, 0), "-/1");
        assert_eq!(shown(&song, 0, 1), "1:5/4 1:5/4 1:5/2");
    }

    #[test]
    fn a_pickup_bar_stays_as_long_as_it_was() {
        let both = [TestNote::new(6, 3), TestNote::new(1, 5)];
        let mut pickup = testing::song_with_notes(&[(4, &both), (8, &both)]).unwrap();
        let _ = pickup.set_pickup(true).unwrap();
        let first = MeasureIndex::new(0);
        let length = pickup.bar_length(first);
        assert_eq!(length, Some(Duration::new(3, 8).unwrap()));
        // The second voice is unused, or has the rests of a whole bar, which nobody hears.
        let mut rests = pickup.clone();
        let whole = NoteValue::new(1, 0, None).unwrap();
        let _ = rests.insert_beat(at(0, 1, 0), whole).unwrap();
        assert_eq!(rests.bar_length(first), length);
        for (mut song, name) in [(pickup, "unused"), (rests, "rests")] {
            let before = song.clone();
            for (notes, stay, go) in [
                (&[0][..], "1:5/4 6:3+1:5/8", "6:3/4 -/8"),
                (&[0, 1], "1:5/4 1:5/8", "6:3/4 6:3/8"),
            ] {
                let bass: Vec<_> = notes.iter().map(|n| (at(0, 0, *n), string(6))).collect();
                let change = song.move_to_voice(&bass, voice(1)).unwrap();
                assert_eq!(shown(&song, 0, 0), stay, "{name}");
                assert_eq!(shown(&song, 0, 1), go, "{name}");
                assert_eq!(song.bar_length(first), length, "{name}");
                undone(&before, &mut song, &change);
            }
        }
    }

    #[test]
    fn a_tie_over_a_bar_without_notes_stays_one_when_voices_are_swapped() {
        let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
        let fret = Fret::new(3).unwrap();
        let _ = song.set_note(at(0, 0, 3), string(6), fret).unwrap();
        for beat in [0, 1] {
            let _ = song.set_note(at(1, 0, beat), string(6), fret).unwrap();
            let _ = song.set_note_tie(at(1, 0, beat), string(6), true).unwrap();
        }
        let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
        assert_eq!(shown(&song, 2, 0), "~6:3/4 ~6:3/4 -/4 -/4");
        let last = MeasureIndex::new(2);
        let _ = song.swap_voices(at(0, 0, 0), last, voice(1)).unwrap();
        assert_eq!(shown(&song, 1, 1), "");
        assert_eq!(shown(&song, 2, 1), "~6:3/4 ~6:3/4 -/4 -/4");
    }

    #[test]
    fn another_rhythm_or_a_taken_string_moves_nothing() {
        let mut song = eighths_over_bass();
        let half = NoteValue::new(2, 0, None).unwrap();
        let _ = song.insert_beat(at(0, 1, 0), half).unwrap();
        let fret = Fret::new(2).unwrap();
        let _ = song.set_note(at(0, 1, 0), string(4), fret).unwrap();
        let before = song.clone();
        let bass = [(at(0, 0, 0), string(6))];
        let why = song.move_to_voice(&bass, voice(1)).unwrap_err();
        assert!(why.to_string().contains("another rhythm"), "{why}");
        assert!(differences(&before, &song).is_empty());
        // Where the second voice rests, there is room.
        let _ = song
            .move_to_voice(&[(at(0, 0, 2), string(6))], voice(1))
            .unwrap();
        assert_eq!(shown(&song, 0, 1), "4:2/2 6:3/4 -/4");
        let why = song.voice_move_problem(&[(at(0, 1, 1), string(6))], voice(1));
        assert!(why.unwrap().to_string().contains("no note"));
        // The same string twice.
        let _ = song.set_note(at(0, 0, 2), string(6), fret).unwrap();
        let why = song.voice_move_problem(&[(at(0, 1, 1), string(6))], voice(0));
        assert!(why.unwrap().to_string().contains("string 6"));
    }

    #[test]
    fn a_triplet_note_leaves_a_triplet_rest() {
        let one = [TestNote::new(1, 5)];
        let mut song =
            testing::song_with_notes(&[(8, &one), (8, &one), (8, &one), (4, &one), (2, &one)])
                .unwrap();
        let triplet = NoteValue::new(8, 0, Some((3, 2))).unwrap();
        for beat in 0..3 {
            let _ = song.set_duration(at(0, 0, beat), triplet).unwrap();
        }
        let _ = song
            .move_to_voice(&[(at(0, 0, 1), string(1))], voice(1))
            .unwrap();
        assert_eq!(
            shown(&song, 0, 0),
            "1:5/8*3:2 -/8*3:2 1:5/8*3:2 1:5/4 1:5/2"
        );
        assert_eq!(shown(&song, 0, 1), "-/8*3:2 1:5/8*3:2 -/8*3:2 -/4 -/2");
    }

    #[test]
    fn effects_of_the_beat_go_along_and_grace_notes_stay_together() {
        let mut song = eighths_over_bass();
        let fade = crate::BeatEffect::FadeIn(true);
        let _ = song.set_beat_effect(at(0, 0, 0), fade).unwrap();
        let bass = [(at(0, 0, 0), string(6))];
        let _ = song.move_to_voice(&bass, voice(1)).unwrap();
        for own in 0..2 {
            let beat = song.beat(at(0, own, 0)).unwrap();
            assert_eq!(beat.fade(), Some(crate::Fade::In), "voice {own}");
        }
        // The other way round, the faded beat does not join one without the fade.
        let none = crate::BeatEffect::FadeIn(false);
        let _ = song.set_beat_effect(at(0, 0, 0), none).unwrap();
        let why = song.voice_move_problem(&[(at(0, 1, 0), string(6))], voice(0));
        assert!(why.unwrap().to_string().contains("other effects"));
    }

    #[test]
    fn tied_and_hammered_notes_go_along() {
        let one = [TestNote::new(1, 5)];
        let two = [TestNote::new(1, 7)];
        let mut song = testing::song_with_notes(&[(4, &one), (4, &two), (2, &two)]).unwrap();
        let _ = song
            .set_note_effect(at(0, 0, 0), string(1), NoteEffect::Hammer(true))
            .unwrap();
        let _ = song.set_note_tie(at(0, 0, 2), string(1), true).unwrap();
        let _ = song
            .move_to_voice(&[(at(0, 0, 1), string(1))], voice(1))
            .unwrap();
        assert_eq!(shown(&song, 0, 1), "1:5/4 1:7/4 ~1:7/2");
        assert_eq!(shown(&song, 0, 0), "-/1");
    }

    #[test]
    fn swapping_twice_is_as_before() {
        let mut song = eighths_over_bass();
        let bass = [(at(0, 0, 0), string(6))];
        let _ = song.move_to_voice(&bass, voice(1)).unwrap();
        let before = song.clone();
        let bar = MeasureIndex::new(0);
        let change = song.swap_voices(at(0, 0, 0), bar, voice(1)).unwrap();
        assert_eq!(shown(&song, 0, 0), shown(&before, 0, 1));
        assert_eq!(shown(&song, 0, 1), shown(&before, 0, 0));
        let mut twice = song.clone();
        let _ = twice.swap_voices(at(0, 0, 0), bar, voice(1)).unwrap();
        assert!(differences(&before, &twice).is_empty());
        undone(&before, &mut song, &change);
        // With an unused voice: the first one rests, and it comes back.
        let mut song = eighths_over_bass();
        let _ = song.swap_voices(at(0, 0, 0), bar, voice(3)).unwrap();
        assert_eq!(shown(&song, 0, 0), "-/1");
        assert_eq!(shown(&song, 0, 3), shown(&eighths_over_bass(), 0, 0));
        let _ = song.swap_voices(at(0, 3, 0), bar, voice(0)).unwrap();
        assert_eq!(shown(&song, 0, 0), shown(&eighths_over_bass(), 0, 0));
        assert_eq!(shown(&song, 0, 3), "");
        assert!(song.swap_voices(at(0, 1, 0), bar, voice(2)).is_err());
        assert!(song.swap_voices(at(0, 0, 0), bar, voice(0)).is_err());
    }

    #[test]
    fn a_swap_takes_the_bars_a_tie_reaches_into() {
        let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
        let whole = NoteValue::new(1, 0, None).unwrap();
        for measure in 0..3 {
            for _ in 0..3 {
                let _ = song.delete_beat(at(measure, 0, 1)).unwrap();
            }
            let _ = song.set_duration(at(measure, 0, 0), whole).unwrap();
            let fret = Fret::new(5).unwrap();
            let _ = song.set_note(at(measure, 0, 0), string(1), fret).unwrap();
        }
        for measure in 1..3 {
            let _ = song
                .set_note_tie(at(measure, 0, 0), string(1), true)
                .unwrap();
        }
        let before = song.clone();
        let middle = MeasureIndex::new(1);
        let change = song.swap_voices(at(1, 0, 0), middle, voice(1)).unwrap();
        // The note is held through all three bars: they are swapped together.
        assert_eq!(shown(&song, 0, 1), "1:5/1");
        assert!(shown(&song, 1, 1).starts_with("~1:5"));
        assert!(shown(&song, 2, 1).starts_with("~1:5"));
        undone(&before, &mut song, &change);
        // Without the tie into the last bar, that one stays as it is.
        let _ = song.set_note_tie(at(2, 0, 0), string(1), false).unwrap();
        let _ = song.swap_voices(at(1, 0, 0), middle, voice(1)).unwrap();
        assert!(shown(&song, 1, 1).starts_with("~1:5"));
        assert_eq!(shown(&song, 2, 0), "1:5/1");
    }

    fn clear(song: &mut Song, last: usize, voices: &[usize]) -> Result<Change, ModelError> {
        let voices: Vec<VoiceIndex> = voices.iter().copied().map(voice).collect();
        song.clear_voices(at(0, 0, 0), MeasureIndex::new(last), &voices)
    }

    #[test]
    fn cleared_voices_merge_into_the_first_one_and_their_rests_disappear() {
        let original = eighths_over_bass();
        let mut song = original.clone();
        let _ = song
            .move_to_voice(&[(at(0, 0, 0), string(6))], voice(1))
            .unwrap();
        let _ = song
            .move_to_voice(&[(at(0, 0, 2), string(6))], voice(2))
            .unwrap();
        let before = song.clone();
        let change = clear(&mut song, 0, &[1]).unwrap();
        assert_eq!(shown(&song, 0, 1), "");
        assert_ne!(shown(&song, 0, 2), "", "only the voice asked for");
        undone(&before, &mut song, &change);
        let change = clear(&mut song, 0, &[1, 2, 3]).unwrap();
        let notes = |song: &Song| {
            let mut beats: Vec<Vec<String>> = Vec::new();
            for beat in shown(song, 0, 0).split(' ') {
                let mut notes: Vec<String> = beat.split(['+', '/']).map(str::to_owned).collect();
                notes.sort();
                beats.push(notes);
            }
            beats
        };
        assert_eq!(notes(&song), notes(&original));
        assert_eq!((shown(&song, 0, 1), shown(&song, 0, 2)), Default::default());
        undone(&before, &mut song, &change);
        // Only rests are left of a voice: they go, and the first voice stays as it is.
        let _ = clear(&mut song, 0, &[2]).unwrap();
        let first = shown(&song, 0, 0);
        let bass = (0..4).find(|beat| song.note_on(at(0, 1, *beat), string(6)).is_some());
        let _ = song.clear_note(at(0, 1, bass.unwrap()), string(6)).unwrap();
        assert!(shown(&song, 0, 1).starts_with('-'));
        let _ = clear(&mut song, 0, &[1]).unwrap();
        assert_eq!(
            (shown(&song, 0, 0), shown(&song, 0, 1)),
            (first, String::new())
        );
        assert!(clear(&mut song, 0, &[1, 2, 3]).is_err(), "nothing is left");
    }

    /// Where the first voice plays another rhythm nothing changes, in no bar; the error names
    /// all of them.
    #[test]
    fn a_rhythm_in_the_way_keeps_every_bar() {
        let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
        let fret = Fret::new(5).unwrap();
        for measure in 0..4 {
            let _ = song.set_note(at(measure, 0, 0), string(6), fret).unwrap();
            let _ = song
                .move_to_voice(&[(at(measure, 0, 0), string(6))], voice(1))
                .unwrap();
        }
        let half = NoteValue::new(2, 0, None).unwrap();
        for measure in [1, 3] {
            let _ = song.set_note(at(measure, 0, 0), string(1), fret).unwrap();
            let _ = song.set_duration(at(measure, 0, 0), half).unwrap();
        }
        let before = song.clone();
        let error = clear(&mut song, 3, &[1, 2, 3]).unwrap_err().to_string();
        assert!(error.contains("another rhythm"), "{error}");
        assert!(error.ends_with("also in bar 4"), "{error}");
        assert!(differences(&before, &song).is_empty());
        let _ = clear(&mut song, 0, &[1]).unwrap();
        assert!(shown(&song, 0, 0).starts_with("6:5/4"));
    }

    /// A rest with a text is no rhythm either: the text stays at its time.
    #[test]
    fn a_rest_with_a_text_makes_room() {
        let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
        let fret = Fret::new(5).unwrap();
        let _ = song.set_note(at(0, 0, 1), string(6), fret).unwrap();
        let _ = song
            .move_to_voice(&[(at(0, 0, 1), string(6))], voice(1))
            .unwrap();
        for _ in 0..8 {
            if song.delete_beat(at(0, 0, 1)).is_err() {
                break;
            }
        }
        let whole = NoteValue::new(1, 0, None).unwrap();
        let _ = song.set_duration(at(0, 0, 0), whole).unwrap();
        let _ = song.set_beat_text(at(0, 0, 0), "Solo").unwrap();
        let before = song.clone();
        let change = clear(&mut song, 0, &[1]).unwrap();
        assert_eq!(shown(&song, 0, 0), "-/4 6:5/4 -/2");
        assert_eq!(song.beat(at(0, 0, 0)).unwrap().text(), "Solo");
        undone(&before, &mut song, &change);
    }
}
