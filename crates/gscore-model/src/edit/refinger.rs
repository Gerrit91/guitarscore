//! Notes moved to another part of the neck: each to a string asked for where its pitch lies in
//! the frets asked for, or as near to them as it can be played.
//!
//! The strings of a voice's notes are chosen together, beat after beat: notes joined by a
//! tie, a hammer-on, a pull-off or a slide share a string, a chord's notes each have their
//! own within a hand's span, and the hand moves no further than it must.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{Note as GpNote, NoteType};

use super::Change;
use super::strings::{Place, place_on};
use crate::duration::Duration;
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{BeatPosition, MeasureIndex, StaffIndex, StringNumber, TrackIndex};
use crate::song::Song;
use crate::views::NoteKind;

/// What a beat costs for each fret its notes are outside the range, on average: a chord
/// weighs no more than a note.
const OUTSIDE: f32 = 1.0;
/// How many frets a string that was not asked for counts as: more than any way along the neck.
const OFF_STRING: i32 = 40;
/// What it costs to leave the note's string, for each string: only to settle a tie, so
/// notes that lie in the range stay where they are.
const OTHER_STRING: f32 = 0.1;
/// The same for a dead note, which sounds alike on every string.
const DEAD_NOTE: f32 = 0.5;
/// The widest span of a chord's fretted notes, and what each fret beyond it costs.
const SPAN: i32 = 4;
const WIDE: f32 = 4.0;
/// How far the hand reaches without moving, and what each fret further costs: as much as a
/// fret outside the range, so the hand does not jump there and back for a single beat.
const REACH: f32 = 3.0;
const MOVE: f32 = 1.0;
/// What a note costs that is played again in the next beat, on another string.
const REPEATED: f32 = 1.0;
/// What a note costs on a string that another voice plays at the same time: more than any
/// way of the hand.
const TAKEN: f32 = 40.0;
/// From this fret up the lower strings are avoided: they are hard to reach over the body, and
/// out of tune there. What each fret from there costs.
const BODY: i32 = 17;
const OVER_BODY: f32 = 0.5;
/// How high the hand may be for an open string to be at hand, and what each fret beyond it
/// costs.
const OPEN_REACH: f32 = 5.0;
const OPEN: f32 = 0.1;
// What a beat costs whose place is not known yet, as after an import. Measured on tabs that
// guitarists wrote: these likings find their strings for four of five notes, the lowest free
// fret for two of three.
/// Each fret the hand is away from the middle of the neck, where lines and power chords are
/// played; full chords are played low.
const FROM_HOME: f32 = 0.05;
const HOME: f32 = 5.0;
/// The least notes of a full chord.
const FULL: usize = 4;
/// An open string in a line or a power chord, other than the lowest: it rings on.
const RINGING: f32 = 0.1;
/// Each fret between a chord's lowest and highest, and each string left out in it.
const SPREAD: f32 = 0.1;
const SKIPPED: f32 = 1.5;
/// The most fingerings of one beat that are tried, and that are kept to choose among.
const MOST_TRIED: usize = 20_000;
const MOST_KEPT: usize = 48;

/// A part of the neck to play in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeckArea {
    /// The lowest and the highest fret.
    pub frets: (u8, u8),
    /// The strings; every string when empty.
    pub strings: Vec<StringNumber>,
}

impl From<(u8, u8)> for NeckArea {
    /// These frets on every string.
    fn from(frets: (u8, u8)) -> Self {
        NeckArea {
            frets,
            strings: Vec::new(),
        }
    }
}

impl NeckArea {
    fn on(&self, string: i8) -> bool {
        let mut strings = self.strings.iter();
        self.strings.is_empty() || strings.any(|own| i8::try_from(own.get()).ok() == Some(string))
    }

    /// How far a note on `string` is outside, in frets. A dead note sounds alike in every
    /// fret: only its string counts, `None` when every string will do.
    fn away(&self, string: i8, note: &GpNote) -> Option<i32> {
        let off = if self.on(string) { 0 } else { OFF_STRING };
        if note.kind == NoteType::Dead {
            return (!self.strings.is_empty()).then_some(off);
        }
        let (low, high) = self.frets;
        Some(outside(note.value.into(), low, high).saturating_add(off))
    }
}

/// New strings and frets for notes, worked out by [`Song::refingering`].
#[derive(Debug, Clone, Default)]
pub struct Refingering {
    beats: Vec<(BeatPosition, Vec<GpNote>)>,
    moved: Vec<Place>,
    outside: Vec<Place>,
}

impl Refingering {
    /// The beats that change, with their notes.
    pub(super) fn into_beats(self) -> Vec<(BeatPosition, Vec<GpNote>)> {
        self.beats
    }

    /// The notes that change their string: where they are afterwards.
    pub fn moved(&self) -> &[(BeatPosition, StringNumber)] {
        &self.moved
    }

    /// The notes that are outside the area asked for afterwards, where they are then.
    pub fn outside(&self) -> &[(BeatPosition, StringNumber)] {
        &self.outside
    }
}

/// A note of a beat, or a string that a tied note still sounds on through it.
struct Spot {
    /// Notes of one chain share their string.
    chain: usize,
    /// The note, by its index in the beat; `None` for a held string.
    note: Option<usize>,
    /// Whether it is one of the notes to move.
    asked: bool,
    /// The note's pitch over the capo.
    pitch: Option<i32>,
    /// Where it may go, its own string first.
    options: Vec<Choice>,
}

#[derive(Clone, Copy)]
struct Choice {
    string: i8,
    /// The fret, of a note that takes a finger.
    finger: Option<i32>,
    /// Whether it is an open string, and one that is not the lowest.
    open: bool,
    ringing: bool,
    /// How far a note is outside the area, in frets; `None` where nothing is to choose.
    outside: Option<i32>,
    cost: f32,
}

/// One way to play a beat: a choice for each spot.
struct Fingering {
    choices: Vec<Choice>,
    cost: f32,
    /// Where the hand is; `None` when no finger is down.
    hand: Option<f32>,
    /// Whether an open string is played.
    open: bool,
}

/// What a search is for.
pub(super) struct Wish {
    pub(super) area: NeckArea,
    /// The strings the notes have now say nothing: an import put them anywhere.
    pub(super) afresh: bool,
}

/// The cheapest way to a fingering of a beat.
#[derive(Clone, Copy)]
struct Path {
    cost: f32,
    /// The fingering before it.
    from: usize,
    /// Where the hand is, or was before the open strings.
    hand: Option<f32>,
}

struct Step {
    at: BeatPosition,
    notes: Vec<GpNote>,
    spots: Vec<Spot>,
}

/// The strings played in a measure outside the voice at work: from, to, string.
type Sounding = Vec<(Duration, Duration, i8)>;

impl Song {
    /// Strings and frets for `notes` in `area`, as near to it as each can be. Notes joined to them move along. Notes of drums and of instruments
    /// without a neck stay out of it.
    pub fn refingering(&self, notes: &[Place], area: impl Into<NeckArea>) -> Refingering {
        self.search(
            notes,
            &Wish {
                area: area.into(),
                afresh: false,
            },
        )
    }

    /// Chooses the strings of all notes of `track` anew, for a track that was read without
    /// any: in the frets given, else wherever they are played best.
    pub fn finger_track(
        &mut self,
        track: TrackIndex,
        frets: Option<(u8, u8)>,
    ) -> Result<(), ModelError> {
        let mut notes = Vec::new();
        let staves = self
            .track(track)
            .into_iter()
            .flat_map(|own| own.all_staves());
        for (staff_index, staff) in staves.enumerate() {
            for measure in staff.measures() {
                for (voice, beats) in measure.voices().enumerate() {
                    for beat in beats.beats() {
                        let at = BeatPosition {
                            track,
                            staff: StaffIndex::new(staff_index),
                            measure: measure.index(),
                            voice: crate::position::VoiceIndex::new(voice),
                            beat: beat.index(),
                        };
                        let strings = beat.notes().filter_map(|note| note.string().ok());
                        notes.extend(strings.map(|string| (at, string)));
                    }
                }
            }
        }
        let wish = Wish {
            area: frets.unwrap_or((0, u8::MAX)).into(),
            afresh: true,
        };
        let found = self.search(&notes, &wish);
        self.replace_notes(found.beats).map(|_| ())
    }

    pub(super) fn search(&self, notes: &[Place], wish: &Wish) -> Refingering {
        let area = &wish.area;
        let mut staves: BTreeMap<_, BTreeMap<BeatPosition, BTreeSet<i8>>> = BTreeMap::new();
        for (at, string) in self.joined_notes(notes) {
            let voices = staves.entry((at.track, at.staff, at.voice)).or_default();
            let string = i8::try_from(string.get()).unwrap_or(i8::MAX);
            voices.entry(at).or_default().insert(string);
        }
        let mut found = Refingering::default();
        // What the voices done already play now, for those after them.
        let mut done: BTreeMap<BeatPosition, Vec<GpNote>> = BTreeMap::new();
        let all: BTreeSet<BeatPosition> = staves
            .values()
            .flat_map(|beats| beats.keys().copied())
            .collect();
        for ((track, staff, _), beats) in &staves {
            let Some(neck) = self.neck(*track, *staff) else {
                continue;
            };
            let steps = self.steps(beats, &neck, wish);
            let mut others: BTreeMap<MeasureIndex, Sounding> = BTreeMap::new();
            let ways: Vec<Vec<Fingering>> = steps
                .iter()
                .map(|step| {
                    let others = others
                        .entry(step.at.measure)
                        .or_insert_with(|| self.other_voices(step.at, &all, &done));
                    let taken = self.taken(step.at, others);
                    step.fingerings(&taken, wish.afresh)
                })
                .collect();
            let chosen = best(&steps, &ways);
            for (step, choices) in steps.into_iter().zip(chosen) {
                let at = step.at;
                done.insert(at, step.played(&choices, &neck, area, &mut found));
            }
        }
        found
    }

    /// Moves `notes` to the strings where they lie in `area`, see
    /// [`Self::refingering`]. When none of them moves, it fails.
    pub fn refinger(
        &mut self,
        notes: &[Place],
        area: impl Into<NeckArea>,
    ) -> Result<Change, ModelError> {
        let area = area.into();
        let (low, high) = area.frets;
        let found = self.refingering(notes, area);
        if found.beats.is_empty() {
            return Err(ModelError::Invalid(format!(
                "no note can be moved nearer to frets {low} to {high} on these strings"
            )));
        }
        self.replace_notes(found.beats)
    }
}

/// The open strings of a staff and its number of frets.
struct Neck {
    open: Vec<(i8, i32)>,
    last: i32,
}

impl Neck {
    fn open(&self, string: i8) -> Option<i32> {
        let mut strings = self.open.iter();
        let open = strings.find(|(number, _)| *number == string);
        open.map(|(_, pitch)| *pitch)
    }

    fn is_lowest(&self, string: i8) -> bool {
        let lowest = self.open.iter().map(|(_, open)| *open).min();
        lowest == self.open(string)
    }

    /// Whether `string` is one of the lower half.
    fn is_low(&self, string: i8) -> bool {
        let own = self.open(string);
        let higher = self.open.iter().filter(|(_, open)| Some(*open) > own);
        higher.count().saturating_mul(2) >= self.open.len()
    }

    fn pitch(&self, note: &GpNote) -> Option<i32> {
        let open = self.open(note.string)?;
        (note.kind != NoteType::Dead).then(|| open.saturating_add(note.value.into()))
    }

    /// `note` on `string` at the same pitch, if it can be played there.
    fn moved(&self, note: &GpNote, string: i8) -> Option<GpNote> {
        let step = self.open(note.string)?.saturating_sub(self.open(string)?);
        let mut there = note.clone();
        there.string = string;
        place_on(&mut there, note.string, step, self.last).ok()?;
        Some(there)
    }

    /// Where `note` may go, its own string first: never further from the area than it is, and
    /// to no string that was not asked for.
    fn choices(&self, note: &GpNote, Wish { area, afresh }: &Wish) -> Vec<Choice> {
        let own = std::iter::once(note.string);
        let others = self.open.iter().map(|(string, _)| *string);
        let others = others.filter(|string| *string != note.string && area.on(*string));
        own.chain(others)
            .filter_map(|string| {
                let there = if string == note.string {
                    note.clone()
                } else {
                    self.moved(note, string)?
                };
                let away = f32::from(string.abs_diff(note.string));
                let outside = area.away(string, &there);
                if outside > area.away(note.string, note) {
                    return None;
                }
                if note.kind == NoteType::Dead {
                    return Some(Choice {
                        string,
                        finger: None,
                        open: false,
                        ringing: false,
                        outside,
                        cost: away * DEAD_NOTE,
                    });
                }
                let fret = i32::from(there.value);
                let away = if *afresh { 0.0 } else { away };
                let over = fret.saturating_sub(BODY).saturating_add(1).max(0);
                let over = if self.is_low(string) { over } else { 0 };
                Some(Choice {
                    string,
                    finger: (fret > 0).then_some(fret),
                    open: fret == 0,
                    ringing: fret == 0 && !self.is_lowest(string),
                    outside,
                    cost: away * OTHER_STRING + as_f32(over) * OVER_BODY,
                })
            })
            .collect()
    }

    /// A string held on through a beat: it follows its note.
    fn held(&self, own: i8) -> Vec<Choice> {
        let others = self.open.iter().map(|(string, _)| *string);
        std::iter::once(own)
            .chain(others.filter(|string| *string != own))
            .map(|string| Choice {
                string,
                finger: None,
                open: false,
                ringing: false,
                outside: None,
                cost: 0.0,
            })
            .collect()
    }
}

/// How many frets `fret` is outside `low` to `high`.
fn outside(fret: i32, low: u8, high: u8) -> i32 {
    let below = i32::from(low).saturating_sub(fret);
    let above = fret.saturating_sub(i32::from(high));
    below.max(above).max(0)
}

#[allow(clippy::cast_precision_loss)] // frets
fn as_f32(frets: i32) -> f32 {
    frets as f32
}

impl Song {
    fn neck(&self, track: TrackIndex, staff: StaffIndex) -> Option<Neck> {
        let staff = self.staff(track, staff)?;
        if staff.instrument_kind() != InstrumentKind::Strings {
            return None;
        }
        let tuning = staff.tuning().ok()??;
        let open = tuning.iter().filter_map(|own| {
            let string = i8::try_from(own.string.get()).ok()?;
            Some((string, i32::from(own.pitch.get())))
        });
        Some(Neck {
            open: open.collect(),
            last: i32::from(staff.fret_count()),
        })
    }

    /// The beats of one voice with their notes and where these may go; of a beat, only the
    /// strings named move.
    fn steps(
        &self,
        beats: &BTreeMap<BeatPosition, BTreeSet<i8>>,
        neck: &Neck,
        wish: &Wish,
    ) -> Vec<Step> {
        let mut steps: Vec<Step> = Vec::with_capacity(beats.len());
        // By string: the chain of its last note, and that note's step.
        let mut last: BTreeMap<i8, (usize, usize)> = BTreeMap::new();
        let mut chains = 0_usize;
        for (at, moving) in beats {
            let Some(beat) = self.beat(*at) else { continue };
            let index = steps.len();
            let notes = beat.inner.notes.clone();
            let mut spots = Vec::with_capacity(notes.len());
            for (nth, (note, view)) in notes.iter().zip(beat.notes()).enumerate() {
                let joined = view.string().ok().is_some_and(|string| {
                    view.kind() == NoteKind::Tie || self.led_from(*at, string).is_some()
                });
                let earlier = last.get(&note.string).copied().filter(|_| joined);
                let chain = match earlier {
                    Some((chain, step)) => {
                        for between in steps.iter_mut().skip(step.saturating_add(1)) {
                            between.spots.push(Spot {
                                chain,
                                note: None,
                                asked: false,
                                pitch: None,
                                options: neck.held(note.string),
                            });
                        }
                        chain
                    }
                    None => {
                        chains = chains.saturating_add(1);
                        chains
                    }
                };
                last.insert(note.string, (chain, index));
                let mut options = neck.choices(note, wish);
                if !moving.contains(&note.string) {
                    options.truncate(1);
                }
                spots.push(Spot {
                    chain,
                    note: Some(nth),
                    asked: moving.contains(&note.string),
                    pitch: neck.pitch(note),
                    options,
                });
            }
            steps.push(Step {
                at: *at,
                notes,
                spots,
            });
        }
        steps
    }

    /// What the other voices of the measure of `at` play: as they are now, or as `done`
    /// says. Voices still to be done (in `all`) make room themselves.
    fn other_voices(
        &self,
        at: BeatPosition,
        all: &BTreeSet<BeatPosition>,
        done: &BTreeMap<BeatPosition, Vec<GpNote>>,
    ) -> Sounding {
        let mut sounding = Vec::new();
        let Some(measure) = self.measure_at(at) else {
            return sounding;
        };
        for (voice, beats) in measure.voices().enumerate() {
            if voice == at.voice.get() {
                continue;
            }
            for beat in beats.beats() {
                let here = BeatPosition {
                    voice: crate::position::VoiceIndex::new(voice),
                    beat: beat.index(),
                    ..at
                };
                let notes = match done.get(&here) {
                    Some(notes) => notes,
                    None if all.contains(&here) => continue,
                    None => &beat.inner.notes,
                };
                if let Some((from, to)) = self.lasts(here) {
                    sounding.extend(notes.iter().map(|note| (from, to, note.string)));
                }
            }
        }
        sounding
    }

    /// When the beat at `at` starts and ends in its measure.
    fn lasts(&self, at: BeatPosition) -> Option<(Duration, Duration)> {
        let from = self.beat_onset(at).ok()??;
        let length = self.beat(at)?.duration().ok()?;
        Some((from, from.checked_add(length).ok()?))
    }

    /// The strings `others` play during the beat at `at`.
    fn taken(&self, at: BeatPosition, others: &Sounding) -> BTreeSet<i8> {
        if others.is_empty() {
            return BTreeSet::new();
        }
        let Some((from, to)) = self.lasts(at) else {
            return BTreeSet::new();
        };
        let together = others
            .iter()
            .filter(|(start, end, _)| *start < to && from < *end);
        together.map(|(_, _, string)| *string).collect()
    }
}

impl Step {
    /// The ways to play the beat, the cheapest first; its own is always one of them, so
    /// there is a way through every chain.
    fn fingerings(&self, taken: &BTreeSet<i8>, afresh: bool) -> Vec<Fingering> {
        let own: Vec<Choice> = self
            .spots
            .iter()
            .filter_map(|spot| spot.options.first().copied())
            .collect();
        let own = fingering(own, taken, afresh);
        let mut strings: Vec<i8> = own.choices.iter().map(|choice| choice.string).collect();
        strings.sort_unstable();
        // Two notes on one string, as a faulty file may have them: they stay.
        if strings.windows(2).any(|pair| pair.first() == pair.last()) {
            return vec![own];
        }
        let mut found = Vec::new();
        let mut tried = 0_usize;
        self.search(&mut Vec::new(), taken, afresh, &mut tried, &mut found);
        found.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        found.truncate(MOST_KEPT);
        let same = |other: &Fingering| {
            let mut pairs = other.choices.iter().zip(&own.choices);
            pairs.all(|(a, b)| a.string == b.string)
        };
        if !found.iter().any(same) {
            found.push(own);
        }
        found
    }

    fn search(
        &self,
        chosen: &mut Vec<Choice>,
        taken: &BTreeSet<i8>,
        afresh: bool,
        tried: &mut usize,
        found: &mut Vec<Fingering>,
    ) {
        let Some(spot) = self.spots.get(chosen.len()) else {
            *tried = tried.saturating_add(1);
            found.push(fingering(chosen.clone(), taken, afresh));
            return;
        };
        for choice in &spot.options {
            if *tried >= MOST_TRIED {
                return;
            }
            if chosen.iter().all(|other| other.string != choice.string) {
                chosen.push(*choice);
                self.search(chosen, taken, afresh, tried, found);
                chosen.pop();
            }
        }
    }

    /// The beat's notes played with `choices`; what changes goes into `found`.
    fn played(
        self,
        choices: &[Choice],
        neck: &Neck,
        area: &NeckArea,
        found: &mut Refingering,
    ) -> Vec<GpNote> {
        let place = |note: &GpNote| {
            let string = u8::try_from(note.string).ok()?;
            Some((self.at, StringNumber::new(string).ok()?))
        };
        let mut notes = self.notes.clone();
        let mut changed = false;
        for (spot, choice) in self.spots.iter().zip(choices) {
            let Some(note) = spot.note.and_then(|nth| notes.get_mut(nth)) else {
                continue;
            };
            if choice.string != note.string
                && let Some(there) = neck.moved(note, choice.string)
            {
                *note = there;
                changed = true;
                found.moved.extend(place(note));
            }
            if spot.asked && area.away(note.string, note).is_some_and(|away| away > 0) {
                found.outside.extend(place(note));
            }
        }
        if changed {
            found.beats.push((self.at, notes.clone()));
        }
        notes
    }
}

/// What `choices` cost with the hand at `hand` by what guitarists like.
fn likings(choices: &[Choice], hand: Option<f32>) -> f32 {
    let full = choices.len() >= FULL;
    let home = if full { 0.0 } else { HOME };
    let height = hand.map_or(0.0, |hand| (hand - home).abs());
    let ringing = choices.iter().filter(|choice| choice.ringing && !full);
    let between = |values: &mut dyn Iterator<Item = i32>| {
        let ends = values.fold(None, |ends: Option<(i32, i32)>, value| {
            let (low, high) = ends.unwrap_or((value, value));
            Some((low.min(value), high.max(value)))
        });
        ends.map_or(0, |(low, high)| high.saturating_sub(low))
    };
    let spread = between(&mut choices.iter().filter_map(|choice| choice.finger));
    let strings = between(&mut choices.iter().map(|choice| i32::from(choice.string)));
    let notes = i32::try_from(choices.len()).unwrap_or(i32::MAX);
    let skipped = strings.saturating_add(1).saturating_sub(notes).max(0);
    height * FROM_HOME
        + ringing.map(|_| RINGING).sum::<f32>()
        + as_f32(spread) * SPREAD
        + as_f32(skipped) * SKIPPED
}

/// A beat played with `choices`: what it costs, and where the hand is.
fn fingering(choices: Vec<Choice>, taken: &BTreeSet<i8>, afresh: bool) -> Fingering {
    let fingers = || choices.iter().filter_map(|choice| choice.finger);
    let (low, high) = (fingers().min(), fingers().max());
    let wide = low.zip(high).map_or(0, |(low, high)| {
        high.saturating_sub(low).saturating_sub(SPAN).max(0)
    });
    let shared = choices
        .iter()
        .filter(|choice| taken.contains(&choice.string));
    let away = || {
        choices
            .iter()
            .filter_map(|choice| choice.outside)
            .map(as_f32)
    };
    let away = away().sum::<f32>() / away().map(|_| 1.0).sum::<f32>().max(1.0);
    let hand = low.zip(high);
    let hand = hand.map(|(low, high)| as_f32(low.saturating_add(high)) / 2.0);
    let cost = choices.iter().map(|choice| choice.cost).sum::<f32>()
        + away * OUTSIDE
        + as_f32(wide) * WIDE
        + shared.map(|_| TAKEN).sum::<f32>()
        + if afresh { likings(&choices, hand) } else { 0.0 };
    Fingering {
        open: choices.iter().any(|choice| choice.open),
        choices,
        cost,
        hand,
    }
}

impl Fingering {
    /// Playing it when the hand was at `before` and `cost` was spent, after fingering `from`.
    fn after(&self, before: Option<f32>, cost: f32, from: usize) -> Path {
        let hand = self.hand.or(before);
        let away = hand.map_or(0.0, |hand| (hand - OPEN_REACH).max(0.0));
        let open = if self.open { away * OPEN } else { 0.0 };
        Path {
            cost: cost + self.cost + open,
            from,
            hand,
        }
    }
}

/// The cheapest way through all beats: one fingering for each of them, each chain on one
/// string.
fn best(steps: &[Step], ways: &[Vec<Fingering>]) -> Vec<Vec<Choice>> {
    let mut paths: Vec<Vec<Path>> = Vec::with_capacity(ways.len());
    for (index, here) in ways.iter().enumerate() {
        let before = index.checked_sub(1).and_then(|before| {
            let step = steps.get(before)?;
            Some((step, ways.get(before)?, paths.get(before)?))
        });
        let Some((step, earlier, reached)) = before else {
            paths.push(here.iter().map(|way| way.after(None, 0.0, 0)).collect());
            continue;
        };
        // The spots of both beats that share a string, and those that repeat a note.
        let (mut shared, mut repeated) = (Vec::new(), Vec::new());
        for (a, before) in step.spots.iter().enumerate() {
            let own = steps.get(index).into_iter().flat_map(|own| &own.spots);
            for (b, spot) in own.enumerate() {
                if before.chain == spot.chain {
                    shared.push((a, b));
                } else if before.pitch.is_some() && before.pitch == spot.pitch {
                    repeated.push((a, b));
                }
            }
        }
        let on = |way: &Fingering, spot: usize| way.choices.get(spot).map(|choice| choice.string);
        let costs = here.iter().map(|way| {
            let mut best = Path {
                cost: f32::INFINITY,
                from: 0,
                hand: None,
            };
            for (nth, (from, path)) in earlier.iter().zip(reached).enumerate() {
                if shared.iter().any(|&(a, b)| on(from, a) != on(way, b)) {
                    continue;
                }
                let moves = path.hand.zip(way.hand).map_or(0.0, |(from, to)| {
                    ((from - to).abs() - REACH).max(0.0) * MOVE
                });
                let elsewhere = repeated
                    .iter()
                    .filter(|&&(a, b)| on(from, a) != on(way, b))
                    .map(|_| REPEATED)
                    .sum::<f32>();
                let next = way.after(path.hand, path.cost + moves + elsewhere, nth);
                if next.cost < best.cost {
                    best = next;
                }
            }
            best
        });
        let costs = costs.collect();
        paths.push(costs);
    }
    let cheapest = |paths: &Vec<Path>| {
        let paths = paths.iter().enumerate();
        let best = paths.min_by(|(_, a), (_, b)| a.cost.total_cmp(&b.cost));
        best.map_or(0, |(nth, _)| nth)
    };
    let mut way = paths.last().map_or(0, cheapest);
    let mut chosen = Vec::with_capacity(ways.len());
    for (here, costs) in ways.iter().zip(&paths).rev() {
        chosen.push(
            here.get(way)
                .map_or_else(Vec::new, |way| way.choices.clone()),
        );
        way = costs.get(way).map_or(0, |path| path.from);
    }
    chosen.reverse();
    chosen
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::effects::NoteEffect;
    use crate::position::{BeatIndex, VoiceIndex};
    use crate::testing::{TestNote, song_with_notes};

    fn at(beat: usize) -> BeatPosition {
        BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        }
    }

    fn string(number: u8) -> StringNumber {
        StringNumber::new(number).unwrap()
    }

    /// Quarters with `notes` (string and fret), and all of them by place.
    fn song(notes: &[&[(u8, u8)]]) -> (Song, Vec<Place>) {
        let made: Vec<Vec<TestNote<'_>>> = notes
            .iter()
            .map(|beat| beat.iter().map(|&(s, f)| TestNote::new(s, f)).collect())
            .collect();
        let beats: Vec<(u16, &[TestNote<'_>])> =
            made.iter().map(|beat| (4, beat.as_slice())).collect();
        let places = notes.iter().enumerate().flat_map(|(beat, notes)| {
            let places = notes.iter().map(move |(s, _)| (at(beat), string(*s)));
            places.collect::<Vec<_>>()
        });
        (song_with_notes(&beats).unwrap(), places.collect())
    }

    fn placed(song: &Song, beats: usize) -> Vec<Vec<(u8, u8)>> {
        let notes = |beat| {
            let beat = song.beat(at(beat)).unwrap();
            let place = |note: crate::NoteView<'_>| {
                (note.string().unwrap().get(), note.fret().unwrap().get())
            };
            beat.notes().map(place).collect()
        };
        (0..beats).map(notes).collect()
    }

    #[test]
    fn a_run_goes_to_the_frets_asked_for_and_back() {
        let run: [&[(u8, u8)]; 4] = [&[(3, 5)], &[(3, 7)], &[(2, 5)], &[(2, 8)]];
        let (mut song, notes) = song(&run);
        let before = song.clone();
        let found = song.refingering(&notes, (9, 13));
        assert_eq!((found.moved().len(), found.outside().len()), (4, 0));
        let change = song.refinger(&notes, (9, 13)).unwrap();
        assert_eq!(
            placed(&song, 4),
            [[(4, 10)], [(4, 12)], [(3, 9)], [(3, 12)]]
        );
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        // Where they are already, nothing is to be done.
        assert!(song.refinger(&notes, (5, 8)).is_err());
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn joined_notes_share_a_string_even_when_one_leaves_the_frets() {
        // The 12 would lie on string 2 at 8, but the 5 it is hammered from would not be there.
        let (mut song, notes) = song(&[&[(3, 5)], &[(3, 12)], &[(3, 12)], &[(1, 5)]]);
        let hammer = NoteEffect::Hammer(true);
        let _ = song.set_note_effect(at(0), string(3), hammer).unwrap();
        let _ = song.set_note_tie(at(2), string(3), true).unwrap();
        for range in [(0, 4), (5, 8), (7, 10), (10, 14), (15, 19)] {
            let mut moved = song.clone();
            let _ = moved.refinger(&notes, range);
            let now = placed(&moved, 3);
            assert_eq!(now[0][0].0, now[1][0].0, "{range:?}: {now:?}");
            assert_eq!(now[1], now[2], "{range:?}");
        }
    }

    #[test]
    fn a_chord_keeps_a_string_for_each_note_and_its_span() {
        // An A chord at the fifth fret, down to its open shape.
        let shape: &[(u8, u8)] = &[(6, 5), (5, 7), (4, 7), (3, 6)];
        let (mut low, notes) = song(&[shape, shape]);
        let _ = low.refinger(&notes, (0, 3)).unwrap();
        assert_eq!(placed(&low, 2), [[(5, 0), (4, 2), (3, 2), (2, 2)]; 2]);
        // Its lowest A is nowhere near the twelfth fret: the shape is not torn apart.
        let (whole, notes) = song(&[shape]);
        assert!(whole.refingering(&notes, (11, 14)).moved().is_empty());
        // Without it, it goes there.
        let (mut high, notes) = song(&[&shape[1..]]);
        let _ = high.refinger(&notes, (11, 14)).unwrap();
        assert_eq!(placed(&high, 1), [[(6, 12), (5, 12), (4, 11)]]);
    }

    #[test]
    fn a_long_song_of_full_chords_is_done() {
        let bars: Vec<&[(u8, u8)]> = vec![&[(6, 5), (5, 7), (4, 7), (3, 6), (2, 5), (1, 5)]; 2_000];
        let (big, notes) = song(&bars);
        let found = big.refingering(&notes, (8, 12));
        // The low A is nowhere else, so the shape stays.
        assert_eq!((found.moved().len(), found.outside().len()), (0, 12_000));
    }

    #[test]
    fn the_hand_does_not_jump_for_one_chord() {
        // The low D sharp and its chord have no other place; without it, the chord has one,
        // but between two of them it is not worth the way.
        let whole: &[(u8, u8)] = &[(6, 4), (5, 4), (4, 4)];
        let (song, notes) = song(&[whole, whole, &whole[1..], whole]);
        assert!(song.refingering(&notes, (7, 11)).moved().is_empty());
        // The same with a wide chord, which shares a finger with the moved one.
        let whole: &[(u8, u8)] = &[(6, 4), (5, 4), (4, 4), (3, 7)];
        let less: &[(u8, u8)] = &[(5, 4), (4, 4), (3, 7)];
        let (song, notes) = self::song(&[whole, whole, less, whole]);
        assert!(song.refingering(&notes, (7, 11)).moved().is_empty());
    }

    #[test]
    fn a_note_in_the_frets_does_not_leave_them() {
        // The bend's 10 between low chords would be nearer to them at the sixth fret.
        let chord: &[(u8, u8)] = &[(6, 5), (5, 5)];
        let (song, notes) = song(&[chord, &[(3, 10)], chord]);
        assert!(
            song.refingering(&notes, (7, 11))
                .moved()
                .iter()
                .all(|(place, _)| *place != at(1))
        );
    }

    #[test]
    fn a_line_climbs_on_two_strings() {
        // A scale over the strings of one position, from the G on string 4 up.
        let scale: [&[(u8, u8)]; 8] = [
            &[(4, 5)],
            &[(4, 7)],
            &[(3, 4)],
            &[(3, 5)],
            &[(3, 7)],
            &[(2, 5)],
            &[(2, 7)],
            &[(2, 8)],
        ];
        let (mut song, notes) = song(&scale);
        let area = NeckArea {
            frets: (0, 24),
            strings: vec![string(3), string(4)],
        };
        assert!(song.refingering(&notes, area.clone()).outside().is_empty());
        let _ = song.refinger(&notes, area.clone()).unwrap();
        let now = placed(&song, 8);
        assert!(
            now.iter().all(|beat| [3, 4].contains(&beat[0].0)),
            "{now:?}"
        );
        // The highest string alone: what is too low for it stays, and is told.
        let (song, notes) = self::song(&[&[(1, 3)], &[(2, 5)], &[(3, 2)]]);
        let area = NeckArea {
            strings: vec![string(1)],
            ..area
        };
        // Nor does it go to a string that was not asked for, to be nearer to the others.
        let found = song.refingering(&notes, area);
        assert_eq!(found.moved(), [(at(1), string(1))]);
        assert_eq!(found.outside(), [(at(2), string(3))]);
    }

    #[test]
    fn the_low_strings_are_not_played_over_the_body() {
        let (mut song, notes) = song(&[&[(6, 17)], &[(5, 12)]]);
        let _ = song.refinger(&notes, (12, 17)).unwrap();
        assert_eq!(placed(&song, 2), [[(5, 12)], [(5, 12)]]);
        // On a high string these frets are fine.
        let (song, notes) = self::song(&[&[(1, 17)], &[(1, 19)]]);
        assert!(song.refingering(&notes, (12, 19)).moved().is_empty());
    }

    #[test]
    fn an_imported_track_is_played_as_a_guitarist_would() {
        let fingered = |notes: &[&[(u8, u8)]], frets| {
            let (mut song, _) = song(notes);
            song.finger_track(TrackIndex::new(0), frets).unwrap();
            placed(&song, notes.len())
        };
        // Open chords stay open.
        let open: [&[(u8, u8)]; 3] = [
            &[(5, 3), (4, 2), (3, 0), (2, 1), (1, 0)],
            &[(6, 3), (5, 2), (4, 0), (3, 0), (2, 0), (1, 3)],
            &[(5, 0), (4, 2), (3, 2), (2, 1), (1, 0)],
        ];
        assert_eq!(fingered(&open, None), open);
        // A line over open strings goes to one position.
        let line = [&[(4, 0)][..], &[(4, 2)], &[(3, 0)], &[(3, 2)], &[(2, 1)]];
        let line = fingered(&line, None);
        let frets = line.iter().map(|beat| beat[0].1);
        let (low, high) = (frets.clone().min().unwrap(), frets.max().unwrap());
        assert!(low > 0 && high - low <= 4, "{line:?}");
        // The lowest string is played open.
        let chug: [&[(u8, u8)]; 2] = [&[(6, 0)], &[(6, 0)]];
        assert_eq!(fingered(&chug, None), chug);
        // Frets asked for are taken.
        let asked = fingered(&[&[(1, 0)], &[(1, 1)]], Some((9, 10)));
        assert_eq!(asked, [[(3, 9)], [(3, 10)]]);
    }

    #[test]
    fn a_trill_and_a_chosen_accidental_move_along() {
        let (mut song, notes) = song(&[&[(2, 5)]]);
        let trill = crate::Trill {
            fret: Some(7),
            speed: crate::TrillSpeed::default(),
        };
        let trill = NoteEffect::Trill(Some(trill));
        let _ = song.set_note_effect(at(0), string(2), trill).unwrap();
        // The E written as a D with a double sharp.
        let double = NoteEffect::Accidental(Some(crate::Accidental::DoubleSharp));
        let _ = song.set_note_effect(at(0), string(2), double).unwrap();
        let _ = song.refinger(&notes, (8, 11)).unwrap();
        assert_eq!(placed(&song, 1), [[(3, 9)]]);
        let track = song.track(TrackIndex::new(0)).unwrap();
        let beat = song.beat(at(0)).unwrap();
        let spelled = track.spelling(&beat.notes().next().unwrap(), 0).unwrap();
        assert_eq!(spelled.accidental, crate::Accidental::DoubleSharp);
        let beat = song.beat(at(0)).unwrap();
        let trill = beat.notes().next().unwrap().trill().unwrap();
        assert_eq!(trill.fret, Some(11));
    }

    #[test]
    fn a_low_note_without_another_place_stays() {
        let (song, notes) = song(&[&[(6, 0)], &[(5, 2)], &[(4, 2)]]);
        let mut moved = song.clone();
        let found = song.refingering(&notes, (7, 9));
        assert_eq!(found.outside(), [(at(0), string(6))]);
        let _ = moved.refinger(&notes, (7, 9)).unwrap();
        assert_eq!(placed(&moved, 3), [[(6, 0)], [(6, 7)], [(5, 7)]]);
        // Only the notes named move.
        let mut one = song.clone();
        let _ = one.refinger(&notes[2..], (7, 9)).unwrap();
        assert_eq!(placed(&one, 3), [[(6, 0)], [(5, 2)], [(5, 7)]]);
    }
}
