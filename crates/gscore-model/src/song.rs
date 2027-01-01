//! [`Song`]: the document, wrapping the Guitar Pro song data.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::ModelError;
use crate::issues::{self, Issue};
use crate::position::{BeatPosition, MeasureIndex, StaffIndex, TrackIndex};
use crate::validate;
use crate::views::{BeatView, MeasureView, TrackView};

/// A complete score: metadata and tracks.
///
/// Created by `gscore-io` when a file is opened, or with [`Song::default`] for a new,
/// empty document. Always satisfies the invariants checked on creation.
#[derive(Debug, Clone, Default)]
pub struct Song {
    inner: gscore_gp::Song,
    /// One stamp per measure; see [`Song::measure_stamp`].
    stamps: Vec<u64>,
    /// Whether the tracks' transposition is applied when the song plays: the toolbar's
    /// on/off switch. A listening aid, not part of the Guitar Pro file: a loaded song
    /// starts with it off, and saving does not write it.
    pub(crate) transpose_active: bool,
    /// GuitarScore's own song-wide sound state (the mixer's buses, ...), opaque to the
    /// model. It has no field in the Guitar Pro format and is saved in the song's notes;
    /// `None` when the song brings none and follows the program's own settings.
    sound_state: Option<String>,
    /// GuitarScore's own recording/video source and sync points, opaque to the model and
    /// saved in the song's GuitarScore notes block, separately from the mixer's state.
    pub(crate) media_state: Option<String>,
    /// GuitarScore's score views, tracks by their key (see [`crate::score_views`]).
    pub(crate) score_views: Vec<crate::score_views::StoredView>,
}

/// The source of measure stamps, shared by all songs so a stamp is never reused.
static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);

/// A stamp no measure had before.
fn new_stamp() -> u64 {
    NEXT_STAMP.fetch_add(1, Ordering::Relaxed)
}

impl Song {
    /// Wraps Guitar Pro song data after checking the invariants.
    pub(crate) fn from_inner(mut inner: gscore_gp::Song) -> Result<Self, ModelError> {
        crate::score_views::key_tracks(&mut inner);
        let stamps = inner.measure_headers.iter().map(|_| new_stamp()).collect();
        // A song saved transposed plays transposed when it is opened again.
        let transpose_active = inner
            .tracks
            .iter()
            .any(|track| !track.percussion_track && track.transpose_sound != 0);
        let song = Song {
            inner,
            stamps,
            transpose_active,
            sound_state: None,
            media_state: None,
            score_views: Vec::new(),
        };
        validate::check(&song)?;
        Ok(song)
    }

    pub(crate) fn inner(&self) -> &gscore_gp::Song {
        &self.inner
    }

    /// The wrapped data for an edit that cannot leave the song inconsistent (metadata,
    /// lyrics); prefer [`Song::edit_metadata`] in new code.
    pub(crate) fn inner_mut(&mut self) -> &mut gscore_gp::Song {
        &mut self.inner
    }

    /// A new score: one six-string guitar track with a single 4/4 measure of rests, ready
    /// for note entry.
    pub fn new_score() -> Result<Self, ModelError> {
        let mut song = Song::default();
        let _ = song.insert_track(TrackIndex::new(0))?;
        let _ = song.insert_measure(MeasureIndex::new(0))?;
        Ok(song)
    }

    /// A number that changes whenever measure `measure` may have changed, in any track,
    /// and is never reused: a layout cache can key a measure's layout on it. Measures that
    /// move (a measure inserted before them) keep their stamp. 0 for a missing measure.
    pub fn measure_stamp(&self, measure: MeasureIndex) -> u64 {
        self.stamps.get(measure.get()).copied().unwrap_or(0)
    }

    /// Runs `edit` on a copy of one measure of one staff, and swaps the copy in only when
    /// the edit and the measure's invariant check both succeeded (AGENTS.md rule 8:
    /// commands are transactional). Only that measure is copied and checked, so an edit
    /// costs the same in a long song as in a short one.
    pub(crate) fn edit_measure<T>(
        &mut self,
        track: TrackIndex,
        measure: MeasureIndex,
        edit: impl FnOnce(&mut gscore_gp::Measure) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        self.edit_measure_of(track, StaffIndex::new(0), measure, edit)
    }

    /// [`Self::edit_measure`] for the staff a position addresses.
    pub(crate) fn edit_measure_at<T>(
        &mut self,
        at: BeatPosition,
        edit: impl FnOnce(&mut gscore_gp::Measure) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        self.edit_measure_of(at.track, at.staff, at.measure, edit)
    }

    /// Runs `edit` on a copy of one measure of one staff of one track.
    pub(crate) fn edit_measure_of<T>(
        &mut self,
        track: TrackIndex,
        staff: StaffIndex,
        measure: MeasureIndex,
        edit: impl FnOnce(&mut gscore_gp::Measure) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        let tracks = self.inner.tracks.len();
        let tracks_slot = self.inner.tracks.get_mut(track.get()).ok_or_else(|| {
            ModelError::Invalid(format!("{track}: the song has {tracks} track(s)"))
        })?;
        let slot = if staff.get() == 0 {
            tracks_slot.measures.get_mut(measure.get())
        } else {
            let staves = tracks_slot.staves.len();
            tracks_slot
                .staves
                .get_mut(staff.get().saturating_sub(1))
                .ok_or_else(|| {
                    ModelError::Invalid(format!("{track} has no {staff} (it has {staves})"))
                })?
                .measures
                .get_mut(measure.get())
        }
        .ok_or_else(|| ModelError::Invalid(format!("{measure}: no such measure")))?;
        let mut candidate = slot.clone();
        let value = edit(&mut candidate)?;
        validate::check_measure_data(measure, &candidate)
            .map_err(|e| validate::locate(e, &track.to_string()))?;
        *slot = candidate;
        if let Some(stamp) = self.stamps.get_mut(measure.get()) {
            *stamp = new_stamp();
        }
        Ok(value)
    }

    /// Replaces the music of `track`'s bar `measure`, every staff of it, with the music of
    /// `from_track`'s bar `from_measure` in `from`: its voices and beats, clef and repeat
    /// mark. The bar keeps its place, header and signatures. Not undoable: for a merge's
    /// own version of a bar, which is written into each new merge result. Fails, leaving
    /// the song as it was, when the tracks have other staves or the music does not fit.
    pub fn take_bar_music(
        &mut self,
        (track, measure): (TrackIndex, MeasureIndex),
        from: &Song,
        (from_track, from_measure): (TrackIndex, MeasureIndex),
    ) -> Result<(), ModelError> {
        let missing = |what: String| ModelError::Invalid(format!("{what}: no such bar"));
        let source = from
            .inner
            .tracks
            .get(from_track.get())
            .ok_or_else(|| missing(from_track.to_string()))?;
        let target = self
            .inner
            .tracks
            .get(track.get())
            .ok_or_else(|| missing(track.to_string()))?;
        if source.staves.len() != target.staves.len() {
            return Err(ModelError::Invalid(format!(
                "{track}: the bar has another number of staves"
            )));
        }
        let mut candidates = Vec::new();
        for (list, from_list) in target.measure_lists().zip(source.measure_lists()) {
            let slot = list
                .get(measure.get())
                .ok_or_else(|| missing(format!("{track}, {measure}")))?;
            let music = from_list
                .get(from_measure.get())
                .ok_or_else(|| missing(format!("{from_track}, {from_measure}")))?;
            let mut candidate = slot.clone();
            candidate.voices = music.voices.clone();
            for voice in &mut candidate.voices {
                voice.measure_index = i16::try_from(measure.get()).unwrap_or(0);
            }
            candidate.clef = music.clef.clone();
            candidate.has_clef = music.has_clef;
            candidate.clef_ottava = music.clef_ottava.clone();
            candidate.simile_mark = music.simile_mark.clone();
            validate::check_measure_data(measure, &candidate)
                .map_err(|e| validate::locate(e, &track.to_string()))?;
            candidates.push(candidate);
        }
        let Some(target) = self.inner.tracks.get_mut(track.get()) else {
            return Err(missing(track.to_string()));
        };
        for (list, candidate) in target.measure_lists_mut().zip(candidates) {
            if let Some(slot) = list.get_mut(measure.get()) {
                *slot = candidate;
            }
        }
        if let Some(stamp) = self.stamps.get_mut(measure.get()) {
            *stamp = new_stamp();
        }
        Ok(())
    }

    /// Runs `edit` directly on the song data, for edits that insert or remove whole
    /// measures. `edit` must check everything before it changes anything, so that an error
    /// leaves the song untouched; it returns the result and how the measures moved, which
    /// keeps the stamps in step.
    pub(crate) fn edit_structure<T>(
        &mut self,
        edit: impl FnOnce(&mut gscore_gp::Song) -> Result<(T, Moved), ModelError>,
    ) -> Result<T, ModelError> {
        let (value, moved) = edit(&mut self.inner)?;
        match moved {
            Moved::Inserted(at) => {
                let at = at.get().min(self.stamps.len());
                self.stamps.insert(at, new_stamp());
            }
            Moved::Removed(at) => {
                if at.get() < self.stamps.len() {
                    self.stamps.remove(at.get());
                }
            }
            Moved::Touched { first, end } => {
                let end = end.get().min(self.stamps.len());
                for stamp in self
                    .stamps
                    .get_mut(first.get().min(end)..end)
                    .unwrap_or_default()
                {
                    *stamp = new_stamp();
                }
            }
        }
        debug_assert_eq!(self.stamps.len(), self.inner.measure_headers.len());
        Ok(value)
    }

    /// Runs `edit` on the song's tracks, for edits that add, remove, duplicate or move a
    /// track. Every measure gets a new stamp afterwards: a layout cache keeps measures per
    /// track index, and after such an edit an index may name another track (several tracks
    /// can be laid out together). `edit` must check everything before it changes anything,
    /// so an error leaves the song untouched.
    pub(crate) fn edit_tracks<T>(
        &mut self,
        edit: impl FnOnce(&mut gscore_gp::Song) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        let value = edit(&mut self.inner)?;
        self.touch_all_measures();
        Ok(value)
    }

    /// Runs `edit` directly on the song's measure headers (tempo, signatures, markers).
    /// `edit` must check everything first.
    pub(crate) fn edit_headers<T>(
        &mut self,
        edit: impl FnOnce(&mut gscore_gp::Song) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        edit(&mut self.inner)
    }

    /// Gives every measure a new stamp, after an edit that changes all layouts (a time
    /// signature).
    pub(crate) fn touch_all_measures(&mut self) {
        for stamp in &mut self.stamps {
            *stamp = new_stamp();
        }
    }

    /// Runs `edit` directly on the song's metadata (text fields, tempo), which changes no
    /// measure and no layout stamp. `edit` must check everything first.
    pub(crate) fn edit_metadata<T>(
        &mut self,
        edit: impl FnOnce(&mut gscore_gp::Song) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        edit(&mut self.inner)
    }

    /// Runs `edit` on the song's tracks for settings that do not change any measure's
    /// layout (name, color, mute, solo, volume, pan). `edit` must check everything first.
    pub(crate) fn edit_track_settings<T>(
        &mut self,
        edit: impl FnOnce(&mut gscore_gp::Song) -> Result<T, ModelError>,
    ) -> Result<T, ModelError> {
        edit(&mut self.inner)
    }

    /// The title (may be empty, may be any Unicode text).
    pub fn title(&self) -> &str {
        &self.inner.name
    }

    /// The subtitle (may be empty).
    pub fn subtitle(&self) -> &str {
        &self.inner.subtitle
    }

    /// The artist (may be empty).
    pub fn artist(&self) -> &str {
        &self.inner.artist
    }

    /// The album (may be empty).
    pub fn album(&self) -> &str {
        &self.inner.album
    }

    /// Who wrote the lyrics (may be empty).
    pub fn lyricist(&self) -> &str {
        &self.inner.words
    }

    /// Who wrote the music (may be empty).
    pub fn composer(&self) -> &str {
        &self.inner.author
    }

    /// The copyright notice (may be empty).
    pub fn copyright(&self) -> &str {
        &self.inner.copyright
    }

    /// Who wrote the tablature (may be empty).
    pub fn tab_author(&self) -> &str {
        &self.inner.writer
    }

    /// Performance instructions (may be empty).
    pub fn instructions(&self) -> &str {
        &self.inner.instructions
    }

    /// Free-text notes ("notices" in Guitar Pro), one entry per line; empty if none.
    pub fn notes(&self) -> impl Iterator<Item = &str> {
        self.inner.notice.iter().map(String::as_str)
    }

    /// A copy of this song with its free-text notes replaced by `notes`.
    ///
    /// The save path keeps GuitarScore's own sound state (the mixer sends, the tones the
    /// tracks play, the buses) in these notes, under a marked block: Guitar Pro shows and
    /// keeps the field when it saves the file again, so the state survives a round trip
    /// through it.
    pub fn with_notes(&self, notes: Vec<String>) -> Self {
        let mut song = self.clone();
        song.inner.notice = notes;
        song
    }

    /// GuitarScore's own song-wide sound state (the mixer's reverb and compressor buses,
    /// and what else the app adds), an opaque payload. It has no field in the Guitar Pro
    /// format and is saved in the song's notes; `None` when the song brings none and
    /// follows the program's own settings.
    pub fn sound_state(&self) -> Option<&str> {
        self.sound_state.as_deref()
    }

    /// Replaces the song-wide sound state and gives back the previous one, so the caller
    /// can make the edit undoable. The payload is opaque to the model.
    pub(crate) fn replace_sound_state(&mut self, state: Option<String>) -> Option<String> {
        std::mem::replace(&mut self.sound_state, state)
    }

    /// The initial tempo in quarter notes per minute (always positive).
    pub fn tempo(&self) -> u32 {
        // Validated positive on creation, so the absolute value is the value.
        u32::from(self.inner.start_tempo().unsigned_abs())
    }

    /// Number of measures; every track has exactly this many.
    pub fn measure_count(&self) -> usize {
        self.inner.measure_headers.len()
    }

    /// Number of tracks.
    pub fn track_count(&self) -> usize {
        self.inner.tracks.len()
    }

    /// All tracks, in order.
    pub fn tracks(&self) -> impl ExactSizeIterator<Item = TrackView<'_>> {
        self.inner
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| TrackView::new(TrackIndex::new(i), t, self.shown_as()))
    }

    /// The song's settings its tracks are seen with.
    fn shown_as(&self) -> crate::views::ShownAs {
        crate::views::ShownAs {
            transpose_active: self.transpose_active,
            concert_tone: self.inner.page_setup.concert_tone,
            standard_reading: self.inner.page_setup.standard_reading,
        }
    }

    /// One track, or `None` if the index is out of range.
    pub fn track(&self, index: TrackIndex) -> Option<TrackView<'_>> {
        self.inner
            .tracks
            .get(index.get())
            .map(|t| TrackView::new(index, t, self.shown_as()))
    }

    /// One staff of one track (the track seen through its staff: its measures, strings,
    /// tuning and capo), or `None` if the track or the staff is out of range.
    pub fn staff(&self, track: TrackIndex, staff: StaffIndex) -> Option<TrackView<'_>> {
        self.track(track)?.on_staff(staff)
    }

    /// The measure a position addresses (on its staff), or `None` if it is out of range.
    pub fn measure_at(&self, at: BeatPosition) -> Option<MeasureView<'_>> {
        self.staff(at.track, at.staff)?.measure(at.measure)
    }

    /// The key signature in effect at `measure`, or `None` if there is no such measure.
    pub fn key_signature(&self, measure: MeasureIndex) -> Option<crate::style::KeySignature> {
        let header = self.inner.measure_headers.get(measure.get())?;
        Some(crate::style::KeySignature {
            key: header.key_signature.key,
            minor: header.key_signature.is_minor,
        })
    }

    /// The section marker at the start of `measure`, or `None` if there is none. Markers
    /// are stored with the measure headers, so every track shares them.
    pub fn section(&self, measure: MeasureIndex) -> Option<crate::style::Section> {
        let marker = self
            .inner
            .measure_headers
            .get(measure.get())?
            .marker
            .as_ref()?;
        Some(crate::style::Section {
            title: marker.title.clone(),
            color: crate::style::TrackColor::from_gp(marker.color),
        })
    }

    /// Whether any track is soloed. Then only the soloed tracks play.
    pub fn any_soloed(&self) -> bool {
        self.inner.tracks.iter().any(|track| track.solo)
    }

    /// The beat at `position`, or `None` if any part of it is out of range.
    pub fn beat(&self, position: BeatPosition) -> Option<BeatView<'_>> {
        self.staff(position.track, position.staff)?
            .measure(position.measure)?
            .voice(position.voice)?
            .beat(position.beat)
    }

    /// The octave sign the notes of a beat are written under: its own or, for a grace note,
    /// that of the beat it leads to.
    pub fn octave_at(&self, position: BeatPosition) -> Option<crate::OctaveSign> {
        let voice = self
            .staff(position.track, position.staff)?
            .measure(position.measure)?
            .voice(position.voice)?;
        for beat in voice.beats().skip(position.beat.get()) {
            if beat.octave().is_some() || !beat.is_grace() {
                return beat.octave();
            }
        }
        None
    }

    /// Problems that do not prevent opening or editing: measures that are not completely
    /// filled, notes on strings the track lacks, several notes on one string, odd frets.
    /// Empty if there are none.
    pub fn issues(&self) -> Vec<Issue> {
        issues::find(self)
    }
}

/// How a structural edit moved the measures.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Moved {
    /// A measure was inserted at this index in every track.
    Inserted(MeasureIndex),
    /// The measure at this index was removed from every track.
    Removed(MeasureIndex),
    /// The measures from `first` up to (not including) `end` were reordered: their count
    /// stayed, their content moved.
    Touched {
        first: MeasureIndex,
        end: MeasureIndex,
    },
}
