//! Zooming the score around the pointer: what is under it stays there.

use egui::{Pos2, Rect, Vec2};
use gscore_layout::{Layout, Point};

use crate::canvas::{self, Arrangement, POINTS_PER_SPACE};

/// How long a pinch may pause and how far the pointer may drift and still be the same gesture,
/// which keeps what it started on.
const PAUSE: f64 = 0.5;
const DRIFT: f32 = 6.0;

/// What a zoom holds in place.
#[derive(Debug, Clone)]
pub(super) struct ZoomAnchor {
    /// The place on the screen.
    pointer: Pos2,
    /// What is there, as a point of the layout.
    point: Point,
    /// Where the lines break anew at another zoom: the bar there, and how far below its
    /// line's top the pointer is.
    bar: Option<(gscore_model::MeasureIndex, f32)>,
    /// The width of the scroll area's content, and the room above the page.
    available: f32,
    above: f32,
    time: f64,
    /// The zoom changed and the view has not moved yet.
    pending: bool,
}

/// How the page lies in the scroll area.
#[derive(Debug, Clone, Copy)]
pub(super) struct PagePlace {
    pub(super) margin: f32,
    /// The room kept free below the page.
    pub(super) covered: f32,
    /// The scroll area on the screen.
    pub(super) view: Rect,
    pub(super) zoom: f32,
}

impl ZoomAnchor {
    /// The anchor for a zoom at `pointer`, where the layout has `point`: the one `before` while
    /// it is the same gesture. `reflows`: the lines break anew at another zoom.
    pub(super) fn at(
        before: Option<Self>,
        (pointer, time): (Pos2, f64),
        point: Point,
        (layout, reflows): (&Layout, bool),
        (available, above): (f32, f32),
    ) -> Self {
        if let Some(before) = before
            && time - before.time < PAUSE
            && before.pointer.distance(pointer) < DRIFT
        {
            return ZoomAnchor {
                available,
                above,
                time,
                pending: true,
                ..before
            };
        }
        ZoomAnchor {
            pointer,
            point,
            bar: reflows.then(|| bar_at(layout, point)).flatten(),
            available,
            above,
            time,
            pending: true,
        }
    }

    /// Where to scroll now that the zoom changed, once; `arrange` lays the pages out for a width.
    pub(super) fn scroll(
        &mut self,
        layout: &Layout,
        arrange: &dyn Fn(f32) -> Arrangement,
        place: PagePlace,
    ) -> Option<Vec2> {
        std::mem::take(&mut self.pending)
            .then(|| self.offset(layout, &arrange(self.available), place))
    }

    /// The scroll offset that has it under the pointer again.
    fn offset(&self, layout: &Layout, arrangement: &Arrangement, place: PagePlace) -> Vec2 {
        let point = self.bar.and_then(|(measure, below)| {
            let bar = layout.places.measure(measure)?;
            let system = layout.places.systems.get(bar.system)?;
            Some(Point::new(self.point.x, system.top + below))
        });
        let shown = arrangement.to_display(point.unwrap_or(self.point));
        let page = canvas::page_size(layout, arrangement, place.zoom);
        let content = Vec2::new(
            (page.x + 2.0 * place.margin).max(self.available),
            page.y + 2.0 * place.margin + self.above + place.covered,
        );
        let origin = Vec2::new((content.x - page.x) / 2.0, place.margin + self.above);
        let wanted =
            origin + shown * POINTS_PER_SPACE * place.zoom - (self.pointer - place.view.min);
        let most = (content - place.view.size()).max(Vec2::ZERO);
        wanted.clamp(Vec2::ZERO, most)
    }
}

/// The page's scroll area, scrolled to `offset` if there is one.
pub(super) fn scroll_area(offset: Option<Vec2>) -> egui::ScrollArea {
    let area = egui::ScrollArea::both();
    match offset {
        Some(offset) => area.scroll_offset(offset),
        None => area,
    }
}

/// The bar at `point`, or the nearest one on the nearest line, and how far below the line's top
/// the point is. `None` above the first line, where the title is.
fn bar_at(layout: &Layout, point: Point) -> Option<(gscore_model::MeasureIndex, f32)> {
    let places = &layout.places;
    let first = places.systems.first()?;
    if point.y < first.top - 6.0 {
        return None;
    }
    let (index, system) = places
        .systems
        .iter()
        .enumerate()
        .rev()
        .find(|(_, system)| system.top - 6.0 <= point.y)?;
    let beside =
        |bar: &gscore_layout::MeasurePlace| (bar.left - point.x).max(point.x - bar.right).max(0.0);
    let bar = places
        .measures
        .iter()
        .filter(|bar| bar.system == index)
        .min_by(|a, b| beside(a).total_cmp(&beside(b)))?;
    Some((bar.measure, point.y - system.top))
}

#[cfg(test)]
mod tests {
    use egui::vec2;
    use gscore_model::testing::{self, GUITAR_6};
    use gscore_model::{MeasureIndex, TrackIndex};

    use super::super::{Document, GuitarScoreApp};
    use crate::state::ScoreView;

    /// Zooming in and out over a bar in the middle of a long song leaves it under the pointer,
    /// in every view.
    #[test]
    fn the_bar_under_the_pointer_stays_there() {
        for view in ScoreView::ALL {
            let song = testing::song(&[GUITAR_6], 400).unwrap();
            let mut harness = egui_kittest::Harness::builder()
                .with_size(vec2(1200.0, 700.0))
                // As on a screen: one pinch, not several.
                .with_step_dt(1.0 / 60.0)
                .build_eframe(|cc| {
                    let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                    app.playback.use_test_player();
                    app.view.score_view = view;
                    app.view.multi_bar_rests = false;
                    app.push_tab(Document::new(
                        "zoom.gp".into(),
                        song.clone(),
                        gscore_session::FileFormat::Gp,
                    ));
                    app
                });
            harness.run_steps(3);
            let editor = harness.state_mut().document_mut().unwrap().editor_mut();
            editor.set_cursor(gscore_edit::Cursor {
                measure: MeasureIndex::new(200),
                ..gscore_edit::Cursor::start(TrackIndex::new(0))
            });
            harness.run();
            let place = |harness: &egui_kittest::Harness<'_, GuitarScoreApp>| {
                harness.state().tabs[0].cursor_on_screen.unwrap().center()
            };
            let pointer = place(&harness);
            harness.hover_at(pointer);
            harness.run();
            for factor in [1.1, 1.1, 1.1, 1.1, 0.9, 0.9, 0.9, 0.9, 0.9] {
                harness.event(egui::Event::Zoom(factor));
                harness.run_steps(3);
                let now = place(&harness);
                // The way the view scrolls; across it a page that fits stays in its middle.
                let across = matches!(
                    view,
                    ScoreView::PageHorizontal | ScoreView::ScreenHorizontal
                );
                let moved = if across {
                    now.x - pointer.x
                } else {
                    now.y - pointer.y
                };
                assert!(moved.abs() < 4.0, "{view:?}: {pointer} {now}");
            }
        }
    }
}
