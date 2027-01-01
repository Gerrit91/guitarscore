//! Bars carried with the mouse in the song grid: a section by its name, or the selected
//! bars. They hang on the pointer half transparent, over every track, where they were they
//! are faded, and where they would go is marked. Escape puts them back (egui ends the drag,
//! without a release of the button).

use egui::{Align2, Color32, FontId, Painter, Rect, Response, Stroke, pos2};

use super::{CELL_PADDING, GridView, MEASURE_WIDTH, ROW_HEIGHT};
use crate::app::bar_drag::{How, copies};
use crate::app::style;
use crate::document::GridData;
use crate::state::MeasureSelection;

/// What dropping the bars does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Drop {
    /// A section trades places with the one under the pointer (its first and last bar).
    Swap(Option<(usize, usize)>),
    /// The selected bars move so they start at bar `to`; `grab` is the bar they were
    /// grabbed at.
    Move { grab: usize, to: usize },
}

/// The bars being carried.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Carry {
    /// The first bar.
    pub(super) start: usize,
    /// How many bars.
    pub(super) count: usize,
    /// How far right of their left edge they were grabbed, in points.
    pub(super) grip: f32,
    /// What dropping them does.
    pub(super) drop: Drop,
}

/// The ruler and the matrix below it draw the same bars.
fn id() -> egui::Id {
    egui::Id::unique("song_grid_carry")
}

/// Whether bars are being carried: Escape then only puts them back.
pub(in crate::app) fn carrying(ctx: &egui::Context) -> bool {
    Carry::get(ctx).is_some()
}

/// Whether the drag of `response` ended with the button let go, not with Escape.
pub(in crate::app) fn let_go(response: &Response) -> bool {
    response.drag_stopped() && response.ctx.input(|input| input.pointer.any_released())
}

impl Carry {
    pub(super) fn get(ctx: &egui::Context) -> Option<Carry> {
        ctx.data(|data| data.get_temp(id()))
    }

    pub(super) fn store(self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.insert_temp(id(), self));
    }

    pub(super) fn clear(ctx: &egui::Context) {
        ctx.data_mut(|data| data.remove::<Carry>(id()));
    }

    /// The last bar.
    pub(super) fn end(&self) -> usize {
        self.start
            .saturating_add(self.count.max(1))
            .saturating_sub(1)
    }

    /// The bars `first` to `last` between `top` and `bottom`, the song starting at `left`.
    fn span(
        view: GridView,
        left: f32,
        (first, last): (usize, usize),
        (top, bottom): (f32, f32),
    ) -> Rect {
        let mw = MEASURE_WIDTH * view.zoom;
        Rect::from_min_max(
            pos2(left + first as f32 * mw, top),
            pos2(left + (last as f32 + 1.0) * mw, bottom),
        )
    }

    /// The bar a copy would be put in before, with Ctrl and Shift held: the bar line next to
    /// the pointer, for a section the next one where a section starts. The song starts at
    /// `left`.
    pub(super) fn gap_before(
        &self,
        ui: &egui::Ui,
        grid: &GridData,
        view: GridView,
        left: f32,
    ) -> Option<usize> {
        if How::now(ui.ctx()) != How::Insert {
            return None;
        }
        let pointer = ui.input(|input| input.pointer.latest_pos())?;
        let x = (pointer.x - left) / (MEASURE_WIDTH * view.zoom);
        let bars = view.measure_count;
        let starts = |bar: &usize| {
            matches!(self.drop, Drop::Move { .. })
                || *bar == bars
                || grid.sections.get(*bar).is_some_and(Option::is_some)
        };
        (0..=bars)
            .filter(starts)
            .min_by(|one, two| (*one as f32 - x).abs().total_cmp(&(*two as f32 - x).abs()))
    }

    /// Over them, the line between the two bars that make room for the ones moved, or for a
    /// copy before bar `insert`.
    fn gap(
        &self,
        painter: &Painter,
        view: GridView,
        left: f32,
        (top, bottom): (f32, f32),
        insert: Option<usize>,
    ) {
        let before = match (insert, self.drop) {
            (Some(before), _) => before,
            // A copy goes over other bars, not between them.
            (None, _) if copies(painter.ctx()) => return,
            (None, Drop::Swap(_)) => return,
            (None, Drop::Move { to, .. }) => match to.cmp(&self.start) {
                std::cmp::Ordering::Less => to,
                std::cmp::Ordering::Equal => return,
                std::cmp::Ordering::Greater => to.saturating_add(self.count),
            },
        };
        let x = left + before as f32 * MEASURE_WIDTH * view.zoom;
        let line = Stroke::new(3.0, view.selection_color);
        painter.vline(x, egui::Rangef::new(top, bottom), line);
    }

    /// Their place, faded unless a copy goes, and the bars they would trade places with or be
    /// copied over; returns where they hang now. The same in the ruler and over the tracks, from
    /// `heights.0` to `heights.1`.
    fn places(
        &self,
        ui: &egui::Ui,
        painter: &Painter,
        view: GridView,
        left: f32,
        heights: (f32, f32),
    ) -> Rect {
        let own = Self::span(view, left, (self.start, self.end()), heights);
        let back = style::tokens(ui).grid;
        let how = How::now(ui.ctx());
        let copy = how == How::Copy;
        if how == How::Swap {
            painter.rect_filled(own, 0.0, back.gamma_multiply(0.7));
        }
        let target = match self.drop {
            _ if how == How::Insert => None,
            Drop::Swap(target) => target,
            Drop::Move { to, .. } => {
                let last = to.saturating_add(self.count).saturating_sub(1);
                (copy && to != self.start).then_some((to, last))
            }
        };
        if let Some(target) = target {
            let area = Self::span(view, left, target, heights);
            painter.rect_filled(area, 0.0, view.selection_color.gamma_multiply(0.25));
            let edge = Stroke::new(1.5, view.selection_color);
            for x in [area.left() + 0.75, area.right() - 0.75] {
                painter.vline(x, area.y_range(), edge);
            }
        }
        let pointer = ui.input(|input| input.pointer.latest_pos());
        let x = pointer.map_or(own.left(), |pointer| pointer.x - self.grip);
        Rect::from_min_max(pos2(x, heights.0), pos2(x + own.width(), heights.1))
    }

    /// The bars in the tracks' rows of the matrix `rect`. `colors` are the tracks' colors, as their squares have them.
    pub(super) fn draw_rows(
        &self,
        ui: &egui::Ui,
        painter: &Painter,
        rect: Rect,
        grid: &GridData,
        view: GridView,
        colors: &[Color32],
    ) {
        let bottom = rect.top() + view.row_offset(colors.len());
        let own_left = rect.left() + self.start as f32 * MEASURE_WIDTH * view.zoom;
        let hang = self.places(ui, painter, view, rect.left(), (rect.top(), bottom));
        painter.rect_filled(hang, 0.0, style::tokens(ui).grid.gamma_multiply(0.72));
        painter.rect_filled(hang, 0.0, view.selection_color.gamma_multiply(0.15));
        let shown = ui.clip_rect();
        for (row, (cells, color)) in grid.cells.iter().zip(colors).enumerate() {
            // A copy takes only the track the bars are selected in.
            let only = view.shown_selection().and_then(|selection| selection.track);
            let only = only.filter(|_| copies(ui.ctx()) && matches!(self.drop, Drop::Move { .. }));
            if only.is_some_and(|only| only != row) {
                continue;
            }
            let top = rect.top() + view.row_offset(row);
            if top > shown.bottom() || top + ROW_HEIGHT < shown.top() {
                continue;
            }
            for measure in self.start..=self.end() {
                if !cells.get(measure).copied().unwrap_or(false) {
                    continue;
                }
                let bar = Self::span(
                    view,
                    rect.left(),
                    (measure, measure),
                    (top, top + ROW_HEIGHT),
                )
                .translate(egui::vec2(hang.left() - own_left, 0.0));
                painter.rect_filled(bar.shrink(CELL_PADDING), 0.0, color.gamma_multiply(0.75));
            }
        }
        let edge = Stroke::new(1.5, view.selection_color);
        for x in [hang.left() + 0.75, hang.right() - 0.75] {
            painter.vline(x, hang.y_range(), edge);
        }
        painter.hline(hang.x_range(), hang.bottom() - 0.75, edge);
        let insert = self.gap_before(ui, grid, view, rect.left());
        self.gap(painter, view, rect.left(), (rect.top(), bottom), insert);
    }

    /// Their part of the ruler `rect`, where the song starts at `left`: their section's name,
    /// or which bars they are.
    pub(super) fn draw_ruler(
        &self,
        ui: &egui::Ui,
        painter: &Painter,
        rect: Rect,
        left: f32,
        grid: &GridData,
        view: GridView,
    ) {
        let hang = self.places(ui, painter, view, left, (rect.top(), rect.bottom()));
        painter.rect_filled(hang, 0.0, style::tokens(ui).grid.gamma_multiply(0.8));
        painter.rect_filled(hang, 0.0, view.selection_color.gamma_multiply(0.3));
        let edge = Stroke::new(1.5, view.selection_color);
        for x in [hang.left() + 0.75, hang.right() - 0.75] {
            painter.vline(x, hang.y_range(), edge);
        }
        painter.hline(hang.x_range(), hang.top() + 0.75, edge);
        let insert = self.gap_before(ui, grid, view, left);
        self.gap(painter, view, left, (rect.top(), rect.bottom()), insert);
        let section = grid.sections.get(self.start).and_then(Option::as_ref);
        let name = match (self.drop, section) {
            (Drop::Swap(_), Some(section)) => section.title.clone(),
            _ if self.count == 1 => format!("Bar {}", self.start.saturating_add(1)),
            _ => format!(
                "Bars {}\u{2013}{}",
                self.start.saturating_add(1),
                self.end().saturating_add(1)
            ),
        };
        painter
            .with_clip_rect(hang.shrink(2.0).intersect(painter.clip_rect()))
            .text(
                pos2(hang.left() + 5.0, hang.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(11.0),
                style::tokens(ui).text,
            );
    }
}

/// What a click on a section does, on its name in the grid and in the Song tab's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum SectionClick {
    /// The cursor goes to its first bar.
    Go,
    /// These bars are selected, in every track.
    Select(MeasureSelection),
}

/// What the click on the section `start` to `end` in `response` does: as in the score, one
/// click goes there, a double click selects it, a triple click the whole song. With Shift the
/// selection grows to take the section in.
pub(in crate::app) fn section_click(
    response: &Response,
    (start, end): (usize, usize),
    measure_count: usize,
    selection: Option<MeasureSelection>,
) -> Option<SectionClick> {
    if !response.clicked() {
        return None;
    }
    let bars = |first, last| MeasureSelection::new(first).to(last);
    Some(if response.ctx.input(|input| input.modifiers.shift) {
        let mut grown = selection
            .unwrap_or_else(|| MeasureSelection::new(start))
            .extend_to(start)
            .extend_to(end);
        grown.track = None;
        SectionClick::Select(grown)
    } else if response.triple_clicked() {
        SectionClick::Select(bars(0, measure_count.saturating_sub(1)))
    } else if response.double_clicked() {
        SectionClick::Select(bars(start, end))
    } else {
        SectionClick::Go
    })
}

/// Whether `selection` has the whole section `start` to `end`, in every track.
pub(in crate::app) fn has_section(
    selection: Option<MeasureSelection>,
    (start, end): (usize, usize),
) -> bool {
    selection
        .is_some_and(|shown| shown.track.is_none() && shown.start() <= start && end <= shown.end())
}
