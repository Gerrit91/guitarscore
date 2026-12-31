//! Lyrics under the staves: one syllable per beat, on as many rows as the lines take.

#![allow(unused_crate_dependencies)]

use gscore_layout::{DrawOp, Fonts, LayoutOptions, TextFont, layout_track};
use gscore_model::testing::{self, TestNote};
use gscore_model::{MeasureIndex, TrackIndex};

/// The drawn text strings of `song`'s `track`.
#[allow(clippy::unwrap_used)]
fn drawn_text(song: &gscore_model::Song, track: usize, fonts: &Fonts) -> Vec<String> {
    let layout = layout_track(
        song,
        TrackIndex::new(track),
        &LayoutOptions::default(),
        fonts,
    )
    .unwrap();
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn lyrics_are_drawn_for_every_track() {
    let beats = [
        (4, &[TestNote::new(1, 5)][..]),
        (4, &[TestNote::new(1, 5)][..]),
        (4, &[]),
        (4, &[]),
    ];
    let mut song = testing::song_with_notes_on_tracks(2, &beats).unwrap();
    let _first = song
        .set_lyric_line(TrackIndex::new(0), 0, MeasureIndex::new(0), "one two")
        .unwrap();
    let _second = song
        .set_lyric_line(TrackIndex::new(1), 0, MeasureIndex::new(0), "alpha beta")
        .unwrap();
    let fonts = Fonts::bundled().unwrap();
    let first = drawn_text(&song, 0, &fonts);
    let second = drawn_text(&song, 1, &fonts);
    assert!(first.contains(&"one".to_owned()), "{first:?}");
    assert!(first.contains(&"two".to_owned()), "{first:?}");
    assert!(!first.contains(&"alpha".to_owned()), "{first:?}");
    assert!(second.contains(&"alpha".to_owned()), "{second:?}");
    assert!(second.contains(&"beta".to_owned()), "{second:?}");
    assert!(!second.contains(&"one".to_owned()), "{second:?}");
}

#[test]
fn lyric_syllables_are_drawn_under_the_staff() {
    let mut song = testing::song_with_notes(&[
        (4, &[TestNote::new(1, 5)]),
        (4, &[TestNote::new(1, 5)]),
        (4, &[]),
        (4, &[]),
    ])
    .unwrap();
    let _line = song
        .set_lyric_line(song.lyric_track(), 0, MeasureIndex::new(0), "Hel lo world")
        .unwrap();
    let fonts = Fonts::bundled().unwrap();
    let layout =
        layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap();
    let texts: Vec<(String, f32, f32)> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, at, .. } => Some((text.clone(), at.x, at.y)),
            _ => None,
        })
        .collect();
    let syllables: Vec<&(String, f32, f32)> = texts
        .iter()
        .filter(|(text, _, _)| matches!(text.as_str(), "Hel" | "lo" | "world"))
        .collect();
    assert_eq!(syllables.len(), 3, "{texts:?}");
    // The syllables run left to right.
    assert!(syllables[1].1 > syllables[0].1);
    assert!(syllables[2].1 > syllables[1].1);
    // They share a row under the staff.
    assert!((syllables[0].2 - syllables[1].2).abs() < f32::EPSILON);
}

/// The lyric syllables (baseline and font) and the baselines of the fret numbers "5".
#[allow(clippy::unwrap_used)]
fn placed(options: &LayoutOptions) -> (Vec<(f32, TextFont)>, Vec<f32>) {
    let mut song = testing::song_with_notes(&[
        (4, &[TestNote::new(6, 5)]),
        (4, &[TestNote::new(6, 5)]),
        (4, &[TestNote::new(6, 5)]),
        (4, &[]),
    ])
    .unwrap();
    let _line = song
        .set_lyric_line(song.lyric_track(), 0, MeasureIndex::new(0), "Hel lo+you")
        .unwrap();
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(&song, TrackIndex::new(0), options, &fonts).unwrap();
    let mut lyrics = Vec::new();
    let mut frets = Vec::new();
    for op in &layout.ops {
        if let DrawOp::Text { text, at, font, .. } = op {
            match text.as_str() {
                "Hel" | "lo you" => lyrics.push((at.y, *font)),
                "5" => frets.push(at.y),
                _ => {}
            }
        }
    }
    (lyrics, frets)
}

#[test]
fn lyrics_go_between_notation_and_tab_in_bold() {
    let (lyrics, frets) = placed(&LayoutOptions::default());
    // Two syllables: "lo+you" shares one beat, with a space.
    assert_eq!(lyrics.len(), 2, "{lyrics:?}");
    assert!(lyrics.iter().all(|(_, font)| *font == TextFont::Bold));
    let lowest_fret = frets.iter().copied().fold(f32::MIN, f32::max);
    let tab_top = lowest_fret - 5.0 * LayoutOptions::default().tab_line_spacing;
    // Above the tab (its top line), not under it.
    assert!(
        lyrics.iter().all(|(y, _)| *y < tab_top),
        "{lyrics:?} {tab_top}"
    );
}

#[test]
fn without_notation_lyrics_go_under_the_tab() {
    let options = LayoutOptions {
        notation: false,
        ..LayoutOptions::default()
    };
    let (lyrics, frets) = placed(&options);
    let lowest_fret = frets.iter().copied().fold(f32::MIN, f32::max);
    // Below the fret numbers on the lowest string, clear of them.
    assert!(
        lyrics.iter().all(|(y, _)| *y > lowest_fret + 1.0),
        "{lyrics:?} {lowest_fret}"
    );
}

/// Guitar Pro writes a piano's lyrics at its first staff only. Fingers without strings are
/// numbered from the thumb.
#[test]
fn a_piano_has_words_at_its_first_staff_and_its_fingers_numbered() {
    use gscore_model::{Finger, Hand, NoteEffect, StaffIndex, StringNumber};
    let mut song = testing::song_with_two_staves().unwrap();
    let track = TrackIndex::new(0);
    let _ = song
        .set_lyric_line(track, 0, MeasureIndex::new(0), "word")
        .unwrap();
    for (staff, hand, finger) in [
        (0, Hand::Right, Finger::Thumb),
        (1, Hand::Left, Finger::Little),
    ] {
        let at = gscore_model::BeatPosition {
            track,
            staff: StaffIndex::new(staff),
            measure: MeasureIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        let string = StringNumber::new(1).unwrap();
        let _ = song
            .set_note_effect(at, string, NoteEffect::Finger(hand, Some(finger)))
            .unwrap();
    }
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(&song, track, &LayoutOptions::default(), &fonts).unwrap();
    let y = |wanted: &str| height_of(&layout, wanted).unwrap();
    assert!(y("1") < y("word"), "{} {}", y("1"), y("word"));
    assert!(y("word") < y("5"), "{} {}", y("word"), y("5"));
}

/// Where the lowest `wanted` is drawn.
fn height_of(layout: &gscore_layout::Layout, wanted: &str) -> Option<f32> {
    let mut found = layout.ops.iter().filter_map(|op| match op {
        DrawOp::Text { text, at, .. } if text == wanted => Some(at.y),
        _ => None,
    });
    found.next_back()
}

/// Below the staff, above it under the other marks, or nowhere: as the page setup says, with
/// every kind of staff.
#[test]
fn lyrics_go_where_the_page_setup_puts_them() {
    use gscore_model::{LyricPlace, TrackStaves};
    let high = [TestNote::new(1, 20)];
    let mut song = testing::song_with_notes_on_tracks(1, &[(4, &high[..]); 4]).unwrap();
    let track = TrackIndex::new(0);
    let bar = MeasureIndex::new(0);
    for (line, text) in ["one two", "uno dos"].into_iter().enumerate() {
        let line = u8::try_from(line).unwrap();
        let _ = song.set_lyric_line(track, line, bar, text).unwrap();
    }
    let color = gscore_model::Section::DEFAULT_COLOR;
    let _ = song.set_section(bar, "Verse", color).unwrap();
    let fonts = Fonts::bundled().unwrap();
    for (notation, tab, slash) in [
        (true, true, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let staves = TrackStaves::from_flags(notation, tab, slash);
        let mut look = |lyrics| {
            let mut setup = song.page_setup();
            setup.lyrics = lyrics;
            let _ = song.set_page_setup(setup).unwrap();
            let options = LayoutOptions {
                track_staves: vec![(track, staves)],
                ..LayoutOptions::default().with_page_setup(&setup)
            };
            layout_track(&song, track, &options, &fonts).unwrap()
        };
        let [below, above, hidden] = LyricPlace::ALL.map(&mut look);
        assert_eq!(height_of(&hidden, "one"), None);
        let staff_top = |layout: &gscore_layout::Layout| layout.places.systems[0].top;
        let words = |layout| ["one", "uno"].map(|word| height_of(layout, word).unwrap());
        let [first, second] = words(&below);
        assert!(staff_top(&below) < first && first < second, "{staves:?}");
        let [first, second] = words(&above);
        let section = height_of(&above, "Verse").unwrap();
        assert!(section < first && first < second, "{staves:?}");
        assert!(second < staff_top(&above), "{staves:?}");
        // The lines take their room above, and none below.
        assert!(staff_top(&hidden) + 2.0 < staff_top(&above), "{staves:?}");
        assert!(hidden.height < above.height, "{staves:?}");
    }
}
