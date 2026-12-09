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
    for needed in ["ConcertPitch", "TransposedPitch", "String", "Fret", "Midi"] {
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
