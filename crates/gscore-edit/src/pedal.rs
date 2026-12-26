//! The sustain pedal over selected beats, and in copied bars.

use gscore_model::{BeatPosition, Duration, MeasureIndex, PedalSpan, PedalSpot, Song, TrackIndex};

use crate::Command;

/// Where the beats `beats` (of one track) are played: from the start of the first to the end
/// of the last.
pub fn pedal_span_of(song: &Song, beats: &[BeatPosition]) -> Option<PedalSpan> {
    let of_beat = |at: &BeatPosition| -> Option<PedalSpan> {
        let start = song.beat_onset(*at).ok()??;
        let end = start.checked_add(song.beat(*at)?.duration().ok()?).ok()?;
        let bar = song
            .staff(at.track, at.staff)?
            .measure(at.measure)?
            .time_signature()
            .ok()?
            .measure_length();
        let spot = |place| PedalSpot::new(at.measure.get(), share(place, bar));
        Some(PedalSpan {
            start: spot(start),
            end: spot(end),
        })
    };
    let spans = beats.iter().filter_map(of_beat);
    let whole = spans.reduce(|a, b| PedalSpan {
        start: if b.start.is_before(a.start) {
            b.start
        } else {
            a.start
        },
        end: if a.end.is_before(b.end) { b.end } else { a.end },
    })?;
    whole.start.is_before(whole.end).then_some(whole)
}

fn share(at: Duration, bar: Duration) -> f32 {
    let value = |d: Duration| d.numerator() as f64 / (d.denominator() as f64).max(1.0);
    (value(at) / value(bar).max(f64::MIN_POSITIVE)) as f32
}

/// The command that holds the pedal of `track` down (or keeps it up) over `span`.
pub fn pedal_command(track: TrackIndex, span: PedalSpan, on: bool) -> Command {
    Command::SetPedal {
        track,
        measure: MeasureIndex::new(span.start.measure),
        position: thousandths(span.start.position),
        to: MeasureIndex::new(span.end.measure),
        to_position: thousandths(span.end.position),
        on,
    }
}

fn thousandths(position: f32) -> u16 {
    (position * 1000.0).round().clamp(0.0, 1000.0) as u16
}

impl Command {
    /// The stretch a [`Command::SetPedal`] is about.
    pub(crate) fn pedal_span(&self) -> Option<PedalSpan> {
        let Command::SetPedal {
            measure,
            position,
            to,
            to_position,
            ..
        } = self
        else {
            return None;
        };
        let spot = |bar: MeasureIndex, at: u16| PedalSpot::new(bar.get(), f32::from(at) / 1000.0);
        Some(PedalSpan {
            start: spot(*measure, *position),
            end: spot(*to, *to_position),
        })
    }
}

/// The pedals of copied bars: each track's, with bars counted from the first copied one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Pedals(Vec<(TrackIndex, Vec<PedalSpan>)>);

impl Pedals {
    /// Those of the bars `first` to `last`, of one track or of all.
    pub(crate) fn copy(song: &Song, track: Option<TrackIndex>, first: usize, last: usize) -> Self {
        let tracks: Vec<TrackIndex> = match track {
            Some(track) => vec![track],
            None => (0..song.track_count()).map(TrackIndex::new).collect(),
        };
        let inside = |spot: PedalSpot| {
            if spot.measure < first {
                PedalSpot::new(0, 0.0)
            } else if spot.measure > last {
                PedalSpot::end_of(last.saturating_sub(first))
            } else {
                PedalSpot::new(spot.measure.saturating_sub(first), spot.position)
            }
        };
        let clip = |track: TrackIndex| {
            let spans = song.pedal_spans(track).into_iter();
            let cut = spans.map(|span| PedalSpan {
                start: inside(span.start),
                end: inside(span.end),
            });
            let kept = cut.filter(|span| span.start.is_before(span.end));
            (track, kept.collect())
        };
        Pedals(tracks.into_iter().map(clip).collect())
    }

    /// The commands that give `copies` times `count` bars from `start` on the copied pedals,
    /// in `song` with room made for them; `onto` is the one track the bars go into, if any.
    pub(crate) fn paste(
        &self,
        song: &Song,
        onto: Option<TrackIndex>,
        start: usize,
        (count, copies): (usize, usize),
    ) -> Vec<Command> {
        let mut commands = Vec::new();
        let bars = count.saturating_mul(copies);
        let Some(last) = bars.checked_sub(1).map(|last| start.saturating_add(last)) else {
            return commands;
        };
        let all = PedalSpan {
            start: PedalSpot::new(start, 0.0),
            end: PedalSpot::end_of(last),
        };
        for (track, spans) in &self.0 {
            let track = onto.unwrap_or(*track);
            // Where a pedal is already held over some of the bars, they are cleared first.
            if song.pedal_touches(track, all) {
                commands.push(pedal_command(track, all, false));
            }
            for copy in 0..copies {
                let by = start.saturating_add(copy.saturating_mul(count));
                let moved = |spot: PedalSpot| {
                    PedalSpot::new(spot.measure.saturating_add(by), spot.position)
                };
                commands.extend(spans.iter().map(|span| {
                    let span = PedalSpan {
                        start: moved(span.start),
                        end: moved(span.end),
                    };
                    pedal_command(track, span, true)
                }));
            }
        }
        commands
    }
}
