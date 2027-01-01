//! Playing a song the way a person does: moving about, changing the speed, pausing, turning
//! the metronome on. Every test song, with a second sound, a fermata, bends and a repeat put
//! in (`gscore-edit`), is built (`gscore-play`) and walked through by the scheduler all
//! players use. What is sent must be what playing straight through sends.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use gscore_audio::{SoundBank, SynthEngine};
use gscore_edit::TabEditor;
use gscore_model::{Song, TrackIndex};
use gscore_play::{Click, Held, MidiEvent, Scheduler, Sequence, TimedEvent};

/// Changes that make a song hard to play from the middle. Those a song has no place for
/// are left out.
const EDITS: &[&str] = &[
    "add_track_sound track=1 name=Second program=30",
    "set_sound_switch track=1 measure=2 position=500 sound=2",
    "set_sound_switch track=1 measure=4 position=0 sound=1",
    "set_fermata measure=2 fermata=long",
    "set_repeat measure=1 start=true end=0 endings=0",
    "set_repeat measure=3 start=false end=2 endings=0",
    "set_measure_tempo measure=3 tempo=77",
    "set_note_effect track=1 measure=1 beat=1 string=3 effect=bend value=up:0:4",
];

/// Runs `line`; whether the song took it.
fn run(editor: &mut TabEditor, line: &str) -> bool {
    let command = gscore_edit::parse_line(line).unwrap().unwrap();
    editor.execute_command(command).is_ok()
}

/// The test songs, by name, as they are and with [`EDITS`].
fn songs() -> Vec<(String, Song)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let extension = path.extension().and_then(|extension| extension.to_str());
            matches!(extension, Some("gp" | "gp5"))
        })
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    let mut songs = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let song = gscore_session::open(&path).unwrap().song;
        let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
        // Short songs get empty bars before their music.
        let bars = vec!["insert_measure measure=1"; 4_usize.saturating_sub(song.measure_count())];
        let mut taken = 0;
        for line in bars.iter().chain(EDITS) {
            taken += usize::from(run(&mut editor, line));
        }
        assert!(
            taken + 1 >= bars.len() + EDITS.len(),
            "{name}: {taken} edits taken"
        );
        songs.push((format!("{name}, edited"), editor.song().clone()));
        songs.push((name, song));
    }
    songs
}

/// What a channel's notes sound like: every setting sent to it, by kind.
type Channels = BTreeMap<(u8, u8), u16>;

/// Takes `event` into `channels`; whether it is a note-on.
fn take(channels: &mut Channels, event: MidiEvent) -> Option<u8> {
    match event {
        MidiEvent::ProgramChange { channel, program } => {
            channels.insert((channel.get(), 128), u16::from(program));
        }
        MidiEvent::Control {
            channel,
            controller,
            value,
        } => {
            channels.insert((channel.get(), controller), u16::from(value));
        }
        MidiEvent::PitchBend { channel, value } => {
            channels.insert((channel.get(), 129), value);
        }
        MidiEvent::NoteOn { channel, .. } => return Some(channel.get()),
        MidiEvent::NoteOff { .. } => {}
    }
    None
}

/// Each note-on of `events` with how its channel is set up when it comes, starting from
/// `channels`.
fn heard<'a>(
    mut channels: Channels,
    events: impl IntoIterator<Item = &'a TimedEvent>,
) -> Vec<(TimedEvent, Vec<(u8, u16)>)> {
    let mut notes = Vec::new();
    for timed in events {
        if let Some(channel) = take(&mut channels, timed.event) {
            let sound = channels.range((channel, 0)..=(channel, 255));
            notes.push((
                *timed,
                sound.map(|(&(_, kind), &value)| (kind, value)).collect(),
            ));
        }
    }
    notes
}

#[test]
fn playing_from_any_bar_sounds_as_playing_through_it() {
    for (name, song) in songs() {
        let sequence = Arc::new(Sequence::new(&song, None).unwrap());
        let whole = heard(Channels::new(), &sequence.events);
        for bar in &sequence.measures {
            for start in [bar.start, (bar.start + bar.end) / 2] {
                let mut scheduler = Scheduler::new(Arc::clone(&sequence));
                // As after playing something else: every channel is at rest.
                let mut channels = Channels::new();
                for timed in scheduler.seek(start, 5_000_000) {
                    let _ = take(&mut channels, timed.event);
                }
                let sent = scheduler.advance(u64::MAX / 2).to_vec();
                let from = whole.iter().filter(|(timed, _)| timed.tick >= start);
                let here = heard(channels, &sent);
                assert_eq!(here.len(), from.clone().count(), "{name}, from {start}");
                for (here, there) in here.iter().zip(from) {
                    assert_eq!(here, there, "{name}, from {start}");
                }
            }
        }
    }
}

#[test]
fn every_note_is_sent_once_whatever_is_changed_on_the_way() {
    for (name, song) in songs() {
        let plain = Arc::new(Sequence::new(&song, None).unwrap());
        let clicks = Arc::new(Sequence::with_metronome(&song, None, true).unwrap());
        let mut scheduler = Scheduler::new(Arc::clone(&plain));
        let mut sent: Vec<TimedEvent> = Vec::new();
        let mut now = 0;
        let mut step = 0_u64;
        while !scheduler.finished() {
            // Uneven steps, so that some end exactly on a beat.
            now += [250_000, 11_000, 500_000, 93_000][usize::try_from(step % 4).unwrap()];
            sent.extend(scheduler.advance(now));
            match step % 7 {
                1 => scheduler.set_tempo_scale(0.5, now),
                2 => drop(scheduler.replace(Arc::clone(&clicks), now)),
                4 => {
                    now += 3_000_000;
                    scheduler.resume(now);
                }
                5 => scheduler.set_tempo_scale(1.0, now),
                6 => drop(scheduler.replace(Arc::clone(&plain), now)),
                _ => {}
            }
            step += 1;
        }
        let tracks = plain.tracks.len();
        sent.retain(|timed| timed.track < tracks);
        assert_eq!(sent.len(), plain.events.len(), "{name}");
        assert!(sent == plain.events, "{name}");
    }
}

/// `song` for the synthesizer, its guitars and basses played by the modelled strings.
fn modelled(song: &Song, click: Option<Click>) -> Arc<Sequence> {
    let sequence = Sequence::with_click(song, None, click).unwrap();
    Arc::new(sequence.with_modelled_guitars())
}

/// Beginning at any bar, and in the middle of any, the notes written over the place are
/// struck, each on a channel set up as it is when playback comes there from the start.
#[test]
fn notes_written_over_the_place_playback_begins_are_struck_as_they_sound_there() {
    let mut all = 0;
    for (name, song) in songs() {
        let sequence = Arc::new(Sequence::new(&song, None).unwrap());
        let performance = &sequence.performance;
        let middles = sequence
            .measures
            .iter()
            .map(|bar| (bar.start + bar.end) / 2);
        let starts = sequence.measures.iter().map(|bar| bar.start);
        for start in starts.chain(middles) {
            let mut straight = Channels::new();
            for timed in sequence.events.iter().filter(|timed| timed.tick < start) {
                let _ = take(&mut straight, timed.event);
            }
            let mut scheduler = Scheduler::new(Arc::clone(&sequence));
            let mut sent = scheduler.seek(start, 0);
            scheduler.restrike(Held::WRITTEN, |timed| sent.push(*timed));
            let struck = heard(Channels::new(), &sent);
            for (timed, channel) in &struck {
                let MidiEvent::NoteOn { channel: own, .. } = timed.event else {
                    panic!("a note");
                };
                for &(kind, value) in channel {
                    let there = straight.get(&(own.get(), kind));
                    assert_eq!(there, Some(&value), "{name}, {start}: {timed:?}, {kind}");
                }
                for (&(_, kind), _) in straight.iter().filter(|((c, _), _)| *c == own.get()) {
                    let set = channel.iter().any(|(k, _)| *k == kind);
                    assert!(set, "{name}, {start}: {timed:?} without {kind}");
                }
            }
            let written = performance
                .notes
                .iter()
                .filter(|note| !performance.tracks[note.track].sound.percussion)
                .filter(|note| note.struck_at(start, Held::WRITTEN));
            // A palm mute is over early on the SoundFont; the strings play its length.
            let written: Vec<_> = written.copied().collect();
            let (muted, whole): (Vec<_>, Vec<_>) =
                written.into_iter().partition(|note| note.palm_mute);
            assert!(
                (whole.len()..=whole.len() + muted.len()).contains(&struck.len()),
                "{name}, {start}: {} struck, {} written",
                struck.len(),
                whole.len()
            );
            all += struck.len();
        }
    }
    assert!(all > 50, "{all} notes struck in all songs");
}

/// Some seconds of `song` from its first note after two bars, with `change` called now and
/// then.
fn rendered(
    bank: &SoundBank,
    song: &Song,
    mut change: impl FnMut(&mut SynthEngine, usize),
) -> Vec<f32> {
    let mut engine = SynthEngine::new(bank, 22_050).unwrap();
    let sequence = modelled(song, None);
    let third = sequence.measures.get(2).map_or(0, |bar| bar.start);
    let mut notes = sequence.events.iter().filter(|timed| timed.event.is_note());
    let start = notes.find(|timed| timed.tick >= third).unwrap().tick;
    let _ = engine.load(sequence);
    engine.seek(start);
    engine.play();
    let mut samples = Vec::new();
    for step in 0..24 {
        let mut left = vec![0.0; 64 * 75];
        let mut right = left.clone();
        engine.render(&mut left, &mut right);
        samples.extend(left);
        samples.extend(right);
        change(&mut engine, step);
    }
    samples
}

#[test]
fn a_song_swapped_in_while_it_plays_is_not_heard() {
    let bank = SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    for (name, song) in songs() {
        let whole = rendered(&bank, &song, |_, _| {});
        assert!(whole.iter().any(|sample| sample.abs() > 0.01), "{name}");
        let again = rendered(&bank, &song, |engine, _| {
            engine.replace(modelled(&song, None));
        });
        assert!(whole == again, "{name}: the same song");
        let silent = Click {
            volume: 0.0,
            ..Click::default()
        };
        let clicked = rendered(&bank, &song, |engine, step| {
            engine.replace(modelled(&song, (step % 2 == 0).then_some(silent)));
        });
        assert!(whole == clicked, "{name}: a silent metronome");
    }
}

/// A bar of quarter notes for an acoustic guitar (recorded plucks), at 120 beats a
/// minute.
fn quarters() -> Song {
    let note = [gscore_model::testing::TestNote::new(3, 2)];
    let beats: Vec<(u16, &[_])> = (0..4).map(|_| (4, &note[..])).collect();
    let song = gscore_model::testing::song_with_notes(&beats).unwrap();
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    assert!(run(&mut editor, "set_track_program track=1 program=25"));
    assert!(run(&mut editor, "set_tempo tempo=120"));
    editor.song().clone()
}

/// `seconds` of `engine`, one side.
fn listen(engine: &mut SynthEngine, seconds: f32) -> Vec<f32> {
    let frames = (seconds * engine.sample_rate() as f32) as usize;
    let mut left = vec![0.0; frames];
    let mut right = left.clone();
    engine.render(&mut left, &mut right);
    left
}

/// When notes begin in `samples`, in milliseconds: 2 ms far louder than the 40 before.
fn attacks(samples: &[f32], rate: u32) -> Vec<f32> {
    let window = usize::try_from(rate / 500).unwrap();
    let peak = |part: &[f32]| part.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    let peaks: Vec<f32> = samples.chunks(window).map(peak).collect();
    let mut found: Vec<usize> = Vec::new();
    for at in 1..peaks.len() {
        let before = &peaks[at.saturating_sub(20)..at];
        let quiet = before.iter().copied().fold(0.0, f32::max);
        let fresh = found.last().is_none_or(|&last| at > last + 50);
        if fresh && peaks[at] > 0.01 && peaks[at] > quiet * 1.6 {
            found.push(at);
        }
    }
    found.iter().map(|&at| at as f32 * 2.0).collect()
}

/// A guitarist hears a loop as the riff written out again and again: no pass is late or
/// short, whatever the speed. The recorded plucks begin 40 ms before their notes, so the
/// strings must look past the loop's end, and as far ahead as the speed asks for.
#[test]
fn a_loop_starts_over_on_the_beat_at_any_speed() {
    let bank = SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let song = quarters();
    // From the second quarter to the end of the fourth.
    let looped = (960, 4 * 960);
    for speed in [1.0, 0.5, 1.5] {
        let mut engine = SynthEngine::new(&bank, 48_000).unwrap();
        let _ = engine.load(modelled(&song, None));
        engine.set_tempo_scale(speed);
        engine.set_loop(Some(looped));
        engine.play();
        let quarter = 500.0 / speed;
        let heard = attacks(&listen(&mut engine, 10.8 * quarter / 1000.0), 48_000);
        assert_eq!(engine.loop_passes(), 3, "at {speed}");
        assert_eq!(heard.len(), 11, "at {speed}: {heard:?}");
        for (number, at) in heard.iter().enumerate().skip(1) {
            let written = number as f32 * quarter;
            assert!(
                (at - written).abs() <= 4.0,
                "at {speed}: {at} not {written}"
            );
        }
        // Without the loop the song goes on to its end, which is the loop's here.
        engine.set_loop(None);
        let _ = listen(&mut engine, 4.0 * quarter / 1000.0);
        assert_eq!(engine.loop_passes(), 3);
        assert_eq!(engine.position(), looped.1, "at {speed}");
        assert_eq!(engine.state(), gscore_play::PlayState::Stopped);
    }
}

#[test]
fn a_loops_every_pass_sends_the_same() {
    for (name, song) in songs() {
        let sequence = modelled(&song, None);
        let Some(bar) = sequence.measures.get(1).or(sequence.measures.first()) else {
            continue;
        };
        let bank = SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine")).unwrap();
        let mut engine = SynthEngine::new(&bank, 22_050).unwrap();
        let _ = engine.load(Arc::clone(&sequence));
        engine.set_loop(Some((bar.start, bar.end)));
        engine.seek(bar.start);
        engine.play();
        let tempo = &sequence.tempo;
        let length = (tempo.micros_at(bar.end) - tempo.micros_at(bar.start)) as f32 / 1e6;
        let _ = listen(&mut engine, 3.5 * length);
        assert_eq!(engine.loop_passes(), 3, "{name}");
        // Half a bar into the fourth pass, to a block.
        let middle = tempo.tick_at((tempo.micros_at(bar.start) + tempo.micros_at(bar.end)) / 2);
        assert!(
            engine.position().abs_diff(middle) <= 12,
            "{name}: {}",
            engine.position()
        );
    }
}

/// The left side of `song` as an exported WAV file at `rate`.
fn exported(sequence: &Sequence, rate: u32) -> Vec<f32> {
    let bank = SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut wav = Vec::new();
    gscore_audio::write_wav_at(&mut wav, sequence, &bank, rate).unwrap();
    let samples = wav[44..].chunks(4);
    samples
        .map(|frame| f32::from(i16::from_le_bytes([frame[0], frame[1]])) / 32_768.0)
        .collect()
}

/// Imported into a DAW, a file starts with the song's first beat and stays on the grid: the
/// metronome to two samples (its own rise), every pluck to where the string is struck, the
/// first one too, whose recorded sound begins before the song does.
#[test]
fn an_exported_file_lies_on_the_grid() {
    for (rate, tempo) in [(44_100_u32, 133_u32), (48_000, 120)] {
        let quarter = f64::from(rate) * 60.0 / f64::from(tempo);
        let grid = |beat: usize| (beat as f64 * quarter).round() as usize;
        for program in [25, 27, 33] {
            let mut editor = TabEditor::new(quarters(), TrackIndex::new(0));
            assert!(run(
                &mut editor,
                &format!("set_track_program track=1 program={program}")
            ));
            assert!(run(&mut editor, &format!("set_tempo tempo={tempo}")));
            let song = editor.song().clone();
            let plain = exported(&modelled(&song, None), rate);
            let clicked = exported(&modelled(&song, Some(Click::default())), rate);
            let what = format!("program {program} at {tempo}, {rate} Hz");
            for beat in 0..4 {
                let from = grid(beat).saturating_sub(100);
                let click = clicked[from..]
                    .iter()
                    .zip(&plain[from..])
                    .position(|(with, without)| (with - without).abs() > 0.002)
                    .unwrap();
                let late = (from + click) as i64 - grid(beat) as i64;
                assert!((0..=2).contains(&late), "{what}: click {beat} {late} late");
            }
            // The strike: where a note first comes near the most of its first 30 ms.
            let struck = |beat: usize| {
                let from = grid(beat);
                let note = &plain[from..from + rate as usize * 30 / 1000];
                let most = note.iter().fold(0.0_f32, |most, x| most.max(x.abs()));
                assert!(most > 0.02, "{what}: note {beat} is heard");
                let at = note.iter().position(|x| x.abs() > most * 0.3).unwrap();
                at as i64
            };
            // Its rise: about a millisecond, the same for every note.
            assert!(struck(0) < i64::from(rate) * 2 / 1000, "{what}");
            for beat in 1..4 {
                let off = struck(beat) - struck(0);
                assert!(off.abs() <= 2, "{what}: note {beat} is {off} samples off");
            }
        }
    }
}

/// Three tracks of the same two half notes, each on a pitch of its own, a second a beat.
fn band(program: u8) -> Song {
    let note = [gscore_model::testing::TestNote::new(3, 2)];
    let song =
        gscore_model::testing::song_with_notes_on_tracks(3, &[(2, &note[..]), (2, &note[..])])
            .unwrap();
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    assert!(run(&mut editor, "set_tempo tempo=60"));
    for (track, fret) in [(1, 0), (2, 4), (3, 9)] {
        let program = format!("set_track_program track={track} program={program}");
        assert!(run(&mut editor, &program));
        for beat in [1, 2] {
            let fret = format!(
                "set_fret track={track} measure=1 voice=1 beat={beat} string=3 fret={fret}"
            );
            assert!(run(&mut editor, &fret));
        }
    }
    editor.song().clone()
}

/// How loud each track of [`band`] is in `samples`: the level at its note's pitch.
fn levels(samples: &[f32], rate: u32) -> [f32; 3] {
    [55, 59, 64].map(|key| {
        let pitch = 440.0 * ((key as f32 - 69.0) / 12.0).exp2();
        let step = std::f32::consts::TAU * pitch / rate as f32;
        let (mut cosine, mut sine) = (0.0, 0.0);
        for (at, sample) in samples.iter().enumerate() {
            cosine += sample * (step * at as f32).cos();
            sine += sample * (step * at as f32).sin();
        }
        cosine.hypot(sine) / samples.len() as f32
    })
}

/// Muting a guitar while the band plays is heard on that guitar only: the others' notes
/// ring on, and it comes back with its own sound when it is unmuted.
#[test]
fn muting_a_track_leaves_the_others_ringing() {
    let bank = SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    // On the SoundFont (a flute) and on the modelled strings.
    for program in [73, 25] {
        let song = band(program);
        for muted in 0..3 {
            let mut without = song.clone();
            let track = TrackIndex::new(muted);
            let _ = without.set_track_mute(track, true).unwrap();
            let play = |changes: bool| {
                let mut engine = SynthEngine::new(&bank, 22_050).unwrap();
                let _ = engine.load(modelled(&song, None));
                engine.play();
                let _ = listen(&mut engine, 0.5);
                if changes {
                    engine.replace(modelled(&without, None));
                }
                // Its own release may still be heard at first.
                let _ = listen(&mut engine, 0.4);
                let held = levels(&listen(&mut engine, 0.8), 22_050);
                if changes {
                    engine.replace(modelled(&song, None));
                }
                let _ = listen(&mut engine, 0.5);
                (held, levels(&listen(&mut engine, 0.8), 22_050))
            };
            let ((held, back), (whole, whole_back)) = (play(true), play(false));
            for track in 0..3 {
                let what = format!("program {program}, {muted} muted, track {track}");
                assert!(whole[track] > 1e-3, "{what}: {whole:?}");
                let left = held[track] / whole[track];
                if track == muted {
                    assert!(left < 0.05, "{what}: still there, {left}");
                } else {
                    assert!((left - 1.0).abs() < 0.05, "{what}: {left} of it left");
                }
                let again = back[track] / whole_back[track];
                assert!((again - 1.0).abs() < 0.05, "{what}: {again} after unmuting");
            }
        }
    }
}

/// Whatever is muted, soloed and unmuted on the way, every track that is heard sends its
/// notes with its own sound, a note once begun ends, and a plain one of a track that plays
/// on is not cut.
#[test]
fn muting_and_soloing_never_hangs_cuts_or_changes_a_note() {
    let note = [gscore_model::testing::TestNote::new(3, 2)];
    let bent = [gscore_model::testing::TestNote::new(3, 2).with_bend(4)];
    let beats: Vec<(u16, &[_])> = vec![(4, &note), (4, &bent), (2, &note)];
    // A trio, a full set of channels, and more tracks than channels.
    for (tracks, shared) in [(3, false), (14, false), (20, true)] {
        let song = gscore_model::testing::song_with_notes_on_tracks(tracks, &beats).unwrap();
        let mut editor = TabEditor::new(song, TrackIndex::new(0));
        for track in 1..=tracks {
            let program = format!("set_track_program track={track} program={track}");
            assert!(run(&mut editor, &program));
        }
        for seed in 0..40_usize {
            let mut song = editor.song().clone();
            let whole = Sequence::new(&song, None).unwrap();
            let mut scheduler = Scheduler::new(Arc::new(whole.clone()));
            let mut channels = Channels::new();
            // What sounds: the track of each channel and key, and whether the note is bent.
            let mut sounding: BTreeMap<(u8, u8), (usize, bool)> = BTreeMap::new();
            let mut now = 0;
            let mut step = seed;
            while !scheduler.finished() {
                now += [130_000, 70_000, 210_000][step % 3];
                let sent = scheduler.advance(now).to_vec();
                let playing = scheduler.sequence().tracks.clone();
                for timed in sent {
                    let track = playing[timed.track].track.get();
                    if let MidiEvent::NoteOff { channel, key } = timed.event {
                        sounding.remove(&(channel.get(), key));
                    }
                    let MidiEvent::NoteOn { channel, key, .. } = timed.event else {
                        let _ = take(&mut channels, timed.event);
                        continue;
                    };
                    let mut notes = scheduler.sequence().performance.notes.iter();
                    let bent = notes.any(|note| {
                        (note.track, note.start) == (timed.track, timed.tick)
                            && note.pitch.is_some()
                    });
                    sounding.insert((channel.get(), key), (track, bent));
                    if !shared {
                        let program = channels.get(&(channel.get(), 128));
                        let own = u16::try_from(track + 1).unwrap();
                        assert_eq!(program, Some(&own), "{tracks} tracks, {seed}: {timed:?}");
                    }
                }
                step = (step * 31 + 7) % 1_000_003;
                let track = TrackIndex::new(step % tracks);
                let view = song.track(track).unwrap();
                let (muted, soloed) = (view.is_muted(), view.is_soloed());
                let _ = match step % 5 {
                    0 => song.set_track_solo(track, !soloed).unwrap(),
                    _ => song.set_track_mute(track, !muted).unwrap(),
                };
                let before = sounding.clone();
                let replaced =
                    scheduler.replace(Arc::new(Sequence::new(&song, None).unwrap()), now);
                scheduler.settle(&replaced, |event| {
                    if let MidiEvent::NoteOff { channel, key } = event {
                        sounding.remove(&(channel.get(), key));
                    }
                    let _ = take(&mut channels, event);
                });
                let sequence = scheduler.sequence();
                for (place, (track, bent)) in before {
                    let plays = sequence.channel_of(TrackIndex::new(track)).is_some();
                    let kept = sounding.contains_key(&place);
                    assert!(plays || !kept, "{tracks} tracks, {seed}: {track} hangs");
                    // A bent note plays on a lent channel, which may be another one now.
                    if plays && !bent && !shared {
                        assert!(kept, "{tracks} tracks, {seed}: {track} cut");
                    }
                }
            }
            // The end of the song: nothing is left.
            assert!(sounding.is_empty(), "{tracks} tracks, {seed}: {sounding:?}");
        }
    }
}
