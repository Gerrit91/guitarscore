//! The sustain pedal of a track: where it is held down.

use gscore_gp::PedalMark;

use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;

/// Places closer together than this (a share of the bar) are the same.
const SAME_PLACE: f32 = 6e-4;

/// A place in the song: a bar and how far into it (0 to 1, the bar's end).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedalSpot {
    /// The bar.
    pub measure: usize,
    /// How far into it.
    pub position: f32,
}

impl PedalSpot {
    /// `position` (0 to 1) into bar `measure`.
    pub fn new(measure: usize, position: f32) -> Self {
        let position = if position.is_finite() {
            position.clamp(0.0, 1.0)
        } else {
            0.0
        };
        PedalSpot { measure, position }
    }

    /// The end of bar `measure`.
    pub fn end_of(measure: usize) -> Self {
        PedalSpot::new(measure, 1.0)
    }

    /// Whether it comes before `other`. A bar's end is where the next one starts.
    pub fn is_before(self, other: PedalSpot) -> bool {
        let (a, b) = (self.order(), other.order());
        a < b
    }

    /// The same place as where something ends: a bar's end, not the next one's start.
    fn as_end(self) -> Self {
        match self.measure.checked_sub(1) {
            Some(before) if self.position < SAME_PLACE => PedalSpot::end_of(before),
            _ => self,
        }
    }

    /// The same place as where something starts: a bar's start, not the end before it.
    fn as_start(self) -> Self {
        if self.position > 1.0 - SAME_PLACE {
            PedalSpot::new(self.measure.saturating_add(1), 0.0)
        } else {
            self
        }
    }

    /// To sort places in the song's order; the same place has the same number.
    pub(crate) fn order(self) -> u64 {
        const STEPS: f32 = 1.0 / SAME_PLACE;
        let bar = u64::try_from(self.measure).unwrap_or(u64::MAX);
        let whole = STEPS.round();
        bar.saturating_mul(whole as u64)
            .saturating_add((self.position * whole).round() as u64)
    }
}

/// A stretch of a track the pedal is held down over.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PedalSpan {
    /// Where it goes down.
    pub start: PedalSpot,
    /// Where it comes up.
    pub end: PedalSpot,
}

impl PedalSpan {
    /// The same stretch, written in the bars it is in.
    pub(crate) fn tidy(self) -> Self {
        PedalSpan {
            start: self.start.as_start(),
            end: self.end.as_end(),
        }
    }

    /// What is left of it with `cut` taken out: nothing, one or two stretches.
    pub(crate) fn without(self, cut: PedalSpan) -> impl Iterator<Item = PedalSpan> {
        let earlier = |a: PedalSpot, b: PedalSpot| if b.is_before(a) { b } else { a };
        let later = |a: PedalSpot, b: PedalSpot| if a.is_before(b) { b } else { a };
        let parts = [
            PedalSpan {
                start: self.start,
                end: earlier(self.end, cut.start.as_end()),
            },
            PedalSpan {
                start: later(self.start, cut.end.as_start()),
                end: self.end,
            },
        ];
        parts
            .into_iter()
            .filter(|part| part.start.is_before(part.end))
    }
}

/// The marks that write `spans` (in order) in bar `measure`.
pub(crate) fn marks_of(spans: &[PedalSpan], measure: usize) -> Vec<PedalMark> {
    let mut marks = Vec::new();
    for span in spans {
        for (spot, down) in [(span.start, true), (span.end, false)] {
            if spot.measure == measure {
                marks.push(PedalMark {
                    position: spot.position,
                    down,
                });
            }
        }
    }
    marks
}

impl Song {
    /// The sustain pedal's marks in `measure` of `track`, in order: where in the bar (0 to
    /// 1), and whether the pedal goes down there (or else up).
    pub fn pedal_marks(&self, track: TrackIndex, measure: MeasureIndex) -> Vec<(f32, bool)> {
        self.inner()
            .tracks
            .get(track.get())
            .and_then(|track| track.measures.get(measure.get()))
            .map(|measure| {
                let marks = measure.pedals.iter();
                marks.map(|mark| (mark.position, mark.down)).collect()
            })
            .unwrap_or_default()
    }

    /// Where the sustain pedal of `track` is held down, in order. One never lifted is held
    /// to the end of the song.
    pub fn pedal_spans(&self, track: TrackIndex) -> Vec<PedalSpan> {
        let Some(track) = self.inner().tracks.get(track.get()) else {
            return Vec::new();
        };
        let mut spans = Vec::new();
        let mut held: Option<PedalSpot> = None;
        let mut close = |start: Option<PedalSpot>, end: PedalSpot| {
            if let Some(start) = start.filter(|start| start.is_before(end)) {
                spans.push(PedalSpan { start, end });
            }
        };
        for (bar, measure) in track.measures.iter().enumerate() {
            for mark in &measure.pedals {
                let spot = PedalSpot::new(bar, mark.position);
                close(held.take(), spot);
                held = mark.down.then_some(spot);
            }
        }
        let last = track.measures.len().saturating_sub(1);
        close(held, PedalSpot::end_of(last));
        spans
    }

    /// Whether the sustain pedal of `track` is down somewhere in `span`.
    pub fn pedal_touches(&self, track: TrackIndex, span: PedalSpan) -> bool {
        let mut held = self.pedal_spans(track).into_iter();
        held.any(|held| held.start.is_before(span.end) && span.start.is_before(held.end))
    }

    /// Whether the sustain pedal of `track` is down over all of `span`.
    pub fn pedal_is_held(&self, track: TrackIndex, span: PedalSpan) -> bool {
        let mut open = vec![span];
        for held in self.pedal_spans(track) {
            open = open
                .into_iter()
                .flat_map(|part| part.without(held))
                .collect();
        }
        open.is_empty()
    }
}
