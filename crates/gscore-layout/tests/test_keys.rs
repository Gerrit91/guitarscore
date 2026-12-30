//! Key signatures: their accidentals at the start of each system, and the accidentals that
//! the key signature makes unnecessary.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{DrawOp, Glyph, Layout};
use gscore_model::{MeasureIndex, TrackIndex, TrackStaves, testing};

/// Where the layout draws `glyph`.
fn glyphs(layout: &Layout, glyph: Glyph) -> Vec<(f32, f32)> {
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: drawn, at, ..
            } if *drawn == glyph => Some((at.x, at.y)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_sharp_key_signature_is_written_at_each_system_start() {
    let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(0), 2, false)
        .unwrap();
    let laid = common::layout(&song, 0);
    let systems = laid.places.systems.len();
    assert!(systems >= 1);
    // D major has F sharp and C sharp, at the start of every system.
    assert_eq!(glyphs(&laid, Glyph::Sharp).len(), 2 * systems);
    assert!(glyphs(&laid, Glyph::Flat).is_empty());
}

#[test]
fn a_key_signature_removes_the_accidentals_of_its_notes() {
    // String 1, fret 2 sounds F sharp.
    let song = common::with_notes(
        testing::song(&[testing::GUITAR_6], 1).unwrap(),
        &[(0, 0, 1, 2)],
    );
    // In C major the note needs a sharp accidental.
    let plain = common::layout(&song, 0);
    assert_eq!(glyphs(&plain, Glyph::Sharp).len(), 1);
    // In D major the key signature has both sharps; the note adds none.
    let mut keyed = song.clone();
    let _ = keyed
        .set_key_signature(MeasureIndex::new(0), 2, false)
        .unwrap();
    let laid = common::layout(&keyed, 0);
    assert_eq!(glyphs(&laid, Glyph::Sharp).len(), 2);
}

#[test]
fn a_flat_key_writes_flats_and_removes_their_accidentals() {
    // String 3, fret 3 sounds B flat.
    let song = common::with_notes(
        testing::song(&[testing::GUITAR_6], 1).unwrap(),
        &[(0, 0, 3, 3)],
    );
    // C major spells it A sharp and shows the accidental.
    let plain = common::layout(&song, 0);
    assert_eq!(glyphs(&plain, Glyph::Sharp).len(), 1);
    assert!(glyphs(&plain, Glyph::Flat).is_empty());
    // F major's signature has the B flat; the note adds no accidental.
    let mut keyed = song.clone();
    let _ = keyed
        .set_key_signature(MeasureIndex::new(0), -1, false)
        .unwrap();
    let laid = common::layout(&keyed, 0);
    assert_eq!(glyphs(&laid, Glyph::Flat).len(), 1);
    assert!(glyphs(&laid, Glyph::Sharp).is_empty());
}

#[test]
fn a_key_change_cancels_the_accidentals_it_drops() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(0), 2, false)
        .unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(1), 0, false)
        .unwrap();
    let laid = common::layout(&song, 0);
    // D major's two sharps at the start, then F natural and C natural to cancel them.
    assert_eq!(glyphs(&laid, Glyph::Sharp).len(), 2);
    assert_eq!(glyphs(&laid, Glyph::Natural).len(), 2);
}

#[test]
fn a_tab_only_score_shows_the_key_signature_on_the_tab_staff() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(0), -2, false)
        .unwrap();
    let laid = common::layout_tab_only(&song, 0);
    let systems = laid.places.systems.len();
    let flats = glyphs(&laid, Glyph::Flat);
    assert_eq!(flats.len(), 2 * systems);
    // They stay within the tab staff's height.
    let system = &laid.places.systems[0];
    let bottom = system.top + 5.0 * system.string_spacing;
    for (_, y) in flats {
        assert!(
            (system.top..=bottom).contains(&y),
            "a key signature at y {y} is outside the staff {system:?}"
        );
    }
}

#[test]
fn a_drum_track_has_no_key_signature() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let _ = song.set_track_drums(TrackIndex::new(0), true).unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(0), 3, false)
        .unwrap();
    let laid = common::layout(&song, 0);
    assert!(glyphs(&laid, Glyph::Sharp).is_empty());
}

#[test]
fn a_chosen_accidental_moves_the_note_to_its_own_line() {
    use gscore_model::testing::{TestNote, song_with_notes};
    use gscore_model::{Accidental, NoteEffect, StringNumber};
    // F sharp on the highest string.
    let note = [TestNote::new(1, 2)];
    let mut song = song_with_notes(&[(4, &note)]).unwrap();
    // Below the clef's line, as the staff itself may move.
    let head = |song: &gscore_model::Song| {
        let layout = common::layout(song, 0);
        glyphs(&layout, Glyph::NoteheadBlack)[0].1 - glyphs(&layout, Glyph::GClef8vb)[0].1
    };
    let as_sharp = head(&song);
    for (accidental, glyph, steps) in [
        (Accidental::Flat, Glyph::Flat, -0.5),
        (Accidental::DoubleSharp, Glyph::DoubleSharp, 0.5),
    ] {
        let at = gscore_model::BeatPosition {
            track: TrackIndex::new(0),
            staff: gscore_model::StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        let string = StringNumber::new(1).unwrap();
        let effect = NoteEffect::Accidental(Some(accidental));
        let _ = song.set_note_effect(at, string, effect).unwrap();
        assert_eq!(glyphs(&common::layout(&song, 0), glyph).len(), 1);
        assert!(
            (head(&song) - as_sharp - steps).abs() < 0.01,
            "{accidental:?}: {} {as_sharp}",
            head(&song)
        );
    }
}

/// One track in B flat major with a B flat (string 3, fret 3) and an F sharp (string 1, fret
/// 2), read by an instrument `semitones` and `octave` below what it reads.
fn read_by(semitones: i32, octave: i32, tab: bool) -> gscore_model::Song {
    let mut song = common::with_notes(
        testing::song(&[testing::GUITAR_6], 1).unwrap(),
        &[(0, 0, 3, 3), (0, 1, 1, 2)],
    );
    let _ = song
        .set_key_signature(MeasureIndex::new(0), -2, false)
        .unwrap();
    let track = TrackIndex::new(0);
    let staves = if tab {
        TrackStaves::NOTATION_AND_TAB
    } else {
        TrackStaves::NOTATION_ONLY
    };
    let _ = song.set_track_staves(track, staves);
    let _ = song
        .set_notation_transposition(track, semitones, octave)
        .unwrap();
    song
}

/// The heights of the note heads, from left to right, below the clef.
fn heads(layout: &Layout) -> Vec<f32> {
    let clef = [Glyph::GClef, Glyph::GClef8vb]
        .into_iter()
        .flat_map(|glyph| glyphs(layout, glyph))
        .next()
        .unwrap()
        .1;
    let mut heads: Vec<_> = [
        Glyph::NoteheadBlack,
        Glyph::NoteheadHalf,
        Glyph::NoteheadWhole,
    ]
    .into_iter()
    .flat_map(|glyph| glyphs(layout, glyph))
    .collect();
    heads.sort_by(|a, b| a.0.total_cmp(&b.0));
    heads.into_iter().map(|(_, y)| y - clef).collect()
}

#[test]
fn a_transposing_instrument_reads_its_own_key_and_notes() {
    let guitar = common::layout(&read_by(0, -1, false), 0);
    // Two flats of B flat major, and the F sharp is written G flat in it.
    assert_eq!(glyphs(&guitar, Glyph::Flat).len(), 3);
    assert_eq!(glyphs(&guitar, Glyph::Sharp).len(), 0);

    // A B flat instrument reads C major: C, and an F sharp as G sharp.
    let clarinet = common::layout(&read_by(-2, -1, false), 0);
    assert_eq!(glyphs(&clarinet, Glyph::Flat).len(), 0);
    assert_eq!(glyphs(&clarinet, Glyph::Sharp).len(), 1);
    // B flat up to C is half a space.
    let up = heads(&guitar)[0] - heads(&clarinet)[0];
    assert!((up - 0.5).abs() < 0.01, "{up}");

    // Written at pitch it stands an octave (seven steps) lower.
    let low = common::layout(&read_by(0, 0, false), 0);
    let down = heads(&low)[0] - heads(&guitar)[0];
    assert!((down - 3.5).abs() < 0.01, "{down}");
}

#[test]
fn a_clef_has_an_8_below_only_where_the_notes_sound_an_octave_lower() {
    // Semitones, octaves, concert tone; whether the 8 is there.
    for (semitones, octave, concert, eight) in [
        (0, -1, false, true),
        (0, 0, false, false),
        (0, 1, false, false),
        // A tenor saxophone: a whole tone more than the octave, which concert tone takes back.
        (-2, -1, false, false),
        (-2, -1, true, true),
        (-2, 0, true, false),
    ] {
        let mut song = read_by(semitones, octave, true);
        let setup = gscore_model::PageSetup {
            concert_tone: concert,
            ..song.page_setup()
        };
        let _ = song.set_page_setup(setup).unwrap();
        let layout = common::layout(&song, 0);
        let clefs = |glyph| glyphs(&layout, glyph).len();
        assert_eq!(
            (clefs(Glyph::GClef8vb) == 1, clefs(Glyph::GClef) == 1),
            (eight, !eight),
            "{semitones} {octave} {concert}"
        );
    }
}

#[test]
fn concert_tone_shows_every_instrument_alike_and_a_cache_follows() {
    let fonts = gscore_layout::Fonts::bundled().unwrap();
    let options = gscore_layout::LayoutOptions::default();
    let track = TrackIndex::new(0);
    let mut cache = gscore_layout::LayoutCache::default();
    let guitar = common::layout(&read_by(0, -1, true), 0);
    let mut song = read_by(-2, -1, true);
    let written = cache.layout(&song, track, &options, &fonts).unwrap();
    assert_eq!(written.ops, common::layout(&song, 0).ops);
    assert_ne!(written.ops, guitar.ops);
    let setup = gscore_model::PageSetup {
        concert_tone: true,
        ..song.page_setup()
    };
    let _ = song.set_page_setup(setup).unwrap();
    let concert = cache.layout(&song, track, &options, &fonts).unwrap();
    assert_eq!(concert.ops, guitar.ops, "also the octave of a guitar stays");
}

#[test]
fn a_tab_is_the_same_whatever_the_instrument_reads() {
    let tab = |semitones| {
        let mut song = read_by(semitones, -1, true);
        let only = TrackStaves::TAB_ONLY;
        let _ = song.set_track_staves(TrackIndex::new(0), only).unwrap();
        common::layout(&song, 0).ops
    };
    assert_eq!(tab(-2), tab(0));
}
