//! Volume and pan changes within a track: setting and removing one point of a bar, and
//! switching a track's on and off.

use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::playback::midi_to_unit;
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;
use crate::sound::{MixPoint, MixTarget, clamp_position};

/// Points closer together than this (a share of the bar) are the same point: a command names
/// its place in thousandths, a file has a third of a bar exactly.
const SAME_PLACE: f32 = 6e-4;

impl Song {
    /// Sets `point` on `measure` of `track`: replaces a point of the same target at the same
    /// place, else adds it in bar order.
    ///
    /// The song's very start has the mixer's value ([`Song::track_sound`]), so a point there
    /// only says whether the value moves gradually from it: a sudden one is no point.
    pub fn set_mix_point(
        &mut self,
        track: TrackIndex,
        measure: MeasureIndex,
        point: MixPoint,
    ) -> Result<Change, ModelError> {
        let sound = self
            .track_sound(track)
            .ok_or_else(|| ModelError::Invalid(format!("{track} does not exist")))?;
        let position = clamp_position(point.position);
        let at_start = measure.get() == 0 && position < SAME_PLACE;
        let value = match (at_start, point.target) {
            (true, MixTarget::Volume) => sound.volume,
            (true, MixTarget::Pan) => sound.pan,
            (false, _) => point.value,
        };
        self.edit_mix_points(track, measure, |points| {
            // A point replaced keeps its exact place.
            let known = points.iter().find(|p| is_at(p, point.target, position));
            let position = known.map_or(position, |known| known.position);
            points.retain(|known| !is_at(known, point.target, position));
            if !at_start || point.gradual {
                points.push(gscore_gp::MixPoint {
                    position,
                    target: point.target,
                    value: midi_to_unit(value),
                    gradual: point.gradual,
                });
                points.sort_by(gscore_gp::MixPoint::order);
            }
        })
    }

    /// Removes the point of `target` at `position` in `measure` of `track`, if there is one.
    pub fn remove_mix_point(
        &mut self,
        track: TrackIndex,
        measure: MeasureIndex,
        target: MixTarget,
        position: f32,
    ) -> Result<Change, ModelError> {
        let position = clamp_position(position);
        self.edit_mix_points(track, measure, |points| {
            points.retain(|known| !is_at(known, target, position));
        })
    }

    /// Switches the volume or pan changes of `track` on or off (Guitar Pro's bypassed
    /// automation): off, they stay in the song and the mixer's value holds.
    pub fn switch_mix_points(
        &mut self,
        at: TrackIndex,
        target: MixTarget,
        on: bool,
    ) -> Result<Change, ModelError> {
        self.edit_tracks(|inner| {
            let track = track_mut(inner, at)?;
            let previous = track.gpif_bypassed_automations.clone();
            track.switch_mix_points(target, on);
            Ok(Change {
                kind: ChangeKind::MixPointsSwitched { at, previous },
            })
        })
    }

    fn edit_mix_points(
        &mut self,
        at: TrackIndex,
        measure: MeasureIndex,
        edit: impl FnOnce(&mut Vec<gscore_gp::MixPoint>),
    ) -> Result<Change, ModelError> {
        self.edit_measure(at, measure, |bar| {
            let previous = bar.mix_points.clone();
            edit(&mut bar.mix_points);
            Ok(previous)
        })
        .map(|previous| Change {
            kind: ChangeKind::MixPointsChanged {
                at,
                measure,
                previous,
            },
        })
    }
}

fn is_at(point: &gscore_gp::MixPoint, target: MixTarget, position: f32) -> bool {
    point.target == target && (point.position - position).abs() < SAME_PLACE
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::test_support::{GUITAR_6, measure, rest, song as test_song, track};

    const TRACK: TrackIndex = TrackIndex::new(0);

    fn song() -> Song {
        let bar = || measure((4, 4), vec![vec![rest(4)]]);
        let guitar = track("Guitar", GUITAR_6, vec![bar(), bar()]);
        crate::interop::from_gp(test_song(vec![guitar])).expect("a song")
    }

    fn point(position: f32, value: u8, gradual: bool) -> MixPoint {
        MixPoint {
            position,
            target: MixTarget::Volume,
            value,
            gradual,
        }
    }

    #[test]
    fn a_point_is_set_replaced_removed_and_undone() {
        let mut song = song();
        let bar = MeasureIndex::new(1);
        let before = song.clone();
        let set = song
            .set_mix_point(TRACK, bar, point(0.5, 90, true))
            .unwrap();
        assert_eq!(song.mix_points(TRACK, bar), [point(0.5, 90, true)]);
        let with_one = song.clone();
        let again = song
            .set_mix_point(TRACK, bar, point(0.5, 40, false))
            .unwrap();
        assert_eq!(song.mix_points(TRACK, bar), [point(0.5, 40, false)]);
        song.revert(&again).unwrap();
        assert!(crate::differences(&with_one, &song).is_empty());
        let removed = song
            .remove_mix_point(TRACK, bar, MixTarget::Volume, 0.5)
            .unwrap();
        assert!(song.mix_points(TRACK, bar).is_empty());
        song.revert(&removed).unwrap();
        song.revert(&set).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn the_songs_start_keeps_the_mixers_value() {
        let mut song = song();
        let bar = MeasureIndex::new(0);
        let mixer = song.track_sound(TRACK).unwrap().volume;
        let _ = song.set_mix_point(TRACK, bar, point(0.0, 3, true)).unwrap();
        assert_eq!(song.mix_points(TRACK, bar), [point(0.0, mixer, true)]);
        let _ = song
            .set_mix_point(TRACK, bar, point(0.0, 3, false))
            .unwrap();
        assert!(song.mix_points(TRACK, bar).is_empty());
    }

    #[test]
    fn a_point_on_a_third_of_a_bar_is_found_by_its_thousandths_and_stays_there() {
        let mut song = song();
        let bar = MeasureIndex::new(1);
        let third = 1.0 / 3.0;
        let _ = song
            .set_mix_point(TRACK, bar, point(third, 90, false))
            .unwrap();
        let _ = song
            .set_mix_point(TRACK, bar, point(0.333, 50, false))
            .unwrap();
        assert_eq!(song.mix_points(TRACK, bar), [point(third, 50, false)]);
        let _ = song
            .remove_mix_point(TRACK, bar, MixTarget::Volume, 0.333)
            .unwrap();
        assert!(song.mix_points(TRACK, bar).is_empty());
    }

    #[test]
    fn switched_off_the_changes_stay_and_the_pans_are_on_their_own() {
        let mut song = song();
        let bar = MeasureIndex::new(1);
        let _ = song
            .set_mix_point(TRACK, bar, point(0.5, 90, false))
            .unwrap();
        let before = song.clone();
        let plays = |song: &Song| {
            [MixTarget::Volume, MixTarget::Pan].map(|target| song.mix_points_play(TRACK, target))
        };
        let volume = song
            .switch_mix_points(TRACK, MixTarget::Volume, false)
            .unwrap();
        assert_eq!(plays(&song), [false, true]);
        assert_eq!(song.mix_points(TRACK, bar).len(), 1);
        let _ = song
            .switch_mix_points(TRACK, MixTarget::Pan, false)
            .unwrap();
        assert_eq!(plays(&song), [false, false]);
        let _ = song
            .switch_mix_points(TRACK, MixTarget::Volume, true)
            .unwrap();
        assert_eq!(plays(&song), [true, false]);
        let _ = song.switch_mix_points(TRACK, MixTarget::Pan, true).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        song.revert(&volume).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
    }
}
