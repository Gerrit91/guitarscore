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

/// Where a moved mark stands, kept on the beat it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovedMark {
    /// Which mark.
    pub kind: MarkKind,
    /// The string of the mark's note; `None` for a mark of the whole beat.
    pub string: Option<u8>,
    /// How far right of its usual place, in hundredths of a staff space.
    pub x: i16,
    /// How far under the edge of its staff the mark is measured from (negative: over it), in
    /// hundredths of a staff space.
    pub y: i16,
    /// The notes it was placed for: with other notes it is not valid any more.
    pub notes: u32,
}
