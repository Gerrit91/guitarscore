//! Headless layout: turns the model plus settings into positioned draw operations (lines,
//! glyphs by SMuFL name, text, rectangles) with semantic color tokens. No GUI imports.
//!
//! The pipeline (`score.rs`), per track and then together:
//! 1. [`header`]: title block, credits, tuning and tempo.
//! 2. [`measure`]: every measure on its own, as columns of beats with natural spacing.
//!    This is the unit [`LayoutCache`] keeps between edits. With several tracks, each
//!    measure's columns are then lined up across them (`measure::align`).
//! 3. [`marks`]: section names, tempo changes, repeats, endings and dynamics, decided in
//!    order over the track (a tempo or dynamic is written where it changes).
//! 4. [`system`]: measures broken into lines and justified to the page width.
//! 5. Drawing: staff lines, clef, barlines and the measures' content, as [`DrawOp`]s.
//!
//! [`svg::to_svg`] renders the result for golden tests and the command line, and
//! [`pdf::to_pdf`] a layout on pages as a PDF with embedded fonts; the GUI draws the same
//! operations. One track ([`layout_track`]) or several ([`layout_tracks`], each system
//! stacking every track's staves with their beats lined up, see `score.rs`) is laid out
//! (standard notation, tab, or both per track; a percussion staff for drums), on one
//! endless page or on separate pages ([`LayoutOptions::page_height`]): pages are stacked
//! from top to bottom with a gap between them, and a system that does not fit moves to
//! the next page.

#![warn(clippy::arithmetic_side_effects)]

mod arrange;
/// ASCII tablature: a song's string tracks as text (File › Export › ASCII tab and
/// `gscore-cli dump`).
pub mod ascii_tab;
mod cache;
mod draw;
mod error;
mod glyph;
mod header;
mod highlights;
mod marks;
mod measure;
mod metrics;
mod movable;
mod music_font;
mod notation;
mod options;
mod ornaments;
mod outlines;
mod pages;
mod pdf;
mod place;
mod png;
mod score;
mod score_mark;
mod sheets;
mod staff;
mod svg;
mod system;
pub mod testing;
mod theme;

use std::sync::Arc;

use gscore_model::{MeasureView, Song, SongTextField, StaffIndex, TrackIndex};

// The golden tests open the files in `testdata/` with `gscore-io`; this marks the test-only
// dependency for the library test target's unused-dependency check.
#[cfg(test)]
use gscore_io as _;

pub use arrange::{ArrangedLine, CrowdedBars, CrowdedNotes};
pub use cache::LayoutCache;
pub use draw::{ColorToken, DrawOp, Point, Rect, TextAnchor, TextFont, ops_span};
pub use error::LayoutError;
pub use glyph::{Digit, Flag, Glyph};
use gscore_model::VoiceIndex;
pub use header::HeaderText;
pub use metrics::{EngravingDefaults, GlyphBox, MusicFont, TextMetrics};
pub use movable::{MarkEnd, MarkTag, MovableMark};
pub use music_font::MusicFontChoice;
pub use options::{EmptyStaves, LayoutOptions, NoteSpacing, Spacing};
pub use pdf::{PdfFonts, text_width, to_pdf, to_pdf_sheets};
pub use place::{BeatPlace, Hit, LineHit, MeasurePlace, Places, Reach, SystemPlace};
pub use png::{PNG_DPI, page_to_png};
pub use score::name_room;
pub use score_mark::{ScoreMark, ScoreMarkKind};
pub use sheets::{PagesPerSheet, Sheet, SheetPage, sheets};
pub use svg::{page_to_svg, to_svg, to_svg_with_music};
pub use theme::{Rgb, Theme};

use measure::MeasureLayout;
use notation::Notation;
use staff::Staff;

/// Space between the header and the first system's top line (room for measure numbers).
pub(crate) const HEADER_GAP: f32 = 4.0;
/// How far a repeat count ("x3") sits above the staff (to its baseline), like measure
/// numbers.
pub(crate) const MEASURE_NUMBER_RISE: f32 = 0.8;
/// Gap between a repeat count and the end repeat's barline.
pub(crate) const REPEAT_COUNT_GAP: f32 = 0.6;
/// Gap between two pages, in staff spaces.
pub const PAGE_GAP: f32 = 6.0;

/// The fonts layout measures with.
#[derive(Debug, Clone)]
pub struct Fonts {
    /// The SMuFL music font.
    pub music: MusicFont,
    /// The text font's metrics (fret numbers, titles).
    pub text: TextMetrics,
}

impl Fonts {
    /// The bundled fonts: Bravura and Noto Sans.
    pub fn bundled() -> Result<Self, LayoutError> {
        Self::with_music(MusicFontChoice::Bravura)
    }

    /// The bundled fonts with the music font `music`.
    pub fn with_music(music: MusicFontChoice) -> Result<Self, LayoutError> {
        Ok(Fonts {
            music: music.metrics()?,
            text: TextMetrics::NOTO_SANS,
        })
    }
}

/// A laid-out page.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Page width in staff spaces.
    pub width: f32,
    /// Height in staff spaces: of the endless page, or of all pages with the gaps between.
    pub height: f32,
    /// The pages, from top to bottom (one for the endless page).
    pub pages: Vec<Rect>,
    /// What to draw, in painting order.
    pub ops: Vec<DrawOp>,
    /// Where the systems, measures and beats of the primary track are (for the cursor and
    /// clicks).
    pub places: Places,
    /// The same for every track shown, top to bottom (one entry for a single track).
    pub tracks: Vec<TrackPlaces>,
    /// The song texts the header shows (title, artist, credits), with where they are, so a
    /// click can edit one in place.
    pub header_texts: Vec<HeaderText>,
    /// The marks a click can open an editor for (tempo marks, section names, time and key
    /// signatures, the header's tuning), with where they are.
    pub marks: Vec<ScoreMark>,
    /// The marks that can be moved by hand (letters, texts, dynamics, ...), with where they
    /// are.
    pub movable: Vec<MovableMark>,
    /// The bars the layout arranger's rules leave too little room for.
    pub crowded: Vec<CrowdedBars>,
    /// Their notes that stand too close together to read well.
    pub crowded_notes: Vec<CrowdedNotes>,
    /// How the layout arranger came to each line; empty for the screen, which has none.
    pub lines: Vec<ArrangedLine>,
}

/// Where one staff's systems, measures and beats are.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackPlaces {
    /// The track.
    pub track: TrackIndex,
    /// Which staff of it (0 is the track's own; a keyboard's treble).
    pub staff: StaffIndex,
    /// Its places.
    pub places: Places,
}

impl Layout {
    /// The places of `track`'s first staff, if it is shown.
    pub fn places_of(&self, track: TrackIndex) -> Option<&Places> {
        self.staff_places(track, StaffIndex::new(0))
    }

    /// The places of `staff` of `track`, if it is shown.
    pub fn staff_places(&self, track: TrackIndex, staff: StaffIndex) -> Option<&Places> {
        self.tracks
            .iter()
            .find(|t| t.track == track && t.staff == staff)
            .map(|t| &t.places)
    }

    /// The track and the beat and string under `point`: on the staves the point is on, or
    /// else the nearest staff's whose system it is near.
    pub fn hit(&self, point: Point) -> Option<(TrackIndex, Hit)> {
        self.hit_where(point, |places| places.hit(point))
    }

    /// The line or space of a notation staff under `point`, on the staff nearest to it: not
    /// where a tablature or another track's staves are nearer.
    pub fn line_at(&self, point: Point) -> Option<(TrackIndex, LineHit)> {
        let (away, track, hit) = self
            .tracks
            .iter()
            .filter_map(|t| {
                let (away, hit) = t.places.line_at(point)?;
                Some((away, t.track, hit))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let nearer = self
            .tracks
            .iter()
            .filter(|t| (t.track, t.staff) != (track, hit.staff))
            .filter_map(|t| t.places.distance(point))
            .any(|other| other < away);
        (!nearer).then_some((track, hit))
    }

    /// The header's song text under `point` (the title, the artist, a credit), if any.
    pub fn header_text_at(&self, point: Point) -> Option<SongTextField> {
        self.header_texts
            .iter()
            .find(|text| {
                point.x >= text.rect.origin.x
                    && point.x <= text.rect.origin.x + text.rect.width
                    && point.y >= text.rect.origin.y
                    && point.y <= text.rect.origin.y + text.rect.height
            })
            .map(|text| text.field)
    }

    /// The mark under `point` that a click can open an editor for, if any.
    pub fn mark_at(&self, point: Point) -> Option<ScoreMarkKind> {
        self.marks
            .iter()
            .find(|mark| mark.contains(point))
            .map(|mark| mark.kind)
    }

    /// Like [`Layout::hit`], but within `track` only and among beats of `voice` (a drag
    /// that selects beats).
    pub fn hit_in_voice(&self, point: Point, track: TrackIndex, voice: VoiceIndex) -> Option<Hit> {
        self.hit_in_voice_on(point, track, StaffIndex::new(0), voice)
    }

    /// Like [`Layout::hit_in_voice`], on `staff` of `track`.
    pub fn hit_in_voice_on(
        &self,
        point: Point,
        track: TrackIndex,
        staff: StaffIndex,
        voice: VoiceIndex,
    ) -> Option<Hit> {
        self.staff_places(track, staff)?.hit_in_voice(point, voice)
    }

    fn hit_where(
        &self,
        point: Point,
        hit: impl Fn(&Places) -> Option<Hit>,
    ) -> Option<(TrackIndex, Hit)> {
        self.tracks
            .iter()
            .filter_map(|t| Some((t.track, t.places.distance(point)?, hit(&t.places)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(track, _, hit)| (track, hit))
    }
}

/// What every layout step needs: settings, fonts and the staff's geometry.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Context<'a> {
    pub(crate) options: &'a LayoutOptions,
    pub(crate) fonts: &'a Fonts,
    /// The tab staff.
    pub(crate) staff: Staff,
    /// Standard notation above the tab, if shown for this track.
    pub(crate) notation: Option<Notation<'a>>,
    /// Whether the track shows a slash-notation staff (rhythm slashes, no pitches).
    pub(crate) slash: bool,
    /// Whether the track shows its tab.
    pub(crate) show_tab: bool,
}

impl Context<'_> {
    /// [`fitted`] with this layout's options and fonts.
    pub(crate) fn fitted(&self, text: &str, size: f32) -> (f32, f32) {
        fitted(text, size, self.options, self.fonts)
    }

    /// Whether the tab carries the rhythm (stems, beams, flags) under it: when no
    /// notation or slash staff shows it, as Guitar Pro does, or beside standard notation
    /// where the song asks for it.
    pub(crate) fn tab_rhythm(&self) -> bool {
        self.show_tab && !self.slash && (self.notation.is_none() || self.options.tab_rhythm)
    }

    /// Whether the tab writes its tuplets itself: with its rhythm, or without notation.
    pub(crate) fn tab_tuplets(&self) -> bool {
        self.notation.is_none() || self.tab_rhythm()
    }
}

/// The font size, at most `size`, and the width of `text` between the page's margins.
pub(crate) fn fitted(text: &str, size: f32, options: &LayoutOptions, fonts: &Fonts) -> (f32, f32) {
    let (width, line) = (fonts.text.width(text, size), options.line_width());
    if width > line && line > 0.0 {
        (size * line / width, line)
    } else {
        (size, width)
    }
}

/// Lays out `track` of `song` on its own (its notation and tab staves, as the track shows
/// them).
pub fn layout_track(
    song: &Song,
    track: TrackIndex,
    options: &LayoutOptions,
    fonts: &Fonts,
) -> Result<Layout, LayoutError> {
    layout_tracks(song, &[track], track, options, fonts)
}

/// Lays out several tracks of `song` together: each system stacks the staves of every
/// track in `tracks` (top to bottom), with their beats lined up. [`Layout::places`] are
/// `primary`'s (the first track's if it is not among them); [`Layout::tracks`] has every
/// track's.
pub fn layout_tracks(
    song: &Song,
    tracks: &[TrackIndex],
    primary: TrackIndex,
    options: &LayoutOptions,
    fonts: &Fonts,
) -> Result<Layout, LayoutError> {
    score::layout_with(
        song,
        tracks,
        primary,
        options,
        fonts,
        &mut |track, staff, measure, bar, ctx| {
            let scale = song.measure_scale(track, staff, measure.index());
            MeasureLayout::new(measure, &bar, scale, ctx).map(Arc::new)
        },
        &mut |_, column| measure::align(column, &options.spacing),
    )
}

/// Lines up measure `index` (its layout in each shown track, top to bottom) across the
/// tracks: [`measure::align`], or a cache of it.
type AlignSource<'s> = dyn FnMut(usize, &[Arc<MeasureLayout>]) -> Vec<Arc<MeasureLayout>> + 's;

/// Lays out one measure: its track, its staff, the measure, what it depends on besides, and
/// the context.
type MeasureSource<'s> = dyn FnMut(
        TrackIndex,
        StaffIndex,
        MeasureView<'_>,
        measure::BarContext,
        &Context<'_>,
    ) -> Result<Arc<MeasureLayout>, LayoutError>
    + 's;
