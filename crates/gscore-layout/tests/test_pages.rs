//! Separate pages: systems flow onto A4 pages stacked with a gap, never across a page's
//! bottom margin, with "Page n/N" on each; the endless page stays one page.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{
    DrawOp, Fonts, LayoutCache, LayoutOptions, PAGE_GAP, Rect, TextAnchor, layout_track,
};
use gscore_model::TrackIndex;
use gscore_model::testing::{self, GUITAR_6, TestNote};

fn paged() -> LayoutOptions {
    LayoutOptions::default().on_pages()
}

fn page_of(pages: &[Rect], y: f32) -> Option<usize> {
    pages
        .iter()
        .position(|page| y >= page.origin.y && y <= page.origin.y + page.height)
}

fn page_numbers(ops: &[DrawOp]) -> Vec<String> {
    ops.iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } if text.starts_with("Page ") => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// A very high note stands above its staff with ledger lines: the system (and so the page)
/// must make room for it above the staff, or the note runs into the header, a row of marks
/// or the system before.
#[test]
fn a_high_note_above_the_top_staff_takes_its_room() {
    let fonts = Fonts::bundled().unwrap();
    let options = LayoutOptions::default();
    let layout = |fret: u8| {
        let song = testing::song_with_notes(&[(4, &[TestNote::new(1, fret)])]).unwrap();
        layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap()
    };
    // A note just above the staff (F4) needs no more room than the staff itself; E8, 48
    // frets up, stands ten staff spaces above it.
    let low = layout(1);
    let high = layout(48);
    assert!(
        high.height > low.height + 5.0,
        "the system grew from {} to {}",
        low.height,
        high.height
    );
}

#[test]
fn a_long_song_flows_onto_pages_that_keep_their_margins() {
    let song = testing::song(&[GUITAR_6], 200).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let options = paged();
    let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
    let page_height = options.page_height.unwrap();
    assert!(layout.pages.len() > 1, "{} pages", layout.pages.len());
    // Pages stack from the top with a gap; the layout is exactly as tall as all of them.
    for (index, page) in layout.pages.iter().enumerate() {
        let expected = index as f32 * (page_height + PAGE_GAP);
        assert!(
            (page.origin.y - expected).abs() < 1e-3,
            "page {index} at {}",
            page.origin.y
        );
        assert!((page.height - page_height).abs() < 1e-3);
        assert!((page.width - options.page_width).abs() < 1e-3);
    }
    let last = layout.pages.last().unwrap();
    assert!((layout.height - (last.origin.y + last.height)).abs() < 1e-3);
    // Every system lies inside one page, clear of the bottom margin.
    for system in &layout.places.systems {
        let page = page_of(&layout.pages, system.top)
            .unwrap_or_else(|| panic!("system at {} is between pages", system.top));
        let page = layout.pages[page];
        let bottom = system.tab_top + 5.0 * system.string_spacing;
        assert!(
            bottom <= page.origin.y + page.height - options.margin_bottom,
            "a system ends at {bottom}, below the margin of the page at {}",
            page.origin.y
        );
    }
    // Every page has systems, and every page its number.
    for index in 0..layout.pages.len() {
        assert!(
            layout
                .places
                .systems
                .iter()
                .any(|system| page_of(&layout.pages, system.top) == Some(index)),
            "page {index} is empty"
        );
    }
    let count = layout.pages.len();
    let expected: Vec<String> = (1..=count).map(|n| format!("Page {n}/{count}")).collect();
    assert_eq!(page_numbers(&layout.ops), expected);
}

#[test]
fn the_endless_page_is_one_page_without_numbers() {
    let song = testing::song(&[GUITAR_6], 200).unwrap();
    let layout = common::layout(&song, 0);
    assert_eq!(layout.pages.len(), 1);
    assert!((layout.pages[0].height - layout.height).abs() < 1e-3);
    assert!(page_numbers(&layout.ops).is_empty());
}

#[test]
fn a_short_song_fills_one_whole_page() {
    let song = testing::song(&[GUITAR_6], 2).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let options = paged();
    let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
    assert_eq!(layout.pages.len(), 1);
    assert!((layout.height - options.page_height.unwrap()).abs() < 1e-3);
    assert_eq!(page_numbers(&layout.ops), ["Page 1/1"]);
}

#[test]
fn switching_to_pages_keeps_the_measure_cache() {
    let song = testing::song(&[GUITAR_6], 40).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let mut cache = LayoutCache::default();
    let endless = cache
        .layout(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts)
        .unwrap();
    assert_eq!(cache.laid_out(), 40);
    let on_pages = cache
        .layout(&song, TrackIndex::new(0), &paged(), &fonts)
        .unwrap();
    assert_eq!(cache.laid_out(), 0, "no measure is laid out again");
    // The same systems, only placed on pages.
    assert_eq!(endless.places.systems.len(), on_pages.places.systems.len());
    assert_eq!(
        endless.places.measures.len(),
        on_pages.places.measures.len()
    );
    // Another paper, margins or score size only re-breaks lines (the page setup preview
    // relies on it).
    let landscape = gscore_model::PageSetup {
        margins: gscore_model::Margins {
            left: 25,
            ..gscore_model::PageSetup::default().margins
        },
        scale_percent: 80,
        ..gscore_model::PageSetup::default().turned()
    };
    let turned = cache
        .layout(
            &song,
            TrackIndex::new(0),
            &LayoutOptions::default()
                .with_page_setup(&landscape)
                .on_pages(),
            &fonts,
        )
        .unwrap();
    assert_eq!(cache.laid_out(), 0, "no measure is laid out again");
    assert!(
        turned.places.systems.len() < on_pages.places.systems.len(),
        "wider lines"
    );
}

#[test]
fn odd_page_heights_fall_back_to_the_endless_page() {
    let song = testing::song(&[GUITAR_6], 20).unwrap();
    let fonts = Fonts::bundled().unwrap();
    for height in [0.0, -5.0, f32::NAN, f32::INFINITY, 1.0] {
        let options = LayoutOptions {
            page_height: Some(height),
            ..LayoutOptions::default()
        };
        let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
        assert_eq!(layout.pages.len(), 1, "page height {height}");
        assert!(layout.height.is_finite());
    }
}

#[test]
fn a_tiny_page_still_takes_one_system_each() {
    // A page that fits less than one system: each system gets its own page, none is lost.
    let song = testing::song(&[GUITAR_6], 60).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let options = LayoutOptions {
        page_height: Some(
            LayoutOptions::default().margin_top + LayoutOptions::default().margin_bottom + 1.0,
        ),
        ..LayoutOptions::default()
    };
    let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
    assert_eq!(layout.pages.len(), layout.places.systems.len());
}

/// Every staff of every track in `layout`, as (track, system, top, bottom).
fn staves(layout: &gscore_layout::Layout) -> Vec<(usize, usize, f32, f32)> {
    layout
        .tracks
        .iter()
        .enumerate()
        .flat_map(|(track, places)| {
            places
                .places
                .systems
                .iter()
                .enumerate()
                .map(move |(system, place)| (track, system, place.top, place.tab_bottom()))
        })
        .collect()
}

#[test]
fn a_system_taller_than_a_page_goes_on_over_the_next_pages() {
    // Sixteen guitars with notation and tab stack far taller than an A4 page.
    let tunings = vec![GUITAR_6; 16];
    let song = testing::song(&tunings, 12).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let options = paged();
    let tracks: Vec<TrackIndex> = (0..16).map(TrackIndex::new).collect();
    let layout = gscore_layout::layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
    let bottom_margin = options.margin_bottom;
    let staves = staves(&layout);
    // No staff runs off its page or into the bottom margin.
    for &(track, system, top, bottom) in &staves {
        let page = page_of(&layout.pages, top)
            .unwrap_or_else(|| panic!("track {track} system {system} is on no page"));
        let rect = layout.pages[page];
        assert!(
            bottom <= rect.origin.y + rect.height - bottom_margin,
            "track {track} system {system} runs past page {page}'s bottom margin"
        );
    }
    // The first system's tracks are spread over several pages, in their order, and the
    // second system starts on a page of its own.
    let pages_of = |system: usize| -> Vec<usize> {
        staves
            .iter()
            .filter(|s| s.1 == system)
            .map(|s| page_of(&layout.pages, s.2).unwrap())
            .collect()
    };
    let first = pages_of(0);
    assert!(first.windows(2).all(|pair| pair[0] <= pair[1]), "{first:?}");
    assert!(first.last() > first.first(), "{first:?}");
    let second = pages_of(1);
    assert!(
        second[0] > *first.last().unwrap(),
        "{first:?} then {second:?}"
    );
    // The endless page stays as it was: one block per system, never split.
    let endless =
        gscore_layout::layout_tracks(&song, &tracks, tracks[0], &LayoutOptions::default(), &fonts)
            .unwrap();
    assert_eq!(endless.pages.len(), 1);
}

/// A page setup with the song's title on it, on A5 turned sideways at `scale` percent.
fn small_pages(scale_percent: u16) -> LayoutOptions {
    let setup = gscore_model::PageSetup {
        width_mm: 210,
        height_mm: 148,
        scale_percent,
        ..Default::default()
    };
    LayoutOptions::default().with_page_setup(&setup).on_pages()
}

fn assert_no_staff_leaves_its_page(layout: &gscore_layout::Layout, options: &LayoutOptions) {
    for (track, system, top, bottom) in staves(layout) {
        let page = page_of(&layout.pages, top).unwrap();
        let rect = layout.pages[page];
        assert!(
            bottom <= rect.origin.y + rect.height - options.margin_bottom,
            "row {track} of system {system} runs past page {page}'s bottom margin"
        );
    }
}

#[test]
fn a_first_line_that_does_not_fit_under_the_title_starts_on_page_two() {
    let song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let page_of_first = |scale: u16| {
        let options = small_pages(scale);
        let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
        assert_no_staff_leaves_its_page(&layout, &options);
        assert!(!layout.header_texts.is_empty());
        for text in &layout.header_texts {
            assert_eq!(
                page_of(&layout.pages, text.rect.origin.y),
                Some(0),
                "the title stays"
            );
        }
        page_of(&layout.pages, layout.places.systems[0].top).unwrap()
    };
    assert_eq!(page_of_first(100), 0, "it fits under the title");
    assert_eq!(page_of_first(200), 1, "a title page");
}

#[test]
fn a_piano_taller_than_a_page_is_split_between_its_hands() {
    let song = testing::song_with_two_staves().unwrap();
    let fonts = Fonts::bundled().unwrap();
    let piano = TrackIndex::new(0);
    let hands = |options: &LayoutOptions| {
        let layout = layout_track(&song, piano, options, &fonts).unwrap();
        assert_no_staff_leaves_its_page(&layout, options);
        let pages: Vec<usize> = staves(&layout)
            .iter()
            .map(|staff| page_of(&layout.pages, staff.2).unwrap())
            .collect();
        (pages, layout)
    };
    assert_eq!(hands(&paged()).0, [0, 0]);
    // Paper with room for one hand only.
    let low = LayoutOptions {
        page_height: Some(paged().margin_top + paged().margin_bottom + 20.0),
        ..paged()
    };
    let (pages, layout) = hands(&low);
    assert!(pages[0] < pages[1], "{pages:?}");
    // Each page's own brace stays on it: no line of the score crosses from page to page.
    for op in &layout.ops {
        if let DrawOp::Line { from, to, .. } = op {
            assert_eq!(page_of(&layout.pages, from.y), page_of(&layout.pages, to.y));
        }
    }
}

#[test]
fn a_system_that_fits_is_not_split() {
    let song = testing::song(&[GUITAR_6, GUITAR_6, GUITAR_6], 40).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let tracks: Vec<TrackIndex> = (0..3).map(TrackIndex::new).collect();
    let layout = gscore_layout::layout_tracks(&song, &tracks, tracks[0], &paged(), &fonts).unwrap();
    for (_, system, top, _) in staves(&layout) {
        let first = layout.tracks[0].places.systems[system].top;
        assert_eq!(page_of(&layout.pages, top), page_of(&layout.pages, first));
    }
}

fn page_texts(song: &gscore_model::Song) -> Vec<(String, TextAnchor)> {
    let setup = song.page_setup();
    let options = LayoutOptions::default().with_page_setup(&setup).on_pages();
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(song, TrackIndex::new(0), &options, &fonts).unwrap();
    let texts = layout.ops.into_iter().filter_map(|op| match op {
        DrawOp::Text { text, anchor, .. } => Some((text, anchor)),
        _ => None,
    });
    texts.collect()
}

fn set(song: &mut gscore_model::Song, field: gscore_model::SongTextField, text: &str) {
    let _ = song.set_text(field, text).unwrap();
}

/// The lines around the music are the file's own where it changed them.
#[test]
fn a_page_has_the_lines_its_file_gives_it() {
    use gscore_model::SongTextField::{Album, Artist, Copyright, TabAuthor, Title};
    let mut song = testing::song(&[GUITAR_6], 200).unwrap();
    for (field, text) in [
        (Title, "Rain"),
        (Artist, "Nobody"),
        (Album, "Demo"),
        (Copyright, "2001"),
        (TabAuthor, "Ann"),
    ] {
        set(&mut song, field, text);
    }
    let plain = page_texts(&song);
    let has = |texts: &[(String, TextAnchor)], text: &str, anchor| {
        texts.contains(&(text.to_owned(), anchor))
    };
    assert!(has(&plain, "Rain", TextAnchor::Middle));
    assert!(has(&plain, "2001", TextAnchor::Middle));
    assert!(!plain.iter().any(|(text, _)| text.contains("Ann")));
    let pages = plain
        .iter()
        .filter(|(text, _)| text.starts_with("Page "))
        .count();
    assert!(pages > 1);
    assert!(has(&plain, &format!("Page 2/{pages}"), TextAnchor::End));

    let own = testing::with_style(
        &song,
        &[
            ("Header/Title", "%TITLE% (rehearsal)"),
            ("Header/Subtitle", "Do not share"),
            ("Footer/Copyright", "(c) %COPYRIGHT%"),
            ("Footer/Copyright2", "Ask first"),
            ("Footer/PageNumber", "%PAGE% of %PAGES%"),
            ("Odd/OddFooter", "- %PAGE% -"),
            ("Odd/OddHeader", "%ARTIST%: %TITLE%"),
        ],
        &[
            ("Header/drawAlbum", false),
            ("Header/drawTabber", true),
            ("Odd/drawOddHeader", true),
        ],
    );
    let own = page_texts(&own);
    let later = own.iter().filter(|(text, _)| text.starts_with("- "));
    let pages = later.count() + 1;
    for (text, anchor) in [
        ("Rain (rehearsal)", TextAnchor::Middle),
        ("Do not share", TextAnchor::Middle),
        ("Nobody", TextAnchor::Middle),
        ("Tabbed by Ann", TextAnchor::End),
        ("(c) 2001", TextAnchor::Middle),
        ("Ask first", TextAnchor::Middle),
        (&format!("1 of {pages}"), TextAnchor::End),
        ("- 2 -", TextAnchor::End),
        ("Nobody: Rain", TextAnchor::Middle),
    ] {
        assert!(has(&own, text, anchor), "{text}: {own:?}");
    }
    assert!(
        !own.iter()
            .any(|(text, _)| text == "Demo" || text.starts_with("Page "))
    );
}

/// One person who wrote both is named once, and an empty line is left out.
#[test]
fn authors_are_named_once_or_each() {
    use gscore_model::SongTextField::{Composer, Lyricist};
    let named = |words: &str, music: &str| -> Vec<String> {
        let mut song = testing::song(&[GUITAR_6], 1).unwrap();
        set(&mut song, Lyricist, words);
        set(&mut song, Composer, music);
        let texts = page_texts(&song).into_iter().map(|(text, _)| text);
        texts.filter(|text| text.contains(" by ")).collect()
    };
    assert_eq!(named("A", "A"), ["Words & Music by A"]);
    assert_eq!(named("A", "B"), ["Words by A", "Music by B"]);
    assert_eq!(named("", "B"), ["Music by B"]);
    assert!(named("", "").is_empty());
}

/// Which bars are numbered, whether dynamics are written and "sl." at slides: as the page setup
/// says, on the screen and on pages.
#[test]
fn bar_numbers_dynamics_and_slide_texts_follow_the_page_setup() {
    use gscore_model::{BarNumbers, BeatPosition, Dynamic, MeasureIndex};

    let bytes = include_bytes!("../../../testdata/basic/ornaments.gp");
    let mut song = gscore_io::import_guitar_pro_from_bytes(bytes).unwrap().song;
    let mut setup = song.page_setup();
    let at = BeatPosition {
        track: TrackIndex::new(0),
        staff: gscore_model::StaffIndex::new(0),
        measure: MeasureIndex::new(2),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    let fonts = Fonts::bundled().unwrap();
    let _ = song.set_dynamic(at, Dynamic::Pp).unwrap();

    for base in [LayoutOptions::default(), paged()] {
        let mut look = |numbers, dynamics, slide_text| {
            setup.bar_numbers = numbers;
            setup.dynamics = dynamics;
            setup.slide_text = slide_text;
            let _ = song.set_page_setup(setup).unwrap();
            assert_eq!(song.page_setup(), setup);
            let options = base.clone().with_page_setup(&setup);
            layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap()
        };
        let texts = |layout: &gscore_layout::Layout, wanted: &dyn Fn(&str) -> bool| {
            let texts = layout.ops.iter().filter(|op| {
                matches!(op, DrawOp::Text { text, color: gscore_layout::ColorToken::Annotation, .. }
                    if wanted(text))
            });
            texts.count()
        };
        let number = |text: &str| text.parse::<usize>().is_ok();
        let slide = |text: &str| text == "sl.";
        let all = look(BarNumbers::All, true, true);
        let each = look(BarNumbers::EachLine, true, true);
        let none = look(BarNumbers::None, true, true);
        assert_eq!(texts(&all, &number), all.places.measures.len());
        assert_eq!(texts(&each, &number), each.places.systems.len());
        assert_eq!(texts(&none, &number), 0);
        assert!(texts(&all, &slide) > 0);

        let plain = look(BarNumbers::All, true, false);
        assert_eq!(texts(&plain, &slide), 0);
        let quiet = look(BarNumbers::All, false, true);
        let glyphs = |layout: &gscore_layout::Layout| {
            let ops = layout.ops.iter();
            ops.filter(|op| matches!(op, DrawOp::Glyph { .. })).count()
        };
        assert!(glyphs(&quiet) < glyphs(&all), "the pp is not written");
    }
}
