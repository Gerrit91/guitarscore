//! GuitarScore addition: the lines around the music on a page (title block, copyright, page
//! numbers). Guitar Pro 5 has a text and a switch for each in its page setup, Guitar Pro 7 the
//! same in its style sheet, with an alignment and a few lines more. The model keeps Guitar
//! Pro 5's form ([`PageSetup`]); here it is read from a style sheet and written to one. Each
//! program's own text for a line stands for the other's, so a song nobody changed has the
//! usual ones everywhere. (The HTML blocks in `score.gpif` are not what Guitar Pro 7 prints.)

use crate::model::Song;
use crate::model::page::{
    HEADER_FOOTER_ALBUM, HEADER_FOOTER_ARTIST, HEADER_FOOTER_COPYRIGHT, HEADER_FOOTER_MUSIC,
    HEADER_FOOTER_PAGE_NUMBER, HEADER_FOOTER_RUNNING_HEADER, HEADER_FOOTER_SUBTITLE,
    HEADER_FOOTER_TITLE, HEADER_FOOTER_WORD_AND_MUSIC, HEADER_FOOTER_WORDS, PAGE_LINE_SIZES,
    PageAlign, PageLine, PageLineKind, PageSetup, SharedPageLine, StyleValue, Stylesheet,
};

/// A text of the page setup.
type TextField = fn(&mut PageSetup) -> &mut String;

/// One line in both forms: its switch and text in the page setup, and its names and own text
/// in the style sheet.
struct Entry {
    kind: PageLineKind,
    bit: u16,
    field: TextField,
    text: &'static str,
    draw: &'static str,
    own: &'static str,
}

const PAGE_NUMBER: Entry = Entry {
    kind: PageLineKind::PageNumber,
    bit: HEADER_FOOTER_PAGE_NUMBER,
    field: |setup| &mut setup.page_number,
    text: "Footer/PageNumber",
    draw: "Footer/drawPageNumber",
    own: "%PAGE%/%PAGES%",
};

const ENTRIES: [Entry; 8] = [
    Entry {
        kind: PageLineKind::Title,
        bit: HEADER_FOOTER_TITLE,
        field: |setup| &mut setup.title,
        text: "Header/Title",
        draw: "Header/drawTitle",
        own: "%TITLE%",
    },
    Entry {
        kind: PageLineKind::Subtitle,
        bit: HEADER_FOOTER_SUBTITLE,
        field: |setup| &mut setup.subtitle,
        text: "Header/Subtitle",
        draw: "Header/drawSubtitle",
        own: "%SUBTITLE%",
    },
    Entry {
        kind: PageLineKind::Artist,
        bit: HEADER_FOOTER_ARTIST,
        field: |setup| &mut setup.artist,
        text: "Header/Artist",
        draw: "Header/drawArtist",
        own: "%ARTIST%",
    },
    Entry {
        kind: PageLineKind::Album,
        bit: HEADER_FOOTER_ALBUM,
        field: |setup| &mut setup.album,
        text: "Header/Album",
        draw: "Header/drawAlbum",
        own: "%ALBUM%",
    },
    Entry {
        kind: PageLineKind::Words,
        bit: HEADER_FOOTER_WORDS,
        field: |setup| &mut setup.words,
        text: "Header/Words",
        draw: "Header/drawWords",
        own: "Words by %WORDS%",
    },
    Entry {
        kind: PageLineKind::Music,
        bit: HEADER_FOOTER_MUSIC,
        field: |setup| &mut setup.music,
        text: "Header/Music",
        draw: "Header/drawMusic",
        own: "Music by %MUSIC%",
    },
    Entry {
        kind: PageLineKind::WordsAndMusic,
        bit: HEADER_FOOTER_WORD_AND_MUSIC,
        field: |setup| &mut setup.word_and_music,
        text: "Header/WordsAndMusic",
        draw: "Header/drawWordsAndMusic",
        own: "Words & Music by %MUSIC%",
    },
    PAGE_NUMBER,
];

/// The copyright's two lines; Guitar Pro 5 has one switch for both.
const COPYRIGHT: [(&str, &str); 2] = [
    ("Footer/Copyright", "Footer/drawCopyright"),
    ("Footer/Copyright2", "Footer/drawCopyright2"),
];
const OWN_COPYRIGHT: &str = "%COPYRIGHT%";
const OWN_COPYRIGHT_5: &str = "Copyright %COPYRIGHT%";
const RIGHTS: &str = "All Rights Reserved - International Copyright Secured";

/// The page number of the pages after the first: text and switch, for odd and even pages.
const LATER_NUMBERS: [(&str, &str); 2] = [
    ("Odd/OddFooter", "Odd/drawOddFooter"),
    ("Even/EvenFooter", "Even/drawEvenFooter"),
];
const RUNNING_HEADER: &str = "Odd/OddHeader";
const OWN_RUNNING_HEADER: &str = "%TITLE% by %ARTIST%";
const TABBER: (&str, &str) = ("Header/Tabber", "Header/drawTabber");
const OWN_TABBER: &str = "Tabbed by %TABBER%";

fn text<'a>(sheet: &'a Stylesheet, name: &str) -> Option<&'a str> {
    match sheet.get(name)? {
        StyleValue::Text(text) => Some(text),
        _ => None,
    }
}

fn flag(sheet: &Stylesheet, name: &str) -> Option<bool> {
    match sheet.get(name)? {
        StyleValue::Bool(value) => Some(*value),
        _ => None,
    }
}

/// A style sheet's text with Guitar Pro 5's names for the page numbers.
fn to_gp5(text: &str) -> String {
    text.replace("%PAGE%", "%N%").replace("%PAGES%", "%P%")
}

/// The inverse of [`to_gp5`]; Guitar Pro 7 has no name for "words and music".
fn to_gp7(text: &str) -> String {
    text.replace("%N%", "%PAGE%")
        .replace("%P%", "%PAGES%")
        .replace("%WORDSMUSIC%", "%MUSIC%")
}

/// A font size in tenths of a point, if it can be one.
fn tenths(size: f32) -> Option<u16> {
    let (low, high) = PAGE_LINE_SIZES;
    let tenths = (size * 10.0).round();
    if !tenths.is_finite() || tenths <= 0.0 {
        return None;
    }
    // Clamped into a small range first, so the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(tenths.clamp(f32::from(low), f32::from(high)) as u16)
}

/// Takes the texts and switches of the page's lines from `sheet`; what it lacks stays.
pub(crate) fn load(sheet: &Stylesheet, setup: &mut PageSetup) {
    let mut own = PageSetup::default();
    for entry in &ENTRIES {
        if let Some(text) = text(sheet, entry.text) {
            *(entry.field)(setup) = if text == entry.own {
                (entry.field)(&mut own).clone()
            } else {
                to_gp5(text)
            };
        }
        switch(setup, entry.bit, flag(sheet, entry.draw));
    }
    let [first, second] = COPYRIGHT;
    let line = match text(sheet, first.0) {
        Some(OWN_COPYRIGHT) => Some(OWN_COPYRIGHT_5.to_owned()),
        text => text.map(str::to_owned),
    };
    let rights = match flag(sheet, second.1) {
        Some(false) if flag(sheet, first.1) != Some(false) => Some(String::new()),
        _ => text(sheet, second.0).map(str::to_owned),
    };
    if line.is_some() || rights.is_some() {
        let line = line.unwrap_or_else(|| OWN_COPYRIGHT_5.to_owned());
        let rights = rights.unwrap_or_else(|| RIGHTS.to_owned());
        setup.copyright = format!("{line}\n{rights}");
    }
    switch(setup, HEADER_FOOTER_COPYRIGHT, flag(sheet, first.1));
}

fn switch(setup: &mut PageSetup, bit: u16, on: Option<bool>) {
    match on {
        Some(true) => setup.header_and_footer |= bit,
        Some(false) => setup.header_and_footer &= !bit,
        None => {}
    }
}

/// Writes the texts and switches of `setup` that `sheet` does not already say.
pub(crate) fn store(setup: &PageSetup, sheet: &mut Stylesheet) {
    let mut old = PageSetup::default();
    load(sheet, &mut old);
    let mut setup = setup.clone();
    let changed = (
        old.header_and_footer ^ setup.header_and_footer,
        setup.header_and_footer,
    );
    for entry in &ENTRIES {
        let numbers = entry.kind == PageLineKind::PageNumber;
        let later = LATER_NUMBERS.iter().filter(|_| numbers);
        let places: Vec<_> = std::iter::once(&(entry.text, entry.draw))
            .chain(later)
            .copied()
            .collect();
        let text = (entry.field)(&mut setup);
        if text.trim() != (entry.field)(&mut old).trim() {
            for (name, _) in &places {
                sheet.set(name, StyleValue::Text(to_gp7(text.trim())));
            }
        }
        if changed.0 & entry.bit != 0 {
            for (_, draw) in &places {
                sheet.set(draw, StyleValue::Bool(changed.1 & entry.bit != 0));
            }
        }
    }
    let on = changed.1 & HEADER_FOOTER_COPYRIGHT != 0;
    let switched = changed.0 & HEADER_FOOTER_COPYRIGHT != 0;
    let lines = |copyright: &str| {
        let (line, rights) = copyright.split_once('\n').unwrap_or((copyright, ""));
        [line, rights].map(|line| line.trim().to_owned())
    };
    let lines = lines(&setup.copyright)
        .into_iter()
        .zip(lines(&old.copyright));
    for ((name, draw), (new, old)) in COPYRIGHT.into_iter().zip(lines) {
        let changed = new != old;
        if switched || changed {
            sheet.set(draw, StyleValue::Bool(on && !new.is_empty()));
        }
        // An empty line too: left out, it would read as Guitar Pro's own.
        if changed {
            let new = if new == OWN_COPYRIGHT_5 {
                OWN_COPYRIGHT
            } else {
                &new
            };
            sheet.set(name, StyleValue::Text(to_gp7(new)));
        }
    }
}

/// Fills the names between percent signs in `text`, in Guitar Pro 5's or 7's spelling, with
/// `value`; a name it does not know stays as it is. `None` if there is nothing to write: every
/// name in the text is known and has no value.
fn fill(text: &str, value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut filled = String::new();
    let (mut names, mut empty) = (0_usize, 0_usize);
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        filled.push_str(before);
        let known = after
            .split_once('%')
            .and_then(|(name, after)| Some((value(&name.to_ascii_uppercase())?, after)));
        match known {
            Some((value, after)) => {
                names = names.saturating_add(1);
                empty = empty.saturating_add(usize::from(value.trim().is_empty()));
                filled.push_str(&value);
                rest = after;
            }
            None => {
                filled.push('%');
                rest = after;
            }
        }
    }
    filled.push_str(rest);
    let nothing = filled.trim().is_empty() || (names > 0 && names == empty);
    (!nothing).then_some(filled)
}

/// Where the style sheet keeps a line: its text and its switch.
fn places(kind: PageLineKind) -> Vec<(&'static str, &'static str)> {
    match kind {
        PageLineKind::Copyright => COPYRIGHT.to_vec(),
        PageLineKind::LaterPageNumber => LATER_NUMBERS.to_vec(),
        PageLineKind::RunningHeader => vec![(RUNNING_HEADER, "Odd/drawOddHeader")],
        PageLineKind::TabAuthor => vec![TABBER],
        _ => {
            let entry = ENTRIES.iter().find(|entry| entry.kind == kind);
            entry
                .map(|entry| (entry.text, entry.draw))
                .into_iter()
                .collect()
        }
    }
}

/// The style sheet's name of a line's font, `what` of it.
fn font_key(text: &str, what: &str) -> String {
    let name = text.split_once('/').map_or(text, |(_, name)| name);
    format!("Global/Font/{name}/{what}")
}

/// What a changed line held before, to undo it: everything a change of that line can touch,
/// so the first of several changes made as one step takes them all back.
#[derive(Debug, Clone, PartialEq)]
pub struct PageLineBefore {
    setup: PageSetup,
    /// The style sheet's values, or nothing where it had none.
    sheet: Option<Vec<(String, Option<StyleValue>)>>,
}

impl PageLineKind {
    /// Where Guitar Pro 7 writes the line.
    pub fn usual_align(self) -> PageAlign {
        match self {
            PageLineKind::Words => PageAlign::Left,
            PageLineKind::Music
            | PageLineKind::WordsAndMusic
            | PageLineKind::TabAuthor
            | PageLineKind::PageNumber
            | PageLineKind::LaterPageNumber
            | PageLineKind::RunningHeader => PageAlign::Right,
            PageLineKind::Title
            | PageLineKind::Subtitle
            | PageLineKind::Artist
            | PageLineKind::Album
            | PageLineKind::Copyright => PageAlign::Center,
        }
    }

    /// The size of the line's font in Guitar Pro 7, in tenths of a point.
    pub fn usual_size(self) -> u16 {
        match self {
            PageLineKind::Title => 250,
            PageLineKind::Subtitle | PageLineKind::Artist | PageLineKind::Album => 120,
            PageLineKind::Words
            | PageLineKind::Music
            | PageLineKind::WordsAndMusic
            | PageLineKind::TabAuthor => 100,
            PageLineKind::PageNumber | PageLineKind::LaterPageNumber => 80,
            PageLineKind::Copyright | PageLineKind::RunningHeader => 70,
        }
    }

    /// Whether Guitar Pro 7 writes the line in bold.
    pub fn usual_bold(self) -> bool {
        self == PageLineKind::Artist
    }

    /// Guitar Pro 7's own text of the line.
    pub fn usual_text(self) -> &'static str {
        match self {
            PageLineKind::Copyright => OWN_COPYRIGHT,
            PageLineKind::LaterPageNumber => PAGE_NUMBER.own,
            PageLineKind::RunningHeader => OWN_RUNNING_HEADER,
            PageLineKind::TabAuthor => OWN_TABBER,
            _ => {
                let entry = ENTRIES.iter().find(|entry| entry.kind == self);
                entry.map_or("", |entry| entry.own)
            }
        }
    }
}

impl PageLine {
    /// A font size typed in points, in tenths of one; `None` if a font cannot have it.
    pub fn size_from(points: &str) -> Option<u16> {
        let (low, high) = PAGE_LINE_SIZES;
        let points: f32 = points.trim().parse().ok()?;
        ((f32::from(low) / 10.0)..=(f32::from(high) / 10.0))
            .contains(&points)
            .then(|| tenths(points))
            .flatten()
    }

    /// How much larger than usual line `kind` is written.
    pub fn scale(&self, kind: PageLineKind) -> f32 {
        let usual = kind.usual_size();
        f32::from(self.size.unwrap_or(usual)) / f32::from(usual)
    }

    /// The line's text with the names to fill in as Guitar Pro 7 spells them; `None` for its
    /// own text.
    pub fn text_as_gp7(&self) -> Option<String> {
        self.text.as_deref().map(to_gp7)
    }

    /// `text` with the number of the page and of all pages in place of their names.
    pub fn fill_page_number(text: &str, page: usize, pages: usize) -> String {
        fill(text, |name| match name {
            "PAGE" | "N" => Some(page.to_string()),
            "PAGES" | "P" => Some(pages.to_string()),
            _ => None,
        })
        .unwrap_or_default()
    }
}

impl Song {
    /// How a line of the page is written.
    pub fn page_line(&self, kind: PageLineKind) -> PageLine {
        let sheet = self.stylesheet.as_ref();
        let sheet_text = |name: &str| sheet.and_then(|sheet| text(sheet, name));
        let sheet_flag = |name: &str| sheet.and_then(|sheet| flag(sheet, name));
        let shown = |bit: u16| self.page_setup.header_and_footer & bit != 0;
        let changed = |field: fn(&mut PageSetup) -> &mut String| {
            let text = field(&mut self.page_setup.clone()).trim().to_owned();
            (text != field(&mut PageSetup::default()).trim()).then_some(text)
        };
        let (name, text, shown) = match kind {
            PageLineKind::Copyright => (
                COPYRIGHT[0].0,
                changed(|setup| &mut setup.copyright),
                shown(HEADER_FOOTER_COPYRIGHT),
            ),
            PageLineKind::LaterPageNumber => {
                let (name, draw) = LATER_NUMBERS[0];
                let text = match sheet_text(name) {
                    Some(text) => (text != PAGE_NUMBER.own).then(|| to_gp5(text)),
                    None => changed(PAGE_NUMBER.field),
                };
                // Switched on here: on every page. Else as the file has it.
                let hidden =
                    sheet_flag(draw) == Some(false) && sheet_flag(PAGE_NUMBER.draw) != Some(false);
                let on = shown(HEADER_FOOTER_PAGE_NUMBER) && !hidden;
                (name, text, on)
            }
            PageLineKind::RunningHeader => {
                let text = sheet_text(RUNNING_HEADER).filter(|text| *text != OWN_RUNNING_HEADER);
                let on = shown(HEADER_FOOTER_RUNNING_HEADER);
                (RUNNING_HEADER, text.map(str::to_owned), on)
            }
            PageLineKind::TabAuthor => {
                let text = sheet_text(TABBER.0).filter(|text| *text != OWN_TABBER);
                let on = sheet_flag(TABBER.1) == Some(true);
                (TABBER.0, text.map(str::to_owned), on)
            }
            _ => {
                let entry = ENTRIES.iter().find(|entry| entry.kind == kind);
                let entry = entry.unwrap_or(&PAGE_NUMBER);
                (entry.text, changed(entry.field), shown(entry.bit))
            }
        };
        let align = sheet.and_then(|sheet| match sheet.get(&format!("{name}Alignment"))? {
            StyleValue::Int(0) => Some(PageAlign::Left),
            StyleValue::Int(1) => Some(PageAlign::Center),
            StyleValue::Int(2) => Some(PageAlign::Right),
            _ => None,
        });
        let size = sheet.and_then(|sheet| match sheet.get(&font_key(name, "size"))? {
            StyleValue::Float(size) => tenths(*size),
            _ => None,
        });
        let bold = sheet_flag(&font_key(name, "bold"));
        PageLine {
            text,
            align: align.filter(|align| *align != kind.usual_align()),
            size: size.filter(|size| *size != kind.usual_size()),
            bold: bold.filter(|bold| *bold != kind.usual_bold()),
            shown,
        }
    }

    /// Writes a line of the page as `line` has it. The page number's stands for every page's.
    /// Gives what it held before.
    pub fn set_page_line(&mut self, kind: PageLineKind, line: &PageLine) -> PageLineBefore {
        let mut places = places(kind);
        if kind == PageLineKind::PageNumber {
            places.extend(LATER_NUMBERS);
        }
        let keys = places.iter().flat_map(|(text, draw)| {
            let align = format!("{text}Alignment");
            let fonts = [font_key(text, "size"), font_key(text, "bold")];
            [(*text).to_owned(), (*draw).to_owned(), align]
                .into_iter()
                .chain(fonts)
        });
        let before = PageLineBefore {
            setup: self.page_setup.clone(),
            sheet: self.stylesheet.as_ref().map(|sheet| {
                keys.map(|key| (key.clone(), sheet.get(&key).cloned()))
                    .collect()
            }),
        };
        let text = line.text.as_deref().map(str::trim).map(to_gp5);

        // What Guitar Pro 5 has too is kept in its page setup; the style sheet follows on saving.
        let field: Option<(TextField, u16)> = match kind {
            PageLineKind::Copyright => {
                Some((|setup| &mut setup.copyright, HEADER_FOOTER_COPYRIGHT))
            }
            _ => ENTRIES
                .iter()
                .find(|entry| entry.kind == kind)
                .map(|entry| (entry.field, entry.bit)),
        };
        if let Some((field, bit)) = field {
            let own = || field(&mut PageSetup::default()).clone();
            *field(&mut self.page_setup) = text.clone().unwrap_or_else(own);
            switch(&mut self.page_setup, bit, Some(line.shown));
        }
        if kind == PageLineKind::RunningHeader {
            let bit = HEADER_FOOTER_RUNNING_HEADER;
            switch(&mut self.page_setup, bit, Some(line.shown));
        }

        // Only what differs from Guitar Pro's own is worth a style sheet of its own.
        let usual = line.align.is_none() && line.size.is_none() && line.bold.is_none();
        let sheet_only = match kind {
            PageLineKind::RunningHeader => text.is_some(),
            PageLineKind::TabAuthor => text.is_some() || line.shown,
            PageLineKind::LaterPageNumber => text.is_some() || !line.shown,
            _ => false,
        };
        if self.stylesheet.is_none() && usual && !sheet_only {
            return before;
        }
        let sheet = self.stylesheet.get_or_insert_default();
        let mut set = |name: &str, value: StyleValue, needed: bool| {
            if needed || sheet.get(name).is_some() {
                sheet.set(name, value);
            }
        };
        let in_sheet = field.is_none() || kind == PageLineKind::PageNumber;
        for (index, (name, draw)) in places.iter().enumerate() {
            // The first page's number is in the page setup, the later ones only here.
            if in_sheet && (index > 0 || field.is_none()) {
                let written = text.as_deref().map(to_gp7);
                let written = written.unwrap_or_else(|| kind.usual_text().to_owned());
                let own = field.is_none() && text.is_some();
                set(name, StyleValue::Text(written), own);
                // Written where it is not what an absent switch stands for.
                let on = match kind {
                    PageLineKind::TabAuthor => line.shown,
                    PageLineKind::LaterPageNumber => !line.shown,
                    _ => false,
                };
                set(draw, StyleValue::Bool(line.shown), on);
            }
            let align = match line.align.unwrap_or(kind.usual_align()) {
                PageAlign::Left => 0,
                PageAlign::Center => 1,
                PageAlign::Right => 2,
            };
            let align = StyleValue::Int(align);
            set(&format!("{name}Alignment"), align, line.align.is_some());
            let size = f32::from(line.size.unwrap_or(kind.usual_size())) / 10.0;
            let size = StyleValue::Float(size);
            set(&font_key(name, "size"), size, line.size.is_some());
            let bold = StyleValue::Bool(line.bold.unwrap_or(kind.usual_bold()));
            set(&font_key(name, "bold"), bold, line.bold.is_some());
        }
        before
    }

    /// The lines a share link has to carry besides the page setup.
    pub(crate) fn page_lines_to_share(&self) -> Vec<SharedPageLine> {
        let kinds = PageLineKind::ALL.into_iter();
        // Pages after the first follow the page number's line.
        let kinds = kinds.filter(|kind| *kind != PageLineKind::LaterPageNumber);
        kinds
            .filter_map(|kind| {
                let line = self.page_line(kind);
                let sheet_only =
                    matches!(kind, PageLineKind::RunningHeader | PageLineKind::TabAuthor);
                let text = line.text.filter(|_| sheet_only);
                let changed = text.is_some()
                    || line.align.is_some()
                    || line.size.is_some()
                    || line.bold.is_some()
                    || (kind == PageLineKind::TabAuthor && line.shown);
                changed.then(|| SharedPageLine {
                    line: kind.id().to_owned(),
                    text,
                    align: line.align.map_or("", PageAlign::id).to_owned(),
                    size: line.size.unwrap_or(0),
                    bold: line.bold,
                    shown: line.shown,
                })
            })
            .collect()
    }

    /// Puts the lines a share link brought into the style sheet; one it does not know is
    /// skipped (the link is not trusted).
    pub fn take_shared_page_lines(&mut self) {
        let (low, high) = PAGE_LINE_SIZES;
        for shared in std::mem::take(&mut self.page_lines) {
            let Some(kind) = PageLineKind::from_id(&shared.line) else {
                continue;
            };
            let line = PageLine {
                text: shared.text.or_else(|| self.page_line(kind).text),
                align: PageAlign::from_id(&shared.align),
                size: Some(shared.size).filter(|size| (low..=high).contains(size)),
                bold: shared.bold,
                shown: shared.shown,
            };
            let _ = self.set_page_line(kind, &line);
        }
    }

    /// Takes a change of a line back.
    pub fn restore_page_line(&mut self, before: &PageLineBefore) {
        self.page_setup = before.setup.clone();
        match &before.sheet {
            None => self.stylesheet = None,
            Some(entries) => {
                let sheet = self.stylesheet.get_or_insert_default();
                for (name, value) in entries {
                    match value {
                        Some(value) => sheet.set(name, value.clone()),
                        None => sheet.remove(name),
                    }
                }
            }
        }
    }

    /// A line's text with the song's information in place of its names; the page numbers' stay
    /// (see [`PageLine::fill_page_number`]). `None` if there is nothing to write.
    pub fn fill_page_text(&self, text: &str) -> Option<String> {
        fill(text, |name| {
            let value = match name {
                "TITLE" => &self.name,
                "SUBTITLE" => &self.subtitle,
                "ARTIST" => &self.artist,
                "ALBUM" => &self.album,
                "WORDS" => &self.words,
                "MUSIC" | "WORDSMUSIC" => &self.author,
                "COPYRIGHT" => &self.copyright,
                "TABBER" => &self.writer,
                "PAGE" | "PAGES" | "N" | "P" => return Some(format!("%{name}%")),
                _ => return None,
            };
            Some(value.clone())
        })
    }
}

#[cfg(test)]
#[path = "page_texts_tests.rs"]
mod tests;
