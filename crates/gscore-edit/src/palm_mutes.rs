//! Palm mutes or let ring set or taken off many notes at once: every note of a range (a
//! selection, a track, the song) that is on one of the chosen strings and within a fret
//! range, say "the low E and A strings up to fret 3". One [`crate::Command::SetPalmMutes`] or
//! [`crate::Command::SetLetRings`] does it as one undo step and one journal line.

use gscore_model::{BeatPosition, Change, ModelError, NoteEffect, Song, StringNumber};

use crate::selection::Selection;

/// The highest fret a filter can name (the model's highest fret).
pub const HIGHEST_FRET: u8 = 127;

/// What such an edit sets on its notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoteMark {
    /// The palm on the strings.
    PalmMute,
    /// The note rings until the next one on its string.
    LetRing,
}

impl NoteMark {
    fn effect(self, on: bool) -> NoteEffect {
        match self {
            NoteMark::PalmMute => NoteEffect::PalmMute(on),
            NoteMark::LetRing => NoteEffect::LetRing(on),
        }
    }

    /// Why an edit has nothing to do.
    fn nothing(self, on: bool) -> &'static str {
        match (self, on) {
            (NoteMark::PalmMute, true) => "no note there to palm mute",
            (NoteMark::PalmMute, false) => "no palm-muted note there",
            (NoteMark::LetRing, true) => "no note there to let ring",
            (NoteMark::LetRing, false) => "no note there that is let ring",
        }
    }
}

/// Which notes of a range a palm-mute edit takes: on one of `strings` (none named: every
/// string), from fret `frets.0` to `frets.1`, both included, and, with `single_notes`,
/// only notes played alone (a beat with two or more notes is a chord and is skipped).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NoteFilter {
    /// The strings, in ascending order without repeats; empty for every string.
    strings: Vec<StringNumber>,
    /// The lowest and the highest fret, both included.
    frets: (u8, u8),
    /// Whether chords are skipped: only notes alone on their beat are taken.
    single_notes: bool,
}

impl Default for NoteFilter {
    /// Every note.
    fn default() -> Self {
        NoteFilter {
            strings: Vec::new(),
            frets: (0, HIGHEST_FRET),
            single_notes: false,
        }
    }
}

impl NoteFilter {
    /// Notes on `strings` (empty: every string) from fret `lowest` to `highest`. The
    /// strings are sorted and their repeats dropped; frets out of order are swapped and
    /// capped at [`HIGHEST_FRET`].
    pub fn new(strings: impl IntoIterator<Item = StringNumber>, lowest: u8, highest: u8) -> Self {
        let mut strings: Vec<StringNumber> = strings.into_iter().collect();
        strings.sort_unstable();
        strings.dedup();
        let lowest = lowest.min(HIGHEST_FRET);
        let highest = highest.min(HIGHEST_FRET);
        NoteFilter {
            strings,
            frets: (lowest.min(highest), lowest.max(highest)),
            single_notes: false,
        }
    }

    /// The same filter, skipping chords (`true`) or not.
    #[must_use]
    pub fn single_notes(mut self, single_notes: bool) -> Self {
        self.single_notes = single_notes;
        self
    }

    /// Whether chords are skipped: only notes alone on their beat are taken.
    pub fn skips_chords(&self) -> bool {
        self.single_notes
    }

    /// The strings named (empty: every string), ascending.
    pub fn strings(&self) -> &[StringNumber] {
        &self.strings
    }

    /// The lowest and the highest fret, both included.
    pub fn frets(&self) -> (u8, u8) {
        self.frets
    }

    /// Whether a note on `string` at `fret` is taken.
    pub fn matches(&self, string: StringNumber, fret: u8) -> bool {
        (self.strings.is_empty() || self.strings.contains(&string))
            && (self.frets.0..=self.frets.1).contains(&fret)
    }
}

/// One note the filter takes, and what it has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchedNote {
    /// The note's beat.
    pub at: BeatPosition,
    /// Its string.
    pub string: StringNumber,
    /// Whether it is palm muted already.
    pub palm_muted: bool,
    /// Whether it is let ring already.
    pub let_ring: bool,
}

impl MatchedNote {
    /// Whether the note has `mark` already.
    pub fn has(&self, mark: NoteMark) -> bool {
        match mark {
            NoteMark::PalmMute => self.palm_muted,
            NoteMark::LetRing => self.let_ring,
        }
    }
}

/// Every note of `range` the filter takes, in order. Drum tracks are left out (their
/// "frets" are drum sounds), and so are grace and placeholder beats, as a selection leaves
/// them out. A chord is a beat of one voice with two or more notes, whichever strings they
/// are on.
pub fn matching_notes(song: &Song, range: Selection, filter: &NoteFilter) -> Vec<MatchedNote> {
    let mut found = Vec::new();
    for at in range.positions(song) {
        if song
            .track(at.track)
            .is_none_or(|track| track.is_percussion())
        {
            continue;
        }
        let Some(beat) = song.beat(at) else {
            continue;
        };
        if filter.single_notes && beat.notes().len() > 1 {
            continue;
        }
        for note in beat.notes() {
            let (Ok(string), Ok(fret)) = (note.string(), note.fret()) else {
                continue;
            };
            if filter.matches(string, fret.get()) {
                found.push(MatchedNote {
                    at,
                    string,
                    palm_muted: note.is_palm_muted(),
                    let_ring: note.is_let_ring(),
                });
            }
        }
    }
    found
}

/// Where the notes are that the filter takes.
pub(crate) fn places(
    song: &Song,
    range: Selection,
    filter: &NoteFilter,
) -> Vec<(BeatPosition, StringNumber)> {
    let notes = matching_notes(song, range, filter);
    notes.iter().map(|note| (note.at, note.string)).collect()
}

/// Sets `mark` on (`on`) or off every note of `range` the filter takes, as one change.
/// Notes that are as asked already stay untouched; with none left to change it fails (an
/// edit that does nothing is no undo step).
pub(crate) fn set_marks(
    song: &mut Song,
    range: Selection,
    filter: &NoteFilter,
    mark: NoteMark,
    on: bool,
) -> Result<Change, ModelError> {
    let notes = matching_notes(song, range, filter);
    if notes.iter().all(|note| note.has(mark) == on) {
        return Err(ModelError::Invalid(mark.nothing(on).to_owned()));
    }
    let mut changes = Vec::new();
    for note in notes.into_iter().filter(|note| note.has(mark) != on) {
        match song.set_note_effect(note.at, note.string, mark.effect(on)) {
            Ok(change) => changes.push(change),
            Err(error) => {
                // Undo what was set already, newest first: all or nothing.
                for change in changes.iter().rev() {
                    let _ = song.revert(change);
                }
                return Err(error);
            }
        }
    }
    Ok(Change::batch(changes))
}

/// The range and the filter as command-line parameters (positions 1-based), which the
/// parser reads back as the same range and filter.
pub(crate) fn range_text(range: Selection, filter: &NoteFilter) -> String {
    let one = |index: usize| index.saturating_add(1);
    let mut words = Vec::new();
    match range {
        Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            focus,
        } => {
            words.push(format!("track={}", one(track.get())));
            if staff.get() > 0 {
                words.push(format!("staff={}", one(staff.get())));
            }
            words.push(format!("voice={}", one(voice.get())));
            words.push(format!("from={}", one(anchor.measure.get())));
            words.push(format!("from_beat={}", one(anchor.beat.get())));
            words.push(format!("to={}", one(focus.measure.get())));
            words.push(format!("to_beat={}", one(focus.beat.get())));
        }
        Selection::Measures {
            anchor,
            focus,
            track,
        } => {
            if let Some(track) = track {
                words.push(format!("track={}", one(track.get())));
            }
            words.push(format!("from={}", one(anchor.get())));
            words.push(format!("to={}", one(focus.get())));
        }
    }
    if !filter.strings.is_empty() {
        let strings: Vec<String> = filter.strings.iter().map(|s| s.get().to_string()).collect();
        words.push(format!("strings={}", strings.join(",")));
    }
    if filter.frets != (0, HIGHEST_FRET) {
        words.push(format!("frets={}-{}", filter.frets.0, filter.frets.1));
    }
    if filter.single_notes {
        words.push("chords=skip".to_owned());
    }
    words.join(" ")
}

/// How many notes of `range` an edit would change.
pub(crate) fn changed_count(
    song: &Song,
    range: Selection,
    filter: &NoteFilter,
    mark: NoteMark,
    on: bool,
) -> usize {
    matching_notes(song, range, filter)
        .iter()
        .filter(|note| note.has(mark) != on)
        .count()
}
