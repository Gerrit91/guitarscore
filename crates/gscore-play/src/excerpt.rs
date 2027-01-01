//! A one-beat excerpt of a song: the notes of one beat (all voices of its track that
//! start there, and their grace notes) with every effect, as the song plays them, moved to tick 0. The app plays
//! it to let a palette click be heard.

use std::sync::Arc;

use gscore_model::{BeatPosition, MeasureIndex, ModelError, Song, StringNumber, TrackIndex};

use crate::build;
use crate::event::{Channel, MidiEvent, controller};
use crate::performance::Performance;
use crate::sequence::TimedEvent;
use crate::sequence::{Sequence, rank};
use crate::tempo::{PPQ, TempoMap};

/// The excerpt never lasts longer than this (a let-ring or long note is cut): two whole
/// notes.
const MAX_TICKS: u64 = 8 * PPQ as u64;
/// How long the excerpt runs on after its last note-off, for the release: a whole note.
const RELEASE_TAIL: u64 = 4 * PPQ as u64;

impl Sequence {
    /// `track` alone, without notes: its sound and how it is played, for notes played
    /// live through it (a monitored MIDI input). `None` for a track the song lacks.
    pub fn track_excerpt(song: &Song, track: TrackIndex) -> Result<Option<Sequence>, ModelError> {
        if song.track(track).is_none() {
            return Ok(None);
        }
        let (measures, _) = crate::timeline::measure_spans(song)?;
        let none = |_: &crate::sounding::Sounding| false;
        let collected = build::collect(song, &[track], &measures, Some(&none), None, None)?;
        let mut performance = Performance {
            places: Vec::new(),
            soloed: false,
            silent: Vec::new(),
            tracks: collected.tracks,
            notes: Vec::new(),
            tempo: TempoMap::new(song.tempo_at(MeasureIndex::new(0))),
            measures: Vec::new(),
            end: 0,
            skipped_notes: 0,
            by_start: Vec::new(),
            engine_notes: Vec::new(),
        };
        performance.index_by_start();
        performance.index_engine_notes();
        let midi = crate::midi::derive(&performance);
        Ok(Some(Sequence {
            tracks: midi.tracks,
            events: midi.events,
            tempo: performance.tempo.clone(),
            measures: Vec::new(),
            end: 0,
            skipped_notes: 0,
            degraded_pitch_bends: midi.degraded_pitch_bends,
            performance: Arc::new(performance),
        }))
    }

    /// The beat at `at` alone, with its effects, from tick 0 at the tempo it is played at.
    /// `None` when the beat is not played (a muted track, a rest, a measure no pass
    /// reaches) or has no sounding note.
    pub fn beat_excerpt(song: &Song, at: BeatPosition) -> Result<Option<Sequence>, ModelError> {
        Sequence::excerpt(song, at, None)
    }

    /// The note on `string` of the beat at `at` alone (with its grace notes and effects),
    /// as [`Sequence::beat_excerpt`] plays the beat: an entered note heard as the song will
    /// play it, through its track's own sound. `None` when that note is not played.
    pub fn note_excerpt(
        song: &Song,
        at: BeatPosition,
        string: StringNumber,
    ) -> Result<Option<Sequence>, ModelError> {
        Sequence::excerpt(song, at, Some(string))
    }

    /// The beat at `at`, all of its notes or only the one on `string`.
    fn excerpt(
        song: &Song,
        at: BeatPosition,
        string: Option<StringNumber>,
    ) -> Result<Option<Sequence>, ModelError> {
        let Some(track) = song.track(at.track) else {
            return Ok(None);
        };
        if track.is_muted() {
            return Ok(None);
        }
        let (measures, _) = crate::timeline::measure_spans(song)?;
        let Some(start) = crate::sequence::beat_tick(&measures, song, at) else {
            return Ok(None);
        };
        // The beat's notes at the first pass of its measure (later passes repeat them),
        // and only those of the staff being edited: a piano's bass staff is heard on its
        // own, not with its treble.
        let keep = |note: &crate::sounding::Sounding| note.onset == start;
        let collected =
            build::collect(song, &[at.track], &measures, Some(&keep), None, Some(start))?;
        // A staff's strings are numbered from `STAFF_STRINGS` times its index: keep the
        // notes of `at`'s staff.
        let first = u8::try_from(at.staff.get())
            .ok()
            .and_then(|staff| staff.checked_mul(build::STAFF_STRINGS));
        let on_staff = |note: &crate::performance::PlayedNote| {
            let note_string = note.string;
            first.is_some_and(|first| match string {
                Some(string) => note_string == first.saturating_add(string.get()),
                None => {
                    note_string >= first && note_string < first.saturating_add(build::STAFF_STRINGS)
                }
            })
        };
        let mut notes: Vec<crate::performance::PlayedNote> =
            collected.notes.into_iter().filter(on_staff).collect();
        if notes.is_empty() {
            return Ok(None);
        }
        // Grace notes before the beat belong to it: the excerpt starts with the first.
        let origin = notes.iter().map(|note| note.start).fold(start, u64::min);
        for note in &mut notes {
            note.start = note.start.saturating_sub(origin);
            note.end = note.end.saturating_sub(origin).min(MAX_TICKS);
            note.written_end = note.written_end.saturating_sub(origin).min(note.end);
            note.onset = note.onset.saturating_sub(origin);
        }
        // The beat plays in the sound in force where it starts; the switches around it
        // are not part of the excerpt (their ticks are the song's, not the excerpt's).
        let mut tracks = collected.tracks;
        for track in &mut tracks {
            track.sound = track.sound_at(origin);
            track.initial_lane = track.lane_at(origin);
            track.hold_level(origin);
            track.hold_wah(origin);
            track.sound_changes.clear();
            track.mix_changes.clear();
        }
        let bpm = song.tempo_at(at.measure);
        let mut performance = Performance {
            places: Vec::new(),
            soloed: false,
            silent: Vec::new(),
            tracks,
            notes,
            tempo: TempoMap::new(bpm),
            measures: Vec::new(),
            end: 0,
            skipped_notes: collected.skipped_notes,
            by_start: Vec::new(),
            engine_notes: Vec::new(),
        };
        performance.index_by_start();
        performance.index_engine_notes();
        let midi = crate::midi::derive(&performance);
        let mut events = midi.events;
        events.retain(|event| event.tick <= MAX_TICKS);
        // Run on after the last note-off while its release fades. The player centers every
        // bend when the sequence ends, so a bent release still ringing is faded out (its
        // borrowed channel's expression to 0) just before, instead of pulled back down.
        let end = events
            .iter()
            .map(|event| event.tick)
            .max()
            .unwrap_or(0)
            .saturating_add(RELEASE_TAIL);
        let base: Vec<Channel> = midi.tracks.iter().map(|track| track.channel).collect();
        let mut borrowed: Vec<Channel> = midi
            .channels
            .iter()
            .copied()
            .filter(|channel| !base.contains(channel))
            .collect();
        borrowed.sort_by_key(|channel| channel.get());
        borrowed.dedup();
        for channel in borrowed {
            for (tick, controller) in [
                (end.saturating_sub(1), controller::EXPRESSION),
                (end, controller::ALL_SOUND_OFF),
            ] {
                events.push(TimedEvent {
                    tick,
                    track: 0,
                    event: MidiEvent::Control {
                        channel,
                        controller,
                        value: 0,
                    },
                });
            }
        }
        events.sort_by_key(|event| (event.tick, rank(&event.event)));
        performance.end = end;
        Ok(Some(Sequence {
            tracks: midi.tracks,
            events,
            tempo: performance.tempo.clone(),
            measures: Vec::new(),
            end,
            skipped_notes: performance.skipped_notes,
            degraded_pitch_bends: midi.degraded_pitch_bends,
            performance: Arc::new(performance),
        }))
    }
}
