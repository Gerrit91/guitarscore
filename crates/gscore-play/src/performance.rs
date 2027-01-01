//! The engine-neutral performance of a song: every note as a guitarist plays it, with its
//! string, fret, timing and techniques, and no MIDI channels. Every playback engine works
//! from it: the MIDI and SoundFont path derives its [`Sequence`](crate::Sequence) from it
//! (`midi`), and a modelled guitar can play the same notes string by string (M22).

use gscore_model::{
    Fade, Fret, HarmonicKind, InstrumentKind, ModelError, Song, StringNumber, StrokeDirection,
    TrackIndex, TrackSound,
};

use crate::build::{self, OneVoice};
use crate::pitch::PitchShape;
use crate::sequence::MeasureSpan;
use crate::tempo::{PPQ, TempoMap};

/// Which engine plays a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackEngine {
    /// The General MIDI path: a SoundFont or a MIDI device.
    #[default]
    SoundFont,
    /// Modelled strings of this kind (M22). MIDI output still plays the track's MIDI.
    Modelled(StringKind),
    /// A hardware synthesizer on a MIDI output port. Its notes are the sequence's MIDI,
    /// played by the device; the audio never returns to the mixer.
    MidiOut,
    /// A plugin instrument (M24, desktop only), fed the track's notes. Which plugin is the
    /// app's choice, given to the engine apart; while the engine has none for the track
    /// (plugins off, the plugin missing, the browser), the SoundFont plays it.
    Plugin,
}

/// The kinds of modelled string instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringKind {
    /// Classical guitar.
    Nylon,
    /// Acoustic guitar with steel strings.
    Steel,
    /// Electric guitar.
    Electric,
    /// Electric bass.
    Bass,
}

impl StringKind {
    /// The modelled instrument for General MIDI `program` (0-based), if it is a guitar
    /// (24-31) or a bass (32-39).
    pub fn for_program(program: u8) -> Option<StringKind> {
        match program {
            24 => Some(StringKind::Nylon),
            25 => Some(StringKind::Steel),
            26..=31 => Some(StringKind::Electric),
            32..=39 => Some(StringKind::Bass),
            _ => None,
        }
    }
}

/// Most lanes one song may have with an engine of their own (a sound whose tone, chain or
/// instrument the synthesizer builds separately). Further sounds fall back to the
/// SoundFont, as extra modelled tracks already do.
pub const MAX_LANES: usize = 64;

/// One sound of a track during playback. A track has at least its own sound (lane 0);
/// further lanes are the sounds the song switches to. Each lane has its own engine, so a
/// clean verse can be modelled strings and the chorus a plugin instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceLane {
    /// Its key in the engines (the chain, string model and instrument slot), stable across
    /// a rebuilt sequence. It is at most [`MAX_LANES`] where an engine can use it.
    pub id: usize,
    /// The sound's index in the track's sounds (0 is the track's own).
    pub sound_index: usize,
    /// What plays the sound.
    pub engine: TrackEngine,
    /// The General MIDI sound (program, volume, pan, sends) of the lane.
    pub sound: TrackSound,
}

/// A sound change during playback: from `tick` on, the track's notes play lane `lane`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceSoundChange {
    /// When it happens, in ticks.
    pub tick: u64,
    /// The lane (an index of [`PerformanceTrack::lanes`]).
    pub lane: usize,
    /// The sound it switches to (for a program change on the MIDI/SoundFont path).
    pub sound: TrackSound,
}

/// The volume and pan of a track from `tick` on, the master mix applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceMixChange {
    /// When it happens, in ticks.
    pub tick: u64,
    /// The volume from there on (0 to 127).
    pub volume: u8,
    /// The pan from there on (0 left, 64 the middle, 127 right).
    pub pan: u8,
}

/// How loud a track's dynamics make it behind its tone from `tick` on (see
/// [`crate::level_db`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceLevelChange {
    /// When it happens, in ticks.
    pub tick: u64,
    /// The level from there on (0 to 127, [`crate::NEUTRAL_LEVEL`] changes nothing).
    pub level: u8,
}

/// A wah sign (`o`, `+`) in the score, for a wah block that follows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerformanceWahChange {
    /// When it happens, in ticks.
    pub tick: u64,
    /// The pedal's position from there on.
    pub wah: gscore_model::Wah,
}

/// A track as it is performed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceTrack {
    /// The track in the song.
    pub track: TrackIndex,
    /// Its name.
    pub name: String,
    /// Its General MIDI sound (program, volume, pan, sends), also the mixer settings for
    /// any other engine.
    pub sound: TrackSound,
    /// String instrument, drums or other.
    pub kind: InstrumentKind,
    /// The sounding pitch (MIDI note number, capo included) of each open string, string 1
    /// (the highest) first. Empty for drums.
    pub strings: Vec<u8>,
    /// The engine that plays it.
    pub engine: TrackEngine,
    /// Its sounds: lane 0 is its own, the rest are the ones the song switches to.
    pub lanes: Vec<PerformanceLane>,
    /// The lane it starts in (an index of `lanes`).
    pub initial_lane: usize,
    /// The further sounds the song switches to, in tick order: from each tick on, the track
    /// plays this lane (its program, volume, pan and sends). Empty when it keeps one
    /// sound. A note already sounding goes on in the lane it started in.
    pub sound_changes: Vec<PerformanceSoundChange>,
    /// Where its volume or pan changes within the song, in tick order; a gradual change is
    /// many small ones. Heard on every sound of the track.
    pub mix_changes: Vec<PerformanceMixChange>,
    /// Where its dynamics change how loud it is behind its tone, in tick order. Heard only
    /// while modelled strings play it: a SoundFont's notes already follow their velocity.
    pub level_changes: Vec<PerformanceLevelChange>,
    /// Its wah signs, in tick order.
    pub wah_changes: Vec<PerformanceWahChange>,
}

/// How a note is set going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Attack {
    /// Picked (or plucked): a fresh strike of the string.
    #[default]
    Picked,
    /// Reached without a strike: a hammer-on, pull-off, legato, a trill's alternation or a
    /// grace note's hammer. The string keeps vibrating and only its length changes.
    Legato,
    /// Tapped with the fretting hand.
    LeftHandTap,
    /// Tapped with the picking hand.
    Tapped,
    /// Slapped with the thumb.
    Slapped,
    /// Popped (pulled and released).
    Popped,
    /// One step of a pick slide: the pick scraping along the string.
    Scrape,
}

/// One note of the performance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayedNote {
    /// Which entry of [`Performance::tracks`] it belongs to.
    pub track: usize,
    /// Which lane of that track it plays on (an index of
    /// [`PerformanceTrack::lanes`]), fixed when it starts: a sound change does not move a
    /// note already sounding.
    pub lane: usize,
    /// The string (1 is the highest); 0 when the note has no valid string.
    pub string: u8,
    /// The fret on that string, if known (not for drums, a scrape step or a note written
    /// below its stand-in string).
    pub fret: Option<u8>,
    /// The sounding pitch as a MIDI note number before any pitch movement; on a drum track
    /// the General MIDI drum sound.
    pub key: u8,
    /// How hard it is played, 1-127, with its dynamics and techniques applied (ghost notes
    /// and legato softer, accents and slaps louder).
    pub velocity: u8,
    /// When it starts and ends, in ticks. A damped note stops at its end; otherwise its
    /// end is where the string is released or struck again.
    pub start: u64,
    pub end: u64,
    /// Where its written length ends, ties included; let ring or the sustain pedal may hold
    /// it longer ([`PlayedNote::end`]).
    pub written_end: u64,
    /// Where its beat starts (a stroke or a grace note moves the note itself).
    pub onset: u64,
    /// How it is set going.
    pub attack: Attack,
    /// The direction of the stroke that strikes it, if its beat has one.
    pub stroke: Option<StrokeDirection>,
    /// Palm muted.
    pub palm_mute: bool,
    /// A dead (muted) note: no pitch, only the strike.
    pub dead: bool,
    /// A harmonic; the key is already the harmonic's pitch.
    pub harmonic: Option<HarmonicKind>,
    /// Let ring: it rings on until its string is struck again.
    pub let_ring: bool,
    /// It stops dead at its end (staccato, palm mute, dead notes, scrapes).
    pub damped: bool,
    /// A grace note.
    pub grace: bool,
    /// Struck by a brush stroke (a strum), not a pick stroke's direction or an arpeggio.
    pub brushed: bool,
    /// How its pitch moves (bends, slides, vibrato, whammy), if it does.
    pub pitch: Option<PitchShape>,
    /// A fade in, out or swell over the note.
    pub fade: Option<Fade>,
}

/// The least a held note must have left, in ticks, to be struck again after a pause (a
/// thirty-second note): less would be a click, not a note.
pub const RESTRIKE_LEAST: u64 = PPQ as u64 / 8;

/// Which of the notes that began before a place are struck when playback begins or goes on
/// there: those whose written length reaches over it, and of the notes from `since` on also
/// those that only ring on, by let ring or the pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// Where playback began, when it goes on after a pause: what started from there on
    /// sounded until the pause ended it.
    pub since: u64,
}

impl Held {
    /// Playback begins there (a seek, a loop's next pass): what only rings on is not written
    /// there.
    pub const WRITTEN: Held = Held { since: u64::MAX };
}

impl PlayedNote {
    /// Whether the note sounds on at `tick`, having started before it, so that it is struck
    /// again when playback resumes there. Dead notes and pick scrapes are over as soon as
    /// they are struck.
    pub fn held_at(&self, tick: u64) -> bool {
        self.start < tick
            && self.end >= tick.saturating_add(RESTRIKE_LEAST)
            && !self.dead
            && self.attack != Attack::Scrape
    }

    /// Whether the note is struck when playback begins at `tick`, having started before it.
    pub fn struck_at(&self, tick: u64, held: Held) -> bool {
        self.held_at(tick)
            && (self.start >= held.since || self.written_end >= tick.saturating_add(RESTRIKE_LEAST))
    }

    /// The rest of the note from `tick` on, struck there: its pitch goes on where it was, and
    /// it has no fade (that was for the whole note).
    pub(crate) fn rest_from(self, tick: u64) -> Self {
        let over = tick.saturating_sub(self.start);
        PlayedNote {
            start: tick,
            onset: tick,
            pitch: self.pitch.map(|shape| shape.rest_from(over)),
            fade: None,
            ..self.restruck()
        }
    }

    /// The note `ticks` later: as it comes in a loop's next pass.
    pub fn later(self, ticks: u64) -> Self {
        PlayedNote {
            start: self.start.saturating_add(ticks),
            end: self.end.saturating_add(ticks),
            written_end: self.written_end.saturating_add(ticks),
            onset: self.onset.saturating_add(ticks),
            ..self
        }
    }

    /// The note `ticks` earlier: undoes [`PlayedNote::later`].
    pub fn earlier(self, ticks: u64) -> Self {
        PlayedNote {
            start: self.start.saturating_sub(ticks),
            end: self.end.saturating_sub(ticks),
            written_end: self.written_end.saturating_sub(ticks),
            onset: self.onset.saturating_sub(ticks),
            ..self
        }
    }

    /// The note as it is struck again after a pause: the string is at rest then, so a
    /// hammer-on or pull-off needs a stroke of its own.
    pub fn restruck(mut self) -> Self {
        if self.attack == Attack::Legato {
            self.attack = Attack::Picked;
        }
        self
    }
}

/// A song as it is played: what every engine plays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Performance {
    /// The tracks that play.
    pub tracks: Vec<PerformanceTrack>,
    /// The tracks asked for, playing or silent (muted, not soloed), each with whether it
    /// plays drums: the MIDI channels are given out by them, so muting one track leaves
    /// the others on theirs. Empty: the tracks that play.
    pub places: Vec<(TrackIndex, bool)>,
    /// The tracks left out of [`Performance::tracks`] (muted, not soloed), without their
    /// notes: a live input on such a track still plays through its sounds and follows
    /// their changes. Not sent to the browser's audio thread.
    pub silent: Vec<PerformanceTrack>,
    /// Whether a track is soloed: then nothing of the others may ring on in the buses.
    pub soloed: bool,
    /// The notes, track by track in the order they were gathered (not sorted by time).
    pub notes: Vec<PlayedNote>,
    /// Tempo changes.
    pub tempo: TempoMap,
    /// The played measures, in playing order.
    pub measures: Vec<MeasureSpan>,
    /// The tick where the piece ends.
    pub end: u64,
    /// Notes left out because their pitch could not be worked out (invalid string, fret or
    /// a pitch above MIDI's range). The model lists such notes as issues.
    pub skipped_notes: usize,
    /// The indices of [`Performance::notes`] by start (ties in their order), for an engine
    /// that walks through the notes as time passes. [`Performance::index_by_start`]
    /// builds it; whoever changes the notes calls it again.
    pub by_start: Vec<usize>,
    /// The note messages a lane engine (the modelled strings or a plugin) plays, as
    /// `(track, tick, key)`: the synth drops them from its SoundFont. Sorted by
    /// `(track, tick, key)`; [`Performance::index_engine_notes`] builds it.
    pub engine_notes: Vec<(usize, u64, u8)>,
}

impl Performance {
    /// The performance of `tracks` of `song` (all tracks if `None`). Muted tracks do not
    /// play; with any soloed track, only soloed tracks play.
    pub fn new(song: &Song, tracks: Option<&[TrackIndex]>) -> Result<Self, ModelError> {
        Self::with_one_voice(song, tracks, None)
    }

    /// Like [`Performance::new`], a track heard with `only` one of its voices.
    pub fn with_one_voice(
        song: &Song,
        tracks: Option<&[TrackIndex]>,
        only: Option<OneVoice>,
    ) -> Result<Self, ModelError> {
        // When each played measure starts, by its time signature.
        let (measures, end) = crate::timeline::measure_spans(song)?;

        let selected: Vec<TrackIndex> = match tracks {
            Some(tracks) => tracks.to_vec(),
            None => (0..song.track_count()).map(TrackIndex::new).collect(),
        };
        let collected = build::collect(song, &selected, &measures, None, only, None)?;
        let tempo = TempoMap::of_song(song, &measures).with_holds(&measures);

        let mut performance = Performance {
            places: collected
                .tracks
                .iter()
                .map(|track| (track.track, track.sound.percussion))
                .collect(),
            tracks: collected.tracks,
            silent: Vec::new(),
            soloed: song.any_soloed(),
            notes: collected.notes,
            tempo,
            measures,
            end,
            skipped_notes: collected.skipped_notes,
            by_start: Vec::new(),
            engine_notes: Vec::new(),
        };
        // The silent tracks are left out only now: whatever the others were given beside
        // them (the keys of their further sounds) stays theirs when one is muted.
        let soloed = performance.soloed;
        let _ = performance.keep_tracks(|track| {
            song.track(track)
                .is_some_and(|view| !view.is_muted() && (!soloed || view.is_soloed()))
        });
        Ok(performance)
    }

    /// Leaves out the tracks `keep` does not accept, with their notes; they are kept as
    /// [`Performance::silent`]. Returns the new
    /// position of each track there was (`None`: left out).
    pub(crate) fn keep_tracks(&mut self, keep: impl Fn(TrackIndex) -> bool) -> Vec<Option<usize>> {
        let mut kept = 0..;
        let positions: Vec<Option<usize>> = self
            .tracks
            .iter()
            .map(|track| keep(track.track).then(|| kept.next()).flatten())
            .collect();
        let silent = self.tracks.extract_if(.., |track| !keep(track.track));
        self.silent.extend(silent);
        self.notes.retain_mut(|note| {
            let position = positions.get(note.track).copied().flatten();
            note.track = position.unwrap_or(note.track);
            position.is_some()
        });
        self.index_by_start();
        self.index_engine_notes();
        positions
    }

    /// Builds [`Performance::engine_notes`]: the notes whose lane a modelled or plugin
    /// engine plays. Call it again after a lane's engine changes.
    pub fn index_engine_notes(&mut self) {
        self.engine_notes.clear();
        for note in &self.notes {
            let engine = self
                .tracks
                .get(note.track)
                .and_then(|track| track.lanes.get(note.lane))
                .map(|lane| lane.engine);
            if engine.is_none_or(|engine| engine == TrackEngine::SoundFont) {
                continue;
            }
            self.engine_notes.push((note.track, note.start, note.key));
            let end = note.end.max(note.start.saturating_add(1));
            self.engine_notes.push((note.track, end, note.key));
        }
        self.engine_notes.sort_unstable();
        self.engine_notes.dedup();
    }

    /// Builds [`Performance::by_start`] for the current notes.
    pub fn index_by_start(&mut self) {
        let mut order: Vec<usize> = (0..self.notes.len()).collect();
        order.sort_by_key(|&index| self.notes.get(index).map_or(0, |note| note.start));
        self.by_start = order;
    }

    /// Lets the modelled strings play every guitar and bass track (a string instrument
    /// whose General MIDI program is a guitar or a bass); the others stay on the SoundFont.
    pub fn model_guitars(&mut self) {
        self.model_guitars_where(StringKind::for_program);
    }

    /// The same, the kind of string each preset starts from decided by `kind_of` (the
    /// app's per-preset tones, or [`StringKind::for_program`]).
    pub fn model_guitars_where(&mut self, kind_of: impl Fn(u8) -> Option<StringKind>) {
        for track in self.tracks.iter_mut().chain(&mut self.silent) {
            for lane in &mut track.lanes {
                if track.kind == InstrumentKind::Strings
                    && !lane.sound.percussion
                    && let Some(kind) = kind_of(lane.sound.program)
                {
                    lane.engine = TrackEngine::Modelled(kind);
                }
            }
            track.engine = track
                .lanes
                .first()
                .map_or(TrackEngine::SoundFont, |lane| lane.engine);
        }
    }
}

impl PerformanceTrack {
    /// The performed form of `track` of `song`.
    pub(crate) fn of(song: &Song, track: TrackIndex) -> Result<Self, ModelError> {
        let (Some(view), Some(sound)) = (song.track(track), song.played_sound(track)) else {
            return Err(ModelError::Invalid(format!("the song has no {track}")));
        };
        let strings = if view.is_percussion() {
            Vec::new()
        } else {
            (1..=view.string_count())
                .map_while(|number| {
                    let string = StringNumber::new(u8::try_from(number).ok()?).ok()?;
                    Some(
                        view.sounding_pitch_at(string, Fret::OPEN)
                            .map_or(0, |pitch| pitch.get()),
                    )
                })
                .collect()
        };
        Ok(PerformanceTrack {
            track,
            name: view.name().to_owned(),
            sound,
            kind: view.instrument_kind(),
            strings,
            engine: TrackEngine::SoundFont,
            lanes: vec![PerformanceLane {
                id: track.get(),
                sound_index: 0,
                engine: TrackEngine::SoundFont,
                sound,
            }],
            initial_lane: 0,
            sound_changes: Vec::new(),
            mix_changes: Vec::new(),
            level_changes: Vec::new(),
            wah_changes: Vec::new(),
        })
    }

    /// The sound in force at `tick`.
    pub fn sound_at(&self, tick: u64) -> TrackSound {
        let mut sound = self
            .sound_changes
            .iter()
            .rev()
            .find(|change| change.tick <= tick)
            .map_or(self.sound, |change| change.sound);
        let mix = self
            .mix_changes
            .partition_point(|change| change.tick <= tick);
        // Before the first change the mixer's values hold, which every sound has.
        if let Some(mix) = mix
            .checked_sub(1)
            .and_then(|last| self.mix_changes.get(last))
        {
            sound.volume = mix.volume;
            sound.pan = mix.pan;
        } else {
            sound.volume = self.sound.volume;
            sound.pan = self.sound.pan;
        }
        sound
    }

    /// The level its dynamics give it at `tick`, whatever plays it.
    fn written_level_at(&self, tick: u64) -> u8 {
        let after = self
            .level_changes
            .partition_point(|change| change.tick <= tick);
        let last = after
            .checked_sub(1)
            .and_then(|last| self.level_changes.get(last));
        last.map_or(crate::NEUTRAL_LEVEL, |change| change.level)
    }

    /// The lane in force at `tick`.
    pub(crate) fn lane_at(&self, tick: u64) -> usize {
        let after = self
            .sound_changes
            .partition_point(|change| change.tick <= tick);
        after
            .checked_sub(1)
            .and_then(|last| self.sound_changes.get(last))
            .map_or(self.initial_lane, |change| change.lane)
    }

    /// Whether modelled strings play it at `tick`.
    fn modelled_at(&self, tick: u64) -> bool {
        self.lanes
            .get(self.lane_at(tick))
            .is_some_and(|lane| matches!(lane.engine, TrackEngine::Modelled(_)))
    }

    /// The level behind its tone at `tick`: its dynamics' while modelled strings play it.
    pub(crate) fn level_at(&self, tick: u64) -> u8 {
        if self.modelled_at(tick) {
            self.written_level_at(tick)
        } else {
            crate::NEUTRAL_LEVEL
        }
    }

    /// Whether its level is ever another than the neutral one.
    pub(crate) fn has_levels(&self) -> bool {
        !self.level_changes.is_empty()
            && self
                .lanes
                .iter()
                .any(|lane| matches!(lane.engine, TrackEngine::Modelled(_)))
    }

    /// The ticks where [`Self::level_at`] may change, not in order.
    pub(crate) fn level_ticks(&self) -> impl Iterator<Item = u64> + '_ {
        let own = self.level_changes.iter().map(|change| change.tick);
        own.chain(self.sound_changes.iter().map(|change| change.tick))
    }

    /// Only the level in force at `tick`, from the start on.
    pub(crate) fn hold_level(&mut self, tick: u64) {
        let level = self.written_level_at(tick);
        self.level_changes = if level == crate::NEUTRAL_LEVEL {
            Vec::new()
        } else {
            vec![PerformanceLevelChange { tick: 0, level }]
        };
    }

    /// The wah sign in force at `tick`.
    pub(crate) fn wah_at(&self, tick: u64) -> Option<gscore_model::Wah> {
        let after = self
            .wah_changes
            .partition_point(|change| change.tick <= tick);
        let last = after
            .checked_sub(1)
            .and_then(|last| self.wah_changes.get(last));
        last.map(|change| change.wah)
    }

    /// Whether it is a drum track with more than one sound, each with a kit and mix.
    pub(crate) fn has_drum_sounds(&self) -> bool {
        self.sound.percussion && self.lanes.len() > 1
    }

    /// The engine key of the lane in force at `tick`, as a controller's value (127: none).
    pub(crate) fn drum_sound_at(&self, tick: u64) -> u8 {
        let lane = self.lanes.get(self.lane_at(tick));
        let key = lane.and_then(|lane| u8::try_from(lane.id).ok());
        key.unwrap_or(127).min(127)
    }

    /// Only the wah sign in force at `tick`, from the start on.
    pub(crate) fn hold_wah(&mut self, tick: u64) {
        let held = self.wah_at(tick);
        self.wah_changes = held
            .map(|wah| PerformanceWahChange { tick: 0, wah })
            .into_iter()
            .collect();
    }

    /// This track played from `start` on: it starts with the sound in force there, and each
    /// later change is where `moved` puts it.
    pub(crate) fn starting_at(&self, start: u64, moved: impl Fn(u64) -> u64) -> Self {
        let mut track = self.clone();
        track.sound = self.sound_at(start);
        track.initial_lane = self.lane_at(start);
        track.hold_level(start);
        let later = self
            .level_changes
            .iter()
            .filter(|change| change.tick > start);
        track
            .level_changes
            .extend(later.map(|change| PerformanceLevelChange {
                tick: moved(change.tick),
                ..*change
            }));
        track.hold_wah(start);
        let later = self.wah_changes.iter().filter(|change| change.tick > start);
        track
            .wah_changes
            .extend(later.map(|change| PerformanceWahChange {
                tick: moved(change.tick),
                ..*change
            }));
        track.sound_changes.retain(|change| change.tick > start);
        for change in &mut track.sound_changes {
            change.tick = moved(change.tick);
        }
        track.mix_changes.retain(|change| change.tick > start);
        for change in &mut track.mix_changes {
            change.tick = moved(change.tick);
        }
        track
    }

    /// Whether another sound than the one it starts with may be in force at `tick`.
    pub(crate) fn changed_by(&self, tick: u64) -> bool {
        let sound = self.sound_changes.first().map(|change| change.tick);
        let mix = self.mix_changes.first().map(|change| change.tick);
        sound.into_iter().chain(mix).any(|first| first <= tick)
    }
}
