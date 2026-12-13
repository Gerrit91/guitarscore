//! Menus whose submenus open in the same panel, like a browser's main menu: a row with a
//! chevron slides its page in from the right, and the page's header row (`‹ Title`) or
//! the Left arrow slides back. The menu bar's menus and the score's right-click menu use
//! them.
//!
//! A menu's body is shown with [`body`]; inside it, [`submenu`] stands where
//! `ui.menu_button` stood. Each page is a [`egui::Ui`] of its own over the panel: the page
//! shown sits in the panel, the others lie beside it outside the panel's clip (and are
//! drawn invisible), so only the page shown (and while sliding, the page it leaves) can be
//! seen and clicked. The closures of the pages on the way to the page shown still run every
//! frame, as nested menu closures do, so the callers keep their plain borrows.
//!
//! A click inside the panel closes the menu, as egui's menus do, except on a row that
//! leads to a page, the header that leads back, or a row of inline controls ([`inline_row`],
//! the zoom's `− 100% +`).

use std::cell::RefCell;
use std::sync::Arc;

use egui::{Align, Id, Layout, Pos2, Rect, Sense, Style, TextWrapMode, Ui, UiBuilder, pos2, vec2};

/// How long a page takes to slide in.
const SLIDE_SECONDS: f64 = 0.18;

/// Room around a row's text: taller rows than egui's own menus, as a browser's.
const ROW_PADDING: egui::Vec2 = vec2(10.0, 5.0);

/// The height of every row (a button row's text and its padding).
const ROW_HEIGHT: f32 = 28.0;

/// Room the back header leaves before its title for the chevron.
const CHEVRON_ROOM: f32 = 14.0;

/// Room below a page's top for its rows (more than any menu needs).
const PAGE_ROOM: f32 = 10_000.0;

/// The open menu's pages, kept between frames (by the panel's id).
#[derive(Debug, Clone, Default)]
struct Pages {
    /// The pages opened from the first one: the page shown is the last.
    path: Vec<Id>,
    /// The page sliding in, while it does.
    slide: Option<Slide>,
    /// The panel's width: the widest page seen since the menu opened.
    width: f32,
    /// The panel's height: the highest page seen since the menu opened.
    height: f32,
    /// The height before the page sliding in was seen, to grow from while it slides.
    grown_from: f32,
    /// Each page's height last frame, by its depth (0: the first page).
    heights: Vec<f32>,
    /// The pass the menu was last shown in: a menu not shown in the pass before opens on
    /// its first page again.
    last_pass: u64,
}

#[derive(Debug, Clone, Copy)]
struct Slide {
    /// When it started (the input's time).
    start: f64,
    /// Into a deeper page (from the right), or back (the left page comes in again).
    deeper: bool,
    /// Going back: the page that slides out to the right, no longer on the path.
    leaving: Option<Id>,
}

/// A navigation asked for while drawing, carried out after.
#[derive(Debug, Clone, Copy)]
enum Nav {
    /// Open the page `id` from the page at `depth`.
    Into {
        depth: usize,
        id: Id,
    },
    Back,
}

/// One drawing of a menu body.
struct Run {
    ctx: egui::Context,
    pages: Pages,
    /// The slide's progress, eased (1 without a slide).
    t: f32,
    layer: egui::LayerId,
    origin: Pos2,
    clip: Rect,
    style: Arc<Style>,
    sizing: bool,
    /// The page being drawn: its depth and id.
    depth: usize,
    page: Id,
    keep_open: bool,
    close: bool,
    nav: Option<Nav>,
    measured_width: f32,
    measured_heights: Vec<f32>,
}

impl Run {
    /// Where the page at `depth` sits from the panel's left edge, or `None` when it is not
    /// to be seen.
    fn offset(&self, depth: usize) -> Option<f32> {
        let shown = self.pages.path.len();
        let width = self.pages.width;
        let t = self.t;
        match self.pages.slide {
            None => (depth == shown).then_some(0.0),
            Some(Slide { deeper: true, .. }) => {
                if depth == shown {
                    Some((1.0 - t) * width)
                } else if depth + 1 == shown {
                    Some(-t * width)
                } else {
                    None
                }
            }
            Some(Slide { deeper: false, .. }) => {
                if depth == shown {
                    Some(-(1.0 - t) * width)
                } else if depth == shown + 1 {
                    Some(t * width)
                } else {
                    None
                }
            }
        }
    }

    /// Whether the page `id`, opened from the page at `depth`, is drawn: it is on the way
    /// to the page shown, or it is the one sliding out.
    fn draws(&self, depth: usize, id: Id) -> bool {
        self.pages.path.get(depth) == Some(&id)
            || (depth == self.pages.path.len()
                && self
                    .pages
                    .slide
                    .is_some_and(|slide| slide.leaving == Some(id)))
    }
}

thread_local! {
    /// The menu bodies being drawn (one, unless a menu is drawn inside another's page).
    static RUNS: RefCell<Vec<Run>> = const { RefCell::new(Vec::new()) };
}

/// `f` with the innermost body being drawn; `None` outside a [`body`].
fn with_run<R>(f: impl FnOnce(&mut Run) -> R) -> Option<R> {
    RUNS.with(|runs| runs.borrow_mut().last_mut().map(f))
}

/// The slide's ease: fast out, gentle in.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Shows a menu's content (`add`) as its first page; its [`submenu`]s open in the same
/// panel. `ui` is the menu's own (the popup's) Ui.
pub(super) fn body(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let key = ui.scope_id().with("paged_menu");
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|input| input.time);
    let mut pages: Pages = ctx.data(|data| data.get_temp(key)).unwrap_or_default();
    if pages.last_pass.saturating_add(1) < pass {
        pages = Pages::default();
    }
    pages.last_pass = pass;
    let mut t = 1.0;
    if let Some(slide) = pages.slide {
        let share = ((now - slide.start) / SLIDE_SECONDS).clamp(0.0, 1.0);
        #[allow(clippy::cast_possible_truncation)]
        let share = share as f32;
        if share >= 1.0 {
            pages.slide = None;
        } else {
            t = ease(share);
        }
    }
    // Left goes back a page, unless a field takes the keys.
    let back_key = !pages.path.is_empty()
        && !ctx.text_edit_focused()
        && ctx.input(|input| input.key_pressed(egui::Key::ArrowLeft));

    let mut style = (**ui.style()).clone();
    style.spacing.button_padding = ROW_PADDING;
    style.spacing.item_spacing.y = 0.0;
    // Check boxes and radio rows as high as the button rows.
    style.spacing.interact_size.y = style.spacing.interact_size.y.max(ROW_HEIGHT);
    style.wrap_mode = Some(TextWrapMode::Extend);
    let origin = ui.cursor().min;
    let clip = Rect::from_min_max(
        origin,
        pos2(origin.x + pages.width, ui.clip_rect().bottom()),
    )
    .intersect(ui.clip_rect());
    RUNS.with(|runs| {
        runs.borrow_mut().push(Run {
            ctx: ctx.clone(),
            pages,
            t,
            layer: ui.layer_id(),
            origin,
            clip,
            style: Arc::new(style),
            sizing: ui.is_sizing_pass(),
            depth: 0,
            page: key,
            keep_open: false,
            close: false,
            nav: None,
            measured_width: 0.0,
            measured_heights: Vec::new(),
        });
    });
    draw_page(0, key, None, add);
    let Some(mut run) = RUNS.with(|runs| runs.borrow_mut().pop()) else {
        return;
    };

    // The panel: as wide as the widest page, as high as the page shown (between the two
    // while sliding).
    run.pages.width = run.pages.width.max(run.measured_width);
    for (depth, height) in run.measured_heights.iter().enumerate() {
        if run.pages.heights.len() <= depth {
            run.pages.heights.resize(depth + 1, 0.0);
        }
        if *height > 0.0
            && let Some(slot) = run.pages.heights.get_mut(depth)
        {
            *slot = *height;
        }
    }
    // As high as the highest page seen since the menu opened, as the width: a shorter page
    // leaves room below its rows, so the panel keeps one size (a browser's menu does).
    // Growing for a higher page slides with the page.
    let tallest = run.pages.heights.iter().copied().fold(0.0, f32::max);
    run.pages.height = run.pages.height.max(tallest);
    let height = if run.pages.slide.is_some() && run.pages.height > run.pages.grown_from {
        egui::lerp(run.pages.grown_from..=run.pages.height, run.t)
    } else {
        run.pages.height
    };
    let (rect, _) = ui.allocate_exact_size(vec2(run.pages.width, height), Sense::hover());

    if back_key {
        run.nav = Some(Nav::Back);
    }
    match run.nav {
        Some(Nav::Into { depth, id }) => {
            run.pages.grown_from = run.pages.height;
            run.pages.path.truncate(depth);
            run.pages.path.push(id);
            run.pages.slide = Some(Slide {
                start: now,
                deeper: true,
                leaving: None,
            });
        }
        Some(Nav::Back) => {
            let leaving = run.pages.path.pop();
            if leaving.is_some() {
                run.pages.slide = Some(Slide {
                    start: now,
                    deeper: false,
                    leaving,
                });
            }
        }
        None => {}
    }
    if run.pages.slide.is_some() || run.nav.is_some() {
        ctx.request_repaint();
    }
    let clicked_inside = ctx.input(|input| {
        input.pointer.primary_clicked()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| rect.contains(pos))
    });
    if run.close || (clicked_inside && !run.keep_open && run.nav.is_none()) {
        ui.close();
    }
    ctx.data_mut(|data| data.insert_temp(key, run.pages));
}

/// Draws the page `id` at `depth` (`title`: the header leading back, on every page but
/// the first) and its content `add`.
fn draw_page(depth: usize, id: Id, title: Option<&str>, add: impl FnOnce(&mut Ui)) {
    let Some((ctx, builder, clip, outer)) = with_run(|run| {
        let offset = run.offset(depth);
        let rect = Rect::from_min_size(
            run.origin + vec2(offset.unwrap_or(0.0), 0.0),
            vec2(run.pages.width, PAGE_ROOM),
        );
        let mut builder = UiBuilder::new()
            .layer_id(run.layer)
            .max_rect(rect)
            .layout(Layout::top_down_justified(Align::Min))
            .style(run.style.clone())
            .closable();
        if offset.is_none() {
            builder = builder.invisible();
        }
        if run.sizing {
            builder = builder.sizing_pass();
        }
        let outer = (run.depth, run.page);
        run.depth = depth;
        run.page = id;
        (run.ctx.clone(), builder, run.clip, outer)
    }) else {
        return;
    };
    let mut page = Ui::new(ctx, id.with("page"), builder);
    page.set_clip_rect(clip);
    if let Some(title) = title {
        // The title, after a drawn chevron pointing back.
        page.spacing_mut().button_padding.x += CHEVRON_ROOM;
        let back = page.add(egui::Button::new(title));
        page.spacing_mut().button_padding.x -= CHEVRON_ROOM;
        chevron(&page, &back, back.rect.left() + ROW_PADDING.x + 3.0, false);
        page.ctx().accesskit_node_builder(back.id, |node| {
            node.set_label(format!("Back from {title}"));
        });
        if back.clicked() {
            with_run(|run| {
                run.nav = Some(Nav::Back);
                run.keep_open = true;
            });
        }
        page.separator();
    }
    add(&mut page);
    let size = page.min_rect().size();
    let close = page.should_close();
    with_run(|run| {
        run.measured_width = run.measured_width.max(size.x);
        if run.measured_heights.len() <= depth {
            run.measured_heights.resize(depth + 1, 0.0);
        }
        if let Some(slot) = run.measured_heights.get_mut(depth) {
            *slot = size.y;
        }
        run.close |= close;
        (run.depth, run.page) = outer;
    });
}

/// A row that opens the page `title` (its content `add`) in the same panel. Outside a
/// [`body`] it is egui's own submenu.
pub(super) fn submenu(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let Some((depth, id, draws)) = with_run(|run| {
        let id = run.page.with(title);
        (run.depth, id, run.draws(run.depth, id))
    }) else {
        ui.menu_button(title, add);
        return;
    };
    // Room on the right for the chevron, drawn (the font's "›" is too small to see).
    let response = ui.add(egui::Button::new(title).shortcut_text(" "));
    chevron(
        ui,
        &response,
        response.rect.right() - ROW_PADDING.x - 3.0,
        true,
    );
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(title));
    if response.clicked() {
        with_run(|run| {
            run.nav = Some(Nav::Into { depth, id });
            run.keep_open = true;
        });
    }
    if draws {
        draw_page(depth + 1, id, Some(title), add);
    }
}

/// A row with `label` on the left and controls (`add`, laid out from the right) that
/// leave the menu open when clicked, as the zoom's `− 100% +`.
pub(super) fn inline_row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let height = ROW_HEIGHT;
    let response = ui
        .allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add_space(ROW_PADDING.x);
                ui.label(label);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().button_padding = vec2(8.0, 2.0);
                    ui.spacing_mut().interact_size.y = ROW_HEIGHT - 6.0;
                    ui.spacing_mut().item_spacing.x = 2.0;
                    add(ui);
                });
            },
        )
        .response;
    let clicked_here = ui.input(|input| {
        input.pointer.primary_clicked()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| response.rect.contains(pos))
    });
    if clicked_here {
        keep_open();
    }
}

/// Leaves the menu open after this frame's click (a control that changes a value the
/// menu shows).
pub(super) fn keep_open() {
    with_run(|run| run.keep_open = true);
}

/// A chevron centred at `x` on `response`'s row, pointing right (`forward`) or left, in
/// the row's text colour (weaker than the text, as the shortcuts are).
fn chevron(ui: &Ui, response: &egui::Response, x: f32, forward: bool) {
    let visuals = ui.style().interact(response);
    let color = if ui.is_enabled() {
        visuals.text_color().gamma_multiply(0.8)
    } else {
        ui.visuals().weak_text_color()
    };
    let center = pos2(x, response.rect.center().y);
    let (half_width, half_height) = (3.0, 6.0);
    let tip = if forward { half_width } else { -half_width };
    let points = vec![
        pos2(center.x - tip, center.y - half_height),
        pos2(center.x + tip, center.y),
        pos2(center.x - tip, center.y + half_height),
    ];
    ui.painter()
        .add(egui::Shape::line(points, egui::Stroke::new(1.5, color)));
}

/// A button of an [`inline_row`]: `text` on it, `tip` (what it does, with its keys) as its
/// tooltip and its accessible name, since the text alone ("+") says little.
pub(super) fn inline_button(ui: &mut Ui, text: &str, tip: &str) -> egui::Response {
    let response = ui.button(text).on_hover_text(tip);
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_label(tip));
    response
}
