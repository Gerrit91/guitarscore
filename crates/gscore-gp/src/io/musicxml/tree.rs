//! The XML as a tree of elements, from any of the encodings MusicXML files have.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::io::{GpError, GpResult};

/// How deep elements may be nested; a score needs about ten levels.
const MAX_DEPTH: usize = 64;
/// The most elements a file may have (a long orchestral score has about two million).
const MAX_ELEMENTS: usize = 8_000_000;

/// An element: its name, attributes, text and children.
#[derive(Debug, Default)]
pub(super) struct Element {
    pub(super) name: String,
    attributes: Vec<(String, String)>,
    text: String,
    pub(super) children: Vec<Element>,
}

impl Element {
    /// Reads the document in `text` and gives its outermost element.
    pub(super) fn parse(text: &str) -> GpResult<Element> {
        let mut reader = Reader::from_str(text);
        let mut open = vec![Element::default()];
        let mut count = 0_usize;
        loop {
            let event = reader
                .read_event()
                .map_err(|error| GpError::FormatError(format!("MusicXML: {error}")))?;
            match event {
                Event::Start(tag) => {
                    count = count.saturating_add(1);
                    if open.len() > MAX_DEPTH {
                        return Err("MusicXML: the elements are nested too deep".into());
                    }
                    open.push(started(&tag));
                }
                Event::Empty(tag) => {
                    count = count.saturating_add(1);
                    if let Some(parent) = open.last_mut() {
                        parent.children.push(started(&tag));
                    }
                }
                Event::End(_) => {
                    let done = open.pop();
                    if let (Some(parent), Some(done)) = (open.last_mut(), done) {
                        parent.children.push(done);
                    }
                }
                Event::Text(text) => push_text(&mut open, &text.into_inner()),
                Event::CData(data) => push_text(&mut open, &data.into_inner()),
                Event::GeneralRef(reference) => {
                    let entity = format!("&{};", reference.into_inner());
                    if let Ok(text) = quick_xml::escape::unescape(&entity) {
                        push_text(&mut open, &text);
                    }
                }
                Event::Eof => break,
                Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_) => {}
            }
            if count > MAX_ELEMENTS {
                return Err("MusicXML: the file has too many elements".into());
            }
        }
        if open.len() != 1 {
            return Err("MusicXML: the file ends in the middle of the score".into());
        }
        open.pop()
            .and_then(|mut document| document.children.pop())
            .ok_or_else(|| "MusicXML: the file has no score".into())
    }

    /// The children called `name`.
    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The first child called `name`.
    pub(super) fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.child(name).is_some()
    }

    /// The first element at the end of the `path` of names.
    pub(super) fn at(&self, path: &[&str]) -> Option<&Element> {
        path.iter()
            .try_fold(self, |element, name| element.child(name))
    }

    /// Its own text, without the space around it.
    pub(super) fn own_text(&self) -> &str {
        self.text.trim()
    }

    /// The text of the first child called `name`; empty without one.
    pub(super) fn text(&self, name: &str) -> &str {
        self.child(name).map_or("", Element::own_text)
    }

    /// The number in the first child called `name`.
    pub(super) fn number<T: std::str::FromStr>(&self, name: &str) -> Option<T> {
        self.text(name).parse().ok()
    }

    /// The attribute `name`; empty without it.
    pub(super) fn attribute(&self, name: &str) -> &str {
        let mut attributes = self.attributes.iter();
        attributes
            .find(|(own, _)| own == name)
            .map_or("", |(_, value)| value.trim())
    }
}

fn started(tag: &BytesStart<'_>) -> Element {
    let attributes = tag.attributes().flatten().map(|attribute| {
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .unwrap_or_default();
        (attribute.key.as_ref().to_owned(), value.into_owned())
    });
    Element {
        name: tag.name().as_ref().to_owned(),
        attributes: attributes.collect(),
        ..Element::default()
    }
}

fn push_text(open: &mut [Element], text: &str) {
    if let Some(element) = open.last_mut()
        // The space between elements.
        && !(element.text.is_empty() && text.trim().is_empty())
    {
        element.text.push_str(text);
    }
}

/// The text of a file: UTF-8 unless it says otherwise (Finale and Sibelius wrote UTF-16).
pub(super) fn decoded(bytes: &[u8]) -> GpResult<String> {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return Ok(encoding.decode(bytes).0.into_owned());
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let start = String::from_utf8_lossy(bytes.get(..200).unwrap_or(bytes)).into_owned();
    let named = start.split_once("encoding=").and_then(|(_, rest)| {
        let quote = rest.chars().next()?;
        let name = rest.get(1..)?.split_once(quote)?.0;
        encoding_rs::Encoding::for_label(name.as_bytes())
    });
    named
        .map(|encoding| encoding.decode(bytes).0.into_owned())
        .ok_or_else(|| "MusicXML: the text's encoding is not known".into())
}
