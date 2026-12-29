//! Three-way merge of GuitarScore's own sound block: per track the track's sound in
//! blocks (the strings, each place of the effect chain, the chain's output level, and the
//! rest of the track's sound settings; the tone as one unit when a side has none of its
//! own or the string kinds differ), the mixer buses as one unit, the master chain as one
//! unit, and the views/media payloads. Conflicts keep mine unless [`Choice::Theirs`] is
//! chosen for that conflict.

use crate::lines::LinesState;
use gscore_model::{Choice, ConflictKind, MergeConflict, Song, TrackOrigin};

use gscore_model::FieldChange;
use gscore_model::diff::{split_tempo_switch, with_tempo_switch};

use crate::chain_settings::{BlockChoice, BlockSetting};
use crate::describe::{Unit, block_label, block_summary, string_sound_changes, with_unit};
use crate::diff::{compare_block, compare_track_fields};
use crate::moved::merge_moved;
use crate::settings::PresetTone;
use crate::state::{
    Buses, SongState, TrackIdentity, TrackSound, TrackState, ViewState, ViewTrackState, encode,
    is_state_line, with_state_applied,
};

/// Where a conflict about one place of a track's effect chain says its place: the
/// location ends in "chain place N" (one-based).
const CHAIN_PLACE: &str = "chain place ";

/// The one-based chain place a sound conflict is about, if it is about one (its location
/// may name the block after the number).
pub fn chain_place(conflict: &MergeConflict) -> Option<usize> {
    if conflict.kind != ConflictKind::SoundTrack {
        return None;
    }
    let (_, place) = conflict.location.rsplit_once(CHAIN_PLACE)?;
    let digits: String = place.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Whether a sound conflict is about a track's strings.
pub fn is_strings(conflict: &MergeConflict) -> bool {
    conflict.kind == ConflictKind::SoundTrack && conflict.location.ends_with(": strings")
}

/// "mine: …; theirs: …" from the fields that differ, mine's value before and theirs'
/// after (the form the merge view shows as two values).
fn values_detail(changes: &[FieldChange]) -> String {
    let side = |mine: bool| {
        changes
            .iter()
            .map(|change| {
                let value = if mine { &change.before } else { &change.after };
                format!("{} {value}", change.what)
            })
            .collect::<Vec<_>>()
            .join(", ")
            .replace("; ", ", ")
    };
    format!("mine: {}; theirs: {}", side(true), side(false))
}

/// A block's name, or that the place is empty.
fn block_name(block: &BlockSetting) -> String {
    if block.choice == BlockChoice::Empty {
        "empty".to_owned()
    } else {
        block_label(block)
    }
}

/// The detail of a conflict about one chain place: the blocks, then what differs.
fn block_detail(mine: &BlockSetting, theirs: &BlockSetting) -> String {
    match compare_block(None, mine, theirs) {
        Some(change) if mine.choice == theirs.choice && !change.changes.is_empty() => {
            let name = block_name(mine);
            let side = |mine: bool| {
                let values = change
                    .changes
                    .iter()
                    .map(|field| {
                        let value = if mine { &field.before } else { &field.after };
                        format!("{} {value}", field.what)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
                    .replace("; ", ", ");
                format!("{name}: {values}")
            };
            format!("mine: {}; theirs: {}", side(true), side(false))
        }
        _ => format!(
            "mine: {}; theirs: {}",
            summary(mine).replace("; ", ", "),
            summary(theirs).replace("; ", ", ")
        ),
    }
}

fn summary(block: &BlockSetting) -> String {
    if block.choice == BlockChoice::Empty {
        "empty".to_owned()
    } else {
        block_summary(block)
    }
}

/// Merges one track's sound present on all three sides, block by block.
fn merge_track_sound(
    resolver: &mut Resolver<'_>,
    index: usize,
    (base, mine, theirs): (&TrackSound, &TrackSound, &TrackSound),
) -> TrackSound {
    let number = index.saturating_add(1);
    let at = |what: &str| format!("Track {number}: {what}");
    let track = Some(index);
    // Everything but the tone, as one unit.
    let rest = |sound: &TrackSound| TrackSound {
        tone: None,
        ..sound.clone()
    };
    let (base_rest, mine_rest, theirs_rest) = (rest(base), rest(mine), rest(theirs));
    let mut merged = resolver.pick(&base_rest, &mine_rest, &theirs_rest, || ConflictInfo {
        kind: ConflictKind::SoundTrack,
        location: at("sound settings"),
        detail: values_detail(&compare_track_fields(&mine_rest, &theirs_rest)),
        track,
    });
    // The tone in blocks when every side has one of the same kind.
    let tones = (base.tone.as_ref(), mine.tone.as_ref(), theirs.tone.as_ref());
    merged.tone = match tones {
        (Some(base_tone), Some(mine_tone), Some(theirs_tone))
            if base_tone.kind == mine_tone.kind && mine_tone.kind == theirs_tone.kind =>
        {
            Some(merge_tone(
                resolver,
                (base_tone, mine_tone, theirs_tone),
                &at,
                track,
            ))
        }
        _ => resolver.pick(&base.tone, &mine.tone, &theirs.tone, || ConflictInfo {
            kind: ConflictKind::SoundTrack,
            location: at("tone"),
            detail: format!(
                "mine: {}; theirs: {}",
                tone_name(mine.tone.as_ref()),
                tone_name(theirs.tone.as_ref())
            ),
            track,
        }),
    };
    merged
}

fn tone_name(tone: Option<&PresetTone>) -> String {
    tone.map_or_else(
        || "the built-in tone".to_owned(),
        |tone| format!("own {} tone", tone.kind),
    )
}

/// Merges a tone: the strings (with the preset program), each chain place and the output
/// level each by themselves.
fn merge_tone(
    resolver: &mut Resolver<'_>,
    (base, mine, theirs): (&PresetTone, &PresetTone, &PresetTone),
    at: &dyn Fn(&str) -> String,
    track: Option<usize>,
) -> PresetTone {
    let strings = |tone: &PresetTone| (tone.program, tone.sound);
    let (program, sound) = resolver.pick(&strings(base), &strings(mine), &strings(theirs), || {
        let mut changes = Vec::new();
        if mine.program != theirs.program {
            changes.push(FieldChange {
                what: "program",
                before: mine.program.to_string(),
                after: theirs.program.to_string(),
            });
        }
        changes.extend(string_sound_changes(&mine.sound, &theirs.sound));
        ConflictInfo {
            kind: ConflictKind::SoundTrack,
            location: at("strings"),
            detail: values_detail(&changes),
            track,
        }
    });
    let mut chain = mine.chain.clone();
    for (place, slot) in chain.blocks.iter_mut().enumerate() {
        let (Some(base_block), Some(mine_block), Some(theirs_block)) = (
            base.chain.blocks.get(place),
            mine.chain.blocks.get(place),
            theirs.chain.blocks.get(place),
        ) else {
            continue;
        };
        *slot = resolver.pick(base_block, mine_block, theirs_block, || ConflictInfo {
            kind: ConflictKind::SoundTrack,
            location: at(&format!("{CHAIN_PLACE}{}", place.saturating_add(1))),
            detail: block_detail(mine_block, theirs_block),
            track,
        });
    }
    chain.output_db = resolver.pick(
        &base.chain.output_db,
        &mine.chain.output_db,
        &theirs.chain.output_db,
        || ConflictInfo {
            kind: ConflictKind::SoundTrack,
            location: at("output level"),
            detail: format!(
                "mine: {}; theirs: {}",
                with_unit(mine.chain.output_db, Unit::Db),
                with_unit(theirs.chain.output_db, Unit::Db)
            ),
            track,
        },
    );
    PresetTone {
        program,
        kind: mine.kind.clone(),
        sound,
        chain,
    }
}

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
            sides: None,
            values: None,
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

/// One side's `views` with their tracks where the merged song has them (`side` says which
/// track of the side each came from); a track the merge left out goes.
fn merged_views(
    mut views: Vec<ViewState>,
    merged: &Song,
    origins: &[TrackOrigin],
    side: fn(&TrackOrigin) -> Option<usize>,
) -> Vec<ViewState> {
    for view in &mut views {
        view.tracks = std::mem::take(&mut view.tracks)
            .into_iter()
            .filter_map(|entry| {
                let track = origins
                    .iter()
                    .position(|origin| side(origin) == Some(entry.track))?;
                Some(ViewTrackState {
                    track,
                    identity: TrackIdentity::of(merged, track),
                    ..entry
                })
            })
            .collect();
    }
    views.retain(|view| !view.tracks.is_empty());
    views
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
            merge_track_sound(
                &mut resolver,
                index,
                (&base_sound, &mine_sound, &theirs_sound),
            )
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
    // By the merged song's tracks: a track one side added above moves its numbers, which is
    // no change to the view.
    let views_of = |state: &SongState, song: &Song, side: fn(&TrackOrigin) -> Option<usize>| {
        merged_views(state.views_in(song), merged_song, origins, side)
    };
    let views = resolver.pick(
        &views_of(&base_state, base, |origin| origin.base),
        &views_of(&mine_state, mine, |origin| origin.mine),
        &views_of(&theirs_state, theirs, |origin| origin.theirs),
        || ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: "Score views".to_owned(),
            detail: "mine and theirs changed the score views differently".to_owned(),
            track: None,
        },
    );
    // The tempo's switch is kept with the linked media and is a choice of its own.
    let split = |state: &SongState| split_tempo_switch(state.media.as_deref());
    let (base_media, base_off) = split(&base_state);
    let (mine_media, mine_off) = split(&mine_state);
    let (theirs_media, theirs_off) = split(&theirs_state);
    let media = resolver.pick(&base_media, &mine_media, &theirs_media, || ConflictInfo {
        kind: ConflictKind::SoundBlock,
        location: "Linked media".to_owned(),
        detail: "mine and theirs changed the linked recording/video differently".to_owned(),
        track: None,
    });
    let tempo_off = resolver.pick(&base_off, &mine_off, &theirs_off, || ConflictInfo {
        kind: ConflictKind::SoundBlock,
        location: "Tempo changes on or off".to_owned(),
        detail: "the tempo changes are switched off in one of mine and theirs".to_owned(),
        track: None,
    });
    // A side's own text is kept when it says the same.
    let media = [&mine_state.media, &theirs_state.media]
        .into_iter()
        .find(|side| split_tempo_switch(side.as_deref()) == (media.clone(), tempo_off))
        .cloned()
        .unwrap_or_else(|| with_tempo_switch(media.as_deref(), tempo_off));
    let moved = merge_moved(
        merged_song,
        origins,
        (&base_state.moved, &mine_state.moved, &theirs_state.moved),
        two_way,
    );
    let lines_of = |state: &SongState, song: &Song, side: fn(&TrackOrigin) -> Option<usize>| {
        let merged = |track| origins.iter().position(|own| side(own) == Some(track));
        let lines = state.lines.as_ref();
        lines.map(|lines| lines.on_tracks_of(song, merged))
    };
    let sides = [
        lines_of(&base_state, base, |origin| origin.base),
        lines_of(&mine_state, mine, |origin| origin.mine),
        lines_of(&theirs_state, theirs, |origin| origin.theirs),
    ];
    let sides = sides.each_ref().map(Option::as_ref);
    let lines = LinesState::merged(sides, |place, [base, mine, theirs]| {
        resolver.pick(&base, &mine, &theirs, || ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: place.to_owned(),
            detail: "mine and theirs changed how the lines are arranged differently".to_owned(),
            track: None,
        })
    });
    let state = SongState::with_moved(SongState::new(tracks, merged_buses, views, media), moved);
    let state = SongState::with_lines(state, lines);
    SoundMerge {
        state,
        conflicts: resolver.conflicts,
        unreadable: false,
    }
}

/// The sides taken for the conflicts, in the order the last merge listed them (none: mine).
#[derive(Debug, Clone, Copy, Default)]
pub struct MergeChoices<'a> {
    /// For the music's conflicts ([`gscore_model::Merge::conflicts`]).
    pub score: &'a [Choice],
    /// For the sound's conflicts ([`SoundMerge::conflicts`]).
    pub sound: &'a [Choice],
}

/// What merging the music and sound of two songs gives.
#[derive(Debug, Clone)]
pub struct MergedSong {
    /// The music's merge. Its song has no merged sound yet: use [`Self::song`].
    pub score: gscore_model::Merge,
    pub sound: SoundMerge,
    /// The finished song, with the merged sound block in its notes.
    pub song: Song,
}

/// Merges the music and sound of `mine` and `theirs` against `base`.
pub fn merge_all(base: &Song, mine: &Song, theirs: &Song, choices: MergeChoices<'_>) -> MergedSong {
    let score = gscore_model::merge::merge(base, mine, theirs, choices.score);
    let sound = sound_merge(
        &score.song,
        base,
        mine,
        theirs,
        &score.track_origins,
        choices.sound,
    );
    let song = finish_song(&score.song, mine, &sound);
    MergedSong { score, sound, song }
}

/// Merges the music and sound of two songs without their original version: every
/// difference is a conflict (see [`gscore_model::merge_two`]).
pub fn merge_all_two(mine: &Song, theirs: &Song, choices: MergeChoices<'_>) -> MergedSong {
    let score = gscore_model::merge_two(mine, theirs, choices.score);
    let sound = sound_merge_with(
        true,
        &score.song,
        mine,
        mine,
        theirs,
        &score.track_origins,
        choices.sound,
    );
    let song = finish_song(&score.song, mine, &sound);
    MergedSong { score, sound, song }
}

/// Returns `merged` with the merged sound block in its notes (or mine's unreadable block),
/// and applied, so it plays as merged.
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
        return with_state_applied(merged.with_notes(notes));
    }
    let state = result.state.as_ref().filter(|state| !state.is_empty());
    let notes = encode(plain, state);
    with_state_applied(merged.with_notes(notes))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
    use crate::settings::{PresetTone, ReverbBus, StringSound, default_string_model};
    use crate::state::{Buses, TrackSound, TrackState};
    use gscore_model::TrackOrigin;
    use gscore_play::StringKind;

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
    fn the_tempo_switch_merges_beside_linked_media() {
        let with_media = |media: Option<&str>| {
            let base = Song::new_score().unwrap();
            let media = media.map(str::to_owned);
            match SongState::new(Vec::new(), Buses::default(), Vec::new(), media) {
                Some(state) => base.with_notes(encode(Vec::new(), Some(&state))),
                None => base,
            }
        };
        let base = with_media(None);
        let off = with_media(Some(
            r#"{"rows":true,"enabled":true,"volume":1.0,"tempo_off":true,"points":[]}"#,
        ));
        let linked = with_media(Some(r#"{"source":"take.ogg","volume":1.0}"#));
        for (mine, theirs) in [(&off, &linked), (&linked, &off)] {
            let merged = sound_merge(&base, &base, mine, theirs, &origin(), &[]);
            assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
            let media = merged.state.unwrap().media.unwrap();
            assert!(media.contains("take.ogg"), "{media}");
            assert!(split_tempo_switch(Some(&media)).1);
        }
    }

    #[test]
    fn the_track_settings_beside_the_tone_are_one_unit_and_the_choice_decides() {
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
    fn score_and_sound_choices_decide_only_their_own_conflicts() {
        let side = |tempo, comp_send| {
            let sound = TrackSound {
                comp_send,
                ..TrackSound::default()
            };
            let mut song = song_with(vec![track_sound(sound)], Buses::default());
            let _ = song.set_tempo(tempo).unwrap();
            song
        };
        let (base, mine, theirs) = (side(120, 10), side(137, 40), side(151, 70));
        let (m, t) = ([Choice::Mine], [Choice::Theirs]);
        for (score, sound, tempo, send) in [(&m, &t, 137, 70), (&t, &m, 151, 40)] {
            let choices = MergeChoices { score, sound };
            for merged in [
                merge_all(&base, &mine, &theirs, choices),
                merge_all_two(&mine, &theirs, choices),
            ] {
                assert_eq!(merged.score.conflicts.len(), 1);
                assert_eq!(merged.sound.conflicts.len(), 1);
                assert_eq!(merged.song.tempo(), tempo);
                let state = merged.sound.state.as_ref().unwrap();
                assert_eq!(state.track(0).unwrap().sound.comp_send, send);
            }
        }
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

    fn toned(sustain: f32, blocks: [(usize, BlockChoice, f32); 2]) -> TrackSound {
        let mut sound = StringSound::from(default_string_model(StringKind::Steel));
        sound.sustain = sustain;
        let mut chain = ChainSetting::default();
        for (place, choice, mix) in blocks {
            let mut block = BlockSetting::of(choice);
            block.mix = mix;
            chain.blocks[place] = block;
        }
        TrackSound {
            tone: Some(PresetTone {
                program: 27,
                kind: "steel".to_owned(),
                sound,
                chain,
            }),
            ..TrackSound::default()
        }
    }

    fn merged_tone(merged: &SoundMerge) -> PresetTone {
        merged
            .state
            .as_ref()
            .unwrap()
            .track(0)
            .unwrap()
            .sound
            .tone
            .clone()
            .unwrap()
    }

    #[test]
    fn a_tone_merges_block_by_block() {
        let song = |sound: TrackSound| song_with(vec![track_sound(sound)], Buses::default());
        let base = song(toned(
            8.0,
            [(1, BlockChoice::Delay, 0.2), (3, BlockChoice::Reverb, 0.2)],
        ));
        // Mine turns the delay and the strings; theirs the reverb: no conflict.
        let mine = song(toned(
            9.0,
            [(1, BlockChoice::Delay, 0.4), (3, BlockChoice::Reverb, 0.2)],
        ));
        let theirs = song(toned(
            8.0,
            [(1, BlockChoice::Delay, 0.2), (3, BlockChoice::Reverb, 0.6)],
        ));
        let merged = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[]);
        assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
        let tone = merged_tone(&merged);
        assert_eq!(tone.sound.sustain, 9.0);
        assert_eq!(tone.chain.blocks[1].mix, 0.4);
        assert_eq!(tone.chain.blocks[3].mix, 0.6);

        // Both turn the delay: that place is the one conflict, named by its place.
        let theirs = song(toned(
            8.0,
            [(1, BlockChoice::Delay, 0.7), (3, BlockChoice::Reverb, 0.6)],
        ));
        let merged = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[]);
        assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
        let conflict = &merged.conflicts[0];
        assert_eq!(chain_place(conflict), Some(2));
        assert!(
            conflict.detail.starts_with("mine: Delay"),
            "{}",
            conflict.detail
        );
        assert!(
            conflict.detail.contains("; theirs: Delay"),
            "{}",
            conflict.detail
        );
        assert_eq!(merged_tone(&merged).chain.blocks[1].mix, 0.4);
        assert_eq!(merged_tone(&merged).chain.blocks[3].mix, 0.6);
        let chosen = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[Choice::Theirs]);
        let tone = merged_tone(&chosen);
        assert_eq!(tone.chain.blocks[1].mix, 0.7);
        assert_eq!(tone.sound.sustain, 9.0, "the strings stay mine's change");

        // Both change the strings: one conflict about the strings.
        let theirs = song(toned(
            10.0,
            [(1, BlockChoice::Delay, 0.2), (3, BlockChoice::Reverb, 0.2)],
        ));
        let merged = sound_merge(&mine, &base, &mine, &theirs, &origin(), &[]);
        assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
        assert!(is_strings(&merged.conflicts[0]));
    }
}
