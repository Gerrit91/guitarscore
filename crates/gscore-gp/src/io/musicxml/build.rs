//! Making a part a track: every voice filled to whole bars, every note on a string.

use std::collections::BTreeMap;

use super::note::ReadNote;
use super::score::{Bar, Event, Part, Score, Staff, StaffBar};
use super::time::{SLACK, length_of, near, values};
use crate::io::gpif_import::tempo::{MidTempo, place_mid_bar_tempos};
use crate::io::smf::{self, ByString, Placement, STRINGS};
use crate::io::smf_choices::{MidiFit, MidiTrackChoice};
use crate::model::*;

/// The song's staff, not the score's.
type SongStaff = crate::model::Staff;

/// The most voices of a staff.
const VOICES: usize = 4;

/// A beat of a filled voice, with the notes that are not on strings yet.
#[derive(Debug, Clone)]
struct Slot {
    at: i64,
    end: i64,
    beat: Beat,
    notes: Vec<ReadNote>,
}

/// Whether slurs that hold over several beats start or end at an event.
type Slurs = BTreeMap<u8, usize>;

/// The voices of `staff`, highest first: the bars of each one.
fn voices(staff: &Staff, bars: &[Bar], misfits: &mut MidiFit) -> Vec<Vec<Vec<Slot>>> {
    let mut names: Vec<&(u32, String)> = staff.bars.iter().flat_map(|b| b.voices.keys()).collect();
    names.sort_unstable();
    names.dedup();
    // A voice with rests only says nothing.
    let sounds = |name: &(u32, String)| {
        let mut own = staff.bars.iter().filter_map(|bar| bar.voices.get(name));
        own.any(|events| events.iter().any(|event| !event.notes.is_empty()))
    };
    let any = names.iter().any(|name| sounds(name));
    if any {
        names.retain(|name| sounds(name));
    } else {
        names.truncate(1);
    }
    let many = names.len() > VOICES;
    let count = names.len().clamp(1, VOICES);
    // When voice names change across bars, resting voices must not displace
    // notes. Count any overflow in both the import preview and the song.
    let sounding = |events: &&Vec<Event>| events.iter().any(|event| !event.notes.is_empty());
    if many {
        for bar in &staff.bars {
            let overflow = bar.voices.values().filter(sounding).skip(VOICES);
            for event in overflow.flatten() {
                misfits.dropped = misfits.dropped.saturating_add(event.notes.len());
            }
        }
    }
    let own = |bar: &StaffBar, voice: usize| -> Vec<Event> {
        let found = if many {
            // More names than voices: those a bar has take the places in their order.
            let mut found = bar.voices.values().filter(sounding);
            found
                .nth(voice)
                .or_else(|| (voice == 0).then(|| bar.voices.values().next()).flatten())
        } else {
            names.get(voice).and_then(|name| bar.voices.get(name))
        };
        found.cloned().unwrap_or_default()
    };
    let voices = (0..count).map(|voice| {
        let mut events: Vec<Vec<Event>> = staff.bars.iter().map(|bar| own(bar, voice)).collect();
        for events in &mut events {
            // Grace notes come before the note they belong to.
            events.sort_by_key(|event| (event.at, !event.grace));
        }
        join_slurs(&mut events);
        let filled = events.iter().zip(bars);
        filled
            .map(|(events, bar)| {
                let resting = events.iter().all(|event| event.notes.is_empty());
                // As Guitar Pro keeps a bar without notes: empty, unless a sign needs a beat.
                let empty = |event: &Event| event.whole_bar && event.read.beat == Beat::default();
                if resting && (voice > 0 || events.iter().all(empty)) {
                    Vec::new()
                } else {
                    fill(events, bar.length)
                }
            })
            .collect()
    });
    voices.collect()
}

/// Marks the beats that slurs hold over.
fn join_slurs(bars: &mut [Vec<Event>]) {
    let mut events: Vec<&mut Event> = bars.iter_mut().flatten().filter(|e| !e.grace).collect();
    let number = |number: &String| number.parse::<u8>().unwrap_or(1).clamp(1, 16);
    let mut open = Slurs::new();
    for index in 0..events.len() {
        let Some(event) = events.get(index) else {
            continue;
        };
        let starts: Vec<u8> = event.read.slurs_start.iter().map(number).collect();
        let stops: Vec<u8> = event.read.slurs_stop.iter().map(number).collect();
        for from in stops.iter().filter_map(|number| open.remove(number)) {
            let all = events.iter_mut().enumerate().take(index.saturating_add(1));
            for (place, event) in all.skip(from).filter(|(_, event)| !event.notes.is_empty()) {
                let legato = &mut event.read.beat.effect.legato;
                legato.origin |= place < index;
                legato.destination |= place > from;
            }
        }
        for number in starts {
            open.insert(number, index);
        }
    }
}

/// A bar of `length` from the `events` of a voice, with rests where it has none.
fn fill(events: &[Event], length: i64) -> Vec<Slot> {
    let mut slots = Vec::new();
    let mut at = 0_i64;
    for (index, event) in events.iter().enumerate() {
        if event.grace {
            if !event.notes.is_empty() && event.at <= length {
                slots.push(grace(event));
            }
            continue;
        }
        let from = event.at.max(at);
        let later = events.iter().skip(index.saturating_add(1));
        let next = later
            .filter(|later| !later.grace)
            .map(|later| later.at)
            .next();
        let until = event.end().min(next.unwrap_or(length)).min(length);
        if until <= from.saturating_add(SLACK) {
            continue;
        }
        rest(&mut slots, at, from);
        let own = event.value.clone();
        let own = own.filter(|value| near(length_of(value), until.saturating_sub(from)));
        let pieces = own.map_or_else(|| values(until.saturating_sub(from)), |own| vec![own]);
        let mut start = from;
        for (piece, duration) in pieces.into_iter().enumerate() {
            let end = start.saturating_add(length_of(&duration));
            let mut slot = Slot {
                at: start,
                end,
                beat: Beat {
                    duration,
                    ..Beat::default()
                },
                notes: event.notes.clone(),
            };
            if piece == 0 {
                let duration = slot.beat.duration;
                slot.beat = event.read.beat.clone();
                slot.beat.duration = duration;
            } else {
                slot.notes.iter_mut().for_each(hold_on);
                slot.beat.octave = event.read.beat.octave.clone();
                slot.beat.kept.hairpin = event.read.beat.kept.hairpin.clone();
            }
            slot.beat.status = if event.notes.is_empty() {
                BeatStatus::Rest
            } else {
                BeatStatus::Normal
            };
            slots.push(slot);
            start = end;
        }
        at = until;
    }
    rest(&mut slots, at, length);
    slots
}

/// Makes `note` the rest of a note that takes more than one value to write.
fn hold_on(note: &mut ReadNote) {
    note.tied = true;
    note.bend.before = 0;
    note.bend.steps.clear();
    let effect = &mut note.note.effect;
    *effect = NoteEffect {
        palm_mute: effect.palm_mute,
        let_ring: effect.let_ring,
        vibrato: effect.vibrato,
        wide_vibrato: effect.wide_vibrato,
        ..NoteEffect::default()
    };
}

fn grace(event: &Event) -> Slot {
    let written = event.value.clone().unwrap_or_default();
    let mut beat = event.read.beat.clone();
    beat.grace = true;
    beat.status = BeatStatus::Normal;
    beat.duration = Duration {
        // The values a grace note can have.
        value: written.value.max(16),
        ..Duration::default()
    };
    Slot {
        at: event.at,
        end: event.at,
        beat,
        notes: event.notes.clone(),
    }
}

fn rest(slots: &mut Vec<Slot>, from: i64, to: i64) {
    let mut at = from;
    for duration in values(to.saturating_sub(from)) {
        let end = at.saturating_add(length_of(&duration));
        slots.push(Slot {
            at,
            end,
            beat: Beat {
                duration,
                status: BeatStatus::Rest,
                ..Beat::default()
            },
            notes: Vec::new(),
        });
        at = end;
    }
}

/// The strings a part is on.
struct Strings<'a> {
    placement: Placement,
    /// `(string, open pitch)` with the capo, the highest first.
    tuning: &'a [(i8, i8)],
    /// Whether the strings and frets of the file count.
    written: bool,
    /// The semitones from the written pitch to the one that is placed.
    shift: i16,
    /// Whether it is a staff below the first.
    lower: bool,
}

/// What a string played last.
#[derive(Debug, Clone, Copy)]
struct Last {
    pitch: i16,
    string: i8,
    value: i16,
    /// Where its bend was left.
    bent: i32,
}

/// Puts the notes of `voices` on `strings`.
fn place(voices: &mut [Vec<Vec<Slot>>], strings: &Strings, bars: &[Bar], misfits: &mut MidiFit) {
    let mut last: Vec<Vec<Last>> = vec![Vec::new(); voices.len()];
    for (bar, facts) in bars.iter().enumerate() {
        let mut order: Vec<(i64, bool, usize, usize)> = Vec::new();
        for (voice, bars) in voices.iter().enumerate() {
            for (slot, own) in bars.get(bar).into_iter().flatten().enumerate() {
                if !own.notes.is_empty() {
                    order.push((own.at, !own.beat.grace, voice, slot));
                }
            }
        }
        order.sort_unstable();
        let mut sounding = [0_i64; STRINGS];
        let together = order.chunk_by(|one, other| one.1 && other.1 && near(one.0, other.0));
        for group in together {
            let at = group.first().map_or(0, |(at, ..)| *at);
            let held = sounding.map(|until| until > at.saturating_add(SLACK));
            let mut chord = Vec::new();
            for (_, _, voice, slot) in group {
                let own = voices.get(*voice).and_then(|bars| bars.get(bar));
                let Some(own) = own.and_then(|slots| slots.get(*slot)) else {
                    continue;
                };
                for (index, note) in own.notes.iter().enumerate() {
                    let tied = note.tied.then(|| held_note(&last, *voice, note)).flatten();
                    chord.push(Placing {
                        voice: *voice,
                        slot: *slot,
                        index,
                        pitch: note.pitch.saturating_add(strings.shift),
                        place: tied
                            .map(|last| (last.string, last.value))
                            .or_else(|| strings.written(note)),
                        tied,
                    });
                }
            }
            place_chord(&mut chord, strings, held, misfits);
            for (_, _, voice, _) in group {
                if let Some(last) = last.get_mut(*voice) {
                    last.clear();
                }
            }
            for placed in chord {
                let own = voices
                    .get_mut(placed.voice)
                    .and_then(|bars| bars.get_mut(bar));
                let Some(slot) = own.and_then(|slots| slots.get_mut(placed.slot)) else {
                    continue;
                };
                let (Some(read), Some((string, value))) =
                    (slot.notes.get(placed.index), placed.place)
                else {
                    continue;
                };
                let from = placed.tied.map_or(0, |tied| tied.bent);
                if let Some(until) = sounding.get_mut(usize::try_from(string).unwrap_or(0)) {
                    *until = slot.end;
                }
                if let Some(last) = last.get_mut(placed.voice) {
                    last.push(Last {
                        pitch: read.pitch,
                        string,
                        value,
                        bent: read.bend.end(from),
                    });
                }
                let key = facts.header.key_signature.key;
                let note = finished(read, (string, value), &placed, strings, key, from);
                slot.beat.notes.push(note);
            }
        }
    }
}

/// A note of a chord on its way to a string.
struct Placing {
    voice: usize,
    slot: usize,
    index: usize,
    pitch: i16,
    place: Option<(i8, i16)>,
    /// The note it goes on from.
    tied: Option<Last>,
}

/// The note that `note` of `voice` goes on from.
fn held_note(last: &[Vec<Last>], voice: usize, note: &ReadNote) -> Option<Last> {
    let own = last.get(voice).into_iter().flatten();
    let all = own.chain(last.iter().flatten()).copied();
    let mut same = all.filter(|last| last.pitch == note.pitch);
    let first = same.clone().next();
    same.find(|last| note.string == Some(last.string)).or(first)
}

impl Strings<'_> {
    /// Where the file says `note` is played, if that can be.
    fn written(&self, note: &ReadNote) -> Option<(i8, i16)> {
        let (string, fret) = (note.string?, note.fret?);
        let known = self.tuning.iter().any(|(own, _)| *own == string);
        (self.written && known && (0..=36).contains(&fret)).then_some((string, fret))
    }
}

/// Gives every note of `chord` without a place one: the highest first, each on the string with
/// the lowest fret that is left; one that still sounds (`held`) only when no other will do.
/// This is the simplest choice; `gscore-io` then fingers the whole track.
fn place_chord(
    chord: &mut [Placing],
    strings: &Strings,
    held: ByString<bool>,
    misfits: &mut MidiFit,
) {
    let mut used = [false; STRINGS];
    for note in chord.iter_mut() {
        if let Some((string, _)) = note.place {
            // Two notes on one string: the second looks for another.
            if smf::is_used(&used, string) {
                note.place = None;
                note.tied = None;
            } else {
                smf::take(&mut used, string);
            }
        }
    }
    let mut left: Vec<&mut Placing> = chord.iter_mut().filter(|n| n.place.is_none()).collect();
    left.sort_by_key(|note| std::cmp::Reverse(note.pitch));
    for note in left {
        let pitch = u8::try_from(note.pitch.clamp(0, 127)).unwrap_or(0);
        let mut taken = used;
        for (taken, held) in taken.iter_mut().zip(held) {
            *taken |= held;
        }
        let find = |used: &ByString<bool>| match strings.placement {
            Placement::Strings => smf::place_free(pitch, used, strings.tuning),
            Placement::Pitched => smf::place_pitched(pitch, used, strings.tuning),
            Placement::Drums => {
                let own = std::iter::once(smf::drum_string(pitch)).chain(1..=6);
                let mut free = own.filter(|string| !smf::is_used(used, *string));
                free.next()
                    .map(|string| ((string, i16::from(pitch)), false))
            }
        };
        let Some((place, moved)) = find(&taken).or_else(|| find(&used)) else {
            misfits.dropped = misfits.dropped.saturating_add(1);
            continue;
        };
        misfits.moved = misfits.moved.saturating_add(usize::from(moved));
        smf::take(&mut used, place.0);
        note.place = Some(place);
    }
}

/// `read` as a note of the song.
fn finished(
    read: &ReadNote,
    (string, value): (i8, i16),
    placed: &Placing,
    strings: &Strings,
    key: i8,
    bent: i32,
) -> Note {
    let mut note = read.note.clone();
    note.string = string;
    note.value = value;
    if placed.tied.is_some() {
        note.kind = NoteType::Tie;
    }
    if strings.placement == Placement::Drums {
        return note;
    }
    if strings.placement == Placement::Pitched {
        // The right hand, unless it is on a lower staff.
        note.effect.left_hand_finger = Fingering::Open;
        let hand = if strings.lower {
            &mut note.effect.left_hand_finger
        } else {
            &mut note.effect.right_hand_finger
        };
        *hand = read.finger.clone().unwrap_or(Fingering::Open);
    }
    note.effect.bend = read.bend.bend(bent);
    if read.trill {
        note.effect.trill = Some(TrillEffect {
            fret: i8::try_from(value.saturating_add(2)).unwrap_or(i8::MAX),
            duration: Duration {
                value: 16,
                ..Duration::default()
            },
        });
    }
    if let Some(spelled) = &read.spelled {
        let written = i32::from(read.pitch);
        // The file spells the note the instrument reads, in the key it reads.
        let shift = i32::from(strings.shift);
        let read_key = key_shifted(key, shift.saturating_neg());
        let as_usual = |swapped| {
            SpelledPitch::in_key(written, read_key, swapped).accidental == spelled.accidental
        };
        if !as_usual(false) {
            note.swap_accidentals = as_usual(true);
            let open = strings.tuning.iter().find(|(own, _)| *own == string);
            let open = open.map(|(_, pitch)| i16::from(*pitch));
            let count = i8::try_from(strings.tuning.len()).unwrap_or(0);
            // Only where the string and the fret make the pitch: not a harmonic.
            let sounding = read.pitch.saturating_add(strings.shift);
            if open.is_some_and(|open| open.saturating_add(value) == sounding) {
                let concert = if shift % 12 == 0 {
                    SpelledPitch {
                        octave: spelled.octave.saturating_add(shift / 12),
                        ..spelled.clone()
                    }
                } else {
                    SpelledPitch::in_key(i32::from(sounding), key, false)
                };
                note.gpif_pitch = Some(Box::new(KeptPitch {
                    string: count.saturating_add(1).saturating_sub(string),
                    fret: value,
                    open,
                    transpose: shift,
                    key: Some(key),
                    concert,
                    transposed: spelled.clone(),
                }));
            }
        }
    }
    note
}

/// How a part is made a track.
pub(super) struct Plan<'a> {
    pub(super) choice: &'a MidiTrackChoice,
    /// The part has its own strings and frets.
    pub(super) fixed: bool,
}

/// The semitones from the written pitch of `part` to the one its strings have.
fn shift_of(part: &Part, plan: &Plan, tuning: &[(i8, i8)], capo: u8) -> i16 {
    if !plan.fixed {
        return if part.percussion { 0 } else { part.transpose };
    }
    // Most files name the strings' real pitches; ours name the written ones.
    let mut votes = 0_i32;
    for note in part.notes() {
        let open = tuning.iter().find(|(own, _)| Some(*own) == note.string);
        if let (Some((_, open)), Some(fret)) = (open, note.fret) {
            let on_string = i16::from(*open)
                .saturating_add(i16::from(capo))
                .saturating_add(fret);
            let vote = i32::from(note.pitch == on_string);
            let other = i32::from(note.pitch.saturating_add(part.transpose) == on_string);
            votes = votes.saturating_add(vote).saturating_sub(other);
        }
    }
    if votes > 0 { 0 } else { part.transpose }
}

/// The open strings of `part`, the highest first, and its capo.
fn strings_of(part: &Part, plan: &Plan) -> (Vec<(i8, i8)>, u8) {
    let own = part.staves.iter().find(|staff| staff.tab);
    let capo = own.filter(|_| plan.fixed).map_or(0, |staff| staff.capo);
    let tuning = match plan.choice.instrument.placement() {
        Placement::Strings => plan.choice.strings(),
        placement => {
            let pitches = part.pitches();
            let bass = smf::is_bass(i32::from(plan.choice.program), &pitches);
            smf::tuning_for(bass, placement, &pitches)
        }
    };
    (tuning, capo)
}

/// Turns key signatures a transposing instrument reads into the ones that sound.
fn sound_keys(score: &mut Score, plans: &[Option<Plan>]) {
    let Some(index) = score.key_part else {
        return;
    };
    let Some(part) = score.parts.get(index) else {
        return;
    };
    let shift = match plans.get(index).and_then(Option::as_ref) {
        Some(plan) => {
            let (tuning, capo) = strings_of(part, plan);
            shift_of(part, plan, &tuning, capo)
        }
        None => part.transpose,
    };
    for bar in &mut score.bars {
        let key = &mut bar.header.key_signature.key;
        *key = key_shifted(*key, i32::from(shift));
    }
}

/// The voices of every staff of `part`, on their strings.
fn staves(part: &Part, plan: &Plan, bars: &[Bar], misfits: &mut MidiFit) -> Made {
    let placement = plan.choice.instrument.placement();
    let (tuning, capo) = strings_of(part, plan);
    let shift = shift_of(part, plan, &tuning, capo);
    let raised = tuning.iter();
    let raised: Vec<(i8, i8)> = raised
        .map(|(string, pitch)| {
            (
                *string,
                pitch.saturating_add(i8::try_from(capo).unwrap_or(0)),
            )
        })
        .collect();
    let strings = Strings {
        placement,
        tuning: &raised,
        written: plan.fixed,
        shift,
        lower: false,
    };
    let voices = part.staves.iter().enumerate().map(|(index, staff)| {
        let strings = Strings {
            lower: index > 0,
            ..strings
        };
        let mut voices = voices(staff, bars, misfits);
        for bars in &mut voices {
            for (slots, own) in bars.iter_mut().zip(&staff.bars) {
                if own.simile.is_some() {
                    slots.clear();
                }
            }
        }
        place(&mut voices, &strings, bars, misfits);
        voices
    });
    Made {
        staves: voices.collect(),
        tuning,
        capo,
        shift,
    }
}

struct Made {
    /// By staff, voice and bar.
    staves: Vec<Vec<Vec<Vec<Slot>>>>,
    tuning: Vec<(i8, i8)>,
    capo: u8,
    shift: i16,
}

/// What of `part` does not fit `plan`.
pub(super) fn fit(part: &Part, plan: &Plan, bars: &[Bar]) -> MidiFit {
    let mut misfits = MidiFit::default();
    staves(part, plan, bars, &mut misfits);
    misfits
}

/// The song `score` describes, its parts made as `plans` say; one without a plan is left out.
pub(super) fn song(score: &Score, plans: &[Option<Plan>]) -> Song {
    let mut score = score.clone();
    sound_keys(&mut score, plans);
    let score = &score;
    let headers = score.bars.iter().map(|bar| bar.header.clone());
    let titles = score.song.clone();
    let mut song = Song {
        name: titles.title,
        subtitle: titles.subtitle,
        album: titles.album,
        artist: titles.artist,
        author: titles.composer,
        words: titles.lyricist,
        writer: titles.transcriber,
        copyright: titles.copyright,
        measure_headers: headers.collect(),
        tempo: 120,
        anacrusis: score.pickup,
        ..Song::default()
    };
    song.key = song
        .measure_headers
        .first()
        .map_or_else(KeySignature::default, |header| header.key_signature.clone());
    let mut misfits = MidiFit::default();
    for (part, plan) in score.parts.iter().zip(plans) {
        if let Some(plan) = plan {
            add_track(&mut song, score, part, plan, &mut misfits);
        }
    }
    song.fold_grace_beats();
    place_tempos(&mut song, score);
    let MidiFit { moved, dropped } = misfits;
    if moved > 0 {
        song.notice.push(format!(
            "Imported from MusicXML: {moved} note(s) outside the range of the strings were moved by an octave."
        ));
    }
    let planned = score.parts.iter().zip(plans);
    for (part, _) in planned.filter(|(part, plan)| part.rewritten && plan.is_some()) {
        song.notice.push(format!(
            "Imported from MusicXML: {} changes to an instrument in another key; its notes sound right and are written for the first one.",
            if part.name.is_empty() { "a part" } else { &part.name }
        ));
    }
    if dropped > 0 {
        song.notice.push(format!(
            "Imported from MusicXML: {dropped} note(s) did not fit the available voices or strings and were left out."
        ));
    }
    song
}

fn add_track(song: &mut Song, score: &Score, part: &Part, plan: &Plan, misfits: &mut MidiFit) {
    let made = staves(part, plan, &score.bars, misfits);
    let placement = plan.choice.instrument.placement();
    let number = song.tracks.len();
    let mut staves = part.staves.iter().zip(made.staves).map(|(staff, voices)| {
        let bars = score.bars.iter().zip(&staff.bars).enumerate();
        let bars = bars.map(|(index, (bar, own))| measure(index, bar, own, &voices, number));
        bars.collect::<Vec<Measure>>()
    });
    let first = staves.next().unwrap_or_default();
    let program = i32::from(plan.choice.program);
    let name = part.title(plan.choice.program);
    let mut track = smf::track(number, name, placement, program, &made.tuning, first);
    track.short_name.clone_from(&part.short_name);
    if track.instrument_name.is_some() && !part.instrument.is_empty() {
        track.instrument_name = Some(part.instrument.clone());
    }
    track.offset = i32::from(made.capo);
    // How the instrument is written. A guitar's octave is often left out, or said by its clef.
    let strings = placement == Placement::Strings;
    let shift = i32::from(made.shift);
    let (chromatic, octaves) = (shift % 12, shift / 12);
    let usual = if strings { -1 } else { 0 };
    let octaves = match (strings, i32::from(part.clef_octave.unwrap_or(0))) {
        (true, 0) if octaves == 0 => usual,
        (true, clef) => octaves.saturating_add(clef).clamp(-3, 3),
        (false, _) => octaves,
    };
    if placement != Placement::Drums && (chromatic != 0 || octaves != usual) {
        track.transpose_chromatic = chromatic;
        track.transpose_octave = octaves;
        track.transpose_set = true;
    }
    if plan.fixed {
        track.settings.tablature = true;
        track.settings.notation = part.staves.iter().any(|staff| staff.notation);
        // Written in another key than it sounds in.
        if made.shift == 0 && part.transpose != 0 {
            track.transpose_sound = i32::from(part.transpose);
        }
    }
    let more = staves.map(|measures| SongStaff {
        measures,
        strings: track.strings.clone(),
        has_tuning: track.has_tuning,
        offset: track.offset,
        fret_count: track.fret_count,
        ..SongStaff::default()
    });
    track.staves = more.collect();
    for (at, down) in &part.pedals {
        let length = score.bars.get(at.0).map_or(1, |bar| bar.whole.max(1));
        if let Some(measure) = track.measures.get_mut(at.0) {
            #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
            let position = (at.1 as f64 / length as f64).clamp(0.0, 1.0) as f32;
            measure.pedals.push(PedalMark {
                position,
                down: *down,
            });
        }
    }
    song.tracks.push(track);
    song.channels
        .push(channel(part, placement, program, number));
}

/// How track `number` sounds.
fn channel(part: &Part, placement: Placement, program: i32, number: usize) -> MidiChannel {
    let own = if placement == Placement::Drums {
        9
    } else {
        // One each while they last, never the drums'.
        let own = u8::try_from(number.checked_rem(15).unwrap_or(0)).unwrap_or(0);
        own.saturating_add(u8::from(own >= 9))
    };
    let plain = MidiChannel::default();
    #[allow(clippy::cast_possible_truncation)]
    let level = |value: f64| value.round().clamp(0.0, 127.0) as i8;
    MidiChannel {
        channel: own,
        effect_channel: own,
        instrument: program,
        volume: part.volume.map_or(plain.volume, |own| level(own * 1.27)),
        balance: part
            .pan
            .map_or(plain.balance, |own| level(own / 90.0 * 64.0 + 64.0)),
        ..plain
    }
}

/// Bar `index` of a staff with `voices`.
fn measure(
    index: usize,
    bar: &Bar,
    own: &StaffBar,
    voices: &[Vec<Vec<Slot>>],
    track: usize,
) -> Measure {
    let voices = voices.iter().map(|bars| Voice {
        beats: bars
            .get(index)
            .into_iter()
            .flatten()
            .map(|slot| {
                let mut beat = slot.beat.clone();
                // No string was left for any of its notes.
                if beat.notes.is_empty() && beat.status == BeatStatus::Normal {
                    beat.status = BeatStatus::Rest;
                }
                beat
            })
            .filter(|beat| !(beat.grace && beat.notes.is_empty()))
            .collect(),
        ..Voice::default()
    });
    Measure {
        number: index.saturating_add(1),
        start: bar.header.start,
        track_index: track,
        header_index: index,
        time_signature: bar.header.time_signature.clone(),
        clef: own.clef.clone().unwrap_or(MeasureClef::Treble),
        has_clef: own.clef.is_some(),
        line_break: bar.line_break.clone().unwrap_or(LineBreak::None),
        simile_mark: own.simile.map(str::to_owned),
        voices: voices.collect(),
        ..Measure::default()
    }
}

/// Puts the tempos of `score` into `song`: the first is the song's, one at a bar's start the
/// bar's, any other the beat's that starts there.
fn place_tempos(song: &mut Song, score: &Score) {
    let mut inside = Vec::new();
    for tempo in &score.tempos {
        let (bar, at) = tempo.at;
        let length = score.bars.get(bar).map_or(1, |bar| bar.whole.max(1));
        let Some(header) = song.measure_headers.get_mut(bar) else {
            continue;
        };
        if at <= SLACK {
            header.tempo_mark = tempo.mark;
            if bar == 0 {
                song.tempo = tempo.bpm;
                song.hide_tempo = tempo.hidden;
                song.tempo_name.clone_from(&tempo.name);
                song.gpif_tempo_text = (!tempo.name.is_empty()).then(|| tempo.name.clone());
            } else {
                header.tempo = i32::from(tempo.bpm);
                header.hide_tempo = tempo.hidden;
                header.tempo_name.clone_from(&tempo.name);
            }
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let position = (at as f64 / length as f64).min(1.0);
        #[allow(clippy::cast_possible_truncation)]
        if position < 1.0 {
            let point = (position as f32, tempo.bpm, false);
            header.mid_tempos.push(point);
        }
        inside.push(MidTempo {
            bar,
            position,
            tempo: tempo.bpm.unsigned_abs(),
            mark: tempo.mark,
            gradual: false,
            hidden: tempo.hidden,
            name: tempo.name.clone(),
        });
    }
    place_mid_bar_tempos(song, &inside);
}
