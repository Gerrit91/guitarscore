//! Free text in GPIF is written as CDATA, the way Guitar Pro writes it.

use super::SongGpifExportOps;
use crate::io::Song;

/// Guitar Pro 7 shows a title, artist or notices written as plain text, but drops them
/// when it saves the file again; written as CDATA they survive. Text holding `]]>`,
/// `<` or `&` still reads back unchanged.
#[test]
fn score_text_and_track_names_are_written_as_cdata() {
    let mut song = Song::default();
    song.read_gp(include_bytes!(
        "../../../../../testdata/basic/multi_staff.gp"
    ))
    .expect("read");
    song.name = "Title <with> & ]]> in it".to_owned();
    song.artist = "An Artist".to_owned();
    song.notice = vec!["First line".to_owned(), "::GS1:1/1:00:abc".to_owned()];
    song.tracks[0].name = "Lead & Rhythm".to_owned();
    song.tracks[0].short_name = "l&r".to_owned();

    let xml = song.write_gpif_xml().expect("written");
    for expected in [
        "<Title><![CDATA[Title <with> & ]]]]><![CDATA[> in it]]></Title>",
        "<Artist><![CDATA[An Artist]]></Artist>",
        "<Notices><![CDATA[First line\n::GS1:1/1:00:abc]]></Notices>",
        "<Name><![CDATA[Lead & Rhythm]]></Name>",
        "<ShortName><![CDATA[l&r]]></ShortName>",
    ] {
        assert!(xml.contains(expected), "missing {expected}");
    }

    let bytes = song.write_gp().expect("written");
    let mut reread = Song::default();
    reread.read_gp(&bytes).expect("read back");
    assert_eq!(reread.name, song.name);
    assert_eq!(reread.artist, song.artist);
    assert_eq!(reread.notice, song.notice);
    assert_eq!(reread.tracks[0].name, song.tracks[0].name);
    assert_eq!(reread.tracks[0].short_name, song.tracks[0].short_name);
}
