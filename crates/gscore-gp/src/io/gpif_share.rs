//! Identical GPIF elements written once (GuitarScore addition).
//!
//! The GPIF writer gives every beat its own `<Rhythm>` and writes every note and beat out
//! even where a riff repeats; Guitar Pro's own files refer to identical ones by id. This
//! pass does the same on the written XML, so a saved file (and a share link, which also
//! shares Voices and Bars) holds each repeated element once.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::io::error::{GpError, GpResult};

/// Which identical GPIF elements [`share_identical`] writes once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    /// Rhythms, Notes and Beats: what Guitar Pro's own files share, so Guitar Pro reads
    /// the result as one of its own (Save).
    GuitarPro,
    /// Also Voices and Bars: smallest, for GuitarScore's own reader only (share links).
    All,
}

/// GPIF XML with identical elements written once, the id lists that refer to them
/// remapped. Identical means equal apart from the id, after their own children were
/// shared. The XML declaration is kept; the rest is written as read.
pub fn share_identical(xml: &str, sharing: Sharing) -> GpResult<String> {
    let mut root = parse_xml(xml)?;
    let mut remaps: HashMap<String, HashMap<String, String>> = HashMap::new();
    let all = [
        ("Rhythms", "Rhythm"),
        ("Notes", "Note"),
        ("Beats", "Beat"),
        ("Voices", "Voice"),
        ("Bars", "Bar"),
    ];
    let count = match sharing {
        Sharing::GuitarPro => 3,
        Sharing::All => all.len(),
    };
    for (collection, tag) in all.iter().take(count) {
        dedupe_collection(&mut root, collection, tag, &mut remaps);
    }
    // The collections not shared still refer to the ones that were.
    for (collection, tag) in all.iter().skip(count) {
        if let Some(coll) = child_mut(&mut root, collection) {
            for child in &mut coll.children {
                if let Child::Node(node) = child {
                    apply_child_remaps(node, tag, &remaps);
                }
            }
        }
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
    let trimmed = xml.trim_start();
    let declaration = if trimmed.starts_with("<?xml") {
        trimmed.split_inclusive("?>").next().unwrap_or_default()
    } else {
        ""
    };
    Ok(format!("{declaration}{}", serialize(&root)))
}

/// GPIF XML with every shared element written out once per reference: the opposite of
/// [`share_identical`], for counting what a file holds however it shares (the save audit).
pub(crate) fn unshare(xml: &str) -> GpResult<String> {
    let mut root = parse_xml(xml)?;
    // Top down, so a copied bar's voices are copied in turn.
    expand(&mut root, ("MasterBars", "Bars"), "Bars", List::Text);
    expand(&mut root, ("Bars", "Voices"), "Voices", List::Text);
    expand(&mut root, ("Voices", "Beats"), "Beats", List::Text);
    expand(&mut root, ("Beats", "Notes"), "Notes", List::Text);
    expand(&mut root, ("Beats", "Rhythm"), "Rhythms", List::RefAttr);
    Ok(serialize(&root))
}

/// How a parent names its children: an id list as the text of a child element, or a `ref`
/// attribute on it.
#[derive(Clone, Copy)]
enum List {
    Text,
    RefAttr,
}

/// Gives every reference from the elements of collection `parents.0` (through their child
/// `parents.1`) to collection `children` its own element: the first reference keeps the
/// element, every further one gets a copy with a new id.
fn expand(root: &mut Node, parents: (&str, &str), children: &str, list: List) {
    let Some(pool) = child_mut(root, children) else {
        return;
    };
    let mut by_id: HashMap<String, Node> = HashMap::new();
    let mut next = 0_u64;
    for child in &pool.children {
        if let Child::Node(node) = child
            && let Some((_, id)) = node.attrs.iter().find(|(key, _)| key == "id")
        {
            next = next.max(id.parse::<u64>().map_or(0, |id| id.saturating_add(1)));
            by_id.insert(id.clone(), node.clone());
        }
    }
    let mut used = std::collections::HashSet::new();
    let mut copies = Vec::new();
    let mut copy_of = |id: &str| -> String {
        if !by_id.contains_key(id) || used.insert(id.to_owned()) {
            return id.to_owned();
        }
        let Some(mut node) = by_id.get(id).cloned() else {
            return id.to_owned();
        };
        let new = next.to_string();
        next = next.saturating_add(1);
        let _ = take_attr(&mut node, "id");
        node.attrs.insert(0, ("id".to_owned(), new.clone()));
        copies.push(Child::Node(node));
        new
    };
    let Some(owners) = child_mut(root, parents.0) else {
        return;
    };
    for owner in &mut owners.children {
        let Child::Node(owner) = owner else {
            continue;
        };
        let Some(holder) = child_mut(owner, parents.1) else {
            continue;
        };
        match list {
            List::Text => {
                for part in &mut holder.children {
                    if let Child::Text(text) = part {
                        *text = text
                            .split_whitespace()
                            .map(|id| {
                                if id == "-1" {
                                    id.to_owned()
                                } else {
                                    copy_of(id)
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                    }
                }
            }
            List::RefAttr => {
                if let Some((_, value)) = holder.attrs.iter_mut().find(|(key, _)| key == "ref") {
                    let new = copy_of(value);
                    if new != *value {
                        *value = new;
                        holder.raw = None;
                    }
                }
            }
        }
    }
    if let Some(pool) = child_mut(root, children) {
        pool.children.extend(copies);
    }
}

/// One XML element, enough for GPIF (no namespaces or comments in our own output).
#[derive(Clone)]
pub(crate) struct Node {
    pub(crate) name: String,
    pub(crate) attrs: Vec<(String, String)>,
    pub(crate) children: Vec<Child>,
    /// The start tag's text between `<` and `>` (or `/>`) as written, kept while the
    /// attributes are unchanged: the pass changes nothing it does not share (`<Effect />`
    /// stays so, as Guitar Pro wrote it).
    raw: Option<String>,
    /// Written as an empty-element tag (`<a/>`), not as a start and an end tag.
    empty: bool,
}

/// A child: an element or its escaped text.
#[derive(Clone)]
pub(crate) enum Child {
    Node(Node),
    Text(String),
}

/// Parses our own GPIF output into [`Node`]s, preserving escaped text and attributes.
pub(crate) fn parse_xml(xml: &str) -> Result<Node, GpError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| GpError::from(format!("the saved song is not XML: {error}")))?;
        match event {
            Event::Start(start) => stack.push(start_node(&start, false)?),
            Event::Empty(start) => {
                append_node(&mut stack, &mut root, start_node(&start, true)?)?;
            }
            Event::End(_) => {
                let node = stack.pop().ok_or_else(|| {
                    GpError::from("the saved song has an unexpected closing tag".to_owned())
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
        return Err(GpError::from(
            "the saved song ends inside an element".to_owned(),
        ));
    }
    root.ok_or_else(|| GpError::from("the saved song is empty".to_owned()))
}

/// One start tag as a node without children.
fn start_node(start: &quick_xml::events::BytesStart<'_>, empty: bool) -> Result<Node, GpError> {
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|error| {
            GpError::from(format!("the saved song has a broken attribute: {error}"))
        })?;
        attrs.push((attr.key.as_ref().to_owned(), attr.value.into_owned()));
    }
    Ok(Node {
        name: start.name().as_ref().to_owned(),
        attrs,
        children: Vec::new(),
        raw: Some(start[..].to_owned()),
        empty,
    })
}

/// Adds a finished node to its parent, or makes it the root.
fn append_node(stack: &mut [Node], root: &mut Option<Node>, node: Node) -> Result<(), GpError> {
    match stack.last_mut() {
        Some(parent) => {
            parent.children.push(Child::Node(node));
            Ok(())
        }
        None if root.is_none() => {
            *root = Some(node);
            Ok(())
        }
        None => Err(GpError::from(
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
    // The kept elements are numbered 0, 1, 2, … in order, as in Guitar Pro's own files
    // (Guitar Pro 7 refuses a file whose ids have gaps).
    let mut next = 0_usize;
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
            let dense = next.to_string();
            next = next.saturating_add(1);
            seen.insert(key, dense.clone());
            remap.insert(id, dense.clone());
            node.attrs.insert(0, ("id".to_owned(), dense));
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
        child.raw = None;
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
    node.raw = None;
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
    match &node.raw {
        Some(raw) => out.push_str(raw),
        None => {
            out.push_str(&node.name);
            for (key, value) in &node.attrs {
                out.push(' ');
                out.push_str(key);
                out.push_str("=\"");
                out.push_str(value);
                out.push('"');
            }
        }
    }
    if node.empty {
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
    #![allow(clippy::unwrap_used)]

    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<GPIF><MasterBars><MasterBar><Bars>0 1</Bars></MasterBar></MasterBars>
<Bars><Bar id="0"><Voices>0 -1</Voices></Bar><Bar id="1"><Voices>1 -1</Voices></Bar></Bars>
<Voices><Voice id="0"><Beats>0 1</Beats></Voice><Voice id="1"><Beats>2</Beats></Voice></Voices>
<Beats><Beat id="0"><Rhythm ref="0"/><Notes>0</Notes></Beat><Beat id="1"><Rhythm ref="1"/><Notes>1</Notes></Beat><Beat id="2"><Rhythm ref="2"/><Notes>2</Notes></Beat></Beats>
<Notes><Note id="0"><Fret>3</Fret></Note><Note id="1"><Fret>3</Fret></Note><Note id="2"><Fret>5</Fret></Note></Notes>
<Rhythms><Rhythm id="0"><NoteValue>Quarter</NoteValue></Rhythm><Rhythm id="1"><NoteValue>Quarter</NoteValue></Rhythm><Rhythm id="2"><NoteValue>Quarter</NoteValue></Rhythm></Rhythms>
</GPIF>"#;

    #[test]
    fn identical_elements_are_written_once_and_referred_to() {
        let shared = share_identical(XML, Sharing::GuitarPro).unwrap();
        assert!(shared.starts_with("<?xml version=\"1.0\""), "{shared}");
        // One rhythm, two notes (3 and 5), two beats (beat 1 is beat 0 again).
        assert_eq!(shared.matches("<Rhythm id=").count(), 1, "{shared}");
        assert_eq!(shared.matches("<Note id=").count(), 2, "{shared}");
        assert_eq!(shared.matches("<Beat id=").count(), 2, "{shared}");
        assert!(shared.contains("<Beats>0 0</Beats>"), "{shared}");
        // Numbered without gaps, as Guitar Pro numbers them: the third beat is beat 1 now,
        // its note (fret 5) note 1.
        assert!(shared.contains("<Beats>1</Beats>"), "{shared}");
        assert!(
            shared.contains(r#"<Beat id="1"><Rhythm ref="0"/><Notes>1</Notes>"#),
            "{shared}"
        );
        assert!(
            shared.contains(r#"<Note id="1"><Fret>5</Fret>"#),
            "{shared}"
        );
        // Voices and bars stay as written, as in Guitar Pro's own files.
        assert_eq!(shared.matches("<Voice id=").count(), 2, "{shared}");
        assert_eq!(shared.matches("<Bar id=").count(), 2, "{shared}");
        // Written out again, every reference has its own element.
        let expanded = unshare(&shared).unwrap();
        assert_eq!(expanded.matches("<Beat id=").count(), 3, "{expanded}");
        assert_eq!(expanded.matches("<Note id=").count(), 3, "{expanded}");
        assert_eq!(expanded.matches("<Rhythm id=").count(), 3, "{expanded}");
        let all = share_identical(XML, Sharing::All).unwrap();
        assert_eq!(all.matches("<Voice id=").count(), 2, "{all}");
    }
}
