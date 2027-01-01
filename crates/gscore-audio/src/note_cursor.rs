//! Where an engine that plays notes itself (the modelled strings, the plugin instruments)
//! is in a performance's notes: which ones are due, once each, also when the performance is
//! swapped for a rebuilt one while it plays. Nothing here allocates.

use gscore_play::{Held, Performance, PlayedNote};

/// The next note to start, in the order of `Performance::by_start`.
#[derive(Debug)]
pub(crate) struct NoteCursor {
    next: usize,
    /// The tick from which notes are still to come. `None` after a stop, pause or seek: from
    /// the position on.
    from: Option<u64>,
    /// `next` must be found again.
    lost: bool,
    /// Which notes held where playback begins or goes on are struck there.
    restrike: Option<Held>,
    /// How many notes the performance has (`None` after a stop: places mean nothing then).
    notes: Option<usize>,
}

/// What [`NoteCursor::find`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    /// Places in `by_start` kept from before mean other notes now.
    pub(crate) moved: bool,
    /// The notes held at the position that are to be struck.
    pub(crate) restrike: Option<Held>,
}

impl NoteCursor {
    pub(crate) fn new() -> Self {
        NoteCursor {
            next: 0,
            from: None,
            lost: true,
            restrike: None,
            notes: None,
        }
    }

    /// The place of the next note in `by_start`.
    pub(crate) fn next(&self) -> usize {
        self.next
    }

    /// Every note was ended (a stop, pause, seek or load).
    pub(crate) fn silence(&mut self) {
        self.from = None;
        self.lost = true;
        self.restrike = None;
        self.notes = None;
    }

    /// A loop starts over at `start`.
    pub(crate) fn wrap(&mut self, start: u64) {
        self.from = Some(start);
        self.lost = true;
    }

    /// Notes from `tick` on are still to come, however long it takes (the song has yet to
    /// begin). Returns whether the cursor moved there.
    pub(crate) fn wait(&mut self, performance: &Performance, tick: u64) -> bool {
        let moved = self.lost;
        if moved {
            let _ = self.find(performance, tick);
            self.from = Some(tick);
        }
        moved
    }

    /// Playback begins or goes on at the position: the notes `held` there are struck.
    pub(crate) fn restrike(&mut self, held: Held) {
        self.lost = true;
        self.restrike = Some(held);
    }

    /// Another performance is played from here on, without a stop.
    pub(crate) fn swap(&mut self) {
        self.lost = true;
    }

    /// Finds the next note again where something changed; call it before
    /// [`NoteCursor::due`], once a block.
    pub(crate) fn find(&mut self, performance: &Performance, tick: u64) -> Found {
        let from = self.from.replace(tick.saturating_add(1)).unwrap_or(tick);
        if !std::mem::take(&mut self.lost) {
            return Found {
                moved: false,
                restrike: None,
            };
        }
        self.next = performance.by_start.partition_point(|&index| {
            performance
                .notes
                .get(index)
                .is_some_and(|note| note.start < from)
        });
        // A song rebuilt for its sound has the same notes in the same places.
        let notes = Some(performance.by_start.len());
        Found {
            moved: std::mem::replace(&mut self.notes, notes) != notes,
            restrike: self.restrike.take(),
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
