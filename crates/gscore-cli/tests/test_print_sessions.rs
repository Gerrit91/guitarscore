//! A song after random edits (`gscore-edit`) is laid out for printing (`gscore-layout`):
//! every bar is on one page, once and in order, nothing is cut off at a page's edge or lies
//! between two pages, nothing is drawn over something else, and the PDF has every page.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeMap;

use gscore_edit::TabEditor;
use gscore_layout::{
    ColorToken, DrawOp, EmptyStaves, Fonts, Layout, LayoutOptions, NoteSpacing, PdfFonts, Point,
    Theme,
};
use gscore_model::{Song, TrackIndex};

#[allow(dead_code)]
#[path = "../../gscore-layout/tests/common/collide.rs"]
mod collide;
mod sessions;

use sessions::{Rng, run, session, shortened, songs};

/// How far ink may be over an edge, in staff spaces (a font's boxes are a little generous).
const EDGE: f32 = 0.1;

/// What may meet: a sound's name on its label, two voices on one string, a beat moved onto
/// the one before it by hand, and a beam that crosses another voice's note or rest.
const KNOWN: [[&str; 2]; 5] = [
    ["Notation text", "SoundChange bar"],
    ["FretNumber text", "FretNumber text"],
    ["NoteheadDiamond", "NoteheadDiamond"],
    ["Notation bar", "NoteheadBlack"],
    ["Notation bar", "RestQuarter"],
];

/// The box around what `op` draws; `None` for what only covers something else.
fn extent(op: &DrawOp) -> Option<[f32; 4]> {
    let around = |points: &[Point]| {
        let mut around = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for point in points {
            around = [
                around[0].min(point.x),
                around[1].min(point.y),
                around[2].max(point.x),
                around[3].max(point.y),
            ];
        }
        Some(around)
    };
    match op {
        DrawOp::Line {
            from, to, color, ..
        } if *color != ColorToken::Paper => around(&[*from, *to]),
        DrawOp::Polygon { points, color } if *color != ColorToken::Paper => around(points),
        // A curve reaches three quarters of the way to its control points.
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            ..
        }
        | DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            ..
        } => {
            let toward = |a: &Point, b: &Point| {
                Point::new(a.x + (b.x - a.x) * 0.75, a.y + (b.y - a.y) * 0.75)
            };
            around(&[*from, *to, toward(from, control1), toward(to, control2)])
        }
        _ => None,
    }
}

/// The kind of thing drawn.
fn what(ink: &collide::Ink) -> String {
    match ink {
        collide::Ink::Glyph(glyph) => format!("{glyph:?}"),
        collide::Ink::Text { color, .. } => format!("{color:?} text"),
        collide::Ink::VerticalText(_) => "track name".to_owned(),
        collide::Ink::Rect(color) => format!("{color:?} bar"),
        collide::Ink::Stroke(what) => format!("{what:?}"),
    }
}

/// What is wrong with the pages of `layout`, which shows `bars` bars.
fn wrong_pages(layout: &Layout, bars: usize, fonts: &Fonts) -> Option<String> {
    // An empty staff may be left out of a system, but no bar of the song.
    let mut all = std::collections::BTreeSet::new();
    for (index, staff) in layout.tracks.iter().enumerate() {
        let measures = staff.places.measures.iter();
        let shown: Vec<usize> = measures.map(|place| place.measure.get()).collect();
        if !shown.is_sorted_by(|a, b| a < b) {
            return Some(format!("order: staff {index} shows {shown:?}"));
        }
        all.extend(shown);
        for measure in &staff.places.measures {
            let system = &staff.places.systems[measure.system];
            let within = |page: &gscore_layout::Rect| {
                system.top >= page.origin.y
                    && system.tab_bottom() <= page.origin.y + page.height
                    && measure.left >= page.origin.x - EDGE
                    && measure.right <= page.origin.x + page.width + EDGE
            };
            if layout.pages.iter().filter(|page| within(page)).count() != 1 {
                return Some(format!(
                    "place: bar {} of staff {index} is not on one page ({:.1}..{:.1}, {:.1})",
                    measure.measure.get() + 1,
                    measure.left,
                    measure.right,
                    system.top
                ));
            }
        }
    }
    if all.len() != bars {
        return Some(format!("bars: only {all:?} of {bars}"));
    }
    let boxes = collide::ink_boxes(layout, fonts).into_iter();
    let boxes = boxes.map(|ink| {
        (
            format!("{:?}", ink.ink),
            [ink.left, ink.top, ink.right, ink.bottom],
        )
    });
    let lines = layout
        .ops
        .iter()
        .filter_map(|op| Some((format!("{op:?}").chars().take(160).collect(), extent(op)?)));
    for (what, [left, top, right, bottom]) in boxes.chain(lines) {
        let inside = layout.pages.iter().any(|page| {
            left >= page.origin.x - EDGE
                && right <= page.origin.x + page.width + EDGE
                && top >= page.origin.y - EDGE
                && bottom <= page.origin.y + page.height + EDGE
        });
        if !inside {
            return Some(format!(
                "cut off: {what} at {left:.1},{top:.1}..{right:.1},{bottom:.1}"
            ));
        }
    }
    // More bars on a line than fit well are the user's choice, and the arranger says so.
    if !layout.crowded.is_empty() {
        return None;
    }
    let mut found = collide::collisions(layout, fonts);
    found.retain(|found| {
        let mut inks = [&found.a.ink, &found.b.ink].map(what);
        inks.sort();
        // The two rows of a tab's time signature touch.
        let digits = inks.iter().all(|ink| ink.starts_with("TimeSigDigit"));
        !digits && !KNOWN.contains(&[inks[0].as_str(), inks[1].as_str()])
    });
    let first = found.first()?;
    let bar = collide::measure_at(layout, first.a.left, first.a.top);
    let mut two = [&first.a.ink, &first.b.ink].map(what);
    two.sort();
    let count = found.len();
    // `SPOTS=<dir>` writes a picture of each kind there.
    if let Ok(dir) = std::env::var("SPOTS") {
        let name = format!("{} on {}", two[0], two[1]).replace(|c: char| !c.is_alphanumeric(), "_");
        let picture = std::path::Path::new(&dir).join(format!("{name}.svg"));
        std::fs::write(picture, collide::spot_svg(layout, first)).unwrap();
    }
    Some(format!(
        "{} on {}: bar {bar:?}: {first} ({count} in all)",
        two[0], two[1]
    ))
}

/// The ways a song is printed: each track alone, and all of them.
fn prints(song: &Song) -> Vec<(String, Vec<TrackIndex>, LayoutOptions)> {
    let options = LayoutOptions {
        note_spacing: NoteSpacing::Normal,
        ..LayoutOptions::default()
    };
    let options = options.with_page_setup(&song.page_setup()).on_pages();
    let tracks: Vec<TrackIndex> = (0..song.tracks().len()).map(TrackIndex::new).collect();
    let mut prints: Vec<_> = tracks
        .iter()
        .map(|track| {
            (
                format!("track {}", track.get() + 1),
                vec![*track],
                options.clone(),
            )
        })
        .collect();
    let all = LayoutOptions {
        empty_staves: EmptyStaves::Hidden,
        multi_bar_rests: true,
        ..options
    };
    prints.push(("all tracks".to_owned(), tracks, all));
    prints
}

/// What is wrong with `song` printed.
fn wrong(song: &Song, fonts: &Fonts, pdf: &PdfFonts<'_>) -> Option<String> {
    for (name, tracks, options) in prints(song) {
        let layout = match gscore_layout::layout_tracks(song, &tracks, tracks[0], &options, fonts) {
            Ok(layout) => layout,
            Err(error) => return Some(format!("error: {name}: {error}")),
        };
        if let Some(problem) = wrong_pages(&layout, song.measure_count(), fonts) {
            return Some(format!("{problem} [{name}]"));
        }
        let bytes = gscore_layout::to_pdf(&layout, &Theme::LIGHT, options.staff_space_mm, pdf, "a")
            .unwrap();
        let pages = format!("/Count {}", layout.pages.len());
        let count = bytes
            .windows(pages.len())
            .filter(|part| *part == pages.as_bytes());
        if count.count() != 1 {
            return Some(format!(
                "pages: {name}: the PDF does not have {}",
                layout.pages.len()
            ));
        }
    }
    None
}

/// A random page setup and header texts, as commands.
fn page(rng: &mut Rng) -> Vec<String> {
    let mut pick = |of: &[&str]| rng.one(of).to_owned();
    let paper = pick(&[
        "210 height=297",
        "297 height=210",
        "216 height=279",
        "148 height=210",
    ]);
    let margin = pick(&["5", "10", "25"]);
    let scale = pick(&["50", "80", "100", "130", "200"]);
    let header = pick(&["true", "false"]);
    let title = pick(&[
        "Song",
        "A%20Title%20That%20Is%20Much%20Longer%20Than%20Any%20Title%20Should%20Ever%20Be%20On%20Paper",
        "",
    ]);
    let copyright = pick(&["", "2026%20Someone", "One%0ATwo%0AThree"]);
    vec![
        format!(
            "set_page_setup width={paper} top={margin} right={margin} bottom={margin} \
             left={margin} scale={scale} header={header}"
        ),
        format!("set_song_text field=title text=%%{title}"),
        format!("set_song_text field=copyright text=%%{copyright}"),
    ]
}

fn seeds() -> u64 {
    std::env::var("SEEDS").map_or(3, |seeds| seeds.parse().unwrap())
}

/// What goes wrong printing `song`, as it is and after random edits, one of each kind.
fn failures(name: &str, song: &Song) -> Vec<(String, String)> {
    let fonts = Fonts::bundled().unwrap();
    let pdf = PdfFonts::bundled();
    let wrong = |song: &Song| wrong(song, &fonts, &pdf);
    let kind = |problem: &str| problem.split(':').next().unwrap().to_owned();
    let mut found = Vec::new();
    if let Some(problem) = wrong(song) {
        found.push((kind(&problem), format!("{name}: {problem}")));
    }
    for seed in 1..=seeds() {
        let edited = |lines: &[String]| {
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            for line in lines {
                run(&mut editor, line);
            }
            editor.song().clone()
        };
        let mut lines = page(&mut Rng(seed));
        lines.extend(session(song, seed, 25));
        if let Some(problem) = wrong(&edited(&lines)) {
            let same = |lines: &[String]| {
                wrong(&edited(lines)).is_some_and(|other| kind(&other) == kind(&problem))
            };
            let lines = shortened(lines, same);
            let problem = wrong(&edited(&lines)).unwrap();
            let lines = lines.join("\n  ");
            found.push((
                kind(&problem),
                format!("{name}, {seed}: {problem}\n  {lines}"),
            ));
        }
    }
    found
}

#[test]
fn a_song_is_printed_whole_and_readable() {
    let songs = songs();
    let failures: Vec<(String, String)> = std::thread::scope(|scope| {
        let songs = songs.iter();
        let songs: Vec<_> = songs
            .map(|(name, song)| scope.spawn(move || failures(name, song)))
            .collect();
        let failures = songs.into_iter().flat_map(|song| song.join().unwrap());
        failures.collect()
    });
    let mut kinds: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (kind, failure) in &failures {
        kinds.entry(kind).or_default().push(failure);
    }
    let mut shown = String::new();
    for (kind, failures) in &kinds {
        shown += &format!("== {kind}: {}\n", failures.len());
        shown += &failures[..failures.len().min(2)].join("\n");
        shown += "\n";
    }
    assert!(failures.is_empty(), "{} failed:\n{shown}", failures.len());
}

/// Edits after which something was once printed over something else.
const FOUND: &[(&str, &[&str])] = &[
    // An accent under a note, a tie under it and the "PH" of the tab, each with lyrics.
    (
        "ornaments.gp",
        &[
            "set_page_setup width=210 height=297 top=25 right=25 bottom=25 left=25 scale=200 \
             header=false",
            "insert_track track=1",
            "set_lyric_line track=2 line=1 measure=7 text=%%la%20la",
            "set_section measure=8 title=Solo",
        ],
    ),
    (
        "ornaments.gp",
        &["set_lyric_line track=1 line=1 measure=6 text=%%la%20la"],
    ),
    (
        "ornaments.gp",
        &["set_lyric_line track=1 line=1 measure=11 text=%%la%20la"],
    ),
    // A tempo and the swing after it, at the right edge of the page.
    ("multi_staff.gp", &["set_feel measure=10 feel=eighth"]),
];

#[test]
fn prints_that_once_went_wrong_are_readable() {
    let (fonts, pdf) = (Fonts::bundled().unwrap(), PdfFonts::bundled());
    let songs = songs();
    for (name, lines) in FOUND {
        let (_, song) = songs.iter().find(|(song, _)| song == name).unwrap();
        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
        for line in *lines {
            assert!(run(&mut editor, line), "{name}: {line} not taken");
        }
        assert_eq!(wrong(editor.song(), &fonts, &pdf), None, "{lines:?}");
    }
}
