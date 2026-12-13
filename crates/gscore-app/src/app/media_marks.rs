//! Markers on the sync strip's waveform and their keys (M27), as alphaTab's sync editor has
//! them: a marker on every played bar's start (each pass of a repeated bar its own), and the
//! sync points among them (a point may also sit on a later beat).
//!
//! A click on the waveform gives the strip the keyboard and chooses the marker there; a
//! press outside the strip, or Escape, gives it back to the score.
//!
//! - ← / →: the previous or next marker; Shift + ← / →: the previous or next sync point.
//! - Alt + ← / →: move the chosen marker 10 ms (with Shift 100 ms) in the recording; a bar
//!   that was no sync point becomes one. It stays between its neighbours.
//! - Enter (or a double-click on a marker): make the marker a sync point, or no longer one.
//! - Delete / Backspace: the chosen sync point is no longer one.

use egui::{Key, Modifiers, Rect};
use gscore_play::Sequence;

use super::GuitarScoreApp;
use super::media::{MAX_LEAD_MICROS, MediaPoint, MediaState};
use super::media_strip::Action;

/// One Alt + arrow step, and one with Shift too, in microseconds.
const NUDGE_MICROS: i64 = 10_000;
const NUDGE_SHIFT_MICROS: i64 = 100_000;

/// A marker: a beat of one pass through the score (bar markers are on beat 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Mark {
    pub(super) measure: usize,
    pub(super) beat: usize,
    pub(super) occurrence: usize,
}

impl Mark {
    pub(super) fn of_point(point: &MediaPoint) -> Self {
        Self {
            measure: point.measure,
            beat: point.beat,
            occurrence: point.occurrence,
        }
    }

    /// Whether `point` pins this marker.
    pub(super) fn pinned_by(self, point: &MediaPoint) -> bool {
        Self::of_point(point) == self
    }
}

/// A marker where it plays now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Placed {
    pub(super) mark: Mark,
    /// Its played tick.
    pub(super) tick: u64,
    /// The sync point that pins it (its index in the song's list).
    pub(super) point: Option<usize>,
}

/// A key the strip took for its markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarkKey {
    /// To the previous (-1) or next (+1) marker, or only sync point.
    Step {
        forward: bool,
        points_only: bool,
    },
    /// Moves the chosen marker by this much.
    Nudge(i64),
    Toggle,
    /// Pins the bar whose start is nearest to where playback is at the time heard now (T:
    /// tapped on a downbeat while the song plays along).
    Tap,
    Remove,
    Release,
}

/// Every marker in playing order: each played bar's start and each sync point that fits
/// the score (`ticks`: the points' played ticks, `None` for one that does not).
pub(super) fn marks(
    sequence: &Sequence,
    points: &[MediaPoint],
    ticks: &[Option<u64>],
) -> Vec<Placed> {
    let mut passes = std::collections::HashMap::<usize, usize>::new();
    let mut placed: Vec<Placed> = sequence
        .measures
        .iter()
        .map(|span| {
            let pass = passes.entry(span.measure.get()).or_default();
            let mark = Mark {
                measure: span.measure.get(),
                beat: 0,
                occurrence: *pass,
            };
            *pass += 1;
            Placed {
                mark,
                tick: span.start,
                point: points.iter().position(|point| mark.pinned_by(point)),
            }
        })
        .collect();
    for (index, (point, tick)) in points.iter().zip(ticks).enumerate() {
        let mark = Mark::of_point(point);
        if let Some(tick) = tick
            && !placed.iter().any(|other| other.mark == mark)
        {
            placed.push(Placed {
                mark,
                tick: *tick,
                point: Some(index),
            });
        }
    }
    placed.sort_by_key(|placed| placed.tick);
    placed
}

/// The marker a step goes to from `from` (none chosen: the one nearest `now`, a tick).
pub(super) fn step(
    marks: &[Placed],
    from: Option<Mark>,
    now: u64,
    forward: bool,
    points_only: bool,
) -> Option<Mark> {
    let eligible = |placed: &&Placed| !points_only || placed.point.is_some();
    let Some(at) = from.and_then(|from| marks.iter().position(|placed| placed.mark == from)) else {
        // Nothing chosen yet: the nearest (sync point) to where playback is.
        return marks
            .iter()
            .filter(eligible)
            .min_by_key(|placed| placed.tick.abs_diff(now))
            .map(|placed| placed.mark);
    };
    let found = if forward {
        marks.iter().skip(at + 1).find(eligible)
    } else {
        marks.iter().take(at).rev().find(eligible)
    };
    // At the ends the choice stays.
    found.or(marks.get(at)).map(|placed| placed.mark)
}

/// `mark` (played at `tick`, now at `at` in the recording) made a sync point, or no longer
/// one if it is.
pub(super) fn toggle(
    points: &[MediaPoint],
    ticks: &[Option<u64>],
    mark: Mark,
    tick: u64,
    at: i64,
) -> Vec<MediaPoint> {
    let mut points = points.to_vec();
    if let Some(index) = points.iter().position(|point| mark.pinned_by(point)) {
        points.remove(index);
    } else {
        super::media_strip::place_point(&mut points, ticks, pinned(mark, at), tick);
    }
    points
}

/// `mark` moved by `by` in the recording (made a sync point where it plays now first),
/// kept between its neighbours and inside `range`; placed by hand from then on.
pub(super) fn nudge(
    points: &[MediaPoint],
    ticks: &[Option<u64>],
    (mark, tick, at): (Mark, u64, i64),
    by: i64,
    range: (i64, i64),
) -> Vec<MediaPoint> {
    let mut points = points.to_vec();
    if !points.iter().any(|point| mark.pinned_by(point)) {
        super::media_strip::place_point(&mut points, ticks, pinned(mark, at), tick);
    }
    let Some(index) = points.iter().position(|point| mark.pinned_by(point)) else {
        return points;
    };
    // Nudging an automatic point by hand makes it a hand-set one; the marker keys keep it
    // between its neighbours (only dragging pushes automatic points).
    if let Some(point) = points.get_mut(index) {
        point.auto = false;
    }
    let (low, high) = super::media_strip::drag_bounds_all(
        &points,
        index,
        range,
        super::media_strip::NEIGHBOUR_GAP_MICROS,
    );
    if let Some(point) = points.get_mut(index) {
        point.media_micros = point.media_micros.saturating_add(by).clamp(low, high);
    }
    points
}

/// The bar marker (a bar's start) nearest to `now` (a played tick) pinned at `at`, the time
/// in the recording heard now; `None` when there is no bar.
pub(super) fn tap(
    points: &[MediaPoint],
    ticks: &[Option<u64>],
    marks: &[Placed],
    now: u64,
    at: i64,
) -> Option<Vec<MediaPoint>> {
    let nearest = marks
        .iter()
        .filter(|placed| placed.mark.beat == 0)
        .min_by_key(|placed| placed.tick.abs_diff(now))?;
    let mut points = points.to_vec();
    super::media_strip::place_point(&mut points, ticks, pinned(nearest.mark, at), nearest.tick);
    Some(points)
}

/// A sync point placed by hand pinning `mark` at `at`.
fn pinned(mark: Mark, at: i64) -> MediaPoint {
    MediaPoint {
        measure: mark.measure,
        beat: mark.beat,
        occurrence: mark.occurrence,
        media_micros: at,
        auto: false,
    }
}

/// The key a pressed `key` with `modifiers` is for the markers.
fn mark_key(key: Key, modifiers: Modifiers) -> Option<MarkKey> {
    let plain = !modifiers.ctrl && !modifiers.command && !modifiers.mac_cmd;
    if !plain {
        return None;
    }
    match key {
        Key::ArrowLeft | Key::ArrowRight => {
            let forward = key == Key::ArrowRight;
            Some(if modifiers.alt {
                let by = if modifiers.shift {
                    NUDGE_SHIFT_MICROS
                } else {
                    NUDGE_MICROS
                };
                MarkKey::Nudge(if forward { by } else { -by })
            } else {
                MarkKey::Step {
                    forward,
                    points_only: modifiers.shift,
                }
            })
        }
        Key::Enter if !modifiers.alt && !modifiers.shift => Some(MarkKey::Toggle),
        Key::T if !modifiers.alt && !modifiers.shift => Some(MarkKey::Tap),
        Key::Delete | Key::Backspace if !modifiers.alt && !modifiers.shift => Some(MarkKey::Remove),
        Key::Escape => Some(MarkKey::Release),
        _ => None,
    }
}

impl GuitarScoreApp {
    /// While the strip has the keyboard, takes its keys before the score sees them (they
    /// are carried out when the strip is drawn next).
    pub(super) fn take_media_strip_keys(&mut self, ctx: &egui::Context) {
        let enabled = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .is_some_and(|state| state.enabled);
        if !enabled {
            // Audio is off: the waveform is inert, so its keys go back to the score.
            self.recording.view.keys = false;
            self.recording.view.chosen = None;
            return;
        }
        if !self.recording.view.keys {
            return;
        }
        let shown = self.shows_media_strip_now();
        // A click in the Video window (its play button, an ad's Skip) keeps the keys here.
        let video = if !self.video_shown() {
            None
        } else {
            self.video.window
        };
        let view = &mut self.recording.view;
        let outside = |rect: Option<Rect>| {
            ctx.input(|input| {
                input.pointer.any_pressed()
                    && input
                        .pointer
                        .interact_pos()
                        .is_some_and(|pos| rect.is_none_or(|rect| !rect.contains(pos)))
            })
        };
        let in_video = ctx.input(|input| {
            input
                .pointer
                .interact_pos()
                .is_some_and(|pos| video.is_some_and(|rect| rect.contains(pos)))
        });
        if (outside(view.rect) && !in_video) || !shown {
            view.keys = false;
            view.chosen = None;
            return;
        }
        if ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let mut taken = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => match mark_key(*key, *modifiers) {
                    Some(mark) => {
                        // Only the press (and its repeats) acts; the release is taken too.
                        if *pressed {
                            taken.push(mark);
                        }
                        false
                    }
                    None => true,
                },
                _ => true,
            });
        });
        if taken.contains(&MarkKey::Release) {
            view.keys = false;
            view.chosen = None;
            taken.clear();
        }
        if !taken.is_empty() {
            view.keys_taken.extend(taken);
            ctx.request_repaint();
        }
    }

    /// Carries out the keys taken for the markers, up to the first that changes the song
    /// (the rest wait for the strip's next sequence). `at`: where playback is (a tick), how
    /// far the piece's clock runs ahead of the recording's, and the recording's length.
    pub(super) fn mark_keys(
        &mut self,
        state: &MediaState,
        marks: &[Placed],
        ticks: &[Option<u64>],
        sequence: &Sequence,
        (now, lead, length): (u64, i64, i64),
    ) -> Option<Action> {
        if !state.enabled {
            self.recording.view.keys_taken.clear();
            return None;
        }
        let sync_mode = self.sync_mode_active();
        while !self.recording.view.keys_taken.is_empty() {
            let view = &mut self.recording.view;
            let key = view.keys_taken.remove(0);
            // In the alternative sync mode the arrows search the audio, not the markers.
            if sync_mode
                && let MarkKey::Step {
                    forward,
                    points_only,
                } = key
            {
                let by = if points_only { 5_000_000 } else { 1_000_000 };
                let at = self
                    .recording
                    .view
                    .sync_audio_micros
                    .saturating_add(if forward { by } else { -by })
                    .clamp(0, length);
                return Some(Action::SeekAudio(at));
            }
            let chosen = view
                .chosen
                .filter(|mark| marks.iter().any(|placed| placed.mark == *mark));
            let target = chosen.and_then(|mark| {
                let (tick, at) = where_now(marks, mark, sequence, lead)?;
                Some((mark, tick, at))
            });
            let write = |points: Vec<MediaPoint>| MediaState {
                points,
                ..state.clone()
            };
            match key {
                MarkKey::Step {
                    forward,
                    points_only,
                } => {
                    view.chosen = step(marks, chosen, now, forward, points_only);
                    view.reveal = true;
                    view.last_nudge = None;
                }
                MarkKey::Nudge(by) => {
                    let Some(target) = target else {
                        view.chosen = step(marks, None, now, true, false);
                        view.reveal = true;
                        continue;
                    };
                    let points =
                        nudge(&state.points, ticks, target, by, (-MAX_LEAD_MICROS, length));
                    let again = view.last_nudge == Some(target.0);
                    view.last_nudge = Some(target.0);
                    view.reveal = true;
                    let state = write(points);
                    return Some(if again {
                        Action::WriteOn(state)
                    } else {
                        Action::Write(state)
                    });
                }
                MarkKey::Toggle => {
                    let Some((mark, tick, at)) = target else {
                        view.chosen = step(marks, None, now, true, false);
                        view.reveal = true;
                        continue;
                    };
                    view.last_nudge = None;
                    return Some(Action::Write(write(toggle(
                        &state.points,
                        ticks,
                        mark,
                        tick,
                        at,
                    ))));
                }
                MarkKey::Tap => {
                    let at = sequence.tempo.micros_at(now) as i64 - lead;
                    if let Some(points) = tap(&state.points, ticks, marks, now, at) {
                        view.last_nudge = None;
                        return Some(Action::Write(write(points)));
                    }
                }
                MarkKey::Remove => {
                    if let Some((mark, tick, at)) = target
                        && state.points.iter().any(|point| mark.pinned_by(point))
                    {
                        view.last_nudge = None;
                        return Some(Action::Write(write(toggle(
                            &state.points,
                            ticks,
                            mark,
                            tick,
                            at,
                        ))));
                    }
                }
                MarkKey::Release => {}
            }
        }
        None
    }

    /// The strip shows for the open song (it may be another tab now).
    fn shows_media_strip_now(&self) -> bool {
        self.shows_media_strip()
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| Some(tab.id) == self.recording.view.keys_tab)
    }
}

/// The marker's tick where it plays and its time in the recording (`lead`: how far the
/// piece's clock runs ahead of the recording's).
pub(super) fn where_now(
    marks: &[Placed],
    mark: Mark,
    sequence: &Sequence,
    lead: i64,
) -> Option<(u64, i64)> {
    let placed = marks.iter().find(|placed| placed.mark == mark)?;
    Some((
        placed.tick,
        sequence.tempo.micros_at(placed.tick) as i64 - lead,
    ))
}

/// A marker's flag text for a bar or a beat (as the sync point flags).
pub(super) fn label(mark: Mark) -> String {
    super::media_strip::marker_label(MediaPoint {
        measure: mark.measure,
        beat: mark.beat,
        occurrence: mark.occurrence,
        media_micros: 0,
        auto: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gscore_model::{MeasureIndex, Song};

    fn song(bars: usize) -> (Song, Sequence) {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], bars).expect("song");
        // Bars 2–3 repeated: 1 2 3 2 3 4 ...
        let _ = song
            .set_repeat(
                MeasureIndex::new(1),
                gscore_model::Repeat {
                    start: true,
                    end_repeats: None,
                    endings: 0,
                },
            )
            .expect("start");
        let _ = song
            .set_repeat(
                MeasureIndex::new(2),
                gscore_model::Repeat {
                    start: false,
                    end_repeats: Some(1),
                    endings: 0,
                },
            )
            .expect("end");
        let sequence = Sequence::new(&song, None).expect("sequence");
        (song, sequence)
    }

    fn point(measure: usize, occurrence: usize, media_micros: i64) -> MediaPoint {
        MediaPoint {
            measure,
            beat: 0,
            occurrence,
            media_micros,
            auto: true,
        }
    }

    fn mark(measure: usize, occurrence: usize) -> Mark {
        Mark {
            measure,
            beat: 0,
            occurrence,
        }
    }

    #[test]
    fn every_pass_of_a_bar_is_a_marker_and_points_are_marked() {
        let (song, sequence) = song(4);
        let points = vec![point(1, 1, 5_000_000)];
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &points);
        let marks = marks(&sequence, &points, &ticks);
        let shown: Vec<(usize, usize, Option<usize>)> = marks
            .iter()
            .map(|placed| (placed.mark.measure, placed.mark.occurrence, placed.point))
            .collect();
        assert_eq!(
            shown,
            vec![
                (0, 0, None),
                (1, 0, None),
                (2, 0, None),
                (1, 1, Some(0)),
                (2, 1, None),
                (3, 0, None)
            ]
        );
    }

    #[test]
    fn arrows_step_through_markers_and_shift_through_sync_points() {
        let (song, sequence) = song(4);
        let points = vec![point(0, 0, 0), point(2, 1, 9_000_000)];
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &points);
        let marks = marks(&sequence, &points, &ticks);
        // Nothing chosen: the one nearest playback.
        assert_eq!(
            step(&marks, None, marks[2].tick + 1, true, false),
            Some(mark(2, 0))
        );
        assert_eq!(
            step(&marks, Some(mark(2, 0)), 0, true, false),
            Some(mark(1, 1))
        );
        assert_eq!(
            step(&marks, Some(mark(2, 0)), 0, false, false),
            Some(mark(1, 0))
        );
        assert_eq!(
            step(&marks, Some(mark(1, 0)), 0, true, true),
            Some(mark(2, 1))
        );
        assert_eq!(
            step(&marks, Some(mark(2, 1)), 0, false, true),
            Some(mark(0, 0))
        );
        // At the ends the choice stays.
        assert_eq!(
            step(&marks, Some(mark(3, 0)), 0, true, false),
            Some(mark(3, 0))
        );
        assert_eq!(
            step(&marks, Some(mark(0, 0)), 0, false, true),
            Some(mark(0, 0))
        );
    }

    #[test]
    fn enter_pins_a_bar_where_it_plays_and_unpins_it_again() {
        let (song, sequence) = song(4);
        let points = vec![point(0, 0, 0), point(3, 0, 12_000_000)];
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &points);
        let tick = sequence.measures[3].start;
        let added = toggle(&points, &ticks, mark(1, 1), tick, 6_000_000);
        assert_eq!(added.len(), 3);
        assert_eq!(added[1].measure, 1);
        assert_eq!(added[1].occurrence, 1);
        assert_eq!(added[1].media_micros, 6_000_000);
        assert!(!added[1].auto);
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &added);
        assert_eq!(toggle(&added, &ticks, mark(1, 1), tick, 6_000_000), points);
    }

    #[test]
    fn t_pins_the_nearest_bar_at_the_time_heard() {
        let (song, sequence) = song(4);
        let points = vec![point(0, 0, 0), point(5, 0, 20_000_000)];
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &points);
        let placed = marks(&sequence, &points, &ticks);
        // Just before the second pass of bar 2 starts (played bar 4): that bar is pinned
        // where it is heard, by hand.
        let start = sequence.measures[3].start;
        let now = start - 10;
        let tapped = tap(&points, &ticks, &placed, now, 9_000_000).expect("a bar");
        let new = tapped
            .iter()
            .find(|point| point.measure == 1 && point.occurrence == 1)
            .expect("bar 2's second pass pinned");
        assert_eq!(new.media_micros, 9_000_000);
        assert!(!new.auto);
        assert_eq!(tapped.len(), 3);
        // Tapped again later: the same bar moves, no second point.
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &tapped);
        let again = tap(&tapped, &ticks, &placed, start + 5, 9_100_000).expect("a bar");
        assert_eq!(again.len(), 3);
        assert!(again.iter().any(|point| point.media_micros == 9_100_000));
    }

    #[test]
    fn alt_arrows_move_a_marker_between_its_neighbours() {
        let (song, sequence) = song(4);
        let points = vec![
            point(0, 0, 0),
            point(2, 0, 4_000_000),
            point(3, 0, 12_000_000),
        ];
        let ticks = super::super::media_strip::point_ticks(&song, &sequence, &points);
        let range = (-1_000_000, 20_000_000);
        // A sync point moves and is placed by hand now.
        let tick = sequence.measures[2].start;
        let moved = nudge(
            &points,
            &ticks,
            (mark(2, 0), tick, 4_000_000),
            100_000,
            range,
        );
        assert_eq!(moved[1].media_micros, 4_100_000);
        assert!(!moved[1].auto);
        // Never past its neighbour.
        let moved = nudge(
            &points,
            &ticks,
            (mark(2, 0), tick, 4_000_000),
            -9_000_000,
            range,
        );
        assert_eq!(moved[1].media_micros, 10_000);
        // A bar without a point becomes one, from where it plays now.
        let tick = sequence.measures[1].start;
        let moved = nudge(
            &points,
            &ticks,
            (mark(1, 0), tick, 2_000_000),
            -10_000,
            range,
        );
        assert_eq!(moved.len(), 4);
        assert_eq!(moved[1].measure, 1);
        assert_eq!(moved[1].media_micros, 1_990_000);
    }

    #[test]
    fn keys_for_the_markers() {
        let alt = Modifiers::ALT;
        let shift_alt = Modifiers::ALT | Modifiers::SHIFT;
        assert_eq!(
            mark_key(Key::ArrowLeft, alt),
            Some(MarkKey::Nudge(-NUDGE_MICROS))
        );
        assert_eq!(
            mark_key(Key::ArrowRight, shift_alt),
            Some(MarkKey::Nudge(NUDGE_SHIFT_MICROS))
        );
        assert_eq!(
            mark_key(Key::ArrowRight, Modifiers::SHIFT),
            Some(MarkKey::Step {
                forward: true,
                points_only: true
            })
        );
        assert_eq!(mark_key(Key::Enter, Modifiers::NONE), Some(MarkKey::Toggle));
        assert_eq!(mark_key(Key::T, Modifiers::NONE), Some(MarkKey::Tap));
        // Shift + T stays the score's (tapping).
        assert_eq!(mark_key(Key::T, Modifiers::SHIFT), None);
        // Ctrl + arrows and Space stay the score's.
        assert_eq!(mark_key(Key::ArrowLeft, Modifiers::CTRL), None);
        assert_eq!(mark_key(Key::Space, Modifiers::NONE), None);
    }
}
