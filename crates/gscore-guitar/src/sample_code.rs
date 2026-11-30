//! Lossless coding of the embedded 16-bit snippets (the recorded plucks and the air):
//! each sample is predicted from the ones before it and only the difference is kept,
//! Rice coded, as FLAC's fixed predictors do. The values come back exactly.
//!
//! A snippet (little endian, bits most significant first):
//!
//! ```text
//! f32 scale, u32 length, u32 coded bytes, then the coded bytes:
//!   u8 predictor order (0-4), then for each run of PARTITION samples:
//!   5 bits Rice parameter k, then each difference zigzagged, as
//!   (value >> k) zero bits, a one bit, and the low k bits
//! ```
//!
//! The arithmetic is on 16-bit samples and bit counts: a prediction of four of them is
//! at most 16 times a sample, a difference fits 21 bits, and the reader stops at the
//! data's end, so the module allows the arithmetic lint (nothing can overflow).

#![allow(clippy::arithmetic_side_effects)]

/// How many samples share one Rice parameter.
const PARTITION: usize = 256;
/// The highest predictor order (FLAC's fixed ones go to 4).
const MAX_ORDER: u8 = 4;
/// The highest Rice parameter (5 bits; a difference of an order-4 prediction of 16-bit
/// samples needs at most 21 bits).
const MAX_K: u32 = 24;

/// Samples as a scale and 16-bit values (the loudest at full scale).
pub(crate) fn quantize(samples: &[f32]) -> (f32, Vec<i16>) {
    let peak = samples
        .iter()
        .filter(|x| x.is_finite())
        .fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let scale = if peak > 0.0 {
        peak / f32::from(i16::MAX)
    } else {
        1.0
    };
    let values = samples
        .iter()
        .take(u32::MAX as usize)
        .map(|sample| {
            let value = if sample.is_finite() {
                (sample / scale)
                    .round()
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX))
            } else {
                0.0
            };
            // In range by the clamp above.
            #[allow(clippy::cast_possible_truncation)]
            let value = value as i16;
            value
        })
        .collect();
    (scale, values)
}

/// The prediction of the sample after `before` with `order` (lower at the start, where
/// fewer came before).
fn predict(before: &[i16], order: u8) -> i32 {
    let s = |back: usize| {
        before
            .len()
            .checked_sub(back)
            .and_then(|at| before.get(at))
            .map_or(0, |&value| i32::from(value))
    };
    match order.min(u8::try_from(before.len()).unwrap_or(MAX_ORDER)) {
        0 => 0,
        1 => s(1),
        2 => 2 * s(1) - s(2),
        3 => 3 * s(1) - 3 * s(2) + s(3),
        _ => 4 * s(1) - 6 * s(2) + 4 * s(3) - s(4),
    }
}

fn zigzag(value: i32) -> u32 {
    // The usual sign folding: 0, -1, 1, -2, 2 … to 0, 1, 2, 3, 4 …
    #[allow(clippy::cast_sign_loss)]
    let folded = ((value << 1) ^ (value >> 31)) as u32;
    folded
}

fn unzigzag(value: u32) -> i32 {
    // The inverse of `zigzag`: the high bits are the magnitude, the low bit the sign.
    #[allow(clippy::cast_possible_wrap)]
    let value = ((value >> 1) as i32) ^ -((value & 1) as i32);
    value
}

/// The Rice parameter that codes `run` in the fewest bits, and that many bits.
fn best_k(run: &[u32]) -> (u32, u64) {
    (0..=MAX_K)
        .map(|k| {
            let bits: u64 = run
                .iter()
                .map(|&u| u64::from(u >> k) + 1 + u64::from(k))
                .sum();
            (k, bits)
        })
        .min_by_key(|&(_, bits)| bits)
        .unwrap_or((0, 0))
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    current: u8,
    used: u32,
}

impl BitWriter {
    fn bit(&mut self, one: bool) {
        self.current = (self.current << 1) | u8::from(one);
        self.used += 1;
        if self.used == 8 {
            self.bytes.push(self.current);
            self.current = 0;
            self.used = 0;
        }
    }

    fn bits(&mut self, value: u32, count: u32) {
        for at in (0..count).rev() {
            self.bit(value >> at & 1 == 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.bytes.push(self.current << (8 - self.used));
        }
        self.bytes
    }
}

/// Reads bits most significant first, a byte at a time into a 64-bit window.
struct BitReader<'a> {
    bytes: &'a [u8],
    /// The next byte to take into the window.
    next: usize,
    /// The window's bits, the next at the top.
    window: u64,
    /// How many bits of the window are the file's.
    held: u32,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        BitReader {
            bytes,
            next: 0,
            window: 0,
            held: 0,
        }
    }

    fn fill(&mut self) {
        while self.held <= 56 {
            let Some(&byte) = self.bytes.get(self.next) else {
                return;
            };
            self.window |= u64::from(byte) << (56 - self.held);
            self.held += 8;
            self.next += 1;
        }
    }

    /// `count` bits (at most 32).
    fn bits(&mut self, count: u32) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        self.fill();
        if self.held < count {
            return None;
        }
        let value = u32::try_from(self.window >> (64 - count)).ok()?;
        self.window <<= count;
        self.held -= count;
        Some(value)
    }

    /// How many zero bits come before the next one bit, which is taken too; `None` past
    /// `limit` zeros or the end.
    fn unary(&mut self, limit: u32) -> Option<u32> {
        let mut zeros = 0_u32;
        loop {
            self.fill();
            if self.held == 0 {
                return None;
            }
            let run = self.window.leading_zeros().min(self.held);
            zeros += run;
            if zeros > limit {
                return None;
            }
            if run < self.held {
                // The one bit after the zeros (`run` < 64 here).
                self.window = self.window << run << 1;
                self.held -= run + 1;
                return Some(zeros);
            }
            self.window = 0;
            self.held = 0;
        }
    }
}

/// `values` coded with `order`.
fn code(values: &[i16], order: u8) -> Vec<u8> {
    let differences: Vec<u32> = values
        .iter()
        .enumerate()
        .map(|(at, &value)| {
            zigzag(i32::from(value) - predict(values.get(..at).unwrap_or_default(), order))
        })
        .collect();
    let mut writer = BitWriter::default();
    writer.bits(u32::from(order), 8);
    for run in differences.chunks(PARTITION) {
        let (k, _) = best_k(run);
        writer.bits(k, 5);
        for &u in run {
            for _ in 0..u >> k {
                writer.bit(false);
            }
            writer.bit(true);
            writer.bits(u, k);
        }
    }
    writer.finish()
}

/// Appends a snippet: its scale, its length and its values coded with the predictor
/// that keeps them smallest.
pub(crate) fn encode(out: &mut Vec<u8>, scale: f32, values: &[i16]) {
    let coded = (0..=MAX_ORDER)
        .map(|order| code(values, order))
        .min_by_key(Vec::len)
        .unwrap_or_default();
    out.extend_from_slice(&scale.to_le_bytes());
    out.extend_from_slice(&u32::try_from(values.len()).unwrap_or(0).to_le_bytes());
    out.extend_from_slice(&u32::try_from(coded.len()).unwrap_or(0).to_le_bytes());
    out.extend_from_slice(&coded);
}

/// The `count` values coded in `coded`; `None` if they are not there.
pub(crate) fn decode(coded: &[u8], count: usize) -> Option<Vec<i16>> {
    let mut reader = BitReader::new(coded);
    let order = u8::try_from(reader.bits(8)?).ok()?;
    if order > MAX_ORDER {
        return None;
    }
    // No more values than the bits could hold (each takes at least one).
    let mut values = Vec::with_capacity(count.min(coded.len() * 8));
    while values.len() < count {
        let k = reader.bits(5)?;
        if k > MAX_K {
            return None;
        }
        for _ in 0..PARTITION.min(count - values.len()) {
            // No difference of 16-bit samples is that large.
            let high = reader.unary(1 << 22)?;
            let folded = high.checked_shl(k)? | reader.bits(k)?;
            let value = unzigzag(folded).checked_add(predict(&values, order))?;
            values.push(i16::try_from(value).ok()?);
        }
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(values: &[i16]) {
        let mut out = Vec::new();
        encode(&mut out, 0.5, values);
        let count = u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize;
        let length = u32::from_le_bytes(out[8..12].try_into().unwrap()) as usize;
        assert_eq!(count, values.len());
        assert_eq!(length, out.len() - 12);
        assert_eq!(decode(&out[12..], count).unwrap(), values);
    }

    #[test]
    fn values_come_back_exactly() {
        round_trip(&[]);
        round_trip(&[7]);
        round_trip(&[i16::MAX, i16::MIN, i16::MAX, i16::MIN, 0, i16::MIN]);
        let sine: Vec<i16> = (0..2_000)
            .map(|n| {
                let x = (f32::from(u16::try_from(n).unwrap()) * 0.05).sin() * 30_000.0;
                #[allow(clippy::cast_possible_truncation)]
                let x = x as i16;
                x
            })
            .collect();
        round_trip(&sine);
        let mut seed = 1_u32;
        let noise: Vec<i16> = (0..1_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                #[allow(clippy::cast_possible_truncation)]
                let x = (seed >> 16) as u16 as i16;
                x
            })
            .collect();
        round_trip(&noise);
    }

    #[test]
    fn a_smooth_snippet_takes_far_less_than_two_bytes_a_sample() {
        let sine: Vec<i16> = (0..4_800)
            .map(|n| {
                let x = (f32::from(u16::try_from(n).unwrap()) * 0.01).sin() * 20_000.0;
                #[allow(clippy::cast_possible_truncation)]
                let x = x as i16;
                x
            })
            .collect();
        let mut out = Vec::new();
        encode(&mut out, 1.0, &sine);
        assert!(out.len() < sine.len(), "{} bytes", out.len());
    }

    #[test]
    fn damaged_codes_are_refused() {
        let mut out = Vec::new();
        encode(&mut out, 1.0, &[1, 2, 3, 4, 5, 6]);
        assert!(decode(&out[12..], 7).is_none());
        assert!(decode(&out[12..out.len() - 1], 6).is_none());
        assert!(decode(&[9], 1).is_none());
        assert!(decode(&[0, 0, 0, 0], 1).is_none());
    }
}
