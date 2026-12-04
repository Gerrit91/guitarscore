//! Share links: a song as one compact URL-fragment payload.
//!
//! The payload is the GPIF XML of a Guitar Pro 7+ save with identical Rhythms, Notes,
//! Beats, Voices and Bars written once, then Brotli-compressed. A link therefore carries
//! the score and GuitarScore's own state in the notes, never a recording or other audio.
//!
//! The first byte says which format the rest is in, so it can change later. Reading caps
//! both the fragment and the decompressed XML: a link is input from a stranger.

use std::collections::HashMap;
use std::io::{Read, Write};

use gscore_model::{Song, interop};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::contain::contain;
use crate::error::IoError;
use crate::format::FileFormat;
use crate::import::Imported;

/// The share format this build writes and reads.
const SHARE_VERSION: u8 = 1;
/// The largest URL fragment accepted: a link longer than this is refused before it is
/// decompressed.
pub const MAX_SHARE_BYTES: usize = 2 * 1024 * 1024;
/// The largest XML a fragment may decompress to. A real band score is far below it.
const MAX_SHARE_XML_BYTES: usize = 64 * 1024 * 1024;

/// The song as a share-link payload (version byte and compressed GPIF XML).
pub fn share_bytes(song: &Song) -> Result<Vec<u8>, IoError> {
    let xml = interop::as_gp(song)
        .write_gpif()
        .map_err(|error| IoError::Share(format!("the song could not be written: {error:?}")))?;
    let shared = share_xml(&xml)?;
    let mut out = Vec::new();
    out.push(SHARE_VERSION);
    {
        let mut compressor = brotli::CompressorWriter::new(&mut out, 4096, 11, 24);
        compressor.write_all(shared.as_bytes()).map_err(|error| {
            IoError::Share(format!("the song could not be compressed: {error}"))
        })?;
        compressor.flush().map_err(|error| {
            IoError::Share(format!("the song could not be compressed: {error}"))
        })?;
    }
    Ok(out)
}

/// Reads a share-link payload back into a song.
pub fn import_shared_bytes(bytes: &[u8]) -> Result<Imported, IoError> {
    if bytes.len() > MAX_SHARE_BYTES {
        return Err(IoError::Share(format!(
            "the link is {} bytes; the limit is {MAX_SHARE_BYTES}",
            bytes.len()
        )));
    }
    let (&version, compressed) = bytes
        .split_first()
        .ok_or_else(|| IoError::Share("the link is empty; it holds no song".to_owned()))?;
    if version != SHARE_VERSION {
        return Err(IoError::Share(format!(
            "the link uses share format {version}, which this build does not know"
        )));
    }
    let mut xml = Vec::new();
    let limit = u64::try_from(MAX_SHARE_XML_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    brotli::Decompressor::new(compressed, 4096)
        .take(limit)
        .read_to_end(&mut xml)
        .map_err(|error| IoError::Share(format!("the link is damaged: {error}")))?;
    if xml.len() > MAX_SHARE_XML_BYTES {
        return Err(IoError::Share(format!(
            "the link unpacks to more than {MAX_SHARE_XML_BYTES} bytes"
        )));
    }
    let xml = std::str::from_utf8(&xml)
        .map_err(|error| IoError::Share(format!("the link is not UTF-8: {error}")))?;
    let gp_song = contain(FileFormat::Gp, "shared-song parser", || {
        let mut song = gscore_gp::Song::default();
        song.read_gpif_xml(xml).map(|()| song)
    })?;
    let song = interop::from_gp(gp_song).map_err(IoError::InvalidSong)?;
    log::info!(
        target: "gscore_io::share",
        "read a shared song: {} track(s), {} measure(s)",
        song.track_count(),
        song.measure_count()
    );
    Ok(Imported {
        song,
        format: FileFormat::Gp,
    })
}

/// The sharing pass on GPIF XML: minify and write identical Rhythms, Notes, Beats, Voices
/// and Bars once, remapping the id lists that refer to them.
fn share_xml(xml: &str) -> Result<String, IoError> {
    let mut root = parse_xml(xml)?;
    let mut remaps: HashMap<String, HashMap<String, String>> = HashMap::new();
    for (collection, tag) in [
        ("Rhythms", "Rhythm"),
        ("Notes", "Note"),
        ("Beats", "Beat"),
        ("Voices", "Voice"),
        ("Bars", "Bar"),
    ] {
        dedupe_collection(&mut root, collection, tag, &mut remaps);
    }
    if let Some(bars) = remaps.get("Bar")
        && let Some(master_bars) = child_mut(&mut root, "MasterBars")
    {
        for child in &mut master_bars.children {
            if let Child::Node(node) = child {
                remap_child_text(node, "Bars", bars);
            }
        }
    }
    Ok(serialize(&root))
}

/// One XML element, enough for GPIF (no namespaces or comments in our own output).
struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

/// A child: an element or its escaped text.
enum Child {
    Node(Node),
    Text(String),
}

/// Parses our own GPIF output into [`Node`]s, preserving escaped text and attributes.
fn parse_xml(xml: &str) -> Result<Node, IoError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| IoError::Share(format!("the saved song is not XML: {error}")))?;
        match event {
            Event::Start(start) => stack.push(start_node(&start)?),
            Event::Empty(start) => append_node(&mut stack, &mut root, start_node(&start)?)?,
            Event::End(_) => {
                let node = stack.pop().ok_or_else(|| {
                    IoError::Share("the saved song has an unexpected closing tag".to_owned())
                })?;
                append_node(&mut stack, &mut root, node)?;
            }
            Event::Text(text) => push_text(&mut stack, text.into_inner().into_owned()),
            Event::GeneralRef(reference) => {
                push_text(&mut stack, format!("&{};", reference.as_ref()));
            }
            Event::CData(data) => {
                push_text(&mut stack, format!("<![CDATA[{}]]>", data.into_inner()))
            }
            Event::Eof => break,
            // The declaration and anything else we never write are not part of the song.
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    if !stack.is_empty() {
        return Err(IoError::Share(
            "the saved song ends inside an element".to_owned(),
        ));
    }
    root.ok_or_else(|| IoError::Share("the saved song is empty".to_owned()))
}

/// One start tag as a node without children.
fn start_node(start: &quick_xml::events::BytesStart<'_>) -> Result<Node, IoError> {
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|error| {
            IoError::Share(format!("the saved song has a broken attribute: {error}"))
        })?;
        attrs.push((attr.key.as_ref().to_owned(), attr.value.into_owned()));
    }
    Ok(Node {
        name: start.name().as_ref().to_owned(),
        attrs,
        children: Vec::new(),
    })
}

/// Adds a finished node to its parent, or makes it the root.
fn append_node(stack: &mut [Node], root: &mut Option<Node>, node: Node) -> Result<(), IoError> {
    match stack.last_mut() {
        Some(parent) => {
            parent.children.push(Child::Node(node));
            Ok(())
        }
        None if root.is_none() => {
            *root = Some(node);
            Ok(())
        }
        None => Err(IoError::Share(
            "the saved song has more than one root element".to_owned(),
        )),
    }
}

/// Appends text to the element being read; text outside the root is only the newline
/// around the XML declaration.
fn push_text(stack: &mut [Node], text: String) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(Child::Text(text));
    }
}

/// Writes identical elements of one collection once and records how their ids were
/// remapped for the collections that refer to them.
fn dedupe_collection(
    root: &mut Node,
    collection: &str,
    tag: &str,
    remaps: &mut HashMap<String, HashMap<String, String>>,
) {
    let Some(coll) = child_mut(root, collection) else {
        return;
    };
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut remap: HashMap<String, String> = HashMap::new();
    let mut kept = Vec::new();
    for child in std::mem::take(&mut coll.children) {
        let Child::Node(mut node) = child else {
            continue;
        };
        apply_child_remaps(&mut node, tag, remaps);
        let Some(id) = take_attr(&mut node, "id") else {
            kept.push(Child::Node(node));
            continue;
        };
        let key = serialize(&node);
        if let Some(first) = seen.get(&key) {
            remap.insert(id, first.clone());
        } else {
            seen.insert(key, id.clone());
            node.attrs.push(("id".to_owned(), id));
            kept.push(Child::Node(node));
        }
    }
    coll.children = kept;
    remaps.insert(tag.to_owned(), remap);
}

/// Applies the id maps of the collections `tag`'s children refer to.
fn apply_child_remaps(
    node: &mut Node,
    tag: &str,
    remaps: &HashMap<String, HashMap<String, String>>,
) {
    match tag {
        "Beat" => {
            if let Some(map) = remaps.get("Rhythm") {
                remap_child_attr(node, "Rhythm", "ref", map);
            }
            if let Some(map) = remaps.get("Note") {
                remap_child_text(node, "Notes", map);
            }
        }
        "Voice" => {
            if let Some(map) = remaps.get("Beat") {
                remap_child_text(node, "Beats", map);
            }
        }
        "Bar" => {
            if let Some(map) = remaps.get("Voice") {
                remap_child_text(node, "Voices", map);
            }
        }
        _ => {}
    }
}

/// Rewrites a space-separated id list in a child element.
fn remap_child_text(node: &mut Node, child: &str, map: &HashMap<String, String>) {
    if map.is_empty() {
        return;
    }
    let Some(child) = child_mut(node, child) else {
        return;
    };
    for part in &mut child.children {
        if let Child::Text(text) = part {
            *text = text
                .split_whitespace()
                .map(|id| map.get(id).map_or(id, String::as_str))
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
}

/// Rewrites one id attribute of a child element.
fn remap_child_attr(node: &mut Node, child: &str, attr: &str, map: &HashMap<String, String>) {
    if map.is_empty() {
        return;
    }
    let Some(child) = child_mut(node, child) else {
        return;
    };
    if let Some((_, value)) = child.attrs.iter_mut().find(|(key, _)| key == attr)
        && let Some(new) = map.get(value)
    {
        *value = new.clone();
    }
}

/// The first child element named `name`.
fn child_mut<'a>(node: &'a mut Node, name: &str) -> Option<&'a mut Node> {
    node.children.iter_mut().find_map(|child| match child {
        Child::Node(node) if node.name == name => Some(node),
        _ => None,
    })
}

/// Takes an attribute out, keeping the rest in order.
fn take_attr(node: &mut Node, name: &str) -> Option<String> {
    let index = node.attrs.iter().position(|(key, _)| key == name)?;
    Some(node.attrs.remove(index).1)
}

/// Serializes a node compactly; escaped text and attribute values are kept as they were.
fn serialize(node: &Node) -> String {
    let mut out = String::new();
    write_node(node, &mut out);
    out
}

fn write_node(node: &Node, out: &mut String) {
    out.push('<');
    out.push_str(&node.name);
    for (key, value) in &node.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(value);
        out.push('"');
    }
    if node.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for child in &node.children {
        match child {
            Child::Node(node) => write_node(node, out),
            Child::Text(text) => out.push_str(text),
        }
    }
    out.push_str("</");
    out.push_str(&node.name);
    out.push('>');
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use gscore_model::differences;

    use super::*;
    use crate::import_guitar_pro_from_bytes;

    fn test_song() -> Song {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/note_lengths.gp"
        ));
        import_guitar_pro_from_bytes(bytes).unwrap().song
    }

    #[test]
    fn a_song_round_trips_through_a_share_link() {
        let song = test_song();
        let payload = share_bytes(&song).unwrap();
        let read = import_shared_bytes(&payload).unwrap();
        assert!(differences(&song, &read.song).is_empty());
        assert_eq!(read.format, FileFormat::Gp);
    }

    /// The test songs, as their bytes (the core crate opens no files).
    fn test_songs() -> [(&'static str, &'static [u8]); 6] {
        [
            (
                "basic/staff.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/staff.gp"
                )),
            ),
            (
                "basic/advanced_ornaments.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/advanced_ornaments.gp"
                )),
            ),
            (
                "basic/note_lengths.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/note_lengths.gp"
                )),
            ),
            (
                "basic/multi_staff.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/multi_staff.gp"
                )),
            ),
            (
                "basic/steel_guitar_dadgad.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/steel_guitar_dadgad.gp"
                )),
            ),
            (
                "basic/ornaments.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/ornaments.gp"
                )),
            ),
        ]
    }

    #[test]
    fn every_test_song_round_trips_through_a_share_link() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let payload = share_bytes(&song).unwrap();
            let read = import_shared_bytes(&payload).unwrap();
            assert!(
                differences(&song, &read.song).is_empty(),
                "{name}: {:?}",
                differences(&song, &read.song)
            );
        }
    }

    #[test]
    #[ignore = "prints the link sizes of the test songs"]
    fn share_sizes_of_the_test_songs() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let payload = share_bytes(&song).unwrap();
            println!(
                "{name}: {} gp bytes -> {} payload bytes, ~{} link characters",
                bytes.len(),
                payload.len(),
                payload.len().saturating_mul(4).div_ceil(3)
            );
        }
    }

    #[test]
    fn a_damaged_or_unknown_link_is_refused() {
        assert!(import_shared_bytes(&[]).is_err());
        assert!(import_shared_bytes(&[SHARE_VERSION]).is_err());
        assert!(import_shared_bytes(&[99, 1, 2, 3]).is_err());
        let mut too_big = vec![SHARE_VERSION];
        too_big.resize(MAX_SHARE_BYTES.saturating_add(1), 0);
        assert!(import_shared_bytes(&too_big).is_err());
    }

    #[test]
    fn the_shared_payload_is_a_small_fraction_of_the_song() {
        let song = test_song();
        let payload = share_bytes(&song).unwrap();
        let gp = crate::export_to_bytes(&song, FileFormat::Gp).unwrap();
        assert!(
            payload.len() < gp.len(),
            "{} bytes shared vs {} bytes as .gp",
            payload.len(),
            gp.len()
        );
    }
}
