//! What every backend does with the player's commands: play, pause, stop, seek and change
//! the tempo of a [`Scheduler`], sending the events to a [`Sink`]. Shared by the MIDI output
//! thread and the internal synth, so both behave the same.
//!
//! Nothing here allocates, waits or does I/O (beyond what the sink does), so the synth can
//! run it in the audio callback.

use std::sync::Arc;

use gscore_guitar::StringModel;

use crate::chains::ChainKnobs;

use gscore_play::{Held, MidiEvent, PlayState, Scheduler, Sequence, StringKind, TimedEvent};

/// A command for a backend.
#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
// `Quit` ends the MIDI thread.
// The chain's knob values make one variant large; boxing them would free memory in the
// audio callback, which is worse than copying a few hundred bytes through the queue.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Command {
    Load(Arc<Sequence>),
    Play,
    Pause,
    Stop,
    Seek(u64),
    TempoScale(f32),
    /// Loops from the first tick to the second (`None`: plays on).
    Loop(Option<(u64, u64)>),
    /// Sends one MIDI message at once (a live mixer change).
    Send(MidiEvent),
    /// Starts or ends a note played live (a monitored MIDI input); the synth engine plays
    /// it on the modelled strings where they play the track, else it is sent as a note.
    Live(gscore_play::LiveNote),
    /// Swaps in a rebuilt sequence where playback is (a mixer change), without stopping.
    Replace(Arc<Sequence>),
    /// Sends one message to the player's device at once, as it is (only a MIDI output does).
    Device(MidiEvent),
    /// Ends the backend (the transport itself ignores it).
    Quit,
    /// Changes how the modelled strings of one kind sound on tracks without a sound of
    /// their own (the synth engine carries it out; the transport and MIDI output ignore it).
    StringModel(StringKind, StringModel),
    /// Gives one track (by index) its own string model (`None`: its kind's again).
    TrackModel(usize, Option<StringModel>),
    /// Gives the song's track a plugin instrument (`None`: none); the synth engine
    /// carries it out.
    Instrument(usize, Option<Box<crate::instruments::Player>>),
    /// Gives one track a prepared effect chain (`None`: none) with its knob values; the
    /// synth engine carries it out.
    Chain(usize, Option<Box<gscore_guitar::Chain>>, Box<ChainKnobs>),
    /// New knob values for one track's chain.
    ChainSettings(usize, ChainKnobs),
    /// Gives one part of a drum track's chain a prepared chain (`None`: none).
    PartChain(
        usize,
        usize,
        Option<Box<gscore_guitar::Chain>>,
        Box<ChainKnobs>,
    ),
    /// New knob values for one part of a drum track's chain.
    PartChainSettings(usize, usize, ChainKnobs),
    /// The mixing level (0-127, 127 unity) of one part of a drum track.
    PartLevel(usize, usize, u8),
    /// The pan (0 left, 64 centre, 127 right) of one part of a drum track.
    PartPan(usize, usize, u8),
    /// Mutes or unmutes one part of a drum track.
    PartMute(usize, usize, bool),
    /// Soloes or un-soloes one part of a drum track.
    PartSolo(usize, usize, bool),
    /// Gives the master its prepared chain (`None`: none) with its knob values.
    MasterChain(Option<Box<gscore_guitar::Chain>>, Box<ChainKnobs>),
    /// New knob values for the master's chain.
    MasterChainSettings(ChainKnobs),
    /// Gives the recording its prepared effects (`None`: none) with their knob values.
    RecordingChain(Option<Box<gscore_guitar::Chain>>, Box<ChainKnobs>),
    /// New knob values for the recording's effects.
    RecordingChainSettings(ChainKnobs),
    /// Gives a bus of the mixer its prepared chain (`None`: none).
    Bus(crate::Bus, Option<Box<gscore_guitar::Chain>>),
    /// New knob values, level and mute for a bus.
    BusSettings(crate::Bus, ChainKnobs, u8, bool),
    /// A track's (by the song's index) send into the compressor bus.
    CompSend(usize, u8),
    /// A track's input trim before its chain, in dB.
    Trim(usize, f32),
    /// Gives a drum track its room's prepared chain (`None`: none).
    TrackRoom(usize, Option<Box<gscore_guitar::Chain>>),
    /// New knob values for a drum track's room.
    TrackRoomSettings(usize, ChainKnobs),
    /// A drum kit's own send into its room (0-127).
    TrackRoomSend(usize, u8),
    /// The recorded kit of a drum track (`None`: the SoundFont's drums).
    DrumKit(usize, Option<gscore_play::DrumPlaying>),
    /// A drum part's send into its kit's room (0-127).
    PartRoom(usize, usize, u8),
    /// The song's loudness gain before the master's chain, dB (it glides there).
    LoudnessGain(f32),
    /// The recording the song is played along with (`None`: none); the synth engine
    /// plays it where the piece is (M27).
    Recording(Option<Arc<crate::Clip>>),
    /// The recording's level, 0 to 1 (0: muted).
    RecordingGain(f32),
    /// How far the recording is transposed, in semitones (0: played as it is).
    RecordingPitch(f32),
    /// Whether the song's tracks are silent while a recording plays (only the recording
    /// and the click are heard: the two together seldom sound right).
    TracksSilent(bool),
    /// How far into the piece the recording starts, in microseconds.
    RecordingLead(u64),
}

/// Where a transport's events go.
pub(crate) trait Sink {
    /// Plays one event now.
    fn send(&mut self, event: MidiEvent);
    /// Plays one event of the sequence now (its track is known).
    fn send_timed(&mut self, event: &TimedEvent) {
        self.send(event.event);
    }
    /// Takes one event of the setup in force where playback goes on.
    fn set_up(&mut self, event: &TimedEvent) {
        self.send(event.event);
    }
    /// Ends every sounding note and stale pitch bend of `sequence`'s channels, keeping
    /// program, volume and pan (a pause resumes with the same mix).
    fn silence(&mut self, sequence: &Sequence);

    /// A loop from `looped`'s first tick to its second starts over: the notes end, except
    /// those a backend already began for the next pass.
    fn wrap(&mut self, sequence: &Sequence, _looped: (u64, u64)) {
        self.silence(sequence);
    }

    /// The loop is no longer `looped`: notes begun for its next pass end.
    fn unloop(&mut self, _looped: (u64, u64)) {}

    /// Takes `sequence` as the one whose events follow, before any of them is sent: a
    /// backend that keys its channels to tracks re-keys them first, so the sequence's own
    /// setup (program, volume, pan) reaches its own tracks.
    fn follow(&mut self, _sequence: &Arc<Sequence>) {}

    /// Playback begins or goes on in the middle of the song: a backend that plays the
    /// performance's notes itself strikes those `held` there (their events come through
    /// [`Sink::send_timed`]).
    fn restrike(&mut self, _held: Held) {}
}

/// A sequence being played, paused or stopped.
#[derive(Debug)]
pub(crate) struct Transport {
    scheduler: Option<Scheduler>,
    state: PlayState,
    /// Which notes held at the position are struck when playback goes on there: all that a
    /// pause ended, or the written ones after a seek.
    held: Option<Held>,
    /// Where playback last began: at the start, where a seek went or where a loop starts over.
    began: u64,
    /// The ticks played over and over, and how often it started over.
    looped: Option<(u64, u64)>,
    passes: u64,
    /// When the song begins, while it is still to ([`Transport::play_at`]).
    begins: Option<u64>,
}

/// The shortest loop played, in microseconds of the piece: the wrap is not worked out more
/// than a few times a block.
const SHORTEST_LOOP: u64 = 50_000;

/// Where playback is, for what plays the performance's notes itself.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) tick: u64,
    /// The same in microseconds of the piece; negative before it begins
    /// ([`Transport::play_at`]).
    pub(crate) micros: i64,
    pub(crate) playing: bool,
    /// How much faster or slower than written it plays.
    pub(crate) speed: f32,
    /// The loop it is in: the next note after its end is the one at its start.
    pub(crate) looped: Option<(u64, u64)>,
}

impl Place {
    /// Whether the song has yet to begin: no note is due, but a pluck may start early.
    pub(crate) fn waits(self) -> bool {
        self.micros < 0
    }
}

impl Default for Transport {
    fn default() -> Self {
        Transport {
            scheduler: None,
            state: PlayState::Stopped,
            held: None,
            began: 0,
            looped: None,
            passes: 0,
            begins: None,
        }
    }
}

impl Transport {
    /// Playing, paused or stopped.
    pub(crate) fn state(&self) -> PlayState {
        self.state
    }

    /// The sequence loaded, if any.
    pub(crate) fn sequence(&self) -> Option<&Arc<Sequence>> {
        self.scheduler.as_ref().map(Scheduler::sequence)
    }

    /// The tempo it plays at now (with the playback speed), if a sequence is loaded.
    pub(crate) fn bpm(&self) -> Option<f32> {
        self.scheduler.as_ref().map(Scheduler::bpm)
    }

    /// The position in ticks (0 without a sequence).
    pub(crate) fn position(&self) -> u64 {
        self.scheduler.as_ref().map_or(0, Scheduler::position)
    }

    /// How often a loop has started over.
    pub(crate) fn passes(&self) -> u64 {
        self.passes
    }

    /// Plays from the start, which comes at `begins` on the backend's clock: until then
    /// only what must start before its note does (a file's run-up). The mix is set up now.
    pub(crate) fn play_at(&mut self, begins: u64, out: &mut impl Sink) {
        if let Some(s) = &mut self.scheduler {
            s.jump(0, begins);
            let start = s
                .sequence()
                .events
                .iter()
                .take_while(|event| event.tick == 0);
            for event in start {
                if !matches!(
                    event.event,
                    MidiEvent::NoteOn { .. } | MidiEvent::NoteOff { .. }
                ) {
                    out.send_timed(event);
                }
            }
            self.held = None;
            self.began = 0;
            self.begins = Some(begins);
            self.state = PlayState::Playing;
        }
    }

    /// The first moment after `now` and by `last` at which a note starts, or is `ahead`
    /// away (its recorded pluck starts then), or a loop ends: a block ends there, so that
    /// the next one starts with it.
    pub(crate) fn next_start(&self, now: u64, last: u64, ahead: u64) -> Option<u64> {
        let s = self
            .scheduler
            .as_ref()
            .filter(|_| self.state == PlayState::Playing)?;
        let looped = self.looped.map(|(_, end)| s.due_at(end));
        let seen = s
            .sequence()
            .tempo
            .tick_at(s.piece_micros(last.saturating_add(ahead)));
        let mut tick = None;
        let notes = s
            .notes_until(seen)
            // A chord is one start.
            .filter(|note| tick.replace(*note) != Some(*note))
            .flat_map(|note| {
                let due = s.due_at(note);
                [due.saturating_sub(ahead), due]
            });
        notes
            .chain(looped)
            .chain(self.begins)
            .filter(|&at| at > now && at <= last)
            .min()
    }

    /// Where playback is, `now` on the backend's clock.
    pub(crate) fn place(&self, now: u64) -> Place {
        let tick = self.position();
        let micros = match (self.begins, &self.scheduler) {
            (Some(begins), _) if begins > now => {
                let wait = begins.saturating_sub(now) as f64 * f64::from(self.tempo_scale());
                (wait as i64).saturating_neg()
            }
            (_, Some(s)) => i64::try_from(s.piece_micros(now)).unwrap_or(i64::MAX),
            (_, None) => 0,
        };
        Place {
            tick,
            micros,
            playing: self.state == PlayState::Playing,
            speed: self.tempo_scale(),
            looped: self
                .looped
                .filter(|&(start, end)| (start..end).contains(&tick)),
        }
    }

    /// Where the piece is at `now` in microseconds of its tempo map, while it plays: the
    /// time of a recording the sequence follows (see `recording_voice`).
    pub(crate) fn piece_micros(&self, now: u64) -> Option<u64> {
        if self.state != PlayState::Playing || self.begins.is_some_and(|begins| begins > now) {
            return None;
        }
        self.scheduler
            .as_ref()
            .filter(|s| !s.finished())
            .map(|s| s.piece_micros(now))
    }

    /// How much faster or slower than written it plays (1 without a sequence).
    pub(crate) fn tempo_scale(&self) -> f32 {
        self.scheduler.as_ref().map_or(1.0, Scheduler::tempo_scale)
    }

    /// Carries out `command` at `now` (microseconds on the backend's clock). Returns the
    /// sequence a `Load` replaced, so the caller decides where it is freed (not in an audio
    /// callback).
    pub(crate) fn handle(
        &mut self,
        command: Command,
        now: u64,
        out: &mut impl Sink,
    ) -> Option<Arc<Sequence>> {
        match command {
            Command::Load(sequence) => {
                self.silence(out);
                self.held = None;
                self.looped = None;
                self.begins = None;
                let old = self.scheduler.replace(Scheduler::new(sequence));
                self.state = PlayState::Stopped;
                // Before `seek` sends this sequence's setup: its channels are its tracks'.
                if let Some(s) = &self.scheduler {
                    out.follow(s.sequence());
                }
                return old.map(|s| Arc::clone(s.sequence()));
            }
            Command::Play => {
                if let Some(s) = &mut self.scheduler
                    && self.state != PlayState::Playing
                {
                    if self.state == PlayState::Stopped || s.finished() {
                        // From the start: the setup (programs, volume, pan) comes with the
                        // first events.
                        s.jump(0, now);
                        self.began = 0;
                    } else {
                        s.resume(now);
                        if let Some(held) = self.held {
                            strike(s, held, out);
                        }
                    }
                    self.held = None;
                    self.state = PlayState::Playing;
                }
            }
            Command::Pause => {
                if self.state == PlayState::Playing {
                    self.silence(out);
                    self.state = PlayState::Paused;
                    self.held = Some(Held { since: self.began });
                }
            }
            Command::Stop => {
                self.silence(out);
                self.held = None;
                self.begins = None;
                if let Some(s) = &mut self.scheduler {
                    s.jump(0, now);
                }
                self.state = PlayState::Stopped;
            }
            Command::Send(event) => {
                out.send(event);
            }
            Command::Replace(sequence) => match &mut self.scheduler {
                Some(s) => {
                    let replaced = s.replace(sequence, now);
                    out.follow(s.sequence());
                    s.settle(&replaced, |event| out.send(event));
                    return Some(replaced.into_sequence());
                }
                None => {
                    self.scheduler = Some(Scheduler::new(sequence));
                    if let Some(s) = &self.scheduler {
                        out.follow(s.sequence());
                    }
                }
            },
            Command::Seek(tick) => {
                self.silence(out);
                self.held = None;
                self.begins = None;
                if let Some(s) = &mut self.scheduler {
                    s.jump(tick, now);
                    self.began = s.position();
                    if s.position() > 0 {
                        // The setup is the sequence's own: its channels are its tracks'.
                        out.follow(s.sequence());
                        for event in s.setup() {
                            out.set_up(&event);
                        }
                    }
                    if self.state == PlayState::Playing {
                        strike(s, Held::WRITTEN, out);
                    } else {
                        self.held = Some(Held::WRITTEN);
                        self.state = PlayState::Paused;
                    }
                }
            }
            Command::TempoScale(scale) => {
                if let Some(s) = &mut self.scheduler {
                    s.set_tempo_scale(scale, now);
                }
            }
            Command::Loop(looped) => {
                if let Some(before) = self.looped
                    && looped != self.looped
                {
                    out.unloop(before);
                }
                self.looped = looped;
            }
            Command::Live(note) => out.send(live_event(note)),
            Command::Quit
            | Command::Device(..)
            | Command::StringModel(..)
            | Command::TrackModel(..)
            | Command::Instrument(..)
            | Command::Chain(..)
            | Command::ChainSettings(..)
            | Command::PartChain(..)
            | Command::PartChainSettings(..)
            | Command::PartLevel(..)
            | Command::PartPan(..)
            | Command::PartMute(..)
            | Command::PartSolo(..)
            | Command::MasterChain(..)
            | Command::MasterChainSettings(..)
            | Command::RecordingChain(..)
            | Command::RecordingChainSettings(..)
            | Command::Bus(..)
            | Command::BusSettings(..)
            | Command::CompSend(..)
            | Command::Trim(..)
            | Command::TrackRoom(..)
            | Command::TrackRoomSettings(..)
            | Command::TrackRoomSend(..)
            | Command::DrumKit(..)
            | Command::PartRoom(..)
            | Command::LoudnessGain(..)
            | Command::Recording(..)
            | Command::RecordingGain(..)
            | Command::RecordingPitch(..)
            | Command::TracksSilent(..)
            | Command::RecordingLead(..) => {}
        }
        None
    }

    /// Sends the events due at `now`; at the end, silences and stops.
    pub(crate) fn advance(&mut self, now: u64, out: &mut impl Sink) {
        if self.state != PlayState::Playing || self.begins.is_some_and(|begins| begins > now) {
            return;
        }
        self.begins = None;
        let Some(s) = &mut self.scheduler else {
            return;
        };
        if let Some((start, end)) = self.looped {
            let tempo = &s.sequence().tempo;
            let length = tempo.micros_at(end).saturating_sub(tempo.micros_at(start));
            while length >= SHORTEST_LOOP
                && (start..end).contains(&s.position())
                && let Some(reached) = s.reached(end, now)
            {
                for event in s.rest_before(end) {
                    out.send_timed(event);
                }
                out.wrap(s.sequence(), (start, end));
                s.jump(start, reached);
                self.began = start;
                for event in s.setup().filter(|_| start > 0) {
                    out.set_up(&event);
                }
                strike(s, Held::WRITTEN, out);
                self.passes = self.passes.saturating_add(1);
            }
        }
        for event in s.advance(now) {
            out.send_timed(event);
        }
        if s.finished() {
            self.fail(out);
        }
    }

    /// Silences and stops where it is (the end was reached or the output failed).
    pub(crate) fn fail(&mut self, out: &mut impl Sink) {
        self.silence(out);
        self.state = PlayState::Stopped;
    }

    fn silence(&self, out: &mut impl Sink) {
        if let Some(s) = &self.scheduler {
            out.silence(s.sequence());
        }
    }
}

/// Strikes the notes `held` where `scheduler` is.
fn strike(scheduler: &Scheduler, held: Held, out: &mut impl Sink) {
    out.restrike(held);
    scheduler.restrike(held, |event| out.send_timed(event));
}

/// A live note as the MIDI message an output without strings plays.
pub(crate) fn live_event(note: gscore_play::LiveNote) -> MidiEvent {
    if note.velocity > 0 {
        MidiEvent::NoteOn {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
        }
    } else {
        MidiEvent::NoteOff {
            channel: note.channel,
            key: note.key,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
mod tests {
    mod repeat;

    use gscore_play::{Channel, PPQ, TempoMap, TimedEvent};

    use super::*;

    /// Records what reaches it.
    #[derive(Default)]
    struct Recorder {
        events: Vec<MidiEvent>,
        silenced: usize,
    }

    impl Sink for Recorder {
        fn send(&mut self, event: MidiEvent) {
            self.events.push(event);
        }
        fn silence(&mut self, _: &Sequence) {
            self.silenced += 1;
        }
    }

    /// A program change and one note per quarter for one 4/4 bar at 120 BPM.
    fn sequence() -> Arc<Sequence> {
        let channel = Channel::new(0).unwrap();
        let mut events = vec![TimedEvent {
            tick: 0,
            track: 0,
            event: MidiEvent::ProgramChange {
                channel,
                program: 25,
            },
        }];
        events.extend((0..4_u64).map(|i| TimedEvent {
            tick: i * u64::from(PPQ),
            track: 0,
            event: MidiEvent::NoteOn {
                channel,
                key: 60,
                velocity: 90,
            },
        }));
        Arc::new(Sequence {
            tracks: Vec::new(),
            events,
            tempo: TempoMap::new(120),
            measures: Vec::new(),
            end: 4 * u64::from(PPQ),
            skipped_notes: 0,
            degraded_pitch_bends: 0,
            performance: Default::default(),
        })
    }

    #[test]
    fn play_pause_seek_and_the_end() {
        let mut out = Recorder::default();
        let mut t = Transport::default();
        // Without a sequence, commands do nothing.
        assert!(t.handle(Command::Play, 0, &mut out).is_none());
        assert_eq!(t.state(), PlayState::Stopped);

        assert!(t.handle(Command::Load(sequence()), 0, &mut out).is_none());
        let _ = t.handle(Command::Play, 1_000, &mut out);
        t.advance(1_000, &mut out);
        assert_eq!(out.events.len(), 2, "setup and the first note");
        t.advance(501_000, &mut out);
        assert_eq!(out.events.len(), 3);

        let _ = t.handle(Command::Pause, 600_000, &mut out);
        assert_eq!(t.state(), PlayState::Paused);
        t.advance(5_000_000, &mut out);
        assert_eq!(out.events.len(), 3, "nothing while paused");
        // Resuming strikes the held note again and continues where it paused, not where the
        // clock is.
        let _ = t.handle(Command::Play, 5_000_000, &mut out);
        assert_eq!(out.events.len(), 4, "the held note");
        t.advance(5_500_000, &mut out);
        assert_eq!(out.events.len(), 5);

        // Seeking into the piece sends the setup again.
        let _ = t.handle(Command::Seek(3 * u64::from(PPQ)), 6_000_000, &mut out);
        assert_eq!(out.events.len(), 6);
        assert!(matches!(
            out.events.last(),
            Some(MidiEvent::ProgramChange { .. })
        ));
        t.advance(6_000_000, &mut out);
        assert_eq!(out.events.len(), 7);
        t.advance(7_000_000, &mut out);
        assert_eq!(t.state(), PlayState::Stopped, "the end stops playback");
        assert_eq!(t.position(), 4 * u64::from(PPQ));

        // Loading again hands back the old sequence.
        assert!(t.handle(Command::Load(sequence()), 0, &mut out).is_some());
        assert_eq!(t.position(), 0);
        assert!(out.silenced >= 4);
    }

    #[test]
    fn a_live_mix_event_reaches_the_output_without_touching_the_sequence() {
        let mut out = Recorder::default();
        let mut t = Transport::default();
        let channel = Channel::new(3).unwrap();
        let event = MidiEvent::Control {
            channel,
            controller: gscore_play::controller::VOLUME,
            value: 90,
        };
        assert!(t.handle(Command::Send(event), 0, &mut out).is_none());
        assert_eq!(out.events, [event]);
        assert_eq!(t.state(), PlayState::Stopped);
        assert_eq!(t.position(), 0);
    }

    #[test]
    fn a_replaced_sequence_plays_on_without_silence() {
        let mut out = Recorder::default();
        let mut t = Transport::default();
        // Without a sequence, a replacement is a load.
        assert!(
            t.handle(Command::Replace(sequence()), 0, &mut out)
                .is_none()
        );
        let _ = t.handle(Command::Play, 0, &mut out);
        t.advance(600_000, &mut out);
        let (sent, silenced, position) = (out.events.len(), out.silenced, t.position());
        let old = t.handle(Command::Replace(sequence()), 600_000, &mut out);
        assert!(
            old.is_some(),
            "the old sequence comes back to be freed elsewhere"
        );
        assert_eq!(t.state(), PlayState::Playing);
        assert_eq!(t.position(), position);
        assert_eq!(
            (out.events.len(), out.silenced),
            (sent, silenced),
            "nothing stopped"
        );
        t.advance(1_100_000, &mut out);
        assert_eq!(out.events.len(), sent + 1, "the next note, once");
    }

    #[test]
    fn seeking_while_stopped_pauses_there() {
        let mut out = Recorder::default();
        let mut t = Transport::default();
        let _ = t.handle(Command::Load(sequence()), 0, &mut out);
        let _ = t.handle(Command::Seek(u64::from(PPQ)), 0, &mut out);
        assert_eq!(t.state(), PlayState::Paused);
        let _ = t.handle(Command::Play, 0, &mut out);
        t.advance(0, &mut out);
        // Setup from the seek, then the second note (not the first).
        assert_eq!(out.events.len(), 2);
        let _ = t.handle(Command::Stop, 0, &mut out);
        assert_eq!((t.state(), t.position()), (PlayState::Stopped, 0));
    }
}
