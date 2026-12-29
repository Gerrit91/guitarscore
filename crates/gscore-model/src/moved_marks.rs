//! Marks moved by hand in the design mode: where one stands, and when that still holds.
//!
//! A place is kept on the mark's beat, so it goes wherever the beat goes. It is made for the
//! notes that are there: their voice, length and strings (and, for a mark between two notes,
//! those of the second). With other notes the place is not used, and the mark stands where the
//! layout puts it. Undoing the edit brings the place back, as the beat still has it.

use gscore_gp::{MarkEnds, MarkKind, MovedMark, StaffLine};

use crate::effects::SlideKind;
use crate::position::{BeatPosition, MeasureIndex, StaffIndex, StringNumber, TrackIndex};
use crate::song::Song;
use crate::style::TrackStaves;
use crate::views::{BeatKind, BeatView, NoteView};

/// How far a mark may be moved either way, in hundredths of a staff space: wider than any bar.
pub const MARK_PLACE_RANGE: i16 = 30_000;

/// A mark of a beat that can be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BeatMark {
    /// Which mark.
    pub kind: MarkKind,
    /// The string of its note; `None` for a mark of the whole beat.
    pub string: Option<StringNumber>,
}

/// Where a moved mark stands, in hundredths of a staff space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkPlace {
    /// How far right of its usual place.
    pub x: i16,
    /// How far its lower side is under `line` (negative: over it).
    pub y: i16,
    /// The staff line it was put next to.
    pub line: StaffLine,
    /// The staves shown when it was put there; the place is for these only. A tab alone has its
    /// stems and brackets below it, which stand elsewhere beside the notation.
    pub staves: TrackStaves,
    /// How far the ends of a slur or a line were moved on their own.
    pub ends: MarkEnds,
}

/// Every kind of mark with its name in the command language and for people.
const KINDS: [(MarkKind, &str, &str); 19] = [
    (MarkKind::HammerTab, "hammer", "H or P"),
    (MarkKind::HammerStaff, "hammer_notation", "H or P"),
    (MarkKind::GraceTab, "grace_hammer", "H or P of a grace note"),
    (
        MarkKind::GraceStaff,
        "grace_hammer_notation",
        "H or P of a grace note",
    ),
    (MarkKind::Slide, "slide", "Slide text"),
    (MarkKind::Bend, "bend", "Bend amount"),
    (MarkKind::Release, "release", "Release amount"),
    (MarkKind::Text, "text", "Text"),
    (MarkKind::Dynamic, "dynamic", "Dynamic"),
    (MarkKind::Chord, "chord", "Chord diagram"),
    (MarkKind::SlurTab, "slur", "Slur"),
    (MarkKind::SlurStaff, "slur_notation", "Slur"),
    (MarkKind::GraceSlurTab, "grace_slur", "Slur of a grace note"),
    (
        MarkKind::GraceSlurStaff,
        "grace_slur_notation",
        "Slur of a grace note",
    ),
    (MarkKind::LegatoTab, "legato", "Legato slur"),
    (MarkKind::LegatoStaff, "legato_notation", "Legato slur"),
    (MarkKind::PalmMute, "palm_mute", "Palm mute line"),
    (MarkKind::LetRing, "let_ring", "Let ring line"),
    (MarkKind::Slap, "slap", "Tap, slap or pop letter"),
];

impl BeatMark {
    /// The kind's name in the command language and in files.
    pub fn id(self) -> &'static str {
        self.names().0
    }

    /// The kind's name for people.
    pub fn name(self) -> &'static str {
        self.names().1
    }

    fn names(self) -> (&'static str, &'static str) {
        KINDS
            .iter()
            .find(|(kind, ..)| *kind == self.kind)
            .map_or(("mark", "Mark"), |&(_, id, name)| (id, name))
    }

    /// The kind called `id` (see [`Self::id`]).
    pub fn kind_of(id: &str) -> Option<MarkKind> {
        KINDS
            .iter()
            .find(|(_, own, _)| *own == id)
            .map(|&(kind, ..)| kind)
    }

    /// Whether a mark of `kind` belongs to one note, not to the whole beat.
    pub fn of_note(kind: MarkKind) -> bool {
        !matches!(
            kind,
            MarkKind::Text
                | MarkKind::Dynamic
                | MarkKind::Chord
                | MarkKind::LegatoTab
                | MarkKind::LegatoStaff
                | MarkKind::PalmMute
                | MarkKind::LetRing
                | MarkKind::Slap
        )
    }

    /// Whether a mark of `kind` stands at the staff it is drawn at only: a note's mark, and a
    /// slur. A beat's (a dynamic, a text) stands for the notation and the tab alike.
    pub fn of_one_staff(kind: MarkKind) -> bool {
        Self::of_note(kind) || matches!(kind, MarkKind::LegatoTab | MarkKind::LegatoStaff)
    }

    /// Whether a mark of `kind` has two ends that can be moved on their own.
    pub fn has_ends(kind: MarkKind) -> bool {
        matches!(
            kind,
            MarkKind::SlurTab
                | MarkKind::SlurStaff
                | MarkKind::GraceSlurTab
                | MarkKind::GraceSlurStaff
                | MarkKind::LegatoTab
                | MarkKind::LegatoStaff
                | MarkKind::PalmMute
                | MarkKind::LetRing
        )
    }

    pub(crate) fn is(self, moved: &MovedMark) -> bool {
        moved.kind == self.kind && moved.string == self.string.map(StringNumber::get)
    }
}

/// A checksum built up number by number (FNV-1a), the same on every machine.
struct Print(u32);

impl Print {
    fn new() -> Self {
        Print(0x811c_9dc5)
    }

    fn add(&mut self, value: u64) {
        for byte in value.to_le_bytes() {
            self.0 = (self.0 ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
    }

    /// The beat's length and strings, `frets` too when they count.
    fn add_beat(&mut self, beat: &BeatView<'_>, frets: bool) {
        self.add(u64::from(beat.is_grace()));
        match beat.duration() {
            Ok(length) => {
                self.add(length.numerator());
                self.add(length.denominator());
            }
            Err(_) => self.add(u64::MAX),
        }
        let mut notes: Vec<(u64, u64)> = beat
            .notes()
            .map(|note| {
                let string = note.string().map_or(0, |string| u64::from(string.get()));
                let fret = note.fret().map_or(u64::MAX, |fret| u64::from(fret.get()));
                (string, if frets { fret } else { 0 })
            })
            .collect();
        notes.sort_unstable();
        for (string, fret) in notes {
            self.add(string);
            self.add(fret);
        }
    }
}

fn place_of(moved: &MovedMark, staves: TrackStaves) -> MarkPlace {
    MarkPlace {
        x: moved.x,
        y: moved.y,
        line: moved.line,
        ends: moved.ends,
        staves,
    }
}

fn slides_on(note: &NoteView<'_>) -> bool {
    note.slides().any(|slide| slide == SlideKind::LegatoSlideTo)
}

fn note_on<'a>(beat: &BeatView<'a>, string: StringNumber) -> Option<NoteView<'a>> {
    beat.notes().find(|note| note.string() == Ok(string))
}

impl Song {
    /// What the place of `mark` on the beat at `at` holds for; `None` without that mark there.
    pub(crate) fn mark_notes(&self, at: BeatPosition, mark: BeatMark) -> Option<u32> {
        let beat = self.beat(at)?;
        let mut print = Print::new();
        print.add(u64::try_from(at.voice.get()).unwrap_or(u64::MAX));
        print.add_beat(&beat, false);
        let string = match mark.kind {
            MarkKind::Text => return (!beat.text().is_empty()).then_some(print.0),
            MarkKind::Chord => return beat.chord_diagram().map(|_| print.0),
            MarkKind::Dynamic => return Some(print.0),
            MarkKind::LegatoTab | MarkKind::LegatoStaff => {
                let legato = beat.legato()?;
                return (legato.origin || legato.destination).then_some(print.0);
            }
            MarkKind::PalmMute => {
                return beat
                    .notes()
                    .any(|note| note.is_palm_muted())
                    .then_some(print.0);
            }
            MarkKind::LetRing => {
                return beat
                    .notes()
                    .any(|note| note.is_let_ring())
                    .then_some(print.0);
            }
            MarkKind::Slap => return beat.slap().map(|_| print.0),
            _ => mark.string?,
        };
        let note = note_on(&beat, string)?;
        let there = match mark.kind {
            MarkKind::HammerTab | MarkKind::HammerStaff => note.is_hammer(),
            MarkKind::Slide => slides_on(&note),
            MarkKind::SlurTab | MarkKind::SlurStaff => note.is_hammer() || slides_on(&note),
            _ => true,
        };
        if !there {
            return None;
        }
        if matches!(
            mark.kind,
            MarkKind::HammerTab
                | MarkKind::HammerStaff
                | MarkKind::Slide
                | MarkKind::SlurTab
                | MarkKind::SlurStaff
        ) {
            let (between, next) = self.next_on_string(at, string)?;
            print.add(between);
            print.add_beat(&next, false);
        }
        Some(print.0)
    }

    /// The next beat of the voice with a note on `string`, in this bar or the next, and how
    /// many beats are before it.
    fn next_on_string(
        &self,
        at: BeatPosition,
        string: StringNumber,
    ) -> Option<(u64, BeatView<'_>)> {
        let staff = self.staff(at.track, at.staff)?;
        let next = MeasureIndex::new(at.measure.get().saturating_add(1));
        let own = staff.measure(at.measure)?.voice(at.voice)?;
        let after = staff
            .measure(next)
            .and_then(|measure| measure.voice(at.voice));
        let beats = own
            .beats()
            .skip(at.beat.get().saturating_add(1))
            .chain(after.into_iter().flat_map(|voice| voice.beats()));
        (0_u64..)
            .zip(beats)
            .find(|(_, beat)| note_on(beat, string).is_some())
    }

    /// Whether the beat at `at` has `mark`.
    pub fn has_mark(&self, at: BeatPosition, mark: BeatMark) -> bool {
        self.mark_notes(at, mark).is_some()
    }

    /// Where the beat's `mark` was moved to with `staves` shown, while that holds.
    pub fn mark_place(
        &self,
        at: BeatPosition,
        mark: BeatMark,
        staves: TrackStaves,
    ) -> Option<MarkPlace> {
        let is = |own: &&MovedMark| mark.is(own) && own.staves == staves.bits();
        let moved = self.gp_beat(at)?.moved.iter().find(is)?;
        (self.mark_notes(at, mark) == Some(moved.notes)).then(|| place_of(moved, staves))
    }

    /// The marks of the beat at `at` that have a place of their own, with each such place.
    pub fn moved_marks(&self, at: BeatPosition) -> Vec<(BeatMark, MarkPlace)> {
        let Some(beat) = self.gp_beat(at) else {
            return Vec::new();
        };
        beat.moved
            .iter()
            .filter_map(|moved| {
                let string = match moved.string {
                    Some(string) => Some(StringNumber::new(string).ok()?),
                    None => None,
                };
                let mark = BeatMark {
                    kind: moved.kind,
                    string,
                };
                let staves = TrackStaves::ALL
                    .into_iter()
                    .find(|staves| staves.bits() == moved.staves)?;
                (self.mark_notes(at, mark) == Some(moved.notes))
                    .then(|| (mark, place_of(moved, staves)))
            })
            .collect()
    }

    fn gp_beat(&self, at: BeatPosition) -> Option<&gscore_gp::Beat> {
        Some(self.beat(at)?.gp())
    }

    /// Every moved mark of one staff with its beat, in order; once for each choice of staves
    /// it has a place for.
    pub fn staff_moved_marks(
        &self,
        track: TrackIndex,
        staff: StaffIndex,
    ) -> Vec<(BeatPosition, BeatMark, MarkPlace)> {
        let Some(view) = self.staff(track, staff) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for measure in view.measures() {
            for voice in measure.voices() {
                for beat in voice.beats().filter(|beat| !beat.gp().moved.is_empty()) {
                    let at = BeatPosition {
                        track,
                        staff,
                        measure: measure.index(),
                        voice: voice.index(),
                        beat: beat.index(),
                    };
                    let marks = self.moved_marks(at);
                    found.extend(marks.into_iter().map(|(mark, place)| (at, mark, place)));
                }
            }
        }
        found
    }

    /// A checksum of each bar's notes on one staff: their voices, lengths, strings and frets.
    /// Two bars that read alike have the same one, whatever program saved them.
    pub fn bar_prints(&self, track: TrackIndex, staff: StaffIndex) -> Vec<u32> {
        let Some(view) = self.staff(track, staff) else {
            return Vec::new();
        };
        view.measures()
            .map(|measure| {
                let mut print = Print::new();
                // A voice of rests alone is written in one program and left out in another.
                for voice in measure
                    .voices()
                    .filter(|voice| voice.beats().any(|beat| beat.notes().len() > 0))
                {
                    print.add(u64::try_from(voice.index().get()).unwrap_or(u64::MAX));
                    for beat in voice.beats().filter(|beat| beat.kind() != BeatKind::Empty) {
                        print.add_beat(&beat, true);
                    }
                }
                print.0
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "moved_marks_tests.rs"]
mod tests;
