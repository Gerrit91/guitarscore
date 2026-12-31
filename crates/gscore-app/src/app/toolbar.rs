//! The toolbar: grouped controls on the chrome layer. On the left the file and edit groups
//! and the panel toggles; in the middle the player (transport, position and tempo); on the
//! right zoom and the settings. The output is chosen in the settings window, the shown
//! track in the song grid.

use egui::{Align, FontFamily, FontId, Layout, Rect, RichText, Sense, UiBuilder, vec2};
use gscore_edit::{Action, ActionId, Command, Request};
use gscore_model::{BeatPosition, MeasureIndex};
use gscore_play::Timeline;

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::note_tools::NoteTool;
use super::style;
use super::tiles;
use crate::state::MeasureSelection;

/// The transposition's value field: the step pair and the tuning fork beside it stand as
/// high, so the three boxes line up.
const TRANSPOSE_FIELD: egui::Vec2 = vec2(30.0, icons::BUTTON.y);

/// Below this room the player leaves out "go to start" and "go to end" (Home and End, and
/// the menus, still do it), so the rest fits a phone held upright.
const COMPACT_PLAYER: f32 = 420.0;
/// The player's width before it was first measured.
const PLAYER_WIDTH: f32 = 220.0;
/// How much room each part of the position readout needs, in the order they are shown: the
/// time, the measure number, how full the bar is, and the tempo. A narrow window shows the
/// first parts only.
const READOUT_TIME: f32 = 95.0;
const READOUT_MEASURE: f32 = 65.0;
const READOUT_FILL: f32 = 55.0;
const READOUT_TEMPO: f32 = 90.0;
/// Room kept for the speed trainer button and the speed control, right of the readout.
const SPEED_WIDTH: f32 = 115.0;
/// Fixed widths for the readout's parts, so the transport keeps its width (and its buttons
/// keep their place) while the clock counts and the measure number grows.
const TIME_WIDTH: f32 = 96.0;
const MEASURE_WIDTH: f32 = 46.0;
const TEMPO_WIDTH: f32 = 54.0;
/// About the width of the transport's own buttons (navigation, play, metronome, count-in,
/// loop, and the count-in's options arrow), which come before the readout.
const TRANSPORT_BUTTONS: f32 = 271.0;

/// A slim arrow `height` high that opens a list beside the control left of it.
fn dropdown_arrow(ui: &mut egui::Ui, height: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(16.0, height), Sense::click());
    let visuals = ui.style().interact(&response);
    if response.hovered() {
        ui.painter().rect_filled(rect, 2.0, visuals.bg_fill);
    }
    let c = rect.center();
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(c.x - 4.0, c.y - 2.0),
            egui::pos2(c.x + 4.0, c.y - 2.0),
            egui::pos2(c.x, c.y + 3.0),
        ],
        visuals.fg_stroke.color,
        egui::Stroke::NONE,
    ));
    response
}

/// How the score is zoomed without the toolbar. A trackpad pinch reaches the app only on
/// macOS (winit reports the gesture on no other desktop), so it is named only there.
#[cfg(target_os = "macos")]
const ZOOM_GESTURE_TIP: &str = "A trackpad pinch or Cmd+scroll zooms the score in and out";
#[cfg(not(target_os = "macos"))]
const ZOOM_GESTURE_TIP: &str = "Ctrl+scroll zooms the score in and out";

/// The note tools' toolbar buttons, right to left, and the narrowest toolbar that still
/// shows them.
const NOTE_TOOL_BUTTONS: [(NoteTool, Icon); 3] = [
    (NoteTool::Drums, Icon::DrumMap),
    (NoteTool::Keyboard, Icon::PianoKeys),
    (NoteTool::Fretboard, Icon::Fretboard),
];
const NOTE_TOOLS_MIN_WIDTH: f32 = 1100.0;

/// Which row of the toolbar each group goes on (0 is the first): the left group (file,
/// edit, panels) is always on the first; the right group (history, tools, settings) and the
/// player join it while they fit, and go to rows of their own on a narrow window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ToolbarRows {
    right: usize,
    player: usize,
}

impl ToolbarRows {
    /// The rows for a bar `width` wide whose side groups were `left` and `right` wide
    /// (0 before they were first measured: then everything is on one row).
    fn fit(width: f32, left: f32, right: f32, gap: f32) -> Self {
        let player = TRANSPORT_BUTTONS + SPEED_WIDTH;
        if left <= 0.0 && right <= 0.0 {
            return ToolbarRows {
                right: 0,
                player: 0,
            };
        }
        let right_fits = left + gap + right <= width;
        if right_fits && left + right + 2.0 * gap + player <= width {
            ToolbarRows {
                right: 0,
                player: 0,
            }
        } else if right_fits {
            ToolbarRows {
                right: 0,
                player: 1,
            }
        } else {
            ToolbarRows {
                right: 2,
                player: 1,
            }
        }
    }
}

impl GuitarScoreApp {
    /// " (Ctrl+Z)": the keys bound to `action`, for a tooltip.
    pub(super) fn key_hint(&self, action: ActionId) -> String {
        key_hint(&self.keymap, action)
    }

    /// An icon button for an editor action, with its keys in the tooltip.
    fn action_icon(
        &mut self,
        ui: &mut egui::Ui,
        icon: Icon,
        action: ActionId,
        enabled: bool,
    ) -> bool {
        let label = action.label();
        let tip = format!("{label}{}", self.key_hint(action));
        ui.add_enabled_ui(enabled, |ui| icons::toolbar_button(ui, icon, label, &tip))
            .inner
            .on_disabled_hover_text(&tip)
            .clicked()
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let bar = ui.max_rect();
        let height = ui.spacing().interact_size.y + 4.0;
        let gap = 8.0;
        // The groups' widths from the last frame (egui lays out in one pass): on a narrow
        // window (a phone) the groups that do not fit beside each other go to rows of
        // their own instead of drawing over each other. The left group always stays first.
        let widths = ui.scope_id().with("toolbar_group_widths");
        let (left_width, right_width) = ui
            .data(|data| data.get_temp::<(f32, f32)>(widths))
            .unwrap_or((0.0, 0.0));
        let layout = ToolbarRows::fit(bar.width(), left_width, right_width, gap);
        let row_at = |index: usize| {
            Rect::from_min_size(
                bar.min + vec2(0.0, index as f32 * (height + 4.0)),
                vec2(bar.width(), height),
            )
        };
        let row = row_at(0);

        // Left: file, edit, panels.
        let left = ui.scope_builder(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.set_row_height(row.height());
                self.file_and_edit(ui);
                self.panel_toggles(ui);
                self.score_view_button(ui);
            },
        );
        let left_end = left.response.rect.right();

        // Right: settings rightmost, the messages' bell before it (laid out right to left).
        let right_row = row_at(layout.right);
        let right = ui.scope_builder(
            UiBuilder::new()
                .max_rect(right_row)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // The row's full height from the start: centred on a row that only grows
                // with the framed transposition, the first buttons would sit higher.
                ui.set_row_height(right_row.height());
                if icons::toolbar_button(ui, Icon::Settings, "Settings", "Settings…").clicked() {
                    self.open_settings_window();
                }
                self.bell(ui);
                if icons::toolbar_button(ui, Icon::Tuner, "Tuner", "Tuner").clicked() {
                    self.open_tuner();
                }
                self.transpose_controls(ui);
                // The note tools, right to left so they read fretboard, keyboard, drums.
                // A narrow window leaves them to the Tools menu, so the player keeps its
                // room in the middle.
                let tools: &[(NoteTool, Icon)] = if row.width() >= NOTE_TOOLS_MIN_WIDTH {
                    &NOTE_TOOL_BUTTONS
                } else {
                    &[]
                };
                for &(tool, icon) in tools {
                    let open = self.note_tools.is_open(tool);
                    if icons::toggle_button(ui, icon, tool.title(), tool.tip(), open).clicked() {
                        self.toggle_note_tool(tool);
                    }
                }
                if icons::toolbar_button(ui, Icon::History, "History", "Edit history…").clicked()
                {
                    self.open_history();
                }
            },
        );
        let measured_groups = (left.response.rect.width(), right.response.rect.width());
        if (measured_groups.0 - left_width).abs() > 0.5
            || (measured_groups.1 - right_width).abs() > 0.5
        {
            ui.data_mut(|data| data.insert_temp(widths, measured_groups));
            ui.ctx().request_repaint();
        }

        // Middle: the player, centered on the whole bar. Its width comes from the last
        // frame (egui lays out in one pass).
        let id = ui.scope_id().with("player_width");
        let stored = ui
            .data(|data| data.get_temp::<f32>(id))
            .unwrap_or(PLAYER_WIDTH);
        let player_row = row_at(layout.player);
        // What the player shares its row with: the side groups on the first row, nothing
        // on a row of its own.
        let (room_left, room_right) = if layout.player == 0 {
            let right_start = if layout.right == 0 {
                right.response.rect.left()
            } else {
                player_row.right()
            };
            (left_end + gap, right_start - gap)
        } else {
            (player_row.left(), player_row.right())
        };
        // The room between the side groups: the player never draws (or takes clicks) over
        // their buttons. What the position readout may use is what is left of it beside the
        // transport's own buttons and the speed control; on a narrow window its parts are
        // left out in order of importance.
        let span = (room_right - room_left).max(0.0);
        let readout_room = (span - TRANSPORT_BUTTONS - SPEED_WIDTH).max(0.0);
        let width = stored.min(span).max(0.0);
        // Centered on the whole bar where there is room; otherwise moved clear of the side
        // groups (the left one wins when even that does not fit).
        let centered = player_row.center().x - width / 2.0;
        let x = centered.min(room_right - width).max(room_left);
        let player = Rect::from_min_size(
            egui::pos2(x, player_row.center().y - height / 2.0),
            vec2(span, height),
        );
        let drawn = ui.scope_builder(
            UiBuilder::new()
                .max_rect(player)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| self.transport(ui, readout_room, span < COMPACT_PLAYER),
        );
        // The transport measures its own content once it settled (the parts of the
        // readout that fit do not depend on this width, so it settles in a frame or two).
        let measured = drawn.inner;
        if (measured - stored).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(id, measured));
            ui.ctx().request_repaint();
        }
    }

    /// The transposition, beside the tuner: first the tuning-fork button that switches it
    /// on and off (an A/B listen; it has nothing to switch while the value is 0), then the
    /// value in semitones, then one small button for a semitone down over one for a semitone
    /// up. The written notes and the tablature stay as they are.
    fn transpose_controls(&mut self, ui: &mut egui::Ui) {
        let (value, active, down, up, transposed) =
            self.document()
                .map_or((None, false, false, false, false), |doc| {
                    let song = doc.song();
                    (
                        song.transposition(),
                        song.transpose_active(),
                        song.can_transpose(-1),
                        song.can_transpose(1),
                        song.is_transposed(),
                    )
                });
        let has_song = self.document().is_some();
        // The switch is only useful once there is a transposition to hear or bypass (also
        // when the tracks are transposed differently).
        let switchable = has_song && transposed;
        style::toolbar_group(ui, |ui| {
            // A small split pair: a semitone down over a semitone up.
            let spacing = ui.spacing().item_spacing;
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            // The pair, the value and the switch all stand as high as the value's field,
            // so their boxes line up.
            let (down, up) = icons::step_pair_high(
                ui,
                TRANSPOSE_FIELD.y,
                (
                    "Transpose down a semitone",
                    "A semitone lower",
                    has_song && down,
                ),
                (
                    "Transpose up a semitone",
                    "A semitone higher",
                    has_song && up,
                ),
            );
            if down {
                self.perform_action(Action::Plain(ActionId::TransposeDownSemitone), ui.ctx());
            }
            if up {
                self.perform_action(Action::Plain(ActionId::TransposeUpSemitone), ui.ctx());
            }
            let text = match value {
                Some(0) | None => "0".to_owned(),
                Some(step) => format!("{step:+}"),
            };
            // The value: click it to type one (drag also works), 0 to 12 semitones either
            // way. The written notes stay as they are.
            // While the value is dragged it is only shown; it becomes one edit (one undo
            // step, one playback rebuild) when the drag ends.
            let shown = value.unwrap_or(0);
            let pending_id = ui.scope_id().with("transposition_dragged");
            let mut typed = ui
                .data(|data| data.get_temp::<i32>(pending_id))
                .unwrap_or(shown);
            // DragValue also respects the theme's minimum height and text padding.
            // Keep enough width for a signed two-digit value without growing the group.
            ui.spacing_mut().interact_size = TRANSPOSE_FIELD;
            ui.spacing_mut().button_padding = vec2(2.0, 2.0);
            let field = ui.add_sized(
                TRANSPOSE_FIELD,
                egui::DragValue::new(&mut typed)
                    .range(-gscore_model::MAX_TRANSPOSE..=gscore_model::MAX_TRANSPOSE)
                    .speed(1.0)
                    .custom_formatter(|value, _| {
                        let step = value.round() as i32;
                        if step == 0 {
                            "0".to_owned()
                        } else {
                            format!("{step:+}")
                        }
                    }),
            );
            ui.ctx().accesskit_node_builder(field.id, |node| {
                node.set_label(format!("Transposition: {text} semitones"));
            });
            if field.dragged() {
                ui.data_mut(|data| data.insert_temp(pending_id, typed));
            } else {
                ui.data_mut(|data| data.remove_temp::<i32>(pending_id));
                if typed != shown {
                    if let Err(failure) =
                        self.run_command_from_window(Command::SetTransposition { semitones: typed })
                    {
                        self.status = Some(format!("Cannot transpose: {failure}"));
                    }
                    ui.ctx().request_repaint();
                }
            }
            field.on_hover_text(match value {
                Some(step) => format!("The song sounds {step:+} semitones from what is written"),
                None => "The tracks are transposed differently".to_owned(),
            });
            let tip = "Transposition";
            let fork = ui
                .add_enabled_ui(switchable, |ui| {
                    icons::toggle_button_sized(
                        ui,
                        Icon::TuningFork,
                        "Transposition",
                        tip,
                        active,
                        TRANSPOSE_FIELD,
                    )
                })
                .inner
                .on_disabled_hover_text("Transposition\nSet a transposition first");
            if fork.clicked() {
                self.perform_action(Action::Plain(ActionId::ToggleTransposition), ui.ctx());
            }
            ui.spacing_mut().item_spacing = spacing;
        });
    }

    /// Open, save, print, undo and redo.
    fn file_and_edit(&mut self, ui: &mut egui::Ui) {
        style::toolbar_group(ui, |ui| {
            if icons::toolbar_button(ui, Icon::NewSong, "New song", "New song").clicked() {
                self.new_song(ui.ctx());
            }
            if icons::toolbar_button(ui, Icon::Open, "Open", "Open a file…").clicked() {
                self.ask_open(ui.ctx());
            }
            let tip = format!("Save{}", self.key_hint(ActionId::Save));
            if icons::toolbar_button(ui, Icon::Save, "Save", &tip).clicked() {
                self.request(Request::Save, ui.ctx());
            }
            let tip = format!(
                "{}{}",
                ActionId::Print.label(),
                self.key_hint(ActionId::Print)
            );
            let print = ui
                .add_enabled_ui(self.document().is_some(), |ui| {
                    icons::toolbar_button(ui, Icon::Print, "Print", &tip)
                })
                .inner
                .on_disabled_hover_text(&tip);
            if print.clicked() {
                self.print_active(ui.ctx());
            }
        });
        let (can_undo, can_redo) = self.document().map_or((false, false), |d| {
            (d.editor().can_undo(), d.editor().can_redo())
        });
        style::toolbar_group(ui, |ui| {
            if self.action_icon(ui, Icon::Undo, ActionId::Undo, can_undo) {
                self.perform_action(Action::Plain(ActionId::Undo), ui.ctx());
            }
            if self.action_icon(ui, Icon::Redo, ActionId::Redo, can_redo) {
                self.perform_action(Action::Plain(ActionId::Redo), ui.ctx());
            }
        });
    }

    /// Zoom out, the zoom level (a click goes back to 100 %), zoom in, in the status bar.
    /// Called inside a right-to-left layout, so the parts are added in reverse.
    pub(super) fn status_zoom(&mut self, ui: &mut egui::Ui) {
        let tip = |action: ActionId| format!("{}{}", action.label(), self.key_hint(action));
        let (zoom_in, zoom_out) = (tip(ActionId::ZoomIn), tip(ActionId::ZoomOut));
        if icons::button(ui, Icon::ZoomIn, ActionId::ZoomIn.label(), &zoom_in).clicked() {
            self.view.zoom_in();
        }
        let zoom = format!("{:.0} %", self.view.zoom() * 100.0);
        let response = ui
            .add(
                egui::Button::new(RichText::new(&zoom).size(12.0))
                    .frame(false)
                    .min_size(vec2(40.0, 18.0)),
            )
            .on_hover_text(format!(
                "Back to 100 %{}\n{ZOOM_GESTURE_TIP}",
                self.key_hint(ActionId::ZoomReset)
            ));
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(zoom));
        if response.clicked() {
            self.view.set_zoom(1.0);
        }
        if icons::button(ui, Icon::ZoomOut, ActionId::ZoomOut.label(), &zoom_out).clicked() {
            self.view.zoom_out();
        }
    }

    /// Show or hide the docked panels: the palette, the song grid and the track panel.
    fn panel_toggles(&mut self, ui: &mut egui::Ui) {
        style::toolbar_group(ui, |ui| {
            let view = &mut self.view;
            for (icon, label, tip, shown) in [
                (
                    Icon::PanelLeft,
                    "Show palette",
                    "Edit palette",
                    &mut view.show_edit_panel,
                ),
                (
                    Icon::PanelBottom,
                    "Show song grid",
                    "Song grid",
                    &mut view.show_track_grid,
                ),
                (
                    Icon::PanelRight,
                    "Show track panel",
                    "Track panel",
                    &mut view.show_track_panel,
                ),
            ] {
                if icons::toggle_button(ui, icon, label, tip, *shown).clicked() {
                    *shown = !*shown;
                }
            }
        });
    }

    /// The player: play/pause, stop, where playback (or the cursor) is, and the tempo
    /// there. Returns the width it took, for centering it next frame.
    fn transport(&mut self, ui: &mut egui::Ui, readout_room: f32, compact: bool) -> f32 {
        let playing = self.playback.state() == gscore_play::PlayState::Playing;
        let has_song = self.document().is_some();
        let (metronome, count_in) = (self.playback.metronome(), self.playback.count_in());
        let looping = self.playback.loop_selection();
        let blink = self.playback.beat_blink(self.settings.blink_on_beat);
        let light = |count_in: bool| {
            let own = blink.filter(|blink| blink.count_in == count_in);
            own.map_or(crate::playback::BeatLight::Off, |blink| blink.light)
        };
        // Looping needs no selection: the whole song repeats then.
        let can_loop = has_song;
        let (mut toggle_metronome, mut toggle_count_in, mut toggle_loop) = (false, false, false);
        let (mut to_start, mut previous, mut next, mut to_end) = (false, false, false, false);
        let start = ui.cursor().left();
        style::toolbar_group(ui, |ui| {
            if !compact
                && ui
                    .add_enabled_ui(has_song, |ui| {
                        icons::toolbar_button(ui, Icon::ToStart, "Go to start", "First bar")
                    })
                    .inner
                    .on_disabled_hover_text("First bar")
                    .clicked()
            {
                to_start = true;
            }
            if ui
                .add_enabled_ui(has_song, |ui| {
                    icons::toolbar_button(ui, Icon::PreviousBar, "Previous bar", "Previous bar")
                })
                .inner
                .on_disabled_hover_text("Previous bar")
                .clicked()
            {
                previous = true;
            }
            let (icon, label) = if playing {
                (Icon::Pause, "Pause")
            } else {
                (Icon::Play, "Play")
            };
            let tip = label;
            let play = ui
                .add_enabled_ui(has_song, |ui| icons::toolbar_button(ui, icon, label, tip))
                .inner
                .on_disabled_hover_text(tip);
            if play.clicked() {
                self.play_pause();
            }
            let tip = format!("Stop{}", self.key_hint(ActionId::Stop));
            let stop = ui
                .add_enabled_ui(has_song, |ui| {
                    icons::toolbar_button(ui, Icon::Stop, "Stop", &tip)
                })
                .inner
                .on_disabled_hover_text(&tip);
            if stop.clicked() {
                self.stop_playback();
            }
            if ui
                .add_enabled_ui(has_song, |ui| {
                    icons::toolbar_button(ui, Icon::NextBar, "Next bar", "Next bar")
                })
                .inner
                .on_disabled_hover_text("Next bar")
                .clicked()
            {
                next = true;
            }
            if !compact
                && ui
                    .add_enabled_ui(has_song, |ui| {
                        icons::toolbar_button(ui, Icon::ToEnd, "Go to end", "Last bar")
                    })
                    .inner
                    .on_disabled_hover_text("Last bar")
                    .clicked()
            {
                to_end = true;
            }
            let metronome_clicked = ui
                .add_enabled_ui(has_song, |ui| {
                    icons::toggle_button_blinking(
                        ui,
                        Icon::Metronome,
                        "Metronome",
                        "Metronome",
                        metronome,
                        light(false),
                    )
                })
                .inner
                .on_disabled_hover_text("Metronome")
                .clicked();
            if metronome_clicked {
                toggle_metronome = true;
            }
            // The count-in switch, with a slim arrow beside it for its length and whether
            // a loop is counted in again.
            let count_in_clicked = ui
                .scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let clicked = ui
                        .add_enabled_ui(has_song, |ui| {
                            icons::toggle_button_blinking(
                                ui,
                                Icon::CountIn,
                                "Count-in",
                                "Count-in",
                                count_in,
                                light(true),
                            )
                        })
                        .inner
                        .on_disabled_hover_text("Count-in")
                        .clicked();
                    self.count_in_options(ui);
                    clicked
                })
                .inner;
            if count_in_clicked {
                toggle_count_in = true;
            }
            if ui
                .add_enabled_ui(can_loop, |ui| {
                    icons::toggle_button(ui, Icon::Loop, "Loop selection", "Loop", looping)
                })
                .inner
                .on_disabled_hover_text("Loop")
                .clicked()
            {
                toggle_loop = true;
            }
            let back = self.settings.return_on_stop;
            if icons::toggle_button(
                ui,
                Icon::ReturnOnStop,
                "Return on Stop",
                "Return on Stop: Stop puts the cursor back where playback started (or \
                 where a click moved it while playing). Off, it stays on the last played \
                 beat",
                back,
            )
            .clicked()
            {
                self.settings.return_on_stop = !back;
            }
            // The position, measure and tempo are the first to go when the window is too
            // narrow for them; the transport's own buttons always stay.
            self.position_readout(ui, readout_room);
            ui.add_space(4.0);
            self.speed_trainer_button(ui);
            self.speed_control(ui);
        });
        if to_start {
            self.go_to_start();
        }
        if previous {
            self.previous_bar();
        }
        if next {
            self.next_bar();
        }
        if to_end {
            self.go_to_end();
        }
        if toggle_metronome {
            self.set_metronome(!metronome);
        }
        if toggle_count_in {
            self.set_count_in(!count_in);
        }
        if toggle_loop {
            self.set_loop_selection(!looping);
        }
        // The SoundFont loading progress shows in the status bar (the toolbar keeps its
        // width steady, so its buttons do not move while it loads).
        if let Some(error) = self.playback.new_error() {
            self.notice = Some(error);
        }
        if playing {
            // Keep the position moving.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        ui.min_rect().right() - start
    }

    /// The slim arrow beside the count-in switch and the menu it opens: the count-in's
    /// length and whether a loop is counted in again (the same as Settings › Metronome).
    fn count_in_options(&mut self, ui: &mut egui::Ui) {
        let height = icons::BUTTON.y;
        let arrow = dropdown_arrow(ui, height);
        ui.ctx()
            .accesskit_node_builder(arrow.id, |node| node.set_label("Count-in options"));
        let arrow = arrow.on_hover_text("Count-in options");
        let mut bars = self.playback.count_in_bars();
        let mut loops = self.playback.count_in_loops();
        let mut blink = self.settings.blink_on_beat;
        egui::Popup::menu(&arrow)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(200.0);
                ui.label(RichText::new("Count-in length").weak());
                for choice in 1..=gscore_play::MAX_COUNT_IN_BARS {
                    ui.radio_value(
                        &mut bars,
                        choice,
                        super::settings_window::bars_label(choice),
                    );
                }
                ui.separator();
                ui.checkbox(&mut loops, "Every time a loop starts")
                    .on_hover_text("Count in again each time a loop starts over");
                ui.checkbox(&mut blink, "Blink on the beat").on_hover_text(
                    "The metronome's button lights up on every beat, more on the first of a bar; \
                     during a count-in the count-in's button does",
                );
            });
        if bars != self.playback.count_in_bars() {
            self.playback.set_count_in_bars(bars);
        }
        if loops != self.playback.count_in_loops() {
            self.playback.set_count_in_loops(loops);
        }
        if blink != self.settings.blink_on_beat {
            self.settings.blink_on_beat = blink;
            self.save_settings();
        }
    }

    /// The speed trainer's button, left of the speed: highlighted while the trainer is
    /// on; a click opens its settings.
    fn speed_trainer_button(&mut self, ui: &mut egui::Ui) {
        let trainer = self.playback.trainer();
        let response = icons::toggle_button(
            ui,
            Icon::SpeedTrainer,
            "Speed trainer",
            "Speed trainer",
            trainer.enabled,
        );
        let mut changed = trainer;
        egui::Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(240.0);
                ui.set_max_width(240.0);
                speed_trainer_ui(ui, &mut changed, self.playback.trainer_passes());
            });
        if changed != trainer {
            self.set_speed_trainer(changed);
        }
    }

    /// How fast the song is played: a part of the written tempo in percent, or one tempo
    /// throughout in BPM, as Guitar Pro has it. The field takes either typed (a click edits it,
    /// a drag changes it), the arrow beside it lists the usual ones.
    fn speed_control(&mut self, ui: &mut egui::Ui) {
        let tokens = style::tokens(ui);
        let speed = self.playback.speed();
        let trainer = self.playback.trainer();
        // A recording or video that plays along sets the tempo.
        let follows_media = self.playback.follows_media();
        let tab = self.tabs.get(self.active);
        let own = tab.map_or(120, |tab| tab.document.song().tempo());
        let has_song = tab.is_some();
        let fixed = tab
            .and_then(|tab| tab.fixed_tempo)
            .filter(|_| !follows_media);
        // The speed trainer may have raised it.
        let shown = match fixed {
            Some(bpm) => Pace::Bpm((bpm as f32 * speed).round() as u32),
            None => Pace::Speed(speed),
        };
        let shown_speed = Pace::Speed(speed);
        let locked = follows_media.then(|| {
            if self.follows_silent_video() {
                "The video sets the tempo. Close its window to choose a fixed one."
            } else {
                "The recording or video sets the tempo. Mute it to choose a fixed one."
            }
        });
        let mut chosen = None;
        // Blue while playback is not at the written tempo, so a changed speed shows at a
        // glance and not only in the number.
        let altered = fixed.is_some() || off_tempo(speed);
        let (response, list) = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().interact_size.x = if fixed.is_some() { 62.0 } else { 46.0 };
                if altered {
                    let visuals = ui.visuals_mut();
                    visuals.override_text_color = Some(tokens.accent);
                    for widget in [
                        &mut visuals.widgets.inactive,
                        &mut visuals.widgets.hovered,
                        &mut visuals.widgets.active,
                        &mut visuals.widgets.open,
                    ] {
                        widget.fg_stroke.color = tokens.accent;
                    }
                }
                let typed = pace_field(ui, shown, has_song && !follows_media, &mut chosen);
                // A slim arrow beside the number opens the list.
                let list = dropdown_arrow(ui, ui.spacing().interact_size.y);
                (typed, list)
            })
            .inner;
        egui::Popup::menu(&list)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
                let speeds = crate::playback::SPEED_CHOICES.map(Pace::Speed);
                pace_row(
                    ui,
                    "Speed",
                    &speeds,
                    shown_speed,
                    fixed.is_none(),
                    &mut chosen,
                );
                ui.add_space(6.0);
                let tempos: Vec<Pace> = offered_tempos(own).into_iter().map(Pace::Bpm).collect();
                let tempo = Pace::Bpm(fixed.unwrap_or(own));
                ui.add_enabled_ui(has_song && locked.is_none(), |ui| {
                    pace_row(
                        ui,
                        "Fixed tempo",
                        &tempos,
                        tempo,
                        fixed.is_some(),
                        &mut chosen,
                    );
                });
                if let Some(why) = locked {
                    ui.set_max_width(ui.min_rect().width());
                    let why = egui::Label::new(RichText::new(why).weak().small());
                    ui.add(why.wrap().halign(Align::LEFT));
                }
            });
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label("Playback speed"));
        ui.ctx()
            .accesskit_node_builder(list.id, |node| node.set_label("Speed steps"));
        list.on_hover_text("Speeds and fixed tempos");
        let mut tip = if fixed.is_some() {
            "Fixed tempo: the song's tempo changes are left aside. Type “100 %” for the written \
             tempo"
                .to_owned()
        } else if let Some(why) = locked {
            format!("Playback speed. {why}")
        } else {
            "Playback speed. Type “90 bpm” for one tempo throughout".to_owned()
        };
        if trainer.enabled {
            tip.push_str(&format!(
                "\nSpeed trainer: +{} % every {} passes, up to {:.0} %",
                trainer.step,
                trainer.every,
                trainer.target * 100.0
            ));
        }
        response.on_hover_text(tip);
        match chosen {
            Some(Pace::Speed(speed)) => self.play_at_speed(speed),
            Some(Pace::Bpm(bpm)) => self.set_fixed_tempo(Some(bpm)),
            None => {}
        }
    }

    /// The time (or the selection's time), the measure being played (or the cursor's), how
    /// full it is and its tempo.
    fn position_readout(&mut self, ui: &mut egui::Ui, room: f32) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let fixed_tempo = tab.fixed_tempo;
        let document = &mut tab.document;
        let timeline = document.timeline();
        let selection = tab.selection;
        let state = self.playback.state();
        let song = document.song();
        let cursor = document.editor().cursor();
        // Playing, paused or counting in: where the player is. Stopped: the cursor's beat,
        // which is where Play starts (the measure readout shows the cursor's measure too).
        let tick = timeline.as_deref().map(|timeline| {
            if state != gscore_play::PlayState::Stopped || self.playback.count_in_pending() {
                self.playback.position()
            } else {
                let at = BeatPosition {
                    staff: cursor.staff,
                    track: cursor.track,
                    measure: cursor.measure,
                    voice: cursor.voice,
                    beat: cursor.beat,
                };
                timeline.tick_of(song, at).unwrap_or(0)
            }
        });
        let (elapsed, total) = match (timeline.as_deref(), tick) {
            (Some(timeline), Some(tick)) => playback_times(
                timeline,
                tick,
                selection,
                state == gscore_play::PlayState::Playing,
            ),
            _ => (0, 0),
        };
        let measure = self
            .playback
            .current_measure()
            .unwrap_or_else(|| document.editor().cursor().measure.get().saturating_add(1));
        let tokens = style::tokens(ui);
        // The readout's parts go in order of importance, each only when `room` (what the
        // toolbar has, beside the speed control) holds it: the time, the measure, how full
        // the bar is, and the tempo.
        let mut used = 0.0_f32;
        let mut fits = |width: f32| {
            let ok = used + width <= room;
            if ok {
                used += width;
            }
            ok
        };
        ui.add_space(4.0);
        if !fits(READOUT_TIME) {
            return;
        }
        time_readout(ui, elapsed, total);
        ui.add_space(10.0);
        if !fits(READOUT_MEASURE) {
            return;
        }
        // Painted, not a Label, so screen readers get "Measure 3" rather than "3 / 12".
        let label = format!("Measure {measure}");
        let text = format!("{measure} / {}", song.measure_count());
        let font = FontId::new(13.0, FontFamily::Name(crate::fonts::BOLD.into()));
        let galley = ui.painter().layout_no_wrap(text, font, tokens.text);
        let (rect, response) =
            ui.allocate_exact_size(vec2(MEASURE_WIDTH, galley.size().y), Sense::hover());
        ui.painter().galley(rect.min, galley, tokens.text);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
        response.on_hover_text("Measure");
        // How full that bar is in the cursor's track and voice.
        if fits(READOUT_FILL)
            && let Some(fill) = bar_fill(
                song,
                cursor.track,
                MeasureIndex::new(measure.saturating_sub(1)),
                cursor.voice,
            )
        {
            ui.add_space(10.0);
            fill_readout(ui, &fill);
        } else {
            return;
        }
        if !fits(READOUT_TEMPO) {
            return;
        }
        // The tempo in effect there, including changes on a beat (as playback has them);
        // a fixed tempo leaves them aside, and the speed applies on top. The readout shows
        // the tempo that is heard.
        let written = match (timeline.as_deref(), tick) {
            (Some(timeline), Some(tick)) => timeline.bpm_at(tick),
            _ => song.tempo(),
        };
        let base = if self.playback.follows_media() {
            written
        } else {
            fixed_tempo.unwrap_or(written)
        };
        let heard = (base as f32 * self.playback.speed()).round();
        let tempo = if heard.is_finite() {
            heard.clamp(1.0, 1_000_000.0) as u32
        } else {
            base
        };
        ui.add_space(10.0);
        ui.allocate_ui_with_layout(
            vec2(TEMPO_WIDTH, 20.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (rect, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                // A quarter note from the music font (SMuFL `metNoteQuarterUp`).
                tiles::music_glyph(
                    ui.painter(),
                    egui::pos2(rect.center().x, rect.bottom() - 5.0),
                    "\u{ECA5}",
                    15.0,
                    tokens.text_weak,
                );
                ui.label(
                    RichText::new(format!("= {tempo}"))
                        .size(12.0)
                        .color(tokens.text_weak),
                )
                .on_hover_text("Tempo");
            },
        );
        ui.add_space(6.0);
    }
}

/// The position and total length, in microseconds, for the time readout at `tick` (the
/// player's position, or the cursor's while stopped). Both come from the same timeline (the
/// sequence's ticks and tempo are the same). With a measure selection the total is the
/// selection's length and the position is measured from its first measure — but only while
/// playback is inside it. Once playback leaves the selection the whole song's time is shown,
/// so the clock never freezes at the selection's end.
pub(super) fn playback_times(
    timeline: &Timeline,
    tick: u64,
    selection: Option<MeasureSelection>,
    playing: bool,
) -> (u64, u64) {
    let played = timeline.micros_at(tick);
    let whole = (played, timeline.micros());
    let Some(selection) = selection else {
        return whole;
    };
    let Some((start_tick, end_tick)) = timeline.measure_range(selection.start(), selection.end())
    else {
        return whole;
    };
    let start = timeline.micros_at(start_tick);
    let total = timeline.micros_at(end_tick).saturating_sub(start);
    // A stale selection must not stop the clock when playback goes on past it, or starts
    // before it.
    if playing && (played < start || played >= start.saturating_add(total)) {
        return whole;
    }
    (played.saturating_sub(start).min(total), total)
}

/// "00:00" (or "103:20" for very long songs) from microseconds.
pub(super) fn time_text(micros: u64) -> String {
    let seconds = micros / 1_000_000;
    let minutes = seconds / 60;
    let seconds = seconds % 60;
    format!("{minutes:02}:{seconds:02}")
}

/// Time text painted as the player paints it (the transport and the sync strip):
/// the bold font, the same size, and a fixed width so a counting clock does not shift it.
pub(super) fn time_text_readout(ui: &mut egui::Ui, text: &str, label: &str) -> egui::Response {
    let tokens = style::tokens(ui);
    let font = FontId::new(12.0, FontFamily::Name(crate::fonts::BOLD.into()));
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, tokens.text_weak);
    let (rect, response) =
        ui.allocate_exact_size(vec2(TIME_WIDTH, galley.size().y), Sense::hover());
    ui.painter().galley(rect.min, galley, tokens.text_weak);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
    response
}

/// The time position and total, painted (with one accessible label).
fn time_readout(ui: &mut egui::Ui, elapsed: u64, total: u64) {
    let elapsed_text = time_text(elapsed);
    let total_text = time_text(total);
    let text = format!("{elapsed_text} / {total_text}");
    let label = format!("Time {elapsed_text} of {total_text}");
    time_text_readout(ui, &text, &label).on_hover_text("Time");
}

/// " (Ctrl+Z)": the keys `keymap` binds to `action`, for a tooltip; empty if none.
pub(super) fn key_hint(keymap: &gscore_edit::Keymap, action: ActionId) -> String {
    let keys: Vec<String> = keymap
        .keys_for(action)
        .iter()
        .map(|chord| keymap.label(chord))
        .collect();
    if keys.is_empty() {
        String::new()
    } else {
        format!(" ({})", keys.join(", "))
    }
}

/// The first key `keymap` binds to `action`, as a menu shows it ("" when none). A menu shows
/// one key, as menus do; the tooltips and the shortcut list show them all.
pub(super) fn menu_shortcut(keymap: &gscore_edit::Keymap, action: ActionId) -> String {
    keymap
        .keys_for(action)
        .first()
        .map(|chord| keymap.label(chord))
        .unwrap_or_default()
}

/// How full a bar is, against its time signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BarFill {
    /// The notes' length in beats of the time signature ("5.5"), and the beats in the bar.
    pub(super) beats: String,
    pub(super) of: u8,
    pub(super) state: FillState,
}

/// Under, exactly at, or over the bar's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FillState {
    Under,
    Full,
    Over,
}

/// How full `measure` is in `track` and `voice`; `None` if there is no such voice or its
/// lengths cannot be read.
pub(super) fn bar_fill(
    song: &gscore_model::Song,
    track: gscore_model::TrackIndex,
    measure: MeasureIndex,
    voice: gscore_model::VoiceIndex,
) -> Option<BarFill> {
    let view = song.track(track)?.measure(measure)?;
    let signature = view.time_signature().ok()?;
    let total = view.voice(voice)?.total_duration().ok()?;
    let bar = signature.measure_length();
    // Compare the fractions exactly: total.n / total.d against bar.n / bar.d.
    let left = u128::from(total.numerator()) * u128::from(bar.denominator());
    let right = u128::from(bar.numerator()) * u128::from(total.denominator());
    let state = match left.cmp(&right) {
        // A pickup bar is short on purpose.
        std::cmp::Ordering::Less if song.pickup() && measure.get() == 0 => FillState::Full,
        std::cmp::Ordering::Less => FillState::Under,
        std::cmp::Ordering::Equal => FillState::Full,
        std::cmp::Ordering::Greater => FillState::Over,
    };
    // In beats of the signature: the length in whole notes times the lower number.
    let numerator = u128::from(total.numerator()) * u128::from(signature.denominator());
    let denominator = u128::from(total.denominator()).max(1);
    Some(BarFill {
        beats: beats_text(numerator, denominator),
        of: signature.numerator(),
        state,
    })
}

/// `numerator / denominator` as "4", "5.5" or "3.33" (at most two decimals).
pub(super) fn beats_text(numerator: u128, denominator: u128) -> String {
    let whole = numerator / denominator;
    let rest = numerator % denominator;
    if rest == 0 {
        return whole.to_string();
    }
    // Hundredths, rounded half up.
    let hundredths = (rest * 200 / denominator).div_ceil(2);
    let (whole, hundredths) = if hundredths >= 100 {
        (whole + 1, hundredths - 100)
    } else {
        (whole, hundredths)
    };
    if hundredths == 0 {
        return whole.to_string();
    }
    let text = format!("{whole}.{hundredths:02}");
    text.trim_end_matches('0').to_owned()
}

/// "4 / 4" with a green check mark, "5.5 / 4" with a red cross, or "3 / 4" alone.
fn fill_readout(ui: &mut egui::Ui, fill: &BarFill) {
    let tokens = style::tokens(ui);
    let (ink, label) = match fill.state {
        FillState::Full => (
            tokens.text,
            format!("Bar full: {} of {} beats", fill.beats, fill.of),
        ),
        FillState::Over => (
            FILL_RED,
            format!("Bar too long: {} of {} beats", fill.beats, fill.of),
        ),
        FillState::Under => (
            tokens.text_weak,
            format!("Bar not full yet: {} of {} beats", fill.beats, fill.of),
        ),
    };
    let text = format!("{} / {}", fill.beats, fill.of);
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(12.0), ink);
    let icon = 12.0;
    let gap = 5.0;
    let size = vec2(galley.size().x + gap + icon, galley.size().y.max(icon));
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let text_top = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(rect.left(), text_top), galley.clone(), ink);
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.right() - icon / 2.0, rect.center().y),
        vec2(icon, icon),
    );
    match fill.state {
        FillState::Full => paint_check(ui.painter(), icon_rect, FILL_GREEN),
        FillState::Over => paint_cross(ui.painter(), icon_rect, FILL_RED),
        FillState::Under => {}
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
    response.on_hover_text("Bar fill");
}

/// The full bar's check mark and the overfull bar's cross.
const FILL_GREEN: egui::Color32 = egui::Color32::from_rgb(0x3F, 0xB9, 0x50);
const FILL_RED: egui::Color32 = egui::Color32::from_rgb(0xF2, 0x55, 0x4D);

fn paint_check(painter: &egui::Painter, rect: Rect, ink: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, ink);
    let a = egui::pos2(rect.left() + 1.0, rect.center().y + 0.5);
    let b = egui::pos2(rect.left() + rect.width() * 0.4, rect.bottom() - 1.5);
    let c = egui::pos2(rect.right() - 0.5, rect.top() + 1.5);
    painter.add(egui::Shape::line(vec![a, b, c], stroke));
}

fn paint_cross(painter: &egui::Painter, rect: Rect, ink: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, ink);
    let r = rect.shrink(1.5);
    painter.line_segment([r.left_top(), r.right_bottom()], stroke);
    painter.line_segment([r.right_top(), r.left_bottom()], stroke);
}

/// Whether `speed` differs from the written tempo as the speed control shows it (whole
/// percent): the number turns blue then.
pub(super) fn off_tempo(speed: f32) -> bool {
    (speed * 100.0).round() != 100.0
}

/// A speed (1 = 100 %) typed or dragged in whole percent, within the playback speed's
/// range.
fn percent_value(speed: &mut f32) -> egui::DragValue<'_> {
    let (low, high) = crate::playback::SPEED_RANGE;
    egui::DragValue::from_get_set(move |typed| {
        if let Some(percent) = typed {
            *speed = (percent / 100.0) as f32;
        }
        (f64::from(*speed) * 100.0).round()
    })
    .range(f64::from(low) * 100.0..=f64::from(high) * 100.0)
    .speed(1.0)
    .fixed_decimals(0)
    .suffix(" %")
}

/// How fast a song is played.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pace {
    /// A part of the written tempo (1 = 100 %).
    Speed(f32),
    /// One tempo throughout, in quarters a minute.
    Bpm(u32),
}

impl Pace {
    /// `value` percent or BPM, within what can be played. A BPM out of range is none, so that
    /// "100" can be typed digit by digit.
    fn of(value: f64, bpm: bool) -> Option<Pace> {
        if bpm {
            let (low, high) = crate::playback::FIXED_TEMPO_RANGE;
            let value = value.round();
            let fits = (f64::from(low)..=f64::from(high)).contains(&value);
            fits.then_some(Pace::Bpm(value as u32))
        } else {
            let (low, high) = crate::playback::SPEED_RANGE;
            value
                .is_finite()
                .then(|| Pace::Speed(((value / 100.0) as f32).clamp(low, high)))
        }
    }

    /// What is typed: a number in its unit, or without one in that of the field (`bpm`).
    fn typed(text: &str, bpm: bool) -> Option<Pace> {
        let text = text.trim().to_lowercase();
        let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit());
        let unit = text.get(digits.len()..).unwrap_or_default().trim();
        let bpm = match unit {
            "" => bpm,
            "%" => false,
            "b" | "bp" | "bpm" => true,
            _ => return None,
        };
        Pace::of(digits.replace(',', ".").parse().ok()?, bpm)
    }
}

/// The number of `pace`, typed or dragged; puts what it becomes into `chosen`. A typed "90 bpm"
/// or "80 %" changes the unit as well (only with `units`).
fn pace_field(
    ui: &mut egui::Ui,
    pace: Pace,
    units: bool,
    chosen: &mut Option<Pace>,
) -> egui::Response {
    let bpm = matches!(pace, Pace::Bpm(_));
    // What it is now, known to the field at once: it drops the text being typed when its value
    // is another one in the next frame.
    let now = std::cell::Cell::new(pace);
    let field = egui::DragValue::from_get_set(|value| {
        if let Some(dragged) = value.and_then(|value| Pace::of(value, bpm)) {
            now.set(dragged);
        }
        match now.get() {
            Pace::Speed(speed) => (f64::from(speed) * 100.0).round(),
            Pace::Bpm(bpm) => f64::from(bpm),
        }
    })
    .speed(1.0)
    .fixed_decimals(0)
    .suffix(if bpm { " BPM" } else { " %" })
    .custom_parser(|text| {
        let typed = Pace::typed(text, bpm)?;
        if units || matches!(typed, Pace::Bpm(_)) == bpm {
            now.set(typed);
        }
        None
    });
    let response = ui.add(field);
    if now.get() != pace {
        *chosen = Some(now.get());
    }
    response
}

/// The fixed tempos offered for a song at `own` BPM: half of it, three quarters, itself and a
/// quarter more, those beside its own in steps of 5.
fn offered_tempos(own: u32) -> Vec<u32> {
    let (low, high) = crate::playback::FIXED_TEMPO_RANGE;
    let part = |share: f32| ((own as f32 * share / 5.0).round() * 5.0) as u32;
    let mut offered = vec![part(0.5), part(0.75), own, part(1.25)];
    offered.retain(|bpm| (low..=high).contains(bpm));
    offered.sort_unstable();
    offered.dedup();
    offered
}

/// One pace to choose in the speed's menu, filled when it is the one that plays (`on`).
fn pace_tile(ui: &mut egui::Ui, pace: Pace, on: bool) -> egui::Response {
    let tokens = style::tokens(ui);
    let (text, name) = match pace {
        Pace::Speed(speed) => {
            let text = format!("{:.0} %", speed * 100.0);
            (text.clone(), text)
        }
        Pace::Bpm(bpm) => (bpm.to_string(), format!("{bpm} BPM")),
    };
    let (fill, ink) = if on {
        (tokens.accent, egui::Color32::WHITE)
    } else {
        (tokens.control, tokens.text)
    };
    let tile = egui::Button::new(RichText::new(text).color(ink))
        .fill(fill)
        .frame(true)
        .min_size(vec2(50.0, 26.0));
    let tile = ui.add(tile);
    tile.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &name));
    tile
}

/// How many paces stand side by side in the speed's menu.
const PACES_IN_ROW: usize = 4;

/// A part of the speed's menu: its title, the paces `offered` as tiles, and after the last of
/// them a field for any other, which shows `now`. `active`: this kind is the one that plays.
fn pace_row(
    ui: &mut egui::Ui,
    title: &str,
    offered: &[Pace],
    now: Pace,
    active: bool,
    chosen: &mut Option<Pace>,
) {
    let tokens = style::tokens(ui);
    ui.label(RichText::new(title).weak().small());
    let same = |pace: &Pace| match (*pace, now) {
        (Pace::Speed(a), Pace::Speed(b)) => (a - b).abs() < 1e-4,
        (a, b) => a == b,
    };
    let tiles = |ui: &mut egui::Ui, paces: &[Pace], chosen: &mut Option<Pace>| {
        for pace in paces {
            let on = active && same(pace);
            if pace_tile(ui, *pace, on).clicked() {
                *chosen = Some(*pace);
                ui.close();
            }
        }
    };
    let rows = offered.len().div_ceil(PACES_IN_ROW);
    let above = rows.saturating_sub(1).saturating_mul(PACES_IN_ROW);
    let (above, last) = offered.split_at_checked(above).unwrap_or((&[], offered));
    for row in above.chunks(PACES_IN_ROW) {
        ui.horizontal(|ui| tiles(ui, row, chosen));
    }
    ui.horizontal(|ui| {
        tiles(ui, last, chosen);
        // A menu's buttons have no ground of their own; this one is a field to type in.
        let other = active && !offered.iter().any(same);
        let visuals = ui.visuals_mut();
        let ground = visuals.extreme_bg_color;
        let widgets = &mut visuals.widgets;
        for widget in [&mut widgets.inactive, &mut widgets.hovered] {
            widget.weak_bg_fill = ground;
            widget.bg_stroke =
                egui::Stroke::new(1.0, if other { tokens.accent } else { tokens.line });
        }
        ui.spacing_mut().interact_size = vec2(74.0, 26.0);
        let field = pace_field(ui, now, false, chosen);
        let name = match now {
            Pace::Speed(_) => "Speed in percent",
            Pace::Bpm(_) => "Fixed tempo in BPM",
        };
        ui.ctx()
            .accesskit_node_builder(field.id, |node| node.set_label(name));
        let done = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        field.on_hover_text("Any other: click to type, or drag");
        if done {
            ui.close();
        }
    });
}

/// The speed trainer's settings: on or off, how often and how much faster, and the top.
fn speed_trainer_ui(ui: &mut egui::Ui, trainer: &mut crate::playback::SpeedTrainer, passes: u32) {
    ui.checkbox(&mut trainer.enabled, "Raise the speed while a loop plays");
    ui.add_enabled_ui(trainer.enabled, |ui| {
        ui.horizontal(|ui| {
            ui.label("Every");
            let every = ui.add(egui::DragValue::new(&mut trainer.every).range(1..=32));
            ui.ctx()
                .accesskit_node_builder(every.id, |node| node.set_label("Passes per step"));
            ui.label(if trainer.every == 1 {
                "pass:"
            } else {
                "passes:"
            });
            ui.add(
                egui::DragValue::new(&mut trainer.step)
                    .range(1..=20)
                    .prefix("+")
                    .suffix(" %"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Up to");
            let top = ui.add(percent_value(&mut trainer.target));
            ui.ctx()
                .accesskit_node_builder(top.id, |node| node.set_label("Top speed"));
        });
        ui.label(
            RichText::new(format!(
                "Starts at the speed beside this button. A pass is one round of Loop \
                 selection. {passes} since the last step."
            ))
            .weak(),
        );
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use gscore_model::testing::{self, GUITAR_6};
    use gscore_model::{BeatIndex, BeatPosition, MeasureIndex, NoteValue, TrackIndex, VoiceIndex};
    use gscore_play::{PPQ, Timeline};

    use super::{
        FillState, ToolbarRows, bar_fill, beats_text, off_tempo, playback_times, time_text,
    };
    use crate::state::MeasureSelection;

    #[test]
    fn the_fixed_tempos_offered_follow_the_songs_own() {
        assert_eq!(super::offered_tempos(120), [60, 90, 120, 150]);
        assert_eq!(super::offered_tempos(200), [100, 150, 200, 250]);
        assert_eq!(super::offered_tempos(97), [50, 75, 97, 120]);
        // Only what can be chosen.
        assert_eq!(super::offered_tempos(30), [25, 30, 40]);
        assert_eq!(super::offered_tempos(380), [190, 285, 380]);
    }

    #[test]
    fn a_narrow_toolbar_puts_its_groups_on_rows_of_their_own() {
        let one = ToolbarRows {
            right: 0,
            player: 0,
        };
        assert_eq!(ToolbarRows::fit(1400.0, 300.0, 170.0, 8.0), one);
        // Before the groups were measured: one row.
        assert_eq!(ToolbarRows::fit(390.0, 0.0, 0.0, 8.0), one);
        // A phone on its side: the side groups fit, the player goes below them.
        assert_eq!(
            ToolbarRows::fit(700.0, 300.0, 170.0, 8.0),
            ToolbarRows {
                right: 0,
                player: 1
            }
        );
        // Upright: one group per row, the player in the middle.
        assert_eq!(
            ToolbarRows::fit(390.0, 300.0, 170.0, 8.0),
            ToolbarRows {
                right: 2,
                player: 1
            }
        );
    }

    fn at(beat: usize) -> BeatPosition {
        BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        }
    }

    fn fill(song: &gscore_model::Song) -> (String, u8, FillState) {
        let fill = bar_fill(
            song,
            TrackIndex::new(0),
            MeasureIndex::new(0),
            VoiceIndex::new(0),
        )
        .unwrap();
        (fill.beats, fill.of, fill.state)
    }

    #[test]
    fn a_bar_is_full_short_or_too_long() {
        // Four quarter rests in 4/4.
        let mut song = testing::song(&[GUITAR_6], 1).unwrap();
        assert_eq!(fill(&song), ("4".to_owned(), 4, FillState::Full));

        let _deleted = song.delete_beat(at(3)).unwrap();
        assert_eq!(fill(&song), ("3".to_owned(), 4, FillState::Under));

        let quarter = NoteValue::new(4, 0, None).unwrap();
        let eighth = NoteValue::new(8, 0, None).unwrap();
        let _quarter = song.insert_beat(at(3), quarter).unwrap();
        let _eighth = song.insert_beat(at(4), eighth).unwrap();
        assert_eq!(fill(&song), ("4.5".to_owned(), 4, FillState::Over));

        let dotted = NoteValue::new(4, 1, None).unwrap();
        let _longer = song.set_duration(at(4), dotted).unwrap();
        assert_eq!(fill(&song), ("5.5".to_owned(), 4, FillState::Over));
    }

    #[test]
    fn beats_are_written_with_at_most_two_decimals() {
        assert_eq!(beats_text(4, 1), "4");
        assert_eq!(beats_text(11, 2), "5.5");
        assert_eq!(beats_text(10, 3), "3.33");
        assert_eq!(beats_text(1, 4), "0.25");
        assert_eq!(beats_text(1999, 1000), "2");
    }

    #[test]
    fn there_is_no_fill_for_a_missing_voice() {
        let song = testing::song(&[GUITAR_6], 1).unwrap();
        assert_eq!(
            bar_fill(
                &song,
                TrackIndex::new(0),
                MeasureIndex::new(0),
                VoiceIndex::new(5)
            ),
            None
        );
    }

    #[test]
    fn times_are_written_as_minutes_and_seconds() {
        assert_eq!(time_text(0), "00:00");
        assert_eq!(time_text(9_000_000), "00:09");
        assert_eq!(time_text(65_000_000), "01:05");
        assert_eq!(time_text(6_000_000_000), "100:00");
    }

    #[test]
    fn a_measure_selection_sets_the_total_and_the_position_origin() {
        // Four 4/4 bars at 120 BPM: two seconds each.
        let song = testing::song(&[GUITAR_6], 4).unwrap();
        let timeline = Timeline::new(&song).unwrap();
        let selection = MeasureSelection::new(1).to(2);
        let bar = u64::from(PPQ).saturating_mul(4);

        let (elapsed, total) = playback_times(&timeline, 0, Some(selection), false);
        assert_eq!((elapsed, total), (0, 4_000_000));

        // One bar into the selection: two seconds elapsed.
        let (elapsed, total) =
            playback_times(&timeline, bar.saturating_mul(2), Some(selection), true);
        assert_eq!((elapsed, total), (2_000_000, 4_000_000));

        // After the selection the whole song's time takes over instead of freezing at the
        // selection's end.
        let (elapsed, total) =
            playback_times(&timeline, bar.saturating_mul(3), Some(selection), true);
        assert_eq!((elapsed, total), (6_000_000, 8_000_000));
        let (elapsed, total) =
            playback_times(&timeline, bar.saturating_mul(3), Some(selection), false);
        assert_eq!((elapsed, total), (4_000_000, 4_000_000));

        // Before the selection, while playing, the whole song is shown too.
        let (elapsed, total) = playback_times(&timeline, 0, Some(selection), true);
        assert_eq!((elapsed, total), (0, 8_000_000));

        let (elapsed, total) = playback_times(&timeline, bar, None, true);
        assert_eq!((elapsed, total), (2_000_000, 8_000_000));
    }

    #[test]
    fn a_speed_off_the_written_tempo_is_marked() {
        // 100 % reads as the written tempo (the control shows whole percent).
        assert!(!off_tempo(1.0));
        assert!(!off_tempo(0.999_9));
        assert!(!off_tempo(1.000_4));
        // Anything the control shows as another number is marked.
        assert!(off_tempo(0.25));
        assert!(off_tempo(0.9));
        assert!(off_tempo(1.1));
        assert!(off_tempo(1.5));
    }
}
