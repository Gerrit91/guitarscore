//! Header and footer texts of a GP5 song in a `.gp` file.
#![allow(clippy::expect_used)]

use crate::model::Song;
use crate::model::page::HEADER_FOOTER_ALBUM;

fn read(bytes: &[u8]) -> Song {
    let mut song = Song::default();
    song.read_gp5(bytes).expect("reads");
    song
}

fn song() -> Song {
    read(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ))
}

#[test]
fn guitar_pro_5s_own_texts_make_no_templates() {
    assert_eq!(song().first_page_header, "");
    assert_eq!(song().page_footer, "");
}

#[test]
fn changed_texts_and_hidden_lines_are_in_the_gp_file() {
    let mut song = song();
    song.words = "A & B".to_owned();
    song.author = "C".to_owned();
    song.copyright = "2001".to_owned();
    song.page_setup.words = "Lyrics: %WORDS%".to_owned();
    song.page_setup.copyright = "(c) %COPYRIGHT%\nDo not copy".to_owned();
    song.page_setup.page_number = "%N% of %P%".to_owned();
    song.page_setup.header_and_footer &= !HEADER_FOOTER_ALBUM;
    let old = read(&song.write((5, 1, 0), None).expect("written"));
    let mut song = Song::default();
    song.read_gp(&old.write_gp().expect("written"))
        .expect("reads");
    let header = &song.first_page_header;
    for text in ["%TITLE%", "%ARTIST%", "Lyrics: A &amp; B", "Music by C"] {
        assert!(header.contains(text), "{text}: {header}");
    }
    assert!(!header.contains("%ALBUM%"), "{header}");
    let footer = &song.first_page_footer;
    for text in ["(c) 2001", "Do not copy", "%page% of %pages%"] {
        assert!(footer.contains(text), "{text}: {footer}");
    }
    assert!(song.page_footer.contains("%page% of %pages%"));
    assert!(!song.page_footer.contains("2001"));
}
