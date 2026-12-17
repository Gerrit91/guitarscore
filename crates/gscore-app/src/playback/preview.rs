//! Hearing a beat with its effects: after a palette click (an effect, a dynamic), the beat
//! is played alone through the sequencer, so a vibrato, a ghost note or a forte is heard
//! as the song will play it. The excerpt borrows the player while the song is stopped;
//! pressing Play (or a change of the mix) ends it and loads the song again.

use std::sync::Arc;

use gscore_model::{BeatPosition, Song};
use gscore_play::{PlayState, Sequence};

use super::Playback;

/// What became of a beat to be heard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// It plays.
    Playing,
    /// It plays once the SoundFont has loaded.
    Waiting,
    /// It cannot be played, and why.
    Skipped(String),
}

impl Playback {
    /// Plays the beat at `at` alone, with its effects. A paused song gives way (Play then
    /// starts again at the cursor); a playing song or count-in is not interrupted. A beat
    /// with no sounding note, or an output that cannot start, is skipped.
    pub fn preview_beat(&mut self, song: &Song, at: BeatPosition) -> Result<Heard, String> {
        let previewing = self.preview.is_some();
        if (!previewing && self.state() == PlayState::Playing) || self.count_in_pending() {
            return Ok(Heard::Skipped("the song is playing".to_owned()));
        }
        let Some(excerpt) = Sequence::beat_excerpt(song, at).map_err(|e| e.to_string())? else {
            return Ok(Heard::Skipped(
                "the beat has no note to play (or its track is muted)".to_owned(),
            ));
        };
        self.hear(excerpt)
    }

    /// Plays `excerpt` (a few bars, as a diff's side shows them) in place of the song. A
    /// playing song, count-in or excerpt stops first.
    pub fn play_bars(&mut self, excerpt: Sequence) -> Result<Heard, String> {
        if self.state() != PlayState::Stopped || self.count_in_pending() {
            self.stop()?;
        }
        self.hear(excerpt)
    }

    /// Whether an excerpt sounds, is about to (the player confirms a start on its own
    /// thread) or waits for the SoundFont to load. It is over once stopped at its end, or
    /// when Stop or the song's Play took its place.
    pub fn excerpt_playing(&self) -> bool {
        if self.pending_preview.is_some() {
            return true;
        }
        if self.preview.is_none() {
            return false;
        }
        let (state, position) = self.output_state();
        let end = self
            .preview_sequence
            .as_ref()
            .map_or(0, |excerpt| excerpt.end);
        state != PlayState::Stopped || position < end
    }

    /// Plays the short phrase of the Sound chain window on the modelled strings of
    /// `kind` with the tone of sound `sound` of `track`, like a beat preview (not while the
    /// song plays).
    pub fn play_string_demo(
        &mut self,
        track: usize,
        sound: usize,
        kind: gscore_play::StringKind,
    ) -> Result<Heard, String> {
        if self.state() == PlayState::Playing || self.count_in_pending() {
            return Ok(Heard::Skipped("the song is playing".to_owned()));
        }
        if !matches!(self.output, super::Output::Synth(_)) {
            return Ok(Heard::Skipped(
                "the modelled strings play on the built-in synthesizer (Settings › Audio I/O)"
                    .to_owned(),
            ));
        }
        // The excerpt's lane decides the tone it is heard with (its sound index); its key is
        // the song's for that sound, or the track's own while the song has none for it yet
        // (a sound just added: loading the song again gives every engine its tone back).
        let lane = self.lane_id(track, sound).unwrap_or(track);
        self.hear(super::demo::phrase(kind, track, sound, lane))
    }

    /// Plays `excerpt` in place of the song (once the SoundFont has loaded, if it is
    /// loading).
    pub(super) fn hear(&mut self, excerpt: Sequence) -> Result<Heard, String> {
        if let Err(error) = self.connect() {
            return Ok(Heard::Skipped(error));
        }
        if let Some(error) = self.error() {
            return Ok(Heard::Skipped(error));
        }
        let excerpt = self.engines(excerpt);
        if self.is_loading() {
            // The first click starts the synthesizer: play the beat once it is ready.
            self.pending_preview = Some(Arc::new(excerpt));
            return Ok(Heard::Waiting);
        }
        self.pending_preview = None;
        self.play_excerpt(Arc::new(excerpt))?;
        Ok(Heard::Playing)
    }

    /// Loads and plays `excerpt` in place of the song.
    pub(super) fn play_excerpt(&mut self, excerpt: Arc<Sequence>) -> Result<(), String> {
        self.load_excerpt(excerpt, true)
    }

    /// Loads `excerpt` in place of the song, and plays it with `play`.
    pub(super) fn load_excerpt(
        &mut self,
        excerpt: Arc<Sequence>,
        play: bool,
    ) -> Result<(), String> {
        self.end_audition();
        self.sync_midi_delay();
        let (primary, midi) = self.route_sequences(&excerpt);
        self.sync_chains(&primary);
        let rest = self.preview.unwrap_or_else(|| self.output_position());
        self.transport_all(|player| player.stop())?;
        self.load_sequences(Some(primary), &midi)?;
        if play {
            self.transport_all(|player| player.play())?;
        }
        self.preview_sequence = Some(excerpt);
        // The song's sequence is no longer loaded: the next play loads it again.
        self.sequence = None;
        self.primary_sequence = None;
        self.midi_sequences.clear();
        self.lead = None;
        self.preview = Some(rest);
        // Heard without the recording, and the score's tracks not silenced for it.
        self.send_recording_mix();
        Ok(())
    }

    /// Plays a beat chosen while the SoundFont was loading, once it has loaded. Returns
    /// whether one is still waiting (so the caller keeps checking).
    pub fn poll_preview(&mut self) -> Result<bool, String> {
        if self.pending_preview.is_none() {
            return Ok(false);
        }
        if self.is_loading() {
            return Ok(true);
        }
        let ready = self.state() != PlayState::Playing && !self.count_in_pending();
        if let Some(excerpt) = self.pending_preview.take()
            && ready
            && self.error().is_none()
        {
            self.play_excerpt(excerpt)?;
        }
        Ok(false)
    }

    /// The beat excerpt last played, if any (for tests and diagnostics).
    pub fn preview_sequence(&self) -> Option<&Arc<Sequence>> {
        self.preview_sequence.as_ref()
    }

    /// The tick of the excerpt now sounding (a diff's bars or a beat preview), if one is
    /// playing and the synthesizer has started it. `None` while it waits to load or after
    /// it stopped.
    pub fn preview_tick(&self) -> Option<u64> {
        if self.pending_preview.is_some() || !self.excerpt_playing() {
            return None;
        }
        self.preview_sequence.as_ref()?;
        Some(self.output_state().1)
    }

    /// Moves the excerpt now playing (or paused) to `tick`, keeping it playing; a tick
    /// past its end is clamped to the end.
    pub fn seek_preview(&mut self, tick: u64) -> Result<(), String> {
        let Some(end) = self.preview_sequence.as_ref().map(|excerpt| excerpt.end) else {
            return Ok(());
        };
        if self.pending_preview.is_some() || self.preview.is_none() {
            return Ok(());
        }
        let (state, _) = self.output_state();
        if state == PlayState::Stopped {
            return Ok(());
        }
        self.transport_all(|player| player.seek(tick.min(end)))
    }

    /// The output's own state and position (an excerpt playing shows here), for tests.
    pub fn output_state(&self) -> (PlayState, u64) {
        self.player
            .as_ref()
            .map_or((PlayState::Stopped, 0), |active| {
                (active.player().state(), active.player().position())
            })
    }

    /// Whether a beat excerpt is loaded (playing or finished).
    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    /// Stops a beat excerpt, if one is loaded. Returns whether there was one.
    pub(super) fn end_preview(&mut self) -> bool {
        self.pending_preview = None;
        if self.preview.take().is_none() {
            return false;
        }
        let _ = self.transport_all(|player| player.stop());
        self.sequence = None;
        self.primary_sequence = None;
        self.midi_sequences.clear();
        // The recording is heard again as the media row says.
        self.send_recording_mix();
        true
    }
}
