//! The lines around the music, from GP5 to `.gp` and back.
#![allow(clippy::expect_used)]

use crate::model::Song;
use crate::model::page::{
    HEADER_FOOTER_ALBUM, PageAlign, PageLine, PageLineKind, PageSetup, StyleValue,
};

fn read(bytes: &[u8]) -> Song {
    let mut song = Song::default();
    song.read_gp5(bytes).expect("reads");
    song
}

fn read_gp(bytes: &[u8]) -> Song {
    let mut song = Song::default();
    song.read_gp(bytes).expect("reads");
    song
}

fn text_of(song: &Song, name: &str) -> Option<String> {
    match song.stylesheet.as_ref()?.get(name)? {
        StyleValue::Text(text) => Some(text.clone()),
        _ => None,
    }
}

#[test]
fn guitar_pros_own_texts_are_nothing_special() {
    let old = read(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ));
    let new = read_gp(include_bytes!("../../../../testdata/basic/staff.gp"));
    assert_eq!(new.page_setup.copyright, PageSetup::default().copyright);
    for song in [&old, &new] {
        for kind in PageLineKind::ALL {
            let line = song.page_line(kind);
            assert_eq!((line.text, line.align), (None, None), "{kind:?}");
        }
    }
    assert!(!new.page_line(PageLineKind::TabAuthor).shown);
}

#[test]
fn changed_texts_and_hidden_lines_go_to_gp7_and_back() {
    let mut song = read(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ));
    song.page_setup.words = "Lyrics: %WORDS%".to_owned();
    song.page_setup.word_and_music = "All by %WORDSMUSIC%".to_owned();
    song.page_setup.copyright = "(c) %COPYRIGHT%\nDo not copy".to_owned();
    song.page_setup.page_number = "%N% of %P%".to_owned();
    song.page_setup.header_and_footer &= !HEADER_FOOTER_ALBUM;
    let saved = read_gp(&song.write_gp().expect("written"));
    for (name, text) in [
        ("Header/Words", "Lyrics: %WORDS%"),
        ("Header/WordsAndMusic", "All by %MUSIC%"),
        ("Footer/Copyright", "(c) %COPYRIGHT%"),
        ("Footer/Copyright2", "Do not copy"),
        ("Footer/PageNumber", "%PAGE% of %PAGES%"),
        ("Odd/OddFooter", "%PAGE% of %PAGES%"),
    ] {
        assert_eq!(text_of(&saved, name).as_deref(), Some(text), "{name}");
    }
    assert!(!saved.page_line(PageLineKind::Album).shown);
    let back = read(&saved.write((5, 1, 0), None).expect("written"));
    assert_eq!(back.page_setup.words, "Lyrics: %WORDS%");
    assert_eq!(back.page_setup.copyright, song.page_setup.copyright);
    assert_eq!(back.page_setup.page_number, "%N% of %P%");
    assert_eq!(
        back.page_setup.header_and_footer,
        song.page_setup.header_and_footer
    );
}

/// What Guitar Pro 7 has beyond Guitar Pro 5, and what a switch does to a file's own sheet.
#[test]
fn a_style_sheets_own_lines_are_read_and_its_switches_reach_every_page() {
    let mut song = read_gp(include_bytes!("../../../../testdata/basic/staff.gp"));
    let sheet = song.stylesheet.as_mut().expect("a sheet");
    sheet.set("Header/drawTabber", StyleValue::Bool(true));
    sheet.set("Header/TitleAlignment", StyleValue::Int(0));
    sheet.set(
        "Header/Title",
        StyleValue::Text("%TITLE% (live)".to_owned()),
    );
    super::load(&sheet.clone(), &mut song.page_setup);
    let saved = read_gp(&song.write_gp().expect("written"));
    assert_eq!(saved.stylesheet, song.stylesheet, "nothing else changes");
    assert!(saved.page_line(PageLineKind::TabAuthor).shown);
    assert_eq!(
        saved.page_line(PageLineKind::Title),
        PageLine {
            text: Some("%TITLE% (live)".to_owned()),
            align: Some(PageAlign::Left),
            size: None,
            bold: None,
            shown: true,
        }
    );
    song.page_setup.header_and_footer = 0;
    let off = read_gp(&song.write_gp().expect("written"));
    for name in [
        "Footer/drawPageNumber",
        "Odd/drawOddFooter",
        "Footer/drawCopyright",
        "Footer/drawCopyright2",
        "Header/drawTitle",
    ] {
        let sheet = off.stylesheet.as_ref().expect("a sheet");
        assert_eq!(sheet.get(name), Some(&StyleValue::Bool(false)), "{name}");
    }
    let mut on = off;
    on.page_setup.header_and_footer = 0x1ff;
    assert!(on.page_line(PageLineKind::LaterPageNumber).shown);
    let on = read_gp(&on.write_gp().expect("written"));
    assert_eq!(on.page_setup.copyright, song.page_setup.copyright);
    assert!(on.page_line(PageLineKind::LaterPageNumber).shown);
}

#[test]
fn names_are_filled_and_empty_lines_left_out() {
    let mut song = Song {
        words: "Ann".to_owned(),
        ..Song::default()
    };
    let filled = |song: &Song, text: &str| song.fill_page_text(text);
    assert_eq!(filled(&song, "By %WORDS%").as_deref(), Some("By Ann"));
    assert_eq!(filled(&song, "%album%"), None);
    assert_eq!(filled(&song, "From %ALBUM%"), None);
    assert_eq!(
        filled(&song, "100% %X% own").as_deref(),
        Some("100% %X% own")
    );
    song.album = "Live 100%".to_owned();
    let text = filled(&song, "%ALBUM% - %page%/%P%").expect("a text");
    assert_eq!(PageLine::fill_page_number(&text, 2, 5), "Live 100% - 2/5");
}

/// Every line, set in a Guitar Pro 7 song and in one without a style sheet, reads as set, also
/// from the saved file; taken back, the song is as before.
#[test]
fn a_line_set_here_is_in_the_file_and_can_be_taken_back() {
    let old = read(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ));
    let new = read_gp(include_bytes!("../../../../testdata/basic/staff.gp"));
    assert!(old.stylesheet.is_none() && new.stylesheet.is_some());
    for start in [old, new] {
        for kind in PageLineKind::ALL {
            for shown in [true, false] {
                let line = PageLine {
                    text: Some("Live: %TITLE%".to_owned()),
                    align: PageAlign::ALL
                        .into_iter()
                        .find(|align| *align != kind.usual_align()),
                    size: Some(155),
                    bold: Some(!kind.usual_bold()),
                    shown,
                };
                let mut song = start.clone();
                let before = song.set_page_line(kind, &line);
                assert_eq!(song.page_line(kind), line, "{kind:?}");
                let saved = read_gp(&song.write_gp().expect("written"));
                assert_eq!(saved.page_line(kind), line, "saved {kind:?}");
                for other in PageLineKind::ALL {
                    let follows =
                        kind == PageLineKind::PageNumber && other == PageLineKind::LaterPageNumber;
                    // The two page numbers share a switch and a text.
                    let numbers = [PageLineKind::PageNumber, PageLineKind::LaterPageNumber];
                    if other != kind && !(numbers.contains(&kind) && numbers.contains(&other)) {
                        assert_eq!(song.page_line(other), start.page_line(other), "{kind:?}");
                    }
                    if follows {
                        assert_eq!(saved.page_line(other).text, line.text);
                        assert_eq!(saved.page_line(other).shown, shown);
                    }
                }
                song.restore_page_line(&before);
                assert_eq!(song.page_setup, start.page_setup, "{kind:?}");
                assert_eq!(song.stylesheet, start.stylesheet, "{kind:?}");
                // Back to Guitar Pro's own: nothing special is left.
                song.set_page_line(kind, &line);
                let usual = PageLine {
                    text: None,
                    align: None,
                    size: None,
                    bold: None,
                    shown: true,
                };
                song.set_page_line(kind, &usual);
                assert_eq!(song.page_line(kind), usual, "{kind:?}");
            }
        }
    }
}
