//! Small monochrome icons drawn with the painter (GuitarScore's own work, no third-party
//! assets or fonts): toolbar actions, so the app does not depend on an icon set.

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2, pos2, vec2};
use gscore_model::InstrumentSymbol;

use crate::playback::BeatLight;

/// The icons the app draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Icon {
    /// Play triangle.
    Play,
    /// Pause bars.
    Pause,
    /// Stop square.
    Stop,
    /// Metronome.
    Metronome,
    /// Count-in (counting numbers in a box).
    CountIn,
    /// Loop (two arrows going round a circle).
    Loop,
    /// Copy (two overlapping sheets).
    Copy,
    /// Paste (a clipboard with a sheet on it).
    Paste,
    /// Export to a file (an arrow rising out of a tray).
    Export,
    /// Import from a file (an arrow coming down into a tray).
    Import,
    /// Back to the start on Stop (a start bar and an arrow turning back to it).
    ReturnOnStop,
    /// Go to the top of the score (a bar and a left-pointing triangle).
    ToStart,
    /// Back ten seconds (a counter-clockwise arrow with 10).
    Back10,
    /// One bar back (two left-pointing triangles).
    PreviousBar,
    /// One bar forward (two right-pointing triangles).
    NextBar,
    /// Forward ten seconds (a clockwise arrow with 10).
    Forward10,
    /// Go to the end of the score (a right-pointing triangle and a bar).
    ToEnd,
    /// Save (a floppy disk).
    Save,
    /// Print (a printer with a sheet coming out).
    Print,
    /// Save as PDF (a page over the letters PDF).
    Pdf,
    /// A new song (a page with a plus).
    NewSong,
    /// Restore a default (a counter-clockwise arrow).
    Revert,
    /// The edit history (a clock).
    History,
    /// The mixer view (fader strips).
    Mixer,
    /// The measure grid (a 2x2 grid).
    Grid,
    /// The full interface (a window with its side and bottom panels).
    FullInterface,
    /// A screen kept awake (a sun). Only the browser keeps the screen on.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    ScreenOn,
    /// Fit the view to the screen's width (a double arrow between two edges).
    FitWidth,
    /// Open (a folder).
    Open,
    /// Pin a song to the top of the recent ones (a pushpin).
    Pin,
    /// Let a pinned song go (the pushpin, crossed out).
    Unpin,
    /// Undo (an arrow curving left).
    Undo,
    /// Redo (an arrow curving right).
    Redo,
    /// Zoom in (a magnifier with a plus).
    ZoomIn,
    /// Zoom out (a magnifier with a minus).
    ZoomOut,
    /// Settings (a gear).
    Settings,
    /// Add (a plus).
    Add,
    /// Delete (a trash can).
    Delete,
    /// Move up (an arrow pointing up).
    MoveUp,
    /// Move down (an arrow pointing down).
    MoveDown,
    /// Minimize the window (a line at the bottom).
    WindowMinimize,
    /// Maximize the window (a square).
    WindowMaximize,
    /// Restore the window (two overlapping squares).
    WindowRestore,
    /// Close the window (a cross).
    WindowClose,
    /// The left panel (a frame with its left part filled).
    PanelLeft,
    /// The bottom panel.
    PanelBottom,
    /// The right panel.
    PanelRight,
    /// Rename (a pencil).
    Rename,
    /// Text at the left, in the middle or at the right (four lines of it).
    AlignLeft,
    AlignCenter,
    AlignRight,
    /// What the score shows (an eye).
    Eye,
    /// Hidden (an eye with a slash through it).
    EyeOff,
    /// A dark score page (a crescent moon).
    Moon,
    /// The transposition (a tuning fork).
    TuningFork,
    /// A tuner (a sound wave).
    Tuner,
    /// The virtual fretboard (strings crossed by frets, one note marked).
    Fretboard,
    /// The piano keyboard (three white keys with two black ones).
    PianoKeys,
    /// The drum map (a drum seen from the side, with two sticks).
    DrumMap,
    /// The speed trainer (a speed gauge with its needle turned up).
    SpeedTrainer,
    /// The sound chain: a guitar stomp box (a pedal with two knobs and its footswitch).
    StompBox,
    /// A filter (a funnel): narrows a list to what matches.
    Filter,
    /// Step entry (a note with an arrow after it: each note moves the cursor on).
    StepEntry,
    /// Two voices: a note with its stem up and one with its stem down.
    Voices,
    /// Mute (a loudspeaker with a cross after it).
    Mute,
    /// Solo (headphones).
    Solo,
    /// Play along with the linked recording (two chain links).
    Link,
    /// Enable or disable the linked recording and video (a power symbol).
    Power,
    /// A video (a screen with a play triangle): link a YouTube video.
    Video,
    /// A linked YouTube video: YouTube's red rounded screen with a white play triangle, in
    /// its own colours whatever the theme, so a song's video catches the eye.
    YouTube,
    /// One sync marker (a flag on a stem, no waveform line): add a sync point.
    SyncMarker,
    /// A sync marker whose flag is a video screen: put the video's frame at a sync point.
    VideoSync,
    /// A loudspeaker: show or hide the recording's volume and mute.
    Volume,
    /// A small line-drawn loudspeaker with two sound waves, in the style of the eye beside
    /// it: hear the input through a track's chain (the grid rows, the Input strip).
    Speaker,
    /// Sync the bars to the recording by ear (bar markers dropped onto a waveform).
    AutoSync,
    /// The app's messages (a bell).
    Bell,
    /// The whole recording or video, not only the song's part (a long timeline with a
    /// short stretch of it filled).
    WholeTimeline,
    /// A recording's waveform (the sync strip).
    Waveform,
    /// A recorded sound (a strike that dies away, in a frame like the keys').
    Samples,
    /// A CD: the linked recording.
    Disc,
    /// A camera: the linked video.
    Camera,
    /// Beamed notes: the score.
    Notes,
    /// A list of three rows, each a marker block and a line: the song's sections.
    Sections,
    /// A strip of film (an outline with a row of holes along each edge): the video, frame by
    /// frame.
    FilmStrip,
    /// Choose from a list (a chevron up over a chevron down).
    Choose,
    /// Swap two sides (an arrow right over an arrow left).
    Swap,
    /// Every track together (three stacked track rows, each with its colour square).
    Band,
}

/// The size of the compact icon buttons in the panels and the toolbar.
pub(crate) const BUTTON: Vec2 = vec2(26.0, 22.0);
/// The size and inner padding of the previews' own boxed buttons: roomier than the
/// toolbar's compact buttons.
const PREVIEW_BUTTON: Vec2 = vec2(30.0, 26.0);
const PREVIEW_PAD: f32 = 5.5;
/// Space each extra instrument symbol adds to a "With band" button.
const PREVIEW_SYMBOL_STEP: f32 = 11.0;
/// How much the toolbar's icons are shrunk inside their button: less than the panels', so
/// the drawing is a little larger without making the toolbar wider (a wider toolbar pushes
/// the side groups into the player at narrow window sizes).
const TOOLBAR_SHRINK: f32 = 3.5;

/// A square icon button with a tooltip and an accessibility label.
pub(crate) fn button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> Response {
    sized_button(ui, icon, label, tip, BUTTON, 6.0)
}

/// A compact icon button for small lists (the pins in the recent songs table), with another
/// icon under the pointer: what a click does.
pub(crate) fn compact_button(
    ui: &mut egui::Ui,
    (icon, hovered): (Icon, Icon),
    label: &str,
    tip: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let visuals = ui.style().interact(&response);
    let pointed = response.hovered() || response.has_focus();
    if pointed {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    let icon = if pointed { hovered } else { icon };
    paint(
        ui.painter(),
        rect.shrink(3.0),
        visuals.fg_stroke.color,
        icon,
    );
    response.on_hover_text(tip)
}

/// A [`button`] for the toolbar, with a larger drawn icon but the same layout size.
pub(crate) fn toolbar_button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> Response {
    sized_button(ui, icon, label, tip, BUTTON, TOOLBAR_SHRINK)
}

/// An icon button that always shows a button box (the ordinary control fill, lighter on
/// hover), and is filled in the accent colour with its icon in the on-accent colour while
/// `on`, like a chosen notation switch.
pub(crate) fn boxed_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(PREVIEW_BUTTON, Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    let tokens = crate::app::style::tokens(ui);
    let enabled = ui.is_enabled();
    let active = on && enabled;
    let (fill, ink) = if active {
        (tokens.accent, tokens.on_accent)
    } else {
        (visuals.weak_bg_fill, visuals.fg_stroke.color)
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    paint(ui.painter(), rect.shrink(PREVIEW_PAD), ink, icon);
    response.on_hover_text(tip)
}

/// A toolbar button whose icon is drawn in `color` (for a state the user should notice,
/// such as a sync that can now be realigned).
pub(crate) fn toolbar_button_tinted(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    color: Color32,
) -> Response {
    sized_button_tinted(ui, icon, label, tip, BUTTON, TOOLBAR_SHRINK, Some(color))
}

/// A button larger than the compact ones, for an action that must not be overlooked (a
/// track's sound chain).
pub(crate) fn large_button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> Response {
    sized_button(ui, icon, label, tip, vec2(38.0, 32.0), 4.0)
}

/// The size of the buttons on a track's sound cards: larger than the compact ones, so the
/// drawings read at a glance beside the sound's name.
pub(crate) const CARD_BUTTON: Vec2 = vec2(30.0, 28.0);
/// How much a card button's icon is shrunk inside it.
const CARD_SHRINK: f32 = 5.0;

/// A [`button`] for a sound card, with a larger drawing.
pub(crate) fn card_button(ui: &mut egui::Ui, icon: Icon, label: &str, tip: &str) -> Response {
    sized_button(ui, icon, label, tip, CARD_BUTTON, CARD_SHRINK)
}

/// An [`accent_button`] for a sound card, with a larger drawing.
pub(crate) fn card_accent_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    active: bool,
) -> Response {
    sized_accent_button(ui, icon, label, tip, active, CARD_BUTTON, CARD_SHRINK)
}

fn sized_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    size: Vec2,
    shrink: f32,
) -> Response {
    sized_button_tinted(ui, icon, label, tip, size, shrink, None)
}

fn sized_button_tinted(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    size: Vec2,
    shrink: f32,
    tint: Option<Color32>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    paint(
        ui.painter(),
        rect.shrink(shrink),
        tint.unwrap_or(visuals.fg_stroke.color),
        icon,
    );
    response.on_hover_text(tip)
}

/// A very small button with a drawn "+" (`plus`) or "−", for the split step pair.
pub(crate) fn tiny_button(
    ui: &mut egui::Ui,
    size: Vec2,
    plus: bool,
    label: &str,
    tip: &str,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
    });
    let visuals = ui.style().interact(&response);
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 3.0, visuals.weak_bg_fill);
    }
    let color = if enabled {
        visuals.text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    paint_sign(ui.painter(), rect.center(), plus, 3.0, color);
    response.on_hover_text(tip)
}

/// A "+" or a "−". Drawn, not typed: the font's sit at different heights and widths, so a pair
/// would not line up. Both arms go `arm` points either way from one pixel's center.
fn paint_sign(painter: &Painter, center: Pos2, plus: bool, arm: f32, color: Color32) {
    let center = pos2(
        painter.round_to_pixel_center(center.x),
        painter.round_to_pixel_center(center.y),
    );
    let stroke = Stroke::new(1.0, color);
    painter.line_segment(
        [
            pos2(center.x - arm - 0.5, center.y),
            pos2(center.x + arm + 0.5, center.y),
        ],
        stroke,
    );
    if plus {
        painter.line_segment(
            [
                pos2(center.x, center.y - arm - 0.5),
                pos2(center.x, center.y + arm + 0.5),
            ],
            stroke,
        );
    }
}

/// A value in a frame as high as the lists beside it, with its steps in the frame's right end:
/// a step up over a step down, as in [`step_pair`]. `width` is the whole frame's.
pub(crate) fn step_field(
    ui: &mut egui::Ui,
    value: &str,
    width: f32,
    down: (&str, &str, bool),
    up: (&str, &str, bool),
) -> (bool, bool) {
    /// The steps' room.
    const STEPS: f32 = 18.0;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let galley = ui.painter().layout_no_wrap(value.to_owned(), font, color);
    let pad = ui.spacing().button_padding;
    let height = (galley.size().y + 2.0 * pad.y).max(ui.spacing().interact_size.y);
    // An even number, so that both halves are as high.
    let height = (height / 2.0).round() * 2.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, value));
    let tokens = crate::app::style::tokens(ui);
    let round = ui.visuals().widgets.inactive.corner_radius;
    ui.painter().rect_filled(rect, round, tokens.control);
    let (field, steps) = rect.split_left_right_at_x(rect.right() - STEPS);
    let at = pos2(
        field.left() + pad.x,
        field.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, color);
    let (upper, lower) = steps.split_top_bottom_at_y(steps.center().y);
    let corners = |top: bool| egui::CornerRadius {
        ne: if top { round.ne } else { 0 },
        se: if top { 0 } else { round.se },
        ..egui::CornerRadius::ZERO
    };
    let step = |half: Rect, plus: bool, (label, tip, enabled): (&str, &str, bool)| {
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(half, response.id.with(plus), sense);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        if enabled && (response.hovered() || response.has_focus()) {
            ui.painter()
                .rect_filled(half, corners(plus), tokens.control_hover);
        }
        let ink = if enabled {
            tokens.text
        } else {
            tokens.text_weak.gamma_multiply(0.6)
        };
        paint_sign(ui.painter(), half.center(), plus, 2.0, ink);
        response.on_hover_text(tip).clicked()
    };
    let up = step(upper, true, up);
    let down = step(lower, false, down);
    // Between the value and its steps, over a step's fill.
    let line = Stroke::new(1.0, tokens.panel);
    let x = ui.painter().round_to_pixel_center(steps.left());
    ui.painter().vline(x, rect.y_range(), line);
    (down, up)
}

/// The small split pair for stepping a value: one button over the other (a step up over
/// a step down). Each is `(accessibility label, tooltip, enabled)`; returns whether each
/// was clicked, as `(down, up)` (the drawn order changed in 2026-12-07, the tuple did not).
pub(crate) fn step_pair(
    ui: &mut egui::Ui,
    down: (&str, &str, bool),
    up: (&str, &str, bool),
) -> (bool, bool) {
    step_pair_high(ui, 18.0, down, up)
}

/// A [`step_pair`] `height` points high (each button half of it), to stand as high as
/// the field beside it.
pub(crate) fn step_pair_high(
    ui: &mut egui::Ui,
    height: f32,
    down: (&str, &str, bool),
    up: (&str, &str, bool),
) -> (bool, bool) {
    let mut clicked = (false, false);
    let size = vec2(18.0, height / 2.0);
    ui.allocate_ui_with_layout(
        vec2(18.0, height),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            clicked.1 = tiny_button(ui, size, true, up.0, up.1, up.2).clicked();
            clicked.0 = tiny_button(ui, size, false, down.0, down.1, down.2).clicked();
        },
    );
    clicked
}

/// An icon button that is filled with the accent color while it is active (something
/// plays through it), as the tuner's Play button is, for the same look everywhere.
pub(crate) fn accent_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    active: bool,
) -> Response {
    sized_accent_button(ui, icon, label, tip, active, BUTTON, 6.0)
}

fn sized_accent_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    active: bool,
    size: Vec2,
    shrink: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Button);
    });
    let tokens = crate::app::style::tokens(ui);
    if active || response.hovered() || response.has_focus() {
        let fill = if active {
            tokens.accent
        } else {
            ui.style().interact(&response).weak_bg_fill
        };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let color = if active {
        tokens.on_accent
    } else {
        ui.style().interact(&response).fg_stroke.color
    };
    paint(ui.painter(), rect.shrink(shrink), color, icon);
    response.on_hover_text(tip)
}

/// An icon button that shows whether something is on (a panel shown): highlighted while on.
/// The panel toggles live in the toolbar, so they draw the larger icon.
pub(crate) fn toggle_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
) -> Response {
    sized_toggle(
        ui,
        icon,
        label,
        tip,
        on,
        ToggleLook {
            size: BUTTON,
            shrink: TOOLBAR_SHRINK,
            light: BeatLight::Off,
            ink: None,
        },
    )
}

/// A [`toggle_button`] whose icon is green while `there`: what it shows has something to show.
pub(crate) fn toggle_button_found(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
    there: bool,
) -> Response {
    sized_toggle(
        ui,
        icon,
        label,
        tip,
        on,
        ToggleLook {
            size: BUTTON,
            shrink: TOOLBAR_SHRINK,
            light: BeatLight::Off,
            ink: there.then_some(FOUND_GREEN),
        },
    )
}

/// A [`toggle_button`] that lights up on the beat, more on the first of a bar.
pub(crate) fn toggle_button_blinking(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
    light: BeatLight,
) -> Response {
    sized_toggle(
        ui,
        icon,
        label,
        tip,
        on,
        ToggleLook {
            size: BUTTON,
            shrink: TOOLBAR_SHRINK,
            light,
            ink: None,
        },
    )
}

/// How a toggle button is drawn.
#[derive(Clone, Copy)]
struct ToggleLook {
    size: Vec2,
    shrink: f32,
    light: BeatLight,
    /// The icon's own color, instead of the button's.
    ink: Option<Color32>,
}

/// A toggle for "With band": one button showing up to three distinct instrument symbols
/// of the score (`symbols`), wider when there is more than one. Its label and on state
/// work as [`toggle_button`].
pub(crate) fn band_toggle(
    ui: &mut egui::Ui,
    symbols: &[InstrumentSymbol],
    label: &str,
    tip: &str,
    on: bool,
) -> Response {
    let count = symbols.len().min(3);
    let shown = count.max(1);
    let width = PREVIEW_BUTTON.x + (shown.saturating_sub(1) as f32) * PREVIEW_SYMBOL_STEP;
    let (rect, response) = ui.allocate_exact_size(vec2(width, PREVIEW_BUTTON.y), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let visuals = ui.style().interact(&response);
    let enabled = ui.is_enabled();
    let tokens = crate::app::style::tokens(ui);
    let active = on && enabled;
    let (fill, ink) = if active {
        (tokens.accent, tokens.on_accent)
    } else {
        (visuals.weak_bg_fill, visuals.fg_stroke.color)
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    let inner = rect.shrink(PREVIEW_PAD);
    if count == 0 {
        paint(ui.painter(), inner, ink, Icon::Band);
    } else {
        let cell = inner.width() / shown as f32;
        for (index, symbol) in symbols.iter().take(3).enumerate() {
            let left = inner.left() + index as f32 * cell;
            let icon = Rect::from_min_size(pos2(left, inner.top()), vec2(cell, inner.height()));
            crate::app::instrument::paint(ui.painter(), icon, *symbol, ink);
        }
    }
    response.on_hover_text(tip)
}

/// A [`toggle_button`] of `size`, its drawing as large as the toolbar's (to stand as high
/// as a field beside it).
pub(crate) fn toggle_button_sized(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
    size: Vec2,
) -> Response {
    let shrink = TOOLBAR_SHRINK + (size.y - BUTTON.y).max(0.0) / 2.0;
    sized_toggle(
        ui,
        icon,
        label,
        tip,
        on,
        ToggleLook {
            size,
            shrink,
            light: BeatLight::Off,
            ink: None,
        },
    )
}

fn sized_toggle(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
    look: ToggleLook,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(look.size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let visuals = ui.style().interact(&response);
    let enabled = ui.is_enabled();
    if on && enabled {
        ui.painter().rect_filled(
            rect,
            4.0,
            ui.visuals().selection.bg_fill.gamma_multiply(0.35),
        );
    } else if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 4.0, visuals.weak_bg_fill);
    }
    let accent = super::style::tokens(ui).accent;
    match look.light {
        BeatLight::Off => {}
        BeatLight::Beat => {
            let color = accent.gamma_multiply(0.6);
            ui.painter().rect_filled(rect, 4.0, color);
        }
        BeatLight::First => {
            ui.painter().rect_filled(rect, 4.0, accent);
        }
    }
    let ink = look.ink.unwrap_or(visuals.fg_stroke.color);
    paint(ui.painter(), rect.shrink(look.shrink), ink, icon);
    response.on_hover_text(tip)
}

/// Draws `icon` inside `rect` in `color`.
/// YouTube's red, for [`Icon::YouTube`].
/// The icon of something linked that is there.
const FOUND_GREEN: Color32 = Color32::from_rgb(0x54, 0xC9, 0x8A);
const YOUTUBE_RED: Color32 = Color32::from_rgb(0xFF, 0x00, 0x00);

pub(crate) fn paint(painter: &Painter, rect: Rect, color: Color32, icon: Icon) {
    let stroke = Stroke::new(1.5, color);
    let center = rect.center();
    let size = rect.width().min(rect.height());
    match icon {
        Icon::Play => {
            let half = size * 0.45;
            painter.add(Shape::convex_polygon(
                vec![
                    center + vec2(-half * 0.7, -half),
                    center + vec2(half, 0.0),
                    center + vec2(-half * 0.7, half),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let bar = vec2(size * 0.18, size * 0.9);
            for dx in [-size * 0.22, size * 0.22] {
                painter.rect_filled(
                    Rect::from_center_size(center + vec2(dx, 0.0), bar),
                    1.0,
                    color,
                );
            }
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::splat(size * 0.75)),
                2.0,
                color,
            );
        }
        Icon::Metronome => {
            paint_metronome(painter, center, size, color);
        }
        Icon::CountIn => {
            // A square keycap with 1 2 over 3 4 (like the 🔢 sign), unlike the metronome
            // beside it.
            let frame = Rect::from_center_size(center, vec2(size * 0.92, size * 0.92));
            painter.rect_stroke(frame, size * 0.14, stroke, egui::StrokeKind::Inside);
            let font = egui::FontId::proportional(size * 0.36);
            let dx = size * 0.19;
            let dy = size * 0.19;
            for (digit, offset) in [
                ("1", vec2(-dx, -dy)),
                ("2", vec2(dx, -dy)),
                ("3", vec2(-dx, dy)),
                ("4", vec2(dx, dy)),
            ] {
                painter.text(
                    center + offset,
                    egui::Align2::CENTER_CENTER,
                    digit,
                    font.clone(),
                    color,
                );
            }
        }
        Icon::Loop => {
            // Two arrows chasing each other round a circle (repeat), unlike the single
            // backwards arrow of Revert.
            let radius = size * 0.4;
            let deg = |d: f32| d.to_radians();
            paint_arc_arrow(painter, center, radius, deg(195.0), deg(325.0), size, color);
            paint_arc_arrow(painter, center, radius, deg(15.0), deg(145.0), size, color);
        }
        Icon::Copy => {
            // Two sheets, the front one offset down and to the right.
            let sheet = vec2(size * 0.5, size * 0.62);
            let back = Rect::from_min_size(center - vec2(size * 0.36, size * 0.42), sheet);
            let front = back.translate(vec2(size * 0.22, size * 0.22));
            painter.rect_stroke(back, size * 0.06, stroke, egui::StrokeKind::Inside);
            painter.rect_filled(front.expand(stroke.width), 0.0, Color32::TRANSPARENT);
            painter.rect_stroke(front, size * 0.06, stroke, egui::StrokeKind::Inside);
        }
        Icon::Paste => {
            // A clipboard: the board, the clip at its top, and a sheet's lines on it.
            let board = Rect::from_center_size(
                center + vec2(0.0, size * 0.05),
                vec2(size * 0.62, size * 0.78),
            );
            painter.rect_stroke(board, size * 0.06, stroke, egui::StrokeKind::Inside);
            let clip =
                Rect::from_center_size(pos2(center.x, board.top()), vec2(size * 0.3, size * 0.14));
            painter.rect_filled(clip, size * 0.03, color);
            for share in [0.42_f32, 0.6, 0.78] {
                let y = board.top() + board.height() * share;
                painter.line_segment(
                    [
                        pos2(board.left() + size * 0.14, y),
                        pos2(board.right() - size * 0.14, y),
                    ],
                    Stroke::new((stroke.width * 0.8).max(1.0), color),
                );
            }
        }
        Icon::Export | Icon::Import => {
            // A tray open at the top, and an arrow leaving it or coming into it.
            let at = |x: f32, y: f32| pos2(center.x + x * size, center.y + y * size);
            painter.add(Shape::line(
                vec![
                    at(-0.36, 0.08),
                    at(-0.36, 0.38),
                    at(0.36, 0.38),
                    at(0.36, 0.08),
                ],
                stroke,
            ));
            let (tip, wings) = if icon == Icon::Export {
                (-0.42, -0.24)
            } else {
                (0.18, 0.0)
            };
            painter.line_segment([at(0.0, -0.42), at(0.0, 0.18)], stroke);
            painter.add(Shape::line(
                vec![at(-0.17, wings), at(0.0, tip), at(0.17, wings)],
                stroke,
            ));
        }
        Icon::ReturnOnStop => {
            // Where playback started, as a bar at the bottom; an arrow comes round from
            // the left and turns back down towards it (the first design turned a quarter
            // to the left).
            let bar_y = center.y + size * 0.36;
            painter.line_segment(
                [
                    pos2(center.x - size * 0.4, bar_y),
                    pos2(center.x + size * 0.4, bar_y),
                ],
                Stroke::new(stroke.width * 1.4, color),
            );
            let deg = |d: f32| d.to_radians();
            let turn = center - vec2(0.0, size * 0.1);
            paint_arc_arrow(
                painter,
                turn,
                size * 0.3,
                deg(30.0),
                deg(-180.0),
                size,
                color,
            );
        }
        Icon::ToStart => {
            let x = rect.left() + size * 0.22;
            painter.line_segment(
                [
                    pos2(x, rect.top() + size * 0.1),
                    pos2(x, rect.bottom() - size * 0.1),
                ],
                stroke,
            );
            paint_triangle(
                painter,
                pos2(rect.left() + size * 0.6, center.y),
                size * 0.3,
                false,
                color,
            );
        }
        Icon::Back10 | Icon::Forward10 => {
            // A circular arrow round "10": the ten-second jump, outside the frame steps.
            let radius = size * 0.4;
            let deg = |d: f32| d.to_radians();
            let (from, to) = if matches!(icon, Icon::Back10) {
                (deg(150.0), deg(-150.0))
            } else {
                (deg(-150.0), deg(150.0))
            };
            paint_arc_arrow(painter, center, radius, from, to, size, color);
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "10",
                egui::FontId::proportional(size * 0.32),
                color,
            );
        }
        Icon::PreviousBar => {
            for offset in [-size * 0.22, size * 0.22] {
                paint_triangle(
                    painter,
                    center + vec2(offset, 0.0),
                    size * 0.24,
                    false,
                    color,
                );
            }
        }
        Icon::NextBar => {
            for offset in [-size * 0.22, size * 0.22] {
                paint_triangle(
                    painter,
                    center + vec2(offset, 0.0),
                    size * 0.24,
                    true,
                    color,
                );
            }
        }
        Icon::ToEnd => {
            paint_triangle(
                painter,
                pos2(rect.right() - size * 0.6, center.y),
                size * 0.3,
                true,
                color,
            );
            let x = rect.right() - size * 0.22;
            painter.line_segment(
                [
                    pos2(x, rect.top() + size * 0.1),
                    pos2(x, rect.bottom() - size * 0.1),
                ],
                stroke,
            );
        }
        Icon::Save => {
            // A floppy disk: a square with its top-right corner cut, the metal shutter at
            // the top and the label at the bottom. Square, whatever the button's shape.
            let body = Rect::from_center_size(center, Vec2::splat(size)).shrink(0.75);
            let notch = size * 0.22;
            painter.add(Shape::closed_line(
                vec![
                    body.left_top(),
                    pos2(body.right() - notch, body.top()),
                    pos2(body.right(), body.top() + notch),
                    body.right_bottom(),
                    body.left_bottom(),
                ],
                stroke,
            ));
            let shutter = Rect::from_min_max(
                pos2(body.left() + size * 0.24, body.top()),
                pos2(body.right() - size * 0.3, body.top() + size * 0.3),
            );
            painter.rect_filled(shutter, 0.0, color);
            let label = Rect::from_min_max(
                pos2(body.left() + size * 0.26, body.top() + size * 0.58),
                pos2(body.right() - size * 0.26, body.bottom() - size * 0.22),
            );
            painter.rect_filled(label, 0.5, color);
        }
        Icon::Print => {
            // A printer: a sheet standing in its slot, the body, and the printed sheet in
            // front of it. The lines stand on whole pixels, so they stay apart in a toolbar.
            let at = |x: f32, y: f32| {
                pos2(
                    painter.round_to_pixel_center(center.x + size * x),
                    painter.round_to_pixel_center(center.y + size * y),
                )
            };
            let line = |points: Vec<Pos2>| painter.add(Shape::line(points, stroke));
            line(vec![
                at(-0.26, -0.16),
                at(-0.26, -0.46),
                at(0.26, -0.46),
                at(0.26, -0.16),
            ]);
            line(vec![
                at(-0.26, 0.24),
                at(-0.46, 0.24),
                at(-0.46, -0.16),
                at(0.46, -0.16),
                at(0.46, 0.24),
                at(0.26, 0.24),
            ]);
            painter.add(Shape::closed_line(
                vec![
                    at(-0.26, 0.08),
                    at(0.26, 0.08),
                    at(0.26, 0.46),
                    at(-0.26, 0.46),
                ],
                stroke,
            ));
        }
        Icon::Pdf => {
            // A page with a folded corner, open at its foot, where its kind is written.
            let page = Rect::from_center_size(center, vec2(size * 0.8, size)).shrink(0.75);
            let fold = size * 0.28;
            let foot = page.top() + size * 0.46;
            let corner = pos2(page.right() - fold, page.top());
            let below = pos2(page.right(), page.top() + fold);
            painter.add(Shape::line(
                vec![
                    pos2(page.left(), foot),
                    page.left_top(),
                    corner,
                    below,
                    pos2(page.right(), foot),
                ],
                stroke,
            ));
            painter.add(Shape::line(
                vec![corner, pos2(corner.x, below.y), below],
                stroke,
            ));
            painter.text(
                pos2(center.x, page.bottom() - size * 0.14),
                egui::Align2::CENTER_CENTER,
                "PDF",
                egui::FontId::new(
                    size * 0.46,
                    egui::FontFamily::Name(crate::fonts::BOLD.into()),
                ),
                color,
            );
        }
        Icon::NewSong => {
            // A page with a folded corner and a plus on it.
            let page = Rect::from_center_size(center, vec2(size * 0.8, size)).shrink(0.75);
            let fold = size * 0.28;
            painter.add(Shape::closed_line(
                vec![
                    page.left_top(),
                    pos2(page.right() - fold, page.top()),
                    pos2(page.right(), page.top() + fold),
                    page.right_bottom(),
                    page.left_bottom(),
                ],
                stroke,
            ));
            let plus = pos2(page.center().x, page.center().y + size * 0.1);
            let arm = size * 0.2;
            painter.line_segment([plus - vec2(arm, 0.0), plus + vec2(arm, 0.0)], stroke);
            painter.line_segment([plus - vec2(0.0, arm), plus + vec2(0.0, arm)], stroke);
        }
        Icon::Revert => {
            // One arrow turning back (counter-clockwise), ending at the top left.
            let radius = size * 0.38;
            let deg = |d: f32| d.to_radians();
            paint_arc_arrow(
                painter,
                center,
                radius,
                deg(150.0),
                deg(-150.0),
                size,
                color,
            );
        }
        Icon::History => {
            // A counter-clockwise arrow round the clock hands (back in time), open at
            // the upper left where the arrowhead sits.
            let radius = size * 0.42;
            let start = -0.2 * std::f32::consts::PI;
            let sweep = 1.55 * std::f32::consts::PI;
            let point = |angle: f32| center + radius * vec2(angle.cos(), angle.sin());
            let arc: Vec<Pos2> = (0..=24)
                .map(|step| point(start - sweep * step as f32 / 24.0))
                .collect();
            painter.add(Shape::line(arc, stroke));
            let end = start - sweep;
            let tip = point(end);
            let along = vec2(end.sin(), -end.cos());
            let out = vec2(end.cos(), end.sin());
            painter.add(Shape::convex_polygon(
                vec![
                    tip + along * size * 0.2,
                    tip - out * size * 0.17 - along * size * 0.04,
                    tip + out * size * 0.17 - along * size * 0.04,
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment([center, center + vec2(0.0, -size * 0.24)], stroke);
            painter.line_segment([center, center + vec2(size * 0.18, size * 0.1)], stroke);
        }
        Icon::Mixer => {
            for (index, offset) in [-0.28_f32, 0.0, 0.28].into_iter().enumerate() {
                let x = center.x + offset * size;
                painter.line_segment(
                    [
                        pos2(x, rect.top() + size * 0.12),
                        pos2(x, rect.bottom() - size * 0.12),
                    ],
                    stroke,
                );
                let knob_y = match index {
                    0 => rect.top() + size * 0.34,
                    1 => rect.top() + size * 0.62,
                    _ => rect.top() + size * 0.46,
                };
                painter.rect_filled(
                    Rect::from_center_size(pos2(x, knob_y), vec2(size * 0.24, size * 0.1)),
                    1.0,
                    color,
                );
            }
        }
        Icon::Grid => {
            // A 2x2 table: a square outline and a cross through it.
            let square = Rect::from_center_size(center, Vec2::splat(size * 0.9));
            painter.rect_stroke(square, 1.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(center.x, square.top()),
                    pos2(center.x, square.bottom()),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(square.left(), center.y),
                    pos2(square.right(), center.y),
                ],
                stroke,
            );
        }
        Icon::FullInterface => {
            // The full interface: a window with its title bar and a side panel.
            let frame = Rect::from_center_size(center, vec2(size * 0.96, size * 0.82));
            painter.rect_stroke(frame, 2.0, stroke, egui::StrokeKind::Inside);
            let inside = frame.shrink(1.5);
            let bar = inside.height() * 0.22;
            painter.rect_filled(
                Rect::from_min_max(inside.min, pos2(inside.right(), inside.top() + bar)),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(inside.left(), inside.top() + bar + 1.0),
                    pos2(inside.left() + inside.width() * 0.28, inside.bottom()),
                ),
                1.0,
                color,
            );
        }
        Icon::ScreenOn => {
            // A sun: the screen stays awake.
            let radius = size * 0.22;
            painter.circle_stroke(center, radius, stroke);
            for step in 0..8 {
                let direction = Vec2::angled(std::f32::consts::TAU * step as f32 / 8.0);
                painter.line_segment(
                    [
                        center + direction * (radius + size * 0.1),
                        center + direction * (radius + size * 0.26),
                    ],
                    stroke,
                );
            }
        }
        Icon::FitWidth => {
            // The screen's edges, with an arrow stretching between them.
            for side in [-1.0_f32, 1.0] {
                let x = center.x + side * size * 0.42;
                painter.line_segment(
                    [
                        pos2(x, center.y - size * 0.36),
                        pos2(x, center.y + size * 0.36),
                    ],
                    stroke,
                );
            }
            let tip = size * 0.28;
            painter.line_segment(
                [
                    pos2(center.x - tip, center.y),
                    pos2(center.x + tip, center.y),
                ],
                stroke,
            );
            for side in [-1.0_f32, 1.0] {
                let x = center.x + side * tip;
                painter.add(Shape::line(
                    vec![
                        pos2(x - side * size * 0.12, center.y - size * 0.12),
                        pos2(x, center.y),
                        pos2(x - side * size * 0.12, center.y + size * 0.12),
                    ],
                    stroke,
                ));
            }
        }
        Icon::Open => {
            // An open folder: the back with its tab, and the front flap tilted forward.
            let width = (size * 1.25).min(rect.width());
            let area = Rect::from_center_size(center, vec2(width, size));
            let at = |x: f32, y: f32| {
                pos2(
                    area.left() + area.width() * x,
                    area.top() + area.height() * y,
                )
            };
            painter.add(Shape::line(
                vec![
                    at(0.06, 0.9),
                    at(0.06, 0.1),
                    at(0.38, 0.1),
                    at(0.48, 0.24),
                    at(0.84, 0.24),
                    at(0.84, 0.44),
                ],
                stroke,
            ));
            painter.add(Shape::closed_line(
                vec![at(0.06, 0.9), at(0.24, 0.44), at(0.98, 0.44), at(0.8, 0.9)],
                stroke,
            ));
        }
        Icon::Pin | Icon::Unpin => {
            // A pushpin: its cap, the grip below it, a wide collar, and the needle.
            let at = |x: f32, y: f32| center + vec2(size * x, size * y);
            let bar = |half: f32, top: f32, bottom: f32| {
                painter.rect_filled(
                    Rect::from_min_max(at(-half, top), at(half, bottom)),
                    1.0,
                    color,
                );
            };
            bar(0.27, -0.46, -0.32);
            bar(0.17, -0.34, 0.02);
            bar(0.36, 0.0, 0.14);
            painter.line_segment([at(0.0, 0.14), at(0.0, 0.48)], Stroke::new(1.3, color));
            if matches!(icon, Icon::Unpin) {
                // With a gap on both sides, so that the line stands out from the pin.
                let gap = super::style::context_tokens(painter.ctx()).control_hover;
                let line = [at(-0.52, -0.44), at(0.52, 0.44)];
                painter.line_segment(line, Stroke::new(4.0, gap));
                painter.line_segment(line, Stroke::new(1.5, color));
            }
        }
        Icon::Undo | Icon::Redo => {
            let right = matches!(icon, Icon::Redo);
            let arrow = rect.shrink(size * 0.15);
            let start = Pos2::new(
                if right { arrow.left() } else { arrow.right() },
                arrow.center().y,
            );
            let tip = Pos2::new(
                if right { arrow.right() } else { arrow.left() },
                arrow.center().y,
            );
            painter.line_segment([start, tip], stroke);
            let back = if right { -1.0 } else { 1.0 };
            painter.line_segment([tip, tip + vec2(back * size * 0.28, -size * 0.28)], stroke);
            painter.line_segment([tip, tip + vec2(back * size * 0.28, size * 0.28)], stroke);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            let radius = size * 0.32;
            let lens = center + vec2(-size * 0.08, -size * 0.08);
            painter.circle_stroke(lens, radius, stroke);
            painter.line_segment(
                [
                    lens + Vec2::angled(std::f32::consts::FRAC_PI_4) * radius,
                    rect.right_bottom() - vec2(size * 0.08, size * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    lens + vec2(-radius * 0.5, 0.0),
                    lens + vec2(radius * 0.5, 0.0),
                ],
                stroke,
            );
            if matches!(icon, Icon::ZoomIn) {
                painter.line_segment(
                    [
                        lens + vec2(0.0, -radius * 0.5),
                        lens + vec2(0.0, radius * 0.5),
                    ],
                    stroke,
                );
            }
        }
        Icon::Settings => {
            // A gear as the emoji draws it: a solid body with a small hole in the middle,
            // and eight broad teeth that grow out of it.
            let hole = size * 0.14;
            let body = size * 0.32;
            // The body is a thick ring: a closed path (stroked about its middle, unlike a
            // circle's stroke) reaching from the hole to the body's rim.
            let middle = (hole + body) * 0.5;
            let ring: Vec<Pos2> = (0..48)
                .map(|step| {
                    center + Vec2::angled(std::f32::consts::TAU * step as f32 / 48.0) * middle
                })
                .collect();
            painter.add(Shape::closed_line(
                ring,
                Stroke::new(body - hole, stroke.color),
            ));
            let teeth = 8;
            for step in 0..teeth {
                let angle = std::f32::consts::TAU * (step as f32) / (teeth as f32);
                let direction = Vec2::angled(angle);
                let across = Vec2::angled(angle + std::f32::consts::FRAC_PI_2);
                let inner = center + direction * (body - size * 0.04);
                let outer = center + direction * (size * 0.48);
                painter.add(Shape::convex_polygon(
                    vec![
                        inner - across * (size * 0.115),
                        inner + across * (size * 0.115),
                        outer + across * (size * 0.08),
                        outer - across * (size * 0.08),
                    ],
                    stroke.color,
                    Stroke::NONE,
                ));
            }
        }
        Icon::Choose => {
            let half = size * 0.24;
            for (dy, tip) in [(-size * 0.12, -half), (size * 0.12, half)] {
                let base = center + vec2(0.0, dy);
                painter.line_segment([base + vec2(-half, 0.0), base + vec2(0.0, tip)], stroke);
                painter.line_segment([base + vec2(0.0, tip), base + vec2(half, 0.0)], stroke);
            }
        }
        Icon::Swap => {
            let half = size * 0.38;
            let head = size * 0.16;
            for (dy, right) in [(-size * 0.17, true), (size * 0.17, false)] {
                let y = center.y + dy;
                let (from, to) = if right {
                    (center.x - half, center.x + half)
                } else {
                    (center.x + half, center.x - half)
                };
                painter.line_segment([pos2(from, y), pos2(to, y)], stroke);
                let back = if right { -head } else { head };
                painter.line_segment([pos2(to, y), pos2(to + back, y - head)], stroke);
                painter.line_segment([pos2(to, y), pos2(to + back, y + head)], stroke);
            }
        }
        Icon::Band => {
            // Three track rows, as the track list draws them: a colour square and a bar.
            let left = center.x - size * 0.44;
            let right = center.x + size * 0.44;
            let square = size * 0.24;
            let bar = Stroke::new(size * 0.13, color);
            for dy in [-0.33_f32, 0.0, 0.33] {
                let y = center.y + dy * size;
                painter.rect_filled(
                    Rect::from_center_size(pos2(left + square / 2.0, y), vec2(square, square)),
                    1.5,
                    color,
                );
                painter.line_segment([pos2(left + square * 1.6, y), pos2(right, y)], bar);
            }
        }
        Icon::Add => {
            let half = size * 0.42;
            painter.line_segment([center - vec2(half, 0.0), center + vec2(half, 0.0)], stroke);
            painter.line_segment([center - vec2(0.0, half), center + vec2(0.0, half)], stroke);
        }
        Icon::Delete => {
            // A trash can: a lid with its handle, and below it a slightly tapered body with
            // two ribs.
            let lid = center.y - size * 0.24;
            let lid_half = size * 0.38;
            painter.line_segment(
                [
                    pos2(center.x - lid_half, lid),
                    pos2(center.x + lid_half, lid),
                ],
                stroke,
            );
            let handle = size * 0.13;
            painter.add(Shape::line(
                vec![
                    pos2(center.x - handle, lid),
                    pos2(center.x - handle, lid - size * 0.13),
                    pos2(center.x + handle, lid - size * 0.13),
                    pos2(center.x + handle, lid),
                ],
                stroke,
            ));
            let top = lid + size * 0.12;
            let bottom = center.y + size * 0.42;
            let (top_half, bottom_half) = (size * 0.29, size * 0.23);
            painter.add(Shape::line(
                vec![
                    pos2(center.x - top_half, top),
                    pos2(center.x - bottom_half, bottom),
                    pos2(center.x + bottom_half, bottom),
                    pos2(center.x + top_half, top),
                ],
                stroke,
            ));
            for side in [-1.0, 1.0] {
                let x = center.x + side * size * 0.09;
                painter.line_segment(
                    [pos2(x, top + size * 0.08), pos2(x, bottom - size * 0.1)],
                    stroke,
                );
            }
        }
        Icon::Rename => {
            // A pencil: a thin body from the lower left to the upper right, and its tip.
            let tip_at = center + vec2(-size * 0.34, size * 0.34);
            let end = center + vec2(size * 0.32, -size * 0.34);
            let direction = (end - tip_at).normalized();
            let across = vec2(-direction.y, direction.x) * (size * 0.09);
            painter.line_segment([tip_at + across, end + across], stroke);
            painter.line_segment([tip_at - across, end - across], stroke);
            painter.line_segment([end - across, end + across], stroke);
            painter.add(Shape::convex_polygon(
                vec![
                    tip_at + across,
                    tip_at - across,
                    tip_at - direction * (size * 0.18),
                ],
                stroke.color,
                Stroke::NONE,
            ));
        }
        Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight => {
            let whole = size * 0.8;
            for (row, share) in [1.0, 0.55, 0.85, 0.4].into_iter().enumerate() {
                let y = center.y + (row as f32 - 1.5) * size * 0.22;
                let width = whole * share;
                let left = match icon {
                    Icon::AlignLeft => center.x - whole / 2.0,
                    Icon::AlignRight => center.x + whole / 2.0 - width,
                    _ => center.x - width / 2.0,
                };
                painter.hline(left..=(left + width), y, stroke);
            }
        }
        Icon::Eye => {
            // An almond outline of two lids meeting at the corners, and a round pupil.
            let half = size * 0.46;
            let left = center + vec2(-half, 0.0);
            let right = center + vec2(half, 0.0);
            for lid in [-1.0, 1.0] {
                painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
                    [left, center + vec2(0.0, lid * size * 0.62), right],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            painter.circle_filled(center, size * 0.17, color);
        }
        Icon::EyeOff => {
            // The same eye, with a slash: hidden.
            let half = size * 0.46;
            let left = center + vec2(-half, 0.0);
            let right = center + vec2(half, 0.0);
            for lid in [-1.0, 1.0] {
                painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(
                    [left, center + vec2(0.0, lid * size * 0.62), right],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            painter.circle_filled(center, size * 0.17, color);
            painter.line_segment(
                [
                    center + vec2(-size * 0.5, size * 0.5),
                    center + vec2(size * 0.5, -size * 0.5),
                ],
                stroke,
            );
        }
        Icon::Moon => {
            // A crescent: the outline of a disc with a second, equal disc bitten out of
            // its upper right.
            let r = size * 0.42;
            let towards = -std::f32::consts::FRAC_PI_4;
            let bite = 0.9 * r;
            let opening = (bite / (2.0 * r)).acos();
            let inner = center + vec2(towards.cos(), towards.sin()) * bite;
            let at = |c: Pos2, angle: f32| c + vec2(angle.cos(), angle.sin()) * r;
            let steps = 24;
            let mut points = Vec::with_capacity(2 * steps + 2);
            let (from, to) = (towards + opening, towards + std::f32::consts::TAU - opening);
            for i in 0..=steps {
                points.push(at(center, from + (to - from) * i as f32 / steps as f32));
            }
            let back = towards + std::f32::consts::PI;
            let (from, to) = (back + opening, back - opening);
            for i in 1..steps {
                points.push(at(inner, from + (to - from) * i as f32 / steps as f32));
            }
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Filter => {
            // A magnifying glass, the clearest small sign for narrowing a list: drawn from
            // outlines (a ring and a round-ended handle) so its curve stays smooth at the
            // small sizes it is shown at.
            super::vector_icon::paint(painter, rect, "filter", MAGNIFIER, color);
        }
        Icon::StompBox => {
            // A pedal from the front: a tall rounded box with four corner screws, a meter
            // window at the top, its knob below and the concentric footswitch at the
            // bottom; a jack sticks out on either side.
            let body = Rect::from_center_size(center, vec2(size * 0.68, size * 0.94));
            painter.rect_stroke(body, size * 0.10, stroke, egui::StrokeKind::Inside);
            let thin = Stroke::new((stroke.width * 0.7).max(0.7), stroke.color);
            let dot = (size * 0.018).max(0.55);
            for dx in [body.left() + size * 0.07, body.right() - size * 0.07] {
                for dy in [body.top() + size * 0.06, body.bottom() - size * 0.06] {
                    painter.circle_stroke(pos2(dx, dy), dot, thin);
                }
            }
            // The meter: a window with a semicircle of ticks and a needle.
            let meter = Rect::from_min_size(
                pos2(body.left() + size * 0.11, body.top() + size * 0.12),
                vec2(size * 0.46, size * 0.19),
            );
            painter.rect_stroke(meter, size * 0.02, thin, egui::StrokeKind::Inside);
            let pivot = pos2(meter.center().x, meter.bottom() - size * 0.02);
            let tick_outer = meter.width() * 0.42;
            for step in 0..=6 {
                let angle = std::f32::consts::PI + std::f32::consts::PI * step as f32 / 6.0;
                let (sin, cos) = angle.sin_cos();
                let at = |radius: f32| pos2(pivot.x + cos * radius, pivot.y + sin * radius);
                painter.line_segment([at(tick_outer * 0.72), at(tick_outer)], thin);
            }
            painter.line_segment(
                [
                    pivot,
                    pos2(pivot.x + size * 0.09, pivot.y - tick_outer * 0.78),
                ],
                thin,
            );
            // The knob, with its pointer.
            let knob = pos2(center.x, body.top() + size * 0.47);
            painter.circle_stroke(knob, size * 0.09, thin);
            painter.line_segment(
                [knob, pos2(knob.x + size * 0.01, knob.y - size * 0.08)],
                thin,
            );
            // The footswitch: two concentric circles.
            let switch = pos2(center.x, body.top() + size * 0.76);
            painter.circle_stroke(switch, size * 0.13, thin);
            painter.circle_stroke(switch, size * 0.07, thin);
            // The jacks on both sides.
            let jack = center.y + size * 0.02;
            painter.line_segment(
                [
                    pos2(body.left() - size * 0.05, jack),
                    pos2(body.left(), jack),
                ],
                thin,
            );
            painter.line_segment(
                [
                    pos2(body.right(), jack),
                    pos2(body.right() + size * 0.05, jack),
                ],
                thin,
            );
        }
        Icon::TuningFork => {
            // A tuning fork: two prongs, the U where they meet, a stem and a base.
            let half = size * 0.24;
            let top = center.y - size * 0.44;
            let bend = center.y + size * 0.02;
            painter.line_segment(
                [pos2(center.x - half, top), pos2(center.x - half, bend)],
                stroke,
            );
            painter.line_segment(
                [pos2(center.x + half, top), pos2(center.x + half, bend)],
                stroke,
            );
            let u: Vec<_> = (0..=10)
                .map(|step| {
                    let t = std::f32::consts::PI * step as f32 / 10.0;
                    pos2(center.x - t.cos() * half, bend + t.sin() * half * 0.55)
                })
                .collect();
            painter.add(Shape::line(u, stroke));
            painter.line_segment(
                [
                    pos2(center.x, bend + half * 0.55),
                    pos2(center.x, center.y + size * 0.32),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(center.x - size * 0.14, center.y + size * 0.32),
                    pos2(center.x + size * 0.14, center.y + size * 0.32),
                ],
                stroke,
            );
        }
        Icon::Tuner => {
            // A sound wave: one sine period and a half across the icon, as the tuner draws
            // the tone it plays.
            let width = size * 0.42;
            let amplitude = size * 0.3;
            let wave: Vec<_> = (0..=24)
                .map(|step| {
                    let share = step as f32 / 24.0;
                    let x = center.x - width + 2.0 * width * share;
                    pos2(
                        x,
                        center.y - amplitude * (share * 3.0 * std::f32::consts::PI).sin(),
                    )
                })
                .collect();
            painter.add(Shape::line(wave, stroke));
        }
        Icon::Voices => {
            // Two notes over each other as two voices are written: stem up, stem down.
            for up in [1.0_f32, -1.0] {
                let head = pos2(center.x, center.y - up * size * 0.15);
                painter.add(egui::epaint::EllipseShape::filled(
                    head,
                    vec2(size * 0.15, size * 0.11),
                    stroke.color,
                ));
                let stem_x = head.x + up * size * 0.13;
                painter.line_segment(
                    [
                        pos2(stem_x, head.y),
                        pos2(stem_x, center.y - up * size * 0.52),
                    ],
                    stroke,
                );
            }
        }
        Icon::StepEntry => {
            // A note (a slanted head with its stem) and a chevron after it.
            let head = pos2(center.x - size * 0.22, center.y + size * 0.2);
            painter.add(egui::epaint::EllipseShape::filled(
                head,
                vec2(size * 0.15, size * 0.11),
                stroke.color,
            ));
            let stem_x = head.x + size * 0.13;
            painter.line_segment(
                [pos2(stem_x, head.y), pos2(stem_x, center.y - size * 0.38)],
                stroke,
            );
            let tip = pos2(center.x + size * 0.42, center.y);
            let reach = size * 0.17;
            painter.add(Shape::line(
                vec![
                    pos2(tip.x - reach, tip.y - reach),
                    tip,
                    pos2(tip.x - reach, tip.y + reach),
                ],
                stroke,
            ));
        }
        Icon::Fretboard => {
            // Three strings crossed by three frets, with one note on the middle string.
            let (half_w, half_h) = (size * 0.44, size * 0.3);
            for share in [-1.0_f32, 0.0, 1.0] {
                let y = center.y + half_h * share;
                painter.line_segment(
                    [pos2(center.x - half_w, y), pos2(center.x + half_w, y)],
                    stroke,
                );
            }
            for share in [-1.0_f32, -0.2, 0.6] {
                let x = center.x + half_w * share;
                painter.line_segment(
                    [pos2(x, center.y - half_h), pos2(x, center.y + half_h)],
                    stroke,
                );
            }
            painter.circle_filled(
                pos2(center.x + half_w * 0.2, center.y),
                size * 0.13,
                stroke.color,
            );
        }
        Icon::PianoKeys => {
            // Three white keys in a frame, a black key over each gap.
            let (half_w, half_h) = (size * 0.42, size * 0.36);
            let frame = Rect::from_center_size(center, vec2(2.0 * half_w, 2.0 * half_h));
            painter.rect_stroke(frame, 1.5, stroke, egui::StrokeKind::Inside);
            for share in [-1.0_f32 / 3.0, 1.0 / 3.0] {
                let x = center.x + half_w * share;
                painter.line_segment([pos2(x, frame.top()), pos2(x, frame.bottom())], stroke);
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(x - size * 0.09, frame.top()),
                        pos2(x + size * 0.09, center.y + half_h * 0.15),
                    ),
                    0.0,
                    stroke.color,
                );
            }
        }
        Icon::Samples => {
            // Bars about a middle line, falling off as a struck sound does, in a frame.
            let half = vec2(size * 0.42, size * 0.36);
            let frame = Rect::from_center_size(center, 2.0 * half);
            painter.rect_stroke(frame, 1.5, stroke, egui::StrokeKind::Inside);
            for (across, tall) in [
                (-0.57_f32, 0.62_f32),
                (-0.19, 0.42),
                (0.19, 0.24),
                (0.57, 0.1),
            ] {
                let x = center.x + half.x * across;
                let reach = half.y * tall;
                painter.line_segment(
                    [pos2(x, center.y - reach), pos2(x, center.y + reach)],
                    stroke,
                );
            }
        }
        Icon::DrumMap => {
            // A drum from the side (its shell between two hoops) and two crossed sticks.
            let (half_w, half_h) = (size * 0.36, size * 0.2);
            let shell = Rect::from_center_size(
                pos2(center.x, center.y + size * 0.16),
                vec2(2.0 * half_w, 2.0 * half_h),
            );
            painter.rect_stroke(shell, 2.0, stroke, egui::StrokeKind::Inside);
            for (from, to) in [(-0.42_f32, 0.12_f32), (0.42, -0.12)] {
                painter.line_segment(
                    [
                        pos2(center.x + size * from, center.y - size * 0.42),
                        pos2(center.x + size * to, shell.top()),
                    ],
                    stroke,
                );
            }
        }
        Icon::SpeedTrainer => {
            // A line that climbs, dips and climbs again to an arrow at the top right:
            // faster and faster.
            let at = |x: f32, y: f32| center + vec2(x, y) * size;
            let line = vec![
                at(-0.42, 0.3),
                at(-0.12, 0.0),
                at(0.06, 0.16),
                at(0.4, -0.18),
            ];
            painter.add(Shape::line(line, stroke));
            let tip = at(0.42, -0.2);
            painter.add(Shape::line(
                vec![at(0.12, -0.2), tip, at(0.42, 0.1)],
                stroke,
            ));
        }
        Icon::Mute => {
            // A loudspeaker: the box and its cone, outlined, then a cross where the sound
            // would be.
            let (left, joint, mouth) = (
                center.x - size * 0.42,
                center.x - size * 0.22,
                center.x + size * 0.02,
            );
            let (small, large) = (size * 0.12, size * 0.32);
            painter.add(Shape::closed_line(
                vec![
                    pos2(left, center.y - small),
                    pos2(joint, center.y - small),
                    pos2(mouth, center.y - large),
                    pos2(mouth, center.y + large),
                    pos2(joint, center.y + small),
                    pos2(left, center.y + small),
                ],
                stroke,
            ));
            let (near, far, arm) = (center.x + size * 0.16, center.x + size * 0.4, size * 0.12);
            painter.line_segment(
                [pos2(near, center.y - arm), pos2(far, center.y + arm)],
                stroke,
            );
            painter.line_segment(
                [pos2(near, center.y + arm), pos2(far, center.y - arm)],
                stroke,
            );
        }
        Icon::Waveform => {
            // A recording's waveform: bars of different heights about a middle line.
            let heights = [0.18, 0.42, 0.7, 0.36, 0.86, 0.52, 0.24, 0.6, 0.3];
            let step = size * 0.9 / heights.len() as f32;
            for (index, height) in heights.iter().enumerate() {
                let x = center.x - size * 0.45 + step * (index as f32 + 0.5);
                let half = size * 0.5 * height;
                painter.line_segment([pos2(x, center.y - half), pos2(x, center.y + half)], stroke);
            }
        }
        Icon::Disc => {
            // A CD: the disc, its spindle hole, a data ring and a shiny highlight.
            painter.circle_stroke(center, size * 0.43, stroke);
            painter.circle_stroke(center, size * 0.13, stroke);
            painter.circle_filled(center, size * 0.035, color);
            // A short bright arc across the upper left of the surface.
            let glint: Vec<Pos2> = (0..=6)
                .map(|step| {
                    let angle = -2.35 + 0.75 * step as f32 / 6.0;
                    center + vec2(size * 0.29 * angle.cos(), size * 0.29 * angle.sin())
                })
                .collect();
            painter.add(Shape::line(glint, stroke));
        }
        Icon::Camera => {
            // A film camera: a body, two reels on top and the lens at the front.
            let body = Rect::from_center_size(
                center + vec2(-size * 0.03, size * 0.1),
                vec2(size * 0.64, size * 0.4),
            );
            painter.rect_stroke(body, size * 0.06, stroke, egui::StrokeKind::Middle);
            for reel in [-size * 0.18, size * 0.1] {
                let reel_center = center + vec2(reel, -size * 0.2);
                painter.circle_stroke(reel_center, size * 0.14, stroke);
                painter.circle_filled(reel_center, size * 0.035, color);
            }
            let lens = Rect::from_center_size(
                center + vec2(size * 0.34, size * 0.1),
                vec2(size * 0.14, size * 0.22),
            );
            painter.rect_stroke(lens, size * 0.02, stroke, egui::StrokeKind::Middle);
        }
        Icon::Notes => {
            // Two beamed eighth notes.
            let left = center + vec2(-size * 0.24, size * 0.2);
            let right = center + vec2(size * 0.22, size * 0.1);
            let head = size * 0.11;
            painter.circle_filled(left, head, color);
            painter.circle_filled(right, head, color);
            let (left_stem, right_stem) = (
                pos2(left.x + head * 0.85, center.y - size * 0.28),
                pos2(right.x + head * 0.85, center.y - size * 0.4),
            );
            painter.line_segment([pos2(left.x + head * 0.85, left.y), left_stem], stroke);
            painter.line_segment([pos2(right.x + head * 0.85, right.y), right_stem], stroke);
            painter.line_segment([left_stem, right_stem], stroke);
        }
        Icon::FilmStrip => {
            // The strip's outline and a row of holes along each edge.
            let strip = Rect::from_center_size(center, vec2(size * 0.84, size * 0.68));
            painter.rect_stroke(strip, size * 0.05, stroke, egui::StrokeKind::Middle);
            for y in [strip.top() + size * 0.15, strip.bottom() - size * 0.15] {
                for column in [-1.0_f32, 0.0, 1.0] {
                    painter.rect_filled(
                        Rect::from_center_size(
                            pos2(center.x + column * size * 0.24, y),
                            vec2(size * 0.12, size * 0.1),
                        ),
                        0.0,
                        color,
                    );
                }
            }
        }
        Icon::Sections => {
            // The section list: three rows, each a marker block and its name's line.
            let left = center.x - size * 0.38;
            for (row, length) in [(-1.0_f32, 0.5), (0.0, 0.38), (1.0, 0.46)] {
                let y = center.y + row * size * 0.27;
                painter.rect_filled(
                    Rect::from_center_size(
                        pos2(left + size * 0.06, y),
                        vec2(size * 0.12, size * 0.16),
                    ),
                    1.0,
                    color,
                );
                let start = left + size * 0.22;
                painter.line_segment([pos2(start, y), pos2(start + size * length, y)], stroke);
            }
        }
        Icon::Link => {
            // Two rounded links, overlapping on the diagonal.
            let link = vec2(size * 0.52, size * 0.28);
            for offset in [
                vec2(-size * 0.17, size * 0.0),
                vec2(size * 0.17, size * 0.0),
            ] {
                let rect = Rect::from_center_size(center + offset, link);
                painter.rect_stroke(rect, size * 0.14, stroke, egui::StrokeKind::Middle);
            }
        }
        Icon::Power => {
            // A ring open at the top, with the switch line through the gap.
            let radius = size * 0.36;
            let gap = 0.55;
            let points: Vec<Pos2> = (0..=20)
                .map(|step| {
                    let share = step as f32 / 20.0;
                    let angle = -std::f32::consts::FRAC_PI_2
                        + gap
                        + (std::f32::consts::TAU - 2.0 * gap) * share;
                    center + vec2(radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            painter.add(Shape::line(points, stroke));
            painter.line_segment(
                [
                    center + vec2(0.0, -size * 0.46),
                    center + vec2(0.0, -size * 0.06),
                ],
                stroke,
            );
        }
        Icon::Video => {
            // A screen with a play triangle.
            let screen = Rect::from_center_size(center, vec2(size * 0.82, size * 0.58));
            painter.rect_stroke(screen, size * 0.08, stroke, egui::StrokeKind::Middle);
            let half = size * 0.15;
            painter.add(Shape::convex_polygon(
                vec![
                    center + vec2(-half * 0.6, -half),
                    center + vec2(half, 0.0),
                    center + vec2(-half * 0.6, half),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::YouTube => {
            // YouTube's colours on the Video icon's shape, filled: a red rounded screen
            // and a white play triangle (`color` is not used).
            let screen = Rect::from_center_size(center, vec2(size * 0.9, size * 0.64));
            painter.rect_filled(screen, size * 0.16, YOUTUBE_RED);
            let half = size * 0.19;
            painter.add(Shape::convex_polygon(
                vec![
                    center + vec2(-half * 0.7, -half),
                    center + vec2(half, 0.0),
                    center + vec2(-half * 0.7, half),
                ],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        Icon::Speaker => {
            // The outline of a speaker (a short box and its cone, one closed line) and two
            // waves from the cone's mouth, drawn as thin as the eye's lids.
            let shift = size * 0.03;
            let at = |x: f32, y: f32| center + vec2(x * size + shift, y * size);
            let outline = vec![
                at(-0.40, -0.14),
                at(-0.22, -0.14),
                at(-0.02, -0.34),
                at(-0.02, 0.34),
                at(-0.22, 0.14),
                at(-0.40, 0.14),
            ];
            painter.add(Shape::closed_line(outline, stroke));
            let mouth = at(-0.02, 0.0);
            let wave = |radius: f32, span: f32| -> Vec<Pos2> {
                (0..=12)
                    .map(|step| {
                        let angle = -span + 2.0 * span * step as f32 / 12.0;
                        mouth + vec2(angle.cos(), angle.sin()) * radius * size
                    })
                    .collect()
            };
            painter.add(Shape::line(wave(0.18, 0.75), stroke));
            painter.add(Shape::line(wave(0.36, 0.72), stroke));
        }
        Icon::Volume => {
            // A loudspeaker: a box with a cone, and two sound arcs.
            let body = Rect::from_center_size(
                center + vec2(-size * 0.28, 0.0),
                vec2(size * 0.16, size * 0.22),
            );
            painter.rect_filled(body, 1.0, color);
            painter.add(Shape::convex_polygon(
                vec![
                    body.right_top(),
                    center + vec2(size * 0.02, -size * 0.3),
                    center + vec2(size * 0.02, size * 0.3),
                    body.right_bottom(),
                ],
                color,
                Stroke::NONE,
            ));
            let mouth = center + vec2(size * 0.04, 0.0);
            for (radius, span) in [(size * 0.16, 0.75), (size * 0.28, 0.7)] {
                let points: Vec<Pos2> = (0..=8)
                    .map(|step| {
                        let share = step as f32 / 8.0;
                        let angle = -span + 2.0 * span * share;
                        mouth + vec2(radius * angle.cos(), radius * angle.sin())
                    })
                    .collect();
                painter.add(Shape::line(points, stroke));
            }
        }
        Icon::SyncMarker => {
            // One sync marker: a flag on a stem, as the markers in the strip (without the
            // waveform line the AutoSync icon has).
            let top = center.y - size * 0.36;
            let head = size * 0.15;
            painter.line_segment(
                [
                    pos2(center.x, top + head),
                    pos2(center.x, center.y + size * 0.4),
                ],
                stroke,
            );
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(center.x - size * 0.16, top),
                    pos2(center.x + size * 0.16, top),
                    pos2(center.x, top + head * 1.2),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::VideoSync => {
            // The same marker, but its flag is a video screen with a play triangle: pin
            // the video's frame here.
            let screen = Rect::from_center_size(
                center + vec2(0.0, -size * 0.24),
                vec2(size * 0.52, size * 0.32),
            );
            painter.line_segment(
                [
                    pos2(center.x, screen.bottom()),
                    pos2(center.x, center.y + size * 0.4),
                ],
                stroke,
            );
            painter.rect_stroke(screen, size * 0.05, stroke, egui::StrokeKind::Middle);
            let half = size * 0.09;
            painter.add(Shape::convex_polygon(
                vec![
                    screen.center() + vec2(-half * 0.6, -half),
                    screen.center() + vec2(half, 0.0),
                    screen.center() + vec2(-half * 0.6, half),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::AutoSync => {
            // A flat wave along the bottom and two bar markers (a line with a head) on it.
            let base = center.y + size * 0.24;
            let wave: Vec<Pos2> = (0..=24)
                .map(|step| {
                    let share = step as f32 / 24.0;
                    let x = center.x - size * 0.46 + size * 0.92 * share;
                    pos2(
                        x,
                        base - size * 0.1 * (share * 4.0 * std::f32::consts::TAU).sin(),
                    )
                })
                .collect();
            painter.add(Shape::line(wave, stroke));
            for x in [center.x - size * 0.2, center.x + size * 0.24] {
                let top = center.y - size * 0.42;
                painter.line_segment(
                    [pos2(x, top + size * 0.14), pos2(x, base + size * 0.14)],
                    stroke,
                );
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(x - size * 0.1, top),
                        pos2(x + size * 0.1, top),
                        pos2(x, top + size * 0.16),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        Icon::WholeTimeline => {
            // A long timeline between two end ticks, a short stretch of it filled.
            let half = size * 0.42;
            painter.line_segment(
                [
                    pos2(center.x - half, center.y),
                    pos2(center.x + half, center.y),
                ],
                stroke,
            );
            for side in [-1.0_f32, 1.0] {
                let x = center.x + side * half;
                painter.line_segment(
                    [
                        pos2(x, center.y - size * 0.18),
                        pos2(x, center.y + size * 0.18),
                    ],
                    stroke,
                );
            }
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(center.x - size * 0.08, center.y - size * 0.12),
                    pos2(center.x + size * 0.14, center.y + size * 0.12),
                ),
                1.0,
                color,
            );
        }
        Icon::Bell => {
            // A bell: a dome flaring out to a rim, the rim's line, and the clapper below.
            let rim_y = center.y + size * 0.22;
            let mut outline = Vec::new();
            for step in 0..=20 {
                let angle = std::f32::consts::PI * (1.0 + step as f32 / 20.0);
                outline.push(center + vec2(0.0, -size * 0.12) + Vec2::angled(angle) * size * 0.26);
            }
            let left = pos2(center.x - size * 0.26, center.y - size * 0.12);
            let right = pos2(center.x + size * 0.26, center.y - size * 0.12);
            let mut shape = vec![pos2(center.x - size * 0.4, rim_y)];
            shape.push(pos2(left.x, rim_y - size * 0.12));
            shape.push(left);
            shape.extend(outline);
            shape.push(right);
            shape.push(pos2(right.x, rim_y - size * 0.12));
            shape.push(pos2(center.x + size * 0.4, rim_y));
            shape.push(pos2(center.x - size * 0.4, rim_y));
            painter.add(Shape::line(shape, stroke));
            painter.line_segment(
                [
                    pos2(center.x, center.y - size * 0.44),
                    pos2(center.x, center.y - size * 0.38),
                ],
                stroke,
            );
            painter.circle_filled(pos2(center.x, rim_y + size * 0.12), size * 0.08, color);
        }
        Icon::Solo => {
            // Headphones: the band over the top and a cup at each end.
            let radius = size * 0.36;
            let hub = pos2(center.x, center.y + size * 0.06);
            let band: Vec<_> = (0..=16)
                .map(|step| {
                    let angle = std::f32::consts::PI * (1.0 + step as f32 / 16.0);
                    hub + Vec2::angled(angle) * radius
                })
                .collect();
            painter.add(Shape::line(band, stroke));
            for side in [-1.0_f32, 1.0] {
                let outer = center.x + side * size * 0.42;
                let inner = center.x + side * size * 0.24;
                let cup = Rect::from_x_y_ranges(
                    outer.min(inner)..=outer.max(inner),
                    (center.y + size * 0.02)..=(center.y + size * 0.38),
                );
                painter.rect_filled(cup, size * 0.06, color);
            }
        }
        Icon::MoveUp | Icon::MoveDown => {
            // Drawn pointing up, mirrored for down.
            let sign = if matches!(icon, Icon::MoveUp) {
                1.0
            } else {
                -1.0
            };
            let half = size * 0.45;
            let tip = center - vec2(0.0, half * sign);
            painter.line_segment([tip, center + vec2(0.0, half * sign)], stroke);
            for side in [-1.0, 1.0] {
                painter.line_segment(
                    [tip, tip + vec2(side * half * 0.7, half * 0.7 * sign)],
                    stroke,
                );
            }
        }
        Icon::WindowMinimize => {
            let y = center.y + size * 0.1;
            painter.line_segment(
                [pos2(rect.left(), y), pos2(rect.right(), y)],
                Stroke::new(1.0, color),
            );
        }
        Icon::WindowMaximize => {
            painter.rect_stroke(
                rect.shrink(0.5),
                0.0,
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
        }
        Icon::WindowRestore => {
            let back = Rect::from_min_max(
                rect.min + vec2(size * 0.25, 0.0),
                rect.max - vec2(0.0, size * 0.25),
            );
            let front = Rect::from_min_max(
                rect.min + vec2(0.0, size * 0.25),
                rect.max - vec2(size * 0.25, 0.0),
            );
            painter.rect_stroke(
                back.shrink(0.5),
                0.0,
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(front, 0.0, Color32::TRANSPARENT);
            painter.rect_stroke(
                front.shrink(0.5),
                0.0,
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
        }
        Icon::WindowClose => {
            let thin = Stroke::new(1.2, color);
            painter.line_segment([rect.left_top(), rect.right_bottom()], thin);
            painter.line_segment([rect.right_top(), rect.left_bottom()], thin);
        }
        Icon::PanelLeft | Icon::PanelBottom | Icon::PanelRight => {
            let frame = Rect::from_center_size(center, vec2(size, size * 0.8));
            painter.rect_stroke(
                frame,
                1.5,
                Stroke::new(1.2, color),
                egui::StrokeKind::Inside,
            );
            let part = match icon {
                Icon::PanelLeft => Rect::from_min_max(
                    frame.min,
                    pos2(frame.left() + frame.width() * 0.32, frame.bottom()),
                ),
                Icon::PanelRight => Rect::from_min_max(
                    pos2(frame.right() - frame.width() * 0.32, frame.top()),
                    frame.max,
                ),
                _ => Rect::from_min_max(
                    pos2(frame.left(), frame.bottom() - frame.height() * 0.38),
                    frame.max,
                ),
            };
            painter.rect_filled(part, 1.5, color);
        }
    }
}

/// A metronome body with its pendulum, centered on `center` at `size`.
fn paint_metronome(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let bottom = center.y + size * 0.44;
    let top = center.y - size * 0.44;
    let half_bottom = size * 0.36;
    let half_top = size * 0.16;
    painter.add(Shape::closed_line(
        vec![
            pos2(center.x - half_bottom, bottom),
            pos2(center.x - half_top, top),
            pos2(center.x + half_top, top),
            pos2(center.x + half_bottom, bottom),
        ],
        stroke,
    ));
    // The pendulum leans right from the foot, with a small weight on it.
    let foot = pos2(center.x, bottom - size * 0.12);
    let end = pos2(center.x + size * 0.34, top + size * 0.08);
    painter.line_segment([foot, end], Stroke::new(1.2, color));
    let weight = foot + (end - foot) * 0.62;
    painter.circle_filled(weight, size * 0.1, color);
}

/// The filter's magnifying glass in a 100 by 100 box: a ring (lens) and its handle.
const MAGNIFIER: &[super::vector_icon::Part] = &[
    super::vector_icon::Part::Fill(&[
        "M 42 12 C 58.6 12 72 25.4 72 42 C 72 58.6 58.6 72 42 72 C 25.4 72 12 58.6 12 42 \
         C 12 25.4 25.4 12 42 12 Z",
        "M 42 21 C 53.6 21 63 30.4 63 42 C 63 53.6 53.6 63 42 63 C 30.4 63 21 53.6 21 42 \
         C 21 30.4 30.4 21 42 21 Z",
    ]),
    super::vector_icon::Part::Line("M 64 64 L 86 86", 11.0),
];

/// An arc around `center` from angle `from` to `to` (radians; increasing is clockwise on
/// screen) with a filled arrowhead at `to`, pointing the way the arc runs.
fn paint_arc_arrow(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    from: f32,
    to: f32,
    size: f32,
    color: Color32,
) {
    let sign = if to >= from { 1.0 } else { -1.0 };
    // The line stops short of the tip, so the head stays sharp.
    let head = size * 0.26;
    let line_end = to - sign * (head * 0.6 / radius);
    let steps = 14;
    let points: Vec<Pos2> = (0..=steps)
        .map(|step| {
            let angle = from + (line_end - from) * (step as f32) / (steps as f32);
            center + Vec2::angled(angle) * radius
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    let radial = Vec2::angled(to);
    let tangent = Vec2::new(-radial.y, radial.x) * sign;
    let base = center + radial * radius - tangent * (head * 0.55);
    painter.add(Shape::convex_polygon(
        vec![
            base + tangent * head,
            base + radial * (head * 0.5),
            base - radial * (head * 0.5),
        ],
        color,
        Stroke::NONE,
    ));
}

/// A filled triangle centered on `center`; `right` points it right, else left.
fn paint_triangle(painter: &Painter, center: Pos2, half: f32, right: bool, color: Color32) {
    let direction = if right { 1.0 } else { -1.0 };
    painter.add(Shape::convex_polygon(
        vec![
            center + vec2(-direction * half, -half),
            center + vec2(direction * half, 0.0),
            center + vec2(-direction * half, half),
        ],
        color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod step_field_tests {
    #![allow(clippy::unwrap_used)]
    use egui_kittest::{Harness, kittest::Queryable as _};

    /// The field is as high as a list beside it, its steps are two equal halves, and a step at
    /// its end does nothing.
    #[test]
    fn a_stepped_value_lines_up_with_a_list_and_steps_within_its_limits() {
        let mut harness = Harness::new_ui_state(
            |ui, value: &mut i32| {
                crate::app::style::install(ui.ctx());
                ui.horizontal(|ui| {
                    let down = ("Fewer", "Fewer", *value > 1);
                    let up = ("More", "More", *value < 3);
                    let (down, up) = super::step_field(ui, &value.to_string(), 52.0, down, up);
                    *value += i32::from(up) - i32::from(down);
                    let list = egui::ComboBox::from_label("List").selected_text("One");
                    let _ = list.show_ui(ui, |_| ());
                });
            },
            2,
        );
        harness.run();
        let field = harness.get_by_label("2").rect();
        let list = harness.get_by_role(egui::Role::ComboBox).rect();
        assert!(
            (field.height() - list.height()).abs() <= 1.0,
            "{field:?} {list:?}"
        );
        let (more, fewer) = (
            harness.get_by_label("More").rect(),
            harness.get_by_label("Fewer").rect(),
        );
        assert!((more.height() - fewer.height()).abs() < 0.01);
        assert!(field.contains_rect(more) && field.contains_rect(fewer));
        for (label, value) in [
            ("More", 3),
            ("More", 3),
            ("Fewer", 2),
            ("Fewer", 1),
            ("Fewer", 1),
        ] {
            harness.get_by_label(label).click();
            harness.run();
            assert_eq!(*harness.state(), value, "{label}");
        }
    }
}
