//! GuitarScore addition: how a tempo is written. The song counts quarter notes a minute;
//! Guitar Pro 6 and later can write another note ("dotted quarter = 80").

/// The note a written tempo counts, and how many of them a minute.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TempoMark {
    /// Guitar Pro's number of the note: 1 an eighth, 2 a quarter, 3 a dotted quarter, 4 a
    /// half, 5 a dotted half. 0: written as the song counts, in whole quarters.
    pub unit: u8,
    /// Hundredths of a note a minute.
    pub hundredths: u32,
}

impl TempoMark {
    /// `count` notes of Guitar Pro's `unit` a minute; nothing special for whole quarters.
    pub fn new(unit: u8, count: f64) -> Self {
        let hundredths = (count * 100.0).round();
        let quarters = !matches!(unit, 1 | 3..=5);
        // GuitarScore fix: whole as it would be written. 90.0001 quarters made a mark of
        // 90.00, which reads back as none, so such a file could not be saved at all.
        if (quarters && hundredths % 100.0 == 0.0) || !(1.0..1e8).contains(&hundredths) {
            return TempoMark::default();
        }
        TempoMark {
            unit: if quarters { 2 } else { unit },
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            hundredths: hundredths as u32,
        }
    }

    /// How many quarters its note lasts.
    fn quarters(self) -> f64 {
        match self.unit {
            1 => 0.5,
            3 => 1.5,
            4 => 2.0,
            5 => 3.0,
            _ => 1.0,
        }
    }

    /// Itself while it says the tempo `bpm` (whole quarters a minute, cut off as reading
    /// does); once the tempo is edited it no longer does, and the tempo counts quarters.
    pub fn saying(self, bpm: i32) -> Option<Self> {
        let quarters = f64::from(self.hundredths) * self.quarters() / 100.0;
        let says = self.unit != 0 && (quarters + 1e-6).floor() == f64::from(bpm);
        says.then_some(self)
    }

    /// The count without needless decimals: `80`, `92.5`.
    pub fn count(self) -> String {
        (f64::from(self.hundredths) / 100.0).to_string()
    }
}

impl std::fmt::Display for TempoMark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let note = match self.unit {
            1 => "eighth",
            3 => "dotted quarter",
            4 => "half",
            5 => "dotted half",
            _ => "quarter",
        };
        write!(f, "{note} = {}", self.count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_counts_while_it_says_the_tempo() {
        let mark = TempoMark::new(3, 80.0);
        assert_eq!(mark.saying(120), Some(mark));
        assert_eq!(mark.to_string(), "dotted quarter = 80");
        assert_eq!(mark.saying(121), None);
        // 121.5 quarters are read as 121.
        assert!(TempoMark::new(3, 81.0).saying(121).is_some());
        assert_eq!(TempoMark::new(2, 92.5).count(), "92.5");
        for plain in [
            TempoMark::new(2, 120.0),
            TempoMark::new(9, 120.0),
            // Written with two decimals, this is a whole number too.
            TempoMark::new(2, 90.0001),
        ] {
            assert_eq!(plain, TempoMark::default());
        }
        for odd in [f64::NAN, f64::INFINITY, -80.0, 0.0] {
            assert_eq!(TempoMark::new(3, odd), TempoMark::default());
        }
        assert_eq!(TempoMark::default().saying(0), None);
    }
}
