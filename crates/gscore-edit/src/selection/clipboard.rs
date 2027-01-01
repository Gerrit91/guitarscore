//! Clipboard ranges and copied music. Keep each beat intact, including imported
//! effects and metadata the editor cannot construct from individual commands.

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, BeatView, CopiedBeat, MeasureIndex, OpenStrings, Section,
    Song, StaffIndex, TempoChange, TimeSignature, TrackIndex,
};

use super::automation::{Automation, Place};
use super::graces;
use super::paste::{paste_measures, replace_beats};
use super::pieces::Piece;
use super::{BeatSpot, MAX_PASTE_COPIES, PasteOptions, Selection};
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::pedal::Pedals;
use crate::tab_editor::{Outcome, TabEditor};

/// The beats copied from one measure, with the bar's time signature and tempo, so a
/// multi-bar paste brings them along (Guitar Pro copies a bar's signature with its music).
#[derive(Debug, Clone)]
pub(crate) struct BeatGroup {
    pub(super) music: Option<crate::PastedBeats>,
    pub(super) time_signature: Option<TimeSignature>,
    pub(super) tempo: u32,
}

/// One copied measure across every voice of one track.
#[derive(Debug, Clone)]
pub(crate) struct MeasureClip {
    pub(super) voices: Vec<Option<crate::PastedBeats>>,
    pub(super) time_signature: TimeSignature,
    pub(super) tempo: u32,
    /// Its tempo changes; the measure they name is the copied one.
    pub(super) tempos: Vec<TempoChange>,
    pub(super) section: Option<Section>,
}

/// One staff's copied measures, with the track and staff they belong to.
pub(crate) type StaffClip = (TrackIndex, StaffIndex, Vec<MeasureClip>);

/// What was copied, or nothing. Opaque: the app moves it between open songs
/// ([`TabEditor::clipboard`], [`TabEditor::set_clipboard`]), so what was copied in one can
/// be pasted in another.
#[derive(Debug, Clone, Default)]
pub struct Clipboard(Clip);

#[derive(Debug, Clone, Default)]
pub(crate) enum Clip {
    #[default]
    Empty,
    /// Copied beats of one voice, grouped by the measure they came from, so a paste keeps
    /// the bar lines where they were, with each bar's time signature and tempo.
    Beats {
        groups: Vec<BeatGroup>,
        /// A pickup starts at the destination cursor, a whole bar at beat zero.
        partial_start: bool,
        /// Leave following beats alone when the copy ends partway through a bar.
        partial_end: bool,
        /// What the strings they were copied from sound open.
        strings: Option<OpenStrings>,
    },
    /// Copied measures, each with the track and staff it belongs to (all tracks, or only
    /// one; every staff of a track), and the bar they were copied from: pasting them with
    /// the selection still there duplicates them after it. Cut bars have no source: they
    /// are no longer there, whatever the selection now covers.
    Measures {
        staves: Vec<StaffClip>,
        automation: Automation,
        pedals: Pedals,
        source: Option<MeasureIndex>,
        /// What the strings of each of `staves` sound open.
        strings: Vec<Option<OpenStrings>>,
    },
    /// What several cursors copied: whole beats, or the notes on their strings.
    Pieces { pieces: Vec<Piece>, whole: bool },
}

impl TabEditor {
    /// What was copied, to hand to another open song ([`TabEditor::set_clipboard`]).
    pub fn clipboard(&self) -> Clipboard {
        Clipboard(self.clipboard.clone())
    }

    /// Takes over what was copied in another song. Copied bars forget the bar they came
    /// from: here, a selection on the same bar numbers is other music, so a paste writes
    /// over it instead of duplicating it after it.
    pub fn set_clipboard(&mut self, clipboard: Clipboard) {
        let Clipboard(mut clip) = clipboard;
        if let Clip::Measures { source, .. } = &mut clip {
            *source = None;
        }
        self.clipboard = clip;
    }

    /// A plain-text line describing what was copied (`None` when nothing was), for the
    /// system clipboard. The app puts it there on Copy and Cut: a desktop sends Ctrl+V on
    /// as a paste only when the system clipboard holds text, so without it our own paste
    /// would never arrive.
    pub fn clipboard_text(&self) -> Option<String> {
        let plural = |count: usize, one: &str, many: &str| {
            if count == 1 {
                format!("1 {one}")
            } else {
                format!("{count} {many}")
            }
        };
        let what = match &self.clipboard {
            Clip::Empty => return None,
            Clip::Beats { groups, .. } => plural(
                groups
                    .iter()
                    .filter_map(|group| group.music.as_ref())
                    .map(|m| m.beats.len())
                    .sum(),
                "beat",
                "beats",
            ),
            Clip::Pieces { pieces, whole } => {
                let count = pieces.iter().filter(|piece| piece.is_there()).count();
                if *whole {
                    plural(count, "beat", "beats")
                } else {
                    plural(count, "note", "notes")
                }
            }
            Clip::Measures { staves, .. } => {
                let bars = staves.first().map_or(0, |(_, _, bars)| bars.len());
                let mut text = plural(bars, "bar", "bars");
                let tracks: Vec<TrackIndex> = staves.iter().map(|(track, _, _)| *track).fold(
                    Vec::new(),
                    |mut tracks, track| {
                        if !tracks.contains(&track) {
                            tracks.push(track);
                        }
                        tracks
                    },
                );
                if tracks.len() > 1 {
                    text.push_str(&format!(" of {} tracks", tracks.len()));
                }
                text
            }
        };
        Some(format!("GuitarScore: {what}"))
    }

    /// Copies the selected beats or measures; with nothing selected, the beat under the
    /// cursor (as Guitar Pro does). Copying changes nothing in the song.
    pub fn copy_selection(&mut self) -> Result<Outcome, EditError> {
        let clipboard = match self.selection {
            Some(selection) => self.clipboard_from(selection)?,
            None => self.beat_at_cursor()?,
        };
        self.clipboard = clipboard;
        Ok(Outcome::Nothing)
    }

    /// Copies whole bars from every track, whatever track the selection is in: the
    /// selected bars, the bars a beat selection in the score touches, or with nothing
    /// selected the cursor's bar. The bars can then be placed with the paste dialog.
    pub fn copy_selection_all_tracks(&mut self) -> Result<Outcome, EditError> {
        let (anchor, focus) = match self.selection {
            Some(Selection::Measures { anchor, focus, .. }) => (anchor, focus),
            Some(Selection::Beats { anchor, focus, .. }) => (anchor.measure, focus.measure),
            None => (self.cursor().measure, self.cursor().measure),
        };
        let selection = Selection::Measures {
            anchor,
            focus,
            track: None,
        };
        self.clipboard = self.clipboard_from(selection)?;
        Ok(Outcome::Nothing)
    }

    /// How many bars the clipboard holds, or `None` when it holds notes or beats.
    pub fn clipboard_bars(&self) -> Option<usize> {
        match &self.clipboard {
            Clip::Measures { staves, .. } => staves
                .first()
                .map(|(_, _, measures)| measures.len())
                .filter(|count| *count > 0),
            Clip::Beats { .. } | Clip::Pieces { .. } | Clip::Empty => None,
        }
    }

    /// Swaps the bars of the two sections that start at `a` and at `b` (each lasting to
    /// the bar before the next section, or the song's end), in every track and staff, as
    /// one undo step. Whole bars move, so everything each bar holds goes with it: its
    /// notes, section name and color, tempo change, signatures, repeats, endings,
    /// directions, fermatas, clefs and line breaks.
    pub fn swap_sections(
        &mut self,
        a: MeasureIndex,
        b: MeasureIndex,
    ) -> Result<Outcome, EditError> {
        if a == b {
            return Err(EditError::Unsupported(
                "a section cannot be swapped with itself".to_owned(),
            ));
        }
        let a = self
            .section_span(a)
            .ok_or_else(|| EditError::Unsupported("that bar starts no section".to_owned()))?;
        let b = self
            .section_span(b)
            .ok_or_else(|| EditError::Unsupported("that bar starts no section".to_owned()))?;
        self.swap_spans(a, b)
    }

    /// Swaps a run of whole sections, the bars `first` to `last` (several sections
    /// selected together), with the section that starts at `target`, as one undo step:
    /// the run takes the section's place and the section the run's, the sections between
    /// them staying in order. Dragging several selected sections onto another in the Song
    /// tab's list.
    pub fn swap_section_run(
        &mut self,
        first: MeasureIndex,
        last: MeasureIndex,
        target: MeasureIndex,
    ) -> Result<Outcome, EditError> {
        let song = self.song();
        let count = song.measure_count();
        let (first, last) = (first.get().min(last.get()), first.get().max(last.get()));
        // The run must be whole sections: it starts at one and ends before the next one
        // (or at the song's end).
        let whole = last < count
            && song.section(MeasureIndex::new(first)).is_some()
            && (last.saturating_add(1) == count
                || song
                    .section(MeasureIndex::new(last.saturating_add(1)))
                    .is_some());
        if !whole {
            return Err(EditError::Unsupported(
                "only whole sections can be moved together".to_owned(),
            ));
        }
        let target = self
            .section_span(target)
            .ok_or_else(|| EditError::Unsupported("that bar starts no section".to_owned()))?;
        if (first..=last).contains(&target.0) {
            return Err(EditError::Unsupported(
                "the sections cannot be swapped with one of themselves".to_owned(),
            ));
        }
        self.swap_spans((first, last), target)
    }

    /// The bars of the section that starts at `start`: to the bar before the next section,
    /// or the song's last bar. `None` if no section starts there.
    pub(super) fn section_span(&self, start: MeasureIndex) -> Option<(usize, usize)> {
        let song = self.song();
        let count = song.measure_count();
        if start.get() >= count || song.section(start).is_none() {
            return None;
        }
        let end = (start.get().saturating_add(1)..count)
            .find(|index| song.section(MeasureIndex::new(*index)).is_some())
            .map_or(count.saturating_sub(1), |next| next.saturating_sub(1));
        Some((start.get(), end))
    }

    /// Swaps two runs of bars that do not overlap, `(a_start, a_end)` and
    /// `(b_start, b_end)`, in every track, as one undo step; the bars of `a` are selected
    /// where they went, and the cursor goes to their first bar.
    pub(super) fn swap_spans(
        &mut self,
        (a_start, a_end): (usize, usize),
        (b_start, b_end): (usize, usize),
    ) -> Result<Outcome, EditError> {
        let (first, last) = (a_start.min(b_start), a_end.max(b_end));
        // The later run moves to where the earlier one starts, then the earlier one
        // (pushed right by it) moves past the bars between them, if any. Whole bars move,
        // so everything a bar holds goes with it: its tempo change, signatures, section,
        // repeats, endings, directions and the rest.
        let (x0, x1, y0, y1) = if a_start < b_start {
            (a_start, a_end, b_start, b_end)
        } else {
            (b_start, b_end, a_start, a_end)
        };
        let len_x = x1.saturating_sub(x0).saturating_add(1);
        let len_y = y1.saturating_sub(y0).saturating_add(1);
        let mut commands = vec![Command::MoveMeasures {
            from: MeasureIndex::new(y0),
            count: len_y,
            to: MeasureIndex::new(x0),
        }];
        let x_now = x0.saturating_add(len_y);
        let x_final = last.saturating_add(1).saturating_sub(len_x);
        if x_now != x_final {
            commands.push(Command::MoveMeasures {
                from: MeasureIndex::new(x_now),
                count: len_x,
                to: MeasureIndex::new(x_final),
            });
        }
        let len_a = a_end.saturating_sub(a_start).saturating_add(1);
        let (start, end) = if a_start < b_start {
            (last.saturating_add(1).saturating_sub(len_a), last)
        } else {
            (first, first.saturating_add(len_a).saturating_sub(1))
        };
        let cursor = Cursor {
            measure: MeasureIndex::new(start),
            beat: BeatIndex::new(0),
            ..self.cursor()
        };
        let outcome = self.execute(Command::Batch { commands }, cursor, false)?;
        self.selection = Some(Selection::Measures {
            anchor: MeasureIndex::new(start),
            focus: MeasureIndex::new(end),
            track: None,
        });
        Ok(outcome)
    }

    /// Moves the `count` bars starting at `from` so they start at `to`, in every track and
    /// staff, with everything each bar holds, as one undo step (dragging a bar selection in
    /// the song grid). The moved bars are selected where they went, in the track the
    /// selection was in (or every track), and the cursor goes to the first of them.
    pub fn move_bars(
        &mut self,
        from: MeasureIndex,
        count: usize,
        to: MeasureIndex,
    ) -> Result<Outcome, EditError> {
        let track = match self.selection {
            Some(Selection::Measures { track, .. }) => track,
            _ => None,
        };
        let mut cursor = Cursor {
            measure: to,
            beat: BeatIndex::new(0),
            ..self.cursor()
        };
        if let Some(track) = track {
            cursor.track = track;
        }
        let outcome = self.execute(Command::MoveMeasures { from, count, to }, cursor, false)?;
        self.selection = Some(Selection::Measures {
            anchor: to,
            focus: MeasureIndex::new(to.get().saturating_add(count.saturating_sub(1))),
            track,
        });
        Ok(outcome)
    }

    /// Inserts the copied bars at `at` (before the bar there; the song's end adds them at
    /// the end), in every track, as one undo step. The pasted bars are selected.
    pub fn paste_measures_inserting(&mut self, at: MeasureIndex) -> Result<Outcome, EditError> {
        self.paste_measures_inserting_with(at, PasteOptions::default())
    }

    /// [`TabEditor::paste_measures_inserting`] with `options`: how many times the bars are
    /// pasted, and which of their attributes come along.
    pub fn paste_measures_inserting_with(
        &mut self,
        at: MeasureIndex,
        options: PasteOptions,
    ) -> Result<Outcome, EditError> {
        self.paste_measures_at(at, true, options)
    }

    /// Puts the copied bars at `at` over the bars already there (the song grows only when
    /// the paste runs past its end), in every track, as one undo step. The pasted bars are
    /// selected.
    pub fn paste_measures_overwriting(&mut self, at: MeasureIndex) -> Result<Outcome, EditError> {
        self.paste_measures_overwriting_with(at, PasteOptions::default())
    }

    /// [`TabEditor::paste_measures_overwriting`] with `options`.
    pub fn paste_measures_overwriting_with(
        &mut self,
        at: MeasureIndex,
        options: PasteOptions,
    ) -> Result<Outcome, EditError> {
        self.paste_measures_at(at, false, options)
    }

    /// [`TabEditor::paste_measures_inserting_with`] or
    /// [`TabEditor::paste_measures_overwriting_with`]: bars are added at `at` (shifting the
    /// rest) when `insert`, else written over the bars there.
    fn paste_measures_at(
        &mut self,
        at: MeasureIndex,
        insert: bool,
        options: PasteOptions,
    ) -> Result<Outcome, EditError> {
        let clip = self.clipboard.clone();
        let clip = if options.keep_pitch {
            self.at_same_pitch(clip)?.0
        } else {
            clip
        };
        let Clip::Measures {
            staves,
            automation,
            pedals,
            ..
        } = clip
        else {
            return Err(EditError::NothingToPaste);
        };
        let (staves, track) = self.to_paste_track(staves);
        let count = staves.first().map_or(0, |(_, _, measures)| measures.len());
        if count == 0 {
            return Err(EditError::NothingToPaste);
        }
        let options = options.with_copies(options.copies.clamp(1, MAX_PASTE_COPIES));
        let total = count.saturating_mul(options.copies);
        let at = MeasureIndex::new(at.get().min(self.song().measure_count()));
        let mut commands = Vec::new();
        let mut target = self.song().clone();
        if insert {
            for offset in 0..total {
                let insert = Command::InsertMeasure {
                    measure: MeasureIndex::new(at.get().saturating_add(offset)),
                };
                let _ = insert.apply(&mut target).map_err(EditError::Model)?;
                commands.push(insert);
            }
        } else {
            // Overwriting still adds the bars a paste past the end needs.
            while target.measure_count() < at.get().saturating_add(total) {
                let insert = Command::InsertMeasure {
                    measure: MeasureIndex::new(target.measure_count()),
                };
                let _ = insert.apply(&mut target).map_err(EditError::Model)?;
                commands.push(insert);
            }
        }
        commands.extend(paste_measures(&target, at, &staves, options)?);
        // Beside another voice, the pedals there stay.
        if insert || options.into_voice.is_none() {
            commands.extend(pedals.paste(&target, track, at.get(), (count, options.copies)));
        }
        if options.automations {
            let end = at.get().saturating_add(total);
            let place = Place {
                start: at.get(),
                count,
                copies: options.copies,
                resume: if insert { at.get() } else { end },
                track,
            };
            commands.extend(automation.paste(self.song(), &target, &place));
        }
        let mut cursor = Cursor {
            measure: at,
            beat: BeatIndex::new(0),
            ..self.cursor()
        };
        if let Some(track) = track {
            cursor.track = track;
        }
        cursor.voice = options.into_voice.unwrap_or(cursor.voice);
        let outcome = self.execute(Command::Batch { commands }, cursor, false)?;
        self.selection = Some(Selection::Measures {
            anchor: at,
            focus: MeasureIndex::new(at.get().saturating_add(total.saturating_sub(1))),
            track,
        });
        Ok(outcome)
    }

    /// Copies the selection and clears it (notes become rests; measures are removed). With
    /// nothing selected, cuts the note under the cursor.
    pub fn cut_selection(&mut self) -> Result<Outcome, EditError> {
        let Some(selection) = self.selection else {
            // The cursor's beat is copied and becomes a rest, as a cut beat selection does.
            self.copy_selection()?;
            let at = self.cursor.position();
            if graces::start(self.song(), at) == at.beat {
                return self.execute(Command::SetBeatRest { at }, self.cursor, false);
            }
            let commands = graces::cut(self.song(), at).collect();
            let after = Cursor {
                beat: graces::start(self.song(), at),
                ..self.cursor
            };
            return self.execute(Command::Batch { commands }, after, false);
        };
        self.copy_selection()?;
        // The cut bars leave (or lose their notes): a paste over the same selection puts
        // them there, it does not duplicate them after it.
        if let Clip::Measures { source, .. } = &mut self.clipboard {
            *source = None;
        }
        let commands: Vec<Command> = match selection {
            // Cutting one track's bars clears their notes; deleting the bars themselves
            // would remove them from every track.
            Selection::Beats { .. } | Selection::Measures { track: Some(_), .. } => selection
                .positions(self.song())
                .into_iter()
                .rev()
                .flat_map(|at| graces::cut(self.song(), at))
                .collect(),
            Selection::Measures { track: None, .. } => {
                let first = selection.first_measure().get();
                let last = selection.last_measure().get();
                let count = last.saturating_sub(first).saturating_add(1);
                if count >= self.song().measure_count() {
                    return Err(EditError::Unsupported(
                        "cannot cut every measure of a song".to_owned(),
                    ));
                }
                // Delete from the end so the earlier indices stay valid.
                (first..=last)
                    .rev()
                    .map(|index| Command::DeleteMeasure {
                        measure: MeasureIndex::new(index),
                    })
                    .collect()
            }
        };
        let cursor = self.cursor_after_cut(selection);
        // Removing grace beats shifts the old selection's indices. The cursor
        // now points at the first replacement rest, ready to paste back.
        let shifted = matches!(selection, Selection::Beats { .. })
            && commands
                .iter()
                .any(|cmd| matches!(cmd, Command::DeleteBeat { .. }));
        let outcome = self.execute(Command::Batch { commands }, cursor, false)?;
        if shifted {
            self.selection = None;
        }
        Ok(outcome)
    }

    /// Pastes at the cursor (beats) or at the selected/first measure (measures); at several
    /// cursors, at each of them.
    pub fn paste_clipboard(&mut self) -> Result<Outcome, EditError> {
        self.paste_clip(self.clipboard.clone())
    }

    pub(super) fn paste_clip(&mut self, clipboard: Clip) -> Result<Outcome, EditError> {
        match clipboard {
            Clip::Empty => Err(EditError::NothingToPaste),
            Clip::Pieces { pieces, whole } => self.paste_pieces(&pieces, whole),
            Clip::Beats { .. } | Clip::Measures { .. } if self.has_several_cursors() => {
                self.paste_at_cursors(&clipboard)
            }
            Clip::Beats {
                groups,
                partial_start,
                partial_end,
                ..
            } => {
                let cursor = self.cursor();
                let (commands, voice, first, last) = beats_at(
                    self.song(),
                    cursor,
                    self.selection,
                    &groups,
                    (partial_start, partial_end),
                )?;
                let after = Cursor {
                    track: voice.track,
                    staff: voice.staff,
                    voice: voice.voice,
                    measure: first.measure,
                    beat: first.beat,
                    ..cursor
                };
                let outcome = self.execute(Command::Batch { commands }, after, false)?;
                self.selection = Some(Selection::Beats {
                    staff: voice.staff,
                    track: voice.track,
                    voice: voice.voice,
                    anchor: first,
                    focus: last,
                });
                Ok(outcome)
            }
            Clip::Measures {
                staves,
                automation,
                pedals,
                source,
                ..
            } => {
                let count = staves.first().map_or(0, |(_, _, measures)| measures.len());
                let (staves, track) = self.to_paste_track(staves);
                // Copied bars pasted with a selection of every track still on them go right
                // after it: copying a section and pasting it again duplicates it. A bar
                // selection of one track (made in the score, or in one row of the grid)
                // pastes over its bars, as a moved selection or cursor and cut bars do.
                let duplicate_at = match (self.selection, source) {
                    (
                        Some(Selection::Measures {
                            anchor,
                            focus,
                            track: None,
                        }),
                        Some(source),
                    ) if count > 0
                        && anchor.min(focus) == source
                        && anchor.max(focus).get()
                            == source.get().saturating_add(count.saturating_sub(1)) =>
                    {
                        Some(MeasureIndex::new(source.get().saturating_add(count)))
                    }
                    _ => None,
                };
                let on_source = duplicate_at.is_some();
                let first = duplicate_at.unwrap_or_else(|| {
                    self.selection
                        .map(Selection::first_measure)
                        .unwrap_or_else(|| self.cursor().measure)
                });
                let commands = bars_at(
                    self.song(),
                    first,
                    on_source,
                    (&staves, &automation, &pedals),
                    track,
                    PasteOptions::default(),
                )?;
                let mut cursor = Cursor {
                    measure: first,
                    beat: BeatIndex::new(0),
                    ..self.cursor()
                };
                if let Some(track) = track {
                    cursor.track = track;
                }
                let outcome = self.execute(Command::Batch { commands }, cursor, false)?;
                if count > 0 {
                    self.selection = Some(Selection::Measures {
                        anchor: first,
                        focus: MeasureIndex::new(
                            first.get().saturating_add(count.saturating_sub(1)),
                        ),
                        track,
                    });
                }
                Ok(outcome)
            }
        }
    }

    /// Pastes copied beats or bars at every cursor's beat or bar, as one undo step. The
    /// cursors stay, each on the first beat pasted for it.
    fn paste_at_cursors(&mut self, clip: &Clip) -> Result<Outcome, EditError> {
        let mut song = self.song().clone();
        let mut commands = Vec::new();
        // Each cursor's beat, and where its music starts.
        let mut landed: Vec<(BeatPosition, BeatPosition)> = Vec::new();
        // The last first: what is before it keeps its number.
        let mut beats = self.cursor_beats();
        beats.reverse();
        let mut bar = None;
        for at in beats {
            let mut run = Vec::new();
            let mut to = at;
            match clip {
                Clip::Beats {
                    groups,
                    partial_start,
                    partial_end,
                    ..
                } => {
                    let cursor = Cursor {
                        staff: at.staff,
                        measure: at.measure,
                        voice: at.voice,
                        beat: at.beat,
                        ..self.cursor
                    };
                    let partial = (*partial_start, *partial_end);
                    let (own, _, first, _) = beats_at(&song, cursor, None, groups, partial)?;
                    run = own;
                    to.measure = first.measure;
                    to.beat = first.beat;
                }
                Clip::Measures {
                    staves,
                    automation,
                    pedals,
                    ..
                } => {
                    to.beat = BeatIndex::new(0);
                    if bar != Some(at.measure) {
                        bar = Some(at.measure);
                        let (staves, track) = self.to_paste_track(staves.clone());
                        let clip = (&staves[..], automation, pedals);
                        run = bars_at(
                            &song,
                            at.measure,
                            false,
                            clip,
                            track,
                            PasteOptions::default(),
                        )?;
                    }
                }
                Clip::Empty | Clip::Pieces { .. } => return Err(EditError::NothingToPaste),
            }
            let before = song.measure_at(at).and_then(|bar| bar.voice(at.voice));
            let before = before.map_or(0, |voice| voice.beats().len());
            for command in &run {
                let _ = command.apply(&mut song).map_err(EditError::Model)?;
            }
            if matches!(clip, Clip::Beats { .. }) {
                let now = song.measure_at(at).and_then(|bar| bar.voice(at.voice));
                let now = now.map_or(0, |voice| voice.beats().len());
                for (_, later) in &mut landed {
                    if (BeatPosition {
                        beat: at.beat,
                        ..*later
                    }) == at
                    {
                        let beat = later.beat.get().saturating_add(now);
                        later.beat = BeatIndex::new(beat.saturating_sub(before));
                    }
                }
            }
            landed.push((at, to));
            commands.extend(run);
        }
        let mut places = self.places();
        let outcome = self.execute(Command::Batch { commands }, places.cursor(), false)?;
        places.map(|cursor| {
            let mut own = landed.iter().filter(|(from, _)| *from == cursor.position());
            own.next().map_or(*cursor, |(_, to)| Cursor {
                measure: to.measure,
                beat: to.beat,
                ..*cursor
            })
        });
        self.go_to(places);
        Ok(outcome)
    }

    /// Copied bars of one track go into the track pasted into (the selection's, else the
    /// cursor's), not back into the track they came from; bars of every track stay in
    /// theirs. Returns the staves to write and that one track, if it is one.
    pub(super) fn to_paste_track(
        &self,
        staves: Vec<StaffClip>,
    ) -> (Vec<StaffClip>, Option<TrackIndex>) {
        let mut tracks = staves.iter().map(|(track, _, _)| *track);
        let first = tracks.next();
        let Some(first) = first.filter(|first| tracks.all(|track| track == *first)) else {
            return (staves, None);
        };
        let target = match self.selection {
            Some(Selection::Measures {
                track: Some(track), ..
            })
            | Some(Selection::Beats { track, .. }) => track,
            _ => self.cursor().track,
        };
        if target == first {
            return (staves, Some(first));
        }
        let staves = staves
            .into_iter()
            .map(|(_, staff, measures)| (target, staff, measures))
            .collect();
        (staves, Some(target))
    }

    /// The cursor after cutting `selection`: the start of the removed range.
    fn cursor_after_cut(&self, selection: Selection) -> Cursor {
        let mut cursor = self.cursor();
        match selection {
            Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            } => {
                let first = anchor.min(focus);
                cursor.track = track;
                cursor.staff = staff;
                cursor.voice = voice;
                cursor.measure = first.measure;
                cursor.beat = first.beat;
                cursor.beat = graces::start(self.song(), cursor.position());
            }
            Selection::Measures {
                anchor,
                focus,
                track,
                ..
            } => {
                cursor.measure = anchor.min(focus);
                cursor.beat = BeatIndex::new(0);
                if let Some(track) = track {
                    cursor.track = track;
                }
            }
        }
        cursor
    }

    /// Reads `selection` from the song.
    pub(super) fn clipboard_from(&self, selection: Selection) -> Result<Clip, EditError> {
        let song = self.song();
        match selection {
            Selection::Beats {
                track,
                staff,
                anchor,
                focus,
                voice,
            } => {
                let begin = anchor.min(focus);
                let first = begin.measure.get();
                let end = anchor.max(focus);
                let last = end
                    .measure
                    .get()
                    .min(song.measure_count().saturating_sub(1));
                let at = BeatPosition {
                    track,
                    staff,
                    voice,
                    measure: begin.measure,
                    beat: begin.beat,
                };
                let start = graces::start(song, at).get();
                let mut groups = Vec::new();
                for index in first..=last {
                    let measure = MeasureIndex::new(index);
                    let view = song
                        .staff(track, staff)
                        .and_then(|staff| staff.measure(measure));
                    let from = if index == first { start } else { 0 };
                    let to = if index == last {
                        end.beat.get()
                    } else {
                        usize::MAX
                    };
                    let music = view
                        .and_then(|m| m.voice(voice))
                        .map(|v| {
                            copy_run(
                                v.beats()
                                    .enumerate()
                                    .filter_map(|(i, b)| (from..=to).contains(&i).then_some(b)),
                            )
                        })
                        .transpose()?
                        .flatten();
                    groups.push(BeatGroup {
                        music,
                        time_signature: view.and_then(|view| view.time_signature().ok()),
                        tempo: song.tempo_at(measure),
                    });
                }
                if groups.iter().all(|group| group.music.is_none()) {
                    return Err(EditError::NothingSelected);
                }
                let partial_end = song
                    .staff(track, staff)
                    .and_then(|staff| staff.measure(end.measure))
                    .and_then(|measure| measure.voice(voice))
                    .is_some_and(|voice| {
                        voice
                            .beats()
                            .skip(end.beat.get().saturating_add(1))
                            .any(|beat| beat.kind() != BeatKind::Empty)
                    });
                Ok(Clip::Beats {
                    groups,
                    partial_start: start != 0,
                    partial_end,
                    strings: song.open_strings(track, staff),
                })
            }
            Selection::Measures {
                anchor,
                focus,
                track,
            } => {
                let first = anchor.min(focus).get();
                let last = anchor.max(focus).get();
                if first >= song.measure_count() {
                    return Err(EditError::NothingSelected);
                }
                let last = last.min(song.measure_count().saturating_sub(1));
                let indices: Vec<usize> = match track {
                    Some(track) if track.get() < song.track_count() => vec![track.get()],
                    Some(_) => return Err(EditError::NothingSelected),
                    None => (0..song.track_count()).collect(),
                };
                let automation = Automation::copy(song, track, first, last);
                let pedals = Pedals::copy(song, track, first, last);
                let tempos = song.tempo_changes();
                let mut staves = Vec::new();
                let mut strings = Vec::new();
                for track_index in indices {
                    let track_at = TrackIndex::new(track_index);
                    let Some(track) = song.track(track_at) else {
                        continue;
                    };
                    // Every staff of the track: a measure of a piano takes its treble and
                    // its bass.
                    for staff in track.all_staves() {
                        let mut measures = Vec::new();
                        for index in first..=last {
                            let measure_index = MeasureIndex::new(index);
                            let Some(measure) = staff.measure(measure_index) else {
                                continue;
                            };
                            let voices = measure
                                .voices()
                                .map(|voice| copy_run(voice.beats()))
                                .collect::<Result<Vec<_>, _>>()?;
                            let time_signature =
                                measure.time_signature().map_err(EditError::Model)?;
                            measures.push(MeasureClip {
                                voices,
                                time_signature,
                                tempo: song.tempo_at(measure_index),
                                tempos: tempos
                                    .iter()
                                    .filter(|change| change.measure == measure_index)
                                    .cloned()
                                    .collect(),
                                section: song.section(measure_index),
                            });
                        }
                        staves.push((track_at, staff.index(), measures));
                        strings.push(song.open_strings(track_at, staff.index()));
                    }
                }
                Ok(Clip::Measures {
                    staves,
                    automation,
                    pedals,
                    source: Some(MeasureIndex::new(first)),
                    strings,
                })
            }
        }
    }

    /// The beat under the cursor, as Guitar Pro copies it without a selection.
    fn beat_at_cursor(&self) -> Result<Clip, EditError> {
        let at = BeatSpot::of(self.cursor);
        self.clipboard_from(Selection::Beats {
            track: self.cursor.track,
            staff: self.cursor.staff,
            voice: self.cursor.voice,
            anchor: at,
            focus: at,
        })
    }
}

/// Prepare the journal data before cutting, so a failed copy cannot remove music.
fn copy_run<'a>(
    beats: impl Iterator<Item = BeatView<'a>>,
) -> Result<Option<crate::PastedBeats>, EditError> {
    let beats: Vec<_> = beats
        .filter(|b| b.kind() != BeatKind::Empty)
        .map(|b| CopiedBeat::from_view(&b))
        .collect();
    if beats.is_empty() {
        return Ok(None);
    }
    crate::PastedBeats::new(&beats, true).map(Some)
}

/// The commands that paste copied beats at `cursor`, or over the beats of `selection`; with
/// the voice they go into and the first and last beat put in. `partial` is whether the copy
/// starts and ends partway through a bar.
fn beats_at(
    song: &Song,
    cursor: Cursor,
    selection: Option<Selection>,
    groups: &[BeatGroup],
    (partial_start, partial_end): (bool, bool),
) -> Result<(Vec<Command>, BeatPosition, BeatSpot, BeatSpot), EditError> {
    // As Guitar Pro: copied beats replace the selected ones whatever their
    // lengths (as many as fit stay, more are added, fewer leave the rest of the
    // selection out); with only the cursor they overwrite from its beat, as
    // many beats as were copied (up to the bar's end).
    let (voice, start, remove) = match selection {
        Some(Selection::Beats {
            track,
            staff,
            voice,
            anchor,
            focus,
        }) => {
            let (first, last) = (anchor.min(focus), anchor.max(focus));
            let at = BeatPosition {
                track,
                staff,
                voice,
                measure: first.measure,
                beat: first.beat,
            };
            let first = BeatSpot {
                beat: graces::start(song, at),
                ..first
            };
            (at, first, Some((first, last)))
        }
        _ => {
            let at = cursor.position();
            // From the cursor's beat; in a bar without beats, at its start.
            if song.beat(at).is_some() {
                let start = BeatSpot {
                    measure: at.measure,
                    beat: graces::start(song, at),
                };
                // Multi-bar copies handle partial bars below.
                let remove = match groups {
                    [group] => {
                        let last = graces::overwrite_end(song, at, group);
                        Some((
                            start,
                            BeatSpot {
                                measure: at.measure,
                                beat: BeatIndex::new(last),
                            },
                        ))
                    }
                    _ => None,
                };
                (at, start, remove)
            } else {
                let start = BeatSpot {
                    measure: at.measure,
                    beat: BeatIndex::new(0),
                };
                (at, start, None)
            }
        }
    };
    // Pasting several bars at a bar grows the song when it runs past the end,
    // and replaces the bars it lands on (a copy appended after an empty bar's
    // rest left the bar with two bars' worth of beats, an 8/4 in a 4/4 bar).
    let count = groups.len();
    let needs = start.measure.get().saturating_add(count);
    let mut commands = Vec::new();
    let mut target = song.clone();
    while target.measure_count() < needs {
        let insert = Command::InsertMeasure {
            measure: MeasureIndex::new(target.measure_count()),
        };
        let _ = insert.apply(&mut target).map_err(EditError::Model)?;
        commands.push(insert);
    }
    let (start, remove) = if count > 1 && remove.is_none() {
        let last_measure = MeasureIndex::new(needs.saturating_sub(1));
        let mut first = start;
        if !partial_start {
            first.beat = BeatIndex::new(0);
        }
        // replace_beats clips the end to the destination voice.
        let end = if partial_end {
            let at = BeatPosition {
                measure: last_measure,
                beat: BeatIndex::new(0),
                ..voice
            };
            groups
                .last()
                .map_or(0, |group| graces::overwrite_end(&target, at, group))
        } else {
            usize::MAX
        };
        let last = BeatSpot {
            measure: last_measure,
            beat: BeatIndex::new(end),
        };
        (first, Some((first, last)))
    } else {
        (start, remove)
    };
    let (beat_commands, first, last) = replace_beats(&target, voice, start, remove, groups)?;
    commands.extend(beat_commands);
    Ok((commands, voice, first, last))
}

/// The commands that put copied bars at bar `first`: over the bars there, or before them
/// when `insert`. `track` is the one track they go into, if it is one.
pub(super) fn bars_at(
    song: &Song,
    first: MeasureIndex,
    insert: bool,
    (staves, automation, pedals): (&[StaffClip], &Automation, &Pedals),
    track: Option<TrackIndex>,
    options: PasteOptions,
) -> Result<Vec<Command>, EditError> {
    let count = staves.first().map_or(0, |(_, _, measures)| measures.len());
    // Bars go in before the paste when it duplicates them after the selection
    // (the song grows), and when a paste at the end would run past the song.
    let insert_at = insert.then_some(first);
    let needed = first.get().saturating_add(count);
    let mut commands = Vec::new();
    let mut target = song.clone();
    let inserts = match insert_at {
        Some(at) => (0..count)
            .map(|offset| at.get().saturating_add(offset))
            .collect::<Vec<_>>(),
        None => (target.measure_count()..needed).collect(),
    };
    for index in inserts {
        let measure = MeasureIndex::new(index);
        let insert = Command::InsertMeasure { measure };
        let _ = insert.apply(&mut target).map_err(EditError::Model)?;
        commands.push(insert);
    }
    commands.extend(paste_measures(&target, first, staves, options)?);
    let place = Place {
        start: first.get(),
        count,
        copies: 1,
        resume: if insert { first.get() } else { needed },
        track,
    };
    commands.extend(automation.paste(song, &target, &place));
    commands.extend(pedals.paste(&target, track, first.get(), (count, 1)));
    Ok(commands)
}
