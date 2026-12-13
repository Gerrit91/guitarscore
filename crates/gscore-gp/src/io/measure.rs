//! Guitar Pro reading and writing: measure.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::*;
use fraction::ToPrimitive;

pub(crate) trait SongMeasureOps {
    fn read_measures(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()>;
    fn read_measure(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        measure: &mut Measure,
        track_index: usize,
    ) -> GpResult<()>;
    fn read_measure_v5(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        measure: &mut Measure,
        track_index: usize,
    ) -> GpResult<()>;
    fn read_voice(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        voice: &mut Voice,
        start: &mut i64,
        track_index: usize,
    ) -> GpResult<()>;
    fn write_measures(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()>;
    fn write_measure(
        &self,
        data: &mut Vec<u8>,
        track: usize,
        measure: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()>;
    fn write_voice(
        &self,
        data: &mut Vec<u8>,
        track: usize,
        measure: usize,
        voice: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()>;
}

impl SongMeasureOps for Song {
    /// Read measures. Measures are written in the following order:
    /// - measure 1/track 1
    /// - measure 1/track 2
    /// - ...
    /// - measure 1/track m
    /// - measure 2/track 1
    /// - measure 2/track 2
    /// - ...
    /// - measure 2/track m
    /// - ...
    /// - measure n/track 1
    /// - measure n/track 2
    /// - ...
    /// - measure n/track m
    fn read_measures(&mut self, data: &[u8], seek: &mut usize) -> GpResult<()> {
        for h in 0..self.measure_headers.len() {
            for t in 0..self.tracks.len() {
                self.current_track = Some(t);
                // Each track's measure carries its own copy of the header's signatures, as
                // the GP6/GP7 import gives it: layout, playback and saving read these.
                let header = item(&self.measure_headers, h, "measure header")?;
                let mut m = Measure {
                    track_index: t,
                    header_index: h,
                    time_signature: header.time_signature.clone(),
                    key_signature: header.key_signature.clone(),
                    ..Default::default()
                };
                self.current_measure_number = Some(m.number);
                if self.version.number < (5, 0, 0) {
                    self.read_measure(data, seek, &mut m, t)?;
                } else {
                    self.read_measure_v5(data, seek, &mut m, t)?;
                }
                item_mut(&mut self.tracks, t, "track")?.measures.push(m);
            }
        }
        self.current_track = None;
        self.current_measure_number = None;
        resolve_tied_frets(&mut self.tracks);
        Ok(())
    }

    /// Read measure. The measure is written as number of beats followed by sequence of beats.
    fn read_measure(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        measure: &mut Measure,
        track_index: usize,
    ) -> GpResult<()> {
        let mut voice = Voice::default();
        self.current_voice_number = Some(1);
        self.read_voice(data, seek, &mut voice, &mut measure.start, track_index)?;
        self.current_voice_number = None;
        measure.voices.push(voice);
        Ok(())
    }
    /// Read measure. Guitar Pro 5 stores twice more measures compared to Guitar Pro 3. One measure consists of two sub-measures for each of two voices.
    ///
    /// Sub-measures are followed by a  `LineBreak` stored in `byte`.
    fn read_measure_v5(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        measure: &mut Measure,
        track_index: usize,
    ) -> GpResult<()> {
        let mut start = measure.start;
        for number in 0..MAX_VOICES {
            self.current_voice_number = Some(number.saturating_add(1));
            let mut voice = Voice::default();
            self.read_voice(data, seek, &mut voice, &mut start, track_index)?;
            measure.voices.push(voice);
        }
        self.current_voice_number = None;
        if *seek < data.len() {
            measure.line_break = get_line_break(read_byte(data, seek)?);
        } else {
            measure.line_break = get_line_break(0);
        }
        Ok(())
    }

    fn read_voice(
        &mut self,
        data: &[u8],
        seek: &mut usize,
        voice: &mut Voice,
        start: &mut i64,
        track_index: usize,
    ) -> GpResult<()> {
        // Too little data left for the beat count: no beats.
        if seek.saturating_add(4) > data.len() {
            return Ok(());
        }
        let beats = read_int(data, seek)?.to_usize().unwrap_or(0);
        //Sanity check
        if beats > 256 {
            return Ok(());
        }
        for i in 0..beats {
            if seek.saturating_add(5) > data.len() {
                break;
            }
            self.current_beat_number = Some(i.saturating_add(1));
            let length = if self.version.number < (5, 0, 0) {
                self.read_beat(data, seek, voice, *start, track_index)?
            } else {
                self.read_beat_v5(data, seek, voice, &mut *start, track_index)?
            };
            *start = start.saturating_add(length);
        }
        self.current_beat_number = None;
        Ok(())
    }

    fn write_measures(&self, data: &mut Vec<u8>, version: &(u8, u8, u8)) -> GpResult<()> {
        for h in 0..self.measure_headers.len() {
            for t in 0..self.tracks.len() {
                self.write_measure(data, t, h, version)?;
            }
        }
        Ok(())
    }
    fn write_measure(
        &self,
        data: &mut Vec<u8>,
        track: usize,
        measure: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()> {
        let the_measure = item(
            &item(&self.tracks, track, "track")?.measures,
            measure,
            "measure",
        )?;
        if version.0 < 5 {
            self.write_voice(data, track, measure, 0, version)?;
        } else {
            // Guitar Pro 5 always has two voices per bar, and readers read two: a bar with
            // fewer (one voice, as GP6/GP7 and GP3/GP4 store it) gets the voice Guitar Pro
            // writes for an unused one, a single empty quarter beat. Voices past the second
            // are not written (the save's re-read reports them).
            for v in 0..MAX_VOICES {
                if v < the_measure.voices.len() {
                    self.write_voice(data, track, measure, v, version)?;
                } else {
                    let strings = &item(&self.tracks, track, "track")?.strings;
                    let empty = Beat {
                        status: BeatStatus::Empty,
                        ..Beat::default()
                    };
                    write_i32(data, 1);
                    self.write_beat(data, &empty, strings, version)?;
                }
            }
            if version.0 == 5 {
                write_byte(data, from_line_break(&the_measure.line_break));
            }
        }
        Ok(())
    }
    fn write_voice(
        &self,
        data: &mut Vec<u8>,
        track: usize,
        measure: usize,
        voice: usize,
        version: &(u8, u8, u8),
    ) -> GpResult<()> {
        let the_track = item(&self.tracks, track, "track")?;
        let beats = &item(
            &item(&the_track.measures, measure, "measure")?.voices,
            voice,
            "voice",
        )?
        .beats;
        write_i32(data, beats.len().to_i32_gp("beats count")?);
        for beat in beats {
            let fitted = notes_on_own_strings(beat, the_track);
            let beat = fitted.as_ref().unwrap_or(beat);
            if version.0 == 3 {
                self.write_beat_v3(data, beat)?;
            } else {
                self.write_beat(data, beat, &the_track.strings, version)?;
            }
        }
        Ok(())
    }
}

/// `beat` with every note on a string of its own from 1 to 7, as GP3-5 store a beat's notes
/// (one bit per string, then the notes in string order); `None` when it already is.
///
/// Two notes on one string set one bit but wrote two notes, and the reader then took the
/// second note's bytes for whatever came next: every bar after it was garbage (a drum beat
/// from a GP7 file, whose kit has no real strings, made Guitar Pro 5 exports of band songs
/// unreadable). A drum note sounds its MIDI note on any string, so it moves to a free one,
/// the track's own strings first. A fretted note would change pitch on another string, so
/// a second one on the same string is left out, as is a drum note with no string left (the
/// save's re-read reports what is missing).
fn notes_on_own_strings(beat: &Beat, track: &Track) -> Option<Beat> {
    let fits = |string: i8| (1..=7).contains(&string);
    let mut taken = [false; 8];
    let mut clash = false;
    for note in &beat.notes {
        let slot = usize::try_from(note.string)
            .ok()
            .filter(|_| fits(note.string));
        match slot.and_then(|slot| taken.get_mut(slot)) {
            Some(used) if !*used => *used = true,
            _ => clash = true,
        }
    }
    if !clash {
        return None;
    }
    let own = i8::try_from(track.strings.len()).unwrap_or(7).clamp(1, 7);
    let order: Vec<i8> = (1..=own).chain(own.saturating_add(1)..=7).collect();
    let mut taken = [false; 8];
    let mut notes = Vec::with_capacity(beat.notes.len());
    let mut moved = Vec::new();
    for note in &beat.notes {
        let slot = usize::try_from(note.string)
            .ok()
            .filter(|_| fits(note.string));
        match slot.and_then(|slot| taken.get_mut(slot)) {
            Some(used) if !*used => {
                *used = true;
                notes.push(note.clone());
            }
            _ if track.percussion_track => moved.push(note.clone()),
            _ => {}
        }
    }
    for mut note in moved {
        let free = order.iter().copied().find(|string| {
            usize::try_from(*string)
                .ok()
                .and_then(|slot| taken.get(slot))
                .is_some_and(|used| !*used)
        });
        if let Some(string) = free {
            if let Some(used) = usize::try_from(string)
                .ok()
                .and_then(|slot| taken.get_mut(slot))
            {
                *used = true;
            }
            note.string = string;
            notes.push(note);
        }
    }
    Some(Beat {
        notes,
        ..beat.clone()
    })
}

/// Gives every tied note the fret of the note it continues: the last note before it on its
/// string, in its voice (another voice's when its own has none yet), in the order the
/// music plays. GP3/4 store a tied note without a fret and GP5's may be anything; the
/// lookup used to run while reading, before the bar being read was part of the track,
/// and took the first note of a bar instead of the last.
fn resolve_tied_frets(tracks: &mut [Track]) {
    use std::collections::HashMap;
    for track in tracks {
        // The last fret on each string, by voice and over all voices.
        let mut by_voice: HashMap<(usize, i8), i16> = HashMap::new();
        let mut any_voice: HashMap<i8, i16> = HashMap::new();
        for measure in &mut track.measures {
            for (voice_index, voice) in measure.voices.iter_mut().enumerate() {
                for beat in voice
                    .beats
                    .iter_mut()
                    .filter(|beat| beat.status != BeatStatus::Empty)
                {
                    for note in &mut beat.notes {
                        if note.kind == NoteType::Tie
                            && let Some(&fret) = by_voice
                                .get(&(voice_index, note.string))
                                .or_else(|| any_voice.get(&note.string))
                        {
                            note.value = fret;
                        }
                        by_voice.insert((voice_index, note.string), note.value);
                        any_voice.insert(note.string, note.value);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod own_string_tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn beat_with(strings_values: &[(i8, i16)]) -> Beat {
        Beat {
            notes: strings_values
                .iter()
                .map(|(string, value)| Note {
                    string: *string,
                    value: *value,
                    ..Note::default()
                })
                .collect(),
            ..Beat::default()
        }
    }

    fn track(percussion: bool) -> Track {
        Track {
            percussion_track: percussion,
            strings: vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
            ..Track::default()
        }
    }

    #[test]
    fn a_tied_note_continues_the_last_note_on_its_string() {
        let note = |string: i8, value: i16, kind: NoteType| Note {
            string,
            value,
            kind,
            ..Note::default()
        };
        let beat = |notes: Vec<Note>| Beat {
            notes,
            ..Beat::default()
        };
        let bar = |beats: Vec<Beat>| Measure {
            voices: vec![Voice {
                beats,
                ..Voice::default()
            }],
            ..Measure::default()
        };
        // Bar 1 starts with 12 and ends with 15 on the high string; bar 2 holds it, then
        // plays 12 and 15 and holds the 15 again within the bar.
        let mut tracks = vec![Track {
            measures: vec![
                bar(vec![
                    beat(vec![note(1, 12, NoteType::Normal)]),
                    beat(vec![note(1, 15, NoteType::Normal)]),
                ]),
                bar(vec![
                    beat(vec![note(1, 0, NoteType::Tie)]),
                    beat(vec![note(1, 12, NoteType::Normal)]),
                    beat(vec![note(1, 15, NoteType::Normal)]),
                    beat(vec![note(1, 3, NoteType::Tie)]),
                ]),
            ],
            ..track(false)
        }];
        resolve_tied_frets(&mut tracks);
        let frets: Vec<i16> = tracks[0].measures[1].voices[0]
            .beats
            .iter()
            .map(|beat| beat.notes[0].value)
            .collect();
        assert_eq!(
            frets,
            [15, 12, 15, 15],
            "each tie holds the note just before it"
        );
    }

    #[test]
    fn notes_on_their_own_strings_are_written_as_they_are() {
        assert!(notes_on_own_strings(&beat_with(&[(1, 3), (6, 5)]), &track(false)).is_none());
        assert!(notes_on_own_strings(&beat_with(&[(6, 35), (5, 38)]), &track(true)).is_none());
    }

    #[test]
    fn drum_notes_sharing_a_string_move_to_free_ones() {
        let fitted = notes_on_own_strings(&beat_with(&[(6, 35), (6, 93), (9, 42)]), &track(true))
            .expect("moved");
        let mut strings: Vec<i8> = fitted.notes.iter().map(|note| note.string).collect();
        strings.sort_unstable();
        strings.dedup();
        assert_eq!(strings.len(), 3, "{:?}", fitted.notes);
        // Every drum keeps its sound (its MIDI note), on strings the track has.
        let mut values: Vec<i16> = fitted.notes.iter().map(|note| note.value).collect();
        values.sort_unstable();
        assert_eq!(values, vec![35, 42, 93]);
        assert!(strings.iter().all(|string| (1..=6).contains(string)));
    }

    #[test]
    fn a_second_fretted_note_on_a_string_is_left_out() {
        let fitted =
            notes_on_own_strings(&beat_with(&[(2, 3), (2, 5)]), &track(false)).expect("fitted");
        assert_eq!(fitted.notes.len(), 1);
        assert_eq!(fitted.notes[0].value, 3);
    }

    /// A GP5 save of a drum beat whose notes share a string reads back with every note, and
    /// the bars after it are intact.
    #[test]
    fn a_gp5_save_of_drums_sharing_a_string_reads_back_whole() {
        let mut song = Song::default();
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/multi_staff.gp"
        ));
        song.read_gp(bytes).unwrap();
        let drums = song
            .tracks
            .iter()
            .position(|track| track.percussion_track)
            .expect("a drum track");
        // Every note of the drum track's first beat with a note onto one string, plus one.
        let (measure, voice, beat) = song.tracks[drums]
            .measures
            .iter()
            .enumerate()
            .find_map(|(m, measure)| {
                measure.voices.iter().enumerate().find_map(|(v, voice)| {
                    voice
                        .beats
                        .iter()
                        .position(|beat| !beat.notes.is_empty())
                        .map(|b| (m, v, b))
                })
            })
            .expect("a drum beat");
        let target = &mut song.tracks[drums].measures[measure].voices[voice].beats[beat];
        let mut extra = target.notes[0].clone();
        extra.value = 93;
        target.notes.push(extra);
        for note in &mut target.notes {
            note.string = 6;
        }
        let count = target.notes.len();
        let data = song.write((5, 1, 0), None).unwrap();
        let mut back = Song::default();
        back.read_gp5(&data).unwrap();
        let read = &back.tracks[drums].measures[measure].voices[voice].beats[beat];
        assert_eq!(read.notes.len(), count);
        // The bars after it read back with the original's beats.
        for (track, (before, after)) in song.tracks.iter().zip(&back.tracks).enumerate() {
            for (m, (a, b)) in before.measures.iter().zip(&after.measures).enumerate() {
                let beats = |measure: &Measure| {
                    measure
                        .voices
                        .iter()
                        .take(2)
                        .map(|voice| {
                            voice
                                .beats
                                .iter()
                                .filter(|beat| beat.status != BeatStatus::Empty)
                                .count()
                        })
                        .sum::<usize>()
                };
                assert_eq!(beats(a), beats(b), "track {track}, bar {m}");
            }
        }
    }
}
