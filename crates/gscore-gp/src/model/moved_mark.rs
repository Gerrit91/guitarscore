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
    /// The slur of a hammer-on, pull-off or legato slide on the tab.
    SlurTab,
    /// That slur on the notation staff.
    SlurStaff,
    /// The slur from a grace note on the tab.
    GraceSlurTab,
    /// That slur on the notation staff.
    GraceSlurStaff,
    /// The slur over whole beats played legato, over the tab.
    LegatoTab,
    /// That slur on the notation staff.
    LegatoStaff,
    /// "P.M." with its line.
    PalmMute,
    /// "let ring" with its line.
    LetRing,
    /// The T, S or P of a tapped, slapped or popped beat.
    Slap,
    /// A section's name. This and the next eight belong to the whole bar and are kept on
    /// its first beat.
    Section,
    /// The tempo at the bar's start.
    Tempo,
    /// "Free time".
    FreeTime,
    /// The swing feel.
    Feel,
    /// An alternative ending's bracket.
    Ending,
    /// The codas and segnos a jump goes to.
    Target,
    /// "D.C. al Fine" and the like.
    Jump,
    /// How often a repeat is played.
    RepeatCount,
    /// The sustain pedal's line. This and the next two are kept on the beat at or before
    /// them.
    Pedal,
    /// A tempo inside the bar.
    TempoChange,
    /// A sound change.
    Sound,
    /// A fermata.
    Fermata,
    /// A crescendo or decrescendo.
    Hairpin,
    /// A barre with its line.
    Barre,
    /// "rasg." with its line.
    Rasgueado,
    /// "8va" and the like.
    Octave,
    /// A vibrato's wave.
    Vibrato,
    /// The whammy bar's line.
    Whammy,
    /// A pick stroke's sign.
    PickStroke,
    /// A fade's sign.
    Fade,
    /// The wah pedal's sign.
    Wah,
    /// A golpe with a finger.
    Golpe,
    /// A golpe with the thumb.
    GolpeThumb,
    /// An accent.
    Accent,
    /// A staccato dot.
    Staccato,
    /// The label of a harmonic that is not a natural one: "P.H.", "A.H.", ...
    PinchHarmonic,
    /// "P.S.".
    PickSlide,
    /// A trill's sign over the tab.
    TrillTab,
    /// That sign at the notation staff.
    TrillStaff,
    /// A mordent or turn over the tab.
    OrnamentTab,
    /// That sign at the notation staff.
    OrnamentStaff,
    /// A left-hand tap's circled T over the tab.
    TapTab,
    /// That sign at the notation staff.
    TapStaff,
    /// The arrow of a brush or an arpeggio on the tab.
    BrushTab,
    /// That arrow on the notation staff.
    BrushStaff,
    /// A tuplet's bracket at the tab, on its first beat.
    TupletTab,
    /// That bracket at the notation staff.
    TupletStaff,
    /// A note's circled string number.
    StringNumber,
    /// The left hand's finger beside a note.
    FingerLeft,
    /// The right hand's finger beside a note.
    FingerRight,
}

/// How far the two ends of a slur or a line were moved from where they usually are on it:
/// right and down, in hundredths of a staff space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkEnds {
    /// The left end.
    pub start: (i16, i16),
    /// The right end.
    pub end: (i16, i16),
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

    /// The line called `id`.
    pub fn of_id(id: &str) -> Option<StaffLine> {
        Self::ALL.into_iter().find(|line| line.id() == id)
    }
}

/// Where a moved mark stands, kept on the beat it belongs to. A mark can have a place for each
/// choice of staves its track shows.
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
    /// The line its height is measured from.
    pub line: StaffLine,
    /// Its ends, for a slur or a line.
    #[serde(default)]
    pub ends: MarkEnds,
    /// The staves that were shown: 1 for the notation, 2 for the tab, 4 for the slashes, added
    /// up. With others the mark stands at its usual place: they are drawn differently.
    pub staves: u8,
    /// The notes it was placed for: with other notes it is not valid any more.
    pub notes: u32,
}
