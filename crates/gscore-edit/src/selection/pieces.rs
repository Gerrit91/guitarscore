//! Copying and pasting with several cursors: each copies the note on its string, or its whole
//! beat, and each piece goes to a place of its own.
//!
//! As many cursors as pieces take one each. Otherwise the pieces go down at every cursor, as
//! far from each other as they were. A piece brings its length along. What lies between the
//! pieces stays, and where one lands inside a longer beat or rest, that one is split.

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, CopiedBeat, Duration, MeasureIndex, NoteValue, OpenStrings,
    Song, StringNumber,
};

use super::clipboard::Clip;
use super::{Selection, graces};
use crate::PastedBeats;
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::multi_cursor::order;
use crate::tab_editor::{Outcome, TabEditor};

/// What one cursor copied.
#[derive(Debug, Clone)]
pub(crate) struct Piece {
    /// Where it was.
    from: Cursor,
    /// How long after the first piece it starts.
    after: Duration,
    /// Its beat with its grace notes, or a beat with only its note; `None` where there was
    /// nothing under the cursor.
    pub(super) music: Option<(PastedBeats, NoteValue)>,
    /// What the strings it was copied from sound open.
    pub(super) strings: Option<OpenStrings>,
}

impl Piece {
    pub(super) fn is_there(&self) -> bool {
        self.music.is_some()
    }
}

/// The pieces that go to one time of a bar.
struct Landing {
    time: Duration,
    /// Each with its string.
    pieces: Vec<(u8, PastedBeats)>,
    length: NoteValue,
}

/// What a paste does to one voice of a bar.
#[derive(Default)]
struct BarEdit {
    commands: Vec<Command>,
    /// The beat each landing is on afterwards.
    beats: Vec<usize>,
    /// How many beats the voice has gained so far, and lost.
    added: usize,
    removed: usize,
}

impl BarEdit {
    /// Where the beat numbered `index` before the paste is now.
    fn now(&self, index: usize) -> usize {
        index
            .saturating_add(self.added)
            .saturating_sub(self.removed)
    }

    fn insert_rests(&mut self, voice: BeatPosition, next: &mut usize, rests: &[NoteValue]) {
        for &duration in rests {
            let at = on(voice, *next);
            self.commands.push(Command::InsertBeat { at, duration });
            self.added = self.added.saturating_add(1);
            *next = next.saturating_add(1);
        }
    }

    /// Puts `landing` in as a beat of its own before beat `next`.
    fn insert(
        &mut self,
        voice: BeatPosition,
        next: &mut usize,
        landing: &Landing,
        whole: bool,
    ) -> Result<(), EditError> {
        if whole {
            for (_, music) in &landing.pieces {
                let at = on(voice, *next);
                self.commands.push(Command::PasteBeats {
                    at,
                    music: music.clone(),
                });
                self.added = self.added.saturating_add(music.beats.len());
                *next = next.saturating_add(music.beats.len());
            }
            self.beats.push(next.saturating_sub(1));
            return Ok(());
        }
        let at = *next;
        self.insert_rests(voice, next, &[landing.length]);
        self.put_notes(on(voice, at), landing)
    }

    fn put_notes(&mut self, at: BeatPosition, landing: &Landing) -> Result<(), EditError> {
        for (string, music) in &landing.pieces {
            self.commands.push(Command::PasteNote {
                at,
                string: StringNumber::new(*string)?,
                music: music.clone(),
            });
        }
        self.beats.push(at.beat.get());
        Ok(())
    }
}

fn on(voice: BeatPosition, beat: usize) -> BeatPosition {
    BeatPosition {
        beat: BeatIndex::new(beat),
        ..voice
    }
}

/// When the beat at `at` starts in its bar; the bar's start where there is none.
fn onset(song: &Song, at: BeatPosition) -> Result<Duration, EditError> {
    Ok(song.beat_onset(at)?.unwrap_or(Duration::ZERO))
}

/// How long after the start of bar `first` bar `last` starts.
fn bars_between(song: &Song, first: usize, last: usize) -> Result<Duration, EditError> {
    let mut length = Duration::ZERO;
    for bar in first..last {
        let bar = song.bar_length(MeasureIndex::new(bar));
        length = length.checked_add(bar.unwrap_or(Duration::ZERO))?;
    }
    Ok(length)
}

/// The commands that put `landings` (in the order of time) into the voice of `voice`: whole
/// beats, or else notes that join those of a beat starting at their time.
fn put_into_bar(
    song: &Song,
    voice: BeatPosition,
    landings: &[Landing],
    whole: bool,
    keep_spacing: bool,
) -> Result<BarEdit, EditError> {
    let mut edit = BarEdit::default();
    let mut beats = Vec::new();
    let mut tuplets = Vec::new();
    let mut end = Duration::ZERO;
    let mut stored = 0_usize;
    let measure = song.measure_at(voice);
    if let Some(own) = measure.and_then(|measure| measure.voice(voice.voice)) {
        stored = own.beats().len();
        for beat in own.beats() {
            if beat.kind() == BeatKind::Empty || beat.is_grace() {
                continue;
            }
            let start = end;
            end = end.checked_add(beat.duration()?)?;
            tuplets.push(beat.note_value()?);
            beats.push((
                beat.index().get(),
                start,
                end,
                beat.kind() == BeatKind::Rest,
            ));
        }
    }
    if beats.is_empty() {
        // An unused voice holds a placeholder.
        for _ in 0..stored {
            edit.commands.push(Command::DeleteBeat { at: on(voice, 0) });
        }
        edit.removed = stored;
    }
    tuplets.extend(landings.iter().map(|landing| landing.length));
    tuplets.retain(|length| length.tuplet().is_some());
    let rests =
        |from: Duration, to: Duration| song.rests_between(voice.measure, from, to, &tuplets);
    let gap = |from: Duration, to: Duration| {
        if from >= to {
            return Ok(Vec::new());
        }
        rests(from, to).ok_or_else(|| {
            EditError::Unsupported(format!(
                "bar {}: no rests fit into the gap before a pasted note",
                voice.measure.get().saturating_add(1)
            ))
        })
    };
    let mut left = landings;
    for (index, start, until, is_rest) in beats {
        let count = left.partition_point(|landing| landing.time < until);
        let (mut own, after) = left.split_at_checked(count).unwrap_or((left, &[]));
        left = after;
        let Some(first) = own.first() else {
            continue;
        };
        let at = edit.now(index);
        let mut next = at.saturating_add(1);
        let mut time = start;
        // A group pasted at one cursor keeps its offsets. Shortening an
        // existing sounding beat must not pull the following pieces earlier.
        let mut split = is_rest || keep_spacing;
        if first.time <= start {
            own = own.get(1..).unwrap_or_default();
            if whole {
                let old = graces::start(song, on(voice, index)).get();
                let old = index.saturating_sub(old).saturating_add(1);
                next = next.saturating_sub(old);
                for _ in 0..old {
                    let at = on(voice, next);
                    edit.commands.push(Command::DeleteBeat { at });
                }
                edit.removed = edit.removed.saturating_add(old);
                edit.insert(voice, &mut next, first, whole)?;
            } else {
                let (at, duration) = (on(voice, at), first.length);
                let before = song.beat(on(voice, index));
                if before.and_then(|beat| beat.note_value().ok()) != Some(duration) {
                    edit.commands.push(Command::SetDuration { at, duration });
                }
                edit.put_notes(at, first)?;
            }
            time = start.checked_add(first.length.duration()?)?;
        } else {
            // It ends where the first piece starts.
            let lengths = gap(start, first.time)?;
            if let Some((&duration, more)) = lengths.split_first() {
                let at = on(voice, at);
                edit.commands.push(Command::SetDuration { at, duration });
                edit.insert_rests(voice, &mut next, more);
            }
            time = time.max(first.time);
        }
        for landing in own {
            split = true;
            edit.insert_rests(voice, &mut next, &gap(time, landing.time)?);
            edit.insert(voice, &mut next, landing, whole)?;
            time = landing.time.checked_add(landing.length.duration()?)?;
        }
        if split && time < until {
            let more = rests(time, until).unwrap_or_default();
            edit.insert_rests(voice, &mut next, &more);
        }
    }
    if !left.is_empty() {
        // Past the beats that are there.
        let mut next = edit.now(stored);
        let mut time = end;
        for landing in left {
            edit.insert_rests(voice, &mut next, &gap(time, landing.time)?);
            edit.insert(voice, &mut next, landing, whole)?;
            time = landing.time.checked_add(landing.length.duration()?)?;
        }
        let until = song.bar_length(voice.measure).unwrap_or(Duration::ZERO);
        let more = if time < until {
            rests(time, until)
        } else {
            None
        };
        edit.insert_rests(voice, &mut next, &more.unwrap_or_default());
    }
    Ok(edit)
}

/// A place to paste at: a voice of a bar and a time in it, and the string there.
type Target = (BeatPosition, Duration, u8);

/// Where each target's music is afterwards.
type Landed = Vec<(Target, BeatPosition)>;

/// `music` at each of `targets`: the commands, and the beat each one is on afterwards.
fn put(
    song: &Song,
    whole: bool,
    keep_spacing: bool,
    mut targets: Vec<(Target, &(PastedBeats, NoteValue))>,
) -> Result<(Vec<Command>, Landed), EditError> {
    targets.sort_by_key(|((bar, time, _), _)| (*bar, *time));
    let mut commands = Vec::new();
    let mut landed = Vec::new();
    for bar in targets.chunk_by(|((a, ..), _), ((b, ..), _)| a == b) {
        let mut landings: Vec<Landing> = Vec::new();
        let mut voice = None;
        for ((at, time, string), (music, length)) in bar {
            voice = Some(*at);
            let piece = (*string, music.clone());
            match landings.last_mut().filter(|last| last.time == *time) {
                // Two whole beats cannot share a place.
                Some(last) if whole => last.pieces = vec![piece],
                Some(last) => {
                    last.pieces.retain(|(own, _)| own != string);
                    last.pieces.push(piece);
                }
                None => landings.push(Landing {
                    time: *time,
                    pieces: vec![piece],
                    length: *length,
                }),
            }
        }
        let Some(voice) = voice else {
            continue;
        };
        let edit = put_into_bar(song, voice, &landings, whole, keep_spacing)?;
        for ((target, _), landing) in bar.iter().filter_map(|own| {
            let same = |landing: &Landing| landing.time == own.0.1;
            Some((own, landings.iter().position(same)?))
        }) {
            if let Some(&beat) = edit.beats.get(landing) {
                landed.push((*target, on(voice, beat)));
            }
        }
        commands.extend(edit.commands);
    }
    Ok((commands, landed))
}

impl TabEditor {
    /// Copies what the several cursors are on: the notes on their strings, or their beats.
    pub(crate) fn copy_at_cursors(&mut self) -> Result<(), EditError> {
        let whole = self.whole_beats;
        let song = self.song();
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        if whole {
            cursors.dedup_by_key(|cursor| cursor.position());
        }
        let mut pieces = Vec::new();
        let mut first: Option<(usize, Duration)> = None;
        for from in cursors {
            let at = from.position();
            let start = onset(song, at)?;
            let music = match song.beat(at).filter(|beat| beat.kind() != BeatKind::Empty) {
                None => None,
                Some(beat) => {
                    let music: Vec<CopiedBeat> = if whole {
                        graces::with_graces(song, at)
                            .filter_map(|at| Some(CopiedBeat::from_view(&song.beat(at)?)))
                            .collect()
                    } else {
                        let string = StringNumber::new(from.string)?;
                        CopiedBeat::of_note(&beat, string).into_iter().collect()
                    };
                    let length = beat.note_value()?;
                    let music = (!music.is_empty()).then(|| PastedBeats::new(&music, true));
                    music.transpose()?.map(|music| (music, length))
                }
            };
            if music.is_some() && first.is_none() {
                first = Some((at.measure.get(), start));
            }
            let after = match first {
                None => Duration::ZERO,
                Some((bar, before)) => {
                    let start = bars_between(song, bar, at.measure.get())?.checked_add(start)?;
                    // In another voice it can be the earlier one.
                    start.checked_sub(before.min(start))?
                }
            };
            pieces.push(Piece {
                from,
                after,
                music,
                strings: song.open_strings(at.track, at.staff),
            });
        }
        if first.is_none() {
            return Err(EditError::Unsupported(
                "there is no note under the cursors".to_owned(),
            ));
        }
        self.clipboard = Clip::Pieces { pieces, whole };
        Ok(())
    }

    /// Pastes `pieces`: one at each cursor when there are as many, else all of them at each.
    pub(super) fn paste_pieces(
        &mut self,
        pieces: &[Piece],
        whole: bool,
    ) -> Result<Outcome, EditError> {
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        if whole {
            cursors.dedup_by_key(|cursor| cursor.position());
        }
        if let [cursor] = cursors.as_mut_slice() {
            // A selection is a place to paste at, like the cursor.
            match self.selection {
                Some(Selection::Beats {
                    track,
                    staff,
                    voice,
                    anchor,
                    focus,
                }) => {
                    let first = anchor.min(focus);
                    *cursor = Cursor {
                        track,
                        staff,
                        voice,
                        measure: first.measure,
                        beat: first.beat,
                        ..*cursor
                    };
                }
                Some(selection @ Selection::Measures { track, .. }) => {
                    cursor.track = track.unwrap_or(cursor.track);
                    cursor.measure = selection.first_measure();
                    cursor.beat = BeatIndex::new(0);
                }
                None => {}
            }
        }
        let mut song = self.song().clone();
        let mut commands = Vec::new();
        let mut targets = Vec::new();
        // The place each cursor goes to.
        let mut goals = Vec::new();
        if pieces.len() == cursors.len() {
            for (cursor, piece) in cursors.iter().zip(pieces) {
                let at = cursor.position();
                let target = (on(at, 0), onset(&song, at)?, cursor.string);
                goals.push(target);
                targets.extend(piece.music.as_ref().map(|music| (target, music)));
            }
        } else {
            let mut own = pieces.iter().filter(|piece| piece.music.is_some());
            let place = |piece: &Piece| (piece.from.staff, piece.from.voice);
            let first = own.next().map(place);
            if own.any(|piece| Some(place(piece)) != first) {
                return Err(EditError::Unsupported(
                    "what was copied is from several voices or staves; paste it with as many \
                     cursors"
                        .to_owned(),
                ));
            }
            for cursor in &cursors {
                let at = cursor.position();
                let start = onset(&song, at)?;
                goals.push((on(at, 0), start, cursor.string));
                for piece in pieces {
                    let Some(music) = &piece.music else {
                        continue;
                    };
                    let mut bar = at.measure;
                    let mut time = start.checked_add(piece.after)?;
                    if piece.after > Duration::ZERO {
                        while let Some(length) = song.bar_length(bar)
                            && length > Duration::ZERO
                            && time >= length
                        {
                            time = time.checked_sub(length)?;
                            bar = MeasureIndex::new(bar.get().saturating_add(1));
                            if bar.get() >= song.measure_count() {
                                let insert = Command::InsertMeasure { measure: bar };
                                let _ = insert.apply(&mut song).map_err(EditError::Model)?;
                                commands.push(insert);
                            }
                        }
                    }
                    let to = BeatPosition {
                        measure: bar,
                        ..on(at, 0)
                    };
                    // The notes keep their strings, as those of pasted beats do.
                    targets.push(((to, time, piece.from.string), music));
                }
            }
        }
        let (edits, landed) = put(&song, whole, pieces.len() != cursors.len(), targets)?;
        commands.extend(edits);
        if commands.is_empty() {
            return Ok(Outcome::Nothing);
        }
        let mut places = self.places();
        self.execute(Command::Batch { commands }, places.cursor(), false)?;
        self.selection = None;
        // Each cursor stays with its music, on its string.
        let moved = |cursor: &Cursor| {
            let own = cursors.iter().zip(&goals);
            let mut own =
                own.filter(|(own, _)| own.position() == cursor.position() || cursors.len() == 1);
            let (own, (bar, time, _)) = own.next()?;
            let mut there = landed
                .iter()
                .filter(|((at, start, _), _)| at == bar && start == time);
            let beat = there.next().map_or(own.beat, |(_, at)| at.beat);
            Some(Cursor { beat, ..*own })
        };
        places.map(|cursor| Cursor {
            string: cursor.string,
            ..moved(cursor).unwrap_or(*cursor)
        });
        self.go_to(places);
        Ok(Outcome::Edited)
    }
}
