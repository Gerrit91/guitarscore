//! Marks besides the notes: section names, tempo changes, repeat signs, alternative
//! endings and dynamics.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use gscore_layout::{
    ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutCache, LayoutOptions, TextFont, layout_track,
};
use gscore_model::{
    BeatIndex, BeatPosition, Direction, Dynamic, Feel, Fermata, Fret, MeasureIndex, NoteEffect,
    NoteValue, Song, SoundEntry, SoundSwitch, StringNumber, TrackColor, TrackIndex, TrackStaves,
    Vibrato, VoiceIndex, testing,
};

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn layout(song: &Song) -> Layout {
    let fonts = Fonts::bundled().unwrap();
    layout_track(song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap()
}

fn texts(layout: &Layout) -> Vec<(String, TextFont, f32, f32)> {
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, font, at, .. } => Some((text.clone(), *font, at.x, at.y)),
            _ => None,
        })
        .collect()
}

fn glyph_count(layout: &Layout, glyph: Glyph) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Glyph { glyph: g, .. } if *g == glyph))
        .count()
}

fn note(song: &mut Song, measure: usize, beat: usize) {
    let _ = song
        .set_note(
            at(measure, beat),
            StringNumber::new(1).unwrap(),
            Fret::new(3).unwrap(),
        )
        .unwrap();
}

#[test]
fn a_double_barline_draws_two_lines() {
    let plain = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let mut marked = plain.clone();
    let _ = marked.set_double_bar(MeasureIndex::new(0), true).unwrap();
    let barline_lines_at = |layout: &Layout, x: f32| {
        layout
            .ops
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    DrawOp::Line { from, to, color, .. }
                        if *color == ColorToken::Barline
                            && (from.x - to.x).abs() < 0.01
                            && (from.x - x).abs() < 1.0
                )
            })
            .count()
    };
    let plain = layout(&plain);
    let marked = layout(&marked);
    let plain_count = barline_lines_at(&plain, plain.places.measures[0].right);
    assert_eq!(plain_count, 2, "one barline per staff");
    assert_eq!(
        barline_lines_at(&marked, marked.places.measures[0].right),
        plain_count * 2
    );
}

#[test]
fn a_feel_is_written_where_it_changes() {
    let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
    // Swing from measure 1 on (it holds), back to straight from measure 3.
    let _ = song.set_feel(MeasureIndex::new(0), Feel::Eighth).unwrap();
    let _ = song.set_feel(MeasureIndex::new(2), Feel::None).unwrap();
    let laid_out = layout(&song);
    // Swing at measure 1 (not again at 2), straight at 3: a beamed pair each, a triplet's
    // 3 once, and "=" twice.
    assert_eq!(glyph_count(&laid_out, Glyph::TextBeam8th), 3);
    assert_eq!(glyph_count(&laid_out, Glyph::Tuplet3), 1);
    let equals = texts(&laid_out)
        .into_iter()
        .filter(|(text, ..)| text == "=")
        .count();
    assert_eq!(equals, 2);
    let y = laid_out
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::Tuplet3,
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .expect("the triplet number");
    assert!(y < laid_out.places.systems[0].top);
    // A straight song has no feel mark.
    let plain = layout(&testing::song(&[testing::GUITAR_6], 2).unwrap());
    assert_eq!(glyph_count(&plain, Glyph::TextNote), 0);
}

#[test]
fn a_fermata_is_drawn_above_the_measure() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_fermata(
            MeasureIndex::new(0),
            gscore_model::Duration::ZERO,
            Some(Fermata::Long),
        )
        .unwrap();
    let laid_out = layout(&song);
    assert_eq!(glyph_count(&laid_out, Glyph::Fermata(Fermata::Long)), 1);
    let y = laid_out
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::Fermata(_),
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .expect("the fermata glyph");
    assert!(y < laid_out.places.systems[0].top);
}

/// Where each fermata of the laid-out song is drawn, left to right.
fn fermata_xs(laid_out: &Layout) -> Vec<f32> {
    let mut xs: Vec<f32> = laid_out
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::Fermata(_),
                at,
                ..
            } => Some(at.x),
            _ => None,
        })
        .collect();
    xs.sort_by(f32::total_cmp);
    xs
}

#[test]
fn a_fermata_stands_over_its_own_beat() {
    // Four quarter notes: a fermata on the fourth beat stands over it, not over the first.
    let bar = MeasureIndex::new(0);
    let quarter = |n| gscore_model::Duration::new(n, 4).unwrap();
    let note = [testing::TestNote::new(1, 3)];
    let four = || testing::song_with_notes(&[(4, &note), (4, &note), (4, &note), (4, &note)]);
    let mut first = four().unwrap();
    let _ = first
        .set_fermata(bar, gscore_model::Duration::ZERO, Some(Fermata::Medium))
        .unwrap();
    let mut last = four().unwrap();
    let _ = last
        .set_fermata(bar, quarter(3), Some(Fermata::Medium))
        .unwrap();
    let (first_x, last_x) = (fermata_xs(&layout(&first)), fermata_xs(&layout(&last)));
    assert_eq!((first_x.len(), last_x.len()), (1, 1));
    // One over each beat: evenly spaced, the fourth beat's where the single one stood.
    let mut each = four().unwrap();
    for beat in 0..4 {
        let _ = each
            .set_fermata(bar, quarter(beat), Some(Fermata::Medium))
            .unwrap();
    }
    let xs = fermata_xs(&layout(&each));
    assert_eq!(xs.len(), 4);
    let steps: Vec<f32> = xs.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(steps.iter().all(|&step| step > 1.0), "{xs:?}");
    assert!((xs[0] - first_x[0]).abs() < 0.01, "{xs:?} vs {first_x:?}");
    assert!((xs[3] - last_x[0]).abs() < 0.01, "{xs:?} vs {last_x:?}");
    // Both at once: two fermatas in the bar, one over each beat.
    let _ = last
        .set_fermata(bar, gscore_model::Duration::ZERO, Some(Fermata::Short))
        .unwrap();
    let both = fermata_xs(&layout(&last));
    assert_eq!(both.len(), 2);
    assert!((both[0] - first_x[0]).abs() < 0.5 && (both[1] - last_x[0]).abs() < 0.5);
}

#[test]
fn signs_start_a_bar_and_jumps_end_it() {
    let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
    let _ = song
        .set_directions(MeasureIndex::new(0), &[Direction::Segno])
        .unwrap();
    let _ = song
        .set_directions(
            MeasureIndex::new(1),
            &[Direction::Fine, Direction::DaCoda, Direction::Coda],
        )
        .unwrap();
    let _ = song
        .set_directions(MeasureIndex::new(2), &[Direction::DaSegnoAlCoda])
        .unwrap();
    let laid_out = layout(&song);
    // The coda sign at bar 2's start and after "To Coda"; the segno once.
    assert_eq!(glyph_count(&laid_out, Glyph::Segno), 1);
    assert_eq!(glyph_count(&laid_out, Glyph::Coda), 2);
    let texts = texts(&laid_out);
    let find = |text: &str| {
        texts
            .iter()
            .find(|t| t.0 == text)
            .unwrap_or_else(|| panic!("{text} is written"))
            .clone()
    };
    let (fine, to_coda, jump) = (find("Fine"), find("To Coda"), find("D.S. al Coda"));
    let place = |n: usize| &laid_out.places.measures[n];
    // Texts are right-aligned at their bar's end, "Fine" before "To Coda".
    assert!(fine.2 > place(1).left && fine.2 < to_coda.2 && to_coda.2 <= place(1).right);
    assert!(jump.2 > place(2).left && jump.2 <= place(2).right);
    // Above the staff, in one row.
    let top = laid_out.places.systems[0].top;
    assert!(fine.3 < top && (fine.3 - jump.3).abs() < 1e-3);
    // Each bar's signs are a click area that names the bar.
    let marks: Vec<_> = laid_out
        .marks
        .iter()
        .filter_map(|mark| match mark.kind {
            gscore_layout::ScoreMarkKind::Directions { measure } => Some(measure.get()),
            _ => None,
        })
        .collect();
    assert_eq!(marks, [0, 1, 1, 2]);
    // A song without signs has no row for them.
    let plain = layout(&testing::song(&[testing::GUITAR_6], 3).unwrap());
    assert!(plain.places.systems[0].top < top);
}

#[test]
fn section_names_and_tempo_changes_are_written_above_their_measure() {
    let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
    let _ = song
        .set_section(MeasureIndex::new(1), "Chorus", TrackColor::DEFAULT)
        .unwrap();
    let flows = gscore_model::LineRules {
        start: Some(gscore_model::SectionStart::FlowsOn),
        ..gscore_model::LineRules::default()
    };
    let track = gscore_model::LineScope::Track(TrackIndex::new(0));
    let _ = song
        .set_section_line_rules(track, MeasureIndex::new(1), flows)
        .unwrap();
    let _ = song.set_measure_tempo(MeasureIndex::new(2), 90).unwrap();
    let plain = layout(&testing::song(&[testing::GUITAR_6], 3).unwrap());
    let marked = layout(&song);
    let texts = texts(&marked);
    let section = texts
        .iter()
        .find(|t| t.0 == "Chorus")
        .expect("the section name");
    assert_eq!(section.1, TextFont::Bold);
    let tempo = texts
        .iter()
        .find(|t| t.0 == "= 90")
        .expect("the tempo change");
    let measure = |n: usize| marked.places.measures[n].left;
    assert!(section.2 >= measure(1) && section.2 < measure(2));
    assert!(tempo.2 >= measure(2));
    // The header's tempo is the only other one; tempo rows sit above the staff.
    assert_eq!(texts.iter().filter(|t| t.0.starts_with("= ")).count(), 2);
    let top = marked.places.systems[0].top;
    assert!(section.3 < tempo.3 && tempo.3 < top);
    // The rows make room: the staff moves down by them.
    assert!(top > plain.places.systems[0].top);
}

/// A bar that starts a section, changes the tempo and switches the sound: the sound's
/// name, the tempo mark and the section frame each keep a row of their own, and the
/// tempo mark's quarter note stays under the frame.
#[test]
fn a_sound_switch_tempo_and_section_on_one_bar_do_not_collide() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    note(&mut song, 1, 0);
    let _ = song
        .set_section(MeasureIndex::new(1), "Pre-Chorus", TrackColor::DEFAULT)
        .unwrap();
    let _ = song.set_measure_tempo(MeasureIndex::new(1), 104).unwrap();
    let _ = song
        .add_track_sound(
            TrackIndex::new(0),
            SoundEntry {
                name: "Distortion".to_owned(),
                path: String::new(),
                role: None,
                program: Some(30),
            },
        )
        .unwrap();
    let _ = song
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(1),
            SoundSwitch::new(0.0, 1, None),
        )
        .unwrap();
    let _ = song.set_beat_text(at(1, 0), "Let ring").unwrap();
    let marked = layout(&song);
    let texts = texts(&marked);
    let find = |name: &str| texts.iter().find(|t| t.0 == name).expect(name).3;
    let (sound, tempo, section) = (find("Distortion"), find("= 104"), find("Pre-Chorus"));
    let badge = marked
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Rect {
                rect,
                color: ColorToken::SoundChange,
            } => Some(rect),
            _ => None,
        })
        .unwrap();
    assert!(badge.origin.y < sound && sound < badge.origin.y + badge.height);
    assert!(badge.origin.y + badge.height < find("Let ring") - 1.0);
    assert_eq!(
        marked.mark_at(badge.origin),
        Some(gscore_layout::ScoreMarkKind::SoundSwitch {
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(1),
            position: 0,
        })
    );
    // Rows from the staff up: the sound, the tempo, the section; at least a text's
    // height apart.
    assert!(sound - tempo >= 1.3, "sound {sound}, tempo {tempo}");
    assert!(tempo - section >= 1.5, "tempo {tempo}, section {section}");
    // The quarter note's top stays under the section frame's bottom edge.
    let fonts = Fonts::bundled().unwrap();
    let note_top = marked
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::MetronomeQuarter,
                at,
                scale,
                ..
            } if (at.y - tempo).abs() < 0.01 => {
                Some(at.y - fonts.music.bbox(Glyph::MetronomeQuarter).y_max * scale)
            }
            _ => None,
        })
        .fold(f32::MAX, f32::min);
    let frame_bottom = marked
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Title,
                ..
            } if from.y == to.y && from.y > section => Some(from.y),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    assert!(note_top < f32::MAX && frame_bottom > f32::MIN);
    assert!(
        note_top > frame_bottom,
        "note top {note_top}, frame bottom {frame_bottom}"
    );
}

/// The frame of a section name with the bold face's own widths: narrow letters make a
/// narrow frame, wide ones a wide frame.
#[test]
fn a_section_frame_fits_its_name() {
    let frame = |title: &str| {
        let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
        let _ = song
            .set_section(MeasureIndex::new(0), title, TrackColor::DEFAULT)
            .unwrap();
        layout(&song)
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Line {
                    from,
                    to,
                    color: ColorToken::Title,
                    ..
                } if from.y == to.y => Some(to.x - from.x),
                _ => None,
            })
            .fold(0.0, f32::max)
    };
    let narrow = frame("Intro il");
    let wide = frame("WMWMWMWM");
    assert!(narrow > 0.0);
    // Noto Sans Bold: "W" and "M" are about three times as wide as "i" and "l".
    assert!(wide > narrow * 1.6, "{narrow} vs {wide}");
}

/// A high note under a section name: the rows of marks move up over the note (its ledger
/// lines and stem), not through it.
#[test]
fn a_section_name_stays_above_a_high_note() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_section(MeasureIndex::new(0), "Solo", TrackColor::DEFAULT)
        .unwrap();
    let _ = song
        .set_note(
            at(0, 0),
            StringNumber::new(1).unwrap(),
            Fret::new(24).unwrap(),
        )
        .unwrap();
    let laid = layout(&song);
    let section = texts(&laid)
        .into_iter()
        .find(|t| t.0 == "Solo")
        .expect("the section name");
    let highest = laid
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadBlack | Glyph::NoteheadHalf | Glyph::NoteheadWhole,
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .fold(f32::INFINITY, f32::min);
    // The frame reaches a little under the baseline; the head half a space over its centre.
    assert!(
        section.3 + 0.4 < highest - 0.5,
        "section at {}, note at {highest}",
        section.3
    );
}

/// The section frame's bottom, below its baseline.
const FRAME_BELOW: f32 = 0.35;

/// Over a tab without notation, a vibrato stands in a lane above the tab: the section name
/// moves up over it.
#[test]
fn a_section_name_stays_above_a_vibrato_over_the_tab() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_track_staves(TrackIndex::new(0), TrackStaves::TAB_ONLY)
        .unwrap();
    let _ = song
        .set_section(MeasureIndex::new(0), "Solo", TrackColor::DEFAULT)
        .unwrap();
    note(&mut song, 0, 0);
    let _ = song
        .set_note_effect(
            at(0, 0),
            StringNumber::new(1).unwrap(),
            NoteEffect::Vibrato(Some(Vibrato::Wide)),
        )
        .unwrap();
    let laid = layout(&song);
    let section = texts(&laid)
        .into_iter()
        .find(|t| t.0 == "Solo")
        .expect("the section name");
    // The wide vibrato's strokes: slanted lines of its own thickness.
    let top = laid
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                ..
            } if (*thickness - 0.22).abs() < 0.01 && from.x != to.x && from.y != to.y => {
                Some(from.y.min(to.y))
            }
            _ => None,
        })
        .fold(f32::INFINITY, f32::min);
    assert!(top.is_finite(), "the vibrato is drawn");
    assert!(
        section.3 + FRAME_BELOW < top - 0.2,
        "section at {}, vibrato from {top}",
        section.3
    );
}

/// A tuplet bracket over high notes: the section name moves up over its number.
#[test]
fn a_section_name_stays_above_a_tuplet_bracket() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_section(MeasureIndex::new(0), "Solo", TrackColor::DEFAULT)
        .unwrap();
    // Quarter triplets (no beam: a bracket) on a high note.
    for beat in 0..3 {
        let _ = song
            .set_duration(at(0, beat), NoteValue::new(4, 0, Some((3, 2))).unwrap())
            .unwrap();
        let _ = song
            .set_note(
                at(0, beat),
                StringNumber::new(1).unwrap(),
                Fret::new(12).unwrap(),
            )
            .unwrap();
    }
    let laid = layout(&song);
    let texts = texts(&laid);
    let section = texts.iter().find(|t| t.0 == "Solo").expect("the section");
    let label = texts
        .iter()
        .find(|t| t.0 == "3")
        .expect("the tuplet number");
    // The number's digits stand about one space above its baseline.
    assert!(
        section.3 + FRAME_BELOW < label.3 - 1.0,
        "section at {}, tuplet number at {}",
        section.3,
        label.3
    );
}

#[test]
fn an_unchanged_tempo_is_not_written_again() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let tempo = song.tempo();
    let _ = song.set_measure_tempo(MeasureIndex::new(1), tempo).unwrap();
    let count = texts(&layout(&song))
        .iter()
        .filter(|t| t.0.starts_with("= "))
        .count();
    assert_eq!(count, 1, "only the header's tempo");
}

#[test]
fn dynamics_are_written_where_they_change() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    for (measure, beat) in [(0, 0), (0, 1), (1, 0), (1, 2)] {
        note(&mut song, measure, beat);
    }
    // New notes are mezzo-forte, which is not written.
    assert_eq!(glyph_count(&layout(&song), Glyph::Dynamic(Dynamic::Mf)), 0);
    let _ = song.set_dynamic(at(0, 1), Dynamic::P).unwrap();
    // Measure 2's notes were entered at mezzo-forte: back to mf after the p.
    let laid_out = layout(&song);
    assert_eq!(glyph_count(&laid_out, Glyph::Dynamic(Dynamic::P)), 1);
    assert_eq!(glyph_count(&laid_out, Glyph::Dynamic(Dynamic::Mf)), 1);
    // The cache gives the same page, also after the next edit.
    let fonts = Fonts::bundled().unwrap();
    let options = LayoutOptions::default();
    let mut cache = LayoutCache::default();
    let _ = cache
        .layout(&song, TrackIndex::new(0), &options, &fonts)
        .unwrap();
    let _ = song.set_dynamic(at(1, 0), Dynamic::P).unwrap();
    let cached = cache
        .layout(&song, TrackIndex::new(0), &options, &fonts)
        .unwrap();
    assert_eq!(cached, layout(&song));
    // The p now lasts into measure 2; its last note (still mf) gets the mf.
    assert_eq!(glyph_count(&cached, Glyph::Dynamic(Dynamic::P)), 1);
    assert_eq!(glyph_count(&cached, Glyph::Dynamic(Dynamic::Mf)), 1);
}

#[test]
fn repeats_and_endings_are_drawn() {
    // ||: 1 | 2 | 3 (ending 1) :|| 4 (ending 2) | 5, the section played three times.
    let song = testing::song_with_repeats(
        5,
        &[(0, true, -1, 0), (2, false, 2, 0b01), (3, false, -1, 0b10)],
    )
    .unwrap();
    let laid_out = layout(&song);
    // Notation and tab each get two dots at the start and two at the end.
    assert_eq!(glyph_count(&laid_out, Glyph::RepeatDot), 8);
    let texts = texts(&laid_out);
    for label in ["1.", "2.", "x3"] {
        assert!(texts.iter().any(|t| t.0 == label), "{label} in {texts:?}");
    }
    // Repeat signs take room of their own.
    let plain = layout(&testing::song(&[testing::GUITAR_6], 5).unwrap());
    let width = |l: &Layout, n: usize| l.places.measures[n].right - l.places.measures[n].left;
    assert!(width(&laid_out, 0) > width(&plain, 0));
    assert!(laid_out.places.measures[0].content > laid_out.places.measures[0].left);
    // Thick barlines: one per staff for the start, one per staff for the end, plus the
    // final barline's. (The bracket's bar is as thick, but stands left of the measures.)
    let first_left = laid_out.places.measures[0].left;
    let thick = laid_out
        .ops
        .iter()
        .filter(|op| {
            matches!(op, DrawOp::Line { from, thickness, color: ColorToken::Barline, .. }
                if (*thickness - 0.5).abs() < 1e-4 && from.x >= first_left)
        })
        .count();
    assert_eq!(thick, 6);
}

#[test]
fn an_ending_bracket_spans_every_bar_of_the_ending() {
    // |: 0 [1. 1 2 3 :| [2. 4 | 5 — Guitar Pro marks only bar 1 of the first ending and
    // extends it over 2 and 3, through the repeat's close.
    let song = testing::song_with_repeats(
        6,
        &[
            (0, true, -1, 0),
            (1, false, -1, 0b01),
            (3, false, 1, 0),
            (4, false, -1, 0b10),
        ],
    )
    .unwrap();
    let laid_out = layout(&song);
    let bar = |n: usize| {
        let place = &laid_out.places.measures[n];
        (place.left, place.right)
    };
    // The bracket's line is a horizontal annotation line, one piece per measure, and
    // continuous where the measures meet.
    let horizontal: Vec<(f32, f32)> = laid_out
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Annotation,
                ..
            } if (from.y - to.y).abs() < 0.01 => Some((from.x, to.x)),
            _ => None,
        })
        .collect();
    for n in [1, 2, 3] {
        let (left, right) = bar(n);
        assert!(
            horizontal
                .iter()
                .any(|&(from, to)| from <= left + 0.21 && to >= right - 0.21),
            "bar {n} lies under the bracket: {horizontal:?}"
        );
    }
    // The numbers are written where their brackets start, once each (bar 1 and bar 4).
    let texts = texts(&laid_out);
    assert_eq!(texts.iter().filter(|(text, ..)| text == "1.").count(), 1);
    assert_eq!(texts.iter().filter(|(text, ..)| text == "2.").count(), 1);
    // The opening hook sits at the first bar, the closing one at the bracket's end (left
    // of the repeat sign that closes it).
    let hooks: Vec<f32> = laid_out
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Annotation,
                ..
            } if (from.x - to.x).abs() < 0.01 && (from.y - to.y).abs() > 0.1 => Some(from.x),
            _ => None,
        })
        .collect();
    let closing = horizontal
        .iter()
        .find(|(from, _)| (from - bar(3).0).abs() < 0.01)
        .map(|&(_, to)| to)
        .unwrap_or_default();
    assert!(
        hooks.iter().any(|&x| (x - (bar(1).0 + 0.2)).abs() < 0.01),
        "opening hook at bar 1: {hooks:?}"
    );
    assert!(
        hooks.iter().any(|&x| (x - closing).abs() < 0.01),
        "closing hook at the repeat: {hooks:?}"
    );
}

#[test]
fn the_same_ending_number_on_several_bars_is_one_bracket() {
    // GP3-5 write an ending's number on every bar it covers; the bracket is still one,
    // labelled once.
    let song = testing::song_with_repeats(
        4,
        &[(0, true, -1, 0), (1, false, -1, 0b01), (2, false, 1, 0b01)],
    )
    .unwrap();
    let laid_out = layout(&song);
    assert_eq!(
        texts(&laid_out)
            .iter()
            .filter(|(text, ..)| text == "1.")
            .count(),
        1
    );
    let horizontal = laid_out
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                DrawOp::Line {
                    from,
                    to,
                    color: ColorToken::Annotation,
                    ..
                } if (from.y - to.y).abs() < 0.01
            )
        })
        .count();
    assert_eq!(horizontal, 2, "a piece of line over each of the two bars");
}

/// Every glyph's box on the page: `(glyph, left, top, right, bottom)`.
fn glyph_boxes(layout: &Layout) -> Vec<(Glyph, f32, f32, f32, f32)> {
    let fonts = Fonts::bundled().unwrap();
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph, at, scale, ..
            } => {
                let b = fonts.music.bbox(*glyph);
                Some((
                    *glyph,
                    at.x + b.x_min * scale,
                    at.y - b.y_max * scale,
                    at.x + b.x_max * scale,
                    at.y - b.y_min * scale,
                ))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn dynamics_under_low_notes_clear_every_note_they_span_and_the_tab() {
    use gscore_model::testing::TestNote;
    // Eighths low on the guitar (ledger lines below the staff), some with accidentals,
    // their dynamic changing from note to note: forte, fortississimo, forte, ...
    let low: [&[TestNote]; 8] = [
        &[TestNote::new(6, 2), TestNote::new(5, 2)],
        &[TestNote::new(6, 1)],
        &[TestNote::new(6, 2)],
        &[TestNote::new(6, 0)],
        &[TestNote::new(6, 2), TestNote::new(5, 2)],
        &[TestNote::new(6, 1)],
        &[TestNote::new(6, 2)],
        &[TestNote::new(6, 4), TestNote::new(5, 4)],
    ];
    let beats: Vec<(u16, &[TestNote])> = low.iter().map(|notes| (8, *notes)).collect();
    let mut song = testing::song_with_notes(&beats).unwrap();
    for beat in 0..8 {
        let dynamic = if beat % 2 == 0 {
            Dynamic::F
        } else {
            Dynamic::Fff
        };
        let _ = song.set_dynamic(at(0, beat), dynamic).unwrap();
    }
    let laid_out = layout(&song);
    let boxes = glyph_boxes(&laid_out);
    let dynamics: Vec<_> = boxes
        .iter()
        .filter(|b| matches!(b.0, Glyph::Dynamic(_)))
        .collect();
    assert_eq!(dynamics.len(), 8, "every change is written");
    for dynamic in &dynamics {
        for other in boxes.iter().filter(|b| !matches!(b.0, Glyph::Dynamic(_))) {
            let apart = dynamic.3 <= other.1
                || other.3 <= dynamic.1
                || dynamic.4 <= other.2
                || other.4 <= dynamic.2;
            assert!(apart, "{dynamic:?} overlaps {other:?}");
        }
    }
    // The tab's top line: the sixth staff line from the top (below the notation's five;
    // ledger lines are short and left out).
    let mut lines: Vec<f32> = laid_out
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from, to, color, ..
            } if *color == ColorToken::Staff
                && (from.y - to.y).abs() < 0.01
                && to.x - from.x > 10.0 =>
            {
                Some(from.y)
            }
            _ => None,
        })
        .collect();
    lines.sort_by(f32::total_cmp);
    lines.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let tab_top = lines[5];
    for dynamic in &dynamics {
        assert!(
            dynamic.4 < tab_top - 0.5,
            "{dynamic:?} reaches the tab at {tab_top}"
        );
    }
}

fn effect(song: &mut Song, measure: usize, beat: usize, effect: NoteEffect) {
    let _ = song
        .set_note_effect(at(measure, beat), StringNumber::new(1).unwrap(), effect)
        .unwrap();
}

fn labels(layout: &Layout, label: &str) -> usize {
    texts(layout).iter().filter(|t| t.0 == label).count()
}

/// A song of `measures` bars with a note on each of their four beats.
fn quarters(measures: usize) -> Song {
    let mut song = testing::song(&[testing::GUITAR_6], measures).unwrap();
    for measure in 0..measures {
        for beat in 0..4 {
            note(&mut song, measure, beat);
        }
    }
    song
}

/// Palm mute and let ring on the beats either side of a barline are one line: labelled
/// once, not closed at the barline. A beat without the mark ends the line.
#[test]
fn palm_mute_and_let_ring_run_on_across_barlines() {
    let mut song = quarters(4);
    effect(&mut song, 0, 3, NoteEffect::PalmMute(true));
    effect(&mut song, 1, 0, NoteEffect::PalmMute(true));
    effect(&mut song, 1, 1, NoteEffect::PalmMute(true));
    effect(&mut song, 2, 3, NoteEffect::LetRing(true));
    effect(&mut song, 3, 0, NoteEffect::LetRing(true));
    let laid = layout(&song);
    assert_eq!(labels(&laid, "P.M."), 1);
    assert_eq!(labels(&laid, "let ring"), 1);
    // The palm-mute line crosses the barline between the first two bars.
    let barline = laid.places.measures[1].left;
    let dashes: Vec<(f32, f32)> = laid
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Annotation,
                ..
            } if from.y == to.y && to.x > from.x => Some((from.x, to.x)),
            _ => None,
        })
        .collect();
    let near = |x: f32| {
        dashes
            .iter()
            .any(|&(from, to)| from <= x + 1.0 && to >= x - 1.0)
    };
    assert!(
        near(barline),
        "no dash at the barline {barline}: {dashes:?}"
    );
    // Two runs end: the palm mute in the second bar, the let ring in the fourth;
    // a run going on into the next bar has no closing tick.
    let ticks = laid
        .ops
        .iter()
        .filter(|op| {
            matches!(op, DrawOp::Line { from, to, color: ColorToken::Annotation, .. }
                if from.x == to.x && (to.y - from.y - 0.6).abs() < 0.01)
        })
        .count();
    assert_eq!(ticks, 2);
}

/// A let ring that changes row at the barline (the next bar also palm-mutes, so its let
/// ring goes one row lower) starts again there with its label instead of jumping rows.
#[test]
fn a_let_ring_that_changes_row_starts_again() {
    let mut song = quarters(2);
    effect(&mut song, 0, 3, NoteEffect::LetRing(true));
    effect(&mut song, 1, 0, NoteEffect::LetRing(true));
    effect(&mut song, 1, 1, NoteEffect::PalmMute(true));
    let laid = layout(&song);
    assert_eq!(labels(&laid, "let ring"), 2);
    assert_eq!(labels(&laid, "P.M."), 1);
}

/// A tempo is written with the note it counts, in the page's header and over a bar; once
/// the tempo is edited it counts quarters again.
#[test]
fn a_tempo_is_drawn_with_the_note_it_counts() {
    let song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let song = testing::with_tempo_mark(&song, 0, 3, 80.0, 120);
    let mut song = testing::with_tempo_mark(&song, 1, 4, 72.5, 145);
    let fonts = Fonts::bundled().unwrap();
    let drawn = |song: &Song| -> (Vec<Glyph>, Vec<String>) {
        let options = LayoutOptions::default();
        let layout = layout_track(song, TrackIndex::new(0), &options, &fonts).unwrap();
        let glyphs = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Glyph { glyph, .. } => Some(*glyph),
            _ => None,
        });
        use Glyph::{MetronomeDot, MetronomeHalf, MetronomeQuarter};
        let notes = [MetronomeDot, MetronomeHalf, MetronomeQuarter];
        let texts = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Text { text, .. } if text.starts_with("= ") => Some(text.clone()),
            _ => None,
        });
        (
            glyphs.filter(|g| notes.contains(g)).collect(),
            texts.collect(),
        )
    };
    use Glyph::{MetronomeDot, MetronomeHalf, MetronomeQuarter};
    let (glyphs, texts) = drawn(&song);
    assert_eq!(glyphs, [MetronomeQuarter, MetronomeDot, MetronomeHalf]);
    assert_eq!(texts, ["= 80", "= 72.5"]);
    let _ = song.set_measure_tempo(MeasureIndex::new(1), 90).unwrap();
    let (glyphs, texts) = drawn(&song);
    assert_eq!(glyphs, [MetronomeQuarter, MetronomeDot, MetronomeQuarter]);
    assert_eq!(texts, ["= 80", "= 90"]);
}

/// The slanted lines under the notes, in pairs: the hairpins, each as its left end, right
/// end, and how far open it is there.
fn hairpins(layout: &Layout) -> Vec<(f32, f32, f32, f32)> {
    let lines: Vec<_> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Notation,
                ..
            } if from.y != to.y && to.x > from.x => Some((*from, *to)),
            _ => None,
        })
        .collect();
    lines
        .chunks(2)
        .map(|pair| {
            let (upper, lower) = (pair[0], pair[1]);
            (
                upper.0.x,
                upper.1.x,
                lower.0.y - upper.0.y,
                lower.1.y - upper.1.y,
            )
        })
        .collect()
}

fn hairpin(song: &mut Song, measure: usize, beat: usize, hairpin: gscore_model::Hairpin) {
    let _ = song
        .set_beat_effect(
            at(measure, beat),
            gscore_model::BeatEffect::Hairpin(Some(hairpin)),
        )
        .unwrap();
}

/// A crescendo over several bars is one wedge, across the barlines and up to the dynamic
/// after it.
#[test]
fn a_crescendo_is_one_wedge_across_barlines() {
    use gscore_model::Hairpin::{Crescendo, Decrescendo};
    let mut song = quarters(3);
    for beat in 0..4 {
        hairpin(&mut song, 0, beat, Crescendo);
        let _ = song.set_dynamic(at(2, beat), Dynamic::F).unwrap();
    }
    hairpin(&mut song, 1, 0, Crescendo);
    hairpin(&mut song, 1, 1, Crescendo);
    hairpin(&mut song, 2, 2, Decrescendo);
    hairpin(&mut song, 2, 3, Decrescendo);
    let laid = layout(&song);
    let drawn = hairpins(&laid);
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    let barline = laid.places.measures[1].left;
    assert!(drawn[0].0 < barline && drawn[0].1 > barline, "{drawn:?}");
    assert!(drawn[0].2 < 0.01 && drawn[0].3 > 1.0, "it opens: {drawn:?}");
    assert!(
        drawn[1].2 > 1.0 && drawn[1].3 < 0.01,
        "it closes: {drawn:?}"
    );
}

/// A dynamic written under a crescendo parts it in two wedges, one before and one after.
#[test]
fn a_dynamic_under_a_hairpin_parts_it() {
    let mut song = quarters(1);
    for beat in 0..4 {
        hairpin(&mut song, 0, beat, gscore_model::Hairpin::Crescendo);
    }
    for beat in 2..4 {
        let _ = song.set_dynamic(at(0, beat), Dynamic::F).unwrap();
    }
    let laid = layout(&song);
    let drawn = hairpins(&laid);
    assert_eq!(drawn.len(), 2, "{drawn:?}");
    let boxes = glyph_boxes(&laid);
    let forte = boxes
        .iter()
        .find(|b| b.0 == Glyph::Dynamic(Dynamic::F))
        .unwrap();
    assert!(drawn[0].1 < forte.1 && drawn[1].0 > forte.3, "{drawn:?}");
}

/// A crescendo that goes on in the next line is as far open there as the line before left
/// it.
#[test]
fn a_crescendo_goes_on_in_the_next_line() {
    let mut song = quarters(16);
    for measure in 0..16 {
        for beat in 0..4 {
            hairpin(&mut song, measure, beat, gscore_model::Hairpin::Crescendo);
        }
    }
    let laid = layout(&song);
    let drawn = hairpins(&laid);
    assert_eq!(drawn.len(), laid.places.systems.len(), "one in each line");
    assert!(drawn.len() > 1);
    for pair in drawn.windows(2) {
        assert!((pair[0].3 - pair[1].2).abs() < 0.01, "{drawn:?}");
    }
}

#[test]
fn a_tempos_label_is_written_before_it_and_a_tempo_between_beats_too() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let bar = MeasureIndex::new(0);
    let start = song.tempo();
    let _ = song.set_tempo_sign(bar, 0.0, "Moderato", false).unwrap();
    // The same tempo is written again for its label; nothing starts at three eighths.
    let _ = song.set_tempo_point(bar, 0.25, start, true).unwrap();
    let _ = song.set_tempo_sign(bar, 0.25, "rit.", false).unwrap();
    let _ = song.set_tempo_point(bar, 0.375, 90, false).unwrap();
    let written = |song: &Song| -> Vec<(String, f32)> {
        let wanted = |text: &str| text.starts_with("= ") || ["Moderato", "rit."].contains(&text);
        let texts = texts(&layout(song)).into_iter();
        let texts = texts.filter(|text| wanted(&text.0));
        texts.map(|(text, _, x, _)| (text, x)).collect()
    };
    let found = written(&song);
    let words: Vec<&str> = found.iter().map(|(text, _)| text.as_str()).collect();
    let own = format!("= {start}");
    assert_eq!(words, ["Moderato", &own, "rit.", &own, "= 90"]);
    assert!(
        found[2].1 < found[3].1 && found[3].1 < found[4].1,
        "{found:?}"
    );
    // A hidden one is not written.
    let _ = song.set_tempo_sign(bar, 0.25, "rit.", true).unwrap();
    assert_eq!(written(&song).len(), 3);
}
