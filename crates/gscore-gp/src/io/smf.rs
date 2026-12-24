//! A Standard MIDI File read as a song (M26, `craft-midi`): its tracks, tempo and time
//! signatures, and every note placed on a six-string guitar (or on the drum kit) and
//! quantized to a 16th-note grid, as Guitar Pro's MIDI import does.
//!
//! What a MIDI file cannot say is chosen here: a melodic track plays a guitar in standard
//! tuning, its notes on the string with the lowest fret, an octave shifted into the guitar's
//! range when there is none; a note longer than its beat is tied on; channel 10 (General
//! MIDI's drums) becomes a percussion track. Time signature changes apply at the next bar
//! line when a file puts them mid-bar.

use craft_midi::{CtrlKind, Note as MidiNote, Smf, read_smf};

use crate::io::error::GpResult;
use crate::io::primitive::{low_i8, low_u8};
use crate::model::*;

/// An instrument's strings: (legacy string, MIDI pitch of the open string), highest first.
struct Tuning {
    strings: &'static [(i8, i8)],
}

/// Standard guitar tuning (string 1 = high E).
const GUITAR: Tuning = Tuning {
    strings: &[(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
};
/// A five-string bass in standard tuning (string 1 = high G), which reaches the low notes
/// a bass part has without moving them.
const BASS: Tuning = Tuning {
    strings: &[(1, 43), (2, 38), (3, 33), (4, 28), (5, 23)],
};
/// The longest fret a stringed instrument's note is placed on; a pitch beyond the strings'
/// reach is octave-shifted.
const MAX_FRET: i16 = 24;
/// General MIDI's drum channel, 0-based.
const DRUM_CHANNEL: u8 = 9;
/// How a track's notes meet the strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// A guitar or bass: frets up to [`MAX_FRET`], a pitch beyond them is octave-shifted.
    Strings,
    /// A voice, piano or other pitched instrument: Guitar Pro's stand-in tuning with its
    /// own fret, negative below the lowest string, so the pitch is kept exactly; shown as
    /// standard notation only.
    Pitched,
    /// The drum kit: its "frets" are the MIDI drum notes.
    Drums,
}
/// The note grid a start or end snaps to: a 16th note.
const GRID: i64 = DURATION_QUARTER_TIME / 4;
/// The most measures one file may become (far above any song; bounds a hostile length).
const MAX_MEASURES: usize = 10_000;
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
}

/// A note still sounding when the next beat starts: it gets a tie there.
#[derive(Debug, Clone, Copy)]
struct Open {
    string: i8,
    value: i16,
    velocity: i16,
    end: i64,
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
        let smf = read_smf(bytes).map_err(|error| format!("MIDI: {error}"))?;
        *self = from_smf(&smf)?;
        Ok(())
    }
}

/// The song `smf` describes.
fn from_smf(smf: &Smf) -> GpResult<Song> {
    let end = smf
        .tracks
        .iter()
        .map(|track| track.sequence.end_tick())
        .max()
        .unwrap_or(0);
    let layout = layout(smf, end);
    let mut song = Song {
        tempo: smf
            .tempos
            .first()
            .map_or(DEFAULT_TEMPO, |(_, bpm)| clamp_tempo(*bpm)),
        measure_headers: layout.headers.clone(),
        ..Default::default()
    };
    // Notes the instrument could not reach were moved by an octave, or left out.
    let mut moved = 0usize;
    let mut dropped = 0usize;
    for (index, source) in smf.tracks.iter().enumerate() {
        // One track per channel with notes: a format-0 file keeps every instrument on one
        // channel strip otherwise, and each channel names its own program.
        let mut by_channel: [Vec<&MidiNote>; 16] = Default::default();
        for note in &source.sequence.notes {
            if let Some(notes) = by_channel.get_mut(usize::from(note.channel)) {
                notes.push(note);
            }
        }
        let melodic_channels = by_channel
            .iter()
            .enumerate()
            .filter(|(channel, notes)| *channel != usize::from(DRUM_CHANNEL) && !notes.is_empty())
            .count();
        let base = source.name.trim();
        for (channel, notes) in by_channel.iter().enumerate() {
            if notes.is_empty() {
                continue;
            }
            let Ok(channel) = u8::try_from(channel) else {
                continue;
            };
            let percussion = channel == DRUM_CHANNEL;
            let program = if percussion {
                0
            } else {
                program_at(smf, index, channel)
            };
            let tuning = tuning_for(program);
            let placement = if percussion {
                Placement::Drums
            } else if is_stringed(program) {
                Placement::Strings
            } else {
                Placement::Pitched
            };
            let placed = place_notes(notes, placement, &tuning, &mut moved, &mut dropped);
            if placed.is_empty() {
                continue;
            }
            let name = track_name(base, program, percussion, melodic_channels);
            let number = song.tracks.len();
            let measures = measures(&layout, &placed, number);
            song.tracks
                .push(track(number, name, placement, program, &tuning, measures));
            let mix = channel_mix(source, channel);
            song.channels.push(MidiChannel {
                channel: low_u8(i32::from(channel)),
                effect_channel: low_u8(i32::from(channel).saturating_add(1)),
                instrument: program,
                ..mix
            });
        }
    }
    if song.tracks.is_empty() {
        return Err("the MIDI file has no notes to place".to_owned().into());
    }
    // What the model could not hold, said in the song's notices (Guitar Pro writes
    // "imported from ..." lines there too): nothing is changed silently.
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
    Ok(song)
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

/// The first program change for `channel` in track `index` of `smf`; 25 (steel guitar) when
/// the file names none.
fn program_at(smf: &Smf, index: usize, channel: u8) -> i32 {
    smf.tracks
        .get(index)
        .and_then(|track| {
            track.sequence.ctrls.iter().find(|ctrl| {
                ctrl.channel == channel
                    && matches!(ctrl.kind, CtrlKind::Program)
                    && (0..=127).contains(&ctrl.value)
            })
        })
        .map_or(25, |ctrl| ctrl.value)
}

/// The instrument a MIDI program is a bass of (General MIDI programs 32 to 39), else the
/// guitar every other melodic track is placed on.
fn tuning_for(program: i32) -> Tuning {
    if (32..=39).contains(&program) {
        Tuning { ..BASS }
    } else {
        Tuning { ..GUITAR }
    }
}

/// Whether a program is a stringed instrument (a guitar or a bass); a keyboard, a synth or
/// a wind instrument has to be put on strings anyway, which the notice says.
fn is_stringed(program: i32) -> bool {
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
    length.max(1)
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

/// A whole number of ticks snapped to the grid.
fn snapped(tick: i64) -> i64 {
    let grid = GRID.max(1);
    let rounded = tick
        .max(0)
        .saturating_add(grid / 2)
        .checked_div(grid)
        .unwrap_or(0)
        .saturating_mul(grid);
    rounded.max(0)
}

/// The bars of `smf` and their lengths: one measure per time signature in effect, from tick
/// 0 to the measure that holds the last note, at most [`MAX_MEASURES`].
fn layout(smf: &Smf, end: i64) -> Layout {
    let mut meters = smf.meters.clone();
    meters.sort_by_key(|(tick, ..)| *tick);
    let mut tempos = smf.tempos.clone();
    tempos.sort_by_key(|(tick, _)| *tick);
    let mut headers = Vec::new();
    let mut lengths = Vec::new();
    let mut at = 0_i64;
    let mut meter_index = 0usize;
    let mut tempo_index = 0usize;
    let mut signature = TimeSignature::default();
    let mut tempo = DEFAULT_TEMPO;
    while headers.len() < MAX_MEASURES {
        while let Some(&(tick, numerator, denominator)) = meters.get(meter_index) {
            if tick > at {
                break;
            }
            if numerator > 0 && denominator > 0 {
                signature.numerator = low_i8(i32::from(numerator));
                signature.denominator.value = u16::from(denominator.max(1));
            }
            meter_index = meter_index.saturating_add(1);
        }
        while let Some(&(tick, bpm)) = tempos.get(tempo_index) {
            if tick > at {
                break;
            }
            if bpm.is_finite() && bpm >= 1.0 {
                tempo = clamp_tempo(bpm);
            }
            tempo_index = tempo_index.saturating_add(1);
        }
        let length = measure_length(&signature);
        headers.push(MeasureHeader {
            number: u16::try_from(headers.len().saturating_add(1)).unwrap_or(u16::MAX),
            start: at,
            time_signature: signature.clone(),
            tempo: i32::from(tempo),
            ..Default::default()
        });
        lengths.push(length);
        if at > end {
            break;
        }
        at = at.saturating_add(length);
        if at > end {
            break;
        }
    }
    Layout { headers, lengths }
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
/// where they can; `moved` counts notes moved by an octave because the guitar cannot reach
/// them, `dropped` those no string was left for.
fn place_notes(
    notes: &[&MidiNote],
    placement: Placement,
    tuning: &Tuning,
    moved: &mut usize,
    dropped: &mut usize,
) -> Vec<Placed> {
    let mut sorted: Vec<&MidiNote> = notes.to_vec();
    sorted.sort_by_key(|note| (note.start, note.pitch));
    let mut placed = Vec::with_capacity(notes.len());
    // Until when each string sounds.
    let mut sounding = [0_i64; 7];
    let mut index = 0usize;
    while index < sorted.len() {
        let Some(first) = sorted.get(index) else {
            break;
        };
        let start = snapped(first.start);
        let mut end_of_group = index;
        while sorted
            .get(end_of_group)
            .is_some_and(|note| snapped(note.start) == start)
        {
            end_of_group = end_of_group.saturating_add(1);
        }
        let group = sorted.get(index..end_of_group).unwrap_or_default();
        let quantized = |note: &&MidiNote| {
            let start = snapped(note.start);
            let end = snapped(note.end()).max(start.saturating_add(GRID));
            (start, end)
        };
        if placement == Placement::Drums {
            let mut used = [false; 7];
            for note in group {
                let (start, end) = quantized(note);
                let own = drum_string(note.pitch);
                // A drum's string means nothing: a second hit on it goes to a free one.
                let string = std::iter::once(own)
                    .chain(1..=6)
                    .find(|string| !is_used(&used, *string))
                    .unwrap_or(own);
                take(&mut used, string);
                placed.push(Placed {
                    start,
                    end,
                    string,
                    value: i16::from(note.pitch),
                    velocity: i16::from(note.velocity.clamp(1, 127)),
                });
            }
        } else {
            // The lowest notes take the strings first, each the lowest fret still free.
            let mut used = [false; 7];
            for note in group {
                let (start, end) = quantized(note);
                let place = |used: &[bool; 7]| match placement {
                    Placement::Strings => place_free(note.pitch, used, tuning),
                    _ => place_pitched(note.pitch, used, tuning),
                };
                // A note that ends just after the next one starts is a run played smoothly:
                // its string is free. One that goes on keeps it, if another will do.
                let mut taken = used;
                for (taken, until) in taken.iter_mut().zip(sounding) {
                    *taken |= until > start.saturating_add(GRID);
                }
                let spot = place(&taken).or_else(|| place(&used));
                let Some(((string, value), shifted)) = spot else {
                    *dropped = dropped.saturating_add(1);
                    continue;
                };
                take(&mut used, string);
                if let Some(until) = sounding.get_mut(usize::try_from(string).unwrap_or(0)) {
                    *until = end;
                }
                if shifted {
                    *moved = moved.saturating_add(1);
                }
                placed.push(Placed {
                    start,
                    end,
                    string,
                    value,
                    velocity: i16::from(note.velocity.clamp(1, 127)),
                });
            }
        }
        index = end_of_group;
    }
    placed
}

/// Whether `string` is among the taken ones, `used[1..=6]`.
fn is_used(used: &[bool; 7], string: i8) -> bool {
    used.get(usize::try_from(string).unwrap_or(0)).copied() == Some(true)
}

/// Marks `string` as taken.
fn take(used: &mut [bool; 7], string: i8) {
    if let Some(taken) = used.get_mut(usize::try_from(string).unwrap_or(0)) {
        *taken = true;
    }
}

/// The free string with the lowest fret for `pitch` (`used[1..=6]` are the taken strings),
/// and whether the pitch had to be moved by an octave; `None` when every string is taken.
fn place_free(pitch: u8, used: &[bool; 7], tuning: &Tuning) -> Option<((i8, i16), bool)> {
    let highest =
        i16::from(tuning.strings.first().map_or(64, |(_, pitch)| *pitch)).saturating_add(MAX_FRET);
    let lowest = i16::from(tuning.strings.last().map_or(40, |(_, pitch)| *pitch));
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
    for &(string, open) in tuning.strings {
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
fn place_pitched(pitch: u8, used: &[bool; 7], tuning: &Tuning) -> Option<((i8, i16), bool)> {
    let pitch = i16::from(pitch);
    let mut best: Option<(i16, i8)> = None;
    for &(string, open) in tuning.strings {
        if is_used(used, string) {
            continue;
        }
        let fret = pitch.saturating_sub(i16::from(open));
        if fret >= 0 && best.is_none_or(|(lowest, _)| fret < lowest) {
            best = Some((fret, string));
        }
    }
    if best.is_none() {
        for &(string, open) in tuning.strings.iter().rev() {
            if !is_used(used, string) {
                best = Some((pitch.saturating_sub(i16::from(open)), string));
                break;
            }
        }
    }
    best.map(|(fret, string)| ((string, fret), false))
}

/// The string a drum articulation is played on, as Guitar Pro's own kit lays it out.
fn drum_string(articulation: u8) -> i8 {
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
fn measures(layout: &Layout, placed: &[Placed], track: usize) -> Vec<Measure> {
    let mut measures = Vec::with_capacity(layout.headers.len());
    let mut open: Vec<Open> = Vec::new();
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
            let span = next_onset
                .into_iter()
                .chain(next_end)
                .chain([end])
                .min()
                .unwrap_or(end)
                .saturating_sub(at)
                .max(1);
            if onsets.is_empty() && open.is_empty() {
                let target = next_onset.unwrap_or(end).min(end);
                while at < target {
                    let duration = choose(target.saturating_sub(at)).unwrap_or_default();
                    let ticks = length_of(&duration).min(target.saturating_sub(at)).max(1);
                    beats.push(Beat {
                        duration,
                        status: BeatStatus::Rest,
                        ..Default::default()
                    });
                    at = at.saturating_add(ticks);
                }
                continue;
            }
            let Some(duration) = choose(span) else {
                // Shorter than a 64th: a 64th is the shortest the model holds.
                let duration = choose(60).unwrap_or_default();
                let ticks = length_of(&duration).min(end.saturating_sub(at)).max(1);
                let mut beat = Beat {
                    duration,
                    status: BeatStatus::Normal,
                    ..Default::default()
                };
                for note in open.iter().filter(|note| note.end > at) {
                    beat.notes.push(tie(note));
                }
                beats.push(beat);
                at = at.saturating_add(ticks);
                continue;
            };
            let ticks = length_of(&duration).min(end.saturating_sub(at)).max(1);
            let mut beat = Beat {
                duration,
                status: BeatStatus::Normal,
                ..Default::default()
            };
            for note in open.iter().filter(|note| note.end > at) {
                beat.notes.push(tie(note));
            }
            for note in onsets {
                // A re-struck string replaces its tie.
                beat.notes.retain(|held| held.string != note.string);
                beat.notes.push(Note {
                    string: note.string,
                    value: note.value,
                    velocity: note.velocity,
                    kind: NoteType::Normal,
                    ..Default::default()
                });
            }
            beats.push(beat);
            at = at.saturating_add(ticks);
            // A string struck again has ended the note it held.
            let struck = |string| onsets.iter().any(|note| note.string == string);
            open.retain(|note| note.end > at && !struck(note.string));
            for note in onsets.iter().filter(|note| note.end > at) {
                open.push(Open {
                    string: note.string,
                    value: note.value,
                    velocity: note.velocity,
                    end: note.end,
                });
            }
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

/// A tie note for `note`.
fn tie(note: &Open) -> Note {
    Note {
        string: note.string,
        value: note.value,
        velocity: note.velocity,
        kind: NoteType::Tie,
        ..Default::default()
    }
}

/// One track with `measures`.
fn track(
    index: usize,
    name: String,
    placement: Placement,
    program: i32,
    tuning: &Tuning,
    measures: Vec<Measure>,
) -> Track {
    let percussion = placement == Placement::Drums;
    let strings = if percussion {
        (1..=6).map(|string| (string, 0)).collect::<Vec<(i8, i8)>>()
    } else {
        tuning.strings.to_vec()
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
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
        assert_eq!(place_free(60, &[false; 7], &GUITAR).unwrap().0, (2, 1));
        // Low E (40): the lowest string, open.
        assert_eq!(place_free(40, &[false; 7], &GUITAR).unwrap().0, (6, 0));
        // E4 (64): the highest string, open.
        assert_eq!(place_free(64, &[false; 7], &GUITAR).unwrap().0, (1, 0));
        // A bass's low E stays where it is on a bass.
        assert_eq!(place_free(28, &[false; 7], &BASS).unwrap().0, (4, 0));
        // A pitch no string reaches falls an octave.
        let (placement, moved) = place_free(100, &[false; 7], &GUITAR).unwrap();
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

    #[test]
    fn one_note_becomes_a_beat_in_one_measure() {
        let song = read(&smf_bytes(vec![note(60, 0, 960)], Vec::new()));
        assert_eq!(song.tempo, 100);
        assert_eq!(song.measure_headers.len(), 1);
        assert_eq!(song.tracks.len(), 1);
        let track = song.tracks.first().expect("a track");
        assert!(!track.percussion_track);
        assert_eq!(track.strings, GUITAR.strings.to_vec());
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
        // an octave up.
        let song = read(&smf_with_program(
            33,
            vec![note(28, 0, 960), note(31, 960, 960)],
        ));
        let track = &song.tracks[0];
        assert_eq!(track.strings, BASS.strings.to_vec());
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
        assert_eq!(bass.strings, BASS.strings.to_vec());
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
                    .strings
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
                .strings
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
}
