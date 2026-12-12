//! Recorded plucks in playback: a picked note on an electric or a bass whose strings pluck
//! with recorded plucks starts its pluck before the note (the pick loading the string), on
//! time otherwise; strings set to the computed strike start on the note. An electric's palm
//! mutes take its recorded palm mutes, an acoustic's palm mutes and dead notes recorded
//! plucks too.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::sync::Arc;

use gscore_audio::testing::sine_soundfont;
use gscore_audio::{SoundBank, SynthEngine};
use gscore_guitar::PluckStyle;
use gscore_model::testing::{self, TestNote};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, NoteEffect, Song, StringNumber, TrackIndex, VoiceIndex,
};
use gscore_play::{Sequence, StringKind};

const RATE: u32 = 48_000;

/// A quarter rest, then a quarter E2 on the low string, at 120 BPM: the note is at 0.5 s.
fn song(palm_muted: bool) -> Song {
    let mut song =
        testing::song_with_notes(&[(4, &[]), (4, &[TestNote::new(6, 0)]), (2, &[])]).unwrap();
    if palm_muted {
        let at = BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(1),
        };
        let _ = song
            .set_note_effect(
                at,
                StringNumber::new(6).unwrap(),
                NoteEffect::PalmMute(true),
            )
            .unwrap();
    }
    song
}

/// A quarter rest, then a muted strum at 0.5 s: every string a dead note (open strings in
/// the tab, as a strum's "x" chord is written).
fn dead_strum() -> Song {
    let notes: Vec<TestNote> = (1..=6).map(|string| TestNote::new(string, 0)).collect();
    let mut song = testing::song_with_notes(&[(4, &[]), (4, &notes), (2, &[])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(1),
    };
    for string in 1..=6 {
        let _ = song
            .set_note_dead(at, StringNumber::new(string).unwrap(), true)
            .unwrap();
    }
    song
}

/// `song` played by strings of `kind` plucking in `style`, mono.
fn play(song: &Song, kind: StringKind, style: PluckStyle) -> Vec<f32> {
    let bank = SoundBank::read(&mut sine_soundfont("Test Sine").as_slice()).unwrap();
    let mut engine = SynthEngine::new(&bank, RATE).unwrap();
    engine.set_string_model(
        kind,
        gscore_guitar::StringModel {
            pluck: style,
            ..gscore_audio::default_string_model(kind)
        },
    );
    engine.load(Arc::new(
        Sequence::new(song, None)
            .unwrap()
            .with_modelled_guitars_where(|_| Some(kind)),
    ));
    engine.play();
    let frames = RATE as usize;
    let (mut left, mut right) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    engine.render(&mut left, &mut right);
    left.iter()
        .zip(&right)
        .map(|(l, r)| 0.5 * (l + r))
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn seconds(samples: &[f32], from: f32, to: f32) -> &[f32] {
    &samples[(from * RATE as f32) as usize..(to * RATE as f32) as usize]
}

#[test]
fn a_recorded_pluck_starts_before_its_note() {
    for (kind, style) in [
        (StringKind::Electric, PluckStyle::Pick),
        (StringKind::Bass, PluckStyle::Finger),
        (StringKind::Bass, PluckStyle::Pick),
    ] {
        let out = play(&song(false), kind, style);
        assert!(
            rms(seconds(&out, 0.0, 0.44)) < 1e-6,
            "{kind:?} {style:?}: silent until shortly before the note"
        );
        assert!(
            rms(seconds(&out, 0.462, 0.5)) > 1e-6,
            "{kind:?} {style:?}: the pick loads the string before the note"
        );
        let before = rms(seconds(&out, 0.462, 0.5));
        let note = rms(seconds(&out, 0.5, 0.6));
        // A finger pulls the string aside for a while before letting go (the pickup hears
        // it, the DI shows it): the build-up is quieter than the note, not silent.
        assert!(
            note > 2.0 * before && note > 1e-3,
            "{kind:?} {style:?}: the note itself is on its beat ({note} against {before})"
        );
    }
}

#[test]
fn the_computed_strike_starts_on_the_note() {
    let out = play(&song(false), StringKind::Electric, PluckStyle::Computed);
    assert!(
        rms(seconds(&out, 0.0, 0.499)) < 1e-6,
        "silent before the note"
    );
    assert!(rms(seconds(&out, 0.5, 0.6)) > 1e-3, "struck on its beat");
}

#[test]
fn an_electric_palm_mute_plays_its_recorded_chug_on_its_beat() {
    let out = play(&song(true), StringKind::Electric, PluckStyle::Pick);
    let before = rms(seconds(&out, 0.462, 0.5));
    let chug = rms(seconds(&out, 0.5, 0.7));
    assert!(
        rms(seconds(&out, 0.0, 0.44)) < 1e-6 && chug > 2.0 * before && chug > 1e-3,
        "the build-up before the beat ({before}), the chug on it ({chug})"
    );
    // The computed palm mute was 7-11 dB weaker than the recorded ones on the low E, heard
    // as "pathetic" under high gain (2026-12-10).
    let computed = play(&song(true), StringKind::Electric, PluckStyle::Computed);
    let computed = rms(seconds(&computed, 0.5, 0.7));
    assert!(
        chug > 2.0 * computed,
        "the recorded chug {chug} against the computed {computed}"
    );
}

#[test]
fn an_acoustic_palm_mute_uses_a_recorded_pluck_without_a_spike() {
    let out = play(&song(true), StringKind::Steel, PluckStyle::Pick);
    let build_up = rms(seconds(&out, 0.462, 0.5));
    let note = seconds(&out, 0.5, 0.65);
    let peak = note.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let jump = note
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0_f32, f32::max);
    // A riff with palm-muted low E eighths (2026-12-02): the computed steel strike hit the limiter
    // and clicked on every palm-muted low E. A recorded pluck has a build-up before the
    // note and no near-full-scale one-sample jump.
    assert!(
        build_up > 1e-6 && peak < 0.5 && jump < 0.25,
        "recorded build-up {build_up}, peak {peak}, largest jump {jump}"
    );
}

#[test]
fn an_acoustic_muted_strum_uses_recorded_plucks_without_a_spike() {
    let out = play(&dead_strum(), StringKind::Steel, PluckStyle::Pick);
    let build_up = rms(seconds(&out, 0.462, 0.5));
    let note = seconds(&out, 0.5, 0.65);
    let peak = note.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let jump = note
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0_f32, f32::max);
    // The computed steel strike made every dead note a one-sample spike (0.25 on a single
    // string, against 0.03 for a recorded note); a muted strum stacked six of them. The
    // recorded plucks with the dead note's damping are a knock, no click.
    assert!(
        build_up > 1e-6 && peak < 0.3 && jump < 0.1,
        "recorded build-up {build_up}, peak {peak}, largest jump {jump}"
    );
    // A knock, gone soon: the hand stops the strings.
    assert!(
        rms(seconds(&out, 0.6, 0.7)) < 0.1 * rms(seconds(&out, 0.5, 0.52)),
        "the dead strings stop at once"
    );
}
