//! GuitarScore addition: how many bars the lines of a song and of its sections hold (the
//! layout arranger).

/// Where a section starts on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionStart {
    /// On the line of the section before it, if there is room.
    FlowsOn,
    /// On a new line.
    Line,
    /// On a new page.
    Page,
}

/// How many bars a line holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineBars {
    /// As many as read well.
    Auto,
    /// This many, however crowded they get.
    Number(u8),
}

/// The rules for the lines of a song or of one of its sections. What is `None` follows the
/// song, and in the song's own rules the usual.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LineRules {
    pub bars: Option<LineBars>,
    /// Every bar of a line is equally wide.
    pub even_grid: Option<bool>,
    pub start: Option<SectionStart>,
}
