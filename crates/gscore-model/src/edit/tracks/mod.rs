//! Track edits: adding, deleting, duplicating, reordering and renaming tracks, their color,
//! and their mixer settings (volume, pan, mute and solo).
//!
//! Every track has its own MIDI channel when a mixer value changes: Guitar Pro files can
//! share a channel between tracks, but then a volume change would change both. A shared
//! channel is cloned for the track first, so the slider moves only that track.
//!
//! Adding, deleting, duplicating or moving a track changes every measure's layout, so
//! [`Song::edit_tracks`] renews all measure stamps; renaming and the mixer values only touch
//! one track and use [`Song::edit_track_settings`].

use gscore_gp::{MidiChannel, Song as GpSong};

use super::beat_anchors::first_track_changed;
use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::instrument::InstrumentSymbol;
use crate::position::TrackIndex;
use crate::song::Song;
use crate::style::TrackColor;

mod new_track;
mod sound;
mod tuning;
mod written_pitch;

pub(super) use new_track::free_name;
use new_track::{append_channel, fresh_track, unique_name};
pub(crate) use written_pitch::NotationTranspose;

/// Most tracks a song may have. Files with more are left unedited instead of allocating
/// without bound.
pub const MAX_TRACKS: usize = 128;

/// Most MIDI channels the table is padded to when a track names a far one.
const MAX_CHANNELS: usize = 64;

/// Longest track name accepted (characters). Keeps a hostile file from making the UI
/// allocate without bound.
pub const MAX_TRACK_NAME_CHARS: usize = 256;
/// The longest short name of a track (written before its staves), in characters.
pub const MAX_SHORT_NAME_CHARS: usize = 40;

/// Which mixer flag an edit changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MixFlag {
    /// Guitar Pro's mute.
    Mute,
    /// Guitar Pro's solo.
    Solo,
}

impl Song {
    /// Inserts a new, empty track before `at`; `at` may be one past the last track to
    /// append. The new track copies the tuning and instrument of its neighbour and gets its
    /// own MIDI channel. Its measures are filled with rests.
    pub fn insert_track(&mut self, at: TrackIndex) -> Result<Change, ModelError> {
        self.keep_sync_points(|song| {
            let change = insert(song, at)?;
            if at.get() == 0 {
                first_track_changed(song);
            }
            Ok(change)
        })
    }

    /// Removes the track at `at`; the song's tempo changes stay, also those on its beats.
    /// The last remaining track cannot be removed.
    pub fn delete_track(&mut self, at: TrackIndex) -> Result<Change, ModelError> {
        self.keep_sync_points(|song| {
            let change = delete(song, at)?;
            if at.get() == 0 {
                first_track_changed(song);
            }
            Ok(change)
        })
    }

    /// Copies the track at `at` (notes, tuning, color and sound) and inserts the copy
    /// directly after it.
    pub fn duplicate_track(&mut self, at: TrackIndex) -> Result<Change, ModelError> {
        duplicate(self, at)
    }

    /// Moves the track at `from` to index `to` in the resulting order.
    pub fn move_track(&mut self, from: TrackIndex, to: TrackIndex) -> Result<Change, ModelError> {
        self.keep_sync_points(|song| {
            let change = move_to(song, from, to)?;
            if from.get() == 0 || to.get() == 0 {
                first_track_changed(song);
            }
            Ok(change)
        })
    }

    /// Renames the track at `at`.
    pub fn rename_track(&mut self, at: TrackIndex, name: &str) -> Result<Change, ModelError> {
        rename(self, at, name)
    }

    /// Sets the short name written before the track's staves when several tracks are shown
    /// ("el.guit."); empty uses the name. GP6 and GP7 files keep it; GP3-5 have no field.
    pub fn set_track_short_name(
        &mut self,
        at: TrackIndex,
        short_name: &str,
    ) -> Result<Change, ModelError> {
        if short_name.chars().count() > MAX_SHORT_NAME_CHARS {
            return Err(ModelError::Invalid(format!(
                "the short name is longer than {MAX_SHORT_NAME_CHARS} characters"
            )));
        }
        self.edit_track_settings(|inner| {
            let track = track_mut(inner, at)?;
            let previous = std::mem::replace(&mut track.short_name, short_name.to_owned());
            Ok(Change {
                kind: ChangeKind::TrackShortName { at, previous },
            })
        })
    }

    /// Sets the track's color.
    pub fn set_track_color(
        &mut self,
        at: TrackIndex,
        color: TrackColor,
    ) -> Result<Change, ModelError> {
        set_color(self, at, color)
    }

    /// Sets the symbol the app draws for the track (an instrument icon); `None` derives it
    /// from the instrument again.
    pub fn set_track_symbol(
        &mut self,
        at: TrackIndex,
        symbol: Option<InstrumentSymbol>,
    ) -> Result<Change, ModelError> {
        set_symbol(self, at, symbol)
    }

    /// Sets the track's channel volume (0-127).
    pub fn set_track_volume(&mut self, at: TrackIndex, volume: u8) -> Result<Change, ModelError> {
        set_volume(self, at, volume)
    }

    /// Sets the track's pan: 0 is left, 64 the middle, 127 right.
    pub fn set_track_pan(&mut self, at: TrackIndex, pan: u8) -> Result<Change, ModelError> {
        set_pan(self, at, pan)
    }

    /// Sets the track's reverb send (0-127, MIDI controller 91).
    pub fn set_track_reverb(&mut self, at: TrackIndex, reverb: u8) -> Result<Change, ModelError> {
        set_mix(self, at, |channel| {
            channel.reverb = i8::try_from(reverb.min(127)).unwrap_or(127);
        })
    }

    /// Sets the track's chorus send (0-127, MIDI controller 93).
    pub fn set_track_chorus(&mut self, at: TrackIndex, chorus: u8) -> Result<Change, ModelError> {
        set_mix(self, at, |channel| {
            channel.chorus = i8::try_from(chorus.min(127)).unwrap_or(127);
        })
    }

    /// Mutes or unmutes the track.
    pub fn set_track_mute(&mut self, at: TrackIndex, mute: bool) -> Result<Change, ModelError> {
        set_flag(self, at, MixFlag::Mute, mute)
    }

    /// Solos or unsolos the track. A muted track is not muted any more once it is soloed, and
    /// the other way round, as Guitar Pro has it.
    pub fn set_track_solo(&mut self, at: TrackIndex, solo: bool) -> Result<Change, ModelError> {
        set_flag(self, at, MixFlag::Solo, solo)
    }

    /// Lets every note of the track ring on without a mark of its own, as Guitar Pro's "Let
    /// ring throughout". Not for a drum kit.
    pub fn set_track_let_ring(&mut self, at: TrackIndex, on: bool) -> Result<Change, ModelError> {
        self.edit_track_settings(|inner| {
            let track = track_mut(inner, at)?;
            if on && track.percussion_track {
                return Err(ModelError::Invalid(format!("{at} is a drum kit")));
            }
            let previous = std::mem::replace(&mut track.settings.auto_let_ring, on);
            Ok(Change {
                kind: ChangeKind::TrackLetRing { at, previous },
            })
        })
    }
}

pub(super) fn insert(song: &mut Song, at: TrackIndex) -> Result<Change, ModelError> {
    song.edit_tracks(|inner| {
        let count = inner.tracks.len();
        if at.get() > count {
            return Err(ModelError::Invalid(format!(
                "{at}: the song has {count} track(s)"
            )));
        }
        if count >= MAX_TRACKS {
            return Err(ModelError::Invalid(format!(
                "the song already has {MAX_TRACKS} tracks"
            )));
        }
        // A neighbour lends its tuning and instrument to the new track: the track before
        // `at` (the one the user added this after), else the one being pushed aside.
        let template = at
            .get()
            .checked_sub(1)
            .and_then(|index| inner.tracks.get(index))
            .or_else(|| inner.tracks.get(at.get()))
            .or_else(|| inner.tracks.last())
            .cloned();
        let percussion = template
            .as_ref()
            .is_some_and(|track| track.percussion_track);
        let channel = append_channel(
            inner,
            template.as_ref().map(|t| t.channel_index),
            percussion,
        );
        let name = unique_name(inner, "Track");
        let mut track = fresh_track(inner, template.as_ref(), name, channel)?;
        track.place_on_channel(channel);
        inner.tracks.insert(at.get(), track);
        lyrics_follow(inner, |track| {
            Some(if track >= at.get() {
                track.saturating_add(1)
            } else {
                track
            })
        });
        renumber(inner)?;
        Ok(Change {
            kind: ChangeKind::TrackInserted {
                at,
                channel: Some(channel),
            },
        })
    })
}

pub(super) fn delete(song: &mut Song, at: TrackIndex) -> Result<Change, ModelError> {
    song.edit_tracks(|inner| {
        let count = inner.tracks.len();
        if count <= 1 {
            return Err(ModelError::Invalid(
                "cannot delete the only track".to_owned(),
            ));
        }
        if at.get() >= count {
            return Err(ModelError::Invalid(format!(
                "{at}: the song has {count} track(s)"
            )));
        }
        let Some((track, tempos)) = inner.take_track(at.get()) else {
            return Err(ModelError::Invalid(format!("{at}: no such track")));
        };
        // Lyrics on the track go with it (as in Guitar Pro); on a later track they move
        // down with it.
        let before = inner.lyrics.clone();
        let changed = lyrics_follow(inner, |track| match track.cmp(&at.get()) {
            std::cmp::Ordering::Less => Some(track),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(track.saturating_sub(1)),
        });
        renumber(inner)?;
        Ok(Change {
            kind: ChangeKind::TrackRemoved {
                at,
                track: Box::new(track),
                tempos,
                lyrics: changed.then(|| Box::new(before)),
            },
        })
    })
}

pub(super) fn duplicate(song: &mut Song, at: TrackIndex) -> Result<Change, ModelError> {
    song.edit_tracks(|inner| {
        let count = inner.tracks.len();
        let source = inner
            .tracks
            .get(at.get())
            .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has {count} track(s)")))?
            .clone();
        if count >= MAX_TRACKS {
            return Err(ModelError::Invalid(format!(
                "the song already has {MAX_TRACKS} tracks"
            )));
        }
        let channel = append_channel(inner, Some(source.channel_index), source.percussion_track);
        let mut copy = source.clone();
        copy.name = unique_name(inner, &source.name);
        copy.short_name = String::new();
        copy.place_on_channel(channel);
        // A copy is a track of its own: no view shows it until it is added.
        copy.session_key = crate::score_views::new_track_key();
        let to = TrackIndex::new(at.get().saturating_add(1));
        inner.tracks.insert(to.get(), copy);
        lyrics_follow(inner, |track| {
            Some(if track >= to.get() {
                track.saturating_add(1)
            } else {
                track
            })
        });
        renumber(inner)?;
        Ok(Change {
            kind: ChangeKind::TrackInserted {
                at: to,
                channel: Some(channel),
            },
        })
    })
}

pub(super) fn move_to(
    song: &mut Song,
    from: TrackIndex,
    to: TrackIndex,
) -> Result<Change, ModelError> {
    song.edit_tracks(|inner| {
        let count = inner.tracks.len();
        if from.get() >= count {
            return Err(ModelError::Invalid(format!(
                "{from}: the song has {count} track(s)"
            )));
        }
        if to.get() >= count {
            return Err(ModelError::Invalid(format!(
                "{to}: the song has {count} track(s)"
            )));
        }
        if from == to {
            return Err(ModelError::Invalid(format!(
                "{from} is already at that position"
            )));
        }
        let track = inner.tracks.remove(from.get());
        inner.tracks.insert(to.get(), track);
        lyrics_follow(inner, |track| Some(moved(track, from, to)));
        renumber(inner)?;
        Ok(Change {
            kind: ChangeKind::TrackMoved { from, to },
        })
    })
}

pub(super) fn rename(song: &mut Song, at: TrackIndex, name: &str) -> Result<Change, ModelError> {
    if name.chars().count() > MAX_TRACK_NAME_CHARS {
        return Err(ModelError::Invalid(format!(
            "the track name is longer than {MAX_TRACK_NAME_CHARS} characters"
        )));
    }
    song.edit_track_settings(|inner| {
        let track = track_mut(inner, at)?;
        let previous = std::mem::replace(&mut track.name, name.to_owned());
        Ok(Change {
            kind: ChangeKind::TrackRenamed { at, previous },
        })
    })
}

pub(super) fn set_color(
    song: &mut Song,
    at: TrackIndex,
    color: TrackColor,
) -> Result<Change, ModelError> {
    song.edit_track_settings(|inner| {
        let track = track_mut(inner, at)?;
        let previous = track.color;
        track.color = color.rgb() as i32;
        Ok(Change {
            kind: ChangeKind::TrackColor { at, previous },
        })
    })
}

/// Sets (or clears) the stored instrument symbol.
pub(super) fn set_symbol(
    song: &mut Song,
    at: TrackIndex,
    symbol: Option<InstrumentSymbol>,
) -> Result<Change, ModelError> {
    song.edit_track_settings(|inner| {
        let track = track_mut(inner, at)?;
        let previous = track.symbol.clone();
        track.symbol = symbol.map(|symbol| symbol.id().to_owned());
        Ok(Change {
            kind: ChangeKind::TrackSymbol { at, previous },
        })
    })
}

pub(super) fn set_volume(
    song: &mut Song,
    at: TrackIndex,
    volume: u8,
) -> Result<Change, ModelError> {
    set_mix(song, at, |channel| {
        channel.volume = i8::try_from(volume.min(127)).unwrap_or(127);
    })
}

pub(super) fn set_pan(song: &mut Song, at: TrackIndex, pan: u8) -> Result<Change, ModelError> {
    set_mix(song, at, |channel| {
        channel.balance = i8::try_from(pan.min(127)).unwrap_or(127);
    })
}

/// Changes one mixer value on the track's own channel.
fn set_mix(
    song: &mut Song,
    at: TrackIndex,
    edit: impl FnOnce(&mut MidiChannel),
) -> Result<Change, ModelError> {
    song.edit_track_settings(|inner| {
        let previous_channel_count = inner.channels.len();
        // Taking a channel of its own moves the track's port with it: undo puts it back.
        let previous_port = track_mut(inner, at)?.port;
        let (previous_channel, added) = own_channel(inner, at)?;
        let channel_index = added.unwrap_or(previous_channel);
        let channel = inner
            .channels
            .get_mut(channel_index)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no MIDI channel")))?;
        let previous = *channel;
        edit(channel);
        Ok(Change {
            kind: ChangeKind::TrackMix {
                at,
                previous_channel,
                previous_port,
                previous,
                added,
                previous_channel_count,
            },
        })
    })
}

pub(super) fn set_flag(
    song: &mut Song,
    at: TrackIndex,
    flag: MixFlag,
    value: bool,
) -> Result<Change, ModelError> {
    song.edit_track_settings(|inner| {
        let track = track_mut(inner, at)?;
        let (own, other, other_flag) = match flag {
            MixFlag::Mute => (&mut track.mute, &mut track.solo, MixFlag::Solo),
            MixFlag::Solo => (&mut track.solo, &mut track.mute, MixFlag::Mute),
        };
        let change = |flag, previous| Change {
            kind: ChangeKind::TrackFlag { at, flag, previous },
        };
        let set = change(flag, std::mem::replace(own, value));
        // Guitar Pro has one state for a track: muted, soloed or neither.
        if value && std::mem::replace(other, false) {
            return Ok(Change::batch(vec![change(other_flag, true), set]));
        }
        Ok(set)
    })
}

/// The channel this track's mixer value lives on. If other tracks share the channel, a
/// copy is appended and the track points at it, so only this track changes.
fn own_channel(song: &mut GpSong, at: TrackIndex) -> Result<(usize, Option<usize>), ModelError> {
    let count = song.tracks.len();
    let index = song
        .tracks
        .get(at.get())
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has {count} track(s)")))?
        .channel_index;
    let shared = song
        .tracks
        .iter()
        .filter(|track| track.channel_index == index)
        .count();
    if shared <= 1 && index < song.channels.len() {
        return Ok((index, None));
    }
    if index >= MAX_CHANNELS {
        // A file may name a channel far past the table; give the track a fresh one
        // instead of padding the table up to a hostile index.
        let percussion = song
            .tracks
            .get(at.get())
            .is_some_and(|track| track.percussion_track);
        let added = append_channel(song, None, percussion);
        if let Some(track) = song.tracks.get_mut(at.get()) {
            track.place_on_channel(added);
        }
        return Ok((index, Some(added)));
    }
    // The shared entry must exist to be copied from.
    while song.channels.len() <= index {
        song.channels.push(MidiChannel::default());
    }
    let percussion = song
        .tracks
        .get(at.get())
        .is_some_and(|track| track.percussion_track);
    let added = append_channel(song, Some(index), percussion);
    if let Some(track) = song.tracks.get_mut(at.get()) {
        track.place_on_channel(added);
    }
    Ok((index, Some(added)))
}

/// Numbers tracks and their measures again after the order changed.
/// Where track `track` is after the track at `from` moved to `to`.
pub(super) fn moved(track: usize, from: TrackIndex, to: TrackIndex) -> usize {
    let (from, to) = (from.get(), to.get());
    if track == from {
        to
    } else if from < to && (from..=to).contains(&track) {
        track.saturating_sub(1)
    } else if to < from && (to..=from).contains(&track) {
        track.saturating_add(1)
    } else {
        track
    }
}

/// Moves the song's lyrics to the track `place` gives for theirs, or drops them when it
/// gives none (their track was removed); whether they changed. The track counts also
/// without stored lines: GP6/GP7 keep the syllables on that track's beats.
pub(super) fn lyrics_follow(song: &mut GpSong, place: impl Fn(usize) -> Option<usize>) -> bool {
    let track = usize::from(song.lyrics.track_choice);
    match place(track).and_then(|to| u8::try_from(to).ok()) {
        Some(to) if usize::from(to) == track => false,
        Some(to) => {
            song.lyrics.track_choice = to;
            true
        }
        None => {
            let had = song.lyrics.track_choice != 0 || !song.lyrics.lines.is_empty();
            song.lyrics = gscore_gp::Lyrics::default();
            had
        }
    }
}

pub(super) fn renumber(song: &mut GpSong) -> Result<(), ModelError> {
    for (index, track) in song.tracks.iter_mut().enumerate() {
        track.number = i32::try_from(index.saturating_add(1))
            .map_err(|_| ModelError::Invalid("too many tracks".to_owned()))?;
        for list in track.measure_lists_mut() {
            for (measure_index, measure) in list.iter_mut().enumerate() {
                measure.track_index = index;
                measure.header_index = measure_index;
                measure.number = measure_index.saturating_add(1);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use gscore_gp::MidiChannel;

    use crate::position::TrackIndex;
    use crate::song::Song;

    #[test]
    fn a_mixer_edit_never_puts_a_non_drum_track_on_channel_nine() {
        // Two tracks share channel 8, and the table stops short of it: the edit gives
        // this one a channel of its own. The next free slot would be 9, MIDI's percussion
        // channel, which would read back as a drum kit.
        let mut song = Song::new_score().unwrap();
        let _ = song.insert_track(TrackIndex::new(1)).unwrap();
        {
            let inner = song.inner_mut();
            inner.tracks[0].channel_index = 8;
            inner.tracks[1].channel_index = 8;
            inner.channels.truncate(1);
            inner.channels[0] = MidiChannel::default();
        }

        let _ = song.set_track_volume(TrackIndex::new(0), 90).unwrap();
        let inner = song.inner();
        let track = &inner.tracks[0];
        assert_ne!(
            track.channel_index % 16,
            9,
            "a non-drum track on channel 9 reads back as a drum kit"
        );
        assert_eq!(
            usize::from(track.port),
            track.channel_index / 16,
            "the port follows the channel table entry"
        );
        assert_eq!(
            inner.tracks[1].channel_index, 8,
            "the other track is untouched"
        );
    }
}
