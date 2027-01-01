//! The app's look: one small set of design tokens per theme (surfaces in layers, one accent
//! color, text and line colors), spacing on a 4-pixel grid and the type scale, applied to
//! egui's light and dark styles once; plus the shared building blocks of the shell (panel
//! title bars, titled sections, toolbar groups).
//!
//! The ideas follow MuseScore 4's calm, layered design; the colors are GuitarScore's own.
//! The page's own colors come from `gscore-layout`'s palette.

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Shadow, Stroke, TextStyle,
    Theme, vec2,
};

use crate::fonts::BOLD;

/// The colors of one theme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tokens {
    /// Menu bar, toolbar and status bar: the outermost layer.
    pub chrome: Color32,
    /// Docked panels.
    pub panel: Color32,
    /// The canvas the page lies on.
    pub canvas: Color32,
    /// Controls at rest (buttons, fields), hovered, and pressed.
    pub control: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    /// Lines between areas and around controls.
    pub line: Color32,
    /// Text, and secondary text (labels, hints).
    pub text: Color32,
    pub text_weak: Color32,
    /// The one accent: chosen items, focus, sliders.
    pub accent: Color32,
    /// Text on the accent.
    pub on_accent: Color32,
    /// Mute (red) and solo (amber): the two mixer states that must never be confused,
    /// neither with each other nor with the blue accent.
    pub mute: Color32,
    pub solo: Color32,
    /// The song grid's background: light enough that dark track colors still show on it.
    pub grid: Color32,
    /// Every other row of the song grid, when its stripes are on.
    pub grid_stripe: Color32,
    /// The lines between the song grid's tiles: darker than the tiles, as in Guitar Pro,
    /// so every bar and row reads as a tile of its own.
    pub grid_line: Color32,
}

/// The app's tokens. The chrome is always dark (a soft charcoal, white icons and text),
/// whatever the score's theme: only the page follows the light or dark choice.
pub(crate) const TOKENS: Tokens = Tokens {
    chrome: Color32::from_rgb(0x26, 0x28, 0x2C),
    panel: Color32::from_rgb(0x2E, 0x30, 0x35),
    canvas: Color32::from_rgb(0x46, 0x49, 0x4F),
    control: Color32::from_rgb(0x3A, 0x3D, 0x43),
    control_hover: Color32::from_rgb(0x46, 0x4A, 0x51),
    control_active: Color32::from_rgb(0x52, 0x56, 0x5E),
    line: Color32::from_rgb(0x3B, 0x3E, 0x44),
    text: Color32::from_rgb(0xEE, 0xEF, 0xF1),
    text_weak: Color32::from_rgb(0xA6, 0xAA, 0xB1),
    accent: Color32::from_rgb(0x4C, 0x9A, 0xFF),
    on_accent: Color32::WHITE,
    mute: Color32::from_rgb(0xE0, 0x4A, 0x45),
    solo: Color32::from_rgb(0xE9, 0xA8, 0x2E),
    grid: Color32::from_rgb(0x4A, 0x4D, 0x55),
    grid_stripe: Color32::from_rgb(0x53, 0x56, 0x5F),
    grid_line: Color32::from_rgb(0x2A, 0x2C, 0x31),
};

/// The red behind a window's or tab's close button while it is hovered.
pub(crate) const CLOSE_RED: Color32 = Color32::from_rgb(0xD9, 0x3A, 0x3A);

/// A small mute toggle ("M"): an ordinary button at rest, filled red while it is on, so a
/// muted track (or a bypassed block) cannot be overlooked.
pub(crate) fn mute_button(on: bool) -> egui::Button<'static> {
    toggle_button("M", on, TOKENS.mute, Color32::WHITE)
}

/// A small solo toggle ("S"): an ordinary button at rest, filled amber while it is on. The
/// ink is dark, since white on amber is hard to read.
pub(crate) fn solo_button(on: bool) -> egui::Button<'static> {
    toggle_button("S", on, TOKENS.solo, Color32::from_rgb(0x23, 0x1A, 0x05))
}

/// A small toggle: no color of its own while off, the whole button filled `tint` with `ink`
/// text while `on`, so the color alone says what it does. The letter is monospace, so the
/// mute and solo buttons come out exactly as wide as each other.
pub(crate) fn toggle_button(
    letter: &str,
    on: bool,
    tint: Color32,
    ink: Color32,
) -> egui::Button<'static> {
    let text = RichText::new(letter).monospace();
    if on {
        egui::Button::new(text.color(ink))
            .selected(true)
            .fill(tint)
            .stroke(Stroke::new(1.0, tint))
            .small()
    } else {
        egui::Button::new(text).selected(false).small()
    }
}

/// Widgets drawn on the canvas (its fill is the panels' hover colour): hovered one step
/// lighter, pressed lighter still, so a hover shows there as it does on a panel.
pub(crate) fn on_canvas(ui: &mut egui::Ui) {
    let widgets = &mut ui.visuals_mut().widgets;
    let pressed = TOKENS.control_active.lerp_to_gamma(TOKENS.text, 0.08);
    widgets.hovered.bg_fill = TOKENS.control_active;
    widgets.hovered.weak_bg_fill = TOKENS.control_active;
    widgets.active.bg_fill = pressed;
    widgets.active.weak_bg_fill = pressed;
}

/// A checkbox that is plain to see either way: the box filled in the accent colour with a
/// white tick when ticked, and an outlined lighter box when unticked. `text` keeps its own
/// colour.
pub(crate) fn check_box(ui: &mut egui::Ui, ticked: &mut bool, text: RichText) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        if *ticked {
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_fill = TOKENS.accent;
                state.bg_stroke = Stroke::new(1.5, TOKENS.on_accent);
                state.fg_stroke = Stroke::new(2.0, TOKENS.on_accent);
            }
            widgets.hovered.bg_fill = TOKENS.accent.lerp_to_gamma(Color32::WHITE, 0.15);
        } else {
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                state.bg_fill = TOKENS.control_active;
                state.bg_stroke = Stroke::new(1.5, TOKENS.text_weak);
            }
            widgets.hovered.bg_fill = TOKENS.control_active.lerp_to_gamma(Color32::WHITE, 0.12);
            widgets.hovered.bg_stroke = Stroke::new(1.5, TOKENS.text);
            widgets.active.bg_stroke = Stroke::new(1.5, TOKENS.text);
        }
        ui.checkbox(ticked, text)
    })
    .inner
}

/// The app's tokens (the same in every theme; `ui` keeps call sites uniform).
pub(crate) fn tokens(_ui: &egui::Ui) -> &'static Tokens {
    &TOKENS
}

/// The app's tokens, where only a context is at hand.
pub(crate) fn context_tokens(_ctx: &egui::Context) -> &'static Tokens {
    &TOKENS
}

/// Rounding of controls and of the page shadow.
const RADIUS: u8 = 4;

/// Applies GuitarScore's tokens, spacing and typography and switches egui to its dark
/// theme for good (the chrome does not follow the score's light or dark choice). Both of
/// egui's styles get the same look, so nothing changes if the system theme flips.
pub(crate) fn install(ctx: &egui::Context) {
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.visuals = egui::Visuals::dark();
            apply_tokens(&mut style.visuals, &TOKENS);
            apply_metrics(style);
        });
    }
    ctx.set_theme(Theme::Dark);
}

fn apply_tokens(visuals: &mut egui::Visuals, t: &Tokens) {
    let radius = CornerRadius::same(RADIUS);
    visuals.panel_fill = t.panel;
    visuals.window_fill = t.panel;
    visuals.extreme_bg_color = Color32::from_rgb(0x22, 0x24, 0x27);
    visuals.faint_bg_color = t.control.gamma_multiply(0.45);
    visuals.code_bg_color = t.control;
    visuals.window_stroke = Stroke::new(1.0, t.line);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(100),
    };
    visuals.selection.bg_fill = t.accent;
    visuals.selection.stroke = Stroke::new(1.0, t.on_accent);
    visuals.hyperlink_color = t.accent;
    visuals.override_text_color = None;

    let widgets = &mut visuals.widgets;
    // Labels, separators and frames that do not react.
    widgets.noninteractive.bg_fill = t.panel;
    widgets.noninteractive.weak_bg_fill = t.panel;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    widgets.noninteractive.corner_radius = radius;
    // Controls at rest: filled, no outline (a calm surface), text in the normal color.
    widgets.inactive.bg_fill = t.control;
    widgets.inactive.weak_bg_fill = t.control;
    widgets.inactive.bg_stroke = Stroke::NONE;
    widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    widgets.inactive.corner_radius = radius;
    widgets.inactive.expansion = 0.0;
    widgets.hovered.bg_fill = t.control_hover;
    widgets.hovered.weak_bg_fill = t.control_hover;
    widgets.hovered.bg_stroke = Stroke::NONE;
    widgets.hovered.fg_stroke = Stroke::new(1.5, t.text);
    widgets.hovered.corner_radius = radius;
    widgets.hovered.expansion = 0.0;
    widgets.active.bg_fill = t.control_active;
    widgets.active.weak_bg_fill = t.control_active;
    widgets.active.bg_stroke = Stroke::new(1.0, t.accent);
    widgets.active.fg_stroke = Stroke::new(2.0, t.text);
    widgets.active.corner_radius = radius;
    widgets.active.expansion = 0.0;
    widgets.open.bg_fill = t.control_hover;
    widgets.open.weak_bg_fill = t.control_hover;
    widgets.open.bg_stroke = Stroke::new(1.0, t.line);
    widgets.open.fg_stroke = Stroke::new(1.0, t.text);
    widgets.open.corner_radius = radius;
}

fn apply_metrics(style: &mut egui::Style) {
    let spacing = &mut style.spacing;
    spacing.item_spacing = vec2(8.0, 6.0);
    spacing.button_padding = vec2(8.0, 4.0);
    spacing.menu_margin = Margin::same(6);
    spacing.window_margin = Margin::same(12);
    spacing.indent = 12.0;
    spacing.interact_size = vec2(24.0, 24.0);
    spacing.slider_rail_height = 4.0;
    spacing.combo_width = 120.0;
    // The GTK window's trackpad scrolling stops at the ends, as in other GTK windows.
    if cfg!(target_os = "linux") {
        spacing.scroll.kinetic.rubber_band = false;
    }
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(15.0, FontFamily::Name(BOLD.into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.0, FontFamily::Monospace),
    );
}

/// The frame of the menu bar, toolbar and status bar (the outer chrome layer).
pub(crate) fn chrome_frame(ctx: &egui::Context, vertical: i8) -> Frame {
    let tokens = context_tokens(ctx);
    Frame::new()
        .fill(tokens.chrome)
        .inner_margin(Margin::symmetric(8, vertical))
        .stroke(Stroke::NONE)
}

/// The frame of a docked panel: its fill and a thin line towards the canvas.
pub(crate) fn panel_frame(ctx: &egui::Context) -> Frame {
    let tokens = context_tokens(ctx);
    Frame::new()
        .fill(tokens.panel)
        .inner_margin(Margin::same(0))
        .stroke(Stroke::new(1.0, tokens.line))
}

/// The canvas behind the page.
pub(crate) fn canvas_frame(ctx: &egui::Context) -> Frame {
    let tokens = context_tokens(ctx);
    Frame::new()
        .fill(tokens.canvas)
        .inner_margin(Margin::same(0))
}

/// The frame of one of the app's own (floating) windows: panel fill, a thin edge and no
/// inner margin, so the title bar spans the full width.
pub(crate) fn window_frame(ctx: &egui::Context) -> Frame {
    let tokens = context_tokens(ctx);
    Frame::new()
        .fill(tokens.panel)
        .stroke(Stroke::new(1.0, tokens.line))
        .inner_margin(Margin::same(0))
}

/// One of the app's windows as a sheet over `cover` (the practice view's room above its
/// drawer): fixed there and as large, neither moved nor resized.
pub(crate) fn sheet_window(window: egui::Window<'_>, cover: egui::Rect) -> egui::Window<'_> {
    window
        .resizable(false)
        .movable(false)
        .fixed_pos(cover.min)
        // The outline, a point on either side.
        .fixed_size(cover.size() - vec2(2.0, 2.0))
}

/// The content's width and side margin in a [`sheet_window`] over `cover`: no wider than
/// `width` (its width as a window) and centred, at least 16 points from either edge.
pub(crate) fn sheet_content(cover: egui::Rect, width: f32) -> (f32, i8) {
    let inside = cover.width() - 2.0;
    let side = ((inside - width) / 2.0).clamp(16.0, 120.0).floor();
    ((inside - 2.0 * side).min(width).max(0.0), side as i8)
}

/// Where a floating window of `size` starts: centered in the app, and never so high that
/// its title bar would sit over the toolbar (a tall window like the Sound chain's).
pub(crate) fn centered_window_pos(ctx: &egui::Context, size: egui::Vec2) -> egui::Pos2 {
    let screen = ctx.content_rect();
    let top = (screen.center().y - size.y / 2.0).max(screen.top() + 80.0);
    egui::pos2(
        (screen.center().x - size.x / 2.0).max(screen.left() + 8.0),
        top,
    )
}

/// The title bar of one of the app's own windows, styled like the main title bar (same
/// height and chrome color). Dragging it moves the window via `pos`; returns whether the
/// close button was clicked.
pub(crate) fn window_title_bar(
    ui: &mut egui::Ui,
    title: &str,
    pos: &mut Option<egui::Pos2>,
) -> bool {
    window_title_bar_impl(ui, title, pos, None)
}

/// A [`window_title_bar`] with extra controls at its left (the video's frame steps); the
/// title centers in the room the controls leave.
pub(crate) fn window_title_bar_with(
    ui: &mut egui::Ui,
    title: &str,
    pos: &mut Option<egui::Pos2>,
    mut controls: impl FnMut(&mut egui::Ui),
) -> bool {
    window_title_bar_impl(ui, title, pos, Some(&mut controls))
}

fn window_title_bar_impl(
    ui: &mut egui::Ui,
    title: &str,
    pos: &mut Option<egui::Pos2>,
    controls: Option<&mut dyn FnMut(&mut egui::Ui)>,
) -> bool {
    let tokens = context_tokens(ui.ctx());
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, super::title_bar::TITLE_BAR_HEIGHT),
        egui::Sense::click_and_drag(),
    );
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, tokens.chrome);
    let close_rect =
        egui::Rect::from_min_max(egui::pos2(rect.right() - 34.0, rect.top()), rect.max);
    let controls_right = match controls {
        Some(controls) => {
            let room = egui::Rect::from_min_max(
                egui::pos2(rect.left() + 4.0, rect.top()),
                egui::pos2(rect.left() + 74.0, rect.bottom()),
            );
            // A child that takes no room of its own: the bar is allocated already, and a
            // scope without controls would put what follows back over the bar's lower half.
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(room)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.spacing_mut().item_spacing.x = 4.0;
            child.set_row_height(rect.height());
            controls(&mut child);
            child.min_rect().right().max(rect.left() + 4.0)
        }
        None => rect.left(),
    };
    let title_left = if controls_right > rect.left() + 0.5 {
        (controls_right + 4.0).min(close_rect.left())
    } else {
        rect.left()
    };
    let title_rect = egui::Rect::from_min_max(
        egui::pos2(title_left, rect.top()),
        egui::pos2(close_rect.left(), rect.bottom()),
    );
    painter.text(
        title_rect.center(),
        egui::Align2::CENTER_CENTER,
        title,
        FontId::new(13.0, FontFamily::Name(BOLD.into())),
        tokens.text,
    );
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(position) = pos
    {
        *position += response.drag_delta();
        ui.ctx().request_repaint();
    }
    let close = ui.interact(
        close_rect,
        ui.scope_id().with("window_close"),
        egui::Sense::click(),
    );
    ui.ctx().accesskit_node_builder(close.id, |node| {
        node.set_label(format!("Close {title}"));
        node.set_role(egui::Role::Button);
    });
    if close.hovered() {
        painter.rect_filled(
            close_rect,
            0.0,
            Color32::from_rgb(0xD9, 0x3A, 0x3A).gamma_multiply(0.65),
        );
    }
    let ink = if close.hovered() {
        Color32::WHITE
    } else {
        tokens.text_weak
    };
    let cross = Stroke::new(1.3, ink);
    let cross_rect = close_rect.shrink(12.0);
    painter.line_segment([cross_rect.left_top(), cross_rect.right_bottom()], cross);
    painter.line_segment([cross_rect.right_top(), cross_rect.left_bottom()], cross);
    close.clicked()
}

/// Whether Escape should close the window whose [`egui::Area`] id is `window_id`: it is the
/// topmost floating window (the one the user is looking at), no popup or question covers
/// it, and no text field has the keyboard. The key is taken out of the input, so only that
/// Selects everything in the text field `response`, whose text is `text`, so typing or
/// pasting replaces it.
pub(super) fn select_all_text(ctx: &egui::Context, response: &egui::Response, text: &str) {
    if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, response.id) {
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all_str(text)));
        state.store(ctx, response.id);
    }
}

/// Selects a text field's whole text when the Tab key brought the keyboard to it, as
/// desktop forms do. A click puts the cursor where it hit instead.
pub(super) fn select_when_tabbed_into(ui: &egui::Ui, response: &egui::Response, text: &str) {
    let clicked = ui.input(|input| input.pointer.any_down() || input.pointer.any_released());
    if response.gained_focus() && !clicked {
        select_all_text(ui.ctx(), response, text);
    }
}

/// one window closes.
pub(crate) fn escape_closes(ctx: &egui::Context, window_id: egui::Id) -> bool {
    if ctx.text_edit_focused()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|memory| memory.top_modal_layer().is_some())
    {
        return false;
    }
    if ctx.top_layer_id() != Some(egui::LayerId::new(egui::Order::Middle, window_id)) {
        return false;
    }
    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The room around a shortcut in its box.
const KEY_CAP_ROOM: egui::Vec2 = vec2(12.0, 5.0);

/// Draws a shortcut ("Ctrl+Z") in a box like a key's cap, where `place` puts one of its
/// size; returns the box.
pub(super) fn paint_key_cap(
    painter: &egui::Painter,
    keys: &str,
    ink: Color32,
    place: impl FnOnce(egui::Vec2) -> egui::Pos2,
) -> egui::Rect {
    let text = painter.layout_no_wrap(keys.to_owned(), FontId::proportional(12.0), ink);
    let size = text.size() + KEY_CAP_ROOM;
    let cap = egui::Rect::from_min_size(place(size), size);
    painter.rect_stroke(
        cap,
        4.0,
        Stroke::new(1.0, ink.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    painter.galley(cap.min + KEY_CAP_ROOM / 2.0, text, ink);
    cap
}

/// How large the box of a shortcut is.
pub(super) fn key_cap_size(ui: &egui::Ui, keys: &str) -> egui::Vec2 {
    let font = FontId::proportional(12.0);
    let text = ui
        .painter()
        .layout_no_wrap(keys.to_owned(), font, Color32::PLACEHOLDER);
    text.size() + KEY_CAP_ROOM
}

/// A shortcut in its box, as a label.
pub(super) fn key_cap(ui: &mut egui::Ui, keys: &str) {
    let ink = tokens(ui).text;
    let (rect, response) = ui.allocate_exact_size(key_cap_size(ui, keys), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, keys));
    if ui.is_rect_visible(rect) {
        paint_key_cap(ui.painter(), keys, ink, |_| rect.min);
    }
}

/// A titled section of a panel that can be folded away; its content is indented by the
/// panel's margin. The title is small, bold and muted, like a property-sheet group.
pub(crate) fn section<R>(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let tokens = tokens(ui);
    let heading = RichText::new(title.to_uppercase())
        .font(FontId::new(11.0, FontFamily::Name(BOLD.into())))
        .color(tokens.text_weak);
    let result = Frame::new()
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 4,
            bottom: 8,
        })
        .show(ui, |ui| {
            egui::CollapsingHeader::new(heading)
                .id_salt(id)
                .default_open(true)
                .show_unindented(ui, |ui| {
                    ui.add_space(2.0);
                    add_contents(ui)
                })
                .body_returned
        })
        .inner;
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        ui.cursor().top(),
        Stroke::new(1.0, tokens.line),
    );
    result
}

/// A [`section`] with small buttons at the right end of its title row (`actions`, drawn
/// right to left), so they take no row of their own.
pub(crate) fn section_with_actions<R>(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    actions: impl FnOnce(&mut egui::Ui),
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let tokens = tokens(ui);
    let heading = RichText::new(title.to_uppercase())
        .font(FontId::new(11.0, FontFamily::Name(BOLD.into())))
        .color(tokens.text_weak);
    let result = Frame::new()
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 4,
            bottom: 8,
        })
        .show(ui, |ui| {
            let shown = egui::CollapsingHeader::new(heading)
                .id_salt(id)
                .default_open(true)
                .show_unindented(ui, |ui| {
                    ui.add_space(2.0);
                    add_contents(ui)
                });
            // Drawn after the header, so the buttons take the clicks over it.
            let header = shown.header_response.rect;
            let row = egui::Rect::from_min_max(
                egui::pos2(header.center().x, header.center().y - 11.0),
                egui::pos2(ui.max_rect().right(), header.center().y + 11.0),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(row)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                actions,
            );
            shown.body_returned
        })
        .inner;
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        ui.cursor().top(),
        Stroke::new(1.0, tokens.line),
    );
    result
}

/// A rounded group of toolbar controls on a slightly raised surface.
pub(crate) fn toolbar_group<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let tokens = tokens(ui);
    Frame::new()
        .fill(tokens.panel)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(add_contents).inner
        })
        .inner
}

/// The body of one of the app's own windows: the shared inner frame and margins. Returns
/// whether Escape was pressed, which closes every dialog; the caller treats that exactly
/// like its close button.
pub(crate) fn dialog_body(
    ui: &mut egui::Ui,
    margin: Margin,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut escape = false;
    Frame::new().inner_margin(margin).show(ui, |ui| {
        add_contents(ui);
        escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    });
    escape
}

/// An on/off switch with its label after it, in place of a checkbox: a rounded track,
/// filled with the accent while on, its knob sliding to the side that is chosen. A click
/// anywhere on the row switches it.
pub(crate) fn switch<'a>(on: &'a mut bool, label: impl Into<egui::WidgetText>) -> Switch<'a> {
    Switch {
        on,
        label: label.into(),
    }
}

/// See [`switch`].
#[derive(Debug)]
pub(crate) struct Switch<'a> {
    on: &'a mut bool,
    label: egui::WidgetText,
}

/// The switch's track.
const SWITCH: egui::Vec2 = vec2(30.0, 16.0);

impl egui::Widget for Switch<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let Switch { on, label } = self;
        let gap = ui.spacing().icon_spacing.max(6.0);
        let text_width = ui.available_width() - SWITCH.x - gap;
        let galley = label.into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            text_width,
            TextStyle::Button,
        );
        let height = galley
            .size()
            .y
            .max(SWITCH.y)
            .max(ui.spacing().interact_size.y);
        let size = vec2(SWITCH.x + gap + galley.size().x, height);
        let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        let state = *on;
        let text = galley.text().to_owned();
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), state, &text)
        });
        if ui.is_rect_visible(rect) {
            let tokens = tokens(ui);
            let visuals = ui.style().interact(&response);
            let shown = ui.ctx().animate_bool_responsive(response.id, state);
            let track = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - SWITCH.y / 2.0),
                SWITCH,
            );
            let fill = if state {
                tokens.accent
            } else {
                visuals.bg_fill
            };
            let fill = if ui.is_enabled() {
                fill
            } else {
                fill.gamma_multiply(0.5)
            };
            ui.painter().rect(
                track,
                SWITCH.y / 2.0,
                fill,
                visuals.bg_stroke,
                egui::StrokeKind::Inside,
            );
            let radius = SWITCH.y / 2.0 - 2.5;
            let x = egui::lerp(
                (track.left() + SWITCH.y / 2.0)..=(track.right() - SWITCH.y / 2.0),
                shown,
            );
            let knob = if state {
                tokens.on_accent
            } else {
                visuals.fg_stroke.color
            };
            ui.painter()
                .circle_filled(egui::pos2(x, track.center().y), radius, knob);
            let text_pos = egui::pos2(track.right() + gap, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(text_pos, galley, visuals.text_color());
        }
        response
    }
}

/// The parts of a window's tab, as a row of [`choice_button`]s.
pub(crate) fn sub_tabs<T: Copy + PartialEq>(ui: &mut egui::Ui, shown: &mut T, parts: &[(T, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for (part, name) in parts {
            let button = choice_button(*shown == *part, name, tokens(ui));
            if ui.add(button).clicked() {
                *shown = *part;
            }
        }
    });
}

/// A button of a row of choices (tabs, Portrait | Landscape): the chosen one in the
/// selection colour, the others with a control's fill, so every choice reads as a button
/// (a frameless one has the panel's colour and cannot be seen).
pub(crate) fn choice_button<'a>(
    selected: bool,
    label: &'a str,
    tokens: &Tokens,
) -> egui::Button<'a> {
    let button = egui::Button::selectable(selected, label);
    if selected {
        button
    } else {
        button.frame_when_inactive(true).fill(tokens.control)
    }
}
