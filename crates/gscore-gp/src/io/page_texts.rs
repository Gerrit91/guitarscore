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
    HEADER_FOOTER_TITLE, HEADER_FOOTER_WORD_AND_MUSIC, HEADER_FOOTER_WORDS, PageAlign, PageLine,
    PageLineKind, PageSetup, StyleValue, Stylesheet,
};

/// One line in both forms: its switch and text in the page setup, and its names and own text
/// in the style sheet.
struct Entry {
    kind: PageLineKind,
    bit: u16,
    field: fn(&mut PageSetup) -> &mut String,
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
        if changed && !new.is_empty() {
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

impl PageLine {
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
        let (name, own_align, text, shown) = match kind {
            PageLineKind::Copyright => (
                COPYRIGHT[0].0,
                PageAlign::Center,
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
                (name, PageAlign::Right, text, on)
            }
            PageLineKind::RunningHeader => {
                let text = sheet_text(RUNNING_HEADER).filter(|text| *text != OWN_RUNNING_HEADER);
                let on = shown(HEADER_FOOTER_RUNNING_HEADER);
                (
                    RUNNING_HEADER,
                    PageAlign::Right,
                    text.map(str::to_owned),
                    on,
                )
            }
            PageLineKind::TabAuthor => {
                let text = sheet_text(TABBER.0).filter(|text| *text != "Tabbed by %TABBER%");
                let on = sheet_flag(TABBER.1) == Some(true);
                (TABBER.0, PageAlign::Right, text.map(str::to_owned), on)
            }
            _ => {
                let entry = ENTRIES.iter().find(|entry| entry.kind == kind);
                let entry = entry.unwrap_or(&PAGE_NUMBER);
                let align = match kind {
                    PageLineKind::Words => PageAlign::Left,
                    PageLineKind::Music
                    | PageLineKind::WordsAndMusic
                    | PageLineKind::PageNumber => PageAlign::Right,
                    _ => PageAlign::Center,
                };
                (entry.text, align, changed(entry.field), shown(entry.bit))
            }
        };
        let align = sheet.and_then(|sheet| match sheet.get(&format!("{name}Alignment"))? {
            StyleValue::Int(0) => Some(PageAlign::Left),
            StyleValue::Int(1) => Some(PageAlign::Center),
            StyleValue::Int(2) => Some(PageAlign::Right),
            _ => None,
        });
        PageLine {
            text,
            align: align.filter(|align| *align != own_align),
            shown,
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
