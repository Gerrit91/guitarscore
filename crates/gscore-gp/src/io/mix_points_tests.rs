//! Volume and pan changes from GP3-5 mix tables to points and GP7 automations, and back.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::io::Song;
use crate::model::{MixPoint, MixTableChange, MixTableItem, MixTarget};

const GP5: (u8, u8, u8) = (5, 1, 0);

fn item(value: u16, duration: u8, all_tracks: bool) -> Option<MixTableItem> {
    Some(MixTableItem {
        value,
        duration,
        all_tracks,
    })
}

/// A song of two tracks and four 4/4 bars of quarter notes, read from a GP5 file with the
/// mix tables `changes`: `(track, bar, beat, change)`.
fn song(changes: &[(usize, usize, usize, MixTableChange)]) -> Song {
    let mut song = Song::default();
    let start = crate::model::DURATION_QUARTER_TIME;
    song.measure_headers = vec![Default::default(); 4];
    song.channels = vec![Default::default(); 2];
    for channel_index in 0..2 {
        let mut track = crate::model::Track {
            channel_index,
            ..Default::default()
        };
        for bar in 0..4_i64 {
            let bar_start = start + bar * 4 * start;
            let beats = (0..4)
                .map(|beat| crate::model::Beat {
                    start: Some(bar_start + beat * start),
                    status: crate::model::BeatStatus::Rest,
                    ..Default::default()
                })
                .collect();
            let voice = crate::model::Voice {
                beats,
                ..Default::default()
            };
            track.measures.push(crate::model::Measure {
                start: bar_start,
                voices: vec![voice],
                ..Default::default()
            });
        }
        song.tracks.push(track);
    }
    for (track, bar, beat, change) in changes {
        song.tracks[*track].measures[*bar].voices[0].beats[*beat]
            .effect
            .mix_table_change = Some(change.clone());
    }
    song.import_mix_points();
    let mut read = Song::default();
    read.read_gp5(&song.write(GP5, None).expect("written"))
        .expect("read");
    read
}

/// The points of a track, with their bars; the value in GP3-5's steps of 0 to 16.
fn points(song: &Song, track: usize) -> Vec<(usize, f32, MixTarget, u8, bool)> {
    let bars = song.tracks[track].measures.iter().enumerate();
    bars.flat_map(|(bar, measure)| {
        measure.mix_points.iter().map(move |point| {
            let steps = (point.value * 127.0 / 8.0).round() as u8;
            (bar, point.position, point.target, steps, point.gradual)
        })
    })
    .collect()
}

use MixTarget::{Pan, Volume};

#[test]
fn changes_in_a_gp5_mix_table_become_points() {
    let song = song(&[
        // The very first beat is what the track starts with.
        (
            0,
            0,
            0,
            MixTableChange {
                volume: item(10, 0, false),
                ..Default::default()
            },
        ),
        (
            0,
            1,
            2,
            MixTableChange {
                volume: item(4, 0, false),
                balance: item(0, 0, true),
                ..Default::default()
            },
        ),
        // From 4 to 12 over six beats, into the next bar.
        (
            0,
            2,
            2,
            MixTableChange {
                volume: item(12, 6, false),
                ..Default::default()
            },
        ),
    ]);
    assert_eq!(song.channels[song.tracks[0].channel_index].volume, 80);
    assert_eq!(
        points(&song, 0),
        [
            (1, 0.5, Volume, 4, false),
            (1, 0.5, Pan, 0, false),
            (2, 0.5, Volume, 4, true),
            (3, 1.0, Volume, 12, false),
        ]
    );
    // The pan was marked for all tracks.
    assert_eq!(points(&song, 1), [(1, 0.5, Pan, 0, false)]);
}

#[test]
fn volume_and_pan_changes_survive_every_format() {
    let song = song(&[
        (
            0,
            1,
            2,
            MixTableChange {
                volume: item(4, 0, false),
                balance: item(0, 0, true),
                ..Default::default()
            },
        ),
        (
            0,
            2,
            1,
            MixTableChange {
                volume: item(12, 5, false),
                ..Default::default()
            },
        ),
        (
            1,
            0,
            0,
            MixTableChange {
                volume: item(2, 8, false),
                ..Default::default()
            },
        ),
        (
            1,
            3,
            3,
            MixTableChange {
                volume: item(16, 0, false),
                ..Default::default()
            },
        ),
    ]);
    let expected = [points(&song, 0), points(&song, 1)];
    assert!(
        expected.iter().all(|points| points.len() > 2),
        "{expected:?}"
    );
    let read = |bytes: Vec<u8>, version: u8| {
        let mut read = Song::default();
        match version {
            3 => read.read_gp3(&bytes),
            4 => read.read_gp4(&bytes),
            5 => read.read_gp5(&bytes),
            _ => read.read_gp(&bytes),
        }
        .expect("read");
        read
    };
    let gp = read(song.write_gp().expect("written"), 7);
    assert_eq!([points(&gp, 0), points(&gp, 1)], expected, "as GP7");
    // From the old song, whose tables are kept, and from the GP7 one, which has none.
    for source in [&song, &gp] {
        for version in [(3, 0, 0), (4, 0, 6), GP5] {
            let bytes = source.write(version, None).expect("written");
            let back = read(bytes, version.0);
            assert_eq!(
                [points(&back, 0), points(&back, 1)],
                expected,
                "{version:?}"
            );
        }
    }
}

#[test]
fn a_change_that_comes_during_a_gradual_one_ends_it() {
    let song = song(&[
        (
            0,
            0,
            2,
            MixTableChange {
                volume: item(0, 8, false),
                ..Default::default()
            },
        ),
        (
            0,
            1,
            2,
            MixTableChange {
                volume: item(16, 0, false),
                ..Default::default()
            },
        ),
        // Longer than the song: it gets half of the way.
        (
            0,
            3,
            0,
            MixTableChange {
                volume: item(0, 8, false),
                ..Default::default()
            },
        ),
    ]);
    let volumes: Vec<(usize, f32, u8, bool)> = points(&song, 0)
        .into_iter()
        .map(|(bar, position, _, steps, gradual)| (bar, position, steps, gradual))
        .collect();
    assert_eq!(
        volumes,
        [
            (0, 0.5, 13, true),
            (1, 0.5, 7, false),
            (1, 0.5, 16, false),
            (3, 0.0, 16, true),
            (3, 1.0, 8, false),
        ]
    );
}

#[test]
fn a_gp7_strip_is_rewritten_only_for_changed_points() {
    use crate::io::strip_points::{is_bypassed, points_of, with_points};
    let strip = "<ChannelStrip version=\"E56\"><Parameters>0.5</Parameters>\n<Automations>\
        <Automation><Type>DSPParam_12</Type><Linear>false</Linear><Bar>0</Bar>\
        <Position>0</Position><Visible>false</Visible><Value>0.8</Value></Automation>\
        <Automation><Type>DSPParam_12</Type><Linear>true</Linear><Bar>2</Bar>\
        <Position>0.25</Position><Visible>true</Visible><Value>0.755</Value></Automation>\
        <Automation><Type>DSPParam_03</Type><Linear>false</Linear><Bar>5</Bar>\
        <Position>0</Position><Visible>true</Visible><Value>0.1</Value></Automation>\
        </Automations></ChannelStrip>";
    let point = MixPoint {
        position: 0.25,
        target: Volume,
        value: 0.755,
        gradual: true,
    };
    assert_eq!(points_of(strip), [(2, point)]);
    assert_eq!(with_points(strip.to_owned(), &[(2, point)]), strip);
    // A bar inserted before it, and a start that now moves gradually.
    let start = MixPoint {
        position: 0.0,
        value: 0.8,
        ..point
    };
    let moved = with_points(strip.to_owned(), &[(0, start), (3, point)]);
    assert_eq!(points_of(&moved), [(0, start), (3, point)]);
    assert_eq!(moved.matches("DSPParam_03").count(), 1, "{moved}");
    assert!(is_bypassed("DSPParam_12", Volume));
    assert!(!is_bypassed("DSPParam_1", Volume) && !is_bypassed("DSPParam_12", Pan));
}

/// GP3 and GP4 wrote a mix change only when it was empty.
#[test]
fn a_tempo_or_instrument_change_survives_gp3_and_gp4() {
    let change = MixTableChange {
        tempo: item(90, 0, true),
        instrument: item(30, 0, false),
        ..Default::default()
    };
    let song = song(&[(0, 1, 2, change)]);
    for version in [(3, 0, 0), (4, 0, 6)] {
        let bytes = song.write(version, None).expect("written");
        let mut read = Song::default();
        if version.0 == 3 {
            read.read_gp3(&bytes).expect("read");
        } else {
            read.read_gp4(&bytes).expect("read");
        }
        let beat = &read.tracks[0].measures[1].voices[0].beats[2];
        let change = beat.effect.mix_table_change.as_ref();
        let values = change.map(|change| {
            let value = |item: &Option<MixTableItem>| item.as_ref().map(|item| item.value);
            (value(&change.tempo), value(&change.instrument))
        });
        assert_eq!(values, Some((Some(90), Some(30))), "{version:?}");
    }
}
