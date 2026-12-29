//! GuitarScore addition: marks of a beat moved by hand in the design mode.

use serde::{Deserialize, Serialize};

/// Which mark of a beat was moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MarkKind {
    /// The H or P of a hammer-on or pull-off over the tab.
    HammerTab,
    /// The H or P over the notation staff.
    HammerStaff,
    /// The H or P of a grace note over the tab.
    GraceTab,
    /// The H or P of a grace note over the notation staff.
    GraceStaff,
    /// The "sl." of a legato slide.
    Slide,
    /// A bend's amount.
    Bend,
    /// The amount a bend is let down to.
    Release,
    /// The beat's text.
    Text,
    /// The dynamic.
    Dynamic,
    /// The chord diagram.
    Chord,
}

/// The outer lines of a track's staves: the height of a moved mark is measured from the one it
/// was put next to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StaffLine {
    /// The notation staff's top line.
    NotationTop,
    /// The notation staff's bottom line.
    NotationBottom,
    /// The tab's top line.
    TabTop,
    /// The tab's bottom line.
    TabBottom,
}

impl StaffLine {
    /// Every line, from the top of the page down.
    pub const ALL: [StaffLine; 4] = [
        StaffLine::NotationTop,
        StaffLine::NotationBottom,
        StaffLine::TabTop,
        StaffLine::TabBottom,
    ];

    /// Its name in the command language and in files.
    pub fn id(self) -> &'static str {
        match self {
            StaffLine::NotationTop => "notation_top",
            StaffLine::NotationBottom => "notation_bottom",
            StaffLine::TabTop => "tab_top",
            StaffLine::TabBottom => "tab_bottom",
        }
    }

    /// Whether it is one of the tab's.
    pub fn of_tab(self) -> bool {
        matches!(self, StaffLine::TabTop | StaffLine::TabBottom)
    }

    /// The line called `id`.
    pub fn of_id(id: &str) -> Option<StaffLine> {
        Self::ALL.into_iter().find(|line| line.id() == id)
    }
}

/// Where a moved mark stands, kept on the beat it belongs to. A mark can have a place at the
/// notation and one at the tab: the first whose staff is shown is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedMark {
    /// Which mark.
    pub kind: MarkKind,
    /// The string of the mark's note; `None` for a mark of the whole beat.
    pub string: Option<u8>,
    /// How far right of its usual place, in hundredths of a staff space.
    pub x: i16,
    /// How far its lower side is under `line` (negative: over it), in hundredths of a staff
    /// space.
    pub y: i16,
    /// The line its height is measured from. While that staff is not shown, the mark stands
    /// at its usual place.
    pub line: StaffLine,
    /// The notes it was placed for: with other notes it is not valid any more.
    pub notes: u32,
}
