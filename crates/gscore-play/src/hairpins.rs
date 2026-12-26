//! Crescendos and decrescendos: one hairpin is one steady fade, from the dynamic it starts at
//! to the one it ends at. Every beat has a dynamic of its own in the file, also the ones
//! nobody set, so what the beats in between say does not hold the fade up.

use std::collections::HashMap;

use gscore_model::{BeatKind, Dynamic, Hairpin, MeasureIndex, TrackView};

use crate::sequence::ticks;

/// How far a hairpin goes when it ends at no louder (or softer) dynamic: three dynamics (mf
/// to fff). One was too little to hear over a few beats.
const REACH: i32 = 48;
/// The velocities of the softest and the loudest dynamic.
const SOFTEST: i32 = 15;
const LOUDEST: i32 = 127;

/// How much louder (or softer) than written a beat is, as MIDI velocity differences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Change {
    /// How it is struck: evenly in decibels, as the velocity sets the amplitude.
    pub(crate) struck: i32,
    /// Where the fade is when it starts and when it ends, evenly in time: a held note goes on
    /// growing (or falling).
    pub(crate) start: i32,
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
                let velocity = i32::from(written.velocity());
                let back = match hairpin {
                    Some(Hairpin::Crescendo) => written < dynamic,
                    Some(Hairpin::Decrescendo) => written > dynamic,
                    None => false,
                };
                dynamic = written;
                // Softer under a crescendo (or louder under a decrescendo): a new one starts.
                if let Some(ended) =
                    run.take_if(|run| Some(run.kind) != hairpin || (back && !run.beats.is_empty()))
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
    let further = |velocity: i32| match run.kind {
        Hairpin::Crescendo => velocity > from,
        Hairpin::Decrescendo => velocity < from,
    };
    // The dynamic it ends at is written on its last beat or on the one after it: the one
    // further along counts.
    let at_last = Some(last.written).filter(|&velocity| further(velocity));
    let after = after.filter(|&velocity| further(velocity));
    let (target, end) = match (at_last, after) {
        (Some(at_last), Some(after)) if after.abs_diff(from) >= at_last.abs_diff(from) => {
            (after, end)
        }
        (None, Some(after)) => (after, end),
        (Some(at_last), _) => (at_last, last.onset),
        (None, None) => {
            let reach = match run.kind {
                Hairpin::Crescendo => REACH,
                Hairpin::Decrescendo => -REACH,
            };
            let target = from.saturating_add(reach).clamp(SOFTEST, LOUDEST);
            (target, last.onset)
        }
    };
    let length = end.saturating_sub(first.onset);
    let share_at = |onset: u64| {
        let along = onset.saturating_sub(first.onset);
        if length == 0 {
            0.0
        } else {
            (along as f64 / length as f64).min(1.0)
        }
    };
    let distance = f64::from(target.saturating_sub(from));
    let level_at = |onset: u64| from.saturating_add((distance * share_at(onset)).round() as i32);
    let ratio = f64::from(target) / f64::from(from.max(1));
    let struck_at = |onset: u64| (f64::from(from) * ratio.powf(share_at(onset))).round() as i32;
    let ends = run.beats.iter().skip(1).map(|next| level_at(next.onset));
    // The last beat gets where the hairpin leads, also when it is the only one.
    let ends = ends.chain([target]);
    for (beat, end) in run.beats.iter().zip(ends) {
        // What the beat itself says is what these are added to.
        let change = Change {
            struck: struck_at(beat.onset).saturating_sub(beat.written),
            start: level_at(beat.onset).saturating_sub(beat.written),
            end: end.saturating_sub(beat.written),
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
