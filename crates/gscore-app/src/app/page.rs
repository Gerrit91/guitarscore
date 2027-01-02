//! The page view: the laid-out track, the edit cursor over it, scrolling to the cursor when
//! it moves, and clicks that move the cursor.

use egui::{Align, Rect, Sense, Vec2};
use gscore_edit::Command;
use gscore_edit::{BeatSpot, Cursor, Selection};
use gscore_layout::{Layout, Places, Point, ScoreMarkKind};
use gscore_model::{
    BeatIndex, BeatPosition, MAX_SONG_TEXT_CHARS, MeasureIndex, Song, SongTextField, TrackIndex,
    VoiceIndex,
};
use gscore_play::PlayState;

use super::GuitarScoreApp;
use super::bar_drag::{BarDrag, How};
use super::edit_palette::PaletteSnapshot;
use super::edit_staff::Dialog;
use super::page_menu::{self, MenuChoice};
use super::page_zoom::{self, PagePlace, ZoomAnchor};
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE};
use crate::state::{MeasureSelection, ScoreView};

/// How strongly the selection color is laid over the page: the shade the cursor's band and
/// the selection made together, used for the whole selection.
pub(super) const SELECTION_ALPHA: f32 = 0.32;
/// How much of the view Page Up and Page Down scroll.
const PAGE_SCROLL: f32 = 0.9;

/// Space around the page inside the view, in points.
const PAGE_MARGIN: f32 = 32.0;
/// Space around the score in the practice view, in points: on a phone every pixel of the
/// screen belongs to the tablature.
const PRACTICE_PAGE_MARGIN: f32 = 4.0;
/// The score's side margins in the practice view, in staff spaces.
const PRACTICE_SCORE_MARGIN: f32 = 0.75;
/// The room between the track names and the edge in the vertical screen view, in staff
/// spaces.
const NAME_EDGE_GAP: f32 = 1.0;
/// The score's top and bottom margins in the practice view, in staff spaces.
const PRACTICE_SCORE_MARGIN_Y: f32 = 3.0;
/// How much bigger fret numbers are set in the practice view: a phone is held further
/// from the eyes than a desk screen.
const PRACTICE_FRET_SCALE: f32 = 1.2;
/// Room kept above the playing line when the view turns over during playback, in staff
/// spaces: the bar numbers, section names and tempo marks above the staff stay in view.
const TURN_HEADROOM: f32 = 7.0;

/// A song text of the score's header being typed in place (the title, the artist, a
/// credit), with the text typed so far.
#[derive(Debug)]
pub(super) struct SongTextEdit {
    /// The song field the text belongs to.
    pub(super) field: SongTextField,
    /// The text being typed.
    pub(super) text: String,
    /// Whether the field has taken the keyboard yet (it takes it as soon as it opens, so
    /// typing continues without a click).
    focused: bool,
}

/// What a clickable mark of the page is called in its tooltip and accessible name.
fn mark_name(kind: ScoreMarkKind) -> String {
    let bar = |measure: MeasureIndex| measure.get().saturating_add(1);
    match kind {
        ScoreMarkKind::Tempo { measure } => format!("tempo of bar {}", bar(measure)),
        ScoreMarkKind::Section { measure } => format!("section of bar {}", bar(measure)),
        ScoreMarkKind::Directions { measure } => {
            format!("jumps and codas of bar {}", bar(measure))
        }
        ScoreMarkKind::TimeSignature { measure } => {
            format!("time signature of bar {}", bar(measure))
        }
        ScoreMarkKind::KeySignature { measure } => {
            format!("key signature of bar {}", bar(measure))
        }
        ScoreMarkKind::Tuning { track } => {
            format!("tuning of track {}", track.get().saturating_add(1))
        }
        ScoreMarkKind::SoundSwitch {
            track,
            measure,
            position,
        } => format!(
            "sound switch of track {} at bar {}, place {position}",
            track.get().saturating_add(1),
            bar(measure)
        ),
        ScoreMarkKind::ChordDiagram { measure, beat, .. } => format!(
            "chord diagram of bar {}, beat {}",
            bar(measure),
            beat.get().saturating_add(1)
        ),
    }
}

/// Whether `kind` is a chord diagram that shows other notes than its beat plays.
fn diagram_differs(song: &Song, kind: ScoreMarkKind) -> bool {
    let ScoreMarkKind::ChordDiagram {
        track,
        measure,
        voice,
        beat,
    } = kind
    else {
        return false;
    };
    let staff = gscore_model::StaffIndex::new(0);
    super::chord_editor::diagram_differs(
        song,
        BeatPosition {
            staff,
            track,
            measure,
            voice,
            beat,
        },
    )
}

/// How the view scrolls to the cursor's column `column` when `visible` is shown. When it
/// `turn`s (playing, or a bar clicked in the song grid), nothing moves while the column and
/// the line after it (`next`, the next system's staves) are both in view; once the next
/// line is not, the view turns over like a page: the column's line goes to the top (with
/// `headroom` points above it), so what follows fills the screen. As in Guitar Pro, the
/// line coming next can so always be read ahead before it is played. Otherwise the view
/// scrolls just enough to show the column.
fn cursor_scroll(
    column: Rect,
    next: Option<Rect>,
    visible: Rect,
    turn: bool,
    headroom: f32,
) -> Option<(Rect, Option<Align>)> {
    if !turn {
        return Some((column, None));
    }
    let next_in_view = next.is_none_or(|next| {
        visible.y_range().contains(next.top()) && visible.y_range().contains(next.bottom())
    });
    if visible.contains_rect(column) && next_in_view {
        return None;
    }
    // The alignment applies to both axes: across, the view stays where it is unless the
    // column is out of view that way too.
    let across = if visible.x_range().contains(column.left())
        && visible.x_range().contains(column.right())
    {
        visible.x_range()
    } else {
        column.x_range()
    };
    let line = Rect::from_x_y_ranges(across, (column.top() - headroom)..=column.bottom());
    Some((line, Some(Align::TOP)))
}

/// How much lower the practice view's page starts so that the track's `chip`, floating over
/// its top, covers none of the header's `texts` (the title, the artist).
fn room_under_chip(chip: Rect, texts: impl Iterator<Item = Rect>) -> f32 {
    const GAP: f32 = 8.0;
    texts
        .filter(|text| chip.expand(GAP).intersects(*text))
        .map(|text| chip.bottom() + GAP - text.top())
        .fold(0.0, f32::max)
}

/// Where the view scrolls so `line`, all staves of the line the cursor is on, is the first in
/// it. Where `visible` is too low for all of them, the part `needed` (the cursor's column, or
/// crowded notes) is in it anyway. The song's first line stays under the title of the page,
/// whose top is at `page`, unless the line then no longer fits.
fn line_to_top(line: Rect, needed: Rect, page: Option<f32>, visible: Rect, headroom: f32) -> Rect {
    let fits = |bottom: f32, top: f32| bottom - top <= visible.height();
    let own = line.top() - headroom;
    let title = page.filter(|&top| {
        fits(needed.bottom(), top) && (fits(line.bottom(), top) || !fits(line.bottom(), own))
    });
    let top = title.unwrap_or_else(|| {
        if fits(needed.bottom(), own) {
            own
        } else {
            (needed.bottom() + headroom - visible.height()).min(needed.top() - headroom)
        }
    });
    let across = if visible.x_range().contains(needed.center().x) {
        visible.x_range()
    } else {
        needed.x_range()
    };
    Rect::from_x_y_ranges(across, top..=needed.bottom())
}

/// All staves of the line that `measure` is on, over that bar.
fn whole_line_rect(layout: &Layout, measure: MeasureIndex) -> Option<gscore_layout::Rect> {
    let staves = layout.tracks.iter().map(|own| &own.places);
    staves
        .filter_map(|places| places.measure_rect(measure))
        .reduce(joined)
}

fn joined(a: gscore_layout::Rect, b: gscore_layout::Rect) -> gscore_layout::Rect {
    let left = a.origin.x.min(b.origin.x);
    let top = a.origin.y.min(b.origin.y);
    gscore_layout::Rect {
        origin: Point::new(left, top),
        width: (a.origin.x + a.width).max(b.origin.x + b.width) - left,
        height: (a.origin.y + a.height).max(b.origin.y + b.height) - top,
    }
}

/// The staves with crowded notes in the first such bar from `measure` on, on its line. No more
/// of them than `most` (in staff spaces) is high, from the top.
fn crowded_rect(layout: &Layout, measure: MeasureIndex, most: f32) -> Option<gscore_layout::Rect> {
    let line = layout.places.measure(measure)?.system;
    let on_line = |bar| {
        layout
            .places
            .measure(bar)
            .is_some_and(|own| own.system == line)
    };
    let mut notes = layout.crowded_notes.iter();
    let own = |own: &gscore_layout::CrowdedNotes| own.measure >= measure && on_line(own.measure);
    let bar = notes
        .by_ref()
        .filter(|note| own(note))
        .map(|own| own.measure)
        .min()?;
    let mut staves: Vec<_> = layout
        .crowded_notes
        .iter()
        .filter(|own| own.measure == bar)
        .filter_map(|own| {
            let staff = layout
                .staff_places(own.track, own.staff)?
                .measure_rect(bar)?;
            Some(gscore_layout::Rect {
                origin: Point::new(own.left, staff.origin.y),
                width: own.right - own.left,
                height: staff.height,
            })
        })
        .collect();
    staves.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    staves.into_iter().reduce(|all, next| {
        let both = joined(all, next);
        if both.height <= most { both } else { all }
    })
}

/// The staves of the system after the one `measure` is on (from its top staff to its tab's
/// bottom line), or `None` on the last system.
fn next_line_rect(places: &Places, measure: MeasureIndex) -> Option<gscore_layout::Rect> {
    let index = places.measure(measure)?.system.checked_add(1)?;
    let next = places.systems.get(index)?;
    let top = next.top - 1.0;
    let first = places.measures.iter().find(|place| place.system == index)?;
    let last = places
        .measures
        .iter()
        .rev()
        .find(|place| place.system == index)?;
    Some(gscore_layout::Rect {
        origin: Point::new(first.left, top),
        width: last.right - first.left,
        height: next.tab_bottom() + 1.0 - top,
    })
}

/// How the horizontal screen (one endless line) turns over while playing: nothing moves
/// until the playing `column` leaves `visible`; then it goes to the left edge with `room`
/// points before it, so the next screenful follows. The view keeps its height.
fn screen_turn(column: Rect, visible: Rect, room: f32) -> Option<(Rect, Option<Align>)> {
    if visible.x_range().contains(column.left()) && visible.x_range().contains(column.right()) {
        return None;
    }
    let target = Rect::from_min_max(
        egui::pos2(column.left() - room, visible.top()),
        egui::pos2(column.right(), visible.bottom()),
    );
    Some((target, Some(Align::Min)))
}

/// What several clicks on a beat select.
#[derive(Debug, Clone, Copy)]
enum Around {
    /// Two: its bar, in its track.
    Bar,
    /// Three: its whole track.
    Track,
}

/// The selection drawn on the page: none while playing, as it would cover the playing
/// note. It stays selected (a loop plays it) and shows again once playback pauses or stops.
fn shown_selection(selection: Option<Selection>, playing: bool) -> Option<Selection> {
    selection.filter(|_| !playing)
}

/// Where side-by-side pages scroll to show the cursor `column` on `page`: the whole page
/// when it fits in `visible`; else the page's left part with the column's line at the top
/// (`headroom` above it), as the vertical view turns over, so the column never ends up
/// above or below the view. `None` when the column is already in view on its page.
fn page_scroll(
    page: Rect,
    column: Rect,
    visible: Rect,
    headroom: f32,
) -> Option<(Rect, Option<Align>)> {
    let fits = page.height() <= visible.height() && page.width() <= visible.width();
    if fits {
        return (!visible.contains_rect(page)).then_some((page, None));
    }
    if visible.contains_rect(column) {
        return None;
    }
    let right = page.right().min(page.left() + visible.width());
    let target = Rect::from_min_max(
        egui::pos2(page.left(), column.top() - headroom),
        egui::pos2(right, column.bottom()),
    );
    Some((target, Some(Align::TOP)))
}

impl GuitarScoreApp {
    /// The page, scrollable, centered horizontally.
    pub(super) fn page_view(&mut self, ui: &mut egui::Ui) {
        // Where the panic-injection test makes drawing fail (a no-op otherwise).
        gscore_layout::testing::checkpoint(gscore_layout::testing::Stage::Draw);
        // How much of the view's lower end the window with the layouts lies on.
        let view = ui.available_rect_before_wrap();
        let covered = view.bottom() - self.above_score_views(view).bottom();
        let page_key = self.page_scroll.take();
        let chip = self.practice.chip;
        if self.tabs.get(self.active).is_none() {
            self.empty_workspace(ui);
            return;
        }
        let fonts = match &self.fonts {
            Ok(fonts) => fonts,
            Err(error) => {
                ui.label(format!("The music font could not be loaded: {error}"));
                return;
            }
        };
        let music = self.view.music_font;
        // The notes Tools › Palm mutes or Fingering would change, marked while the window is
        // open.
        let note_marks: Vec<super::refinger::NoteMark> = self
            .palm_mutes
            .as_ref()
            .map(|window| {
                let marks = window.marks().iter();
                marks.map(|(at, string)| (*at, *string, None)).collect()
            })
            .unwrap_or_else(|| self.fingering_marks());
        // The practice view fits the score to a phone's screen: less paper around it, and
        // fret numbers a little bigger and bold.
        let practice = self.practice.shown;
        let score_view = self.view.score_view;
        // Space around the score: the desk around the paper in the page views. The vertical
        // screen view has no paper, so every visible point is score (the layout keeps a
        // small margin of its own).
        let page_margin = if practice {
            PRACTICE_PAGE_MARGIN
        } else if score_view == ScoreView::ScreenVertical {
            0.0
        } else {
            PAGE_MARGIN
        };
        // In Sync mode the score is decoupled from the audio: nothing in it follows the
        // playback, so only the audio cursor moves.
        let sync_mode = self.sync_mode_active();
        let score_playing = !sync_mode && self.playback.state() == PlayState::Playing;
        // While the song plays, the cursor follows the playback, and the practice view edits
        // nothing: the cursor's bar is not being edited, so a multi-bar rest stays whole.
        let not_editing = practice || score_playing || self.playback.count_in_pending();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let document = &mut tab.document;
        // The track picker changes the view; the cursor follows it.
        document.editor_mut().set_track(TrackIndex::new(tab.track));
        let cursor = document.editor().cursor();
        // A bar just added stays shown while the cursor is in it (see `fresh_bar`).
        let bars = document.song().measure_count();
        if tab.seen_bars.is_some_and(|seen| bars > seen) {
            tab.fresh_bar = Some(cursor.measure);
        }
        tab.seen_bars = Some(bars);
        if tab.fresh_bar != Some(cursor.measure) {
            tab.fresh_bar = None;
        }
        let editing_measure =
            editing_measure(document.shown_song(), cursor, tab.fresh_bar, not_editing);
        // The song's page setup shapes both views, so lines break the same in each.
        let options = self
            .options
            .clone()
            .with_page_setup(&document.shown_song().page_setup());
        let zoom = self.view.zoom();
        let options = if score_view.on_pages() {
            options.on_pages()
        } else {
            options
        };
        // The tracks, their staves and empty staves as the chosen view has them.
        let score = tab.score.resolve(document.shown_song(), tab.track, true);
        let lines_of = score.lines;
        // The vertical screen view fills the window instead of keeping the paper width;
        // the horizontal one gets its width from the whole score on one line.
        let options = if score_view == ScoreView::ScreenVertical {
            let scale = POINTS_PER_SPACE * zoom;
            // The surface and its margins fill the room left beside the scroll bar
            // exactly, so the view never scrolls sideways and keeps clear of the panels.
            let room =
                ui.available_width() - 2.0 * page_margin - ui.spacing().scroll.allocated_width();
            let width = if scale > 0.0 {
                room / scale
            } else {
                options.page_width
            };
            let side = if practice { PRACTICE_SCORE_MARGIN } else { 2.0 };
            // Track names and a grand staff's brace stand left of the staves: clear of the edge.
            let tracks: Vec<TrackIndex> =
                score.tracks.iter().copied().map(TrackIndex::new).collect();
            let names = gscore_layout::name_room(document.shown_song(), &tracks);
            let left = if names > 0.0 {
                names + side.min(NAME_EDGE_GAP)
            } else {
                side
            };
            gscore_layout::LayoutOptions {
                page_width: width.max(20.0),
                margin_left: left,
                margin_right: side,
                margin_top: if practice {
                    PRACTICE_SCORE_MARGIN_Y
                } else {
                    options.margin_top
                },
                margin_bottom: if practice {
                    PRACTICE_SCORE_MARGIN_Y
                } else {
                    options.margin_bottom
                },
                // The line fills the window: the file's bars-per-line limit is for its
                // paper layout, not for the screen.
                ignore_bars_per_system: true,
                first_indent: 0.0,
                ..options
            }
        } else {
            options
        };
        let options = if practice {
            gscore_layout::LayoutOptions {
                fret_bold: true,
                fret_size: options.fret_size * PRACTICE_FRET_SCALE,
                ..options
            }
        } else {
            options
        };
        let options = gscore_layout::LayoutOptions {
            single_line: score_view.single_line(),
            ..options
        };
        // Empty staves may be left out, but never the cursor's: it must stay editable.
        let options = gscore_layout::LayoutOptions {
            empty_staves: if score
                .hide_empty_staves
                .unwrap_or(self.view.hide_empty_staves)
            {
                gscore_layout::EmptyStaves::HiddenButPrimary
            } else {
                gscore_layout::EmptyStaves::Shown
            },
            line_scope: Some(lines_of),
            note_spacing: self.view.note_spacing,
            track_staves: score.staves,
            multi_bar_rests: self.view.multi_bar_rests,
            highlights: self.view.highlights,
            // An empty bar the cursor is in stays a bar of its own, not part of a
            // multi-bar rest: it is where the next note is entered.
            editing_measure,
            ..options
        };
        let shown = score.tracks;
        // The voices are told apart on the page being edited, never in print.
        let voices = !practice && super::voices::told_apart(tab, &shown);
        let one = voices && !tab.document.song().multi_voice();
        let document = &mut tab.document;
        // Other staves, or the page seen another way: nothing is where it was, so the view goes
        // to the cursor's line.
        let staves = shown.iter().filter_map(|&track| {
            let track = document.shown_song().track(TrackIndex::new(track))?;
            Some((track.index(), options.staves_of(&track)))
        });
        let look = (score_view, staves.collect::<Vec<_>>());
        // A bar was chosen in the views and layouts.
        let to_line = std::mem::take(&mut tab.line_to_top);
        let restaved = tab
            .shown_look
            .as_ref()
            .is_some_and(|before| *before != look)
            && tab.shown_cursor.is_some_and(|(shown, _)| shown == cursor)
            || to_line;
        tab.shown_look = Some(look);
        let options = gscore_layout::LayoutOptions {
            mark_voices: voices,
            // The chosen voice's dynamics alone, as only it is black.
            dynamics_of: one.then_some(cursor.voice),
            ..options
        };
        // Whether the cursor's tablature carries the rhythm, for the design mode.
        let own = options
            .track_staves
            .iter()
            .find(|(at, _)| *at == cursor.track)
            .map(|(_, staves)| *staves);
        let shown_track = document.song().track(cursor.track);
        let staves = own.or_else(|| shown_track.map(|track| track.staves()));
        let tab_stems = staves.is_some_and(|staves| {
            let notation = staves.notation() && !options.tab_rhythm;
            staves.tablature() && !staves.slash() && !notation
        });
        let layout = match document.layout(&shown, tab.track, &options, fonts) {
            Ok(layout) => layout,
            Err(error) => {
                tab.page_info = None;
                ui.label(error);
                return;
            }
        };
        let revision = document.editor().revision();
        tab.crowded.clone_from(&layout.crowded);
        tab.lines.clone_from(&layout.lines);
        // The cursor's page, for the status bar.
        tab.page_info = score_view.on_pages().then(|| {
            let y = layout
                .staff_places(cursor.track, cursor.staff)
                .unwrap_or(&layout.places)
                .column_rect(cursor.measure, cursor.voice, cursor.beat)
                .map_or(0.0, |rect| rect.origin.y);
            let page = layout
                .pages
                .iter()
                .rposition(|page| page.origin.y <= y)
                .unwrap_or(0);
            (page.saturating_add(1), layout.pages.len())
        });
        let scale = POINTS_PER_SPACE * zoom;
        // Fields, not `page_palette`: a tab is borrowed here.
        let theme = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        // The design mode keeps its own two colors, whatever voice the cursor is in.
        let design_theme = theme;
        let own_theme = voices
            .then(|| super::voices::theme(theme, cursor.voice, document.song().multi_voice()));
        let theme = own_theme.as_ref().unwrap_or(theme);
        let mut clicked: Option<Point> = None;
        let mut select_around: Option<Around> = None;
        // The click adds a cursor there, or takes it away.
        let mut add_cursor = false;
        // Step entry writes a note where the click was; `again`: it was a double click's second.
        let (mut write_note, mut again) = (false, false);
        let mut note_click = None;
        let mut fret_dragged = None;
        let mut bars_dropped = None;
        let mut held_written = None;
        let mut jumped = false;
        let mut drag_to: Option<Cursor> = None;
        let mut choices: Vec<MenuChoice> = Vec::new();
        // The header text being typed in place: committed (field and text) or cancelled,
        // and whether this frame opened another one (which must stay open).
        let mut text_commit: Option<(SongTextField, String)> = None;
        let mut text_cancel = false;
        let mut text_opened = false;
        // A mark of the page that was clicked (a tempo, a section name, a signature, a
        // tuning): its editor opens once the page's borrows are done.
        let mut mark_clicked: Option<ScoreMarkKind> = None;
        // A trackpad pinch (or Ctrl+wheel) over the page zooms the score, not the app.
        let mut zoom_gesture = 1.0_f32;
        // Guitar Pro's design mode: the commands its handles and buttons made this frame.
        let design_mode = self.view.design_mode;
        // Where lines are arranged, the score shows which notes are too close together.
        let show_crowded = !practice && (design_mode || self.score_views.is_some());
        let mut design_commands: Vec<Command> = Vec::new();
        let mut design_drag: Option<(Command, bool)> = None;
        let mut designing = false;
        let playing = score_playing;
        // The practice view (M25): a tap puts where play starts on a bar (while playing,
        // jumps there), a drag (a finger held still first) loops bars, a swipe scrolls;
        // nothing on the page is edited there.
        let mut practice_tap: Option<usize> = None;
        let mut practice_drag: Option<(Option<usize>, bool, bool)> = None;
        // The vertical views turn over while playing: once the playing line leaves the
        // view, it goes to the top. Pages side by side turn page by page, and the
        // horizontal screen screen by screen (`screen_turn`).
        // A bar clicked in the song grid turns the view the same way, playing or not, so
        // the bar does not end up at the view's edge.
        let grid_jump = std::mem::take(&mut tab.turn_to_cursor);
        let turn = playing || grid_jump;
        let turn_pages = turn && score_view.turns_pages();
        // The practice view keeps a loop's bars marked while they play: that is where the
        // player's eyes are.
        let practice_loop = practice && self.playback.loop_selection();
        let shown_selection = if practice_loop {
            document.editor().selection()
        } else {
            shown_selection(document.editor().selection(), playing)
        };
        let selection_ink =
            super::voices::selection_color(theme.selection, shown_selection, voices);
        let in_selection = shown_selection
            .is_some_and(|selection| selection_contains(selection, document.song(), cursor));
        // The grid shows a measure selection; any other selection (or none) ends it there.
        if !matches!(
            document.editor().selection(),
            Some(Selection::Measures { .. })
        ) {
            tab.selection = None;
        }
        // While playing, how far the cursor is through its beat and the bar played next,
        // for the cursor to glide there. In Sync mode the score is decoupled: its cursor
        // must not move with the audio at all.
        let glide = if playing && !sync_mode && self.settings.flowing_cursor {
            self.playback.sequence().and_then(|sequence| {
                let tick = self.playback.display_position();
                let span = sequence.beat_span_at(document.song(), cursor.position(), tick)?;
                let next = sequence.measure_at(span.end).map(|next| next.measure);
                // The beat playing at this frame's tick, even when the cursor (moved a
                // moment earlier) is still on the one before: no jump back for a frame.
                Some((span.at, span.progress(tick), next))
            })
        } else {
            None
        };
        // The view follows the cursor when it moves and when something is edited at it. An
        // edit made elsewhere (a header text, the mixer) only keeps a cursor in view that
        // was: a view scrolled away from it stays where the user is looking.
        let edited_elsewhere = document
            .editor()
            .last_command()
            .is_some_and(Command::is_away_from_cursor);
        // An edit being chosen in the command palette is brought into view once.
        let previewing = document.is_previewing();
        let preview_starts = previewing && !std::mem::replace(&mut tab.previewed, previewing);
        tab.previewed = previewing;
        // An edit of the design mode undone or redone: the view stays, unless none of what
        // changed is in it.
        let design_places = match tab.shown_cursor {
            Some((shown, seen)) if shown == cursor && seen != revision => document
                .editor()
                .last_command()
                .map(|command| command.design_places((cursor.track, cursor.staff)))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let scroll_to_cursor = grid_jump
            || restaved
            || preview_starts
            || match tab.shown_cursor {
                Some((shown, _)) if shown != cursor => true,
                Some(_) if !design_places.is_empty() => false,
                Some((_, seen)) if seen != revision => tab.cursor_in_view || !edited_elsewhere,
                Some(_) => false,
                None => true,
            };
        // In the practice view a finger's swipe scrolls the page itself (see below): the
        // scroll area's own drag would move it a second time, and start before a long
        // press has decided between scrolling and selecting bars.
        let scroll_source = egui::scroll_area::ScrollSource {
            drag: if practice {
                egui::scroll_area::DragScroll::Never
            } else {
                egui::scroll_area::DragScroll::OnTouch
            },
            ..Default::default()
        };
        let arrange = |available: f32| match score_view {
            ScoreView::PageHorizontal => Arrangement::new(&layout, layout.pages.len()),
            // Zoomed out, as many pages side by side as fit.
            ScoreView::PageGrid => {
                Arrangement::fitting(&layout, available - 2.0 * page_margin, zoom)
            }
            // One page, endless surface, or one horizontal line.
            ScoreView::PageVertical | ScoreView::ScreenVertical | ScoreView::ScreenHorizontal => {
                Arrangement::new(&layout, 1)
            }
        };
        // The zoom changed: what was under the pointer is there again.
        let zoomed = tab.zoom_anchor.as_mut().and_then(|anchor| {
            let place = PagePlace {
                margin: page_margin,
                covered,
                view,
                zoom,
            };
            anchor.scroll(&layout, &arrange, place)
        });
        page_zoom::scroll_area(zoomed)
            .auto_shrink(false)
            .scroll_source(scroll_source)
            .show(ui, |ui| {
                // Page Up/Down: by one view, less a little so the last line seen stays in view;
                // sideways where the score runs to the right.
                if let Some(direction) = page_key {
                    let view = ui.clip_rect();
                    let delta = if matches!(
                        score_view,
                        ScoreView::ScreenHorizontal | ScoreView::PageHorizontal
                    ) {
                        Vec2::new(-direction * view.width() * PAGE_SCROLL, 0.0)
                    } else {
                        Vec2::new(0.0, -direction * view.height() * PAGE_SCROLL)
                    };
                    ui.scroll_with_delta(delta);
                }
                let available = ui.available_width();
                let arrangement = arrange(available);
                let page = canvas::page_size(&layout, &arrangement, zoom);
                let page_left = view.left() + (available - page.x).max(2.0 * page_margin) / 2.0;
                let above = chip.filter(|_| practice).map_or(0.0, |chip| {
                    let texts = layout.header_texts.iter().map(|text| {
                        let place = arrangement.rect(text.rect);
                        Rect::from_min_size(
                            egui::pos2(page_left, view.top() + page_margin)
                                + Vec2::new(place.origin.x, place.origin.y) * scale,
                            Vec2::new(place.width, place.height) * scale,
                        )
                    });
                    room_under_chip(chip, texts)
                });
                let size = egui::vec2(
                    (page.x + 2.0 * page_margin).max(available),
                    page.y + 2.0 * page_margin + above + covered,
                );
                // In the practice view the page takes every drag: a mouse's (or a finger's held
                // still first) selects bars, a finger's swipe scrolls the score (below).
                let sense = Sense::click_and_drag();
                let (rect, response) = ui.allocate_exact_size(size, sense);
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_label("Score page"));
                // A pinch (or Ctrl+wheel) over the score view zooms it; the gesture is applied
                // once the page's borrows are done. The pointer may be beside the page (on the
                // canvas around it), but not over a panel or a window: Ctrl+wheel there belongs
                // to what is under the pointer.
                if ui.rect_contains_pointer(ui.clip_rect()) {
                    let delta = ui.input(|input| input.zoom_delta());
                    if delta.is_finite() && delta > 0.0 {
                        zoom_gesture *= delta;
                    }
                }
                let origin = egui::pos2(
                    rect.center().x - page.x / 2.0,
                    rect.top() + page_margin + above,
                );
                // The screen views are paper from edge to edge: no pages, no canvas around them.
                let surface = if score_view.on_pages() {
                    canvas::Surface::Pages
                } else {
                    ui.painter()
                        .rect_filled(ui.clip_rect(), 0.0, canvas::color(theme.paper));
                    canvas::Surface::Screen
                };
                if (zoom_gesture - 1.0).abs() > f32::EPSILON
                    && let Some((pointer, time)) = ui.input(|input| {
                        let fingers = input.multi_touch().map(|touch| touch.center_pos);
                        Some((fingers.or(input.pointer.latest_pos())?, input.time))
                    })
                {
                    let point = arrangement.layout_point((pointer - origin) / scale);
                    tab.zoom_anchor = Some(ZoomAnchor::at(
                        tab.zoom_anchor.take(),
                        (pointer, time),
                        point,
                        (&layout, score_view == ScoreView::ScreenVertical),
                        (available, above),
                    ));
                }
                let painter = ui.painter_at(rect);
                let marked = show_crowded
                    .then(|| canvas::MarkedNotes::crowded(&layout, theme))
                    .flatten();
                canvas::paint_marked(
                    &painter,
                    origin,
                    &layout,
                    &arrangement,
                    theme,
                    zoom,
                    ui.clip_rect(),
                    surface,
                    music,
                    marked.as_ref(),
                );
                // A position on the screen as a point of the layout.
                let to_layout = |pos: egui::Pos2| arrangement.layout_point((pos - origin) / scale);
                let mut notes_area: Option<Rect> = None;
                // The selection: one solid band per system line it touches.
                // Where its ends can be dragged, on the screen.
                let mut edges: Vec<SelectionEdge> = Vec::new();
                let mut selected: Vec<Rect> = Vec::new();
                if let Some(selection) = shown_selection {
                    let staves =
                        staff_selection_bands(&layout, document.shown_song(), selection, voices);
                    if !practice && !design_mode {
                        for bands in &staves {
                            edges.extend(selection_edges(bands, |band| {
                                let band = arrangement.rect(band);
                                Rect::from_min_size(
                                    origin + Vec2::new(band.origin.x, band.origin.y) * scale,
                                    Vec2::new(band.width, band.height) * scale,
                                )
                            }));
                        }
                    }
                    let bands: Vec<gscore_layout::Rect> = staves.into_iter().flatten().collect();
                    let count = bands.len();
                    for (index, band) in bands.into_iter().enumerate() {
                        let band = arrangement.rect(band);
                        let rect = Rect::from_min_size(
                            origin + Vec2::new(band.origin.x, band.origin.y) * scale,
                            Vec2::new(band.width, band.height) * scale,
                        );
                        notes_area = Some(notes_area.map_or(rect, |area| area.union(rect)));
                        selected.push(rect);
                        // A loop in the practice view is lighter, so the playing beat shows
                        // inside it.
                        let alpha = if practice_loop {
                            SELECTION_ALPHA * 0.4
                        } else {
                            SELECTION_ALPHA
                        };
                        painter.rect_filled(rect, 2.0, selection_ink.gamma_multiply(alpha));
                        // A loop in the practice view: a firm line where it starts and ends.
                        if practice_loop {
                            let stroke = egui::Stroke::new(2.5, selection_ink);
                            if index == 0 {
                                painter.vline(rect.left(), rect.y_range(), stroke);
                            }
                            if index + 1 == count {
                                painter.vline(rect.right(), rect.y_range(), stroke);
                            }
                        }
                    }
                }

                let point_to_screen = |p: Point| origin + arrangement.to_display(p) * scale;
                let to_screen = |r: gscore_layout::Rect| {
                    let r = arrangement.rect(r);
                    Rect::from_min_size(
                        origin + Vec2::new(r.origin.x, r.origin.y) * scale,
                        Vec2::new(r.width, r.height) * scale,
                    )
                };
                // The notes the palm-mute window would change: a ring around each.
                for (at, string, color) in &note_marks {
                    let places = layout.staff_places(at.track, at.staff).or_else(|| {
                        // One track shown: the layout's own places are the shown track's.
                        (layout.tracks.is_empty()
                            && at.track.get() == tab.track
                            && at.staff == layout.places.staff)
                            .then_some(&layout.places)
                    });
                    let Some(rect) = places
                        .and_then(|places| {
                            places.cursor_rect(at.measure, at.voice, at.beat, string.get())
                        })
                        .map(to_screen)
                    else {
                        continue;
                    };
                    let ink = color.unwrap_or_else(|| canvas::color(theme.selection));
                    let rect = rect.expand(1.5);
                    painter.rect_filled(rect, 3.0, ink.gamma_multiply(SELECTION_ALPHA));
                    painter.rect_stroke(
                        rect,
                        3.0,
                        egui::Stroke::new(1.5, ink),
                        egui::StrokeKind::Outside,
                    );
                }
                // The header's song texts (the title, the artist, the credits) can be clicked
                // to change them by typing right there.
                for text in layout.header_texts.iter().filter(|_| !practice) {
                    let rect = to_screen(text.rect);
                    let response = ui
                        .interact(
                            rect,
                            ui.scope_id().with(("header_text", text.field.id())),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Text)
                        .on_hover_text(format!(
                            "Click to edit the {}",
                            text.field.label().to_lowercase()
                        ));
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_role(egui::Role::Button);
                        node.set_label(format!("Edit {}", text.field.label().to_lowercase()));
                    });
                    if response.clicked() {
                        // A text being typed in another field is kept before switching.
                        if let Some(open) = &tab.song_text
                            && open.field != text.field
                        {
                            text_commit = Some((open.field, open.text.trim_end().to_owned()));
                        }
                        let info = document.song().info();
                        tab.song_text = Some(SongTextEdit {
                            field: text.field,
                            text: text.field.get(&info),
                            focused: false,
                        });
                        text_opened = true;
                    }
                }
                // The marks with an editor of their own (tempo marks, section names, time and
                // key signatures, the header's tunings) open it on a click. Design mode keeps
                // its handles to itself.
                if !design_mode && !practice {
                    for (index, mark) in layout.marks.iter().enumerate() {
                        let what = mark_name(mark.kind);
                        let response = ui
                            .interact(
                                to_screen(mark.rect),
                                ui.scope_id().with(("score_mark", index)),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("Click to edit the {what}"));
                        // A diagram that shows other notes than the tab plays (never printed).
                        // Below, where no long name runs over it.
                        if diagram_differs(document.song(), mark.kind) {
                            let response = response
                                .clone()
                                .on_hover_text("The tab plays other notes than this diagram shows");
                            let center =
                                response.rect.right_bottom() + egui::vec2(0.9, -0.9) * scale;
                            painter.circle_filled(
                                center,
                                (0.35 * scale).max(2.5),
                                super::style::tokens(ui).solo,
                            );
                        }
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_role(egui::Role::Button);
                            node.set_label(format!("Edit the {what}"));
                        });
                        if response.clicked() {
                            mark_clicked = Some(mark.kind);
                        }
                        // The name lies over the page, whose own menu does not open here.
                        if let ScoreMarkKind::Section { measure } = mark.kind {
                            response.context_menu(|ui| {
                                page_menu::section_name(ui, measure, &mut choices);
                            });
                        }
                    }
                }
                // The text being typed: a field over the text it replaces, in its size.
                if let Some(edit) = &mut tab.song_text
                    && let Some(header) = layout
                        .header_texts
                        .iter()
                        .find(|text| text.field == edit.field)
                {
                    let drawn = to_screen(header.rect);
                    let field = Rect::from_center_size(
                        drawn.center(),
                        egui::vec2(
                            (drawn.width().max(60.0) + 24.0).max(90.0),
                            (drawn.height() + 6.0).max(22.0),
                        ),
                    );
                    let response = ui.put(
                        field,
                        egui::TextEdit::singleline(&mut edit.text)
                            .font(egui::FontId::proportional(
                                (drawn.height() / 1.3).clamp(12.0, 40.0),
                            ))
                            .align(egui::Align2::CENTER_CENTER)
                            .char_limit(MAX_SONG_TEXT_CHARS)
                            .margin(egui::Margin::symmetric(4, 2)),
                    );
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_label(format!("Score {}", edit.field.label().to_lowercase()));
                    });
                    if !edit.focused {
                        response.request_focus();
                        edit.focused = true;
                    }
                    // Enter or a click elsewhere keeps the typed text, Escape drops it.
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if escape {
                        text_cancel = true;
                    } else if enter || response.lost_focus() {
                        text_commit = Some((edit.field, edit.text.trim_end().to_owned()));
                    }
                }
                // A track with several staves draws its cursor on the staff it is on.
                let places = layout
                    .staff_places(cursor.track, cursor.staff)
                    .unwrap_or(&layout.places);
                let column = places
                    .column_rect(cursor.measure, cursor.voice, cursor.beat)
                    .map(to_screen);
                // The line after the cursor's, for the view to turn over before it runs out.
                let next_line = next_line_rect(places, cursor.measure).map(to_screen);
                let staff_cursor = document.editor().staff_cursor();
                let string = staff_cursor
                    .and_then(|own| {
                        places.line_rect(cursor.measure, cursor.voice, cursor.beat, own.step)
                    })
                    .or_else(|| {
                        places.cursor_rect(cursor.measure, cursor.voice, cursor.beat, cursor.string)
                    })
                    .map(to_screen);
                // The cursor's bar, lightly tinted (a selection is marked on its own).
                if shown_selection.is_none()
                    && let Some(bar) = places.measure_rect(cursor.measure).map(to_screen)
                {
                    canvas::paint_cursor_bar(&painter, bar, theme);
                    notes_area = Some(bar);
                }
                tab.notes_on_screen = notes_area
                    .map(|area| area.intersect(ui.clip_rect()))
                    .filter(Rect::is_positive);
                if !playing {
                    for added in document.editor().cursors().into_iter().skip(1) {
                        let places = layout
                            .staff_places(added.track, added.staff)
                            .unwrap_or(&layout.places);
                        let frame = places.cursor_rect(
                            added.measure,
                            added.voice,
                            added.beat,
                            added.string,
                        );
                        let Some(frame) = frame.map(to_screen) else {
                            continue;
                        };
                        // The main cursor always marks its column; the others when they
                        // take their whole beats, each beat once.
                        let column = places
                            .column_rect(added.measure, added.voice, added.beat)
                            .filter(|_| {
                                document.editor().cursors_take_beats()
                                    && added.position() != cursor.position()
                            })
                            .map(to_screen);
                        canvas::paint_added_cursor(&painter, column, frame, theme);
                    }
                }
                if let (Some(column), Some(string)) = (column, string) {
                    // While playing, the moving column is enough; the string box would only
                    // flicker from note to note.
                    // Inside a selection the whole beat is marked, so the box is hidden too.
                    let string = (!playing && !in_selection).then_some(string);
                    // A gliding cursor is drawn on its way to the next beat; the view still
                    // follows the beat itself.
                    let shown = glide
                        .and_then(|(at, progress, next)| {
                            places.glide_rect(at.measure, at.voice, at.beat, progress, next)
                        })
                        .map_or(column, to_screen);
                    // Inside the selection, the cursor's band would make its column darker than
                    // the rest; the selection's one shade covers it already.
                    let column_band = (!in_selection || practice_loop).then_some(shown);
                    canvas::paint_cursor(&painter, column_band, string, theme);
                    // The note Enter writes there, lightly.
                    if let Some(own) = staff_cursor
                        && own.string.is_none()
                        && string.is_some()
                        && let Some(ghost) = super::ghost::on_line(places, cursor, own.step)
                    {
                        let value = document.editor().length_written_at(cursor.position());
                        let ghost = ghost.on_screen(&point_to_screen, scale);
                        ghost.paint(&painter, value, music, theme, super::ghost::LIGHT);
                    }
                    tab.cursor_in_view = ui.clip_rect().intersects(column);
                    tab.cursor_on_screen = Some(column);
                    if scroll_to_cursor {
                        if score_view.pages_side_by_side() && !(to_line && covered > 0.0) {
                            // Side-by-side pages follow page by page: bring the whole page
                            // into view instead of sliding a line to the top and cutting the
                            // page's top and bottom off.
                            let y = layout
                                .places
                                .column_rect(cursor.measure, cursor.voice, cursor.beat)
                                .map_or(0.0, |rect| rect.origin.y);
                            if let Some(page) =
                                layout.pages.iter().rev().find(|page| page.origin.y <= y)
                                && let Some((target, align)) = page_scroll(
                                    to_screen(*page),
                                    column,
                                    ui.clip_rect(),
                                    TURN_HEADROOM * scale,
                                )
                            {
                                ui.scroll_to_rect(target, align);
                            }
                        } else if (turn || restaved) && score_view.single_line() {
                            if let Some((target, align)) =
                                screen_turn(column, ui.clip_rect(), TURN_HEADROOM * scale)
                            {
                                ui.scroll_to_rect(target, align);
                            }
                        } else if restaved {
                            let place = places.measure(cursor.measure);
                            let first = place.is_some_and(|place| place.system == 0);
                            let line = whole_line_rect(&layout, cursor.measure);
                            let mut view = ui.clip_rect();
                            view.max.y -= covered;
                            let headroom = TURN_HEADROOM * scale;
                            let most = (view.height() - 2.0 * headroom) / scale;
                            let crowded = (to_line && show_crowded)
                                .then(|| crowded_rect(&layout, cursor.measure, most))
                                .flatten();
                            let target = line_to_top(
                                line.map_or(column, to_screen),
                                crowded.map_or(column, to_screen),
                                first.then_some(rect.top()),
                                view,
                                headroom,
                            );
                            ui.scroll_to_rect(target, Some(Align::TOP));
                        } else if let Some((target, align)) = cursor_scroll(
                            column,
                            next_line,
                            ui.clip_rect(),
                            turn_pages,
                            TURN_HEADROOM * scale,
                        ) {
                            ui.scroll_to_rect(target, align);
                        }
                    }
                }
                let changed: Vec<Rect> = design_places
                    .iter()
                    .filter_map(|at| {
                        layout
                            .staff_places(at.track, at.staff)?
                            .column_rect(at.measure, at.voice, at.beat)
                            .map(to_screen)
                    })
                    .collect();
                if let Some(first) = changed.first()
                    && !changed.iter().any(|spot| ui.clip_rect().intersects(*spot))
                {
                    ui.scroll_to_rect(*first, None);
                }
                // Guitar Pro's design mode: dashed guides, drag handles and the buttons that
                // set how many bars a line holds. Its handles take the pointer, so the page
                // does not select beats while one is dragged.
                if design_mode {
                    let design = super::design::Overlay {
                        song: document.song(),
                        track: cursor.track,
                        staff: cursor.staff,
                        scope: if shown.len() > 1 {
                            None
                        } else {
                            Some(cursor.track)
                        },
                        lines: &layout.lines,
                        lines_of,
                        movable: &layout.movable,
                        tab_stems,
                    };
                    super::design::overlay(
                        ui,
                        &painter,
                        places,
                        &point_to_screen,
                        ui.clip_rect(),
                        zoom,
                        design_theme,
                        &design,
                        &mut tab.design,
                        &mut design_drag,
                        &mut design_commands,
                    );
                    designing = tab.design.dragging()
                        || design_drag.is_some()
                        || !design_commands.is_empty();
                }
                // What the pointer is on: the beat and string of whichever track's staves.
                let hit = response.interact_pointer_pos().and_then(|pos| {
                    super::voices::spot(&layout, document.song(), cursor, to_layout(pos), true)
                });
                // Step entry: the note or fret a click writes follows the pointer.
                let writes = document.editor().step_entry()
                    && !document.is_read_only()
                    && !(playing || practice || design_mode)
                    && ui.input(|input| !input.modifiers.any());
                if writes
                    && !response.dragged()
                    && let Some(pos) = response.hover_pos()
                    && let Some(spot) =
                        super::voices::spot(&layout, document.song(), cursor, to_layout(pos), false)
                    && let Some(places) = layout.staff_places(spot.cursor.track, spot.cursor.staff)
                {
                    let editor = document.editor();
                    let ghost = match spot.step {
                        Some(step) => super::ghost::on_line(places, spot.cursor, step),
                        None => editor
                            .next_fret(spot.cursor)
                            .and_then(|fret| super::ghost::on_string(places, spot.cursor, fret)),
                    };
                    if let Some(ghost) = ghost {
                        let ghost = ghost.on_screen(&point_to_screen, scale);
                        ghost.paint(
                            &painter,
                            editor.length_written_at(spot.cursor.position()),
                            music,
                            theme,
                            super::ghost::STRONG,
                        );
                        // Right under a pointer at rest the note takes its place.
                        if ghost.at.distance(pos) < 1.2 * scale {
                            let rested = ui.input(|input| input.pointer.time_since_last_movement());
                            let left = super::ghost::HIDE_POINTER_AFTER - rested;
                            if left > 0.0 {
                                let left = std::time::Duration::from_secs_f32(left);
                                ui.ctx().request_repaint_after(left);
                            } else {
                                ui.set_cursor_icon(egui::CursorIcon::None);
                            }
                        }
                    }
                }
                // A press on the page gives Shift with the arrows back to the score's beats.
                if response.is_pointer_button_down_on()
                    || response.clicked()
                    || response.secondary_clicked()
                    || response.drag_started()
                {
                    tab.grid_keys = false;
                }
                // A right-click acts on what it hits: the cursor goes there first, unless the
                // click is inside the selection (then the menu acts on the selection).
                if response.secondary_clicked() {
                    tab.menu_beat = None;
                }
                if !practice
                    && response.secondary_clicked()
                    && let Some(spot) = hit
                {
                    let target = spot.cursor;
                    tab.menu_beat = Some(target.position());
                    let selected = document.editor().selection().is_some_and(|selection| {
                        selection_contains(selection, document.song(), target)
                    });
                    if !selected && !document.editor().is_at_a_cursor(target) {
                        document.editor_mut().set_selection(None);
                        tab.selection = None;
                        tab.track = target.track.get();
                        spot.go(document.editor_mut());
                    }
                }
                if !practice {
                    // Its submenus open in its own panel (see `paged_menu`), so a click inside
                    // closes it only on an entry.
                    egui::Popup::context_menu(&response)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            super::paged_menu::body(ui, |ui| {
                                page_menu::with_target(document, &shown, |target| {
                                    page_menu::show(
                                        ui,
                                        target,
                                        tab.menu_beat.map(|beat| (document.song(), beat)),
                                        &self.keymap,
                                        &mut self.view,
                                        &mut choices,
                                    );
                                });
                            });
                        });
                }
                // An end of the selection under the pointer: it shows as a line, and a drag
                // moves that end alone.
                let plain = ui.input(|input| !input.modifiers.any());
                if response.drag_started() && plain {
                    let press = ui.input(|input| input.pointer.press_origin());
                    tab.drag_edge = press
                        .and_then(|pos| edge_at(&edges, pos))
                        .zip(document.editor().selection_by_beats())
                        .map(|(edge, selection)| held_at_other_end(selection, edge.start));
                }
                let hovered = response.hover_pos().and_then(|pos| edge_at(&edges, pos));
                if tab.drag_edge.is_some() {
                    ui.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                } else if let Some(edge) = hovered.filter(|_| plain && !response.dragged()) {
                    ui.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    let stroke = egui::Stroke::new(2.5, selection_ink);
                    painter.vline(edge.x, edge.y, stroke);
                }
                if let Some(held) = tab.drag_edge
                    && response.dragged()
                    && let Some(pos) = response.interact_pointer_pos()
                    && let Some((selection, focus)) =
                        dragged_to(held, &layout, document.editor().cursor(), to_layout(pos))
                {
                    let near = BAR_REACH / scale;
                    select_up_to(document, &layout, selection, focus, to_layout(pos), near);
                    tab.selection = document.editor().selection().and_then(measure_selection);
                }
                // The selected bars are carried: dropped on others they trade places with them,
                // with Ctrl a copy goes there, with Ctrl and Shift in between.
                let carries = !practice
                    && !design_mode
                    && !writes
                    && matches!(shown_selection, Some(Selection::Measures { .. }))
                    && !ui.input(|input| {
                        let held = input.modifiers;
                        held.alt || (held.shift && !held.command)
                    });
                let on_selected = |pos: egui::Pos2| selected.iter().any(|rect| rect.contains(pos));
                let how = How::now(ui.ctx());
                let copy = how != How::Swap;
                if carries
                    && tab.drag_edge.is_none()
                    && response.drag_started()
                    && let Some(press) = ui.input(|input| input.pointer.press_origin())
                    && on_selected(press)
                    && let Some((_, hit)) = layout.hit(to_layout(press))
                {
                    let from_corner = (press - origin) / scale;
                    tab.bar_drag = shown_selection.and_then(|selection| {
                        BarDrag::new(selection, hit.measure.get(), from_corner)
                    });
                } else if carries
                    && !response.dragged()
                    && tab.drag_edge.is_none()
                    && !(plain && hovered.is_some())
                    && response.hover_pos().is_some_and(on_selected)
                {
                    ui.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if let Some(drag) = &mut tab.bar_drag {
                    let pointer = response.interact_pointer_pos();
                    if let Some(pointer) = pointer.filter(|_| response.dragged()) {
                        let over = layout.hit(to_layout(pointer));
                        let over = over.map(|(_, hit)| hit.measure.get());
                        let bars = document.song().measure_count();
                        let on_page = |bars: Selection| -> Vec<Rect> {
                            staff_selection_bands(&layout, document.shown_song(), bars, false)
                                .into_iter()
                                .flatten()
                                .map(|band| {
                                    let band = arrangement.rect(band);
                                    Rect::from_min_size(
                                        origin + Vec2::new(band.origin.x, band.origin.y) * scale,
                                        Vec2::new(band.width, band.height) * scale,
                                    )
                                })
                                .collect()
                        };
                        // In between: beside the bar under the pointer, at its nearer end. New
                        // bars go into every track, so the line is drawn in all that are shown.
                        let bar = |bar: usize| {
                            on_page(Selection::Measures {
                                anchor: MeasureIndex::new(bar),
                                focus: MeasureIndex::new(bar),
                                track: None,
                            })
                        };
                        let beside = over.filter(|_| how == How::Insert).map(|over| {
                            let rects = bar(over);
                            let middle = rects.first().map_or(pointer.x, |rect| rect.center().x);
                            // Bars drawn as one rest have one place.
                            let mut next = over.saturating_add(1);
                            while next < bars && bar(next) == rects {
                                next = next.saturating_add(1);
                            }
                            let right = pointer.x > middle;
                            (if right { next } else { over }, rects, right)
                        });
                        let gap = beside.as_ref().map(|(gap, ..)| *gap);
                        drag.aim(over, gap, bars, how);
                        super::bar_drag::show_pointer(ui, false);
                        super::bar_drag::scroll_at_edge(ui, ui.clip_rect(), pointer);
                        let target = drag.target().map(on_page).unwrap_or_default();
                        let paper = canvas::color(theme.paper);
                        let colors = (paper, selection_ink);
                        super::bar_drag::paint_places(&painter, &selected, &target, colors, copy);
                        // The bars themselves hang on the pointer, half transparent.
                        let by = drag.offset(origin, scale, pointer);
                        for rect in &selected {
                            let hang = rect.translate(by);
                            let shown = hang.intersect(ui.clip_rect());
                            if !shown.is_positive() {
                                continue;
                            }
                            let mut carried = painter.with_clip_rect(shown);
                            carried.rect_filled(hang, 2.0, paper.gamma_multiply(0.85));
                            carried.rect_filled(hang, 2.0, selection_ink.gamma_multiply(0.2));
                            carried.set_opacity(0.8);
                            canvas::paint(
                                &carried,
                                origin + by,
                                &layout,
                                &arrangement,
                                theme,
                                zoom,
                                shown,
                                canvas::Surface::Screen,
                                music,
                            );
                            let edge = egui::Stroke::new(1.5, selection_ink);
                            carried.rect_stroke(hang, 2.0, edge, egui::StrokeKind::Inside);
                        }
                        if let Some((_, rects, right)) = &beside {
                            super::bar_drag::paint_gap(&painter, rects, *right, selection_ink);
                        }
                    } else {
                        if super::grid::carry::let_go(&response) {
                            bars_dropped = drag.dropped();
                        }
                        tab.bar_drag = None;
                    }
                }
                // Step entry: a press writes a note, also when the pointer moves before it is
                // let go. Up or down from a string changes the fret; nothing is selected.
                if writes
                    && response.drag_started()
                    && tab.drag_edge.is_none()
                    && !ui.input(egui::InputState::any_touches)
                    && let Some(press) = ui.input(|input| input.pointer.press_origin())
                    && let Some(spot) = super::voices::spot(
                        &layout,
                        document.song(),
                        cursor,
                        to_layout(press),
                        false,
                    )
                {
                    let editor = document.editor();
                    let fret = editor
                        .fret_at(spot.cursor)
                        .or_else(|| editor.next_fret(spot.cursor));
                    if spot.step.is_some() {
                        tab.held_note = Some(spot);
                    } else if let Some(fret) = fret {
                        tab.fret_drag = Some(super::ghost::FretDrag::new(
                            spot.cursor,
                            fret,
                            editor.highest_fret(spot.cursor),
                            press,
                        ));
                    }
                }
                // Escape gives a held note or fret up: egui ends the drag then, with the
                // button still down.
                let given_up = ui.input(|input| input.pointer.primary_down());
                if let Some(spot) = tab.held_note {
                    let at = spot.cursor;
                    if let Some(step) = spot.step
                        && let Some(places) = layout.staff_places(at.track, at.staff)
                        && let Some(ghost) = super::ghost::on_line(places, at, step)
                    {
                        let value = document.editor().length_written_at(at.position());
                        let ghost = ghost.on_screen(&point_to_screen, scale);
                        ghost.paint(&painter, value, music, theme, super::ghost::STRONG);
                    }
                    if !response.dragged() {
                        held_written = (!given_up).then_some(spot);
                        tab.held_note = None;
                        ui.ctx().request_repaint();
                    }
                }
                if let Some(drag) = &mut tab.fret_drag {
                    if let Some(pos) = response.interact_pointer_pos() {
                        drag.to(pos);
                    }
                    let at = drag.cursor;
                    if let Some(fret) = drag.fret()
                        && let Some(places) = layout.staff_places(at.track, at.staff)
                        && let Some(mut ghost) = super::ghost::on_string(places, at, fret)
                    {
                        ghost.size = 1.4;
                        let value = document.editor().length_written_at(at.position());
                        let ghost = ghost.on_screen(&point_to_screen, scale);
                        ghost.paint(&painter, value, music, theme, 1.0);
                    }
                    ui.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    if !response.dragged() {
                        fret_dragged = drag.fret().map(|fret| (at, fret)).filter(|_| !given_up);
                        tab.fret_drag = None;
                        ui.ctx().request_repaint();
                    }
                }
                // A drag selects beats of the voice it started in, across bar lines and system
                // lines; the cursor follows the drag so the keyboard can go on from there. In
                // the design mode the drag edits the layout instead. With Shift held the press
                // grows the selection like a shift-click and never starts that free drag: a
                // click that moves a few points must behave as one that does not.
                if !designing
                    && !practice
                    && tab.drag_edge.is_none()
                    && tab.bar_drag.is_none()
                    && tab.held_note.is_none()
                    && tab.fret_drag.is_none()
                    && response.drag_started()
                    && let Some(spot) = hit
                {
                    if ui.input(|input| input.modifiers.shift) {
                        // The beat that was pressed, not the few points dragged since: a
                        // click that moved a little must select the beat clicked.
                        let press = ui.input(|input| input.pointer.press_origin());
                        if let Some(pos) = press.or_else(|| response.interact_pointer_pos())
                            && let Some(selection) = grow_selection_at(
                                document,
                                &layout,
                                to_layout(pos),
                                BAR_REACH / scale,
                            )
                        {
                            tab.selection = selection;
                        }
                        tab.drag_anchor = None;
                    } else if !playing && ui.input(|input| input.modifiers.command) {
                        // As with Shift: a Ctrl+click that moved a little is one.
                        let press = ui.input(|input| input.pointer.press_origin());
                        clicked = press.map(to_layout);
                        add_cursor = true;
                        tab.drag_anchor = None;
                    } else {
                        // The beat pressed, not the one under the pointer once it moved far
                        // enough to count as a drag (pressed near a beat's right edge, that
                        // is the next one, and the beat pressed was left out).
                        let press = ui.input(|input| input.pointer.press_origin());
                        let spot = press
                            .and_then(|pos| {
                                let at = to_layout(pos);
                                super::voices::spot(&layout, document.song(), cursor, at, true)
                            })
                            .unwrap_or(spot);
                        let anchor = spot.cursor;
                        tab.track = anchor.track.get();
                        spot.go(document.editor_mut());
                        tab.drag_anchor = Some(anchor);
                        drag_to = Some(anchor);
                    }
                }
                if response.dragged()
                    && let Some(anchor) = tab.drag_anchor
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let (track, staff, voice) = (anchor.track, anchor.staff, anchor.voice);
                    let point = on_its_line(&layout, track, staff, to_layout(pos));
                    drag_to = layout
                        .hit_in_voice_on(point, track, staff, voice)
                        .map(|hit| Cursor {
                            measure: hit.measure,
                            beat: hit.beat,
                            string: hit.string,
                            ..anchor
                        })
                        .or(drag_to);
                }
                if let (Some(anchor), Some(focus)) = (tab.drag_anchor, drag_to) {
                    let beats = Selection::Beats {
                        staff: anchor.staff,
                        track: anchor.track,
                        voice: anchor.voice,
                        anchor: BeatSpot::of(anchor),
                        focus: BeatSpot::of(focus),
                    };
                    let pos = response.interact_pointer_pos().unwrap_or_default();
                    let near = BAR_REACH / scale;
                    select_up_to(document, &layout, beats, focus, to_layout(pos), near);
                    tab.selection = document.editor().selection().and_then(measure_selection);
                }
                if response.drag_stopped() {
                    tab.drag_anchor = None;
                    tab.drag_edge = None;
                }
                if practice {
                    let bar = response
                        .interact_pointer_pos()
                        .and_then(|pos| layout.hit(to_layout(pos)))
                        .map(|(_, hit)| hit.measure.get());
                    if response.clicked()
                        && let Some(bar) = bar
                    {
                        practice_tap = Some(bar);
                    }
                    if response.drag_started() {
                        let (touch, held) = ui.input(|input| {
                            let held = input
                                .pointer
                                .press_start_time()
                                .map_or(0.0, |start| input.time - start);
                            (input.any_touches(), held)
                        });
                        self.practice.drag_scrolls = super::practice::drag_scrolls(touch, held);
                    }
                    if self.practice.drag_scrolls {
                        // A swipe moves the score with the finger, and glides on a little
                        // when let go.
                        if response.dragged() {
                            ui.scroll_with_delta(response.drag_delta());
                            self.practice.fling = ui.input(|input| input.pointer.velocity());
                        }
                        if response.drag_stopped() {
                            ui.scroll_with_delta_animation(
                                self.practice.fling * super::practice::GLIDE,
                                egui::style::ScrollAnimation::duration(
                                    super::practice::GLIDE * 2.0,
                                ),
                            );
                            self.practice.drag_scrolls = false;
                        }
                    } else if response.drag_started()
                        || response.dragged()
                        || response.drag_stopped()
                    {
                        practice_drag =
                            Some((bar, response.drag_started(), response.drag_stopped()));
                    }
                    // A finger held still past a click is a long press to egui, which ends the
                    // page's press there: from then on the finger is followed here until it is
                    // lifted, selecting the bars it passes.
                    if response.long_touched() {
                        self.practice.held = true;
                        practice_drag = Some((bar, true, false));
                    } else if self.practice.held {
                        let (down, pos) = ui.input(|input| {
                            (input.pointer.primary_down(), input.pointer.interact_pos())
                        });
                        let bar = pos
                            .and_then(|pos| layout.hit(to_layout(pos)))
                            .map(|(_, hit)| hit.measure.get());
                        practice_drag = Some((bar, false, !down));
                        self.practice.held = down;
                    }
                } else if response.clicked() && !designing {
                    tab.drag_anchor = None;
                    let point = response.interact_pointer_pos().map(to_layout);
                    // A click on a song text of the header edits it in place; it does not
                    // move the cursor.
                    if let Some(field) = point.and_then(|point| layout.header_text_at(point)) {
                        let info = document.song().info();
                        tab.song_text = Some(SongTextEdit {
                            field,
                            text: field.get(&info),
                            focused: false,
                        });
                        text_opened = true;
                        ui.ctx().request_repaint();
                    } else if ui.input(|input| input.modifiers.shift) {
                        // A shift-click grows the selection to the side of the beat clicked
                        // (in the cursor's voice), as in the song grid: a bar selection by
                        // whole bars, a beat selection by beats; without one, it selects from
                        // the cursor to the beat clicked.
                        if let Some(pos) = response.interact_pointer_pos()
                            && let Some(selection) = grow_selection_at(
                                document,
                                &layout,
                                to_layout(pos),
                                BAR_REACH / scale,
                            )
                        {
                            tab.selection = selection;
                        }
                    } else if !playing && ui.input(|input| input.modifiers.command) {
                        // Ctrl+click (Cmd on a Mac) adds a cursor, or takes it away.
                        clicked = point;
                        add_cursor = true;
                    } else {
                        // A click clears a selection and moves the cursor.
                        document.editor_mut().set_selection(None);
                        tab.selection = None;
                        if let Some(pos) = response.interact_pointer_pos() {
                            clicked = Some(to_layout(pos));
                        }
                        write_note = writes;
                        again = response.double_clicked() || response.triple_clicked();
                        // A second click takes the whole bar, a third the whole track.
                        select_around = if writes {
                            None
                        } else if response.triple_clicked() {
                            Some(Around::Track)
                        } else if response.double_clicked() {
                            Some(Around::Bar)
                        } else {
                            None
                        };
                    }
                }
            });
        tab.shown_cursor = Some((cursor, revision));
        // The pinch changed the zoom: the next frame lays the page out at the new size.
        if (zoom_gesture - 1.0).abs() > f32::EPSILON {
            self.view.zoom_by(zoom_gesture);
            ui.ctx().request_repaint();
        }
        if let Some(point) = clicked
            && let Some(spot) =
                super::voices::spot(&layout, document.song(), cursor, point, !write_note)
        {
            // A click on another track's staves moves the cursor (and the track picker)
            // there.
            let place = spot.cursor;
            let (track, measure) = (place.track, place.measure);
            tab.track = track.get();
            if add_cursor {
                document.editor_mut().toggle_cursor(place);
                tab.selection = None;
            } else if write_note {
                // Written below. The second of two quick clicks would take it out again.
                note_click = (!again).then_some(spot);
            } else {
                spot.go(document.editor_mut());
            }
            // While playing, a click moves playback there too, and Stop goes back there.
            // In the alternative sync mode the audio cursor stays where it is.
            // The first click of several has done so already.
            if let Some(around) = select_around {
                let range = match around {
                    Around::Bar => Selection::Measures {
                        anchor: measure,
                        focus: measure,
                        track: Some(track),
                    },
                    Around::Track => super::palm_mutes::whole_track(document.song(), track),
                };
                document.editor_mut().set_selection(Some(range));
                tab.selection = measure_selection(range);
            } else if !sync_mode && !write_note {
                let at = document.editor().cursor().position();
                if let Err(error) = self.playback.jump_to(document.song(), at) {
                    self.notice = Some(error);
                }
            }
            jumped = true;
        }
        if let Some(spot) = note_click {
            self.click_note(spot, None, ui.ctx());
        }
        if let Some(drop) = bars_dropped {
            self.drop_bars(drop);
        }
        let dragged = fret_dragged.map(|(cursor, fret)| {
            let spot = super::voices::Spot { cursor, step: None };
            (spot, Some(fret))
        });
        if let Some((spot, fret)) = dragged.or(held_written.map(|spot| (spot, None))) {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.document.editor_mut().set_selection(None);
                tab.selection = None;
                tab.track = spot.cursor.track.get();
            }
            self.click_note(spot, fret, ui.ctx());
        }
        // The design mode's edits, once the page's own borrows are done: a drag continues
        // one undo step; a button's batch is one step of its own.
        let design_edited = design_drag.is_some() || !design_commands.is_empty();
        if let Some((command, merge)) = design_drag {
            self.apply_command(command, merge);
        }
        if !design_commands.is_empty() {
            self.apply_commands(design_commands);
        }
        if design_edited && let Some(tab) = self.tabs.get_mut(self.active) {
            let cursor = tab.document.editor().cursor();
            let revision = tab.document.editor().revision();
            tab.shown_cursor = Some((cursor, revision));
        }
        // A header text typed in place: Enter (or a click elsewhere) keeps it, Escape
        // drops it. The song text change is one undo step of its own.
        if text_commit.is_some() || text_cancel {
            if let Some((field, text)) = text_commit {
                self.apply_command(Command::SetSongText { field, text }, false);
                // The header may have grown by a line: the view stays with the text typed.
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let editor = tab.document.editor();
                    tab.shown_cursor = Some((editor.cursor(), editor.revision()));
                }
            }
            // A text opened this frame (another one was clicked) stays open.
            if !text_opened && let Some(tab) = self.tabs.get_mut(self.active) {
                tab.song_text = None;
            }
        }
        if jumped {
            self.move_play_origin_to_cursor();
        }
        if let Some(measure) = practice_tap {
            self.practice_tap(measure);
        }
        if let Some((bar, started, stopped)) = practice_drag {
            self.practice_drag(bar, started, stopped);
        }
        if let Some(kind) = mark_clicked {
            self.open_score_mark(kind);
        }
        let ctx = ui.ctx().clone();
        self.run_menu_choices(choices, &ctx);
    }

    /// Opens the chord window on the diagram of the beat `at`.
    fn open_chord_at(&mut self, at: BeatPosition) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut cursor = tab.document.editor().cursor();
        if cursor.position() != at {
            cursor.track = at.track;
            cursor.staff = at.staff;
            cursor.measure = at.measure;
            cursor.voice = at.voice;
            cursor.beat = at.beat;
            tab.document.editor_mut().set_cursor(cursor);
            tab.document.editor_mut().set_selection(None);
            tab.selection = None;
            tab.track = at.track.get();
            cursor = tab.document.editor().cursor();
        }
        let selection = tab.document.editor().selection();
        let snapshot = PaletteSnapshot::of(tab.document.song(), cursor, selection);
        tab.edit_palette.effects.open_chord(&snapshot);
    }

    /// Opens the editor of a mark that was clicked on the page: the bar's staff dialog
    /// (tempo, section, time or key signature) with the cursor moved to that bar, since the
    /// dialog edits the cursor's bar, or the track's tuning dialog.
    fn open_score_mark(&mut self, kind: ScoreMarkKind) {
        let (dialog, measure) = match kind {
            ScoreMarkKind::Tuning { track } => {
                self.open_tuning_dialog(track.get());
                return;
            }
            ScoreMarkKind::SoundSwitch { track, .. } => {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.track = track.get();
                }
                self.open_sound_automation(track.get());
                return;
            }
            ScoreMarkKind::ChordDiagram {
                track,
                measure,
                voice,
                beat,
            } => {
                self.open_chord_at(BeatPosition {
                    staff: gscore_model::StaffIndex::new(0),
                    track,
                    measure,
                    voice,
                    beat,
                });
                return;
            }
            ScoreMarkKind::Tempo { measure } => (Dialog::Tempo, measure),
            ScoreMarkKind::Section { measure } => (Dialog::Section, measure),
            ScoreMarkKind::Directions { measure } => (Dialog::Directions, measure),
            ScoreMarkKind::TimeSignature { measure } => (Dialog::Time, measure),
            ScoreMarkKind::KeySignature { measure } => (Dialog::Key, measure),
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut cursor = tab.document.editor().cursor();
        if cursor.measure != measure {
            cursor.measure = measure;
            cursor.beat = BeatIndex::new(0);
            tab.document.editor_mut().set_cursor(cursor);
            tab.document.editor_mut().set_selection(None);
            tab.selection = None;
            cursor = tab.document.editor().cursor();
        }
        let snapshot = PaletteSnapshot::of(tab.document.song(), cursor, None);
        tab.edit_palette.staff.open_dialog(dialog, &snapshot);
    }

    /// Opens the section editor on `measure` (the bar menu's): a new section starts with an
    /// empty title and the default colour, an edit with the bar's own. The cursor moves
    /// there, since the dialog edits the cursor's bar.
    pub(super) fn open_section_dialog(&mut self, measure: MeasureIndex, fresh: bool) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut cursor = tab.document.editor().cursor();
        if cursor.measure != measure {
            cursor.measure = measure;
            cursor.beat = BeatIndex::new(0);
            tab.document.editor_mut().set_cursor(cursor);
            tab.document.editor_mut().set_selection(None);
            tab.selection = None;
            cursor = tab.document.editor().cursor();
        }
        let snapshot = PaletteSnapshot::of(tab.document.song(), cursor, None);
        if fresh {
            tab.edit_palette.staff.open_new_section(&snapshot);
        } else {
            tab.edit_palette
                .staff
                .open_dialog(Dialog::Section, &snapshot);
        }
    }

    /// What the page shows with no song open: the way to start a new score or open a file,
    /// the recent songs with a search field, and a preview of the chosen one's first page.
    fn empty_workspace(&mut self, ui: &mut egui::Ui) {
        if self.tasks.open_progress().is_some() {
            ui.centered_and_justified(|ui| {
                ui.add(egui::Spinner::new().size(18.0));
                ui.label("Opening…");
            });
            return;
        }
        let ctx = ui.ctx().clone();
        let recent = self.settings.recent_songs();
        let pinned = self.settings.pinned_recent_files.clone();
        let music = self.view.music_font;
        let actions =
            super::recent::show(ui, &mut self.recent, &recent, &pinned, &self.keymap, music);
        if let Some((path, pinned)) = actions.set_pinned {
            self.settings.set_recent_pinned(&path, pinned);
            self.save_settings();
            ctx.request_repaint();
        }
        if actions.new_song {
            self.new_song(&ctx);
        }
        if actions.ask_open {
            self.ask_open(&ctx);
        }
        if actions.open_link {
            self.ask_open_share_link();
        }
        if let Some(path) = actions.open {
            self.open(path, &ctx);
        }
        if let Some(path) = actions.preview
            && let Err(error) =
                self.tasks
                    .preview(path.clone(), music, self.view.note_spacing, &ctx)
        {
            self.recent.failed(path, error);
        }
    }
}

/// The selection a shift-click on `clicked` (a beat in the cursor's voice) makes: it grows
/// to the side of the click, as in the song grid. A click before the selection moves its
/// start there, one after it its end, one inside it changes nothing (`None`). A bar
/// selection (from the grid or the section list) grows by whole bars; a beat selection in
/// the cursor's voice by beats; anything else becomes the beats from the cursor's to the
/// one clicked.
fn shift_click_selection(
    selection: Option<Selection>,
    cursor: Cursor,
    clicked: BeatSpot,
) -> Option<Selection> {
    /// The new `(anchor, focus)` of a range from `start` to `end` grown to take in `at`.
    fn grow<T: Ord + Copy>(start: T, end: T, at: T) -> Option<(T, T)> {
        if at < start {
            Some((end, at))
        } else if at > end {
            Some((start, at))
        } else {
            None
        }
    }
    match selection {
        Some(Selection::Measures {
            anchor,
            focus,
            track,
        }) if track.is_none_or(|track| track == cursor.track) => {
            let (anchor, focus) = grow(anchor.min(focus), anchor.max(focus), clicked.measure)?;
            Some(Selection::Measures {
                anchor,
                focus,
                track,
            })
        }
        Some(Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            focus,
        }) if track == cursor.track && staff == cursor.staff && voice == cursor.voice => {
            let (anchor, focus) = grow(anchor.min(focus), anchor.max(focus), clicked)?;
            Some(Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            })
        }
        _ => Some(Selection::Beats {
            track: cursor.track,
            staff: cursor.staff,
            voice: cursor.voice,
            anchor: BeatSpot::of(cursor),
            focus: clicked,
        }),
    }
}

/// The song grid's (measure) form of `selection`; `None` for a beat selection, which the
/// grid does not show.
fn measure_selection(selection: Selection) -> Option<MeasureSelection> {
    match selection {
        Selection::Measures {
            anchor,
            focus,
            track,
        } => Some(MeasureSelection {
            anchor: anchor.get(),
            focus: focus.get(),
            track: track.map(TrackIndex::get),
        }),
        Selection::Beats { .. } => None,
    }
}

/// Grows the selection to the beat at the layout `point` (in the cursor's voice), as a
/// shift-click does, and moves the cursor there. `None` when the point is not on a beat of
/// that voice, or when it is inside the selection already (nothing to grow). The outer
/// `Option` is whether the page changed; the inner one is the grid's view of the result.
fn grow_selection_at(
    document: &mut crate::document::Document,
    layout: &Layout,
    point: Point,
    near: f32,
) -> Option<Option<MeasureSelection>> {
    let cursor = document.editor().cursor();
    let hit = layout.hit_in_voice_on(point, cursor.track, cursor.staff, cursor.voice)?;
    let clicked = Cursor {
        measure: hit.measure,
        beat: hit.beat,
        string: hit.string,
        ..cursor
    };
    let selection = shift_click_selection(
        document.editor().selection_by_beats(),
        cursor,
        BeatSpot::of(clicked),
    )?;
    select_up_to(document, layout, selection, clicked, point, near);
    Some(document.editor().selection().and_then(measure_selection))
}

/// Whether `cursor` is inside `selection` (in the selected track, for a one-track bar
/// selection).
fn selection_contains(selection: Selection, song: &Song, cursor: Cursor) -> bool {
    match selection {
        Selection::Beats { .. } => selection.positions(song).contains(&cursor.position()),
        Selection::Measures {
            anchor,
            focus,
            track,
        } => {
            track.is_none_or(|track| track == cursor.track)
                && (anchor.min(focus)..=anchor.max(focus)).contains(&cursor.measure)
        }
    }
}

/// The beat on the line above (`down` false) or below `from` (a beat of `voice`), at the
/// same place across the page: the neighbouring system's measure under the beat's x (or
/// the nearest one), and in it the beat of `voice` nearest that x (the start of a measure
/// without beats). `None` when there is no line there.
pub(super) fn line_spot(
    places: &Places,
    from: BeatSpot,
    voice: VoiceIndex,
    down: bool,
) -> Option<BeatSpot> {
    let (x, _) = places.beat_x(from.measure, voice, from.beat)?;
    let system = places.measure(from.measure)?.system;
    let target = if down {
        system.checked_add(1)?
    } else {
        system.checked_sub(1)?
    };
    // How far `x` is from a measure's extent (0 inside it).
    let distance = |place: &gscore_layout::MeasurePlace| {
        if x < place.left {
            place.left - x
        } else if x > place.right {
            x - place.right
        } else {
            0.0
        }
    };
    let measure = places
        .measures
        .iter()
        .filter(|place| place.system == target)
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    let beat = measure
        .beats
        .iter()
        .filter(|beat| beat.voice == voice)
        .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
        .map_or(BeatIndex::new(0), |beat| beat.beat);
    Some(BeatSpot {
        measure: measure.measure,
        beat,
    })
}

/// How near a barline the pointer must come for the beats selected up to there to become their
/// bars, in points.
const BAR_REACH: f32 = 12.0;

/// `point`, or the end of its line on the page when it is beside it.
fn on_its_line(
    layout: &Layout,
    track: TrackIndex,
    staff: gscore_model::StaffIndex,
    point: Point,
) -> Point {
    let Some(places) = layout.staff_places(track, staff) else {
        return point;
    };
    let on_line = places.measures.iter().filter(|bar| {
        let inside = Point {
            x: (bar.left + bar.right) / 2.0,
            ..point
        };
        places
            .hit(inside)
            .is_some_and(|hit| hit.measure == bar.measure)
    });
    let (left, right) = on_line.fold((f32::MAX, f32::MIN), |(left, right), bar| {
        (left.min(bar.left), right.max(bar.right))
    });
    if left >= right {
        return point;
    }
    Point {
        x: point.x.clamp(left, right - 0.01),
        ..point
    }
}

/// The last beat of `voice` before a barline right of `from`, or the first one after a barline
/// left of it, when `point` is within `near` of that line (but not nearer to the beat).
fn beat_at_barline(
    places: &Places,
    from: BeatSpot,
    voice: VoiceIndex,
    point: Point,
    near: f32,
) -> Option<BeatSpot> {
    let over = places.measure(places.hit(point)?.measure)?;
    let on_line = |bar: &&gscore_layout::MeasurePlace| bar.system == over.system;
    places.measures.iter().filter(on_line).find_map(|bar| {
        let beats = || bar.beats.iter().filter(|beat| beat.voice == voice);
        let first = beats().min_by_key(|beat| beat.beat)?;
        let last = beats().max_by_key(|beat| beat.beat)?;
        // A little past the line still counts.
        let past = near / 2.0;
        let ends = (bar.right - near.min((bar.right - last.x) / 2.0))..=bar.right + past;
        let starts = bar.left - past..=(bar.left + near.min((first.x - bar.left) / 2.0));
        let beat = if bar.measure >= from.measure && ends.contains(&point.x) {
            last.beat
        } else if bar.measure <= from.measure && starts.contains(&point.x) {
            first.beat
        } else {
            return None;
        };
        Some(BeatSpot {
            measure: bar.measure,
            beat,
        })
    })
}

/// Selects `selection`, dragged or extended to `point`, and puts the cursor at `focus`, its
/// end there. Beats stay beats, until the pointer comes within `near` of a barline: then the
/// bars they fill are selected.
fn select_up_to(
    document: &mut crate::document::Document,
    layout: &Layout,
    selection: Selection,
    focus: Cursor,
    point: Point,
    near: f32,
) {
    if let Selection::Beats {
        track,
        staff,
        voice,
        anchor,
        ..
    } = selection
        && let Some(places) = layout.staff_places(track, staff)
        && let point = on_its_line(layout, track, staff, point)
        && let Some(end) = beat_at_barline(places, anchor, voice, point, near)
        && document.editor_mut().select_filled_bars(Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            focus: end,
        })
    {
        document.editor_mut().set_cursor(Cursor {
            measure: end.measure,
            beat: end.beat,
            ..focus
        });
        return;
    }
    document.editor_mut().set_selection(Some(selection));
    document.editor_mut().set_cursor(focus);
}

/// How near the pointer must be to an end of the selection to take hold of it, in points.
const EDGE_REACH: f32 = 5.0;

/// An end of the selection on the screen: a line at `x`, as high as its staff's band.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SelectionEdge {
    /// Its first beat's side, else its last one's.
    start: bool,
    x: f32,
    y: egui::Rangef,
}

/// The ends of a selection whose highlight on one staff is `bands`, in reading order.
fn selection_edges(
    bands: &[gscore_layout::Rect],
    to_screen: impl Fn(gscore_layout::Rect) -> Rect,
) -> Vec<SelectionEdge> {
    let edge = |band: &gscore_layout::Rect, start: bool| {
        let rect = to_screen(*band);
        SelectionEdge {
            start,
            x: if start { rect.left() } else { rect.right() },
            y: rect.y_range(),
        }
    };
    let first = bands.first().map(|band| edge(band, true));
    let last = bands.last().map(|band| edge(band, false));
    first.into_iter().chain(last).collect()
}

/// The end of the selection at `pos`: the nearer one where both are in reach.
fn edge_at(edges: &[SelectionEdge], pos: egui::Pos2) -> Option<SelectionEdge> {
    let away = |edge: &SelectionEdge| (edge.x - pos.x).abs();
    edges
        .iter()
        .filter(|edge| edge.y.contains(pos.y) && away(edge) <= EDGE_REACH)
        .min_by(|a, b| away(a).total_cmp(&away(b)))
        .copied()
}

/// `selection` with its anchor at the end that stays while its `start` (or its end) is dragged.
fn held_at_other_end(selection: Selection, start: bool) -> Selection {
    fn ends<T: Ord + Copy>(a: T, b: T, start: bool) -> (T, T) {
        let (first, last) = (a.min(b), a.max(b));
        if start { (last, first) } else { (first, last) }
    }
    match selection {
        Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            focus,
        } => {
            let (anchor, focus) = ends(anchor, focus, start);
            Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            }
        }
        Selection::Measures {
            anchor,
            focus,
            track,
        } => {
            let (anchor, focus) = ends(anchor, focus, start);
            Selection::Measures {
                anchor,
                focus,
                track,
            }
        }
    }
}

/// `held` with its free end at the layout `point`, and the cursor there: by beats of its voice
/// or by whole bars, as it was selected. Past the other end it grows to that side.
fn dragged_to(
    held: Selection,
    layout: &Layout,
    cursor: Cursor,
    point: Point,
) -> Option<(Selection, Cursor)> {
    match held {
        Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            ..
        } => {
            let point = on_its_line(layout, track, staff, point);
            let hit = layout.hit_in_voice_on(point, track, staff, voice)?;
            let focus = Cursor {
                staff,
                track,
                measure: hit.measure,
                voice,
                beat: hit.beat,
                string: hit.string,
            };
            let selection = Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus: BeatSpot::of(focus),
            };
            Some((selection, focus))
        }
        Selection::Measures { anchor, track, .. } => {
            let (_, hit) = layout.hit(point)?;
            let selection = Selection::Measures {
                anchor,
                focus: hit.measure,
                track,
            };
            let focus = Cursor {
                measure: hit.measure,
                beat: BeatIndex::new(0),
                ..cursor
            };
            Some((selection, focus))
        }
    }
}

/// The selection's highlight on the page, staff by staff (see [`selection_bands`]).
fn staff_selection_bands(
    layout: &Layout,
    song: &Song,
    selection: Selection,
    voices: bool,
) -> Vec<Vec<gscore_layout::Rect>> {
    match selection {
        Selection::Beats { track, staff, .. } => layout
            .staff_places(track, staff)
            .map(|places| selection_bands(places, song, selection, track, voices))
            .into_iter()
            .collect(),
        Selection::Measures { track, .. } => layout
            .tracks
            .iter()
            .filter(|places| track.is_none_or(|track| places.track == track))
            .map(|places| selection_bands(&places.places, song, selection, places.track, voices))
            .collect(),
    }
}

/// The selection's highlight on the page of `track`, in page units: one rectangle per
/// system line, from the first selected column (or measure) on it to the last, so the band
/// is solid between the notes and across bar lines. Where the voices are told apart
/// (`voices`), a bar whose beats of the voice are all selected is covered from bar line to bar
/// line: one long note would hardly show otherwise.
fn selection_bands(
    places: &Places,
    song: &Song,
    selection: Selection,
    track: TrackIndex,
    voices: bool,
) -> Vec<gscore_layout::Rect> {
    let rects: Vec<gscore_layout::Rect> = match selection {
        Selection::Beats {
            track: selected,
            staff,
            voice,
            anchor,
            focus,
        } => {
            if selected != track || staff != places.staff {
                return Vec::new();
            }
            let first = anchor.min(focus);
            let last = anchor.max(focus);
            let count = song.measure_count();
            (first.measure.get()..=last.measure.get().min(count.saturating_sub(1)))
                .filter_map(|index| {
                    let measure = MeasureIndex::new(index);
                    let place = places.measure(measure)?;
                    let system = places.systems.get(place.system)?;
                    let top = system.top - 1.0;
                    // A bar without beats in this voice has no column of its own: the
                    // selection covers the whole bar, as it does between two notes.
                    let has_beats = place.beats.iter().any(|beat| beat.voice == voice);
                    let own = place.beats.iter().filter(|beat| beat.voice == voice);
                    let end = own.map(|beat| beat.beat).max();
                    let whole = voices
                        && (measure > first.measure || first.beat.get() == 0)
                        && (measure < last.measure || end.is_some_and(|end| last.beat >= end));
                    let mut left = place.left;
                    let mut right = place.right;
                    if measure == first.measure
                        && !whole
                        && let Some(column) = has_beats
                            .then(|| places.column_rect(measure, voice, first.beat))
                            .flatten()
                    {
                        left = column.origin.x;
                    }
                    if measure == last.measure
                        && !whole
                        && let Some(column) = has_beats
                            .then(|| places.column_rect(measure, voice, last.beat))
                            .flatten()
                    {
                        right = column.origin.x + column.width;
                    }
                    Some(gscore_layout::Rect {
                        origin: Point::new(left, top),
                        width: (right - left).max(0.0),
                        height: system.tab_bottom() + 1.0 - top,
                    })
                })
                .collect()
        }
        Selection::Measures { anchor, focus, .. } => (anchor.min(focus).get()
            ..=anchor.max(focus).get())
            .filter_map(|measure| places.measure_rect(MeasureIndex::new(measure)))
            .collect(),
    };
    let mut bands: Vec<gscore_layout::Rect> = Vec::new();
    for rect in rects {
        // Rectangles of one system share their top; the selection runs in page order.
        match bands.last_mut() {
            Some(band) if (band.origin.y - rect.origin.y).abs() < f32::EPSILON => {
                let left = band.origin.x.min(rect.origin.x);
                let right = (band.origin.x + band.width).max(rect.origin.x + rect.width);
                band.origin.x = left;
                band.width = right - left;
            }
            _ => bands.push(rect),
        }
    }
    bands
}

/// The bar the layout keeps out of a multi-bar rest: a bar just added (`fresh`), while the
/// cursor is still in it and it is still empty, so it can be filled. Any other empty bar
/// stays in its rest, also under the cursor: a rest split wherever one clicks was hard to
/// follow. While nothing is being edited (`not_editing`: the song plays and the cursor
/// follows it, or the practice view) every rest stays whole; the cursor glides across it,
/// one slice per bar.
fn editing_measure(
    song: &Song,
    cursor: Cursor,
    fresh: Option<MeasureIndex>,
    not_editing: bool,
) -> Option<MeasureIndex> {
    if not_editing || fresh != Some(cursor.measure) {
        return None;
    }
    song.track(cursor.track)
        .and_then(|track| track.measure(cursor.measure))
        .filter(|measure| !measure.has_notes())
        .map(|_| cursor.measure)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use gscore_edit::{BeatSpot, Selection};
    use gscore_layout::{BeatPlace, MeasurePlace, Places, SystemPlace};

    use super::{
        cursor_scroll, editing_measure, line_to_top, page_scroll, room_under_chip, screen_turn,
        shift_click_selection, shown_selection,
    };
    use egui::Rect;

    #[test]
    fn the_page_starts_lower_only_where_the_chip_covers_its_header() {
        let rect = |left: f32, top: f32, right: f32, bottom: f32| {
            Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom))
        };
        let chip = rect(208.0, 12.0, 378.0, 56.0);
        let artist = rect(150.0, 76.0, 240.0, 90.0);
        // A phone: the title reaches under the chip and comes to lie below it.
        let title = rect(115.0, 36.0, 270.0, 66.0);
        let room = room_under_chip(chip, [title, artist].into_iter());
        assert!(title.top() + room >= chip.bottom());
        // A short title, and one on a tablet, end before the chip.
        let short = rect(100.0, 36.0, 190.0, 66.0);
        assert!(room_under_chip(chip, [short, artist].into_iter()) <= 0.0);
        assert!(room_under_chip(chip, std::iter::empty()) <= 0.0);
    }

    #[test]
    fn a_line_is_shown_with_all_its_staves_or_at_least_what_is_needed() {
        let rect = |top: f32, bottom: f32| Rect::from_x_y_ranges(100.0..=120.0, top..=bottom);
        let view = Rect::from_x_y_ranges(0.0..=500.0, 0.0..=300.0);
        let top = |line, needed, page| line_to_top(line, needed, page, view, 10.0).top();
        // The staves above and below the cursor's are seen too.
        assert_eq!(top(rect(1000.0, 1250.0), rect(1100.0, 1150.0), None), 990.0);
        // Not all fit: the needed staff is at the lower end, the rest above it.
        assert_eq!(
            top(rect(1000.0, 1900.0), rect(1700.0, 1750.0), None),
            1460.0
        );
        assert_eq!(top(rect(1000.0, 1900.0), rect(1100.0, 1150.0), None), 990.0);
        // Higher than the view, from its top.
        assert_eq!(
            top(rect(1000.0, 1900.0), rect(1400.0, 1800.0), None),
            1390.0
        );
        // The first line has the title above it while all of it fits.
        assert_eq!(top(rect(100.0, 280.0), rect(200.0, 280.0), Some(0.0)), 0.0);
        assert_eq!(top(rect(100.0, 380.0), rect(200.0, 280.0), Some(0.0)), 90.0);
    }

    /// Only a bar just added stays out of a multi-bar rest while the cursor is in it; an
    /// empty bar merely clicked stays in its rest, and while the song plays every rest
    /// stays whole.
    #[test]
    fn only_a_bar_just_added_is_kept_out_of_a_rest_and_only_while_editing() {
        use gscore_edit::Cursor;
        use gscore_model::testing::{GUITAR_6, TestNote, song, song_with_notes};
        use gscore_model::{MeasureIndex, TrackIndex};
        let empty = song(&[GUITAR_6], 4).unwrap();
        let mut cursor = Cursor::start(TrackIndex::new(0));
        cursor.measure = MeasureIndex::new(2);
        let fresh = Some(MeasureIndex::new(2));
        assert_eq!(
            editing_measure(&empty, cursor, fresh, false),
            Some(MeasureIndex::new(2))
        );
        assert_eq!(
            editing_measure(&empty, cursor, None, false),
            None,
            "clicked"
        );
        assert_eq!(
            editing_measure(&empty, cursor, Some(MeasureIndex::new(1)), false),
            None,
            "the cursor left the new bar"
        );
        assert_eq!(
            editing_measure(&empty, cursor, fresh, true),
            None,
            "playing"
        );
        // A bar with notes is shown anyway: nothing to keep out.
        let notes = song_with_notes(&[(4, &[TestNote::new(1, 3)])]).unwrap();
        let start = Cursor::start(TrackIndex::new(0));
        assert_eq!(
            editing_measure(&notes, start, Some(MeasureIndex::new(0)), false),
            None
        );
    }

    /// A shift-click grows the selection to the side clicked, never around the beat the
    /// selection started at: bars 5 to 10 selected from bar 5, a shift-click in bar 2 makes
    /// it 2 to 10 (it used to make 2 to 5).
    #[test]
    fn a_shift_click_grows_the_selection_to_the_side_clicked() {
        use gscore_edit::Cursor;
        use gscore_model::{BeatIndex, MeasureIndex, TrackIndex};
        let spot = |measure: usize, beat: usize| BeatSpot {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(beat),
        };
        let cursor = Cursor::start(TrackIndex::new(0));
        let bars = |anchor: usize, focus: usize| Selection::Measures {
            anchor: MeasureIndex::new(anchor),
            focus: MeasureIndex::new(focus),
            track: None,
        };
        let span = |selection: Option<Selection>| match selection {
            Some(Selection::Measures { anchor, focus, .. }) => {
                (anchor.min(focus).get(), anchor.max(focus).get())
            }
            Some(Selection::Beats { anchor, focus, .. }) => (
                anchor.min(focus).measure.get(),
                anchor.max(focus).measure.get(),
            ),
            None => (usize::MAX, usize::MAX),
        };
        // Bars, from a section or the grid: before, after, inside.
        assert_eq!(
            span(shift_click_selection(Some(bars(4, 9)), cursor, spot(1, 2))),
            (1, 9)
        );
        assert_eq!(
            span(shift_click_selection(Some(bars(4, 9)), cursor, spot(11, 0))),
            (4, 11)
        );
        assert_eq!(
            shift_click_selection(Some(bars(4, 9)), cursor, spot(6, 0)),
            None
        );
        // Beats in the cursor's voice: the far end stays.
        let beats = Selection::Beats {
            track: TrackIndex::new(0),
            staff: cursor.staff,
            voice: cursor.voice,
            anchor: spot(4, 0),
            focus: spot(9, 3),
        };
        let grown = shift_click_selection(Some(beats), cursor, spot(1, 0)).unwrap();
        let Selection::Beats { anchor, focus, .. } = grown else {
            panic!("a beat selection stays one");
        };
        assert_eq!((anchor, focus), (spot(9, 3), spot(1, 0)));
        // Nothing selected: from the cursor's beat to the one clicked.
        assert_eq!(
            span(shift_click_selection(None, cursor, spot(3, 1))),
            (0, 3)
        );
    }

    /// The three shapes a shift-press must grow (B3): nothing selected, a bar selection and
    /// a beat selection, with the exact ends kept (not just the span).
    #[test]
    fn a_shift_press_grows_an_empty_a_bar_and_a_beat_selection() {
        use gscore_edit::Cursor;
        use gscore_model::{BeatIndex, MeasureIndex, TrackIndex};
        let spot = |measure: usize, beat: usize| BeatSpot {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(beat),
        };
        let mut cursor = Cursor::start(TrackIndex::new(0));
        cursor.measure = MeasureIndex::new(3);
        cursor.beat = BeatIndex::new(0);

        // Nothing selected: from the cursor's beat to the beat pressed.
        let Some(Selection::Beats {
            anchor,
            focus,
            track,
            staff,
            voice,
        }) = shift_click_selection(None, cursor, spot(6, 2))
        else {
            panic!("an empty selection becomes a beat selection");
        };
        assert_eq!((anchor, focus), (BeatSpot::of(cursor), spot(6, 2)));
        assert_eq!(
            (track, staff, voice),
            (cursor.track, cursor.staff, cursor.voice)
        );

        // A bar selection grows by whole bars and keeps the far end.
        let bars = Selection::Measures {
            anchor: MeasureIndex::new(4),
            focus: MeasureIndex::new(7),
            track: None,
        };
        let Some(Selection::Measures { anchor, focus, .. }) =
            shift_click_selection(Some(bars), cursor, spot(2, 1))
        else {
            panic!("a bar selection stays whole bars");
        };
        assert_eq!((anchor.get(), focus.get()), (7, 2));

        // A beat selection in the cursor's voice grows by beats, far end kept.
        let beats = Selection::Beats {
            track: cursor.track,
            staff: cursor.staff,
            voice: cursor.voice,
            anchor: spot(4, 0),
            focus: spot(9, 3),
        };
        let Some(Selection::Beats { anchor, focus, .. }) =
            shift_click_selection(Some(beats), cursor, spot(1, 1))
        else {
            panic!("a beat selection stays beats");
        };
        assert_eq!((anchor, focus), (spot(9, 3), spot(1, 1)));
    }

    #[test]
    fn playback_turns_the_view_over_instead_of_creeping_a_line_at_a_time() {
        let visible = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let column = |top: f32| Rect::from_min_size(egui::pos2(100.0, top), egui::vec2(4.0, 80.0));
        // Editing: always just make the column visible.
        assert_eq!(
            cursor_scroll(column(300.0), None, visible, false, 30.0),
            Some((column(300.0), None))
        );
        // Playing on a visible line: the view stays.
        assert_eq!(
            cursor_scroll(column(300.0), None, visible, true, 30.0),
            None
        );
        // The playing line runs off the bottom: it goes to the top, headroom above it.
        let (target, align) = cursor_scroll(column(560.0), None, visible, true, 30.0).unwrap();
        assert_eq!(align, Some(egui::Align::TOP));
        assert!((target.top() - 530.0).abs() < 1e-3);
        // Only down: the column is in view across, so the view does not move sideways.
        assert_eq!(target.x_range(), visible.x_range());
        assert!((target.bottom() - column(560.0).bottom()).abs() < 1e-3);
        // A repeat jumps back above the view: the same, that line to the top.
        let (target, align) = cursor_scroll(column(-400.0), None, visible, true, 30.0).unwrap();
        assert!((target.top() + 430.0).abs() < 1e-3);
        assert_eq!(align, Some(egui::Align::TOP));
    }

    #[test]
    fn playback_turns_the_view_over_once_the_next_line_is_not_in_view() {
        let visible = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let column = |top: f32| Rect::from_min_size(egui::pos2(100.0, top), egui::vec2(4.0, 80.0));
        let line = |top: f32| Rect::from_min_size(egui::pos2(40.0, top), egui::vec2(700.0, 80.0));
        // The next line is in view: the view stays.
        assert_eq!(
            cursor_scroll(column(300.0), Some(line(420.0)), visible, true, 30.0),
            None
        );
        // The playing line is the last whole one: the next is cut off at the bottom, so the
        // playing line goes to the top and what follows comes into view.
        let (target, align) =
            cursor_scroll(column(420.0), Some(line(540.0)), visible, true, 30.0).unwrap();
        assert_eq!(align, Some(egui::Align::TOP));
        assert!((target.top() - 390.0).abs() < 1e-3);
        // On the last line there is nothing after it: as before, only once it leaves.
        assert_eq!(
            cursor_scroll(column(500.0), None, visible, true, 30.0),
            None
        );
        // Editing is unchanged: just show the column.
        assert_eq!(
            cursor_scroll(column(420.0), Some(line(540.0)), visible, false, 30.0),
            Some((column(420.0), None))
        );
    }

    #[test]
    fn the_selection_is_hidden_while_playing() {
        let selection = Some(Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(1),
            track: None,
        });
        assert_eq!(shown_selection(selection, false), selection);
        assert_eq!(shown_selection(selection, true), None);
    }

    #[test]
    fn the_horizontal_screen_turns_over_a_screen_at_a_time() {
        let visible = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let column =
            |left: f32| Rect::from_min_size(egui::pos2(left, 100.0), egui::vec2(4.0, 80.0));
        // On screen: the view stays, however far right the column has moved.
        assert_eq!(screen_turn(column(790.0), visible, 50.0), None);
        // Off the right edge: it goes to the left edge, room before it, height kept.
        let (target, align) = screen_turn(column(798.0), visible, 50.0).unwrap();
        assert_eq!(align, Some(egui::Align::Min));
        assert!((target.left() - 748.0).abs() < 1e-3);
        assert!((target.top() - visible.top()).abs() < 1e-3);
        assert!((target.bottom() - visible.bottom()).abs() < 1e-3);
        // A repeat jumps back left of the view: the same.
        let (target, _) = screen_turn(column(-500.0), visible, 50.0).unwrap();
        assert!((target.left() + 550.0).abs() < 1e-3);
    }

    #[test]
    fn side_by_side_pages_keep_the_playing_line_in_view() {
        let visible = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 600.0));
        let page = |left: f32| Rect::from_min_size(egui::pos2(left, 0.0), egui::vec2(700.0, 990.0));
        let column =
            |left: f32, top: f32| Rect::from_min_size(egui::pos2(left, top), egui::vec2(4.0, 80.0));
        // The page is taller than the view: the playing line is shown, not the page's top
        // or bottom wherever the last page left the view.
        let (target, align) = page_scroll(page(1500.0), column(1600.0, 60.0), visible, 30.0)
            .expect("the next page is out of view");
        assert_eq!(align, Some(egui::Align::TOP));
        assert!(
            (target.top() - 30.0).abs() < 1e-3,
            "the line goes to the top"
        );
        assert!(
            (target.left() - 1500.0).abs() < 1e-3,
            "the page's left edge"
        );
        // A line further down the same page, already visible: the view stays.
        assert_eq!(
            page_scroll(page(0.0), column(100.0, 400.0), visible, 30.0),
            None
        );
        // Below the view: turned over, that line to the top.
        let (target, _) = page_scroll(page(0.0), column(100.0, 700.0), visible, 30.0).unwrap();
        assert!((target.top() - 670.0).abs() < 1e-3);
        // A page that fits is shown whole.
        let small = Rect::from_min_size(egui::pos2(1700.0, 0.0), egui::vec2(700.0, 500.0));
        assert_eq!(
            page_scroll(small, column(1800.0, 60.0), visible, 30.0),
            Some((small, None))
        );
    }
    use gscore_model::testing::{self, GUITAR_6};
    use gscore_model::{BeatIndex, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};

    use super::selection_bands;

    /// Two systems with one measure each; measure 0 has beats at 10, 20, 30, 40.
    fn places() -> Places {
        let system = |top: f32| SystemPlace {
            top,
            tab_top: top + 10.0,
            string_spacing: 1.5,
            strings: 6,
            notation_top: Some(0.0),
            shows_tab: true,
        };
        let measure = |index: usize, system: usize| MeasurePlace {
            measure: MeasureIndex::new(index),
            system,
            left: 5.0,
            right: 45.0,
            content: 10.0,
            beats: (0..4)
                .map(|beat| BeatPlace {
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(beat),
                    x: 10.0 * (beat as f32 + 1.0),
                    reach: gscore_layout::Reach::default(),
                })
                .collect(),
            in_rest_run: false,
            bottom_line: None,
        };
        Places {
            staff: StaffIndex::new(0),
            systems: vec![system(0.0), system(30.0)],
            measures: vec![measure(0, 0), measure(1, 1)],
        }
    }

    fn beats(from: (usize, usize), to: (usize, usize)) -> Selection {
        let spot = |(measure, beat): (usize, usize)| BeatSpot {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(beat),
        };
        Selection::Beats {
            staff: StaffIndex::new(0),
            track: TrackIndex::new(0),
            voice: VoiceIndex::new(0),
            anchor: spot(from),
            focus: spot(to),
        }
    }

    #[test]
    fn a_voice_selected_in_a_whole_bar_covers_the_bar_where_voices_are_told_apart() {
        let song = testing::song(&[GUITAR_6], 2).unwrap();
        let places = places();
        let bar = places.measure(MeasureIndex::new(0)).unwrap();
        let end = bar.beats.iter().map(|beat| beat.beat.get()).max().unwrap();
        let covers = |to: usize, voices: bool| {
            let selection = beats((0, 0), (0, to));
            let bands = selection_bands(&places, &song, selection, TrackIndex::new(0), voices);
            let band = bands[0];
            (band.origin.x - bar.left).abs() < 1e-4
                && (band.origin.x + band.width - bar.right).abs() < 1e-4
        };
        assert!(covers(end, true));
        assert!(!covers(end, false), "one voice: from note to note, as ever");
        assert!(!covers(end - 1, true), "not every beat");
    }

    #[test]
    fn selected_beats_make_one_solid_band_per_system() {
        let song = testing::song(&[GUITAR_6], 2).unwrap();
        let bands = selection_bands(
            &places(),
            &song,
            beats((0, 1), (0, 3)),
            TrackIndex::new(0),
            false,
        );
        assert_eq!(bands.len(), 1, "no gaps between the columns");
        let band = bands[0];
        // From the left edge of beat 2's column to the right edge of beat 4's.
        assert!((band.origin.x - 19.1).abs() < 1e-4, "{band:?}");
        assert!((band.origin.x + band.width - 40.9).abs() < 1e-4, "{band:?}");

        // Over a line break: one band on each system.
        let bands = selection_bands(
            &places(),
            &song,
            beats((1, 1), (0, 2)),
            TrackIndex::new(0),
            false,
        );
        assert_eq!(bands.len(), 2);
        assert!(bands[0].origin.y < bands[1].origin.y);

        // Another track's selection is not drawn on this page.
        let bands = selection_bands(
            &places(),
            &song,
            beats((0, 0), (0, 1)),
            TrackIndex::new(1),
            false,
        );
        assert!(bands.is_empty());
    }

    #[test]
    fn the_line_below_and_above_is_the_beat_at_the_same_place() {
        use super::line_spot;
        let spot = |measure: usize, beat: usize| BeatSpot {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(beat),
        };
        let voice = VoiceIndex::new(0);
        // Beat 3 of the first line (x 30) goes to beat 3 of the second line, and back.
        assert_eq!(
            line_spot(&places(), spot(0, 2), voice, true),
            Some(spot(1, 2))
        );
        assert_eq!(
            line_spot(&places(), spot(1, 2), voice, false),
            Some(spot(0, 2))
        );
        // No line above the first or below the last.
        assert_eq!(line_spot(&places(), spot(0, 1), voice, false), None);
        assert_eq!(line_spot(&places(), spot(1, 1), voice, true), None);
        // A line whose bar has no beats in the voice: its start.
        let mut empty = places();
        empty.measures[1].beats.clear();
        assert_eq!(line_spot(&empty, spot(0, 3), voice, true), Some(spot(1, 0)));
    }

    /// Three measures on one system; measure 1 has no beats (an empty bar).
    fn places_in_a_line() -> Places {
        let system = SystemPlace {
            top: 0.0,
            tab_top: 10.0,
            string_spacing: 1.5,
            strings: 6,
            notation_top: Some(0.0),
            shows_tab: true,
        };
        let measure = |index: usize| MeasurePlace {
            measure: MeasureIndex::new(index),
            system: 0,
            left: index as f32 * 50.0 + 5.0,
            right: index as f32 * 50.0 + 45.0,
            content: index as f32 * 50.0 + 10.0,
            beats: if index == 1 {
                Vec::new()
            } else {
                (0..4)
                    .map(|beat| BeatPlace {
                        voice: VoiceIndex::new(0),
                        beat: BeatIndex::new(beat),
                        x: index as f32 * 50.0 + 10.0 * (beat as f32 + 1.0),
                        reach: gscore_layout::Reach::default(),
                    })
                    .collect()
            },
            in_rest_run: false,
            bottom_line: None,
        };
        Places {
            staff: StaffIndex::new(0),
            systems: vec![system],
            measures: vec![measure(0), measure(1), measure(2)],
        }
    }

    #[test]
    fn a_selection_covers_an_empty_measure_inside_it() {
        let song = testing::song(&[GUITAR_6], 3).unwrap();
        let bands = selection_bands(
            &places_in_a_line(),
            &song,
            beats((0, 1), (2, 1)),
            TrackIndex::new(0),
            false,
        );
        assert_eq!(bands.len(), 1, "one band from the first to the last beat");
        let band = bands[0];
        assert!((band.origin.x - 19.1).abs() < 1e-4, "{band:?}");
        assert!(
            (band.origin.x + band.width - 120.9).abs() < 1e-4,
            "{band:?}"
        );
    }

    #[test]
    fn a_selection_ending_in_an_empty_measure_covers_the_whole_bar() {
        let song = testing::song(&[GUITAR_6], 3).unwrap();
        let bands = selection_bands(
            &places_in_a_line(),
            &song,
            beats((0, 2), (1, 0)),
            TrackIndex::new(0),
            false,
        );
        assert_eq!(bands.len(), 1);
        let band = bands[0];
        assert!((band.origin.x - 29.1).abs() < 1e-4, "{band:?}");
        assert!((band.origin.x + band.width - 95.0).abs() < 1e-4, "{band:?}");
    }

    #[test]
    fn selected_measures_cover_the_whole_measure() {
        let song = testing::song(&[GUITAR_6], 2).unwrap();
        let selection = Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(0),
            track: None,
        };
        let bands = selection_bands(&places(), &song, selection, TrackIndex::new(0), false);
        assert_eq!(bands.len(), 1);
        assert!((bands[0].origin.x - 5.0).abs() < 1e-4);
        assert!((bands[0].width - 40.0).abs() < 1e-4);
    }
}
