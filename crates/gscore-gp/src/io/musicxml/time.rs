//! Lengths: MusicXML counts in divisions of a quarter note that a file chooses, a song in
//! note values.

use super::tree::Element;
use crate::model::Duration;

/// A quarter note here. Every usual tuplet of short notes divides it.
pub(super) const QUARTER: i64 = 5_765_760;
/// Lengths and places nearer than this are the same: files round.
pub(super) const SLACK: i64 = QUARTER / 256;

/// Whether `one` and `other` are the same but for rounding.
pub(super) fn near(one: i64, other: i64) -> bool {
    one.abs_diff(other) <= SLACK.unsigned_abs()
}

/// How long `duration` lasts.
pub(super) fn length_of(duration: &Duration) -> i64 {
    let whole = QUARTER.saturating_mul(4);
    let plain = whole
        .checked_div(i64::from(duration.value.max(1)))
        .unwrap_or(QUARTER);
    let dots = if duration.double_dotted {
        (plain / 2).saturating_add(plain / 4)
    } else if duration.dotted {
        plain / 2
    } else {
        0
    };
    plain
        .saturating_add(dots)
        .saturating_mul(i64::from(duration.tuplet_times))
        .checked_div(i64::from(duration.tuplet_enters))
        .unwrap_or(plain)
}

/// The note value `note` is written with, if a song has it.
pub(super) fn written(note: &Element) -> Option<Duration> {
    let value = match note.text("type") {
        "whole" => 1,
        "half" => 2,
        "quarter" => 4,
        "eighth" => 8,
        "16th" => 16,
        "32nd" => 32,
        "64th" => 64,
        "128th" => 128,
        _ => return None,
    };
    let dots = note.all("dot").count();
    let tuplet = note.child("time-modification").map(|tuplet| {
        let part = |name: &str| {
            let count = tuplet.number::<u8>(name);
            count.filter(|count| (1..=64).contains(count))
        };
        Some((part("actual-notes")?, part("normal-notes")?))
    });
    let (enters, times) = tuplet.unwrap_or(Some((1, 1)))?;
    (dots <= 2).then_some(Duration {
        value,
        dotted: dots == 1,
        double_dotted: dots == 2,
        tuplet_enters: enters,
        tuplet_times: times,
        min_time: 0,
    })
}

/// Note values that last `length` together: one if there is one, else the longest first.
pub(super) fn values(length: i64) -> Vec<Duration> {
    let mut left = length;
    let mut found = Vec::new();
    // Each value is at least half of what is left: a bar of any time ends soon.
    while left > SLACK && found.len() < 256 {
        let exact = [(1, 1), (3, 2), (5, 4), (7, 4), (6, 4)]
            .into_iter()
            .find_map(|tuplet| all(tuplet).find(|value| near(length_of(value), left)));
        let longest = || {
            all((1, 1))
                .filter(|value| length_of(value) <= left)
                .max_by_key(length_of)
        };
        let Some(value) = exact.or_else(longest) else {
            break;
        };
        left = left.saturating_sub(length_of(&value));
        found.push(value);
    }
    found
}

/// Every note value in the tuplet `(enters, times)`.
fn all((enters, times): (u8, u8)) -> impl Iterator<Item = Duration> {
    let values = [1_u16, 2, 4, 8, 16, 32, 64, 128].into_iter();
    values.flat_map(move |value| {
        [0, 1, 2].map(|dots| Duration {
            value,
            dotted: dots == 1,
            double_dotted: dots == 2,
            tuplet_enters: enters,
            tuplet_times: times,
            min_time: 0,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(length: i64) -> Vec<(u16, bool, bool, u8)> {
        let values = values(length).into_iter();
        values
            .map(|v| (v.value, v.dotted, v.double_dotted, v.tuplet_enters))
            .collect()
    }

    #[test]
    fn a_length_is_said_with_as_few_values_as_it_takes() {
        assert_eq!(told(QUARTER), [(4, false, false, 1)]);
        assert_eq!(told(QUARTER * 3), [(2, true, false, 1)]);
        assert_eq!(told(QUARTER * 7 / 2), [(2, false, true, 1)]);
        assert_eq!(told(QUARTER / 3), [(8, false, false, 3)]);
        assert_eq!(
            told(QUARTER * 5),
            [(1, false, false, 1), (4, false, false, 1)]
        );
        assert_eq!(told(0), []);
        // As a file that rounds a triplet to 480 divisions writes it.
        assert_eq!(told(QUARTER / 480 * 160 + 5), [(8, false, false, 3)]);
    }
}
