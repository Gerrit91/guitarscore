//! Lengths and places in MusicXML's divisions of a quarter note.

use gscore_model::{Duration, ModelError, Song, TimeSignature};

/// The most divisions of a quarter that are written; a song that needs more is rounded.
const MOST: u64 = 1_000_000;
/// The divisions of such a song: every usual tuplet down to 128th notes.
const ROUNDED: u64 = 10_080;

/// How many divisions a quarter note has.
#[derive(Debug, Clone, Copy)]
pub(super) struct Divisions(u64);

impl Divisions {
    /// Enough for every length in `song`.
    pub(super) fn of(song: &Song) -> Result<Self, ModelError> {
        // Lengths are shares of a whole note.
        let mut whole = 4_u64;
        for track in song.tracks() {
            for staff in track.all_staves() {
                for measure in staff.measures() {
                    whole = common(whole, measure.time_signature()?.measure_length());
                    for beat in measure.voices().flat_map(|voice| voice.beats()) {
                        whole = common(whole, beat.duration()?);
                    }
                }
            }
        }
        let quarter = whole.checked_div(4).unwrap_or(ROUNDED);
        Ok(Divisions(if quarter <= MOST { quarter } else { ROUNDED }))
    }

    pub(super) fn get(self) -> u64 {
        self.0
    }

    /// `length` in divisions, to the nearest.
    pub(super) fn ticks(self, length: Duration) -> u64 {
        let whole = u128::from(self.0).saturating_mul(4);
        let scaled = u128::from(length.numerator()).saturating_mul(whole);
        let half = u128::from(length.denominator() / 2);
        let ticks = scaled
            .saturating_add(half)
            .checked_div(u128::from(length.denominator()))
            .unwrap_or(0);
        u64::try_from(ticks).unwrap_or(u64::MAX)
    }

    /// Where the share `at` (0 to 1) of a bar in `time` is.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub(super) fn share(self, at: f64, time: TimeSignature) -> u64 {
        let length = self.ticks(time.measure_length());
        (at.clamp(0.0, 1.0) * length as f64).round() as u64
    }
}

/// The least common multiple of `whole` and the length's denominator.
fn common(whole: u64, length: Duration) -> u64 {
    let (mut a, mut b) = (whole, length.denominator());
    while let Some(rest) = a.checked_rem(b) {
        (a, b) = (b, rest);
    }
    let step = length.denominator().checked_div(a).unwrap_or(1);
    whole.saturating_mul(step)
}
