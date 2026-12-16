//! Three-way merge of GuitarScore's own sound block: per track the track's sound as one
//! unit, the mixer buses as one unit, the master chain as one unit, and the views/media
//! payloads. Conflicts keep mine unless [`Choice::Theirs`] is chosen for that conflict.

use gscore_model::{Choice, ConflictKind, MergeConflict, Song, TrackOrigin};

use crate::state::{
    Buses, SongState, TrackIdentity, TrackSound, TrackState, encode, is_state_line,
};

/// The result of merging the sound block.
#[derive(Debug, Clone, Default)]
pub struct SoundMerge {
    /// The merged state, or `None` when all its values are defaults.
    pub state: Option<SongState>,
    /// Every sound conflict found, in the same stable order as the music conflicts.
    pub conflicts: Vec<MergeConflict>,
    /// One side's sound block could not be read: mine's notes block is kept unchanged.
    pub unreadable: bool,
}

struct Resolver<'a> {
    choices: &'a [Choice],
    conflicts: Vec<MergeConflict>,
    next: usize,
    /// Two songs without their original (base is mine): every difference is a conflict.
    two_way: bool,
}

impl Resolver<'_> {
    fn decide(&mut self, info: ConflictInfo) -> Choice {
        let choice = self.choices.get(self.next).copied().unwrap_or_default();
        self.conflicts.push(MergeConflict {
            kind: info.kind,
            location: info.location,
            detail: info.detail,
            bar: None,
            track: info.track,
            voice: None,
            beat: None,
        });
        self.next = self.next.saturating_add(1);
        choice
    }

    fn pick<T: Clone + PartialEq>(
        &mut self,
        base: &T,
        mine: &T,
        theirs: &T,
        info: impl FnOnce() -> ConflictInfo,
    ) -> T {
        if mine == theirs || (!self.two_way && theirs == base) {
            mine.clone()
        } else if !self.two_way && mine == base {
            theirs.clone()
        } else {
            match self.decide(info()) {
                Choice::Mine => mine.clone(),
                Choice::Theirs => theirs.clone(),
            }
        }
    }
}

struct ConflictInfo {
    kind: ConflictKind,
    location: String,
    detail: String,
    track: Option<usize>,
}

fn decode(song: &Song) -> Result<SongState, ()> {
    match SongState::of_song(song) {
        Ok(Some(state)) => Ok(state),
        Ok(None) => Ok(SongState::default()),
        Err(_) => Err(()),
    }
}

fn track_sound(state: &SongState, track: Option<usize>) -> TrackSound {
    let Some(track) = track else {
        return TrackSound::default();
    };
    state
        .track(track)
        .map(|entry| entry.sound.clone())
        .unwrap_or_default()
}

/// Merges the decoded sound blocks of `base`, `mine` and `theirs`.
pub fn sound_merge(
    merged_song: &Song,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    origins: &[TrackOrigin],
    choices: &[Choice],
) -> SoundMerge {
    sound_merge_with(false, merged_song, base, mine, theirs, origins, choices)
}

fn sound_merge_with(
    two_way: bool,
    merged_song: &Song,
    base: &Song,
    mine: &Song,
    theirs: &Song,
    origins: &[TrackOrigin],
    choices: &[Choice],
) -> SoundMerge {
    let (Ok(base_state), Ok(mine_state), Ok(theirs_state)) =
        (decode(base), decode(mine), decode(theirs))
    else {
        let mut resolver = Resolver {
            choices,
            conflicts: Vec::new(),
            next: 0,
            two_way,
        };
        resolver.decide(ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: "GuitarScore sound settings".to_owned(),
            detail: "a sound block could not be read; mine's block is kept".to_owned(),
            track: None,
        });
        return SoundMerge {
            state: None,
            conflicts: resolver.conflicts,
            unreadable: true,
        };
    };
    let mut resolver = Resolver {
        choices,
        conflicts: Vec::new(),
        next: 0,
        two_way,
    };
    let mut tracks = Vec::new();
    for (index, origin) in origins.iter().enumerate() {
        let three_way = origin.base.is_some() && origin.mine.is_some() && origin.theirs.is_some();
        let sound = if three_way {
            let base_sound = track_sound(&base_state, origin.base);
            let mine_sound = track_sound(&mine_state, origin.mine);
            let theirs_sound = track_sound(&theirs_state, origin.theirs);
            let name = merged_song
                .track(gscore_model::TrackIndex::new(index))
                .map_or_else(String::new, |track| track.name().to_owned());
            resolver.pick(&base_sound, &mine_sound, &theirs_sound, || ConflictInfo {
                kind: ConflictKind::SoundTrack,
                location: format!("Track {}: sound settings", index.saturating_add(1)),
                detail: format!("mine and theirs changed the sound of {name:?} differently"),
                track: Some(index),
            })
        } else if origin.mine.is_some() {
            track_sound(&mine_state, origin.mine)
        } else {
            track_sound(&theirs_state, origin.theirs)
        };
        tracks.push(TrackState {
            track: index,
            identity: TrackIdentity::of(merged_song, index),
            sound,
        });
    }

    let buses_without_master = |buses: &Buses| Buses {
        reverb: buses.reverb.clone(),
        compressor: buses.compressor.clone(),
        chorus: buses.chorus.clone(),
        master: None,
    };
    let base_buses = buses_without_master(&base_state.buses);
    let mine_buses = buses_without_master(&mine_state.buses);
    let theirs_buses = buses_without_master(&theirs_state.buses);
    let buses = resolver.pick(&base_buses, &mine_buses, &theirs_buses, || ConflictInfo {
        kind: ConflictKind::Buses,
        location: "Mixer buses".to_owned(),
        detail: "mine and theirs changed the reverb/compressor/chorus buses differently".to_owned(),
        track: None,
    });
    let master = resolver.pick(
        &base_state.buses.master,
        &mine_state.buses.master,
        &theirs_state.buses.master,
        || ConflictInfo {
            kind: ConflictKind::Master,
            location: "Master chain".to_owned(),
            detail: "mine and theirs changed the master effect chain differently".to_owned(),
            track: None,
        },
    );
    let merged_buses = Buses { master, ..buses };
    let views = resolver.pick(
        &base_state.views,
        &mine_state.views,
        &theirs_state.views,
        || ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: "Score views".to_owned(),
            detail: "mine and theirs changed the score views differently".to_owned(),
            track: None,
        },
    );
    let media = resolver.pick(
        &base_state.media,
        &mine_state.media,
        &theirs_state.media,
        || ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: "Linked media".to_owned(),
            detail: "mine and theirs changed the linked recording/video differently".to_owned(),
            track: None,
        },
    );
    let state = SongState::new(tracks, merged_buses, views, media);
    SoundMerge {
        state,
        conflicts: resolver.conflicts,
        unreadable: false,
    }
}

/// Merges the music and sound of `mine` and `theirs` against `base`, returning the model
/// merge, the sound merge and the finished song (with the merged sound block in its notes).
pub fn merge_all(
    base: &Song,
    mine: &Song,
    theirs: &Song,
    model_choices: &[Choice],
    sound_choices: &[Choice],
) -> (gscore_model::Merge, SoundMerge, Song) {
    let model = gscore_model::merge::merge(base, mine, theirs, model_choices);
    let sound = sound_merge(
        &model.song,
        base,
        mine,
        theirs,
        &model.track_origins,
        sound_choices,
    );
    let song = finish_song(&model.song, mine, &sound);
    (model, sound, song)
}

/// Merges the music and sound of two songs without their original version: every
/// difference is a conflict (see [`gscore_model::merge_two`]).
pub fn merge_all_two(
    mine: &Song,
    theirs: &Song,
    model_choices: &[Choice],
    sound_choices: &[Choice],
) -> (gscore_model::Merge, SoundMerge, Song) {
    let model = gscore_model::merge_two(mine, theirs, model_choices);
    let sound = sound_merge_with(
        true,
        &model.song,
        mine,
        mine,
        theirs,
        &model.track_origins,
        sound_choices,
    );
    let song = finish_song(&model.song, mine, &sound);
    (model, sound, song)
}

/// Returns `merged` with the merged sound block in its notes (or mine's unreadable block).
pub fn finish_song(merged: &Song, mine: &Song, result: &SoundMerge) -> Song {
    let plain: Vec<String> = merged
        .notes()
        .filter(|note| !is_state_line(note))
        .map(str::to_owned)
        .collect();
    if result.unreadable {
        let mut notes = plain;
        notes.extend(
            mine.notes()
                .filter(|note| is_state_line(note))
                .map(str::to_owned),
        );
        return merged.with_notes(notes);
    }
    let state = result.state.as_ref().filter(|state| !state.is_empty());
    let notes = encode(plain, state);
    merged.with_notes(notes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::settings::ReverbBus;
    use crate::state::{Buses, TrackSound, TrackState};
    use gscore_model::TrackOrigin;

    fn song_with(tracks: Vec<TrackState>, buses: Buses) -> Song {
        let base = Song::new_score().unwrap();
        let Some(state) = SongState::new(tracks, buses, Vec::new(), None) else {
            return base;
        };
        base.with_notes(encode(Vec::new(), Some(&state)))
    }

    fn track_sound(sound: TrackSound) -> TrackState {
        TrackState {
            track: 0,
            identity: None,
            sound,
        }
    }

    fn origin() -> Vec<TrackOrigin> {
        vec![TrackOrigin {
            base: Some(0),
            mine: Some(0),
            theirs: Some(0),
        }]
    }

    #[test]
    fn a_track_sound_is_one_unit_and_the_choice_decides_conflicts() {
        let base = song_with(vec![], Buses::default());
        let mine = song_with(
            vec![track_sound(TrackSound {
                comp_send: 40,
                ..TrackSound::default()
            })],
            Buses::default(),
        );
        let theirs = song_with(
            vec![track_sound(TrackSound {
                transpose: 2,
                ..TrackSound::default()
            })],
            Buses::default(),
        );
        let merged = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[]);
        assert_eq!(merged.conflicts.len(), 1);
        assert_eq!(merged.conflicts[0].kind, ConflictKind::SoundTrack);
        assert_eq!(merged.conflicts[0].track, Some(0));
        let sound = merged
            .state
            .as_ref()
            .unwrap()
            .track(0)
            .unwrap()
            .sound
            .clone();
        assert_eq!(sound.comp_send, 40, "mine kept by default");
        let chosen = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[Choice::Theirs]);
        let sound = chosen
            .state
            .as_ref()
            .unwrap()
            .track(0)
            .unwrap()
            .sound
            .clone();
        assert_eq!(sound.transpose, 2);
    }

    #[test]
    fn unchanged_sides_apply_the_other_side_and_buses_merge_as_one_unit() {
        let base = song_with(vec![], Buses::default());
        let mine = song_with(
            vec![track_sound(TrackSound {
                comp_send: 40,
                ..TrackSound::default()
            })],
            Buses::default(),
        );
        let merged = sound_merge(&mine, &base, &mine, &base, &origin(), &[]);
        assert!(merged.conflicts.is_empty());
        assert_eq!(
            merged
                .state
                .as_ref()
                .unwrap()
                .track(0)
                .unwrap()
                .sound
                .comp_send,
            40
        );

        let old = ReverbBus {
            level: 100,
            ..ReverbBus::default()
        };
        let mut newer = old.clone();
        newer.level = 110;
        let base_bus = song_with(vec![], Buses::default());
        let mine_bus = song_with(
            vec![],
            Buses {
                reverb: Some(old),
                ..Buses::default()
            },
        );
        let theirs_bus = song_with(
            vec![],
            Buses {
                reverb: Some(newer),
                ..Buses::default()
            },
        );
        let merged_bus = sound_merge(&mine_bus, &base_bus, &mine_bus, &theirs_bus, &[], &[]);
        assert_eq!(merged_bus.conflicts.len(), 1);
        assert_eq!(merged_bus.conflicts[0].kind, ConflictKind::Buses);
        assert_eq!(
            merged_bus
                .state
                .as_ref()
                .unwrap()
                .buses
                .reverb
                .as_ref()
                .unwrap()
                .level,
            100
        );
    }

    #[test]
    fn an_unreadable_sound_block_is_a_conflict_and_keeps_mines_notes() {
        let base = Song::new_score().unwrap();
        let mine = base.with_notes(vec!["::GS1:1/1:00000000:AAAA".to_owned()]);
        let theirs = base.clone();
        let merged = sound_merge(&base, &base, &mine, &theirs, &[], &[]);
        assert!(merged.unreadable);
        assert_eq!(merged.conflicts.len(), 1);
        assert_eq!(merged.conflicts[0].kind, ConflictKind::SoundBlock);
        let song = finish_song(&base, &mine, &merged);
        assert!(song.notes().any(|line| line.starts_with("::GS1:")));
    }
}
