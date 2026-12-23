//! Cursor positions skip grace beats. Clipboard ranges include them with
//! their main beat, but only main beats count towards the overwrite length.

use gscore_model::{BeatIndex, BeatPosition, Song};

use super::clipboard::BeatGroup;
use crate::command::Command;

pub(super) fn start(song: &Song, at: BeatPosition) -> BeatIndex {
    let mut first = at.beat;
    for index in (0..at.beat.get()).rev() {
        let beat = BeatIndex::new(index);
        if !song
            .beat(BeatPosition { beat, ..at })
            .is_some_and(|b| b.is_grace())
        {
            break;
        }
        first = beat;
    }
    first
}

pub(super) fn with_graces(
    song: &Song,
    at: BeatPosition,
) -> impl DoubleEndedIterator<Item = BeatPosition> {
    (start(song, at).get()..=at.beat.get()).map(move |index| BeatPosition {
        beat: BeatIndex::new(index),
        ..at
    })
}

/// Cut from right to left so deleting an ornament keeps earlier indices valid.
pub(super) fn cut(song: &Song, at: BeatPosition) -> impl Iterator<Item = Command> {
    with_graces(song, at).rev().map(move |pos| {
        if pos == at {
            Command::SetBeatRest { at }
        } else {
            Command::DeleteBeat { at: pos }
        }
    })
}

pub(super) fn overwrite_end(song: &Song, at: BeatPosition, group: &BeatGroup) -> usize {
    let count = group
        .music
        .iter()
        .flat_map(|music| music.beats.iter())
        .filter(|beat| !beat.is_grace())
        .count();
    song.staff(at.track, at.staff)
        .and_then(|staff| staff.measure(at.measure))
        .and_then(|measure| measure.voice(at.voice))
        .and_then(|voice| {
            voice
                .beats()
                .skip(at.beat.get())
                .filter(|beat| !beat.is_grace())
                .nth(count.saturating_sub(1))
        })
        // replace_beats clips to the length of the voice.
        .map_or(usize::MAX, |beat| beat.index().get())
}
