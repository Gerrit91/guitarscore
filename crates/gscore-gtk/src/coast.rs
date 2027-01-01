//! How a trackpad scrolls: faster than the fingers move, and on for a while after they lift.
//!
//! GTK passes on the fingers' way in pixels and nothing after it; its own scrolled windows
//! make both the speed and the coasting themselves, so this window does as well.

use std::collections::VecDeque;
use std::time::Instant;

use egui::Vec2;

/// How much further the view moves than the fingers; GTK's own scrolled windows use the same.
pub(crate) const SPEED: f32 = 2.5;
/// The coasting slows down by a factor e in this many seconds: the view goes on for the speed
/// at the release times this.
const DECAY: f64 = 0.6;
/// The release speed is measured over the last stretch of the gesture, in milliseconds.
const MEASURED: u32 = 120;
/// Fingers that rested this long (in milliseconds) before they lifted meant to stop there.
const RESTED: u32 = 60;
/// Slower than this (points a second) the view stands still.
const SLOWEST: f32 = 25.0;
/// The fastest coasting, in points a second.
const FASTEST: f32 = 12_000.0;
/// The coasting ends once the pointer went this far: it may be over another part by then.
const POINTER_REACH: f32 = 40.0;

/// A view that goes on after the fingers lifted.
#[derive(Debug, Clone, Copy)]
struct Going {
    /// Points a second.
    speed: Vec2,
    /// When it was last moved.
    at: Instant,
    /// Where the pointer was at the start.
    pointer: Option<egui::Pos2>,
    modifiers: egui::Modifiers,
}

/// The trackpad's scrolling: the fingers' last moves, then the coasting.
#[derive(Debug, Default)]
pub(crate) struct Coast {
    /// The gesture's last moves and when they came, in milliseconds.
    moves: VecDeque<(u32, Vec2)>,
    going: Option<Going>,
}

impl Coast {
    /// The fingers moved the view by `delta` at `time` (milliseconds).
    pub(crate) fn moved(&mut self, time: u32, delta: Vec2) {
        self.going = None;
        self.moves.push_back((time, delta));
        while self
            .moves
            .front()
            .is_some_and(|(first, _)| time.wrapping_sub(*first) > MEASURED)
        {
            self.moves.pop_front();
        }
    }

    /// The fingers lifted at `time` (the moves' clock, in milliseconds), which is `now`.
    pub(crate) fn lifted(
        &mut self,
        time: u32,
        now: Instant,
        pointer: Option<egui::Pos2>,
        modifiers: egui::Modifiers,
    ) {
        let speed = self.release_speed(time);
        self.moves.clear();
        // Ctrl zooms: that stops with the fingers.
        self.going = (speed.length() >= SLOWEST && !modifiers.command && !modifiers.ctrl)
            .then_some(Going {
                speed,
                at: now,
                pointer,
                modifiers,
            });
    }

    /// The speed in points a second as the fingers lift at `time`.
    fn release_speed(&self, time: u32) -> Vec2 {
        let (Some((first, before)), Some((last, _))) = (self.moves.front(), self.moves.back())
        else {
            return Vec2::ZERO;
        };
        let seconds = f64::from(last.wrapping_sub(*first)) / 1000.0;
        if seconds <= 0.0 || time.wrapping_sub(*last) > RESTED {
            return Vec2::ZERO;
        }
        // The first move happened before the stretch that is measured.
        let way = self
            .moves
            .iter()
            .fold(Vec2::ZERO, |way, (_, delta)| way + *delta)
            - *before;
        (way / seconds as f32).clamp(Vec2::splat(-FASTEST), Vec2::splat(FASTEST))
    }

    /// Stands still at once: a click, a key, or fingers put on the trackpad.
    pub(crate) fn stop(&mut self) {
        self.going = None;
        self.moves.clear();
    }

    /// The pointer is at `position` now.
    pub(crate) fn pointer_at(&mut self, position: egui::Pos2) {
        if self
            .going
            .and_then(|going| going.pointer)
            .is_some_and(|start| start.distance(position) > POINTER_REACH)
        {
            self.going = None;
        }
    }

    pub(crate) fn is_going(&self) -> bool {
        self.going.is_some()
    }

    /// The scrolling since the last frame, at `now`. The same way at every frame rate.
    pub(crate) fn step(&mut self, now: Instant) -> Option<[egui::Event; 2]> {
        let going = self.going.as_mut()?;
        let left = (-now.saturating_duration_since(going.at).as_secs_f64() / DECAY).exp() as f32;
        let delta = going.speed * (1.0 - left) * DECAY as f32;
        going.speed *= left;
        going.at = now;
        let modifiers = going.modifiers;
        if going.speed.length() < SLOWEST {
            self.going = None;
        }
        Some(smooth(delta, egui::MouseWheelSource::Momentum, modifiers))
    }
}

/// Scrolling by `delta` points at once. The start before it tells egui that this is no wheel,
/// whose notches it spreads over the next frames: the view would lag behind the fingers.
pub(crate) fn smooth(
    delta: Vec2,
    source: egui::MouseWheelSource,
    modifiers: egui::Modifiers,
) -> [egui::Event; 2] {
    [
        (Vec2::ZERO, egui::TouchPhase::Start),
        (delta, egui::TouchPhase::Move),
    ]
    .map(|(delta, phase)| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase,
        source,
        modifiers,
    })
}

/// How far the view moves when the fingers move by `delta`: a zoom (Ctrl) keeps their speed.
pub(crate) fn finger_way(delta: Vec2, modifiers: egui::Modifiers) -> Vec2 {
    if modifiers.ctrl || modifiers.command {
        delta
    } else {
        delta * SPEED
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, pos2, vec2};
    use std::time::Duration;

    /// A flick: 10 points every 10 ms, 1,000 points a second.
    fn flick() -> Coast {
        let mut coast = Coast::default();
        for step in 0..20 {
            coast.moved(step * 10, vec2(0.0, -10.0));
        }
        coast
    }

    fn way(coast: &mut Coast, now: Instant) -> f32 {
        match coast.step(now) {
            Some([_, egui::Event::MouseWheel { delta, .. }]) => delta.y,
            _ => 0.0,
        }
    }

    fn whole_way(frame: f64) -> f32 {
        let mut coast = flick();
        let start = Instant::now();
        coast.lifted(195, start, None, Modifiers::NONE);
        let (mut passed, mut sum) = (0.0, 0.0);
        while coast.is_going() {
            passed += frame;
            sum += way(&mut coast, start + Duration::from_secs_f64(passed));
            assert!(passed < 10.0, "it comes to a stop");
        }
        sum
    }

    #[test]
    fn a_flick_goes_on_and_comes_to_a_stop() {
        let way = whole_way(1.0 / 60.0);
        // The release speed times the decay, less the last crawl.
        assert!((-600.0..-570.0).contains(&way), "{way}");
        assert!((way - whole_way(1.0 / 144.0)).abs() < 5.0);
    }

    #[test]
    fn it_gets_slower() {
        let mut coast = flick();
        let start = Instant::now();
        coast.lifted(195, start, None, Modifiers::NONE);
        let first = way(&mut coast, start + Duration::from_millis(100));
        let second = way(&mut coast, start + Duration::from_millis(200));
        assert!(first < second && second < 0.0, "{first} {second}");
    }

    #[test]
    fn fingers_that_rested_stop_the_view() {
        let mut coast = flick();
        coast.lifted(400, Instant::now(), None, Modifiers::NONE);
        assert!(!coast.is_going());
    }

    #[test]
    fn touching_clicking_and_leaving_stop_it() {
        let going = || {
            let mut coast = flick();
            coast.lifted(
                195,
                Instant::now(),
                Some(pos2(100.0, 100.0)),
                Modifiers::NONE,
            );
            assert!(coast.is_going());
            coast
        };
        let mut coast = going();
        coast.stop();
        assert!(!coast.is_going());
        let mut coast = going();
        coast.moved(300, vec2(0.0, 1.0));
        assert!(!coast.is_going());
        let mut coast = going();
        coast.pointer_at(pos2(110.0, 100.0));
        assert!(coast.is_going(), "a small move is no other place");
        coast.pointer_at(pos2(200.0, 100.0));
        assert!(!coast.is_going());
    }

    #[test]
    fn zooming_neither_coasts_nor_speeds_up() {
        let mut coast = flick();
        coast.lifted(195, Instant::now(), None, Modifiers::CTRL);
        assert!(!coast.is_going());
        let moved = vec2(0.0, 4.0);
        assert_eq!(finger_way(moved, Modifiers::CTRL), moved);
        assert_eq!(finger_way(moved, Modifiers::NONE), moved * SPEED);
    }

    #[test]
    fn the_clock_may_run_over() {
        let mut coast = Coast::default();
        let start = u32::MAX - 50;
        for step in 0..10 {
            coast.moved(start.wrapping_add(step * 10), vec2(0.0, -10.0));
        }
        coast.lifted(
            start.wrapping_add(95),
            Instant::now(),
            None,
            Modifiers::NONE,
        );
        assert!(coast.is_going());
    }
}
