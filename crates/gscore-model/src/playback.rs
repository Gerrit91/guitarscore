//! What playback needs from a song: each track's sound (MIDI program, volume, pan), the
//! sounding pitch and velocity of notes, tempo changes and repeats.

use crate::Duration;
use crate::effects::HarmonicKind;
use crate::error::ModelError;
use crate::position::{Fret, MeasureIndex, Pitch, StringNumber, TrackIndex};
use crate::song::Song;
use crate::sound::{MixPoint, MixTarget, SoundEntry, SoundSwitch};
use crate::views::{BeatView, NoteView, TrackView};

/// Largest MIDI data value.
const MIDI_MAX: i64 = 127;
/// General MIDI program used when a track names none: Acoustic Guitar (steel), 0-based.
const DEFAULT_PROGRAM: u8 = 25;

/// How a track sounds on a MIDI synthesizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrackSound {
    /// General MIDI program, 0-based (0 is Acoustic Grand Piano, 25 Steel Guitar).
    pub program: u8,
    /// Channel volume, 0-127.
    pub volume: u8,
    /// Pan, 0 (left) to 127 (right); 64 is the middle.
    pub pan: u8,
    /// Reverb send, 0-127 (MIDI controller 91).
    pub reverb: u8,
    /// Chorus send, 0-127 (MIDI controller 93).
    pub chorus: u8,
    /// Drums: notes are General MIDI drum sounds on the percussion channel.
    pub percussion: bool,
}

/// The master volume at which every track plays at its own volume: Guitar Pro's default
/// master fader position (0.76, as GP7 files store it untouched). Lower values turn all
/// tracks down, higher ones up (each track at most to the MIDI maximum).
pub const MASTER_UNITY: u8 = 97;

/// The master mix: a volume for all tracks together and a pan that shifts all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MasterMix {
    /// 0-127; [`MASTER_UNITY`] plays every track at its own volume.
    pub volume: u8,
    /// 0 (left) to 127 (right); 64 leaves every track's pan as it is.
    pub pan: u8,
}

impl Default for MasterMix {
    fn default() -> Self {
        MasterMix {
            volume: MASTER_UNITY,
            pan: 64,
        }
    }
}

impl MasterMix {
    /// How `sound` is played with this master mix: its volume scaled, its pan shifted.
    pub fn apply(self, sound: TrackSound) -> TrackSound {
        // Both factors are at most 127, so neither can overflow; saturating keeps clippy's
        // proof simple.
        let volume = u16::from(sound.volume)
            .saturating_mul(u16::from(self.volume))
            .checked_div(u16::from(MASTER_UNITY))
            .unwrap_or(0)
            .min(127);
        let pan = i16::from(sound.pan)
            .saturating_add(i16::from(self.pan))
            .saturating_sub(64)
            .clamp(0, 127);
        TrackSound {
            volume: u8::try_from(volume).unwrap_or(127),
            pan: u8::try_from(pan).unwrap_or(64),
            ..sound
        }
    }
}

fn master_points(points: Vec<(usize, gscore_gp::MixPoint)>) -> Vec<(MeasureIndex, MixPoint)> {
    let points = points.into_iter();
    points
        .map(|(bar, point)| (MeasureIndex::new(bar), mix_point(&point)))
        .collect()
}

/// `point` of the first bar, whose mixer has the volume and pan `start`; `None`: of another
/// bar. The song's very start has the mixer's value, whatever a point there was given before
/// the mixer was changed or its bar became the first: it only says that the value moves on
/// from there, and a sudden one says nothing.
fn at_start(point: MixPoint, start: Option<(u8, u8)>) -> Option<MixPoint> {
    let Some((volume, pan)) = start.filter(|_| point.position <= 0.0) else {
        return Some(point);
    };
    let value = match point.target {
        MixTarget::Volume => volume,
        MixTarget::Pan => pan,
    };
    point.gradual.then_some(MixPoint { value, ..point })
}

fn mix_point(point: &gscore_gp::MixPoint) -> MixPoint {
    MixPoint {
        position: crate::sound::clamp_position(point.position),
        target: point.target,
        value: (point.value.clamp(0.0, 1.0) * 127.0).round() as u8,
        gradual: point.gradual,
    }
}

/// A 0.0-1.0 fader position as a 0-127 value (the middle, 0.5, is 64).
pub(crate) fn unit_to_midi(value: f32) -> u8 {
    if (value - 0.5).abs() < f32::EPSILON {
        return 64;
    }
    // Clamped to 0..=127 first, so the conversion cannot fail.
    let midi = (value.clamp(0.0, 1.0) * 127.0).round();
    (0..=127_u8).find(|&v| f32::from(v) >= midi).unwrap_or(127)
}

/// A 0-127 value as a 0.0-1.0 fader position (64 is exactly the middle).
pub(crate) fn midi_to_unit(value: u8) -> f32 {
    if value == 64 {
        0.5
    } else {
        f32::from(value.min(127)) / 127.0
    }
}

/// Repeat signs and alternative endings of a measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Repeat {
    /// A repeat section starts at this measure.
    pub start: bool,
    /// A repeat section ends here; jump back this many times.
    pub end_repeats: Option<u8>,
    /// Alternative endings this measure belongs to, as a bit set: bit 0 is ending 1.
    /// 0 if it is not an alternative ending.
    pub endings: u8,
}

/// The measures between a repeat open and the last repeat close that jumps back to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RepeatGroup {
    /// The measure a repeat close of the group jumps back to: a repeat open, or the
    /// measure after the previous group.
    pub start: MeasureIndex,
    /// The group's last repeat close.
    pub end: MeasureIndex,
}

/// A value clamped to the MIDI data range 0-127.
fn midi_value(value: i64) -> u8 {
    u8::try_from(value.clamp(0, MIDI_MAX)).unwrap_or(0)
}

impl Song {
    /// How `track` sounds, or `None` if there is no such track. Values outside the MIDI
    /// range are clamped.
    pub fn track_sound(&self, track: TrackIndex) -> Option<TrackSound> {
        let inner = self.inner().tracks.get(track.get())?;
        let channel = self.inner().channels.get(inner.channel_index);
        // GP7 names the program on the track; GP3-5 in the song's channel table.
        let program = inner
            .midi_program_gpif
            .or_else(|| channel.map(|c| c.instrument))
            .map_or(DEFAULT_PROGRAM, |p| midi_value(i64::from(p)));
        Some(TrackSound {
            program,
            volume: channel.map_or(104, |c| midi_value(i64::from(c.volume))),
            pan: channel.map_or(64, |c| midi_value(i64::from(c.balance))),
            reverb: channel.map_or(0, |c| midi_value(i64::from(c.reverb))),
            chorus: channel.map_or(0, |c| midi_value(i64::from(c.chorus))),
            percussion: inner.percussion_track,
        })
    }

    /// The master mix; songs without one have the neutral [`MasterMix::default`].
    pub fn master_mix(&self) -> MasterMix {
        self.inner()
            .master_volume_pan
            .map_or_else(MasterMix::default, |(volume, pan)| MasterMix {
                volume: unit_to_midi(volume),
                pan: unit_to_midi(pan),
            })
    }

    /// How the track is played: its [`Song::track_sound`] with the master mix applied.
    pub fn played_sound(&self, track: TrackIndex) -> Option<TrackSound> {
        let master = self.master_mix();
        self.track_sound(track).map(|sound| master.apply(sound))
    }

    /// The track's sounds (sound 0 is its own). A track without stored sounds has one,
    /// named after the track and playing its program.
    pub fn sound_entries(&self, track: TrackIndex) -> Vec<SoundEntry> {
        let Some(inner) = self.inner().tracks.get(track.get()) else {
            return Vec::new();
        };
        if inner.sound_entries.is_empty() {
            let program = self.track_sound(track).map_or(25, |sound| sound.program);
            return vec![SoundEntry::of_track(&inner.name, program)];
        }
        let own = self.track_sound(track).map_or(25, |sound| sound.program);
        inner
            .sound_entries
            .iter()
            .enumerate()
            .map(|(index, entry)| SoundEntry {
                name: if entry.name.is_empty() && index == 0 {
                    inner.name.clone()
                } else {
                    entry.name.trim().to_owned()
                },
                path: entry.path.trim().to_owned(),
                role: entry
                    .role
                    .as_ref()
                    .map(|role| role.trim().to_owned())
                    .filter(|role| !role.is_empty()),
                program: SoundEntry::midi_program(entry.program).or((index == 0).then_some(own)),
            })
            .collect()
    }

    /// How many sounds the track has (at least one).
    pub fn sound_count(&self, track: TrackIndex) -> usize {
        self.inner()
            .tracks
            .get(track.get())
            .map_or(0, |track| track.sound_entries.len().max(1))
    }

    /// How `track` sounds when it plays its sound `sound` (0 is its own). `None` when
    /// either does not exist.
    pub fn track_sound_at(&self, track: TrackIndex, sound: usize) -> Option<TrackSound> {
        let base = self.track_sound(track)?;
        if sound == 0 {
            return Some(base);
        }
        let entry = self.sound_entries(track).get(sound)?.clone();
        Some(TrackSound {
            program: entry.program.unwrap_or(base.program),
            ..base
        })
    }

    /// The sound `track` plays at `position` (a fraction of `measure`): the last switch at
    /// or before it, in this bar or an earlier one (a switch holds until the next), else
    /// sound 0.
    pub fn sound_at(&self, track: TrackIndex, measure: MeasureIndex, position: f32) -> usize {
        let Some(inner) = self.inner().tracks.get(track.get()) else {
            return 0;
        };
        let position = crate::sound::clamp_position(position);
        let last = |switches: &[gscore_gp::SoundSwitch], until: f32| {
            switches
                .iter()
                .filter(|switch| switch.position <= until)
                .max_by(|a, b| a.position.total_cmp(&b.position))
                .map(|switch| switch.sound)
        };
        let end = measure.get().min(inner.measures.len().saturating_sub(1));
        inner
            .measures
            .get(..=end)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, bar)| {
                let until = if index == measure.get() {
                    position
                } else {
                    1.0
                };
                last(&bar.sound_switches, until)
            })
            .unwrap_or(0)
    }

    /// A copy of the song in which each `(track, sound)` of `pins` plays only that sound:
    /// its switches and MIDI points are dropped and one at the start of the first bar names the sound. A
    /// pin naming no track or sound is left out. Playback uses it when the user pins a
    /// track to one of its sounds; the song itself is untouched.
    pub fn with_sounds_pinned(&self, pins: &[(TrackIndex, usize)]) -> Song {
        let mut song = self.clone();
        for &(track, sound) in pins {
            if sound >= self.sound_count(track) {
                continue;
            }
            let Some(inner) = song.inner_mut().tracks.get_mut(track.get()) else {
                continue;
            };
            for measure in &mut inner.measures {
                measure.sound_switches.clear();
                measure.midi_points.clear();
            }
            if let Some(first) = inner.measures.first_mut() {
                first.sound_switches.push(gscore_gp::SoundSwitch {
                    position: 0.0,
                    sound,
                    value: None,
                });
            }
        }
        song
    }

    /// The switches in `measure` of `track`, in bar order.
    pub fn sound_switches(&self, track: TrackIndex, measure: MeasureIndex) -> Vec<SoundSwitch> {
        self.inner()
            .tracks
            .get(track.get())
            .and_then(|track| track.measures.get(measure.get()))
            .map(|measure| {
                measure
                    .sound_switches
                    .iter()
                    .map(|switch| SoundSwitch {
                        position: switch.position,
                        sound: switch.sound,
                        value: switch.value.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Where the volume and pan of `track` change in `measure`, in bar order. The mixer's
    /// values ([`Self::track_sound`]) are what the song starts with.
    pub fn mix_points(&self, track: TrackIndex, measure: MeasureIndex) -> Vec<MixPoint> {
        let (at, index) = (track, measure.get());
        let track = self.inner().tracks.get(track.get());
        let Some(measure) = track.and_then(|track| track.measures.get(index)) else {
            return Vec::new();
        };
        let start = (index == 0)
            .then(|| self.track_sound(at))
            .flatten()
            .map(|sound| (sound.volume, sound.pan));
        let points = measure.mix_points.iter().map(mix_point);
        points.filter_map(|point| at_start(point, start)).collect()
    }

    /// Where the master volume or pan changes within the song, each with its bar, in order;
    /// none when Guitar Pro has these changes switched off. [`Self::master_mix`] is what the
    /// song starts with.
    pub fn master_points(&self, target: MixTarget) -> Vec<(MeasureIndex, MixPoint)> {
        self.with_master_start(master_points(self.inner().master_points(target)))
    }

    /// [`Self::master_points`], also when they are switched off.
    pub fn written_master_points(&self, target: MixTarget) -> Vec<(MeasureIndex, MixPoint)> {
        self.with_master_start(master_points(self.inner().written_master_points(target)))
    }

    fn with_master_start(
        &self,
        points: Vec<(MeasureIndex, MixPoint)>,
    ) -> Vec<(MeasureIndex, MixPoint)> {
        let mix = self.master_mix();
        let points = points.into_iter().filter_map(|(bar, point)| {
            let start = (bar.get() == 0).then_some((mix.volume, mix.pan));
            Some((bar, at_start(point, start)?))
        });
        points.collect()
    }

    /// Whether the master's changes of `target` are heard.
    pub fn master_points_play(&self, target: MixTarget) -> bool {
        self.inner().plays_master_points(target)
    }

    /// Whether the points of `target` on `track` are heard: Guitar Pro can switch them off,
    /// and then the mixer's value holds for the whole song.
    pub fn mix_points_play(&self, track: TrackIndex, target: MixTarget) -> bool {
        let track = self.inner().tracks.get(track.get());
        track.is_some_and(|track| track.plays_mix_points(target))
    }

    /// The repeat signs at `measure` (the same for every track), or `None` if there is no
    /// such measure.
    pub fn repeat(&self, measure: MeasureIndex) -> Option<Repeat> {
        let header = self.inner().measure_headers.get(measure.get())?;
        Some(Repeat {
            start: header.repeat_open,
            end_repeats: u8::try_from(header.repeat_close).ok().filter(|&n| n > 0),
            endings: header.repeat_alternative,
        })
    }

    /// The song's repeat groups, in order: each from a repeat open (or the measure after
    /// the previous group's last close) through its last repeat close. A repeat close
    /// without a repeat open jumps back to the song's start. Only the last close of a
    /// group ends it; an earlier one repeats on its own.
    pub fn repeat_groups(&self) -> Vec<RepeatGroup> {
        let count = self.measure_count();
        let marks: Vec<Repeat> = (0..count)
            .map(|index| self.repeat(MeasureIndex::new(index)).unwrap_or_default())
            .collect();
        // The last close of each group: no other close follows before a new group opens.
        let mut last_closing = vec![false; count];
        let mut closing_ahead = false;
        for index in (0..count).rev() {
            let Some(mark) = marks.get(index) else {
                continue;
            };
            if mark.start {
                closing_ahead = false;
            }
            let close = mark.end_repeats.is_some();
            if let Some(last) = last_closing.get_mut(index) {
                *last = close && !closing_ahead;
            }
            closing_ahead |= close;
        }
        let mut groups = Vec::new();
        let mut start = 0;
        for index in 0..count {
            let Some(mark) = marks.get(index) else {
                continue;
            };
            if mark.start {
                start = index;
            }
            if mark.end_repeats.is_some() && last_closing.get(index).copied().unwrap_or(false) {
                groups.push(RepeatGroup {
                    start: MeasureIndex::new(start),
                    end: MeasureIndex::new(index),
                });
                start = index.saturating_add(1);
            }
        }
        groups
    }

    /// Whether the song starts with a pickup bar (an upbeat): its first bar is only as long as
    /// its notes.
    pub fn pickup(&self) -> bool {
        self.inner().anacrusis
    }

    /// How long `measure` lasts: its time signature's length, or for a pickup bar that of its
    /// longest voice with notes. `None` if there is no such measure.
    pub fn bar_length(&self, measure: MeasureIndex) -> Option<Duration> {
        let bar = self.track(TrackIndex::new(0))?.measure(measure)?;
        let full = bar.time_signature().ok()?.measure_length();
        if !self.pickup() || measure.get() > 0 {
            return Some(full);
        }
        let staves = self.tracks().flat_map(|track| track.all_staves());
        let bars = staves.filter_map(|staff| staff.view().measure(measure));
        let voices = bars.flat_map(|bar| bar.voices()).filter(|voice| {
            let mut beats = voice.beats();
            beats.any(|beat| beat.kind() == crate::BeatKind::Normal && beat.notes().len() > 0)
        });
        let longest = voices.filter_map(|voice| voice.total_duration().ok()).max();
        let some = longest.filter(|length| *length > Duration::ZERO);
        Some(some.map_or(full, |length| length.min(full)))
    }

    /// Whether `measure` is in free time (Guitar Pro's "no metronome"), or `None` if
    /// there is no such measure.
    pub fn free_time(&self, measure: MeasureIndex) -> Option<bool> {
        self.inner()
            .measure_headers
            .get(measure.get())
            .map(|header| header.free_time)
    }

    /// How many eighths each beam of `measure` joins, where the file says so for the bar;
    /// empty when it does not (beat by beat).
    pub fn beam_groups(&self, measure: MeasureIndex) -> Vec<u8> {
        self.inner()
            .measure_headers
            .get(measure.get())
            .map(|header| gscore_gp::beam_groups(&header.x_properties))
            .unwrap_or_default()
    }

    /// Whether `measure` ends with a double barline (the same for every track), or `None`
    /// if there is no such measure.
    pub fn double_bar(&self, measure: MeasureIndex) -> Option<bool> {
        self.inner()
            .measure_headers
            .get(measure.get())
            .map(|header| header.double_bar)
    }

    /// The feel (triplet feel) `measure` starts with, or `None` if there is no such
    /// measure.
    pub fn feel(&self, measure: MeasureIndex) -> Option<crate::marks::Feel> {
        let header = self.inner().measure_headers.get(measure.get())?;
        Some(crate::marks::Feel::from_gp(&header.triplet_feel))
    }

    /// The fermatas of `measure`, each with where it stands: its time from the measure's
    /// start (whole notes), in order; empty if it has none or there is no such measure.
    /// A fermata stands over the beat that starts at that time.
    pub fn fermatas(&self, measure: MeasureIndex) -> Vec<(crate::marks::Fermata, Duration)> {
        let Some(header) = self.inner().measure_headers.get(measure.get()) else {
            return Vec::new();
        };
        let mut fermatas: Vec<_> = header
            .fermatas
            .iter()
            .map(|(kind, offset, _)| {
                (
                    crate::marks::Fermata::from_gp(kind),
                    crate::marks::fermata_offset(offset),
                )
            })
            .collect();
        fermatas.sort_by_key(|&(_, at)| at);
        fermatas
    }

    /// The fermata over the beat starting `at` (whole notes from the measure's start).
    pub fn fermata_at(&self, measure: MeasureIndex, at: Duration) -> Option<crate::marks::Fermata> {
        self.fermatas(measure)
            .into_iter()
            .find(|&(_, offset)| offset == at)
            .map(|(fermata, _)| fermata)
    }

    /// When the beat `at` starts in its measure (whole notes; grace notes take no time),
    /// or `None` if there is no such beat.
    pub fn beat_onset(&self, at: crate::BeatPosition) -> Result<Option<Duration>, ModelError> {
        let Some(voice) = self
            .track(at.track)
            .and_then(|track| track.on_staff(at.staff))
            .and_then(|track| track.measure(at.measure))
            .and_then(|measure| measure.voice(at.voice))
        else {
            return Ok(None);
        };
        let mut onset = Duration::new(0, 1)?;
        for beat in voice.beats() {
            if beat.index() == at.beat {
                return Ok(Some(onset));
            }
            if beat.kind() == crate::BeatKind::Empty || beat.is_grace() {
                continue;
            }
            onset = onset.checked_add(beat.duration()?)?;
        }
        Ok(None)
    }

    /// The navigation signs at `measure` (codas, segnos, fine and D.C./D.S. directions),
    /// targets first; empty if it has none or there is no such measure.
    pub fn directions(&self, measure: MeasureIndex) -> Vec<crate::marks::Direction> {
        self.inner()
            .measure_headers
            .get(measure.get())
            .map(|header| {
                header
                    .directions
                    .iter()
                    .map(crate::marks::Direction::from_gp)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// True if `measure` carries the navigation sign `direction`.
    pub fn has_direction(&self, measure: MeasureIndex, direction: crate::marks::Direction) -> bool {
        self.inner()
            .measure_headers
            .get(measure.get())
            .is_some_and(|header| header.directions.contains(&direction.to_gp()))
    }

    /// The tempo (beats per minute) set at the start of `measure` (GP6 and later store tempo
    /// changes per measure), if any.
    pub fn tempo_change(&self, measure: MeasureIndex) -> Option<u32> {
        let header = self.inner().measure_headers.get(measure.get())?;
        u32::try_from(header.tempo).ok().filter(|&tempo| tempo > 0)
    }

    /// How the tempo that starts at `measure` is written, if not in whole quarters a minute.
    /// The first measure's is the song's.
    pub fn tempo_mark(&self, measure: MeasureIndex) -> Option<gscore_gp::TempoMark> {
        let header = self.inner().measure_headers.get(measure.get())?;
        let tempo = if measure.get() == 0 {
            i32::from(self.inner().start_tempo())
        } else {
            header.tempo
        };
        header.tempo_mark.saying(tempo)
    }

    /// Whether the tempo that starts at `measure` is played and not shown. The first
    /// measure's is the song's.
    pub fn tempo_is_hidden(&self, measure: MeasureIndex) -> bool {
        let inner = self.inner();
        if measure.get() == 0 {
            return inner.hide_tempo;
        }
        let header = inner.measure_headers.get(measure.get());
        header.is_some_and(|header| header.hide_tempo)
    }

    /// Every tempo change after the song's start, and the gradual one there if there is one,
    /// in the order of the written song.
    pub fn tempo_points(&self) -> Vec<gscore_gp::TempoPoint> {
        self.inner().tempo_points()
    }

    /// The tempo in effect at the start of every measure.
    pub fn measure_tempos(&self) -> Vec<u32> {
        let tempos = self.inner().bar_tempos().into_iter();
        tempos.map(|tempo| tempo.max(1).unsigned_abs()).collect()
    }

    /// The tempo in effect at `measure`: its own, or what the changes before it lead to,
    /// else the song's initial tempo.
    pub fn tempo_at(&self, measure: MeasureIndex) -> u32 {
        let tempos = self.measure_tempos();
        let own = tempos.get(measure.get()).or(tempos.last());
        own.copied().unwrap_or_else(|| self.tempo())
    }
}

impl TrackView<'_> {
    /// The capo fret (0 without a capo).
    pub fn capo(&self) -> Result<u8, ModelError> {
        let offset = self.staff_data().offset;
        u8::try_from(offset)
            .ok()
            .filter(|&capo| i64::from(capo) <= MIDI_MAX)
            .ok_or_else(|| ModelError::Invalid(format!("capo at fret {offset}")))
    }

    /// How far the track sounds from what is written: Guitar Pro's track transpose, in
    /// semitones (positive is higher), 0 when it is not transposed or when the song's
    /// transposition is switched off ([`crate::Song::transpose_active`]). The written notes
    /// (their fret numbers and the score) never change with it; playback sounds this much
    /// above or below them. Drum kits are not transposed.
    pub fn transpose(&self) -> i32 {
        // A track turned into a kit keeps its setting, for when it is turned back.
        if self.transpose_active() && !self.is_percussion() {
            self.transposition()
        } else {
            0
        }
    }

    /// The pitch `note` sounds at: [`Self::written_pitch`] moved by [`Self::transpose`].
    pub fn sounding_pitch(&self, note: &NoteView<'_>) -> Result<Pitch, ModelError> {
        self.transposed(self.written_pitch(note)?)
    }

    /// The pitch `note` is written at (what the score and the tab show): the open string's
    /// pitch plus fret and capo, or the harmonic's pitch for natural, artificial, tapped and
    /// pinch harmonics. On drum tracks the "fret" is the General MIDI drum sound itself.
    pub fn written_pitch(&self, note: &NoteView<'_>) -> Result<Pitch, ModelError> {
        // Guitar Pro writes a voice or keyboard note below its stand-in string as a
        // negative fret: the pitch is still the open string's plus the fret.
        if note.inner.value < 0 && !self.is_percussion() {
            let open = self.written_pitch_at(note.string()?, Fret::new(0)?)?;
            let pitch = i32::from(open.get()).saturating_add(i32::from(note.inner.value));
            let pitch = u8::try_from(pitch)
                .map_err(|_| ModelError::Invalid(format!("pitch {pitch} is below MIDI's range")))?;
            return Pitch::new(pitch);
        }
        let fret = note.fret()?.get();
        if self.is_percussion() {
            return Pitch::new(fret);
        }
        let string = note.string()?;
        let root = u16::from(self.written_pitch_at(string, Fret::new(0)?)?.get());
        let fretted = root.saturating_add(u16::from(fret));
        let pitch = match note.harmonic() {
            // A natural harmonic is touched at the written fret over the open string.
            Some(h) if h.kind == HarmonicKind::Natural => {
                harmonic_interval(fret).map_or(fretted, |interval| root.saturating_add(interval))
            }
            // Artificial harmonics divide the string from the fretted note to the node.
            Some(h) if h.kind.is_touched_above() => h
                .node
                .and_then(|node| node.checked_sub(fret))
                .and_then(harmonic_interval)
                .map_or(fretted, |interval| fretted.saturating_add(interval)),
            _ => fretted,
        };
        let pitch = u8::try_from(pitch)
            .map_err(|_| ModelError::Invalid(format!("pitch {pitch} is above MIDI's range")))?;
        Pitch::new(pitch)
    }

    /// The pitch `note`'s head stands at on the staff: [`Self::written_pitch`], but for a
    /// harmonic touched above a fretted note (artificial, tapped, pinch) the fretted note's.
    /// A touch point over a fret is written besides ([`Self::touched_pitch`]).
    pub fn notated_pitch(&self, note: &NoteView<'_>) -> Result<Pitch, ModelError> {
        match note.harmonic() {
            Some(harmonic) if harmonic.kind.is_touched_above() && !self.is_percussion() => {
                self.written_pitch_at(note.string()?, note.fret()?)
            }
            _ => self.written_pitch(note),
        }
    }

    /// The pitch of the fret over which the string is touched for an artificial or tapped
    /// harmonic; `None` for other notes.
    pub fn touched_pitch(&self, note: &NoteView<'_>) -> Option<Pitch> {
        let harmonic = note.harmonic()?;
        if !harmonic.kind.is_touched_at_a_fret() || self.is_percussion() {
            return None;
        }
        let node = harmonic.node?;
        if node <= note.fret().ok()?.get() {
            return None;
        }
        self.written_pitch_at(note.string().ok()?, Fret::new(node).ok()?)
            .ok()
    }

    /// The pitch `fret` on `string` sounds at: [`Self::written_pitch_at`] moved by
    /// [`Self::transpose`].
    pub fn sounding_pitch_at(&self, string: StringNumber, fret: Fret) -> Result<Pitch, ModelError> {
        self.transposed(self.written_pitch_at(string, fret)?)
    }

    /// The pitch the trill of `note` alternates with, if it has one: also one below the open
    /// string, which a change of the tuning leaves behind.
    pub fn sounding_trill_pitch(&self, note: &NoteView<'_>) -> Option<Pitch> {
        let trill = note.inner.effect.trill.as_ref()?;
        let open = self.sounding_pitch_at(note.string().ok()?, Fret::new(0).ok()?);
        let pitch = i32::from(open.ok()?.get()).saturating_add(trill.fret.into());
        Pitch::new(u8::try_from(pitch).ok()?).ok()
    }

    /// Moves a written pitch by the track's transposition, kept inside MIDI's range.
    fn transposed(&self, written: Pitch) -> Result<Pitch, ModelError> {
        let shift = self.transpose();
        if shift == 0 {
            return Ok(written);
        }
        let pitch = i32::from(written.get()).saturating_add(shift);
        let pitch = u8::try_from(pitch)
            .map_err(|_| ModelError::Invalid(format!("pitch {pitch} is outside MIDI's range")))?;
        Pitch::new(pitch)
    }

    /// The pitch of `fret` on `string` as written, without any harmonic (grace notes read
    /// their pitch this way) and without the track's transposition. On drum tracks the
    /// "fret" is the drum sound itself.
    pub fn written_pitch_at(&self, string: StringNumber, fret: Fret) -> Result<Pitch, ModelError> {
        if self.is_percussion() {
            return Pitch::new(fret.get());
        }
        let open = self
            .strings()?
            .into_iter()
            .find(|s| s.string == string)
            .ok_or_else(|| ModelError::Invalid(format!("the track has no {string}")))?;
        let root = u16::from(open.pitch.get()).saturating_add(u16::from(self.capo()?));
        let pitch = u8::try_from(root.saturating_add(u16::from(fret.get())))
            .map_err(|_| ModelError::Invalid("pitch is above MIDI's range".to_owned()))?;
        Pitch::new(pitch)
    }
}

/// Highest harmonic considered (the 8th sounds three octaves up).
const MAX_HARMONIC: u32 = 8;
/// How close (as a share of the string) a fret must be to a harmonic node.
const NODE_TOLERANCE: f64 = 0.05;

/// The interval in semitones of the harmonic touched `frets` frets above the string's
/// root, if a harmonic node lies there. Fret 12 is the 2nd harmonic (an octave), 7 and
/// 19 the 3rd (+19), 5 and 24 the 4th (+24), 4, 9 and 16 the 5th (+28), ...
pub(crate) fn harmonic_interval(frets: u8) -> Option<u16> {
    // Where the fret divides the string, measured from the nut (0 nut, 1 bridge).
    let position = 1.0 - 2_f64.powf(-f64::from(frets) / 12.0);
    (2..=MAX_HARMONIC).find_map(|harmonic| {
        let multiple = position * f64::from(harmonic);
        let node = multiple.round();
        let is_node =
            node >= 1.0 && node < f64::from(harmonic) && (multiple - node).abs() < NODE_TOLERANCE;
        // 12 * log2(harmonic), rounded: 12, 19, 24, 28, 31, 34, 36.
        is_node.then(|| (12.0 * f64::from(harmonic).log2()).round() as u16)
    })
}

impl NoteView<'_> {
    /// How hard the note is played, as a MIDI velocity 1-127 (from the dynamics).
    pub fn velocity(&self) -> u8 {
        midi_value(i64::from(self.inner.velocity)).max(1)
    }
}

impl BeatView<'_> {
    /// The tempo (beats per minute) a mix table on this beat sets (GP3-5 store tempo
    /// changes this way), if any.
    pub fn tempo_change(&self) -> Option<u32> {
        self.inner
            .effect
            .mix_table_change
            .as_ref()
            .and_then(|mix| mix.tempo.as_ref())
            .map(|tempo| u32::from(tempo.value))
            .filter(|&tempo| tempo > 0)
    }

    /// How the tempo this beat sets is written, if not in whole quarters a minute.
    pub fn tempo_mark(&self) -> Option<gscore_gp::TempoMark> {
        let table = self.inner.effect.mix_table_change.as_ref()?;
        table
            .tempo_mark
            .saying(i32::from(table.tempo.as_ref()?.value))
    }

    /// Whether the tempo this beat sets is played and not shown.
    pub fn tempo_is_hidden(&self) -> bool {
        let table = self.inner.effect.mix_table_change.as_ref();
        table.is_some_and(|table| table.hide_tempo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interop::from_gp;
    use crate::test_support::{GUITAR_6, beat, measure, song as test_song, track};
    use crate::{BeatIndex, BeatPosition, VoiceIndex};

    fn first_note_pitch(song: &Song) -> Pitch {
        let track = song.track(TrackIndex::new(0)).unwrap();
        let beat = song
            .beat(BeatPosition {
                staff: crate::StaffIndex::new(0),
                track: TrackIndex::new(0),
                measure: MeasureIndex::new(0),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            })
            .unwrap();
        let note = beat.notes().next().unwrap();
        track.sounding_pitch(&note).unwrap()
    }

    #[test]
    fn pitches_add_fret_and_capo_to_the_open_string() {
        // String 6 of a guitar is E2 (40); fret 3 is G2 (43).
        let mut gp = test_song(vec![track(
            "Guitar",
            GUITAR_6,
            vec![measure((4, 4), vec![vec![beat(1, &[(6, 3)])]])],
        )]);
        assert_eq!(first_note_pitch(&from_gp(gp.clone()).unwrap()).get(), 43);
        gp.tracks[0].offset = 2;
        assert_eq!(first_note_pitch(&from_gp(gp.clone()).unwrap()).get(), 45);
        gp.tracks[0].offset = -1;
        let song = from_gp(gp).unwrap();
        assert!(song.track(TrackIndex::new(0)).unwrap().capo().is_err());
    }

    #[test]
    fn a_voice_note_below_its_stand_in_string_has_a_negative_fret() {
        // Guitar Pro writes a voice's A1 (33) as fret -7 on the stand-in low E (40).
        let mut gp = test_song(vec![track(
            "Vocals",
            GUITAR_6,
            vec![measure((4, 4), vec![vec![beat(1, &[(6, -7)])]])],
        )]);
        gp.tracks[0].instrument_type = Some("voice".to_owned());
        let song = from_gp(gp).unwrap();
        assert_eq!(first_note_pitch(&song).get(), 33);
        let view = song.track(TrackIndex::new(0)).unwrap();
        // Not a string instrument, so no tuning is shown, but the notes have pitches.
        assert!(view.tuning().unwrap().is_none());
        assert!(view.note_tuning().unwrap().is_some());
    }

    #[test]
    fn harmonic_nodes_give_their_intervals() {
        let cases = [
            (12, 12),
            (7, 19),
            (19, 19),
            (5, 24),
            (24, 24),
            (4, 28),
            (9, 28),
        ];
        for (fret, interval) in cases {
            assert_eq!(harmonic_interval(fret), Some(interval), "fret {fret}");
        }
        assert_eq!(harmonic_interval(16), Some(28));
        assert_eq!(harmonic_interval(3), Some(31));
        assert_eq!(harmonic_interval(0), None, "no node at the nut");
        assert_eq!(harmonic_interval(1), None);
    }

    #[test]
    fn drum_notes_are_the_drum_sound_itself() {
        let mut gp = test_song(vec![track(
            "Drums",
            GUITAR_6,
            vec![measure((4, 4), vec![vec![beat(1, &[(1, 38)])]])],
        )]);
        gp.tracks[0].percussion_track = true;
        let song = from_gp(gp).unwrap();
        assert_eq!(first_note_pitch(&song).get(), 38);
        assert!(song.track_sound(TrackIndex::new(0)).unwrap().percussion);
    }

    #[test]
    fn track_sound_prefers_the_gp7_program_and_clamps_values() {
        let mut gp = test_song(vec![track(
            "Guitar",
            GUITAR_6,
            vec![measure((4, 4), vec![])],
        )]);
        gp.channels = vec![gscore_gp::MidiChannel {
            instrument: 30,
            volume: -5,
            balance: 100,
            ..gscore_gp::MidiChannel::default()
        }];
        gp.tracks[0].channel_index = 0;
        let song = from_gp(gp.clone()).unwrap();
        let sound = song.track_sound(TrackIndex::new(0)).unwrap();
        assert_eq!((sound.program, sound.volume, sound.pan), (30, 0, 100));
        gp.tracks[0].midi_program_gpif = Some(29);
        let song = from_gp(gp).unwrap();
        assert_eq!(song.track_sound(TrackIndex::new(0)).unwrap().program, 29);
        assert_eq!(song.track_sound(TrackIndex::new(1)), None);
    }

    #[test]
    fn repeat_groups_run_from_an_open_to_the_last_close() {
        let mut gp = test_song(vec![track(
            "Guitar",
            GUITAR_6,
            (0..8).map(|_| measure((4, 4), vec![])).collect(),
        )]);
        gp.measure_headers[1].repeat_open = true;
        // An earlier close repeats on its own; the group ends at the last one.
        gp.measure_headers[3].repeat_close = 1;
        gp.measure_headers[5].repeat_close = 2;
        // A repeat open starts the next group; a close without one repeats from there.
        gp.measure_headers[6].repeat_open = true;
        gp.measure_headers[7].repeat_close = 1;
        let song = from_gp(gp).unwrap();
        assert_eq!(
            song.repeat_groups(),
            [
                RepeatGroup {
                    start: MeasureIndex::new(1),
                    end: MeasureIndex::new(5),
                },
                RepeatGroup {
                    start: MeasureIndex::new(6),
                    end: MeasureIndex::new(7),
                },
            ]
        );
    }

    #[test]
    fn a_close_without_an_open_starts_its_group_at_the_song_start() {
        let mut gp = test_song(vec![track(
            "Guitar",
            GUITAR_6,
            (0..3).map(|_| measure((4, 4), vec![])).collect(),
        )]);
        gp.measure_headers[2].repeat_close = 1;
        let song = from_gp(gp).unwrap();
        assert_eq!(
            song.repeat_groups(),
            [RepeatGroup {
                start: MeasureIndex::new(0),
                end: MeasureIndex::new(2),
            }]
        );
    }

    #[test]
    fn repeats_and_tempo_changes_come_from_the_measure_headers() {
        let mut gp = test_song(vec![track(
            "Guitar",
            GUITAR_6,
            vec![measure((4, 4), vec![]), measure((4, 4), vec![])],
        )]);
        gp.measure_headers[0].repeat_open = true;
        gp.measure_headers[1].repeat_close = 2;
        gp.measure_headers[1].repeat_alternative = 0b10;
        gp.measure_headers[1].tempo = 140;
        gp.measure_headers[1].directions = vec![
            gscore_gp::DirectionSign::Segno,
            gscore_gp::DirectionSign::DaCapoAlCoda,
        ];
        let song = from_gp(gp).unwrap();
        assert_eq!(
            song.repeat(MeasureIndex::new(0)).unwrap(),
            Repeat {
                start: true,
                end_repeats: None,
                endings: 0
            }
        );
        let second = song.repeat(MeasureIndex::new(1)).unwrap();
        assert_eq!((second.end_repeats, second.endings), (Some(2), 0b10));
        assert_eq!(song.tempo_change(MeasureIndex::new(0)), None);
        assert_eq!(song.tempo_change(MeasureIndex::new(1)), Some(140));
        assert_eq!(song.repeat(MeasureIndex::new(2)), None);
        assert_eq!(
            song.directions(MeasureIndex::new(1)),
            [
                crate::marks::Direction::Segno,
                crate::marks::Direction::DaCapoAlCoda
            ]
        );
        assert!(song.directions(MeasureIndex::new(0)).is_empty());
    }

    /// A harmonic above a fretted note is written at that note and its touch point; what it
    /// sounds stays the harmonic. A natural one is written where it sounds.
    #[test]
    fn touched_harmonics_are_written_where_they_are_played() {
        let pitches = |fret: u8, kind: HarmonicKind, node: Option<u8>| {
            let mut song =
                crate::testing::song_with_notes(&[(4, &[crate::testing::TestNote::new(3, fret)])])
                    .unwrap();
            let at = BeatPosition {
                track: TrackIndex::new(0),
                staff: crate::StaffIndex::new(0),
                measure: MeasureIndex::new(0),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            };
            let harmonic = crate::Harmonic { kind, node };
            let effect = crate::NoteEffect::Harmonic(Some(harmonic));
            let _ = song
                .set_note_effect(at, StringNumber::new(3).unwrap(), effect)
                .unwrap();
            let track = song.track(at.track).unwrap();
            let beat = song.beat(at).unwrap();
            let note = beat.notes().next().unwrap();
            (
                track.written_pitch(&note).unwrap().get(),
                track.notated_pitch(&note).unwrap().get(),
                track.touched_pitch(&note).map(Pitch::get),
            )
        };
        for kind in [HarmonicKind::Artificial, HarmonicKind::Tapped] {
            assert_eq!(pitches(5, kind, Some(17)), (72, 60, Some(72)), "{kind:?}");
            assert_eq!(pitches(5, kind, Some(10)), (84, 60, Some(65)), "{kind:?}");
        }
        assert_eq!(pitches(5, HarmonicKind::Pinch, None), (60, 60, None));
        assert_eq!(pitches(5, HarmonicKind::Pinch, Some(17)), (72, 60, None));
        assert_eq!(pitches(7, HarmonicKind::Natural, None), (74, 74, None));
        assert_eq!(pitches(5, HarmonicKind::Semi, Some(17)), (60, 60, None));
    }
}
