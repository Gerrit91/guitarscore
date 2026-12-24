//! GuitarScore addition: the header and footer texts of a GP5 song as Guitar Pro 7's page
//! templates (HTML), so that texts the user changed are not lost in a `.gp` file. A song
//! with Guitar Pro 5's own texts gets none: Guitar Pro 7 has its own.

use crate::model::Song;
use crate::model::page::{
    HEADER_FOOTER_ALBUM, HEADER_FOOTER_ALL, HEADER_FOOTER_ARTIST, HEADER_FOOTER_COPYRIGHT,
    HEADER_FOOTER_MUSIC, HEADER_FOOTER_PAGE_NUMBER, HEADER_FOOTER_SUBTITLE, HEADER_FOOTER_TITLE,
    HEADER_FOOTER_WORD_AND_MUSIC, HEADER_FOOTER_WORDS, PageSetup,
};

/// A line of a template: its text, its size in points and how it is aligned.
type Line = (String, u8, &'static str);

/// The template of `lines`, in the HTML Guitar Pro 7 writes. Empty without any.
fn template(lines: &[Line]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut html = String::from(
        "<html><head><meta name=\"qrichtext\" content=\"1\" /></head>\
         <body style=\" font-family:'Times New Roman';\">",
    );
    for (text, size, align) in lines {
        let text = text.replace('&', "&amp;").replace('<', "&lt;");
        // Guitar Pro 7's own placeholder is written with a plain ampersand.
        let text = text.replace("%WORDS&amp;MUSIC%", "%WORDS&MUSIC%");
        html.push_str(&format!(
            "<p align=\"{align}\"><span style=\" font-size:{size}pt;\">{text}</span></p>"
        ));
    }
    html.push_str("</body></html>");
    html
}

impl Song {
    /// Fills the page templates from texts or a choice of lines that are not Guitar Pro 5's
    /// own.
    pub(crate) fn import_page_texts(&mut self) {
        let setup = &self.page_setup;
        let own = PageSetup::default();
        let texts = |setup: &PageSetup| {
            [
                &setup.title,
                &setup.subtitle,
                &setup.artist,
                &setup.album,
                &setup.words,
                &setup.music,
                &setup.word_and_music,
                &setup.copyright,
                &setup.page_number,
            ]
            .map(|text| text.trim().to_owned())
        };
        let shown = setup.header_and_footer & HEADER_FOOTER_ALL;
        if texts(setup) == texts(&own) && shown == HEADER_FOOTER_ALL {
            return;
        }
        let one_author = !self.words.is_empty() && self.words == self.author;
        // The placeholders Guitar Pro 7 is known to have; the others get the song's text.
        let fill = |text: &str| {
            text.replace("%WORDSMUSIC%", &self.words)
                .replace("%WORDS%", &self.words)
                .replace("%MUSIC%", &self.author)
                .replace("%COPYRIGHT%", &self.copyright)
                .replace("%N%", "%page%")
                .replace("%P%", "%pages%")
        };
        let lines = |rows: &[(u16, &str, bool, u8, &'static str)]| -> Vec<Line> {
            rows.iter()
                .filter(|(bit, _, wanted, ..)| *wanted && shown & bit != 0)
                .flat_map(|&(_, text, _, size, align)| {
                    text.lines().map(move |line| (line, size, align))
                })
                .filter(|(line, ..)| !line.trim().is_empty())
                .map(|(line, size, align)| (fill(line.trim()), size, align))
                .collect()
        };
        let (words, music) = (!self.words.is_empty(), !self.author.is_empty());
        let header = lines(&[
            (HEADER_FOOTER_TITLE, &setup.title, true, 35, "center"),
            (HEADER_FOOTER_SUBTITLE, &setup.subtitle, true, 16, "center"),
            (HEADER_FOOTER_ARTIST, &setup.artist, true, 16, "center"),
            (HEADER_FOOTER_ALBUM, &setup.album, true, 16, "center"),
            (
                HEADER_FOOTER_WORD_AND_MUSIC,
                &setup.word_and_music,
                one_author,
                12,
                "center",
            ),
            (
                HEADER_FOOTER_WORDS,
                &setup.words,
                words && !one_author,
                12,
                "left",
            ),
            (
                HEADER_FOOTER_MUSIC,
                &setup.music,
                music && !one_author,
                12,
                "right",
            ),
        ]);
        let number = (
            HEADER_FOOTER_PAGE_NUMBER,
            setup.page_number.as_str(),
            true,
            14,
            "right",
        );
        // Without a copyright, only a text of the user's own is worth printing.
        let copyright =
            !self.copyright.is_empty() || setup.copyright.trim() != own.copyright.trim();
        let first = lines(&[
            (
                HEADER_FOOTER_COPYRIGHT,
                &setup.copyright,
                copyright,
                12,
                "center",
            ),
            number,
        ]);
        let later = lines(&[number]);
        self.first_page_header = template(&header);
        self.first_page_footer = template(&first);
        self.page_footer = template(&later);
    }
}

#[cfg(test)]
#[path = "page_texts_tests.rs"]
mod tests;
