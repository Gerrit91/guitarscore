//! What a share link may leave out of a song to be shorter.

use crate::Song;

impl Song {
    /// A copy without Guitar Pro's own sound data, for a shorter share link: each track's
    /// RSE sound (`<Sounds>`, `<AudioEngineState>`), its RSE channel strip, Guitar Pro's
    /// playback settings (palm-mute strength, auto-brush, playing style and the like), its
    /// articulation table (`<InstrumentSet>`) and its RSE sound changes during the song.
    ///
    /// The music, the tracks' MIDI programs, volume, pan, tuning and drum notes stay: a
    /// write then gives every track the sound Guitar Pro gives its program and the
    /// articulation table of its instrument type, as for a track from a GP5 file, and drum
    /// notes are written from their MIDI note. GuitarScore's own sound state is apart from
    /// this and untouched.
    pub fn without_guitar_pro_sound(&self) -> Self {
        let mut song = self.clone();
        for track in &mut song.inner_mut().tracks {
            track.gpif_sounds = None;
            track.gpif_audio_engine = None;
            track.gpif_channel_strip = None;
            // Without the list of what is switched off, those points would be heard.
            for target in [crate::MixTarget::Volume, crate::MixTarget::Pan] {
                if !track.plays_mix_points(target) {
                    for measure in &mut track.measures {
                        measure.mix_points.retain(|point| point.target != target);
                    }
                }
            }
            track.gpif_bypassed_automations = None;
            track.gpif_playback.clear();
            track.gpif_instrument_set = None;
            for staff in track.staves_mut() {
                for measure in staff.measures.iter_mut() {
                    measure.sound_changes.clear();
                }
            }
        }
        song
    }
}
