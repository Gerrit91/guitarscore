//! The colors behind beats and notes in the song's block: Guitar Pro has nothing like them.

use std::collections::BTreeMap;

use gscore_model::{
    BeatEffect, BeatIndex, BeatPosition, Highlight, MeasureIndex, NoteEffect, Song, StaffIndex,
    StringNumber, TrackIndex, VoiceIndex,
};
use serde::{Deserialize, Serialize};

use crate::moved::{is_zero, same_bars, staves};
use crate::state::{TrackIdentity, match_tracks};

/// One staff's highlights in the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HighlightState {
    /// The track in the song.
    pub track: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrackIdentity>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub staff: usize,
    /// The checksum of every bar, eight hex digits each: another program may put bars in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bars: String,
    pub places: Vec<HighlightPlace>,
}

/// Beats of one voice of a bar in one color, or their notes on one string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HighlightPlace {
    /// Everything counted from 0.
    pub bar: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub voice: usize,
    /// The string of single notes; without it whole beats are meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string: Option<u8>,
    pub color: String,
    /// The beats.
    pub beats: Vec<usize>,
}

/// The bar, the voice, the string of single notes, and the color's name.
type Key = (usize, usize, Option<u8>, &'static str);

/// Every highlight of a staff, where it is and its string if it is a note's.
fn found(
    song: &Song,
    track: TrackIndex,
    staff: StaffIndex,
) -> Vec<(BeatPosition, Option<StringNumber>, Highlight)> {
    let mut found = Vec::new();
    let Some(view) = song.staff(track, staff) else {
        return found;
    };
    for bar in view.measures() {
        for voice in bar.voices() {
            for beat in voice.beats() {
                let at = BeatPosition {
                    track,
                    staff,
                    measure: bar.index(),
                    voice: voice.index(),
                    beat: beat.index(),
                };
                found.extend(beat.highlight().map(|color| (at, None, color)));
                found.extend(beat.notes().filter_map(|note| {
                    let color = note.highlight()?;
                    Some((at, Some(note.string().ok()?), color))
                }));
            }
        }
    }
    found
}

impl HighlightState {
    /// As [`Self::of_song`], without the bars' checksums, for a share link: nobody changes the
    /// song on the way.
    pub fn for_link(song: &Song) -> Vec<HighlightState> {
        let mut states = Self::of_song(song);
        for state in &mut states {
            state.bars.clear();
        }
        states
    }

    /// The highlights of `song`, for the staves that have any.
    pub fn of_song(song: &Song) -> Vec<HighlightState> {
        let mut states = Vec::new();
        for track in 0..song.track_count() {
            let at = TrackIndex::new(track);
            for staff in staves(song, at) {
                let index = StaffIndex::new(staff);
                let mut places: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
                for (beat, string, color) in found(song, at, index) {
                    let string = string.map(StringNumber::get);
                    let key = (beat.measure.get(), beat.voice.get(), string, color.id());
                    places.entry(key).or_default().push(beat.beat.get());
                }
                if places.is_empty() {
                    continue;
                }
                let prints = song.bar_prints(at, index);
                let places = places.into_iter();
                states.push(HighlightState {
                    track,
                    identity: TrackIdentity::of(song, track),
                    staff,
                    bars: prints.iter().map(|print| format!("{print:08x}")).collect(),
                    places: places
                        .map(|((bar, voice, string, color), beats)| HighlightPlace {
                            bar,
                            voice,
                            string,
                            color: color.to_owned(),
                            beats,
                        })
                        .collect(),
                });
            }
        }
        states
    }

    /// Lays the colors behind the beats and notes of `song`; the bars where one found none.
    fn apply(&self, song: &mut Song, track: TrackIndex) -> Vec<usize> {
        let staff = StaffIndex::new(self.staff);
        let digits = self.bars.as_bytes().chunks(8);
        let old: Vec<Option<u32>> = digits
            .map(|digits| u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
            .collect();
        let prints = song.bar_prints(track, staff);
        let new: Vec<Option<u32>> = prints.into_iter().map(Some).collect();
        // As many bars as before: a bar with another note in it keeps its colors, as far as
        // their beats and notes are still there.
        let places = if old.is_empty() || old.len() == new.len() {
            (0..new.len()).map(Some).collect()
        } else {
            same_bars(&old, &new)
        };
        let mut lost = Vec::new();
        for place in &self.places {
            // A color of a newer version: nothing to tell.
            let Some(color) = Highlight::from_id(&place.color) else {
                continue;
            };
            let bar = places.get(place.bar).copied().flatten();
            for &beat in &place.beats {
                let put = bar.is_some_and(|bar| {
                    let at = BeatPosition {
                        track,
                        staff,
                        measure: MeasureIndex::new(bar),
                        voice: VoiceIndex::new(place.voice),
                        beat: BeatIndex::new(beat),
                    };
                    set(song, at, place.string, Some(color))
                });
                if !put {
                    lost.push(place.bar);
                }
            }
        }
        lost
    }
}

/// Sets the color behind the beat `at`, or behind its note on `string`; whether it is there.
fn set(song: &mut Song, at: BeatPosition, string: Option<u8>, color: Option<Highlight>) -> bool {
    match string {
        None => song
            .set_beat_effect(at, BeatEffect::Highlight(color))
            .is_ok(),
        Some(string) => StringNumber::new(string).is_ok_and(|string| {
            song.set_note_effect(at, string, NoteEffect::Highlight(color))
                .is_ok()
        }),
    }
}

/// Lays the block's colors behind the beats and notes of `song`; the bars, in order, where
/// some found no place.
pub(crate) fn apply_highlights(states: &[HighlightState], song: &mut Song) -> Vec<usize> {
    if states.is_empty() {
        return Vec::new();
    }
    let tracks: Vec<TrackIdentity> = (0..song.track_count())
        .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
        .collect();
    // A track has an entry for each of its staves: it is looked for once.
    let mut entries: Vec<(usize, Option<&TrackIdentity>)> = Vec::new();
    for state in states {
        if entries.iter().all(|(track, _)| *track != state.track) {
            entries.push((state.track, state.identity.as_ref()));
        }
    }
    let found = match_tracks(&entries, &tracks);
    let mut lost = Vec::new();
    for state in states {
        let entry = entries.iter().position(|(track, _)| *track == state.track);
        match entry.and_then(|entry| found.get(entry).copied().flatten()) {
            Some(track) => lost.extend(state.apply(song, TrackIndex::new(track))),
            None => lost.extend(state.places.iter().map(|place| place.bar)),
        }
    }
    lost.sort_unstable();
    lost.dedup();
    lost
}

/// Takes every highlight out of `song`.
pub fn clear_highlights(song: &mut Song) {
    for track in (0..song.track_count()).map(TrackIndex::new) {
        for staff in staves(song, track) {
            for (at, string, _) in found(song, track, StaffIndex::new(staff)) {
                let _ = set(song, at, string.map(StringNumber::get), None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use gscore_model::Fret;
    use gscore_model::testing::{self, GUITAR_6};

    use super::*;
    use crate::SongState;
    use crate::state::{for_editing, for_saving};

    const TRACK: TrackIndex = TrackIndex::new(0);

    fn at(bar: usize) -> BeatPosition {
        BeatPosition {
            track: TRACK,
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(bar),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        }
    }

    /// Every highlight: its bar, its string, its color.
    fn colors(song: &Song) -> Vec<(usize, Option<u8>, Highlight)> {
        let all = found(song, TRACK, StaffIndex::new(0)).into_iter();
        all.map(|(at, string, color)| (at.measure.get(), string.map(StringNumber::get), color))
            .collect()
    }

    /// Four bars told apart by their notes: the second beat-highlighted, a note in the third.
    fn song() -> Song {
        let mut song = testing::song(&[GUITAR_6], 4).unwrap();
        for bar in 0..4_u8 {
            let string = StringNumber::new(3).unwrap();
            let fret = Fret::new(bar).unwrap();
            let _ = song.set_note(at(bar.into()), string, fret).unwrap();
        }
        assert!(set(&mut song, at(1), None, Some(Highlight::Green)));
        assert!(set(&mut song, at(2), Some(3), Some(Highlight::Red)));
        song
    }

    const BOTH: [(usize, Option<u8>, Highlight); 2] =
        [(1, None, Highlight::Green), (2, Some(3), Highlight::Red)];

    #[test]
    fn highlights_are_saved_and_found_again() {
        let (saved, dropped) = for_saving(song());
        assert!(!dropped);
        for format in [gscore_io::FileFormat::Gp, gscore_io::FileFormat::Gp5] {
            let bytes = gscore_io::export_to_bytes(&saved, format).unwrap();
            let opened = gscore_io::import_guitar_pro_from_bytes(&bytes).unwrap();
            assert_eq!(colors(&opened.song), [], "only our block has them");
            assert_eq!(colors(&for_editing(opened.song)), BOTH);
        }
        let mut cleared = song();
        clear_highlights(&mut cleared);
        assert_eq!(colors(&cleared), []);
        assert!(SongState::of_song(&cleared).unwrap().is_none());
    }

    #[test]
    fn highlights_follow_their_bar_when_another_program_put_one_in() {
        let (mut changed, _) = for_saving(song());
        let _ = changed.insert_measure(MeasureIndex::new(1)).unwrap();
        let moved = BOTH.map(|(bar, string, color)| (bar + 1, string, color));
        assert_eq!(colors(&for_editing(changed)), moved);
    }

    #[test]
    fn a_changed_bar_keeps_the_colors_that_still_have_a_place() {
        let states = HighlightState::of_song(&song());
        let mut other = song();
        clear_highlights(&mut other);
        // Another note in both bars, and the red one is gone.
        for bar in [1, 2] {
            let string = StringNumber::new(1).unwrap();
            let _ = other.set_note(at(bar), string, Fret::new(7).unwrap());
        }
        let _ = other
            .clear_note(at(2), StringNumber::new(3).unwrap())
            .unwrap();
        assert_eq!(apply_highlights(&states, &mut other), [2]);
        assert_eq!(colors(&other), BOTH[..1]);
    }
}
