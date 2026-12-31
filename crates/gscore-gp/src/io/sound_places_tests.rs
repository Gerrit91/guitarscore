//! Sound changes inside a bar, against the positions Guitar Pro 7 writes.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::io::{Cursor, Read as _, Write as _};

use crate::Song;
use crate::model::{SoundEntry, SoundSwitch};

/// A song whose first track changes its sound at `position` of its second bar, which lasts
/// `beats` of `note`.
fn song(position: f32, beats: i8, note: u16) -> Song {
    let mut song = Song::default();
    song.read_gp(include_bytes!("../../../../testdata/basic/note_lengths.gp"))
        .unwrap();
    song.tracks[0].sound_entries = ["Clean", "Lead"]
        .map(|name| SoundEntry {
            name: name.to_owned(),
            path: "Stringed/Electric Guitars/Clean Guitar".to_owned(),
            role: Some("User".to_owned()),
            program: Some(27),
            ..SoundEntry::default()
        })
        .to_vec();
    let time = &mut song.measure_headers[1].time_signature;
    time.numerator = beats;
    time.denominator.value = note;
    song.tracks[0].measures[1].sound_switches = vec![SoundSwitch {
        position,
        sound: 1,
        value: None,
    }];
    song
}

fn read(bytes: &[u8]) -> Song {
    let mut song = Song::default();
    song.read_gp(bytes).unwrap();
    song
}

fn places(song: &Song) -> Vec<f32> {
    let switches = song.tracks[0].measures[1].sound_switches.iter();
    switches.map(|switch| switch.position).collect()
}

/// The archive `bytes` with `change` applied to the entry `name`; without it for `None`.
fn with_entry(bytes: &[u8], name: &str, change: impl Fn(String) -> Option<String>) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if entry_name == name {
            match change(String::from_utf8(content).unwrap()) {
                Some(changed) => content = changed.into_bytes(),
                None => continue,
            }
        }
        if entry_name.ends_with('/') {
            continue;
        }
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(entry_name, options).unwrap();
        out.write_all(&content).unwrap();
    }
    out.finish().unwrap().into_inner()
}

const SCORE: &str = "Content/score.gpif";
const MARK: &str = super::super::gpx::writer_mark::WRITER_MARK;

#[test]
fn a_change_inside_a_bar_is_written_in_quarter_notes() {
    for (position, beats, note, written) in [
        (0.875, 4, 4, "3.5"),
        (0.25, 4, 4, "1"),
        (0.5, 6, 8, "1.5"),
        (0.0, 4, 4, "0"),
    ] {
        let song = song(position, beats, note);
        let xml = song.write_gpif().unwrap();
        let place = format!("<Bar>1</Bar><Position>{written}</Position>");
        let compact: String = xml.split_whitespace().collect();
        assert!(compact.contains(&place), "{position} of {beats}/{note}");
        assert_eq!(places(&read(&song.write_gp().unwrap())), [position]);
    }
}

/// Two changes on beats 2 and 3 both used to land at the end of the bar.
#[test]
fn guitar_pros_changes_on_two_beats_stay_apart() {
    let mut song = song(0.25, 4, 4);
    let back = SoundSwitch {
        position: 0.5,
        sound: 0,
        value: None,
    };
    song.tracks[0].measures[1].sound_switches.push(back);
    // Guitar Pro drops our mark.
    let bytes = with_entry(&song.write_gp().unwrap(), MARK, |_| None);
    let read_back = read(&bytes);
    assert_eq!(places(&read_back), [0.25, 0.5]);
    assert_eq!(places(&read(&read_back.write_gp().unwrap())), [0.25, 0.5]);
}

/// Our saves up to 2026-12-28 wrote fractions: what was set there stays where it was heard.
#[test]
fn an_older_save_of_ours_keeps_its_places() {
    let bytes = song(0.5, 3, 4).write_gp().unwrap();
    let bytes = with_entry(&bytes, MARK, |_| {
        Some("Written by GuitarScore.\n".to_owned())
    });
    let bytes = with_entry(&bytes, SCORE, |xml| {
        assert!(xml.contains("<Position>1.5</Position>"));
        Some(xml.replace("<Position>1.5</Position>", "<Position>0.5</Position>"))
    });
    let old = read(&bytes);
    assert_eq!(places(&old), [0.5]);
    assert_eq!(places(&read(&old.write_gp().unwrap())), [0.5]);
}
