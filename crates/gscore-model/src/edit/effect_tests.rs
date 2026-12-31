//! Tests for the note and beat effect edits: every variant sets, reads back, and undoes.

use crate::effects::{
    AccentKind, BeatEffect, Bend, BendKind, BendPoint, BendShape, Harmonic, HarmonicKind, Legato,
    NoteEffect, SlapKind, SlideKind, Stroke, StrokeDirection, StrokeKind, Vibrato, Whammy,
    WhammyShape,
};
use crate::interop::from_gp;
use crate::position::{
    BeatIndex, BeatPosition, MeasureIndex, StringNumber, TrackIndex, VoiceIndex,
};
use crate::test_support::{beat, one_measure};
use crate::views::{BeatView, NoteView};
use crate::{Song, differences};

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        staff: crate::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

fn point(position: u8, value: i8) -> BendPoint {
    BendPoint { position, value }
}

/// A one-measure song with one quarter-note beat: fret 7 on string 1.
fn song_with_note() -> Song {
    from_gp(one_measure(vec![beat(4, &[(1, 7)])])).unwrap()
}

fn only_note(song: &Song) -> NoteView<'_> {
    song.beat(at(0)).unwrap().notes().next().unwrap()
}

fn only_beat(song: &Song) -> BeatView<'_> {
    song.beat(at(0)).unwrap()
}

fn assert_unchanged(before: &Song, song: &Song) {
    assert!(
        differences(before, song).is_empty(),
        "{:?}",
        differences(before, song)
    );
}

/// Applies a note effect, checks it with `check`, and undoes it.
fn round_trip_note(
    effect: NoteEffect,
    check: impl Fn(NoteView<'_>),
    undone: impl Fn(NoteView<'_>),
) {
    let mut song = song_with_note();
    let before = song.clone();
    let change = song.set_note_effect(at(0), string(1), effect).unwrap();
    check(only_note(&song));
    song.revert(&change).unwrap();
    undone(only_note(&song));
    assert_unchanged(&before, &song);
}

/// Applies a beat effect, checks it with `check`, and undoes it.
fn round_trip_beat(
    effect: BeatEffect,
    check: impl Fn(BeatView<'_>),
    undone: impl Fn(BeatView<'_>),
) {
    let mut song = song_with_note();
    let before = song.clone();
    let change = song.set_beat_effect(at(0), effect).unwrap();
    check(only_beat(&song));
    song.revert(&change).unwrap();
    undone(only_beat(&song));
    assert_unchanged(&before, &song);
}

#[test]
fn hammer_on_toggles() {
    round_trip_note(
        NoteEffect::Hammer(true),
        |note| assert!(note.is_hammer()),
        |note| assert!(!note.is_hammer()),
    );
}

/// A tie and a hammer-on whose far ends the file left unmarked are marked at both ends once
/// the user takes them off and makes them again; undoing that brings the file's marks back.
#[test]
fn a_tie_and_a_hammer_on_made_again_are_marked_at_both_ends() {
    let end = |fret, next| Some(gscore_gp::UnmarkedEnd { fret, next });
    let mut gp = one_measure(vec![beat(4, &[(1, 7)]), beat(4, &[(1, 7)])]);
    let beats = &mut gp.tracks[0].measures[0].voices[0].beats;
    beats[0].notes[0].tie_unmarked = end(7, 7);
    beats[0].notes[0].effect.hammer = true;
    beats[0].notes[0].effect.hammer_unmarked = end(7, 7);
    beats[1].notes[0].kind = gscore_gp::NoteType::Tie;
    let mut song = from_gp(gp).unwrap();
    let marks = |song: &Song| {
        let xml = song.inner().write_gpif().unwrap();
        (
            xml.contains("<Tie origin=\"true\""),
            xml.contains("HopoDestination"),
        )
    };
    assert_eq!(marks(&song), (false, false), "as the file has them");

    let changes = [
        song.set_note_tie(at(1), string(1), false).unwrap(),
        song.set_note_tie(at(1), string(1), true).unwrap(),
        song.set_note_effect(at(0), string(1), NoteEffect::Hammer(false))
            .unwrap(),
        song.set_note_effect(at(0), string(1), NoteEffect::Hammer(true))
            .unwrap(),
    ];
    assert_eq!(marks(&song), (true, true));

    for change in changes.iter().rev() {
        song.revert(change).unwrap();
    }
    assert_eq!(marks(&song), (false, false));
}

#[test]
fn bend_shape_is_written_read_back_and_removed() {
    let shape = BendShape::new(BendKind::Up, vec![point(0, 0), point(6, 4), point(12, 3)]).unwrap();
    let mut song = song_with_note();
    let before = song.clone();

    let change = song
        .set_note_effect(at(0), string(1), NoteEffect::Bend(Some(shape.clone())))
        .unwrap();
    assert_eq!(only_note(&song).bend_shape(), Some(shape.clone()));
    assert_eq!(
        only_note(&song).bend(),
        Some(Bend {
            kind: BendKind::Up,
            quarter_tones: 4,
        })
    );

    let cleared = song
        .set_note_effect(at(0), string(1), NoteEffect::Bend(None))
        .unwrap();
    assert_eq!(only_note(&song).bend_shape(), None);

    song.revert(&cleared).unwrap();
    assert_eq!(only_note(&song).bend_shape(), Some(shape));
    song.revert(&change).unwrap();
    assert_eq!(only_note(&song).bend_shape(), None);
    assert_unchanged(&before, &song);
}

#[test]
fn a_release_bend_reads_back_as_a_release() {
    let shape = BendShape::new(BendKind::Release, vec![point(0, 4), point(12, 0)]).unwrap();
    let mut song = song_with_note();
    let change = song
        .set_note_effect(at(0), string(1), NoteEffect::Bend(Some(shape.clone())))
        .unwrap();
    assert_eq!(only_note(&song).bend_shape(), Some(shape));
    let bend = only_note(&song).bend().unwrap();
    assert_eq!(bend.kind, BendKind::Release);
    assert_eq!(bend.quarter_tones, 4);
    song.revert(&change).unwrap();
}

#[test]
fn the_bend_shape_helper_makes_a_simple_bend() {
    let shape = BendShape::up(4).unwrap();
    assert_eq!(
        shape.points,
        vec![point(0, 0), point(crate::BEND_MAX_POSITION, 4)]
    );
    assert!(BendShape::up(49).is_err());
}

#[test]
fn slides_are_added_and_removed_without_touching_the_others() {
    let mut song = song_with_note();
    let before = song.clone();

    let shift = song
        .set_note_effect(
            at(0),
            string(1),
            NoteEffect::Slide(SlideKind::ShiftSlideTo, true),
        )
        .unwrap();
    assert_eq!(
        only_note(&song).slides().collect::<Vec<_>>(),
        vec![SlideKind::ShiftSlideTo]
    );

    let out = song
        .set_note_effect(
            at(0),
            string(1),
            NoteEffect::Slide(SlideKind::OutDownwards, true),
        )
        .unwrap();
    assert_eq!(
        only_note(&song).slides().collect::<Vec<_>>(),
        vec![SlideKind::ShiftSlideTo, SlideKind::OutDownwards]
    );

    let removed = song
        .set_note_effect(
            at(0),
            string(1),
            NoteEffect::Slide(SlideKind::ShiftSlideTo, false),
        )
        .unwrap();
    assert_eq!(
        only_note(&song).slides().collect::<Vec<_>>(),
        vec![SlideKind::OutDownwards]
    );

    song.revert(&removed).unwrap();
    song.revert(&out).unwrap();
    song.revert(&shift).unwrap();
    assert!(only_note(&song).slides().next().is_none());
    assert_unchanged(&before, &song);
}

#[test]
fn harmonic_node_is_stored_as_an_offset_and_read_back_as_the_node() {
    let harmonic = Harmonic {
        kind: HarmonicKind::Pinch,
        node: Some(19),
    };
    round_trip_note(
        NoteEffect::Harmonic(Some(harmonic)),
        move |note| assert_eq!(note.harmonic(), Some(harmonic)),
        |note| assert_eq!(note.harmonic(), None),
    );
}

#[test]
fn a_natural_harmonic_uses_the_written_fret_as_its_node() {
    let harmonic = Harmonic {
        kind: HarmonicKind::Natural,
        node: Some(7),
    };
    let mut song = song_with_note();
    let change = song
        .set_note_effect(at(0), string(1), NoteEffect::Harmonic(Some(harmonic)))
        .unwrap();
    assert_eq!(only_note(&song).harmonic(), Some(harmonic));
    song.revert(&change).unwrap();
}

#[test]
fn ghost_note_toggles() {
    round_trip_note(
        NoteEffect::Ghost(true),
        |note| assert!(note.is_ghost()),
        |note| assert!(!note.is_ghost()),
    );
}

#[test]
fn accents_set_normal_heavy_and_none() {
    let mut song = song_with_note();
    let before = song.clone();

    let normal = song
        .set_note_effect(
            at(0),
            string(1),
            NoteEffect::Accent(Some(AccentKind::Normal)),
        )
        .unwrap();
    assert_eq!(only_note(&song).accent(), Some(AccentKind::Normal));
    assert!(only_note(&song).is_accented());

    let heavy = song
        .set_note_effect(
            at(0),
            string(1),
            NoteEffect::Accent(Some(AccentKind::Heavy)),
        )
        .unwrap();
    assert_eq!(only_note(&song).accent(), Some(AccentKind::Heavy));

    let cleared = song
        .set_note_effect(at(0), string(1), NoteEffect::Accent(None))
        .unwrap();
    assert_eq!(only_note(&song).accent(), None);
    assert!(!only_note(&song).is_accented());

    song.revert(&cleared).unwrap();
    assert_eq!(only_note(&song).accent(), Some(AccentKind::Heavy));
    song.revert(&heavy).unwrap();
    assert_eq!(only_note(&song).accent(), Some(AccentKind::Normal));
    song.revert(&normal).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn palm_mute_toggles() {
    round_trip_note(
        NoteEffect::PalmMute(true),
        |note| assert!(note.is_palm_muted()),
        |note| assert!(!note.is_palm_muted()),
    );
}

#[test]
fn let_ring_toggles() {
    round_trip_note(
        NoteEffect::LetRing(true),
        |note| assert!(note.is_let_ring()),
        |note| assert!(!note.is_let_ring()),
    );
}

#[test]
fn staccato_toggles() {
    round_trip_note(
        NoteEffect::Staccato(true),
        |note| assert!(note.is_staccato()),
        |note| assert!(!note.is_staccato()),
    );
}

#[test]
fn trill_toggles() {
    round_trip_note(
        NoteEffect::Trill(Some(crate::Trill {
            fret: Some(4),
            speed: crate::TrillSpeed::ThirtySecond,
        })),
        |note| assert!(note.has_trill()),
        |note| assert!(!note.has_trill()),
    );
}

#[test]
fn tremolo_picking_toggles() {
    round_trip_note(
        NoteEffect::TremoloPicking(Some(crate::TremoloSpeed::Eighth)),
        |note| assert!(note.has_tremolo_picking()),
        |note| assert!(!note.has_tremolo_picking()),
    );
}

/// Guitar Pro 7 has tremolo picking for a whole beat: on some notes of a chord only, the
/// song could not be saved.
#[test]
fn tremolo_picking_is_the_whole_beats() {
    let mut song = from_gp(one_measure(vec![beat(4, &[(1, 7), (2, 8)])])).unwrap();
    let plain = song.clone();
    let picked = |song: &Song| -> Vec<bool> {
        let beat = song.beat(at(0)).unwrap();
        beat.notes()
            .map(|note| note.has_tremolo_picking())
            .collect()
    };
    let eighths = NoteEffect::TremoloPicking(Some(crate::TremoloSpeed::Eighth));
    let set = song.set_note_effect(at(0), string(2), eighths).unwrap();
    assert_eq!(picked(&song), [true, true]);
    let fret = crate::Fret::new(9).unwrap();
    let added = song.set_note(at(0), string(3), fret).unwrap();
    assert_eq!(picked(&song), [true, true, true]);
    assert!(crate::gp7_format_losses(&song).is_empty());
    song.revert(&added).unwrap();
    song.revert(&set).unwrap();
    assert_unchanged(&plain, &song);
}

#[test]
fn vibrato_set_slight_wide_and_none() {
    let mut song = song_with_note();
    let before = song.clone();

    let slight = song
        .set_note_effect(at(0), string(1), NoteEffect::Vibrato(Some(Vibrato::Slight)))
        .unwrap();
    assert_eq!(only_note(&song).vibrato(), Some(Vibrato::Slight));
    assert!(only_note(&song).has_vibrato());

    let wide = song
        .set_note_effect(at(0), string(1), NoteEffect::Vibrato(Some(Vibrato::Wide)))
        .unwrap();
    assert_eq!(only_note(&song).vibrato(), Some(Vibrato::Wide));

    let cleared = song
        .set_note_effect(at(0), string(1), NoteEffect::Vibrato(None))
        .unwrap();
    assert_eq!(only_note(&song).vibrato(), None);

    song.revert(&cleared).unwrap();
    assert_eq!(only_note(&song).vibrato(), Some(Vibrato::Wide));
    song.revert(&wide).unwrap();
    assert_eq!(only_note(&song).vibrato(), Some(Vibrato::Slight));
    song.revert(&slight).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn pick_stroke_sets_and_clears() {
    round_trip_beat(
        BeatEffect::PickStroke(Some(StrokeDirection::Down)),
        |beat| assert_eq!(beat.pick_stroke(), Some(StrokeDirection::Down)),
        |beat| assert_eq!(beat.pick_stroke(), None),
    );
}

#[test]
fn brush_stroke_sets_and_clears() {
    round_trip_beat(
        BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Up))),
        |beat| assert_eq!(beat.brush_stroke(), Some(StrokeDirection::Up)),
        |beat| assert_eq!(beat.brush_stroke(), None),
    );
}

#[test]
fn a_stroke_keeps_its_speed_and_timing() {
    let mut song = song_with_note();
    let stroke = Stroke {
        direction: StrokeDirection::Down,
        speed: 16,
        on_beat: false,
    };
    let _ = song
        .set_beat_effect(at(0), BeatEffect::Arpeggio(Some(stroke)))
        .unwrap();
    let beat = only_beat(&song);
    assert_eq!(beat.stroke(StrokeKind::Arpeggio), Some(stroke));
    assert_eq!(beat.arpeggio(), Some(StrokeDirection::Down));
}

#[test]
fn slap_kinds_set_and_clear() {
    let mut song = song_with_note();
    let before = song.clone();

    let tapping = song
        .set_beat_effect(at(0), BeatEffect::Slap(Some(SlapKind::Tapping)))
        .unwrap();
    assert_eq!(only_beat(&song).slap(), Some(SlapKind::Tapping));

    let popping = song
        .set_beat_effect(at(0), BeatEffect::Slap(Some(SlapKind::Popping)))
        .unwrap();
    assert_eq!(only_beat(&song).slap(), Some(SlapKind::Popping));

    let cleared = song.set_beat_effect(at(0), BeatEffect::Slap(None)).unwrap();
    assert_eq!(only_beat(&song).slap(), None);

    song.revert(&cleared).unwrap();
    assert_eq!(only_beat(&song).slap(), Some(SlapKind::Popping));
    song.revert(&popping).unwrap();
    assert_eq!(only_beat(&song).slap(), Some(SlapKind::Tapping));
    song.revert(&tapping).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn fade_in_toggles() {
    round_trip_beat(
        BeatEffect::FadeIn(true),
        |beat| assert!(beat.has_fade_in()),
        |beat| assert!(!beat.has_fade_in()),
    );
}

/// The octave sign and the hairpin are kept beside the beat's other effects: undo takes
/// them back too.
#[test]
fn octave_signs_and_hairpins_toggle() {
    round_trip_beat(
        BeatEffect::Octave(Some(crate::OctaveSign::Ottava)),
        |beat| assert_eq!(beat.octave(), Some(crate::OctaveSign::Ottava)),
        |beat| assert_eq!(beat.octave(), None),
    );
    for hairpin in [crate::Hairpin::Crescendo, crate::Hairpin::Decrescendo] {
        round_trip_beat(
            BeatEffect::Hairpin(Some(hairpin)),
            |beat| assert_eq!(beat.hairpin(), Some(hairpin)),
            |beat| assert_eq!(beat.hairpin(), None),
        );
    }
}

#[test]
fn barre_golpe_slashes_stems_and_beams_toggle() {
    use crate::{Barre, BeamJoin, Golpe};
    for barre in [(1, false), (5, true), (12, false)] {
        let barre = Barre {
            fret: barre.0,
            half: barre.1,
        };
        round_trip_beat(
            BeatEffect::Barre(Some(barre)),
            |beat| assert_eq!(beat.barre(), Some(barre)),
            |beat| assert_eq!(beat.barre(), None),
        );
    }
    let mut song = song_with_note();
    let nowhere = Barre {
        fret: 0,
        half: false,
    };
    assert!(
        song.set_beat_effect(at(0), BeatEffect::Barre(Some(nowhere)))
            .is_err()
    );
    for golpe in [Golpe::Finger, Golpe::Thumb] {
        round_trip_beat(
            BeatEffect::Golpe(Some(golpe)),
            |beat| assert_eq!(beat.golpe(), Some(golpe)),
            |beat| assert_eq!(beat.golpe(), None),
        );
    }
    round_trip_beat(
        BeatEffect::Timer(true),
        |beat| assert!(beat.has_timer()),
        |beat| assert!(!beat.has_timer()),
    );
    round_trip_beat(
        BeatEffect::Slashed(true),
        |beat| assert!(beat.is_slashed()),
        |beat| assert!(!beat.is_slashed()),
    );
    for up in [true, false] {
        round_trip_beat(
            BeatEffect::Stem(Some(up)),
            |beat| assert_eq!(beat.user_stem_up(), Some(up)),
            |beat| assert_eq!(beat.user_stem_up(), None),
        );
    }
    for join in [BeamJoin::Join, BeamJoin::Split, BeamJoin::SplitSecondary] {
        round_trip_beat(
            BeatEffect::Beam(join),
            |beat| assert_eq!(beat.beam_join(), join),
            |beat| assert_eq!(beat.beam_join(), BeamJoin::Auto),
        );
    }
}

#[test]
fn ornaments_toggle() {
    for ornament in crate::Ornament::ALL {
        round_trip_note(
            NoteEffect::Ornament(Some(ornament)),
            |note| assert_eq!(note.ornament(), Some(ornament)),
            |note| assert_eq!(note.ornament(), None),
        );
    }
}

#[test]
fn wah_signs_toggle_and_stay_on_their_own_beat() {
    for wah in [crate::Wah::Open, crate::Wah::Closed] {
        round_trip_beat(
            BeatEffect::Wah(Some(wah)),
            |beat| assert_eq!(beat.wah(), Some(wah)),
            |beat| assert_eq!(beat.wah(), None),
        );
    }
    let mut song = crate::testing::song(&[crate::testing::GUITAR_6], 1).unwrap();
    for beat in 0..2 {
        let _ = song
            .set_beat_effect(at(beat), BeatEffect::Wah(Some(crate::Wah::Open)))
            .unwrap();
    }
    let eighth = crate::NoteValue::new(8, 0, None).unwrap();
    let _ = song.insert_beat(at(1), eighth).unwrap();
    assert_eq!(song.beat(at(1)).unwrap().wah(), None);
}

#[test]
fn a_beat_inserted_inside_a_hairpin_belongs_to_it() {
    use crate::Hairpin::Crescendo;
    let mut song = crate::testing::song(&[crate::testing::GUITAR_6], 1).unwrap();
    for beat in 0..2 {
        let _ = song
            .set_beat_effect(at(beat), BeatEffect::Hairpin(Some(Crescendo)))
            .unwrap();
    }
    let eighth = crate::NoteValue::new(8, 0, None).unwrap();
    let _ = song.insert_beat(at(1), eighth).unwrap();
    assert_eq!(song.beat(at(1)).unwrap().hairpin(), Some(Crescendo));
    // After its last beat a new one is outside.
    let _ = song.insert_beat(at(3), eighth).unwrap();
    assert_eq!(song.beat(at(3)).unwrap().hairpin(), None);
}

#[test]
fn whammy_shape_is_written_read_back_and_removed() {
    let shape = WhammyShape::new(vec![point(0, 0), point(6, -4), point(12, 0)]).unwrap();
    let mut song = song_with_note();
    let before = song.clone();

    let change = song
        .set_beat_effect(at(0), BeatEffect::Whammy(Some(shape.clone())))
        .unwrap();
    assert_eq!(only_beat(&song).whammy_shape(), Some(shape.clone()));
    assert_eq!(
        only_beat(&song).whammy_bar(),
        Some(Whammy { quarter_tones: -4 })
    );
    assert!(only_beat(&song).has_whammy_bar());

    let cleared = song
        .set_beat_effect(at(0), BeatEffect::Whammy(None))
        .unwrap();
    assert_eq!(only_beat(&song).whammy_shape(), None);

    song.revert(&cleared).unwrap();
    assert_eq!(only_beat(&song).whammy_shape(), Some(shape));
    song.revert(&change).unwrap();
    assert_eq!(only_beat(&song).whammy_shape(), None);
    assert_unchanged(&before, &song);
}

#[test]
fn legato_sets_and_clears() {
    let legato = Legato {
        origin: true,
        destination: false,
    };
    round_trip_beat(
        BeatEffect::Legato(Some(legato)),
        move |beat| assert_eq!(beat.legato(), Some(legato)),
        |beat| assert_eq!(beat.legato(), None),
    );
}

#[test]
fn beat_vibrato_set_slight_wide_and_none() {
    let mut song = song_with_note();
    let before = song.clone();

    let slight = song
        .set_beat_effect(at(0), BeatEffect::Vibrato(Some(Vibrato::Slight)))
        .unwrap();
    assert_eq!(only_beat(&song).vibrato(), Some(Vibrato::Slight));

    let wide = song
        .set_beat_effect(at(0), BeatEffect::Vibrato(Some(Vibrato::Wide)))
        .unwrap();
    assert_eq!(only_beat(&song).vibrato(), Some(Vibrato::Wide));

    let cleared = song
        .set_beat_effect(at(0), BeatEffect::Vibrato(None))
        .unwrap();
    assert_eq!(only_beat(&song).vibrato(), None);

    song.revert(&cleared).unwrap();
    assert_eq!(only_beat(&song).vibrato(), Some(Vibrato::Wide));
    song.revert(&wide).unwrap();
    assert_eq!(only_beat(&song).vibrato(), Some(Vibrato::Slight));
    song.revert(&slight).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn invalid_shapes_are_refused_and_change_nothing() {
    let mut song = song_with_note();
    let before = song.clone();

    let invalid_bends = [
        vec![point(13, 0)],
        vec![point(0, 0), point(0, 2)],
        vec![point(6, 0), point(3, 2)],
        vec![point(0, 49)],
        vec![point(0, -49)],
        Vec::new(),
        (0_u8..=16).map(|position| point(position, 0)).collect(),
    ];
    for points in invalid_bends {
        assert!(
            BendShape::new(BendKind::Up, points.clone()).is_err(),
            "{points:?} must be an invalid shape"
        );
        let effect = NoteEffect::Bend(Some(BendShape {
            kind: BendKind::Up,
            points,
        }));
        assert!(
            song.set_note_effect(at(0), string(1), effect).is_err(),
            "an invalid bend must be refused"
        );
        assert_unchanged(&before, &song);
    }

    let invalid_whammy = WhammyShape {
        points: vec![point(13, 0)],
    };
    assert!(WhammyShape::new(invalid_whammy.points.clone()).is_err());
    assert!(
        song.set_beat_effect(at(0), BeatEffect::Whammy(Some(invalid_whammy)))
            .is_err()
    );
    assert_unchanged(&before, &song);

    // A harmonic node too far from the fretted note does not fit the stored offset.
    let harmonic = Harmonic {
        kind: HarmonicKind::Pinch,
        node: Some(200),
    };
    assert!(
        song.set_note_effect(at(0), string(1), NoteEffect::Harmonic(Some(harmonic)))
            .is_err()
    );
    assert_unchanged(&before, &song);
}

#[test]
fn a_missing_note_string_or_beat_is_refused_and_changes_nothing() {
    let mut song = song_with_note();
    let before = song.clone();

    assert!(
        song.set_note_effect(at(0), string(9), NoteEffect::Hammer(true))
            .is_err(),
        "the guitar has 6 strings"
    );
    assert!(
        song.set_note_effect(at(0), string(4), NoteEffect::Hammer(true))
            .is_err(),
        "there is no note on string 4"
    );
    assert!(
        song.set_note_effect(at(9), string(1), NoteEffect::Hammer(true))
            .is_err(),
        "there is no beat 9"
    );
    assert!(
        song.set_note_effect(
            BeatPosition {
                track: TrackIndex::new(9),
                ..at(0)
            },
            string(1),
            NoteEffect::Hammer(true),
        )
        .is_err()
    );
    assert!(
        song.set_beat_effect(at(9), BeatEffect::FadeIn(true))
            .is_err()
    );
    assert_unchanged(&before, &song);
}

#[test]
fn toggling_one_note_effect_leaves_the_others_intact() {
    let mut song = song_with_note();
    let before = song.clone();

    let palm = song
        .set_note_effect(at(0), string(1), NoteEffect::PalmMute(true))
        .unwrap();
    let hammer = song
        .set_note_effect(at(0), string(1), NoteEffect::Hammer(true))
        .unwrap();
    assert!(only_note(&song).is_palm_muted());
    assert!(only_note(&song).is_hammer());

    song.revert(&hammer).unwrap();
    assert!(only_note(&song).is_palm_muted());
    assert!(!only_note(&song).is_hammer());

    song.revert(&palm).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn toggling_one_beat_effect_leaves_the_others_intact() {
    let mut song = song_with_note();
    let before = song.clone();

    let fade = song
        .set_beat_effect(at(0), BeatEffect::FadeIn(true))
        .unwrap();
    let stroke = song
        .set_beat_effect(at(0), BeatEffect::PickStroke(Some(StrokeDirection::Up)))
        .unwrap();
    assert!(only_beat(&song).has_fade_in());
    assert_eq!(only_beat(&song).pick_stroke(), Some(StrokeDirection::Up));

    song.revert(&stroke).unwrap();
    assert!(only_beat(&song).has_fade_in());
    assert_eq!(only_beat(&song).pick_stroke(), None);

    song.revert(&fade).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn a_grace_note_is_set_changed_and_removed() {
    use crate::{Fret, Grace, GraceSpeed};
    let slow = Grace {
        fret: Fret::new(3).unwrap(),
        speed: GraceSpeed::Slow,
        on_beat: true,
        dead: false,
        hammer: false,
    };
    round_trip_note(
        NoteEffect::Grace(Some(slow)),
        move |note| assert_eq!(note.grace(), Some(slow)),
        |note| assert_eq!(note.grace(), None),
    );
    // Changing the speed keeps the stored loudness of the grace note.
    let mut song = song_with_note();
    let _ = song
        .set_note_effect(at(0), string(1), NoteEffect::Grace(Some(slow)))
        .unwrap();
    let fast = Grace {
        speed: GraceSpeed::Fast,
        ..slow
    };
    let _ = song
        .set_note_effect(at(0), string(1), NoteEffect::Grace(Some(fast)))
        .unwrap();
    assert_eq!(only_note(&song).grace(), Some(fast));
    let _ = song
        .set_note_effect(at(0), string(1), NoteEffect::Grace(None))
        .unwrap();
    assert_eq!(only_note(&song).grace(), None);
}

#[test]
fn a_chosen_accidental_goes_over_the_tied_notes_and_a_new_key_drops_it() {
    use crate::testing::{TestNote, song_with_notes};
    use crate::{Accidental, MeasureIndex};
    // F sharp, held over two tied notes, and struck again.
    let struck = [TestNote::new(1, 2)];
    let mut song = song_with_notes(&[(4, &struck[..]); 4]).unwrap();
    for beat in [1, 2] {
        let _ = song.set_note_tie(at(beat), string(1), true).unwrap();
    }
    let written = |song: &Song| -> Vec<Accidental> {
        let track = song.track(TrackIndex::new(0)).unwrap();
        let key = song.key_signature(MeasureIndex::new(0)).unwrap().key;
        let beats = (0..4).map(|beat| song.beat(at(beat)).unwrap());
        beats
            .map(|beat| {
                let note = beat.notes().next().unwrap();
                track.spelling(&note, key).unwrap().accidental
            })
            .collect()
    };
    use Accidental::{Flat, Sharp};
    let before = song.clone();
    assert_eq!(written(&song), [Sharp; 4]);
    // From a tied note as well as from the first.
    let effect = NoteEffect::Accidental(Some(Flat));
    let change = song.set_note_effect(at(1), string(1), effect).unwrap();
    assert_eq!(written(&song), [Flat, Flat, Flat, Sharp]);
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
    assert_eq!(written(&song), [Sharp; 4]);

    let effect = NoteEffect::Accidental(Some(Flat));
    let _ = song.set_note_effect(at(0), string(1), effect).unwrap();
    let _ = song
        .set_key_signature(MeasureIndex::new(0), 1, false)
        .unwrap();
    assert_eq!(written(&song), [Sharp; 4], "G major has F sharp");

    // No letter gives an F sharp without an accidental.
    let effect = NoteEffect::Accidental(Some(Accidental::Natural));
    let error = song.set_note_effect(at(0), string(1), effect).unwrap_err();
    assert!(error.to_string().contains("sharp, flat, double_sharp"));
}

#[test]
fn an_accidental_is_the_one_on_the_instruments_staff() {
    use crate::testing::{TestNote, song_with_notes};
    use crate::{Accidental, MeasureIndex, PageSetup};
    let track = TrackIndex::new(0);
    // A sounding E, which a B flat trumpet reads as an F sharp.
    let struck = [TestNote::new(1, 0)];
    let mut song = song_with_notes(&[(4, &struck[..]); 4]).unwrap();
    let _ = song.set_notation_transposition(track, -2, 0).unwrap();
    let written = |song: &Song| {
        let view = song.track(track).unwrap();
        let key = song.key_signature(MeasureIndex::new(0)).unwrap().key;
        let beat = song.beat(at(0)).unwrap();
        let note = beat.notes().next().unwrap();
        view.spelling(&note, key).unwrap()
    };
    assert_eq!(written(&song).accidental, Accidental::Sharp);
    let flat = NoteEffect::Accidental(Some(Accidental::Flat));
    let _ = song.set_note_effect(at(0), string(1), flat).unwrap();
    assert_eq!(written(&song).accidental, Accidental::Flat);
    assert!(written(&song).chosen);
    // It is kept in the file.
    let gp = song.inner().write_gp().unwrap();
    let mut back = gscore_gp::Song::default();
    back.read_gp(&gp).unwrap();
    let back = from_gp(back).unwrap();
    assert_eq!(written(&back).accidental, Accidental::Flat);
    assert_eq!(back.track(track).unwrap().notation_transposition(), (-2, 0));

    // In concert tone the trumpet's G flat is an F flat, and an E cannot be a sharp note.
    let setup = PageSetup {
        concert_tone: true,
        ..song.page_setup()
    };
    let _ = song.set_page_setup(setup).unwrap();
    assert_eq!(written(&song).accidental, Accidental::Flat);
    let sharp = NoteEffect::Accidental(Some(Accidental::Sharp));
    let error = song.set_note_effect(at(1), string(1), sharp).unwrap_err();
    assert!(error.to_string().contains("natural"), "{error}");
}
