//! The practice view's start, shown while no song is open or called up over the open one:
//! cards of rows, as a phone's own lists look.

use egui::{FontFamily, FontId, Pos2, Rect, RichText};

use super::PracticeChoice;
use super::rows::{INSET, Row, Symbol, card};
use crate::app::GuitarScoreApp;
use crate::app::icons::Icon;
use crate::app::style;

/// A row's height.
const ROW: f32 = 54.0;
/// The widest the cards get: on a tablet they stay a column in the middle.
const WIDEST: f32 = 560.0;
/// The logo's height: about its picture's own pixels on a phone, so it is sharp there.
const LOGO: f32 = 48.0;

/// The small heading over a card.
fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(18.0);
    ui.horizontal(|ui| {
        ui.add_space(INSET);
        let bold = FontId::new(14.0, FontFamily::Name(crate::fonts::BOLD.into()));
        let weak = style::tokens(ui).text_weak;
        ui.label(RichText::new(text).font(bold).color(weak));
    });
    ui.add_space(6.0);
}

impl GuitarScoreApp {
    /// No song open, or the start called up over the one open: the way back to that song,
    /// the ways to open another, the recent songs (the browser keeps copies of them, so they
    /// open without the file picker, also offline), and the full interface.
    pub(super) fn practice_start(&mut self, ui: &mut egui::Ui) {
        let tokens = style::tokens(ui);
        let ctx = ui.ctx().clone();
        let recent = self.settings.recent_songs();
        // The song the start was called up over.
        let current = self
            .practice
            .songs
            .and_then(|_| self.tabs.get(self.active))
            .map(|tab| tab.document.path().to_path_buf());
        let (mut open, mut opener, mut back, mut full) = (None, None, false, false);
        let around = ui.max_rect();
        ui.painter().rect_filled(around, 0.0, tokens.chrome);
        egui::ScrollArea::vertical()
            .id_salt(("practice_start", self.practice.songs_shown))
            .auto_shrink(false)
            .show(ui, |ui| {
                let room = ui.available_rect_before_wrap();
                let width = (room.width() - 32.0).min(WIDEST);
                let left = room.center().x - width / 2.0;
                let column = Rect::from_min_max(
                    Pos2::new(left, room.top() + 16.0),
                    Pos2::new(left + width, room.bottom()),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        crate::app::recent::logo(ui, &mut self.recent, LOGO);
                    });
                    ui.add_space(6.0);
                    if let Some(path) = &current {
                        heading(ui, "Open now");
                        let mut row = Row::song(Symbol::Playing, path);
                        row.name = format!("Back to {}", row.name);
                        back = card(ui, ROW, &[row]).is_some();
                    }
                    heading(ui, "Open");
                    let rows = [
                        Row::new(Symbol::Folder, "Open a song…"),
                        Row::new(Symbol::Link, "Open a link…"),
                    ];
                    opener = card(ui, ROW, &rows);
                    heading(ui, "Recent songs");
                    if recent.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(INSET);
                            let hint = "Songs you open are kept on this device, so they open again \
                                        here without looking for the file.";
                            ui.add(
                                egui::Label::new(RichText::new(hint).color(tokens.text_weak))
                                    .wrap(),
                            );
                        });
                    } else {
                        let songs = recent.iter().map(|path| Row::song(Symbol::Song, path));
                        let rows: Vec<Row> = songs.collect();
                        open = card(ui, ROW, &rows).and_then(|at| recent.get(at).cloned());
                    }
                    // Without a song there is no drawer: the way back to the full
                    // interface stays here.
                    ui.add_space(26.0);
                    let row = Row::new(
                        Symbol::Icon(Icon::FullInterface),
                        "Full interface (editing)",
                    );
                    full = card(ui, ROW, &[row]).is_some();
                    ui.add_space(16.0);
                });
            });
        if back {
            self.show_practice_songs(false);
        }
        if let Some(path) = open {
            // The song open already comes back at once; another shows once it is open.
            self.show_practice_songs(false);
            self.open(path, &ctx);
        }
        match opener {
            Some(0) => self.ask_open(&ctx),
            Some(_) => self.ask_open_share_link(),
            None => {}
        }
        if full {
            self.practice.songs = None;
            self.set_practice_view(PracticeChoice::Off);
        }
    }
}
