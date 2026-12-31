//! The MusicXML import: our own exports come back, other programs' files are read, and a
//! part without tablature gets one.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};

use craft_testkit::hostile::{HammerConfig, hammer};
use gscore_io::{
    FileFormat, IoError, MidiImport, MidiInstrument, detect_format, export_musicxml,
    import_guitar_pro_from_bytes,
};
use gscore_model::{MeasureIndex, NoteKind, Song, TrackIndex, TrackView, drum_key};

fn testdata(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(path)
}

fn import(bytes: &[u8]) -> Song {
    let imported = import_guitar_pro_from_bytes(bytes).unwrap();
    assert_eq!(imported.format, FileFormat::MusicXml);
    imported.song
}

/// Every beat of `track` with its length and notes, a line per bar.
fn bars(track: &TrackView<'_>, count: usize) -> Vec<String> {
    let bar = |index| {
        let source = track.sounding_measure(MeasureIndex::new(index));
        let mut line = String::new();
        for voice in track.measure(source).unwrap().voices() {
            // A grace beat comes back as the grace note of the note after it.
            let beats: Vec<_> = voice.beats().filter(|beat| !beat.is_grace()).collect();
            if beats.iter().all(|beat| beat.notes().next().is_none()) {
                continue;
            }
            for beat in beats {
                line.push_str(&format!("{:?}", beat.duration().unwrap()));
                let note = |note: gscore_model::NoteView<'_>| {
                    let mut fret = note.fret().map(|fret| fret.get()).ok();
                    if track.is_percussion() {
                        // Guitar Pro has more drums than General MIDI.
                        fret = fret.map(drum_key);
                    }
                    let tied = note.kind() == NoteKind::Tie;
                    // A score does not say on which line of the tablature a drum is.
                    let string = note.string().ok().filter(|_| !track.is_percussion());
                    format!(" {string:?}/{fret:?}/{tied}")
                };
                let mut notes: Vec<_> = beat.notes().map(note).collect();
                notes.sort();
                line.push_str(&format!("{}; ", notes.concat()));
            }
            line.push('|');
        }
        line
    };
    (0..count).map(bar).collect()
}

/// A score with `parts` (their `part-list` entries and bars).
fn score(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut list = String::new();
    let mut bars = String::new();
    for (index, (head, measures)) in parts.iter().enumerate() {
        list.push_str(&format!("<score-part id=\"P{index}\">{head}</score-part>"));
        bars.push_str(&format!("<part id=\"P{index}\">{measures}</part>"));
    }
    format!(
        "<?xml version=\"1.0\"?><score-partwise version=\"4.0\"><part-list>{list}</part-list>\
         {bars}</score-partwise>"
    )
    .into_bytes()
}

const FOUR_FOUR: &str = "<attributes><divisions>1</divisions>\
    <time><beats>4</beats><beat-type>4</beat-type></time></attributes>";

fn pitched(step: &str, octave: u8, more: &str) -> String {
    format!(
        "<note><pitch><step>{step}</step><octave>{octave}</octave></pitch>\
         <duration>4</duration><type>whole</type>{more}</note>"
    )
}

#[test]
fn the_exported_songs_come_back_with_every_note_on_its_string() {
    let mut read = 0;
    for entry in std::fs::read_dir(testdata("basic")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "gp") {
            continue;
        }
        let name = path.file_name().unwrap().display().to_string();
        let song = import_guitar_pro_from_bytes(&std::fs::read(&path).unwrap())
            .unwrap()
            .song;
        let back = import(&export_musicxml(&song).unwrap());
        assert_eq!(back.title(), song.title(), "{name}");
        assert_eq!(back.measure_count(), song.measure_count(), "{name}");
        assert_eq!(back.tracks().count(), song.tracks().count(), "{name}");
        for (track, was) in back.tracks().zip(song.tracks()) {
            assert_eq!(track.name(), was.name(), "{name}");
            let count = song.measure_count();
            let (now, before) = (bars(&track, count), bars(&was, count));
            for (index, (now, before)) in now.iter().zip(&before).enumerate() {
                assert_eq!(now, before, "{name}, {}, bar {}", was.name(), index + 1);
            }
        }
        read += 1;
    }
    assert!(read >= 5);
}

#[test]
fn a_compressed_score_of_musescore_has_its_tablature() {
    let bytes = std::fs::read(testdata("musicxml/ornaments_musescore4.mxl")).unwrap();
    assert_eq!(detect_format(&bytes).unwrap(), FileFormat::MusicXml);
    let file = MidiImport::read(&bytes).unwrap();
    assert!(!file.needs_choices(), "it has tablature");
    assert!(file.is_fixed(0));

    let original = std::fs::read(testdata("basic/ornaments.gp")).unwrap();
    let original = import_guitar_pro_from_bytes(&original).unwrap().song;
    let song = import(&bytes);
    assert_eq!(song.title(), original.title());
    assert_eq!(song.artist(), original.artist());
    let first = TrackIndex::new(0);
    let now = bars(&song.track(first).unwrap(), song.measure_count());
    let before = bars(&original.track(first).unwrap(), original.measure_count());
    assert_eq!(now.len(), before.len());
    for (index, (now, before)) in now.iter().zip(&before).enumerate() {
        // MuseScore puts harmonics on the string and fret of the pitch they sound at.
        if index != 10 {
            assert_eq!(now, before, "bar {}", index + 1);
        }
    }
}

#[test]
fn a_part_without_tablature_asks_and_gets_what_is_chosen() {
    let tab = "<notations><technical><string>2</string><fret>1</fret></technical></notations>";
    let bytes = score(&[
        (
            "<part-name>Lead</part-name>",
            &format!(
                "<measure number=\"1\">{FOUR_FOUR}{}</measure>",
                pitched("C", 4, tab)
            ),
        ),
        (
            "<part-name>Violin</part-name>",
            &format!(
                "<measure number=\"1\">{FOUR_FOUR}{}</measure>",
                pitched("E", 4, "")
            ),
        ),
    ]);
    let file = MidiImport::read(&bytes).unwrap();
    assert!(file.needs_choices());
    assert!(file.has_rhythm());
    assert!(file.is_fixed(0) && !file.is_fixed(1));

    let mut choices = file.proposed().clone();
    assert_eq!(choices.tracks[1].program, 40);
    choices.tracks[1].instrument = MidiInstrument::Guitar;
    choices.tracks[1].program = 27;
    choices.tracks[1].tuning = vec![38, 45, 50, 55, 59, 64];
    // What is written cannot be chosen otherwise.
    choices.tracks[0].tuning = vec![20, 21];
    assert!(file.takes(&choices));
    let song = file.song(&choices).unwrap().song;
    let lead = bars(&song.track(TrackIndex::new(0)).unwrap(), 1);
    assert!(lead[0].contains("/Some(1)/false"), "{lead:?}");
    let violin = song.track(TrackIndex::new(1)).unwrap();
    assert!(!violin.is_percussion());
    // Where a guitarist plays it, and in the frets asked for: the open highest string.
    assert!(bars(&violin, 1)[0].contains("/Some(5)/false"));
    choices.tracks[1].frets = Some((0, 1));
    let song = file.song(&choices).unwrap().song;
    let violin = song.track(TrackIndex::new(1)).unwrap();
    assert!(bars(&violin, 1)[0].contains("/Some(0)/false"));

    choices.tracks[1].import = false;
    let song = file.song(&choices).unwrap().song;
    assert_eq!(song.tracks().count(), 1);
}

#[test]
fn a_song_that_is_not_a_score_is_refused() {
    for text in [
        "<?xml version=\"1.0\"?><html><body/></html>",
        "<?xml version=\"1.0\"?><score-partwise></score-partwise>",
        "<?xml version=\"1.0\"?><score-partwise><part-list/>",
    ] {
        assert!(import_guitar_pro_from_bytes(text.as_bytes()).is_err());
    }
}

#[test]
fn damaged_scores_never_panic() {
    let gp = std::fs::read(testdata("basic/advanced_ornaments.gp")).unwrap();
    let song = import_guitar_pro_from_bytes(&gp).unwrap().song;
    let written = export_musicxml(&song).unwrap();
    // Its first bars: every truncation is tried.
    let text = String::from_utf8(written).unwrap();
    let end = text.match_indices("</measure>").nth(1).unwrap().0;
    let short = format!("{}</measure></part></score-partwise>", &text[..end]);
    let zipped = std::fs::read(testdata("musicxml/ornaments_musescore4.mxl")).unwrap();
    for (name, seed) in [("score", short.into_bytes()), ("mxl", zipped)] {
        hammer(&HammerConfig::new(name, 400), &seed, |data| {
            if let Err(IoError::GuitarProError(message)) = import_guitar_pro_from_bytes(data) {
                assert!(!message.contains("panicked"), "{message}");
            }
        });
    }
}

/// Numbers no score has: nothing overflows, hangs or takes the memory.
#[test]
fn absurd_numbers_are_refused_or_cut() {
    let gp = std::fs::read(testdata("basic/multi_staff.gp")).unwrap();
    let song = import_guitar_pro_from_bytes(&gp).unwrap().song;
    let text = String::from_utf8(export_musicxml(&song).unwrap()).unwrap();
    let end = text.find("</measure>").unwrap();
    let text = format!("{}</measure></part></score-partwise>", &text[..end]);
    let numbers: Vec<_> = text
        .match_indices('>')
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let digits = rest.find('<')?;
            (digits > 0 && rest[..digits].parse::<f64>().is_ok()).then_some((at + 1, digits))
        })
        .collect();
    assert!(numbers.len() > 20);
    for (at, digits) in numbers {
        for absurd in [
            "0",
            "-1",
            "99999999999999999999",
            "2147483647",
            "-32768",
            "nan",
            "1e300",
        ] {
            let changed = format!("{}{absurd}{}", &text[..at], &text[at + digits..]);
            if let Err(IoError::GuitarProError(message)) =
                import_guitar_pro_from_bytes(changed.as_bytes())
            {
                assert!(!message.contains("panicked"), "{absurd} at {at}: {message}");
            }
        }
    }
}

#[test]
fn a_pickup_comes_in_and_goes_out_as_one() {
    let upbeat = "<note><pitch><step>E</step><octave>4</octave></pitch>\
                  <duration>1</duration><type>quarter</type></note>";
    let bars = format!(
        "<measure number=\"0\" implicit=\"yes\">{FOUR_FOUR}{upbeat}</measure>\
         <measure number=\"1\">{}</measure>",
        pitched("G", 4, "")
    );
    let song = import(&score(&[("<part-name>Guitar</part-name>", &bars)]));
    let check = |song: &Song| {
        assert!(song.pickup());
        let first = song.track(TrackIndex::new(0)).unwrap();
        let first = first.measure(MeasureIndex::new(0)).unwrap();
        // The time signature stays; only the bar is shorter.
        assert_eq!(first.time_signature().unwrap().numerator(), 4);
        let length = song.bar_length(MeasureIndex::new(0)).unwrap();
        assert_eq!((length.numerator(), length.denominator()), (1, 4));
        assert!(song.wrong_bars().is_empty());
    };
    check(&song);
    let written = export_musicxml(&song).unwrap();
    let text = String::from_utf8(written.clone()).unwrap();
    assert_eq!(text.matches("implicit=\"yes\"").count(), 1);
    check(&import(&written));
}

/// The key of bar 1, how the first track is written, and its first note with its accidental.
fn read_as(song: &Song) -> (i8, (i32, i32), u8, gscore_model::Accidental) {
    let track = song.track(TrackIndex::new(0)).unwrap();
    let key = song.key_signature(MeasureIndex::new(0)).unwrap().key;
    let bar = track.measure(MeasureIndex::new(0)).unwrap();
    let voice = bar.voices().next().unwrap();
    let beat = voice.beats().next().unwrap();
    let note = beat.notes().next().unwrap();
    let pitch = track.written_pitch(&note).unwrap().get();
    let spelling = track.spelling(&note, key).unwrap();
    (
        key,
        track.notation_transposition(),
        pitch,
        spelling.accidental,
    )
}

#[test]
fn short_parts_are_charged_for_every_padded_staff_bar() {
    let long = "<measure/>".repeat(10_000);
    let short = "<measure><attributes><staves>8</staves></attributes></measure>";
    let mut parts = vec![("", long.as_str())];
    parts.extend([("", short); 5]);
    let error = MidiImport::read(&score(&parts)).err().unwrap();
    assert!(error.to_string().contains("too many bars"), "{error}");
}

#[test]
fn resting_voices_leave_room_for_the_only_note_in_the_bar() {
    let mut measures = String::new();
    for bar in 1..=2 {
        measures.push_str("<measure>");
        for voice in 1..=5 {
            if voice > 1 {
                measures.push_str("<backup><duration>4</duration></backup>");
            }
            let head = if (bar == 2) == (voice == 5) {
                "<pitch><step>E</step><octave>4</octave></pitch>"
            } else {
                "<rest/>"
            };
            measures.push_str(&format!(
                "<note>{head}<duration>4</duration><voice>{voice}</voice></note>"
            ));
        }
        measures.push_str("</measure>");
    }
    let song = import(&score(&[("", &measures)]));
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert!(!bars(&track, 2)[1].is_empty());
}

#[test]
fn a_fifth_sounding_voice_is_counted_in_the_preview_and_the_song() {
    let mut measure = String::from("<measure>");
    for (index, step) in ["E", "A", "D", "G", "B"].into_iter().enumerate() {
        if index > 0 {
            measure.push_str("<backup><duration>4</duration></backup>");
        }
        measure.push_str(&pitched(step, 4, &format!("<voice>{}</voice>", index + 1)));
    }
    measure.push_str("</measure>");
    let input = MidiImport::read(&score(&[("", &measure)])).unwrap();
    let plan = input.proposed();
    assert_eq!(input.tracks()[0].notes, 5);
    assert_eq!(input.fits(0, &plan.tracks, plan.grid)[0].dropped, 1);
    let song = input.song(plan).unwrap().song;
    assert!(
        song.notes()
            .any(|line| line.contains("1 note(s)") && line.contains("left out"))
    );
    let track = song.track(TrackIndex::new(0)).unwrap();
    let measure = track.measure(MeasureIndex::new(0)).unwrap();
    assert_eq!(
        measure
            .voices()
            .flat_map(|voice| voice.beats())
            .map(|beat| beat.notes().len())
            .sum::<usize>(),
        4
    );
}

/// A clarinet in B flat goes on in A: every note sounds as its own instrument plays it, and
/// the part is written for the first one.
#[test]
fn a_change_of_instrument_keeps_what_every_note_sounds() {
    let bar = |fifths: i8, chromatic: i8, step: &str| {
        format!(
            "<measure><attributes><key><fifths>{fifths}</fifths></key>\
             <transpose><chromatic>{chromatic}</chromatic></transpose></attributes>{}</measure>",
            pitched(step, 4, "")
        )
    };
    // A concert C major throughout: read in D major, then in E flat major.
    let measures = bar(2, -2, "D") + &bar(-3, -3, "E") + &bar(2, -2, "A");
    let song = import(&score(&[("", &measures)]));
    let track = song.track(TrackIndex::new(0)).unwrap();
    let mut pitches = Vec::new();
    for bar in 0..3 {
        let bar = MeasureIndex::new(bar);
        let voice = track.measure(bar).unwrap().voices().next().unwrap();
        assert_eq!(song.key_signature(bar).unwrap().key, 0);
        let note = voice.beats().next().unwrap().notes().next().unwrap();
        pitches.push(track.written_pitch(&note).unwrap().get());
    }
    assert_eq!(pitches, [60, 61, 67]);
    assert!(song.notes().any(|line| line.contains("another key")));
}

#[test]
fn a_transposing_part_keeps_what_its_instrument_reads() {
    // A trumpet reads F sharp in D major: a sounding E in C major.
    let trumpet = "<attributes><divisions>1</divisions><key><fifths>2</fifths></key>\
        <time><beats>4</beats><beat-type>4</beat-type></time>\
        <transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose></attributes>";
    let note = "<note><pitch><step>F</step><alter>1</alter><octave>5</octave></pitch>\
        <duration>4</duration><type>whole</type></note>";
    let measure = format!("<measure number=\"1\">{trumpet}{note}</measure>");
    let song = import(&score(&[("<part-name>Trumpet</part-name>", &measure)]));
    let expected = (0, (-2, 0), 76, gscore_model::Accidental::Sharp);
    let mut read = read_as(&song);
    // Without a program the import takes a guitar, whose octave is in its strings.
    read.1.1 = 0;
    assert_eq!(read, expected);
}

#[test]
fn what_an_instrument_reads_goes_out_and_comes_back() {
    let testdata = std::fs::read(testdata("basic/note_lengths.gp")).unwrap();
    let mut song = import_guitar_pro_from_bytes(&testdata).unwrap().song;
    let track = TrackIndex::new(0);
    let _ = song
        .set_key_signature(MeasureIndex::new(0), -2, false)
        .unwrap();
    for (semitones, octave) in [(-2, -1), (-9, -1), (3, -1), (-7, -2), (0, 0), (0, -1)] {
        let _ = song
            .set_notation_transposition(track, semitones, octave)
            .unwrap();
        for concert_tone in [false, true] {
            let setup = gscore_model::PageSetup {
                concert_tone,
                ..song.page_setup()
            };
            let _ = song.set_page_setup(setup).unwrap();
            let bytes = export_musicxml(&song).unwrap();
            let text = String::from_utf8(bytes.clone()).unwrap();
            assert_eq!(text.contains("<transpose>"), semitones != 0 || octave != -1);
            let back = import(&bytes);
            assert_eq!(read_as(&back).0, -2, "{semitones} {octave}");
            assert_eq!(read_as(&back).1, (semitones, octave));
            let count = song.measure_count();
            let bars = |song: &Song| bars(&song.track(track).unwrap(), count);
            assert_eq!(bars(&back), bars(&song), "{semitones} {octave}");
        }
    }
}

/// A piano's fingers go out as numbers from the thumb and come back on their hand; in
/// Guitar Pro's files too.
#[test]
fn a_pianos_fingers_come_back() {
    use gscore_model::{
        BeatIndex, BeatPosition, Finger, Hand, NoteEffect, StaffIndex, StringNumber, VoiceIndex,
    };
    let mut song = gscore_model::testing::song_with_two_staves().unwrap();
    let track = TrackIndex::new(0);
    let _ = song.set_track_program(track, 0).unwrap();
    let at = |staff| BeatPosition {
        track,
        staff: StaffIndex::new(staff),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let wanted = [
        (0, Hand::Right, Finger::Thumb),
        (1, Hand::Left, Finger::Little),
    ];
    let string = StringNumber::new(1).unwrap();
    for (staff, hand, finger) in wanted {
        let _ = song
            .set_note_effect(at(staff), string, NoteEffect::Finger(hand, Some(finger)))
            .unwrap();
    }
    let check = |song: &Song, from: &str| {
        for (staff, hand, finger) in wanted {
            let beat = song.beat(at(staff)).unwrap();
            let note = beat.notes().next().unwrap();
            assert_eq!(note.finger(hand), Some(finger), "{from}, staff {staff}");
        }
    };
    let xml = export_musicxml(&song).unwrap();
    let text = String::from_utf8(xml.clone()).unwrap();
    assert!(text.contains("<fingering>1</fingering>") && text.contains("<fingering>5</fingering>"));
    assert!(!text.contains("<pluck>"));
    check(&import(&xml), "MusicXML");
    let gp = gscore_io::export_to_bytes(&song, FileFormat::Gp).unwrap();
    check(
        &import_guitar_pro_from_bytes(&gp).unwrap().song,
        "Guitar Pro 7",
    );
}
