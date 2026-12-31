//! `gscore-cli render`: SVG of the endless page, PDF on pages for every test file, one page as PNG, several
//! tracks together; other outputs are refused so a typo cannot overwrite a song.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(unused_crate_dependencies)]

use std::ffi::OsString;
use std::path::PathBuf;

use gscore_layout::NoteSpacing;

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn temp_dir() -> PathBuf {
    // The clock can give two parallel tests the same time; the counter keeps
    // their folders apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir =
        std::env::temp_dir().join(format!("gscore-render-{}-{nanos}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn render(file: &PathBuf, output: &PathBuf) -> Result<String, gscore_cli::CliError> {
    let args: Vec<OsString> = vec!["render".into(), file.into(), "-o".into(), output.into()];
    gscore_cli::run_cli(args)
}

#[test]
fn every_test_file_renders_as_svg_and_as_pdf() {
    let dir = temp_dir();
    for name in [
        "basic/steel_guitar_dadgad.gp",
        "basic/note_lengths.gp5",
        "basic/ornaments.gpx",
    ] {
        let file = testdata(name);
        let svg = dir.join("out.svg");
        render(&file, &svg).unwrap();
        assert!(std::fs::read_to_string(&svg).unwrap().starts_with("<svg"));
        let pdf = dir.join("out.PDF");
        render(&file, &pdf).unwrap();
        let bytes = std::fs::read(&pdf).unwrap();
        assert!(bytes.starts_with(b"%PDF-"), "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_page_renders_as_png_and_a_missing_one_is_an_error() {
    let dir = temp_dir();
    let png = dir.join("out.png");
    let page = |page: &str| {
        let file = testdata("basic/steel_guitar_dadgad.gp");
        let args: Vec<OsString> = vec![
            "render".into(),
            file.into(),
            "-o".into(),
            png.clone().into(),
            "--page".into(),
            page.into(),
        ];
        gscore_cli::run_cli(args)
    };
    assert!(page("2").is_err() && page("0").is_err() && !png.exists());
    let _ = page("1").unwrap();
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn other_outputs_are_refused() {
    let dir = temp_dir();
    let song = dir.join("song.gp");
    std::fs::write(&song, b"keep me").unwrap();
    let error = render(&testdata("basic/ornaments.gp"), &song).unwrap_err();
    assert!(error.to_string().contains(".svg, .pdf or .png"), "{error}");
    assert_eq!(std::fs::read(&song).unwrap(), b"keep me");
    std::fs::remove_dir_all(dir).unwrap();
}

fn render_with(
    file: &PathBuf,
    output: &PathBuf,
    extra: &[&str],
) -> Result<String, gscore_cli::CliError> {
    let mut args: Vec<OsString> = vec!["render".into(), file.into(), "-o".into(), output.into()];
    args.extend(extra.iter().map(OsString::from));
    gscore_cli::run_cli(args)
}

#[test]
fn a_png_page_takes_a_dpi_and_a_transparent_background() {
    let dir = temp_dir();
    let file = testdata("basic/steel_guitar_dadgad.gp");
    let image = |path: &PathBuf| {
        let bytes = std::fs::read(path).unwrap();
        vello_cpu::Pixmap::from_png(std::io::Cursor::new(bytes)).unwrap()
    };
    let png = dir.join("page.png");
    render_with(&file, &png, &["--page", "1", "--dpi", "72"]).unwrap();
    let page = image(&png);
    // A4 at 72 dpi is 595 by 842 pixels.
    assert!((594..=597).contains(&page.width()), "{}", page.width());
    assert!((841..=844).contains(&page.height()), "{}", page.height());
    assert_eq!(page.sample(1, 1).a, 255, "paper behind the notes");

    let clear = dir.join("clear.png");
    render_with(
        &file,
        &clear,
        &["--page", "1", "--dpi", "72", "--transparent"],
    )
    .unwrap();
    let page = image(&clear);
    assert_eq!(page.sample(1, 1).a, 0, "no paper behind the notes");
    assert!(
        page.data().iter().filter(|dot| dot.a > 0).count() > 500,
        "the notes are still drawn"
    );

    for dpi in ["35", "1201"] {
        let bad = dir.join("bad.png");
        assert!(
            render_with(&file, &bad, &["--dpi", dpi]).is_err(),
            "--dpi {dpi}"
        );
        assert!(!bad.exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dpi_and_transparent_are_refused_for_svg_and_pdf() {
    let dir = temp_dir();
    let file = testdata("basic/ornaments.gp");
    for ext in ["svg", "pdf"] {
        let output = dir.join(format!("out.{ext}"));
        for (flags, message) in [
            (&["--dpi", "72"][..], "--dpi is for a .png"),
            (&["--transparent"][..], "--transparent is for a .png"),
        ] {
            let error = render_with(&file, &output, flags).unwrap_err();
            assert!(
                error.to_string().contains(message),
                "{ext} {flags:?}: {error}"
            );
            assert!(!output.exists(), "{ext} {flags:?}");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn several_tracks_render_together() {
    let dir = temp_dir();
    let file = testdata("basic/multi_staff.gp");
    let svg = dir.join("all.svg");
    let out = render_with(&file, &svg, &["--all-tracks"]).unwrap();
    assert!(out.contains("all tracks"), "{out}");
    let all = std::fs::read_to_string(&svg).unwrap();
    let pdf = dir.join("all.pdf");
    render_with(&file, &pdf, &["--all-tracks"]).unwrap();
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
    let chosen = dir.join("two.svg");
    let out = render_with(&file, &chosen, &["--track", "2", "--track", "5"]).unwrap();
    assert!(out.contains("tracks 2, 5"), "{out}");
    let two = std::fs::read_to_string(&chosen).unwrap();
    assert!(two.len() < all.len(), "two tracks draw less than six");
    // A track given twice, track 0 and a missing track are refused.
    for bad in [
        &["--track", "2", "--track", "2"][..],
        &["--track", "0"],
        &["--track", "9"],
    ] {
        assert!(render_with(&file, &chosen, bad).is_err(), "{bad:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_note_spacing_is_chosen_like_the_music_font() {
    let dir = temp_dir();
    let file = testdata("basic/advanced_ornaments.gp");
    let drawn = |name: &str, extra: &[&str]| {
        let svg = dir.join(name);
        render_with(&file, &svg, extra).unwrap();
        std::fs::read_to_string(svg).unwrap()
    };
    let usual = drawn("usual.svg", &[]);
    assert_eq!(usual, drawn("normal.svg", &["--note-spacing", "normal"]));
    assert_eq!(
        NoteSpacing::ALL.map(NoteSpacing::id),
        [
            "extremely-dense",
            "very-dense",
            "dense",
            "slightly-dense",
            "normal",
            "wide",
            "very-wide"
        ]
    );
    for step in NoteSpacing::ALL {
        let same = drawn("step.svg", &["--note-spacing", step.id()]) == usual;
        assert_eq!(same, step == NoteSpacing::Normal, "{step:?}");
    }
    let bad = render_with(&file, &dir.join("bad.svg"), &["--note-spacing", "airy"]);
    assert!(bad.is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
