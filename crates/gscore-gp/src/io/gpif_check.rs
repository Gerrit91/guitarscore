//! GuitarScore addition: what in a GP7 `score.gpif` we write would make Guitar Pro 7 show
//! empty bars, an unknown instrument, or crash.
//!
//! The rules come from checks in Guitar Pro 7 (2026-12-04: a track without an articulation
//! table, notes without an articulation or a written pitch, ids with gaps) and from what
//! alphaTab's and oxiguitar's GP7 writers note (every track has a sound; every note its
//! string and fret). A save is meant to pass all of them; tests run the check on every
//! test file of every format we read.

use std::collections::HashMap;

use crate::io::gpif_share::{Child, Node, parse_xml};

/// The problems in `xml` (empty when there is none) that Guitar Pro 7 is known to fail on.
pub fn guitar_pro_problems(xml: &str) -> Vec<String> {
    let root = match parse_xml(xml) {
        Ok(root) => root,
        Err(error) => return vec![format!("the XML cannot be read: {error}")],
    };
    let mut problems = Vec::new();
    let collection = |name: &str| -> Vec<&Node> {
        child(&root, name).map_or_else(Vec::new, |node| elements(node).collect())
    };
    let mut ids: HashMap<&str, HashMap<String, &Node>> = HashMap::new();
    for (name, tag) in [
        ("Bars", "Bar"),
        ("Voices", "Voice"),
        ("Beats", "Beat"),
        ("Notes", "Note"),
        ("Rhythms", "Rhythm"),
    ] {
        let mut by_id = HashMap::new();
        for (index, node) in collection(name).into_iter().enumerate() {
            let id = attr(node, "id").unwrap_or_default();
            if id != index.to_string() {
                problems.push(format!(
                    "{tag} {index} has the id {id:?}: Guitar Pro numbers them without gaps"
                ));
            }
            by_id.insert(id.to_owned(), node);
        }
        ids.insert(tag, by_id);
    }
    let lookup = |tag: &str, id: &str| ids.get(tag).and_then(|by_id| by_id.get(id)).copied();

    // Tracks: a sound, an instrument set with articulations, fret counts in range.
    let tracks = collection("Tracks");
    let mut articulations = Vec::new();
    let mut staves_per_track = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        let count = child(track, "InstrumentSet").map_or(0, |set| count_named(set, "Articulation"));
        if count == 0 {
            problems.push(format!(
                "track {index} has no articulation table: Guitar Pro shows its bars empty"
            ));
        }
        articulations.push(count);
        let sounds = child(track, "Sounds").map_or(0, |sounds| elements(sounds).count());
        if sounds == 0 {
            problems.push(format!(
                "track {index} has no sound: Guitar Pro shows its instrument as unknown"
            ));
        }
        let staves = child(track, "Staves").map_or(0, |staves| elements(staves).count());
        staves_per_track.push(staves.max(1));
        for property in descendants(track).filter(|node| node.name == "Property") {
            if attr(property, "name") == Some("FretCount") {
                let frets: u32 = text_of(property, "Number").parse().unwrap_or(0);
                if !(1..=36).contains(&frets) {
                    problems.push(format!("track {index} has {frets} frets"));
                }
            }
        }
    }

    // The bars of each master bar, staff by staff, track by track.
    let staff_track: Vec<usize> = staves_per_track
        .iter()
        .enumerate()
        .flat_map(|(track, staves)| std::iter::repeat_n(track, *staves))
        .collect();
    for (bar_index, master) in collection("MasterBars").into_iter().enumerate() {
        let bars: Vec<String> = text_of(master, "Bars")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if bars.len() != staff_track.len() {
            problems.push(format!(
                "master bar {bar_index} lists {} bars for {} staves",
                bars.len(),
                staff_track.len()
            ));
        }
        for (staff, bar_id) in bars.iter().enumerate() {
            let track = staff_track.get(staff).copied().unwrap_or(0);
            let Some(bar) = lookup("Bar", bar_id) else {
                problems.push(format!(
                    "master bar {bar_index} names a missing bar {bar_id}"
                ));
                continue;
            };
            for voice_id in text_of(bar, "Voices").split_whitespace() {
                if voice_id == "-1" {
                    continue;
                }
                let Some(voice) = lookup("Voice", voice_id) else {
                    problems.push(format!("bar {bar_id} names a missing voice {voice_id}"));
                    continue;
                };
                for beat_id in text_of(voice, "Beats").split_whitespace() {
                    let Some(beat) = lookup("Beat", beat_id) else {
                        problems.push(format!("voice {voice_id} names a missing beat {beat_id}"));
                        continue;
                    };
                    let rhythm = child(beat, "Rhythm").and_then(|rhythm| attr(rhythm, "ref"));
                    if rhythm.and_then(|id| lookup("Rhythm", id)).is_none() {
                        problems.push(format!("beat {beat_id} has no rhythm"));
                    }
                    for note_id in text_of(beat, "Notes").split_whitespace() {
                        let Some(note) = lookup("Note", note_id) else {
                            problems.push(format!("beat {beat_id} names a missing note {note_id}"));
                            continue;
                        };
                        check_note(
                            note,
                            note_id,
                            articulations.get(track).copied(),
                            &mut problems,
                        );
                    }
                }
            }
        }
    }
    problems
}

/// A note's articulation, written pitch, string and fret.
fn check_note(note: &Node, id: &str, articulations: Option<usize>, problems: &mut Vec<String>) {
    let articulation: Option<usize> = child(note, "InstrumentArticulation")
        .map(|node| text(node).trim().to_owned())
        .and_then(|text| text.parse().ok());
    match (articulation, articulations) {
        (None, _) => problems.push(format!(
            "note {id} has no articulation: Guitar Pro crashes on such a drum note"
        )),
        (Some(index), Some(count)) if index >= count => problems.push(format!(
            "note {id} plays articulation {index} of a table of {count}"
        )),
        _ => {}
    }
    let properties: Vec<&str> = descendants(note)
        .filter(|node| node.name == "Property")
        .filter_map(|node| attr(node, "name"))
        .collect();
    for needed in ["ConcertPitch", "TransposedPitch", "String", "Fret"] {
        if !properties.contains(&needed) {
            problems.push(format!(
                "note {id} has no {needed}: Guitar Pro shows its bar empty"
            ));
        }
    }
}

fn elements(node: &Node) -> impl Iterator<Item = &Node> {
    node.children.iter().filter_map(|child| match child {
        Child::Node(node) => Some(node),
        Child::Text(_) => None,
    })
}

fn child<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    elements(node).find(|child| child.name == name)
}

fn descendants(node: &Node) -> Box<dyn Iterator<Item = &Node> + '_> {
    Box::new(elements(node).flat_map(|child| std::iter::once(child).chain(descendants(child))))
}

fn count_named(node: &Node, name: &str) -> usize {
    descendants(node).filter(|child| child.name == name).count()
}

fn attr<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    node.attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn text(node: &Node) -> String {
    node.children
        .iter()
        .filter_map(|child| match child {
            Child::Text(text) => Some(text.as_str()),
            Child::Node(_) => None,
        })
        .collect()
}

/// The text of the first descendant named `name` (empty when there is none).
fn text_of(node: &Node, name: &str) -> String {
    descendants(node)
        .find(|child| child.name == name)
        .map(text)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Reads a test file by its extension.
    fn read(path: &std::path::Path) -> Option<crate::model::Song> {
        let bytes = std::fs::read(path).ok()?;
        let mut song = crate::model::Song::default();
        let read = match path.extension()?.to_str()? {
            "gp3" => song.read_gp3(&bytes),
            "gp4" => song.read_gp4(&bytes),
            "gp5" => song.read_gp5(&bytes),
            "gp" => song.read_gp(&bytes),
            "gpx" => song.read_gpx(&bytes),
            "mid" => song.read_midi(&bytes),
            _ => return None,
        };
        read.ok().map(|()| song)
    }

    /// The `score.gpif` of `song` saved as `.gp`, as Save writes it (shared).
    fn saved_gpif(song: &crate::model::Song) -> Option<String> {
        let bytes = song.write_gp().ok()?;
        let mut archive = crate::io::archive::open(&bytes, "GP7 file").ok()?;
        let xml = crate::io::archive::read(&mut archive, "Content/score.gpif", u64::MAX, "gpif")
            .ok()??;
        String::from_utf8(xml).ok()
    }

    /// Every test file of every format we read, saved as GP7, passes the check.
    #[test]
    fn every_test_file_saves_as_a_file_guitar_pro_opens() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/basic");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let Some(song) = read(&path) else {
                continue;
            };
            let xml = saved_gpif(&song).unwrap();
            assert!(xml.len() < song.write_gpif().unwrap().len() || xml.len() < 2_000);
            let problems = guitar_pro_problems(&xml);
            assert!(problems.is_empty(), "{}: {problems:?}", path.display());
            checked += 1;
        }
        assert!(checked >= 20, "only {checked} files checked");
    }

    /// Runs the check on every file below `GSCORE_GP_CHECK_DIR` (a local collection that is
    /// not in the repository) and prints what fails, grouped by problem.
    #[test]
    #[ignore = "needs GSCORE_GP_CHECK_DIR, a folder of songs"]
    #[allow(clippy::print_stdout)]
    fn a_folder_of_songs_saves_as_files_guitar_pro_opens() {
        let root = std::env::var("GSCORE_GP_CHECK_DIR").unwrap();
        let mut folders = vec![std::path::PathBuf::from(root)];
        let mut kinds: std::collections::BTreeMap<String, (usize, String)> =
            std::collections::BTreeMap::new();
        let (mut checked, mut failed) = (0_usize, 0_usize);
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let Some(song) = std::panic::catch_unwind(|| read(&path)).ok().flatten() else {
                    continue;
                };
                let Some(xml) = saved_gpif(&song) else {
                    continue;
                };
                checked += 1;
                let problems = guitar_pro_problems(&xml);
                if !problems.is_empty() {
                    failed += 1;
                }
                let mut seen = std::collections::BTreeSet::new();
                for problem in problems {
                    let kind: String = problem
                        .chars()
                        .map(|c| if c.is_ascii_digit() { 'N' } else { c })
                        .collect();
                    if seen.insert(kind.clone()) {
                        let entry = kinds.entry(kind).or_insert((0, path.display().to_string()));
                        entry.0 += 1;
                    }
                }
            }
        }
        println!("{checked} file(s) checked, {failed} with problems");
        for (kind, (files, example)) in &kinds {
            println!("{files:>6} file(s): {kind}  (e.g. {example})");
        }
        assert_eq!(failed, 0);
    }

    #[test]
    fn a_note_without_articulation_or_pitch_is_found() {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/multi_staff.gp"
        ));
        let mut song = crate::model::Song::default();
        song.read_gp(bytes).unwrap();
        let xml = song.write_gpif().unwrap();
        assert_eq!(guitar_pro_problems(&xml), Vec::<String>::new());
        let broken = xml
            .replacen("<InstrumentArticulation>0</InstrumentArticulation>", "", 1)
            .replacen(
                "<Property name=\"ConcertPitch\">",
                "<Property name=\"Other\">",
                1,
            )
            .replacen("<Sounds>", "<Ignored>", 1)
            .replacen("</Sounds>", "</Ignored>", 1);
        let problems = guitar_pro_problems(&broken);
        assert!(
            problems.iter().any(|p| p.contains("no articulation")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("no ConcertPitch")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("no sound")),
            "{problems:?}"
        );
    }
}
