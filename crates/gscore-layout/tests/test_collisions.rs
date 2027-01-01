//! No two things the layout draws (notes, symbols, text) run into each other: a generic
//! check over every drawn glyph and text, on the files in `testdata/` and on songs made
//! of unusual things.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod common;

use common::collide::{Ink, collisions, measure_at};
use gscore_layout::{Fonts, LayoutOptions, layout_track, layout_tracks};
use gscore_model::TrackIndex;

/// Every file in `testdata/`, each track alone (with notation, tab alone, on pages) and
/// all tracks together: nothing runs into anything. `COLLIDE_SPOTS=<dir>` writes a picture
/// of the first collision of each kind there.
#[test]
fn the_test_files_draw_nothing_on_top_of_each_other() {
    let fonts = Fonts::bundled().unwrap();
    let mut total = 0;
    let spots = std::env::var("COLLIDE_SPOTS").ok();
    let mut seen = std::collections::HashSet::new();
    for file in common::TESTDATA {
        let song = common::open(file);
        let tracks: Vec<TrackIndex> = (0..song.tracks().len()).map(TrackIndex::new).collect();
        let mut variants: Vec<(String, gscore_layout::Layout)> = Vec::new();
        for &track in &tracks {
            for (name, options) in [
                ("default", LayoutOptions::default()),
                (
                    "tab only",
                    LayoutOptions {
                        notation: false,
                        ..LayoutOptions::default()
                    },
                ),
                ("pages", LayoutOptions::default().on_pages()),
                ("rhythm above", rhythm_above(true)),
                ("tab only, rhythm above", rhythm_above(false)),
            ] {
                variants.push((
                    format!("track {} {name}", track.get()),
                    layout_track(&song, track, &options, &fonts).unwrap(),
                ));
            }
        }
        variants.push((
            "all tracks".into(),
            layout_tracks(&song, &tracks, tracks[0], &LayoutOptions::default(), &fonts).unwrap(),
        ));
        for (name, layout) in &variants {
            for c in collisions(layout, &fonts) {
                total += 1;
                let bar = measure_at(layout, c.a.left.max(c.b.left), c.a.top.max(c.b.top));
                println!("{file} {name} bar {bar:?}: {c}");
                if let Some(dir) = &spots {
                    let kind = format!("{:?}-{:?}", c.a.ink, c.b.ink);
                    let kind: String = kind
                        .chars()
                        .filter(|ch| ch.is_alphanumeric() || *ch == '-')
                        .take(60)
                        .collect();
                    if seen.insert(kind.clone()) {
                        let path = format!("{dir}/{}-{kind}.svg", seen.len());
                        std::fs::write(&path, common::collide::spot_svg(layout, &c)).unwrap();
                        println!("  -> {path}");
                    }
                }
            }
        }
    }
    println!("TOTAL {total}");
    assert_eq!(
        total, 0,
        "{total} collisions in the test files (listed above)"
    );
}

use common::build::{Build, at_on, value};
use gscore_model::{
    AccentKind, Barre, BeatEffect, BendKind, BendPoint, BendShape, Direction, Dynamic, Fermata,
    Finger, Fret, Golpe, Grace, GraceSpeed, Hand, Harmonic, HarmonicKind, MeasureIndex, NoteEffect,
    OctaveSign, Ornament, Repeat, SlapKind, SlideKind, Song, Stroke, StrokeDirection, TabRhythm,
    TrackColor, TremoloSpeed, Trill, TrillSpeed, Vibrato, Wah, WhammyShape,
};

/// Every note effect alone, each with its arguments.
fn note_effects() -> Vec<NoteEffect> {
    vec![
        NoteEffect::Hammer(true),
        NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        NoteEffect::Bend(Some(
            BendShape::new(
                BendKind::Release,
                vec![
                    BendPoint {
                        position: 0,
                        value: 6,
                    },
                    BendPoint {
                        position: 6,
                        value: 6,
                    },
                    BendPoint {
                        position: 12,
                        value: 0,
                    },
                ],
            )
            .unwrap(),
        )),
        NoteEffect::Slide(SlideKind::ShiftSlideTo, true),
        NoteEffect::Slide(SlideKind::IntoFromBelow, true),
        NoteEffect::Slide(SlideKind::OutDownwards, true),
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Natural,
            node: None,
        })),
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Artificial,
            node: Some(12),
        })),
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Pinch,
            node: Some(12),
        })),
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Tapped,
            node: Some(12),
        })),
        NoteEffect::Ghost(true),
        NoteEffect::Accent(Some(AccentKind::Normal)),
        NoteEffect::Accent(Some(AccentKind::Heavy)),
        NoteEffect::PalmMute(true),
        NoteEffect::LetRing(true),
        NoteEffect::Staccato(true),
        NoteEffect::Trill(Some(Trill {
            fret: Some(15),
            speed: TrillSpeed::Sixteenth,
        })),
        NoteEffect::TremoloPicking(Some(TremoloSpeed::ThirtySecond)),
        NoteEffect::LeftHandTap(true),
        NoteEffect::StringNumber(true),
        NoteEffect::Finger(Hand::Left, Some(Finger::Ring)),
        NoteEffect::Finger(Hand::Right, Some(Finger::Index)),
        NoteEffect::Vibrato(Some(Vibrato::Wide)),
        NoteEffect::Grace(Some(Grace {
            fret: Fret::new(14).unwrap(),
            speed: GraceSpeed::Normal,
            on_beat: false,
            dead: false,
            hammer: false,
        })),
        NoteEffect::Ornament(Some(Ornament::UpperMordent)),
        NoteEffect::Ornament(Some(Ornament::LowerMordent)),
        NoteEffect::Ornament(Some(Ornament::Turn)),
    ]
}

/// Every beat effect alone.
fn beat_effects() -> Vec<BeatEffect> {
    vec![
        BeatEffect::PickStroke(Some(StrokeDirection::Down)),
        BeatEffect::PickStroke(Some(StrokeDirection::Up)),
        BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Down))),
        BeatEffect::Slap(Some(SlapKind::Tapping)),
        BeatEffect::Slap(Some(SlapKind::Popping)),
        BeatEffect::FadeIn(true),
        BeatEffect::Whammy(Some(
            WhammyShape::new(vec![
                BendPoint {
                    position: 0,
                    value: 0,
                },
                BendPoint {
                    position: 12,
                    value: -12,
                },
            ])
            .unwrap(),
        )),
        BeatEffect::Vibrato(Some(Vibrato::Slight)),
        BeatEffect::Arpeggio(Some(Stroke::arpeggio(StrokeDirection::Up))),
        BeatEffect::DeadSlapped(true),
        BeatEffect::Rasgueado(Some(gscore_model::Rasgueado::AmiTriplet)),
        BeatEffect::FadeOut(true),
        BeatEffect::VolumeSwell(true),
        BeatEffect::Wah(Some(Wah::Open)),
        BeatEffect::Wah(Some(Wah::Closed)),
        BeatEffect::Golpe(Some(Golpe::Finger)),
        BeatEffect::Golpe(Some(Golpe::Thumb)),
        BeatEffect::Slashed(true),
        BeatEffect::Barre(Some(Barre {
            fret: 8,
            half: true,
        })),
        BeatEffect::Octave(Some(OctaveSign::Ottava)),
        BeatEffect::Octave(Some(OctaveSign::QuindicesimaBassa)),
    ]
}

/// Places to try a note: high with a sharp above the staff, low with ledger lines below,
/// a two-digit chord, an open chord, a cluster with seconds.
const NOTE_SPOTS: [&[(u8, u8)]; 5] = [
    &[(1, 18)],
    &[(6, 1)],
    &[(1, 15), (2, 17), (3, 16)],
    &[(1, 0), (2, 1), (3, 0), (4, 2), (5, 3)],
    &[(2, 3), (3, 5), (4, 7)],
];

fn with_spots(build: &mut Build, measure: usize) {
    for (beat, notes) in NOTE_SPOTS.iter().take(4).enumerate() {
        build.chord(measure, beat, notes);
    }
}

/// Unusual songs, by name.
fn unusual_songs() -> Vec<(String, Song)> {
    let mut songs = Vec::new();
    let guitar = gscore_model::testing::GUITAR_6;

    // Every note effect on each kind of note, one bar per effect.
    let effects = note_effects();
    let mut b = Build::new(&[guitar], effects.len());
    for (m, effect) in effects.iter().enumerate() {
        with_spots(&mut b, m);
        for (beat, notes) in NOTE_SPOTS.iter().take(4).enumerate() {
            for &(string, _) in notes.iter() {
                b.note_effect(m, beat, string, effect.clone());
            }
        }
    }
    songs.push(("note effects".into(), b.song));

    // Pairs of note effects on the same eighths.
    let mut pairs = Vec::new();
    for (i, x) in effects.iter().enumerate() {
        for y in effects.iter().skip(i + 1) {
            pairs.push((x.clone(), y.clone()));
        }
    }
    let bars = pairs.len().div_ceil(8);
    let mut b = Build::new(&[guitar], bars);
    for m in 0..bars {
        b.even(m, 8, 8);
    }
    for (i, (x, y)) in pairs.iter().enumerate() {
        let (m, beat) = (i / 8, i % 8);
        let notes = NOTE_SPOTS[i % NOTE_SPOTS.len()];
        b.chord(m, beat, notes);
        for &(string, _) in notes {
            // Some pairs do not go together (the model refuses them); skip those.
            for effect in [x, y] {
                let _ = b.song.set_note_effect(
                    at_on(0, m, beat),
                    gscore_model::StringNumber::new(string).unwrap(),
                    effect.clone(),
                );
            }
        }
    }
    songs.push(("note effect pairs".into(), b.song));

    // Every beat effect, on each kind of note.
    let beat_fx = beat_effects();
    let mut b = Build::new(&[guitar], beat_fx.len());
    for (m, effect) in beat_fx.iter().enumerate() {
        with_spots(&mut b, m);
        for beat in 0..4 {
            let _ = b.song.set_beat_effect(at_on(0, m, beat), effect.clone());
        }
    }
    songs.push(("beat effects".into(), b.song));

    // Beat effects next to each other on sixteenths, with note effects too, and a wah sign
    // over every beat.
    let beside_wah: Vec<&BeatEffect> = beat_fx
        .iter()
        .filter(|effect| !matches!(effect, BeatEffect::Wah(_)))
        .collect();
    let mut b = Build::new(&[guitar], 4);
    for m in 0..4 {
        b.even(m, 16, 16);
        for beat in 0..16 {
            let notes = NOTE_SPOTS[(beat + m) % NOTE_SPOTS.len()];
            b.chord(m, beat, notes);
            let _ = b.song.set_beat_effect(
                at_on(0, m, beat),
                beside_wah[(beat * 3 + m) % beside_wah.len()].clone(),
            );
            let wah = [Wah::Open, Wah::Closed][beat % 2];
            let _ = b
                .song
                .set_beat_effect(at_on(0, m, beat), BeatEffect::Wah(Some(wah)))
                .unwrap();
            let _ = b.song.set_note_effect(
                at_on(0, m, beat),
                gscore_model::StringNumber::new(notes[0].0).unwrap(),
                effects[(beat * 5 + m) % effects.len()].clone(),
            );
        }
    }
    songs.push(("dense effects".into(), b.song));

    // A dynamic change on every sixteenth, high and low notes, beat texts.
    let mut b = Build::new(&[guitar], 2);
    let dynamics = [
        Dynamic::Ppp,
        Dynamic::Fff,
        Dynamic::Mf,
        Dynamic::Ff,
        Dynamic::Mp,
        Dynamic::Pp,
        Dynamic::F,
        Dynamic::P,
    ];
    for m in 0..2 {
        b.even(m, 16, 16);
        for beat in 0..16 {
            b.chord(m, beat, NOTE_SPOTS[beat % 2]);
            let _ = b
                .song
                .set_dynamic(at_on(0, m, beat), dynamics[beat % dynamics.len()])
                .unwrap();
            if m == 1 {
                let _ = b
                    .song
                    .set_beat_text(at_on(0, m, beat), "cresc. molto")
                    .unwrap();
            }
        }
    }
    songs.push(("dynamics and texts".into(), b.song));

    // Everything a bar can carry on one bar, at a line start and in the middle of a line.
    let mut b = Build::new(&[guitar], 8);
    for m in [0, 2, 5] {
        let measure = MeasureIndex::new(m);
        let _ = b
            .song
            .set_section(
                measure,
                "A very long section name indeed",
                TrackColor::DEFAULT,
            )
            .unwrap();
        let _ = b.song.set_measure_tempo(measure, 240 - m as u32).unwrap();
        let _ = b
            .song
            .set_key_signature(measure, if m == 2 { -7 } else { 7 }, false)
            .unwrap();
        let _ = b.song.set_time_signature(measure, 7, 8).unwrap();
        let _ = b
            .song
            .set_repeat(
                measure,
                Repeat {
                    start: true,
                    end_repeats: None,
                    endings: 0,
                },
            )
            .unwrap();
        let _ = b
            .song
            .set_directions(
                measure,
                &[Direction::Segno, Direction::DaSegnoSegnoAlDoubleCoda],
            )
            .unwrap();
        let _ = b
            .song
            .set_fermata(measure, gscore_model::Duration::ZERO, Some(Fermata::Long));
    }
    for m in [1, 4, 7] {
        let measure = MeasureIndex::new(m);
        let _ = b.song.set_repeat(
            measure,
            Repeat {
                start: false,
                end_repeats: Some(12),
                endings: 0,
            },
        );
        let _ = b.song.set_directions(
            measure,
            &[Direction::Coda, Direction::DaCapoAlFine, Direction::Fine],
        );
    }
    for m in 0..8 {
        b.chord(m, 0, &[(1, 20), (2, 20)]);
        b.chord(m, 1, &[(6, 0)]);
    }
    songs.push(("crowded bars".into(), b.song));

    // Lyrics with long syllables on sixteenths, and chord names on eighths.
    let mut b = Build::new(&[guitar], 2);
    b.even(0, 16, 16).even(1, 8, 8);
    for beat in 0..16 {
        b.chord(0, beat, NOTE_SPOTS[beat % NOTE_SPOTS.len()]);
    }
    for beat in 0..8 {
        b.chord(1, beat, NOTE_SPOTS[3]);
        let diagram = gscore_model::ChordDiagram {
            name: format!("C#m7b5add{beat}"),
            string_count: 6,
            fret_count: 5,
            base_fret: 1,
            frets: vec![(1, 0), (2, 1), (3, 0), (4, 2), (5, 3), (6, -1)],
            ..gscore_model::ChordDiagram::new("")
        };
        let _ = b.song.set_chord_diagram(at_on(0, 1, beat), Some(&diagram));
    }
    let _ = b.song.set_lyric_line(
        TrackIndex::new(0),
        0,
        MeasureIndex::new(0),
        "Extraordinarily un-be-liev-able wonderful-ly mis-un-der-stand-ings everywhere-and-ever",
    );
    songs.push(("lyrics and chords".into(), b.song));

    // Rhythms: tuplets, dots, the shortest values, rests between.
    let mut b = Build::new(&[guitar], 4);
    b.rhythm(
        0,
        &[
            value(8, 0, Some((3, 2))),
            value(8, 0, Some((3, 2))),
            value(8, 0, Some((3, 2))),
            value(16, 0, Some((5, 4))),
            value(16, 0, Some((5, 4))),
            value(16, 0, Some((5, 4))),
            value(16, 0, Some((5, 4))),
            value(16, 0, Some((5, 4))),
            value(4, 2, None),
            value(16, 0, None),
        ],
    );
    b.rhythm(1, &[value(64, 0, None); 16]);
    b.rhythm(2, &[value(128, 0, None); 16]);
    b.rhythm(
        3,
        &[
            value(2, 1, None),
            value(8, 0, Some((7, 4))),
            value(8, 0, Some((7, 4))),
            value(8, 0, Some((7, 4))),
        ],
    );
    for (m, n) in [(0, 10), (1, 16), (2, 16), (3, 4)] {
        for beat in 0..n {
            if beat % 3 != 2 {
                b.chord(m, beat, NOTE_SPOTS[beat % NOTE_SPOTS.len()]);
            }
        }
    }
    songs.push(("rhythms".into(), b.song));

    // Bars that start with a tuplet, with long bar numbers: notes low and high, and rests.
    let triplet = value(8, 0, Some((3, 2)));
    let mut b = Build::new(&[guitar], 112);
    for m in 0..112 {
        let quarter = value(4, 0, None);
        let rhythm = [triplet, triplet, triplet, quarter, quarter, quarter];
        b.rhythm(m, &rhythm);
        for beat in 0..3 {
            match m % 4 {
                0 => b.note(m, beat, 4, 2),
                1 => b.note(m, beat, 2, 3),
                2 => b.note(m, beat, 6, 0),
                _ => &mut b,
            };
        }
    }
    songs.push(("tuplets at the bar line".into(), b.song));

    // A second voice with accidentals close to the first one's notes in parentheses.
    let mut b = Build::new(&[guitar], 12);
    for m in 0..12 {
        for beat in 0..4 {
            let (string, fret) = [(2, 3), (3, 2), (1, 0), (2, 0)][beat];
            let first = string;
            b.note(m, beat, string, fret);
            b.note_effect(m, beat, string, NoteEffect::Ghost(true));
            let mut at = at_on(0, m, beat);
            at.voice = gscore_model::VoiceIndex::new(1);
            let quarter = value(4, 0, None);
            let _ = b.song.insert_beat(at, quarter).unwrap();
            // Two voices on one string is another matter.
            let lower = [(6, 40), (5, 45), (4, 50), (3, 55)];
            let mut others = lower.iter().cycle().skip((m + beat) % 4);
            let &(string, open) = others.find(|(string, _)| *string != first).unwrap();
            let pitch = [64, 59, 55, 50, 45, 40][usize::from([2, 3, 1, 2][beat] - 1_u8)] + fret;
            let own = (i16::from(pitch) + i16::try_from(m).unwrap() - 6 - open).clamp(0, 24);
            let _ = b
                .song
                .set_note(
                    at,
                    gscore_model::StringNumber::new(string).unwrap(),
                    Fret::new(u8::try_from(own).unwrap()).unwrap(),
                )
                .unwrap();
            if m % 2 == 1 {
                let string = gscore_model::StringNumber::new(string).unwrap();
                let _ = b.song.set_note_effect(at, string, NoteEffect::Ghost(true));
            }
        }
    }
    songs.push(("voices in parentheses".into(), b.song));

    // Extended ranges: 7- and 8-string guitars, bass, very high frets.
    for (name, tuning) in [
        ("7-string", gscore_model::testing::GUITAR_7),
        ("8-string", gscore_model::testing::GUITAR_8),
        ("bass", gscore_model::testing::BASS_4),
    ] {
        let mut b = Build::new(&[tuning], 2);
        b.even(0, 8, 8).even(1, 16, 16);
        let strings = tuning.len() as u8;
        for beat in 0..8 {
            b.note(0, beat, strings - (beat as u8 % 2), (beat as u8) * 3);
            b.note(0, beat, 1, 24 - beat as u8);
        }
        for beat in 0..16 {
            b.note(1, beat, (beat as u8 % strings) + 1, 20 + (beat as u8 % 5));
        }
        songs.push((name.into(), b.song));
    }
    songs
}

/// A lyric or beat text longer than any effect's sign.
fn is_long_text(ink: &common::collide::InkBox) -> bool {
    matches!(&ink.ink, Ink::Text { text, .. } if text.len() > 8)
}

/// Every effect, alone and in pairs, and the other unusual songs: nothing drawn on top of
/// anything else, no mark touching a note, no line through a sign.
#[test]
fn unusual_songs_draw_nothing_on_top_of_each_other() {
    let fonts = Fonts::bundled().unwrap();
    let spots = std::env::var("COLLIDE_SPOTS").ok();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    for (song_name, song) in unusual_songs() {
        let tracks: Vec<TrackIndex> = (0..song.track_count()).map(TrackIndex::new).collect();
        for (name, options) in [
            ("default", LayoutOptions::default()),
            (
                "tab only",
                LayoutOptions {
                    notation: false,
                    ..LayoutOptions::default()
                },
            ),
            ("rhythm above", rhythm_above(true)),
            ("tab only, rhythm above", rhythm_above(false)),
        ] {
            let layout = layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
            for c in collisions(&layout, &fonts) {
                // Long words on every sixteenth cannot all fit; these two songs are only
                // looked at for what else they hit.
                if is_long_text(&c.a) && is_long_text(&c.b)
                    || matches!(c.a.ink, Ink::Stroke(_)) && is_long_text(&c.b)
                {
                    continue;
                }
                total += 1;
                let bar = measure_at(&layout, c.a.left.max(c.b.left), c.a.top.max(c.b.top));
                println!("{song_name} | {name} | bar {bar:?}: {c}");
                if let Some(dir) = &spots {
                    let kind = format!("{song_name}-{:?}-{:?}", c.a.ink, c.b.ink);
                    let kind: String = kind
                        .chars()
                        .filter(|ch| ch.is_alphanumeric() || *ch == '-')
                        .take(70)
                        .collect();
                    if seen.insert(kind.clone()) {
                        let path = format!("{dir}/u{}-{kind}.svg", seen.len());
                        std::fs::write(&path, common::collide::spot_svg(&layout, &c)).unwrap();
                    }
                }
            }
        }
    }
    println!("TOTAL {total}");
    assert_eq!(total, 0, "{total} collisions (listed above)");
}

/// Lays out `song` (all its tracks) with `options` and fails on any collision.
fn check(song: &Song, options: &LayoutOptions, what: &str) {
    let fonts = Fonts::bundled().unwrap();
    let tracks: Vec<TrackIndex> = (0..song.track_count()).map(TrackIndex::new).collect();
    let layout = layout_tracks(song, &tracks, tracks[0], options, &fonts).unwrap();
    common::collide::assert_no_collisions(&layout, what);
}

/// The first voice's rhythm over the tab, the second's under it.
fn rhythm_above(notation: bool) -> LayoutOptions {
    let mut tab_voices = TabRhythm::USUAL;
    tab_voices[0] = TabRhythm::Above;
    LayoutOptions {
        notation,
        tab_rhythm: true,
        tab_voices,
        ..LayoutOptions::default()
    }
}

fn tab_only() -> LayoutOptions {
    LayoutOptions {
        notation: false,
        ..LayoutOptions::default()
    }
}

/// A key signature whose sharps stand out over the staff (F# on the top line, G# above
/// it), on the first bar and on a key change behind a start repeat: the measure number
/// stands above them, and a section name above the number.
#[test]
fn a_measure_number_clears_the_sharps_of_its_key_signature() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 6);
    for m in 0..6 {
        b.note(m, 0, 3, 2);
    }
    let _ = b
        .song
        .set_key_signature(MeasureIndex::new(0), 4, false)
        .unwrap();
    let _ = b
        .song
        .set_key_signature(MeasureIndex::new(3), 7, false)
        .unwrap();
    let _ = b
        .song
        .set_repeat(
            MeasureIndex::new(3),
            Repeat {
                start: true,
                end_repeats: None,
                endings: 0,
            },
        )
        .unwrap();
    let _ = b
        .song
        .set_section(MeasureIndex::new(3), "Chorus", TrackColor::DEFAULT)
        .unwrap();
    check(&b.song, &LayoutOptions::default(), "sharp keys");
}

/// Writes pictures of sample songs to `$COLLIDE_SPOTS` for looking at (not a check).
/// A beat text over a high note with a sharp (A#5 on the high E string's 18th fret):
/// the text stands above the sharp, which reaches higher than the head.
#[test]
fn a_beat_text_clears_the_sharp_of_a_high_note() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.note(m, 0, 1, 18);
        let _ = b
            .song
            .set_beat_text(at_on(0, m, 0), "Left hand tap")
            .unwrap();
    }
    check(&b.song, &LayoutOptions::default(), "beat text over a sharp");
}

/// A dive bomb on the whammy bar, named by a beat text: over a tab alone the text stands
/// above the whammy line's amounts.
#[test]
fn a_beat_text_clears_the_amounts_of_a_whammy_line() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let dive = WhammyShape::new(vec![
        BendPoint {
            position: 0,
            value: 0,
        },
        BendPoint {
            position: 6,
            value: -12,
        },
        BendPoint {
            position: 12,
            value: 0,
        },
    ])
    .unwrap();
    for m in 0..2 {
        b.note(m, 0, 6, 0);
        b.beat_effect(m, 0, BeatEffect::Whammy(Some(dive.clone())));
        let _ = b.song.set_beat_text(at_on(0, m, 0), "Dive bomb").unwrap();
    }
    check(&b.song, &tab_only(), "whammy with a beat text");
}

/// Over notation alone, a beat text stands above the ties and the whammy line of notes high
/// over the staff.
#[test]
fn a_beat_text_clears_the_ties_and_the_whammy_line_of_high_notes() {
    // A whole chord tied into the next bar, just high enough to reach the text.
    let mut ties = common::open("basic/advanced_ornaments.gp");
    let _ = ties.set_track_capo(TrackIndex::new(0), 5).unwrap();
    // Under an empty track: over the first one, the bar numbers lift the text.
    let _ = ties.insert_track(TrackIndex::new(0)).unwrap();
    let options = LayoutOptions {
        empty_staves: gscore_layout::EmptyStaves::Hidden,
        multi_bar_rests: true,
        ..LayoutOptions::default()
            .with_page_setup(&ties.page_setup())
            .on_pages()
    };
    check(&ties, &options, "beat text over ties");

    let notation = LayoutOptions {
        track_staves: vec![(TrackIndex::new(0), gscore_model::TrackStaves::NOTATION_ONLY)],
        ..LayoutOptions::default()
    };
    let mut whammy = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let dive = [(0, 0), (6, -12), (12, -12)]
        .map(|(position, value)| BendPoint { position, value })
        .to_vec();
    for m in 0..2 {
        whammy.note(m, 0, 1, 12);
        let shape = WhammyShape::new(dive.clone()).unwrap();
        whammy.beat_effect(m, 0, BeatEffect::Whammy(Some(shape)));
        let at = at_on(0, m, 0);
        let _ = whammy.song.set_beat_text(at, "Dive bomb").unwrap();
    }
    check(&whammy.song, &notation, "beat text over a whammy line");
}

/// The dynamic changing on every 16th: a dynamic moves a little right of the one before,
/// or into a second row under it, never onto it.
#[test]
fn dynamics_on_every_sixteenth_stay_apart() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let dynamics = [
        Dynamic::Fff,
        Dynamic::Ppp,
        Dynamic::Mf,
        Dynamic::Mp,
        Dynamic::P,
    ];
    for m in 0..2 {
        b.even(m, 16, 16);
        for beat in 0..16 {
            b.note(m, beat, 1, 5);
            let _ = b
                .song
                .set_dynamic(at_on(0, m, beat), dynamics[beat % dynamics.len()])
                .unwrap();
        }
    }
    check(&b.song, &LayoutOptions::default(), "dynamics on 16ths");
    check(&b.song, &tab_only(), "dynamics on 16ths over a tab alone");
}

/// A low note pulls the beam of high eighths with their stems down below the staff: the
/// dynamic under them and the tab's marks above it clear the beam, not just the stems.
#[test]
fn marks_under_the_staff_clear_a_low_beam() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            if beat % 2 == 0 {
                b.note(m, beat, 1, 17);
            } else {
                b.note(m, beat, 3, 0);
            }
        }
        let _ = b.song.set_dynamic(at_on(0, m, 2), Dynamic::Fff).unwrap();
        b.note_effect(
            m,
            2,
            1,
            NoteEffect::Harmonic(Some(Harmonic {
                kind: HarmonicKind::Pinch,
                node: Some(12),
            })),
        );
    }
    check(
        &b.song,
        &LayoutOptions::default(),
        "dynamic under a low beam",
    );
}

/// A low note turns the stems of a beamed group up: the beam then stands high over a note
/// whose own stem would point down. A section name (and a tuplet's number under it) clears
/// it.
#[test]
fn marks_over_the_staff_clear_a_high_beam() {
    for tuplet in [false, true] {
        let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
        for m in 0..2 {
            if tuplet {
                b.rhythm(m, &[value(8, 0, Some((3, 2))); 12]);
            } else {
                b.even(m, 8, 8);
            }
            for beat in 0..if tuplet { 12 } else { 8 } {
                // A D5 (stem down alone) before a low open D.
                if beat % if tuplet { 3 } else { 2 } == 0 {
                    b.note(m, beat, 3, 7);
                } else {
                    b.note(m, beat, 4, 0);
                }
            }
        }
        let bar = MeasureIndex::new(1);
        let _ = b
            .song
            .set_section(bar, "Verse", TrackColor::DEFAULT)
            .unwrap();
        let options = LayoutOptions::default();
        check(&b.song, &options, "section over a high beam");
        // The frame's lines too, not only the name in it.
        let fonts = Fonts::bundled().unwrap();
        let layout = layout_track(&b.song, TrackIndex::new(0), &options, &fonts).unwrap();
        let frame = layout
            .marks
            .iter()
            .find(|mark| matches!(mark.kind, gscore_layout::ScoreMarkKind::Section { .. }))
            .expect("the section's frame")
            .rect;
        for op in &layout.ops {
            if let gscore_layout::DrawOp::Rect { rect, .. } = op {
                let apart = rect.origin.y >= frame.origin.y + frame.height
                    || rect.origin.y + rect.height <= frame.origin.y
                    || rect.origin.x >= frame.origin.x + frame.width
                    || rect.origin.x + rect.width <= frame.origin.x;
                assert!(apart, "a beam {rect:?} runs into the frame {frame:?}");
            }
        }
    }
}

/// 64ths and 128ths: their stems grow with the beams, so the stacked beams stay clear of
/// the heads on the staff and of the fret numbers over a tab alone.
#[test]
fn stacked_beams_of_short_notes_clear_the_notes() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 3);
    b.rhythm(0, &[value(64, 0, None); 16]);
    b.rhythm(1, &[value(128, 0, None); 16]);
    for m in 0..2 {
        for beat in 0..16 {
            b.chord(m, beat, NOTE_SPOTS[beat % 4]);
        }
    }
    check(&b.song, &LayoutOptions::default(), "128ths");
    check(&b.song, &tab_only(), "128ths over a tab alone");
}

/// High grace notes before the second of two low beamed eighths: the beam rises over the
/// graces' stems and flags.
#[test]
fn a_beam_rises_over_grace_notes_inside_its_group() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            b.chord(m, beat, NOTE_SPOTS[1]);
        }
        b.note(m, 1, 1, 17);
        b.note_effect(
            m,
            1,
            1,
            NoteEffect::Grace(Some(Grace {
                fret: Fret::new(18).unwrap(),
                speed: GraceSpeed::Normal,
                on_beat: false,
                dead: false,
                hammer: false,
            })),
        );
    }
    check(&b.song, &LayoutOptions::default(), "graces under a beam");
}

/// A bend let down on the lowest string over a tab alone: its arrow stops just under the
/// tab, so the amount stays clear of the rhythm's beams.
#[test]
fn a_release_on_the_lowest_string_clears_the_rhythm() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let release = BendShape::new(
        BendKind::Release,
        vec![
            BendPoint {
                position: 0,
                value: 6,
            },
            BendPoint {
                position: 6,
                value: 6,
            },
            BendPoint {
                position: 12,
                value: 0,
            },
        ],
    )
    .unwrap();
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            b.note(m, beat, 6, 1);
        }
        b.note_effect(m, 2, 6, NoteEffect::Bend(Some(release.clone())));
    }
    check(&b.song, &tab_only(), "release on the low E");
}

/// A grace note of `fret`, before the beat.
fn grace(fret: u8) -> NoteEffect {
    NoteEffect::Grace(Some(Grace {
        fret: Fret::new(fret).unwrap(),
        speed: GraceSpeed::Normal,
        on_beat: false,
        dead: false,
        hammer: false,
    }))
}

/// D4 over C4 (a second) over A3: the B and G strings.
const SECOND: &[(u8, u8)] = &[(2, 3), (3, 5), (4, 7)];

/// Circled string numbers on every note of a chord, high and low: they stack outwards
/// beyond the chord, never on each other or on a head.
#[test]
fn the_string_numbers_of_a_chord_stack() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        for (beat, notes) in NOTE_SPOTS.iter().take(4).enumerate() {
            b.chord(m, beat, notes);
            for &(string, _) in *notes {
                b.note_effect(m, beat, string, NoteEffect::StringNumber(true));
            }
        }
    }
    check(
        &b.song,
        &LayoutOptions::default(),
        "string numbers on chords",
    );
}

/// Ghost notes on a chord with a second: the moved head and its parentheses stand clear of
/// the other head's parentheses.
#[test]
fn ghost_notes_in_a_second_keep_their_parentheses_apart() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            b.chord(m, beat, SECOND);
            for &(string, _) in SECOND {
                b.note_effect(m, beat, string, NoteEffect::Ghost(true));
            }
        }
    }
    check(&b.song, &LayoutOptions::default(), "ghost seconds");
}

/// Tremolo picking on spread chords: the strokes go on the stem past the heads, clear of
/// the beam.
#[test]
fn tremolo_strokes_clear_the_heads_of_a_spread_chord() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            let notes = NOTE_SPOTS[3 - beat % 2 * 3];
            b.chord(m, beat, notes);
            b.note_effect(
                m,
                beat,
                notes[0].0,
                NoteEffect::TremoloPicking(Some(TremoloSpeed::ThirtySecond)),
            );
        }
    }
    check(&b.song, &LayoutOptions::default(), "tremolo on chords");
}

/// A chord bent up a whole step whose bent pitches are a second apart, before a chord
/// with grace notes: the small notes at the bent pitches stand side by side, ahead of the
/// graces.
#[test]
fn the_bent_pitches_of_a_chord_stand_clear() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 4, 4);
        for beat in 0..4 {
            b.chord(m, beat, SECOND);
        }
        for beat in [0, 2] {
            for &(string, _) in SECOND {
                b.note_effect(
                    m,
                    beat,
                    string,
                    NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
                );
            }
        }
        b.note_effect(m, 1, 2, grace(1));
        b.note_effect(m, 3, 3, grace(2));
    }
    check(
        &b.song,
        &LayoutOptions::default(),
        "bent chords before graces",
    );
}

/// A trill on a high note with a sharp, and a tap on a low chord with string numbers:
/// the trill stands above the sharp, the circled T above the circled numbers.
#[test]
fn ornaments_stand_above_sharps_and_string_numbers() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let trill = NoteEffect::Trill(Some(Trill {
        fret: Some(20),
        speed: TrillSpeed::Sixteenth,
    }));
    for m in 0..2 {
        b.note(m, 0, 1, 18);
        b.note_effect(m, 0, 1, trill.clone());
        b.chord(m, 1, NOTE_SPOTS[3]);
        for &(string, _) in NOTE_SPOTS[3] {
            b.note_effect(m, 1, string, NoteEffect::StringNumber(true));
        }
        b.note_effect(m, 1, 5, NoteEffect::LeftHandTap(true));
        b.note_effect(m, 1, 5, trill.clone());
    }
    check(
        &b.song,
        &LayoutOptions::default(),
        "trill and tap over chords",
    );
}

/// Fingering on every note of a chord with a second: the signs of the two heads stand
/// side by side, not on each other.
#[test]
fn fingerings_in_a_second_stand_apart() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.chord(m, 0, SECOND);
        b.chord(m, 1, SECOND);
        for &(string, _) in SECOND {
            b.note_effect(
                m,
                0,
                string,
                NoteEffect::Finger(Hand::Left, Some(Finger::Ring)),
            );
            b.note_effect(
                m,
                1,
                string,
                NoteEffect::Finger(Hand::Right, Some(Finger::Index)),
            );
        }
    }
    check(&b.song, &LayoutOptions::default(), "fingering in a second");
}

/// A beat text on the eighths of a bar, each running into the next one: every other text
/// goes into a second row above the first.
#[test]
fn crowded_beat_texts_take_a_second_row() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 8, 8);
        for beat in 0..8 {
            b.note(m, beat, 1, 5);
            if beat < 6 {
                let _ = b.song.set_beat_text(at_on(0, m, beat), "let ring").unwrap();
            }
        }
    }
    check(&b.song, &LayoutOptions::default(), "beat text on eighths");
    check(
        &b.song,
        &tab_only(),
        "beat text on eighths over a tab alone",
    );
}

/// A text wider than what is left of its bar, and one at the start of the next bar: they take
/// two rows as within a bar.
#[test]
fn beat_texts_of_neighbouring_bars_take_two_rows() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for m in 0..2 {
        b.even(m, 4, 4);
        for beat in 0..4 {
            b.note(m, beat, 1, 5);
        }
    }
    let long = "a text that is much longer than its bar";
    for (at, text) in [(at_on(0, 0, 3), long), (at_on(0, 1, 0), "next")] {
        let _ = b.song.set_beat_text(at, text).unwrap();
    }
    check(&b.song, &LayoutOptions::default(), "texts of two bars");
    check(&b.song, &tab_only(), "texts of two bars over a tab alone");
}

/// How many texts `text` and how many curves a layout of `song` over a tab alone draws.
fn texts_and_curves(song: &Song, text: &str) -> (usize, usize) {
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(song, TrackIndex::new(0), &tab_only(), &fonts).unwrap();
    let ops = || layout.ops.iter();
    let texts = ops()
        .filter(|op| matches!(op, gscore_layout::DrawOp::Text { text: t, .. } if t == text))
        .count();
    let curves = ops()
        .filter(|op| matches!(op, gscore_layout::DrawOp::Curve { .. }))
        .count();
    (texts, curves)
}

/// A chord whose notes are all bent a whole step takes one arrow with one amount, a line
/// beside its numbers joining them, as tab books write it.
#[test]
fn a_chord_bent_alike_takes_one_arrow() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 1);
    b.even(0, 4, 4);
    for beat in 0..4 {
        b.chord(0, beat, SECOND);
    }
    for beat in [0, 2] {
        for &(string, _) in SECOND {
            b.note_effect(
                0,
                beat,
                string,
                NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
            );
        }
    }
    assert_eq!(texts_and_curves(&b.song, "full"), (2, 2));
    check(&b.song, &tab_only(), "chords bent alike");
}

/// A chord whose notes are all let down alike takes one release, from its amount over the
/// tab down to just over the top number, clear of the next chord's numbers.
#[test]
fn a_chord_let_down_alike_takes_one_release() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 1);
    b.even(0, 4, 4);
    for beat in 0..4 {
        b.chord(0, beat, SECOND);
    }
    for beat in [0, 2] {
        for &(string, _) in SECOND {
            b.note_effect(0, beat, string, NoteEffect::Bend(Some(release_shape())));
        }
    }
    assert_eq!(texts_and_curves(&b.song, "1 1/2"), (2, 2));
    check(&b.song, &tab_only(), "chords let down alike");
    check(&b.song, &LayoutOptions::default(), "chords let down alike");
}

/// Accents and staccato dots keep a gap to the noteheads and fret numbers, on high and low
/// notes and on chords.
#[test]
fn accents_and_staccato_keep_clear_of_the_notes() {
    for effects in [
        vec![NoteEffect::Accent(Some(AccentKind::Normal))],
        vec![NoteEffect::Accent(Some(AccentKind::Heavy))],
        vec![NoteEffect::Staccato(true)],
        vec![
            NoteEffect::Accent(Some(AccentKind::Normal)),
            NoteEffect::Staccato(true),
        ],
    ] {
        let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 1);
        b.even(0, 8, 8);
        for (beat, notes) in NOTE_SPOTS.iter().enumerate() {
            b.chord(0, beat, notes);
            for effect in &effects {
                b.note_effect(0, beat, notes[0].0, effect.clone());
            }
        }
        for options in [tab_only(), LayoutOptions::default()] {
            check(&b.song, &options, &format!("{effects:?}"));
        }
    }
}

#[test]
#[ignore = "writes pictures for a visual check"]
fn render_samples() {
    let Ok(dir) = std::env::var("COLLIDE_SPOTS") else {
        return;
    };
    let fonts = Fonts::bundled().unwrap();
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    b.even(0, 8, 8).even(1, 4, 4);
    let combos: [&[NoteEffect]; 8] = [
        &[
            NoteEffect::Accent(Some(AccentKind::Normal)),
            NoteEffect::Staccato(true),
        ],
        &[
            NoteEffect::Accent(Some(AccentKind::Heavy)),
            NoteEffect::Trill(Some(Trill {
                fret: Some(5),
                speed: TrillSpeed::Sixteenth,
            })),
        ],
        &[
            NoteEffect::Harmonic(Some(Harmonic {
                kind: HarmonicKind::Pinch,
                node: None,
            })),
            NoteEffect::Vibrato(Some(Vibrato::Wide)),
        ],
        &[
            NoteEffect::LeftHandTap(true),
            NoteEffect::Staccato(true),
            NoteEffect::Accent(Some(AccentKind::Normal)),
        ],
        &[
            NoteEffect::Accent(Some(AccentKind::Normal)),
            NoteEffect::Vibrato(Some(Vibrato::Slight)),
        ],
        &[NoteEffect::Staccato(true)],
        &[
            NoteEffect::Harmonic(Some(Harmonic {
                kind: HarmonicKind::Pinch,
                node: None,
            })),
            NoteEffect::Accent(Some(AccentKind::Heavy)),
            NoteEffect::Staccato(true),
            NoteEffect::Trill(Some(Trill {
                fret: None,
                speed: TrillSpeed::Sixteenth,
            })),
        ],
        &[NoteEffect::Accent(Some(AccentKind::Normal))],
    ];
    for (beat, effects) in combos.iter().enumerate() {
        b.chord(0, beat, &[(2, 5), (3, 7)]);
        for effect in *effects {
            b.note_effect(0, beat, 2, effect.clone());
        }
    }
    for beat in 0..4 {
        b.note(1, beat, 1, 12);
        b.note_effect(
            1,
            beat,
            1,
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        );
        b.note_effect(1, beat, 1, NoteEffect::Accent(Some(AccentKind::Normal)));
    }
    let _ = b.song.set_beat_effect(
        at_on(0, 0, 3),
        BeatEffect::PickStroke(Some(StrokeDirection::Down)),
    );
    // Beat texts crowded enough for the second row.
    for beat in 0..6 {
        let _ = b.song.set_beat_text(at_on(0, 0, beat), "let ring").unwrap();
    }
    for (name, options) in [("tab", tab_only()), ("both", LayoutOptions::default())] {
        let layout = layout_tracks(
            &b.song,
            &[TrackIndex::new(0)],
            TrackIndex::new(0),
            &options,
            &fonts,
        )
        .unwrap();
        let svg = gscore_layout::to_svg(&layout, &gscore_layout::Theme::LIGHT, 1.5);
        std::fs::write(format!("{dir}/sample-{name}.svg"), svg).unwrap();
    }
    // Chords bent and let down alike, and a single note let down.
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    let release = release_shape();
    for m in 0..2 {
        b.even(m, 4, 4);
        for beat in 0..4 {
            b.chord(m, beat, SECOND);
        }
    }
    for &(string, _) in SECOND {
        b.note_effect(
            0,
            0,
            string,
            NoteEffect::Bend(Some(BendShape::up(4).unwrap())),
        );
        b.note_effect(0, 2, string, NoteEffect::Bend(Some(release.clone())));
    }
    for &(string, _) in &SECOND[..2] {
        b.note_effect(
            1,
            0,
            string,
            NoteEffect::Bend(Some(BendShape::up(2).unwrap())),
        );
    }
    b.note(1, 2, 1, 7);
    b.note_effect(1, 2, 1, NoteEffect::Bend(Some(release)));
    for (name, options) in [("tab", tab_only()), ("both", LayoutOptions::default())] {
        let layout = layout_tracks(
            &b.song,
            &[TrackIndex::new(0)],
            TrackIndex::new(0),
            &options,
            &fonts,
        )
        .unwrap();
        let svg = gscore_layout::to_svg(&layout, &gscore_layout::Theme::LIGHT, 1.5);
        std::fs::write(format!("{dir}/bends-{name}.svg"), svg).unwrap();
    }
}

/// A bend let down: bent a step and a half at the start, held, released to the unbent
/// pitch.
fn release_shape() -> BendShape {
    BendShape::new(
        BendKind::Release,
        vec![
            BendPoint {
                position: 0,
                value: 6,
            },
            BendPoint {
                position: 6,
                value: 6,
            },
            BendPoint {
                position: 12,
                value: 0,
            },
        ],
    )
    .unwrap()
}

/// The labels of harmonics in short notes, each with another fret, are wider than the notes'
/// own numbers.
#[test]
fn harmonic_labels_on_16ths_stand_clear_of_each_other() {
    let mut b = Build::new(&[gscore_model::testing::GUITAR_6], 2);
    for (m, kind) in [HarmonicKind::Tapped, HarmonicKind::Artificial]
        .into_iter()
        .enumerate()
    {
        b.even(m, 16, 16);
        for beat in 0..16 {
            let fret = 2 + (beat % 4) as u8;
            b.note(m, beat, 2, fret);
            let node = Some(fret + 12);
            let harmonic = Harmonic { kind, node };
            b.note_effect(m, beat, 2, NoteEffect::Harmonic(Some(harmonic)));
        }
    }
    check(&b.song, &LayoutOptions::default(), "harmonics on 16ths");
    check(&b.song, &tab_only(), "harmonics on 16ths over a tab alone");
}
