//! The master's volume and pan changes: setting and removing one point of a bar, and
//! switching them on and off. Guitar Pro keeps them in its master effect for volume and pan.

use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::playback::midi_to_unit;
use crate::position::MeasureIndex;
use crate::song::Song;
use crate::sound::{MixPoint, MixTarget, clamp_position};

impl Song {
    /// Sets `point` of the master's volume or pan in `measure`: replaces one at the same
    /// place, else adds it. The song's very start has the master's own value
    /// ([`Song::master_mix`]); a point there only says whether it moves gradually.
    pub fn set_master_point(
        &mut self,
        measure: MeasureIndex,
        point: MixPoint,
    ) -> Result<Change, ModelError> {
        self.edit_master(measure, |inner| {
            let point = gscore_gp::MixPoint {
                position: clamp_position(point.position),
                target: point.target,
                value: midi_to_unit(point.value),
                gradual: point.gradual,
            };
            inner.set_master_point(measure.get(), &point);
        })
    }

    /// Removes the master's point of `target` at `position` of `measure`, if there is one.
    pub fn remove_master_point(
        &mut self,
        measure: MeasureIndex,
        target: MixTarget,
        position: f32,
    ) -> Result<Change, ModelError> {
        self.edit_master(measure, |inner| {
            inner.remove_master_point(measure.get(), target, clamp_position(position));
        })
    }

    /// Switches the master's volume or pan changes on or off: off, they stay in the song and
    /// the master's own value holds.
    pub fn switch_master_points(
        &mut self,
        target: MixTarget,
        on: bool,
    ) -> Result<Change, ModelError> {
        self.edit_master(MeasureIndex::new(0), |inner| {
            inner.switch_master_points(target, on);
        })
    }

    fn edit_master(
        &mut self,
        measure: MeasureIndex,
        edit: impl FnOnce(&mut gscore_gp::Song),
    ) -> Result<Change, ModelError> {
        if measure.get() >= self.measure_count() {
            return Err(ModelError::Invalid(format!("{measure}: no such measure")));
        }
        let mix = self.master_mix();
        self.edit_metadata(|inner| {
            let previous = inner.gpif_master_effects.clone();
            let previous_mix = inner.master_volume_pan;
            // The effect has the master's own values too.
            inner
                .master_volume_pan
                .get_or_insert((midi_to_unit(mix.volume), midi_to_unit(mix.pan)));
            edit(inner);
            Ok(Change {
                kind: ChangeKind::MasterPoints {
                    previous,
                    previous_mix,
                },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;

    const BAR: MeasureIndex = MeasureIndex::new(1);

    fn point(position: f32, value: u8, gradual: bool) -> MixPoint {
        MixPoint {
            position,
            target: MixTarget::Volume,
            value,
            gradual,
        }
    }

    #[test]
    fn a_master_point_is_set_replaced_removed_and_undone() {
        let mut song = crate::testing::song(&[&[64], &[59]], 4).unwrap();
        let before = song.clone();
        let mix = song.master_mix();
        let set = song.set_master_point(BAR, point(0.5, 60, true)).unwrap();
        assert_eq!(
            song.master_points(MixTarget::Volume),
            [(BAR, point(0.5, 60, true))]
        );
        assert!(song.master_points(MixTarget::Pan).is_empty());
        assert_eq!(song.master_mix(), mix);
        let _ = song.set_master_point(BAR, point(0.5, 20, false)).unwrap();
        assert_eq!(
            song.master_points(MixTarget::Volume),
            [(BAR, point(0.5, 20, false))]
        );
        // From the start on it moves gradually, from the master's own value.
        let start = MeasureIndex::new(0);
        let _ = song.set_master_point(start, point(0.0, 3, true)).unwrap();
        let points = song.master_points(MixTarget::Volume);
        assert_eq!(points[0], (start, point(0.0, mix.volume, true)));
        let _ = song
            .remove_master_point(start, MixTarget::Volume, 0.0)
            .unwrap();
        let _ = song
            .remove_master_point(BAR, MixTarget::Volume, 0.5)
            .unwrap();
        assert!(song.master_points(MixTarget::Volume).is_empty());
        song.revert(&set).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        assert_eq!(
            song.inner().gpif_master_effects,
            before.inner().gpif_master_effects
        );
    }

    #[test]
    fn switched_off_the_masters_points_stay_and_the_pans_are_on_their_own() {
        let mut song = crate::testing::song(&[&[64], &[59]], 4).unwrap();
        let _ = song.set_master_point(BAR, point(0.5, 60, false)).unwrap();
        let on = song.clone();
        let off = song.switch_master_points(MixTarget::Volume, false).unwrap();
        assert!(song.master_points(MixTarget::Volume).is_empty());
        assert_eq!(
            song.written_master_points(MixTarget::Volume),
            [(BAR, point(0.5, 60, false))]
        );
        assert!(!song.master_points_play(MixTarget::Volume));
        assert!(song.master_points_play(MixTarget::Pan));
        song.revert(&off).unwrap();
        assert!(crate::differences(&on, &song).is_empty());

        // Guitar Pro can have the whole effect off: switching one on leaves the other off.
        song.inner_mut().gpif_master_effects[0].by_pass = true;
        assert!(!song.master_points_play(MixTarget::Pan));
        let _ = song.switch_master_points(MixTarget::Volume, true).unwrap();
        assert!(song.master_points_play(MixTarget::Volume));
        assert!(!song.master_points_play(MixTarget::Pan));
    }
}
