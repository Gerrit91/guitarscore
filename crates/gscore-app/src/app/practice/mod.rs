//! The practice view for phones and tablets (M25): the score fitted to the width and
//! moved by swiping, the shown track in a chip floating over it, a touch-sized player,
//! and a drawer of tiles for the rest: the loop, the speed and the speed trainer, the
//! count-in, the metronome and more. No side panels, no edit palette, no menus meant for
//! a mouse.
//!
//! A tap on a bar puts where play starts there, without starting it (in a rehearsal, play
//! is pressed when the band counts in); while playing, playback jumps there. Pressing on
//! a bar and dragging (a finger held still on it first: a quick swipe scrolls) selects
//! the bars it passes and loops them. The view is chosen by screen width in the browser
//! (Settings: `auto`), or by hand from the drawer and from View in the full interface.

mod controls;
mod drawer;
mod header;
mod mixer;
mod rows;
mod sections;
mod start;
mod tiles;
mod widgets;

pub(super) use tiles::{Segment, segment_row};
pub(super) use widgets::switch_row;

/// A drawer page's card (see [`rows::panel`]) for a page another module draws.
pub(super) fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    rows::panel(ui, 10.0, add)
}

use egui::Rect;

use crate::app::media_video::HeardSource;

use super::GuitarScoreApp;
use super::style;
use crate::ScoreView;
use crate::state::MeasureSelection;

/// Below this screen width (in points, the browser's CSS pixels) the browser build shows
/// the practice view on its own: phones in both orientations and tablets held upright.
pub(crate) const NARROW: f32 = 900.0;
/// The smallest touch target, in points (Apple's and Google's guidelines agree on about
/// this size).
pub(crate) const TARGET: f32 = 44.0;
/// The play button: as large as the others, marked by its colour and round shape.
pub(super) const PLAY: f32 = TARGET;
/// One step of the speed buttons.
pub(super) const SPEED_STEP: f32 = 0.05;

/// Whether the practice view is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeChoice {
    /// In the browser, on a screen narrower than [`NARROW`].
    Auto,
    /// Always.
    On,
    /// Never: the full interface.
    Off,
}

impl PracticeChoice {
    /// The choice a settings value names; anything unknown is [`PracticeChoice::Auto`].
    pub fn parse(text: &str) -> Self {
        match text {
            "on" => PracticeChoice::On,
            "off" => PracticeChoice::Off,
            _ => PracticeChoice::Auto,
        }
    }

    /// The settings value.
    pub fn id(self) -> &'static str {
        match self {
            PracticeChoice::Auto => "auto",
            PracticeChoice::On => "on",
            PracticeChoice::Off => "off",
        }
    }

    /// Whether the practice view shows on a screen `width` points wide; `browser` is
    /// whether this is the browser build (the desktop never switches by itself).
    pub fn shows(self, width: f32, browser: bool) -> bool {
        match self {
            PracticeChoice::On => true,
            PracticeChoice::Off => false,
            PracticeChoice::Auto => browser && width.is_finite() && width < NARROW,
        }
    }
}

/// How long a finger is held still before its drag selects bars instead of scrolling,
/// in seconds.
pub(super) const LONG_PRESS: f64 = 0.5;
/// How long a swipe's speed carries the score on once the finger is lifted, in seconds.
pub(super) const GLIDE: f32 = 0.25;

/// Whether a drag scrolls the score: a finger's (`touch`) that moved before it was held
/// `held` seconds; a mouse's, and a finger's held still first, select bars instead.
pub(super) fn drag_scrolls(touch: bool, held: f64) -> bool {
    touch && held < LONG_PRESS
}

/// The practice view's state between frames.
#[derive(Debug, Default)]
pub(super) struct PracticeState {
    /// Whether the practice view is shown this frame.
    pub(super) shown: bool,
    /// The bar a drag across bars started on, while it lasts.
    drag_from: Option<usize>,
    /// Whether the drag going on scrolls the score (a finger's swipe) instead of
    /// selecting bars.
    pub(super) drag_scrolls: bool,
    /// How fast the swipe went last, in points per second: the score glides on with it.
    pub(super) fling: egui::Vec2,
    /// Whether a finger held still is being followed across bars (after egui's long
    /// press, which ends the page's own drag).
    pub(super) held: bool,
    /// The tile whose page the drawer shows in place of its tiles, if one.
    page: Option<drawer::Item>,
    /// Whether the drawer is pulled up (the loop, the speed, the count-in, the click, mute
    /// and solo, the transposition, the score's size, the tuner, settings, saving).
    pub(super) drawer: bool,
    /// What a window drawn as a sheet may cover this frame (everything but the drawer),
    /// and how much of its bottom the floating drawer hides.
    pub(super) cover: Option<(Rect, f32)>,
    /// Where the song's video may play this frame; `None` outside the practice view or
    /// without a song.
    pub(super) video_room: Option<VideoRoom>,
    /// Where the shown track's chip floats over the page.
    pub(super) chip: Option<Rect>,
    /// The video was minimized while only its sound was heard, so the score took over:
    /// showing it again brings its sound back.
    pub(super) video_sound_kept: bool,
    /// Where the video was dragged to (its top left corner); `None` keeps it in its
    /// corner. It steps aside for the controls without forgetting this place.
    pub(super) video_pos: Option<egui::Pos2>,
    /// The video's picture width once its edges were dragged; `None` sizes it from the
    /// screen.
    pub(super) video_width: Option<f32>,
    /// The start (the recent songs) is shown over the song that stays open, which it was
    /// called up from (the drawer's Songs tile): Back, or that song again, returns to it at
    /// once; another song that opens ends it.
    songs: Option<super::tab::TabId>,
    /// How often the start was called up: each time it has a scroll position of its own, so
    /// it begins at its top, where the way back to the open song is.
    songs_shown: u64,
}

/// The room the practice view leaves its video: the screen (below the title bar), and what
/// lies over the score there.
#[derive(Debug, Clone)]
pub(super) struct VideoRoom {
    pub(super) screen: Rect,
    pub(super) taken: Vec<Rect>,
}

impl GuitarScoreApp {
    /// Whether this frame shows the practice view.
    pub(super) fn practice_view_shown(&self, ctx: &egui::Context) -> bool {
        PracticeChoice::parse(&self.settings.practice_view)
            .shows(ctx.content_rect().width(), cfg!(target_arch = "wasm32"))
    }

    /// Chooses the practice view (`On`), the full interface (`Off`) or the screen width
    /// (`Auto`), and remembers it.
    pub fn set_practice_view(&mut self, choice: PracticeChoice) {
        self.settings.practice_view = choice.id().to_owned();
        self.practice.drag_from = None;
    }

    /// The rect a window drawn as a sheet covers in the practice view (everything but the
    /// drawer), and how much of its bottom the floating drawer hides; `None` outside the
    /// practice view or without a song.
    pub(super) fn practice_cover(&self) -> Option<(Rect, f32)> {
        self.practice.cover.filter(|_| self.practice.shown)
    }

    /// How much room the notes get in the practice view: as chosen there, else what suits the
    /// screen.
    fn practice_note_spacing(&self, ctx: &egui::Context) -> gscore_layout::NoteSpacing {
        let chosen = self.settings.practice_note_spacing.as_str();
        if chosen.is_empty() {
            suited_spacing(ctx.content_rect().size())
        } else {
            gscore_layout::NoteSpacing::from_id(chosen)
        }
    }

    /// Zooms the score that is shown (Ctrl+plus, Ctrl+minus, Ctrl+0): the practice view
    /// keeps a size of its own, apart from the full interface's.
    pub(super) fn zoom_score(&mut self, change: impl FnOnce(&mut crate::state::ViewState)) {
        if !self.practice.shown {
            change(&mut self.view);
            return;
        }
        let kept = self.view.zoom();
        self.view.set_zoom(self.settings.practice_zoom);
        change(&mut self.view);
        self.settings.practice_zoom = self.view.zoom();
        self.view.set_zoom(kept);
    }

    /// The rect the Sound chain window covers as a sheet, and how much of its bottom the
    /// floating drawer hides; `None` outside the practice view. Every window opened from
    /// the practice view is a sheet, whatever the screen's size: a phone has no room for
    /// windows beside the score, and a tablet's practice view keeps to one thing at a time.
    pub(super) fn practice_sheet(&self) -> Option<(Rect, f32)> {
        self.practice_cover()
    }

    /// Whether a sheet covers the practice view (one of its windows is open).
    fn practice_sheet_shown(&self) -> bool {
        self.practice_cover().is_some()
            && (self.sound_chain.is_some()
                || self.settings_window.is_some()
                || self.tuner.is_some()
                || self.share_dialog.is_some())
    }

    /// Shows or minimizes the practice view's video. A minimized video is silent (the page
    /// pauses it), so one whose sound alone was heard hands over to the score, and gets
    /// its sound back when it is shown again.
    pub(super) fn show_practice_video(&mut self, show: bool) {
        if show == !self.video.hidden {
            return;
        }
        self.video.hidden = !show;
        let heard = self
            .linked_video()
            .map(|(_, state)| self.heard_media(&state))
            .unwrap_or_default();
        if !show && heard.video && !heard.song {
            self.hear_only(HeardSource::Score);
            self.practice.video_sound_kept = true;
        } else if show && std::mem::take(&mut self.practice.video_sound_kept) {
            self.hear_only(HeardSource::Video);
        }
    }

    /// Shows the start (the recent songs) over the song that is open, which stays open
    /// (`true`), or returns to that song. Playback stops: the player is not shown there.
    pub(super) fn show_practice_songs(&mut self, show: bool) {
        self.practice.songs = None;
        if show && let Some(tab) = self.tabs.get(self.active) {
            self.practice.songs = Some(tab.id);
            self.practice.songs_shown = self.practice.songs_shown.wrapping_add(1);
            self.practice.drawer = false;
            self.practice.page = None;
            self.stop_playback();
        }
    }

    /// Whether the start (the recent songs) is shown over the open song: the video steps
    /// aside for it.
    pub(super) fn practice_songs_shown(&self) -> bool {
        self.practice.shown && self.practice.songs.is_some()
    }

    /// Whether the tuner's drawer page is open (the tuner sounds only there).
    pub(super) fn practice_tuner_kept(&self) -> bool {
        self.practice.drawer && self.practice.page == Some(drawer::Item::Tuner)
    }

    /// Switches between the practice view and the full interface (F2).
    pub fn toggle_practice_view(&mut self) {
        let choice = if self.practice.shown {
            PracticeChoice::Off
        } else {
            PracticeChoice::On
        };
        self.set_practice_view(choice);
    }

    /// A tap on bar `measure` (0-based) of the practice view: playback will start there
    /// when play is pressed (in a rehearsal, when the band counts in), or, while playing,
    /// jumps there. A new start ends the loop there was.
    pub(super) fn practice_tap(&mut self, measure: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.selection = None;
        tab.document.editor_mut().set_selection(None);
        self.playback.set_loop_selection(false);
        self.goto_measure(measure, false);
    }

    /// A drag across the practice view's bars, now over bar `at` (0-based; `None` between
    /// bars): from where it `started` it selects the bars it passes, and when it is
    /// `stopped` they loop.
    pub(super) fn practice_drag(&mut self, at: Option<usize>, started: bool, stopped: bool) {
        if started {
            self.practice.drag_from = at;
        }
        if let (Some(from), Some(at)) = (self.practice.drag_from, at) {
            self.select_measures(MeasureSelection::new(from.min(at)).to(from.max(at)));
        }
        if stopped && self.practice.drag_from.take().is_some() {
            self.set_loop_selection(true);
        }
    }

    /// The practice view: the header, the controls and the score between them.
    pub(super) fn practice_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Another song came to the front (one opened from the start): it is shown.
        let front = self.tabs.get(self.active).map(|tab| tab.id);
        if self.practice.songs.is_some() && self.practice.songs != front {
            self.practice.songs = None;
        }
        // The tuner is a page of the drawer: its tone stops once the page is left.
        if self.tuner.is_some() && !self.practice_tuner_kept() {
            self.close_tuner();
        }
        // The start shown over the open song is drawn as without one.
        let has_song = self.document().is_some() && self.practice.songs.is_none();
        // On the desktop the window has no system bar: its own, with only the title and
        // the window buttons, moves it, maximizes, minimizes and closes it.
        let mut top = ctx.content_rect().top();
        if super::title_bar::WINDOW_CONTROLS {
            top = egui::Panel::top("practice_title_bar")
                .frame(style::chrome_frame(&ctx, 0))
                .exact_size(super::title_bar::TITLE_BAR_HEIGHT)
                .resizable(false)
                .show(ui, |ui| self.title_bar(ui, false))
                .response
                .rect
                .bottom();
        }
        // From a tablet's width on, the drawer floats over the score's corner, with the
        // player in it; on a phone both are in the bar at the bottom.
        let floating = ctx.content_rect().width() >= drawer::FLOATING;
        let mut bottom = ctx.content_rect().bottom();
        if has_song && !floating {
            bottom = egui::Panel::bottom("practice_controls")
                .resizable(false)
                .frame(style::chrome_frame(&ctx, 8))
                .show(ui, |ui| self.practice_controls(ui))
                .response
                .rect
                .top();
        }
        // A sheet covers everything down to the bar at the bottom, or (under a floating
        // drawer) down to the screen's bottom.
        let mut cover = Rect::from_min_max(
            egui::pos2(ctx.content_rect().left(), top),
            egui::pos2(ctx.content_rect().right(), bottom),
        );
        let mut hidden = 0.0;
        // What the video keeps clear of: the bottom bar (with an open drawer in it), the
        // floating drawer's card and the track's chip.
        let screen = ctx.content_rect();
        let mut taken = Vec::new();
        if bottom < screen.bottom() {
            taken.push(Rect::from_min_max(
                egui::pos2(screen.left(), bottom),
                screen.max,
            ));
        }
        if has_song && floating {
            let card = self.practice_drawer_floating(&ctx, bottom);
            hidden = cover.bottom() - card.top();
            taken.push(card);
        }
        cover.max.y = cover.max.y.max(cover.min.y);
        self.practice.cover = Some((cover, hidden));
        // The chip would cover a sheet's close button: it waits while one is shown.
        if has_song && !self.practice_sheet_shown() {
            let chip = self.practice_chip_floating(&ctx, top);
            // Kept while a sheet hides it, so that the page does not move.
            self.practice.chip = Some(chip);
            taken.push(chip);
        }
        self.practice.video_room = has_song.then(|| VideoRoom {
            screen: Rect::from_min_max(egui::pos2(screen.left(), top), screen.max),
            taken,
        });
        egui::CentralPanel::default()
            .frame(style::canvas_frame(&ctx))
            .show(ui, |ui| self.practice_page(ui));
    }

    /// The score as the practice view shows it: one endless surface as wide as the
    /// screen, at the practice view's own zoom (a pinch changes only that) and note
    /// spacing, with the
    /// design mode's handles left out.
    fn practice_page(&mut self, ui: &mut egui::Ui) {
        if self.practice.songs.is_some()
            || (self.tabs.get(self.active).is_none() && self.tasks.open_progress().is_none())
        {
            self.practice_start(ui);
            return;
        }
        let kept = (
            self.view.score_view,
            self.view.zoom(),
            self.view.design_mode,
            self.view.note_spacing,
        );
        self.view.note_spacing = self.practice_note_spacing(ui.ctx());
        self.view.score_view = ScoreView::ScreenVertical;
        self.view.set_zoom(self.settings.practice_zoom);
        self.view.design_mode = false;
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.page_view(ui)));
        self.settings.practice_zoom = self.view.zoom();
        self.view.score_view = kept.0;
        self.view.set_zoom(kept.1);
        self.view.design_mode = kept.2;
        self.view.note_spacing = kept.3;
        if drawn.is_err() {
            self.notice =
                Some("Drawing the page failed unexpectedly; a crash report was written".to_owned());
        }
    }
}

/// The note spacing that suits a screen of `size`: a phone, upright or sideways, has the notes
/// dense, so that two bars fit a line.
fn suited_spacing(size: egui::Vec2) -> gscore_layout::NoteSpacing {
    /// A screen whose shorter side is below this is a phone's.
    const PHONE: f32 = 600.0;
    if size.min_elem() < PHONE {
        gscore_layout::NoteSpacing::Dense
    } else {
        gscore_layout::NoteSpacing::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_has_the_notes_dense_however_it_is_held() {
        use gscore_layout::NoteSpacing;
        for (width, height, suits) in [
            (390.0, 760.0, NoteSpacing::Dense),
            (932.0, 430.0, NoteSpacing::Dense),
            (744.0, 1133.0, NoteSpacing::Normal),
            (1180.0, 820.0, NoteSpacing::Normal),
        ] {
            assert_eq!(suited_spacing(egui::vec2(width, height)), suits);
        }
    }

    /// The practice view on a song of `measures` empty bars.
    fn practising(measures: usize) -> GuitarScoreApp {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            crate::Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], measures)
            .expect("song");
        app.push_tab(crate::document::Document::new(
            std::path::PathBuf::from("practice.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.set_practice_view(PracticeChoice::On);
        app.practice.shown = true;
        app
    }

    fn cursor_bar(app: &GuitarScoreApp) -> usize {
        app.document().map_or(usize::MAX, |document| {
            document.editor().cursor().measure.get()
        })
    }

    #[test]
    fn a_swipe_scrolls_and_a_long_press_or_a_mouse_selects() {
        assert!(drag_scrolls(true, 0.1), "a quick swipe");
        assert!(!drag_scrolls(true, LONG_PRESS), "a finger held still first");
        assert!(!drag_scrolls(true, 0.8), "held until egui calls it a drag");
        assert!(!drag_scrolls(false, 0.0), "a mouse");
    }

    #[test]
    fn a_tap_only_chooses_where_play_starts() {
        let mut app = practising(6);
        app.practice_tap(3);
        assert_eq!(cursor_bar(&app), 3);
        assert_eq!(app.playback.state(), gscore_play::PlayState::Stopped);
        assert!(!app.playback.count_in_pending());
    }

    #[test]
    fn a_second_tap_moves_on_without_a_selection_or_a_loop() {
        let mut app = practising(6);
        app.practice_tap(1);
        app.practice_tap(4);
        assert_eq!(cursor_bar(&app), 4);
        assert_eq!(app.selection(), None);
        assert!(!app.playback.loop_selection());
    }

    #[test]
    fn a_drag_across_bars_selects_them_and_loops_them_once_let_go() {
        let mut app = practising(6);
        // Dragged back from bar 4 to bar 2, passing a gap between bars on the way.
        app.practice_drag(Some(4), true, false);
        app.practice_drag(Some(3), false, false);
        app.practice_drag(None, false, false);
        app.practice_drag(Some(2), false, false);
        let bars = app.selection().expect("the bars dragged across");
        assert_eq!((bars.start(), bars.end()), (2, 4));
        app.practice_drag(None, false, true);
        assert!(app.playback.loop_selection(), "looped once let go");
        // A tap ends the loop and puts the start at its bar.
        app.practice_tap(0);
        assert_eq!(app.selection(), None);
        assert!(!app.playback.loop_selection());
    }

    #[test]
    fn a_drag_that_starts_between_bars_selects_nothing() {
        let mut app = practising(6);
        app.practice_drag(None, true, false);
        app.practice_drag(Some(3), false, false);
        app.practice_drag(Some(3), false, true);
        assert_eq!(app.selection(), None);
        assert!(!app.playback.loop_selection());
    }

    #[test]
    fn the_start_shows_over_the_open_song_until_back_or_another_song() {
        let mut app = practising(4);
        app.show_practice_songs(true);
        assert!(app.practice.songs.is_some());
        assert_eq!(app.tabs.len(), 1, "the song stays open");
        app.show_practice_songs(false);
        assert!(app.practice.songs.is_none(), "back to the song");
        // Without a song there is nothing to come back to.
        let mut empty = practising(4);
        empty.tabs.clear();
        empty.show_practice_songs(true);
        assert!(empty.practice.songs.is_none());
    }

    #[test]
    fn the_view_shows_by_width_only_in_the_browser_unless_chosen() {
        assert!(PracticeChoice::Auto.shows(390.0, true));
        assert!(PracticeChoice::Auto.shows(844.0, true));
        assert!(!PracticeChoice::Auto.shows(1180.0, true));
        assert!(!PracticeChoice::Auto.shows(390.0, false));
        assert!(!PracticeChoice::Auto.shows(f32::NAN, true));
        assert!(PracticeChoice::On.shows(1920.0, false));
        assert!(!PracticeChoice::Off.shows(390.0, true));
        for choice in [
            PracticeChoice::Auto,
            PracticeChoice::On,
            PracticeChoice::Off,
        ] {
            assert_eq!(PracticeChoice::parse(choice.id()), choice);
        }
        assert_eq!(PracticeChoice::parse("sideways"), PracticeChoice::Auto);
    }
}
