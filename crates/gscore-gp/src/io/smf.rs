//! A Standard MIDI File read as a song (M26, `craft-midi`): its title, tracks, tempos, time
//! and key signatures and markers, and every note placed on a guitar or a bass (or on the
//! drum kit) and put on the note grid.
//!
//! What a MIDI file cannot say is proposed here and can be chosen otherwise
//! ([`MidiFile`](super::smf_choices::MidiFile)). A melodic track plays a guitar in the
//! tuning the song's guitars most likely have (`tuning_guess`), each note on the string with the
//! lowest fret (`gscore-io` then fingers the whole track); one still out of reach is moved by an octave. Each quarter note of a track
//! has the grid its notes fit: sixteenths, triplets, or finer where they lie exactly on it.
//! A note longer than its beat is tied on; channel 10 (General MIDI's drums) becomes a
//! percussion track. Time signature changes apply at the next bar line when a file puts
//! them mid-bar.

use craft_midi::{CtrlKind, Note as MidiNote, Smf};
use fraction::ToPrimitive;

use crate::io::error::GpResult;
use crate::io::gpif_import::tempo::{MidTempo, place_mid_bar_tempos};
use crate::io::primitive::{low_i8, low_u8};
use crate::io::smf_choices::{
    MidiChoices, MidiFile, MidiFit, MidiGrid, MidiInstrument, MidiTrack, MidiTrackChoice,
};
use crate::io::smf_pitch::{Kind, Movement, Wheel, follows};
use crate::io::song::change_programs;
use crate::io::tuning_guess::{Played, guess};
use crate::model::*;

/// Standard guitar tuning: (legacy string, MIDI pitch of the open string), highest first
/// (string 1 = high E).
const GUITAR: &[(i8, i8)] = &[(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)];
/// A five-string bass in standard tuning (string 1 = high G), which reaches the low notes
/// a bass part has without moving them.
const BASS: &[(i8, i8)] = &[(1, 43), (2, 38), (3, 33), (4, 28), (5, 23)];
/// The longest fret a stringed instrument's note is placed on; a pitch beyond the strings'
/// reach is octave-shifted.
const MAX_FRET: i16 = 24;
/// General MIDI's drum channel, 0-based.
const DRUM_CHANNEL: u8 = 9;
/// Something for every string, by its number (1 = the highest).
pub(super) type ByString<T> = [T; STRINGS];
/// The strings a track can have, and one more: they are counted from 1.
pub(super) const STRINGS: usize = 13;
/// How a track's notes meet the strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Placement {
    /// A guitar or bass: frets up to [`MAX_FRET`], a pitch beyond them is octave-shifted.
    Strings,
    /// A voice, piano or other pitched instrument: Guitar Pro's stand-in tuning with its
    /// own fret, negative below the lowest string, so the pitch is kept exactly; shown as
    /// standard notation only.
    Pitched,
    /// The drum kit: its "frets" are the MIDI drum notes.
    Drums,
}
/// The note grid a start or end snaps to unless its notes ask for another: a 16th note.
const GRID: i64 = DURATION_QUARTER_TIME / 4;
/// A grid of triplets (sixteenths, and with them eighths).
const TRIPLETS: i64 = DURATION_QUARTER_TIME / 6;
/// Grids only for notes that lie exactly on them, as a program writes them and a player does
/// not: 32nds, quintuplets, 32nd triplets and 64ths.
const FINE_GRIDS: [i64; 5] = [
    DURATION_QUARTER_TIME / 8,
    DURATION_QUARTER_TIME / 5,
    DURATION_QUARTER_TIME / 12,
    DURATION_QUARTER_TIME / 16,
    DURATION_QUARTER_TIME / 24,
];
/// Notes that start within this are struck together: a 64th note.
const TOGETHER: i64 = DURATION_QUARTER_TIME / 16;
/// How far from a grid a note may be, in ticks, and still lie on it exactly (rounding from
/// another resolution).
const EXACT: i64 = 4;
/// The most measures one file may become (far above any song; bounds a hostile length).
const MAX_MEASURES: usize = 10_000;
/// The program of a channel that names none: a steel guitar.
pub(super) const DEFAULT_PROGRAM: i32 = 25;
/// The tempo when the file has none.
const DEFAULT_TEMPO: i16 = 120;

/// A note placed on an instrument, ready to become beats.
#[derive(Debug, Clone, Copy)]
struct Placed {
    /// Quantized start, in ticks.
    start: i64,
    /// Quantized end (always after `start`), in ticks.
    end: i64,
    /// The legacy string, 1 = the highest string.
    string: i8,
    /// The fret, or a drum's articulation.
    value: i16,
    velocity: i16,
    /// How it moves in pitch, by its place in [`Places::movements`].
    movement: Option<usize>,
}

/// A part's notes on the instrument.
#[derive(Debug, Default)]
struct Places {
    /// In order of their start.
    notes: Vec<Placed>,
    movements: Vec<Movement>,
}

/// The bar layout: one header per measure and each measure's length in ticks.
#[derive(Debug)]
struct Layout {
    headers: Vec<MeasureHeader>,
    lengths: Vec<i64>,
}

impl Song {
    /// Reads `bytes` as a Standard MIDI File, replacing this song (see the module docs for
    /// how the notes are placed).
    pub fn read_midi(&mut self, bytes: &[u8]) -> GpResult<()> {
        let file = MidiFile::read(bytes)?;
        *self = file.song(file.proposed())?;
        Ok(())
    }
}

/// Every part of `smf` that becomes a track, with the MIDI track it is from and how many
/// melodic parts that one has.
fn all_parts(smf: &Smf) -> Vec<(&craft_midi::SmfTrack, Part<'_>, usize)> {
    let mut all = Vec::new();
    for source in &smf.tracks {
        let parts = parts(source, smf.format == 0);
        let melodic = parts.iter().filter(|part| !part.percussion).count();
        all.extend(parts.into_iter().map(|part| (source, part, melodic)));
    }
    all
}

/// The tracks of `smf`, each with what is proposed for it.
pub(super) fn found(smf: &Smf) -> Vec<(MidiTrack, MidiTrackChoice)> {
    let parts = all_parts(smf).into_iter();
    let found = parts.map(|(source, part, melodic)| {
        let program = if part.percussion { 0 } else { part.program };
        let instrument = if part.percussion {
            MidiInstrument::Drums
        } else if !is_stringed(program) {
            MidiInstrument::Notation
        } else if is_bass(program, &part.pitches()) {
            MidiInstrument::Bass
        } else {
            MidiInstrument::Guitar
        };
        let pitches = part.notes.iter().map(|note| note.pitch);
        let track = MidiTrack {
            name: track_name(source.name.trim(), program, part.percussion, melodic),
            notes: part.notes.len(),
            lowest: pitches.clone().min().unwrap_or(0),
            highest: pitches.max().unwrap_or(0),
        };
        let choice = MidiTrackChoice {
            import: true,
            instrument,
            program: u8::try_from(program).unwrap_or(0),
            tuning: Vec::new(),
            frets: None,
        };
        ((track, choice), part.played(instrument))
    });
    let (mut found, played): (Vec<(MidiTrack, MidiTrackChoice)>, Vec<Played>) = found.unzip();
    for (track, (_, choice)) in found.iter_mut().enumerate() {
        choice.tuning = guess(&played, track);
    }
    found
}

/// The tuning proposed for part `track` on `instrument`, from the lowest string up; the other
/// parts play what is proposed for them.
pub(super) fn proposed_tuning(
    smf: &Smf,
    proposed: &MidiChoices,
    track: usize,
    instrument: MidiInstrument,
) -> Vec<u8> {
    let parts = all_parts(smf).into_iter().zip(&proposed.tracks).enumerate();
    let played = parts.map(|(index, ((_, part, _), choice))| {
        part.played(if index == track {
            instrument
        } else {
            choice.instrument
        })
    });
    guess(&played.collect::<Vec<_>>(), track)
}

/// How well part `track` of `smf` fits each of `choices`.
pub(super) fn fits(
    smf: &Smf,
    track: usize,
    choices: &[MidiTrackChoice],
    grid: MidiGrid,
) -> Vec<MidiFit> {
    let Some((source, part, _)) = all_parts(smf).into_iter().nth(track) else {
        return vec![MidiFit::default(); choices.len()];
    };
    let layout = layout(smf, end_of(smf));
    let grid = Grid::of(&part.notes, &layout, grid.rhythm());
    let wheel = Wheel::of(&source.sequence.ctrls);
    let fit = |choice: &MidiTrackChoice| {
        let mut misfits = MidiFit::default();
        let tuning = strings_of(&part, choice);
        place(&part, choice, &tuning, &grid, &wheel, &mut misfits);
        misfits
    };
    choices.iter().map(fit).collect()
}

/// The strings `part` is put on as `choice` says.
fn strings_of(part: &Part, choice: &MidiTrackChoice) -> Vec<(i8, i8)> {
    match choice.instrument.placement() {
        Placement::Strings => choice.strings(),
        placement => {
            let bass = is_bass(i32::from(choice.program), &part.pitches());
            tuning_for(bass, placement, &part.pitches())
        }
    }
}

/// The notes of `part` on the strings `tuning`.
fn place(
    part: &Part,
    choice: &MidiTrackChoice,
    tuning: &[(i8, i8)],
    grid: &Grid,
    wheel: &Wheel,
    misfits: &mut MidiFit,
) -> Places {
    let placement = choice.instrument.placement();
    let instrument = Instrument {
        placement,
        tuning,
        grid,
    };
    let wheel = (placement != Placement::Drums).then_some(wheel);
    place_notes(&part.notes, &instrument, wheel, misfits)
}

/// When the last note of `smf` ends.
fn end_of(smf: &Smf) -> i64 {
    let ends = smf.tracks.iter().map(|track| track.sequence.end_tick());
    ends.max().unwrap_or(0)
}

/// The channel of a part made a track as `choice` says: its own, but the drums' is for drums
/// alone. A melodic track that was on it gets one no part of the file uses.
fn channel_of(part: &Part, choice: &MidiTrackChoice, taken: &[u8]) -> u8 {
    let drums = choice.instrument == MidiInstrument::Drums;
    if drums {
        DRUM_CHANNEL
    } else if part.channel == DRUM_CHANNEL {
        // Its effect channel, the next one, is not the drums' either.
        let mut free = (0..15).filter(|channel| !(8..=9).contains(channel));
        free.find(|channel| !taken.contains(channel)).unwrap_or(0)
    } else {
        part.channel
    }
}

/// The song `smf` describes, its parts made as `choices` say (one for every part).
pub(super) fn from_smf(smf: &Smf, choices: &MidiChoices) -> GpResult<(Song, Vec<MidiTrackChoice>)> {
    let layout = layout(smf, end_of(smf));
    let mut song = Song {
        measure_headers: layout.headers.clone(),
        ..Default::default()
    };
    let mut misfits = MidiFit::default();
    let mut made = Vec::new();
    let parts = all_parts(smf);
    let mut taken: Vec<u8> = parts.iter().map(|(_, part, _)| part.channel).collect();
    for ((source, part, melodic), choice) in parts.iter().zip(&choices.tracks) {
        if !choice.import {
            continue;
        }
        let placement = choice.instrument.placement();
        let percussion = placement == Placement::Drums;
        let program = i32::from(choice.program);
        let tuning = strings_of(part, choice);
        let grid = Grid::of(&part.notes, &layout, choices.grid.rhythm());
        let wheel = Wheel::of(&source.sequence.ctrls);
        let places = place(part, choice, &tuning, &grid, &wheel, &mut misfits);
        if places.notes.is_empty() {
            continue;
        }
        let name = track_name(source.name.trim(), program, percussion, *melodic);
        let number = song.tracks.len();
        let measures = measures(&layout, &grid, &places, number);
        let mut track = track(number, name, placement, program, &tuning, measures);
        // Another sound than the file's stays for the whole track.
        if !percussion && !part.percussion && program == part.program {
            let changes = program_changes(part, &grid);
            change_programs(&mut track, u16::try_from(program).ok(), changes);
        }
        song.tracks.push(track);
        made.push(choice.clone());
        let channel = channel_of(part, choice, &taken);
        taken.push(channel);
        song.channels.push(MidiChannel {
            channel: low_u8(i32::from(channel)),
            effect_channel: low_u8(i32::from(channel).saturating_add(1)),
            instrument: program,
            ..channel_mix(source, part.channel)
        });
    }
    if song.tracks.is_empty() {
        return Err("the MIDI file has no notes to place".to_owned().into());
    }
    place_tempos(&mut song, smf, &layout);
    // What the model could not hold, said in the song's notices (Guitar Pro writes
    // "imported from ..." lines there too): nothing is changed silently.
    let MidiFit { moved, dropped } = misfits;
    if moved > 0 {
        song.notice.push(format!(
            "Imported from MIDI: {moved} note(s) outside the range of a 24-fret guitar or bass were moved by an octave."
        ));
    }
    if dropped > 0 {
        song.notice.push(format!(
            "Imported from MIDI: {dropped} note(s) could not be placed on the strings and were left out."
        ));
    }
    Ok((song, made))
}

/// The song's title: the name of the first track when that one only conducts (a file with
/// several tracks keeps its tempos there and names the song). `craft-midi` leaves such a
/// track out, so it is read here.
pub(super) fn title(bytes: &[u8]) -> Option<String> {
    let at = bytes.windows(4).position(|chunk| chunk == b"MTrk")?;
    let mut rest = bytes.get(at.checked_add(8)?..)?;
    let mut name = None;
    loop {
        let (_, event) = number(rest)?;
        // Only a conducting track has nothing but meta events.
        let [0xFF, kind, event @ ..] = event else {
            return None;
        };
        let (length, event) = number(event)?;
        let (text, after) = event.split_at_checked(length)?;
        match kind {
            0x2F => return name,
            0x03 if name.is_none() => {
                name = Some(String::from_utf8_lossy(text).trim().to_owned());
            }
            _ => {}
        }
        rest = after;
    }
}

/// The variable-length number `bytes` start with, and what follows it.
fn number(bytes: &[u8]) -> Option<(usize, &[u8])> {
    let last = bytes.iter().take(4).position(|byte| *byte < 0x80)?;
    let (number, rest) = bytes.split_at_checked(last.checked_add(1)?)?;
    let value = number.iter().fold(0_usize, |value, byte| {
        (value << 7) | usize::from(byte & 0x7F)
    });
    Some((value, rest))
}

/// What becomes one track of the song: the notes of a MIDI track on one channel, or on
/// several that play one instrument.
struct Part<'a> {
    /// The channel that is set up first.
    channel: u8,
    percussion: bool,
    /// The program of its first note.
    program: i32,
    /// Every program a channel of it is set to, in order: when, on which channel. Channels
    /// that share one are joined.
    programs: Vec<(i64, u8, i32)>,
    notes: Vec<&'a MidiNote>,
}

/// The parts of a MIDI track. Channels that play the same program are one instrument: a
/// string or a bent note often has a channel of its own (GuitarScore's export and Guitar
/// Pro's do so). When the file has all its instruments in one track (`together`), each
/// channel is an instrument.
fn parts(source: &craft_midi::SmfTrack, together: bool) -> Vec<Part<'_>> {
    let ctrls = &source.sequence.ctrls;
    let first_set = |channel: u8| ctrls.iter().find(|c| c.channel == channel).map(|c| c.tick);
    let mut channels: Vec<u8> = (0..16).collect();
    // Stable: channels set up at one time, or never, stay in their order.
    channels.sort_by_key(|channel| first_set(*channel).unwrap_or(i64::MAX));
    let mut parts: Vec<Part> = Vec::new();
    for channel in channels {
        let notes = source.sequence.notes.iter();
        let mut notes: Vec<&MidiNote> = notes.filter(|note| note.channel == channel).collect();
        let set = ctrls.iter().filter(|ctrl| {
            ctrl.channel == channel
                && matches!(ctrl.kind, CtrlKind::Program)
                && (0..=127).contains(&ctrl.value)
        });
        let set = set.map(|ctrl| (ctrl.tick, channel, ctrl.value));
        let mut programs: Vec<(i64, u8, i32)> = set.collect();
        if programs.is_empty() {
            if notes.is_empty() {
                continue;
            }
            programs.push((0, channel, DEFAULT_PROGRAM));
        }
        let percussion = channel == DRUM_CHANNEL;
        let same = parts.iter_mut().find(|part| {
            !together
                && part.percussion == percussion
                && part
                    .programs
                    .iter()
                    .any(|(.., own)| programs.iter().any(|(.., other)| own == other))
        });
        if let Some(part) = same {
            part.notes.append(&mut notes);
            part.programs.append(&mut programs);
        } else {
            parts.push(Part {
                channel,
                percussion,
                program: DEFAULT_PROGRAM,
                programs,
                notes,
            });
        }
    }
    parts.retain(|part| !part.notes.is_empty());
    for part in &mut parts {
        part.notes.sort_by_key(|note| (note.start, note.pitch));
        part.program = part
            .notes
            .first()
            .map_or(DEFAULT_PROGRAM, |note| part.program_of(note));
    }
    parts.sort_by_key(|part| part.channel);
    parts
}

impl Part<'_> {
    /// What it plays on `instrument`: notes that start together are a chord.
    fn played(&self, instrument: MidiInstrument) -> Played {
        let mut chords: Vec<(i64, Vec<u8>)> = Vec::new();
        for note in &self.notes {
            match chords.last_mut() {
                Some((start, chord)) if note.start.saturating_sub(*start) < TOGETHER => {
                    chord.push(note.pitch);
                }
                _ => chords.push((note.start, vec![note.pitch])),
            }
        }
        let chords = chords.into_iter().map(|(_, mut chord)| {
            chord.sort_unstable();
            chord.dedup();
            chord
        });
        Played {
            instrument,
            chords: chords.collect(),
        }
    }

    fn pitches(&self) -> Vec<u8> {
        self.notes.iter().map(|note| note.pitch).collect()
    }

    /// The program `note` plays.
    fn program_of(&self, note: &MidiNote) -> i32 {
        let own = self
            .programs
            .iter()
            .filter(|(_, channel, _)| *channel == note.channel);
        let before = own.clone().rfind(|(tick, ..)| *tick <= note.start);
        before
            .or(own.clone().next())
            .map_or(DEFAULT_PROGRAM, |(.., program)| *program)
    }
}

/// Where `part` goes on with another program, as `(bar, place in the bar, program)`: at the
/// first note that plays it.
fn program_changes(part: &Part, grid: &Grid) -> Vec<(usize, f32, u16)> {
    let mut current = part.program;
    let mut changes = Vec::new();
    for note in &part.notes {
        let program = part.program_of(note);
        if program == current {
            continue;
        }
        current = program;
        let place = grid.layout.bar_at(grid.start(note.start));
        if let (Some((bar, start, length)), Ok(program)) = (place, u16::try_from(program)) {
            let offset = grid.start(note.start).saturating_sub(start);
            changes.push((bar, offset as f32 / length as f32, program));
        }
    }
    changes
}

/// Puts the tempo changes of `smf` into `song`: the first is the song's, one at a bar's start
/// the bar's, any other goes to the beat that starts there or stays in its bar. A change less
/// than a quarter note after the one before is a step of a gradual one: played, not shown.
fn place_tempos(song: &mut Song, smf: &Smf, layout: &Layout) {
    let mut tempos = smf.tempos.clone();
    tempos.sort_by_key(|(tick, _)| *tick);
    song.tempo = DEFAULT_TEMPO;
    let mut current = DEFAULT_TEMPO;
    let mut last = None;
    let mut inside = Vec::new();
    for (tick, bpm) in tempos {
        let tempo = clamp_tempo(bpm);
        if tick <= 0 {
            song.tempo = tempo;
            current = tempo;
            continue;
        }
        if tempo == current {
            continue;
        }
        let Some((bar, start, length)) = layout.bar_at(tick) else {
            break;
        };
        let hidden = last.is_some_and(|last| tick.saturating_sub(last) < DURATION_QUARTER_TIME);
        let offset = tick.saturating_sub(start);
        let Some(header) = song.measure_headers.get_mut(bar) else {
            break;
        };
        if offset == 0 {
            header.tempo = i32::from(tempo);
            header.hide_tempo = hidden;
        } else {
            let position = offset as f64 / length as f64;
            header
                .mid_tempos
                .push((position.to_f32().unwrap_or(0.0), tempo, false));
            inside.push(MidTempo {
                bar,
                position,
                tempo: tempo.unsigned_abs(),
                mark: TempoMark::default(),
                gradual: false,
                hidden,
                name: String::new(),
            });
        }
        current = tempo;
        last = Some(tick);
    }
    place_mid_bar_tempos(song, &inside);
}

/// What a part's notes are placed on.
struct Instrument<'a> {
    placement: Placement,
    tuning: &'a [(i8, i8)],
    grid: &'a Grid<'a>,
}

/// A channel's mix as the file sets it: its first volume (controller 7), pan (10), reverb
/// send (91) and chorus send (93), else Guitar Pro's defaults (104, centre, no sends).
/// A song keeps one value per channel, so a mix that changes during the file keeps its
/// first value; the notes' own dynamics are not touched.
fn channel_mix(source: &craft_midi::SmfTrack, channel: u8) -> MidiChannel {
    let mut mix = MidiChannel::default();
    let mut heard = [false; 4];
    for ctrl in &source.sequence.ctrls {
        if ctrl.channel != channel {
            continue;
        }
        let Ok(value) = i8::try_from(ctrl.value) else {
            continue;
        };
        let CtrlKind::Cc(controller) = ctrl.kind else {
            continue;
        };
        let (slot, target) = match controller {
            7 => (0, &mut mix.volume),
            10 => (1, &mut mix.balance),
            91 => (2, &mut mix.reverb),
            93 => (3, &mut mix.chorus),
            _ => continue,
        };
        if heard.get(slot).copied() == Some(true) {
            continue;
        }
        if let Some(flag) = heard.get_mut(slot) {
            *flag = true;
        }
        *target = value;
    }
    mix
}

/// What a track is called: the MIDI track's own name, the program's when a track splits
/// into several channels and has no name, and "Drums" for the kit.
fn track_name(base: &str, program: i32, percussion: bool, channels: usize) -> String {
    let instrument = u8::try_from(program.clamp(0, 127)).unwrap_or(0);
    let instrument = CHANNEL_DEFAULT_NAMES
        .get(usize::from(instrument))
        .copied()
        .unwrap_or("");
    if percussion {
        return if base.is_empty() {
            "Drums".to_owned()
        } else if base.to_lowercase().contains("drum") {
            base.to_owned()
        } else {
            format!("{base} Drums")
        };
    }
    match (base.is_empty(), channels) {
        (true, _) => instrument.to_owned(),
        (false, 0 | 1) => base.to_owned(),
        (false, _) => format!("{base} — {instrument}"),
    }
}

/// Whether a part with a MIDI program is a bass's (General MIDI programs 32 to 39), not one
/// above a bass's frets that only has its sound.
pub(super) fn is_bass(program: i32, pitches: &[u8]) -> bool {
    let above = |pitch: &u8| i16::from(*pitch) > highest_pitch(BASS);
    let below = |pitch: &u8| *pitch < 28;
    (32..=39).contains(&program) && (!pitches.iter().any(above) || pitches.iter().any(below))
}

/// The strings of a bass, or of the guitar every other melodic track is placed on. A guitar
/// or bass that plays lower than its
/// open strings is tuned down, all strings alike and at most an octave, so that chords keep
/// their shapes and every note its pitch. A guitar whose highest notes would then be beyond
/// its frets has seven strings: the highest as it was, and the tuned-down ones below it.
pub(super) fn tuning_for(bass: bool, placement: Placement, pitches: &[u8]) -> Vec<(i8, i8)> {
    let strings = if bass { BASS } else { GUITAR };
    let open = strings.last().map_or(0, |(_, pitch)| *pitch);
    let down = pitches
        .iter()
        .filter_map(|pitch| open.checked_sub(i8::try_from(*pitch).ok()?))
        .filter(|down| placement == Placement::Strings && (1..=12).contains(down))
        .max()
        .unwrap_or(0);
    let tuned = strings.iter();
    let tuned: Vec<(i8, i8)> = tuned
        .map(|&(string, pitch)| (string, pitch.saturating_sub(down)))
        .collect();
    let lost = highest_pitch(&tuned)..highest_pitch(strings);
    let high = |pitch: &u8| lost.contains(&i16::from(*pitch).saturating_sub(1));
    if bass || !pitches.iter().any(high) {
        return tuned;
    }
    let below = tuned
        .iter()
        .map(|&(string, pitch)| (string.saturating_add(1), pitch));
    strings.iter().take(1).copied().chain(below).collect()
}

/// The highest pitch on a tuning's strings.
fn highest_pitch(tuning: &[(i8, i8)]) -> i16 {
    i16::from(tuning.first().map_or(64, |(_, pitch)| *pitch)).saturating_add(MAX_FRET)
}

/// Whether a program is a stringed instrument (a guitar or a bass); a keyboard, a synth or
/// a wind instrument has to be put on strings anyway, which the notice says.
pub(super) fn is_stringed(program: i32) -> bool {
    (24..=39).contains(&program)
}

/// A measure's length in ticks.
fn measure_length(signature: &TimeSignature) -> i64 {
    let denominator = i64::from(signature.denominator.value.max(1));
    i64::from(signature.numerator.max(0))
        .saturating_mul(4)
        .saturating_mul(DURATION_QUARTER_TIME)
        .checked_div(denominator)
        .unwrap_or(0)
        .max(GRID)
}

/// A duration's length in ticks.
fn length_of(duration: &Duration) -> i64 {
    let base = (DURATION_QUARTER_TIME.saturating_mul(4))
        .checked_div(i64::from(duration.value.max(1)))
        .unwrap_or(GRID);
    // One dot adds half the value, a second dot a quarter (never both flags: the model's
    // double dot is `double_dotted` alone).
    let mut length = base;
    if duration.dotted {
        length = length.saturating_add(base / 2);
    } else if duration.double_dotted {
        length = length.saturating_add(base / 2).saturating_add(base / 4);
    }
    length
        .saturating_mul(i64::from(duration.tuplet_times))
        .checked_div(i64::from(duration.tuplet_enters))
        .unwrap_or(length)
        .max(1)
}

/// The longest standard duration that fits in `room` ticks, or `None` when even a 64th
/// does not.
fn choose(room: i64) -> Option<Duration> {
    let mut best: Option<(i64, Duration)> = None;
    for value in [1_u16, 2, 4, 8, 16, 32, 64] {
        for (dotted, double_dotted) in [(false, false), (true, false), (false, true)] {
            let duration = Duration {
                value,
                dotted,
                double_dotted,
                min_time: 0,
                tuplet_enters: 1,
                tuplet_times: 1,
            };
            let length = length_of(&duration);
            if length <= room && best.as_ref().is_none_or(|(longest, _)| length > *longest) {
                best = Some((length, duration));
            }
        }
    }
    best.map(|(_, duration)| duration)
}

/// The steps a quarter note may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rhythm {
    /// Sixteenths, triplets and [`FINE_GRIDS`].
    Finest,
    Sixteenths,
    /// Sixteenths and triplets.
    Triplets,
}

/// The note grid of a part: a step for every quarter note of every bar, counted from the
/// bar's start (the last one of a bar may be shorter).
struct Grid<'a> {
    layout: &'a Layout,
    /// By bar and quarter note.
    steps: Vec<Vec<i64>>,
}

/// A quarter note of a [`Grid`].
struct Quarter {
    start: i64,
    length: i64,
    step: i64,
}

impl<'a> Grid<'a> {
    fn of(notes: &[&MidiNote], layout: &'a Layout, rhythm: Rhythm) -> Self {
        let quarters = |length: &i64| {
            let last = in_quarters(length.saturating_sub(1)).0;
            vec![QuarterNotes::default(); last.saturating_add(1)]
        };
        let mut found: Vec<Vec<QuarterNotes>> = layout.lengths.iter().map(quarters).collect();
        for note in notes {
            for (tick, starts) in [(note.start, true), (note.end(), false)] {
                let Some((bar, start, _)) = layout.bar_at(tick) else {
                    continue;
                };
                let (quarter, offset) = in_quarters(tick.saturating_sub(start));
                let bar = found.get_mut(bar);
                if let Some(own) = bar.and_then(|quarters| quarters.get_mut(quarter)) {
                    if starts {
                        own.starts.push((note.pitch, offset));
                    } else {
                        own.ends.push(offset);
                    }
                }
            }
        }
        let steps = found.into_iter().zip(&layout.lengths);
        let steps = steps.map(|(quarters, &length)| {
            let steps = quarters.into_iter().enumerate();
            let steps =
                steps.map(|(index, notes)| notes.step(quarter_length(length, index), rhythm));
            steps.collect()
        });
        Grid {
            layout,
            steps: steps.collect(),
        }
    }

    /// The quarter note `tick` is in.
    fn quarter(&self, tick: i64) -> Option<Quarter> {
        let (bar, start, length) = self.layout.bar_at(tick)?;
        let (index, offset) = in_quarters(tick.saturating_sub(start));
        Some(Quarter {
            start: tick.saturating_sub(offset),
            length: quarter_length(length, index),
            step: self.steps.get(bar)?.get(index).copied()?,
        })
    }

    /// `tick` on the grid.
    fn snapped(&self, tick: i64) -> i64 {
        let tick = tick.max(0);
        self.quarter(tick).map_or(tick, |quarter| {
            let offset = nearest(tick.saturating_sub(quarter.start), quarter.step);
            quarter.start.saturating_add(offset.min(quarter.length))
        })
    }

    /// Where a note that starts at `tick` starts on the grid: never at the end of the last bar.
    fn start(&self, tick: i64) -> i64 {
        let start = self.snapped(tick);
        match self.quarter(start) {
            Some(_) => start,
            None => start.saturating_sub(self.step(tick)),
        }
    }

    /// The step of the grid at `tick`.
    fn step(&self, tick: i64) -> i64 {
        self.quarter(tick).map_or(GRID, |quarter| quarter.step)
    }

    /// The longest duration for a beat at `at` that something ends or follows at `until`, and
    /// the ticks it takes. A tuplet stays within its quarter note.
    fn duration(&self, at: i64, until: i64) -> (Duration, i64) {
        let room = until.saturating_sub(at).max(1);
        let quarter = self.quarter(at);
        let offset = quarter.as_ref().map_or(0, |q| at.saturating_sub(q.start));
        let step = quarter.as_ref().map_or(GRID, |quarter| quarter.step);
        let left = quarter.map_or(room, |q| q.length.saturating_sub(offset));
        // A duration that ends among a tuplet's notes stops where that quarter note starts.
        let last = self.quarter(until.saturating_sub(1));
        let last = last.filter(|last| last.start > at && tuplet(last.step).0 > 1);
        let whole = last
            .filter(|last| until < last.start.saturating_add(last.length))
            .map_or(room, |last| last.start.saturating_sub(at));
        let (enters, times) = tuplet(step);
        let chosen = if enters == 1 || (offset == 0 && whole >= DURATION_QUARTER_TIME) {
            choose(whole)
        } else {
            choose_in_tuplet(offset, whole.min(left), step, (enters, times))
        };
        let duration = chosen.unwrap_or(Duration {
            value: 64,
            ..Duration::default()
        });
        let ticks = length_of(&duration).min(room);
        (duration, ticks)
    }
}

/// The quarter note `offset` is in and how far into it.
fn in_quarters(offset: i64) -> (usize, i64) {
    let quarter = offset.checked_div(DURATION_QUARTER_TIME).unwrap_or(0);
    let into = offset.checked_rem(DURATION_QUARTER_TIME).unwrap_or(0);
    (usize::try_from(quarter).unwrap_or(0), into)
}

/// How long quarter note `index` of a bar of `length` ticks is: the last may be cut short.
fn quarter_length(length: i64, index: usize) -> i64 {
    let before = i64::try_from(index).unwrap_or(i64::MAX);
    length
        .saturating_sub(before.saturating_mul(DURATION_QUARTER_TIME))
        .clamp(1, DURATION_QUARTER_TIME)
}

/// The multiple of `step` nearest to `offset`.
fn nearest(offset: i64, step: i64) -> i64 {
    offset
        .saturating_add(step / 2)
        .checked_div(step)
        .unwrap_or(0)
        .saturating_mul(step)
}

/// What happens in a quarter note, by the ticks since its start.
#[derive(Debug, Clone, Default)]
struct QuarterNotes {
    /// The pitch and place of each note that starts.
    starts: Vec<(u8, i64)>,
    ends: Vec<i64>,
}

impl QuarterNotes {
    /// The grid step for this quarter note, `length` ticks long. Where notes start decides:
    /// sixteenths, unless triplets come more than twice as near, a finer grid has them
    /// exactly, or sixteenths would put a note struck twice at one place. When none starts,
    /// an end exactly on a grid does.
    fn step(&self, length: i64, rhythm: Rhythm) -> i64 {
        if rhythm == Rhythm::Sixteenths {
            return GRID;
        }
        let starts: Vec<i64> = self.starts.iter().map(|(_, tick)| *tick).collect();
        let ticks = if starts.is_empty() {
            &self.ends
        } else {
            &starts
        };
        let place = |tick: i64, step: i64| nearest(tick, step).min(length);
        let off = |step: i64| {
            let each = ticks.iter();
            each.map(move |tick| tick.saturating_sub(place(*tick, step)).saturating_abs())
        };
        let exact = |step: i64| off(step).all(|off| off <= EXACT);
        let sum = |step: i64| off(step).fold(0_i64, i64::saturating_add);
        if exact(GRID) {
            return GRID;
        }
        let fine = FINE_GRIDS.into_iter().filter(|_| rhythm == Rhythm::Finest);
        let grids = [TRIPLETS].into_iter().chain(fine);
        let mut grids = grids.filter(|step| length.checked_rem(*step) == Some(0));
        if let Some(step) = grids.clone().find(|step| exact(*step)) {
            return step;
        }
        let one_place = |step: i64| {
            let mut struck: Vec<_> = self
                .starts
                .iter()
                .map(|&(pitch, tick)| (pitch, place(tick, step)))
                .collect();
            struck.sort_unstable();
            struck
                .windows(2)
                .filter(|two| two.first() == two.last())
                .count()
        };
        if one_place(GRID) > 0 {
            return grids
                .min_by_key(|step| (one_place(*step), sum(*step)))
                .unwrap_or(GRID);
        }
        let near = grids.next() == Some(TRIPLETS) && !starts.is_empty();
        if near && sum(TRIPLETS).saturating_mul(2) < sum(GRID) {
            TRIPLETS
        } else {
            GRID
        }
    }
}

/// The tuplet whose notes make a grid of `step`, as `(notes, in the time of)`.
fn tuplet(step: i64) -> (u8, u8) {
    match DURATION_QUARTER_TIME.checked_div(step) {
        Some(6 | 12 | 24) => (3, 2),
        Some(5) => (5, 4),
        _ => (1, 1),
    }
}

/// The longest duration that fits in `room` ticks, `offset` into a quarter note whose grid is
/// `step`, the notes of a tuplet: one of them, or a plain note that takes a whole number.
fn choose_in_tuplet(offset: i64, room: i64, step: i64, tuplet: (u8, u8)) -> Option<Duration> {
    let mut best: Option<(i64, Duration)> = None;
    for value in [4_u16, 8, 16, 32, 64] {
        for (enters, times) in [(1, 1), tuplet] {
            let duration = Duration {
                value,
                tuplet_enters: enters,
                tuplet_times: times,
                ..Duration::default()
            };
            let length = length_of(&duration);
            let fits = length.checked_rem(step) == Some(0)
                && (enters != 1 || offset.checked_rem(length) == Some(0));
            if fits && length <= room && best.as_ref().is_none_or(|(most, _)| length > *most) {
                best = Some((length, duration));
            }
        }
    }
    best.map(|(_, duration)| duration)
}

impl Layout {
    /// The bar `tick` is in, with its start and length.
    fn bar_at(&self, tick: i64) -> Option<(usize, i64, i64)> {
        let after = self.headers.partition_point(|header| header.start <= tick);
        let bar = after.checked_sub(1)?;
        let (start, length) = (self.headers.get(bar)?.start, *self.lengths.get(bar)?);
        (tick < start.saturating_add(length)).then_some((bar, start, length))
    }
}

/// The bars of `smf` and their lengths, each with the time and key signature in effect: from
/// tick 0 to the bar in which the last note ends, at most [`MAX_MEASURES`]. A marker is the
/// section of the bar it is in.
fn layout(smf: &Smf, end: i64) -> Layout {
    let mut meters = smf.meters.clone();
    meters.retain(|(_, numerator, denominator)| *numerator > 0 && *denominator > 0);
    meters.sort_by_key(|(tick, ..)| *tick);
    let mut keys = smf.key_sigs.clone();
    keys.sort_by_key(|(tick, ..)| *tick);
    let mut layout = Layout {
        headers: Vec::new(),
        lengths: Vec::new(),
    };
    let mut at = 0_i64;
    while layout.headers.len() < MAX_MEASURES && (at < end || layout.headers.is_empty()) {
        let mut signature = TimeSignature::default();
        let meter = meters.partition_point(|(tick, ..)| *tick <= at);
        if let Some((_, numerator, denominator)) =
            meter.checked_sub(1).and_then(|index| meters.get(index))
        {
            signature.numerator = low_i8(i32::from(*numerator));
            signature.denominator.value = u16::from(*denominator);
        }
        let key = keys.partition_point(|(tick, ..)| *tick <= at);
        let key = key.checked_sub(1).and_then(|index| keys.get(index));
        let length = measure_length(&signature);
        let next = at.saturating_add(length);
        let mut markers = smf.markers.iter();
        let marker =
            markers.find(|(tick, text)| (at..next).contains(tick) && !text.trim().is_empty());
        layout.headers.push(MeasureHeader {
            number: u16::try_from(layout.headers.len().saturating_add(1)).unwrap_or(u16::MAX),
            start: at,
            time_signature: signature,
            key_signature: key.map_or_else(KeySignature::default, |&(_, key, is_minor)| {
                KeySignature { key, is_minor }
            }),
            marker: marker.map(|(_, text)| Marker {
                title: text.trim().to_owned(),
                ..Marker::default()
            }),
            ..Default::default()
        });
        layout.lengths.push(length);
        at = next;
    }
    layout
}

/// A tempo as the model keeps it (a MIDI file may name any; a song holds 1 to 999).
fn clamp_tempo(bpm: f64) -> i16 {
    let bpm = bpm.round();
    if bpm.is_finite() {
        // Clamped to 1..=999 first, so the cast cannot truncate anything.
        #[allow(clippy::cast_possible_truncation)]
        {
            bpm.clamp(1.0, 999.0) as i16
        }
    } else {
        DEFAULT_TEMPO
    }
}

/// The notes of `notes` placed on the guitar (or drums), quantized. A chord's notes take
/// different strings, as many as the chord has, and leave the strings of held notes alone
/// where they can. With a `wheel`, notes move as it says, and one that slides to another has
/// it on its string.
fn place_notes(
    notes: &[&MidiNote],
    instrument: &Instrument,
    wheel: Option<&Wheel>,
    misfits: &mut MidiFit,
) -> Places {
    let &Instrument {
        placement,
        tuning,
        grid,
    } = instrument;
    let mut sorted: Vec<&MidiNote> = notes.to_vec();
    sorted.sort_by_key(|note| (note.start, note.pitch));
    let mut placed = Vec::with_capacity(notes.len());
    let mut movements: Vec<Movement> = Vec::new();
    // Slides under way: when they end, on which string, and the movement.
    let mut slides: Vec<(i64, i8, usize)> = Vec::new();
    let mut arrived: Vec<usize> = Vec::new();
    // Until when each string sounds.
    let mut sounding = [0_i64; STRINGS];
    let mut index = 0usize;
    while index < sorted.len() {
        let Some(first) = sorted.get(index) else {
            break;
        };
        let start = grid.start(first.start);
        let mut end_of_group = index;
        while sorted
            .get(end_of_group)
            .is_some_and(|note| grid.start(note.start) == start)
        {
            end_of_group = end_of_group.saturating_add(1);
        }
        let group = sorted.get(index..end_of_group).unwrap_or_default();
        let quantized = |note: &&MidiNote| {
            let start = grid.start(note.start);
            let end = grid
                .snapped(note.end())
                .max(start.saturating_add(grid.step(start)));
            (start, end)
        };
        if placement == Placement::Drums {
            let mut used = [false; STRINGS];
            let mut last = None;
            for note in group {
                let (start, end) = quantized(note);
                // The same drum twice at once is one hit.
                let hit = (note.start, note.pitch);
                if last.replace(hit) == Some(hit) {
                    continue;
                }
                let own = drum_string(note.pitch);
                // A drum's string means nothing: a second hit on it goes to a free one.
                let Some(string) = std::iter::once(own)
                    .chain(1..=6)
                    .find(|string| !is_used(&used, *string))
                else {
                    misfits.dropped = misfits.dropped.saturating_add(1);
                    continue;
                };
                take(&mut used, string);
                placed.push(Placed {
                    start,
                    end,
                    string,
                    value: i16::from(note.pitch),
                    velocity: i16::from(note.velocity.clamp(1, 127)),
                    movement: None,
                });
            }
        } else {
            // The highest note takes its string first, each the lowest fret still free, so
            // that a chord lies in one place on the neck; a pitch played twice comes last.
            let mut group = group.to_vec();
            group.sort_by_key(|note| std::cmp::Reverse(note.pitch));
            let mut last = None;
            let (twice, mut group): (Vec<&MidiNote>, Vec<&MidiNote>) = group
                .into_iter()
                .partition(|note| last.replace(note.pitch) == Some(note.pitch));
            group.extend(twice);
            // A note that ends just after the next one starts is a run played smoothly: its
            // string is free. One that goes on keeps it, if the chord can do without.
            let held = sounding.map(|until| until > start.saturating_add(GRID));
            let slid_to = |note: &MidiNote| {
                slides.iter().find(|(until, _, movement)| {
                    let kind = movements.get(*movement).map(|movement| movement.kind);
                    kind == Some(Some(Kind::SlideTo(note.pitch))) && follows(note.start, *until)
                })
            };
            let from: Vec<_> = group.iter().map(|note| slid_to(note).copied()).collect();
            let moves: Vec<Option<Movement>> = group
                .iter()
                .map(|note| wheel?.movement(note, notes_after(&sorted, note)))
                .collect();
            // Both notes of a slide are on one string.
            let slides_on = |(from, moves): (&Option<(i64, i8, usize)>, &Option<Movement>)| {
                let kind = moves.as_ref().and_then(|movement| movement.kind);
                let from = from.map(|(_, string, _)| string);
                let fits = |string: i8, open: i8| match kind {
                    Some(Kind::SlideTo(pitch)) => {
                        (0..=MAX_FRET).contains(&i16::from(pitch).saturating_sub(open.into()))
                            && from.is_none_or(|from| from == string)
                    }
                    _ => from == Some(string),
                };
                let strings = tuning.iter();
                let strings = strings.filter(|(string, open)| fits(*string, *open));
                let strings: Vec<i8> = strings.map(|(string, _)| *string).collect();
                if strings.is_empty() {
                    return from.into_iter().collect();
                }
                strings
            };
            let wanted: Vec<Vec<i8>> = from.iter().zip(&moves).map(slides_on).collect();
            let mut spots = chord_places(&group, &wanted, instrument, held);
            if spots.contains(&None) {
                spots = chord_places(&group, &wanted, instrument, [false; STRINGS]);
            }
            for (((note, spot), from), movement) in group.iter().zip(spots).zip(from).zip(moves) {
                let (start, end) = quantized(note);
                let Some(((string, value), shifted)) = spot else {
                    misfits.dropped = misfits.dropped.saturating_add(1);
                    continue;
                };
                arrived.extend(
                    from.filter(|(_, on, _)| *on == string)
                        .map(|(.., slide)| slide),
                );
                let movement = movement.map(|movement| {
                    movements.push(movement);
                    movements.len().saturating_sub(1)
                });
                slides.retain(|(_, on, _)| *on != string);
                slides.extend(movement.map(|movement| (note.end(), string, movement)));
                if let Some(until) = sounding.get_mut(usize::try_from(string).unwrap_or(0)) {
                    *until = end;
                }
                if shifted {
                    misfits.moved = misfits.moved.saturating_add(1);
                }
                placed.push(Placed {
                    start,
                    end,
                    string,
                    value,
                    velocity: i16::from(note.velocity.clamp(1, 127)),
                    movement,
                });
            }
        }
        index = end_of_group;
    }
    for (index, movement) in movements.iter_mut().enumerate() {
        if !arrived.contains(&index) {
            movement.ends_free();
        }
    }
    let mut places = Places {
        notes: placed,
        movements,
    };
    places.end_under_the_bar();
    places
}

/// The notes of `sorted` that `note` could slide to.
fn notes_after<'a, 'b>(sorted: &'a [&'b MidiNote], note: &MidiNote) -> &'a [&'b MidiNote] {
    let end = note.end();
    let from = sorted.partition_point(|other| other.start < end && !follows(other.start, end));
    let after = sorted.get(from..).unwrap_or_default();
    let count = after.partition_point(|other| follows(other.start, end));
    after.get(..count).unwrap_or_default()
}

/// The string and fret of each note of a chord, and whether it was moved by an octave; `None`
/// for one no string is left for. A note gets one of the strings it is `wanted` on if it can; a
/// `held` string is taken only when no other will do.
fn chord_places(
    group: &[&MidiNote],
    wanted: &[Vec<i8>],
    instrument: &Instrument,
    held: ByString<bool>,
) -> Vec<Option<((i8, i16), bool)>> {
    let mut used = [false; STRINGS];
    let place = |note: &MidiNote, used: &ByString<bool>| match instrument.placement {
        Placement::Strings => place_free(note.pitch, used, instrument.tuning),
        _ => place_pitched(note.pitch, used, instrument.tuning),
    };
    let mut first = Vec::with_capacity(group.len());
    for (note, wanted) in group.iter().zip(wanted) {
        let mut others = [true; STRINGS];
        for string in wanted {
            if let Some(other) = others.get_mut(usize::try_from(*string).unwrap_or(0)) {
                *other = is_used(&used, *string);
            }
        }
        let spot = place(note, &others);
        if let Some(((string, _), _)) = spot {
            take(&mut used, string);
        }
        first.push(spot);
    }
    let places = group.iter().zip(first).map(|(note, spot)| {
        if spot.is_some() {
            return spot;
        }
        let mut taken = used;
        for (taken, held) in taken.iter_mut().zip(held) {
            *taken |= held;
        }
        let spot = place(note, &taken).or_else(|| place(note, &used));
        if let Some(((string, _), _)) = spot {
            take(&mut used, string);
        }
        spot
    });
    places.collect()
}

/// Whether `string` is among the taken ones, `used[1..]`.
pub(super) fn is_used(used: &ByString<bool>, string: i8) -> bool {
    used.get(usize::try_from(string).unwrap_or(0)).copied() == Some(true)
}

/// Marks `string` as taken.
pub(super) fn take(used: &mut ByString<bool>, string: i8) {
    if let Some(taken) = used.get_mut(usize::try_from(string).unwrap_or(0)) {
        *taken = true;
    }
}

/// The free string with the lowest fret for `pitch` (`used[1..]` are the taken strings),
/// and whether the pitch had to be moved by an octave; `None` when every string is taken.
pub(super) fn place_free(
    pitch: u8,
    used: &ByString<bool>,
    tuning: &[(i8, i8)],
) -> Option<((i8, i16), bool)> {
    let highest = highest_pitch(tuning);
    let lowest = i16::from(tuning.last().map_or(40, |(_, pitch)| *pitch));
    let mut shifted = i16::from(pitch);
    let mut moved = false;
    while shifted > highest {
        shifted = shifted.saturating_sub(12);
        moved = true;
    }
    while shifted < lowest {
        shifted = shifted.saturating_add(12);
        moved = true;
    }
    let mut best: Option<(i16, i8)> = None;
    for &(string, open) in tuning {
        if is_used(used, string) {
            continue;
        }
        let fret = shifted.saturating_sub(i16::from(open));
        if (0..=MAX_FRET).contains(&fret) && best.is_none_or(|(lowest_fret, _)| fret < lowest_fret)
        {
            best = Some((fret, string));
        }
    }
    best.map(|(fret, string)| ((string, fret), moved))
}

/// The string and fret a pitched instrument's note sits at: the string whose open pitch is
/// the highest at or below the note (the smallest fret of 0 or more), so the pitch is exact;
/// a note below every string takes the lowest string with a negative fret, as Guitar Pro
/// writes a voice's low notes. `None` when every string is taken.
pub(super) fn place_pitched(
    pitch: u8,
    used: &ByString<bool>,
    tuning: &[(i8, i8)],
) -> Option<((i8, i16), bool)> {
    let pitch = i16::from(pitch);
    let mut best: Option<(i16, i8)> = None;
    for &(string, open) in tuning {
        if is_used(used, string) {
            continue;
        }
        let fret = pitch.saturating_sub(i16::from(open));
        if fret >= 0 && best.is_none_or(|(lowest, _)| fret < lowest) {
            best = Some((fret, string));
        }
    }
    if best.is_none() {
        for &(string, open) in tuning.iter().rev() {
            if !is_used(used, string) {
                best = Some((pitch.saturating_sub(i16::from(open)), string));
                break;
            }
        }
    }
    best.map(|(fret, string)| ((string, fret), false))
}

/// The string a drum articulation is played on, as Guitar Pro's own kit lays it out.
pub(super) fn drum_string(articulation: u8) -> i8 {
    match articulation {
        35 | 36 => 1,           // kick
        38 | 40 => 4,           // snare, rim shot
        37 | 39 => 4,           // side stick, clap
        41 | 43 | 45 => 2,      // toms, low to high
        47 | 48 | 50 => 3,      // toms, higher
        42 | 44 | 46 => 5,      // hi-hats
        49 | 51 | 53 | 57 => 6, // ride, ride bell
        52 | 55 | 59 => 6,      // china, splash
        54 | 56 | 58 => 6,      // tambourine, cowbell
        _ => 1,
    }
}

/// The measures of one track: beats with the notes and ties, rests where nothing sounds,
/// each measure filled exactly.
fn measures(layout: &Layout, grid: &Grid, places: &Places, track: usize) -> Vec<Measure> {
    let mut measures = Vec::with_capacity(layout.headers.len());
    let placed = &places.notes;
    let mut open: Vec<Placed> = Vec::new();
    let mut next = 0usize;
    for (index, header) in layout.headers.iter().enumerate() {
        let start = header.start;
        let length = layout.lengths.get(index).copied().unwrap_or(0).max(1);
        let end = start.saturating_add(length);
        let mut beats: Vec<Beat> = Vec::new();
        let mut at = start;
        while at < end {
            // The notes starting here (any that began before were tied or ended).
            let from = next;
            while placed.get(next).is_some_and(|note| note.start <= at) {
                next = next.saturating_add(1);
            }
            let onsets = placed.get(from..next).unwrap_or_default();
            // A tie lasts while its note still sounds at this beat.
            open.retain(|note| note.end > at);
            let next_onset = placed
                .get(next)
                .map(|note| note.start)
                .filter(|start| *start < end);
            let next_end = onsets
                .iter()
                .map(|note| note.end)
                .chain(open.iter().map(|note| note.end))
                .filter(|end| *end > at)
                .min();
            let until = next_onset
                .into_iter()
                .chain(next_end)
                .chain([end])
                .min()
                .unwrap_or(end);
            let (duration, ticks) = grid.duration(at, until);
            if onsets.is_empty() && open.is_empty() {
                beats.push(Beat {
                    duration,
                    status: BeatStatus::Rest,
                    ..Default::default()
                });
                at = at.saturating_add(ticks);
                continue;
            }
            let mut beat = Beat {
                duration,
                status: BeatStatus::Normal,
                ..Default::default()
            };
            // A re-struck string replaces its tie.
            let struck = |string| onsets.iter().any(|note| note.string == string);
            let held = open.iter().filter(|note| !struck(note.string));
            let sounding = held
                .map(|note| (note, true))
                .chain(onsets.iter().map(|note| (note, false)));
            places.write(&mut beat, sounding, (at, at.saturating_add(ticks)));
            beats.push(beat);
            at = at.saturating_add(ticks);
            // A string struck again has ended the note it held.
            open.retain(|note| note.end > at && !struck(note.string));
            open.extend(onsets.iter().filter(|note| note.end > at));
        }
        let mut measure = Measure {
            number: index.saturating_add(1),
            start,
            track_index: track,
            header_index: index,
            time_signature: header.time_signature.clone(),
            ..Default::default()
        };
        measure.voices.push(Voice {
            beats,
            ..Default::default()
        });
        measures.push(measure);
    }
    measures
}

impl Places {
    fn is_barred(&self, note: &Placed) -> bool {
        let movement = note.movement.and_then(|at| self.movements.get(at));
        movement.is_some_and(|movement| movement.kind == Some(Kind::Whammy))
    }

    /// The whammy bar moves every string: a note that keeps its pitch ends where one struck
    /// after it goes down with the bar, or with one it sounds together with.
    fn end_under_the_bar(&mut self) {
        let barred = self.notes.iter().filter(|note| self.is_barred(note));
        let barred: Vec<(i64, i64)> = barred.map(|note| (note.start, note.end)).collect();
        let mut barred = barred.as_slice();
        let steady: Vec<bool> = self
            .notes
            .iter()
            .map(|note| !self.is_barred(note))
            .collect();
        for (note, _) in self
            .notes
            .iter_mut()
            .zip(steady)
            .filter(|(_, steady)| *steady)
        {
            while let Some(((_, end), later)) = barred.split_first()
                && *end <= note.start
            {
                barred = later;
            }
            if let Some(&(start, end)) = barred.first() {
                note.end = note.end.min(if start > note.start { start } else { end });
            }
        }
    }

    /// Writes the notes `sounding` during `beat`, which lasts from tick `from` to `to`, each
    /// with whether it is tied, and the part of their movement that falls on the beat.
    fn write<'a>(
        &self,
        beat: &mut Beat,
        sounding: impl Iterator<Item = (&'a Placed, bool)>,
        (from, to): (i64, i64),
    ) {
        for (placed, tied) in sounding {
            let mut note = Note {
                string: placed.string,
                value: placed.value,
                velocity: placed.velocity,
                kind: if tied {
                    NoteType::Tie
                } else {
                    NoteType::Normal
                },
                ..Default::default()
            };
            let movement = placed.movement.and_then(|at| self.movements.get(at));
            let length = placed.end.saturating_sub(placed.start).max(1) as f64;
            let share = |tick: i64| tick.saturating_sub(placed.start) as f64 / length;
            let ends = to >= placed.end;
            if let Some(movement) = movement {
                let effect = &mut note.effect;
                effect.vibrato = movement.vibrato;
                match movement.kind {
                    Some(Kind::Bend) => effect.bend = movement.piece(share(from), share(to), tied),
                    Some(Kind::Whammy) => {
                        let bar = movement.piece(share(from), share(to), false);
                        // A note struck here says how the bar goes, or else one held.
                        let moves = &mut beat.effect.tremolo_bar;
                        if !tied || moves.is_none() {
                            *moves = bar.or(moves.take());
                        }
                    }
                    Some(Kind::SlideTo(_)) if ends => effect.slides.push(SlideType::ShiftSlideTo),
                    Some(Kind::SlideOut { up }) if ends => effect.slides.push(if up {
                        SlideType::OutUpWards
                    } else {
                        SlideType::OutDownwards
                    }),
                    Some(Kind::SlideIn { above }) if !tied => effect.slides.push(if above {
                        SlideType::IntoFromAbove
                    } else {
                        SlideType::IntoFromBelow
                    }),
                    _ => {}
                }
            }
            beat.notes.push(note);
        }
    }
}

/// One track with `measures`.
pub(super) fn track(
    index: usize,
    name: String,
    placement: Placement,
    program: i32,
    tuning: &[(i8, i8)],
    measures: Vec<Measure>,
) -> Track {
    let percussion = placement == Placement::Drums;
    let strings = if percussion {
        (1..=6).map(|string| (string, 0)).collect::<Vec<(i8, i8)>>()
    } else {
        tuning.to_vec()
    };
    let mut settings = TrackSettings::default();
    if placement == Placement::Pitched {
        // Standard notation only: the strings are Guitar Pro's stand-in for the pitch.
        settings.tablature = false;
        settings.notation = true;
    }
    let program = u8::try_from(program.clamp(0, 127)).unwrap_or(0);
    Track {
        number: i32::try_from(index.saturating_add(1)).unwrap_or(i32::MAX),
        name,
        channel_index: index,
        percussion_track: percussion,
        // A pitched track is not a string instrument: Guitar Pro's `voice` type keeps it
        // out of tablature, and its name is the General MIDI program's.
        instrument_type: (placement == Placement::Pitched).then(|| "voice".to_owned()),
        instrument_name: (placement == Placement::Pitched).then(|| {
            CHANNEL_DEFAULT_NAMES
                .get(usize::from(program))
                .copied()
                .unwrap_or("")
                .to_owned()
        }),
        fret_count: u8::try_from(MAX_FRET).unwrap_or(24),
        has_tuning: !percussion,
        settings,
        strings,
        measures,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;

    #[test]
    fn the_longest_duration_that_fits_is_chosen() {
        assert_eq!(length_of(&choose(3840).unwrap()), 3840);
        assert_eq!(length_of(&choose(3839).unwrap()), 3360);
        assert_eq!(length_of(&choose(960).unwrap()), 960);
        assert_eq!(length_of(&choose(240).unwrap()), 240);
        assert!(choose(30).is_none());
    }

    #[test]
    fn pitches_are_placed_on_the_lowest_fret() {
        // C4 (60): the B string's first fret.
        assert_eq!(place_free(60, &[false; STRINGS], GUITAR).unwrap().0, (2, 1));
        // Low E (40): the lowest string, open.
        assert_eq!(place_free(40, &[false; STRINGS], GUITAR).unwrap().0, (6, 0));
        // E4 (64): the highest string, open.
        assert_eq!(place_free(64, &[false; STRINGS], GUITAR).unwrap().0, (1, 0));
        // A bass's low E stays where it is on a bass.
        assert_eq!(place_free(28, &[false; STRINGS], BASS).unwrap().0, (4, 0));
        // A pitch no string reaches falls an octave.
        let (placement, moved) = place_free(100, &[false; STRINGS], GUITAR).unwrap();
        assert!(moved);
        assert!((1..=6).contains(&placement.0));
    }

    /// An SMF with one track of `notes` (and optional tempo/meter).
    fn smf_bytes(notes: Vec<craft_midi::Note>, drums: Vec<craft_midi::Note>) -> Vec<u8> {
        let sequence = |notes: Vec<craft_midi::Note>| craft_midi::Sequence {
            notes,
            ctrls: Vec::new(),
            sysex: Vec::new(),
        };
        let mut smf = Smf {
            format: 1,
            tracks: vec![craft_midi::SmfTrack {
                name: "Guitar".to_owned(),
                sequence: sequence(notes),
            }],
            tempos: vec![(0, 100.0)],
            meters: vec![(0, 4, 4)],
            markers: Vec::new(),
            key_sigs: Vec::new(),
        };
        if !drums.is_empty() {
            smf.tracks.push(craft_midi::SmfTrack {
                name: "Kit".to_owned(),
                sequence: sequence(drums),
            });
        }
        craft_midi::write_smf(&smf).expect("writes")
    }

    fn note(pitch: u8, start: i64, length: i64) -> craft_midi::Note {
        craft_midi::Note {
            pitch,
            velocity: 90,
            release_velocity: 64,
            channel: 0,
            start,
            length,
        }
    }

    fn drum(pitch: u8, start: i64) -> craft_midi::Note {
        craft_midi::Note {
            channel: DRUM_CHANNEL,
            ..note(pitch, start, 120)
        }
    }

    fn read(bytes: &[u8]) -> Song {
        let mut song = Song::default();
        song.read_midi(bytes).expect("reads");
        song
    }

    fn choice(instrument: MidiInstrument, program: u8, tuning: &[u8]) -> MidiTrackChoice {
        MidiTrackChoice {
            import: true,
            instrument,
            program,
            tuning: tuning.to_vec(),
            frets: None,
        }
    }

    #[test]
    fn a_track_is_made_as_chosen_and_the_fit_says_what_does_not() {
        let notes = vec![note(36, 0, 960), note(52, 960, 960)];
        let file = MidiFile::read(&smf_bytes(notes, vec![drum(36, 0)])).unwrap();
        assert_eq!(file.tracks().len(), 2);
        assert_eq!(
            (file.tracks()[0].lowest, file.tracks()[0].highest),
            (36, 52)
        );
        assert_eq!(file.proposed().tracks[1].instrument, MidiInstrument::Drums);
        // Proposed: a guitar tuned down to the C2.
        assert_eq!(file.proposed().tracks[0].tuning[0], 36);
        let guitar = choice(MidiInstrument::Guitar, 30, &[40, 45, 50, 55, 59, 64]);
        let bass = choice(MidiInstrument::Bass, 33, &[28, 33, 38, 43]);
        let fits = file.fits(0, &[guitar, bass.clone()], MidiGrid::Automatic);
        assert_eq!((fits[0].moved, fits[0].dropped), (1, 0));
        assert!(fits[1].is_whole());

        let drums = MidiTrackChoice {
            import: false,
            ..file.proposed().tracks[1].clone()
        };
        let choices = MidiChoices {
            grid: MidiGrid::Automatic,
            tracks: vec![bass, drums],
        };
        let song = file.song(&choices).unwrap();
        assert_eq!(song.tracks.len(), 1);
        assert_eq!(song.tracks[0].strings, [(1, 43), (2, 38), (3, 33), (4, 28)]);
        assert_eq!(song.channels[0].instrument, 33);
        assert!(song.notice.is_empty());
    }

    #[test]
    fn the_drums_channel_is_the_drums_alone() {
        let file = MidiFile::read(&smf_bytes(vec![note(60, 0, 960)], vec![drum(40, 0)])).unwrap();
        let choices = MidiChoices {
            grid: MidiGrid::Automatic,
            tracks: vec![
                choice(MidiInstrument::Drums, 0, &[]),
                choice(MidiInstrument::Guitar, 25, &[40, 45, 50, 55, 59, 64]),
            ],
        };
        let song = file.song(&choices).unwrap();
        assert!(song.tracks[0].percussion_track && !song.tracks[1].percussion_track);
        assert_eq!(song.channels[0].channel, DRUM_CHANNEL);
        assert_ne!(song.channels[1].channel, DRUM_CHANNEL);
    }

    #[test]
    fn a_chord_on_eight_strings_has_a_string_for_each_note() {
        let tuning = [30, 35, 40, 45, 50, 55, 59, 64];
        let notes = tuning.iter().map(|pitch| note(*pitch, 0, 960)).collect();
        let file = MidiFile::read(&smf_bytes(notes, Vec::new())).unwrap();
        let eight = choice(MidiInstrument::Guitar, 30, &tuning);
        assert!(file.fits(0, std::slice::from_ref(&eight), MidiGrid::Automatic)[0].is_whole());
        let song = file.song(&MidiChoices {
            grid: MidiGrid::Automatic,
            tracks: vec![eight],
        });
        let song = song.unwrap();
        let mut strings: Vec<i8> = song.tracks[0].measures[0].voices[0].beats[0]
            .notes
            .iter()
            .map(|note| note.string)
            .collect();
        strings.sort_unstable();
        assert_eq!(strings, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn the_rhythm_grid_can_be_kept_to_sixteenths() {
        let triplets = (0..3).map(|n| note(60, n * 320, 320)).collect();
        let file = MidiFile::read(&smf_bytes(triplets, Vec::new())).unwrap();
        let tuplets = |grid| {
            let choices = MidiChoices {
                grid,
                ..file.proposed().clone()
            };
            let song = file.song(&choices).unwrap();
            let beats = &song.tracks[0].measures[0].voices[0].beats;
            beats.iter().any(|beat| beat.duration.tuplet_enters == 3)
        };
        assert!(tuplets(MidiGrid::Automatic) && tuplets(MidiGrid::Triplets));
        assert!(!tuplets(MidiGrid::Sixteenths));
    }

    #[test]
    fn a_choice_that_cannot_be_is_made_as_proposed() {
        let file = MidiFile::read(&smf_bytes(vec![note(60, 0, 960)], Vec::new())).unwrap();
        for tuning in [vec![], vec![200], vec![40; 9]] {
            let choices = MidiChoices {
                grid: MidiGrid::Automatic,
                tracks: vec![choice(MidiInstrument::Guitar, 25, &tuning)],
            };
            assert_eq!(file.song(&choices).unwrap().tracks[0].strings, GUITAR);
        }
        assert_eq!(file.song(&MidiChoices::default()).unwrap().tracks.len(), 1);
    }

    #[test]
    fn one_note_becomes_a_beat_in_one_measure() {
        let song = read(&smf_bytes(vec![note(60, 0, 960)], Vec::new()));
        assert_eq!(song.tempo, 100);
        assert_eq!(song.measure_headers.len(), 1);
        assert_eq!(song.tracks.len(), 1);
        let track = song.tracks.first().expect("a track");
        assert!(!track.percussion_track);
        assert_eq!(track.strings, GUITAR.to_vec());
        let measure = track.measures.first().expect("a measure");
        let beats = &measure.voices.first().expect("a voice").beats;
        assert_eq!(beats.len(), 2, "the quarter note, then rests");
        let first = beats.first().expect("a beat");
        assert_eq!(first.duration.value, u16::from(DURATION_QUARTER));
        let played = first.notes.first().expect("a note");
        assert_eq!((played.string, played.value), (2, 1), "C4 on the B string");
        assert_eq!(played.kind, NoteType::Normal);
        // The measure is filled exactly: a dotted half rest follows the quarter.
        assert_eq!(
            beats.get(1).map(|beat| beat.status.clone()),
            Some(BeatStatus::Rest)
        );
        let total: i64 = beats.iter().map(|beat| length_of(&beat.duration)).sum();
        assert_eq!(total, 3840, "a whole 4/4 measure");
    }

    #[test]
    fn a_chord_is_one_beat_with_a_note_per_string() {
        let song = read(&smf_bytes(
            vec![note(60, 0, 960), note(64, 0, 960), note(67, 0, 960)],
            Vec::new(),
        ));
        let beats = &song.tracks[0].measures[0].voices[0].beats;
        let strings: Vec<i8> = beats[0].notes.iter().map(|note| note.string).collect();
        assert_eq!(strings.len(), 3);
        let mut sorted = strings.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 3, "different strings: {strings:?}");
    }

    /// Each note struck in the first track's beats with its pitch, start and length, its
    /// ties joined to it.
    #[allow(clippy::arithmetic_side_effects)]
    fn sounding(song: &Song) -> Vec<(i16, i64, i64)> {
        let track = &song.tracks[0];
        let mut notes: Vec<(i8, i16, i64, i64)> = Vec::new();
        let mut at = 0;
        for beat in track.measures.iter().flat_map(|bar| &bar.voices[0].beats) {
            let length = length_of(&beat.duration);
            let mut strings: Vec<i8> = beat.notes.iter().map(|note| note.string).collect();
            strings.sort_unstable();
            strings.dedup();
            assert_eq!(
                strings.len(),
                beat.notes.len(),
                "one note per string at {at}"
            );
            for note in &beat.notes {
                let open = track
                    .strings
                    .iter()
                    .find(|(string, _)| *string == note.string);
                let pitch = i16::from(open.expect("a string").1) + note.value;
                if note.kind == NoteType::Tie {
                    let held = notes.iter_mut().rev().find(|held| held.0 == note.string);
                    let held = held.expect("a note to hold");
                    assert_eq!((held.1, held.2 + held.3), (pitch, at), "the tie holds it");
                    held.3 += length;
                } else {
                    notes.push((note.string, pitch, at, length));
                }
            }
            at += length;
        }
        notes
            .into_iter()
            .map(|(_, pitch, start, length)| (pitch, start, length))
            .collect()
    }

    /// A note held while others are played keeps its string, and they take others.
    #[test]
    fn a_held_note_sounds_on_beside_the_notes_after_it() {
        // E4 for a bar; F#4 and G4 would lie on its string too.
        let song = read(&smf_bytes(
            vec![note(64, 0, 3840), note(66, 960, 960), note(67, 1920, 960)],
            Vec::new(),
        ));
        assert_eq!(
            sounding(&song),
            [(64, 0, 3840), (66, 960, 960), (67, 1920, 960)]
        );
    }

    /// A chord that needs the string of a held note gets it, before a note is left out.
    #[test]
    fn a_chord_takes_a_held_notes_string_when_it_needs_it() {
        let chord = [35, 42, 47].map(|pitch| note(pitch, 960, 960));
        let held = [note(33, 1920, 960), note(43, 0, 2880)];
        let song = read(&smf_bytes(
            chord.into_iter().chain(held).collect(),
            Vec::new(),
        ));
        assert!(song.notice.is_empty(), "{:?}", song.notice);
        assert_eq!(sounding(&song).len(), 5);
    }

    /// Notes that overlap a little are a run played smoothly: they stay on one string, and
    /// each ends where the next begins. So does a held note when no string is free.
    #[test]
    fn a_string_struck_again_ends_its_note() {
        let run = read(&smf_bytes(
            vec![note(64, 0, 1080), note(66, 960, 1080), note(67, 1920, 960)],
            Vec::new(),
        ));
        assert_eq!(
            sounding(&run),
            [(64, 0, 960), (66, 960, 960), (67, 1920, 960)]
        );
        assert!(
            run.tracks[0].measures[0].voices[0]
                .beats
                .iter()
                .flat_map(|beat| &beat.notes)
                .all(|note| note.string == 1)
        );
        let chord = [40, 45, 50, 55, 59, 64].map(|pitch| note(pitch, 0, 3840));
        let full = read(&smf_bytes(
            chord.into_iter().chain([note(66, 1920, 1920)]).collect(),
            Vec::new(),
        ));
        let notes = sounding(&full);
        assert_eq!(notes.len(), 7);
        assert!(notes.contains(&(66, 1920, 1920)), "{notes:?}");
        assert_eq!(notes.iter().filter(|note| note.2 == 3840).count(), 5);
    }

    /// Every drum hit of a beat arrives, also those Guitar Pro's kit has on one string.
    #[test]
    fn drums_struck_together_all_arrive() {
        for first in 35..=59_u8 {
            for second in first + 1..=59 {
                let song = read(&smf_bytes(
                    vec![note(60, 0, 960)],
                    vec![drum(first, 0), drum(second, 0)],
                ));
                let beat = &song.tracks[1].measures[0].voices[0].beats[0];
                let mut hits: Vec<_> = beat.notes.iter().map(|hit| hit.value).collect();
                hits.sort_unstable();
                assert_eq!(hits, [i16::from(first), i16::from(second)]);
                assert_ne!(beat.notes[0].string, beat.notes[1].string);
            }
        }
    }

    #[test]
    fn a_long_note_is_a_long_duration_or_tied_over_the_barline() {
        let long = read(&smf_bytes(vec![note(60, 0, 3840)], Vec::new()));
        let beats = &long.tracks[0].measures[0].voices[0].beats;
        assert_eq!(beats.len(), 1);
        assert_eq!(beats[0].duration.value, 1, "a whole note");

        let over = read(&smf_bytes(vec![note(60, 3360, 960)], Vec::new()));
        let first = &over.tracks[0].measures[0].voices[0].beats;
        let last = first.last().expect("the beat at the bar's end");
        assert_eq!(last.notes[0].kind, NoteType::Normal, "it starts here");
        assert_eq!(over.tracks[0].measures.len(), 2);
        let next = &over.tracks[0].measures[1].voices[0].beats[0];
        assert_eq!(
            next.notes[0].kind,
            NoteType::Tie,
            "and ties into the next bar"
        );
        assert_eq!((next.notes[0].string, next.notes[0].value), (2, 1));
    }

    #[test]
    fn three_four_time_gives_shorter_measures() {
        let sequence = craft_midi::Sequence {
            notes: vec![note(60, 0, 960)],
            ctrls: Vec::new(),
            sysex: Vec::new(),
        };
        let smf = Smf {
            format: 1,
            tracks: vec![craft_midi::SmfTrack {
                name: String::new(),
                sequence,
            }],
            tempos: vec![(0, 120.0)],
            meters: vec![(0, 3, 4)],
            markers: Vec::new(),
            key_sigs: Vec::new(),
        };
        let bytes = craft_midi::write_smf(&smf).expect("writes");
        let song = read(&bytes);
        let header = song.measure_headers.first().expect("a measure");
        assert_eq!(header.time_signature.numerator, 3);
        let total: i64 = song.tracks[0].measures[0].voices[0]
            .beats
            .iter()
            .map(|beat| length_of(&beat.duration))
            .sum();
        assert_eq!(total, 2880, "3/4");
    }

    #[test]
    fn channel_ten_becomes_a_percussion_track() {
        let song = read(&smf_bytes(vec![note(60, 0, 960)], vec![drum(35, 0)]));
        assert_eq!(song.tracks.len(), 2);
        let kit = &song.tracks[1];
        assert!(kit.percussion_track);
        let played = &kit.measures[0].voices[0].beats[0].notes[0];
        assert_eq!((played.string, played.value), (1, 35), "kick on its string");
    }

    #[test]
    fn a_file_without_notes_is_an_error() {
        let mut song = Song::default();
        let error = song
            .read_midi(&smf_bytes(Vec::new(), Vec::new()))
            .unwrap_err()
            .to_string();
        assert!(error.contains("no notes"), "{error}");
        let mut song = Song::default();
        assert!(song.read_midi(b"not a midi file").is_err());
    }

    /// An SMF with one track of `notes` whose channel says `program` (a program change at 0).
    fn smf_with_program(program: i32, notes: Vec<craft_midi::Note>) -> Vec<u8> {
        let smf = Smf {
            format: 1,
            tracks: vec![craft_midi::SmfTrack {
                name: "Instrument".to_owned(),
                sequence: craft_midi::Sequence {
                    notes,
                    ctrls: vec![craft_midi::CtrlEvent {
                        tick: 0,
                        channel: 0,
                        kind: CtrlKind::Program,
                        value: program,
                    }],
                    sysex: Vec::new(),
                },
            }],
            tempos: vec![(0, 120.0)],
            meters: vec![(0, 4, 4)],
            markers: Vec::new(),
            key_sigs: Vec::new(),
        };
        craft_midi::write_smf(&smf).expect("writes")
    }

    #[test]
    fn a_bass_keeps_its_low_notes() {
        // Program 33 (electric bass, fingers): a low E is the bass's open fourth string, not
        // an octave up, and with nothing below it there is no fifth.
        let song = read(&smf_with_program(
            33,
            vec![note(28, 0, 960), note(31, 960, 960)],
        ));
        let track = &song.tracks[0];
        assert_eq!(track.strings, BASS[..4]);
        let beats = &track.measures[0].voices[0].beats;
        assert_eq!((beats[0].notes[0].string, beats[0].notes[0].value), (4, 0));
        assert_eq!((beats[1].notes[0].string, beats[1].notes[0].value), (4, 3));
        assert!(song.notice.is_empty(), "{:?}", song.notice);
    }

    #[test]
    fn the_files_volume_and_pan_are_kept() {
        let ctrl = |controller, value| craft_midi::CtrlEvent {
            tick: 0,
            channel: 0,
            kind: CtrlKind::Cc(controller),
            value,
        };
        let smf = Smf {
            format: 1,
            tracks: vec![craft_midi::SmfTrack {
                name: "Band".to_owned(),
                sequence: craft_midi::Sequence {
                    notes: vec![note(60, 0, 960)],
                    ctrls: vec![ctrl(7, 64), ctrl(10, 20), ctrl(91, 40), ctrl(93, 8)],
                    sysex: Vec::new(),
                },
            }],
            tempos: vec![(0, 120.0)],
            meters: vec![(0, 4, 4)],
            markers: Vec::new(),
            key_sigs: Vec::new(),
        };
        let bytes = craft_midi::write_smf(&smf).expect("writes");
        let song = read(&bytes);
        let channel = song.channels.first().expect("a channel");
        assert_eq!(channel.volume, 64);
        assert_eq!(channel.balance, 20);
        assert_eq!(channel.reverb, 40);
        assert_eq!(channel.chorus, 8);

        // A file that sets none keeps Guitar Pro's defaults.
        let song = read(&smf_bytes(vec![note(60, 0, 960)], Vec::new()));
        let channel = song.channels.first().expect("a channel");
        assert_eq!((channel.volume, channel.balance), (104, 64));
    }

    #[test]
    fn a_file_that_keeps_its_channels_together_gets_a_track_each() {
        // Format 0: a piano (channel 0) and a bass (channel 1) in one track.
        let mut low = note(28, 0, 960);
        low.channel = 1;
        let smf = Smf {
            format: 0,
            tracks: vec![craft_midi::SmfTrack {
                name: "Band".to_owned(),
                sequence: craft_midi::Sequence {
                    notes: vec![note(96, 0, 960), low],
                    ctrls: vec![
                        craft_midi::CtrlEvent {
                            tick: 0,
                            channel: 0,
                            kind: CtrlKind::Program,
                            value: 0,
                        },
                        craft_midi::CtrlEvent {
                            tick: 0,
                            channel: 1,
                            kind: CtrlKind::Program,
                            value: 33,
                        },
                    ],
                    sysex: Vec::new(),
                },
            }],
            tempos: vec![(0, 120.0)],
            meters: vec![(0, 4, 4)],
            markers: Vec::new(),
            key_sigs: Vec::new(),
        };
        let bytes = craft_midi::write_smf(&smf).expect("writes");
        let song = read(&bytes);
        assert_eq!(song.tracks.len(), 2, "one track per channel");
        let piano = &song.tracks[0];
        assert_eq!(piano.instrument_type.as_deref(), Some("voice"));
        assert!(piano.name.starts_with("Band"));
        assert!(!piano.settings.tablature);
        let bass = &song.tracks[1];
        assert_eq!(bass.strings, BASS[..4]);
        assert_eq!(
            (
                bass.measures[0].voices[0].beats[0].notes[0].string,
                bass.measures[0].voices[0].beats[0].notes[0].value
            ),
            (4, 0),
            "the bass's low E stays low"
        );
    }

    #[test]
    fn a_pitched_track_survives_a_gp7_round_trip() {
        let song = read(&smf_with_program(
            0,
            vec![note(96, 0, 960), note(36, 960, 960)],
        ));
        let bytes = crate::io::gpx::write_gp_bytes(&song).expect("writes");
        let mut back = Song::default();
        back.read_gp(&bytes).expect("reads");
        let track = back.tracks.first().expect("a track");
        assert_eq!(track.instrument_type.as_deref(), Some("voice"));
        assert!(!track.settings.tablature, "notation only comes back");
        let expect = [(96_i16, 0_usize), (36, 1)];
        for (pitch, beat) in expect {
            let note = &track.measures[0].voices[0].beats[beat].notes[0];
            let open = i16::from(
                GUITAR
                    .iter()
                    .find(|(string, _)| *string == note.string)
                    .map_or(0, |(_, open)| *open),
            );
            assert_eq!(open.saturating_add(note.value), pitch, "beat {beat}");
        }
    }

    #[test]
    fn a_guitar_note_beyond_the_frets_is_moved_and_said_in_the_notice() {
        // Program 25 (steel guitar): a C7 is beyond a 24-fret guitar.
        let song = read(&smf_with_program(25, vec![note(96, 0, 960)]));
        assert_eq!(song.tracks[0].fret_count, 24);
        let played = &song.tracks[0].measures[0].voices[0].beats[0].notes[0];
        // It was moved down onto the neck rather than dropped.
        assert!((1..=6).contains(&played.string));
        assert!((0..=24).contains(&played.value));
        let notices = song.notice.join("\n");
        assert!(notices.contains("moved by an octave"), "{notices}");
    }

    /// A pitched track's note at `(string, fret)` has the pitch of its open string plus the
    /// fret, negative frets included (what `TrackView::written_pitch` computes).
    fn pitch_of(song: &Song, beat: usize) -> i16 {
        let note = &song.tracks[0].measures[0].voices[0].beats[beat].notes[0];
        let open = i16::from(
            GUITAR
                .iter()
                .find(|(string, _)| *string == note.string)
                .map_or(0, |(_, pitch)| *pitch),
        );
        open.saturating_add(note.value)
    }

    #[test]
    fn a_keyboard_keeps_every_pitch_on_a_pitched_track() {
        // Program 0 (acoustic grand): C7 is above a guitar's frets and C2 below its
        // lowest string; both keep their pitch, as Guitar Pro writes a voice's notes.
        let song = read(&smf_with_program(
            0,
            vec![note(96, 0, 960), note(36, 960, 960)],
        ));
        let track = &song.tracks[0];
        assert!(!track.percussion_track);
        assert_eq!(track.instrument_type.as_deref(), Some("voice"));
        assert!(
            !track.settings.tablature && track.settings.notation,
            "standard notation only"
        );
        assert_eq!(track.instrument_name.as_deref(), Some("Piano"));
        let low = &track.measures[0].voices[0].beats[1].notes[0];
        assert_eq!((low.string, low.value), (6, -4), "C2 under the low E");
        assert_eq!(pitch_of(&song, 0), 96);
        assert_eq!(pitch_of(&song, 1), 36);
        assert!(song.notice.is_empty(), "{:?}", song.notice);
    }

    #[test]
    fn drums_go_on_the_kits_strings() {
        assert_eq!(drum_string(35), 1);
        assert_eq!(drum_string(38), 4);
        assert_eq!(drum_string(42), 5);
        assert_eq!(drum_string(49), 6);
    }

    /// The lengths of the first track's beats in bar `bar`, as `(value, dotted, tuplet)`.
    fn values(song: &Song, bar: usize) -> Vec<(u16, bool, u8)> {
        let beats = song.tracks[0].measures[bar].voices[0].beats.iter();
        beats
            .map(|beat| {
                let duration = &beat.duration;
                (duration.value, duration.dotted, duration.tuplet_enters)
            })
            .collect()
    }

    /// Each quarter note has the grid its notes are on.
    #[test]
    fn triplets_and_short_notes_keep_their_places() {
        let run = |from: i64, step: i64, count: i64| {
            (0..count).map(move |index| note(64, from + index * step, step))
        };
        let notes: Vec<_> = run(0, 320, 3)
            .chain(run(960, 160, 6))
            .chain(run(1920, 120, 8))
            .chain(run(2880, 192, 5))
            // A dotted quarter over the beat, an eighth and a triplet that starts late.
            .chain([note(64, 3840, 1440), note(64, 5280, 480)])
            .chain([note(64, 6080, 640)])
            .collect();
        let wanted: Vec<_> = notes.iter().map(|n| (64, n.start, n.length)).collect();
        let song = read(&smf_bytes(notes, Vec::new()));
        assert_eq!(sounding(&song), wanted);
        let first: Vec<_> = [(8, 3, 3), (16, 6, 3), (32, 8, 1), (16, 5, 5)]
            .into_iter()
            .flat_map(|(value, count, tuplet)| vec![(value, false, tuplet); count])
            .collect();
        assert_eq!(values(&song, 0), first);
        assert_eq!(values(&song, 1)[..2], [(4, true, 1), (8, false, 1)]);
        assert_eq!(values(&song, 1)[2..4], [(8, false, 3), (4, false, 3)]);
    }

    /// A chord lies in one place on the neck, and its highest note has its string.
    #[test]
    fn a_chords_notes_take_the_strings_from_the_highest_down() {
        for pitches in [vec![57, 60, 64, 71], vec![61, 85], vec![30, 37, 42, 88]] {
            let chord = pitches.iter().map(|pitch| note(*pitch, 0, 960)).collect();
            let song = read(&smf_bytes(chord, Vec::new()));
            assert!(song.notice.is_empty(), "{pitches:?}: {:?}", song.notice);
            let notes = sounding(&song).into_iter();
            let mut got: Vec<_> = notes.map(|note| u8::try_from(note.0).unwrap()).collect();
            got.sort_unstable();
            assert_eq!(got, pitches);
        }
        let chord = [57, 60, 64, 71].map(|pitch| note(pitch, 0, 960)).to_vec();
        let song = read(&smf_bytes(chord, Vec::new()));
        let notes = &song.tracks[0].measures[0].voices[0].beats[0].notes;
        let mut places: Vec<_> = notes.iter().map(|note| (note.string, note.value)).collect();
        places.sort_unstable();
        assert_eq!(places, [(1, 7), (2, 5), (3, 5), (4, 7)]);
    }

    /// What a player plays a little early or late is still sixteenths, or triplets.
    #[test]
    fn notes_played_by_hand_go_to_the_nearest_sixteenth_or_triplet() {
        let hand = [8, 231, 497, 705, 975, 1300, 1587].map(|start| note(64, start, 100));
        let song = read(&smf_bytes(hand.to_vec(), Vec::new()));
        let starts: Vec<i64> = sounding(&song).iter().map(|note| note.1).collect();
        assert_eq!(starts, [0, 240, 480, 720, 960, 1280, 1600]);
    }

    #[test]
    fn a_guitar_is_tuned_down_to_its_lowest_note() {
        // A power chord on a low C sharp.
        let chord = [37, 44, 49].map(|pitch| note(pitch, 0, 960));
        let song = read(&smf_bytes(chord.to_vec(), Vec::new()));
        let open: Vec<i8> = song.tracks[0]
            .strings
            .iter()
            .map(|string| string.1)
            .collect();
        assert_eq!(open, [61, 56, 52, 47, 42, 37]);
        let mut pitches: Vec<i16> = sounding(&song).iter().map(|note| note.0).collect();
        pitches.sort_unstable();
        assert_eq!(pitches, [37, 44, 49]);
        assert!(song.notice.is_empty(), "{:?}", song.notice);
    }

    /// A part from a low B to the highest fret needs a seventh string.
    #[test]
    fn a_low_guitar_keeps_its_highest_notes() {
        let song = read(&smf_bytes(
            vec![note(35, 0, 960), note(88, 960, 960), note(42, 1920, 960)],
            Vec::new(),
        ));
        let open: Vec<i8> = song.tracks[0]
            .strings
            .iter()
            .map(|string| string.1)
            .collect();
        assert_eq!(open, [64, 59, 54, 50, 45, 40, 35]);
        assert_eq!(
            sounding(&song),
            [(35, 0, 960), (88, 960, 960), (42, 1920, 960)]
        );
        assert!(song.notice.is_empty(), "{:?}", song.notice);
    }

    /// A program change on `channel` at `tick`.
    fn program(tick: i64, channel: u8, value: i32) -> craft_midi::CtrlEvent {
        craft_midi::CtrlEvent {
            tick,
            channel,
            kind: CtrlKind::Program,
            value,
        }
    }

    /// A bent note has a channel of its own, set up like its track's: still one guitar. An
    /// instrument of its own is a track of its own.
    #[test]
    fn channels_that_play_one_instrument_are_one_track() {
        let on = |channel, pitch, start| craft_midi::Note {
            channel,
            ..note(pitch, start, 960)
        };
        let source = craft_midi::SmfTrack {
            name: "Lead".to_owned(),
            sequence: craft_midi::Sequence {
                notes: vec![on(2, 64, 0), on(5, 66, 960), on(6, 67, 1920), on(7, 60, 0)],
                ctrls: vec![
                    program(0, 2, 27),
                    program(480, 2, 30),
                    program(960, 5, 30),
                    program(1920, 6, 27),
                    program(0, 7, 73),
                ],
                sysex: Vec::new(),
            },
        };
        let smf = Smf {
            tracks: vec![source],
            ..Smf::default()
        };
        let song = read(&craft_midi::write_smf(&smf).expect("writes"));
        assert_eq!(song.tracks.len(), 2);
        assert_eq!(
            sounding(&song),
            [(64, 0, 960), (66, 960, 960), (67, 1920, 960)]
        );
        assert_eq!(song.channels[0].instrument, 27, "the sound it starts with");
        assert_eq!(song.channels[1].instrument, 73);
    }

    #[test]
    fn title_keys_markers_and_tempos_come_with_the_song() {
        let smf = Smf {
            tracks: vec![craft_midi::SmfTrack {
                name: "Guitar".to_owned(),
                sequence: craft_midi::Sequence {
                    notes: (0..12).map(|beat| note(60, beat * 960, 960)).collect(),
                    ctrls: Vec::new(),
                    sysex: Vec::new(),
                },
            }],
            tempos: vec![(0, 100.0), (1920, 80.0), (3840, 90.0), (3960, 95.0)],
            meters: vec![(0, 4, 4)],
            markers: vec![(3840, "Verse".to_owned())],
            key_sigs: vec![(0, -3, true), (7680, 2, false)],
            ..Smf::default()
        };
        let mut bytes = craft_midi::write_smf(&smf).expect("writes");
        // The conducting track is the first: its name is the song's title.
        let body = bytes.windows(4).position(|chunk| chunk == b"MTrk").unwrap() + 4;
        let length = u32::from_be_bytes(bytes[body..body + 4].try_into().unwrap());
        let name = b"\x00\xFF\x03\x05Title";
        bytes.splice(body..body + 4, (length + 9).to_be_bytes());
        bytes.splice(body + 4..body + 4, *name);
        let song = read(&bytes);
        assert_eq!(song.name, "Title");
        assert_eq!(song.measure_headers.len(), 3, "no empty bar at the end");
        let keys: Vec<_> = song
            .measure_headers
            .iter()
            .map(|header| (header.key_signature.key, header.key_signature.is_minor))
            .collect();
        assert_eq!(keys, [(-3, true), (-3, true), (2, false)]);
        let sections: Vec<_> = song
            .measure_headers
            .iter()
            .map(|header| header.marker.as_ref().map(|marker| marker.title.as_str()))
            .collect();
        assert_eq!(sections, [None, Some("Verse"), None]);
        assert_eq!(song.tempo, 100);
        let tempos: Vec<_> = song
            .tempo_points()
            .iter()
            .map(|point| (point.tick, point.tempo, point.hidden))
            .collect();
        // The last is a step of a gradual change, where no beat starts.
        assert_eq!(
            tempos,
            [(1920, 80, false), (3840, 90, false), (3960, 95, false)]
        );
        assert!(song.measure_headers[2].tempo == 0, "no tempo of its own");
    }
}
