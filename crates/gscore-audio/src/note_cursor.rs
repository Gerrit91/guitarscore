//! Where an engine that plays notes itself (the modelled strings, the plugin instruments)
//! is in a performance's notes: which ones are due, once each, also when the performance is
//! swapped for a rebuilt one while it plays. Nothing here allocates.

use gscore_play::{Performance, PlayedNote};

/// The next note to start, in the order of `Performance::by_start`.
#[derive(Debug)]
pub(crate) struct NoteCursor {
    next: usize,
    /// The tick up to which notes were started, itself included. `None` after a stop, pause
    /// or seek: the notes from the position on are still to come.
    started: Option<u64>,
    /// `next` must be found again.
    lost: bool,
    /// Whether the notes held where playback resumes are struck again.
    restrike: bool,
    /// How many notes the performance has.
    notes: usize,
}

/// What [`NoteCursor::find`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    /// Places in `by_start` kept from before mean other notes now.
    pub(crate) moved: bool,
    /// The notes held at the position are to be struck again.
    pub(crate) restrike: bool,
}

impl NoteCursor {
    pub(crate) fn new() -> Self {
        NoteCursor {
            next: 0,
            started: None,
            lost: true,
            restrike: false,
            notes: 0,
        }
    }

    /// The place of the next note in `by_start`.
    pub(crate) fn next(&self) -> usize {
        self.next
    }

    /// Every note was ended (a stop, pause, seek or load).
    pub(crate) fn silence(&mut self) {
        self.started = None;
        self.lost = true;
        self.restrike = false;
    }

    /// Playback resumes after a pause: held notes are struck again.
    pub(crate) fn restrike(&mut self) {
        self.lost = true;
        self.restrike = true;
    }

    /// Another performance is played from here on, without a stop.
    pub(crate) fn swap(&mut self) {
        self.lost = true;
    }

    /// Finds the next note again where something changed; call it before
    /// [`NoteCursor::due`], once a block.
    pub(crate) fn find(&mut self, performance: &Performance, tick: u64) -> Found {
        let started = self.started.replace(tick);
        if !std::mem::take(&mut self.lost) {
            return Found {
                moved: false,
                restrike: false,
            };
        }
        self.next = performance.by_start.partition_point(|&index| {
            performance
                .notes
                .get(index)
                .is_some_and(|note| match started {
                    Some(started) => note.start <= started,
                    None => note.start < tick,
                })
        });
        // A song rebuilt for its sound has the same notes in the same places.
        let notes = performance.by_start.len();
        let same = started.is_some() && std::mem::replace(&mut self.notes, notes) == notes;
        self.notes = notes;
        Found {
            moved: !same,
            restrike: std::mem::take(&mut self.restrike),
        }
    }

    /// The next note that starts by `tick`, with its place in `by_start`; the cursor moves
    /// past it.
    pub(crate) fn due(
        &mut self,
        performance: &Performance,
        tick: u64,
    ) -> Option<(usize, PlayedNote)> {
        let place = self.next;
        let note = performance.notes.get(*performance.by_start.get(place)?)?;
        if note.start > tick {
            return None;
        }
        self.next = place.saturating_add(1);
        Some((place, *note))
    }
}
