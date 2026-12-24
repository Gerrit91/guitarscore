//! Beams and stems the user set, from and to GP5 and GP7.
#![allow(clippy::indexing_slicing, clippy::expect_used)]

use crate::model::{BeamJoin, Song, VoiceDirection, beam_groups};

/// The test song with a bar of short notes, and that bar's number.
fn song() -> (Song, usize) {
    let mut song = Song::default();
    song.read_gp5(include_bytes!(
        "../../../../testdata/basic/note_lengths.gp5"
    ))
    .expect("reads");
    let bars = &song.tracks[0].measures;
    let long = bars.iter().position(|bar| bar.voices[0].beats.len() > 5);
    (song, long.expect("a bar of short notes"))
}

fn through(song: &Song, gp7: bool) -> Song {
    let mut read = Song::default();
    if gp7 {
        read.read_gp(&song.write_gp().expect("written"))
    } else {
        read.read_gp5(&song.write((5, 1, 0), None).expect("written"))
    }
    .expect("read");
    read
}

#[test]
fn beam_breaks_joins_and_stem_directions_survive_gp5_and_gp7() {
    let (mut song, bar) = song();
    let beats = &mut song.tracks[0].measures[bar].voices[0].beats;
    // As GP5 has them: on the beat after the join.
    beats[1].display.break_beam = true;
    beats[2].display.force_beam = true;
    beats[3].display.break_secondary = 1;
    beats[1].display.beam_direction = VoiceDirection::Down;
    beats[2].display.beam_direction = VoiceDirection::Up;
    let from_gp5 = through(&song, false);
    let state = |song: &Song| {
        let beats = &song.tracks[0].measures[bar].voices[0].beats[..5];
        let joins: Vec<BeamJoin> = beats.iter().map(|beat| beat.beam_join()).collect();
        let stems: Vec<_> = beats.iter().map(|beat| beat.kept.user_stem_up()).collect();
        (joins, stems)
    };
    let expected = (
        vec![
            BeamJoin::Split,
            BeamJoin::Join,
            BeamJoin::SplitSecondary,
            BeamJoin::Auto,
            BeamJoin::Auto,
        ],
        vec![None, Some(false), Some(true), None, None],
    );
    assert_eq!(state(&from_gp5), expected);
    let from_gp7 = through(&from_gp5, true);
    assert_eq!(state(&from_gp7), expected, "saved as .gp");
    assert_eq!(state(&through(&from_gp7, false)), expected, "back to GP5");
}

#[test]
fn a_bars_beam_groups_survive_and_the_usual_ones_are_not_written_as_its_own() {
    let (mut song, _) = song();
    let plain = through(&song, true);
    let usual = &plain.measure_headers[1].x_properties;
    assert!(beam_groups(usual).is_empty(), "{usual:?}");
    for header in &mut song.measure_headers {
        header.time_signature.beams = vec![4, 2, 1, 1];
    }
    for header in &mut song.measure_headers {
        super::read_header(header);
    }
    for read in [through(&song, false), through(&song, true)] {
        for header in &read.measure_headers {
            assert_eq!(beam_groups(&header.x_properties), [4, 2, 1, 1]);
        }
        let back = through(&read, false);
        assert_eq!(
            beam_groups(&back.measure_headers[1].x_properties),
            [4, 2, 1, 1]
        );
    }
}

/// GuitarScore wrote pairs of eighths for a bar of 6/8.
#[test]
fn a_compound_bar_is_beamed_in_threes_in_gp5() {
    let mut signature = crate::model::TimeSignature::default();
    signature.denominator.value = 8;
    for (numerator, groups) in [(6, [3, 3, 0, 0]), (12, [3, 3, 3, 3]), (7, [2, 2, 2, 2])] {
        signature.numerator = numerator;
        assert_eq!(super::usual_groups(&signature), groups, "{numerator}/8");
    }
}
