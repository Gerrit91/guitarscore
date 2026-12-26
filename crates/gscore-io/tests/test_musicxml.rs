//! The MusicXML export, read back as another program would.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::{BTreeMap, BTreeSet};

use gscore_io::{export_musicxml, import_guitar_pro_from_bytes};
use gscore_model::{BeatKind, MeasureIndex, NoteKind, Song, testing};
use quick_xml::events::Event;

/// An element: its name, attributes, text and children.
#[derive(Debug, Clone, Default)]
struct Element {
    name: String,
    attributes: BTreeMap<String, String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    fn one(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    fn text(&self, name: &str) -> &str {
        self.one(name).map_or("", |child| child.text.as_str())
    }

    fn number(&self, name: &str) -> i64 {
        self.text(name).parse().unwrap_or(0)
    }

    /// Every element `name` below this one.
    fn below<'a>(&'a self, name: &str, found: &mut Vec<&'a Element>) {
        for child in &self.children {
            if child.name == name {
                found.push(child);
            }
            child.below(name, found);
        }
    }

    fn deep(&self, name: &str) -> Vec<&Element> {
        let mut found = Vec::new();
        self.below(name, &mut found);
        found
    }
}

fn parse(bytes: &[u8]) -> Element {
    let mut reader = quick_xml::Reader::from_reader(bytes);
    let mut open = vec![Element::default()];
    let start = |tag: &quick_xml::events::BytesStart<'_>| {
        let attributes = tag.attributes().map(Result::unwrap);
        Element {
            name: tag.name().as_ref().to_owned(),
            attributes: attributes
                .map(|a| (a.key.as_ref().to_owned(), a.value.to_string()))
                .collect(),
            ..Element::default()
        }
    };
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) => open.push(start(&tag)),
            Event::Empty(tag) => open.last_mut().unwrap().children.push(start(&tag)),
            Event::End(_) => {
                let done = open.pop().unwrap();
                open.last_mut().unwrap().children.push(done);
            }
            Event::Text(text) => {
                open.last_mut().unwrap().text.push_str(text.trim());
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert_eq!(open.len(), 1, "everything is closed");
    open.remove(0).children.remove(0)
}

fn exported(song: &Song) -> Element {
    parse(&export_musicxml(song).unwrap())
}

fn midi(note: &Element) -> Option<i64> {
    let pitch = note.one("pitch")?;
    let step = match pitch.text("step") {
        "C" => 0,
        "D" => 2,
        "E" => 4,
        "F" => 5,
        "G" => 7,
        "A" => 9,
        _ => 11,
    };
    Some((pitch.number("octave") + 1) * 12 + step + pitch.number("alter"))
}

fn test_songs() -> Vec<(String, Song)> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut songs = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ["gp", "gpx", "gp5"].contains(&extension) {
            let song = import_guitar_pro_from_bytes(&std::fs::read(&path).unwrap()).unwrap();
            songs.push((path.file_name().unwrap().display().to_string(), song.song));
        }
    }
    assert!(songs.len() > 10);
    songs
}

#[test]
fn every_note_is_written_at_its_time_and_pitch() {
    for (name, song) in test_songs() {
        let score = exported(&song);
        for (track, part) in song.tracks().zip(score.all("part")) {
            let divisions = part.deep("divisions")[0].text.parse::<f64>().unwrap();
            assert_eq!(part.all("measure").count(), song.measure_count());
            for (index, bar) in part.all("measure").enumerate() {
                let place = format!("{name}, {}, bar {}", track.name(), index + 1);
                // The first staff's notes: when they start and how they sound.
                let mut found = BTreeSet::new();
                let (mut now, mut start) = (0_i64, 0_i64);
                for element in &bar.children {
                    match element.name.as_str() {
                        "backup" => now -= element.number("duration"),
                        "note" => {
                            if element.one("chord").is_none() {
                                start = now;
                                now += element.number("duration");
                            }
                            let tied = element.all("tie").any(|t| t.attributes["type"] == "stop");
                            if element.number("staff") == 1
                                && element.one("grace").is_none()
                                && !tied
                                && let Some(pitch) = midi(element)
                            {
                                #[allow(clippy::cast_precision_loss)]
                                let at = (start as f64 / divisions * 1000.0).round();
                                #[allow(clippy::cast_possible_truncation)]
                                found.insert((at as i64, pitch));
                            }
                        }
                        _ => {}
                    }
                    assert!(now >= 0, "{place}");
                }
                if track.is_percussion() {
                    continue;
                }
                let source = track.sounding_measure(MeasureIndex::new(index));
                let mut wanted = BTreeSet::new();
                for voice in track.measure(source).unwrap().voices() {
                    let mut at = 0.0;
                    for beat in voice.beats().filter(|beat| beat.kind() != BeatKind::Empty) {
                        if beat.is_grace() {
                            continue;
                        }
                        let notes = beat.notes().filter(|n| n.kind() != NoteKind::Tie);
                        for note in notes {
                            let pitch = track.written_pitch(&note).unwrap();
                            #[allow(clippy::cast_possible_truncation)]
                            wanted.insert(((at * 4000.0_f64).round() as i64, pitch.get().into()));
                        }
                        let length = beat.duration().unwrap();
                        #[allow(clippy::cast_precision_loss)]
                        let length = length.numerator() as f64 / length.denominator() as f64;
                        at += length;
                    }
                }
                assert_eq!(found, wanted, "{place}");
            }
        }
    }
}

#[test]
fn whatever_starts_ends_again() {
    for (name, song) in test_songs() {
        let score = exported(&song);
        for part in score.all("part") {
            for kind in [
                "tie",
                "tied",
                "tuplet",
                "slur",
                "slide",
                "dashes",
                "wedge",
                "octave-shift",
            ] {
                let mut open: BTreeMap<(String, String), i32> = BTreeMap::new();
                for bar in part.all("measure") {
                    for element in &bar.children {
                        let voice = element.text("voice").to_owned();
                        let staff = element.text("staff").to_owned();
                        let pitch = midi(element).filter(|_| kind.starts_with("tie"));
                        for sign in element.deep(kind) {
                            let number = sign.attributes.get("number");
                            let key = format!("{pitch:?} {number:?}");
                            let key = (format!("{voice}/{staff}"), key);
                            let count = open.entry(key).or_default();
                            *count += if sign.attributes["type"] == "stop" {
                                -1
                            } else {
                                1
                            };
                            assert!((-1..=1).contains(count), "{name}: {kind}");
                        }
                    }
                }
                assert!(
                    open.values().all(|count| *count == 0),
                    "{name}: {kind} {open:?}"
                );
            }
            let beams = part.deep("beam");
            let count = |what: &str| beams.iter().filter(|beam| beam.text == what).count();
            assert_eq!(count("begin"), count("end"), "{name}");
        }
    }
}

#[test]
fn a_guitar_has_a_notation_and_a_tab_staff_with_its_strings() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let score = exported(&song);
    let details = score.deep("staff-details");
    assert_eq!(details.len(), 1);
    assert_eq!(details[0].attributes["number"], "2");
    let lowest = details[0].one("staff-tuning").unwrap();
    assert_eq!(lowest.attributes["line"], "1");
    assert_eq!(
        (lowest.text("tuning-step"), lowest.text("tuning-octave")),
        ("E", "2")
    );
    assert_eq!(score.deep("clef-octave-change")[0].text, "-1");
    // The quarter rests of the empty bar, on each staff.
    assert_eq!(score.deep("rest").len(), 8);

    let track = gscore_model::TrackIndex::new(0);
    let _ = song
        .set_track_staves(track, gscore_model::TrackStaves::TAB_ONLY)
        .unwrap();
    let score = exported(&song);
    assert!(score.deep("staves").is_empty());
    assert_eq!(score.deep("sign")[0].text, "TAB");
}

#[test]
fn tempos_sections_and_text_are_written_and_escaped() {
    let mut song = testing::song(&[testing::GUITAR_6, testing::BASS_4], 2).unwrap();
    let bar = MeasureIndex::new(1);
    let title = "Verse <1> & \"more\"\u{1}";
    let _ = song
        .set_section(bar, title, gscore_model::Section::DEFAULT_COLOR)
        .unwrap();
    let _ = song.set_tempo_point(bar, 0.5, 90, true).unwrap();
    let _ = song.set_tempo_sign(bar, 0.5, "rit.", false).unwrap();
    let _ = song.set_tempo_point(bar, 0.75, 80, false).unwrap();
    let _ = song.set_tempo_sign(bar, 0.75, "", true).unwrap();
    let text = String::from_utf8(export_musicxml(&song).unwrap()).unwrap();
    // Once: they hold for every part.
    assert_eq!(text.matches("<rehearsal>").count(), 1);
    assert!(
        text.contains("Verse &lt;1&gt; &amp; &quot;more&quot;<"),
        "{text}"
    );
    let score = parse(text.as_bytes());
    let part = score.one("part").unwrap();
    let bar = part.all("measure").nth(1).unwrap();
    let marks: Vec<_> = bar
        .all("direction")
        .filter(|d| d.one("sound").is_some())
        .collect();
    assert_eq!(marks.len(), 1, "a hidden tempo is not drawn");
    assert_eq!(marks[0].deep("words")[0].text, "rit.");
    assert_eq!(marks[0].deep("per-minute")[0].text, "90");
    let sounds = bar.deep("sound");
    let tempos: Vec<_> = sounds
        .iter()
        .map(|sound| sound.attributes["tempo"].as_str())
        .collect();
    assert_eq!(tempos, ["90", "80"]);
}

#[test]
fn repeats_have_their_signs_and_a_song_without_tracks_is_refused() {
    let song =
        testing::song_with_repeats(3, &[(0, true, -1, 0), (1, false, 1, 1), (2, false, -1, 2)])
            .unwrap();
    let score = exported(&song);
    let signs: Vec<_> = score.deep("repeat");
    let directions: Vec<_> = signs
        .iter()
        .map(|s| s.attributes["direction"].as_str())
        .collect();
    assert_eq!(directions, ["forward", "backward"]);
    assert_eq!(signs[1].attributes["times"], "2");
    let endings = score.deep("ending");
    let endings: Vec<_> = endings
        .iter()
        .map(|e| {
            (
                e.attributes["number"].as_str(),
                e.attributes["type"].as_str(),
            )
        })
        .collect();
    let wanted = [
        ("1", "start"),
        ("1", "stop"),
        ("2", "start"),
        ("2", "discontinue"),
    ];
    assert_eq!(endings, wanted);
    assert!(export_musicxml(&testing::empty()).is_err());
}
