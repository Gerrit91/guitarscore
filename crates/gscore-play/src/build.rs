//! Building a performance: [`collect`] walks the played measures of each track and gathers
//! the notes with their timing, velocity and effects. The whole song and a one-beat excerpt
//! share it; `midi` turns the notes into MIDI events.

use std::collections::{BTreeMap, HashMap, HashSet};

use gscore_model::{
    BeatKind, BeatView, BendKind, BendPoint, Duration, Fret, ModelError, NoteKind, SlideKind, Song,
    StringNumber, StrokeDirection, TrackIndex, TrackSound, VoiceIndex,
};

use crate::curve::Curve;
use crate::dynamics::{Stretch, level_changes};
use crate::effects;
use crate::graces;
use crate::hairpins;
use crate::ornaments::{self, Figure};
use crate::pedal;
use crate::performance::{
    Attack, MAX_LANES, PerformanceLane, PerformanceSoundChange, PerformanceTrack,
    PerformanceWahChange, PlayedNote, TrackEngine,
};
use crate::rasgueado;
use crate::sequence::{MeasureSpan, ticks};
use crate::sounding::{self, Sounding};
use crate::strokes;
use crate::swing;
use crate::tempo::PPQ;

/// Ticks in a whole note.
const WHOLE: u64 = 4 * PPQ as u64;
/// Dead (muted) notes sound this long at most: a 32nd note.
const DEAD_NOTE_TICKS: u64 = WHOLE / 32;
/// Dead notes are played softer, at this share of their velocity (percent).
const DEAD_NOTE_VELOCITY_PERCENT: u16 = 60;
/// A dead slapped beat's synthesized hits: their velocity and how long they sound.
const DEAD_SLAP_VELOCITY: u8 = 70;
const DEAD_SLAP_TICKS: u64 = WHOLE / 64;
/// A tied note continues the previous one if that ends within this many ticks of its start
/// (rounding of tuplets).
const TIE_TOLERANCE: u64 = 2;
/// A track's staves after the first (a piano's bass) number their strings from this many
/// times their index up in the played notes ([`PlayedNote::string`]), so the staves never
/// share a string: a note on one must not stop a note on another. A staff has at most
/// 12 strings (`gscore_model::MAX_STRINGS`).
///
/// [`PlayedNote::string`]: crate::PlayedNote::string
pub(crate) const STAFF_STRINGS: u8 = 12;

/// The sounds a track plays in a performance: its starting sound (index and sound) and the
/// switches, each with its tick, sound index and sound.
type SoundPlan = (usize, Option<TrackSound>, Vec<(u64, usize, TrackSound)>);

/// The sound `track` plays when the played `measures` start: the sound index, its sound,
/// and the sounds it switches to with the tick and sound index of each change, with the
/// master mix applied. Empty changes when it keeps one sound.
fn track_sound_plan(song: &Song, track: TrackIndex, measures: &[MeasureSpan]) -> SoundPlan {
    let master = song.master_mix();
    let Some(first) = measures.first() else {
        return (0, song.played_sound(track), Vec::new());
    };
    let initial_index = song.sound_at(track, first.measure, 0.0);
    let initial = song
        .track_sound_at(track, initial_index)
        .map(|sound| master.apply(sound));
    let mut changes: Vec<(u64, usize, TrackSound)> = Vec::new();
    // The sound playing now, the bar before, and the sound each bar began with when it was
    // first played.
    let mut playing = initial_index;
    let mut before = None;
    let mut began_with = BTreeMap::new();
    for span in measures {
        let length = span.end.saturating_sub(span.start);
        // A repeat or a jump back plays the bars as they were: a riff has its own sound
        // again after a solo in the first ending.
        if before.is_some_and(|before| span.measure <= before) {
            playing = began_with
                .get(&span.measure)
                .copied()
                .unwrap_or_else(|| song.sound_at(track, span.measure, 0.0));
            if let Some(sound) = song.track_sound_at(track, playing) {
                changes.push((span.start, playing, master.apply(sound)));
            }
        }
        before = Some(span.measure);
        began_with.entry(span.measure).or_insert(playing);
        for switch in song.sound_switches(track, span.measure) {
            let Some(sound) = song.track_sound_at(track, switch.sound) else {
                continue;
            };
            let position = if switch.position.is_finite() {
                f64::from(switch.position.clamp(0.0, 1.0))
            } else {
                0.0
            };
            let millis = (position * 1000.0).round() as u64;
            let offset = u64::try_from(
                u128::from(length)
                    .saturating_mul(u128::from(millis.min(1000)))
                    .saturating_add(500)
                    / 1000,
            )
            .unwrap_or(length);
            playing = switch.sound;
            let tick = span.start.saturating_add(offset.min(length));
            if tick == first.start {
                continue;
            }
            changes.push((tick, switch.sound, master.apply(sound)));
        }
    }
    changes.sort_by_key(|&(tick, _, _)| tick);
    // At one tick the last switch wins.
    changes.dedup_by(|a, b| {
        if a.0 == b.0 {
            *b = *a;
            true
        } else {
            false
        }
    });
    // A switch to the sound already in force (the opening switch every GP7 file has, met
    // again after a repeat) changes nothing.
    let mut current = initial_index;
    changes.retain(|&(_, index, _)| {
        let changes_sound = index != current;
        current = index;
        changes_sound
    });
    (initial_index, initial, changes)
}

/// The lanes of a track from its sound plan: lane 0 is always its own sound 0 (on the
/// track's engine key, which the app's trims and tones for sound 0 are keyed by), each
/// other sound it starts with or switches to gets the next lane. `used` (the engine keys
/// taken) assigns each one a key; a lane without one stays on the SoundFont.
fn lanes_of(plan: &SoundPlan, track: &PerformanceTrack, used: &mut [bool]) -> Vec<PerformanceLane> {
    let own = if plan.0 == 0 {
        plan.1.unwrap_or(track.sound)
    } else {
        track.sound
    };
    let mut sounds: Vec<(usize, TrackSound)> = vec![(0, own)];
    if plan.0 != 0
        && let Some(initial) = plan.1
    {
        sounds.push((plan.0, initial));
    }
    for (_, index, sound) in &plan.2 {
        if !sounds.iter().any(|(known, _)| known == index) {
            sounds.push((*index, *sound));
        }
    }
    sounds
        .into_iter()
        .enumerate()
        .map(|(position, (sound_index, sound))| {
            let id = if position == 0 {
                track.track.get()
            } else {
                used.iter()
                    .position(|taken| !taken)
                    .inspect(|&free| {
                        if let Some(slot) = used.get_mut(free) {
                            *slot = true;
                        }
                    })
                    .unwrap_or(usize::MAX)
            };
            PerformanceLane {
                id,
                sound_index,
                engine: if position == 0 {
                    track.engine
                } else {
                    TrackEngine::SoundFont
                },
                sound,
            }
        })
        .collect()
}

/// What [`collect`] gathers.
pub(crate) struct Collected {
    /// The tracks that play.
    pub(crate) tracks: Vec<PerformanceTrack>,
    /// The notes, with effects applied.
    pub(crate) notes: Vec<PlayedNote>,
    /// Notes left out because their pitch could not be worked out.
    pub(crate) skipped_notes: usize,
}

/// The one voice heard of a track; the other tracks play all of theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OneVoice {
    /// The track.
    pub track: TrackIndex,
    /// Its voice that plays.
    pub voice: VoiceIndex,
}

impl OneVoice {
    fn leaves_out(self, track: TrackIndex, voice: VoiceIndex) -> bool {
        track == self.track && voice != self.voice
    }
}

/// Gathers the notes of `selected` over the played `measures`, of a track with `only` one
/// voice as if the others were not written. With `keep`, only the notes
/// it accepts stay (an excerpt); they still get the effects worked out from their
/// neighbours (slides, let ring) first. A tied note starting at `fresh_at` is struck
/// anew instead of continuing the note before (an excerpt of a tied beat must sound).
pub(crate) fn collect(
    song: &Song,
    selected: &[TrackIndex],
    measures: &[MeasureSpan],
    keep: Option<&dyn Fn(&Sounding) -> bool>,
    only: Option<OneVoice>,
    fresh_at: Option<u64>,
) -> Result<Collected, ModelError> {
    let mut tracks = Vec::with_capacity(selected.len());
    let mut notes: Vec<Sounding> = Vec::new();
    let tempos = song.measure_tempos();
    let mut skipped_notes = 0_usize;
    // The engine keys of the lane 0s are the song's track indices; further lanes take the
    // free keys after them.
    let mut used_lanes = vec![false; MAX_LANES];
    // By track: the lane of the sound it starts with (notes before its first switch).
    let mut initial_lanes: Vec<usize> = Vec::with_capacity(selected.len());
    for track in selected {
        if let Some(slot) = used_lanes.get_mut(track.get()) {
            *slot = true;
        }
    }

    for &track_index in selected {
        let (Some(track_view), Some(sound)) =
            (song.track(track_index), song.played_sound(track_index))
        else {
            return Err(ModelError::Invalid(format!(
                "the song has no {track_index}"
            )));
        };
        let number = tracks.len();
        tracks.push(PerformanceTrack::of(song, track_index)?);
        // The sound it starts with and the sounds it switches to, at their ticks: one lane
        // for each sound it plays.
        if let Some(track) = tracks.get_mut(number) {
            let plan = track_sound_plan(song, track_index, measures);
            track.lanes = lanes_of(&plan, track, &mut used_lanes);
            // Every further sound has its lane too, though the played bars do not switch
            // to it: its engine is ready, and a tone chosen for it is heard on it.
            let master = song.master_mix();
            for index in 1..song.sound_count(track_index) {
                if track.lanes.iter().any(|lane| lane.sound_index == index) {
                    continue;
                }
                let (Some(sound), Some(free)) = (
                    song.track_sound_at(track_index, index),
                    used_lanes.iter().position(|taken| !taken),
                ) else {
                    continue;
                };
                if let Some(slot) = used_lanes.get_mut(free) {
                    *slot = true;
                }
                track.lanes.push(PerformanceLane {
                    id: free,
                    sound_index: index,
                    engine: TrackEngine::SoundFont,
                    sound: master.apply(sound),
                });
            }
            if let Some(sound) = plan.1 {
                track.sound = sound;
            }
            track.initial_lane = track
                .lanes
                .iter()
                .position(|lane| lane.sound_index == plan.0)
                .unwrap_or(0);
            initial_lanes.push(track.initial_lane);
            track.sound_changes = plan
                .2
                .iter()
                .map(|&(tick, sound_index, sound)| PerformanceSoundChange {
                    tick,
                    lane: track
                        .lanes
                        .iter()
                        .position(|lane| lane.sound_index == sound_index)
                        .unwrap_or(0),
                    sound,
                })
                .collect();
            track.mix_changes = crate::mix::mix_changes(song, track_index, measures);
        }

        // Every staff plays (a piano's treble and bass), each on its own strings.
        let mut stretches: Vec<Stretch> = Vec::new();
        let mut wahs: Vec<PerformanceWahChange> = Vec::new();
        for staff in track_view.all_staves() {
            let view = staff.view();
            let string_base = u8::try_from(staff.index().get())
                .unwrap_or(u8::MAX)
                .saturating_mul(STAFF_STRINGS);
            let hairpins = hairpins::levels(&view, song.measure_count());
            // The note currently sounding on each (voice, string), to extend it on a tie.
            // Voices are independent: a tie in one must not extend a note of another on the
            // same string.
            let mut on_string: HashMap<(usize, u8), usize> = HashMap::new();
            // The (voice, string) pairs whose last note hammers on or pulls off to the next.
            let mut hammering: HashSet<(usize, u8)> = HashSet::new();
            for span in measures {
                // A bar-repetition mark plays the bar it repeats.
                let sounding_measure = view.sounding_measure(span.measure);
                let Some(measure) = view.measure(sounding_measure) else {
                    continue;
                };
                let feel = song.feel(span.measure).unwrap_or_default();
                let measure_ticks = span.end.saturating_sub(span.start);
                for voice in measure.voices() {
                    if only.is_some_and(|only| only.leaves_out(track_index, voice.index())) {
                        continue;
                    }
                    let voice_index = voice.index().get();
                    let mut onset = Duration::new(0, 1)?;
                    // Grace beats do not take time; their notes play just before the next beat.
                    let mut pending_graces: Vec<BeatView<'_>> = Vec::new();
                    for beat in voice.beats() {
                        if beat.kind() == BeatKind::Empty {
                            continue;
                        }
                        if beat.is_grace() {
                            pending_graces.push(beat);
                            continue;
                        }
                        let length = beat.duration()?;
                        let next = onset.checked_add(length)?;
                        let start = span.start.saturating_add(swing::swing_offset(
                            ticks(onset),
                            measure_ticks,
                            feel,
                        ));
                        let end = span.start.saturating_add(swing::swing_offset(
                            ticks(next),
                            measure_ticks,
                            feel,
                        ));
                        onset = next;
                        if beat.kind() != BeatKind::Normal {
                            pending_graces.clear();
                            hammering.retain(|(voice, _)| *voice != voice_index);
                            continue;
                        }
                        if let Some(wah) = beat.wah() {
                            wahs.push(PerformanceWahChange { tick: start, wah });
                        }
                        let legato_beat = beat.legato().is_some_and(|legato| legato.destination);
                        let mut graces =
                            graces::gather(&view, &pending_graces, &beat, &mut skipped_notes);
                        // Louder or softer than written under a crescendo or decrescendo.
                        let level = hairpins
                            .get(&(sounding_measure.get(), voice_index, beat.index().get()))
                            .copied()
                            .unwrap_or_default();
                        if let Some(written) = beat.notes().map(|note| note.velocity()).max() {
                            let written = i32::from(written);
                            stretches.push(Stretch {
                                start,
                                end,
                                from: written.saturating_add(level.start),
                                to: written.saturating_add(level.end),
                            });
                        }
                        // On the staff's own strings, as its main notes.
                        for grace in &mut graces {
                            grace.velocity = hairpins::shifted(grace.velocity, level.struck);
                            grace.string = grace.string.saturating_add(string_base);
                        }
                        pending_graces.clear();
                        // A grace note whose transition is a hammer-on means the main note on
                        // its string is reached without a pick.
                        let grace_hammers: HashSet<u8> = graces
                            .iter()
                            .filter(|grace| grace.hammer)
                            .map(|grace| grace.string)
                            .collect();
                        let (grace_notes, delays) = graces::place(
                            &graces,
                            start,
                            tempos
                                .get(span.measure.get())
                                .copied()
                                .unwrap_or_else(|| song.tempo()),
                            number,
                        );
                        notes.extend(grace_notes);
                        let first_note = notes.len();
                        for note in beat.notes() {
                            // A dead slapped beat is written as a cross instead of its notes.
                            if beat.is_dead_slapped() {
                                break;
                            }
                            let kind = note.kind();
                            let string = note.string().map(|s| s.get()).unwrap_or(0);
                            let hammered = hammering.remove(&(voice_index, string));
                            if note.is_hammer() {
                                hammering.insert((voice_index, string));
                            }
                            if kind == NoteKind::Tie && fresh_at != Some(start) {
                                let tied = on_string
                                    .get(&(voice_index, string))
                                    .and_then(|&i| notes.get_mut(i))
                                    .filter(|n| n.end.abs_diff(start) <= TIE_TOLERANCE);
                                if let Some(previous) = tied {
                                    // The tied note's own bend goes on from where the
                                    // note's curve ended; without one it holds that pitch.
                                    let bend =
                                        note.bend_shape().and_then(|bend| drawn(&bend.points));
                                    let whammy =
                                        beat.whammy_shape().and_then(|bar| drawn(&bar.points));
                                    if sound.percussion {
                                        previous.hold_into(end, None, None);
                                    } else {
                                        previous.hold_into(end, bend, whammy);
                                    }
                                    // A vibrato on the tied note shakes the held note over
                                    // that note's time (on the bent pitch a bend holds).
                                    if let Some(vibrato) = note
                                        .vibrato()
                                        .or(beat.vibrato())
                                        .filter(|_| !sound.percussion)
                                    {
                                        let from = start.saturating_sub(previous.start);
                                        let until = end.saturating_sub(previous.start);
                                        match (previous.vibrato, previous.vibrato_span) {
                                            (None, _) => {
                                                previous.vibrato = Some(vibrato);
                                                previous.vibrato_span = Some((from, until));
                                            }
                                            // Tied notes shaken one after the other: one
                                            // vibrato on.
                                            (Some(_), Some((first, last)))
                                                if from <= last.saturating_add(TIE_TOLERANCE) =>
                                            {
                                                previous.vibrato_span = Some((first, until));
                                            }
                                            _ => {}
                                        }
                                    }
                                    // A slide on the tied note ends the held note: out of
                                    // it (from the pitch a bend holds), or on to the next.
                                    if previous.slide.is_none() && !sound.percussion {
                                        let slides: Vec<SlideKind> = note.slides().collect();
                                        previous.slide = sounding::choose_slide(&slides);
                                    }
                                    continue;
                                }
                            }
                            if !matches!(kind, NoteKind::Normal | NoteKind::Tie | NoteKind::Dead) {
                                continue;
                            }
                            let Ok(pitch) = view.sounding_pitch(&note) else {
                                skipped_notes = skipped_notes.saturating_add(1);
                                continue;
                            };
                            let struck = hairpins::shifted(note.velocity(), level.struck);
                            let (end, velocity) = if kind == NoteKind::Dead {
                                let soft = u16::from(struck) * DEAD_NOTE_VELOCITY_PERCENT / 100;
                                (
                                    end.min(start.saturating_add(DEAD_NOTE_TICKS)),
                                    u8::try_from(soft).unwrap_or(1).max(1),
                                )
                            } else {
                                (end, struck)
                            };
                            // Drums have no pitch to bend, slide or shake.
                            let pitched = !sound.percussion;
                            let bend = note
                                .bend()
                                .filter(|bend| pitched && bend.quarter_tones != 0)
                                .map(|bend| (bend.quarter_tones, bend.kind == BendKind::Release));
                            let slides: Vec<SlideKind> = if pitched {
                                note.slides().collect()
                            } else {
                                Vec::new()
                            };
                            let trill = note.trill().and_then(|trill| {
                                let fret = trill.fret?;
                                let string = StringNumber::new(string).ok()?;
                                let pitch =
                                    view.sounding_pitch_at(string, Fret::new(fret).ok()?).ok()?;
                                Some((pitch.get(), fret, trill.speed))
                            });
                            // A trill or tremolo already repeats the note.
                            let ornament = note
                                .ornament()
                                .filter(|_| trill.is_none() && note.tremolo_speed().is_none())
                                .and_then(|ornament| {
                                    let written = view.written_pitch(&note).ok()?.get();
                                    let key = song.key_signature(span.measure)?.key;
                                    Some(Figure::new(ornament, written, key))
                                });
                            let pick_slide = note.slides().find_map(|slide| match slide {
                                SlideKind::PickSlideUp => Some(StrokeDirection::Up),
                                SlideKind::PickSlideDown => Some(StrokeDirection::Down),
                                _ => None,
                            });
                            // A drum note's number is Guitar Pro's articulation; play the
                            // General MIDI sound it stands for.
                            let key = if sound.percussion {
                                gscore_model::drum_key(pitch.get())
                            } else {
                                pitch.get()
                            };
                            let mut sounding = Sounding::new(
                                number,
                                string.saturating_add(string_base),
                                key,
                                velocity,
                                start,
                                end,
                            );
                            sounding.fret =
                                note.fret().ok().map(|fret| fret.get()).filter(|_| pitched);
                            sounding.slide = sounding::choose_slide(&slides);
                            sounding.bend = bend;
                            sounding.vibrato =
                                note.vibrato().or(beat.vibrato()).filter(|_| pitched);
                            sounding.let_ring = note.is_let_ring();
                            sounding.tremolo = note.tremolo_speed();
                            sounding.trill = trill.filter(|_| pitched);
                            sounding.ornament = ornament.filter(|_| pitched);
                            sounding.pick_slide = pick_slide.filter(|_| pitched);
                            sounding.bend_curve = note
                                .bend_shape()
                                .filter(|_| pitched)
                                .and_then(|bend| drawn(&bend.points));
                            sounding.whammy = beat
                                .whammy_shape()
                                .filter(|_| pitched)
                                .and_then(|bar| drawn(&bar.points));
                            sounding.dead = kind == NoteKind::Dead;
                            sounding.palm_mute = note.is_palm_muted();
                            sounding.harmonic = note
                                .harmonic()
                                .map(|harmonic| harmonic.kind)
                                .filter(|_| pitched);
                            effects::shape_note(&mut sounding, &note);
                            if note.is_left_hand_tapped() {
                                strokes::legato(&mut sounding, Attack::LeftHandTap);
                            } else if hammered
                                || legato_beat
                                || grace_hammers.contains(&string.saturating_add(string_base))
                            {
                                strokes::legato(&mut sounding, Attack::Legato);
                            }
                            on_string.insert((voice_index, string), notes.len());
                            notes.push(sounding);
                        }
                        // A dead slapped beat writes no notes: play a short muted hit on every
                        // string instead.
                        if beat.is_dead_slapped() && !sound.percussion {
                            for string_index in 1..=view.string_count() {
                                let Some(string_number) = u8::try_from(string_index).ok() else {
                                    continue;
                                };
                                let Ok(string) = StringNumber::new(string_number) else {
                                    continue;
                                };
                                let Ok(pitch) = view.sounding_pitch_at(string, Fret::OPEN) else {
                                    continue;
                                };
                                let mut hit = Sounding::new(
                                    number,
                                    string_number.saturating_add(string_base),
                                    pitch.get(),
                                    DEAD_SLAP_VELOCITY,
                                    start,
                                    end.min(start.saturating_add(DEAD_SLAP_TICKS)),
                                );
                                hit.fret = Some(0);
                                hit.attack = Attack::Slapped;
                                hit.dead = true;
                                hit.damp = true;
                                notes.push(hit);
                            }
                        }
                        // An appoggiatura takes the start of the beat on its string.
                        for note in notes.get_mut(first_note..).unwrap_or_default() {
                            if let Some(&delay) = delays.get(&note.string) {
                                note.start = note
                                    .start
                                    .saturating_add(delay)
                                    .min(note.end.saturating_sub(1));
                            }
                        }
                        if let Some(chord) = notes.get_mut(first_note..) {
                            strokes::shape_beat(chord, &beat, end.saturating_sub(start));
                        }
                    }
                }
            }
        }
        if let Some(track) = tracks.get_mut(number)
            && !sound.percussion
        {
            // Two voices with a sign at once: the first voice's.
            wahs.sort_by_key(|change| change.tick);
            wahs.dedup_by_key(|change| change.tick);
            track.wah_changes = wahs;
            track.level_changes = level_changes(stretches);
        }
    }

    effects::one_note_per_string(&mut notes);
    sounding::apply_slide_targets(&mut notes);
    effects::let_ring(&mut notes);
    if let Some(keep) = keep {
        notes.retain(|note| keep(note));
    }
    let mut notes = effects::tremolo_picking(notes);
    notes = effects::trills(notes);
    notes = ornaments::play(notes);
    notes = effects::pick_slides(notes);
    notes = rasgueado::play(notes);
    sounding::apply_bends(&mut notes);
    // The vibrato's speed is in time: it needs the tempo where each note starts.
    let tempo = crate::tempo::TempoMap::of_song(song, measures);
    effects::apply_vibrato(&mut notes, &tempo);
    // Last, so a pedal makes no trill, bend or vibrato longer. An excerpt (a beat heard
    // while editing) does not ring on for it.
    if keep.is_none() {
        for (number, &track) in selected.iter().enumerate() {
            pedal::hold(song, track, number, measures, &mut notes);
        }
    }
    // The lane each note started in, fixed when it starts (a switch does not move a note
    // already sounding).
    let switch_lanes: Vec<Vec<(u64, usize)>> = tracks
        .iter()
        .map(|track| {
            track
                .sound_changes
                .iter()
                .map(|change| (change.tick, change.lane))
                .collect()
        })
        .collect();
    let mut played: Vec<PlayedNote> = notes.iter().map(Sounding::played).collect();
    for note in &mut played {
        note.lane = switch_lanes
            .get(note.track)
            .and_then(|changes| {
                changes
                    .iter()
                    .rev()
                    .find(|(tick, _)| *tick <= note.start)
                    .map(|&(_, lane)| lane)
            })
            .or_else(|| initial_lanes.get(note.track).copied())
            .unwrap_or(0);
    }
    Ok(Collected {
        tracks,
        notes: played,
        skipped_notes,
    })
}

/// The curve through the points drawn for a bend or the whammy bar.
fn drawn(points: &[BendPoint]) -> Option<Curve> {
    Curve::new(points.iter().map(|point| (point.position, point.value)))
}
