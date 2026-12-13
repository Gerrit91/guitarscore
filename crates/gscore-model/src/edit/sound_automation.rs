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

/// The model's sounds of `track`, materialising sound 0 when the song has no stored list.
fn entries(track: &gscore_gp::Track) -> Vec<SoundEntry> {
    if track.sound_entries.is_empty() {
        return vec![SoundEntry {
            name: track.name.clone(),
            path: String::new(),
            role: None,
            program: SoundEntry::midi_program(track.midi_program_gpif),
        }];
    }
    track
        .sound_entries
        .iter()
        .map(|entry| SoundEntry {
            name: entry.name.clone(),
            path: entry.path.clone(),
            role: entry.role.clone(),
            program: SoundEntry::midi_program(entry.program),
        })
        .collect()
}

/// Makes sure `track` stores its sound 0, so an index names the same sound before and
/// after an edit.
fn materialise(track: &mut gscore_gp::Track) {
    if track.sound_entries.is_empty() {
        track.sound_entries = entries(track).iter().map(to_gp_entry).collect();
    }
}

/// The `gscore-gp` form of a model sound entry.
pub(crate) fn to_gp_entry(entry: &SoundEntry) -> gscore_gp::SoundEntry {
    gscore_gp::SoundEntry {
        name: entry.name.clone(),
        path: entry.path.clone(),
        role: entry.role.clone(),
        program: entry.program.map(i32::from),
    }
}

impl Song {
    /// Adds `entry` as a further sound of `track`, after its other sounds.
    pub fn add_track_sound(
        &mut self,
        at: TrackIndex,
        entry: SoundEntry,
    ) -> Result<Change, ModelError> {
        let mut entry = entry;
        let name = entry.name.trim().to_owned();
        if name.is_empty() {
            return Err(ModelError::Invalid("a sound needs a name".to_owned()));
        }
        if name.chars().count() > super::tracks::MAX_TRACK_NAME_CHARS {
            return Err(ModelError::Invalid(format!(
                "a sound's name may be at most {} characters",
                super::tracks::MAX_TRACK_NAME_CHARS
            )));
        }
        entry.name = name;
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = entries(track);
            let previous_switches = switches(track);
            materialise(track);
            track.sound_entries.push(to_gp_entry(&entry));
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                },
            })
        })
    }

    /// Renames `sound` of `track`.
    pub fn rename_track_sound(
        &mut self,
        at: TrackIndex,
        sound: usize,
        name: &str,
    ) -> Result<Change, ModelError> {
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
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = entries(track);
            let previous_switches = switches(track);
            materialise(track);
            let entry = track
                .sound_entries
                .get_mut(sound)
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no sound {sound}")))?;
            entry.name = name.to_owned();
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                },
            })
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
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = entries(track);
            let previous_switches = switches(track);
            materialise(track);
            let entry = track
                .sound_entries
                .get_mut(sound)
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no sound {sound}")))?;
            entry.program = Some(i32::from(program));
            if sound == 0 {
                track.midi_program_gpif = Some(i32::from(program));
            }
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                },
            })
        })
    }

    /// Sets the RSE path of `sound` of `track` (what GP7 writes for its switches).
    pub fn set_track_sound_path(
        &mut self,
        at: TrackIndex,
        sound: usize,
        path: &str,
    ) -> Result<Change, ModelError> {
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = entries(track);
            let previous_switches = switches(track);
            materialise(track);
            let entry = track
                .sound_entries
                .get_mut(sound)
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no sound {sound}")))?;
            entry.path = path.trim().to_owned();
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                },
            })
        })
    }

    /// Deletes `sound` from `track` (not its own sound 0) and every switch that names it;
    /// switches to later sounds move down with them.
    pub fn delete_track_sound(
        &mut self,
        at: TrackIndex,
        sound: usize,
    ) -> Result<Change, ModelError> {
        if sound == 0 {
            return Err(ModelError::Invalid(
                "a track keeps its own sound (sound 1)".to_owned(),
            ));
        }
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous_entries = entries(track);
            let previous_switches = switches(track);
            materialise(track);
            if sound >= track.sound_entries.len() {
                return Err(ModelError::Invalid(format!("{at} has no sound {sound}")));
            }
            track.sound_entries.remove(sound);
            for measure in &mut track.measures {
                measure
                    .sound_switches
                    .retain(|switch| switch.sound != sound);
                for switch in &mut measure.sound_switches {
                    if switch.sound > sound {
                        switch.sound = switch.sound.saturating_sub(1);
                    }
                }
            }
            Ok(Change {
                kind: ChangeKind::SoundAutomation {
                    at,
                    previous_entries,
                    previous_switches,
                },
            })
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
                .retain(|known| (known.position - at_position).abs() >= 1e-4);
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
            kind: ChangeKind::SoundSwitchChanged {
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
                .retain(|switch| (switch.position - position).abs() >= 1e-4);
            Ok(previous)
        })
        .map(|previous| Change {
            kind: ChangeKind::SoundSwitchChanged {
                at,
                measure,
                previous,
            },
        })
    }
}
