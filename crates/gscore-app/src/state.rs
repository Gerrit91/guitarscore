//! The view state: plain data that says how the document is shown (theme, zoom, track).
//! Kept separate from the widgets so it can be saved, restored and tested.

use gscore_layout::MusicFontChoice;
use serde::{Deserialize, Serialize};

/// Which color theme the app uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Dark ink on white paper.
    Light,
    /// Light ink on a dark background.
    Dark,
    /// Dark when the desktop asks for a dark appearance, light otherwise (M26).
    System,
}

impl ThemeChoice {
    /// Whether the page is dark, with the desktop asking for a dark appearance
    /// (`system_dark`) or not.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::System => system_dark,
        }
    }

    /// The layout palette for this choice, with the desktop dark (`system_dark`) or not.
    pub fn palette(self, system_dark: bool) -> &'static gscore_layout::Theme {
        if self.is_dark(system_dark) {
            &gscore_layout::Theme::DARK
        } else {
            &gscore_layout::Theme::LIGHT
        }
    }
}

/// How the score fills the window: on printed pages (stacked, side by side or in a grid),
/// or on one endless surface (vertically, or all on one line to scroll right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ScoreView {
    /// Printed pages, one below the other.
    #[default]
    PageVertical,
    /// Printed pages in one row, scrolling to the right.
    PageHorizontal,
    /// As many pages side by side as fit, then the next row.
    PageGrid,
    /// No pages: the score fills the window and scrolls down.
    ScreenVertical,
    /// No pages: the whole score on one line, scrolling to the right.
    ScreenHorizontal,
}

impl ScoreView {
    /// Every choice, in menu order.
    pub const ALL: [ScoreView; 5] = [
        ScoreView::PageVertical,
        ScoreView::PageHorizontal,
        ScoreView::PageGrid,
        ScoreView::ScreenVertical,
        ScoreView::ScreenHorizontal,
    ];

    /// Whether the score is laid out on printed pages.
    pub fn on_pages(self) -> bool {
        matches!(
            self,
            ScoreView::PageVertical | ScoreView::PageHorizontal | ScoreView::PageGrid
        )
    }

    /// Whether pages sit beside each other instead of below each other.
    pub fn pages_side_by_side(self) -> bool {
        matches!(self, ScoreView::PageHorizontal | ScoreView::PageGrid)
    }

    /// Whether the whole score is one line that scrolls to the right.
    pub fn single_line(self) -> bool {
        self == ScoreView::ScreenHorizontal
    }

    /// Whether playback turns the view over when the playing line leaves it: that line
    /// goes to the top, so what follows fills the view. The vertical views do (the printed
    /// pages and the endless screen); side-by-side pages turn page by page, and the one
    /// line of the horizontal screen a screen at a time.
    pub fn turns_pages(self) -> bool {
        matches!(self, ScoreView::PageVertical | ScoreView::ScreenVertical)
    }

    /// A label for the View menu.
    pub fn label(self) -> &'static str {
        match self {
            ScoreView::PageVertical => "Page view (vertical)",
            ScoreView::PageHorizontal => "Page view (horizontal)",
            ScoreView::PageGrid => "Page grid",
            ScoreView::ScreenVertical => "Screen view (vertical)",
            ScoreView::ScreenHorizontal => "Screen view (horizontal)",
        }
    }
}

/// Smallest and largest zoom factor.
pub const ZOOM_RANGE: (f32, f32) = (0.25, 4.0);
/// Factor of one zoom step.
const ZOOM_STEP: f32 = 1.25;
/// Smallest and largest width of a song-grid measure (the squares' zoom).
pub(crate) const GRID_ZOOM_RANGE: (f32, f32) = (0.2, 3.0);
/// Factor of one song-grid zoom step.
pub(crate) const GRID_ZOOM_STEP: f32 = 1.25;
/// Smallest and largest size of the whole interface (menus, panels, icons), and one step.
pub(crate) const INTERFACE_ZOOM_RANGE: (f32, f32) = (0.5, 2.0);
const INTERFACE_ZOOM_STEP: f32 = 1.1;

/// A range of measures selected in the song grid: from `anchor` to `focus`, inclusive and
/// in either direction, in one track or in every track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureSelection {
    /// Where the selection started (the measure that was pressed).
    pub anchor: usize,
    /// Where it ends now (the measure the pointer is over).
    pub focus: usize,
    /// The one selected track, or `None` for a selection across every track.
    pub track: Option<usize>,
}

impl MeasureSelection {
    /// A selection of just `measure`, across every track.
    pub fn new(measure: usize) -> Self {
        MeasureSelection {
            anchor: measure,
            focus: measure,
            track: None,
        }
    }

    /// A selection of just `measure` in one track.
    pub fn on(track: usize, measure: usize) -> Self {
        MeasureSelection {
            anchor: measure,
            focus: measure,
            track: Some(track),
        }
    }

    /// The same selection, extended to `measure`.
    pub fn to(self, measure: usize) -> Self {
        MeasureSelection {
            focus: measure,
            ..self
        }
    }

    /// The same selection, grown to take in `measure` (a shift-click): a measure before
    /// it extends its start, one after it its end, one inside it changes nothing. The
    /// pressed bar is never the pivot, which the user cannot see; the far end stays.
    #[must_use]
    pub fn extend_to(self, measure: usize) -> Self {
        let (start, end) = (self.start(), self.end());
        let (anchor, focus) = if measure < start {
            (end, measure)
        } else if measure > end {
            (start, measure)
        } else {
            return self;
        };
        MeasureSelection {
            anchor,
            focus,
            ..self
        }
    }

    /// The first selected measure (0-based).
    pub fn start(self) -> usize {
        self.anchor.min(self.focus)
    }

    /// The last selected measure (0-based, inclusive).
    pub fn end(self) -> usize {
        self.anchor.max(self.focus)
    }

    /// Whether `measure` is selected.
    pub fn contains(self, measure: usize) -> bool {
        (self.start()..=self.end()).contains(&measure)
    }
}

/// The song grid's track column width by default, and how narrow and wide it may be
/// dragged (its name, eye, stomp box, mute and solo, volume and pan must fit).
pub(crate) const GRID_TRACK_COLUMN: f32 = 460.0;
pub(crate) const GRID_TRACK_COLUMN_RANGE: (f32, f32) = (330.0, 900.0);

/// How the open document is shown, shared by every tab: the theme, the zoom and which
/// panels are visible. What differs per tab (the shown track and the measure selection)
/// lives on each [`super::app::tab::Tab`].
#[derive(Debug, Clone, PartialEq)]
pub struct ViewState {
    /// Color theme.
    pub theme: ThemeChoice,
    /// The music font the score is drawn with.
    pub music_font: MusicFontChoice,
    /// How much room the notes get, in every song and view.
    pub note_spacing: gscore_layout::NoteSpacing,
    /// Zoom factor; 1.0 is the normal size.
    zoom: f32,
    /// The size of the whole interface (menus, panels, icons); 1.0 is the normal size.
    interface_zoom: f32,
    /// Whether the track and song grid (the bottom panel) is shown.
    pub show_track_grid: bool,
    /// Whether the bottom panel shows the mixer instead of the measure grid.
    pub grid_mixer: bool,
    /// How wide the song grid's measure columns are drawn: 1 is normal, smaller fits more
    /// of the song (the squares shrink), larger reads a bar more closely.
    pub grid_zoom: f32,
    /// Whether the track panel (the right panel) is shown.
    pub show_track_panel: bool,
    /// Whether the edit palette (the left panel) is shown.
    pub show_edit_panel: bool,
    /// Whether the sync strip is shown (off at first; it can be opened for any song, with
    /// or without a linked recording).
    pub show_sync_strip: bool,
    /// How the score is shown: pages or one endless surface, vertical or horizontal.
    pub score_view: ScoreView,
    /// With several tracks shown, whether a track is left out of a line where it has no
    /// note (the cursor's track always stays); on unless switched off.
    pub hide_empty_staves: bool,
    /// Whether a run of bars where every shown staff rests is written as one multi-bar
    /// rest (on screen and in print).
    pub multi_bar_rests: bool,
    /// Show the colors behind highlighted beats and notes, on the page and in print.
    pub highlights: bool,
    /// The song grid's track column width (see [`Self::set_grid_track_column`]).
    grid_track_column: f32,
    /// Guitar Pro's design mode: dashed guides and drag handles for every beat column and
    /// barline, with the buttons that set how many bars a line holds. A view mode, not part
    /// of the song.
    pub design_mode: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            theme: ThemeChoice::Light,
            music_font: MusicFontChoice::Bravura,
            note_spacing: gscore_layout::NoteSpacing::Normal,
            zoom: 1.0,
            interface_zoom: 1.0,
            show_track_grid: true,
            grid_mixer: false,
            grid_zoom: 1.0,
            show_track_panel: true,
            show_edit_panel: true,
            show_sync_strip: false,
            score_view: ScoreView::PageVertical,
            hide_empty_staves: true,
            multi_bar_rests: true,
            highlights: true,
            grid_track_column: GRID_TRACK_COLUMN,
            design_mode: false,
        }
    }
}

impl ViewState {
    /// The size of the whole interface.
    pub fn interface_zoom(&self) -> f32 {
        self.interface_zoom
    }

    /// Sets the size of the whole interface, clamped to [`INTERFACE_ZOOM_RANGE`];
    /// nonsense values reset it to 1.
    pub fn set_interface_zoom(&mut self, zoom: f32) {
        self.interface_zoom = if zoom.is_finite() {
            zoom.clamp(INTERFACE_ZOOM_RANGE.0, INTERFACE_ZOOM_RANGE.1)
        } else {
            1.0
        };
    }

    /// The whole interface one step larger.
    pub fn interface_larger(&mut self) {
        self.set_interface_zoom(self.interface_zoom * INTERFACE_ZOOM_STEP);
    }

    /// The whole interface one step smaller.
    pub fn interface_smaller(&mut self) {
        self.set_interface_zoom(self.interface_zoom / INTERFACE_ZOOM_STEP);
    }

    /// The zoom factor.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Sets the zoom, clamped to [`ZOOM_RANGE`]; nonsense values reset it to 1.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = if zoom.is_finite() {
            zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1)
        } else {
            1.0
        };
    }

    /// One step larger.
    pub fn zoom_in(&mut self) {
        self.set_zoom(self.zoom * ZOOM_STEP);
    }

    /// One step smaller.
    pub fn zoom_out(&mut self) {
        self.set_zoom(self.zoom / ZOOM_STEP);
    }

    /// Zooms by `factor` (a trackpad pinch or Ctrl+wheel). A factor that is not a positive
    /// number is ignored; the result is clamped to [`ZOOM_RANGE`].
    pub fn zoom_by(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.set_zoom(self.zoom * factor);
        }
    }

    /// The song grid's track column width.
    pub fn grid_track_column(&self) -> f32 {
        self.grid_track_column
    }

    /// Sets the song grid's track column width, clamped to [`GRID_TRACK_COLUMN_RANGE`];
    /// nonsense values reset it to [`GRID_TRACK_COLUMN`].
    pub fn set_grid_track_column(&mut self, width: f32) {
        self.grid_track_column = if width.is_finite() {
            width.clamp(GRID_TRACK_COLUMN_RANGE.0, GRID_TRACK_COLUMN_RANGE.1)
        } else {
            GRID_TRACK_COLUMN
        };
    }

    /// Sets the song grid's measure width factor, clamped to [`GRID_ZOOM_RANGE`];
    /// nonsense values reset it to 1.
    pub fn set_grid_zoom(&mut self, zoom: f32) {
        self.grid_zoom = if zoom.is_finite() {
            zoom.clamp(GRID_ZOOM_RANGE.0, GRID_ZOOM_RANGE.1)
        } else {
            1.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shift_click_always_grows_the_measure_selection() {
        // Bar 5, shift-click bar 10: 5 to 10.
        let selection = MeasureSelection::new(4).extend_to(9);
        assert_eq!((selection.start(), selection.end()), (4, 9));
        // Then shift-click bar 2: 2 to 10 (not 2 to 5 from the pressed bar).
        let selection = selection.extend_to(1);
        assert_eq!((selection.start(), selection.end()), (1, 9));
        // The click is the focus, so Shift+arrows go on from there.
        assert_eq!(selection.focus, 1);
        // Shift-click past the end again: 2 to 12.
        let selection = selection.extend_to(11);
        assert_eq!((selection.start(), selection.end()), (1, 11));
        assert_eq!(selection.focus, 11);
        // Inside the selection: nothing changes.
        assert_eq!(selection.extend_to(5), selection);
        // The track stays.
        let one = MeasureSelection::on(2, 3).extend_to(0);
        assert_eq!((one.start(), one.end(), one.track), (0, 3, Some(2)));
    }

    #[test]
    fn zoom_stays_in_range_and_ignores_nonsense() {
        let mut view = ViewState::default();
        for _ in 0..100 {
            view.zoom_in();
        }
        assert_eq!(view.zoom(), ZOOM_RANGE.1);
        for _ in 0..100 {
            view.zoom_out();
        }
        assert_eq!(view.zoom(), ZOOM_RANGE.0);
        view.set_zoom(f32::NAN);
        assert_eq!(view.zoom(), 1.0);
        view.set_zoom(f32::INFINITY);
        assert_eq!(view.zoom(), 1.0);
    }

    #[test]
    fn a_pinch_zooms_by_its_factor_and_nonsense_factors_are_ignored() {
        let mut view = ViewState::default();
        view.zoom_by(2.0);
        assert!((view.zoom() - 2.0).abs() < 1e-6);
        view.zoom_by(0.5);
        assert!((view.zoom() - 1.0).abs() < 1e-6);
        for factor in [f32::NAN, f32::INFINITY, 0.0, -2.0] {
            view.zoom_by(factor);
            assert!((view.zoom() - 1.0).abs() < 1e-6, "{factor}");
        }
        view.zoom_by(1_000.0);
        assert_eq!(view.zoom(), ZOOM_RANGE.1);
    }

    #[test]
    fn measure_selections_normalize_and_extend() {
        let selection = MeasureSelection::new(5);
        assert_eq!((selection.start(), selection.end()), (5, 5));
        assert_eq!(selection.track, None);
        let extended = selection.to(2);
        assert_eq!((extended.start(), extended.end()), (2, 5));
        assert!(extended.contains(3));
        assert!(!extended.contains(6));
        assert_eq!(MeasureSelection::on(1, 5).to(2).track, Some(1));
    }

    #[test]
    fn themes_map_to_layout_palettes() {
        for system_dark in [false, true] {
            assert_eq!(ThemeChoice::Dark.palette(system_dark).name, "dark");
            assert_eq!(ThemeChoice::Light.palette(system_dark).name, "light");
        }
        assert_eq!(ThemeChoice::System.palette(false).name, "light");
        assert_eq!(ThemeChoice::System.palette(true).name, "dark");
    }

    #[test]
    fn the_five_views_split_into_pages_and_screens() {
        assert_eq!(ScoreView::PageVertical.label(), "Page view (vertical)");
        let pages: Vec<ScoreView> = ScoreView::ALL
            .into_iter()
            .filter(|view| view.on_pages())
            .collect();
        assert_eq!(
            pages,
            [
                ScoreView::PageVertical,
                ScoreView::PageHorizontal,
                ScoreView::PageGrid
            ]
        );
        assert!(ScoreView::PageHorizontal.pages_side_by_side());
        assert!(ScoreView::PageGrid.pages_side_by_side());
        assert!(!ScoreView::PageVertical.pages_side_by_side());
        assert_eq!(
            ScoreView::ALL
                .into_iter()
                .filter(|view| view.single_line())
                .collect::<Vec<_>>(),
            [ScoreView::ScreenHorizontal]
        );
        assert_eq!(
            ScoreView::ALL
                .into_iter()
                .filter(|view| view.turns_pages())
                .collect::<Vec<_>>(),
            [ScoreView::PageVertical, ScoreView::ScreenVertical]
        );
    }
}
