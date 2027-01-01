//! Three-way merge of GuitarScore's own sound block: per track the track's sound in
//! blocks (the strings, each place of the effect chain, the chain's output level, and the
//! rest of the track's sound settings; the tone as one unit when a side has none of its
//! own or the string kinds differ), each mixer bus, each place of the master chain and its
//! output level, and the views/media payloads. Conflicts keep mine unless [`Choice::Theirs`] is
//! chosen for that conflict.

use crate::lines::LinesState;
use crate::midi::MidiState;
use gscore_model::{Choice, ConflictKind, MergeConflict, Song, TrackOrigin};

use gscore_model::FieldChange;
use gscore_model::diff::{split_tempo_switch, with_tempo_switch};

use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
use crate::describe::{Unit, block_label, block_summary, string_sound_changes, with_unit};
use crate::diff::{MixerBus, compare_block, compare_buses, compare_track_fields};
use crate::moved::merge_moved;
use crate::settings::PresetTone;
use crate::state::{
    Buses, SongState, TrackIdentity, TrackSound, TrackState, ViewState, ViewTrackState, encode,
    is_state_line, with_state_applied,
};

/// Where a conflict about one place of a track's or the master's effect chain says its
/// place: the location ends in "chain place N" (one-based).
const CHAIN_PLACE: &str = "chain place ";

/// The one-based chain place a sound conflict is about, if it is about one (its location
/// may name the block after the number).
pub fn chain_place(conflict: &MergeConflict) -> Option<usize> {
    if !matches!(
        conflict.kind,
        ConflictKind::SoundTrack | ConflictKind::Master
    ) {
        return None;
    }
    let (_, place) = conflict.location.rsplit_once(CHAIN_PLACE)?;
    let digits: String = place.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The mixer bus a conflict is about, if it is about one.
pub fn bus_of(conflict: &MergeConflict) -> Option<MixerBus> {
    let named = |bus: &MixerBus| bus.label() == conflict.location;
    let mut buses = MixerBus::ALL.into_iter();
    buses.find(|bus| conflict.kind == ConflictKind::Buses && named(bus))
}

/// Whether a sound conflict is about a track's settings outside its chain and strings.
pub fn is_settings(conflict: &MergeConflict) -> bool {
    conflict.kind == ConflictKind::SoundTrack && conflict.location.ends_with(": sound settings")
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
    let chains = (&base.chain, &mine.chain, &theirs.chain);
    let chain = merge_chain(resolver, chains, ConflictKind::SoundTrack, at, track);
    PresetTone {
        program,
        kind: mine.kind.clone(),
        sound,
        chain,
    }
}

/// Merges an effect chain: each place and the output level by themselves.
fn merge_chain(
    resolver: &mut Resolver<'_>,
    (base, mine, theirs): (&ChainSetting, &ChainSetting, &ChainSetting),
    kind: ConflictKind,
    at: &dyn Fn(&str) -> String,
    track: Option<usize>,
) -> ChainSetting {
    let mut chain = mine.clone();
    for (place, slot) in chain.blocks.iter_mut().enumerate() {
        let (Some(base_block), Some(mine_block), Some(theirs_block)) = (
            base.blocks.get(place),
            mine.blocks.get(place),
            theirs.blocks.get(place),
        ) else {
            continue;
        };
        *slot = resolver.pick(base_block, mine_block, theirs_block, || ConflictInfo {
            kind,
            location: at(&format!("{CHAIN_PLACE}{}", place.saturating_add(1))),
            detail: block_detail(mine_block, theirs_block),
            track,
        });
    }
    let output = |chain: &ChainSetting| with_unit(chain.output_db, Unit::Db);
    chain.output_db = resolver.pick(&base.output_db, &mine.output_db, &theirs.output_db, || {
        ConflictInfo {
            kind,
            location: at("output level"),
            detail: format!("mine: {}; theirs: {}", output(mine), output(theirs)),
            track,
        }
    });
    chain
}

/// Merges the mixer buses, each by itself, and the master chain place by place.
fn merge_buses(
    resolver: &mut Resolver<'_>,
    (base, mine, theirs): (&Buses, &Buses, &Buses),
) -> Buses {
    let differing = compare_buses(mine, theirs);
    let info = |bus: MixerBus| {
        let change = differing.iter().find(|change| change.bus == bus);
        ConflictInfo {
            kind: ConflictKind::Buses,
            location: bus.label().to_owned(),
            detail: values_detail(change.map_or(&[], |change| change.fields.as_slice())),
            track: None,
        }
    };
    let reverb = resolver.pick(&base.reverb, &mine.reverb, &theirs.reverb, || {
        info(MixerBus::Reverb)
    });
    let compressor = resolver.pick(
        &base.compressor,
        &mine.compressor,
        &theirs.compressor,
        || info(MixerBus::Compressor),
    );
    let chorus = resolver.pick(&base.chorus, &mine.chorus, &theirs.chorus, || {
        info(MixerBus::Chorus)
    });
    // A song without a master chain has an empty one.
    let chain = |buses: &Buses| buses.master.clone().unwrap_or_default();
    let merged = merge_chain(
        resolver,
        (&chain(base), &chain(mine), &chain(theirs)),
        ConflictKind::Master,
        &|what| format!("Master {what}"),
        None,
    );
    let same = [mine, theirs]
        .into_iter()
        .find(|side| chain(side) == merged);
    Buses {
        reverb,
        compressor,
        chorus,
        master: same.map_or(Some(merged), |side| side.master.clone()),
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
        let mut sound = if three_way {
            let base_sound = track_sound(&base_state, origin.base);
            let mine_sound = track_sound(&mine_state, origin.mine);
            let theirs_sound = track_sound(&theirs_state, origin.theirs);
            let mut sides = [
                (base, origin.base, base_sound),
                (mine, origin.mine, mine_sound),
                (theirs, origin.theirs, theirs_sound),
            ];
            // How far a track sounds from what is written is on the track too, where the
            // music's merge has decided it: no second question here.
            let transposed = |song: &Song, track: Option<usize>| {
                let track = song.track(gscore_model::TrackIndex::new(track?))?;
                Some(track.transposition())
            };
            let on_track = (sides.iter())
                .all(|(song, track, sound)| transposed(song, *track) == Some(sound.transpose));
            if on_track && let Some(merged) = transposed(merged_song, Some(index)) {
                for (_, _, sound) in &mut sides {
                    sound.transpose = merged;
                }
            }
            let [(_, _, base), (_, _, mine), (_, _, theirs)] = &sides;
            merge_track_sound(&mut resolver, index, (base, mine, theirs))
        } else if origin.mine.is_some() {
            track_sound(&mine_state, origin.mine)
        } else {
            track_sound(&theirs_state, origin.theirs)
        };
        // A track made a drum kit on one side is not transposed as the other side has it.
        let drums = merged_song
            .track(gscore_model::TrackIndex::new(index))
            .is_some_and(|track| track.is_percussion());
        if drums {
            sound.transpose = 0;
        }
        tracks.push(TrackState {
            track: index,
            identity: TrackIdentity::of(merged_song, index),
            sound,
        });
    }

    let merged_buses = merge_buses(
        &mut resolver,
        (&base_state.buses, &mine_state.buses, &theirs_state.buses),
    );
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
    // Each side in words, so the choice shows which recording or video it is about.
    if let Some(conflict) = resolver.conflicts.last_mut()
        && conflict.location == "Linked media"
    {
        let [mine, theirs] = [mine, theirs].map(|song| with_state_applied(song.clone()));
        let (mine, theirs) = gscore_model::linked_media_changes(&mine, &theirs);
        if !mine.is_empty() {
            conflict.values = Some((mine, theirs));
        }
    }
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
    let moved = |first| {
        let sides = (
            base_state.moved.as_slice(),
            mine_state.moved.as_slice(),
            theirs_state.moved.as_slice(),
        );
        merge_moved(merged_song, origins, sides, two_way, first)
    };
    // Both sides' moved marks are kept; the same mark at two places is a question.
    let (mine_first, theirs_first) = (moved(Choice::Mine), moved(Choice::Theirs));
    let moved = if mine_first == theirs_first {
        mine_first
    } else {
        let [mine, theirs] = [mine, theirs].map(|song| with_state_applied(song.clone()));
        let (mine, theirs) = gscore_model::diff::moved_marks_text(&mine, &theirs);
        let choice = resolver.decide(ConflictInfo {
            kind: ConflictKind::SoundBlock,
            location: "Marks moved by hand".to_owned(),
            detail: "mine and theirs moved marks to different places".to_owned(),
            track: None,
        });
        if let Some(conflict) = resolver.conflicts.last_mut() {
            conflict.values = Some((mine.replace("; ", "\n"), theirs.replace("; ", "\n")));
        }
        match choice {
            Choice::Mine => mine_first,
            Choice::Theirs => theirs_first,
        }
    };
    let lines_of = |state: &SongState, song: &Song, side: fn(&TrackOrigin) -> Option<usize>| {
        let merged = |track| origins.iter().position(|own| side(own) == Some(track));
        let lines = state.lines.as_ref();
        lines.map(|lines| lines.on_tracks_of(song, merged_song, merged))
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
    // The points are merged with their bars, as the sound changes are.
    let state = SongState::with_midi(state, MidiState::of_song(merged_song));
    // So are the highlights, which belong to the beats and notes.
    let highlights = crate::highlights::HighlightState::of_song(merged_song);
    let state = SongState::with_highlights(state, highlights);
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

    /// A change of one thing the sound block keeps. Changes with the same `asked` belong
    /// to one question.
    struct Change {
        name: &'static str,
        asked: &'static str,
        make: fn(&mut SongState),
    }

    fn sound(state: &mut SongState) -> &mut TrackSound {
        &mut state.tracks[0].sound
    }

    fn tone(state: &mut SongState) -> &mut PresetTone {
        sound(state).tone.as_mut().unwrap()
    }

    fn changes() -> Vec<Change> {
        const SETTINGS: &str = "Track 1: sound settings";
        // Kept on the track too, so asked with the music.
        const TRANSPOSE: &str = "Track 1: transpose";
        let change = |name, asked, make| Change { name, asked, make };
        vec![
            change("engine", SETTINGS, |s| {
                sound(s).engine = Some(crate::state::SoundEngine::SoundFont);
            }),
            change("compressor send", SETTINGS, |s| sound(s).comp_send = 40),
            change("transpose", TRANSPOSE, |s| sound(s).transpose = -12),
            change("input trim", SETTINGS, |s| sound(s).trim_db = Some(-4.0)),
            change("drum kit", SETTINGS, |s| {
                sound(s).drum_kit = Some("MuldjordKit".to_owned());
            }),
            change("drum feel", SETTINGS, |s| sound(s).humanize.timing = 9),
            change("drum room", SETTINGS, |s| {
                sound(s).drum_room = Some(BlockSetting::of(BlockChoice::Reverb));
            }),
            change("drum room send", SETTINGS, |s| sound(s).drum_room_send = 33),
            change("a drum part's level", SETTINGS, |s| {
                sound(s).drum_parts = parts(r#"{"part":"kick","level":90}"#);
            }),
            change("a drum part's pan", SETTINGS, |s| {
                sound(s).drum_parts = parts(r#"{"part":"toms","pan":20}"#);
            }),
            change("a drum part's room", SETTINGS, |s| {
                sound(s).drum_parts = parts(r#"{"part":"snare","room":34}"#);
            }),
            change("a muted drum part", SETTINGS, |s| {
                sound(s).drum_parts = parts(r#"{"part":"cymbals","muted":true}"#);
            }),
            change("a drum part's effects", SETTINGS, |s| {
                let mut kit = parts(r#"{"part":"kick"}"#);
                kit[0].chain.blocks[0] = BlockSetting::of(BlockChoice::Compressor);
                sound(s).drum_parts = kit;
            }),
            change("strings", "Track 1: strings", |s| {
                tone(s).sound.sustain = 3.5
            }),
            change("a knob", "Track 1: chain place 1", |s| {
                tone(s).chain.blocks[0].drive = 0.9;
            }),
            change("an added block", "Track 1: chain place 3", |s| {
                tone(s).chain.blocks[2] = BlockSetting::of(BlockChoice::Delay);
            }),
            change("output level", "Track 1: output level", |s| {
                tone(s).chain.output_db = -6.0;
            }),
            change("reverb bus", "Reverb bus", |s| {
                s.buses.reverb = Some(ReverbBus {
                    level: 50,
                    ..ReverbBus::default()
                });
            }),
            change("compressor bus", "Compressor bus", |s| {
                let bus = crate::settings::CompressorBus::default();
                s.buses.compressor = Some(crate::settings::CompressorBus { level: 51, ..bus });
            }),
            change("chorus bus", "Chorus bus", |s| {
                let bus = crate::settings::ChorusBus::default();
                s.buses.chorus = Some(crate::settings::ChorusBus { muted: true, ..bus });
            }),
            change("a reverb bus's knob", "Reverb bus", |s| {
                let mut bus = s.buses.reverb.take().unwrap_or_default();
                bus.block.decay = 2.5;
                s.buses.reverb = Some(bus);
            }),
            change("a master effect", "Master chain place 1", |s| {
                let mut chain = s.buses.master.take().unwrap_or_default();
                chain.blocks[0] = BlockSetting::of(BlockChoice::Compressor);
                s.buses.master = Some(chain);
            }),
            change("another master effect", "Master chain place 4", |s| {
                let mut chain = s.buses.master.take().unwrap_or_default();
                chain.blocks[3] = BlockSetting::of(BlockChoice::Eq);
                s.buses.master = Some(chain);
            }),
            change("master output", "Master output level", |s| {
                let mut chain = s.buses.master.take().unwrap_or_default();
                chain.output_db = -3.0;
                s.buses.master = Some(chain);
            }),
            change("linked recording", "Linked media", |s| {
                s.media = Some(r#"{"source":"take.ogg","volume":0.5}"#.to_owned());
            }),
        ]
    }

    fn parts(part: &str) -> Vec<crate::state::DrumPartSound> {
        vec![serde_json::from_str(part).unwrap()]
    }

    /// A song of one guitar with an amp, after `made`.
    fn sounding(made: &[&Change]) -> Song {
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
        let mut chain = ChainSetting::default();
        chain.blocks[0] = BlockSetting::of(BlockChoice::Amp);
        let own = PresetTone {
            program: 27,
            kind: "steel".to_owned(),
            sound: StringSound::from(default_string_model(StringKind::Steel)),
            chain,
        };
        let mut entry = track_sound(TrackSound {
            tone: Some(own),
            ..TrackSound::default()
        });
        entry.identity = TrackIdentity::of(&song, 0);
        let mut state = SongState::new(vec![entry], Buses::default(), Vec::new(), None).unwrap();
        for change in made {
            (change.make)(&mut state);
        }
        with_state_applied(song.with_notes(encode(Vec::new(), Some(&state))))
    }

    fn kept(song: &Song) -> SongState {
        SongState::of_song(song).unwrap().unwrap()
    }

    #[test]
    fn every_sound_setting_is_shown_asked_about_and_taken_whole_from_either_side() {
        let mut wrong = Vec::new();
        let plain = sounding(&[]);
        for change in changes() {
            let changed = sounding(&[&change]);
            let name = change.name;
            let shown = crate::sound_diff(
                &plain,
                &changed,
                &[gscore_model::TrackPairing {
                    old: Some(0),
                    new: Some(0),
                }],
            );
            if shown == crate::SoundDiff::default()
                && gscore_model::diff(&plain, &changed).is_empty()
            {
                wrong.push(format!("{name}: the diff does not show it"));
            }
            for (mine, theirs) in [(&plain, &changed), (&changed, &plain)] {
                for (choice, side) in [(Choice::Mine, mine), (Choice::Theirs, theirs)] {
                    let choices = MergeChoices {
                        score: &[choice; 9],
                        sound: &[choice; 9],
                    };
                    let merged = merge_all_two(mine, theirs, choices);
                    let asked: Vec<&str> = (merged.score.conflicts.iter())
                        .chain(&merged.sound.conflicts)
                        .map(|conflict| conflict.location.as_str())
                        .collect();
                    if asked != [change.asked] {
                        wrong.push(format!("{name}: asked {asked:?}"));
                    }
                    if kept(&merged.song) != kept(side) {
                        wrong.push(format!("{name}: {choice:?} is not that side's sound"));
                    }
                }
                // With the original there is one answer.
                let merged = merge_all(&plain, mine, theirs, MergeChoices::default());
                if !merged.sound.conflicts.is_empty() || kept(&merged.song) != kept(&changed) {
                    wrong.push(format!("{name}: not merged by itself"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn two_peoples_changes_of_different_sound_settings_are_both_kept() {
        let mut wrong = Vec::new();
        let plain = sounding(&[]);
        let all = changes();
        for mine in &all {
            for theirs in &all {
                if mine.name == theirs.name {
                    continue;
                }
                let case = format!("mine {}, theirs {}", mine.name, theirs.name);
                let sides = (sounding(&[mine]), sounding(&[theirs]));
                let merged = merge_all(&plain, &sides.0, &sides.1, MergeChoices::default());
                let asked = merged.score.conflicts.len() + merged.sound.conflicts.len();
                if mine.asked == theirs.asked {
                    if asked != 1 {
                        wrong.push(format!("{case}: {asked} questions about one thing"));
                    }
                } else if asked != 0 || kept(&merged.song) != kept(&sounding(&[mine, theirs])) {
                    wrong.push(format!("{case}: not both kept, {asked} questions"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        let other = with_media(Some(
            r#"{"source":"live.ogg","volume":1.0,"colors":{"audio":255}}"#,
        ));
        let asked = merge_all_two(&linked, &other, MergeChoices::default())
            .sound
            .conflicts;
        assert_eq!(asked.len(), 1, "{asked:?}");
        let (mine, theirs) = asked[0].values.clone().unwrap();
        assert!(
            mine.contains("take.ogg") && theirs.contains("live.ogg"),
            "{mine} | {theirs}"
        );
        assert!(!mine.contains("volume"), "only what differs: {mine}");
        assert!(theirs.contains("audio color: #0000ff"), "{theirs}");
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

    /// One side transposed the track, the other made it a drum kit, which has no
    /// transposition: none is written that a save would drop.
    #[test]
    fn a_track_made_a_drum_kit_is_not_transposed() {
        let base = Song::new_score().unwrap();
        let at = gscore_model::TrackIndex::new(0);
        let (mut kit, mut higher) = (base.clone(), base.clone());
        let _ = kit.set_track_drums(at, true).unwrap();
        let _ = higher.transpose_track_to(at, 2).unwrap();
        for (mine, theirs) in [(&kit, &higher), (&higher, &kit)] {
            let merged = merge_all(&base, mine, theirs, MergeChoices::default());
            let track = merged.song.track(at).unwrap();
            assert!(track.is_percussion());
            assert_eq!(track.transposition(), 0);
            let state = merged.sound.state.as_ref();
            let sound = state.and_then(|state| state.track(0));
            assert_eq!(sound.map_or(0, |track| track.sound.transpose), 0);
        }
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
    fn unchanged_sides_apply_the_other_side_and_a_bus_is_one_question() {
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
        let conflict = &merged_bus.conflicts[0];
        assert_eq!(bus_of(conflict), Some(MixerBus::Reverb));
        assert_eq!(conflict.detail, "mine: level 100; theirs: level 110");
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
