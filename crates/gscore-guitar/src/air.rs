//! Air: what a microphone in front of an acoustic guitar hears of a strum or a picked note
//! besides the strings it hears through the body. On the reference acoustic (2026-11-28) most of the
//! microphone's top on strums (84-96 % of its energy above 5 kHz) is not in the pickup at
//! all: a burst 10-50 ms after each stroke, fading over about 150 ms, the pick sweeping
//! the strings, heard through the air. No filter of the strings can make it.
//!
//! So it is recorded: for each stroke of the reference strumming (and each of a set of
//! single picked notes), the microphone less what the pickup explains of it (the pickup
//! through the measured ratio of the two, phase and all), above 1.5 kHz, from
//! [`crate::PRE_SECONDS`] before the stroke or note. Made pitch-free (the same short-time
//! spectrum, smoothed over a sixth of an octave, with random phase): the residual still
//! held the recorded chord's own overtones, heard through the air, which on another chord
//! were overtones that do not belong (heard on a D chord, 2026-11-28).
//! Kept divided by the
//! measured body ([`crate::measured_body_response`]): it goes in beside the strings (a
//! stroke's first string carries it, as a recorded pluck's direct part) and comes out of a
//! Cab block on the measured body as the microphone heard it, through every block after.
//! Without that body it is not played (see [`crate::Chain::hears_air`]).
//!
//! The file (little endian), made from the recordings outside the repo (the method in
//! `docs/milestones/m22-design-guitar-modelling.md`):
//!
//! ```text
//! "GSAR" u16 version (2) u32 rate u8 clips, each:
//!   u8 kind (0 a down stroke, 1 an up stroke, 2 a single note), f32 open string Hz (a
//!   single note's; 0 for a stroke), f32 velocity (0-1), snippet
//! ```
//!
//! The snippet is coded losslessly (`sample_code`); version 1 kept it as f32 scale,
//! u32 length, i16 * length.

use std::sync::{Arc, LazyLock, Mutex};

use crate::plucks::{Reader, encode_samples};

const MAGIC: &[u8; 4] = b"GSAR";
const VERSION: u16 = 2;

/// What a clip of air was recorded on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirKind {
    /// A stroke towards the treble strings: the low strings first.
    Down,
    /// A stroke towards the bass strings: the high strings first.
    Up,
    /// A single picked note.
    Single,
}

/// One clip of air at its file's rate.
#[derive(Debug, Clone, PartialEq)]
pub struct AirClip {
    pub kind: AirKind,
    /// A single note's open string, Hz (0 for a stroke).
    pub open: f32,
    /// How hard the stroke was played (0 to 1, as a note's velocity).
    pub velocity: f32,
    pub samples: Vec<f32>,
}

/// The strokes' air as the file keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct AirFile {
    pub rate: u32,
    pub clips: Vec<AirClip>,
}

impl AirFile {
    /// The file's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&self.rate.to_le_bytes());
        out.push(u8::try_from(self.clips.len()).unwrap_or(u8::MAX));
        for clip in self.clips.iter().take(usize::from(u8::MAX)) {
            out.push(match clip.kind {
                AirKind::Down => 0,
                AirKind::Up => 1,
                AirKind::Single => 2,
            });
            out.extend_from_slice(&clip.open.to_le_bytes());
            out.extend_from_slice(&clip.velocity.to_le_bytes());
            encode_samples(&mut out, &clip.samples);
        }
        out
    }

    /// Reads a file; `None` if it is not one.
    pub fn decode(bytes: &[u8]) -> Option<AirFile> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4)? != MAGIC {
            return None;
        }
        let version = reader.u16()?;
        if !(1..=VERSION).contains(&version) {
            return None;
        }
        let rate = reader.u32()?;
        let count = reader.u8()?;
        let mut clips = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let kind = match reader.u8()? {
                0 => AirKind::Down,
                1 => AirKind::Up,
                2 => AirKind::Single,
                _ => return None,
            };
            let open = reader.f32()?;
            let velocity = reader.f32()?;
            let samples = reader.snippet(version >= 2)?;
            clips.push(AirClip {
                kind,
                open,
                velocity,
                samples,
            });
        }
        (rate > 0).then_some(AirFile { rate, clips })
    }
}

/// The steel-string acoustic's air at one sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeAir {
    down: Vec<(f32, Vec<f32>)>,
    up: Vec<(f32, Vec<f32>)>,
    /// Single notes': open string Hz, velocity, samples.
    single: Vec<(f32, f32, Vec<f32>)>,
}

impl StrokeAir {
    /// `file` at `sample_rate` (`None` without clips). Allocates and resamples.
    pub fn from_file(file: &AirFile, sample_rate: u32) -> Option<StrokeAir> {
        let at_rate = |kind| -> Vec<(f32, Vec<f32>)> {
            file.clips
                .iter()
                .filter(|clip| clip.kind == kind && !clip.samples.is_empty())
                .map(|clip| {
                    (
                        clip.velocity.clamp(0.01, 1.0),
                        crate::resample(&clip.samples, file.rate, sample_rate),
                    )
                })
                .collect()
        };
        let single = file
            .clips
            .iter()
            .filter(|clip| {
                clip.kind == AirKind::Single
                    && clip.open.is_finite()
                    && clip.open > 0.0
                    && !clip.samples.is_empty()
            })
            .map(|clip| {
                (
                    clip.open,
                    clip.velocity.clamp(0.01, 1.0),
                    crate::resample(&clip.samples, file.rate, sample_rate),
                )
            })
            .collect();
        let air = StrokeAir {
            down: at_rate(AirKind::Down),
            up: at_rate(AirKind::Up),
            single,
        };
        (!air.down.is_empty() || !air.up.is_empty() || !air.single.is_empty()).then_some(air)
    }

    /// The embedded air at `sample_rate`, shared: made the first time it is asked for at
    /// that rate (a lock and maybe the loading: never on the audio thread).
    pub fn shared(sample_rate: u32) -> Option<Arc<StrokeAir>> {
        type Cache = Vec<(u32, Option<Arc<StrokeAir>>)>;
        static CACHE: Mutex<Cache> = Mutex::new(Vec::new());
        static FILE: LazyLock<Option<AirFile>> =
            LazyLock::new(|| AirFile::decode(include_bytes!("../data/air/steel-air.gsar")));
        let mut cache = CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, air)) = cache.iter().find(|(rate, _)| *rate == sample_rate) {
            return air.clone();
        }
        let air = FILE
            .as_ref()
            .and_then(|file| StrokeAir::from_file(file, sample_rate))
            .map(Arc::new);
        cache.push((sample_rate, air.clone()));
        air
    }

    /// The air of a single note on the string whose open pitch is `open` (Hz) at `velocity`
    /// (0 to 1): the nearest string's clip nearest in strength, and the velocity it was
    /// played at.
    pub fn choose_single(&self, open: f32, velocity: f32) -> Option<(&[f32], f32)> {
        if !(open.is_finite() && open > 0.0) {
            return None;
        }
        let distance = |string: f32| (string / open).ln().abs();
        let nearest = self
            .single
            .iter()
            .map(|(string, ..)| *string)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))?;
        self.single
            .iter()
            .filter(|(string, ..)| (*string - nearest).abs() < f32::EPSILON)
            .min_by(|a, b| (a.1 - velocity).abs().total_cmp(&(b.1 - velocity).abs()))
            .map(|(_, recorded, samples)| (samples.as_slice(), *recorded))
    }

    /// The `turn`th clip of a stroke going `direction` (taken in turn, so repeated strokes
    /// do not sound alike), and the velocity it was played at. A direction without clips
    /// takes the other's. ([`AirKind::Single`] is no stroke: the down strokes'.)
    pub fn choose(&self, direction: AirKind, turn: usize) -> Option<(&[f32], f32)> {
        let (first, other) = match direction {
            AirKind::Down | AirKind::Single => (&self.down, &self.up),
            AirKind::Up => (&self.up, &self.down),
        };
        let clips = if first.is_empty() { other } else { first };
        clips
            .get(turn.checked_rem(clips.len())?)
            .map(|(velocity, samples)| (samples.as_slice(), *velocity))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn clip(kind: AirKind, open: f32, velocity: f32, samples: Vec<f32>) -> AirClip {
        AirClip {
            kind,
            open,
            velocity,
            samples,
        }
    }

    fn file() -> AirFile {
        AirFile {
            rate: 48_000,
            clips: vec![
                clip(AirKind::Down, 0.0, 0.62, vec![0.1, -0.2, 0.3]),
                clip(AirKind::Down, 0.0, 0.62, vec![0.4, 0.0]),
                clip(AirKind::Up, 0.0, 0.5, vec![-0.5]),
                clip(AirKind::Single, 82.41, 0.62, vec![0.2]),
                clip(AirKind::Single, 82.41, 0.87, vec![0.3]),
                clip(AirKind::Single, 329.63, 0.62, vec![0.4]),
            ],
        }
    }

    #[test]
    fn a_file_reads_back_as_written() {
        let file = file();
        let back = AirFile::decode(&file.encode()).unwrap();
        assert_eq!(back.rate, file.rate);
        assert_eq!(back.clips.len(), file.clips.len());
        for (a, b) in back.clips.iter().zip(&file.clips) {
            assert_eq!((a.kind, a.open, a.velocity), (b.kind, b.open, b.velocity));
            for (x, y) in a.samples.iter().zip(&b.samples) {
                assert!((x - y).abs() < 1e-4);
            }
        }
        assert!(AirFile::decode(b"GSPK").is_none());
    }

    #[test]
    fn strokes_take_their_direction_s_clips_in_turn() {
        let air = StrokeAir::from_file(&file(), 48_000).unwrap();
        let first = air.choose(AirKind::Down, 0).unwrap().0.to_vec();
        let second = air.choose(AirKind::Down, 1).unwrap().0.to_vec();
        assert_ne!(first, second);
        assert_eq!(air.choose(AirKind::Down, 2).unwrap().0, first.as_slice());
        assert!((air.choose(AirKind::Up, 7).unwrap().1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_single_note_takes_its_nearest_string_and_strength() {
        let air = StrokeAir::from_file(&file(), 48_000).unwrap();
        // The A string is nearer the low E than the high E; hard, the hard clip.
        let (samples, velocity) = air.choose_single(110.0, 0.9).unwrap();
        assert!((velocity - 0.87).abs() < 1e-6 && (samples[0] - 0.3).abs() < 1e-3);
        let (samples, _) = air.choose_single(300.0, 0.5).unwrap();
        assert!((samples[0] - 0.4).abs() < 1e-3);
        assert!(air.choose_single(0.0, 0.5).is_none());
    }

    #[test]
    fn the_embedded_air_loads() {
        let air = StrokeAir::shared(48_000).unwrap();
        for direction in [AirKind::Down, AirKind::Up] {
            let (samples, velocity) = air.choose(direction, 0).unwrap();
            assert!(!samples.is_empty() && velocity > 0.0);
            assert!(samples.iter().all(|x| x.is_finite()));
        }
        for open in [82.41, 110.0, 146.83, 196.0, 246.94, 329.63] {
            assert!(air.choose_single(open, 0.62).is_some());
        }
        assert!(Arc::ptr_eq(&air, &StrokeAir::shared(48_000).unwrap()));
    }
}
