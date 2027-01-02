//! Playing along with linked media (M27): the song's sync points turn its sequence's tempo
//! map into the recording's, for the notes as well as the cursor, before the sequence is
//! split between the main output and the MIDI-out ports (so every output keeps the same
//! time). A map that cannot be built (a point on a bar that no longer exists, points out
//! of order) leaves the score at its own tempo and is reported once; it never stops the
//! song from playing.

use std::sync::Arc;

use gscore_model::Song;
use gscore_play::{MediaSync, Sequence, SyncPoint};

use crate::app::Heard;

use super::Playback;

/// Why linked media does not play along as it should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaProblem {
    /// The sync points made no map: the score plays at its own tempo.
    Unsynced,
    /// There is a recording and nothing to play it (a MIDI output).
    Unheard,
}

/// The linked media as playback sees it.
#[derive(Debug)]
pub(super) struct MediaLink {
    /// The sync points; empty when no media is linked or the link is off.
    points: Vec<SyncPoint>,
    /// Whether the score follows the points: only while the media plays along.
    followed: bool,
    /// The map of the sequence built last, when the points made one.
    sync: Option<MediaSync>,
    /// What went wrong, not yet reported.
    problem: Option<MediaProblem>,
    /// The recording the synthesizer plays along (decoded), and its level (0: muted).
    clip: Option<Arc<gscore_audio::Clip>>,
    /// The level of the recording while it is heard.
    gain: f32,
    /// How far the recording is transposed, in semitones.
    pitch: f32,
    /// What is heard instead of the song's tracks.
    heard: Heard,
    /// How far into the piece the recording starts (bars before it), in microseconds.
    lead: u64,
}

impl Default for MediaLink {
    fn default() -> Self {
        MediaLink {
            points: Vec::new(),
            followed: true,
            sync: None,
            problem: None,
            clip: None,
            gain: 1.0,
            pitch: 0.0,
            heard: Heard::song(),
            lead: 0,
        }
    }
}

impl Playback {
    /// Sets the linked media's sync points (none: the score plays at its own tempo). A
    /// change rebuilds the sequence in place, so playing goes on at the same tick.
    pub fn set_media_points(&mut self, song: &Song, points: Vec<SyncPoint>) -> Result<(), String> {
        if self.media.points == points {
            return Ok(());
        }
        self.media.points = points;
        if self.media.points.is_empty() {
            self.media.sync = None;
            self.media.problem = None;
        }
        self.rebuild_sequence(song)
    }

    /// Whether the song's linked media has sync points to follow.
    pub fn media_linked(&self) -> bool {
        !self.media.points.is_empty()
    }

    /// Whether playback follows the sync points now.
    pub fn follows_media(&self) -> bool {
        self.media.followed && self.media_linked()
    }

    /// Sets whether the score follows the sync points (the recording or the video plays
    /// along) or keeps its written tempo. A change rebuilds the sequence in place, so
    /// playing goes on at the same tick.
    pub fn set_media_followed(&mut self, song: &Song, followed: bool) -> Result<(), String> {
        if self.media.followed == followed {
            return Ok(());
        }
        self.media.followed = followed;
        if self.media.points.is_empty() {
            return Ok(());
        }
        if !followed {
            self.media.sync = None;
            self.media.problem = None;
        }
        self.rebuild_sequence(song)
    }

    /// The map from score ticks to media time of the sequence playing, if it follows media.
    pub fn media_sync(&self) -> Option<&MediaSync> {
        self.media.sync.as_ref()
    }

    /// What went wrong with the linked media since the last call.
    pub fn take_media_problem(&mut self) -> Option<MediaProblem> {
        self.media.problem.take()
    }

    /// Plays `clip` along with the song (`None`: no recording); kept for a synthesizer
    /// started later. With a MIDI output there is nothing to play it: that is reported.
    pub fn set_media_recording(&mut self, clip: Option<Arc<gscore_audio::Clip>>) {
        let same = match (&self.media.clip, &clip) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.media.clip = clip;
        self.send_recording();
        if self.media.clip.is_some() && !self.plays_recordings() {
            self.media.problem = Some(MediaProblem::Unheard);
        }
    }

    /// The recording's gain, 0 to 1 (the video's own volume is the player's).
    pub fn set_media_gain(&mut self, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (gain - self.media.gain).abs() < f32::EPSILON {
            return;
        }
        self.media.gain = gain;
        self.send_recording_mix();
    }

    /// How far the recording is transposed, in semitones; the song's tracks are not.
    pub fn set_media_pitch(&mut self, semitones: f32) {
        if semitones.to_bits() == self.media.pitch.to_bits() {
            return;
        }
        self.media.pitch = semitones;
        self.send_recording_mix();
    }

    /// What is heard while media is linked: the recording, the video and/or the song.
    pub(crate) fn set_heard(&mut self, heard: Heard) {
        if heard == self.media.heard {
            return;
        }
        self.media.heard = heard;
        self.send_recording_mix();
    }

    /// What was set to be heard last.
    #[cfg(test)]
    pub(crate) fn heard(&self) -> Heard {
        self.media.heard
    }

    /// Whether the tracks are silent: only while the recording or the video is heard, and
    /// never for a beat excerpt (an entered note, a palette click): that is the score's
    /// own sound, heard on its own.
    fn tracks_silent(&self) -> bool {
        if self.preview.is_some() {
            return false;
        }
        // A recording that is heard but not loaded leaves the song playing.
        if self.media.heard.recording && self.media.clip.is_none() {
            return false;
        }
        !self.media.heard.song
    }

    /// The recording's level: its own level while it is heard, else silence. A beat
    /// excerpt plays without it (it would start the recording from its first second).
    fn recording_gain(&self) -> f32 {
        if self.media.heard.recording && self.preview.is_none() {
            self.media.gain
        } else {
            0.0
        }
    }

    /// How far into the piece the recording starts (the sync points' lead).
    pub fn set_recording_lead(&mut self, micros: u64) {
        if micros == self.media.lead {
            return;
        }
        self.media.lead = micros;
        self.send_recording_mix();
    }

    /// Whether the output can play a recording (the built-in synthesizer).
    fn plays_recordings(&self) -> bool {
        matches!(self.output, super::Output::Synth(_))
    }

    /// Gives the synthesizer the recording and its level (after it started, or changed).
    pub(super) fn send_recording(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(super::Active::Synth(player)) = &self.player {
            let _ = player.set_recording(self.media.clip.clone());
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(super::Active::Web(player)) = &self.player {
            player.set_recording(self.media.clip.as_deref());
        }
        self.send_recording_mix();
    }

    /// Gives the synthesizer how the recording is heard: its level, its lead, and whether
    /// the tracks are silent meanwhile.
    pub(super) fn send_recording_mix(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(super::Active::Synth(player)) = &self.player {
            let _ = player.set_recording_gain(self.recording_gain());
            let _ = player.set_tracks_silent(self.tracks_silent());
            let _ = player.set_recording_lead(self.media.lead);
            let _ = player.set_recording_pitch(self.media.pitch);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(super::Active::Web(player)) = &self.player {
            player.set_recording_mix(
                self.recording_gain(),
                self.media.lead,
                self.tracks_silent(),
                self.media.pitch,
            );
        }
    }

    /// Whether a fresh start is counted in: not while following media or hearing a
    /// recording or a video, whose time is the recording's (clicks before it would put
    /// the two apart).
    pub(super) fn counts_in(&self) -> bool {
        self.count_in
            && !self.follows_media()
            && !(self.media.heard.recording && self.media.clip.is_some())
            && !self.media.heard.video
            && (self.media.heard.song || self.media.heard.recording)
    }

    /// `sequence` on the linked media's time, or as it is without media or when the map
    /// cannot be built.
    pub(super) fn synchronized(&mut self, song: &Song, sequence: Sequence) -> Sequence {
        if !self.follows_media() {
            self.media.sync = None;
            return sequence;
        }
        match MediaSync::new(song, &sequence, &self.media.points) {
            Ok(sync) => {
                let synchronized = sync.synchronize(&sequence);
                self.media.sync = Some(sync);
                self.media.problem = None;
                synchronized
            }
            Err(_) => {
                self.media.sync = None;
                self.media.problem = Some(MediaProblem::Unsynced);
                sequence
            }
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_tracks_fall_silent_only_with_something_to_hear() {
        let mut playback = Playback::default();
        playback.set_heard(Heard::recording());
        assert!(
            !playback.tracks_silent(),
            "no recording loaded: the song plays"
        );
        playback.set_heard(Heard::video());
        assert!(playback.tracks_silent(), "the video is heard");
        playback.set_heard(Heard::recording_and_song());
        assert!(
            !playback.tracks_silent(),
            "the recording and the song are heard together"
        );
        playback.set_heard(Heard::song());
        assert!(
            !playback.tracks_silent(),
            "the song is heard, the video muted"
        );
        playback.set_heard(Heard::video());
        assert!(!playback.counts_in(), "the video's time starts at once");
        playback.set_heard(Heard::silent());
        assert!(playback.tracks_silent(), "nothing is heard");
        playback.set_heard(Heard {
            recording: true,
            video: true,
            song: false,
        });
        assert!(
            !playback.tracks_silent(),
            "a recording with nothing loaded leaves the song playing"
        );
    }

    #[test]
    fn a_beat_excerpt_plays_without_the_recording() {
        let mut playback = Playback::default();
        playback.set_heard(Heard::video());
        playback.set_media_gain(0.8);
        playback.set_heard(Heard::recording());
        assert!(playback.recording_gain() > 0.0);
        playback.set_heard(Heard::video());
        assert!(playback.tracks_silent());
        // An entered note or a palette click: the score's sound alone, no recording.
        playback.preview = Some(0);
        assert!(!playback.tracks_silent(), "the entered note is heard");
        playback.set_heard(Heard::recording());
        assert_eq!(
            playback.recording_gain(),
            0.0,
            "the recording does not start"
        );
        // Once the excerpt is done, the recording is heard again.
        playback.preview = None;
        assert!(playback.recording_gain() > 0.0);
    }

    use gscore_model::{BeatIndex, MeasureIndex};
    use gscore_play::PPQ;

    use super::*;

    fn point(measure: usize, media_micros: u64) -> SyncPoint {
        SyncPoint {
            measure: MeasureIndex::new(measure),
            beat: BeatIndex::new(0),
            occurrence: 0,
            media_micros,
        }
    }

    #[test]
    fn sync_points_retime_the_built_sequence_and_turn_the_count_in_off() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 3)
            .expect("a three-bar song");
        let mut playback = Playback::default();
        playback.store_switches(false, true);
        let plain = playback.build_sequence(&song).expect("a sequence");
        assert!(playback.counts_in());
        assert!(playback.media_sync().is_none());

        playback
            .set_media_points(&song, vec![point(0, 1_000_000), point(2, 9_000_000)])
            .expect("set");
        assert!(playback.media_linked());
        assert!(!playback.counts_in());
        let warped = playback.build_sequence(&song).expect("a sequence");
        let bar = 4 * u64::from(PPQ);
        assert_eq!(warped.tempo.micros_at(0), 1_000_000);
        assert_eq!(warped.tempo.micros_at(2 * bar), 9_000_000);
        assert_eq!(warped.events.len(), plain.events.len());
        let primary = playback.primary_sequence().expect("the main output's");
        assert_eq!(primary.tempo, warped.tempo);
        assert_eq!(
            playback
                .media_sync()
                .map(|sync| sync.media_micros_at(2 * bar)),
            Some(9_000_000)
        );
        assert_eq!(playback.take_media_problem(), None);

        playback
            .set_media_points(&song, Vec::new())
            .expect("unlinked");
        assert_eq!(playback.build_sequence(&song).expect("plain"), plain);
        assert!(playback.counts_in());
    }

    #[test]
    fn the_written_tempo_returns_while_nothing_plays_along() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2)
            .expect("a two-bar song");
        let mut playback = Playback::default();
        playback.store_switches(false, true);
        let plain = playback.build_sequence(&song).expect("a sequence");
        playback
            .set_media_points(&song, vec![point(0, 0), point(1, 9_000_000)])
            .expect("set");
        assert_ne!(playback.build_sequence(&song).expect("warped"), plain);

        playback.set_media_followed(&song, false).expect("set");
        assert!(playback.media_linked(), "the points stay");
        assert!(!playback.follows_media());
        assert!(playback.media_sync().is_none());
        assert!(playback.counts_in(), "the score alone is counted in");
        assert_eq!(playback.build_sequence(&song).expect("plain"), plain);

        playback.set_media_followed(&song, true).expect("set");
        assert!(!playback.counts_in());
        assert_ne!(playback.build_sequence(&song).expect("warped"), plain);
    }

    #[test]
    fn points_that_do_not_fit_play_the_score_and_are_reported() {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2)
            .expect("a two-bar song");
        let mut playback = Playback::default();
        let plain = playback.build_sequence(&song).expect("a sequence");
        // Bar 8 does not exist.
        playback
            .set_media_points(&song, vec![point(7, 1_000_000)])
            .expect("set");
        assert_eq!(playback.build_sequence(&song).expect("plain"), plain);
        assert!(playback.media_sync().is_none());
        assert_eq!(playback.take_media_problem(), Some(MediaProblem::Unsynced));
        assert_eq!(playback.take_media_problem(), None);
    }
}
