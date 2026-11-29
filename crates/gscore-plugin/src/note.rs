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

/// Where the song is, for a plugin that follows it (a synced delay, an arpeggiator): sent
/// with every block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transport {
    /// Quarter notes per minute, as played (with the playback speed).
    pub tempo: f64,
    pub playing: bool,
    /// The song position at the block's start, in quarter notes.
    pub beats: f64,
    /// Where the bar playing began, in quarter notes, and its number (0 the first).
    pub bar_start: f64,
    pub bar: i32,
    /// Its time signature.
    pub numerator: u16,
    pub denominator: u16,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            tempo: 120.0,
            playing: false,
            beats: 0.0,
            bar_start: 0.0,
            bar: 0,
            numerator: 4,
            denominator: 4,
        }
    }
}

impl Transport {
    /// The transport with every value in range (what came from another process).
    pub(crate) fn sanitized(self) -> Self {
        let finite = |value: f64, otherwise: f64| if value.is_finite() { value } else { otherwise };
        Self {
            tempo: finite(self.tempo, 120.0).clamp(1.0, 1000.0),
            playing: self.playing,
            beats: finite(self.beats, 0.0).max(0.0),
            bar_start: finite(self.bar_start, 0.0).max(0.0),
            bar: self.bar.max(0),
            numerator: self.numerator.clamp(1, 64),
            denominator: if [1, 2, 4, 8, 16, 32, 64].contains(&self.denominator) {
                self.denominator
            } else {
                4
            },
        }
    }
}
