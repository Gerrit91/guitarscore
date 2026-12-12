//! The GP5 page texts and tempo name: a 32-bit size (length plus one), a length byte, the
//! characters, as Guitar Pro 5 writes them.

use crate::io::Song;

fn gp5(bytes: &[u8]) -> Song {
    let mut song = Song::default();
    song.read_gp5(bytes).expect("read");
    song
}

/// Where `text` is stored in `bytes`: the four size bytes and the length byte before it.
fn stored(bytes: &[u8], text: &str) -> Option<[u8; 5]> {
    let at = bytes
        .windows(text.len())
        .position(|window| window == text.as_bytes())?;
    bytes.get(at.checked_sub(5)?..at)?.try_into().ok()
}

#[test]
fn guitar_pro_5s_own_page_texts_and_tempo_name_read_without_their_length_byte() {
    let song = gp5(include_bytes!("../../../../testdata/basic/staff.gp5"));
    assert_eq!(song.page_setup.title, "%TITLE%");
    assert_eq!(
        song.page_setup.word_and_music,
        "Words & Music by %WORDSMUSIC%"
    );
    // This file's second copyright line ends in a line break of its own.
    assert_eq!(
        song.page_setup.copyright.trim_end(),
        "Copyright %COPYRIGHT%\nAll Rights Reserved - International Copyright Secured"
    );
    assert_eq!(song.page_setup.page_number, "Page %N%/%P%");
    assert!(song.tempo_name.chars().all(|c| !c.is_control()));
}

#[test]
fn a_gp5_save_writes_each_page_text_and_the_tempo_name_with_its_length_byte() {
    let song = Song {
        tempo_name: "Moderate".to_owned(),
        ..Song::default()
    };
    let bytes = song.write((5, 1, 0), None).expect("written");
    assert_eq!(stored(&bytes, "%TITLE%"), Some([8, 0, 0, 0, 7]));
    assert_eq!(stored(&bytes, "Page %N%/%P%"), Some([13, 0, 0, 0, 12]));
    assert_eq!(stored(&bytes, "Moderate"), Some([9, 0, 0, 0, 8]));
    let back = gp5(&bytes);
    assert_eq!(back.page_setup, song.page_setup);
    assert_eq!(back.tempo_name, "Moderate");
}

/// GuitarScore wrote GP5 files without the length byte before 2026-12-12: they still
/// open, and what follows the texts stays in place.
#[test]
fn a_gp5_file_written_without_the_length_bytes_still_opens() {
    let song = Song {
        tempo: 97,
        ..Song::default()
    };
    let mut bytes = song.write((5, 1, 0), None).expect("written");
    // Rewrite each "size, length byte, text" as the old "size, text".
    let mut old = Vec::new();
    let mut at = 0;
    let texts = [
        "%TITLE%",
        "%SUBTITLE%",
        "%ARTIST%",
        "%ALBUM%",
        "Words by %WORDS%",
        "Music by %MUSIC%",
        "Words & Music by %WORDSMUSIC%",
        "Copyright %COPYRIGHT%",
        "All Rights Reserved - International Copyright Secured",
        "Page %N%/%P%",
        "Moderate",
    ];
    for text in texts {
        let start = bytes[at..]
            .windows(text.len())
            .position(|window| window == text.as_bytes())
            .expect("text written")
            + at;
        old.extend_from_slice(&bytes[at..start - 5]);
        old.extend_from_slice(&i32::try_from(text.len()).expect("short").to_le_bytes());
        old.extend_from_slice(text.as_bytes());
        at = start + text.len();
    }
    old.extend_from_slice(&bytes[at..]);
    bytes = old;
    let back = gp5(&bytes);
    assert_eq!(back.tempo, 97);
    assert_eq!(back.tracks.len(), song.tracks.len());
}
