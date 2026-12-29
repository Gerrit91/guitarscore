//! A few bars of a song on their own: as a song, and as a picture to pass on.

use gscore_layout::{DrawOp, Fonts, Layout, LayoutOptions, Point, Rect, TextAnchor, TextFont};
use gscore_model::{MeasureIndex, Song, TrackIndex};

use crate::tasks::PrintedScore;

/// The paper around the picture's drawing, in staff spaces.
const PAPER: f32 = 1.5;

/// `song` cut down to its bars `start..=end`, starting at the tempo in effect at `start`.
pub(crate) fn bars_copy(song: &Song, start: usize, end: usize) -> Result<Song, String> {
    let count = song.measure_count();
    if start > end || end >= count {
        return Err("the bars are not in this version".to_owned());
    }
    let tempo = song.tempo_at(MeasureIndex::new(start));
    let mut copy = song.clone();
    while copy.measure_count() > end.saturating_add(1) {
        let last = copy.measure_count().saturating_sub(1);
        let _ = copy
            .delete_measure(MeasureIndex::new(last))
            .map_err(|error| error.to_string())?;
    }
    for _ in 0..start {
        let _ = copy
            .delete_measure(MeasureIndex::new(0))
            .map_err(|error| error.to_string())?;
    }
    let _ = copy.set_tempo(tempo).map_err(|error| error.to_string())?;
    Ok(copy)
}

/// The bars `start..=end` of `song` as a PNG image, laid out as `score` says but alone: no
/// title and no page around them, numbered as in the song.
pub(crate) fn bars_png(
    song: &Song,
    score: &PrintedScore,
    (start, end): (usize, usize),
) -> Result<Vec<u8>, String> {
    let copy = bars_copy(song, start, end)?;
    let tracks: Vec<TrackIndex> = score.tracks.iter().copied().map(TrackIndex::new).collect();
    let first = *tracks
        .first()
        .ok_or_else(|| "there is no track to show".to_owned())?;
    let options = LayoutOptions {
        page_height: None,
        page_numbers: false,
        copyright: false,
        running_header: false,
        chord_list: false,
        header: false,
        first_indent: 0.0,
        // The song's lines are other bars': these fill theirs.
        ignore_bars_per_system: true,
        line_scope: None,
        measure_number_offset: score.options.measure_number_offset.saturating_add(start),
        // A tempo change on the first of them is marked, as in the whole song.
        tempo_before: start
            .checked_sub(1)
            .map(|before| song.tempo_at(MeasureIndex::new(before))),
        goes_on: end.saturating_add(1) < song.measure_count(),
        ..score.options.clone()
    };
    let fonts = Fonts::with_music(score.music).map_err(|error| error.to_string())?;
    let mut layout = gscore_layout::layout_tracks(&copy, &tracks, first, &options, &fonts)
        .map_err(|error| error.to_string())?;
    let drawn = drawn(&layout, &fonts).ok_or_else(|| "there is nothing to draw".to_owned())?;
    layout.pages = vec![drawn];
    gscore_layout::page_to_png(
        &layout,
        0,
        &gscore_layout::Theme::LIGHT,
        options.staff_space_mm,
        gscore_layout::PNG_DPI,
        score.transparent,
        &gscore_layout::PdfFonts::with_music(score.music),
    )
    .map_err(|error| error.to_string())
}

/// What `layout` draws on, with [`PAPER`] around it.
fn drawn(layout: &Layout, fonts: &Fonts) -> Option<Rect> {
    let (top, bottom) = gscore_layout::ops_span(&layout.ops, &fonts.music)?;
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for op in &layout.ops {
        let (from, to) = match op {
            DrawOp::Line { from, to, .. }
            | DrawOp::Curve { from, to, .. }
            | DrawOp::Slur { from, to, .. } => (from.x.min(to.x), from.x.max(to.x)),
            DrawOp::Rect { rect, .. } => (rect.origin.x, rect.origin.x + rect.width),
            DrawOp::Text {
                text,
                at,
                size,
                font,
                anchor,
                ..
            } => {
                // Bold letters are a little wider than the metrics known here.
                let bold = if *font == TextFont::Bold { 1.1 } else { 1.0 };
                let width = fonts.text.width(text, *size) * bold;
                let start = match anchor {
                    TextAnchor::Start => at.x,
                    TextAnchor::Middle => at.x - width / 2.0,
                    TextAnchor::End => at.x - width,
                };
                (start, start + width)
            }
            // Centered on its own line, half of the letters' height to each side.
            DrawOp::VerticalText { at, size, .. } => (at.x - size, at.x),
            DrawOp::Glyph { at, .. } => (at.x, at.x),
            DrawOp::Polygon { points, .. } => points
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(from, to), point| {
                    (from.min(point.x), to.max(point.x))
                }),
            DrawOp::Mark(_) => continue,
        };
        left = left.min(from);
        right = right.max(to);
    }
    (left < right).then(|| Rect {
        origin: Point::new(left - PAPER, top - PAPER),
        width: right - left + 2.0 * PAPER,
        height: bottom - top + 2.0 * PAPER,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use gscore_layout::MusicFontChoice;
    use gscore_model::testing;

    use super::*;

    /// The picture's width and height, from the image's header.
    fn size(png: &[u8]) -> (u32, u32) {
        assert!(png.starts_with(b"\x89PNG"));
        let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
        (number(16), number(20))
    }

    #[test]
    fn the_picture_of_a_few_bars_is_only_as_large_as_they_are() {
        let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 40).unwrap();
        let score = |tracks: Vec<usize>| PrintedScore {
            tracks,
            options: LayoutOptions::default()
                .with_page_setup(&song.page_setup())
                .on_pages(),
            music: MusicFontChoice::Bravura,
            transparent: false,
        };
        let one = size(&bars_png(&song, &score(vec![0]), (4, 4)).unwrap());
        let two = size(&bars_png(&song, &score(vec![0]), (4, 5)).unwrap());
        let both = size(&bars_png(&song, &score(vec![0, 1]), (4, 4)).unwrap());
        let many = size(&bars_png(&song, &score(vec![0]), (4, 35)).unwrap());
        assert!(two.0 > one.0, "{one:?} {two:?}");
        assert!(both.1 > one.1, "a staff more: {one:?} {both:?}");
        assert!(many.1 > 2 * one.1, "over several lines: {one:?} {many:?}");
        // Never wider than the paper, 210 mm at 300 dots per inch.
        assert!(many.0 <= 2481, "{many:?}");
        assert!(bars_png(&song, &score(vec![0]), (39, 40)).is_err());
        // Without the paper it is another picture of the same size.
        let paper = bars_png(&song, &score(vec![0]), (4, 4)).unwrap();
        let clear = PrintedScore {
            transparent: true,
            ..score(vec![0])
        };
        let clear = bars_png(&song, &clear, (4, 4)).unwrap();
        assert_eq!(size(&clear), one);
        assert_ne!(clear, paper);
    }
}
