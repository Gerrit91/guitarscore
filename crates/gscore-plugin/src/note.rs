//! Notes for a plugin instrument (M24 step 5): what a track plays, as events inside one
//! block of sound, in a form both CLAP and VST3 take.

/// The most notes one block carries; more are dropped (a block is 64 frames: no song
/// starts this many notes in 1.3 ms).
pub const MAX_NOTES: usize = 256;

/// One note event inside a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    /// The frame in the block it happens at.
    pub at: u32,
    /// The note it belongs to: the same id from its start to its end, unique among the
    /// notes sounding.
    pub id: u32,
    /// The MIDI key (60 is middle C).
    pub key: u8,
    pub kind: NoteKind,
}

/// What happens to the note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteKind {
    /// It starts, at a velocity from 0 to 1.
    On { velocity: f32 },
    /// It ends.
    Off,
    /// Its pitch moves this many semitones from its key (a bend, a slide, vibrato).
    Tuning { semitones: f32 },
}

impl Note {
    /// The order of events at the same frame: ends first (a note repeated on the same key
    /// ends before it starts again), then starts, then pitch moves (after their note).
    pub(crate) fn order(&self) -> (u32, u8) {
        let rank = match self.kind {
            NoteKind::Off => 0,
            NoteKind::On { .. } => 1,
            NoteKind::Tuning { .. } => 2,
        };
        (self.at, rank)
    }
}
