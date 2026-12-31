//! The score views dialog: builds the song's named views of the score (which tracks, in
//! what order, with which staves, and whether empty staves are left out), and Guitar Pro's
//! own one, "All tracks", whose switches are the eyes of Guitar Pro's track list.
//!
//! Beside a view's tracks it shows its layout (see [`super::layout_arranger`]): all tracks
//! have that of the song, the score views take it over but for what they have of their own, and
//! every single track has one by itself.
//!
//! Every change is one undoable edit and shows in the score at once: choosing a view in
//! the list also shows it.

use egui::{Color32, Margin, RichText, Sense, vec2};
use gscore_edit::Command;
use gscore_io::FileFormat;
use gscore_layout::ArrangedLine;
use gscore_model::{
    InstrumentSymbol, LineBase, LineScope, MeasureIndex, ScoreView, Song, TrackIndex, TrackStaves,
    ViewTrack,
};

use super::GuitarScoreApp;
use super::grid::color32;
use super::icons::{self, Icon};
use super::instrument;
use super::layout_arranger::{LineTable, Opened, base_name};
use super::score_view::ScoreTracks;
use super::style;
use super::tab::Tab;
use super::table;
use super::tiles;
use super::track_panel::look::{self, StaffChoice};

/// The room for the window's contents: low, so that the score behind stays in sight.
const SIZE: egui::Vec2 = vec2(972.0, 390.0);
const MIN_SIZE: egui::Vec2 = vec2(620.0, 260.0);
/// The room kept below the window.
const BELOW: f32 = 40.0;
/// Less room than this above the window is not enough for a line of the score.
const LEAST_ABOVE: f32 = 80.0;
/// The width of the list of views.
const LIST_WIDTH: f32 = 240.0;
/// The room of a button in a view's row.
const VIEW_BUTTON: f32 = 26.0;
/// The least width of a track's name in its row, and the widths of the columns after it: its
/// staves and the buttons that move it.
const NAME_WIDTH: f32 = 150.0;
const COLUMNS: [f32; 3] = [170.0, 32.0, 32.0];

/// The open dialog.
#[derive(Debug, Default)]
pub(super) struct ScoreViewsDialog {
    /// Where the window is; `None` until it is centered on its first frame.
    pos: Option<egui::Pos2>,
    /// Whether it opens in the middle of the screen instead of at its bottom.
    centered: bool,
    /// Where it was drawn last: the score shows a line above it.
    drawn: Option<egui::Rect>,
    /// The entry being edited.
    selected: Entry,
    /// What the score showed last: choosing another view elsewhere chooses it here too.
    seen: Option<Entry>,
    page: Page,
    /// The entry last shown as chosen; another one is scrolled into sight.
    listed: Option<Entry>,
    /// What is opened in the layout's table.
    opened: Opened,
    /// The name as typed, and the view it belongs to.
    name: String,
    name_of: Option<usize>,
    /// Why the last change could not be made.
    error: Option<String>,
    /// A view was just added: its name is selected, to be typed over.
    name_it: bool,
}

/// What is shown about an entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Layout,
    Tracks,
}

/// An entry of the list: Guitar Pro's view of all tracks, one of the song's views, or a track
/// alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Entry {
    #[default]
    All,
    View(usize),
    Track(usize),
}

impl Entry {
    /// The entry of what `tab` shows.
    fn of(tab: &Tab) -> Self {
        match tab.score {
            ScoreTracks::Cursor => Entry::Track(tab.track),
            ScoreTracks::All => Entry::All,
            ScoreTracks::View(index) => Entry::View(index),
        }
    }

    fn lines(self) -> LineScope {
        match self {
            Entry::All => LineScope::Song,
            Entry::View(index) => LineScope::View(index),
            Entry::Track(track) => LineScope::Track(TrackIndex::new(track)),
        }
    }

    /// Whether its tracks can be chosen.
    fn has_tracks(self) -> bool {
        matches!(self, Entry::All | Entry::View(_))
    }

    fn name(self, song: &Song) -> String {
        match self {
            Entry::All => "All tracks".to_owned(),
            Entry::View(index) => ScoreTracks::View(index).label(song),
            Entry::Track(track) => track_name(song, track),
        }
    }
}

/// The Song tab's View Layout group: the layout of the view the score shows.
pub(super) struct PanelLayout {
    entry: Entry,
    /// The track that shows as "One track".
    track: usize,
    pages: Vec<(MeasureIndex, Vec<TrackIndex>)>,
    on_pages: bool,
    /// What was done in it.
    edits: Vec<Edit>,
    /// Whether the window was asked for.
    open: bool,
}

/// What the group keeps between frames: what is opened in its table, and for which view.
#[derive(Debug, Default)]
pub(super) struct PanelOpened {
    entry: Entry,
    opened: Opened,
}

/// The rows of the group's table that show at once.
const PANEL_ROWS: usize = 7;

impl PanelLayout {
    /// For what `tab` shows; `on_pages`: as pages, which have lines to arrange.
    pub(super) fn of(tab: &Tab, on_pages: bool) -> Self {
        PanelLayout {
            entry: Entry::of(tab),
            track: tab.track,
            pages: page_breaks(tab.document.song(), &tab.shown_tracks()),
            on_pages,
            edits: Vec::new(),
            open: false,
        }
    }

    /// Which view the layout is of, and the others to go to; the score shows the one chosen.
    fn view_list(&mut self, ui: &mut egui::Ui, song: &Song) {
        let text = |entry: Entry| match entry {
            Entry::Track(track) => format!("One track: {}", track_name(song, track)),
            _ => entry.name(song),
        };
        let views = (0..song.score_views().len()).map(Entry::View);
        ui.horizontal(|ui| {
            ui.label(RichText::new("View").weak());
            let list = egui::ComboBox::from_id_salt("song_view")
                .selected_text(text(self.entry))
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    let entries = [Entry::Track(self.track), Entry::All].into_iter();
                    for entry in entries.chain(views) {
                        let on = entry == self.entry;
                        if ui.selectable_label(on, text(entry)).clicked() && !on {
                            self.edits.push(Edit::Select(entry));
                        }
                    }
                });
            ui.ctx().accesskit_node_builder(list.response.id, |node| {
                node.set_label("View of the layout");
            });
            list.response
                .on_hover_text("The score shows the view chosen, and the changes below are for it");
        });
    }

    /// Draws it.
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        song: &Song,
        lines: &[ArrangedLine],
        crowded: &[gscore_layout::CrowdedBars],
        kept: &mut PanelOpened,
    ) {
        if kept.entry != self.entry {
            *kept = PanelOpened {
                entry: self.entry,
                opened: Opened::default(),
            };
        }
        self.view_list(ui, song);
        let hint = "Each view has a layout of its own.";
        ui.label(RichText::new(hint).small().weak());
        let table = LineTable {
            song,
            scope: self.entry.lines(),
            crowded: if self.on_pages { crowded } else { &[] },
            lines,
            pages: &self.pages,
            narrow: true,
        };
        let answer = table.show(ui, PANEL_ROWS, &mut kept.opened);
        self.edits.extend(answer.command.map(Edit::Layout));
        self.edits.extend(answer.go_to.map(Edit::GoTo));
        self.open |= answer.crowded;
        if !self.on_pages {
            let show = ui.link(RichText::new("Show the score as pages").small());
            let tip = "The score is shown for the screen, which has no lines to arrange";
            if show.on_hover_text(tip).clicked() {
                self.edits.push(Edit::ShowPages);
            }
        }
        let button = egui::Button::new("Views and layouts\u{2026}");
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        let tip = "Open the layout manager: all views, their tracks and their layouts";
        self.open |= ui.add_sized(size, button).on_hover_text(tip).clicked();
    }
}

/// One track's row.
struct Row {
    track: usize,
    name: String,
    /// The name as its row shows it.
    shown: String,
    color: Color32,
    symbol: InstrumentSymbol,
    percussion: bool,
    /// Whether notation can be written from its strings.
    has_pitches: bool,
    /// On a grand staff.
    grand: bool,
    /// In the entry (for all tracks: shown in Guitar Pro's multitrack view).
    on: bool,
    /// The staves it shows there.
    staves: TrackStaves,
}

/// What the user did this frame.
enum Edit {
    Select(Entry),
    Page(Page),
    /// A rule of the lines.
    Layout(Command),
    /// Shows a bar in the score.
    GoTo(MeasureIndex),
    /// Give the section (and the bar after its last one) as many bars per line as fit.
    Fit(MeasureIndex, usize),
    /// The score as pages, whose lines can be arranged.
    ShowPages,
    New,
    /// Copies the score view with this number.
    Duplicate(usize),
    /// Deletes the score view with this number.
    Delete(usize),
    Rename(String),
    Toggle(usize, bool),
    Staves(usize, TrackStaves),
    Move(usize, isize),
    HideEmpty(bool),
}

impl GuitarScoreApp {
    /// Opens (or focuses) the window on the layout of the view the score shows.
    pub fn open_score_views(&mut self) {
        let shown = self.tabs.get(self.active).map(Entry::of);
        let dialog = self
            .score_views
            .get_or_insert_with(ScoreViewsDialog::default);
        dialog.selected = shown.unwrap_or_default();
        dialog.opened = Opened::default();
        dialog.page = Page::Layout;
        dialog.seen = None;
        dialog.name_of = None;
    }

    /// Opens it in the middle of the screen (from the Song tab, which shows the layout itself).
    pub(super) fn open_score_views_centered(&mut self) {
        self.open_score_views();
        if let Some(dialog) = &mut self.score_views {
            dialog.pos = None;
            dialog.centered = true;
        }
    }

    /// Makes the changes of the Song tab's View Layout group.
    pub(super) fn apply_panel_layout(&mut self, layout: PanelLayout) {
        if layout.open {
            self.open_score_views_centered();
        }
        let mut dialog = ScoreViewsDialog {
            selected: layout.entry,
            ..ScoreViewsDialog::default()
        };
        for edit in layout.edits {
            self.apply_view_edit(&mut dialog, edit);
        }
        if let Some(error) = dialog.error {
            self.notice = Some(error);
        }
    }

    /// Opens it at the section that starts at `measure`: its row is in the table and in sight.
    pub(super) fn open_section_layout(&mut self, measure: MeasureIndex) {
        self.open_score_views();
        if let Some(dialog) = &mut self.score_views {
            dialog.opened.show_section(measure);
        }
    }

    /// Opens it on `track` alone, which the score then shows.
    pub(super) fn open_track_layout(&mut self, track: usize) {
        self.choose_score_tracks(ScoreTracks::Cursor);
        self.toggle_track_shown(track);
        self.open_score_views();
    }

    /// The score views dialog, if it is open.
    pub(super) fn show_score_views(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.score_views.take() else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let views = song.score_views();
        let shown = Entry::of(tab);
        if dialog.seen.replace(shown).is_some_and(|seen| seen != shown) {
            if dialog.selected != shown {
                dialog.opened = Opened::default();
            }
            dialog.selected = shown;
            dialog.name_of = None;
        }
        // A view or track removed meanwhile (an undo): back to all tracks.
        let gone = match dialog.selected {
            Entry::View(index) => index >= views.len(),
            Entry::Track(track) => track >= song.track_count(),
            Entry::All => false,
        };
        if gone {
            dialog.selected = Entry::All;
        }
        if let Entry::View(index) = dialog.selected
            && dialog.name_of != Some(index)
            && let Some(view) = views.get(index)
        {
            dialog.name.clone_from(&view.name);
            dialog.name_of = Some(index);
        }
        let rows = rows(song, dialog.selected);
        let hide_empty = match dialog.selected {
            Entry::All | Entry::Track(_) => self.view.hide_empty_staves,
            Entry::View(index) => views.get(index).is_some_and(|view| view.hide_empty_staves),
        };
        let on_pages = self.view.score_view.on_pages();
        let pages = if dialog.selected == shown {
            page_breaks(song, &tab.shown_tracks())
        } else {
            Vec::new()
        };
        let lines = LineTable {
            pages: &pages,
            song,
            scope: dialog.selected.lines(),
            crowded: if on_pages { &tab.crowded } else { &[] },
            lines: if dialog.selected == shown {
                &tab.lines
            } else {
                &[]
            },
            narrow: false,
        };
        let file_lines = (dialog.selected == shown && differ(song, lines.scope, lines.lines))
            .then(|| source(tab.document.format()));
        // At the bottom, so that the lines it changes stay in sight.
        let screen = ctx.content_rect();
        let size = SIZE.min(screen.size() - vec2(48.0, 100.0));
        let pos = *dialog.pos.get_or_insert_with(|| {
            let centered = style::centered_window_pos(ctx, size);
            if dialog.centered {
                return centered;
            }
            let low = screen.bottom() - size.y - BELOW;
            egui::pos2(centered.x, low.max(screen.top() + 40.0))
        });
        let title = format!("Views and layouts: {}", dialog.selected.name(song));
        let mut edits: Vec<Edit> = Vec::new();
        let mut close = false;
        let window = egui::Window::new("Views and layouts")
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .default_size(size)
            .min_size(MIN_SIZE.min(size))
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, &title, &mut dialog.pos) {
                    close = true;
                }
                let popup = egui::Popup::is_any_open(ctx);
                let escape = style::dialog_body(ui, Margin::symmetric(14, 10), |ui| {
                    let room = ui.available_size();
                    ui.horizontal_top(|ui| {
                        ui.set_min_height(room.y);
                        ui.vertical(|ui| {
                            ui.set_width(LIST_WIDTH);
                            let new =
                                dialog.listed.replace(dialog.selected) != Some(dialog.selected);
                            view_list(ui, song, &views, dialog.selected, new, &mut edits);
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            let page = page_choice(ui, &dialog, &mut edits);
                            if page == Page::Tracks {
                                entry_editor(ui, &mut dialog, &rows, hide_empty, &mut edits);
                            } else {
                                layout_editor(
                                    ui,
                                    &lines,
                                    file_lines,
                                    on_pages,
                                    &mut dialog.opened,
                                    &mut edits,
                                );
                            }
                            if let Some(error) = &dialog.error {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                        });
                    });
                });
                // Escape in an open list closes the list only.
                close |= escape && !popup;
            });
        // Made larger at its top or left edge, its corner is elsewhere.
        dialog.drawn = window.as_ref().map(|window| window.response.rect);
        if let Some(window) = window
            && dialog.pos == Some(pos)
        {
            dialog.pos = Some(window.response.rect.min);
        }
        if close {
            return;
        }
        for edit in edits {
            self.apply_view_edit(&mut dialog, edit);
        }
        self.score_views = Some(dialog);
    }

    /// Tells in the bell, once, that a song another program saved has lines of its own that
    /// nobody has taken over and that are not those shown.
    pub(super) fn tell_file_lines(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if !tab.foreign_lines || tab.lines.is_empty() {
            return;
        }
        tab.foreign_lines = false;
        let song = tab.document.song();
        if every_scope(song).any(|scope| song.line_rules(scope).is_some())
            || !differ(song, Entry::of(tab).lines(), &tab.lines)
        {
            return;
        }
        let name = crate::tasks::file_label(tab.document.path());
        let text = format!(
            "{name} has a line layout {}. It can be taken over in Views and layouts.",
            source(tab.document.format())
        );
        let action = super::messages::MessageAction::ShowLayout(tab.id);
        self.inform_with(text, action);
    }

    /// Makes one change of the dialog.
    fn apply_view_edit(&mut self, dialog: &mut ScoreViewsDialog, edit: Edit) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.document.song();
        let views = song.score_views();
        let current = match dialog.selected {
            Entry::View(index) => views.get(index).cloned().map(|view| (index, view)),
            Entry::All | Entry::Track(_) => None,
        };
        let command = match edit {
            Edit::Select(entry) => {
                dialog.selected = entry;
                dialog.opened = Opened::default();
                dialog.error = None;
                match entry {
                    Entry::All => self.choose_score_tracks(ScoreTracks::All),
                    Entry::View(index) => self.choose_score_tracks(ScoreTracks::View(index)),
                    Entry::Track(track) => {
                        self.choose_score_tracks(ScoreTracks::Cursor);
                        self.toggle_track_shown(track);
                    }
                }
                return;
            }
            Edit::Page(page) => {
                dialog.page = page;
                return;
            }
            Edit::Layout(command) => {
                // The lines before it may move the section shown: it stays in sight.
                let shown = tab.document.editor().cursor().measure;
                let keep = matches!(
                    &command,
                    Command::SetSectionLineRules { measure, .. } if *measure == shown
                );
                if self.run_view_command(dialog, command)
                    && keep
                    && let Some(tab) = self.tabs.get_mut(self.active)
                {
                    tab.line_to_top = true;
                }
                return;
            }
            Edit::Fit(section, end) => {
                let Ok(fonts) = &self.fonts else {
                    return;
                };
                let scope = dialog.selected.lines();
                let rules = tab.document.fitting_rules(scope, section, end, fonts);
                let command = Command::SetSectionLineRules {
                    scope,
                    measure: section,
                    rules,
                };
                if self.run_view_command(dialog, command) {
                    self.apply_view_edit(dialog, Edit::GoTo(section));
                }
                return;
            }
            Edit::GoTo(bar) => {
                let track = tab.track;
                self.move_cursor_to(track, bar.get());
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.line_to_top = true;
                }
                return;
            }
            Edit::ShowPages => {
                self.view.score_view = crate::state::ScoreView::PageVertical;
                return;
            }
            Edit::New | Edit::Duplicate(_) => {
                let copied = match edit {
                    Edit::Duplicate(index) => views.get(index),
                    _ => None,
                };
                let view = match copied {
                    Some(view) => ScoreView {
                        name: unique_name(&views, &format!("{} copy", view.name)),
                        ..view.clone()
                    },
                    // A new view starts as what the score shows now.
                    None => {
                        let shown = tab.shown_score(false);
                        ScoreView {
                            name: unique_name(&views, "View"),
                            tracks: shown
                                .tracks
                                .iter()
                                .map(|&track| {
                                    let at = TrackIndex::new(track);
                                    let staves = shown
                                        .staves
                                        .iter()
                                        .find(|(index, _)| *index == at)
                                        .map_or_else(
                                            || {
                                                song.track(at)
                                                    .map(|t| t.staves())
                                                    .unwrap_or_default()
                                            },
                                            |(_, staves)| *staves,
                                        );
                                    ViewTrack { track: at, staves }
                                })
                                .collect(),
                            hide_empty_staves: shown
                                .hide_empty_staves
                                .unwrap_or(self.view.hide_empty_staves),
                        }
                    }
                };
                let index = views.len();
                let command = match edit {
                    Edit::Duplicate(of) => duplicate(song, of, index, view),
                    _ => set_view(index, view),
                };
                if self.run_view_command(dialog, command) {
                    dialog.selected = Entry::View(index);
                    dialog.page = Page::Tracks;
                    dialog.name_of = None;
                    dialog.name_it = true;
                    self.choose_score_tracks(ScoreTracks::View(index));
                }
                return;
            }
            Edit::Delete(index) => {
                if self.run_view_command(dialog, Command::DeleteScoreView { view: index }) {
                    // Those after it move up.
                    let left = |shown: usize| match shown.cmp(&index) {
                        std::cmp::Ordering::Less => Some(shown),
                        std::cmp::Ordering::Equal => None,
                        std::cmp::Ordering::Greater => Some(shown.saturating_sub(1)),
                    };
                    if let Entry::View(shown) = dialog.selected {
                        dialog.selected = left(shown).map_or(Entry::All, Entry::View);
                    }
                    dialog.name_of = None;
                    if let Some(tab) = self.tabs.get_mut(self.active)
                        && let ScoreTracks::View(shown) = tab.score
                    {
                        tab.score = left(shown).map_or(ScoreTracks::All, ScoreTracks::View);
                    }
                }
                return;
            }
            Edit::HideEmpty(on) => match current {
                None => {
                    self.view.hide_empty_staves = on;
                    return;
                }
                Some((index, view)) => set_view(
                    index,
                    ScoreView {
                        hide_empty_staves: on,
                        ..view
                    },
                ),
            },
            Edit::Rename(name) => match current {
                Some((index, view)) if name.trim() != view.name => {
                    set_view(index, ScoreView { name, ..view })
                }
                _ => return,
            },
            Edit::Toggle(track, on) => match current {
                None => Command::SetTrackVisible {
                    track: TrackIndex::new(track),
                    visible: on,
                },
                Some((index, view)) => set_view(index, with_track(song, view, track, on)),
            },
            Edit::Staves(track, staves) => match current {
                None => Command::SetTrackStaves {
                    track: TrackIndex::new(track),
                    staves,
                },
                Some((index, mut view)) => {
                    for entry in &mut view.tracks {
                        if entry.track.get() == track {
                            entry.staves = staves;
                        }
                    }
                    set_view(index, view)
                }
            },
            Edit::Move(track, step) => {
                let Some((index, mut view)) = current else {
                    return;
                };
                let Some(from) = view.tracks.iter().position(|e| e.track.get() == track) else {
                    return;
                };
                let Some(to) = from
                    .checked_add_signed(step)
                    .filter(|&to| to < view.tracks.len())
                else {
                    return;
                };
                view.tracks.swap(from, to);
                set_view(index, view)
            }
        };
        let _ = self.run_view_command(dialog, command);
    }

    /// Runs `command`, keeping why it failed for the dialog to show.
    fn run_view_command(&mut self, dialog: &mut ScoreViewsDialog, command: Command) -> bool {
        match self.run_command_from_window(command) {
            Ok(()) => {
                dialog.error = None;
                true
            }
            Err(error) => {
                dialog.error = Some(error);
                false
            }
        }
    }
}

impl GuitarScoreApp {
    /// The part of `view`, where the score is seen, that is above the window lying over its
    /// lower end; all of it without one.
    pub(super) fn above_score_views(&self, view: egui::Rect) -> egui::Rect {
        let window = self.score_views.as_ref().and_then(|dialog| dialog.drawn);
        match window {
            Some(window)
                if window.intersects(view)
                    && window.bottom() >= view.center().y
                    && window.top() - view.top() >= LEAST_ABOVE =>
            {
                view.with_max_y(window.top())
            }
            _ => view,
        }
    }

    /// The song grid's eye on `track`: shows it in the score's current view or leaves it
    /// out. With all tracks it is Guitar Pro's eye (saved in the file); in a score view it
    /// adds or removes the track; with one track it shows that track.
    pub(super) fn toggle_track_shown(&mut self, track: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let song = tab.document.song();
        let at = TrackIndex::new(track);
        let command = match tab.score {
            ScoreTracks::Cursor => {
                let from = tab.document.editor().cursor();
                let to = super::score_view::cursor_in_track(song, from, track, true);
                tab.track = track;
                tab.document.editor_mut().set_cursor(to);
                return;
            }
            ScoreTracks::All => Command::SetTrackVisible {
                track: at,
                visible: !song.track(at).is_some_and(|view| view.is_visible()),
            },
            ScoreTracks::View(index) => {
                let Some(view) = song.score_views().into_iter().nth(index) else {
                    return;
                };
                let on = !view.tracks.iter().any(|entry| entry.track == at);
                set_view(index, with_track(song, view, track, on))
            }
        };
        if let Err(error) = self.run_command_from_window(command) {
            self.notice = Some(format!("The track's eye could not change: {error}"));
        }
    }
}

/// `view` with `track` in it (`on`, in its song place among the view's tracks, with its
/// own staves) or left out.
fn with_track(song: &Song, mut view: ScoreView, track: usize, on: bool) -> ScoreView {
    let at = TrackIndex::new(track);
    if on {
        if view.tracks.iter().any(|entry| entry.track == at) {
            return view;
        }
        let staves = song.track(at).map(|t| t.staves()).unwrap_or_default();
        let place = view
            .tracks
            .iter()
            .position(|entry| entry.track > at)
            .unwrap_or(view.tracks.len());
        view.tracks.insert(place, ViewTrack { track: at, staves });
    } else {
        view.tracks.retain(|entry| entry.track != at);
    }
    view
}

/// The command that sets view `index` to `view`.
fn set_view(index: usize, view: ScoreView) -> Command {
    Command::SetScoreView {
        view: index,
        name: view.name,
        tracks: view.tracks,
        hide_empty_staves: view.hide_empty_staves,
    }
}

/// `base`, or `base 2`, `base 3`, ...: the first no view has.
fn unique_name(views: &[ScoreView], base: &str) -> String {
    let taken = |name: &str| {
        views
            .iter()
            .any(|view| view.name.eq_ignore_ascii_case(name))
    };
    if !taken(base) && base != "View" {
        return base.to_owned();
    }
    (1_usize..)
        .map(|number| format!("{base} {number}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| base.to_owned())
}

/// A track's name without its number, where its color and instrument tell it apart.
fn plain_name(song: &Song, track: usize) -> String {
    let view = song.track(TrackIndex::new(track));
    match view.as_ref().map(|view| view.name().trim()) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => track_name(song, track),
    }
}

/// A track's number and name.
fn track_name(song: &Song, track: usize) -> String {
    let number = track.saturating_add(1);
    let view = song.track(TrackIndex::new(track));
    match view.as_ref().map(|view| view.name().trim()) {
        Some(name) if !name.is_empty() => format!("{number}. {name}"),
        _ => format!("Track {number}"),
    }
}

/// The rows for `entry`: a view's tracks in its order, then the others in song order; for
/// all tracks, every track in song order.
fn rows(song: &Song, entry: Entry) -> Vec<Row> {
    let row = |track: usize, on: bool, staves: Option<TrackStaves>| -> Option<Row> {
        let at = TrackIndex::new(track);
        let view = song.track(at)?;
        Some(Row {
            track,
            name: track_name(song, track),
            shown: plain_name(song, track),
            color: color32(view.color()),
            percussion: view.is_percussion(),
            has_pitches: view.note_tuning().ok().flatten().is_some(),
            grand: view.staff_count() > 1,
            symbol: instrument::derived(&view, song.track_sound(at)),
            on,
            staves: staves.unwrap_or_else(|| view.staves()),
        })
    };
    match entry {
        Entry::Track(_) => Vec::new(),
        Entry::All => song
            .tracks()
            .filter_map(|track| row(track.index().get(), track.is_visible(), None))
            .collect(),
        Entry::View(index) => {
            let view = song.score_views().into_iter().nth(index);
            let tracks = view.map(|view| view.tracks).unwrap_or_default();
            let mut rows: Vec<Row> = tracks
                .iter()
                .filter_map(|entry| row(entry.track.get(), true, Some(entry.staves)))
                .collect();
            rows.extend(
                (0..song.track_count())
                    .filter(|&track| !tracks.iter().any(|entry| entry.track.get() == track))
                    .filter_map(|track| row(track, false, None)),
            );
            rows
        }
    }
}

/// The list of views, the custom ones last. Their rows can copy and delete them, and the last
/// row adds one.
fn view_list(
    ui: &mut egui::Ui,
    song: &Song,
    views: &[ScoreView],
    selected: Entry,
    newly_chosen: bool,
    edits: &mut Vec<Edit>,
) {
    let size = vec2(ui.available_width(), table::row_height(ui));
    let (header, _) = ui.allocate_exact_size(size, Sense::hover());
    table::titles(ui, &[(header.shrink2(vec2(9.0, 0.0)), "Views")]);
    let row = |ui: &mut egui::Ui, entry: Entry, name: &str, hint: &str| {
        let scope = entry.lines();
        let own = song.has_own_lines(scope);
        // A track is known by its color and its instrument, as everywhere.
        let track = match entry {
            Entry::Track(track) => song.track(TrackIndex::new(track)),
            Entry::All | Entry::View(_) => None,
        };
        let swatch = track.as_ref().map(|track| color32(track.color()));
        let symbol = track
            .as_ref()
            .map(|track| instrument::derived(track, song.track_sound(track.index())));
        let accessible = entry.name(song);
        let based_on = song.line_bases(scope).first().map(|&base| {
            let name = base_name(views, base);
            // The track's own name comes first.
            match name.char_indices().nth(16) {
                Some((end, _)) => format!("as {}…", name.get(..end).unwrap_or_default()),
                None => format!("as {name}"),
            }
        });
        // What is not usual for a track; a score view has always been set up by hand.
        let detail = if !matches!(entry, Entry::Track(_)) {
            None
        } else if own {
            Some("own layout")
        } else {
            based_on.as_deref()
        };
        let is_view = matches!(entry, Entry::View(_));
        let buttons = f32::from(u8::from(own)) + if is_view { 2.0 } else { 0.0 };
        let row = table::Row {
            label: name,
            detail,
            swatch,
            symbol,
            selected: selected == entry,
            draggable: false,
            accessible: &accessible,
            hint,
            reserve_right: VIEW_BUTTON * buttons,
            check: None,
        };
        let (rect, click) = table::row(ui, &row);
        if newly_chosen && selected == entry {
            ui.scroll_to_rect(rect, None);
        }
        let edit = click.clicked().then_some(Edit::Select(entry));
        // As the trash can of the layout's rows.
        let mut right = rect.right() - 4.0;
        let mut button = |icon: Icon, name: &str, tip: &str| {
            let center = egui::pos2(right - VIEW_BUTTON / 2.0, rect.center().y);
            right -= VIEW_BUTTON;
            let place = egui::Rect::from_center_size(center, icons::BUTTON);
            let shown = |ui: &mut egui::Ui| icons::toolbar_button(ui, icon, name, tip);
            ui.put(place, shown).clicked()
        };
        if let Entry::View(index) = entry {
            if button(Icon::Delete, &format!("Delete {name}"), "Delete this view") {
                return Some(Edit::Delete(index));
            }
            let duplicate = format!("Duplicate {name}");
            if button(Icon::Copy, &duplicate, "Duplicate this view") {
                return Some(Edit::Duplicate(index));
            }
        }
        // Only where something is set.
        if own {
            let after = match song.line_bases(scope).first() {
                Some(&base) => format!("is that of {}", base_name(views, base)),
                None => "is automatic".to_owned(),
            };
            let tip = format!(
                "Reset the layout: takes out all that is set for it, also for sections and lines \
                 by hand, and the layout {after} again. Page breaks stay"
            );
            if button(
                Icon::Revert,
                &format!("Reset the layout of {accessible}"),
                &tip,
            ) {
                // What it is based on stays.
                let rules = None;
                return Some(Edit::Layout(Command::SetLineRules { scope, rules }));
            }
        }
        edit
    };
    let visible = rows_in(ui, table::row_height(ui) + 8.0);
    let mut chosen = Vec::new();
    let views_rows = |ui: &mut egui::Ui| {
        let all = "Every track Guitar Pro shows together. New score views are based on its layout";
        chosen.extend(row(ui, Entry::All, "All tracks", all));
        let title = |ui: &mut egui::Ui, title: &str| {
            let size = vec2(ui.available_width(), table::row_height(ui));
            let (header, _) = ui.allocate_exact_size(size, Sense::hover());
            let cell = header.shrink2(vec2(7.0, 0.0)).translate(vec2(0.0, 2.0));
            table::titles(ui, &[(cell, title)]);
        };
        title(ui, "Single tracks");
        for track in 0..song.track_count() {
            let name = plain_name(song, track);
            chosen.extend(row(ui, Entry::Track(track), &name, "This track alone"));
        }
        if !views.is_empty() {
            title(ui, "Custom views");
        }
        for (index, view) in views.iter().enumerate() {
            let hint = "A score view of this song";
            chosen.extend(row(ui, Entry::View(index), &view.name, hint));
        }
    };
    let mut add = false;
    table::surface_with_foot(ui, "score_views_list", visible, views_rows, |ui| {
        let cell = table::cells_row(ui).shrink2(vec2(7.0, 0.0));
        let name = "Add a view";
        let color = style::tokens(ui).accent;
        let click = table::cell_button(ui, cell, name, "+ Add a view", color, name);
        let tip = "Adds a score view with the tracks the score shows now";
        if click.on_hover_text(tip).clicked() {
            add = true;
        }
    });
    edits.extend(chosen);
    edits.extend(add.then_some(Edit::New));
}

/// How many rows of a table fit in the room left, when `below` stays free.
fn rows_in(ui: &egui::Ui, below: f32) -> usize {
    let rows = (ui.available_height() - below) / table::row_height(ui);
    (rows.floor().max(2.0)) as usize
}

/// The selected entry: its name, its tracks and whether empty staves are left out.
fn entry_editor(
    ui: &mut egui::Ui,
    dialog: &mut ScoreViewsDialog,
    rows: &[Row],
    hide_empty: bool,
    edits: &mut Vec<Edit>,
) {
    let is_view = matches!(dialog.selected, Entry::View(_));
    if is_view {
        ui.horizontal(|ui| {
            let label = ui.label("Name");
            let response = ui
                .add(
                    egui::TextEdit::singleline(&mut dialog.name)
                        .desired_width(260.0)
                        .char_limit(gscore_model::MAX_VIEW_NAME_CHARS),
                )
                .labelled_by(label.id);
            if std::mem::take(&mut dialog.name_it) {
                response.request_focus();
                style::select_all_text(ui.ctx(), &response, &dialog.name);
            }
            if response.lost_focus() {
                edits.push(Edit::Rename(dialog.name.clone()));
            }
        });
    } else {
        ui.label(
            RichText::new(
                "Shared with Guitar Pro: a track switched off here is hidden in its \
                 multitrack view too. The staves are each track's own.",
            )
            .weak(),
        );
    }
    ui.add_space(6.0);
    let shown = rows.iter().filter(|row| row.on).count();
    let size = vec2(ui.available_width(), table::row_height(ui));
    let (header, _) = ui.allocate_exact_size(size, Sense::hover());
    let (name, [staves, ..]) = table::cut(header.shrink2(vec2(2.0, 0.0)), NAME_WIDTH, COLUMNS);
    table::titles(ui, &[(name, "Track"), (staves, "Staves")]);
    table::surface(ui, "score_views_tracks", rows_in(ui, 40.0), |ui| {
        for (position, row) in rows.iter().enumerate() {
            track_row(ui, row, position, shown, is_view, edits);
        }
    });
    ui.add_space(6.0);
    let mut hide = hide_empty;
    if ui
        .checkbox(&mut hide, "Hide empty staves")
        .on_hover_text(
            "Leave a track out of a line where it plays nothing (the first line shows every \
             track)",
        )
        .changed()
    {
        edits.push(Edit::HideEmpty(hide));
    }
}

/// The choice between an entry's tracks and its lines. Returns the one to show.
fn page_choice(ui: &mut egui::Ui, dialog: &ScoreViewsDialog, edits: &mut Vec<Edit>) -> Page {
    let has_tracks = dialog.selected.has_tracks();
    let page = if has_tracks {
        dialog.page
    } else {
        Page::Layout
    };
    ui.horizontal(|ui| {
        for (choice, label) in [(Page::Layout, "Layout"), (Page::Tracks, "Tracks")] {
            let tokens = style::tokens(ui);
            let button = style::choice_button(page == choice, label, tokens);
            let button = ui.add_enabled(has_tracks || choice == Page::Layout, button);
            if button
                .on_disabled_hover_text("Tracks are chosen for all tracks and for score views")
                .clicked()
            {
                edits.push(Edit::Page(choice));
            }
        }
    });
    ui.add_space(6.0);
    page
}

/// The command that adds a copy of `views[index]` as `copy`. Its layout is based on that of the
/// view it copies, so it goes along with it; the lines set by hand are copied, as no view takes
/// them from another.
fn duplicate(song: &Song, index: usize, at: usize, copy: ScoreView) -> Command {
    let (of, scope) = (LineScope::View(index), LineScope::View(at));
    let mut commands = vec![
        set_view(at, copy),
        Command::SetLineBase {
            scope,
            base: LineBase::View(index),
        },
    ];
    for measure in (0..song.measure_count()).map(MeasureIndex::new) {
        let lines = song.hand_lines(of, measure).into_iter();
        commands.extend(lines.map(|(line, bars)| Command::SetLineBars {
            scope,
            measure,
            line,
            bars: Some(bars),
        }));
    }
    Command::Batch { commands }
}

/// The choice what a view's layout is based on.
fn based_on(ui: &mut egui::Ui, song: &Song, scope: LineScope, edits: &mut Vec<Edit>) {
    let views = song.score_views();
    let text = |base: LineBase| match base {
        LineBase::Auto => "Automatic".to_owned(),
        LineBase::Song => base_name(&views, LineScope::Song),
        LineBase::View(view) => base_name(&views, LineScope::View(view)),
    };
    let now = song.line_base(scope);
    let tip = "Whose layout holds for all that is not set here, also when it changes later";
    ui.label("Based on").on_hover_text(tip);
    // Not a view that is itself based on this one.
    let offered = (0..views.len()).filter(|&view| {
        let own = LineScope::View(view);
        own != scope && !song.line_bases(own).contains(&scope)
    });
    let offered = [LineBase::Auto, LineBase::Song]
        .into_iter()
        .chain(offered.map(LineBase::View));
    let combo = egui::ComboBox::from_id_salt("layout_based_on")
        .width(150.0)
        .truncate()
        .selected_text(text(now))
        .show_ui(ui, |ui| {
            for base in offered {
                if ui.selectable_label(base == now, text(base)).clicked() && base != now {
                    edits.push(Edit::Layout(Command::SetLineBase { scope, base }));
                }
            }
        });
    ui.ctx().accesskit_node_builder(combo.response.id, |node| {
        node.set_label("Layout based on");
    });
    combo.response.on_hover_text(tip);
}

/// The bars a page break stands before in the score with the `shown` tracks, with those that
/// have it.
fn page_breaks(song: &Song, shown: &[usize]) -> Vec<(MeasureIndex, Vec<TrackIndex>)> {
    let bars = (1..song.measure_count()).map(MeasureIndex::new);
    bars.map(|bar| (bar, super::score_view::page_break_tracks(song, shown, bar)))
        .filter(|own| !own.1.is_empty())
        .collect()
}

/// Everything that has a layout from a file: all tracks, and each alone.
fn every_scope(song: &Song) -> impl Iterator<Item = LineScope> {
    let tracks = (0..song.track_count()).map(|track| LineScope::Track(TrackIndex::new(track)));
    std::iter::once(LineScope::Song).chain(tracks)
}

/// Whether the file has lines for `scope` that somebody chose and that are not those shown.
fn differ(song: &Song, scope: LineScope, shown: &[ArrangedLine]) -> bool {
    let file = (!shown.is_empty())
        .then(|| song.chosen_file_lines(scope))
        .flatten();
    file.is_some_and(|file| !file.iter().eq(shown.iter().map(|own| &own.measures)))
}

/// Where the lines of a file come from.
fn source(format: FileFormat) -> &'static str {
    match format {
        FileFormat::Tg | FileFormat::Midi | FileFormat::MusicXml => "saved in the file",
        _ => "from Guitar Pro",
    }
}

/// Takes the file's lines over for `scope`, and for everything else that has chosen ones there
/// and no layout here yet.
fn take_file_lines(song: &Song, scope: LineScope) -> Command {
    let open = |own: &LineScope| {
        *own == scope || (song.line_rules(*own).is_none() && song.chosen_file_lines(*own).is_some())
    };
    let scopes = every_scope(song).filter(open);
    Command::Batch {
        commands: scopes
            .map(|scope| Command::TakeFileLines { scope })
            .collect(),
    }
}

/// Said under the layout: where one line is changed, and what that means for later edits.
const BY_HAND_HINT: &str = "For one-off fixes, the design mode changes single lines by hand. \
     They keep their number of bars, so the layout can become uneven when the tab is edited later.";

/// The layout of the song or of one view.
fn layout_editor(
    ui: &mut egui::Ui,
    table: &LineTable<'_>,
    file_lines: Option<&str>,
    on_pages: bool,
    opened: &mut Opened,
    edits: &mut Vec<Edit>,
) {
    let (song, scope) = (table.song, table.scope);
    let base = song.line_bases(scope).first().copied();
    let base = base.map(|base| base_name(&song.score_views(), base));
    let hint = match (scope, base) {
        (LineScope::Song, _) => {
            "The layout of all tracks together. Others can be based on it.".to_owned()
        }
        (_, None) => "The layout of this view alone.".to_owned(),
        (_, Some(base)) => format!(
            "Gray values come from {base}. Change one, or add a section, and it holds for this \
             view only."
        ),
    };
    let hint = format!("{hint} {BY_HAND_HINT}");
    ui.add(egui::Label::new(RichText::new(hint).weak()).wrap());
    ui.horizontal(|ui| {
        if scope != LineScope::Song {
            based_on(ui, song, scope, edits);
        }
        if let Some(source) = file_lines {
            let tip = format!(
                "Takes over how many bars every line has {source}. Other tracks laid out there \
             get theirs too, if they have no layout here yet. Undo brings all back"
            );
            let button = ui.button(format!("Use the lines {source}"));
            if button.on_hover_text(tip).clicked() {
                edits.push(Edit::Layout(take_file_lines(song, scope)));
            }
        }
    });
    if !on_pages {
        ui.horizontal(|ui| {
            let hint = "The score is shown for the screen, which has no lines to arrange.";
            ui.label(RichText::new(hint).weak());
            if ui.button("Show pages").clicked() {
                edits.push(Edit::ShowPages);
            }
        });
    }
    ui.add_space(2.0);
    let row = table::row_height(ui);
    let visible = rows_in(ui, row * 2.0 + 26.0);
    // The crowded bars have a table of their own: it takes up to half of the room.
    let listed = table.crowded.len().min((visible / 2).max(2));
    let visible = if listed == 0 {
        visible
    } else {
        rows_in(ui, row * (3.0 + listed as f32) + 40.0)
    };
    let mut answers = vec![table.show(ui, visible, opened)];
    if listed > 0 {
        answers.push(table.show_crowded(ui, listed));
    }
    for answer in answers {
        edits.extend(answer.command.map(Edit::Layout));
        edits.extend(answer.go_to.map(Edit::GoTo));
        edits.extend(answer.fit.map(|(section, end)| Edit::Fit(section, end)));
    }
}

/// One track: whether it is in, its instrument and name, its staves, and its place.
fn track_row(
    ui: &mut egui::Ui,
    row: &Row,
    position: usize,
    shown: usize,
    is_view: bool,
    edits: &mut Vec<Edit>,
) {
    let tokens = style::tokens(ui);
    let rect = table::cells_row(ui);
    let (name, [staves, up, down]) = table::cut(rect, NAME_WIDTH, COLUMNS);
    // The last track shown stays: a score shows at least one.
    let last = row.on && shown <= 1;
    let sense = if last { Sense::hover() } else { Sense::click() };
    let click = ui.interact(
        name,
        ui.scope_id().with(("score_view_track", row.track)),
        sense,
    );
    click.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, !last, row.on, row.name.as_str())
    });
    let ink = if row.on {
        tokens.text
    } else {
        tokens.text_weak
    };
    let square = |left: f32, side: f32| {
        egui::Rect::from_center_size(
            egui::pos2(left + side / 2.0, name.center().y),
            egui::Vec2::splat(side),
        )
    };
    let color = if row.on {
        row.color
    } else {
        row.color.gamma_multiply(0.4)
    };
    table::paint_swatch(ui.painter(), rect, color);
    table::paint_check(ui.painter(), square(name.left(), 13.0), row.on, tokens);
    instrument::paint(
        ui.painter(),
        square(name.left() + 21.0, 18.0),
        row.symbol,
        ink,
    );
    let text = name.with_min_x(name.left() + 48.0);
    table::paint_text(ui, text, &row.shown, 12.0, ink);
    let click = if last {
        click.on_hover_text("A score shows at least one track")
    } else {
        click
    };
    if click.clicked() {
        edits.push(Edit::Toggle(row.track, !row.on));
    }
    if row.on {
        let choice = StaffChoice {
            staves: row.staves,
            percussion: row.percussion,
            has_pitches: row.has_pitches,
            grand: row.grand,
            no_tab: None,
        };
        let of = format!(" of {}", row.name);
        let tiles = |ui: &mut egui::Ui| look::staff_tiles(ui, tiles::row_tile, choice, &of);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let place = egui::UiBuilder::new().max_rect(staves).layout(layout);
        if let Some(staves) = ui.scope_builder(place, tiles).inner {
            edits.push(Edit::Staves(row.track, staves));
        }
    }
    if is_view && row.on {
        let below = position.saturating_add(1) < shown;
        for (cell, icon, on, way, (tip, why), step) in [
            (
                up,
                Icon::MoveUp,
                position > 0,
                "up",
                ("Move the track up in this view", "It is the first one"),
                -1,
            ),
            (
                down,
                Icon::MoveDown,
                below,
                "down",
                ("Move the track down in this view", "It is the last one"),
                1,
            ),
        ] {
            let place = egui::Rect::from_center_size(cell.center(), icons::BUTTON);
            let button = |ui: &mut egui::Ui| {
                let name = format!("Move {} {way}", row.name);
                ui.add_enabled_ui(on, |ui| icons::toolbar_button(ui, icon, &name, tip))
                    .inner
                    .on_disabled_hover_text(format!("{tip}\n{why}"))
            };
            if ui.put(place, button).clicked() {
                edits.push(Edit::Move(row.track, step));
            }
        }
    }
    table::line_under(ui, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<ScoreView> {
        names
            .iter()
            .map(|name| ScoreView {
                name: (*name).to_owned(),
                tracks: Vec::new(),
                hide_empty_staves: false,
            })
            .collect()
    }

    #[test]
    fn new_views_get_a_name_no_view_has() {
        assert_eq!(unique_name(&[], "View"), "View 1");
        assert_eq!(unique_name(&named(&["View 1", "view 2"]), "View"), "View 3");
        assert_eq!(unique_name(&named(&["Drums"]), "Drums copy"), "Drums copy");
        assert_eq!(
            unique_name(&named(&["Drums copy"]), "Drums copy"),
            "Drums copy 1"
        );
    }
}
