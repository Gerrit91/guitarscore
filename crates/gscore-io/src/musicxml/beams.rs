//! The beams of eighths and shorter notes. Some programs draw only the beams a file names.

use std::collections::BTreeMap;

use gscore_model::{BeamJoin, BeatView, Duration, ModelError, TimeSignature};

use super::links::BeatKey;

/// A beat's beams, from the outermost: what each does there.
pub(super) type Beams = Vec<&'static str>;

/// A beat as the beams see it.
struct Item {
    key: BeatKey,
    /// How many beams it has; 0 for a rest and a longer note.
    count: usize,
    join: BeamJoin,
    /// What is beamed together: a bracket of a tuplet, or a beam group (and beat) of the bar.
    group: (Option<usize>, usize, usize),
    /// A rest that a beam goes over.
    short_rest: bool,
}

/// Room for lengths that are not exact as floating point numbers.
const EPSILON: f64 = 1e-9;

fn whole_notes(length: Duration) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let (numerator, denominator) = (length.numerator() as f64, length.denominator() as f64);
    numerator / denominator
}

/// How long a beat of the bar is, in whole notes.
fn beat_length(time: TimeSignature) -> f64 {
    let (beats, unit) = (time.numerator(), time.denominator());
    match unit {
        8 if beats > 3 && beats.is_multiple_of(3) => 0.375,
        _ => 0.25,
    }
}

/// The beams of one voice's bar. `eighths` are the bar's own beam groups, if it has any;
/// `brackets` says which tuplet a beat is in.
pub(super) fn beams(
    beats: &[(BeatKey, BeatView<'_>)],
    time: TimeSignature,
    eighths: &[u8],
    brackets: &BTreeMap<BeatKey, usize>,
) -> Result<BTreeMap<BeatKey, Beams>, ModelError> {
    let beat_length = beat_length(time);
    let mut items = Vec::new();
    let mut onset = Duration::ZERO;
    for (key, beat) in beats.iter().filter(|(_, beat)| !beat.is_grace()) {
        let value = beat.note_value()?;
        let at = whole_notes(onset) + EPSILON;
        let notes = beat.notes().len() > 0;
        let count = match value.value() {
            8 if notes => 1,
            16 if notes => 2,
            32 if notes => 3,
            64 if notes => 4,
            128 if notes => 5,
            _ => 0,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let beat_number = (at / beat_length) as usize;
        let group = if eighths.is_empty() {
            beat_number
        } else {
            group_at(at, eighths)
        };
        items.push(Item {
            key: *key,
            count,
            join: beat.beam_join(),
            group: (brackets.get(key).copied(), group, beat_number),
            short_rest: !notes && value.value() > 4,
        });
        onset = onset.checked_add(beat.duration()?)?;
    }
    // A group with notes shorter than an eighth is beamed beat by beat.
    let quick: Vec<usize> = items
        .iter()
        .filter(|item| item.count > 1 && item.group.0.is_none())
        .map(|item| item.group.1)
        .collect();
    for item in &mut items {
        if item.group.0.is_some() {
            // A tuplet stays together across a beat.
            (item.group.1, item.group.2) = (0, 0);
        } else if !quick.contains(&item.group.1) {
            item.group.2 = 0;
        }
    }

    let mut written = BTreeMap::new();
    let mut run: Vec<&Item> = Vec::new();
    for item in &items {
        if item.short_rest && item.group.0.is_none() {
            continue;
        }
        let goes_on = run.last().is_some_and(|last| match last.join {
            BeamJoin::Split => false,
            BeamJoin::Join => true,
            BeamJoin::Auto | BeamJoin::SplitSecondary => last.group == item.group,
        });
        if item.count == 0 || !goes_on {
            write_run(&run, &mut written);
            run.clear();
        }
        if item.count > 0 {
            run.push(item);
        }
    }
    write_run(&run, &mut written);
    Ok(written)
}

/// The number of the group of `eighths` a note at `at` is in; the last size repeats.
fn group_at(at: f64, eighths: &[u8]) -> usize {
    let mut end = 0.0;
    let mut size = 1.0;
    let mut sizes = eighths.iter();
    let mut group = 0_usize;
    loop {
        if let Some(own) = sizes.next() {
            size = f64::from((*own).max(1)) / 8.0;
        }
        end += size;
        if at < end {
            return group;
        }
        group = group.saturating_add(1);
    }
}

fn write_run(run: &[&Item], written: &mut BTreeMap<BeatKey, Beams>) {
    if run.len() < 2 {
        return;
    }
    let has = |index: Option<usize>, level: usize| {
        let item = index.and_then(|index| run.get(index));
        item.is_some_and(|item| item.count >= level)
    };
    // Only the first beam goes on from such a note.
    let parted = |index: Option<usize>, level: usize| {
        let item = index.and_then(|index| run.get(index));
        level > 1 && item.is_some_and(|item| item.join == BeamJoin::SplitSecondary)
    };
    for (index, item) in run.iter().enumerate() {
        let (before, after) = (index.checked_sub(1), index.checked_add(1));
        let beams = (1..=item.count).map(|level| {
            let from = has(before, level) && !parted(before, level);
            let to = has(after, level) && !parted(Some(index), level);
            match (from, to) {
                (true, true) => "continue",
                (false, true) => "begin",
                (true, false) => "end",
                (false, false) if index == 0 => "forward hook",
                (false, false) => "backward hook",
            }
        });
        written.insert(item.key, beams.collect());
    }
}
