use super::*;

#[test]
fn song_wide_fields_are_compared_with_readable_names() {
    let before = rest_bars(1);
    let mut after = before.clone();
    after
        .set_text(crate::SongTextField::Title, "New Title")
        .unwrap();
    after
        .set_text(crate::SongTextField::Subtitle, "Sub")
        .unwrap();
    after
        .set_text(crate::SongTextField::Artist, "Artist")
        .unwrap();
    after
        .set_text(crate::SongTextField::Album, "Album")
        .unwrap();
    after
        .set_text(crate::SongTextField::Lyricist, "Lyricist")
        .unwrap();
    after
        .set_text(crate::SongTextField::Composer, "Composer")
        .unwrap();
    after
        .set_text(crate::SongTextField::Copyright, "Copyright")
        .unwrap();
    after
        .set_text(crate::SongTextField::TabAuthor, "Tabber")
        .unwrap();
    after
        .set_text(crate::SongTextField::Instructions, "Slowly")
        .unwrap();
    after
        .set_text(crate::SongTextField::Notes, "A user note")
        .unwrap();
    after.set_tempo(140).unwrap();
    after.set_master_volume(80).unwrap();
    let diff = diff(&before, &after);
    let whats: Vec<&str> = diff.song.iter().map(|field| field.what).collect();
    for expected in [
        "title",
        "subtitle",
        "artist",
        "album",
        "lyricist",
        "composer",
        "copyright",
        "tab author",
        "instructions",
        "notes",
        "tempo",
        "master mix",
    ] {
        assert!(whats.contains(&expected), "missing {expected}: {whats:?}");
    }
}

#[test]
fn guitar_score_state_lines_in_notes_are_ignored() {
    let before = rest_bars(1);
    let before = before.with_notes(vec![
        "my note".to_owned(),
        "::GS1:1/1:deadbeef:abc".to_owned(),
        "[GuitarScore 1]{}[/GuitarScore]".to_owned(),
    ]);
    let after = before.with_notes(vec![
        "my note".to_owned(),
        "::GS2:{\"other\":true}".to_owned(),
        "[GuitarScore 1]{\"state\":1}[/GuitarScore]".to_owned(),
    ]);
    let same = diff(&before, &after);
    assert!(same.song.is_empty(), "{:#?}", same.song);
    let changed = after.with_notes(vec!["other note".to_owned()]);
    let changed_diff = diff(&before, &changed);
    assert!(changed_diff.song.iter().any(|field| field.what == "notes"));
}

#[test]
fn lyrics_ignore_line_break_kinds_but_not_words() {
    let mut before = rest_bars(1);
    before
        .set_lyric_line(
            before.lyric_track(),
            0,
            MeasureIndex::new(0),
            "Last night\r\nI dreamt",
        )
        .unwrap();
    let mut after = before.clone();
    after
        .set_lyric_line(
            after.lyric_track(),
            0,
            MeasureIndex::new(0),
            "Last night\nI dreamt",
        )
        .unwrap();
    let lyric_fields = |diff: &SongDiff| -> usize {
        diff.tracks
            .iter()
            .map(|track| match track {
                TrackDiff::Matched { fields, .. } => {
                    fields.iter().filter(|field| field.what == "lyrics").count()
                }
                _ => 0,
            })
            .sum()
    };
    assert_eq!(lyric_fields(&diff(&before, &after)), 0);
    after
        .set_lyric_line(
            after.lyric_track(),
            0,
            MeasureIndex::new(0),
            "Last night\nI dreamed",
        )
        .unwrap();
    let diff = diff(&before, &after);
    // Every track has its own lyrics: a track field.
    assert_eq!(lyric_fields(&diff), 1);
}

#[test]
fn bar_headers_detect_every_header_field() {
    let before = rest_bars(2);
    let mut after = before.clone();
    let bar = MeasureIndex::new(1);
    after
        .set_section(bar, "Chorus", TrackColor::new(0x00FF_0000))
        .unwrap();
    after.set_measure_tempo(bar, 150).unwrap();
    after.set_key_signature(bar, 2, false).unwrap();
    after.set_time_signature_here(bar, 3, 4).unwrap();
    after
        .set_repeat(
            bar,
            Repeat {
                start: true,
                end_repeats: Some(2),
                endings: 1,
            },
        )
        .unwrap();
    after
        .set_directions(bar, &[Direction::Segno, Direction::DaCapoAlCoda])
        .unwrap();
    after.set_feel(bar, Feel::Eighth).unwrap();
    after
        .set_fermata(bar, crate::Duration::ZERO, Some(Fermata::Medium))
        .unwrap();
    after.set_free_time(bar, true).unwrap();
    after.set_double_bar(bar, true).unwrap();
    let diff = diff(&before, &after);
    let change = diff
        .headers
        .iter()
        .find(|change| change.old == Some(1) && change.new == Some(1))
        .unwrap_or_else(|| panic!("expected header change at bar 2: {:#?}", diff.headers));
    let whats: Vec<&str> = change.fields.iter().map(|field| field.what).collect();
    for expected in [
        "section",
        "tempo change",
        "key signature",
        "time signature",
        "repeat",
        "directions",
        "feel",
        "fermata",
        "free time",
        "double bar",
    ] {
        assert!(whats.contains(&expected), "missing {expected}: {whats:?}");
    }
    let repeat = change
        .fields
        .iter()
        .find(|field| field.what == "repeat")
        .unwrap();
    assert!(repeat.after.contains("ending 1"), "{}", repeat.after);
    let section = change
        .fields
        .iter()
        .find(|field| field.what == "section")
        .unwrap();
    assert_eq!(section.after, "Chorus");
}

#[test]
fn guitar_pro_sound_fields_and_switches_are_compared() {
    let frets: Vec<i16> = vec![0; 33];
    let mut before = bar_song(&frets);
    before
        .add_track_sound(
            TrackIndex::new(0),
            SoundEntry {
                name: "Clean".to_owned(),
                path: String::new(),
                role: None,
                program: Some(27),
            },
        )
        .unwrap();
    before
        .set_sound_switch(
            TrackIndex::new(0),
            MeasureIndex::new(32),
            SoundSwitch::new(0.0, 1, None),
        )
        .unwrap();
    let mut after = before.clone();
    let track = TrackIndex::new(0);
    after
        .add_track_sound(
            track,
            SoundEntry {
                name: "Lead Drive".to_owned(),
                path: String::new(),
                role: None,
                program: Some(29),
            },
        )
        .unwrap();
    after
        .set_sound_switch(track, MeasureIndex::new(32), SoundSwitch::new(0.0, 2, None))
        .unwrap();
    after.set_track_program(track, 29).unwrap();
    after.set_track_volume(track, 90).unwrap();
    after.set_track_pan(track, 30).unwrap();
    after.set_track_reverb(track, 20).unwrap();
    after.set_track_chorus(track, 10).unwrap();
    after.set_track_capo(track, 2).unwrap();
    after.set_track_strings(track, 7).unwrap();
    let diff = diff(&before, &after);
    let TrackDiff::Matched {
        fields,
        sound_changes,
        ..
    } = only_matched(&diff)
    else {
        panic!("matched");
    };
    let whats: Vec<&str> = fields.iter().map(|field| field.what).collect();
    for expected in [
        "program", "volume", "pan", "reverb", "chorus", "tuning", "strings", "capo", "sounds",
    ] {
        assert!(whats.contains(&expected), "missing {expected}: {whats:?}");
    }
    let switch = sound_changes
        .iter()
        .find(|change| change.new_bar == Some(32))
        .unwrap_or_else(|| panic!("expected switch at bar 33: {sound_changes:#?}"));
    assert_eq!(switch.before.as_deref(), Some("Clean"));
    assert_eq!(switch.after.as_deref(), Some("Lead Drive"));
}

#[test]
fn a_drum_tracks_program_is_named_as_its_kit_not_a_general_midi_instrument() {
    let track = TrackIndex::new(0);
    let mut before = rest_bars(1);
    before.set_track_drums(track, true).unwrap();
    before.set_track_program(track, 16).unwrap();
    let mut after = before.clone();
    after.set_track_program(track, 0).unwrap();
    let diff = diff(&before, &after);
    let TrackDiff::Matched { fields, .. } = only_matched(&diff) else {
        panic!("matched");
    };
    let program = fields
        .iter()
        .find(|field| field.what == "drum kit")
        .unwrap_or_else(|| panic!("expected drum kit change: {fields:#?}"));
    assert_eq!(program.before, "Power (16)");
    assert_eq!(program.after, "Standard (0)");
}

/// The song-wide or header change named `what`.
fn change_of(fields: &[FieldChange], what: &str) -> Option<(String, String)> {
    let mut fields = fields.iter();
    let field = fields.find(|field| field.what == what)?;
    Some((field.before.clone(), field.after.clone()))
}

#[test]
fn tempo_changes_within_a_bar_and_gradual_ones_are_told() {
    let before = rest_bars(3);
    let mut after = before.clone();
    for (bar, place, tempo, gradual) in [
        (0, 0.5, 100, false),
        (1, 0.0, 90, true),
        (1, 0.75, 70, false),
    ] {
        let _ = after
            .set_tempo_point(MeasureIndex::new(bar), place, tempo, gradual)
            .unwrap();
    }
    let changes = diff(&before, &after);
    let told: Vec<_> = changes
        .headers
        .iter()
        .map(|header| {
            (
                header.new,
                change_of(&header.fields, "tempo change").unwrap(),
            )
        })
        .collect();
    let nothing = || "nothing".to_owned();
    assert_eq!(
        told,
        [
            (Some(0), (nothing(), "at 50%: 100 BPM".to_owned())),
            (
                Some(1),
                (nothing(), "90 BPM, gradual; at 75%: 70 BPM".to_owned())
            ),
        ]
    );
}

#[test]
fn master_changes_move_with_their_bars_and_say_when_they_are_off() {
    let mut before = rest_bars(4);
    let point = crate::MixPoint {
        position: 0.0,
        target: crate::MixTarget::Volume,
        value: 60,
        gradual: false,
    };
    let _ = before
        .set_master_point(MeasureIndex::new(2), point)
        .unwrap();
    let mut off = before.clone();
    let _ = off
        .switch_master_points(crate::MixTarget::Volume, false)
        .unwrap();
    assert_eq!(
        change_of(&diff(&before, &off).song, "master volume changes"),
        Some(("bar 3: 60".to_owned(), "switched off: bar 3: 60".to_owned()))
    );
    let mut longer = before.clone();
    let _ = longer.insert_measure(MeasureIndex::new(1)).unwrap();
    assert_eq!(
        longer.written_master_points(crate::MixTarget::Volume)[0]
            .0
            .get(),
        3
    );
    assert_eq!(
        change_of(&diff(&before, &longer).song, "master volume changes"),
        None
    );
}

#[test]
fn the_tempo_switch_is_one_change_without_linked_media() {
    let before = rest_bars(1);
    let mut after = before.clone();
    let state = r#"{"rows":true,"enabled":true,"volume":1.0,"tempo_off":true,"points":[]}"#;
    after.set_media_state(Some(state.to_owned())).unwrap();
    let summaries = diff(&before, &after).summaries;
    let [summary] = summaries.as_slice() else {
        panic!("{summaries:?}");
    };
    assert!(
        summary.after.contains("tempo changes switched off"),
        "{summary:?}"
    );
    assert!(!summary.after.contains("follows the media"), "{summary:?}");
}
