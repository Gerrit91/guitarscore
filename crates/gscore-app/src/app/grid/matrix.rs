//! The measure matrix of the song grid: the ruler with measure numbers, section markers,
//! repeats and alternative endings, and one row of squares per track. Clicking puts the
//! cursor on a bar's first beat; dragging selects measures; the playing measure is highlighted.

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Rect, Response, Sense, Stroke, pos2, vec2};

use crate::app::media::{ColorRow, MediaState, VideoLink};
use crate::app::media_strip::{ROW_WAVE, draw_span_peaks, wave_color};
use crate::app::page_menu;
use crate::app::style;
use crate::document::GridData;
use crate::state::MeasureSelection;

use super::super::page::SELECTION_ALPHA;
use super::MasterWave;
use gscore_model::TrackIndex;

use super::carry::{self, Carry, Drop, SectionClick};
use super::lane::{LaneKind, LaneOwner, Lanes, row_menu};
use super::rows::{TrackRow, color32};
use super::{CELL_PADDING, GridAction, GridView, MEASURE_WIDTH, ROW_HEIGHT, RULER_HEIGHT, mixer};
use crate::app::bar_drag::{BarDrop, How, copies, show_pointer};

/// The width of the lines between the grid's tiles.
const GRID_LINE_WIDTH: f32 = 1.0;

/// How strongly the playing measure is tinted in the score's playing cursor color.
const PLAYING_ALPHA: f32 = 0.25;

/// The measure ruler above the tracks: measure numbers with the repeats and alternative
/// endings, and the sections below them (the master row shows a linked recording). It stays at the top while the tracks scroll under it, and follows
/// the matrix sideways by `scroll_x`, and is as wide as the measures the matrix shows
/// (`width`, when known), so it ends where the matrix's vertical scroll bar starts. Returns how
/// far a wheel over it moves the matrix sideways: it has nothing to scroll up and down, so a
/// plain wheel does it as well.
#[allow(clippy::too_many_arguments)]
pub(super) fn ruler(
    ui: &mut egui::Ui,
    grid: &GridData,
    view: GridView,
    scroll_x: f32,
    width: Option<f32>,
    menu: BarMenu,
    actions: &mut Vec<GridAction>,
) -> f32 {
    let mw = MEASURE_WIDTH * view.zoom;
    // Never wider than the panel, and never as wide as the song: a ruler wider than the
    // window would widen the panel's contents, and the matrix below with them, past its
    // scroll bar.
    let available = ui.available_width();
    let width = width.map_or(available, |width| width.min(available));
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, RULER_HEIGHT), Sense::click_and_drag());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Measure ruler");
        node.set_role(egui::Role::Group);
    });
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 0.0, style::tokens(ui).grid);
    // The measures the strip shows: the matrix's sideways scroll decides where it starts.
    let left = rect.left() - scroll_x;
    let first = (scroll_x / mw).floor().max(0.0) as usize;
    let last = (((scroll_x + rect.width()) / mw).ceil() as usize).min(view.measure_count);
    let x_of = |measure: usize| left + measure as f32 * mw;
    let column = |measure: usize| {
        Rect::from_min_max(
            pos2(x_of(measure), rect.top()),
            pos2(x_of(measure) + mw, rect.bottom()),
        )
    };
    // The playing measure and the selection (in the score's color and shade), as in the
    // matrix below.
    if let Some(playing) = view.playing
        && playing >= first
        && playing < last
    {
        painter.rect_filled(
            column(playing),
            0.0,
            view.cursor_color.gamma_multiply(PLAYING_ALPHA),
        );
    }
    if let Some(selection) = view.shown_selection()
        && last > first
    {
        let start = selection.start().max(first);
        let end = selection.end().min(last.saturating_sub(1));
        for measure in start..=end {
            painter.rect_filled(
                column(measure),
                0.0,
                view.selection_color.gamma_multiply(SELECTION_ALPHA),
            );
        }
    }
    // The measure numbers, and the repeats on their line: a start sign before the number and an ending's number after it, an end
    // sign (and how often) at the right; what has no room is left out.
    let number_font = FontId::monospace(9.0);
    for measure in first..last {
        let repeat = grid.repeats.get(measure).copied().unwrap_or_default();
        let top = rect.top() + 2.0;
        // The repeat signs as in notation, small, on the bar's edges: a thick line and two
        // dots inside the bar.
        let sign = |edge: f32, inward: f32| {
            let (low, high) = (rect.top() + 1.0, rect.top() + NUMBERS_HEIGHT - 1.0);
            painter.line_segment(
                [
                    pos2(edge + inward * 1.5, low),
                    pos2(edge + inward * 1.5, high),
                ],
                Stroke::new(1.5, visuals.text_color()),
            );
            let middle = (low + high) / 2.0;
            for y in [middle - 2.5, middle + 2.5] {
                painter.circle_filled(pos2(edge + inward * 4.5, y), 1.0, visuals.text_color());
            }
        };
        let (column_left, column_right) = (x_of(measure), x_of(measure) + mw);
        let mut from = column_left + 2.0;
        let mut to = column_right - 2.0;
        if repeat.start {
            sign(column_left, 1.0);
            from += 6.0;
        }
        if let Some(times) = repeat.end_repeats {
            sign(column_right, -1.0);
            to -= 6.0;
            if times > 1 {
                let galley = painter.layout_no_wrap(
                    format!("\u{00d7}{times}"),
                    FontId::proportional(8.0),
                    visuals.weak_text_color(),
                );
                if to - galley.size().x >= from {
                    to -= galley.size().x;
                    painter.galley(pos2(to, top), galley, Color32::PLACEHOLDER);
                    to -= 2.0;
                }
            }
        }
        // The number and an ending (in the strong color, a little apart, so "9" and "2."
        // do not read "92."); when both do not fit, the ending wins (the bars around are
        // numbered).
        let galley =
            |text: String, color: Color32| painter.layout_no_wrap(text, number_font.clone(), color);
        let number = (measure % 4 == 0 || view.measure_count <= 64).then(|| {
            galley(
                measure.saturating_add(1).to_string(),
                visuals.weak_text_color(),
            )
        });
        let ending = (repeat.endings != 0)
            .then(|| galley(ending_label(repeat.endings), visuals.text_color()));
        let size =
            |part: &Option<Arc<egui::Galley>>| part.as_ref().map_or(0.0, |p| p.size().x + 3.0);
        let free = to - from + 3.0;
        let (number, ending) = if size(&number) + size(&ending) <= free {
            (number, ending)
        } else if size(&ending) <= free && ending.is_some() {
            (None, ending)
        } else if size(&number) <= free {
            (number, None)
        } else {
            (None, None)
        };
        for part in [number, ending].into_iter().flatten() {
            let advance = part.size().x + 3.0;
            painter.galley(pos2(from, top), part, Color32::PLACEHOLDER);
            from += advance;
        }
    }
    let band = Rect::from_min_max(pos2(rect.left(), rect.top() + NUMBERS_HEIGHT), rect.max);
    // One pixel between the numbers and the sections, whatever the display's scale.
    let pixel = ui.ctx().pixels_per_point().recip();
    let line = Rect::from_min_size(band.left_top(), vec2(band.width(), pixel));
    let ink = visuals.weak_text_color().gamma_multiply(0.35);
    painter.rect_filled(line, 0.0, ink);
    sections(ui, &painter, &response, band, left, grid, view, actions);
    // A click on the measure numbers (or a bar before the first section) puts the cursor on
    // the bar (in the cursor's track); shift-click selects whole bars across every track,
    // growing the selection (or from the cursor's bar).
    let at_section = |pointer: egui::Pos2| {
        pointer.y >= band.top()
            && measure_at(pointer.x - left, mw, view.measure_count)
                .and_then(|measure| section_span(grid, view.measure_count, measure))
                .is_some()
    };
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
        && !at_section(pointer)
        && let Some(measure) = measure_at(pointer.x - left, mw, view.measure_count)
    {
        if ui.input(|input| input.modifiers.shift) {
            let mut selection = view
                .selection
                .unwrap_or_else(|| MeasureSelection::new(view.cursor_measure))
                .extend_to(measure);
            selection.track = None;
            actions.push(GridAction::Select(selection));
        } else {
            actions.push(GridAction::Place {
                track: view.cursor_track,
                measure,
            });
        }
    }
    menu.show_on_ruler(&response, band, left, grid, view, actions);
    if let Some(carry) = Carry::get(ui.ctx()) {
        carry.draw_ruler(ui, &painter, rect, left, grid, view);
    }
    if !response.contains_pointer() {
        return 0.0;
    }
    let wheel = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta));
    // A trackpad moves both ways a little: the larger one is meant.
    let sideways = if wheel.x.abs() >= wheel.y.abs() {
        wheel.x
    } else {
        wheel.y
    };
    -sideways
}

/// The height of the ruler's measure numbers, above the sections' band.
const NUMBERS_HEIGHT: f32 = 12.0;

/// The measure `x` (from the first measure's left edge) falls in, if any.
fn measure_at(x: f32, mw: f32, measure_count: usize) -> Option<usize> {
    if x < 0.0 {
        return None;
    }
    let measure = (x / mw) as usize;
    (measure < measure_count).then_some(measure)
}

/// The sections in the ruler's lower `band`: each one's start marker (up through the bar
/// numbers), a line along its bars and its title. As in the score, a click goes there: to the
/// section's first bar; a double click selects its bars, in every track (as a click on the
/// track panel's section rows does), a triple click the whole song. Dragging a section onto
/// another swaps their bars.
#[allow(clippy::too_many_arguments)]
fn sections(
    ui: &egui::Ui,
    painter: &egui::Painter,
    response: &Response,
    band: Rect,
    left: f32,
    grid: &GridData,
    view: GridView,
    actions: &mut Vec<GridAction>,
) {
    let mw = MEASURE_WIDTH * view.zoom;
    let x_of = |measure: usize| left + measure as f32 * mw;
    let first = measure_at(band.left() - left, mw, view.measure_count).unwrap_or(0);
    let last = measure_at(band.right() - left, mw, view.measure_count)
        .map_or(view.measure_count, |measure| measure.saturating_add(1));

    // A section lasts until the next one starts (or the song ends), so it also covers
    // measures on screen when its own start has scrolled off the left edge: such a
    // half-visible section keeps its line there and shows its title at the edge.
    let starts: Vec<usize> = (0..view.measure_count)
        .filter(|&measure| grid.sections.get(measure).is_some_and(Option::is_some))
        .collect();
    for (index, &measure) in starts.iter().enumerate() {
        let Some(Some(section)) = grid.sections.get(measure) else {
            continue;
        };
        let next = starts
            .get(index.saturating_add(1))
            .copied()
            .unwrap_or(view.measure_count);
        if next <= first || measure >= last {
            continue;
        }
        let x = x_of(measure);
        let color = color32(section.color);
        let room = next.saturating_sub(measure) as f32 * mw;
        // The title may run into the empty area after the last measure; it stops at the
        // next section's marker.
        let end_x = if next >= view.measure_count {
            band.right()
        } else {
            x + room
        };
        let title_x = x.max(band.left());
        painter.line_segment(
            [
                pos2(x, band.top() - NUMBERS_HEIGHT),
                pos2(x, band.bottom() - 2.0),
            ],
            Stroke::new(2.0, color),
        );
        painter.line_segment(
            [
                pos2(x, band.bottom() - 2.0),
                pos2(x + room, band.bottom() - 2.0),
            ],
            Stroke::new(1.5, color),
        );
        if end_x - title_x >= mw {
            // Clip the title to the measures before the next section, so two markers
            // never write over each other.
            let clip = Rect::from_min_max(
                pos2(title_x + 3.0, band.top()),
                pos2(end_x - 2.0, band.bottom()),
            );
            painter.with_clip_rect(clip.intersect(band)).text(
                pos2(title_x + 4.0, band.center().y - 1.0),
                Align2::LEFT_CENTER,
                &section.title,
                FontId::proportional(10.0),
                color,
            );
        }
    }

    let at = response
        .interact_pointer_pos()
        .and_then(|pointer| measure_at(pointer.x - left, mw, view.measure_count));
    let in_band = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos())
        .is_some_and(|pointer| band.contains(pointer));
    let pressed_in_band = ui
        .input(|input| input.pointer.press_origin())
        .is_some_and(|origin| band.contains(origin));
    let section_at =
        |measure: usize| section_span(grid, view.measure_count, measure).map(|(start, _)| start);

    if in_band
        && response.clicked()
        && let Some(measure) = at
        && let Some((start, end)) = section_span(grid, view.measure_count, measure)
    {
        let (track, measure) = (view.cursor_track, start);
        let span = (start, end);
        match carry::section_click(response, span, view.measure_count, view.selection) {
            Some(SectionClick::Select(selection)) => {
                actions.push(GridAction::Select(selection));
                actions.push(GridAction::MoveCursor { track, measure });
            }
            Some(SectionClick::Go) => actions.push(GridAction::Place { track, measure }),
            None => {}
        }
    }
    let hovered = response
        .hover_pos()
        .filter(|pointer| band.contains(*pointer))
        .and_then(|pointer| measure_at(pointer.x - left, mw, view.measure_count));
    if !response.dragged() && hovered.and_then(section_at).is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        response.clone().on_hover_text(
            "Click to go to the section\nDouble-click to select it (every track), triple-click \
             for the whole song\nDrag it onto another section to swap their bars, with Ctrl to \
             copy it there, with Ctrl+Shift to insert a copy",
        );
    }
    // The drag may start only after the pointer has left the section's name, so the
    // section is the one under the press, not under the pointer now.
    let pressed_at = ui
        .input(|input| input.pointer.press_origin())
        .and_then(|origin| measure_at(origin.x - left, mw, view.measure_count));
    let span = |measure: usize| section_span(grid, view.measure_count, measure);
    if pressed_in_band
        && response.drag_started()
        && let Some((start, end)) = pressed_at.and_then(span)
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        // Only the section being dragged is marked: the selection goes.
        actions.push(GridAction::ClearSelection);
        Carry {
            start,
            count: end.saturating_sub(start).saturating_add(1),
            grip: origin.x - x_of(start),
            drop: Drop::Swap(None),
        }
        .store(ui.ctx());
    }
    let Some(mut carried) = Carry::get(ui.ctx()) else {
        return;
    };
    if !matches!(carried.drop, Drop::Swap(_)) {
        return;
    }
    let target = at
        .and_then(span)
        .filter(|(start, _)| *start != carried.start);
    if response.dragged() {
        carried.drop = Drop::Swap(target);
        carried.store(ui.ctx());
        show_pointer(ui, false);
    } else {
        let gap = carried.gap_before(ui, grid, view, left);
        if carry::let_go(response)
            && let Some(at) = gap
        {
            actions.push(GridAction::InsertSections {
                first: carried.start,
                last: carried.end(),
                at,
            });
        } else if carry::let_go(response)
            && let Some((to, _)) = target
        {
            let from = carried.start;
            actions.push(if copies(ui.ctx()) {
                GridAction::CopySections {
                    first: from,
                    last: carried.end(),
                    to,
                }
            } else {
                GridAction::SwapSections { from, to }
            });
        }
        Carry::clear(ui.ctx());
    }
}

/// The measure matrix: one row of squares per track and the master row's line. The ruler
/// above it is drawn by [`ruler`], which stays while these rows scroll.
#[allow(clippy::too_many_arguments)]
pub(super) fn matrix(
    ui: &mut egui::Ui,
    wave: Option<&MasterWave>,
    media: Option<&MediaState>,
    rows: &[TrackRow],
    lanes: &Lanes,
    grid: &GridData,
    view: GridView,
    menu: BarMenu,
    actions: &mut Vec<GridAction>,
) {
    let mw = MEASURE_WIDTH * view.zoom;
    let width = view.measure_count as f32 * mw;
    let total = super::row_count(rows, media);
    // One row more than the tracks and the media: the master row's line, so the matrix
    // ends where the track column does.
    let height = view.height();
    let available = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.max(available), height), Sense::click_and_drag());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label("Song grid");
        node.set_role(egui::Role::Group);
    });
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 0.0, style::tokens(ui).grid);

    // Paint only the measures and rows the scroll area shows.
    let shown = ui.clip_rect().intersect(rect);
    let in_sight = |row: &usize| {
        let top = rect.top() + view.row_offset(*row);
        top + ROW_HEIGHT > shown.top() && top < shown.bottom()
    };
    let first_row = (0..rows.len()).find(in_sight).unwrap_or(rows.len());
    let last_row = (first_row..rows.len())
        .rev()
        .find(in_sight)
        .map_or(first_row, |row| row.saturating_add(1));
    let first_measure = ((shown.left() - rect.left()) / mw).floor().max(0.0) as usize;
    let last_measure =
        (((shown.right() - rect.left()) / mw).ceil() as usize).min(view.measure_count);

    // The playing measure, behind the squares.
    if let Some(playing) = view.playing
        && playing >= first_measure
        && playing < last_measure
    {
        let column = measure_rect(rect, playing, view.zoom);
        painter.rect_filled(column, 0.0, view.cursor_color.gamma_multiply(PLAYING_ALPHA));
    }

    // Row stripes (a setting) and the squares of the bars with notes.
    for row in first_row..last_row {
        let Some(cells) = grid.cells.get(row) else {
            continue;
        };
        let row_rect = row_rect(rect, view, row);
        if view.stripes && row % 2 == 1 {
            painter.rect_filled(row_rect, 0.0, style::tokens(ui).grid_stripe);
        }
        for measure_index in first_measure..last_measure {
            if !cells.get(measure_index).copied().unwrap_or(false) {
                continue;
            }
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + measure_index as f32 * mw + CELL_PADDING,
                    row_rect.top() + CELL_PADDING,
                ),
                vec2(mw - 2.0 * CELL_PADDING, ROW_HEIGHT - 2.0 * CELL_PADDING),
            );
            let color = rows.get(row).map_or(visuals.text_color(), |track| {
                mixer::sounding_color(color32(track.color), track.audible)
            });
            painter.rect_filled(cell, 0.0, color);
        }
    }

    // What changes in a track whose lane is hidden.
    let hidden = || lanes.hidden.iter().filter(|lane| lane.varies());
    for lane in hidden() {
        super::lane::draw_hidden(
            ui,
            row_rect(rect, view, view.lane_row(lane.open)),
            lane,
            view,
        );
    }

    // The media rows' backgrounds follow the stripes setting too.
    if view.stripes {
        for row in rows.len()..total {
            if row % 2 == 1 {
                let row_rect = row_rect(rect, view, row);
                painter.rect_filled(row_rect, 0.0, style::tokens(ui).grid_stripe);
            }
        }
    }

    // The tile lines, over the squares so the bars with notes are tiles too: one dark
    // line between every two bars and every two rows, as in Guitar Pro. The media rows are
    // tiled as well; the master row below them is not.
    let line = Stroke::new(GRID_LINE_WIDTH, style::tokens(ui).grid_line);
    let rows_bottom = rect.top() + view.row_offset(total);
    // Over the shape of the master's hidden automation too.
    let lines_bottom = if hidden().any(|lane| lane.open.track().is_none()) {
        rows_bottom + ROW_HEIGHT
    } else {
        rows_bottom
    };
    for measure in first_measure..=last_measure {
        let x = rect.left() + measure as f32 * mw;
        painter.line_segment([pos2(x, rect.top()), pos2(x, lines_bottom)], line);
    }
    let (left, right) = (
        rect.left() + first_measure as f32 * mw,
        rect.left() + last_measure as f32 * mw,
    );
    for row in first_row.min(total)..=total {
        let y = rect.top() + view.row_offset(row);
        painter.line_segment([pos2(left, y), pos2(right, y)], line);
    }

    // The cursor's bar, outlined in its track's row: over the squares and the measure
    // lines, so a bar with notes (a filled square) shows it as well as an empty one. A
    // selection is marked on its own (the cursor sits at its first bar).
    if view.shown_selection().is_none()
        && view.cursor_track < last_row
        && view.cursor_track >= first_row
        && view.cursor_measure < view.measure_count
    {
        let top = rect.top() + view.row_offset(view.cursor_track);
        let measure = Rect::from_min_max(
            pos2(rect.left() + view.cursor_measure as f32 * mw, top),
            pos2(
                rect.left() + (view.cursor_measure as f32 + 1.0) * mw,
                top + ROW_HEIGHT,
            ),
        );
        painter.rect_stroke(
            measure,
            0.0,
            Stroke::new(1.5, visuals.selection.bg_fill),
            egui::StrokeKind::Inside,
        );
    }

    // The selection, over the squares so it shows on the colored ones too: the score's
    // color and shade, and an outline around the selected bars (of one track's row, or of
    // every row).
    if let Some(selection) = view.shown_selection()
        && selection.start() < last_measure
        && selection.end() >= first_measure
    {
        let rows_top = rect.top();
        let span = match selection.track {
            Some(track) if track < rows.len() => Some((
                rows_top + view.row_offset(track),
                rows_top + view.row_offset(track) + ROW_HEIGHT,
            )),
            Some(_) => None,
            None => Some((rows_top, rows_top + view.row_offset(rows.len()))),
        };
        if let Some((top, bottom)) = span {
            let area = Rect::from_min_max(
                pos2(rect.left() + selection.start() as f32 * mw, top),
                pos2(rect.left() + (selection.end() as f32 + 1.0) * mw, bottom),
            );
            painter.rect_filled(
                area,
                0.0,
                view.selection_color.gamma_multiply(SELECTION_ALPHA),
            );
            painter.rect_stroke(
                area,
                0.0,
                Stroke::new(1.5, view.selection_color),
                egui::StrokeKind::Inside,
            );
        }
    }

    // The recording in the Audio row, and the video's offset in the Video row, below the
    // tracks (and before the master row).
    let mut media_row = rows.len();
    if let Some(media) = media {
        if media.source.is_some() {
            let audio = row_rect(rect, view, media_row);
            if let Some(wave) = wave {
                media_wave(
                    &painter,
                    audio,
                    shown,
                    wave,
                    wave_color(view.colors.get(ColorRow::Audio), ROW_WAVE),
                    mw,
                    (first_measure, last_measure),
                    ui,
                );
            }
            media_row = media_row.saturating_add(1);
        }
        if let Some(video) = media.active_video() {
            let video_row = row_rect(rect, view, media_row);
            if let Some(own) = view.colors.get(ColorRow::Video) {
                let band = video_row.shrink2(vec2(0.0, 2.0));
                painter.rect_filled(band, 2.0, color32(own).gamma_multiply(0.3));
            }
            video_position(&painter, video_row, video, ui);
        }
    }

    let cell = pointer_cell(&response, rect, view, rows.len());
    if let Some((track, measure)) = cell
        && !carry::carrying(ui.ctx())
    {
        let text = format!(
            "Track {}: {} — measure {}",
            track.saturating_add(1),
            rows.get(track).map_or("", |row| row.name.as_str()),
            measure.saturating_add(1)
        );
        response.clone().on_hover_text(text);
    }
    handle_matrix_clicks(ui, &response, rect, grid, view, cell, rows.len(), actions);
    menu.show(ui, &response, rect, rows, lanes, view, actions);
    for lane in &lanes.open {
        let strip = Rect::from_min_size(
            pos2(rect.left(), rect.top() + view.lane_offset(lane.open)),
            vec2(rect.width(), view.lane_height(lane.open)),
        );
        let row = lane.open.track().and_then(|track| rows.get(track));
        super::lane::draw(ui, strip, lane, row, view, actions);
    }
    // Bars carried with the mouse, over everything else: all tracks' bars move.
    if let Some(carry) = Carry::get(ui.ctx()) {
        let color = |row: &TrackRow| mixer::sounding_color(color32(row.color), row.audible);
        let colors: Vec<Color32> = rows.iter().map(color).collect();
        carry.draw_rows(ui, &painter, rect, grid, view, &colors);
    }
}

/// What the right-click menu of the bars acts on.
#[derive(Clone, Copy)]
pub(in crate::app) struct BarMenu<'a> {
    pub(in crate::app) document: &'a crate::document::Document,
    pub(in crate::app) keymap: &'a gscore_edit::Keymap,
    /// The tracks the score shows.
    pub(in crate::app) shown: &'a [usize],
}

impl BarMenu<'_> {
    /// The menu of the bar or section right-clicked in the ruler, for every track. A section
    /// is selected first, and the cursor goes to a bar, unless it is a selected one.
    fn show_on_ruler(
        self,
        response: &Response,
        band: Rect,
        left: f32,
        grid: &GridData,
        view: GridView,
        actions: &mut Vec<GridAction>,
    ) {
        if response.secondary_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(measure) = measure_at(
                pointer.x - left,
                MEASURE_WIDTH * view.zoom,
                view.measure_count,
            )
            && !view
                .selection
                .is_some_and(|selection| selection.contains(measure))
        {
            let track = view.cursor_track;
            let section =
                section_span(grid, view.measure_count, measure).filter(|_| pointer.y >= band.top());
            if let Some((start, end)) = section {
                let bars = MeasureSelection::new(start).to(end);
                actions.push(GridAction::Select(bars));
                let measure = start;
                actions.push(GridAction::MoveCursor { track, measure });
            } else {
                if view.selection.is_some() {
                    actions.push(GridAction::ClearSelection);
                }
                actions.push(GridAction::MoveCursor { track, measure });
            }
        }
        response.context_menu(|ui| {
            let one = view.selection.is_none();
            let bar = one.then(|| MeasureSelection::new(view.cursor_measure));
            let choices = self.entries(ui, bar, false);
            if !choices.is_empty() {
                actions.push(GridAction::Menu(choices));
            }
        });
    }

    /// The entries about bars (`bar`: the one meant when none is selected), and with `track`
    /// those about the track; returns what was chosen.
    pub(in crate::app) fn entries(
        self,
        ui: &mut egui::Ui,
        bar: Option<MeasureSelection>,
        track: bool,
    ) -> Vec<page_menu::MenuChoice> {
        let mut choices = Vec::new();
        page_menu::with_target(self.document, self.shown, |target| {
            page_menu::grid_menu(ui, target, bar, track, self.keymap, &mut choices);
        });
        choices
    }

    /// The menu of the bar right-clicked. The cursor goes there first, unless the bar is one
    /// of the selected ones. The master's row has only its automation, as on its name, and
    /// the audio and video rows only what opens and closes all lanes.
    #[allow(clippy::too_many_arguments)]
    fn show(
        self,
        ui: &egui::Ui,
        response: &Response,
        rect: Rect,
        rows: &[TrackRow],
        lanes: &Lanes,
        view: GridView,
        actions: &mut Vec<GridAction>,
    ) {
        let id = ui.scope_id().with("bar_menu_row");
        if response.secondary_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(row) = view.row_at(pointer.y - rect.top())
        {
            ui.ctx().data_mut(|data| data.insert_temp(id, row));
            let measure = ((pointer.x - rect.left()) / (MEASURE_WIDTH * view.zoom)) as usize;
            let selected = view.selection.is_some_and(|selection| {
                selection.contains(measure) && selection.track.is_none_or(|track| track == row)
            });
            if row < rows.len() && !selected && measure < view.measure_count {
                if view.selection.is_some() {
                    actions.push(GridAction::ClearSelection);
                }
                let track = row;
                actions.push(GridAction::MoveCursor { track, measure });
            }
        }
        let row: usize = ui.ctx().data(|data| data.get_temp(id)).unwrap_or_default();
        if let Some(track) = rows.get(row) {
            response.context_menu(|ui| {
                let one = view.selection.is_none();
                let bar = one.then(|| MeasureSelection::on(row, view.cursor_measure));
                let choices = self.entries(ui, bar, true);
                if !choices.is_empty() {
                    actions.push(GridAction::Menu(choices));
                }
                ui.separator();
                let owner = LaneOwner::Track(row);
                row_menu(ui, owner, &LaneKind::TRACK, &track.changes, view, actions);
            });
        } else if row == view.master_row {
            response.context_menu(|ui| {
                let changes = lanes.master_changes();
                let owner = LaneOwner::Master;
                row_menu(ui, owner, &LaneKind::MASTER, &changes, view, actions);
            });
        } else if row < view.master_row {
            super::lane::media_menu(response, view, actions);
        }
    }
}

/// Dragging the bar selection (pressed on one of its bars) moves those bars, in every
/// track, by as many bars as the pointer moves; dropping it there moves them. Returns
/// whether such a drag is going on (then the drag selects nothing).
#[allow(clippy::too_many_arguments)]
fn drag_selected_bars(
    ui: &egui::Ui,
    response: &Response,
    rect: Rect,
    grid: &GridData,
    view: GridView,
    track_count: usize,
    at: Option<usize>,
    at_x: &dyn Fn(f32) -> Option<usize>,
    actions: &mut Vec<GridAction>,
) -> bool {
    let on_selection = |pos: egui::Pos2| {
        let Some(selection) = view.shown_selection() else {
            return false;
        };
        cell_at(pos, rect, view, track_count).is_some_and(|(track, measure)| {
            (selection.start()..=selection.end()).contains(&measure)
                && selection.track.is_none_or(|selected| selected == track)
        })
    };
    if response.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        && on_selection(origin)
        && let Some(selection) = view.shown_selection()
        && let Some(grab) = at_x(origin.x)
    {
        let start = selection.start();
        Carry {
            start,
            count: selection.end().saturating_sub(start).saturating_add(1),
            grip: origin.x - rect.left() - start as f32 * MEASURE_WIDTH * view.zoom,
            drop: Drop::Move { grab, to: start },
        }
        .store(ui.ctx());
    }
    let moved = Carry::get(ui.ctx()).and_then(|carry| match carry.drop {
        Drop::Move { grab, to } => Some((carry, grab, to)),
        Drop::Swap(_) => None,
    });
    let Some((mut carry, grab, to)) = moved else {
        if !response.dragged() && response.hover_pos().is_some_and(on_selection) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            response.clone().on_hover_text(
                "Drag the selected bars to move them (in every track)\nWith Ctrl, a copy of \
                     what is selected goes over the bars there\nWith Ctrl+Shift, it goes \
                     in between",
            );
        }
        return false;
    };
    if response.dragged() {
        if let Some(measure) = at {
            let last_start = view.measure_count.saturating_sub(carry.count);
            // Left of where it was grabbed: as far as the song's first bar.
            let to = if measure < grab {
                carry.start.saturating_sub(grab.saturating_sub(measure))
            } else {
                let right = measure.saturating_sub(grab);
                carry.start.saturating_add(right).min(last_start)
            };
            carry.drop = Drop::Move { grab, to };
            carry.store(ui.ctx());
        }
        show_pointer(ui, false);
        return true;
    }
    let gap = carry.gap_before(ui, grid, view, rect.left());
    if carry::let_go(response) && (to != carry.start || gap.is_some()) {
        let (from, count) = (carry.start, carry.count);
        actions.push(if copies(ui.ctx()) {
            let track = view.shown_selection().and_then(|selection| selection.track);
            GridAction::DropBars(BarDrop {
                from,
                count,
                to: gap.unwrap_or(to),
                track: track.map(TrackIndex::new),
                how: How::now(ui.ctx()),
            })
        } else {
            GridAction::MoveBars { from, count, to }
        });
    }
    Carry::clear(ui.ctx());
    true
}

/// The section whose bars include `measure`: the bar its name starts at and the bar before
/// the next section (or the song's last bar). `None` before the first section.
fn section_span(grid: &GridData, measure_count: usize, measure: usize) -> Option<(usize, usize)> {
    if measure >= measure_count {
        return None;
    }
    let start = (0..=measure)
        .rev()
        .find(|index| grid.sections.get(*index).is_some_and(Option::is_some))?;
    let end = (measure.saturating_add(1)..measure_count)
        .find(|index| grid.sections.get(*index).is_some_and(Option::is_some))
        .map_or(measure_count.saturating_sub(1), |next| {
            next.saturating_sub(1)
        });
    Some((start, end))
}

/// "1." or "1, 2." for a bit set of alternative endings.
fn ending_label(bits: u8) -> String {
    let labels: Vec<String> = (0..8_u8)
        .filter(|bit| bits & (1 << bit) != 0)
        .map(|bit| format!("{}.", bit.saturating_add(1)))
        .collect();
    labels.join(", ")
}

/// The rectangle of `row` in the matrix.
fn row_rect(rect: Rect, view: GridView, row: usize) -> Rect {
    Rect::from_min_size(
        pos2(rect.left(), rect.top() + view.row_offset(row)),
        vec2(rect.width(), ROW_HEIGHT),
    )
}

/// The recording in its own row (`media`): every shown bar's first pass squeezed into
/// its column, the tracks' dividers between bars and the position (the playhead, or stopped the
/// cursor) as a white line. The sync points are in the sync strip only.
#[allow(clippy::too_many_arguments)]
fn media_wave(
    painter: &egui::Painter,
    media: Rect,
    shown: Rect,
    wave: &MasterWave,
    color: Color32,
    mw: f32,
    (first, last): (usize, usize),
    ui: &egui::Ui,
) {
    let tokens = style::tokens(ui);
    let x_of = |measure: usize, share: f32| media.left() + (measure as f32 + share) * mw;
    for measure in first..last {
        let column = Rect::from_min_max(
            pos2(x_of(measure, 0.0), media.top() + 1.0),
            pos2(x_of(measure, 1.0), media.bottom() - 1.0),
        );
        if let Some(Some(span)) = wave.bars.get(measure) {
            draw_span_peaks(painter, column, shown, &wave.recording, *span, color);
        }
    }
    // As between the tracks' squares.
    let line = Stroke::new(GRID_LINE_WIDTH, tokens.grid_line);
    for measure in first..=last {
        let x = x_of(measure, 0.0);
        painter.line_segment([pos2(x, media.top()), pos2(x, media.bottom())], line);
    }
    if let Some((measure, share)) = wave.position
        && (first..last).contains(&measure)
    {
        let x = x_of(measure, share);
        painter.line_segment(
            [pos2(x, media.top()), pos2(x, media.bottom())],
            Stroke::new(2.0, tokens.text),
        );
    }
}

/// The video's row: its offset from the recording, and its time where the score's position
/// puts it when a recording is loaded. No waveform: the video's samples are not ours.
fn video_position(painter: &egui::Painter, row: Rect, video: &VideoLink, ui: &egui::Ui) {
    let tokens = style::tokens(ui);
    let offset = format!(
        "offset {}{}",
        if video.offset_micros < 0 { "−" } else { "+" },
        short_time(video.offset_micros.unsigned_abs())
    );
    let title = video.title.trim();
    let text = if title.is_empty() {
        format!("Video  ·  {offset}")
    } else {
        format!("{title}  ·  {offset}")
    };
    painter.with_clip_rect(row).text(
        pos2(row.left() + 6.0, row.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(10.0),
        tokens.text_weak,
    );
}

/// `micros` as `M:SS.mmm` (or `H:MM:SS.mmm`), for a row's short label.
fn short_time(micros: u64) -> String {
    let total = micros / 1_000_000;
    let millis = (micros % 1_000_000) / 1_000;
    let seconds = total % 60;
    let minutes = (total / 60) % 60;
    let hours = total / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{millis:03}")
    } else {
        format!("{minutes}:{seconds:02}.{millis:03}")
    }
}

/// The column rectangle of `measure`.
fn measure_rect(rect: Rect, measure: usize, zoom: f32) -> Rect {
    let mw = MEASURE_WIDTH * zoom;
    Rect::from_min_max(
        pos2(rect.left() + measure as f32 * mw, rect.top()),
        pos2(rect.left() + (measure as f32 + 1.0) * mw, rect.bottom()),
    )
}

/// Which track and measure the pointer is over.
fn pointer_cell(
    response: &Response,
    rect: Rect,
    view: GridView,
    track_count: usize,
) -> Option<(usize, usize)> {
    let pointer = response
        .hover_pos()
        .or_else(|| response.interact_pointer_pos())?;
    cell_at(pointer, rect, view, track_count)
}

/// The track and measure at `pos`, if it is on one of the matrix's squares.
fn cell_at(
    pos: egui::Pos2,
    rect: Rect,
    view: GridView,
    track_count: usize,
) -> Option<(usize, usize)> {
    if !rect.contains(pos) {
        return None;
    }
    let track = view.row_at(pos.y - rect.top())?;
    let measure = ((pos.x - rect.left()) / (MEASURE_WIDTH * view.zoom)) as usize;
    (track < track_count && measure < view.measure_count).then_some((track, measure))
}

/// Click puts the cursor on the bar's first beat, a double click selects the bar in every
/// track, a triple click the track's row; drag selects measures, shift-click extends the
/// selection.
#[allow(clippy::too_many_arguments)]
fn handle_matrix_clicks(
    ui: &egui::Ui,
    response: &Response,
    rect: Rect,
    grid: &GridData,
    view: GridView,
    cell: Option<(usize, usize)>,
    track_count: usize,
    actions: &mut Vec<GridAction>,
) {
    // The measure under the pointer even when the drag has left the matrix vertically
    // (onto another row or the ruler): only x decides the bar.
    let mw = MEASURE_WIDTH * view.zoom;
    let at_x = |x: f32| {
        let x = x - rect.left();
        if x < 0.0 {
            return None;
        }
        let measure = (x / mw) as usize;
        (measure < view.measure_count).then_some(measure)
    };
    let at = response
        .interact_pointer_pos()
        .and_then(|pointer| at_x(pointer.x));
    // The rows under the tracks (audio, video, master) belong to no track: a click puts the
    // cursor on the bar in its own track, and bars are not selected there.
    let master_top = rect.top() + view.row_offset(track_count);
    let pressed_in_master = ui
        .input(|input| input.pointer.press_origin())
        .is_some_and(|origin| origin.y >= master_top && rect.contains(origin));

    if pressed_in_master {
        return;
    }
    if drag_selected_bars(
        ui,
        response,
        rect,
        grid,
        view,
        track_count,
        at,
        &at_x,
        actions,
    ) {
        return;
    }
    // A drag starts once the pointer has moved a little: at the bar and row it was
    // pressed on, which may be the one before the pointer by now.
    let pressed = ui
        .input(|input| input.pointer.press_origin())
        .filter(|_| response.drag_started());
    let started = pressed.and_then(|origin| {
        let measure = at_x(origin.x)?;
        let cell = cell_at(origin, rect, view, track_count);
        Some((measure, cell.map(|(track, _)| track)))
    });
    if let Some((measure, track)) = started {
        let selection = match track {
            Some(track) => MeasureSelection::on(track, measure),
            None => MeasureSelection::new(measure),
        };
        actions.push(GridAction::Select(selection));
        if let Some(track) = track {
            actions.push(GridAction::MoveCursor { track, measure });
        }
    }
    if response.dragged()
        && let Some(measure) = at
    {
        // From the bar the drag started on: in its first frame the one just pressed (the
        // view does not show that selection yet), later the selection's own anchor.
        let (anchor, start_track) = match started {
            Some((anchor, track)) => (anchor, track),
            None => (
                view.selection.map_or(measure, |selection| selection.anchor),
                Some(view.cursor_track),
            ),
        };
        // Within the row the drag started in: that one track. Anywhere else: every track.
        let track = match cell {
            Some((track, _)) if Some(track) == start_track => Some(track),
            _ => None,
        };
        actions.push(GridAction::Select(MeasureSelection {
            anchor,
            focus: measure,
            track,
        }));
    }
    if response.clicked()
        && let Some(measure) = at
    {
        if ui.input(|input| input.modifiers.shift) {
            // Shift-click grows the selection to take in this bar (whichever end is
            // nearer it), or else selects from the cursor's bar to this one. A click in
            // another track's row than a one-track selection's takes in every track, as
            // Shift+Up/Down do.
            let selection = match (view.selection, cell) {
                (Some(selection), cell) => {
                    let mut grown = selection.extend_to(measure);
                    if selection.track.is_some() && cell.map(|(track, _)| track) != selection.track
                    {
                        grown.track = None;
                    }
                    grown
                }
                // From the cursor's tile: in its row that track, in another row every
                // track (the cursor's bar and this one, in all of them).
                (None, Some((track, _))) if track == view.cursor_track => {
                    MeasureSelection::on(track, view.cursor_measure).to(measure)
                }
                (None, _) => MeasureSelection::new(view.cursor_measure).to(measure),
            };
            actions.push(GridAction::Select(selection));
        } else if let Some((track, measure)) = cell
            && (response.double_clicked() || response.triple_clicked())
        {
            // Twice: the bar in every track; three times: the track's whole row.
            let selection = if response.triple_clicked() {
                MeasureSelection::on(track, 0).to(view.measure_count.saturating_sub(1))
            } else {
                MeasureSelection::new(measure)
            };
            actions.push(GridAction::Select(selection));
            actions.push(GridAction::MoveCursor { track, measure });
        } else if let Some((track, measure)) = cell {
            // A plain click only places the cursor on the bar's first beat.
            actions.push(GridAction::Place { track, measure });
        } else if let Some(pointer) = response.interact_pointer_pos()
            && view.row_at(pointer.y - rect.top()).is_some()
        {
            let track = view.cursor_track;
            actions.push(GridAction::Place { track, measure });
        }
    }
}
