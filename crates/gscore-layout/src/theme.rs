//! Light and dark palettes: what color each [`ColorToken`] gets. Defined once here; the SVG
//! renderer and the GUI both read them.

use std::fmt;

use crate::draw::ColorToken;

/// An sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl fmt::Display for Rgb {
    /// `#rrggbb`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// A palette for every [`ColorToken`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Name for settings and the command line (`light`, `dark`).
    pub name: &'static str,
    /// Page background.
    pub paper: Rgb,
    /// Staff lines.
    pub staff: Rgb,
    /// Barlines.
    pub barline: Rgb,
    /// Fret numbers.
    pub fret_number: Rgb,
    /// Clefs, time signatures, rests.
    pub notation: Rgb,
    /// Title block.
    pub title: Rgb,
    /// Measure numbers, tuning, tempo.
    pub annotation: Rgb,
    /// Background of sound change labels.
    pub sound_change: Rgb,
    /// The color of each highlight, in the order of [`gscore_model::Highlight::ALL`]: the ink
    /// on it must stay easy to read.
    pub highlights: [Rgb; 6],
    /// The edit cursor (drawn by the app over the page).
    pub cursor: Rgb,
    /// A selected range of beats (drawn by the app over the page).
    pub selection: Rgb,
    /// The ink of each voice's notes; `None` is the usual one. Used where the layout marks
    /// voices ([`crate::LayoutOptions::mark_voices`]).
    pub voices: [Option<Rgb>; 4],
}

impl Theme {
    /// Dark ink on white paper.
    pub const LIGHT: Theme = Theme {
        name: "light",
        paper: Rgb(0xff, 0xff, 0xff),
        staff: Rgb(0x70, 0x70, 0x70),
        barline: Rgb(0x30, 0x30, 0x30),
        fret_number: Rgb(0x10, 0x10, 0x10),
        notation: Rgb(0x10, 0x10, 0x10),
        title: Rgb(0x10, 0x10, 0x10),
        annotation: Rgb(0x40, 0x40, 0x40),
        sound_change: Rgb(216, 234, 250),
        highlights: [
            Rgb(0xff, 0xea, 0x80),
            Rgb(0xff, 0xcf, 0x99),
            Rgb(0xff, 0xb8, 0xb8),
            Rgb(0xbc, 0xe8, 0xb0),
            Rgb(0xb5, 0xd9, 0xff),
            Rgb(0xdd, 0xc6, 0xfa),
        ],
        cursor: Rgb(0x1e, 0x6f, 0xd9),
        selection: Rgb(0x1e, 0x6f, 0xd9),
        voices: [None; 4],
    };

    /// Light ink on a dark background.
    pub const DARK: Theme = Theme {
        name: "dark",
        paper: Rgb(0x1e, 0x1f, 0x22),
        staff: Rgb(0x80, 0x84, 0x8a),
        barline: Rgb(0xb0, 0xb4, 0xba),
        fret_number: Rgb(0xec, 0xee, 0xf0),
        notation: Rgb(0xec, 0xee, 0xf0),
        title: Rgb(0xec, 0xee, 0xf0),
        annotation: Rgb(0xb8, 0xbc, 0xc2),
        sound_change: Rgb(42, 69, 96),
        highlights: [
            Rgb(0x6a, 0x5c, 0x16),
            Rgb(0x75, 0x47, 0x1c),
            Rgb(0x75, 0x30, 0x35),
            Rgb(0x2e, 0x5c, 0x30),
            Rgb(0x22, 0x4d, 0x7a),
            Rgb(0x55, 0x3b, 0x7c),
        ],
        cursor: Rgb(0x5a, 0xa9, 0xff),
        selection: Rgb(0x5a, 0xa9, 0xff),
        voices: [None; 4],
    };

    /// Every built-in theme.
    pub const ALL: [&'static Theme; 2] = [&Theme::LIGHT, &Theme::DARK];

    /// The built-in theme called `name`.
    pub fn by_name(name: &str) -> Option<&'static Theme> {
        Theme::ALL.into_iter().find(|theme| theme.name == name)
    }

    fn voice(&self, voice: u8) -> Option<Rgb> {
        self.voices.get(usize::from(voice)).copied().flatten()
    }

    /// The color for `token`.
    pub fn color(&self, token: ColorToken) -> Rgb {
        match token {
            ColorToken::Paper => self.paper,
            ColorToken::Staff => self.staff,
            ColorToken::Barline => self.barline,
            ColorToken::FretNumber => self.fret_number,
            ColorToken::Notation => self.notation,
            ColorToken::Title => self.title,
            ColorToken::Annotation => self.annotation,
            ColorToken::SoundChange => self.sound_change,
            ColorToken::Highlight(own) => gscore_model::Highlight::ALL
                .iter()
                .zip(self.highlights)
                .find(|(color, _)| **color == own)
                .map_or(self.paper, |(_, color)| color),
            ColorToken::Cursor => self.cursor,
            ColorToken::VoiceFret(voice) => self.voice(voice).unwrap_or(self.fret_number),
            ColorToken::VoiceNotation(voice) => self.voice(voice).unwrap_or(self.notation),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_found_by_name_and_keep_ink_readable() {
        assert_eq!(Theme::by_name("dark"), Some(&Theme::DARK));
        assert_eq!(Theme::by_name("sepia"), None);
        assert_eq!(Rgb(0x1e, 0x1f, 0x22).to_string(), "#1e1f22");
        // Ink must differ clearly from the paper in both themes.
        for theme in Theme::ALL {
            let luma = |c: Rgb| u32::from(c.0) + u32::from(c.1) + u32::from(c.2);
            let paper = luma(theme.paper);
            let ink = luma(theme.fret_number);
            assert!(paper.abs_diff(ink) > 400, "{}", theme.name);
            // And from every highlight, which itself differs from the paper.
            for highlight in theme.highlights {
                assert!(
                    luma(highlight).abs_diff(ink) > 300,
                    "{}: {highlight}",
                    theme.name
                );
                assert!(
                    luma(highlight).abs_diff(paper) > 60,
                    "{}: {highlight}",
                    theme.name
                );
            }
        }
    }
}
