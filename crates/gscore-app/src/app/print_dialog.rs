//! The print window (File › Print…): the printer, the copies, the pages, how many go on a
//! sheet and the sides, beside a preview of the sheets.
//!
//! It prints what the PDF export writes, the chosen view on the song's pages. The preview
//! and the PDF arrange the pages with the same `gscore_layout::sheets`. The printers and the
//! preview's layout are found in the background while the window is open. Where the
//! system asks all this itself (the browser, a PDF viewer on Windows) there is no window.

use std::sync::Arc;

use egui::{Align, Color32, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, vec2};
use gscore_layout::{MusicFontChoice, PagesPerSheet, Sheet, Theme};

use super::GuitarScoreApp;
use super::style;
use super::tab::TabId;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE};
use crate::print::{PrintJob, Printer, Sides};
use crate::tasks::{PrintedPages, PrintedScore};

/// The window's content width, and its height for centring it at first.
const WIDTH: f32 = PREVIEW.x + GAP + SETTINGS_WIDTH;
const HEIGHT: f32 = 500.0;
/// The room a sheet of the preview fits in.
const PREVIEW: egui::Vec2 = vec2(300.0, 380.0);
/// The room between the preview and the settings, and the settings' width.
const GAP: f32 = 20.0;
const SETTINGS_WIDTH: f32 = 370.0;
/// The width of the names before the settings.
const NAME_WIDTH: f32 = 72.0;
/// The most copies that can be asked for.
const MAX_COPIES: u32 = 99;

/// The open print window.
#[derive(Debug)]
pub(super) struct PrintDialog {
    /// Which window this is: an answer for an earlier one is dropped.
    number: u64,
    /// The tab it prints.
    tab: TabId,
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<Pos2>,
    /// The printers, once they are known.
    printers: Option<Vec<Printer>>,
    /// The printer chosen, by its system name.
    printer: Option<String>,
    copies: u32,
    /// Print only the pages from `from` to `to` (counted from 1).
    range: bool,
    from: usize,
    to: usize,
    per_sheet: PagesPerSheet,
    /// Landscape or portrait for this print; `None`: as the song's page setup has it.
    landscape: Option<bool>,
    sides: Option<Sides>,
    shrink: bool,
    /// The score on its pages, or why there are none; `None` until it is laid out for the
    /// first time.
    layout: Option<Result<Arc<gscore_layout::Layout>, String>>,
    /// What the layout was made from: the song's revision and its printed score.
    laid_out: Option<(u64, PrintedScore)>,
    /// A layout is being made.
    working: bool,
    /// The sheet the preview shows (counted from 0).
    sheet: usize,
    /// The settings window was open over this one on the last frame.
    under_settings: bool,
}

impl PrintDialog {
    /// The pages to print.
    fn chosen_pages(&self) -> PrintedPages {
        PrintedPages {
            range: self
                .range
                .then(|| self.from.saturating_sub(1)..self.to.max(self.from)),
            per_sheet: self.per_sheet,
        }
    }

    /// How many pages the score has, once that is known.
    fn page_count(&self) -> Option<usize> {
        match &self.layout {
            Some(Ok(layout)) => Some(layout.pages.len()),
            _ => None,
        }
    }

    /// The printer chosen, if it is (still) there.
    fn chosen_printer(&self) -> Option<&Printer> {
        self.printers
            .as_ref()?
            .iter()
            .find(|printer| Some(&printer.name) == self.printer.as_ref())
    }
}

/// The printer to start with: the one printed on `last`, else the system's default, else
/// the first one.
fn first_choice(printers: &[Printer], last: Option<&str>) -> Option<String> {
    printers
        .iter()
        .find(|printer| Some(printer.name.as_str()) == last)
        .or_else(|| printers.iter().find(|printer| printer.default))
        .or_else(|| printers.first())
        .map(|printer| printer.name.clone())
}

fn sides_text(sides: Option<Sides>) -> &'static str {
    match sides {
        None => "As the printer is set up",
        Some(Sides::One) => "One side",
        Some(Sides::LongEdge) => "Both sides, turned over the long edge",
        Some(Sides::ShortEdge) => "Both sides, turned over the short edge",
    }
}

fn per_sheet_text(per_sheet: PagesPerSheet) -> &'static str {
    match per_sheet {
        PagesPerSheet::One => "1 page",
        PagesPerSheet::Two => "2 pages, side by side",
        PagesPerSheet::Four => "4 pages",
    }
}

/// The song's page setup as this print has it: turned when `landscape` asks for the other
/// orientation. The song keeps its own.
fn print_setup(song: &gscore_model::Song, landscape: Option<bool>) -> gscore_model::PageSetup {
    let own = song.page_setup();
    match landscape {
        Some(landscape) if landscape != own.is_landscape() => own.turned(),
        _ => own,
    }
}

/// The score's paper in millimetres, its short side first.
fn paper_mm(song: &gscore_model::Song) -> (u16, u16) {
    let setup = song.page_setup();
    let (width, height) = (setup.width_mm, setup.height_mm);
    (width.min(height), width.max(height))
}

/// One row: `name`, then what `add` draws.
fn row(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(NAME_WIDTH, ui.spacing().interact_size.y),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(NAME_WIDTH);
                ui.label(name);
            },
        );
        add(ui);
    });
    ui.add_space(4.0);
}

impl GuitarScoreApp {
    /// Prints the active tab's score: through the print window, or at once where the
    /// system asks for the printer itself.
    pub(super) fn print_active(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.print_system.has_own_dialog() {
            let job = PrintJob {
                printer: None,
                copies: 1,
                sides: None,
                paper_mm: paper_mm(tab.document.song()),
                shrink: false,
                title: print_title(tab.document.song()),
            };
            self.start_print(self.active, None, PrintedPages::default(), job, ctx);
            return;
        }
        if self.print_dialog.is_some() {
            return;
        }
        let tab = tab.id;
        self.print_dialogs = self.print_dialogs.wrapping_add(1);
        let number = self.print_dialogs;
        if let Err(error) = self
            .tasks
            .find_printers(self.print_system.clone(), number, ctx)
        {
            self.notice = Some(error);
            return;
        }
        self.print_dialog = Some(PrintDialog {
            number,
            tab,
            pos: None,
            printers: None,
            printer: None,
            copies: 1,
            range: false,
            from: 1,
            to: 1,
            per_sheet: PagesPerSheet::One,
            landscape: None,
            sides: None,
            shrink: false,
            layout: None,
            laid_out: None,
            working: false,
            sheet: 0,
            under_settings: false,
        });
    }

    /// Prints `pages` of the tab at `index`, laid out `landscape` or not (`None`: as the
    /// song has it), as `job` says, in the background.
    fn start_print(
        &mut self,
        index: usize,
        landscape: Option<bool>,
        pages: PrintedPages,
        job: PrintJob,
        ctx: &egui::Context,
    ) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let song = tab.document.song().clone();
        let score = self.printed_score(tab, &print_setup(&song, landscape));
        let system = self.print_system.clone();
        match self.tasks.print(system, song, score, pages, job, ctx) {
            Ok(()) => self.status = Some("Printing…".to_owned()),
            Err(error) => self.notice = Some(error),
        }
    }

    /// The printers for the print window `number`.
    pub(super) fn printers_found(&mut self, number: u64, printers: Vec<Printer>) {
        if let Some(window) = self
            .print_dialog
            .as_mut()
            .filter(|window| window.number == number)
        {
            window.printer = first_choice(&printers, self.settings.printer.as_deref());
            window.printers = Some(printers);
        }
    }

    /// The score as it prints, for the print window `number`.
    pub(super) fn print_laid_out(
        &mut self,
        number: u64,
        layout: Result<Arc<gscore_layout::Layout>, String>,
    ) {
        if let Some(window) = self
            .print_dialog
            .as_mut()
            .filter(|window| window.number == number)
        {
            window.working = false;
            if let Ok(layout) = &layout {
                let total = layout.pages.len();
                // The range starts as the whole score, and stays inside it.
                if !window.range {
                    window.to = total;
                }
                window.to = window.to.clamp(1, total.max(1));
                window.from = window.from.clamp(1, window.to);
            }
            window.layout = Some(layout);
        }
    }

    /// Lays the score out again when the song or what the score shows has changed; one
    /// layout is made at a time.
    fn lay_out_print(&mut self, window: &mut PrintDialog, index: usize, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(index).filter(|_| !window.working) else {
            return;
        };
        let setup = print_setup(tab.document.song(), window.landscape);
        let now = (
            tab.document.editor().revision(),
            self.printed_score(tab, &setup),
        );
        if window.laid_out.as_ref() == Some(&now) {
            return;
        }
        let song = tab.document.song().clone();
        let started = self
            .tasks
            .lay_out_print(song, now.1.clone(), window.number, ctx);
        window.laid_out = Some(now);
        match started {
            Ok(()) => window.working = true,
            Err(error) => window.layout = Some(Err(error)),
        }
    }

    /// The print window, while it is open.
    pub(super) fn show_print_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.print_dialog.take() else {
            return;
        };
        // The song was closed: there is nothing to print any more.
        let Some(index) = self.tab_index(window.tab) else {
            return;
        };
        self.lay_out_print(&mut window, index, ctx);
        let music = self.view.music_font;
        let title = "Print";
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, vec2(WIDTH + 32.0, HEIGHT)));
        let own_setup = self
            .tabs
            .get(index)
            .map(|tab| tab.document.song().page_setup())
            .unwrap_or_default();
        let (mut close, mut print, mut page_settings) = (false, false, false);
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    close = true;
                }
                style::dialog_body(ui, Margin::symmetric(16, 12), |ui| {
                    ui.set_width(WIDTH);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.vertical(|ui| {
                            ui.set_width(PREVIEW.x);
                            preview(ui, &mut window, music);
                        });
                        ui.add_space(GAP);
                        ui.vertical(|ui| {
                            ui.reset_style();
                            ui.set_width(SETTINGS_WIDTH);
                            page_settings = settings(ui, &mut window, &own_setup);
                        });
                    });
                    ui.add_space(8.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 30.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            let size = vec2(96.0, 28.0);
                            let tokens = style::tokens(ui);
                            if ui.add(egui::Button::new("Cancel").min_size(size)).clicked() {
                                close = true;
                            }
                            let ready =
                                window.chosen_printer().is_some() && window.page_count().is_some();
                            let button =
                                egui::Button::new(RichText::new("Print").color(tokens.on_accent))
                                    .fill(tokens.accent)
                                    .min_size(size);
                            let button = ui.add_enabled(ready, button);
                            ui.ctx().accesskit_node_builder(button.id, |node| {
                                node.set_label("Print the pages");
                            });
                            print = button.clicked();
                        },
                    );
                });
            });
        if print && let Some(printer) = window.chosen_printer().cloned() {
            self.settings.printer = Some(printer.name.clone());
            self.save_settings();
            let Some(tab) = self.tabs.get(index) else {
                return;
            };
            let song = tab.document.song();
            let (title, paper_mm) = (print_title(song), paper_mm(song));
            let job = PrintJob {
                printer: Some(printer),
                copies: window.copies,
                sides: window.sides,
                paper_mm,
                shrink: window.shrink,
                title,
            };
            let pages = window.chosen_pages();
            self.start_print(index, window.landscape, pages, job, ctx);
            return;
        }
        if page_settings {
            // The settings are the active song's: that is this window's one from here on.
            self.active = index;
            self.open_page_settings();
        }
        // While the settings are open over this window, Escape is theirs.
        // (They are drawn first, so an Escape that just closed them is not this window's.)
        let settings_open = self.settings_window.is_some();
        let covered = std::mem::replace(&mut window.under_settings, settings_open);
        let escape =
            !settings_open && !covered && ctx.input(|input| input.key_pressed(egui::Key::Escape));
        if !close && !escape {
            self.print_dialog = Some(window);
        }
    }
}

/// The print job's name: the song's title.
fn print_title(song: &gscore_model::Song) -> String {
    match song.title().trim() {
        "" => "GuitarScore".to_owned(),
        title => title.to_owned(),
    }
}

/// The sheet shown of those that will be printed, and the buttons to the others.
fn preview(ui: &mut egui::Ui, window: &mut PrintDialog, music: MusicFontChoice) {
    let (room, response) = ui.allocate_exact_size(PREVIEW, Sense::hover());
    let layout = match &window.layout {
        Some(Ok(layout)) => layout.clone(),
        Some(Err(error)) => {
            ui.painter().text(
                room.center(),
                egui::Align2::CENTER_CENTER,
                "There is nothing to show",
                egui::FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        None => {
            ui.put(room, egui::Spinner::new());
            return;
        }
    };
    let sheets = window.chosen_pages().sheets(&layout);
    window.sheet = window.sheet.min(sheets.len().saturating_sub(1));
    let Some(sheet) = sheets.get(window.sheet) else {
        return;
    };
    let shown = sheet_text(sheet, window.sheet, sheets.len(), layout.pages.len());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("Print preview: {shown}"));
    });
    paint_sheet(ui, &layout, sheet, room, music);
    ui.add_space(6.0);
    let at = window.sheet;
    let mut step = |ui: &mut egui::Ui, text: &str, name: &str, to: Option<usize>| {
        let button = ui.add_enabled(
            to.is_some(),
            egui::Button::new(text).min_size(vec2(28.0, 24.0)),
        );
        ui.ctx().accesskit_node_builder(button.id, |node| {
            node.set_label(name);
        });
        if button.on_hover_text(name).clicked()
            && let Some(to) = to
        {
            window.sheet = to;
        }
    };
    ui.horizontal(|ui| {
        step(ui, "‹", "Previous sheet", at.checked_sub(1));
        let words = vec2(PREVIEW.x - 2.0 * 28.0, 24.0);
        ui.allocate_ui_with_layout(
            words,
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(RichText::new(shown).size(12.0));
            },
        );
        let next = at.saturating_add(1);
        step(ui, "›", "Next sheet", (next < sheets.len()).then_some(next));
    });
}

/// What the preview shows, in words: the page, or the sheet and its pages.
fn sheet_text(sheet: &Sheet, index: usize, sheets: usize, pages: usize) -> String {
    let number = |page: &gscore_layout::SheetPage| page.page.saturating_add(1);
    match sheet.pages.as_slice() {
        [only] if only.scale == 1.0 => format!("Page {} of {pages}", number(only)),
        [only] => format!(
            "Sheet {} of {sheets} (page {})",
            index.saturating_add(1),
            number(only)
        ),
        several => format!(
            "Sheet {} of {sheets} (pages {} to {})",
            index.saturating_add(1),
            several.first().map_or(0, number),
            several.last().map_or(0, number)
        ),
    }
}

/// Paints `sheet` as large as `room` takes it, in its middle.
fn paint_sheet(
    ui: &egui::Ui,
    layout: &gscore_layout::Layout,
    sheet: &Sheet,
    room: Rect,
    music: MusicFontChoice,
) {
    // Points on the screen to a staff space on the sheet; a little room for the shadow.
    let fit = room.shrink(4.0);
    let scale = (fit.width() / sheet.width).min(fit.height() / sheet.height);
    if !(scale.is_finite() && scale > 0.0) {
        return;
    }
    let paper = Rect::from_center_size(room.center(), vec2(sheet.width, sheet.height) * scale);
    let painter = ui.painter_at(room);
    let shadow = egui::Shadow {
        offset: [0, 2],
        blur: 8,
        spread: 0,
        color: Color32::from_black_alpha(70),
    };
    painter.add(shadow.as_shape(paper, 1));
    painter.rect_filled(paper, 1.0, Color32::WHITE);
    painter.rect_stroke(
        paper,
        1.0,
        Stroke::new(1.0, Color32::from_black_alpha(28)),
        egui::StrokeKind::Outside,
    );
    let arrangement = Arrangement::new(layout, 1);
    for on_sheet in &sheet.pages {
        let Some(page) = layout.pages.get(on_sheet.page) else {
            continue;
        };
        let page_scale = scale * on_sheet.scale;
        let min = paper.min + vec2(on_sheet.origin.x, on_sheet.origin.y) * scale;
        let area = Rect::from_min_size(min, vec2(page.width, page.height) * page_scale);
        // The layout stacks its pages: this one is moved to its place on the sheet, and
        // the clip keeps the others out.
        canvas::paint(
            &painter.with_clip_rect(area.intersect(room)),
            min - vec2(page.origin.x, page.origin.y) * page_scale,
            layout,
            &arrangement,
            &Theme::LIGHT,
            page_scale / POINTS_PER_SPACE,
            area,
            canvas::Surface::Screen,
            music,
        );
    }
}

/// The window's settings, from the printer down to the scaling; `own` is the song's page
/// setup. True when the page layout settings were asked for.
fn settings(ui: &mut egui::Ui, window: &mut PrintDialog, own: &gscore_model::PageSetup) -> bool {
    let weak = style::tokens(ui).text_weak;
    row(ui, "Printer", |ui| match window.printers.as_deref() {
        None => {
            ui.spinner();
            ui.label("Looking for printers…");
        }
        Some([]) => {
            ui.label("No printer found");
        }
        Some(printers) => {
            let shown = printers
                .iter()
                .find(|printer| Some(&printer.name) == window.printer.as_ref())
                .map_or("", |printer| printer.label.as_str());
            let list = egui::ComboBox::from_id_salt("print_printer")
                .width(ui.available_width())
                .truncate()
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for printer in printers {
                        ui.selectable_value(
                            &mut window.printer,
                            Some(printer.name.clone()),
                            &printer.label,
                        );
                    }
                });
            ui.ctx().accesskit_node_builder(list.response.id, |node| {
                node.set_label("Printer");
            });
        }
    });
    if window.printers.as_ref().is_some_and(Vec::is_empty) {
        ui.label(
            RichText::new(
                "Add one in the system's printer settings, or use File › Export › PDF and \
                 print that file.",
            )
            .color(weak)
            .size(12.0),
        );
        ui.add_space(6.0);
    }
    row(ui, "Copies", |ui| {
        let copies = ui.add(egui::DragValue::new(&mut window.copies).range(1..=MAX_COPIES));
        ui.ctx().accesskit_node_builder(copies.id, |node| {
            node.set_label("Copies");
        });
    });
    row(ui, "Pages", |ui| {
        let total = window.page_count();
        let all = total.map_or_else(|| "All".to_owned(), |total| format!("All ({total})"));
        ui.radio_value(&mut window.range, false, all);
        let several = total.is_some_and(|total| total > 1);
        ui.add_enabled_ui(several, |ui| {
            ui.radio_value(&mut window.range, true, "From");
            let last = total.unwrap_or(1).max(1);
            let from = ui.add(egui::DragValue::new(&mut window.from).range(1..=last));
            ui.ctx().accesskit_node_builder(from.id, |node| {
                node.set_label("First page");
            });
            ui.label("to");
            let to = ui.add(egui::DragValue::new(&mut window.to).range(1..=last));
            ui.ctx().accesskit_node_builder(to.id, |node| {
                node.set_label("Last page");
            });
            // A page typed or dragged is a range asked for; the other end moves along.
            if from.changed() {
                window.range = true;
                window.to = window.to.max(window.from);
            }
            if to.changed() {
                window.range = true;
                window.from = window.from.min(window.to);
            }
        });
    });
    row(ui, "Paper", |ui| {
        let landscape = window.landscape.unwrap_or(own.is_landscape());
        // Turned, very small paper may leave no room between its margins.
        let can_turn = own.turned().check().is_ok();
        for (value, name) in [(false, "Portrait"), (true, "Landscape")] {
            let tokens = style::tokens(ui);
            let button = style::choice_button(landscape == value, name, tokens);
            let enabled = can_turn || value == own.is_landscape();
            if ui
                .add_enabled(enabled, button)
                .on_hover_text("Only for this print; the song keeps its page layout")
                .clicked()
            {
                window.landscape = Some(value);
            }
        }
    });
    row(ui, "Per sheet", |ui| {
        let list = egui::ComboBox::from_id_salt("print_per_sheet")
            .width(ui.available_width())
            .selected_text(per_sheet_text(window.per_sheet))
            .show_ui(ui, |ui| {
                for per_sheet in PagesPerSheet::ALL {
                    ui.selectable_value(
                        &mut window.per_sheet,
                        per_sheet,
                        per_sheet_text(per_sheet),
                    );
                }
            });
        ui.ctx().accesskit_node_builder(list.response.id, |node| {
            node.set_label("Pages per sheet");
        });
    });
    row(ui, "Sides", |ui| {
        let list = egui::ComboBox::from_id_salt("print_sides")
            .width(ui.available_width())
            .selected_text(sides_text(window.sides))
            .show_ui(ui, |ui| {
                for sides in [
                    None,
                    Some(Sides::One),
                    Some(Sides::LongEdge),
                    Some(Sides::ShortEdge),
                ] {
                    ui.selectable_value(&mut window.sides, sides, sides_text(sides));
                }
            });
        ui.ctx().accesskit_node_builder(list.response.id, |node| {
            node.set_label("Sides");
        });
    });
    row(ui, "Size", |ui| {
        ui.checkbox(&mut window.shrink, "Shrink to fit the paper")
            .on_hover_text(
                "Prints on the paper the printer is set to; larger pages are made smaller to \
                 fit it. Off: the printer is asked for the score's own paper, and the score \
                 is printed in its exact size.",
            );
    });
    ui.label(
        RichText::new("Prints the tracks shown, on the song's pages.")
            .color(weak)
            .size(12.0),
    );
    ui.link(RichText::new("Page layout settings…").size(12.0))
        .on_hover_text("Paper size, margins, score size and what stands on the pages")
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_printer_is_chosen_again_else_the_default_else_the_first() {
        let printer = |name: &str, default| Printer {
            name: name.to_owned(),
            label: name.to_owned(),
            default,
        };
        let mut printers = vec![printer("a", false), printer("b", true), printer("c", false)];
        assert_eq!(first_choice(&printers, Some("c")).as_deref(), Some("c"));
        assert_eq!(first_choice(&printers, Some("gone")).as_deref(), Some("b"));
        printers[1].default = false;
        assert_eq!(first_choice(&printers, None).as_deref(), Some("a"));
        assert_eq!(first_choice(&[], Some("a")), None);
    }
}
