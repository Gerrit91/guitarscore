//! Rasgueados: the fingers of the right hand roll the chord one after the other. A pattern's
//! strokes share the beat in its rhythm; each strikes the strings its own way.

use gscore_model::{Rasgueado, RasgueadoStroke, StrokeDirection};

use crate::effects::{scale, spread};
use crate::sounding::Sounding;
use crate::tempo::PPQ;

/// A finger crosses the strings within a 64th note, and within half of its share of the beat.
const CROSSING: u64 = PPQ as u64 / 16;
/// Velocity shares (percent): the strokes after the first, and those towards the low strings.
const LATER_PERCENT: u32 = 88;
const UPSTROKE_PERCENT: u32 = 90;
/// Without a pattern: three quick strikes, each a 64th note after the one before, softer.
const PLAIN_STEP: u64 = PPQ as u64 / 16;
const PLAIN_PERCENT: [u32; 3] = [100, 85, 70];

/// Plays every rasgueado of `notes` (a beat's notes are one after the other).
pub(crate) fn play(notes: Vec<Sounding>) -> Vec<Sounding> {
    let mut out = Vec::with_capacity(notes.len());
    for chord in notes.chunk_by(|a, b| {
        a.rasgueado.is_some()
            && a.rasgueado == b.rasgueado
            && (a.track, a.onset) == (b.track, b.onset)
    }) {
        match chord.first().and_then(|note| note.rasgueado) {
            None => out.extend_from_slice(chord),
            Some((Rasgueado::Plain, _)) => plain(chord, &mut out),
            Some((pattern, length)) => roll(chord, pattern.strokes(), length, &mut out),
        }
    }
    out
}

/// Strikes `chord` with each of `strokes`, which share `length` ticks from its beat on.
fn roll(chord: &[Sounding], strokes: &[RasgueadoStroke], length: u64, out: &mut Vec<Sounding>) {
    let shares: u64 = strokes.iter().map(|stroke| u64::from(stroke.share)).sum();
    let lowest = chord.iter().map(|note| note.string).max();
    // Where the share `before` starts.
    let at = |before: u64| {
        let ticks = length.saturating_mul(before).checked_div(shares);
        ticks.unwrap_or(0)
    };
    let first = out.len();
    let mut before: u64 = 0;
    for (index, stroke) in strokes.iter().enumerate() {
        let from = at(before);
        before = before.saturating_add(u64::from(stroke.share));
        let room = at(before).saturating_sub(from);
        let mut struck: Vec<Sounding> = chord
            .iter()
            .filter(|note| stroke.direction.is_some() || Some(note.string) == lowest)
            .filter_map(|note| {
                let start = note.onset.saturating_add(from);
                // A note shorter than the beat (staccato, a muted string) is as short at
                // every stroke, and ends with the beat at the latest.
                let beat_end = note.onset.saturating_add(length);
                let end = if note.end < beat_end {
                    let lasts = note.end.saturating_sub(note.start);
                    start.saturating_add(lasts).min(beat_end)
                } else {
                    note.end
                };
                let later = if index == 0 { 100 } else { LATER_PERCENT };
                let way = match stroke.direction {
                    Some(StrokeDirection::Up) => UPSTROKE_PERCENT,
                    _ => 100,
                };
                (start < end).then(|| Sounding {
                    start,
                    end,
                    velocity: scale(scale(note.velocity, later), way),
                    stroke: stroke.direction.or(note.stroke),
                    rasgueado: None,
                    ..*note
                })
            })
            .collect();
        if let Some(direction) = stroke.direction {
            spread(&mut struck, direction, CROSSING.min(room / 2));
        }
        // A string sounds until it is struck again; the last strike keeps the note's end.
        for note in out.get_mut(first..).unwrap_or_default() {
            let again = struck.iter().find(|next| next.string == note.string);
            if let Some(next) = again {
                note.end = note.end.min(next.start);
            }
        }
        out.append(&mut struck);
    }
}

/// Strikes `chord` three times in quick succession.
fn plain(chord: &[Sounding], out: &mut Vec<Sounding>) {
    let steps = u64::try_from(PLAIN_PERCENT.len()).unwrap_or(1);
    for note in chord {
        // Each strike sounds until the next one on its string; the last one keeps the note's
        // end, so nothing rings into the next note (strings were already cut to one note at a
        // time). A note too short for the strikes is struck once.
        let room = note.end.saturating_sub(note.start);
        let strikes = if room > PLAIN_STEP.saturating_mul(steps) {
            PLAIN_PERCENT.len()
        } else {
            1
        };
        let mut start = note.start;
        for (strike, percent) in PLAIN_PERCENT.into_iter().take(strikes).enumerate() {
            let next = start.saturating_add(PLAIN_STEP);
            let last = strike.saturating_add(1) == strikes;
            out.push(Sounding {
                start,
                end: if last { note.end } else { next },
                velocity: scale(note.velocity, percent),
                rasgueado: None,
                ..*note
            });
            start = next;
        }
    }
}
