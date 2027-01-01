//! Messages for the player's MIDI device in the song's block: a sound's own, and those at
//! points of the song. Guitar Pro has neither.

use gscore_model::{MeasureIndex, MidiMessage, Song, StaffIndex, TrackIndex};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::moved::same_bars;
use crate::state::{TrackIdentity, match_tracks};

/// One track's points in the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiState {
    /// The track in the song.
    pub track: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrackIdentity>,
    /// The checksum of every bar, eight hex digits each: another program may put bars in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bars: String,
    pub points: Vec<MidiPointState>,
}

/// One point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MidiPointState {
    /// Its bar, counted from 0.
    pub bar: usize,
    /// Where in the bar it is, 0 to 1.
    pub at: f32,
    /// What is sent.
    #[serde(
        default,
        serialize_with = "write_messages",
        deserialize_with = "read_messages"
    )]
    pub send: Vec<MidiMessage>,
}

/// Messages are written as text ("PC 12, CC 69=2").
pub(crate) fn write_messages<S: Serializer>(
    messages: &[MidiMessage],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&MidiMessage::list_text(messages))
}

/// A list that cannot be read (a hand-edited block) is empty: it must not cost the song its
/// other settings.
pub(crate) fn read_messages<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<MidiMessage>, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ok(MidiMessage::parse_list(&text).unwrap_or_default())
}

impl MidiState {
    /// As [`Self::of_song`], without the bars' checksums, for a share link: nobody changes
    /// the song on the way.
    pub fn for_link(song: &Song) -> Vec<MidiState> {
        let mut states = Self::of_song(song);
        for state in &mut states {
            state.bars.clear();
        }
        states
    }

    /// The points of `song`, for the tracks that have any.
    pub fn of_song(song: &Song) -> Vec<MidiState> {
        if !song.has_midi_points() {
            return Vec::new();
        }
        let states = (0..song.track_count()).map(|track| {
            let at = TrackIndex::new(track);
            let points = (0..song.measure_count()).flat_map(|bar| {
                let points = song.midi_points(at, MeasureIndex::new(bar)).iter();
                points.map(move |point| MidiPointState {
                    bar,
                    at: point.position,
                    send: point.messages.clone(),
                })
            });
            let prints = song.bar_prints(at, StaffIndex::new(0));
            MidiState {
                track,
                identity: TrackIdentity::of(song, track),
                bars: prints.iter().map(|print| format!("{print:08x}")).collect(),
                points: points.collect(),
            }
        });
        states.filter(|state| !state.points.is_empty()).collect()
    }

    fn apply(&self, song: &mut Song, track: TrackIndex) {
        let digits = self.bars.as_bytes().chunks(8);
        let old: Vec<Option<u32>> = digits
            .map(|digits| u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
            .collect();
        let prints = song.bar_prints(track, StaffIndex::new(0));
        let new: Vec<Option<u32>> = prints.into_iter().map(Some).collect();
        // As many bars as before: another note in a bar leaves its messages alone.
        let found = if old.len() == new.len() {
            Vec::new()
        } else {
            same_bars(&old, &new)
        };
        for point in &self.points {
            // A bar that is not found is as far behind the last one found as it was.
            let before = (0..=point.bar).rev().find_map(|bar| {
                let now = found.get(bar).copied().flatten()?;
                Some(now.saturating_add(point.bar.saturating_sub(bar)))
            });
            let bar = MeasureIndex::new(before.unwrap_or(point.bar));
            let _ = song.set_midi_point(track, bar, point.at, Some(&point.send));
        }
    }
}

/// Puts the block's points into `song`.
pub(crate) fn apply_midi(midi: &[MidiState], song: &mut Song) {
    if midi.is_empty() {
        return;
    }
    let tracks: Vec<TrackIdentity> = (0..song.track_count())
        .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
        .collect();
    let entries: Vec<(usize, Option<&TrackIdentity>)> = midi
        .iter()
        .map(|state| (state.track, state.identity.as_ref()))
        .collect();
    for (track, state) in match_tracks(&entries, &tracks).into_iter().zip(midi) {
        if let Some(track) = track {
            state.apply(song, TrackIndex::new(track));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use gscore_model::MidiAction;
    use gscore_model::testing::{self, GUITAR_6};
    use gscore_model::{BeatIndex, BeatPosition, Fret, StringNumber, VoiceIndex};

    use super::*;
    use crate::state::{TrackSound, for_editing, for_saving};

    const TRACK: TrackIndex = TrackIndex::new(0);

    fn bars(song: &Song) -> Vec<usize> {
        let bars = 0..song.measure_count();
        let used = |bar: &usize| !song.midi_points(TRACK, MeasureIndex::new(*bar)).is_empty();
        bars.filter(used).collect()
    }

    /// Four bars that are told apart by their notes, with a point in the third.
    fn song() -> Song {
        let mut song = testing::song(&[GUITAR_6], 4).unwrap();
        for bar in 0..4_u8 {
            let at = BeatPosition {
                track: TRACK,
                staff: StaffIndex::new(0),
                measure: MeasureIndex::new(bar.into()),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            };
            let string = StringNumber::new(3).unwrap();
            let _ = song.set_note(at, string, Fret::new(bar).unwrap()).unwrap();
        }
        let messages = [
            MidiMessage::new(1, MidiAction::Control(0, 1)),
            MidiMessage::new(1, MidiAction::Program(12)),
        ];
        let bar = MeasureIndex::new(2);
        let _ = song
            .set_midi_point(TRACK, bar, 0.5, Some(&messages))
            .unwrap();
        song
    }

    #[test]
    fn points_and_a_sounds_messages_are_saved_and_found_again() {
        let mut song = song();
        let sound = TrackSound {
            midi: vec![MidiMessage::new(1, MidiAction::Program(3))],
            ..TrackSound::default()
        };
        let _ = song.set_track_sound_state(TRACK, sound.json()).unwrap();
        let (saved, dropped) = for_saving(song.clone());
        assert!(!dropped);
        let bytes = gscore_io::export_to_bytes(&saved, gscore_io::FileFormat::Gp).unwrap();
        let opened = gscore_io::import_guitar_pro_from_bytes(&bytes).unwrap();
        let opened = for_editing(opened.song);
        let bar = MeasureIndex::new(2);
        assert_eq!(opened.midi_points(TRACK, bar), song.midi_points(TRACK, bar));
        let state = crate::SongState::of_song(&opened).unwrap().unwrap();
        assert_eq!(
            state.tracks[0].sound.midi,
            [MidiMessage::new(1, MidiAction::Program(3))]
        );
    }

    #[test]
    fn points_follow_their_bar_when_another_program_put_one_in() {
        let (saved, _) = for_saving(song());
        let mut changed = saved;
        let _ = changed.insert_measure(MeasureIndex::new(1)).unwrap();
        assert_eq!(bars(&for_editing(changed)), [3]);
    }

    #[test]
    fn nonsense_in_the_block_costs_only_itself() {
        let state: TrackSound = serde_json::from_str(r#"{"comp_send":5,"midi":"PC 999"}"#).unwrap();
        assert_eq!((state.comp_send, state.midi), (5, Vec::new()));
    }
}
