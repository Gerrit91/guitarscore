//! The modelled guitars in the synth engine: a track given to them is played by the
//! strings instead of the SoundFont, in tune and in time; drums and other tracks stay on
//! the SoundFont; stopping, pausing and seeking silence the strings.
//!
//! The SoundFont here is a looped sine wave, so whatever has overtones comes from the
//! strings.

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
use gscore_audio::{ChainKnobs, SoundBank, SynthEngine};
use gscore_guitar::{BLOCKS, BlockSettings};
use gscore_model::Song;
use gscore_model::testing::{self, TestNote};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, NoteEffect, StringNumber, TrackIndex, VoiceIndex,
};
use gscore_play::{PPQ, Sequence, StringKind, TrackEngine};

const RATE: u32 = 48_000;

/// The chain's knobs at the old unity output, for the calls below.
fn unity(settings: [BlockSettings; BLOCKS]) -> ChainKnobs {
    ChainKnobs {
        settings,
        output_db: 0.0,
    }
}

fn bank() -> SoundBank {
    SoundBank::read(&mut sine_soundfont("Test Sine").as_slice()).unwrap()
}

/// Renders `seconds` of mono from `engine`.
fn render(engine: &mut SynthEngine, seconds: f32) -> Vec<f32> {
    let frames = (seconds * RATE as f32) as usize;
    let mut left = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    engine.render(&mut left, &mut right);
    left.iter()
        .zip(&right)
        .map(|(l, r)| 0.5 * (l + r))
        .collect()
}

fn play(sequence: Sequence, seconds: f32) -> Vec<f32> {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(sequence));
    engine.play();
    render(&mut engine, seconds)
}

/// The power at `frequency` (a windowed DFT bin).
fn power(samples: &[f32], frequency: f32) -> f64 {
    let n = samples.len() as f64;
    let w = std::f64::consts::TAU * f64::from(frequency) / f64::from(RATE);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        re += f64::from(x) * hann * (w * i as f64).cos();
        im += f64::from(x) * hann * (w * i as f64).sin();
    }
    re * re + im * im
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn seconds(samples: &[f32], from: f32, to: f32) -> &[f32] {
    let at = |t: f32| ((t * RATE as f32) as usize).min(samples.len());
    &samples[at(from)..at(to)]
}

/// A whole note A3 (string 3, fret 2) at 120 BPM: two seconds.
fn a3() -> Song {
    testing::song_with_notes(&[(1, &[TestNote::new(3, 2)])]).unwrap()
}

#[test]
fn a_modelled_track_is_played_by_the_strings_not_the_soundfont() {
    let song = a3();
    let plain = Sequence::new(&song, None).unwrap();
    let modelled = plain.clone().with_modelled_guitars();
    assert!(matches!(
        modelled.performance.tracks[0].engine,
        TrackEngine::Modelled(StringKind::Steel)
    ));
    let a = 220.0;
    let sine = play(plain, 1.0);
    let strings = play(modelled, 1.0);
    let window = |out: &[f32]| seconds(out, 0.2, 0.9).to_vec();
    let (sine, strings) = (window(&sine), window(&strings));
    // The sine font has no overtones; the string has a strong second and third harmonic.
    let overtones = |out: &[f32]| (power(out, 2.0 * a) + power(out, 3.0 * a)) / power(out, a);
    assert!(
        overtones(&sine) < 1e-3,
        "the sine font is pure: {}",
        overtones(&sine)
    );
    assert!(
        overtones(&strings) > 1e-2,
        "the string is not: {}",
        overtones(&strings)
    );
    // In tune: the fundamental beats its neighbours a few cents away.
    let near = |cents: f32| power(&strings, a * (cents / 1200.0).exp2());
    assert!(near(0.0) > near(8.0) && near(0.0) > near(-8.0));
    // (0.0097 since the acoustic plucks' high overtones were held back, 2026-12-01: their
    // excess ringing above 3 kHz had made the note louder; the level reference is an A2.)
    assert!(rms(&strings) > 0.008, "loud enough: {}", rms(&strings));
}

#[test]
fn notes_start_on_time_and_a_damped_note_stops() {
    // A quarter rest, then a staccato quarter E2.
    let mut song =
        testing::song_with_notes(&[(4, &[]), (4, &[TestNote::new(6, 0)]), (2, &[])]).unwrap();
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
            NoteEffect::Staccato(true),
        )
        .unwrap();
    let out = play(
        Sequence::new(&song, None).unwrap().with_modelled_guitars(),
        1.6,
    );
    // A quarter at 120 BPM is half a second. (A recorded pluck starts its build-up
    // `PRE_SECONDS` before the note: the pick loading the string.)
    let before = 0.5 - gscore_guitar::PRE_SECONDS - 0.005;
    assert!(
        rms(seconds(&out, 0.0, before)) < 1e-6,
        "silent before the note"
    );
    assert!(rms(seconds(&out, 0.5, 0.6)) > 1e-3, "struck on its beat");
    assert!(
        rms(seconds(&out, 1.3, 1.6)) < 1e-4,
        "staccato: gone soon after"
    );
}

#[test]
fn a_palm_muted_note_rings_past_an_eighth_until_the_next_note() {
    // Two palm-muted quarters on the low E string at 120 BPM: E2, then G2.
    let mut song = testing::song_with_notes(&[
        (4, &[TestNote::new(6, 0)]),
        (4, &[TestNote::new(6, 3)]),
        (2, &[]),
    ])
    .unwrap();
    for beat in 0..2 {
        let at = BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let _ = song
            .set_note_effect(
                at,
                StringNumber::new(6).unwrap(),
                NoteEffect::PalmMute(true),
            )
            .unwrap();
    }
    let out = play(
        Sequence::new(&song, None).unwrap().with_modelled_guitars(),
        1.0,
    );
    let (e2, g2) = (82.41, 98.0);
    // An eighth is a quarter of a second: the E2 still sounds after it, within 30 dB.
    let early = power(seconds(&out, 0.05, 0.2), e2);
    let late = power(seconds(&out, 0.3, 0.48), e2);
    assert!(
        late > early * 1e-3,
        "the palm mute holds: {late:e} against {early:e}"
    );
    // The G2 on the same string ends it.
    let next = seconds(&out, 0.6, 0.9);
    assert!(
        power(next, g2) > 100.0 * power(next, e2),
        "only the new note sounds"
    );
}

#[test]
fn a_steel_track_sounds_through_an_acoustic_cab() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, BodyKind, ChainSpec, body_response};
    // A low A on steel strings through a Cab block playing the built-in Acoustic body,
    // against the same note without it.
    let song = testing::song_with_notes(&[(1, &[TestNote::new(5, 0)])]).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let play = |body: bool| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        if body {
            let mut spec = ChainSpec::default();
            spec.blocks[0] = Some(BlockKind::Impulse(
                body_response(BodyKind::Dreadnought).unwrap(),
            ));
            let settings = [BlockSettings::default(); BLOCKS];
            let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
            assert!(engine.set_chain(0, chain, unity(settings)).is_none());
        }
        engine.load(Arc::clone(&sequence));
        engine.play();
        render(&mut engine, 1.0)
    };
    let (with, without) = (play(true), play(false));
    // The body's scoop around 400 Hz takes the fourth harmonic (440 Hz) well down against
    // the fundamental, which its air resonance lifts.
    let boxy = |out: &[f32]| {
        let part = seconds(out, 0.1, 0.6);
        power(part, 440.0) / power(part, 110.0)
    };
    assert!(
        boxy(&with) < 0.25 * boxy(&without),
        "the body is heard: {} against {}",
        boxy(&with),
        boxy(&without)
    );
}

#[test]
fn a_synced_delay_echoes_on_the_beat_as_played_even_after_a_long_silence() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, DelayKnobs, DelayNote};
    // A staccato eighth at 120 BPM, then rests; a delay synced to a half note echoes it
    // once (no feedback) a half note later.
    let mut song = testing::song_with_notes(&[(8, &[TestNote::new(3, 2)]), (1, &[])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_note_effect(
            at,
            StringNumber::new(3).unwrap(),
            NoteEffect::Staccato(true),
        )
        .unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Delay);
    let mut settings = [BlockSettings::default(); BLOCKS];
    settings[0].delay = DelayKnobs {
        sync: true,
        note: DelayNote::Half,
        feedback: 0.0,
        level: 1.0,
        ..DelayKnobs::default()
    };
    let play = |speed: f32| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
        assert!(engine.set_chain(0, chain, unity(settings)).is_none());
        engine.load(Arc::clone(&sequence));
        engine.set_tempo_scale(speed);
        engine.play();
        render(&mut engine, 2.6)
    };
    // As written: a half note at 120 BPM is a second.
    let normal = play(1.0);
    assert!(rms(seconds(&normal, 0.6, 0.95)) < 1e-4, "silent between");
    assert!(
        rms(seconds(&normal, 1.0, 1.2)) > 1e-3,
        "the echo after a second"
    );
    // At half speed (60 BPM as played) it comes after two seconds, after a silence far
    // longer than a chain's usual tail: the delay keeps its chain running.
    let slow = play(0.5);
    assert!(
        rms(seconds(&slow, 1.2, 1.95)) < 1e-4,
        "still silent at one second"
    );
    assert!(
        rms(seconds(&slow, 2.0, 2.3)) > 1e-3,
        "the echo after two seconds"
    );
}

#[test]
fn drums_and_other_tracks_stay_on_the_soundfont() {
    let song = testing::song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
    let mut sequence = Sequence::new(&song, None).unwrap().with_modelled_guitars();
    // Only the first track is modelled: the second plays the sine.
    let performance = Arc::make_mut(&mut sequence.performance);
    performance.tracks[1].engine = TrackEngine::SoundFont;
    for lane in &mut performance.tracks[1].lanes {
        lane.engine = TrackEngine::SoundFont;
    }
    performance.index_engine_notes();
    let mixed = play(sequence.clone(), 1.0);
    let mut strings_only = sequence.clone();
    let performance = Arc::make_mut(&mut strings_only.performance);
    performance.tracks[1].engine = TrackEngine::Modelled(StringKind::Steel);
    performance.tracks[1].lanes[0].engine = TrackEngine::Modelled(StringKind::Steel);
    performance.index_engine_notes();
    let both_modelled = play(strings_only, 1.0);
    let window = |out: &[f32]| seconds(out, 0.2, 0.9).to_vec();
    let a = 220.0;
    let overtone_share = |out: &[f32]| power(out, 2.0 * a) / power(out, a);
    // With the sine track on the SoundFont, the fundamental is relatively stronger.
    assert!(overtone_share(&window(&mixed)) < overtone_share(&window(&both_modelled)));
    assert!(rms(&window(&mixed)) > 0.01);
}

#[test]
fn stopping_and_seeking_silence_the_strings() {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(
        Sequence::new(&a3(), None).unwrap().with_modelled_guitars(),
    ));
    engine.play();
    let playing = render(&mut engine, 0.5);
    assert!(rms(&playing[12_000..]) > 0.01);
    engine.stop();
    let stopped = render(&mut engine, 0.5);
    assert!(rms(seconds(&stopped, 0.2, 0.5)) < 1e-4, "stopped: silent");
    // Playing from inside the note strikes it there.
    engine.seek(u64::from(PPQ));
    engine.play();
    assert!(rms(&render(&mut engine, 0.3)[4_800..]) > 0.01);
    // So does a seek while it plays; past its end, all is silent.
    engine.seek(2 * u64::from(PPQ));
    assert!(rms(&render(&mut engine, 0.3)[4_800..]) > 0.01);
    // Playing from the start strikes it again.
    engine.stop();
    engine.play();
    assert!(rms(&render(&mut engine, 0.3)[4_800..]) > 0.01);
}

#[test]
fn a_bend_moves_the_string_pitch() {
    let song = testing::song_with_notes(&[(1, &[TestNote::new(3, 2).with_bend(4)])]).unwrap();
    let out = play(
        Sequence::new(&song, None).unwrap().with_modelled_guitars(),
        2.0,
    );
    // Up a whole step within a beat (half a second at 120 BPM), then held.
    let held = seconds(&out, 0.8, 1.8);
    let bent = 220.0 * (200.0_f32 / 1200.0).exp2();
    assert!(
        power(held, bent) > 10.0 * power(held, 220.0),
        "the string is bent up"
    );
}

#[test]
fn a_wav_of_a_modelled_song_is_written() {
    let sequence = Sequence::new(&a3(), None).unwrap().with_modelled_guitars();
    let mut bytes = Vec::new();
    let info = gscore_audio::write_wav(&mut bytes, &sequence, &bank()).unwrap();
    assert!(info.frames > 0);
    let data = &bytes[44..];
    assert!(data.iter().any(|&byte| byte != 0), "not silent");
}

#[test]
fn a_changed_string_model_is_heard_at_once() {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(
        Sequence::new(&a3(), None).unwrap().with_modelled_guitars(),
    ));
    engine.play();
    let before = render(&mut engine, 0.3);
    let silent = gscore_guitar::StringModel {
        level: 0.0,
        ..gscore_audio::default_string_model(StringKind::Steel)
    };
    engine.set_string_model(StringKind::Steel, silent);
    // The steel's body rings out briefly after the strings fall silent, as a real one.
    let after = render(&mut engine, 0.6);
    assert!(rms(&before[4_800..]) > 0.01);
    assert!(
        rms(&after[19_200..]) < 1e-4,
        "the level knob took effect while ringing"
    );
    // Another kind is not touched.
    engine.set_string_model(
        StringKind::Bass,
        gscore_audio::default_string_model(StringKind::Bass),
    );
}

#[test]
fn two_tracks_of_one_kind_keep_their_own_sound_and_chain() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec};
    // Two steel-string tracks playing the same note (a reported bug: two electric
    // tracks shared one sound, so dialing in the second changed the first).
    let song = testing::song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let silent = gscore_guitar::StringModel {
        level: 0.0,
        ..gscore_audio::default_string_model(StringKind::Steel)
    };
    let level = |setup: &dyn Fn(&mut SynthEngine)| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        setup(&mut engine);
        engine.load(Arc::clone(&sequence));
        engine.play();
        rms(seconds(&render(&mut engine, 0.5), 0.1, 0.5))
    };
    let both = level(&|_| {});
    // The second track's own sound is silent: only the first is heard, and a change of the
    // kind's sound (what tracks without their own play) does not undo it.
    let first_only = level(&|engine| {
        engine.set_track_model(1, Some(silent));
        engine.set_string_model(
            StringKind::Steel,
            gscore_audio::default_string_model(StringKind::Steel),
        );
    });
    assert!(
        first_only > 0.3 * both && first_only < 0.8 * both,
        "{first_only} of {both}"
    );
    // Back to its kind's sound: both again.
    let again = level(&|engine| {
        engine.set_track_model(1, Some(silent));
        engine.set_track_model(1, None);
    });
    assert!((again - both).abs() < 0.01 * both, "{again} against {both}");
    // A chain on the first track only (an amp turned all the way down): the second plays
    // on unchanged, dry.
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Amp);
    let mut settings = [BlockSettings::default(); BLOCKS];
    settings[0].amp.level_db = -24.0;
    let first_quiet = level(&|engine| {
        let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
        assert!(engine.set_chain(0, chain, unity(settings)).is_none());
    });
    assert!(
        first_quiet < 0.9 * both && first_quiet > 0.3 * both,
        "{first_quiet} of {both}"
    );
}

#[test]
fn a_beat_excerpt_plays_with_its_tracks_tone() {
    // A beat of the second track heard alone (a palette click) is the excerpt's only
    // track, yet it keeps the second track's tone, not the first one's.
    let song = testing::song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(1),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let excerpt = Arc::new(
        Sequence::beat_excerpt(&song, at)
            .unwrap()
            .unwrap()
            .with_modelled_guitars(),
    );
    let silent = gscore_guitar::StringModel {
        level: 0.0,
        ..gscore_audio::default_string_model(StringKind::Steel)
    };
    let level = |silenced: usize| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        engine.set_track_model(silenced, Some(silent));
        engine.load(Arc::clone(&excerpt));
        engine.play();
        // From 0.2 s: a silent string's pick still sounds (a recorded pluck's direct part
        // is not the string's), and a take slowed down lasts past 0.1 s.
        rms(seconds(&render(&mut engine, 0.5), 0.2, 0.5))
    };
    assert!(level(0) > 0.01, "the first track's tone does not apply");
    assert!(level(1) < 1e-4, "the second track's does");
}

#[test]
fn the_reverb_bus_carries_the_tracks_send() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, ReverbKnobs};
    // A staccato quarter whose track sends a lot into the reverb (the mixer's knob);
    // the strings alone are silent soon after.
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 2)]), (2, &[])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_note_effect(
            at,
            StringNumber::new(3).unwrap(),
            NoteEffect::Staccato(true),
        )
        .unwrap();
    let _ = song.set_track_reverb(TrackIndex::new(0), 120).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Reverb);
    let mut settings = [BlockSettings::default(); BLOCKS];
    settings[0].reverb = ReverbKnobs {
        size: 0.8,
        damping: 0.3,
        mix: 1.0,
        ..ReverbKnobs::default()
    };
    // `None`: no bus; otherwise its level and mute (the track's send comes from the song).
    let tail = |bus: Option<(u8, bool)>| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        if let Some((level, muted)) = bus {
            let chain = spec.prepare(RATE).instance(&settings, 0.0);
            engine.set_reverb_bus(Some(Box::new(chain)));
            engine.set_reverb_bus_settings(unity(settings), level, muted);
        }
        engine.load(Arc::clone(&sequence));
        engine.play();
        let out = render(&mut engine, 1.4);
        rms(seconds(&out, 0.9, 1.4))
    };
    let (dry, wet, quieter, muted) = (
        tail(None),
        tail(Some((127, false))),
        tail(Some((64, false))),
        tail(Some((127, true))),
    );
    assert!(dry < 1e-4, "the strings alone are silent: {dry}");
    assert!(wet > 10.0 * dry.max(1e-6), "the bus rings on: {wet}");
    assert!(quieter < 0.7 * wet, "the level scales it: {quieter} {wet}");
    assert!(muted < 1e-4, "muted: nothing comes back: {muted}");
}

#[test]
fn a_room_chain_rings_on_after_a_damped_note() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, ImpulseResponse};
    // A staccato quarter: the strings alone are silent soon after.
    let mut song = testing::song_with_notes(&[(4, &[TestNote::new(3, 2)]), (2, &[])]).unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_note_effect(
            at,
            StringNumber::new(3).unwrap(),
            NoteEffect::Staccato(true),
        )
        .unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    // `None`: no chain; `Some(length)`: the room at that length against the recording's.
    let tail = |chain: Option<f32>| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        if let Some(length) = chain {
            // A two-second room that decays slowly.
            let room: Vec<f32> = (0..96_000)
                .map(|i| ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * (-(i as f32) / 30_000.0).exp())
                .collect();
            let mut spec = ChainSpec::default();
            spec.blocks[1] = Some(BlockKind::room(
                Arc::new(ImpulseResponse::from_samples(&room, RATE).unwrap()),
                length,
            ));
            let mut settings = [BlockSettings::default(); BLOCKS];
            settings[1].room.mix = 0.6;
            let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
            assert!(chain.is_some());
            assert!(engine.set_chain(0, chain, unity(settings)).is_none());
        }
        engine.load(Arc::clone(&sequence));
        engine.play();
        let out = render(&mut engine, 1.4);
        rms(seconds(&out, 1.0, 1.4))
    };
    let (dry, wet, longer) = (tail(None), tail(Some(1.0)), tail(Some(4.0)));
    assert!(dry < 1e-4, "the strings alone are silent: {dry}");
    assert!(wet > 10.0 * dry.max(1e-6), "the room rings on: {wet}");
    assert!(
        longer > wet,
        "four times the length still rings on where the recording is gone: {longer} against \
         {wet}"
    );
}

#[test]
#[ignore = "timing, run in release: cargo test --release -p gscore-audio --test test_guitars -- --ignored"]
fn a_long_tail_after_stop_costs_what_playing_does() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, ReverbKnobs};
    let mut song = a3();
    let _ = song.set_track_reverb(TrackIndex::new(0), 120).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Reverb);
    let mut settings = [BlockSettings::default(); BLOCKS];
    settings[0].reverb = ReverbKnobs {
        size: 1.0,
        decay: 20.0,
        mix: 0.5,
        ..ReverbKnobs::default()
    };
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
    let _ = engine.set_chain(0, chain, unity(settings));
    let bus = spec.prepare(RATE).instance(&settings, 0.0);
    engine.set_reverb_bus(Some(Box::new(bus)));
    engine.set_reverb_bus_settings(unity(settings), 127, false);
    engine.load(Arc::clone(&sequence));
    engine.play();
    let mut left = vec![0.0_f32; 512];
    let mut right = vec![0.0_f32; 512];
    let seconds_of = |engine: &mut SynthEngine, left: &mut [f32], right: &mut [f32]| {
        let start = std::time::Instant::now();
        for _ in 0..(RATE as usize / 512) {
            engine.render(left, right);
        }
        start.elapsed().as_secs_f32() * 100.0
    };
    for second in 0..2 {
        println!(
            "playing {second}: {:.2} %",
            seconds_of(&mut engine, &mut left, &mut right)
        );
    }
    engine.stop();
    for second in 0..30 {
        println!(
            "stopped {second}: {:.2} %",
            seconds_of(&mut engine, &mut left, &mut right)
        );
    }
}

#[test]
fn a_live_note_plays_on_the_track_string_while_stopped() {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(
        Sequence::new(&a3(), None).unwrap().with_modelled_guitars(),
    ));
    // Loaded but stopped: silent until a monitored note comes in.
    assert!(rms(&render(&mut engine, 0.2)) < 1e-4);
    let note = |velocity| gscore_play::LiveNote {
        track: 0,
        channel: gscore_play::Channel::new(0).unwrap(),
        string: 3,
        key: 57,
        velocity,
    };
    engine.live_note(note(100));
    let heard = render(&mut engine, 0.6);
    let window = seconds(&heard, 0.1, 0.6);
    assert!(rms(window) > 0.01, "the live note sounds: {}", rms(window));
    // It is the string, in tune: A3, with overtones the sine font lacks.
    let a = 220.0;
    assert!(power(window, a) > power(window, a * (10.0_f32 / 1200.0).exp2()));
    assert!((power(window, 2.0 * a) + power(window, 3.0 * a)) / power(window, a) > 1e-2);
    // Letting go ends it.
    engine.live_note(note(0));
    let released = render(&mut engine, 1.0);
    assert!(rms(seconds(&released, 0.7, 1.0)) < rms(window) * 0.1);
}

#[test]
fn a_live_note_on_a_soundfont_track_is_a_note_on_its_channel() {
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(Sequence::new(&a3(), None).unwrap()));
    let channel = gscore_play::Channel::new(5).unwrap();
    engine.live_note(gscore_play::LiveNote {
        track: 0,
        channel,
        string: 3,
        key: 69,
        velocity: 100,
    });
    let heard = render(&mut engine, 0.4);
    assert!(rms(seconds(&heard, 0.1, 0.4)) > 1e-3);
    // An A4 sine: the pure tone of the font.
    let window = seconds(&heard, 0.1, 0.4);
    assert!(power(window, 440.0) > 100.0 * power(window, 880.0));
}

#[test]
fn a_strum_through_the_miked_body_brings_its_air() {
    use gscore_guitar::{BlockKind, ChainSpec, ImpulseResponse, measured_body_response};
    use gscore_model::{BeatEffect, Stroke, StrokeDirection};
    // An open E chord strummed down on steel strings, through a Cab block on the measured
    // acoustic body ("Miked acoustic"): the stroke brings what a microphone hears through
    // the air. The same body as a loaded file that differs in one sample plays no air.
    let mut song = testing::song_with_notes(&[(
        1,
        &[
            TestNote::new(6, 0),
            TestNote::new(5, 2),
            TestNote::new(4, 2),
            TestNote::new(3, 1),
            TestNote::new(2, 0),
            TestNote::new(1, 0),
        ],
    )])
    .unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = song
        .set_beat_effect(
            at,
            BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Down))),
        )
        .unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let measured = measured_body_response();
    let mut samples = measured.channel(0).unwrap().to_vec();
    if let Some(last) = samples.last_mut() {
        *last += 1e-6;
    }
    let lookalike = Arc::new(ImpulseResponse::from_samples(&samples, 48_000).unwrap());
    let play = |response: Arc<ImpulseResponse>| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(BlockKind::Impulse(response));
        let settings = [BlockSettings::default(); BLOCKS];
        let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
        assert_eq!(
            chain.as_ref().map(|chain| chain.hears_air()),
            Some(Arc::ptr_eq(&spec_response(&spec), &measured))
        );
        assert!(engine.set_chain(0, chain, unity(settings)).is_none());
        engine.load(Arc::clone(&sequence));
        engine.play();
        render(&mut engine, 0.6)
    };
    let (with, without) = (play(Arc::clone(&measured)), play(lookalike));
    // The air is all above 1.5 kHz: there it is about as loud as the strum's own top,
    // below it nothing.
    let band = |out: &[f32], low: f32, high: f32| -> f64 {
        let part = seconds(out, 0.0, 0.3);
        let mut f = low;
        let mut sum = 0.0;
        while f < high {
            sum += power(part, f);
            f += 50.0;
        }
        sum
    };
    let air: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
    let db =
        |low: f32, high: f32| 10.0 * (band(&air, low, high) / band(&without, low, high)).log10();
    assert!(
        db(5_000.0, 10_000.0) > -10.0,
        "the air: {:.1} dB",
        db(5_000.0, 10_000.0)
    );
    assert!(
        db(100.0, 800.0) < -40.0,
        "no air low down: {:.1} dB",
        db(100.0, 800.0)
    );
}

#[test]
fn repeated_four_note_chords_do_not_click() {
    use gscore_guitar::{BlockKind, ChainSpec, ImpulseResponse, measured_body_response};
    // The riff's voicing: A10, D9, G0 and B12 struck together four times with no brush
    // stroke written. Only a written brush brings stroke air; before 2026-12-02 these
    // four-note chords were taken for strums, and their air clicked through the measured
    // acoustic body. The lookalike body with one sample changed would play no air, as in
    // `a_strum_through_the_miked_body_brings_its_air`.
    let chord = [
        TestNote::new(5, 10),
        TestNote::new(4, 9),
        TestNote::new(3, 0),
        TestNote::new(2, 12),
    ];
    let song =
        testing::song_with_notes(&[(4, &chord), (8, &chord), (8, &chord), (8, &chord), (2, &[])])
            .unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap().with_modelled_guitars());
    let measured = measured_body_response();
    let mut samples = measured.channel(0).unwrap().to_vec();
    if let Some(last) = samples.last_mut() {
        *last += 1e-6;
    }
    let lookalike = Arc::new(ImpulseResponse::from_samples(&samples, RATE).unwrap());
    let play = |response: Arc<ImpulseResponse>| {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        let mut spec = ChainSpec::default();
        spec.blocks[0] = Some(BlockKind::Impulse(response));
        let settings = [BlockSettings::default(); BLOCKS];
        let chain = gscore_audio::prepare_chain(&spec, &unity(settings), RATE);
        assert!(engine.set_chain(0, chain, unity(settings)).is_none());
        engine.load(Arc::clone(&sequence));
        engine.play();
        render(&mut engine, 1.6)
    };
    let jump = |out: &[f32]| {
        out.windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0_f32, f32::max)
    };
    let with_air = play(Arc::clone(&measured));
    let without_air = play(lookalike);
    let (with_jump, without_jump) = (jump(&with_air), jump(&without_air));
    assert!(
        with_jump < 0.05 && without_jump < 0.05,
        "largest jump: air {with_jump}, no air {without_jump}"
    );
}

/// The response a spec's first block plays.
fn spec_response(spec: &gscore_guitar::ChainSpec) -> Arc<gscore_guitar::ImpulseResponse> {
    match &spec.blocks[0] {
        Some(gscore_guitar::BlockKind::Impulse(response)) => Arc::clone(response),
        _ => panic!("an impulse block"),
    }
}

#[test]
fn a_note_held_at_a_pause_is_struck_again_on_resume() {
    // A half note on the third string, second fret (A3, 220 Hz), then a rest: one second.
    let song = testing::song_with_notes(&[(2, &[TestNote::new(3, 2)]), (2, &[])]).unwrap();
    for sequence in [
        Sequence::new(&song, None).unwrap(),
        Sequence::new(&song, None).unwrap().with_modelled_guitars(),
    ] {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        engine.load(Arc::new(sequence));
        engine.play();
        let _ = render(&mut engine, 0.4);
        engine.pause();
        let _ = render(&mut engine, 2.0);
        let silent = power(&render(&mut engine, 0.3), 220.0);
        engine.play();
        let resumed = power(&render(&mut engine, 0.3), 220.0);
        assert!(
            resumed > 1_000.0 * silent.max(1e-6),
            "{resumed} vs {silent}"
        );
        // It ends where it would have: a second into the song, not a second after resuming.
        let _ = render(&mut engine, 0.8);
        let after = power(&render(&mut engine, 0.3), 220.0);
        assert!(after < 0.05 * resumed, "{after} vs {resumed}");

        // After a seek while paused, what is written over that place is struck.
        engine.stop();
        engine.play();
        let _ = render(&mut engine, 0.4);
        engine.pause();
        engine.seek(u64::from(PPQ));
        let _ = render(&mut engine, 2.0);
        engine.play();
        let sought = power(&render(&mut engine, 0.3), 220.0);
        assert!(sought > 0.1 * resumed, "{sought} vs {resumed}");
        // In the rest nothing is.
        engine.pause();
        engine.seek(u64::from(PPQ) * 5 / 2);
        let _ = render(&mut engine, 2.0);
        engine.play();
        let rest = power(&render(&mut engine, 0.3), 220.0);
        assert!(rest < 0.01 * resumed, "{rest} vs {resumed}");
    }
}

/// A loop that starts inside a held note strikes it in every pass, on the strings and on the
/// SoundFont.
#[test]
fn a_loop_inside_a_held_note_strikes_it_in_every_pass() {
    // A half note (A3) then a rest; the loop is the note's second quarter and the rest.
    let song = testing::song_with_notes(&[(2, &[TestNote::new(3, 2)]), (2, &[])]).unwrap();
    for sequence in [
        Sequence::new(&song, None).unwrap(),
        Sequence::new(&song, None).unwrap().with_modelled_guitars(),
    ] {
        let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
        engine.load(Arc::new(sequence));
        let quarter = u64::from(PPQ);
        engine.set_loop(Some((quarter, 4 * quarter)));
        engine.seek(quarter);
        engine.play();
        // Half a second of note, a second of rest.
        let mut passes = Vec::new();
        for _ in 0..3 {
            let note = power(&render(&mut engine, 0.4), 220.0);
            let _ = render(&mut engine, 0.7);
            let rest = power(&render(&mut engine, 0.4), 220.0);
            assert!(rest < 0.01 * note, "{rest} vs {note}");
            passes.push(note);
        }
        assert!(engine.loop_passes() >= 2);
        for pass in &passes {
            assert!(
                *pass > 0.5 * passes[0] && *pass < 2.0 * passes[0],
                "{passes:?}"
            );
        }
    }
}

#[test]
fn a_hammered_note_held_at_a_pause_gets_a_stroke_of_its_own() {
    let mut sequence = Sequence::new(
        &testing::song_with_notes(&[(2, &[TestNote::new(3, 2)]), (2, &[])]).unwrap(),
        None,
    )
    .unwrap()
    .with_modelled_guitars();
    Arc::make_mut(&mut sequence.performance).notes[0].attack = gscore_play::Attack::Legato;
    let mut engine = SynthEngine::new(&bank(), RATE).unwrap();
    engine.load(Arc::new(sequence));
    engine.play();
    let _ = render(&mut engine, 0.4);
    engine.pause();
    let _ = render(&mut engine, 2.0);
    let silent = power(&render(&mut engine, 0.3), 220.0);
    engine.play();
    let resumed = power(&render(&mut engine, 0.3), 220.0);
    assert!(
        resumed > 1_000.0 * silent.max(1e-6),
        "{resumed} vs {silent}"
    );
}
