//! A song's template: everything one sets up before writing (tracks, tunings, sounds, mix,
//! page and score settings, signatures and tempo of the first bar), without the music.

use gscore_gp::{Beat, BeatStatus, Lyrics, Measure, MeasureHeader, Voice};

use crate::edit::rests_for_merge as rests_for;
use crate::{MeasureIndex, ModelError, Song, SongTextField, validate};

impl Song {
    /// A copy with one bar of rests: the tracks, their sounds and tunings, the mix and the
    /// page stay, with the first bar's signatures, clefs and tempo. The notes go, and what
    /// belongs to this song alone: its title and the texts about it, lyrics, chords, sections,
    /// automation after the start, a recording or video. Artist, copyright and tab author
    /// stay: one's next song has the same.
    pub fn template(&self) -> Result<Song, ModelError> {
        let mut song = self.clone();
        // From the end on, so nothing moves into the first bar.
        for bar in (1..song.measure_count()).rev() {
            let _ = song.delete_measure(MeasureIndex::new(bar))?;
        }
        for field in [
            SongTextField::Title,
            SongTextField::Subtitle,
            SongTextField::Album,
            SongTextField::Lyricist,
            SongTextField::Composer,
            SongTextField::Instructions,
            SongTextField::Notes,
        ] {
            let _ = song.set_text(field, "")?;
        }
        song.media_state = None;
        let inner = song.inner_mut();
        inner.words_and_music.clear();
        inner.comments.clear();
        inner.lyrics = Lyrics::default();
        inner.sync_points.clear();
        inner.orphan_tempos.clear();
        inner.anacrusis = false;
        inner.backing_track_audio = None;
        inner.backing_track_audio_path = None;
        inner.gpif_backing_track = None;
        inner.backing_track_enabled = None;
        inner.backing_track_frame_padding = 0;
        inner.gpif_audio_tracks = None;
        inner.gpif_assets = None;
        inner.score_systems_layout = None;
        for effect in &mut inner.gpif_master_effects {
            effect
                .automations
                .retain(|point| point.bar == 0 && at_start(point.position));
        }
        let Some(header) = inner.measure_headers.first_mut() else {
            return Err(ModelError::Invalid("the song has no bars".to_owned()));
        };
        let rests = rests_for(&header.time_signature)?;
        *header = MeasureHeader {
            time_signature: header.time_signature.clone(),
            key_signature: header.key_signature.clone(),
            tempo: header.tempo,
            tempo_mark: header.tempo_mark,
            tempo_name: header.tempo_name.clone(),
            hide_tempo: header.hide_tempo,
            triplet_feel: header.triplet_feel.clone(),
            ..MeasureHeader::default()
        };
        for track in &mut inner.tracks {
            track.solo = false;
            track.gpif_diagram_ids.clear();
            track.gpif_lyrics.clear();
            track.gpif_systems_layout = None;
            let further = track.staves.iter_mut();
            let measures = further
                .flat_map(|staff| staff.measures.iter_mut())
                .chain(track.measures.iter_mut());
            for measure in measures {
                empty(measure, &rests);
            }
        }
        // The edits above went past the checks of the editing methods.
        validate::check(&song)?;
        Ok(song)
    }
}

/// Whether a position in a bar is its start.
fn at_start(position: f32) -> bool {
    position <= 0.0
}

/// Takes the music out of `measure`: rests in the first voice, the others unused.
fn empty(measure: &mut Measure, rests: &[Beat]) {
    for (index, voice) in measure.voices.iter_mut().enumerate() {
        *voice = Voice {
            beats: if index == 0 {
                rests.to_vec()
            } else {
                vec![Beat {
                    status: BeatStatus::Empty,
                    ..Beat::default()
                }]
            },
            ..Voice::default()
        };
    }
    *measure = Measure {
        number: measure.number,
        start: measure.start,
        track_index: measure.track_index,
        header_index: measure.header_index,
        key_signature: measure.key_signature.clone(),
        time_signature: measure.time_signature.clone(),
        clef: measure.clef.clone(),
        has_clef: measure.has_clef,
        clef_ottava: measure.clef_ottava.clone(),
        voices: std::mem::take(&mut measure.voices),
        // What a track starts with stays: its sound, volume and pan at the first beat.
        sound_changes: kept(&measure.sound_changes, |change| change.position),
        sound_switches: kept(&measure.sound_switches, |switch| switch.position),
        mix_points: kept(&measure.mix_points, |point| point.position),
        midi_points: kept(&measure.midi_points, |point| point.position),
        ..Measure::default()
    };
}

/// The `points` at the start of their bar.
fn kept<T: Clone>(points: &[T], position: impl Fn(&T) -> f32) -> Vec<T> {
    let at_start = points.iter().filter(|point| at_start(position(point)));
    at_start.cloned().collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use crate::testing::{self, TestNote};
    use crate::{MeasureIndex, SongTextField, TrackIndex, differences};

    #[test]
    fn a_template_keeps_the_setup_and_leaves_the_music_out() {
        let notes = [TestNote::new(6, 3)];
        let mut song = testing::song_with_notes(&[(4, &notes), (4, &notes)]).unwrap();
        for bar in 1..5 {
            let _ = song.insert_measure(MeasureIndex::new(bar)).unwrap();
        }
        let _ = song.duplicate_track(TrackIndex::new(0)).unwrap();
        let _ = song.set_text(SongTextField::Title, "A song").unwrap();
        let _ = song.set_text(SongTextField::Artist, "Somebody").unwrap();
        let _ = song.set_tempo(93).unwrap();
        song.inner_mut().tracks[0].name = "Lead".to_owned();
        let before = song.clone();

        let template = song.template().unwrap();
        assert!(differences(&before, &song).is_empty(), "the song stays");
        assert_eq!(template.measure_count(), 1);
        assert_eq!(template.tracks().len(), 2);
        assert_eq!(template.tracks().next().unwrap().name(), "Lead");
        assert_eq!((template.title(), template.info().tempo), ("", 93));
        assert_eq!(template.info().artist, "Somebody");
        for track in template.tracks() {
            let measure = track.measure(MeasureIndex::new(0)).unwrap();
            assert!(
                measure
                    .voices()
                    .all(|voice| { voice.beats().all(|beat| beat.notes().len() == 0) })
            );
            assert_eq!(
                track.tuning().unwrap(),
                before.tracks().next().unwrap().tuning().unwrap()
            );
        }
        // A template's template is the same.
        assert!(differences(&template, &template.template().unwrap()).is_empty());
    }
}
