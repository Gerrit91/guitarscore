//! Stroke air: what a microphone in front of an acoustic guitar hears of a strum besides
//! the strings it hears through the body. On the owner's acoustic (2026-11-28) most of the
//! microphone's top on strums (84-96 % of its energy above 5 kHz) is not in the pickup at
//! all: a burst 10-50 ms after each stroke, fading over about 150 ms, the pick sweeping
//! the strings, heard through the air. No filter of the strings can make it.
//!
//! So it is recorded: for each stroke of the owner's strumming, the microphone less what
//! the pickup explains of it (the pickup through the measured ratio of the two, phase and
//! all), above 1.5 kHz, from [`crate::PRE_SECONDS`] before the stroke. Kept divided by the
//! measured body ([`crate::measured_body_response`]): it goes in beside the strings (a
//! stroke's first string carries it, as a recorded pluck's direct part) and comes out of a
//! Cab block on the measured body as the microphone heard it, through every block after.
//! Without that body it is not played (see [`crate::Chain::hears_air`]).
//!
//! The file (little endian), made from the recordings outside the repo (the method in
//! `docs/guitar-modelling.md`):
//!
//! ```text
//! "GSAR" u16 version (1) u32 rate u8 clips, each:
//!   u8 direction (0 down, 1 up), f32 velocity (0-1),
//!   f32 scale, u32 length, i16 * length
//! ```

use std::sync::{Arc, LazyLock, Mutex};

use crate::plucks::{Reader, encode_samples};

const MAGIC: &[u8; 4] = b"GSAR";
const VERSION: u16 = 1;

/// A stroke's direction, as the air keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirDirection {
    /// Towards the treble strings: the low strings first.
    Down,
    /// Towards the bass strings: the high strings first.
    Up,
}

/// One stroke's air at its file's rate.
#[derive(Debug, Clone, PartialEq)]
pub struct AirClip {
    pub direction: AirDirection,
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
            out.push(match clip.direction {
                AirDirection::Down => 0,
                AirDirection::Up => 1,
            });
            out.extend_from_slice(&clip.velocity.to_le_bytes());
            encode_samples(&mut out, &clip.samples);
        }
        out
    }

    /// Reads a file; `None` if it is not one.
    pub fn decode(bytes: &[u8]) -> Option<AirFile> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(4)? != MAGIC || reader.u16()? != VERSION {
            return None;
        }
        let rate = reader.u32()?;
        let count = reader.u8()?;
        let mut clips = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let direction = match reader.u8()? {
                0 => AirDirection::Down,
                1 => AirDirection::Up,
                _ => return None,
            };
            let velocity = reader.f32()?;
            let samples = reader.samples()?;
            clips.push(AirClip {
                direction,
                velocity,
                samples,
            });
        }
        (rate > 0).then_some(AirFile { rate, clips })
    }
}

/// The steel-string acoustic's stroke air at one sample rate.
#[derive(Debug, Clone, PartialEq)]
pub struct StrokeAir {
    down: Vec<(f32, Vec<f32>)>,
    up: Vec<(f32, Vec<f32>)>,
}

impl StrokeAir {
    /// `file` at `sample_rate` (`None` without clips). Allocates and resamples.
    pub fn from_file(file: &AirFile, sample_rate: u32) -> Option<StrokeAir> {
        let at_rate = |direction| -> Vec<(f32, Vec<f32>)> {
            file.clips
                .iter()
                .filter(|clip| clip.direction == direction && !clip.samples.is_empty())
                .map(|clip| {
                    (
                        clip.velocity.clamp(0.01, 1.0),
                        crate::resample(&clip.samples, file.rate, sample_rate),
                    )
                })
                .collect()
        };
        let air = StrokeAir {
            down: at_rate(AirDirection::Down),
            up: at_rate(AirDirection::Up),
        };
        (!air.down.is_empty() || !air.up.is_empty()).then_some(air)
    }

    /// The embedded air at `sample_rate`, shared: made the first time it is asked for at
    /// that rate (a lock and maybe the loading: never on the audio thread).
    pub fn shared(sample_rate: u32) -> Option<Arc<StrokeAir>> {
        type Cache = Vec<(u32, Option<Arc<StrokeAir>>)>;
        static CACHE: Mutex<Cache> = Mutex::new(Vec::new());
        static FILE: LazyLock<Option<AirFile>> =
            LazyLock::new(|| AirFile::decode(include_bytes!("../data/air/steel-strokes.gsar")));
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

    /// The `turn`th clip of a stroke going `direction` (taken in turn, so repeated strokes
    /// do not sound alike), and the velocity it was played at. A direction without clips
    /// takes the other's.
    pub fn choose(&self, direction: AirDirection, turn: usize) -> Option<(&[f32], f32)> {
        let (first, other) = match direction {
            AirDirection::Down => (&self.down, &self.up),
            AirDirection::Up => (&self.up, &self.down),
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

    fn file() -> AirFile {
        AirFile {
            rate: 48_000,
            clips: vec![
                AirClip {
                    direction: AirDirection::Down,
                    velocity: 0.62,
                    samples: vec![0.1, -0.2, 0.3],
                },
                AirClip {
                    direction: AirDirection::Down,
                    velocity: 0.62,
                    samples: vec![0.4, 0.0],
                },
                AirClip {
                    direction: AirDirection::Up,
                    velocity: 0.5,
                    samples: vec![-0.5],
                },
            ],
        }
    }

    #[test]
    fn a_file_reads_back_as_written() {
        let file = file();
        let back = AirFile::decode(&file.encode()).unwrap();
        assert_eq!(back.rate, file.rate);
        assert_eq!(back.clips.len(), 3);
        for (a, b) in back.clips.iter().zip(&file.clips) {
            assert_eq!((a.direction, a.velocity), (b.direction, b.velocity));
            for (x, y) in a.samples.iter().zip(&b.samples) {
                assert!((x - y).abs() < 1e-4);
            }
        }
        assert!(AirFile::decode(b"GSPK").is_none());
    }

    #[test]
    fn strokes_take_their_direction_s_clips_in_turn() {
        let air = StrokeAir::from_file(&file(), 48_000).unwrap();
        let first = air.choose(AirDirection::Down, 0).unwrap().0.to_vec();
        let second = air.choose(AirDirection::Down, 1).unwrap().0.to_vec();
        assert_ne!(first, second);
        assert_eq!(
            air.choose(AirDirection::Down, 2).unwrap().0,
            first.as_slice()
        );
        assert!((air.choose(AirDirection::Up, 7).unwrap().1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_embedded_air_loads() {
        let air = StrokeAir::shared(48_000).unwrap();
        for direction in [AirDirection::Down, AirDirection::Up] {
            let (samples, velocity) = air.choose(direction, 0).unwrap();
            assert!(!samples.is_empty() && velocity > 0.0);
            assert!(samples.iter().all(|x| x.is_finite()));
        }
        assert!(Arc::ptr_eq(&air, &StrokeAir::shared(48_000).unwrap()));
    }
}
