//! Guitar Pro song data: page.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

///A padding construct
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Padding {
    pub right: u16,
    pub top: u16,
    pub left: u16,
    pub bottom: u16,
}

/// A point construct using integer coordinates
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

// An enumeration of the elements which can be shown in the header and footer of a rendered song sheet.
// All values can be combined using bit-operators as they are flags
pub const HEADER_FOOTER_NONE: u16 = 0x000;

pub const HEADER_FOOTER_TITLE: u16 = 0x001;

pub const HEADER_FOOTER_SUBTITLE: u16 = 0x002;

pub const HEADER_FOOTER_ARTIST: u16 = 0x004;

pub const HEADER_FOOTER_ALBUM: u16 = 0x008;

pub const HEADER_FOOTER_WORDS: u16 = 0x010;

pub const HEADER_FOOTER_MUSIC: u16 = 0x020;

pub const HEADER_FOOTER_WORD_AND_MUSIC: u16 = 0x040;

pub const HEADER_FOOTER_COPYRIGHT: u16 = 0x080;

pub const HEADER_FOOTER_PAGE_NUMBER: u16 = 0x100;

pub const HEADER_FOOTER_ALL: u16 = 0x1ff;

/// GuitarScore addition: a header ("title by artist") on every page after the first. Not
/// part of the GP3-5 flags (masked off when writing them); GP7 keeps it in its style sheet
/// (`Odd/drawOddHeader`).
pub const HEADER_FOOTER_RUNNING_HEADER: u16 = 0x200;

/// GuitarScore addition: one value of GP7's style sheet (`Content/BinaryStylesheet`).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum StyleValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Text(String),
    /// Red, green, blue, alpha.
    Color([u8; 4]),
}

/// GuitarScore addition: GP7's style sheet as named values in file order. Kept so that
/// saving writes back everything that is not edited; the page setup is read from it.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Stylesheet {
    pub entries: Vec<(String, StyleValue)>,
}

impl Stylesheet {
    /// The value called `name`, if any.
    pub fn get(&self, name: &str) -> Option<&StyleValue> {
        self.entries
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, value)| value)
    }

    /// Sets the value called `name`, adding it at the end if it is new.
    pub fn set(&mut self, name: &str, value: StyleValue) {
        match self.entries.iter_mut().find(|(entry, _)| entry == name) {
            Some((_, old)) => *old = value,
            None => self.entries.push((name.to_owned(), value)),
        }
    }
}

/// GuitarScore addition: a line around the music on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageLineKind {
    Title,
    Subtitle,
    Artist,
    Album,
    Words,
    Music,
    /// In place of the two before, when one person wrote both.
    WordsAndMusic,
    TabAuthor,
    /// Two lines at the bottom of the first page.
    Copyright,
    /// The first page's number.
    PageNumber,
    /// The number of the pages after the first.
    LaterPageNumber,
    /// At the top of the pages after the first.
    RunningHeader,
}

impl PageLineKind {
    pub const ALL: [PageLineKind; 12] = [
        PageLineKind::Title,
        PageLineKind::Subtitle,
        PageLineKind::Artist,
        PageLineKind::Album,
        PageLineKind::Words,
        PageLineKind::Music,
        PageLineKind::WordsAndMusic,
        PageLineKind::TabAuthor,
        PageLineKind::Copyright,
        PageLineKind::PageNumber,
        PageLineKind::LaterPageNumber,
        PageLineKind::RunningHeader,
    ];
}

/// GuitarScore addition: where a line of the page is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAlign {
    Left,
    Center,
    Right,
}

/// GuitarScore addition: how a line of the page is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLine {
    /// Its text with names to fill in (`Song::fill_page_text`); `None` for Guitar Pro's own.
    pub text: Option<String>,
    /// `None` where Guitar Pro has it.
    pub align: Option<PageAlign>,
    pub shown: bool,
}

/// The page setup describes how the document is rendered.
///
/// Page setup contains page size, margins, paddings, and how the title elements are rendered.
///
/// Following template vars are available for defining the page texts (Guitar Pro 5 writes
/// them in capitals):
/// * ``%TITLE%``: will be replaced with Song.title
/// - ``%SUBTITLE%``: will be replaced with Song.subtitle
/// - ``%ARTIST%``: will be replaced with Song.artist
/// - ``%ALBUM%``: will be replaced with Song.album
/// - ``%WORDS%``: will be replaced with Song.words
/// - ``%MUSIC%``: will be replaced with Song.music
/// - ``%WORDSMUSIC%``: will be replaced with the according word and music values
/// - ``%COPYRIGHT%``: will be replaced with Song.copyright
/// - ``%N%``: will be replaced with the current page number (if supported by layout)
/// - ``%P%``: will be replaced with the number of pages (if supported by layout)
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct PageSetup {
    pub page_size: Point,
    pub page_margin: Padding,
    pub score_size_proportion: f32,
    pub header_and_footer: u16,
    pub title: String,
    pub subtitle: String, //Guitar Pro
    pub artist: String,
    pub album: String,
    pub words: String, //GP
    pub music: String,
    pub word_and_music: String,
    pub copyright: String,
    pub page_number: String,
    /// GuitarScore addition: the tab carries the rhythm (stems, beams) although standard
    /// notation shows it too. GP7 keeps it in its style sheet.
    #[serde(default)]
    pub tab_rhythm: bool,
    /// GuitarScore addition: the chords of the shown tracks are listed at the top of the score.
    /// GP7 keeps it in its style sheet.
    #[serde(default)]
    pub chord_list: bool,
    /// GuitarScore addition: which bars are numbered, as GP7's style sheet counts: 0 every
    /// bar, 1 the first of each line, 2 none.
    #[serde(default)]
    pub bar_numbers: i32,
    /// GuitarScore addition: the score shows no dynamics (GP7's style sheet; on in its Rock and
    /// Jazz styles).
    #[serde(default)]
    pub hide_dynamics: bool,
    /// GuitarScore addition: slides are drawn without "sl." (GP7's style sheet).
    #[serde(default)]
    pub hide_slide_text: bool,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            page_size: Point { x: 210, y: 297 },
            page_margin: Padding {
                right: 10,
                top: 15,
                left: 10,
                bottom: 10,
            },
            score_size_proportion: 1.0,
            header_and_footer: HEADER_FOOTER_ALL,
            // GuitarScore fix: Guitar Pro 5's own texts, placeholders in capitals (it
            // printed the lowercase ones as they were).
            title: String::from("%TITLE%"),
            subtitle: String::from("%SUBTITLE%"),
            artist: String::from("%ARTIST%"),
            album: String::from("%ALBUM%"),
            words: String::from("Words by %WORDS%"),
            music: String::from("Music by %MUSIC%"),
            word_and_music: String::from("Words & Music by %WORDSMUSIC%"),
            copyright: String::from(
                "Copyright %COPYRIGHT%\nAll Rights Reserved - International Copyright Secured",
            ),
            page_number: String::from("Page %N%/%P%"),
            tab_rhythm: false,
            chord_list: false,
            bar_numbers: 0,
            hide_dynamics: false,
            hide_slide_text: false,
        }
    }
}

impl PageSetup {
    /// GuitarScore addition: whether the page looks the same as `other`'s: size, margins,
    /// score size and what the header and footer show (not the texts' templates).
    pub fn same_layout(&self, other: &PageSetup) -> bool {
        self.page_size == other.page_size
            && self.page_margin == other.page_margin
            && (self.score_size_proportion - other.score_size_proportion).abs() < 1e-4
            && self.header_and_footer == other.header_and_footer
            && self.tab_rhythm == other.tab_rhythm
            && self.chord_list == other.chord_list
            && self.bar_numbers == other.bar_numbers
            && self.hide_dynamics == other.hide_dynamics
            && self.hide_slide_text == other.hide_slide_text
    }
}
