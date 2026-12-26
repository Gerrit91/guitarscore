use super::*;

#[test]
fn one_fret_changed_is_a_note_field_change() {
    let old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![
                test_support::beat(4, &[(1, 0)]),
                test_support::rest(4),
                test_support::rest(4),
                test_support::rest(4),
            ]],
        )],
    )]));
    let mut new = old.clone();
    new.set_note(
        at(0, 0),
        StringNumber::new(1).unwrap(),
        Fret::new(3).unwrap(),
    )
    .unwrap();
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    let BeatChange::Changed { notes, at, .. } = &bars[0].voices[0].beats[0] else {
        panic!("expected changed beat: {:#?}", bars);
    };
    assert_eq!(at.index, 0);
    assert_eq!(at.onset, Fraction::new(0, 1));
    let NoteChange::Changed { string, fields } = &notes[0] else {
        panic!("expected changed note: {notes:#?}");
    };
    assert_eq!(*string, 1);
    assert!(
        fields
            .iter()
            .any(|field| field.what == "fret" && field.before == "0" && field.after == "3"),
        "{fields:#?}"
    );
}

#[test]
fn an_effect_added_is_named_readably() {
    let old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![
                test_support::beat(4, &[(1, 0)]),
                test_support::rest(4),
                test_support::rest(4),
                test_support::rest(4),
            ]],
        )],
    )]));
    let mut new = old.clone();
    new.set_note_effect(
        at(0, 0),
        StringNumber::new(1).unwrap(),
        NoteEffect::PalmMute(true),
    )
    .unwrap();
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    let BeatChange::Changed { notes, .. } = &bars[0].voices[0].beats[0] else {
        panic!("expected changed beat");
    };
    let NoteChange::Changed { fields, .. } = &notes[0] else {
        panic!("expected changed note");
    };
    assert!(
        fields
            .iter()
            .any(|field| field.what == "palm mute" && field.before == "no" && field.after == "yes"),
        "{fields:#?}"
    );
}

#[test]
fn a_beat_split_in_two_marks_the_rhythm_changed() {
    let old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![test_support::beat(1, &[(1, 5)])]],
        )],
    )]));
    let new = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![
                test_support::beat(2, &[(1, 5)]),
                test_support::beat(2, &[(1, 5)]),
            ]],
        )],
    )]));
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    assert!(bars[0].rhythm_changed, "{:#?}", bars[0]);
    let beats = &bars[0].voices[0].beats;
    assert_eq!(beats.len(), 2, "{beats:#?}");
    assert!(
        matches!(&beats[0], BeatChange::Changed { beat, .. } if beat.iter().any(|field| field.what == "duration"))
    );
    assert!(
        matches!(&beats[1], BeatChange::Added { description, .. } if description.contains("half note"))
    );
}

#[test]
fn a_note_added_to_a_chord_is_an_added_note() {
    let old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![
                test_support::beat(4, &[(1, 0)]),
                test_support::rest(4),
                test_support::rest(4),
                test_support::rest(4),
            ]],
        )],
    )]));
    let mut new = old.clone();
    new.set_note(
        at(0, 0),
        StringNumber::new(2).unwrap(),
        Fret::new(3).unwrap(),
    )
    .unwrap();
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    assert!(!bars[0].rhythm_changed);
    let BeatChange::Changed { notes, .. } = &bars[0].voices[0].beats[0] else {
        panic!("expected changed beat: {:#?}", bars[0]);
    };
    assert!(
        notes.iter().any(|change| matches!(
            change,
            NoteChange::Added { string: 2, fret: Some(3), description }
                if description.contains("string 2 fret 3")
        )),
        "{notes:#?}"
    );
}

#[test]
fn a_second_voice_added_is_a_voice_diff() {
    let voice = vec![
        test_support::rest(4),
        test_support::rest(4),
        test_support::rest(4),
        test_support::rest(4),
    ];
    let old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure((4, 4), vec![voice.clone()])],
    )]));
    let new = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure((4, 4), vec![voice.clone(), voice])],
    )]));
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    let voice = bars[0]
        .voices
        .iter()
        .find(|voice| voice.voice == 1)
        .unwrap_or_else(|| panic!("expected voice 1: {:#?}", bars[0].voices));
    assert!(!voice.beats.is_empty());
    assert!(
        voice
            .beats
            .iter()
            .all(|change| matches!(change, BeatChange::Added { .. }))
    );
}

#[test]
fn another_rasgueado_pattern_is_a_change() {
    let mut old = wrap(test_support::song(vec![test_support::track(
        "Guitar",
        GUITAR_6,
        vec![test_support::measure(
            (4, 4),
            vec![vec![test_support::beat(1, &[(1, 0)])]],
        )],
    )]));
    let set = |song: &mut Song, pattern| {
        let effect = crate::BeatEffect::Rasgueado(Some(pattern));
        let _ = song.set_beat_effect(at(0, 0), effect).unwrap();
    };
    let mut new = old.clone();
    set(&mut old, crate::Rasgueado::AmiTriplet);
    set(&mut new, crate::Rasgueado::Amii);
    let diff = diff(&old, &new);
    let TrackDiff::Matched { bars, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    let shown = format!("{:?}", bars[0].voices[0].beats[0]);
    assert!(
        shown.contains("ami (triplet)") && shown.contains("amii"),
        "{shown}"
    );
}
