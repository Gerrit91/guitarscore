//! Settings that shape the layout: page size, staff geometry, spacing.

use std::collections::BTreeMap;

use gscore_model::{Duration, LineScope, MeasureIndex, VoiceIndex};

/// Layout settings. Lengths are in staff spaces unless the name says otherwise.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutOptions {
    /// Size of one staff space in millimetres (Guitar Pro's 1.5 at score size 100 %).
    pub staff_space_mm: f32,
    /// Page width.
    pub page_width: f32,
    /// Page height for a layout on separate pages; `None` lays the score out on one
    /// endless page.
    pub page_height: Option<f32>,
    /// The paper's height in millimetres, used by [`LayoutOptions::on_pages`]; `None` is
    /// A4.
    pub paper_height_mm: Option<f32>,
    /// Page margins.
    pub margin_left: f32,
    pub margin_right: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    /// On pages: "Page 2/5" at the bottom right of each page.
    pub page_numbers: bool,
    /// On pages: the song's copyright at the bottom of the first page.
    pub copyright: bool,
    /// On pages: "title by artist" atop every page after the first.
    pub running_header: bool,
    /// The tab carries the rhythm (stems, beams) under it although standard notation shows
    /// it too; without standard or slash notation it always does.
    pub tab_rhythm: bool,
    /// Where the tab writes the rhythm of voices 1 to 4, when it carries it.
    pub tab_voices: [gscore_model::TabRhythm; 4],
    /// The header lists the chords of the shown tracks, each once.
    pub chord_list: bool,
    /// Chords over the beats have their diagrams, not their names alone.
    pub diagrams: bool,
    /// Which bars are numbered.
    pub bar_numbers: gscore_model::BarNumbers,
    /// Where the lyrics are written.
    pub lyrics: gscore_model::LyricPlace,
    /// Dynamics are written (crescendos stay either way).
    pub dynamics: bool,
    /// "sl." is written at legato slides.
    pub slide_text: bool,
    /// Distance between two lines of the tab staff.
    pub tab_line_spacing: f32,
    /// Font size of fret numbers.
    pub fret_size: f32,
    /// Whether fret numbers are set in bold, for small screens where the tab is read at a
    /// glance (the practice view on a phone).
    pub fret_bold: bool,
    /// Font size of measure numbers.
    pub measure_number_size: f32,
    /// Added to a measure's displayed number (1-based within this layout). An excerpt
    /// of bars `start..=end` sets it to `start` so the numbers are the song's own.
    pub measure_number_offset: usize,
    /// Horizontal spacing of beats.
    pub spacing: Spacing,
    /// Space between two systems (from the bottom of one staff to the top of the next).
    pub system_gap: f32,
    /// How far the first system is indented.
    pub first_indent: f32,
    /// Show standard notation above the tab (for tracks with a tuning).
    pub notation: bool,
    /// Space between the notation staff's bottom line and the tab's top line.
    pub notation_gap: f32,
    /// With several tracks: whether a track is left out of a system where it has no note.
    pub empty_staves: EmptyStaves,
    /// Lay the whole score out on one line that scrolls horizontally, instead of breaking
    /// it into systems (the app's horizontal screen view).
    pub single_line: bool,
    /// Ignore the file's line layout (each track's bars-per-line limit and the line breaks
    /// that store its lines), so a line fills with as many bars as fit. The app sets it for
    /// the vertical screen view, where the window's width (not the file's layout) decides
    /// the line; page view keeps the file's layout. Page breaks still start a page.
    pub ignore_bars_per_system: bool,
    /// The staves a track shows instead of its own (a score view's choice); a track not
    /// listed shows its own.
    pub track_staves: Vec<(gscore_model::TrackIndex, gscore_model::TrackStaves)>,
    /// Write a run of bars where every shown staff rests as one multi-bar rest (a thick
    /// bar with the number of bars above it).
    pub multi_bar_rests: bool,
    /// Draw the header block atop the first page (title, credits, tunings, tempo). Off
    /// for a bare excerpt of a few bars (the diff's bar previews).
    pub header: bool,
    /// A bar never folded into a multi-bar rest: the app passes an empty bar the user just
    /// added while the cursor is in it, so it stays visible and can be filled. `None` for
    /// printing and for anything that only shows the score.
    pub editing_measure: Option<MeasureIndex>,
    /// The tempo in force before the first bar laid out, for an excerpt of a song (the
    /// bar previews): a tempo change on its first bar is then marked as a change. `None`
    /// starts from the song's tempo, which is not marked (Guitar Pro does not either).
    pub tempo_before: Option<u32>,
    /// The song goes on after the last bar laid out (an excerpt): no final barline there.
    pub goes_on: bool,
    /// Draw each voice's notes in an ink of its own ([`crate::ColorToken::VoiceFret`],
    /// [`crate::ColorToken::VoiceNotation`]), for a screen that shows which voice is edited.
    /// Nothing moves with it.
    pub mark_voices: bool,
    /// Draw the colors behind highlighted beats and notes.
    pub highlights: bool,
    /// The voice whose dynamics, crescendos and decrescendos are written, for a screen that
    /// shows which voice is edited; a staff without this voice writes the first one's.
    /// `None`: on each beat the first voice's that has one there.
    pub dynamics_of: Option<VoiceIndex>,
    /// Whose rules the lines follow when the song has any ([`gscore_model::LineRules`]). `None`:
    /// those of the one track laid out, or the song's when there are several.
    pub line_scope: Option<LineScope>,
    /// How much room the notes get. On paper, lines with a number of bars keep the plain room:
    /// they are filled anyway.
    pub note_spacing: NoteSpacing,
    /// The times of the beats with a timer (see [`LayoutOptions::with_timers`]).
    pub timers: Timers,
}

/// When beats are first played, in seconds, by their bar and where they start in it. Only
/// playback knows it, so whoever lays out a score passes it in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timers(std::sync::Arc<BTreeMap<(MeasureIndex, Duration), u64>>);

impl Timers {
    /// The time written over a beat starting at `onset` in `measure`: minutes and seconds.
    pub(crate) fn text(&self, measure: MeasureIndex, onset: Duration) -> Option<String> {
        let seconds = self.0.get(&(measure, onset))?;
        Some(format!("{}:{:02}", seconds / 60, seconds % 60))
    }
}

/// With several tracks shown, what happens to a track's staves in a system where it has
/// no note. The first system always shows every track, as Guitar Pro does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EmptyStaves {
    /// Every track's staves are drawn in every system.
    #[default]
    Shown,
    /// An empty track is left out (for printing).
    Hidden,
    /// An empty track is left out, but never the primary track (the cursor's, which an
    /// editor must still reach).
    HiddenButPrimary,
}

/// How much room the notes get, in seven steps: a matter of taste, so the reader's choice and
/// not the song's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoteSpacing {
    ExtremelyDense,
    VeryDense,
    Dense,
    SlightlyDense,
    #[default]
    Normal,
    Wide,
    VeryWide,
}

impl NoteSpacing {
    /// Every step, from the densest.
    pub const ALL: [NoteSpacing; 7] = [
        NoteSpacing::ExtremelyDense,
        NoteSpacing::VeryDense,
        NoteSpacing::Dense,
        NoteSpacing::SlightlyDense,
        NoteSpacing::Normal,
        NoteSpacing::Wide,
        NoteSpacing::VeryWide,
    ];

    /// The room [`Spacing`] gives, neither more nor less: that of lines that are filled anyway,
    /// and of the bars shown on their own.
    pub const PLAIN: NoteSpacing = NoteSpacing::Dense;

    /// Its name in the interface.
    pub fn name(self) -> &'static str {
        match self {
            NoteSpacing::ExtremelyDense => "Extremely dense",
            NoteSpacing::VeryDense => "Very dense",
            NoteSpacing::Dense => "Dense",
            NoteSpacing::SlightlyDense => "Slightly dense",
            NoteSpacing::Normal => "Normal",
            NoteSpacing::Wide => "Wide",
            NoteSpacing::VeryWide => "Very wide",
        }
    }

    /// Its name in a settings file.
    pub fn id(self) -> &'static str {
        match self {
            NoteSpacing::ExtremelyDense => "extremely-dense",
            NoteSpacing::VeryDense => "very-dense",
            NoteSpacing::Dense => "dense",
            NoteSpacing::SlightlyDense => "slightly-dense",
            NoteSpacing::Normal => "normal",
            NoteSpacing::Wide => "wide",
            NoteSpacing::VeryWide => "very-wide",
        }
    }

    /// The step called `id`; the normal one for a name this build does not know.
    pub fn from_id(id: &str) -> Self {
        let mut known = NoteSpacing::ALL.into_iter();
        known.find(|step| step.id() == id).unwrap_or_default()
    }
}

/// How much horizontal space a beat gets, depending on how long it lasts.
///
/// A quarter note gets `quarter`; every doubling of the length multiplies the space by
/// `doubling_ratio`, so long notes do not take proportionally more room. Every halving
/// divides it by `halving_ratio`, a steeper one, so runs of fast notes sit close together
/// and a solo's bars still share a line. No beat gets less than `min_space`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// Space after a quarter note.
    pub quarter: f32,
    /// Factor between the space of a note and one twice as long, for a quarter and
    /// longer.
    pub doubling_ratio: f32,
    /// Factor between the space of a note and one half as long, below a quarter.
    pub halving_ratio: f32,
    /// Smallest space after any beat.
    pub min_space: f32,
    /// Smallest gap between the fret numbers of neighbouring beats.
    pub min_gap: f32,
    /// Smallest space between a fret number and the barline on either side of a measure.
    pub barline_padding: f32,
}

/// A4 width and height in millimetres.
const A4_WIDTH_MM: f32 = 210.0;
const A4_HEIGHT_MM: f32 = 297.0;
/// The staff space at score size 100 %, in millimetres: Guitar Pro's (GP7 files store it
/// as `Global/spaceSizeMM` in their style sheet, 1.5 in every file seen), so a song breaks
/// into about as many bars per line and pages as Guitar Pro prints it.
const STAFF_SPACE_MM: f32 = 1.5;
/// The usual [`LayoutOptions::system_gap`].
const SYSTEM_GAP: f32 = 6.0;

impl LayoutOptions {
    /// These options with the times its timers show: each beat's bar, where it starts in it
    /// and the seconds since the song's start (`gscore_play::timers`).
    pub fn with_timers(
        self,
        times: impl IntoIterator<Item = (MeasureIndex, Duration, u64)>,
    ) -> Self {
        let times = times.into_iter().map(|(bar, at, time)| ((bar, at), time));
        LayoutOptions {
            timers: Timers(std::sync::Arc::new(times.collect())),
            ..self
        }
    }

    /// These options with the score on separate pages of the options' paper (A4 unless
    /// [`LayoutOptions::with_page_setup`] set another).
    pub fn on_pages(self) -> Self {
        let height_mm = self.paper_height_mm.unwrap_or(A4_HEIGHT_MM);
        LayoutOptions {
            page_height: Some(height_mm / self.staff_space_mm),
            ..self
        }
    }

    /// These options with the song's page setup: paper, margins, score size (a bigger
    /// score has a bigger staff space, so fewer bars fit), header and footer. Still one
    /// endless page until [`LayoutOptions::on_pages`].
    pub fn with_page_setup(self, setup: &gscore_model::PageSetup) -> Self {
        let space = STAFF_SPACE_MM * f32::from(setup.scale_percent) / 100.0;
        let space = if space.is_finite() && space > 0.0 {
            space
        } else {
            STAFF_SPACE_MM
        };
        let spaces = |mm: u16| f32::from(mm) / space;
        LayoutOptions {
            staff_space_mm: space,
            page_width: spaces(setup.width_mm),
            paper_height_mm: Some(f32::from(setup.height_mm)),
            page_height: self.page_height.map(|_| f32::from(setup.height_mm) / space),
            margin_left: spaces(setup.margins.left),
            margin_right: spaces(setup.margins.right),
            margin_top: spaces(setup.margins.top),
            margin_bottom: spaces(setup.margins.bottom),
            page_numbers: setup.page_numbers,
            copyright: setup.copyright,
            running_header: setup.running_header,
            tab_rhythm: setup.tab_rhythm,
            tab_voices: setup.tab_voices,
            chord_list: setup.chord_list,
            diagrams: setup.diagrams,
            bar_numbers: setup.bar_numbers,
            lyrics: setup.lyrics,
            dynamics: setup.dynamics,
            slide_text: setup.slide_text,
            first_indent: spaces(setup.first_indent_mm),
            system_gap: SYSTEM_GAP * f32::from(setup.line_space_percent) / 100.0,
            ..self
        }
    }

    /// These options without what only places measures on pages (paper, margins, staff
    /// size, header and footer): what one measure's layout depends on, for the cache key.
    pub(crate) fn for_measures(&self) -> Self {
        let page = LayoutOptions::default();
        LayoutOptions {
            staff_space_mm: page.staff_space_mm,
            page_width: page.page_width,
            page_height: None,
            paper_height_mm: None,
            margin_left: page.margin_left,
            margin_right: page.margin_right,
            margin_top: page.margin_top,
            margin_bottom: page.margin_bottom,
            page_numbers: page.page_numbers,
            copyright: page.copyright,
            running_header: page.running_header,
            // Lyrics are placed around the measures.
            lyrics: page.lyrics,
            // Which systems a track is drawn in does not change a measure.
            empty_staves: page.empty_staves,
            // Each staff's cache key holds its own track's staves.
            track_staves: Vec::new(),
            // Runs of rests are made from the measures' layouts, after them.
            multi_bar_rests: false,
            // Which bar the cursor is in changes no measure's layout.
            editing_measure: None,
            tempo_before: None,
            goes_on: false,
            // Each bar's context names the voice, so the bars of the voices seen are kept.
            dynamics_of: None,
            line_scope: None,
            // Each bar's context has its own.
            note_spacing: NoteSpacing::PLAIN,
            ..self.clone()
        }
    }

    /// The staves `track` shows: the options' choice for it, else the track's own.
    pub fn staves_of(&self, track: &gscore_model::TrackView<'_>) -> gscore_model::TrackStaves {
        self.track_staves
            .iter()
            .find(|(index, _)| *index == track.index())
            .map_or_else(|| track.staves(), |(_, staves)| *staves)
    }

    /// The width between the left and right margins.
    pub fn line_width(&self) -> f32 {
        self.page_width - self.margin_left - self.margin_right
    }

    /// The text font fret numbers are set in: bold where [`Self::fret_bold`] asks for it.
    pub fn fret_font(&self) -> crate::TextFont {
        if self.fret_bold {
            crate::TextFont::Bold
        } else {
            crate::TextFont::Regular
        }
    }
}

impl Default for LayoutOptions {
    fn default() -> Self {
        let staff_space_mm = STAFF_SPACE_MM;
        LayoutOptions {
            staff_space_mm,
            page_width: A4_WIDTH_MM / staff_space_mm,
            page_height: None,
            paper_height_mm: None,
            margin_left: 8.0,
            margin_right: 8.0,
            margin_top: 8.0,
            margin_bottom: 8.0,
            page_numbers: true,
            copyright: true,
            running_header: false,
            tab_rhythm: false,
            tab_voices: gscore_model::TabRhythm::USUAL,
            chord_list: false,
            diagrams: true,
            bar_numbers: gscore_model::BarNumbers::All,
            lyrics: gscore_model::LyricPlace::Below,
            dynamics: true,
            slide_text: true,
            tab_line_spacing: 1.5,
            fret_size: 1.5,
            fret_bold: false,
            measure_number_size: 1.1,
            measure_number_offset: 0,
            spacing: Spacing::default(),
            system_gap: SYSTEM_GAP,
            first_indent: 0.0,
            notation: true,
            notation_gap: 8.0,
            empty_staves: EmptyStaves::Shown,
            single_line: false,
            ignore_bars_per_system: false,
            track_staves: Vec::new(),
            multi_bar_rests: false,
            header: true,
            editing_measure: None,
            tempo_before: None,
            goes_on: false,
            mark_voices: false,
            highlights: true,
            dynamics_of: None,
            line_scope: None,
            note_spacing: NoteSpacing::PLAIN,
            timers: Timers::default(),
        }
    }
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            quarter: 4.5,
            doubling_ratio: 1.3,
            halving_ratio: 1.5,
            min_space: 1.5,
            min_gap: 0.5,
            barline_padding: 1.2,
        }
    }
}

impl Spacing {
    /// This spacing with more or less room, fast notes gaining the most: they stand closest.
    pub(crate) fn with(self, notes: NoteSpacing) -> Self {
        let flatter = |by: f32| 1.0 + (self.halving_ratio - 1.0) * by;
        let (room, halving_ratio) = match notes {
            NoteSpacing::ExtremelyDense => (0.45, self.halving_ratio),
            NoteSpacing::VeryDense => (0.7, self.halving_ratio),
            NoteSpacing::Dense => return self,
            NoteSpacing::SlightlyDense => (1.2, flatter(0.85)),
            NoteSpacing::Normal => (1.45, flatter(0.7)),
            NoteSpacing::Wide => (1.8, flatter(0.6)),
            NoteSpacing::VeryWide => (2.3, flatter(0.5)),
        };
        Spacing {
            quarter: self.quarter * room,
            halving_ratio,
            min_space: self.min_space * room,
            ..self
        }
    }

    /// How much more than they need notes get that need more than their length gives them.
    pub(crate) fn beyond_need(notes: NoteSpacing) -> f32 {
        match notes {
            NoteSpacing::ExtremelyDense | NoteSpacing::VeryDense | NoteSpacing::Dense => 1.0,
            NoteSpacing::SlightlyDense => 1.2,
            NoteSpacing::Normal => 1.45,
            NoteSpacing::Wide => 1.8,
            NoteSpacing::VeryWide => 2.3,
        }
    }

    /// The space after a beat that lasts `length` whole notes.
    pub fn after(&self, length: f64) -> f32 {
        if !(length.is_finite() && length > 0.0) {
            return self.min_space;
        }
        // `length * 4` quarters; log2 of it is the number of doublings.
        let doublings = (length * 4.0).log2() as f32;
        let space = if doublings >= 0.0 {
            self.quarter * self.doubling_ratio.powf(doublings)
        } else {
            self.quarter * self.halving_ratio.powf(doublings)
        };
        if space.is_finite() {
            space.max(self.min_space)
        } else {
            self.min_space
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_notes_get_more_space_but_not_proportionally() {
        let spacing = Spacing::default();
        let quarter = spacing.after(0.25);
        let half = spacing.after(0.5);
        assert!((quarter - spacing.quarter).abs() < 1e-4);
        assert!(half > quarter && half < 2.0 * quarter);
        // Fast notes sit closer: a sixteenth gets less than half a quarter's space.
        let eighth = spacing.after(0.125);
        let sixteenth = spacing.after(0.0625);
        assert!(eighth < quarter && sixteenth < eighth);
        assert!(sixteenth < quarter / 2.0);
        assert_eq!(spacing.after(1.0 / 128.0), spacing.min_space);
        for odd in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(spacing.after(odd), spacing.min_space);
        }
    }
}
