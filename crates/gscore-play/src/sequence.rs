//! Turns a song into a [`Sequence`]: timed MIDI events per track, a tempo map, and where
//! each played measure lies in time. The events are derived from the song's
//! [`Performance`], which the sequence carries for engines that play notes, not MIDI.
//!
//! Notes play on their track's channel. A note with a bend or slide borrows a free channel
//! for its own pitch bend (AGENTS.md section 5, decision 10): the borrowed channel gets the
//! track's program, volume and pan plus a 6-semitone bend range (wider for a wide slide),
//! and is released after the note. When every other channel is in use the note plays
//! without its pitch movement and [`Sequence::degraded_pitch_bends`] counts it.

use std::sync::Arc;

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, Duration, MeasureIndex, ModelError, Song, TimeSignature,
    TrackIndex, TrackSound,
};

use crate::build::OneVoice;
use crate::click::Click;
use crate::event::{Channel, MidiEvent, PITCH_BEND_CENTER, controller};
use crate::performance::{Performance, StringKind};
use crate::swing;
use crate::tempo::{PPQ, TempoMap};

/// Ticks in a whole note.
const WHOLE: u64 = 4 * PPQ as u64;
/// A track as the sequence plays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceTrack {
    /// The track in the song.
    pub track: TrackIndex,
    /// Its name.
    pub name: String,
    /// The MIDI channel it plays on.
    pub channel: Channel,
    /// Its sound (program, volume, pan).
    pub sound: TrackSound,
    /// Whether every lane of the track is played by an engine beside the SoundFont (the
    /// modelled strings or a plugin instrument), so its MIDI notes must not reach the
    /// SoundFont. A track with a SoundFont lane keeps its MIDI notes for that lane only.
    pub engine_only: bool,
}

/// One event at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedEvent {
    /// When, in ticks ([`PPQ`] per quarter note) from the start.
    pub tick: u64,
    /// Which entry of [`Sequence::tracks`] it belongs to.
    pub track: usize,
    /// The message.
    pub event: MidiEvent,
}

/// Where one played measure lies in time. With repeats, a measure appears several times.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureSpan {
    /// The measure.
    pub measure: MeasureIndex,
    /// First tick.
    pub start: u64,
    /// Tick after the last musical beat (a fermata's hold comes after it).
    pub end: u64,
    /// How long its fermatas hold in all, in ticks (0 without one).
    pub pause: u64,
    /// Each fermata's hold: the tick where the time stops (where its beat ends) and for
    /// how many ticks of the tempo there.
    pub holds: Vec<(u64, u64)>,
    /// The ticks a pickup bar lacks at its front, as written (0 for a whole bar).
    pub lead: u64,
    /// Its time signature.
    pub signature: TimeSignature,
}

impl MeasureSpan {
    /// The ticks a pickup bar lacks at its front, as played (with swing).
    pub(crate) fn played_lead(&self) -> u64 {
        let whole = ticks(self.signature.measure_length());
        whole.saturating_sub(self.end.saturating_sub(self.start))
    }

    /// The tick at `position`, a share of the bar.
    pub(crate) fn tick_at(&self, position: f32) -> u64 {
        let length = self.end.saturating_sub(self.start);
        let position = if position.is_finite() {
            f64::from(position.clamp(0.0, 1.0))
        } else {
            0.0
        };
        let millis = (position * 1000.0).round() as u64;
        let offset = u128::from(length)
            .saturating_mul(u128::from(millis.min(1000)))
            .saturating_add(500)
            / 1000;
        let offset = u64::try_from(offset).unwrap_or(length);
        self.start.saturating_add(offset.min(length))
    }

    /// The tick of `offset` in the bar, with swing.
    pub(crate) fn swung(&self, offset: u64, feel: gscore_model::Feel) -> u64 {
        let whole = ticks(self.signature.measure_length());
        let offset = swing::swing_after(offset, self.lead, whole, feel);
        self.start.saturating_add(offset)
    }
}

/// A song ready to play or export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sequence {
    /// The tracks that play.
    pub tracks: Vec<SequenceTrack>,
    /// All events, sorted by tick. At one tick: note-offs, setup, pitch resets, pitch
    /// movement, then note-ons.
    pub events: Vec<TimedEvent>,
    /// Tempo changes.
    pub tempo: TempoMap,
    /// The played measures, in playing order.
    pub measures: Vec<MeasureSpan>,
    /// The tick where the piece ends.
    pub end: u64,
    /// Notes left out because their pitch could not be worked out (invalid string, fret or
    /// a pitch above MIDI's range). The model lists such notes as issues.
    pub skipped_notes: usize,
    /// Notes whose bend or slide was dropped because every other MIDI channel was in use.
    /// They still play, on their track's channel, without the pitch movement.
    pub degraded_pitch_bends: usize,
    /// The performance the events were derived from (empty for a count-in or a sequence
    /// received without one): the notes an engine that plays strings works from.
    pub performance: Arc<Performance>,
}

impl Sequence {
    /// The channel `track` plays on in this sequence, or `None` if it does not play (it is
    /// muted, not soloed, or not part of the song).
    pub fn channel_of(&self, track: TrackIndex) -> Option<Channel> {
        self.tracks
            .iter()
            .find(|entry| entry.track == track)
            .map(|entry| entry.channel)
    }

    /// The sequence of `tracks` of `song` (all tracks if `None`), without a metronome.
    pub fn new(song: &Song, tracks: Option<&[TrackIndex]>) -> Result<Self, ModelError> {
        Self::with_metronome(song, tracks, false)
    }

    /// The sequence of `tracks` of `song` (all tracks if `None`). With `metronome`, a click
    /// track is added on the percussion channel: one click per beat, accented on the first
    /// beat of every measure.
    pub fn with_metronome(
        song: &Song,
        tracks: Option<&[TrackIndex]>,
        metronome: bool,
    ) -> Result<Self, ModelError> {
        Self::with_click(song, tracks, metronome.then(Click::default))
    }

    /// Like [`Sequence::with_metronome`], clicking as `click` says (`None`: no metronome).
    /// At volume 0 the metronome is silent even though it is on.
    pub fn with_click(
        song: &Song,
        tracks: Option<&[TrackIndex]>,
        click: Option<Click>,
    ) -> Result<Self, ModelError> {
        Self::with_one_voice(song, tracks, click, None)
    }

    /// Like [`Sequence::with_click`], a track heard with `only` one of its voices.
    pub fn with_one_voice(
        song: &Song,
        tracks: Option<&[TrackIndex]>,
        click: Option<Click>,
        only: Option<OneVoice>,
    ) -> Result<Self, ModelError> {
        let performance = Performance::with_one_voice(song, tracks, only)?;
        let mut sequence = Sequence::from_performance(Arc::new(performance));
        if let Some(click) = click {
            sequence
                .events
                .push(crate::click::sound_event(click.sound, 0));
            for span in &sequence.measures {
                // Free time has no metronome, as in Guitar Pro.
                if song.free_time(span.measure) == Some(true) {
                    continue;
                }
                sequence
                    .events
                    .extend(crate::click::click_events_at(span, click.volume));
            }
            sequence.events.sort_by_key(|e| (e.tick, rank(&e.event)));
        }
        Ok(sequence)
    }

    /// This sequence with its guitar and bass tracks played by the modelled strings
    /// ([`Performance::model_guitars`]); the MIDI events stay for MIDI output and export.
    pub fn with_modelled_guitars(self) -> Self {
        self.with_modelled_guitars_where(StringKind::for_program)
    }

    /// The same, the kind of string each preset (General MIDI program) starts from decided
    /// by `kind_of` (`None`: the SoundFont plays it).
    pub fn with_modelled_guitars_where(
        mut self,
        kind_of: impl Fn(u8) -> Option<StringKind>,
    ) -> Self {
        let performance = Arc::make_mut(&mut self.performance);
        performance.model_guitars_where(kind_of);
        performance.index_engine_notes();
        self.refresh_midi();
        self
    }

    /// This sequence with every track's volume and pan at `volume` and `pan` from start to
    /// end, whatever the mixer, the master and their automation say (`None`: as they are).
    /// Dynamics, fades and hairpins stay: they are written in the score.
    pub fn with_faders_at(mut self, volume: Option<u8>, pan: Option<u8>) -> Self {
        if volume.is_none() && pan.is_none() {
            return self;
        }
        let performance = Arc::make_mut(&mut self.performance);
        for track in &mut performance.tracks {
            let set = |sound: &mut TrackSound| {
                sound.volume = volume.unwrap_or(sound.volume);
                sound.pan = pan.unwrap_or(sound.pan);
            };
            set(&mut track.sound);
            track.lanes.iter_mut().for_each(|lane| set(&mut lane.sound));
            let changes = track.sound_changes.iter_mut();
            changes.for_each(|change| set(&mut change.sound));
            if volume.is_some() && pan.is_some() {
                track.mix_changes.clear();
            }
            for change in &mut track.mix_changes {
                change.volume = volume.unwrap_or(change.volume);
                change.pan = pan.unwrap_or(change.pan);
            }
        }
        self.refresh_midi();
        self
    }

    /// Derives the MIDI events and track sounds again from the performance (after its
    /// lanes' engines changed). The SoundFont plays only the notes of its lanes.
    pub fn refresh_midi(&mut self) {
        let midi = crate::midi::derive(&self.performance);
        self.tracks = midi.tracks;
        // The metronome is no part of the performance: its clicks stay.
        self.events
            .retain(|event| event.track == crate::click::CLICK_TRACK);
        self.events.extend(midi.events);
        self.events.sort_by_key(|e| (e.tick, rank(&e.event)));
        self.degraded_pitch_bends = midi.degraded_pitch_bends;
    }

    /// This sequence with only the tracks whose song index `keep` accepts. Metronome clicks
    /// stay (they belong to no track), so the beat can still be kept by an output that has
    /// only some of the song's tracks. Track positions in events and in the performance
    /// are renumbered, so an engine that plays the notes (the modelled strings) keeps
    /// working.
    pub fn with_tracks(&self, keep: impl Fn(TrackIndex) -> bool) -> Self {
        let mut sequence = self.clone();
        let positions = Arc::make_mut(&mut sequence.performance).keep_tracks(&keep);
        sequence.tracks.retain(|track| keep(track.track));
        sequence.events.retain_mut(|event| {
            if event.track == crate::click::CLICK_TRACK {
                return true;
            }
            let position = positions.get(event.track).copied().flatten();
            event.track = position.unwrap_or(event.track);
            position.is_some()
        });
        sequence
    }

    /// The MIDI sequence that plays `performance` on a General MIDI synthesizer.
    pub fn from_performance(performance: Arc<Performance>) -> Self {
        let midi = crate::midi::derive(&performance);
        let mut events = midi.events;
        events.sort_by_key(|e| (e.tick, rank(&e.event)));
        Sequence {
            tracks: midi.tracks,
            events,
            tempo: performance.tempo.clone(),
            measures: performance.measures.clone(),
            end: performance.end,
            skipped_notes: performance.skipped_notes,
            degraded_pitch_bends: midi.degraded_pitch_bends,
            performance,
        }
    }

    /// The sound `track` plays at `tick`; `None` when it does not play.
    pub fn sound_at(&self, track: TrackIndex, tick: u64) -> Option<TrackSound> {
        let mut tracks = self.performance.tracks.iter();
        let performed = tracks.find(|performed| performed.track == track)?;
        Some(performed.sound_at(tick))
    }

    /// Which of its sounds `track` of `song` (the song this sequence was made from) plays
    /// at `tick`, also while it is silent (muted, not soloed): 0 is its own.
    pub fn sound_index_at(&self, song: &Song, track: TrackIndex, tick: u64) -> usize {
        let performed = self
            .performance
            .tracks
            .iter()
            .chain(&self.performance.silent)
            .find(|performed| performed.track == track);
        let changed = performed.and_then(|performed| {
            let change = performed
                .sound_changes
                .iter()
                .rev()
                .find(|change| change.tick <= tick)?;
            Some(performed.lanes.get(change.lane)?.sound_index)
        });
        changed.unwrap_or_else(|| {
            let first = self.measures.first().map(|span| span.measure);
            first.map_or(0, |first| song.sound_at(track, first, 0.0))
        })
    }

    /// What must reach the synth before playing from `tick`: the setup at the start
    /// (program, volume, pan), then the sound in force for each track that changed it
    /// before `tick`. Nothing is allocated, for an audio callback.
    pub fn setup_at(&self, tick: u64) -> impl Iterator<Item = TimedEvent> + '_ {
        let start = self
            .events
            .iter()
            .take_while(|event| event.tick == 0)
            .filter(|event| !event.event.is_note() && event.track != crate::device::DEVICE_TRACK)
            .copied();
        let changed = self
            .tracks
            .iter()
            .zip(&self.performance.tracks)
            .enumerate()
            .filter(move |(_, (_, performed))| performed.changed_by(tick))
            .flat_map(move |(number, (track, performed))| {
                sound_events(track.channel, performed.sound_at(tick)).map(|event| TimedEvent {
                    tick: 0,
                    track: number,
                    event,
                })
            });
        let levels = self
            .tracks
            .iter()
            .zip(&self.performance.tracks)
            .enumerate()
            .filter(|(_, (_, performed))| performed.has_levels())
            .map(move |(number, (track, performed))| TimedEvent {
                tick: 0,
                track: number,
                event: crate::midi::level_event(track.channel, performed.level_at(tick)),
            });
        let signs = self
            .tracks
            .iter()
            .zip(&self.performance.tracks)
            .enumerate()
            .filter(|(_, (_, performed))| !performed.wah_changes.is_empty())
            .map(move |(number, (track, performed))| TimedEvent {
                tick: 0,
                track: number,
                event: crate::midi::wah_event(track.channel, performed.wah_at(tick)),
            });
        let kits = self
            .tracks
            .iter()
            .zip(&self.performance.tracks)
            .enumerate()
            .filter(|(_, (_, performed))| performed.has_drum_sounds())
            .map(move |(number, (track, performed))| TimedEvent {
                tick: 0,
                track: number,
                event: crate::midi::drum_sound_event(track.channel, performed.drum_sound_at(tick)),
            });
        let device = self.device_setup_at(tick);
        start
            .chain(changed)
            .chain(levels)
            .chain(signs)
            .chain(kits)
            .chain(device)
    }

    /// The length of the whole sequence in microseconds.
    pub fn micros(&self) -> u64 {
        self.tempo.micros_at(self.end)
    }

    /// Which channels play drums: 10, and those of further drum tracks (each drum track has
    /// a channel of its own, see [`crate::ChannelAllocator`]). Indexed by channel number.
    pub fn drum_channels(&self) -> [bool; 16] {
        let mut drums = [false; 16];
        let mut mark = |channel: Channel| {
            if let Some(slot) = drums.get_mut(usize::from(channel.get())) {
                *slot = true;
            }
        };
        mark(Channel::PERCUSSION);
        for track in self.tracks.iter().filter(|track| track.sound.percussion) {
            mark(track.channel);
        }
        drums
    }

    /// `event` as a General MIDI device takes it: on channel 10 if it goes to one of
    /// `drums` (see [`Sequence::drum_channels`]), which such a device plays drums on only.
    pub fn general_midi_event(drums: &[bool; 16], event: MidiEvent) -> MidiEvent {
        if drums
            .get(usize::from(event.channel().get()))
            .copied()
            .unwrap_or(false)
        {
            event.on_channel(Channel::PERCUSSION)
        } else {
            event
        }
    }

    /// This sequence for a General MIDI device (a MIDI port, a MIDI file): every drum track
    /// on channel 10. `None` if they are already (one drum track or none).
    pub fn general_midi(&self) -> Option<Sequence> {
        let drums = self.drum_channels();
        let others = drums
            .iter()
            .enumerate()
            .any(|(channel, &drum)| drum && channel != usize::from(Channel::PERCUSSION.get()));
        if !others {
            return None;
        }
        let mut sequence = self.clone();
        for track in &mut sequence.tracks {
            if track.sound.percussion {
                track.channel = Channel::PERCUSSION;
            }
        }
        let of_song = |event: &&mut TimedEvent| event.track != crate::device::DEVICE_TRACK;
        for event in sequence.events.iter_mut().filter(of_song) {
            event.event = Sequence::general_midi_event(&drums, event.event);
        }
        Some(sequence)
    }

    /// The channels this sequence plays notes on, including borrowed ones (not the one of a
    /// device that is only sent messages).
    pub fn channels(&self) -> Vec<Channel> {
        let mut channels: Vec<Channel> = self.tracks.iter().map(|t| t.channel).collect();
        let played = self.events.iter();
        let played = played.filter(|event| event.track != crate::device::DEVICE_TRACK);
        channels.extend(played.map(|event| event.event.channel()));
        channels.sort_unstable();
        channels.dedup();
        channels
    }

    /// The tick where the beat at `at` of `song` (the song this sequence was made from)
    /// is first played: its measure's first pass, plus the beats before it in its voice.
    /// A position past the voice's last beat (the cursor in an empty measure) is the
    /// measure's start. `None` if the measure is never played (or does not exist).
    pub fn tick_of(&self, song: &Song, at: BeatPosition) -> Option<u64> {
        beat_tick(&self.measures, song, at)
    }

    /// The played measure at `tick` (the last one at or after the end).
    pub fn measure_at(&self, tick: u64) -> Option<MeasureSpan> {
        let after = self.measures.partition_point(|m| m.start <= tick);
        self.measures.get(after.saturating_sub(1)).cloned()
    }

    /// The beat of `at.track` in `at.voice` that is playing at `tick`, for the cursor to
    /// follow playback. Repeats are handled because [`Self::measure_at`] knows the played
    /// order. A tick before the first beat is beat 0; one past the voice's last beat is the
    /// last beat (or beat 0 in a voice with no beats, or of a measure without that voice:
    /// Guitar Pro stores an empty bar without voices, and the cursor must still move onto
    /// it). `None` if `at.track` does not exist.
    pub fn beat_at(&self, song: &Song, at: BeatPosition, tick: u64) -> Option<BeatPosition> {
        self.beat_span_at(song, at, tick).map(|span| span.at)
    }

    /// Like [`Self::beat_at`], with the ticks where that beat starts and ends in this pass
    /// (with swing), so a cursor can glide between beats. A beat 0 standing for an empty
    /// measure spans the whole measure.
    pub fn beat_span_at(&self, song: &Song, at: BeatPosition, tick: u64) -> Option<BeatSpan> {
        let span = self.measure_at(tick)?;
        // Each staff of a grand staff has its own rhythm.
        let staff = song.track(at.track)?.on_staff(at.staff)?;
        let measure = staff.measure(span.measure)?;
        let position = |beat: usize| BeatPosition {
            staff: at.staff,
            track: at.track,
            measure: span.measure,
            voice: at.voice,
            beat: BeatIndex::new(beat),
        };
        let whole = BeatSpan {
            at: position(0),
            start: span.start,
            end: span.end,
        };
        let Some(voice) = measure.voice(at.voice) else {
            return Some(whole);
        };
        let feel = song.feel(span.measure).unwrap_or_default();
        let mut onset = Duration::new(0, 1).ok()?;
        let mut last = None;
        for (index, beat) in voice.beats().enumerate() {
            if beat.kind() == BeatKind::Empty || beat.is_grace() {
                continue;
            }
            let length = beat.duration().ok()?;
            let next = onset.checked_add(length).ok()?;
            let swung = |at: Duration| span.swung(ticks(at), feel);
            let found = BeatSpan {
                at: position(index),
                start: swung(onset),
                end: swung(next),
            };
            if tick < found.end {
                return Some(found);
            }
            last = Some(found);
            onset = next;
        }
        Some(last.unwrap_or(whole))
    }
}

/// A beat being played and the ticks it starts and ends at (see [`Sequence::beat_span_at`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeatSpan {
    /// The beat.
    pub at: BeatPosition,
    /// Its first tick.
    pub start: u64,
    /// The tick the next beat starts at.
    pub end: u64,
}

impl BeatSpan {
    /// How far `tick` is through the beat, 0 to 1.
    pub fn progress(self, tick: u64) -> f32 {
        let length = self.end.saturating_sub(self.start);
        if length == 0 {
            return 0.0;
        }
        let done = tick.saturating_sub(self.start).min(length);
        (done as f64 / length as f64) as f32
    }
}

/// The messages that give `channel` a track's sound: program, volume, pan, reverb and
/// chorus send, and full expression (a damped note may have left it at 0). Used for a
/// sequence's setup and to change a sound while playing.
///
/// A drum track's program is its kit: on the percussion channel a program change picks the
/// kit from the SoundFont's percussion bank (General MIDI: 0 Standard, 8 Room, 24
/// Electronic, 25 TR-808, 32 Jazz, ...), which is how a kit choice is heard.
pub fn sound_events(channel: Channel, sound: TrackSound) -> [MidiEvent; 6] {
    let control = |controller, value: u8| MidiEvent::Control {
        channel,
        controller,
        value: value.min(127),
    };
    [
        MidiEvent::ProgramChange {
            channel,
            program: sound.program,
        },
        control(controller::VOLUME, sound.volume),
        control(controller::PAN, sound.pan),
        control(controller::REVERB, sound.reverb),
        control(controller::CHORUS, sound.chorus),
        control(controller::EXPRESSION, 127),
    ]
}

/// The order of messages at one tick.
pub(crate) fn rank(event: &MidiEvent) -> u8 {
    match event {
        // A reused borrowed channel: release the old note before its channel is set up.
        MidiEvent::NoteOff { .. } => 0,
        MidiEvent::ProgramChange { .. } | MidiEvent::Control { .. } => 1,
        // Reset a bend after the note that used it.
        MidiEvent::PitchBend { value, .. } if *value == PITCH_BEND_CENTER => 2,
        // The initial value or a ramp step, before the note starts.
        MidiEvent::PitchBend { .. } => 3,
        MidiEvent::NoteOn { .. } => 4,
    }
}

/// A duration (in whole notes) in ticks, rounded to the nearest tick.
pub(crate) fn ticks(duration: Duration) -> u64 {
    let numerator = u128::from(duration.numerator()).saturating_mul(u128::from(WHOLE));
    let denominator = u128::from(duration.denominator().max(1));
    let rounded = numerator
        .saturating_add(denominator / 2)
        .checked_div(denominator)
        .unwrap_or(0);
    u64::try_from(rounded).unwrap_or(u64::MAX)
}

/// The tick of the beat `at` at the first pass of its measure in `measures`, or `None` if
/// that measure is never played. Shared by [`Sequence::tick_of`] and
/// [`crate::Timeline::tick_of`], so the time readout and playback agree on where a beat is.
pub(crate) fn beat_tick(measures: &[MeasureSpan], song: &Song, at: BeatPosition) -> Option<u64> {
    let span = measures.iter().find(|s| s.measure == at.measure)?;
    let beats = song
        .track(at.track)
        .and_then(|t| t.measure(at.measure))
        .and_then(|m| m.voice(at.voice));
    let feel = song.feel(at.measure).unwrap_or_default();
    let mut onset = Duration::new(0, 1).ok()?;
    for beat in beats.iter().flat_map(|v| v.beats().take(at.beat.get())) {
        if beat.kind() == BeatKind::Empty || beat.is_grace() {
            continue;
        }
        // A broken length counts as nothing: the start is still close.
        if let Some(next) = beat.duration().ok().and_then(|d| onset.checked_add(d).ok()) {
            onset = next;
        }
    }
    Some(span.swung(ticks(onset), feel).min(span.end))
}
