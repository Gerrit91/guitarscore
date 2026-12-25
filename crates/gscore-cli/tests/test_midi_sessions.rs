//! A song after random edits (`gscore-edit`) is exported as a MIDI file (`gscore-play`),
//! opened again (`gscore-gp`, `gscore-session`), and saved: it has the tracks, bars and
//! notes that were played, at their time, and the saved file has them too. A note may only
//! be missing when the song says so.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use gscore_edit::TabEditor;
use gscore_model::{
    BeatIndex, BeatPosition, Difference, MeasureIndex, SlideKind, Song, StaffIndex, TrackIndex,
    VoiceIndex, differences,
};
use gscore_play::{MidiEvent, MidiFile, Sequence, to_smf};
use gscore_session::{FileFormat, SaveOptions};

mod sessions;

use sessions::{run, session, shortened, songs};

/// How far a note may be from where it was, in ticks: half a sixteenth note, as strums and
/// ornaments are put on the note grid.
const NEAR: u64 = 120;

fn opened(name: &str, bytes: Vec<u8>) -> Result<Song, String> {
    let opened = gscore_session::open_bytes(Path::new(name), bytes);
    opened
        .map(|opened| opened.0.song)
        .map_err(|error| format!("{name} does not open: {error:?}"))
}

/// The tracks of `sequence` that play a note: the name, and where each pitch starts.
fn played(sequence: &Sequence) -> Vec<(String, BTreeMap<u8, Vec<u64>>)> {
    let tracks = sequence.tracks.iter().enumerate();
    let tracks = tracks.map(|(index, track)| {
        let mut starts: BTreeMap<u8, Vec<u64>> = BTreeMap::new();
        for event in sequence.events.iter().filter(|event| event.track == index) {
            if let MidiEvent::NoteOn { key, .. } = event.event {
                starts.entry(key).or_default().push(event.tick);
            }
        }
        (track.name.trim().to_owned(), starts)
    });
    tracks.filter(|(_, starts)| !starts.is_empty()).collect()
}

/// [`played`], the same drum twice at once as one hit.
fn heard(sequence: &Sequence) -> Vec<(String, BTreeMap<u8, Vec<u64>>)> {
    let mut sequence = sequence.clone();
    let kits: Vec<bool> = sequence.tracks.iter().map(|t| t.sound.percussion).collect();
    let mut hits = BTreeSet::new();
    sequence.events.retain(|event| match event.event {
        MidiEvent::NoteOn { key, .. } if kits[event.track] => {
            hits.insert((event.track, event.tick, key))
        }
        _ => true,
    });
    played(&sequence)
}

/// What each played bar of `song` has: start, signature, key and section.
fn bars(song: &Song, sequence: &Sequence) -> Vec<String> {
    let bars = sequence.measures.iter().map(|bar| {
        format!(
            "{} {:?} {:?} {:?}",
            bar.start,
            bar.signature,
            song.key_signature(bar.measure),
            song.section(bar.measure)
                .map(|section| section.title.trim().to_owned())
        )
    });
    bars.collect()
}

/// The channel messages of a MIDI file in the order a player sends them, each with its track.
fn messages(bytes: &[u8]) -> Vec<(u64, usize, Vec<u8>)> {
    let number = |at: &mut usize| {
        let mut value = 0;
        loop {
            let byte = bytes[*at];
            *at += 1;
            value = value << 7 | u64::from(byte & 0x7F);
            if byte < 0x80 {
                return value;
            }
        }
    };
    let mut messages = Vec::new();
    let mut at = 14;
    for track in 0.. {
        if at >= bytes.len() {
            break;
        }
        let length = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap());
        at += 8;
        let end = at + usize::try_from(length).unwrap();
        let mut tick = 0;
        while at < end {
            tick += number(&mut at);
            if bytes[at] == 0xFF {
                at += 2;
                at += usize::try_from(number(&mut at)).unwrap();
            } else {
                // GuitarScore writes every status byte.
                let length = if bytes[at] >> 4 == 0xC { 2 } else { 3 };
                messages.push((tick, track, bytes[at..at + length].to_vec()));
                at += length;
            }
        }
    }
    messages.sort_by_key(|(tick, track, _)| (*tick, *track));
    messages
}

/// Plays the file as a synthesizer does: at each note its channel has the sound of its track
/// and no bend but its own, and none comes while it sounds.
fn badly_sounding(sequence: &Sequence, file: &MidiFile) -> Option<String> {
    let performance = &sequence.performance;
    let mut state: BTreeMap<(u8, u8), u16> = BTreeMap::new();
    // By channel and key: whether the note's pitch moves.
    let mut sounding: BTreeMap<(u8, u8), bool> = BTreeMap::new();
    for (tick, track, message) in messages(&file.bytes) {
        let channel = message[0] & 0x0F;
        let (one, two) = (message[1], message.get(2).copied().unwrap_or(0));
        // The conducting track comes first.
        let track = track - 1;
        match message[0] >> 4 {
            0xC => drop(state.insert((channel, 128), one.into())),
            0xB => drop(state.insert((channel, one), two.into())),
            0xE => {
                let value = u16::from(two) << 7 | u16::from(one);
                let before = state.insert((channel, 129), value).unwrap_or(8192);
                let mut steady = sounding.range((channel, 0)..=(channel, 127));
                if value != before && steady.any(|(_, moves)| !moves) {
                    return Some(format!("track {track}: a steady note is bent at {tick}"));
                }
            }
            0x8 => drop(sounding.remove(&(channel, one))),
            0x9 => {
                let mut notes = performance.notes.iter();
                let note =
                    notes.find(|note| (note.track, note.start, note.key) == (track, tick, one));
                let note = note.expect("a note of the song");
                let played = &performance.tracks[track];
                let moves = note.pitch.is_some() && !played.sound.percussion;
                sounding.insert((channel, one), moves);
                if played.sound.percussion {
                    if channel != 9 {
                        return Some(format!("drums on channel {channel} at {tick}"));
                    }
                    continue;
                }
                let sound = played.sound_at(tick);
                let wanted = [
                    (128, sound.program),
                    (7, sound.volume),
                    (10, sound.pan),
                    (11, 127),
                ];
                for (kind, wanted) in wanted {
                    let got = state.get(&(channel, kind)).copied();
                    if got != Some(wanted.into()) && !(kind == 11 && note.fade.is_some()) {
                        return Some(format!(
                            "track {track} at {tick}: {kind} is {got:?}, not {wanted}"
                        ));
                    }
                }
                let bend = state.get(&(channel, 129)).copied().unwrap_or(8192);
                if bend != 8192 && !moves {
                    return Some(format!("track {track}: bent by {bend} at {tick}"));
                }
            }
            _ => {}
        }
    }
    None
}

/// A note of `wanted` that has another sound in `got`, or moves otherwise in pitch: looked
/// at in the middle of each quarter of it. Only notes long enough for the grid to hold what
/// they do are compared.
fn other_sound_or_pitch(wanted: &Sequence, got: &Sequence) -> Option<String> {
    let with_notes = |sequence: &Sequence| {
        let notes = &sequence.performance.notes;
        let tracks: BTreeSet<usize> = notes.iter().map(|note| note.track).collect();
        tracks.into_iter().collect::<Vec<_>>()
    };
    for (from, to) in with_notes(wanted).into_iter().zip(with_notes(got)) {
        let [before, after] = [(wanted, from), (got, to)].map(|(sequence, track)| {
            let notes = sequence.performance.notes.iter();
            let notes: Vec<_> = notes.filter(|note| note.track == track).collect();
            (&sequence.performance.tracks[track], notes)
        });
        if before.0.sound.percussion {
            continue;
        }
        for note in &before.1 {
            let same = after.1.iter().filter(|other| other.key == note.key);
            let other = same.min_by_key(|other| other.start.abs_diff(note.start));
            let Some(other) = other.filter(|other| other.start.abs_diff(note.start) <= NEAR) else {
                continue;
            };
            let [was, is] = [(before.0, note), (after.0, other)]
                .map(|(track, note)| track.sound_at(note.start).program);
            if was != is {
                return Some(format!(
                    "sound: program {is}, not {was}, at {} in track {from}",
                    note.start
                ));
            }
            let length = note.end - note.start;
            if length < 480 || length.abs_diff(other.end - other.start) > 30 {
                continue;
            }
            for eighth in [1, 3, 5, 7] {
                let at = length * eighth / 8;
                let [was, is] =
                    [note, other].map(|note| note.pitch.map_or(0.0, |pitch| pitch.cents_at(at)));
                // A whammy bar moves the notes held under it too.
                let barred = before.1.iter().any(|bar| {
                    let since = (note.start + at).checked_sub(bar.start);
                    let pitch = bar.pitch.zip(since);
                    let pitch = pitch.filter(|_| note.start + at < bar.end);
                    pitch.is_some_and(|(pitch, since)| (pitch.cents_at(since) - is).abs() < 100.0)
                });
                // A quarter tone each for a curve drawn in quarter tones and a vibrato, which
                // may shake the other way.
                if (was - is).abs() > 150.0 && !barred {
                    return Some(format!(
                        "pitch: {is:.0} cents, not {was:.0}, {at} ticks into {} at {} in track {from} ({:?})",
                        note.key, note.start, note.pitch
                    ));
                }
            }
        }
    }
    None
}

/// What is wrong with `song`'s MIDI file when it is opened.
fn wrong(song: &Song) -> Option<String> {
    let sequence = Sequence::new(song, None).ok()?;
    if played(&sequence).is_empty() {
        return None;
    }
    let file = to_smf(&sequence, song).unwrap();
    if let Some(problem) = badly_sounding(&sequence, &file) {
        return Some(problem);
    }
    let back = match opened("a.mid", file.bytes) {
        Ok(back) => back,
        Err(error) => return Some(error),
    };
    let again = Sequence::new(&back, None).unwrap();
    if back.title() != song.title().trim() {
        return Some(format!("the title is {:?}", back.title()));
    }
    let [mut wanted, mut got] = [bars(song, &sequence), bars(&back, &again)];
    // The file ends where its last note does.
    wanted.truncate(got.len());
    got.truncate(wanted.len());
    if let Some((wanted, got)) = wanted.iter().zip(&got).find(|(a, b)| a != b) {
        return Some(format!("a bar is {got}, was {wanted}"));
    }
    // A song's tempo is a whole number of beats a minute, which a fermata's is not (its time
    // in the file is checked in `gscore-play`).
    let steady = sequence.tempo.pauses().is_empty();
    for bar in again.measures.iter().filter(|_| steady) {
        let [wanted, got] = [&sequence, &again].map(|s| s.tempo.micros_at(bar.start));
        if wanted.abs_diff(got) > 1_000 {
            return Some(format!("bar {} comes at {got} µs, not {wanted}", bar.start));
        }
    }
    let [wanted, mut got] = [heard(&sequence), played(&again)];
    if wanted.len() != got.len() {
        return Some(format!("{} tracks, not {}", got.len(), wanted.len()));
    }
    let said: Vec<&str> = back.notes().collect();
    let count = |tracks: &[(String, BTreeMap<u8, Vec<u64>>)]| {
        let starts = tracks.iter().flat_map(|(_, starts)| starts.values());
        starts.map(Vec::len).sum::<usize>()
    };
    let missing = count(&wanted).abs_diff(count(&got));
    if !said.is_empty()
        && (missing == 0
            || said
                .concat()
                .contains(&format!(" {missing} note(s) could not")))
    {
        got.clear();
    }
    for ((name, wanted), (_, got)) in wanted.iter().zip(&got) {
        let near = |a: &[u64], b: &[u64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= NEAR)
        };
        for key in wanted.keys().chain(got.keys()) {
            let [wanted, got] =
                [wanted, got].map(|starts| starts.get(key).cloned().unwrap_or_default());
            if !near(&wanted, &got) {
                return Some(format!(
                    "{name}: pitch {key} at {got:?}, not {wanted:?} ({said:?})"
                ));
            }
        }
    }
    if let Some(problem) = other_sound_or_pitch(&sequence, &again) {
        return Some(problem);
    }
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    let saved = match gscore_session::save_bytes(&back, options) {
        Ok((bytes, _)) => opened("a.gp", bytes).unwrap(),
        Err(error) => return Some(format!("not saved: {error:?}").chars().take(300).collect()),
    };
    let found = differences(&back, &saved);
    let first = found.first().map(Difference::readable);
    first.map(|first| format!("saved and opened: {first}"))
}

fn seeds() -> u64 {
    std::env::var("SEEDS").map_or(3, |seeds| seeds.parse().unwrap())
}

/// What goes wrong with `song`, as it is and after random edits.
fn failures(name: &str, song: &Song) -> Vec<String> {
    let mut failures = Vec::new();
    let midi = to_smf(&Sequence::new(song, None).unwrap(), song).unwrap();
    let said = opened("a.mid", midi.bytes).unwrap().notes().count();
    if said != 0 {
        failures.push(format!("{name}: notes are moved or left out"));
    }
    if let Some(problem) = wrong(song) {
        failures.push(format!("{name}: {problem}"));
    }
    for seed in 1..=seeds() {
        let edited = |lines: &[String]| {
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            for line in lines {
                run(&mut editor, line);
            }
            editor.song().clone()
        };
        let lines = session(song, seed, 25);
        if let Some(problem) = wrong(&edited(&lines)) {
            // The same kind of problem, or cutting down ends at another one.
            let kind = |problem: &str| problem.chars().take(8).collect::<String>();
            let same = |lines: &[String]| {
                wrong(&edited(lines)).is_some_and(|other| kind(&other) == kind(&problem))
            };
            let lines = shortened(lines, same);
            let problem = wrong(&edited(&lines)).unwrap();
            let lines = lines.join("\n  ");
            failures.push(format!("{name}, {seed}: {problem}\n  {lines}"));
        }
    }
    failures
}

#[test]
fn a_song_opened_from_its_midi_file_has_its_notes() {
    let songs = songs();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let songs = songs.iter();
        let songs: Vec<_> = songs
            .map(|(name, song)| scope.spawn(move || failures(name, song)))
            .collect();
        let failures = songs.into_iter().flat_map(|song| song.join().unwrap());
        failures.collect()
    });
    let shown: Vec<_> = failures.iter().take(12).map(String::as_str).collect();
    assert!(
        failures.is_empty(),
        "{} failed:\n{}",
        failures.len(),
        shown.join("\n")
    );
}

/// A sound change, a bend and a slide come back as what they were, not only as something
/// that sounds alike.
#[test]
fn a_sound_change_a_bend_and_a_slide_come_back_as_such() {
    let songs = songs();
    let (_, song) = songs.iter().find(|(name, _)| name == "staff.gp").unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    for line in [
        "set_note_effect track=1 measure=1 beat=1 string=5 effect=bend value=up:0:0,6:4",
        "set_note_effect track=1 measure=1 beat=2 string=4 effect=slide value=shift_slide_to:true",
        "add_track_sound track=1 name=Lead program=30",
        "set_sound_switch track=1 measure=2 position=0 sound=2",
    ] {
        run(&mut editor, line);
    }
    let sequence = Sequence::new(editor.song(), None).unwrap();
    let back = opened("a.mid", to_smf(&sequence, editor.song()).unwrap().bytes).unwrap();
    let track = TrackIndex::new(0);
    let programs: Vec<_> = back
        .sound_entries(track)
        .iter()
        .map(|s| s.program)
        .collect();
    assert_eq!(programs, [Some(26), Some(30)]);
    let switches = back.sound_switches(track, MeasureIndex::new(1));
    let switches: Vec<_> = switches.iter().map(|s| (s.sound, s.position)).collect();
    assert_eq!(switches, [(1, 0.0)]);
    let note = |beat| {
        let position = BeatPosition {
            track,
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        back.beat(position).unwrap().notes().next().unwrap()
    };
    let bend = note(0).bend_shape().unwrap();
    let ends = [bend.points.first().unwrap(), bend.points.last().unwrap()];
    assert_eq!(
        ends.map(|point| (point.position, point.value)),
        [(0, 0), (12, 4)]
    );
    assert_eq!(
        note(1).slides().collect::<Vec<_>>(),
        [SlideKind::ShiftSlideTo]
    );
    assert_eq!(note(1).string(), note(2).string());
}

/// Guitar Pro's own MIDI files of the test songs open with every track and bar, and with no
/// note moved or left out.
#[test]
fn guitar_pros_midi_files_open_whole() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    for (name, song) in songs() {
        let Some(name) = name.strip_suffix(".gp") else {
            continue;
        };
        let bytes = std::fs::read(dir.join(format!("{name}.mid"))).unwrap();
        let back = opened("a.mid", bytes).unwrap();
        assert_eq!(back.notes().count(), 0, "{name}");
        let [wanted, got] = [&song, &back].map(|song| Sequence::new(song, None).unwrap());
        let names = |sequence: &Sequence| {
            let tracks = played(sequence).into_iter();
            tracks.map(|(name, _)| name).collect::<Vec<_>>()
        };
        assert_eq!(names(&got), names(&wanted), "{name}");
        assert_eq!(got.measures.len(), wanted.measures.len(), "{name}");
    }
}
