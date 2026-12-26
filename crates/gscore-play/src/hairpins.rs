//! Crescendos and decrescendos: the notes under a hairpin grow louder or softer step by
//! step, from the dynamic it starts at to the one written after it.

use std::collections::HashMap;

use gscore_model::{BeatKind, Dynamic, Hairpin, MeasureIndex, TrackView};

use crate::sequence::ticks;

/// How far a hairpin goes when no louder (or softer) dynamic follows it: the step from one
/// dynamic to the next.
const STEP: i32 = 16;

/// How much louder (or softer) than written a beat is, as MIDI velocity differences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Change {
    /// Where it is struck.
    pub(crate) struck: i32,
    /// Where it ends: a held note goes on growing (or falling) up to there.
    pub(crate) end: i32,
}

/// The change of each beat under a hairpin, by measure, voice and beat. Beats without a
/// change are left out.
pub(crate) type Levels = HashMap<(usize, usize, usize), Change>;

/// One beat under a hairpin.
struct Under {
    key: (usize, usize, usize),
    /// When it starts, in ticks since the start of the voice.
    onset: u64,
    /// The written velocity there.
    written: i32,
}

/// The hairpin being gathered.
struct Run {
    kind: Hairpin,
    beats: Vec<Under>,
}

/// Works out the levels of every beat under a hairpin of a staff, in written order: a
/// repeated bar plays the same each time.
pub(crate) fn levels(view: &TrackView<'_>, measures: usize) -> Levels {
    let mut levels = Levels::new();
    let voices = (0..measures)
        .filter_map(|index| view.measure(MeasureIndex::new(index)))
        .flat_map(|measure| measure.voices().map(|voice| voice.index()).max())
        .max()
        .map_or(0, |voice| voice.get().saturating_add(1));
    for voice in 0..voices {
        let mut now = 0_u64;
        let mut dynamic = Dynamic::DEFAULT;
        let mut run: Option<Run> = None;
        for index in 0..measures {
            let found = view
                .measure(MeasureIndex::new(index))
                .and_then(|measure| measure.voice(gscore_model::VoiceIndex::new(voice)));
            let mut any = false;
            for beat in found.iter().flat_map(|voice| voice.beats()) {
                if beat.kind() == BeatKind::Empty || beat.is_grace() {
                    continue;
                }
                any = true;
                let hairpin = beat.hairpin();
                let written = beat.dynamic().unwrap_or(dynamic);
                let changes = written != dynamic;
                dynamic = written;
                let velocity = i32::from(written.velocity());
                // A dynamic under a hairpin is where the one before it leads to, and the
                // start of the next.
                if let Some(ended) = run
                    .take_if(|run| Some(run.kind) != hairpin || (changes && !run.beats.is_empty()))
                {
                    finish(&ended, now, Some(velocity), &mut levels);
                }
                if let Some(kind) = hairpin {
                    run.get_or_insert_with(|| Run {
                        kind,
                        beats: Vec::new(),
                    })
                    .beats
                    .push(Under {
                        key: (index, voice, beat.index().get()),
                        onset: now,
                        written: velocity,
                    });
                }
                now = now.saturating_add(beat.duration().map_or(0, ticks));
            }
            // A bar where the voice has nothing ends its hairpin.
            if !any && let Some(ended) = run.take() {
                finish(&ended, now, None, &mut levels);
            }
        }
        if let Some(ended) = run {
            finish(&ended, now, None, &mut levels);
        }
    }
    levels
}

/// The levels of the beats of `run`, which ends at `end` where the velocity is `after`.
fn finish(run: &Run, end: u64, after: Option<i32>, levels: &mut Levels) {
    let (Some(first), Some(last)) = (run.beats.first(), run.beats.last()) else {
        return;
    };
    let from = first.written;
    let leads = after.filter(|&after| match run.kind {
        Hairpin::Crescendo => after > from,
        Hairpin::Decrescendo => after < from,
    });
    let (target, end) = match leads {
        Some(after) => (after, end),
        // Nothing louder (or softer) is written after it: the last beat is a step up (or
        // down).
        None => {
            let step = match run.kind {
                Hairpin::Crescendo => STEP,
                Hairpin::Decrescendo => -STEP,
            };
            (from.saturating_add(step), last.onset)
        }
    };
    let length = end.saturating_sub(first.onset);
    let change_at = |onset: u64| {
        let along = onset.saturating_sub(first.onset);
        let share = if length == 0 {
            0.0
        } else {
            along as f64 / length as f64
        };
        (f64::from(target.saturating_sub(from)) * share).round() as i32
    };
    let ends = run.beats.iter().skip(1).map(|next| change_at(next.onset));
    // The last beat gets where the hairpin leads, also when it is the only one.
    let ends = ends.chain([target.saturating_sub(from)]);
    for (beat, end) in run.beats.iter().zip(ends) {
        let change = Change {
            struck: change_at(beat.onset),
            end,
        };
        if change != Change::default() {
            levels.insert(beat.key, change);
        }
    }
}

/// `velocity` played `change` louder or softer, still a note that sounds.
pub(crate) fn shifted(velocity: u8, change: i32) -> u8 {
    u8::try_from(i32::from(velocity).saturating_add(change).clamp(1, 127)).unwrap_or(127)
}
