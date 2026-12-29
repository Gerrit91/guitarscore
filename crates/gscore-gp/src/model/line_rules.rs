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

/// What becomes of the bars left over on the last line of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LastLine {
    /// Up to half a line of them join the line before, if they are not crowded there. Others
    /// fill their own line.
    Auto,
    /// They fill their own line.
    Stretch,
    /// They join the line before.
    Join,
    /// They have a line of their own, not filled.
    Short,
}

/// A way to see the song that can have rules of its own; all tracks together
/// have the song's. Tracks and score views go by their keys, so that the rules follow them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineView {
    Track(u64),
    View(u64),
}

/// The rules for the lines of a song or of one of its sections. What is `None` follows the
/// song, and in the song's own rules the usual.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct LineRules {
    pub bars: Option<LineBars>,
    /// Every bar of a line is equally wide.
    pub even_grid: Option<bool>,
    pub start: Option<SectionStart>,
    pub last: Option<LastLine>,
}

/// Where a view takes the rules from that it has none of its own for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineSource {
    /// From nowhere: they are automatic.
    Auto,
    /// The song's, for all tracks together.
    Song,
    /// Those of the score view with this key.
    View(u64),
}

/// A line that holds a number of bars set for it alone, whatever the rules say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandLine {
    /// The view it belongs to; `None` for all tracks.
    pub view: Option<LineView>,
    /// Which line of its section it is, from 0.
    pub line: usize,
    pub bars: u8,
}
