//! Guitar Pro song data: key signature.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

pub const DURATION_QUARTER_TIME: i64 = 960;

pub const DURATION_QUARTER: u8 = 4;

pub const DURATION_EIGHTH: u8 = 8;

pub const DURATION_SIXTEENTH: u8 = 16;

pub const DURATION_THIRTY_SECOND: u8 = 32;

pub const DURATION_SIXTY_FOURTH: u8 = 64;

pub const DURATION_HUNDRED_TWENTY_EIGHTH: u8 = 128;

/// GuitarScore addition: how many beam groups a GP5 time signature has, whatever its beats.
pub const BEAM_GROUPS: usize = 4;

/// A time signature
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TimeSignature {
    pub numerator: i8,
    pub denominator: Duration,
    /// How GP5 beams the bar's eighths: always [`BEAM_GROUPS`] numbers.
    pub beams: Vec<u8>,
}

impl Default for TimeSignature {
    fn default() -> Self {
        TimeSignature {
            numerator: 4,
            denominator: Duration::default(),
            beams: vec![2; BEAM_GROUPS],
        }
    }
}

pub const KEY_SIGNATURES: [&str; 34] = [
    "F♭ major",
    "C♭ major",
    "G♭ major",
    "D♭ major",
    "A♭ major",
    "E♭ major",
    "B♭ major",
    "F major",
    "C major",
    "G major",
    "D major",
    "A major",
    "E major",
    "B major",
    "F# major",
    "C# major",
    "G# major",
    "D♭ minor",
    "A♭ minor",
    "E♭ minor",
    "B♭ minor",
    "F minor",
    "C minor",
    "G minor",
    "D minor",
    "A minor",
    "E minor",
    "B minor",
    "F# minor",
    "C# minor",
    "G# minor",
    "D# minor",
    "A# minor",
    "E# minor",
];

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySignature {
    pub key: i8,
    pub is_minor: bool,
}

/// GuitarScore addition: the key signature `semitones` above `key` (sharps, flats below 0),
/// with the fewest accidentals: B flat major two higher is C major. Six of them are sharps
/// where `key` has sharps, else flats. The same for a major and a minor key.
pub fn key_shifted(key: i8, semitones: i32) -> i8 {
    if semitones % 12 == 0 {
        return key;
    }
    // A fifth is seven semitones and one more sharp, both ways round.
    let tonic = i32::from(key).saturating_mul(7).saturating_add(semitones);
    let sharps = tonic.saturating_mul(7).rem_euclid(12);
    let flats = sharps > 6 || (sharps == 6 && key <= 0);
    let shifted = if flats {
        sharps.saturating_sub(12)
    } else {
        sharps
    };
    i8::try_from(shifted).unwrap_or(key)
}

impl std::fmt::Display for KeySignature {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let base: i8 = if self.is_minor { 23 } else { 8 };
        match base
            .checked_add(self.key)
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|i| KEY_SIGNATURES.get(i))
        {
            Some(name) => write!(f, "{}", name),
            None => write!(f, "Unknown key ({}, minor={})", self.key, self.is_minor),
        }
    }
}

const SUPPORTED_TUPLETS: [(u8, u8); 10] = [
    (1, 1),
    (3, 2),
    (5, 4),
    (6, 4),
    (7, 4),
    (9, 8),
    (10, 8),
    (11, 8),
    (12, 8),
    (13, 8),
];

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Duration {
    pub value: u16,
    pub dotted: bool,
    pub double_dotted: bool,
    /// The time resulting with a 64th note and a 3/2 tuplet
    pub min_time: u8,
    //Tuplet division type
    pub tuplet_enters: u8,
    pub tuplet_times: u8,
}

impl Default for Duration {
    fn default() -> Self {
        Duration {
            value: DURATION_QUARTER as u16,
            dotted: false,
            double_dotted: false,
            tuplet_enters: 1,
            tuplet_times: 1,
            min_time: 0,
        }
    }
}

impl Duration {
    pub fn is_supported(&self) -> bool {
        SUPPORTED_TUPLETS.contains(&(self.tuplet_enters, self.tuplet_times))
    }

    pub fn is_default_tuplet(&self) -> bool {
        self.tuplet_times == 1 && self.tuplet_enters == 1
    }
}

#[cfg(test)]
mod tests {
    use super::key_shifted;

    #[test]
    fn a_shifted_key_has_the_fewest_accidentals() {
        // A B flat trumpet reads B flat major as C, C as D, E as F sharp, A flat as B flat.
        for (key, shown) in [(-2, 0), (0, 2), (4, 6), (-4, -2), (-7, -5), (5, -5)] {
            assert_eq!(key_shifted(key, 2), shown, "{key}");
        }
        // An alto saxophone reads C as A.
        assert_eq!(key_shifted(0, 9), 3);
        for key in -7..=7 {
            assert_eq!(key_shifted(key, -12), key);
            for semitones in -11..=11 {
                let there = key_shifted(key, semitones);
                assert!((-6..=6).contains(&there) || semitones == 0);
                let back = key_shifted(there, -semitones);
                assert_eq!((back - key).rem_euclid(12), 0, "{key} {semitones}");
            }
        }
    }
}
