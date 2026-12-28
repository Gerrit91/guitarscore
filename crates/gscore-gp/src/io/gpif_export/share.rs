//! A song as a share link carries it: what a GP7 save works out again by itself is left
//! out, so the link is shorter and the song saves the same.

use crate::io::{FORTE, gpif_import};
use crate::model::enums::BeatStatus;
use crate::model::lyric::Lyrics;
use crate::model::measure::Measure;
use crate::model::song::Song;

use super::helpers::velocity_to_dynamic;
use super::instrument::{Instrument, PitchContext, written_pitch};

impl Song {
    /// A copy without the GP7 data a save computes again, so a GP7 save of it writes the
    /// same file (stem directions aside):
    ///
    /// - a note's kept written pitch when it is the spelling the writer works out from the
    ///   string, fret, tuning and key (or the writer would not use it, the note having
    ///   moved since it was read);
    /// - a track's kept instrument set when it is Guitar Pro's for the instrument type (or
    ///   the writer would not use it);
    /// - a note's kept articulation when the writer picks the same one without it (a drum's
    ///   is found from its MIDI note);
    /// - a rest's kept dynamic when it is the one the writer carries on from the beat
    ///   before;
    /// - a beat's stem directions when Guitar Pro chose them (not the user): Guitar Pro and
    ///   the editor place automatic stems again;
    /// - lyrics whose track is not in the song (a save writes lyrics only on their track).
    ///
    /// What the style sheet says of the page's lines is added in the link's form.
    pub fn for_sharing(&self) -> Song {
        let mut song = self.clone();
        if usize::from(song.lyrics.track_choice) >= song.tracks.len() {
            song.lyrics = Lyrics::default();
        }
        let keys: Vec<i8> = song
            .measure_headers
            .iter()
            .map(|header| header.key_signature.key)
            .collect();
        let programs: Vec<i32> = self
            .tracks
            .iter()
            .map(|track| super::track_program(self, track))
            .collect();
        let instruments: Vec<Instrument> = self
            .tracks
            .iter()
            .zip(&programs)
            .map(|(track, program)| Instrument::of(track, *program))
            .collect();
        for ((track, program), instrument) in
            song.tracks.iter_mut().zip(&programs).zip(&instruments)
        {
            let kept = track.gpif_instrument_set.take();
            if Instrument::of(track, *program).set_xml != instrument.set_xml {
                track.gpif_instrument_set = kept;
            }
        }
        // The writer works on note strings in GPIF order (1 is the lowest): decide there.
        gpif_import::flip_note_strings(&mut song.tracks);
        for (track, instrument) in song.tracks.iter_mut().zip(&instruments) {
            let staff = Staff {
                strings: &[],
                transpose: track.notation_transpose(),
                percussion: track.percussion_track,
                keys: &keys,
                instrument,
            };
            let strings = track.strings.clone();
            leave_out_computed(
                &mut track.measures,
                Staff {
                    strings: &strings,
                    ..staff
                },
            );
            for extra in &mut track.staves {
                let strings = extra.strings.clone();
                leave_out_computed(
                    &mut extra.measures,
                    Staff {
                        strings: &strings,
                        ..staff
                    },
                );
            }
        }
        gpif_import::flip_note_strings(&mut song.tracks);
        song.page_lines = self.page_lines_to_share();
        song
    }
}

/// What the writer works a staff's notes out from.
#[derive(Clone, Copy)]
struct Staff<'a> {
    /// The staff's strings, highest first.
    strings: &'a [(i8, i8)],
    /// The track's transposition in semitones.
    transpose: i32,
    percussion: bool,
    /// The bars' keys.
    keys: &'a [i8],
    instrument: &'a Instrument,
}

/// One staff's part of [`Song::for_sharing`], walking it as the writer does (the
/// running velocity goes from bar to bar, voice by voice, skipping empty beats and
/// voices).
fn leave_out_computed(measures: &mut [Measure], staff: Staff<'_>) {
    let mut previous_velocity = FORTE;
    for (index, measure) in measures.iter_mut().enumerate() {
        let context = PitchContext {
            strings: staff.strings,
            transpose: staff.transpose,
            percussion: staff.percussion,
            key: staff.keys.get(index).copied().unwrap_or(0),
        };
        for voice in &mut measure.voices {
            if voice
                .beats
                .iter()
                .all(|beat| beat.status == BeatStatus::Empty)
            {
                continue;
            }
            for beat in voice
                .beats
                .iter_mut()
                .filter(|beat| beat.status != BeatStatus::Empty)
            {
                let velocity = beat
                    .notes
                    .first()
                    .map_or(previous_velocity, |note| note.velocity);
                previous_velocity = velocity;
                let kept = &mut beat.kept;
                if !beat.notes.is_empty()
                    || kept.rest_dynamic.as_deref() == Some(velocity_to_dynamic(velocity))
                {
                    kept.rest_dynamic = None;
                }
                if !kept.stem_orientation_user_defined && kept.user_stem_orientation.is_none() {
                    kept.stem_orientation = None;
                    kept.concert_stem_orientation = None;
                }
                for note in &mut beat.notes {
                    if note.gpif_pitch.is_some() {
                        let with_kept = written_pitch(note, context);
                        let kept_pitch = note.gpif_pitch.take();
                        if written_pitch(note, context) != with_kept {
                            // The file's own spelling: it stays.
                            note.gpif_pitch = kept_pitch;
                        }
                    }
                    if note.gpif_articulation.is_some() {
                        let with_kept = staff.instrument.articulation(note, staff.percussion);
                        let kept_articulation = note.gpif_articulation.take();
                        if staff.instrument.articulation(note, staff.percussion) != with_kept {
                            note.gpif_articulation = kept_articulation;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::model::song::Song;

    fn read(bytes: &[u8]) -> Song {
        let mut song = Song::default();
        song.read_gp(bytes).unwrap();
        song
    }

    /// The GPIF a song saves to, without the stem directions Guitar Pro chose.
    fn without_stems(xml: &str) -> String {
        let mut out = xml.to_owned();
        for name in [
            "TransposedPitchStemOrientation",
            "ConcertPitchStemOrientation",
        ] {
            let open = format!("<{name}>");
            let close = format!("</{name}>");
            while let Some(start) = out.find(&open) {
                let Some(end) = out[start..].find(&close) else {
                    break;
                };
                let stop = start.saturating_add(end).saturating_add(close.len());
                out.replace_range(start..stop, "");
            }
        }
        out
    }

    /// A song for sharing, back from the link, saves to the same GPIF as the song, stem
    /// directions aside.
    #[test]
    fn a_song_for_sharing_saves_the_same_file() {
        let songs: [(&str, &[u8]); 4] = [
            (
                "multi_staff",
                include_bytes!("../../../../../testdata/basic/multi_staff.gp"),
            ),
            (
                "advanced_ornaments",
                include_bytes!("../../../../../testdata/basic/advanced_ornaments.gp"),
            ),
            (
                "note_lengths",
                include_bytes!("../../../../../testdata/basic/note_lengths.gp"),
            ),
            (
                "steel_guitar_dadgad",
                include_bytes!("../../../../../testdata/basic/steel_guitar_dadgad.gp"),
            ),
        ];
        for (name, bytes) in songs {
            let mut song = read(bytes);
            // A spelling of the file's own (as A# where the writer works out Bb) stays.
            let own = song
                .tracks
                .iter_mut()
                .flat_map(|track| &mut track.measures)
                .flat_map(|measure| &mut measure.voices)
                .flat_map(|voice| &mut voice.beats)
                .flat_map(|beat| &mut beat.notes)
                .find_map(|note| note.gpif_pitch.as_deref_mut());
            if let Some(kept) = own {
                kept.concert.step = "X".to_owned();
            }
            let shared = song.for_sharing();
            assert_eq!(
                without_stems(&shared.write_gpif().unwrap()),
                without_stems(&song.write_gpif().unwrap()),
                "{name}"
            );
        }
    }

    /// The copy for sharing saves to the same GPIF as the song.
    #[test]
    fn a_song_for_sharing_saves_the_same_pitches() {
        let songs: [(&str, &[u8]); 3] = [
            (
                "multi_staff",
                include_bytes!("../../../../../testdata/basic/multi_staff.gp"),
            ),
            (
                "advanced_ornaments",
                include_bytes!("../../../../../testdata/basic/advanced_ornaments.gp"),
            ),
            (
                "steel_guitar_dadgad",
                include_bytes!("../../../../../testdata/basic/steel_guitar_dadgad.gp"),
            ),
        ];
        for (name, bytes) in songs {
            let song = read(bytes);
            let shared = song.for_sharing();
            let kept = |song: &Song| {
                song.tracks
                    .iter()
                    .flat_map(|track| &track.measures)
                    .flat_map(|measure| &measure.voices)
                    .flat_map(|voice| &voice.beats)
                    .flat_map(|beat| &beat.notes)
                    .filter(|note| note.gpif_pitch.is_some())
                    .count()
            };
            assert!(kept(&shared) <= kept(&song), "{name}");
            let pitches = |xml: &str| -> Vec<String> {
                xml.split("<Property name=\"")
                    .filter(|part| {
                        part.starts_with("ConcertPitch") || part.starts_with("TransposedPitch")
                    })
                    .map(|part| {
                        part.split("</Property>")
                            .next()
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .collect()
            };
            assert_eq!(
                pitches(&shared.write_gpif().unwrap()),
                pitches(&song.write_gpif().unwrap()),
                "{name}"
            );
        }
    }
}
