//! The selected bars carried with the mouse in the score: dropped on other bars they trade
//! places with them, with Ctrl (Cmd on a Mac) a copy goes over those, with Ctrl and Shift a
//! copy goes in between. Only what is selected goes: one track's bars, or those of every
//! track. Escape puts them back.

use egui::{Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use gscore_edit::Selection;
use gscore_model::{MeasureIndex, TrackIndex};

/// The bars being carried.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BarDrag {
    start: usize,
    count: usize,
    track: Option<TrackIndex>,
    /// The bar they were grabbed at.
    grab: usize,
    /// Where they were grabbed, from the page's corner at the zoom 1.
    press: Vec2,
    /// Where the first of them would go now.
    to: Option<usize>,
    how: How,
}

/// What dropping them does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BarDrop {
    pub(super) from: usize,
    pub(super) count: usize,
    pub(super) to: usize,
    pub(super) track: Option<TrackIndex>,
    pub(super) how: How,
}

/// What happens where carried bars are dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    /// They trade places with the bars there, or move.
    Swap,
    /// A copy goes over the bars there.
    Copy,
    /// A copy goes in between two bars.
    Insert,
}

impl How {
    /// As the keys held now say: Ctrl (Cmd on a Mac) copies, with Shift it inserts.
    pub(super) fn now(ctx: &egui::Context) -> How {
        let held = ctx.input(|input| input.modifiers);
        match (held.command, held.shift) {
            (false, _) => How::Swap,
            (true, false) => How::Copy,
            (true, true) => How::Insert,
        }
    }
}

/// Whether what is carried is copied: Ctrl is held (Cmd on a Mac).
pub(super) fn copies(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.modifiers.command)
}

/// The pointer while bars are carried. Where a copy goes in between, a sign beside it says so:
/// two bars, or the two `rows` of a list, and an arrow into the gap between them.
pub(super) fn show_pointer(ui: &egui::Ui, rows: bool) {
    let how = How::now(ui.ctx());
    ui.set_cursor_icon(match how {
        How::Swap => egui::CursorIcon::Grabbing,
        How::Copy | How::Insert => egui::CursorIcon::Copy,
    });
    if how != How::Insert {
        return;
    }
    let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
        return;
    };
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("insert sign"));
    let painter = ui.ctx().layer_painter(layer);
    let tokens = super::style::tokens(ui);
    let size = Vec2::splat(26.0);
    // Right below the pointer's own plus; at the window's edge on the other side.
    let mut area = Rect::from_min_size(pointer + Vec2::new(20.0, 20.0), size);
    let window = ui.ctx().content_rect();
    if area.right() > window.right() {
        area = area.translate(Vec2::new(-40.0 - size.x, 0.0));
    }
    if area.bottom() > window.bottom() {
        area = area.translate(Vec2::new(0.0, -40.0 - size.y));
    }
    painter.rect_filled(area, 4.0, tokens.accent);
    // Drawn for bars side by side; for rows it lies on its side.
    let at = |x: f32, y: f32| {
        let by = if rows {
            Vec2::new(-y, x)
        } else {
            Vec2::new(x, y)
        };
        area.center() + by
    };
    let ink = tokens.on_accent;
    for side in [-1.0, 1.0] {
        let bar = Rect::from_two_pos(at(side * 5.0, -3.0), at(side * 9.5, 9.0));
        painter.rect_filled(bar, 1.0, ink);
    }
    painter.line_segment([at(0.0, -10.0), at(0.0, 3.0)], Stroke::new(1.8, ink));
    let tip = vec![at(-3.6, 2.0), at(3.6, 2.0), at(0.0, 8.0)];
    painter.add(egui::Shape::convex_polygon(tip, ink, Stroke::NONE));
}

impl BarDrag {
    /// The bars of `selection`, grabbed at bar `grab`; `None` for selected beats.
    pub(super) fn new(selection: Selection, grab: usize, press: Vec2) -> Option<Self> {
        let Selection::Measures { track, .. } = selection else {
            return None;
        };
        let start = selection.first_measure().get();
        let last = selection.last_measure().get();
        Some(BarDrag {
            start,
            count: last.saturating_sub(start).saturating_add(1),
            track,
            grab,
            press,
            to: None,
            how: How::Swap,
        })
    }

    /// Finds where the bars would go with the pointer over bar `over` of a song of `bars` bars;
    /// a copy put in between goes before bar `gap`.
    pub(super) fn aim(&mut self, over: Option<usize>, gap: Option<usize>, bars: usize, how: How) {
        self.how = how;
        self.to = match how {
            How::Insert => gap.map(|gap| gap.min(bars)),
            How::Swap | How::Copy => over.and_then(|over| self.place(over, bars, how == How::Copy)),
        };
    }

    fn place(&self, over: usize, bars: usize, copy: bool) -> Option<usize> {
        let end = self.start.saturating_add(self.count);
        let last = bars.checked_sub(self.count)?;
        let moved = self.start.saturating_add(over).saturating_sub(self.grab);
        if copy {
            return Some(moved.min(last)).filter(|to| *to != self.start);
        }
        // Bars trade places with others only, so beside the carried ones these are the next.
        if over < self.start {
            Some(moved.min(self.start.checked_sub(self.count)?))
        } else if over >= end {
            Some(moved.max(end).min(last)).filter(|to| *to >= end)
        } else {
            None
        }
    }

    pub(super) fn dropped(&self) -> Option<BarDrop> {
        Some(BarDrop {
            from: self.start,
            count: self.count,
            to: self.to?,
            track: self.track,
            how: self.how,
        })
    }

    /// The bars they would be dropped on; none when they go in between.
    pub(super) fn target(&self) -> Option<Selection> {
        let to = self.to.filter(|_| self.how != How::Insert)?;
        Some(Selection::Measures {
            anchor: MeasureIndex::new(to),
            focus: MeasureIndex::new(to.saturating_add(self.count).saturating_sub(1)),
            track: self.track,
        })
    }

    /// How far the bars hang from their place, the page's corner being at `origin`.
    pub(super) fn offset(&self, origin: Pos2, scale: f32, pointer: Pos2) -> Vec2 {
        pointer - (origin + self.press * scale)
    }
}

/// Marks the places `own` the bars leave and those they would be dropped on, `target`.
pub(super) fn paint_places(
    painter: &Painter,
    own: &[Rect],
    target: &[Rect],
    (paper, ink): (egui::Color32, egui::Color32),
    copy: bool,
) {
    if !copy {
        for rect in own {
            painter.rect_filled(*rect, 2.0, paper.gamma_multiply(0.7));
        }
    }
    for rect in target {
        painter.rect_filled(*rect, 2.0, ink.gamma_multiply(0.25));
        let edge = Stroke::new(2.0, ink);
        painter.rect_stroke(*rect, 2.0, edge, StrokeKind::Inside);
    }
}

/// The line where a copy goes in between two bars: at the right edge of `bar` (its part in
/// every staff), or else at the left.
pub(super) fn paint_gap(painter: &Painter, bar: &[Rect], right: bool, ink: egui::Color32) {
    for rect in bar {
        let x = if right { rect.right() } else { rect.left() };
        painter.vline(x, rect.y_range().expand(4.0), Stroke::new(4.0, ink));
    }
}

/// Scrolls the score while bars are carried close to an edge of its `view`.
pub(super) fn scroll_at_edge(ui: &egui::Ui, view: Rect, pointer: Pos2) {
    const REACH: f32 = 36.0;
    const STEP: f32 = 10.0;
    let toward = |at: f32, low: f32, high: f32| {
        if at < low + REACH {
            STEP
        } else if at > high - REACH {
            -STEP
        } else {
            0.0
        }
    };
    let by = Vec2::new(
        toward(pointer.x, view.left(), view.right()),
        toward(pointer.y, view.top(), view.bottom()),
    );
    if by != Vec2::ZERO {
        ui.scroll_with_delta(by);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Bars 4 and 5 of ten, grabbed at the second one.
    fn carried() -> BarDrag {
        let selection = Selection::Measures {
            anchor: MeasureIndex::new(4),
            focus: MeasureIndex::new(3),
            track: None,
        };
        BarDrag::new(selection, 4, Vec2::ZERO).unwrap()
    }

    fn places(copy: bool) -> Vec<Option<usize>> {
        let bars = carried();
        (0..10).map(|over| bars.place(over, 10, copy)).collect()
    }

    #[test]
    fn bars_trade_places_with_whole_runs_beside_them() {
        let (left, none) = (|to| Some(to), None);
        let expected = [
            left(0),
            left(0),
            left(1),
            none,
            none,
            Some(5),
            Some(5),
            Some(6),
            Some(7),
            Some(8),
        ];
        assert_eq!(places(false), expected);
    }

    #[test]
    fn a_copy_goes_anywhere_inside_the_song() {
        let expected = [
            Some(0),
            Some(0),
            Some(1),
            Some(2),
            None,
            Some(4),
            Some(5),
            Some(6),
            Some(7),
            Some(8),
        ];
        assert_eq!(places(true), expected);
    }

    #[test]
    fn bars_without_room_beside_them_stay() {
        // Three of four bars: no three others are left.
        let selection = Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(2),
            track: None,
        };
        let bars = BarDrag::new(selection, 0, Vec2::ZERO).unwrap();
        assert_eq!(bars.place(3, 4, false), None);
        assert_eq!(bars.place(3, 4, true), Some(1));
    }
}
