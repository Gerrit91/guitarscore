//! Bars carried with the mouse and dropped on others: they trade places with them, or a copy
//! is written over them or put in between. The clipboard stays as it is.

use gscore_model::{BeatIndex, MeasureIndex, Repeat, SimileMark, Song, TrackIndex};

use super::clipboard::{Clip, bars_at};
use super::{PasteOptions, Selection};
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::tab_editor::{Outcome, TabEditor};

/// Commands collected one after another, each planned for the song the ones before leave.
struct Plan {
    song: Song,
    commands: Vec<Command>,
}

impl Plan {
    fn run(&mut self, command: Command) -> Result<(), EditError> {
        let _ = command.apply(&mut self.song).map_err(EditError::Model)?;
        self.commands.push(command);
        Ok(())
    }

    /// Writes the bars `clip` over those from `at`, in `track` or in every track, with their
    /// bar repetition signs `marks`.
    fn write(
        &mut self,
        clip: &Clip,
        marks: &[(TrackIndex, usize, Option<SimileMark>)],
        at: usize,
        track: Option<TrackIndex>,
    ) -> Result<(), EditError> {
        let Clip::Measures {
            staves,
            automation,
            pedals,
            ..
        } = clip
        else {
            return Err(EditError::NothingToPaste);
        };
        // What every track shares stays when only one is written.
        let shared = track.is_none();
        let options = PasteOptions {
            time_signatures: shared,
            tempo: shared,
            sections: shared,
            ..PasteOptions::default()
        };
        let clip = (&staves[..], automation, pedals);
        let first = MeasureIndex::new(at);
        for command in bars_at(&self.song, first, false, clip, track, options)? {
            self.run(command)?;
        }
        for &(track, offset, mark) in marks {
            let measure = MeasureIndex::new(at.saturating_add(offset));
            if simile_mark(&self.song, track, measure) != mark {
                self.run(Command::SetSimileMark {
                    track,
                    measure,
                    mark,
                })?;
            }
        }
        Ok(())
    }

    /// Gives the bars from `at` these repeat signs and double barlines.
    fn signs(
        &mut self,
        signs: Vec<(Option<Repeat>, Option<bool>)>,
        at: usize,
    ) -> Result<(), EditError> {
        for (offset, (repeat, double_bar)) in signs.into_iter().enumerate() {
            let measure = MeasureIndex::new(at.saturating_add(offset));
            if let Some(repeat) = repeat.filter(|own| self.song.repeat(measure) != Some(*own)) {
                self.run(Command::SetRepeat { measure, repeat })?;
            }
            if let Some(double_bar) =
                double_bar.filter(|own| self.song.double_bar(measure) != Some(*own))
            {
                self.run(Command::SetDoubleBar {
                    measure,
                    double_bar,
                })?;
            }
        }
        Ok(())
    }
}

/// The repeat signs and double barlines of `count` bars from `from`.
fn signs(song: &Song, from: usize, count: usize) -> Vec<(Option<Repeat>, Option<bool>)> {
    let bars = (0..count).map(|offset| MeasureIndex::new(from.saturating_add(offset)));
    bars.map(|bar| (song.repeat(bar), song.double_bar(bar)))
        .collect()
}

fn simile_mark(song: &Song, track: TrackIndex, measure: MeasureIndex) -> Option<SimileMark> {
    song.track(track)?.measure(measure)?.simile_mark()
}

/// The bar repetition signs of `count` bars from `from`, in `track` or in every track; bars
/// count from `from`.
fn simile_marks(
    song: &Song,
    track: Option<TrackIndex>,
    from: usize,
    count: usize,
) -> Vec<(TrackIndex, usize, Option<SimileMark>)> {
    let tracks = (0..song.track_count()).map(TrackIndex::new);
    let tracks = tracks.filter(|own| track.is_none_or(|track| track == *own));
    let of_track = |track: TrackIndex| {
        (0..count).map(move |offset| {
            let measure = MeasureIndex::new(from.saturating_add(offset));
            (track, offset, simile_mark(song, track, measure))
        })
    };
    tracks.flat_map(of_track).collect()
}

/// The bars `from` to `last`, in `track` or in every track.
fn measures(from: usize, count: usize, track: Option<TrackIndex>) -> Selection {
    Selection::Measures {
        anchor: MeasureIndex::new(from),
        focus: MeasureIndex::new(from.saturating_add(count).saturating_sub(1)),
        track,
    }
}

impl TabEditor {
    /// Swaps the `count` bars from `from` with as many from `to`, as one undo step. In every
    /// track the whole bars go, with all they hold; in one `track` its music, its volume, pan
    /// and sound changes, while tempo, signatures and sections stay. The bars carried are
    /// selected where they went.
    pub fn swap_bars(
        &mut self,
        from: MeasureIndex,
        count: usize,
        to: MeasureIndex,
        track: Option<TrackIndex>,
    ) -> Result<Outcome, EditError> {
        let (from, to) = (from.get(), to.get());
        self.inside(from, count)?;
        self.inside(to, count)?;
        if from.abs_diff(to) < count {
            return Err(EditError::Unsupported(
                "bars cannot be swapped with some of themselves".to_owned(),
            ));
        }
        let Some(track) = track else {
            let span = |start: usize| (start, start.saturating_add(count).saturating_sub(1));
            return self.swap_spans(span(from), span(to));
        };
        self.same_lengths(from, count, to)?;
        let song = self.song();
        let one = Some(track);
        let carried = self.clipboard_from(measures(from, count, one))?;
        let there = self.clipboard_from(measures(to, count, one))?;
        let marks = [from, to].map(|start| simile_marks(song, one, start, count));
        let mut plan = Plan {
            song: song.clone(),
            commands: Vec::new(),
        };
        plan.write(&carried, &marks[0], to, one)?;
        plan.write(&there, &marks[1], from, one)?;
        self.drop_bars(plan, to, count, one)
    }

    /// Writes a copy of the `count` bars from `from` over those from `to`, in one `track` or in
    /// every track, as one undo step; the song stays as long as it is. In one track, tempo,
    /// signatures and sections stay. The copy is selected.
    pub fn copy_bars_over(
        &mut self,
        from: MeasureIndex,
        count: usize,
        to: MeasureIndex,
        track: Option<TrackIndex>,
    ) -> Result<Outcome, EditError> {
        let (from, to) = (from.get(), to.get());
        self.inside(from, count)?;
        self.inside(to, count)?;
        if track.is_some() {
            self.same_lengths(from, count, to)?;
        }
        let clip = self.clipboard_from(measures(from, count, track))?;
        let marks = simile_marks(self.song(), track, from, count);
        let mut plan = Plan {
            song: self.song().clone(),
            commands: Vec::new(),
        };
        plan.write(&clip, &marks, to, track)?;
        self.keep_tempo_after(&mut plan, to.saturating_add(count), 0)?;
        self.drop_bars(plan, to, count, track)
    }

    /// Makes the section that starts at `target` a copy of the whole sections in the bars
    /// `first` to `last`, in every track, as one undo step. It gets as many bars as they have,
    /// with their names, repeats and double barlines. The copy is selected.
    pub fn copy_sections_over(
        &mut self,
        first: MeasureIndex,
        last: MeasureIndex,
        target: MeasureIndex,
    ) -> Result<Outcome, EditError> {
        let (first, last) = (first.get().min(last.get()), first.get().max(last.get()));
        let count = last.saturating_sub(first).saturating_add(1);
        self.inside(first, count)?;
        let (start, end) = self
            .section_span(target)
            .ok_or_else(|| EditError::Unsupported("that bar starts no section".to_owned()))?;
        if start <= last && first <= end {
            return Err(EditError::Unsupported(
                "a section cannot be copied over itself".to_owned(),
            ));
        }
        let song = self.song();
        let clip = self.clipboard_from(measures(first, count, None))?;
        let marks = simile_marks(song, None, first, count);
        let signs = signs(song, first, count);
        let mut plan = Plan {
            song: song.clone(),
            commands: Vec::new(),
        };
        let own = end.saturating_sub(start).saturating_add(1);
        for extra in (count..own).rev() {
            let measure = MeasureIndex::new(start.saturating_add(extra));
            plan.run(Command::DeleteMeasure { measure })?;
        }
        for missing in own..count {
            let measure = MeasureIndex::new(start.saturating_add(missing));
            plan.run(Command::InsertMeasure { measure })?;
        }
        plan.write(&clip, &marks, start, None)?;
        plan.signs(signs, start)?;
        let after = start.saturating_add(count);
        let moved = i64::try_from(count)
            .unwrap_or(0)
            .saturating_sub(i64::try_from(own).unwrap_or(0));
        self.keep_tempo_after(&mut plan, after, moved)?;
        self.drop_bars(plan, start, count, None)
    }

    /// Puts a copy of the `count` bars from `from` in before bar `at` (the song's end adds it
    /// there), as one undo step; the song gets longer. In one `track` its music is copied and
    /// the other tracks get rests; tempo and sections stay. The copy is selected.
    pub fn insert_bars(
        &mut self,
        from: MeasureIndex,
        count: usize,
        at: MeasureIndex,
        track: Option<TrackIndex>,
    ) -> Result<Outcome, EditError> {
        self.insert_copy(from.get(), count, at.get(), track, false)
    }

    /// Puts a copy of the whole sections in the bars `first` to `last` in before bar `at`, in
    /// every track, as one undo step, with their names, repeats and double barlines. The copy
    /// is selected.
    pub fn insert_sections(
        &mut self,
        first: MeasureIndex,
        last: MeasureIndex,
        at: MeasureIndex,
    ) -> Result<Outcome, EditError> {
        let (first, last) = (first.get().min(last.get()), first.get().max(last.get()));
        let count = last.saturating_sub(first).saturating_add(1);
        self.insert_copy(first, count, at.get(), None, true)
    }

    fn insert_copy(
        &mut self,
        from: usize,
        count: usize,
        at: usize,
        track: Option<TrackIndex>,
        whole_sections: bool,
    ) -> Result<Outcome, EditError> {
        self.inside(from, count)?;
        let song = self.song();
        let at = at.min(song.measure_count());
        let clip = self.clipboard_from(measures(from, count, track))?;
        let marks = simile_marks(song, track, from, count);
        let signs = whole_sections.then(|| signs(song, from, count));
        let signature = |bar: usize| {
            let measure = MeasureIndex::new(from.saturating_add(bar));
            let bar = song.track(TrackIndex::new(0))?.measure(measure)?;
            bar.time_signature().ok()
        };
        let signatures: Vec<_> = (0..count).map(signature).collect();
        let mut plan = Plan {
            song: song.clone(),
            commands: Vec::new(),
        };
        for offset in 0..count {
            let measure = MeasureIndex::new(at.saturating_add(offset));
            plan.run(Command::InsertMeasure { measure })?;
        }
        // The new bars are as long as those copied, also for one track's.
        for (offset, signature) in signatures.into_iter().enumerate() {
            let measure = MeasureIndex::new(at.saturating_add(offset));
            let own = plan.song.track(TrackIndex::new(0));
            let own = own.and_then(|track| track.measure(measure)?.time_signature().ok());
            if let Some(signature) = signature.filter(|signature| own != Some(*signature)) {
                plan.run(Command::SetTimeSignatureHere {
                    measure,
                    numerator: signature.numerator(),
                    denominator: signature.denominator(),
                })?;
            }
        }
        plan.write(&clip, &marks, at, track)?;
        plan.signs(signs.unwrap_or_default(), at)?;
        let moved = i64::try_from(count).unwrap_or(0);
        self.keep_tempo_after(&mut plan, at.saturating_add(count), moved)?;
        self.drop_bars(plan, at, count, track)
    }

    /// The bar `after` what was written keeps the tempo it had, when it was `moved` bars
    /// further left.
    fn keep_tempo_after(&self, plan: &mut Plan, after: usize, moved: i64) -> Result<(), EditError> {
        let before = i64::try_from(after).unwrap_or(0).saturating_sub(moved);
        let before = MeasureIndex::new(usize::try_from(before).unwrap_or(0));
        let measure = MeasureIndex::new(after);
        if after >= plan.song.measure_count() || before.get() >= self.song().measure_count() {
            return Ok(());
        }
        let tempo = self.song().tempo_at(before);
        if plan.song.tempo_at(measure) != tempo {
            plan.run(Command::SetMeasureTempo { measure, tempo })?;
        }
        Ok(())
    }

    fn inside(&self, from: usize, count: usize) -> Result<(), EditError> {
        if count == 0 || from.saturating_add(count) > self.song().measure_count() {
            return Err(EditError::Unsupported(
                "those bars are not in the song".to_owned(),
            ));
        }
        Ok(())
    }

    /// One track's music fits only into bars of its own length.
    fn same_lengths(&self, from: usize, count: usize, to: usize) -> Result<(), EditError> {
        let song = self.song();
        let signature = |bar: usize| {
            let bar = song
                .track(TrackIndex::new(0))?
                .measure(MeasureIndex::new(bar))?;
            bar.time_signature().ok()
        };
        let same = (0..count).all(|offset| {
            signature(from.saturating_add(offset)) == signature(to.saturating_add(offset))
        });
        if same {
            Ok(())
        } else {
            Err(EditError::Unsupported(
                "these bars have different time signatures; select them in every track to \
                 take the signatures along"
                    .to_owned(),
            ))
        }
    }

    /// Runs `plan` and selects the `count` bars from `at`, where the cursor goes.
    fn drop_bars(
        &mut self,
        plan: Plan,
        at: usize,
        count: usize,
        track: Option<TrackIndex>,
    ) -> Result<Outcome, EditError> {
        let mut cursor = Cursor {
            measure: MeasureIndex::new(at),
            beat: BeatIndex::new(0),
            ..self.cursor()
        };
        if let Some(track) = track {
            cursor.track = track;
        }
        let Plan { commands, .. } = plan;
        let outcome = self.execute(Command::Batch { commands }, cursor, false)?;
        self.selection = Some(measures(at, count, track));
        Ok(outcome)
    }
}
