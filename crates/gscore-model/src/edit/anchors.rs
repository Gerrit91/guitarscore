//! What names bars by their number instead of lying in them: the sync points of a linked
//! or embedded recording and the master track's automations. Inserting or deleting a bar
//! moves them along, so each stays with its bar.
//!
//! Moving bars leaves the sync points where they are: the recording's own order does not
//! change, and points out of its order would make no time map.

use gscore_gp::model::song::{MasterAutomation, MasterEffectInfo, SyncPoint};
use serde_json::{Value, json};

use super::{Change, ChangeKind};
use crate::position::{MeasureIndex, TrackIndex};
use crate::song::Song;

/// A bar inserted into the song or deleted from it.
#[derive(Debug, Clone, Copy)]
pub(super) enum BarEdit {
    Inserted(MeasureIndex),
    Deleted(MeasureIndex),
}

impl BarEdit {
    /// Where the bar `bar` is afterwards; `None` for the deleted one.
    fn follow(self, bar: usize) -> Option<usize> {
        match self {
            BarEdit::Inserted(at) if bar >= at.get() => Some(bar.saturating_add(1)),
            BarEdit::Deleted(at) if bar == at.get() => None,
            BarEdit::Deleted(at) if bar > at.get() => Some(bar.saturating_sub(1)),
            BarEdit::Inserted(_) | BarEdit::Deleted(_) => Some(bar),
        }
    }

    /// [`Self::follow`] for a bar number of a file; one that names no bar stays.
    fn follow_number(self, bar: i32) -> Option<i32> {
        let Ok(index) = usize::try_from(bar) else {
            return Some(bar);
        };
        let moved = self.follow(index)?;
        Some(i32::try_from(moved).unwrap_or(i32::MAX))
    }
}

/// The anchors as they were before a bar edit, for undo.
#[derive(Debug)]
pub(super) struct Anchors {
    media_state: Option<String>,
    sync_points: Vec<SyncPoint>,
    master_effects: Vec<MasterEffectInfo>,
}

impl Anchors {
    /// Moves the anchors of `song` along with `edit`, which was just made by `change`, and
    /// returns both as one change.
    pub(super) fn follow(song: &mut Song, edit: BarEdit, change: Change) -> Change {
        let before = Anchors {
            media_state: song.media_state().map(str::to_owned),
            sync_points: song.inner().sync_points.clone(),
            master_effects: song.inner().gpif_master_effects.clone(),
        };
        let state = before
            .media_state
            .as_deref()
            .and_then(|state| moved_state(state, edit, first_bar_micros(song)));
        let sync_points = moved_points(&before.sync_points, edit);
        let master_effects = moved_effects(&before.master_effects, edit);
        if state.is_none()
            && sync_points == before.sync_points
            && master_effects == before.master_effects
        {
            return change;
        }
        if state.is_some() {
            let _ = song.replace_media_state(state);
        }
        let inner = song.inner_mut();
        inner.sync_points = sync_points;
        inner.gpif_master_effects = master_effects;
        Change {
            kind: ChangeKind::WithAnchors {
                change: Box::new(change),
                before: Box::new(before),
            },
        }
    }

    /// Puts the anchors back.
    pub(super) fn restore(&self, song: &mut Song) {
        let _ = song.replace_media_state(self.media_state.clone());
        let inner = song.inner_mut();
        inner.sync_points.clone_from(&self.sync_points);
        inner.gpif_master_effects.clone_from(&self.master_effects);
    }

    /// About how many bytes these keep in memory.
    pub(super) fn size(&self) -> usize {
        let points = self.sync_points.len();
        let state = self.media_state.as_ref().map_or(0, String::len);
        state.saturating_add(points.saturating_mul(size_of::<SyncPoint>()))
    }
}

/// How long the first bar lasts as written, in microseconds.
fn first_bar_micros(song: &Song) -> i64 {
    let first = MeasureIndex::new(0);
    let track = song.track(TrackIndex::new(0));
    let bar = track.and_then(|track| track.measure(first));
    let Some(time) = bar.and_then(|bar| bar.time_signature().ok()) else {
        return 0;
    };
    let whole_notes = f64::from(time.numerator()) / f64::from(time.denominator()).max(1.0);
    // A whole note is four quarters, and the tempo counts quarters a minute.
    let micros = whole_notes * 240_000_000.0 / f64::from(song.tempo().max(1));
    // At most 255 whole notes at one beat a minute: far inside an `i64`.
    #[allow(clippy::cast_possible_truncation)]
    let micros = micros.round() as i64;
    micros
}

/// The app's media state with its sync points moved along, or `None` if nothing changes
/// (also for a payload this version cannot read, which stays as it is).
fn moved_state(state: &str, edit: BarEdit, first_bar: i64) -> Option<String> {
    let mut state: Value = serde_json::from_str(state).ok()?;
    let points = state.get_mut("points")?.as_array_mut()?;
    let before = points.clone();
    let bar_of = |point: &Value| {
        let bar = point.get("measure")?.as_u64()?;
        usize::try_from(bar).ok()
    };
    // The recording's time where the piece begins, if a point says so.
    let begins = points.iter().find_map(|point| {
        let is_zero = |key| point.get(key).and_then(Value::as_u64).unwrap_or(0) == 0;
        let first = bar_of(point) == Some(0) && is_zero("beat") && is_zero("occurrence");
        point.get("media_micros").filter(|_| first)?.as_i64()
    });
    points.retain_mut(|point| {
        let Some(bar) = bar_of(point) else {
            return true;
        };
        let moved = edit.follow(bar);
        if let (Some(moved), Some(slot)) = (moved, point.get_mut("measure")) {
            *slot = json!(moved);
        }
        moved.is_some()
    });
    // A bar in front of the first plays before it, at the written tempo. Without a point of
    // its own the piece would begin with the recording, where the old first bar may be.
    if let (BarEdit::Inserted(at), Some(begins)) = (edit, begins)
        && at.get() == 0
    {
        let start = json!({
            "measure": 0,
            "beat": 0,
            "media_micros": begins.saturating_sub(first_bar),
            "auto": true,
        });
        points.insert(0, start);
    }
    (*points != before).then(|| state.to_string())
}

fn moved_points(points: &[SyncPoint], edit: BarEdit) -> Vec<SyncPoint> {
    let follow = |point: &SyncPoint| {
        Some(SyncPoint {
            bar: edit.follow_number(point.bar)?,
            bar_index: edit.follow_number(point.bar_index)?,
            ..point.clone()
        })
    };
    points.iter().filter_map(follow).collect()
}

/// The effects with their automation points moved along. The song's first value stays at
/// its beginning, whichever bar that is.
fn moved_effects(effects: &[MasterEffectInfo], edit: BarEdit) -> Vec<MasterEffectInfo> {
    let mut effects = effects.to_vec();
    let is_first = |point: &MasterAutomation| point.bar == 0 && point.position <= 0.0;
    for effect in &mut effects {
        // The bar after a deleted first one may bring a value of its own.
        if let BarEdit::Deleted(at) = edit
            && at.get() == 0
        {
            let next: Vec<String> = effect
                .automations
                .iter()
                .filter(|point| point.bar == 1 && point.position <= 0.0)
                .map(|point| point.automation_type.clone())
                .collect();
            effect
                .automations
                .retain(|point| !is_first(point) || !next.contains(&point.automation_type));
        }
        for point in &mut effect.automations {
            let first = is_first(point);
            point.bar = match edit.follow_number(point.bar) {
                _ if first => 0,
                Some(bar) => bar,
                None => -1,
            };
        }
        effect.automations.retain(|point| point.bar >= 0);
    }
    effects
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::interop::from_gp;
    use crate::test_support::{GUITAR_6, measure, song, track};

    fn volume(bar: i32, position: f32) -> MasterAutomation {
        MasterAutomation {
            automation_type: "DSPParam_12".to_owned(),
            linear: false,
            bar,
            position,
            visible: true,
            text: None,
            value: format!("{bar}/{position}"),
        }
    }

    /// The bars of the sync points, and the bar and value of each volume point.
    fn anchors(song: &Song) -> (Vec<i32>, Vec<(i32, String)>) {
        let points = song.inner().sync_points.iter();
        let volumes = song.inner().gpif_master_effects[0].automations.iter();
        (
            points.map(|point| point.bar_index).collect(),
            volumes
                .map(|point| (point.bar, point.value.clone()))
                .collect(),
        )
    }

    #[test]
    fn a_files_own_points_stay_with_their_bars_and_undo_exactly() {
        let bars = (0..4).map(|_| measure((4, 4), vec![vec![]])).collect();
        let mut song = from_gp(song(vec![track("Guitar", GUITAR_6, bars)])).unwrap();
        song.inner_mut().sync_points = [0, 1, 3]
            .map(|bar| SyncPoint {
                bar,
                bar_index: bar,
                ..SyncPoint::default()
            })
            .to_vec();
        song.inner_mut().gpif_master_effects = vec![MasterEffectInfo {
            id: "I01_VolumeAndPan".to_owned(),
            by_pass: false,
            parameters: None,
            bypassed_automations: None,
            automations: vec![volume(0, 0.0), volume(1, 0.0), volume(3, 0.5)],
        }];
        let before = anchors(&song);
        let text = |points: &[(i32, &str)]| -> Vec<(i32, String)> {
            let points = points.iter();
            points
                .map(|&(bar, value)| (bar, value.to_owned()))
                .collect()
        };
        for (insert, bar, points, volumes) in [
            (
                true,
                0,
                vec![1, 2, 4],
                text(&[(0, "0/0"), (2, "1/0"), (4, "3/0.5")]),
            ),
            (
                true,
                1,
                vec![0, 2, 4],
                text(&[(0, "0/0"), (2, "1/0"), (4, "3/0.5")]),
            ),
            (
                true,
                4,
                vec![0, 1, 3],
                text(&[(0, "0/0"), (1, "1/0"), (3, "3/0.5")]),
            ),
            (false, 0, vec![0, 2], text(&[(0, "1/0"), (2, "3/0.5")])),
            (false, 1, vec![0, 2], text(&[(0, "0/0"), (2, "3/0.5")])),
            (
                false,
                2,
                vec![0, 1, 2],
                text(&[(0, "0/0"), (1, "1/0"), (2, "3/0.5")]),
            ),
        ] {
            let at = MeasureIndex::new(bar);
            let change = if insert {
                song.insert_measure(at)
            } else {
                song.delete_measure(at)
            }
            .unwrap();
            assert_eq!(anchors(&song), (points, volumes), "{insert} {bar}");
            song.revert(&change).unwrap();
            assert_eq!(anchors(&song), before, "undone: {insert} {bar}");
        }
    }

    #[test]
    fn a_media_state_this_version_cannot_read_stays_as_it_is() {
        for state in [
            "",
            "{",
            "[]",
            r#"{"points":3}"#,
            r#"{"points":[{"measure":"x"}]}"#,
        ] {
            assert_eq!(
                moved_state(state, BarEdit::Inserted(MeasureIndex::new(0)), 1),
                None
            );
        }
    }
}
