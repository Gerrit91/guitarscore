//! Editing the page setup, line and page breaks, and the bars per line.

use gscore_gp::LineBreak;
use gscore_gp::page::{
    HEADER_FOOTER_COPYRIGHT, HEADER_FOOTER_PAGE_NUMBER, HEADER_FOOTER_RUNNING_HEADER,
    PAGE_LINE_SIZES, PageAlign, PageLine, PageLineKind,
};

use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::page::{BarNumbers, MAX_BARS_PER_SYSTEM, Margins, PageSetup, SystemBreak, TabRhythm};
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;

/// The page setup as Guitar Pro stores it: `setup` written into `gp` (its texts stay).
pub(crate) fn store(setup: &PageSetup, gp: &mut gscore_gp::page::PageSetup) {
    gp.page_size.x = setup.width_mm;
    gp.page_size.y = setup.height_mm;
    gp.page_margin.top = setup.margins.top;
    gp.page_margin.right = setup.margins.right;
    gp.page_margin.bottom = setup.margins.bottom;
    gp.page_margin.left = setup.margins.left;
    gp.score_size_proportion = f32::from(setup.scale_percent) / 100.0;
    gp.tab_rhythm = setup.tab_rhythm;
    gp.chord_list = setup.chord_list;
    gp.bar_numbers = match setup.bar_numbers {
        BarNumbers::All => 0,
        BarNumbers::EachLine => 1,
        BarNumbers::None => 2,
    };
    gp.hide_dynamics = !setup.dynamics;
    gp.hide_slide_text = !setup.slide_text;
    gp.concert_tone = setup.concert_tone;
    gp.standard_reading = setup.standard_reading;
    gp.tab_voices = setup.tab_voices.map(|place| match place {
        TabRhythm::Above => 0,
        TabRhythm::Below => 1,
        TabRhythm::Hidden => 2,
    });
    gp.first_indent = i32::from(setup.first_indent_mm);
    gp.line_space = i32::from(setup.line_space_percent).saturating_sub(100);
    for (on, bit) in [
        (setup.page_numbers, HEADER_FOOTER_PAGE_NUMBER),
        (setup.copyright, HEADER_FOOTER_COPYRIGHT),
        (setup.running_header, HEADER_FOOTER_RUNNING_HEADER),
    ] {
        if on {
            gp.header_and_footer |= bit;
        } else {
            gp.header_and_footer &= !bit;
        }
    }
}

/// The page setup in `gp`, as stored (not checked).
pub(crate) fn load(gp: &gscore_gp::page::PageSetup) -> PageSetup {
    PageSetup {
        width_mm: gp.page_size.x,
        height_mm: gp.page_size.y,
        margins: Margins {
            top: gp.page_margin.top,
            right: gp.page_margin.right,
            bottom: gp.page_margin.bottom,
            left: gp.page_margin.left,
        },
        scale_percent: percent(gp.score_size_proportion),
        page_numbers: gp.header_and_footer & HEADER_FOOTER_PAGE_NUMBER != 0,
        copyright: gp.header_and_footer & HEADER_FOOTER_COPYRIGHT != 0,
        running_header: gp.header_and_footer & HEADER_FOOTER_RUNNING_HEADER != 0,
        tab_rhythm: gp.tab_rhythm,
        chord_list: gp.chord_list,
        bar_numbers: match gp.bar_numbers {
            1 => BarNumbers::EachLine,
            2 => BarNumbers::None,
            _ => BarNumbers::All,
        },
        dynamics: !gp.hide_dynamics,
        slide_text: !gp.hide_slide_text,
        concert_tone: gp.concert_tone,
        standard_reading: gp.standard_reading,
        tab_voices: gp.tab_voices.map(|place| match place {
            0 => TabRhythm::Above,
            2 => TabRhythm::Hidden,
            _ => TabRhythm::Below,
        }),
        first_indent_mm: u16::try_from(gp.first_indent).unwrap_or(0),
        line_space_percent: u16::try_from(gp.line_space.saturating_add(100)).unwrap_or(0),
    }
}

/// A score size factor in whole percent (odd values give 100, to be checked later).
fn percent(proportion: f32) -> u16 {
    let value = (proportion * 100.0).round();
    if value.is_finite() && (0.0..=f32::from(u16::MAX)).contains(&value) {
        // In range of u16 (checked just above), so the cast cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let value = value as u16;
        value
    } else {
        100
    }
}

pub(crate) fn line_break(kind: SystemBreak) -> LineBreak {
    match kind {
        SystemBreak::None => LineBreak::None,
        SystemBreak::Line => LineBreak::Break,
        SystemBreak::Page => LineBreak::Page,
        SystemBreak::Keep => LineBreak::Protect,
    }
}

/// Where Guitar Pro's systems layout (the bars of each line) starts new lines in a song of
/// `count` measures. Nothing is forced without a layout, past its end or after a value that
/// is no bar count.
pub(crate) fn line_starts(layout: Option<&str>, count: usize) -> Vec<bool> {
    let mut breaks = vec![false; count];
    let mut at = 0_usize;
    for bars in layout.unwrap_or_default().split_whitespace() {
        let Some(bars) = bars.parse::<usize>().ok().filter(|bars| *bars > 0) else {
            break;
        };
        at = at.saturating_add(bars);
        match breaks.get_mut(at) {
            Some(slot) => *slot = true,
            None => break,
        }
    }
    breaks
}

/// Keeps the multitrack line breaks on their bars while measures are inserted, removed or
/// moved: `edit` does to the breaks (one per measure, `count` before the edit) what the edit
/// does to the measures. Gives the layout as it was, for undo. A break that ends up on the
/// first measure is dropped: that one always starts the score.
pub(super) fn move_score_breaks(
    song: &mut gscore_gp::Song,
    count: usize,
    edit: impl FnOnce(&mut Vec<bool>),
) -> Option<String> {
    let previous = song.score_systems_layout.clone();
    if previous.is_some() {
        let mut breaks = line_starts(previous.as_deref(), count);
        edit(&mut breaks);
        song.score_systems_layout = systems_layout(&breaks);
    }
    previous
}

/// Line starts as Guitar Pro's systems layout, the bars of each line (`"4 4 2"`); `None`
/// without a break.
pub(crate) fn systems_layout(breaks: &[bool]) -> Option<String> {
    let starts: Vec<usize> = breaks
        .iter()
        .enumerate()
        .filter(|&(index, &on)| index > 0 && on)
        .map(|(index, _)| index)
        .collect();
    if starts.is_empty() {
        return None;
    }
    let mut from = 0_usize;
    let counts: Vec<String> = starts
        .into_iter()
        .chain(std::iter::once(breaks.len()))
        .map(|start| {
            let count = start.saturating_sub(from);
            from = start;
            count.to_string()
        })
        .collect();
    Some(counts.join(" "))
}

pub(crate) fn system_break(value: &LineBreak) -> SystemBreak {
    match value {
        LineBreak::Break => SystemBreak::Line,
        LineBreak::Page => SystemBreak::Page,
        LineBreak::Protect => SystemBreak::Keep,
        LineBreak::None => SystemBreak::None,
    }
}

impl Song {
    /// Where lines start when every track is shown together (Guitar Pro's multitrack
    /// layout, kept apart from each track's own breaks): one entry per measure, `true` where
    /// a new line starts. Without such a layout (or past its end) nothing is forced.
    pub fn score_line_breaks(&self) -> Vec<bool> {
        line_starts(
            self.inner().score_systems_layout.as_deref(),
            self.measure_count(),
        )
    }

    /// Starts a new line at `measure` (not the first) when every track is shown together,
    /// or removes that break; each track's own breaks stay as they are. Undone like any
    /// edit.
    pub fn set_score_line_break(
        &mut self,
        measure: MeasureIndex,
        on: bool,
    ) -> Result<Change, ModelError> {
        if measure.get() >= self.measure_count() {
            return Err(ModelError::Invalid(format!("{measure}: no such measure")));
        }
        if measure.get() == 0 && on {
            return Err(ModelError::Invalid(
                "the first measure always starts the score".to_owned(),
            ));
        }
        let mut breaks = self.score_line_breaks();
        if let Some(slot) = breaks.get_mut(measure.get()) {
            *slot = on;
        }
        let layout = systems_layout(&breaks);
        self.edit_metadata(|inner| {
            let previous = std::mem::replace(&mut inner.score_systems_layout, layout);
            Ok(Change {
                kind: ChangeKind::ScoreLineBreaks { previous },
            })
        })
    }

    /// How the song is printed, with odd values from a file moved into range.
    pub fn page_setup(&self) -> PageSetup {
        load(&self.inner().page_setup).sanitized()
    }

    /// How a line around the music (the title, the page number, ...) is written.
    pub fn page_line(&self, kind: PageLineKind) -> PageLine {
        self.inner().page_line(kind)
    }

    /// The text of a page's line with the song's information filled in, page numbers aside
    /// ([`PageLine::fill_page_number`]); `None` if there is nothing to write.
    pub fn fill_page_text(&self, text: &str) -> Option<String> {
        self.inner().fill_page_text(text)
    }

    /// The lines around the music that are not as Guitar Pro has them, in words; empty for
    /// most songs. Leaves out the switches the page setup has.
    pub fn page_texts(&self) -> String {
        let lines = PageLineKind::ALL.into_iter().filter_map(|kind| {
            let line = self.page_line(kind);
            let (name, switched) = match kind {
                PageLineKind::Title => ("title", true),
                PageLineKind::Subtitle => ("subtitle", true),
                PageLineKind::Artist => ("artist", true),
                PageLineKind::Album => ("album", true),
                PageLineKind::Words => ("words", true),
                PageLineKind::Music => ("music", true),
                PageLineKind::WordsAndMusic => ("words and music", true),
                PageLineKind::TabAuthor => ("tab author", !line.shown),
                PageLineKind::Copyright => ("copyright", false),
                PageLineKind::PageNumber => ("page number", false),
                PageLineKind::LaterPageNumber => ("later page numbers", false),
                PageLineKind::RunningHeader => ("running header", false),
            };
            let mut said = Vec::new();
            if let Some(text) = line.text {
                said.push(format!("\"{}\"", text.trim().replace('\n', " / ")));
            }
            match line.align {
                Some(PageAlign::Left) => said.push("left".to_owned()),
                Some(PageAlign::Center) => said.push("centered".to_owned()),
                Some(PageAlign::Right) => said.push("right".to_owned()),
                None => {}
            }
            if let Some(size) = line.size {
                said.push(format!("{} pt", f32::from(size) / 10.0));
            }
            match line.bold {
                Some(true) => said.push("bold".to_owned()),
                Some(false) => said.push("not bold".to_owned()),
                None => {}
            }
            if kind == PageLineKind::TabAuthor && line.shown {
                said.push("shown".to_owned());
            } else if switched && !line.shown && kind != PageLineKind::TabAuthor {
                said.push("hidden".to_owned());
            }
            (!said.is_empty()).then(|| format!("{name} {}", said.join(" ")))
        });
        lines.collect::<Vec<_>>().join(", ")
    }

    /// Sets how the song is printed (checked with [`PageSetup::check`]).
    pub fn set_page_setup(&mut self, setup: PageSetup) -> Result<Change, ModelError> {
        setup.check()?;
        self.edit_metadata(|inner| {
            let previous = inner.page_setup.clone();
            store(&setup, &mut inner.page_setup);
            Ok(Change {
                kind: ChangeKind::PageSetup {
                    previous: Box::new(previous),
                },
            })
        })
    }

    /// Whether `line` can be line `kind` of a page.
    pub fn check_page_line(kind: PageLineKind, line: &PageLine) -> Result<(), ModelError> {
        let (low, high) = PAGE_LINE_SIZES;
        if let Some(size) = line.size
            && !(low..=high).contains(&size)
        {
            let point = |tenths: u16| f32::from(tenths) / 10.0;
            return Err(ModelError::Invalid(format!(
                "a font of {} points (supported: {} to {})",
                point(size),
                point(low),
                point(high)
            )));
        }
        let text = line.text.as_deref().unwrap_or_default();
        if text.chars().count() > crate::MAX_SONG_TEXT_CHARS {
            let max = crate::MAX_SONG_TEXT_CHARS;
            return Err(ModelError::Invalid(format!(
                "a page's line is longer than {max} characters"
            )));
        }
        let lines = if kind == PageLineKind::Copyright {
            2
        } else {
            1
        };
        if text.trim().lines().count() > lines {
            return Err(ModelError::Invalid(format!(
                "more than {lines} line{} of text",
                if lines == 1 { "" } else { "s" }
            )));
        }
        Ok(())
    }

    /// Writes a line around the music as `line` has it; the page number's stands for every
    /// page's.
    pub fn set_page_line(
        &mut self,
        kind: PageLineKind,
        line: &PageLine,
    ) -> Result<Change, ModelError> {
        Self::check_page_line(kind, line)?;
        self.edit_metadata(|inner| {
            let previous = Box::new(inner.set_page_line(kind, line));
            Ok(Change {
                kind: ChangeKind::PageLine { previous },
            })
        })
    }

    /// Makes measure `measure` of `track` start a new line or page, stay on the line of the
    /// measure before it, or neither. The first measure cannot: it starts the score.
    pub fn set_system_break(
        &mut self,
        track: TrackIndex,
        measure: MeasureIndex,
        kind: SystemBreak,
    ) -> Result<Change, ModelError> {
        if measure.get() == 0 && kind != SystemBreak::None {
            return Err(ModelError::Invalid(
                "the first measure always starts the score".to_owned(),
            ));
        }
        self.edit_track_settings(|inner| {
            let slot = track_mut(inner, track)?
                .measures
                .get_mut(measure.get())
                .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
            let previous = std::mem::replace(&mut slot.line_break, line_break(kind));
            Ok(Change {
                kind: ChangeKind::SystemBreak {
                    track,
                    measure,
                    previous,
                },
            })
        })
    }

    /// Puts at most `bars` measures on a line of `track` (1 to 32), or `None` for as many
    /// as fit.
    pub fn set_bars_per_system(
        &mut self,
        track: TrackIndex,
        bars: Option<u8>,
    ) -> Result<Change, ModelError> {
        if let Some(bars) = bars
            && !(1..=MAX_BARS_PER_SYSTEM).contains(&bars)
        {
            return Err(ModelError::Invalid(format!(
                "{bars} bars per line is outside 1 to {MAX_BARS_PER_SYSTEM}"
            )));
        }
        self.edit_track_settings(|inner| {
            let slot = &mut track_mut(inner, track)?.bars_per_system;
            let previous = std::mem::replace(slot, bars);
            Ok(Change {
                kind: ChangeKind::BarsPerSystem { track, previous },
            })
        })
    }

    /// Puts `bars` measures on every line from measure `from` on, which starts one: of
    /// `track`, or with `None` of all tracks shown together. `None` bars clears the lines
    /// there instead: as many as fit. Page breaks stay, and lines are counted from them.
    ///
    /// A track's measures between the line starts are kept with the one before them, so a line
    /// is squeezed to hold them all. Its bars per line would cut longer lines: the measures
    /// before `from` then get breaks in its place.
    pub fn set_lines_from(
        &mut self,
        track: Option<TrackIndex>,
        from: MeasureIndex,
        bars: Option<u8>,
    ) -> Result<Change, ModelError> {
        let count = self.measure_count();
        if from.get() >= count {
            return Err(ModelError::Invalid(format!("{from}: no such measure")));
        }
        if let Some(bars) = bars
            && !(1..=MAX_BARS_PER_SYSTEM).contains(&bars)
        {
            return Err(ModelError::Invalid(format!(
                "{bars} bars per line is outside 1 to {MAX_BARS_PER_SYSTEM}"
            )));
        }
        let own_breaks = |song: &Song, track: TrackIndex| -> Vec<SystemBreak> {
            song.track(track).map_or_else(Vec::new, |view| {
                view.measures()
                    .map(|measure| measure.system_break())
                    .collect()
            })
        };
        let Some(track) = track else {
            let mut pages = vec![false; count];
            for track in 0..self.track_count() {
                let own = own_breaks(self, TrackIndex::new(track));
                for (page, own) in pages.iter_mut().zip(own) {
                    *page |= own == SystemBreak::Page;
                }
            }
            let mut breaks = self.score_line_breaks();
            let starts = line_plan(&pages, from.get(), bars);
            for (slot, start) in breaks.iter_mut().zip(starts).skip(from.get()) {
                *slot = start;
            }
            let layout = systems_layout(&breaks);
            return self.edit_metadata(|inner| {
                let previous = std::mem::replace(&mut inner.score_systems_layout, layout);
                Ok(Change {
                    kind: ChangeKind::ScoreLineBreaks { previous },
                })
            });
        };
        let limit = self
            .track(track)
            .ok_or_else(|| ModelError::Invalid(format!("{track}: no such track")))?
            .bars_per_system();
        let mut breaks = own_breaks(self, track);
        let is_page = |kind: &SystemBreak| *kind == SystemBreak::Page;
        let pages: Vec<bool> = breaks.iter().map(is_page).collect();
        let cut = limit.filter(|limit| bars.is_none_or(|bars| *limit < bars));
        if let Some(limit) = cut {
            let mut held = 0_u8;
            for (index, slot) in breaks.iter_mut().enumerate().take(from.get()) {
                let starts = matches!(slot, SystemBreak::Line | SystemBreak::Page);
                if index == 0 || starts {
                    held = 0;
                } else if held >= limit && *slot == SystemBreak::None {
                    *slot = SystemBreak::Line;
                    held = 0;
                }
                held = held.saturating_add(1);
            }
        }
        let starts = line_plan(&pages, from.get(), bars);
        let later = breaks.iter_mut().zip(starts).enumerate().skip(from.get());
        for (index, (slot, start)) in later {
            if *slot == SystemBreak::Page || index == 0 {
                continue;
            }
            *slot = match bars {
                _ if start => SystemBreak::Line,
                Some(_) => SystemBreak::Keep,
                None => SystemBreak::None,
            };
        }
        let mut changes = Vec::new();
        if cut.is_some() {
            changes.push(self.set_bars_per_system(track, None)?);
        }
        let before = own_breaks(self, track);
        for (index, (new, old)) in breaks.into_iter().zip(before).enumerate() {
            if new != old {
                changes.push(self.set_system_break(track, MeasureIndex::new(index), new)?);
            }
        }
        Ok(Change::batch(changes))
    }
}

/// Which measures start a line when measure `from` does and every line after it holds `bars`
/// (`None`: only `from` does), counted anew from every page break in `pages`.
fn line_plan(pages: &[bool], from: usize, bars: Option<u8>) -> Vec<bool> {
    let mut held = 0_u8;
    let plan = pages.iter().enumerate().map(|(index, page)| {
        if index < from || index == 0 {
            held = 1;
            return false;
        }
        let starts = index == from || *page || bars.is_some_and(|bars| held >= bars);
        held = if starts { 1 } else { held.saturating_add(1) };
        starts
    });
    plan.collect()
}
