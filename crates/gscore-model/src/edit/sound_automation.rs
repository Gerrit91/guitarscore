//! A track's sounds and the switches between them: adding, renaming, deleting and
//! changing a sound's program, and setting or removing a switch on a bar.
//!
//! Every method keeps the track's sounds and all its bars' switches before it mutates, so
//! one undo puts them back as they were (AGENTS.md rule 8: commands are transactional).

use gscore_gp::SoundSwitch as GpSwitch;

use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;
use crate::sound::{SoundEntry, SoundSwitch, clamp_position};

/// Switches closer together than this (a share of the bar) are the same: a command names its
/// place in thousandths, a file has a third of a bar exactly.
const SAME_PLACE: f32 = 6e-4;

/// The switches of every measure of `track`, to restore them on undo.
type Switches = Vec<(MeasureIndex, Vec<GpSwitch>)>;

fn switches(track: &gscore_gp::Track) -> Switches {
    track
        .measures
        .iter()
        .enumerate()
        .filter(|(_, measure)| !measure.sound_switches.is_empty())
        .map(|(index, measure)| (MeasureIndex::new(index), measure.sound_switches.clone()))
        .collect()
}

/// Makes sure `track` stores its sound 0, so an index names the same sound before and
/// after an edit.
fn materialise(track: &mut gscore_gp::Track) {
    if track.sound_entries.is_empty() {
        track.sound_entries.push(gscore_gp::SoundEntry {
            name: track.name.clone(),
            program: track
                .midi_program_gpif
                .filter(|program| (0..=127).contains(program)),
            ..Default::default()
        });
    }
}

/// The `gscore-gp` form of a model sound entry.
fn to_gp_entry(entry: &SoundEntry) -> gscore_gp::SoundEntry {
    gscore_gp::SoundEntry {
        name: entry.name.clone(),
        path: entry.path.clone(),
        role: entry.role.clone(),
        program: entry.program.map(i32::from),
        renamed_from: None,
    }
}

/// A sound's name trimmed, or the reason it cannot be one.
fn sound_name(name: &str) -> Result<String, ModelError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ModelError::Invalid("a sound needs a name".to_owned()));
    }
    if name.chars().count() > super::tracks::MAX_TRACK_NAME_CHARS {
        return Err(ModelError::Invalid(format!(
            "a sound's name may be at most {} characters",
            super::tracks::MAX_TRACK_NAME_CHARS
        )));
    }
    Ok(name.to_owned())
}

/// `name`, with a number if another sound of `track` than `but` has it. A file names a
/// change's sound by its name, so two of one name could not be told apart.
fn free_sound_name(track: &gscore_gp::Track, but: Option<usize>, name: &str) -> String {
    super::tracks::free_name(name, |name| {
        track
            .sound_entries
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                // The track's own sound without a name goes by the track's.
                let shown = match entry.name.trim() {
                    "" if index == 0 => track.name.trim(),
                    shown => shown,
                };
                Some(index) != but && shown == name
            })
    })
}

/// `sound` of `track`'s stored sounds, or the error naming it.
fn entry_mut(
    track: &mut gscore_gp::Track,
    at: TrackIndex,
    sound: usize,
) -> Result<&mut gscore_gp::SoundEntry, ModelError> {
    track
        .sound_entries
        .get_mut(sound)
        .ok_or_else(|| ModelError::Invalid(format!("{at} has no sound {sound}")))
}

/// Writes the program of every stored sound, sound 0's from what the track plays
/// (`playing`), so a sound keeps its program when its place changes.
fn pin_programs(track: &mut gscore_gp::Track, playing: Option<u8>) {
    if let Some(first) = track.sound_entries.first_mut()
        && first.program.is_none()
    {
        first.program = playing.map(i32::from);
    }
}

/// Removes the switches to `sound` (deleted; the others still have their old numbers) and
/// those it leaves without effect: one that only led back to the sound that played before.
/// A switch that had no effect already is the file's own and stays.
fn drop_switches_of(track: &mut gscore_gp::Track, sound: usize) {
    // What plays without the deleted sound; the next one becomes the track's own.
    let mut playing = usize::from(sound == 0);
    let mut after_deleted = sound == 0;
    for measure in &mut track.measures {
        measure
            .sound_switches
            .sort_by(|a, b| a.position.total_cmp(&b.position));
        measure.sound_switches.retain(|switch| {
            if switch.sound == sound {
                after_deleted = true;
                return false;
            }
            let leads_back = after_deleted && switch.sound == playing;
            after_deleted = false;
            playing = switch.sound;
            !leads_back
        });
    }
    // The only sound left has nothing to change from. Guitar Pro's opening point stays.
    if track.sound_entries.len() == 1 {
        for (bar, measure) in track.measures.iter_mut().enumerate() {
            measure
                .sound_switches
                .retain(|switch| bar == 0 && switch.position < SAME_PLACE);
        }
    }
}

/// Makes the track's program the program of its sound 0.
fn own_program(track: &mut gscore_gp::Track) {
    if let Some(program) = track.sound_entries.first().and_then(|entry| entry.program) {
        track.midi_program_gpif = Some(program);
    }
}

impl Song {
    /// Runs `edit` on `track` with its sound 0 stored, keeping its sounds and switches as
    /// they were for undo.
    fn edit_sounds(
        &mut self,
        at: TrackIndex,
        edit: impl FnOnce(&mut gscore_gp::Track) -> Result<(), ModelError>,
    ) -> Result<Change, ModelError> {
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = track.sound_entries.clone();
            let previous_switches = switches(track);
            let previous_program = track.midi_program_gpif;
            materialise(track);
            edit(track)?;
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                    previous_program,
                },
            })
        })
    }

    /// Adds `entry` as a further sound of `track`, after its other sounds. A name one of
    /// them has gets a number ("Lead 2").
    pub fn add_track_sound(
        &mut self,
        at: TrackIndex,
        mut entry: SoundEntry,
    ) -> Result<Change, ModelError> {
        entry.name = sound_name(&entry.name)?;
        self.edit_sounds(at, |track| {
            entry.name = free_sound_name(track, None, &entry.name);
            track.sound_entries.push(to_gp_entry(&entry));
            Ok(())
        })
    }

    /// Renames `sound` of `track`; a name another of its sounds has gets a number.
    pub fn rename_track_sound(
        &mut self,
        at: TrackIndex,
        sound: usize,
        name: &str,
    ) -> Result<Change, ModelError> {
        let name = sound_name(name)?;
        self.edit_sounds(at, |track| {
            let name = free_sound_name(track, Some(sound), &name);
            entry_mut(track, at, sound)?.rename(name);
            Ok(())
        })
    }

    /// Sets the General MIDI program of `sound` of `track`.
    pub fn set_track_sound_program(
        &mut self,
        at: TrackIndex,
        sound: usize,
        program: u8,
    ) -> Result<Change, ModelError> {
        if program > 127 {
            return Err(ModelError::Invalid(format!(
                "{program} is not a MIDI program (0 to 127)"
            )));
        }
        self.edit_sounds(at, |track| {
            let entry = entry_mut(track, at, sound)?;
            if entry.program.replace(i32::from(program)) != Some(i32::from(program)) {
                super::forget_instrument(entry);
            }
            if sound == 0 {
                track.midi_program_gpif = Some(i32::from(program));
            }
            Ok(())
        })
    }

    /// Sets the RSE path of `sound` of `track` (what GP7 writes for its switches).
    pub fn set_track_sound_path(
        &mut self,
        at: TrackIndex,
        sound: usize,
        path: &str,
    ) -> Result<Change, ModelError> {
        let path = path.trim().to_owned();
        self.edit_sounds(at, |track| {
            entry_mut(track, at, sound)?.path.clone_from(&path);
            // The switches to it write its new path.
            for measure in &mut track.measures {
                for switch in &mut measure.sound_switches {
                    if switch.sound == sound {
                        switch.value = (!path.is_empty()).then(|| path.clone());
                    }
                }
            }
            Ok(())
        })
    }

    /// Deletes `sound` from `track`, every switch that names it and those that only led back
    /// from it; switches to later sounds move down with them. The track keeps at least one sound: when its own sound 0
    /// goes, the next one becomes its own (the track's program becomes that sound's, and it
    /// plays before the first switch).
    pub fn delete_track_sound(
        &mut self,
        at: TrackIndex,
        sound: usize,
    ) -> Result<Change, ModelError> {
        let playing = self.track_sound(at).map(|sound| sound.program);
        self.edit_sounds(at, |track| {
            if sound >= track.sound_entries.len() {
                return Err(ModelError::Invalid(format!("{at} has no sound {sound}")));
            }
            if track.sound_entries.len() < 2 {
                return Err(ModelError::Invalid(format!("{at} keeps its only sound")));
            }
            pin_programs(track, playing);
            track.sound_entries.remove(sound);
            drop_switches_of(track, sound);
            for measure in &mut track.measures {
                for switch in &mut measure.sound_switches {
                    if switch.sound > sound {
                        switch.sound = switch.sound.saturating_sub(1);
                    }
                }
            }
            own_program(track);
            Ok(())
        })
    }

    /// Moves `sound` of `track` to place `to`, the sounds between moving up or down; the
    /// switches follow their sounds, so the song plays as before. The sound at place 0 is
    /// the track's own: its program is the track's, and a bar-1 switch keeps what played
    /// before the first switch when another sound takes place 0.
    pub fn move_track_sound(
        &mut self,
        at: TrackIndex,
        sound: usize,
        to: usize,
    ) -> Result<Change, ModelError> {
        let playing = self.track_sound(at).map(|sound| sound.program);
        self.edit_sounds(at, |track| {
            let count = track.sound_entries.len();
            if sound >= count || to >= count {
                return Err(ModelError::Invalid(format!(
                    "{at} has {count} sound(s): cannot move sound {} to place {}",
                    sound.saturating_add(1),
                    to.saturating_add(1)
                )));
            }
            if sound == to {
                return Ok(());
            }
            pin_programs(track, playing);
            let entry = track.sound_entries.remove(sound);
            track.sound_entries.insert(to, entry);
            // Where each old place is now.
            let moved = |old: usize| -> usize {
                if old == sound {
                    to
                } else if sound < to && old > sound && old <= to {
                    old.saturating_sub(1)
                } else if to < sound && old >= to && old < sound {
                    old.saturating_add(1)
                } else {
                    old
                }
            };
            for measure in &mut track.measures {
                for switch in &mut measure.sound_switches {
                    switch.sound = moved(switch.sound);
                }
            }
            // The old sound 0 still plays from the start.
            let opening = moved(0);
            if opening != 0
                && let Some(first) = track.measures.first_mut()
                && !first
                    .sound_switches
                    .iter()
                    .any(|switch| switch.position <= 1e-4)
            {
                first.sound_switches.insert(
                    0,
                    GpSwitch {
                        position: 0.0,
                        sound: opening,
                        value: None,
                    },
                );
            }
            own_program(track);
            Ok(())
        })
    }

    /// Sets `switch` on `measure` of `track`: replaces a switch at the same point, else
    /// adds it in bar order.
    pub fn set_sound_switch(
        &mut self,
        at: TrackIndex,
        measure: MeasureIndex,
        switch: SoundSwitch,
    ) -> Result<Change, ModelError> {
        let count = self.sound_count(at);
        if count == 0 {
            return Err(ModelError::Invalid(format!("{at} does not exist")));
        }
        if switch.sound >= count {
            return Err(ModelError::Invalid(format!(
                "{at} has {count} sound(s), not {}",
                switch.sound.saturating_add(1)
            )));
        }
        self.edit_measure(at, measure, |bar| {
            let previous = bar.sound_switches.clone();
            let at_position = clamp_position(switch.position);
            // A switch at exactly this point is replaced, whatever sound it named.
            bar.sound_switches
                .retain(|known| (known.position - at_position).abs() >= SAME_PLACE);
            bar.sound_switches.push(GpSwitch {
                position: at_position,
                sound: switch.sound,
                value: switch.value.clone(),
            });
            bar.sound_switches.sort_by(|a, b| {
                a.position
                    .partial_cmp(&b.position)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            Ok(previous)
        })
        .map(|previous| Change {
            kind: ChangeKind::SoundPointChanged {
                at,
                measure,
                previous,
            },
        })
    }

    /// Removes the switch at `position` in `measure` of `track`, if there is one.
    pub fn remove_sound_switch(
        &mut self,
        at: TrackIndex,
        measure: MeasureIndex,
        position: f32,
    ) -> Result<Change, ModelError> {
        self.edit_measure(at, measure, |bar| {
            let previous = bar.sound_switches.clone();
            let position = clamp_position(position);
            bar.sound_switches
                .retain(|switch| (switch.position - position).abs() >= SAME_PLACE);
            Ok(previous)
        })
        .map(|previous| Change {
            kind: ChangeKind::SoundPointChanged {
                at,
                measure,
                previous,
            },
        })
    }
}
