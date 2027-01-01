//! The practice view's drawer: everything but the player. What is switched while playing is a
//! tile: the loop, the speed and its trainer, the count-in and the click, whether Stop goes
//! back, the shown track's mute and solo, the song's video and what is heard, its original
//! sound or the score. Everything else is a row in the cards under them, which scroll.
//!
//! A chevron button at the end of the player's row pulls it up and puts it away. On a
//! phone it sits in the bottom bar above the player; from [`FLOATING`] on it floats in a
//! card over the score's corner (and over any window), only as wide as its tiles, with the
//! player at its bottom (shut, only the player is left, as wide). A tile that opens a window (or a
//! file dialog) puts the drawer away first, so the two do not overlap; a second tap on it
//! while its window is open shuts the window again.

use egui::{Align2, Pos2, Rect, Sense, Vec2, vec2};
use gscore_model::TrackStaves;

use gscore_play::CountIn;

use crate::app::GuitarScoreApp;
use crate::app::count_in::{FOUR_FOUR, FOUR_FOUR_TIP};
use crate::app::icons::Icon;
use crate::app::media_video::HeardSource;
use crate::app::style;

use super::PracticeChoice;
use super::TARGET;
use super::rows::{End, INSET, Row, Symbol, caption, card, line, panel};
use super::tiles::{
    BADGE_ROOM, Segment, Tile, back_button, count_in_row, count_in_sign, segment_row, segments,
    tile_button,
};
use super::widgets::{stepper_row, switch_row, trainer_settings};

/// From this screen width on, the drawer floats instead of widening the bottom bar.
pub(super) const FLOATING: f32 = 640.0;
/// Tiles in a row.
const COLUMNS: usize = 5;
/// The largest a tile gets; on a phone they share the width.
const TILE: Vec2 = vec2(72.0, 52.0);
const TILE_GAP: f32 = 8.0;

/// The tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Loop,
    Speed,
    Trainer,
    CountIn,
    Click,
    Mute,
    Solo,
    Transpose,
    Mixer,
    Sound,
    Staves,
    Size,
    Tuner,
    Settings,
    Save,
    Pdf,
    ScreenOn,
    FullInterface,
    ByWidth,
    DarkScore,
    Video,
    Hear,
    Sections,
    ReturnOnStop,
    Songs,
}

/// The rows of tiles, what is switched while playing, each with how many columns it spans.
/// Every row is as wide as the drawer.
const LAYOUT: &[&[(Item, usize)]] = &[
    // Only with a recording or a video to hear; without a video the choice takes its place.
    &[(Item::Video, 1), (Item::Hear, 4)],
    &[(Item::Loop, 1), (Item::Speed, 3), (Item::Trainer, 1)],
    &[
        (Item::CountIn, 1),
        (Item::Click, 1),
        (Item::ReturnOnStop, 1),
        (Item::Mute, 1),
        (Item::Solo, 1),
    ],
];

/// The cards under the tiles: how the song sounds and looks, the song's file, the app.
const CARDS: &[&[Item]] = &[
    &[
        Item::Sections,
        Item::Mixer,
        Item::Tuner,
        Item::Transpose,
        Item::Sound,
        Item::Staves,
        Item::Size,
        Item::DarkScore,
    ],
    &[Item::Songs, Item::Save, Item::Pdf],
    &[
        Item::Settings,
        Item::ScreenOn,
        Item::ByWidth,
        Item::FullInterface,
    ],
];
/// A card's row, and the space between two cards.
const ROW: f32 = 46.0;
const CARD_GAP: f32 = 12.0;

impl GuitarScoreApp {
    /// The drawer inside the bottom bar (a phone): the tiles while it is open, above the
    /// player (whose row holds the drawer's button).
    pub(super) fn practice_drawer_inline(&mut self, ui: &mut egui::Ui) {
        if self.practice.drawer {
            let width = ui.available_width();
            self.practice_tiles(ui, width);
            ui.add_space(8.0);
        }
    }

    /// The drawer floating over the score's bottom right corner, above `bottom` (the
    /// mixer's top, or the screen's bottom), over every window: the player (whose row holds
    /// the drawer's button), with the tiles above it while open. Returns where it is.
    pub(super) fn practice_drawer_floating(&mut self, ctx: &egui::Context, bottom: f32) -> Rect {
        let tokens = style::context_tokens(ctx);
        let anchor = Pos2::new(ctx.content_rect().right() - 12.0, bottom - 12.0);
        let open = self.practice.drawer;
        // Shut, it is as wide as open: only the tiles are left out.
        let margin = egui::Margin {
            left: 14,
            right: 14,
            top: if open { 6 } else { 8 },
            bottom: 8,
        };
        egui::Area::new(egui::Id::unique("practice_drawer"))
            // Above the windows (a Sound chain sheet), which are in the middle.
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(anchor)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(tokens.chrome)
                    .stroke(egui::Stroke::new(1.0, tokens.line))
                    .corner_radius(14.0)
                    .inner_margin(margin)
                    .show(ui, |ui| {
                        // As wide as the tiles, or as the player needs.
                        let width = grid_width(f32::INFINITY).max(super::controls::player_width());
                        ui.set_width(width);
                        if open {
                            self.practice_tiles(ui, width);
                            ui.add_space(8.0);
                        }
                        self.practice_player(ui);
                    });
            })
            .response
            .rect
    }

    /// Whether `item` belongs in the drawer now: the browser's own choices only exist
    /// there, and choosing the practice view by width has nothing to do once it does.
    fn practice_tile_shown(&self, item: Item) -> bool {
        match item {
            Item::ScreenOn | Item::ByWidth => cfg!(target_arch = "wasm32"),
            Item::Video => self.linked_video().is_some(),
            Item::Hear => self.linked_media().is_some(),
            // Only a song with sections has some to jump to.
            Item::Sections => self.document().is_some_and(|document| {
                !super::sections::song_sections(document.song()).is_empty()
            }),
            Item::Loop
            | Item::Speed
            | Item::Trainer
            | Item::CountIn
            | Item::Click
            | Item::Mute
            | Item::Solo
            | Item::Transpose
            | Item::Mixer
            | Item::Sound
            | Item::Staves
            | Item::Size
            | Item::Tuner
            | Item::Settings
            | Item::Save
            | Item::Pdf
            | Item::FullInterface
            | Item::ReturnOnStop
            | Item::DarkScore
            | Item::Songs => true,
        }
    }

    /// The tiles, in rows across `width`, each row centred; or, while a tile's page is
    /// open, that page in their place.
    fn practice_tiles(&mut self, ui: &mut egui::Ui, width: f32) {
        if let Some(item) = self.practice.page {
            self.practice_tile_page(ui, item, width);
            return;
        }
        let tile = vec2(tile_width(width), TILE.y);
        for row in LAYOUT {
            let mut shown: Vec<(Item, usize)> = row
                .iter()
                .copied()
                .filter(|(item, _)| self.practice_tile_shown(*item))
                .collect();
            let spans: usize = shown.iter().map(|(_, span)| *span).sum();
            let Some((_, last)) = shown.last_mut() else {
                continue;
            };
            *last = last.saturating_add(COLUMNS.saturating_sub(spans));
            let used = row_width(&shown, tile.x);
            ui.add_space(BADGE_ROOM);
            let (strip, _) = ui.allocate_exact_size(vec2(width, tile.y), Sense::hover());
            let mut x = strip.left() + (width - used).max(0.0) / 2.0;
            for (item, span) in shown {
                let size = vec2(
                    span as f32 * tile.x + (span.saturating_sub(1)) as f32 * TILE_GAP,
                    tile.y,
                );
                let rect = Rect::from_min_size(Pos2::new(x, strip.top()), size);
                self.practice_tile(ui, item, rect);
                x += size.x + TILE_GAP;
            }
        }
        ui.add_space(CARD_GAP);
        self.practice_cards(ui, width);
    }

    /// The cards of rows under the tiles, scrolling in the height that leaves the score (or,
    /// floating beside it, the track's chip) to be seen.
    fn practice_cards(&mut self, ui: &mut egui::Ui, width: f32) {
        let most = drawer_height(ui.ctx());
        let tiles = LAYOUT.iter().filter(|row| {
            let mut items = row.iter();
            items.any(|(item, _)| self.practice_tile_shown(*item))
        });
        let above = tiles.count() as f32 * (TILE.y + BADGE_ROOM) + CARD_GAP + super::PLAY + 24.0;
        let high = (most - above).max(2.0 * ROW);
        let mut tapped = None;
        egui::ScrollArea::vertical()
            .id_salt("practice_cards")
            .max_height(high)
            // At once: it would grow over some frames, and the tiles would move under a finger.
            .min_scrolled_height(high)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (at, items) in CARDS.iter().enumerate() {
                    if at > 0 {
                        ui.add_space(CARD_GAP);
                    }
                    let shown = items.iter().copied();
                    let (items, rows): (Vec<Item>, Vec<Row>) = shown
                        .filter(|item| self.practice_tile_shown(*item))
                        .filter_map(|item| Some((item, self.practice_row(item)?)))
                        .unzip();
                    let hit = ui.push_id(at, |ui| card(ui, ROW, &rows)).inner;
                    tapped = tapped.or_else(|| hit.and_then(|hit| items.get(hit).copied()));
                }
            });
        if let Some(item) = tapped {
            self.practice_row_tapped(item, &ui.ctx().clone());
        }
    }

    /// `item`'s row in its card.
    fn practice_row(&self, item: Item) -> Option<Row> {
        let row = |icon: Icon, text: &str| Row::new(Symbol::Icon(icon), text);
        let more = |text: String| End::More(text);
        Some(match item {
            Item::Sections => row(Icon::Sections, "Sections"),
            Item::Mixer => row(Icon::Mixer, "Mixer"),
            Item::Tuner => row(Icon::Tuner, "Tuner"),
            Item::Transpose => {
                let (_, value) = self.practice_transposition();
                row(Icon::TuningFork, "Transpose").end(more(value))
            }
            Item::Sound => {
                let track = self.track_name(self.tabs.get(self.active)?.track);
                row(Icon::StompBox, "Sound")
                    .tip(format!("Sound of {track}: its instrument and tone"))
                    .end(more(track))
            }
            Item::Staves => row(Icon::Eye, "Staves"),
            Item::Size => {
                let zoom = self.settings.practice_zoom * 100.0;
                row(Icon::ZoomIn, "Size and spacing").end(more(format!("{zoom:.0} %")))
            }
            Item::DarkScore => {
                let dark = self.view.theme.is_dark(self.system_dark());
                row(Icon::Moon, "Dark score").end(End::Switch(dark))
            }
            Item::Songs => {
                Row::new(Symbol::Song, "Songs").tip("Songs: the recent songs; this one stays open")
            }
            Item::Save => {
                let label = if cfg!(target_arch = "wasm32") {
                    "Download (.gp)"
                } else {
                    "Save"
                };
                let keys = self.key_hint(gscore_edit::ActionId::Save);
                row(Icon::Save, label).tip(format!("{label}{keys}"))
            }
            Item::Pdf => row(Icon::Pdf, "Save as PDF"),
            Item::Settings => {
                let keys = self.key_hint(gscore_edit::ActionId::OpenSettings);
                row(Icon::Settings, "Settings").tip(format!("Settings{keys}"))
            }
            Item::ScreenOn => row(Icon::ScreenOn, "Keep the screen on")
                .end(End::Switch(self.settings.keep_screen_on)),
            Item::ByWidth => row(Icon::FitWidth, "Choose by screen width")
                .tip("Choose by screen width: on a wide screen the full interface shows")
                .end(End::Switch(self.practice_by_width())),
            Item::FullInterface => {
                let keys = self.key_hint(gscore_edit::ActionId::TogglePracticeView);
                row(Icon::FullInterface, "Full interface").tip(format!("Full interface{keys}"))
            }
            Item::Loop
            | Item::Speed
            | Item::Trainer
            | Item::CountIn
            | Item::Click
            | Item::ReturnOnStop
            | Item::Mute
            | Item::Solo
            | Item::Video
            | Item::Hear => return None,
        })
    }

    /// Whether the screen's width chooses between this view and the full interface.
    fn practice_by_width(&self) -> bool {
        PracticeChoice::parse(&self.settings.practice_view) == PracticeChoice::Auto
    }

    /// Does what `item`'s row is for: switches it, opens its page, or puts the drawer away
    /// for what opens over the score.
    fn practice_row_tapped(&mut self, item: Item, ctx: &egui::Context) {
        match item {
            Item::DarkScore => {
                self.view.theme = if self.view.theme.is_dark(self.system_dark()) {
                    crate::state::ThemeChoice::Light
                } else {
                    crate::state::ThemeChoice::Dark
                };
            }
            Item::Songs => self.show_practice_songs(true),
            Item::Save => {
                self.practice.drawer = false;
                self.save_song(ctx);
            }
            Item::Pdf => {
                self.practice.drawer = false;
                self.ask_export(crate::export::ExportFormat::Pdf, ctx);
            }
            Item::ScreenOn => self.settings.keep_screen_on = !self.settings.keep_screen_on,
            // A switch that stays: off keeps this view whatever the width.
            Item::ByWidth => self.set_practice_view(if self.practice_by_width() {
                PracticeChoice::On
            } else {
                PracticeChoice::Auto
            }),
            Item::FullInterface => {
                self.practice.drawer = false;
                self.set_practice_view(PracticeChoice::Off);
            }
            page => self.practice.page = Some(page),
        }
    }

    /// Draws `item` in `rect` and does what it was asked to.
    fn practice_tile(&mut self, ui: &mut egui::Ui, item: Item, rect: Rect) {
        match item {
            Item::Loop => {
                let looping = self.playback.loop_selection();
                let look = Tile::switch(ui, looping);
                if tile_button(ui, rect, Icon::Loop, "Loop", "Loop", &look).clicked() {
                    self.set_loop_selection(!looping);
                }
            }
            Item::Speed => self.practice_speed(ui, rect),
            Item::Trainer => {
                let look = Tile::switch(ui, self.playback.trainer().enabled);
                if tile_button(
                    ui,
                    rect,
                    Icon::SpeedTrainer,
                    "Speed trainer",
                    "Speed trainer",
                    &look,
                )
                .clicked()
                {
                    self.practice.page = Some(item);
                }
            }
            Item::CountIn => {
                let on = self.playback.count_in();
                let length = self.playback.count_in_kind().length;
                let look = Tile::switch(ui, on).badge(on.then(|| count_in_sign(length)));
                if tile_button(ui, rect, Icon::CountIn, "Count-in", "Count-in", &look).clicked() {
                    self.practice.page = Some(item);
                }
            }
            Item::Click => {
                let metronome = self.playback.metronome();
                let look = Tile::switch(ui, metronome);
                if tile_button(ui, rect, Icon::Metronome, "Metronome", "Metronome", &look).clicked()
                {
                    self.set_metronome(!metronome);
                }
            }
            Item::Mute | Item::Solo => self.practice_mute_solo(ui, item, rect),
            Item::Video => {
                let shown = !self.video.hidden;
                let look = Tile::switch(ui, shown);
                if tile_button(ui, rect, Icon::Video, "Video", "Video", &look).clicked() {
                    self.show_practice_video(!shown);
                }
            }
            Item::Hear => self.practice_hear(ui, rect),
            Item::ReturnOnStop => {
                let back = self.settings.return_on_stop;
                let look = Tile::switch(ui, back);
                if tile_button(
                    ui,
                    rect,
                    Icon::ReturnOnStop,
                    "Return on Stop",
                    "Return on Stop: Stop goes back to where playback started",
                    &look,
                )
                .clicked()
                {
                    self.set_return_on_stop(!back);
                }
            }
            // A row in a card.
            _ => {}
        }
    }

    /// A tile's page in the drawer, in place of the tiles, across `width`: a row with the
    /// way back and its title, then its settings.
    fn practice_tile_page(&mut self, ui: &mut egui::Ui, item: Item, width: f32) {
        let ctx = ui.ctx().clone();
        let (row, _) = ui.allocate_exact_size(vec2(width, TARGET), Sense::hover());
        let back = Rect::from_min_size(row.min, vec2(TARGET, TARGET));
        if back_button(ui, back).clicked() {
            self.practice.page = None;
        }
        let tokens = style::tokens(ui);
        ui.painter().text(
            Pos2::new(back.right() + 6.0, row.center().y),
            Align2::LEFT_CENTER,
            page_title(item),
            egui::FontId::new(16.0, egui::FontFamily::Name(crate::fonts::BOLD.into())),
            tokens.text,
        );
        ui.add_space(4.0);
        // The Sections and the Mixer scroll their own rows; another page scrolls as a whole
        // where the screen is too low for it, as a phone's held sideways.
        let high = ctx.content_rect().height();
        let room = if ctx.content_rect().width() >= FLOATING {
            // The drawer's own margins, and the window's title bar.
            high - 2.0 * TARGET - 96.0
        } else {
            high * 0.8 - 2.0 * TARGET - 40.0
        };
        let room = match item {
            Item::Sections | Item::Mixer => f32::INFINITY,
            _ => room.max(2.0 * TARGET),
        };
        let page = egui::ScrollArea::vertical()
            .id_salt(("practice_page", page_title(item)))
            .max_height(room)
            .min_scrolled_height(room.min(high))
            .auto_shrink([false, true]);
        page.show(ui, |ui| {
            ui.set_width(width);
            match item {
                Item::Trainer => {
                    let trainer = self.playback.trainer();
                    let mut changed = trainer;
                    panel(ui, INSET, |ui| {
                        trainer_settings(ui, &mut changed, self.playback.trainer_passes());
                    });
                    if changed != trainer {
                        self.set_speed_trainer(changed);
                    }
                }
                Item::CountIn => {
                    let (on, kind) = (self.playback.count_in(), self.playback.count_in_kind());
                    let (no_half, mut four_four) = (self.no_half_count_in(), kind.four_four);
                    let (mut switched, mut chosen) = (on, None);
                    panel(ui, INSET, |ui| {
                        switch_row(ui, &mut switched, "Count in before playing");
                        line(ui);
                        ui.add_enabled_ui(switched, |ui| {
                            chosen = count_in_row(ui, kind.length, no_half.as_deref());
                            line(ui);
                            switch_row(ui, &mut four_four, FOUR_FOUR).on_hover_text(FOUR_FOUR_TIP);
                        });
                    });
                    if switched != on {
                        self.set_count_in(switched);
                    }
                    if let Some(length) = chosen {
                        self.playback.set_count_in_kind(CountIn { length, ..kind });
                    }
                    if four_four != kind.four_four {
                        self.set_count_in_four_four(four_four);
                    }
                }
                Item::Transpose => {
                    let (_, value) = self.practice_transposition();
                    let mut step = None;
                    panel(ui, INSET, |ui| {
                        stepper_row(ui, "Semitones", &value, |up| step = Some(up));
                    });
                    if let Some(up) = step {
                        let action = if up {
                            gscore_edit::ActionId::TransposeUpSemitone
                        } else {
                            gscore_edit::ActionId::TransposeDownSemitone
                        };
                        self.perform_action(gscore_edit::Action::Plain(action), &ctx);
                    }
                }
                Item::Size => {
                    let zoom = self.settings.practice_zoom;
                    let mut zoomed = zoom;
                    let spacing = self.practice_note_spacing(&ctx);
                    let step = panel(ui, INSET, |ui| {
                        stepper_row(ui, "Score size", &format!("{:.0} %", zoom * 100.0), |up| {
                            let factor = if up { 1.1 } else { 1.0 / 1.1 };
                            zoomed = (zoom * factor)
                                .clamp(crate::state::ZOOM_RANGE.0, crate::state::ZOOM_RANGE.1);
                        });
                        line(ui);
                        ui.add_space(6.0);
                        spacing_row(ui, spacing)
                    });
                    self.settings.practice_zoom = zoomed;
                    if let Some(step) = step {
                        step.id()
                            .clone_into(&mut self.settings.practice_note_spacing);
                    }
                }
                Item::Staves => panel(ui, INSET, |ui| self.practice_staves(ui)),
                Item::Mixer => {
                    // Under the page's title, above the player.
                    let most = drawer_height(&ctx) - 2.0 * TARGET - 40.0;
                    self.practice_mixer(ui, most.max(2.0 * TARGET));
                }
                Item::Sound => self.practice_sound(ui),
                Item::Tuner => self.tuner_page(ui, width),
                Item::Settings => self.practice_settings(ui),
                Item::Sections => {
                    if self.practice_sections(ui) {
                        // Back to the tiles: the score shows the section chosen.
                        self.practice.page = None;
                    }
                }
                _ => {
                    self.practice.page = None;
                }
            }
        });
        ui.add_space(4.0);
    }

    /// Opens the drawer at the mixer's page, or puts it away while that page shows.
    pub(in crate::app) fn toggle_practice_mixer(&mut self) {
        let shown = self.practice.drawer && self.practice.page == Some(Item::Mixer);
        self.practice.drawer = !shown;
        self.practice.page = (!shown).then_some(Item::Mixer);
    }

    /// The shown track's sound: what plays it and its tone or instrument from a list, as
    /// tall as the screen leaves room for; a button opens the whole Sound chain.
    fn practice_sound(&mut self, ui: &mut egui::Ui) {
        let Some(track) = self.tabs.get(self.active).map(|tab| tab.track) else {
            return;
        };
        // The list's rows: as many as fit above the player and the page's other rows.
        let height = ui.ctx().content_rect().height();
        let visible = ((height - 320.0) / 22.0).floor().clamp(3.0, 8.0) as usize;
        self.sound_choice(ui, track, visible);
        ui.add_space(CARD_GAP);
        let name = format!("Sound chain of {}…", self.track_name(track));
        let open = card(ui, ROW, &[Row::new(Symbol::Icon(Icon::StompBox), &name)]);
        if open.is_some() {
            self.practice.page = None;
            self.practice.drawer = false;
            self.open_sound_chain(track);
        }
    }

    /// The settings a rehearsal reaches for: the click's volume and sound (the drawer's own
    /// tiles have the rest); a button opens every setting, as a sheet.
    fn practice_settings(&mut self, ui: &mut egui::Ui) {
        panel(ui, INSET, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(TARGET);
                ui.label("Click volume");
                let mut percent = (self.playback.metronome_volume() * 100.0).round();
                ui.spacing_mut().slider_width = (ui.available_width() - 72.0).max(60.0);
                let slider = ui.add(
                    super::super::grid::mixer::volume_slider(&mut percent, 0.0..=100.0)
                        .show_value(true)
                        .fixed_decimals(0)
                        .suffix(" %"),
                );
                ui.ctx()
                    .accesskit_node_builder(slider.id, |node| node.set_label("Click volume"));
                if slider.changed() {
                    self.set_metronome_volume(percent / 100.0);
                }
            });
        });
        ui.add_space(CARD_GAP);
        caption(ui, "Click sound");
        let chosen = self.playback.click_sound();
        let sounds = gscore_play::ClickSound::ALL;
        let choices = sounds.map(|sound| Segment::new(sound.label(), chosen == sound));
        if let Some(&sound) = segment_row(ui, &choices).and_then(|at| sounds.get(at)) {
            self.set_click_sound(sound);
            self.preview_click();
        }
        ui.add_space(CARD_GAP);
        let all = card(
            ui,
            ROW,
            &[Row::new(Symbol::Icon(Icon::Settings), "All settings…")],
        );
        if all.is_some() {
            self.practice.page = None;
            self.practice.drawer = false;
            self.open_settings_window();
        }
    }

    /// The song's transposition in semitones, and as the tile and its page write it.
    fn practice_transposition(&self) -> (i32, String) {
        let transposition = self
            .document()
            .and_then(|document| document.song().transposition())
            .unwrap_or(0);
        let value = match transposition {
            0 => "0".to_owned(),
            step => format!("{step:+}"),
        };
        (transposition, value)
    }

    /// Which staves the shown track's score has: standard notation, tablature and slash
    /// notation, switched as in the track panel (at least one stays on, notation needs a
    /// tuning; a drum kit switches only its drum tab). Each switch is an edit.
    fn practice_staves(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let track = gscore_model::TrackIndex::new(tab.track);
        let Some(shown) = tab.document.song().track(track) else {
            return;
        };
        let staves = shown.staves();
        let percussion = shown.is_percussion();
        let has_pitches = shown.note_tuning().ok().flatten().is_some();
        let mut next = staves;
        if percussion {
            let mut on = staves.tablature();
            switch_row(ui, &mut on, "Drum tablature");
            if on != staves.tablature() {
                // The percussion staff always shows.
                next = if on {
                    staves.with_tablature(true)
                } else {
                    TrackStaves::NOTATION_ONLY
                };
            }
        } else {
            let count = staves.count();
            for (label, on, possible, toggled) in [
                (
                    "Standard notation",
                    staves.notation(),
                    has_pitches,
                    staves.with_notation(!staves.notation()),
                ),
                (
                    "Tablature",
                    staves.tablature(),
                    true,
                    staves.with_tablature(!staves.tablature()),
                ),
                (
                    "Slash notation",
                    staves.slash(),
                    true,
                    staves.with_slash(!staves.slash()),
                ),
            ] {
                // The last staff that is on stays on.
                let enabled = possible && !(on && count == 1);
                let mut switched = on;
                if label != "Standard notation" {
                    line(ui);
                }
                let why = if possible {
                    "At least one staff must stay on"
                } else {
                    "This track has no tuning to write notes from"
                };
                ui.add_enabled_ui(enabled, |ui| switch_row(ui, &mut switched, label))
                    .inner
                    .on_disabled_hover_text(why);
                if switched != on && enabled {
                    next = toggled;
                }
            }
        }
        if next != staves {
            self.apply_command(
                gscore_edit::Command::SetTrackStaves {
                    track,
                    staves: next,
                },
                false,
            );
        }
    }

    /// What is heard: the score's own sound, the recording or the video's, whichever the song
    /// has. One that cannot play here is greyed.
    fn practice_hear(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Some(state) = self.linked_media() else {
            return;
        };
        let heard = self.heard_media(&state);
        let choice = |icon, label, on, why_not| Segment {
            icon: Some(icon),
            why_not,
            ..Segment::new(label, on)
        };
        let mut sources = vec![HeardSource::Score];
        let mut choices = vec![choice(Icon::Notes, "Score", heard.song, None)];
        if state.source.is_some() {
            let missing = (!self.recording_plays_or_decodes())
                .then_some("The recording's file is not on this device");
            sources.push(HeardSource::Audio);
            choices.push(choice(Icon::Waveform, "Audio", heard.recording, missing));
        }
        if state.has_video() {
            let missing = (!self.video.available())
                .then_some("Videos play only where GuitarScore runs in a browser");
            sources.push(HeardSource::Video);
            choices.push(choice(Icon::Camera, "YouTube", heard.video, missing));
        }
        let Some(source) = segments(ui, rect, &choices).and_then(|at| sources.get(at).copied())
        else {
            return;
        };
        // The video's sound comes with its picture.
        if source == HeardSource::Video {
            self.show_practice_video(true);
        }
        self.hear_only(source);
        self.practice.video_sound_kept = false;
    }

    /// The shown track's mute (`Item::Mute`) or solo, coloured as in the mixer.
    fn practice_mute_solo(&mut self, ui: &mut egui::Ui, item: Item, rect: Rect) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let track = gscore_model::TrackIndex::new(tab.track);
        let Some(shown) = tab.document.song().track(track) else {
            return;
        };
        let (name, muted, soloed) = (shown.name().to_owned(), shown.is_muted(), shown.is_soloed());
        let tokens = style::tokens(ui);
        let command = if item == Item::Mute {
            let look = Tile {
                on: muted.then_some((tokens.mute, egui::Color32::WHITE)),
                badge: None,
            };
            tile_button(
                ui,
                rect,
                Icon::Mute,
                &format!("Mute {name}"),
                &format!("Mute {name}"),
                &look,
            )
            .clicked()
            .then_some(gscore_edit::Command::SetTrackMute {
                track,
                mute: !muted,
            })
        } else {
            let look = Tile {
                on: soloed.then_some((tokens.solo, egui::Color32::from_rgb(0x23, 0x1A, 0x05))),
                badge: None,
            };
            tile_button(
                ui,
                rect,
                Icon::Solo,
                &format!("Solo {name}"),
                &format!("Solo {name}"),
                &look,
            )
            .clicked()
            .then_some(gscore_edit::Command::SetTrackSolo {
                track,
                solo: !soloed,
            })
        };
        if let Some(command) = command {
            self.apply_command(command, false);
        }
    }
}

/// The room between the notes: its name, the step and, under them, a slider a finger's height
/// across the page. Returns the step chosen, if it is another.
fn spacing_row(
    ui: &mut egui::Ui,
    spacing: gscore_layout::NoteSpacing,
) -> Option<gscore_layout::NoteSpacing> {
    let steps = gscore_layout::NoteSpacing::ALL;
    let mut at = steps
        .iter()
        .position(|step| *step == spacing)
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("Note spacing");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(spacing.name());
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().interact_size.y = TARGET;
        let last = steps.len().saturating_sub(1);
        let slider = ui.add(
            egui::Slider::new(&mut at, 0..=last)
                .show_value(false)
                .trailing_fill(true),
        );
        ui.ctx().accesskit_node_builder(slider.id, |node| {
            node.set_label("Note spacing slider");
        });
    });
    steps.get(at).copied().filter(|step| *step != spacing)
}

/// How tall the open drawer may get, its player included: it leaves the score (or, floating
/// beside it, the track's chip) to be seen.
fn drawer_height(ctx: &egui::Context) -> f32 {
    let screen = ctx.content_rect().size();
    if screen.x >= FLOATING {
        (screen.y - 132.0).min(700.0)
    } else {
        screen.y * 0.6
    }
}

/// The title of `item`'s page in the drawer.
fn page_title(item: Item) -> &'static str {
    match item {
        Item::Trainer => "Speed trainer",
        Item::CountIn => "Count-in",
        Item::Transpose => "Transpose",
        Item::Size => "Size and spacing",
        Item::Staves => "Staves",
        Item::Mixer => "Mixer",
        Item::Sound => "Sound",
        Item::Tuner => "Tuner",
        Item::Settings => "Settings",
        Item::Sections => "Sections",
        _ => "",
    }
}

/// A tile's width when `width` is there for a row of them.
fn tile_width(width: f32) -> f32 {
    ((width - (COLUMNS - 1) as f32 * TILE_GAP) / COLUMNS as f32).min(TILE.x)
}

/// How wide `row` is with tiles `tile_width` across: every span is that many columns
/// wide (with the gaps inside it), so a row of spans lines up with the rows beneath it.
fn row_width(row: &[(Item, usize)], tile_width: f32) -> f32 {
    let spans: usize = row.iter().map(|(_, span)| *span).sum();
    spans as f32 * tile_width + spans.saturating_sub(1) as f32 * TILE_GAP
}

/// How wide a row of tiles is when `width` is there for it.
fn grid_width(width: f32) -> f32 {
    COLUMNS as f32 * tile_width(width) + (COLUMNS - 1) as f32 * TILE_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiles_share_a_phone_but_keep_their_size_on_a_wide_screen() {
        let wide = grid_width(f32::INFINITY);
        assert_eq!(
            wide,
            COLUMNS as f32 * TILE.x + (COLUMNS - 1) as f32 * TILE_GAP
        );
        assert!(
            wide < FLOATING,
            "the floating card is narrower than where it floats"
        );
        let phone = grid_width(374.0);
        assert!(
            (phone - 374.0).abs() < 1e-3,
            "a phone's row fills its width"
        );
        assert!(tile_width(374.0) >= TARGET);
    }

    #[test]
    fn every_tile_has_a_place_of_its_own_and_no_row_overflows() {
        let mut seen: Vec<Item> = Vec::new();
        for item in CARDS.iter().copied().flatten() {
            assert!(!seen.contains(item), "two rows for one control: {item:?}");
            seen.push(*item);
        }
        for row in LAYOUT {
            let spans: usize = row.iter().map(|(_, span)| *span).sum();
            assert_eq!(spans, COLUMNS, "a row as wide as the drawer: {row:?}");
            for (item, span) in *row {
                assert!(!seen.contains(item), "two tiles for one control: {item:?}");
                seen.push(*item);
                assert!(*span >= 1, "a tile with no width: {item:?}");
            }
        }
    }
}
