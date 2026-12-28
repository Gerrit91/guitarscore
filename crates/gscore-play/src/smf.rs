//! Writes a [`Sequence`] as a Standard MIDI File (format 1): a conductor track with the
//! title, tempo changes, time and key signatures and the sections as markers, then one track
//! per song track. A fermata is a slower tempo, so that bars and time are those of the
//! exported audio.

use gscore_model::{Duration, Song, TimeSignature};

use crate::event::MidiEvent;
use crate::sequence::Sequence;
use crate::tempo::PPQ;

/// Longest delta time a variable-length quantity can hold (four bytes).
const MAX_DELTA: u64 = 0x0FFF_FFFF;
/// Longest text written into a meta event (track and song names).
const MAX_TEXT_BYTES: usize = 255;

/// Why a MIDI file could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmfError(pub String);

impl std::fmt::Display for SmfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot write the MIDI file: {}", self.0)
    }
}

impl std::error::Error for SmfError {}

/// A `.mid` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidiFile {
    /// What to write.
    pub bytes: Vec<u8>,
    /// Notes whose bend or slide is left out: every channel was in use.
    pub lost_bends: usize,
}

/// `sequence`, made from `song`, as a `.mid` file.
pub fn to_smf(sequence: &Sequence, song: &Song) -> Result<MidiFile, SmfError> {
    let midi = crate::midi::derive_for_file(&sequence.performance);
    let track_count = u16::try_from(sequence.tracks.len().saturating_add(1))
        .map_err(|_| SmfError("too many tracks".to_owned()))?;
    let ppq = u16::try_from(PPQ).map_err(|_| SmfError("tick resolution".to_owned()))?;
    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6_u32.to_be_bytes());
    out.extend_from_slice(&1_u16.to_be_bytes());
    out.extend_from_slice(&track_count.to_be_bytes());
    out.extend_from_slice(&ppq.to_be_bytes());

    // Conductor track: name, time signatures and tempo, merged by tick.
    let mut conductor: Vec<(u64, Vec<u8>)> = vec![(0, text_meta(0x03, song.title()))];
    let mut previous = None;
    let mut previous_key = None;
    for span in &sequence.measures {
        let signature = song
            .bar_length(span.measure)
            .filter(|_| span.lead > 0)
            .and_then(|length| pickup_signature(length, span.signature))
            .unwrap_or(span.signature);
        if previous != Some(signature) {
            conductor.push((span.start, time_signature_meta(signature)));
            previous = Some(signature);
        }
        let key = song.key_signature(span.measure);
        if let Some(key) = key.filter(|key| previous_key != Some(*key)) {
            let [sharps] = key.key.to_be_bytes();
            let bytes = vec![0xFF, 0x59, 0x02, sharps, u8::from(key.minor)];
            conductor.push((span.start, bytes));
            previous_key = Some(key);
        }
        if let Some(section) = song.section(span.measure) {
            conductor.push((span.start, text_meta(0x06, &section.title)));
        }
    }
    for &(tick, micros) in &tempo_with_holds(sequence) {
        let [_, a, b, c] = micros.min(0x00FF_FFFF).to_be_bytes();
        conductor.push((tick, vec![0xFF, 0x51, 0x03, a, b, c]));
    }
    conductor.sort_by_key(|(tick, _)| *tick);
    write_track(&mut out, &conductor, sequence.end)?;

    for (number, track) in sequence.tracks.iter().enumerate() {
        let mut events: Vec<(u64, Vec<u8>)> = vec![(0, text_meta(0x03, &track.name))];
        events.extend(
            midi.events
                .iter()
                .filter(|e| e.track == number)
                .map(|e| (e.tick, MidiEvent::bytes(&e.event))),
        );
        write_track(&mut out, &events, sequence.end)?;
    }
    Ok(MidiFile {
        bytes: out,
        lost_bends: midi.degraded_pitch_bends,
    })
}

/// Slowest tempo the format can hold, in microseconds per quarter note.
const SLOWEST: u64 = 0x00FF_FFFF;

/// The tempo points of `sequence`, its fermatas among them: a MIDI file cannot stop the time,
/// so the tempo is slower from the last note before the hold, just enough to take as long.
/// Bars before the fermata's keep their time.
fn tempo_with_holds(sequence: &Sequence) -> Vec<(u64, u32)> {
    let ppq = u64::from(PPQ);
    let mut points = sequence.tempo.points().to_vec();
    for &(end, hold) in sequence.tempo.pauses() {
        let strikes = sequence
            .events
            .iter()
            .filter(|event| event.tick < end && matches!(event.event, MidiEvent::NoteOn { .. }));
        let after = points.partition_point(|&(tick, _)| tick < end);
        let Some(&(changed, rate)) = after.checked_sub(1).and_then(|last| points.get(last)) else {
            continue;
        };
        let struck = strikes.map(|event| event.tick).max().unwrap_or(0);
        // Not over a tempo change, and long enough for the slowest tempo.
        let least = hold
            .saturating_mul(ppq)
            .div_ceil(SLOWEST.saturating_sub(rate.into()).max(1));
        let bars = sequence.measures.iter().map(|bar| bar.start);
        let bar = bars.filter(|start| *start < end).max().unwrap_or(0);
        let from = struck.max(bar).min(end.saturating_sub(least)).max(changed);
        let length = end.saturating_sub(from).max(1);
        let more = hold.saturating_mul(ppq).checked_div(length).unwrap_or(0);
        let slow = u64::from(rate).saturating_add(more).min(SLOWEST);
        let slow = u32::try_from(slow).unwrap_or(u32::MAX);
        let back = points.get(after).is_none_or(|&(tick, _)| tick > end);
        if from == changed {
            points.retain(|&(tick, _)| tick != changed);
        }
        points.push((from, slow));
        if back {
            points.push((end, rate));
        }
        points.sort_by_key(|&(tick, _)| tick);
    }
    points
}

/// Appends an `MTrk` chunk with `events` (sorted by tick) and the end-of-track at `end`.
fn write_track(out: &mut Vec<u8>, events: &[(u64, Vec<u8>)], end: u64) -> Result<(), SmfError> {
    let mut body = Vec::new();
    let mut last = 0_u64;
    for (tick, bytes) in events {
        write_vlq(&mut body, tick.saturating_sub(last));
        body.extend_from_slice(bytes);
        last = last.max(*tick);
    }
    write_vlq(&mut body, end.saturating_sub(last));
    body.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    let length =
        u32::try_from(body.len()).map_err(|_| SmfError("a track is too long".to_owned()))?;
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(&body);
    Ok(())
}

/// A meta event with text (UTF-8, cut at a character boundary if too long).
fn text_meta(kind: u8, text: &str) -> Vec<u8> {
    let mut end = text.len().min(MAX_TEXT_BYTES);
    while !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let bytes = text.as_bytes().get(..end).unwrap_or_default();
    let mut meta = vec![0xFF, kind];
    write_vlq(&mut meta, u64::try_from(bytes.len()).unwrap_or(0));
    meta.extend_from_slice(bytes);
    meta
}

/// A pickup bar's own time signature, so the bars after it start where they should in other
/// programs: 1/4 for one beat of 4/4. `None` for a length no signature has.
fn pickup_signature(length: Duration, whole: TimeSignature) -> Option<TimeSignature> {
    let lower = u64::from(whole.denominator()).max(length.denominator());
    let beats = length
        .numerator()
        .checked_mul(lower.checked_div(length.denominator())?)?;
    let signature =
        TimeSignature::new(u8::try_from(beats).ok()?, u16::try_from(lower).ok()?).ok()?;
    (signature.measure_length() == length).then_some(signature)
}

/// The time signature meta event (denominator as a power of two).
fn time_signature_meta(signature: TimeSignature) -> Vec<u8> {
    let power = u8::try_from(signature.denominator().trailing_zeros()).unwrap_or(2);
    // 24 MIDI clocks per metronome click, 8 32nd notes per quarter.
    vec![0xFF, 0x58, 0x04, signature.numerator(), power, 24, 8]
}

/// A MIDI variable-length quantity (7 bits per byte, most significant first).
fn write_vlq(out: &mut Vec<u8>, value: u64) {
    let value = value.min(MAX_DELTA);
    let mut groups = [0_u8; 4];
    let mut count = 0;
    let mut rest = value;
    loop {
        if let Some(slot) = groups.get_mut(count) {
            *slot = u8::try_from(rest & 0x7F).unwrap_or(0);
        }
        count = count.saturating_add(1);
        rest >>= 7;
        if rest == 0 || count == groups.len() {
            break;
        }
    }
    for index in (0..count).rev() {
        let group = groups.get(index).copied().unwrap_or(0);
        out.push(if index == 0 { group } else { group | 0x80 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vlq(value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        write_vlq(&mut out, value);
        out
    }

    #[test]
    fn variable_length_quantities_match_the_specification() {
        // Examples from the Standard MIDI File specification.
        assert_eq!(vlq(0), [0x00]);
        assert_eq!(vlq(0x40), [0x40]);
        assert_eq!(vlq(0x7F), [0x7F]);
        assert_eq!(vlq(0x80), [0x81, 0x00]);
        assert_eq!(vlq(0x2000), [0xC0, 0x00]);
        assert_eq!(vlq(0x3FFF), [0xFF, 0x7F]);
        assert_eq!(vlq(0x0FFF_FFFF), [0xFF, 0xFF, 0xFF, 0x7F]);
        assert_eq!(vlq(u64::MAX), [0xFF, 0xFF, 0xFF, 0x7F], "clamped");
    }

    #[test]
    fn long_names_are_cut_at_a_character_boundary() {
        let name = "é".repeat(200); // 400 bytes
        let meta = text_meta(0x03, &name);
        let text = &meta[4..]; // FF 03, two length bytes
        assert!(std::str::from_utf8(text).is_ok());
        assert!(text.len() <= MAX_TEXT_BYTES);
    }
}
