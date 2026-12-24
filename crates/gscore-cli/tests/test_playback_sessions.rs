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
use gscore_play::{Click, MidiEvent, Scheduler, Sequence, TimedEvent};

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
            let command = gscore_edit::parse_line(line).unwrap().unwrap();
            taken += usize::from(editor.execute_command(command).is_ok());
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
