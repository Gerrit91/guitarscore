//! Guitar Pro's design mode on the page: a dashed guide with a drag handle for every beat
//! column and every barline, and the buttons that make a line hold more or fewer bars.
//!
//! The mode edits layout only: a barline drag sets a bar's width (`set_measure_scale`), a
//! column drag sets a beat's offset (`set_beat_spacing`), and a letter, text, dynamic, chord
//! diagram, slur or line is dragged to a place of its own (`move_mark`), a slur's and a line's
//! ends on their own too. All are ordinary commands, so the
//! whole drag is one undo step and a recovery snapshot holds it like any other edit.
//!
//! What was clicked or dragged last is selected, and the arrow keys move it by a point.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use gscore_edit::{Command, MarkMove};
use gscore_layout::{ColorToken, MarkEnd, MeasurePlace, MovableMark, Places, Point, Theme};
use gscore_model::{
    BeatMark, BeatPosition, DESIGN_SCALE_RANGE, LineScope, MarkKind, MeasureIndex, Song,
    StaffIndex, TabRhythm, TrackIndex,
};

use crate::canvas::POINTS_PER_SPACE;

/// How far above a system's top line the handles sit, in staff spaces.
const HANDLE_RISE: f32 = 1.6;
/// The snap distance of the alignment guide, in points.
const SNAP: f32 = 8.0;
/// The color of everything changed by hand: a mark's frame, a beat's and a barline's handle.
/// What stands where the layout puts it is in the theme's blue.
pub(super) const CHANGED: Color32 = Color32::from_rgb(232, 130, 20);

/// The menu entry and the tooltip of what was moved by hand.
const RESET_PLACE: &str = "Reset to its usual place";
const PUT_BACK_HINT: &str = "Double-click or right-click to put it back";

/// How far an arrow key moves the selected mark, with Ctrl and with Shift, in points on the
/// screen.
const NUDGE: f32 = 1.0;
const CTRL_NUDGE: f32 = 5.0;
const LONG_NUDGE: f32 = 10.0;
/// The seconds between two arrow keys that are still one undo step.
const NUDGE_PAUSE: f64 = 1.0;

/// What the design mode keeps between frames: the drag in progress, and what the arrow keys
/// move.
#[derive(Debug, Default)]
pub(super) struct DesignState {
    drag: Option<Drag>,
    mark: Option<MarkDrag>,
    selected: Option<Selected>,
    /// How far the arrow keys pressed since the last frame move it, in points.
    nudge: Vec2,
    /// When they last moved it.
    nudged: Option<f64>,
}

/// What the arrow keys move: what was clicked or dragged last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selected {
    /// A mark, or one end of a slur or a line.
    Mark(BeatPosition, BeatMark, Option<MarkEnd>),
    /// A beat column or a barline; it only moves sideways.
    Handle(Handle),
}

/// A mark being dragged.
#[derive(Debug)]
struct MarkDrag {
    at: BeatPosition,
    mark: BeatMark,
    /// The end of the slur or line being dragged; `None` for the whole mark.
    end: Option<MarkEnd>,
    /// The left end of its lower side, or that end, when the drag started, in staff spaces.
    from: Vec2,
    /// As [`Drag::sent`].
    sent: bool,
}

impl DesignState {
    /// Whether a drag is in progress (the page must not select beats then).
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some() || self.mark.is_some()
    }

    fn select(&mut self, selected: Selected) {
        if self.selected != Some(selected) {
            self.selected = Some(selected);
            self.nudged = None;
        }
    }

    /// Takes the distance to move `selected` by, if keys were pressed for it, and whether
    /// that continues the undo step of the ones before.
    fn take_nudge(&mut self, selected: Selected, now: f64) -> Option<(Vec2, bool)> {
        if self.selected != Some(selected) || self.nudge == Vec2::ZERO {
            return None;
        }
        let by = std::mem::take(&mut self.nudge);
        let before = self.nudged.replace(now);
        Some((by, before.is_some_and(|before| now - before < NUDGE_PAUSE)))
    }
}

impl super::GuitarScoreApp {
    /// While something is selected in the design mode, takes the arrow keys and Escape before
    /// the score sees them (it is moved when the page is drawn next).
    pub(super) fn take_design_keys(&mut self, ctx: &egui::Context) {
        let on = self.view.design_mode && !self.practice.shown;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let state = &mut tab.design;
        if !on {
            state.selected = None;
        }
        if state.selected.is_none() || ctx.text_edit_focused() || egui::Popup::is_any_open(ctx) {
            return;
        }
        let mut leave = false;
        let mut by = Vec2::ZERO;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let way = match key {
                    egui::Key::ArrowLeft => Vec2::LEFT,
                    egui::Key::ArrowRight => Vec2::RIGHT,
                    egui::Key::ArrowUp => Vec2::UP,
                    egui::Key::ArrowDown => Vec2::DOWN,
                    egui::Key::Escape => {
                        leave |= *pressed;
                        return false;
                    }
                    _ => {
                        // An undo, say: the next arrow key starts a step of its own.
                        if *pressed && (modifiers.command || modifiers.ctrl) {
                            state.nudged = None;
                        }
                        return true;
                    }
                };
                // With any modifier the arrow keys are the selected mark's.
                if *pressed {
                    by += way
                        * if modifiers.shift {
                            LONG_NUDGE
                        } else if modifiers.command || modifiers.ctrl {
                            CTRL_NUDGE
                        } else {
                            NUDGE
                        };
                }
                false
            });
        });
        if leave {
            state.selected = None;
        } else if by != Vec2::ZERO {
            state.nudge += by;
            ctx.request_repaint();
        }
    }
}

/// One handle of the design mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    /// A beat column, addressed by the beat that stands for it (the first of its column).
    Column(BeatPosition),
    /// The barline at the end of a measure.
    Barline(MeasureIndex),
}

/// A drag in progress.
#[derive(Debug)]
struct Drag {
    handle: Handle,
    /// Where the handle was when the drag started, in staff spaces.
    x: f32,
    /// The column's offset, or the width of the bar's columns, when the drag started
    /// (staff spaces).
    value: f32,
    /// The width of the bar's columns at a scale of 1 when the drag started, in staff
    /// spaces.
    natural: f32,
    /// How far the pointer has moved since the drag started, in staff spaces. The target is
    /// the start plus this, never the handle's laid-out place: a justified line moves the
    /// handle away from the pointer, and following it would make the bar creep.
    moved: f32,
    /// Whether this drag has sent a command: the first one starts an undo step, the later
    /// ones continue it (so a second drag of the same handle is a step of its own).
    sent: bool,
}

/// What the overlay edits: the song, the staff the handles follow, and whose bars change.
pub(super) struct Overlay<'a> {
    /// The song.
    pub(super) song: &'a Song,
    /// The staff the handles follow (the cursor's).
    pub(super) track: TrackIndex,
    /// Which staff of the track.
    pub(super) staff: StaffIndex,
    /// The track whose bar width changes; `None` when several tracks are shown, where the
    /// bars are the song's and every track follows them.
    pub(super) scope: Option<TrackIndex>,
    /// The lines as they were worked out, on pages.
    pub(super) lines: &'a [gscore_layout::ArrangedLine],
    /// Whose lines these are.
    pub(super) lines_of: LineScope,
    /// The marks on the page that can be moved, of every track shown.
    pub(super) movable: &'a [MovableMark],
    /// Whether the staff's tablature carries the rhythm.
    pub(super) tab_stems: bool,
}

impl Overlay<'_> {
    /// The width command for `measure` at `percent` of its natural width.
    fn scale_command(&self, measure: MeasureIndex, percent: f32) -> Command {
        let percent = percent
            .round()
            .clamp(DESIGN_SCALE_RANGE.0 * 100.0, DESIGN_SCALE_RANGE.1 * 100.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let percent = percent as u16;
        Command::SetMeasureScale {
            track: self.scope,
            staff: self.staff,
            measure,
            percent: Some(percent),
        }
    }

    /// The percent of its natural width `measure` has now, in the width a command of this
    /// overlay changes: the staff's own (falling back to the song's) in a single-track
    /// view, the song's with several tracks shown.
    fn percent_of(&self, measure: MeasureIndex) -> f32 {
        let scale = match self.scope {
            Some(_) => self.song.measure_scale(self.track, self.staff, measure),
            None => self.song.song_measure_scale(measure).unwrap_or(1.0),
        };
        scale * 100.0
    }

    /// Whether the design mode moved the column of `handle` or changed its bar's width.
    fn is_changed(&self, handle: Handle, place: &MeasurePlace) -> bool {
        match handle {
            Handle::Barline(measure) => (self.percent_of(measure) - 100.0).abs() > 0.5,
            Handle::Column(at) => !self.moved_beats(at, place).is_empty(),
        }
    }

    /// The moved beats of the column `at` stands for: the layout moves all that start there
    /// together.
    fn moved_beats(&self, at: BeatPosition, place: &MeasurePlace) -> Vec<BeatPosition> {
        let own = |beat: &&gscore_layout::BeatPlace| (beat.voice, beat.beat) == (at.voice, at.beat);
        let Some(column) = place.beats.iter().find(own).map(|beat| beat.x) else {
            return Vec::new();
        };
        let beats = place
            .beats
            .iter()
            .filter(|beat| (beat.x - column).abs() < 0.01);
        beats
            .map(|beat| BeatPosition {
                voice: beat.voice,
                beat: beat.beat,
                ..at
            })
            .filter(|&at| {
                self.song
                    .beat(at)
                    .is_some_and(|beat| beat.spacing().is_some())
            })
            .collect()
    }

    /// The commands that put what `handle` changed back where the layout has it.
    fn handle_reset(&self, handle: Handle, place: &MeasurePlace) -> Vec<Command> {
        match handle {
            Handle::Column(at) => {
                let beats = self.moved_beats(at, place).into_iter();
                beats
                    .map(|at| Command::SetBeatSpacing { at, offset: None })
                    .collect()
            }
            Handle::Barline(measure) => {
                let staff = self.song.staff(self.track, self.staff);
                let own = staff
                    .and_then(|staff| staff.measure(measure))
                    .and_then(|measure| measure.display_scale());
                let widths = [
                    self.song.song_measure_scale(measure).map(|_| None),
                    self.scope.filter(|_| own.is_some()).map(Some),
                ];
                widths
                    .into_iter()
                    .flatten()
                    .map(|track| Command::SetMeasureScale {
                        track,
                        staff: self.staff,
                        measure,
                        percent: None,
                    })
                    .collect()
            }
        }
    }
}

/// Draws the design mode over the page and turns the pointer's gestures into `commands`,
/// which the caller applies. A drag's command comes with whether it continues the drag's
/// undo step (the first of a drag starts one, so one drag is one undo step).
#[allow(clippy::too_many_arguments)]
pub(super) fn overlay(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    places: &Places,
    to_screen: &dyn Fn(Point) -> Pos2,
    visible: Rect,
    zoom: f32,
    theme: &Theme,
    design: &Overlay<'_>,
    state: &mut DesignState,
    dragged: &mut Option<(Command, bool)>,
    commands: &mut Vec<Command>,
) {
    let scale = POINTS_PER_SPACE * zoom;
    let guide = canvas_color(theme.color(ColorToken::Notation)).gamma_multiply(0.5);
    let handle_color = canvas_color(theme.color(ColorToken::Cursor));
    // Guitar Pro's alignment guide is yellow; it is an editing aid, not part of the score.
    let align = Color32::from_rgb(224, 190, 60);

    let now = ui.input(|input| input.time);
    // A click beside everything here selects nothing.
    if ui.input(|input| input.pointer.primary_pressed()) {
        state.selected = None;
    }
    // Under the handles, which are taken first where the two meet.
    marks(
        ui, painter, to_screen, visible, scale, theme, design, state, dragged, commands,
    );

    // Every barline and column in sight, for the alignment guide to snap to.
    let mut candidates: Vec<f32> = Vec::new();
    for (index, measure) in places.measures.iter().enumerate() {
        let x = to_screen(Point::new(measure.left, 0.0)).x;
        if visible.x_range().expand(300.0).contains(x) {
            // Of a multi-bar rest only the barline that closes it is seen.
            let next = places.measures.get(index.saturating_add(1));
            if !(measure.in_rest_run && next.is_some_and(|next| next.in_rest_run)) {
                candidates.push(measure.right);
            }
            if !measure.in_rest_run {
                candidates.extend(measure.beats.iter().map(|beat| beat.x));
            }
        }
    }

    let mark_boxes: Vec<Rect> = design
        .movable
        .iter()
        .map(|mark| {
            let end = Point::new(
                mark.rect.origin.x + mark.rect.width,
                mark.rect.origin.y + mark.rect.height,
            );
            Rect::from_two_pos(to_screen(mark.rect.origin), to_screen(end))
        })
        .filter(|own| own.intersects(visible))
        .collect();
    let mut stems_shown = false;
    for (system_index, system) in places.systems.iter().enumerate() {
        let measures: Vec<&MeasurePlace> = places
            .measures
            .iter()
            .filter(|measure| measure.system == system_index)
            .collect();
        let Some(first) = measures.first() else {
            continue;
        };
        let top = to_screen(Point::new(first.left, system.top)).y;
        let bottom = to_screen(Point::new(first.left, system.tab_bottom())).y;
        let left = to_screen(Point::new(first.left, 0.0)).x;
        let right = measures
            .last()
            .map_or(left, |last| to_screen(Point::new(last.right, 0.0)).x);
        if !visible.intersects(Rect::from_min_max(
            Pos2::new(left - 20.0, top - 40.0),
            Pos2::new(right + 70.0, bottom + 10.0),
        )) {
            continue;
        }

        // A multi-bar rest has a fixed width: nothing in it can be moved.
        for measure in measures.iter().filter(|measure| !measure.in_rest_run) {
            let mut handles: Vec<(Handle, f32)> = columns(design, measure);
            handles.push((Handle::Barline(measure.measure), measure.right));
            for (handle, x) in handles {
                let screen_x = to_screen(Point::new(x, 0.0)).x;
                if !visible.x_range().expand(20.0).contains(screen_x) {
                    continue;
                }
                let active = state
                    .drag
                    .as_ref()
                    .is_some_and(|drag| drag.handle == handle);
                let tip = Pos2::new(screen_x, top - HANDLE_RISE * scale);
                let mut rect = Rect::from_center_size(tip, Vec2::new(16.0, 20.0));
                // Beside a mark only the triangle itself, so that both can be taken.
                if mark_boxes.iter().any(|own| own.intersects(rect)) {
                    rect = Rect::from_min_max(tip - Vec2::new(5.0, 8.0), tip + Vec2::new(5.0, 0.0));
                }
                let id = ui.scope_id().with(("design_handle", handle_key(handle)));
                let response = ui.interact(rect, id, Sense::click_and_drag());
                let label = match handle {
                    Handle::Column(at) => format!(
                        "Move beat {} of measure {}",
                        at.beat.get().saturating_add(1),
                        at.measure.get().saturating_add(1)
                    ),
                    Handle::Barline(measure) => {
                        format!("Barline of measure {}", measure.get().saturating_add(1))
                    }
                };
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                let own = Selected::Handle(handle);
                if response.is_pointer_button_down_on() || response.clicked() {
                    state.select(own);
                }
                let selected = state.selected == Some(own);
                let hot = active || selected || response.hovered();
                let changed = design.is_changed(handle, measure);
                let own_color = if changed { CHANGED } else { handle_color };
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                // The dashed guide through the staves, and the handle above them.
                painter.add(egui::Shape::dashed_line(
                    &[Pos2::new(screen_x, top - 8.0), Pos2::new(screen_x, bottom)],
                    Stroke::new(
                        if hot { 1.5 } else { 1.0 },
                        if hot || changed { own_color } else { guide },
                    ),
                    3.0,
                    3.0,
                ));
                let at = Pos2::new(screen_x, top - HANDLE_RISE * scale);
                painter.add(egui::Shape::convex_polygon(
                    vec![at + Vec2::new(-5.0, -7.0), at + Vec2::new(5.0, -7.0), at],
                    own_color,
                    Stroke::NONE,
                ));
                if selected {
                    painter.rect_stroke(
                        Rect::from_center_size(at - Vec2::new(0.0, 3.5), Vec2::new(16.0, 13.0)),
                        2.0,
                        Stroke::new(1.5, own_color),
                        egui::StrokeKind::Outside,
                    );
                }
                if let Some((by, merge)) = state.take_nudge(own, now)
                    && by.x != 0.0
                {
                    let command = nudged_handle(design, places, handle, by.x / scale);
                    *dragged = command.map(|command| (command, merge));
                }

                if response.drag_started() {
                    state.drag = Some(start_drag(design, places, handle, x));
                }
                if response.dragged()
                    && let Some(drag) = state.drag.as_mut()
                    && drag.handle == handle
                {
                    drag.moved += response.drag_delta().x / scale;
                    let start = drag.x;
                    let mut target = start + drag.moved;
                    // Not to itself: the handle's own line is where the layout put it now.
                    if let Some(snapped) = snap(&candidates, target, x, scale) {
                        target = snapped;
                        let line = to_screen(Point::new(target, 0.0)).x;
                        painter.add(egui::Shape::dashed_line(
                            &[Pos2::new(line, top - 8.0), Pos2::new(line, bottom)],
                            Stroke::new(1.5, align),
                            4.0,
                            3.0,
                        ));
                    }
                    if let Some(step) = drag_step(design, state, handle, target) {
                        *dragged = Some(step);
                    }
                }
                if response.drag_stopped() {
                    state.drag = None;
                }
                if changed {
                    if response.double_clicked() {
                        commands.extend(design.handle_reset(handle, measure));
                    }
                    let reset = match handle {
                        Handle::Column(_) => RESET_PLACE,
                        Handle::Barline(_) => "Reset to its usual width",
                    };
                    response.context_menu(|ui| {
                        if ui.button(reset).clicked() {
                            commands.extend(design.handle_reset(handle, measure));
                            ui.close();
                        }
                    });
                    if !active {
                        response.on_hover_text(PUT_BACK_HINT);
                    }
                }
            }
        }

        // Once: it is one setting for the whole song.
        if design.tab_stems && system.shows_tab && !std::mem::replace(&mut stems_shown, true) {
            let at = to_screen(Point::new(0.0, system.tab_top)).y;
            let top = Pos2::new(right + 12.0, at + 8.0);
            stem_buttons(ui, painter, theme, design, system_index, top, commands);
        }

        // The buttons at the end of the line: one bar more, one fewer, and reset.
        // Stacked above the handles at the line's right end, inside the page's margin (a
        // row of them would run off the paper and out of reach).
        let end = Pos2::new(right + 9.0, top - HANDLE_RISE * scale - 20.0);
        let line = design
            .lines
            .iter()
            .find(|line| line.measures.contains(&first.measure.get()));
        for (index, label) in ["+", "-", "x"].iter().enumerate() {
            // On the screen the lines are as wide as the window: nothing to set.
            if line.is_none() && *label != "x" {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let offset = index as f32 * 17.0;
            let rect = Rect::from_center_size(end - Vec2::new(0.0, offset), Vec2::new(16.0, 16.0));
            let id = ui.scope_id().with(("design_button", system_index, index));
            let response = ui.interact(rect, id, Sense::click());
            let description = match *label {
                "+" => "One bar more on this line",
                "-" => "One bar fewer on this line",
                _ => "Reset the line's layout",
            };
            let wanted = line.and_then(|line| match *label {
                "+" => more_bars(design, line, true),
                "-" => more_bars(design, line, false),
                _ => None,
            });
            let on = wanted.is_some() || *label == "x";
            let hint = match *label {
                "+" if !on => "Its section or the page ends here",
                "-" if !on => "It has only one bar",
                "+" => "The next line's first bar comes up into this line",
                "-" => "This line's last bar goes to the next line",
                _ => {
                    "The number of bars, bar widths, moved beats and moved marks of this line go \
                     back to normal"
                }
            };
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, description));
            if response.hovered() && on {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let by_hand = line.is_some_and(|line| line.by_hand);
            let fill = if by_hand { CHANGED } else { handle_color };
            painter.rect_filled(
                rect,
                3.0,
                fill.gamma_multiply(if by_hand { 0.45 } else { 0.18 }),
            );
            let ink = canvas_color(theme.color(ColorToken::Notation)).gamma_multiply(if on {
                1.0
            } else {
                0.35
            });
            if *label == "x" {
                super::icons::paint(painter, rect.shrink(1.5), ink, super::icons::Icon::Revert);
            } else {
                // Drawn: a letter does not stand in the middle.
                let arm = 3.5;
                let stroke = Stroke::new(1.5, ink);
                painter.hline(
                    rect.center().x - arm..=rect.center().x + arm,
                    rect.center().y,
                    stroke,
                );
                if *label == "+" {
                    painter.vline(
                        rect.center().x,
                        rect.center().y - arm..=rect.center().y + arm,
                        stroke,
                    );
                }
            }
            let clicked = response.clicked();
            response.on_hover_ui(|ui| {
                ui.label(description);
                ui.weak(hint);
            });
            if !clicked {
                continue;
            }
            let list: Vec<MeasureIndex> = measures.iter().map(|measure| measure.measure).collect();
            match *label {
                "+" | "-" => commands.extend(wanted),
                _ => {
                    commands.extend(reset_commands(design, &list));
                    let own = |mark: &&MovableMark| mark.moved && list.contains(&mark.at.measure);
                    let moved = design.movable.iter().filter(own);
                    commands.extend(moved.map(put_back));
                    let own = line.filter(|line| line.by_hand);
                    commands.extend(own.map(|line| Command::SetLineBars {
                        scope: design.lines_of,
                        measure: line.section,
                        line: line.line,
                        bars: None,
                    }));
                }
            }
        }
    }
    // What was selected is not here any more: the arrow keys are the cursor's again.
    if state.nudge != Vec2::ZERO {
        state.nudge = Vec2::ZERO;
        state.selected = None;
    }
}

/// The command that gives `line` one bar more or fewer than it has, if it can.
fn more_bars(
    design: &Overlay<'_>,
    line: &gscore_layout::ArrangedLine,
    more: bool,
) -> Option<Command> {
    let has = line.measures.len();
    let wanted = if more {
        // A line ends with its section, and where a page is made to start.
        let next = line.measures.end;
        let goes_on = design
            .lines
            .iter()
            .any(|own| own.measures.start == next && own.section == line.section);
        let track = design.song.track(design.track);
        let bar = track.and_then(|track| track.measure(MeasureIndex::new(next)));
        let page = bar.is_some_and(|bar| bar.system_break() == gscore_model::SystemBreak::Page);
        (goes_on && !page).then(|| has.saturating_add(1))
    } else {
        has.checked_sub(1).filter(|bars| *bars > 0)
    };
    Some(Command::SetLineBars {
        scope: design.lines_of,
        measure: line.section,
        line: line.line,
        bars: Some(u8::try_from(wanted?).ok()?),
    })
}

/// The buttons beside the first tablature: one for each voice that plays in the track, for
/// where the song's tablatures have its stems. The first one's middle is at `top`.
fn stem_buttons(
    ui: &egui::Ui,
    painter: &egui::Painter,
    theme: &Theme,
    design: &Overlay<'_>,
    system: usize,
    top: Pos2,
    commands: &mut Vec<Command>,
) {
    let setup = design.song.page_setup();
    let Some(track) = design.song.staff(design.track, design.staff) else {
        return;
    };
    let plays = |voice: usize| {
        track.measures().any(|bar| {
            let voice = bar.voice(gscore_model::VoiceIndex::new(voice));
            voice.is_some_and(|voice| voice.beats().any(|beat| beat.notes().len() > 0))
        })
    };
    let voices: Vec<usize> = (0..setup.tab_voices.len())
        .filter(|voice| plays(*voice))
        .collect();
    let several = voices.len() > 1;
    for (row, voice) in voices.into_iter().enumerate() {
        let (Some(place), Some(usual)) = (
            setup.tab_voices.get(voice).copied(),
            TabRhythm::USUAL.get(voice).copied(),
        ) else {
            continue;
        };
        #[allow(clippy::cast_precision_loss)]
        let middle = top + Vec2::new(0.0, row as f32 * 19.0);
        let rect = Rect::from_center_size(middle, Vec2::new(22.0, 18.0));
        let id = ui.scope_id().with(("design_stems", system, voice));
        let response = ui.interact(rect, id, Sense::click());
        let number = voice.saturating_add(1);
        let label = format!("Voice {number}'s stems on every tablature: {}", place.id());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let ink = if place == usual {
            canvas_color(theme.color(ColorToken::Notation))
        } else {
            CHANGED
        };
        painter.rect_filled(
            rect,
            3.0,
            canvas_color(theme.color(ColorToken::Cursor)).gamma_multiply(0.18),
        );
        // A stem away from a line of the tablature, over or under it.
        let x = if several { middle.x + 4.0 } else { middle.x };
        let line = |y: f32| [Pos2::new(x - 4.5, y), Pos2::new(x + 4.5, y)];
        let (stroke, thick) = (Stroke::new(1.0, ink), Stroke::new(1.6, ink));
        match place {
            TabRhythm::Above => {
                painter.line_segment(line(middle.y + 5.0), stroke);
                painter.line_segment(
                    [Pos2::new(x, middle.y + 3.0), Pos2::new(x, middle.y - 6.0)],
                    thick,
                );
            }
            TabRhythm::Below => {
                painter.line_segment(line(middle.y - 5.0), stroke);
                painter.line_segment(
                    [Pos2::new(x, middle.y - 3.0), Pos2::new(x, middle.y + 6.0)],
                    thick,
                );
            }
            TabRhythm::Hidden => {
                painter.line_segment(line(middle.y), stroke);
            }
        }
        if several {
            painter.text(
                Pos2::new(middle.x - 5.5, middle.y),
                egui::Align2::CENTER_CENTER,
                number.to_string(),
                egui::FontId::proportional(10.0),
                ink,
            );
        }
        egui::Popup::menu(&response).show(|ui| {
            for to in TabRhythm::ALL {
                let name = match to {
                    TabRhythm::Above => "Stems above every tablature",
                    TabRhythm::Below => "Stems below every tablature",
                    TabRhythm::Hidden => "No stems on any tablature",
                };
                if ui.selectable_label(to == place, name).clicked() {
                    let mut setup = setup;
                    if let Some(own) = setup.tab_voices.get_mut(voice) {
                        *own = to;
                    }
                    commands.push(Command::SetPageSetup { setup });
                    ui.close();
                }
            }
        });
        response.on_hover_ui(|ui| {
            ui.label(label);
            ui.weak("For the whole song, as in the page settings. Click to change it.");
        });
    }
}

/// How far around a mark the pointer still takes it, and its frame is drawn, in points.
const MARK_PAD: f32 = 3.0;

/// How far around the end of a slur or a line the pointer takes that end, and the size of its
/// dot, in points.
const END_GRAB: f32 = 6.0;
const END_DOT: f32 = 3.0;

/// The marks that can be moved, each in a thin frame (a stronger one under the pointer):
/// dragging moves it, within its reach, and a double-click puts it back. One with a place of
/// its own is orange. The ends of a slur or a line show as dots under the pointer, and
/// are dragged on their own.
#[allow(clippy::too_many_arguments)]
fn marks(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Point) -> Pos2,
    visible: Rect,
    scale: f32,
    theme: &Theme,
    design: &Overlay<'_>,
    state: &mut DesignState,
    dragged: &mut Option<(Command, bool)>,
    commands: &mut Vec<Command>,
) {
    let now = ui.input(|input| input.time);
    let usual_ink = canvas_color(theme.color(ColorToken::Cursor));
    // The smallest last, which is taken first: a letter put onto a long text stays in reach.
    let size = |mark: &MovableMark| mark.rect.width * mark.rect.height;
    let mut movable: Vec<&MovableMark> = design.movable.iter().collect();
    movable.sort_by(|a, b| size(b).total_cmp(&size(a)));
    for movable in movable {
        let (at, mark) = (movable.at, movable.mark);
        let active = state
            .mark
            .as_ref()
            .is_some_and(|drag| drag.at == at && drag.mark == mark);
        let size = Vec2::new(movable.rect.width, movable.rect.height) * scale;
        let rect = Rect::from_min_size(to_screen(movable.rect.origin), size).expand(MARK_PAD);
        let selected = matches!(
            state.selected,
            Some(Selected::Mark(own_at, own_mark, _)) if (own_at, own_mark) == (at, mark)
        );
        // One being dragged or moved with the keys stays there although it left the view.
        if !active && !selected && !visible.intersects(rect) {
            continue;
        }
        let id = ui.scope_id().with(("design_mark", at, mark));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let label = format!(
            "{} of beat {} of measure {}",
            mark.name(),
            at.beat.get().saturating_add(1),
            at.measure.get().saturating_add(1)
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let ink = if movable.moved { CHANGED } else { usual_ink };
        if movable.moved {
            painter.rect_filled(rect, 2.0, ink.gamma_multiply(0.18));
        }
        // Over the frame, so they are taken first.
        let ends = movable.ends.map_or_else(Vec::new, |[start, end]| {
            [(MarkEnd::Start, start), (MarkEnd::End, end)]
                .into_iter()
                .map(|(end, at)| {
                    let centre = to_screen(at);
                    let grab = Rect::from_center_size(centre, Vec2::splat(END_GRAB * 2.0));
                    let taken = ui.interact(grab, id.with(end), Sense::click_and_drag());
                    let name = match end {
                        MarkEnd::Start => "Start",
                        MarkEnd::End => "End",
                    };
                    let label = format!("{name}: {label}");
                    taken.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                    });
                    (end, at, centre, taken)
                })
                .collect()
        });
        let over = |taken: &egui::Response| taken.hovered() || taken.dragged();
        let on_end = ends.iter().any(|(.., taken)| over(taken));
        let under = active || response.hovered() || on_end;
        let hot = under || selected;
        if under {
            let level = matches!(mark.kind, MarkKind::PalmMute | MarkKind::LetRing);
            ui.ctx().set_cursor_icon(if on_end && level {
                egui::CursorIcon::ResizeHorizontal
            } else {
                egui::CursorIcon::Move
            });
        }
        let faint = if movable.moved { 0.8 } else { 0.45 };
        let frame = if hot { ink } else { ink.gamma_multiply(faint) };
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(if selected { 2.0 } else { 1.0 }, frame),
            egui::StrokeKind::Outside,
        );
        if hot {
            for (end, _, centre, taken) in &ends {
                let own = state.selected == Some(Selected::Mark(at, mark, Some(*end)));
                let size = if over(taken) || own {
                    END_DOT + 1.0
                } else {
                    END_DOT
                };
                painter.circle_filled(*centre, size, ink);
            }
        }
        let grips = ends
            .iter()
            .map(|(end, at, _, taken)| (Some(*end), *at, taken))
            .chain([(None, movable.corner, &response)]);
        for (end, from, taken) in grips {
            let own = Selected::Mark(at, mark, end);
            if taken.is_pointer_button_down_on() || taken.clicked() {
                state.select(own);
            }
            let to = |by: Vec2| Point::new(from.x + by.x / scale, from.y + by.y / scale);
            if let Some((by, merge)) = state.take_nudge(own, now)
                && let Some(place) = moved_place(design, movable, end, to(by))
            {
                let place = MarkMove::To(place);
                *dragged = Some((Command::MoveMark { at, mark, place }, merge));
            }
            if taken.drag_started() {
                state.mark = Some(MarkDrag {
                    at,
                    mark,
                    end,
                    from: Vec2::new(from.x, from.y),
                    sent: false,
                });
            }
            if taken.dragged()
                && let Some(by) = taken.total_drag_delta()
                && let Some(drag) = state.mark.as_mut()
                && (drag.at, drag.mark, drag.end) == (at, mark, end)
            {
                // It stays inside its bar and by its staves: further out it would lie elsewhere
                // when the lines break differently.
                let to = drag.from + by / scale;
                if let Some(place) = moved_place(design, movable, end, Point::new(to.x, to.y)) {
                    let merge = std::mem::replace(&mut drag.sent, true);
                    let place = MarkMove::To(place);
                    *dragged = Some((Command::MoveMark { at, mark, place }, merge));
                }
            }
            if taken.drag_stopped() {
                state.mark = None;
            }
            if !movable.moved {
                continue;
            }
            if taken.double_clicked() {
                commands.push(put_back(movable));
            }
            taken.context_menu(|ui| {
                if ui.button(RESET_PLACE).clicked() {
                    commands.push(put_back(movable));
                    ui.close();
                }
            });
        }
        if movable.moved && !active {
            response.on_hover_text(PUT_BACK_HINT);
        }
    }
}

/// The place of `movable`, or of its `end`, nearest to `to`, if it is not there already.
fn moved_place(
    design: &Overlay<'_>,
    movable: &MovableMark,
    end: Option<MarkEnd>,
    to: Point,
) -> Option<gscore_model::MarkPlace> {
    let place = match end {
        Some(end) => movable.place_with_end(end, to)?,
        None => movable.place_at(to),
    };
    let now = design
        .song
        .mark_place(movable.at, movable.mark, place.staves);
    (now != Some(place)).then_some(place)
}

/// The command that puts a moved mark back where the layout has it with the staves shown.
fn put_back(movable: &MovableMark) -> Command {
    Command::MoveMark {
        at: movable.at,
        mark: movable.mark,
        place: MarkMove::Back(movable.staves),
    }
}

/// The commands that clear everything the design mode made in the whole song: bar widths,
/// moved beats and moved marks, on every staff of every track.
pub(super) fn reset_all_commands(song: &Song) -> Vec<Command> {
    let mut commands = Vec::new();
    for measure in (0..song.measure_count()).map(MeasureIndex::new) {
        if song.song_measure_scale(measure).is_some() {
            commands.push(Command::SetMeasureScale {
                track: None,
                staff: StaffIndex::new(0),
                measure,
                percent: None,
            });
        }
    }
    for track in (0..song.track_count()).map(TrackIndex::new) {
        for staff in (0..).map(StaffIndex::new) {
            let Some(view) = song.staff(track, staff) else {
                break;
            };
            for measure in view.measures() {
                staff_reset(track, staff, &measure, &mut commands);
            }
            let moved = song.staff_moved_marks(track, staff).into_iter();
            commands.extend(moved.map(|(at, mark, _)| Command::MoveMark {
                at,
                mark,
                place: MarkMove::BackEverywhere,
            }));
        }
    }
    commands
}

/// The column handles of a measure: one per column, addressed by the first beat that starts
/// there.
fn columns(design: &Overlay<'_>, measure: &MeasurePlace) -> Vec<(Handle, f32)> {
    let mut columns: Vec<(f32, BeatPosition)> = Vec::new();
    for beat in &measure.beats {
        let at = BeatPosition {
            track: design.track,
            staff: design.staff,
            measure: measure.measure,
            voice: beat.voice,
            beat: beat.beat,
        };
        match columns.last_mut() {
            Some((x, first)) if (*x - beat.x).abs() < 0.01 => {
                // The first beat of the column stands for it.
                if (beat.voice.get(), beat.beat.get()) < (first.voice.get(), first.beat.get()) {
                    *first = at;
                }
            }
            _ => columns.push((beat.x, at)),
        }
    }
    columns
        .into_iter()
        .map(|(x, at)| (Handle::Column(at), x))
        .collect()
}

/// A handle's identity for egui's interaction.
fn handle_key(handle: Handle) -> (u8, usize, usize, usize) {
    match handle {
        Handle::Column(at) => (1, at.measure.get(), at.voice.get(), at.beat.get()),
        Handle::Barline(measure) => (2, measure.get(), 0, 0),
    }
}

/// What a drag starts from.
fn start_drag(design: &Overlay<'_>, places: &Places, handle: Handle, x: f32) -> Drag {
    match handle {
        Handle::Column(at) => Drag {
            handle,
            x,
            value: design
                .song
                .beat(at)
                .and_then(|beat| beat.spacing())
                .unwrap_or(0.0),
            natural: 1.0,
            moved: 0.0,
            sent: false,
        },
        Handle::Barline(measure) => {
            // The scale stretches the bar's columns only (its clef, key and time signature
            // and the room before the first beat stay), so the drag measures those: from
            // the first column to the barline.
            let columns = places.measure(measure).map_or(0.0, |place| {
                let first = place
                    .beats
                    .iter()
                    .map(|beat| beat.x)
                    .fold(place.content, f32::min)
                    .max(place.left);
                (place.right - first).max(0.0)
            });
            let percent = design.percent_of(measure) / 100.0;
            Drag {
                handle,
                x,
                value: columns,
                natural: columns / percent.max(0.01),
                moved: 0.0,
                sent: false,
            }
        }
    }
}

/// The command a drag to `target` makes, with whether it continues the drag's undo step:
/// the drag's first command starts one, its later ones continue it.
fn drag_step(
    design: &Overlay<'_>,
    state: &mut DesignState,
    handle: Handle,
    target: f32,
) -> Option<(Command, bool)> {
    let command = drag_command(design, state, handle, target)?;
    let drag = state.drag.as_mut()?;
    let merge = std::mem::replace(&mut drag.sent, true);
    Some((command, merge))
}

/// The command a drag to `target` (staff spaces) makes.
fn drag_command(
    design: &Overlay<'_>,
    state: &DesignState,
    handle: Handle,
    target: f32,
) -> Option<Command> {
    let drag = state.drag.as_ref()?;
    if drag.handle != handle {
        return None;
    }
    let moved = target - drag.x;
    match handle {
        Handle::Column(at) => {
            let offset = drag.value + moved;
            let hundredths = (offset * 100.0).round().clamp(-400.0, 400.0);
            #[allow(clippy::cast_possible_truncation)]
            let hundredths = hundredths as i16;
            Some(Command::SetBeatSpacing {
                at,
                offset: (hundredths != 0).then_some(hundredths),
            })
        }
        Handle::Barline(measure) => {
            let width = drag.value + moved;
            let percent = (width / drag.natural.max(0.01)) * 100.0;
            Some(design.scale_command(measure, percent))
        }
    }
}

/// The command that moves `handle` by `by` staff spaces, if it goes any further. A bar's width
/// is kept in whole percents of its usual one, and changes by one at least.
fn nudged_handle(
    design: &Overlay<'_>,
    places: &Places,
    handle: Handle,
    by: f32,
) -> Option<Command> {
    let state = DesignState {
        drag: Some(start_drag(design, places, handle, 0.0)),
        ..DesignState::default()
    };
    let command = drag_command(design, &state, handle, by)?;
    match command {
        Command::SetMeasureScale {
            measure,
            percent: Some(percent),
            ..
        } => {
            let now = design.percent_of(measure).round();
            let wanted = f32::from(percent);
            let wanted = if by > 0.0 {
                wanted.max(now + 1.0)
            } else {
                wanted.min(now - 1.0)
            };
            let (least, most) = DESIGN_SCALE_RANGE;
            (least * 100.0..=most * 100.0)
                .contains(&wanted)
                .then(|| design.scale_command(measure, wanted))
        }
        Command::SetBeatSpacing { at, offset } => {
            let hundredths = |offset: i16| f32::from(offset) / 100.0;
            let now = design.song.beat(at).and_then(|beat| beat.spacing());
            let same = (now.unwrap_or(0.0) - offset.map_or(0.0, hundredths)).abs() < 0.001;
            (!same).then_some(command)
        }
        _ => None,
    }
}

/// The nearest candidate to `target` (staff spaces) within the snap distance, if any.
fn snap(candidates: &[f32], target: f32, own: f32, scale: f32) -> Option<f32> {
    candidates
        .iter()
        .copied()
        .filter(|candidate| (candidate - own).abs() > 0.01)
        .filter(|candidate| (candidate - target).abs() * scale <= SNAP)
        .min_by(|a, b| {
            (a - target)
                .abs()
                .partial_cmp(&(b - target).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// The commands that clear a system's design-mode layout: bar widths and moved columns.
fn reset_commands(design: &Overlay<'_>, measures: &[MeasureIndex]) -> Vec<Command> {
    let mut commands = Vec::new();
    for &measure in measures {
        if design.song.song_measure_scale(measure).is_some() {
            commands.push(Command::SetMeasureScale {
                track: None,
                staff: design.staff,
                measure,
                percent: None,
            });
        }
        // The staff the handles follow: its own width and its moved beats.
        let Some(view) = design
            .song
            .staff(design.track, design.staff)
            .and_then(|track| track.measure(measure))
        else {
            continue;
        };
        staff_reset(design.track, design.staff, &view, &mut commands);
    }
    commands
}

/// Clears the staff's own width and moved beats in one bar.
fn staff_reset(
    track: TrackIndex,
    staff: StaffIndex,
    view: &gscore_model::MeasureView<'_>,
    commands: &mut Vec<Command>,
) {
    let measure = view.index();
    if view.display_scale().is_some() {
        commands.push(Command::SetMeasureScale {
            track: Some(track),
            staff,
            measure,
            percent: None,
        });
    }
    for voice in view.voices() {
        for beat in voice.beats().filter(|beat| beat.spacing().is_some()) {
            commands.push(Command::SetBeatSpacing {
                at: BeatPosition {
                    track,
                    staff,
                    measure,
                    voice: voice.index(),
                    beat: beat.index(),
                },
                offset: None,
            });
        }
    }
}

/// A layout color as an egui color.
fn canvas_color(rgb: gscore_layout::Rgb) -> Color32 {
    crate::canvas::color(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gscore_model::{ScaleScope, testing};

    fn test_song() -> Song {
        testing::song(&[testing::GUITAR_6], 2).unwrap()
    }

    fn column(beat: usize) -> BeatPosition {
        BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(beat),
        }
    }

    fn overlay(song: &Song) -> Overlay<'_> {
        Overlay {
            song,
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            scope: Some(TrackIndex::new(0)),
            lines: &[],
            lines_of: LineScope::Track(TrackIndex::new(0)),
            movable: &[],
            tab_stems: false,
        }
    }

    #[test]
    fn a_column_drag_moves_it_by_whole_hundredths_of_a_staff_space() {
        let song = test_song();
        let design = overlay(&song);
        let mut state = DesignState {
            drag: Some(Drag {
                handle: Handle::Column(column(1)),
                x: 10.0,
                value: 0.0,
                natural: 1.0,
                moved: 0.0,
                sent: false,
            }),
            mark: None,
            ..DesignState::default()
        };
        let command = drag_command(&design, &state, Handle::Column(column(1)), 10.234).unwrap();
        assert_eq!(
            command,
            Command::SetBeatSpacing {
                at: column(1),
                offset: Some(23)
            }
        );
        // Back where it was is the natural place (no offset at all).
        let command = drag_command(&design, &state, Handle::Column(column(1)), 10.0).unwrap();
        assert_eq!(
            command,
            Command::SetBeatSpacing {
                at: column(1),
                offset: None
            }
        );
        // An absurd drag stays inside the offset range.
        let command = drag_command(&design, &state, Handle::Column(column(1)), 90.0).unwrap();
        assert_eq!(
            command,
            Command::SetBeatSpacing {
                at: column(1),
                offset: Some(400)
            }
        );
        // Another handle is not this drag's.
        assert!(drag_command(&design, &state, Handle::Column(column(2)), 11.0).is_none());
        state.drag = None;
        assert!(drag_command(&design, &state, Handle::Column(column(1)), 11.0).is_none());
    }

    #[test]
    fn moved_beats_and_bars_with_a_width_of_their_own_are_told_apart() {
        let mut song = test_song();
        let place = MeasurePlace {
            measure: MeasureIndex::new(0),
            system: 0,
            left: 0.0,
            right: 20.0,
            content: 2.0,
            beats: (0_u8..4)
                .map(|beat| gscore_layout::BeatPlace {
                    voice: gscore_model::VoiceIndex::new(0),
                    beat: gscore_model::BeatIndex::new(beat.into()),
                    x: 2.0 + 4.0 * f32::from(beat),
                    reach: gscore_layout::Reach::default(),
                })
                .collect(),
            in_rest_run: false,
            bottom_line: None,
        };
        let barline = Handle::Barline(place.measure);
        let changed = |song: &Song| {
            let design = overlay(song);
            let handles = (0..4).map(|beat| Handle::Column(column(beat)));
            let handles = handles.chain([barline]);
            let changed = handles.map(|handle| design.is_changed(handle, &place));
            changed.collect::<Vec<bool>>()
        };
        assert_eq!(changed(&song), [false; 5]);
        let _ = song.set_beat_spacing(column(1), Some(0.5)).unwrap();
        assert_eq!(changed(&song), [false, true, false, false, false]);
        let _ = song
            .set_measure_scale(ScaleScope::Song, place.measure, Some(1.3))
            .unwrap();
        let own = ScaleScope::Staff {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
        };
        let _ = song
            .set_measure_scale(own, place.measure, Some(1.2))
            .unwrap();
        assert_eq!(changed(&song), [false, true, false, false, true]);
        // Each is put back alone.
        let mut editor = gscore_edit::TabEditor::new(song, TrackIndex::new(0));
        for (handle, left) in [
            (
                Handle::Column(column(1)),
                [false, false, false, false, true],
            ),
            (barline, [false; 5]),
        ] {
            let commands = overlay(editor.song()).handle_reset(handle, &place);
            editor.execute_command(Command::Batch { commands }).unwrap();
            assert_eq!(changed(editor.song()), left);
        }
    }

    #[test]
    fn a_barline_drag_sets_the_bar_width_in_percent() {
        let song = test_song();
        let design = overlay(&song);
        let measure = MeasureIndex::new(0);
        let state = DesignState {
            drag: Some(Drag {
                handle: Handle::Barline(measure),
                x: 20.0,
                value: 10.0,
                natural: 10.0,
                moved: 0.0,
                sent: false,
            }),
            mark: None,
            ..DesignState::default()
        };
        let command = drag_command(&design, &state, Handle::Barline(measure), 22.0).unwrap();
        assert_eq!(
            command,
            Command::SetMeasureScale {
                track: Some(TrackIndex::new(0)),
                staff: StaffIndex::new(0),
                measure,
                percent: Some(120)
            }
        );
        // Written down twice does not make it wider and wider: the drag is absolute.
        let again = drag_command(&design, &state, Handle::Barline(measure), 22.0).unwrap();
        assert_eq!(again, command);
        // It never shrinks a bar below a quarter of its width.
        let command = drag_command(&design, &state, Handle::Barline(measure), -100.0).unwrap();
        assert_eq!(
            command,
            Command::SetMeasureScale {
                track: Some(TrackIndex::new(0)),
                staff: StaffIndex::new(0),
                measure,
                percent: Some(25)
            }
        );
    }

    #[test]
    fn a_drag_is_one_undo_step_and_the_next_drag_another() {
        let song = test_song();
        let design = overlay(&song);
        let start = |state: &mut DesignState| {
            state.drag = Some(Drag {
                handle: Handle::Column(column(1)),
                x: 10.0,
                value: 0.0,
                natural: 1.0,
                moved: 0.0,
                sent: false,
            });
        };
        let mut state = DesignState::default();
        start(&mut state);
        let handle = Handle::Column(column(1));
        let merges: Vec<bool> = [10.5, 11.0, 11.5]
            .iter()
            .filter_map(|&target| drag_step(&design, &mut state, handle, target))
            .map(|(_, merge)| merge)
            .collect();
        assert_eq!(merges, [false, true, true]);
        // Released and taken again: a new step.
        start(&mut state);
        let (_, merge) = drag_step(&design, &mut state, handle, 12.0).unwrap();
        assert!(!merge);
    }

    #[test]
    fn narrowing_with_several_tracks_starts_from_the_songs_width() {
        let mut song = test_song();
        let measure = MeasureIndex::new(0);
        // The track's own bar is wider; the song's is unset.
        let _ = song
            .set_measure_scale(
                ScaleScope::Staff {
                    track: TrackIndex::new(0),
                    staff: StaffIndex::new(0),
                },
                measure,
                Some(1.5),
            )
            .unwrap();
        let single = overlay(&song);
        assert!((single.percent_of(measure) - 150.0).abs() < 0.01);
        let several = Overlay {
            scope: None,
            ..overlay(&song)
        };
        assert!((several.percent_of(measure) - 100.0).abs() < 0.01);
    }

    #[test]
    fn reset_clears_the_cursor_staffs_own_layout() {
        let mut song = testing::song_with_two_staves().unwrap();
        let measure = MeasureIndex::new(0);
        let bass = StaffIndex::new(1);
        let _ = song
            .set_measure_scale(
                ScaleScope::Staff {
                    track: TrackIndex::new(0),
                    staff: bass,
                },
                measure,
                Some(1.25),
            )
            .unwrap();
        let moved = BeatPosition {
            staff: bass,
            beat: gscore_model::BeatIndex::new(0),
            ..column(0)
        };
        let _ = song.set_beat_spacing(moved, Some(0.5)).unwrap();
        let design = Overlay {
            staff: bass,
            ..overlay(&song)
        };
        let commands = reset_commands(&design, &[measure]);
        assert_eq!(
            commands,
            vec![
                Command::SetMeasureScale {
                    track: Some(TrackIndex::new(0)),
                    staff: bass,
                    measure,
                    percent: None,
                },
                Command::SetBeatSpacing {
                    at: moved,
                    offset: None,
                },
            ]
        );
    }

    #[test]
    fn resetting_the_song_clears_every_staff_and_mark() {
        let mut song = testing::song_with_two_staves().unwrap();
        let bass = ScaleScope::Staff {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(1),
        };
        let measure = MeasureIndex::new(0);
        let _ = song.set_measure_scale(bass, measure, Some(1.25)).unwrap();
        let _ = song
            .set_measure_scale(ScaleScope::Song, measure, Some(1.5))
            .unwrap();
        let at = column(0);
        let _ = song.set_beat_text(at, "Slowly").unwrap();
        let _ = song.set_beat_spacing(at, Some(0.5)).unwrap();
        let mark = BeatMark {
            kind: MarkKind::Text,
            string: None,
        };
        let place = Some(gscore_model::MarkPlace {
            x: 10,
            y: -400,
            line: gscore_model::StaffLine::TabTop,
            staves: gscore_model::TrackStaves::NOTATION_AND_TAB,
            ends: gscore_model::MarkEnds::default(),
        });
        let _ = song.set_mark_place(at, mark, place).unwrap();
        let commands = reset_all_commands(&song);
        assert_eq!(commands.len(), 4, "{commands:?}");
        let mut editor = gscore_edit::TabEditor::new(song, TrackIndex::new(0));
        editor.execute_command(Command::Batch { commands }).unwrap();
        assert!(reset_all_commands(editor.song()).is_empty());
    }

    #[test]
    fn the_guide_snaps_to_a_nearby_line_only() {
        let candidates = [0.0, 10.0, 10.5];
        // Half a staff space at 7 points per space is 3.5 points: within the snap distance.
        assert_eq!(snap(&candidates, 10.4, 5.0, 7.0), Some(10.5));
        // Two staff spaces away is not.
        assert_eq!(snap(&candidates, 12.0, 5.0, 7.0), None);
        // Without another line nearby there is nothing to snap to.
        assert_eq!(snap(&[10.0], 10.0, 10.0, 7.0), None);
    }

    #[test]
    fn reset_clears_the_widths_and_the_moved_columns_of_the_line() {
        let mut song = test_song();
        let measure = MeasureIndex::new(0);
        let _ = song
            .set_measure_scale(ScaleScope::Song, measure, Some(1.5))
            .unwrap();
        let _ = song
            .set_measure_scale(
                ScaleScope::Staff {
                    track: TrackIndex::new(0),
                    staff: StaffIndex::new(0),
                },
                measure,
                Some(1.25),
            )
            .unwrap();
        let _ = song.set_beat_spacing(column(1), Some(0.5)).unwrap();
        let design = overlay(&song);
        let commands = reset_commands(&design, &[measure]);
        // Both widths and the moved column, as a batch.
        assert_eq!(commands.len(), 3, "{commands:?}");
        for command in commands {
            match command {
                Command::SetMeasureScale { percent, .. } => assert_eq!(percent, None),
                Command::SetBeatSpacing { offset, .. } => assert_eq!(offset, None),
                other => panic!("unexpected {other:?}"),
            }
        }
        // A line with nothing set asks for nothing.
        let plain = test_song();
        assert!(reset_commands(&overlay(&plain), &[measure]).is_empty());
    }
}
