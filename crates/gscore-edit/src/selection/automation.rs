//! The automation of copied bars: the tracks' volume, pan and sound changes, and the
//! master's volume and pan.
//!
//! A change holds until the next one, so copied bars often have their value from a change
//! before them, and the bars after a paste would go on with the pasted one. A paste
//! therefore also sets the copied value where the bars start, and the old one where they
//! end, wherever they differ.

use gscore_model::{MeasureIndex, MidiPoint, MixPoint, MixTarget, Song, SoundEntry, TrackIndex};

use crate::Command;

/// Closer together than this (a share of a bar), two points are one.
const SAME_PLACE: f32 = 6e-4;

const TARGETS: [MixTarget; 2] = [MixTarget::Volume, MixTarget::Pan];

/// A change within a bar. For sounds, the value is the sound's place in the track's list.
#[derive(Debug, Clone, Copy)]
struct Point {
    bar: usize,
    place: f32,
    state: State,
}

/// A value, and whether it is moving to the next point's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    value: usize,
    gradual: bool,
}

/// Every change of one value in a song.
struct Line<'a> {
    song: &'a Song,
    /// What the song starts with.
    start: usize,
    points: Vec<Point>,
    /// The changes are heard.
    on: bool,
}

/// One value's changes in the copied bars.
#[derive(Debug, Clone)]
struct LineClip {
    /// The value the first bar begins with.
    from: State,
    /// The changes; `bar` counts from the first copied one.
    points: Vec<Point>,
    on: bool,
}

/// One track's automation; `None` for what never changes in it.
#[derive(Debug, Clone)]
struct TrackClip {
    track: TrackIndex,
    mix: [Option<LineClip>; 2],
    sounds: Option<LineClip>,
    /// The messages for the MIDI device; bars count from the first copied one.
    midi: Vec<(usize, MidiPoint)>,
    /// The sounds the values of `sounds` stand for.
    entries: Vec<SoundEntry>,
}

/// The automation of copied bars.
#[derive(Debug, Clone, Default)]
pub(crate) struct Automation {
    tracks: Vec<TrackClip>,
    /// The master's, when the bars of every track were copied.
    master: Option<[Option<LineClip>; 2]>,
}

/// Where copied bars go.
pub(super) struct Place {
    pub(super) start: usize,
    /// How many bars were copied, and how often they are pasted.
    pub(super) count: usize,
    pub(super) copies: usize,
    /// The bar of the song before the paste that follows the pasted ones.
    pub(super) resume: usize,
    /// The one track the bars go into, if they are of one.
    pub(super) track: Option<TrackIndex>,
}

impl Place {
    fn end(&self) -> usize {
        let bars = self.count.saturating_mul(self.copies);
        self.start.saturating_add(bars)
    }
}

impl Point {
    /// Bars from the song's start; the very end of a bar still belongs to it.
    fn at(&self) -> f64 {
        self.bar as f64 + f64::from(self.place.min(0.999))
    }

    fn opens_bar(&self) -> bool {
        self.place < SAME_PLACE
    }

    fn thousandths(&self) -> u16 {
        (self.place * 1000.0).round().clamp(0.0, 1000.0) as u16
    }

    fn measure(&self) -> MeasureIndex {
        MeasureIndex::new(self.bar)
    }
}

impl<'a> Line<'a> {
    fn mix(
        song: &'a Song,
        start: u8,
        on: bool,
        points: impl Iterator<Item = (MeasureIndex, MixPoint)>,
    ) -> Self {
        let points = points.map(|(measure, point)| {
            let mut found = Point {
                bar: measure.get(),
                place: point.position,
                state: State {
                    value: usize::from(point.value),
                    gradual: point.gradual,
                },
            };
            // The song's start has the mixer's value, whatever the point there says.
            if found.bar == 0 && found.opens_bar() {
                found.state.value = usize::from(start);
            }
            found
        });
        Line {
            song,
            start: usize::from(start),
            points: points.collect(),
            on,
        }
    }

    fn of_track(song: &'a Song, track: TrackIndex, target: MixTarget) -> Option<Self> {
        let sound = song.track_sound(track)?;
        let start = match target {
            MixTarget::Volume => sound.volume,
            MixTarget::Pan => sound.pan,
        };
        let points = bars(song).flat_map(|bar| {
            let points = song.mix_points(track, bar).into_iter();
            points.map(move |point| (bar, point))
        });
        let points = points.filter(|(_, point)| point.target == target);
        Some(Line::mix(
            song,
            start,
            song.mix_points_play(track, target),
            points,
        ))
    }

    fn of_master(song: &'a Song, target: MixTarget) -> Self {
        let master = song.master_mix();
        let start = match target {
            MixTarget::Volume => master.volume,
            MixTarget::Pan => master.pan,
        };
        let points = song.written_master_points(target).into_iter();
        Line::mix(song, start, song.master_points_play(target), points)
    }

    fn of_sounds(song: &'a Song, track: TrackIndex) -> Self {
        let points = bars(song).flat_map(|bar| {
            let switches = song.sound_switches(track, bar).into_iter();
            switches.map(move |switch| Point {
                bar: bar.get(),
                place: switch.position,
                state: State {
                    value: switch.sound,
                    gradual: false,
                },
            })
        });
        Line {
            song,
            start: 0,
            points: points.collect(),
            on: true,
        }
    }

    /// The value `bar` begins with, before a change right at its start.
    fn before(&self, bar: usize) -> State {
        let end = bar as f64 - f64::from(SAME_PLACE);
        let next = self.points.partition_point(|point| point.at() < end);
        let Some(last) = next.checked_sub(1).and_then(|last| self.points.get(last)) else {
            return State {
                value: self.start,
                gradual: false,
            };
        };
        match self.points.get(next) {
            Some(next) if last.state.gradual => {
                // Playback interpolates in written time. A 2/4 bar covers
                // half the distance of a 4/4 bar in the same ramp. A pickup bar
                // counts as written, not as short as it is played.
                let track = self.song.track(TrackIndex::new(0));
                let length = |index| {
                    let measure = track.as_ref()?.measure(MeasureIndex::new(index))?;
                    let time = measure.time_signature().ok()?;
                    Some(f64::from(time.numerator()) / f64::from(time.denominator()))
                };
                let time = |first, end| (first..end).map(|i| length(i).unwrap_or(1.0)).sum::<f64>();
                let left =
                    time(last.bar, bar) - f64::from(last.place) * length(last.bar).unwrap_or(1.0);
                let right =
                    time(bar, next.bar) + f64::from(next.place) * length(next.bar).unwrap_or(1.0);
                let share = if left + right > 0.0 {
                    left / (left + right)
                } else {
                    1.0
                };
                let (from, to) = (last.state.value as f64, next.state.value as f64);
                State {
                    value: (from + (to - from) * share).round() as usize,
                    gradual: true,
                }
            }
            _ => last.state,
        }
    }

    /// The changes in the bars `first` to `last`; `None` when the song has none at all.
    fn copy(&self, first: usize, last: usize) -> Option<LineClip> {
        if self.points.is_empty() {
            return None;
        }
        let inside = |point: &&Point| (first..=last).contains(&point.bar);
        let mut points: Vec<_> = self
            .points
            .iter()
            .filter(inside)
            .map(|point| Point {
                bar: point.bar.saturating_sub(first),
                ..*point
            })
            .collect();
        // A ramp heading beyond the copied range needs its own target,
        // independent of the value restored at the next bar's start.
        let end = self.before(last.saturating_add(1));
        if end.gradual
            && !points.last().is_some_and(|point| {
                point.bar == last.saturating_sub(first) && point.thousandths() == 1000
            })
        {
            points.push(Point {
                bar: last.saturating_sub(first),
                place: 1.0,
                state: State {
                    gradual: false,
                    ..end
                },
            });
        }
        Some(LineClip {
            from: self.before(first),
            points,
            on: self.on,
        })
    }
}

fn bars(song: &Song) -> impl Iterator<Item = MeasureIndex> {
    (0..song.measure_count()).map(MeasureIndex::new)
}

impl Automation {
    /// The automation of the bars `first` to `last`, of one track or of the whole song.
    pub(super) fn copy(song: &Song, track: Option<TrackIndex>, first: usize, last: usize) -> Self {
        let tracks: Vec<TrackIndex> = match track {
            Some(track) => vec![track],
            None => (0..song.track_count()).map(TrackIndex::new).collect(),
        };
        let clip = |track: TrackIndex| TrackClip {
            track,
            mix: TARGETS.map(|target| Line::of_track(song, track, target)?.copy(first, last)),
            sounds: Line::of_sounds(song, track).copy(first, last),
            midi: (first..=last)
                .flat_map(|bar| {
                    let points = song.midi_points(track, MeasureIndex::new(bar)).iter();
                    points.map(move |point| (bar.saturating_sub(first), point.clone()))
                })
                .collect(),
            entries: song.sound_entries(track),
        };
        let master = || TARGETS.map(|target| Line::of_master(song, target).copy(first, last));
        Automation {
            tracks: tracks.into_iter().map(clip).collect(),
            master: track.is_none().then(master),
        }
    }

    /// The commands that make the bars at `place` change as the copied ones do. `before` is
    /// the song before the paste, `song` the one with room made for the bars.
    pub(super) fn paste(&self, before: &Song, song: &Song, place: &Place) -> Vec<Command> {
        let mut commands = Vec::new();
        for clip in &self.tracks {
            let track = place.track.unwrap_or(clip.track);
            if song.track(track).is_none() {
                continue;
            }
            for (target, clip) in TARGETS.into_iter().zip(&clip.mix) {
                let lines = [before, song].map(|song| Line::of_track(song, track, target));
                let [Some(before), Some(now)] = lines else {
                    continue;
                };
                let edits = edits(&before, &now, clip.as_ref(), place, song.measure_count());
                commands.extend(edits.removed.iter().map(|point| Command::RemoveMixPoint {
                    track,
                    measure: point.measure(),
                    position: point.thousandths(),
                    target,
                }));
                commands.extend(edits.set.iter().map(|point| Command::SetMixPoint {
                    track,
                    measure: point.measure(),
                    position: point.thousandths(),
                    target,
                    value: midi(point),
                    gradual: point.state.gradual,
                }));
            }
            commands.extend(clip.paste_sounds(before, song, track, place));
            commands.extend(clip.paste_midi(song, track, place));
        }
        for (target, clip) in TARGETS.into_iter().zip(self.master.iter().flatten()) {
            let [before, now] = [before, song].map(|song| Line::of_master(song, target));
            let edits = edits(&before, &now, clip.as_ref(), place, song.measure_count());
            commands.extend(
                edits
                    .removed
                    .iter()
                    .map(|point| Command::RemoveMasterPoint {
                        measure: point.measure(),
                        position: point.thousandths(),
                        target,
                    }),
            );
            commands.extend(edits.set.iter().map(|point| Command::SetMasterPoint {
                measure: point.measure(),
                position: point.thousandths(),
                target,
                value: midi(point),
                gradual: point.state.gradual,
            }));
        }
        commands
    }
}

fn midi(point: &Point) -> u8 {
    u8::try_from(point.state.value).unwrap_or(127).min(127)
}

impl TrackClip {
    /// The messages for the MIDI device, instead of those of the bars pasted over.
    fn paste_midi(&self, song: &Song, track: TrackIndex, place: &Place) -> Vec<Command> {
        let position =
            |point: &MidiPoint| (point.position * 1000.0).round().clamp(0.0, 1000.0) as u16;
        let removed = (place.start..place.end()).flat_map(|bar| {
            let measure = MeasureIndex::new(bar);
            let points = song.midi_points(track, measure).iter();
            points.map(move |point| Command::RemoveMidiPoint {
                track,
                measure,
                position: position(point),
            })
        });
        let set = (0..place.copies).flat_map(|copy| {
            let first = place.start.saturating_add(copy.saturating_mul(place.count));
            self.midi
                .iter()
                .map(move |(bar, point)| Command::SetMidiPoint {
                    track,
                    measure: MeasureIndex::new(first.saturating_add(*bar)),
                    position: position(point),
                    messages: point.messages.clone(),
                })
        });
        let bars = song.measure_count();
        let inside = |command: &Command| match command {
            Command::SetMidiPoint { measure, .. } => measure.get() < bars,
            _ => true,
        };
        removed.chain(set).filter(inside).collect()
    }

    /// The sound changes, for the sounds that `track` has too (another track has its own).
    fn paste_sounds(
        &self,
        before: &Song,
        song: &Song,
        track: TrackIndex,
        place: &Place,
    ) -> Vec<Command> {
        let own = song.sound_entries(track);
        let known = |state: State| {
            let entry = self.entries.get(state.value)?;
            let value = own.iter().position(|sound| sound == entry)?;
            Some(State { value, ..state })
        };
        let clip = self.sounds.as_ref().and_then(|clip| {
            let points = clip.points.iter().filter_map(|point| {
                let state = known(point.state)?;
                Some(Point { state, ..*point })
            });
            let points: Vec<Point> = points.collect();
            Some(LineClip {
                from: known(clip.from).or(points.first().map(|point| point.state))?,
                points,
                on: true,
            })
        });
        let [before, now] = [before, song].map(|song| Line::of_sounds(song, track));
        let edits = edits(&before, &now, clip.as_ref(), place, song.measure_count());
        let removed = edits
            .removed
            .iter()
            .map(|point| Command::RemoveSoundSwitch {
                track,
                measure: point.measure(),
                position: point.thousandths(),
            });
        let set = edits.set.iter().map(|point| Command::SetSoundSwitch {
            track,
            measure: point.measure(),
            // Rounded down: a sound that comes after its note's start misses the note.
            position: (point.place * 1000.0 + 0.01).floor().clamp(0.0, 1000.0) as u16,
            sound: point.state.value.saturating_add(1),
            value: own
                .get(point.state.value)
                .map(|sound| sound.path.clone())
                .filter(|path| !path.is_empty()),
        });
        removed.chain(set).collect()
    }
}

struct Edits {
    removed: Vec<Point>,
    set: Vec<Point>,
}

/// What a paste of `clip` changes in one line: `before` is the line before the paste, `now`
/// with room made for the bars in a song of `bar_count` bars.
fn edits(
    before: &Line,
    now: &Line,
    clip: Option<&LineClip>,
    place: &Place,
    bar_count: usize,
) -> Edits {
    let range = place.start..place.end();
    let inside = |point: &&Point| range.contains(&point.bar);
    let removed: Vec<Point> = now.points.iter().filter(inside).copied().collect();
    // Changes that were switched off are not to be heard elsewhere.
    let clip = clip.filter(|clip| clip.on || !now.on);
    let mut set = Vec::new();
    if clip.is_none() && removed.is_empty() {
        return Edits { removed, set };
    }
    let opening = |bar: usize, state: State| Point {
        bar,
        place: 0.0,
        state,
    };
    let mut state = before.before(place.start);
    // Keep an incoming ramp headed toward its original boundary value.
    // The opening point of the paste can have a different value at the
    // same tick, on the other side of the barline.
    if state.gradual
        && let Some(bar) = place.start.checked_sub(1)
        && !now
            .points
            .iter()
            .any(|point| point.bar == bar && point.thousandths() == 1000)
    {
        set.push(Point {
            bar,
            place: 1.0,
            state: State {
                gradual: false,
                ..state
            },
        });
    }
    for copy in 0..place.copies {
        let Some(clip) = clip else {
            break;
        };
        let first = place.start.saturating_add(copy.saturating_mul(place.count));
        let opens = |point: &Point| point.bar == 0 && point.opens_bar();
        if !clip.points.first().is_some_and(opens) && (state.gradual || state != clip.from) {
            set.push(opening(first, clip.from));
        }
        state = clip.points.last().map_or(clip.from, |point| point.state);
        set.extend(clip.points.iter().map(|point| Point {
            bar: first.saturating_add(point.bar),
            ..*point
        }));
    }
    let end = place.end();
    let changes_there = |point: &Point| point.bar == end && point.opens_bar();
    if end < bar_count && !now.points.iter().any(changes_there) {
        let rest = before.before(place.resume);
        if state.gradual || state != rest {
            set.push(opening(end, rest));
        }
    }
    Edits { removed, set }
}
