//! Marks moved by hand (design mode) in the song's block, and finding their beats again.
//!
//! Another program may have changed the song since it was saved, so a mark's bar and beat
//! number alone say too little. With the marks goes a checksum of every bar of their staff:
//! a bar that still reads the same keeps its marks, also when bars were put in before it. In
//! any other bar the marks go back to where the layout puts them, and the user is told.

use gscore_model::{
    BeatIndex, BeatMark, BeatPosition, Choice, MarkEnds, MarkPlace, MeasureIndex, Song, StaffIndex,
    StaffLine, StringNumber, TrackIndex, TrackOrigin, TrackStaves, VoiceIndex,
};
use serde::{Deserialize, Serialize};

use crate::state::{TrackIdentity, match_tracks};

/// One track's moved marks in the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovedState {
    /// The track in the song.
    pub track: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TrackIdentity>,
    pub staves: Vec<MovedStaff>,
}

/// The moved marks of one staff of a track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MovedStaff {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub staff: usize,
    /// The checksum of every bar, eight hex digits each. Without any (a share link, which
    /// is opened as it was sent) every mark's bar is where it says.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bars: String,
    pub marks: Vec<MarkState>,
}

/// One moved mark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkState {
    /// Its beat, everything counted from 0.
    pub bar: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub voice: usize,
    pub beat: usize,
    /// What it is, as the command language names it (`hammer`, `slide`, ...).
    pub mark: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string: Option<u8>,
    /// Hundredths of a staff space.
    pub x: i16,
    pub y: i16,
    /// The staff line `y` is measured from ([`StaffLine::id`]).
    #[serde(default)]
    pub line: String,
    /// The staves it was put there with ([`TrackStaves::id`]).
    #[serde(default)]
    pub staves: String,
    /// How far the ends of a slur or a line were moved, right and down.
    #[serde(default, skip_serializing_if = "is_unmoved")]
    pub start: (i16, i16),
    #[serde(default, skip_serializing_if = "is_unmoved")]
    pub end: (i16, i16),
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_unmoved(end: &(i16, i16)) -> bool {
    *end == (0, 0)
}

/// The numbers of the track's staves.
pub(crate) fn staves(song: &Song, track: TrackIndex) -> std::ops::Range<usize> {
    let count = (0..)
        .take_while(|&staff| song.staff(track, StaffIndex::new(staff)).is_some())
        .count();
    0..count
}

pub(crate) fn is_zero(value: &usize) -> bool {
    *value == 0
}

/// The marks that could not keep their place when a song was opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PutBack {
    /// The bars they were in, counted from 0, in order.
    pub bars: Vec<usize>,
    /// The tracks that were not found again.
    pub tracks: Vec<String>,
    /// The bars whose highlights found no place, counted from 0, in order.
    pub highlights: Vec<usize>,
}

/// How many bars a message names before it only counts the rest.
const NAMED_BARS: usize = 8;

impl PutBack {
    /// What to tell the user; `None` when every mark kept its place.
    pub fn message(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.bars.is_empty() {
            parts.push(format!(
                "Moved marks in {} were put back, because the notes there have changed.",
                bars_text(&self.bars)
            ));
        }
        if !self.tracks.is_empty() {
            let names: Vec<String> = self.tracks.iter().map(|name| format!("“{name}”")).collect();
            parts.push(format!(
                "Moved marks of {} were put back, because the track was not found.",
                listed(&names)
            ));
        }
        if !self.highlights.is_empty() {
            parts.push(format!(
                "Highlights in {} were removed, because the notes there have changed.",
                bars_text(&self.highlights)
            ));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }
}

/// "bar 3", "bars 3 and 5", and no more than a few.
fn bars_text(bars: &[usize]) -> String {
    let numbers = bars.iter().take(NAMED_BARS);
    let mut names: Vec<String> = numbers
        .map(|bar| bar.saturating_add(1).to_string())
        .collect();
    let more = bars.len().saturating_sub(NAMED_BARS);
    if more > 0 {
        names.push(format!("{more} more"));
    }
    let noun = if bars.len() == 1 { "bar" } else { "bars" };
    format!("{noun} {}", listed(&names))
}

/// "a", "a and b", "a, b and c".
fn listed(names: &[String]) -> String {
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

impl MovedState {
    /// As [`Self::of_song`], without the bars' checksums, for a share link: short, and
    /// nobody changes the song on the way.
    pub fn for_link(song: &Song) -> Vec<MovedState> {
        let mut moved = Self::of_song(song);
        for staff in moved.iter_mut().flat_map(|state| &mut state.staves) {
            staff.bars.clear();
        }
        moved
    }

    /// The moved marks of `song`, for the tracks that have any.
    pub fn of_song(song: &Song) -> Vec<MovedState> {
        (0..song.track_count())
            .filter_map(|track| {
                let at = TrackIndex::new(track);
                let staves: Vec<MovedStaff> = staves(song, at)
                    .filter_map(|staff| MovedStaff::of(song, at, staff))
                    .collect();
                (!staves.is_empty()).then(|| MovedState {
                    track,
                    identity: TrackIdentity::of(song, track),
                    staves,
                })
            })
            .collect()
    }
}

impl MovedStaff {
    fn of(song: &Song, track: TrackIndex, staff: usize) -> Option<MovedStaff> {
        let index = StaffIndex::new(staff);
        let marks: Vec<MarkState> = song
            .staff_moved_marks(track, index)
            .into_iter()
            .map(|(at, mark, place)| MarkState {
                bar: at.measure.get(),
                voice: at.voice.get(),
                beat: at.beat.get(),
                mark: mark.id().to_owned(),
                string: mark.string.map(StringNumber::get),
                x: place.x,
                y: place.y,
                line: place.line.id().to_owned(),
                staves: place.staves.id().to_owned(),
                start: place.ends.start,
                end: place.ends.end,
            })
            .collect();
        (!marks.is_empty()).then(|| MovedStaff {
            staff,
            bars: song
                .bar_prints(track, index)
                .iter()
                .map(|print| format!("{print:08x}"))
                .collect(),
            marks,
        })
    }

    fn prints(&self) -> Vec<Option<u32>> {
        self.bars
            .as_bytes()
            .chunks(8)
            .map(|digits| {
                let digits = std::str::from_utf8(digits).ok()?;
                u32::from_str_radix(digits, 16).ok()
            })
            .collect()
    }

    /// Puts the marks on their beats in `song`; the bars whose marks could not be.
    fn apply(&self, song: &mut Song, track: TrackIndex) -> Vec<usize> {
        let staff = StaffIndex::new(self.staff);
        let now: Vec<Option<u32>> = song
            .bar_prints(track, staff)
            .into_iter()
            .map(Some)
            .collect();
        let places = if self.bars.is_empty() {
            (0..now.len()).map(Some).collect()
        } else {
            same_bars(&self.prints(), &now)
        };
        let mut lost = Vec::new();
        for state in &self.marks {
            // A mark or line this version does not know: from a newer one, nothing to tell.
            let kind = BeatMark::kind_of(&state.mark);
            let line = StaffLine::of_id(&state.line);
            let staves = TrackStaves::from_id(&state.staves);
            let (Some(kind), Some(line), Some(staves)) = (kind, line, staves) else {
                continue;
            };
            let string = state.string.and_then(|own| StringNumber::new(own).ok());
            let put = places.get(state.bar).copied().flatten().is_some_and(|bar| {
                let at = BeatPosition {
                    track,
                    staff,
                    measure: MeasureIndex::new(bar),
                    voice: VoiceIndex::new(state.voice),
                    beat: BeatIndex::new(state.beat),
                };
                let place = MarkPlace {
                    x: state.x,
                    y: state.y,
                    line,
                    staves,
                    ends: MarkEnds {
                        start: state.start,
                        end: state.end,
                    },
                };
                let mark = BeatMark { kind, string };
                song.set_mark_place(at, mark, Some(place)).is_ok()
            });
            if !put {
                lost.push(state.bar);
            }
        }
        lost
    }
}

/// Puts the block's `moved` marks into `song`, and says which could not keep their place.
pub fn apply_moved(moved: &[MovedState], song: &mut Song) -> PutBack {
    let tracks: Vec<TrackIdentity> = (0..song.track_count())
        .map(|track| TrackIdentity::of(song, track).unwrap_or_default())
        .collect();
    let entries: Vec<(usize, Option<&TrackIdentity>)> = moved
        .iter()
        .map(|state| (state.track, state.identity.as_ref()))
        .collect();
    let mut back = PutBack::default();
    for (track, state) in match_tracks(&entries, &tracks).into_iter().zip(moved) {
        let Some(track) = track else {
            let name = state.identity.as_ref().map(|own| own.name.clone());
            back.tracks
                .push(name.unwrap_or_else(|| format!("track {}", state.track.saturating_add(1))));
            continue;
        };
        for staff in &state.staves {
            back.bars.extend(staff.apply(song, TrackIndex::new(track)));
        }
    }
    back.bars.sort_unstable();
    back.bars.dedup();
    back
}

/// The moved marks of `merged`, each of its tracks taking those of the tracks it came from:
/// one side's when only that side moved any, else both sides', those of `first` where they
/// disagree. Two songs without their original have one side's marks: `first`'s.
pub(crate) fn merge_moved(
    merged: &Song,
    origins: &[TrackOrigin],
    (base, mine, theirs): (&[MovedState], &[MovedState], &[MovedState]),
    two_way: bool,
    first: Choice,
) -> Vec<MovedState> {
    if mine.is_empty() && theirs.is_empty() {
        return Vec::new();
    }
    let mut song = merged.clone();
    clear_moved(&mut song);
    for (track, origin) in origins.iter().enumerate() {
        let base = staves_of(base, origin.base);
        let mine = staves_of(mine, origin.mine);
        let theirs = staves_of(theirs, origin.theirs);
        let three_way =
            !two_way && origin.base.is_some() && origin.mine.is_some() && origin.theirs.is_some();
        let sides: &[&[MovedStaff]] = if three_way && same_marks(theirs, base) {
            &[mine]
        } else if three_way && same_marks(mine, base) {
            &[theirs]
        } else {
            match (first, two_way) {
                (Choice::Mine, true) => &[mine],
                (Choice::Theirs, true) => &[theirs],
                (Choice::Mine, false) => &[theirs, mine],
                (Choice::Theirs, false) => &[mine, theirs],
            }
        };
        for staff in sides.iter().copied().flatten() {
            let _ = staff.apply(&mut song, TrackIndex::new(track));
        }
    }
    MovedState::of_song(&song)
}

fn staves_of(moved: &[MovedState], track: Option<usize>) -> &[MovedStaff] {
    moved
        .iter()
        .find(|state| Some(state.track) == track)
        .map_or(&[], |state| state.staves.as_slice())
}

fn same_marks(a: &[MovedStaff], b: &[MovedStaff]) -> bool {
    let marks = |staves: &[MovedStaff]| -> Vec<(usize, Vec<MarkState>)> {
        staves
            .iter()
            .map(|staff| (staff.staff, staff.marks.clone()))
            .collect()
    };
    marks(a) == marks(b)
}

/// Takes every moved mark of `song` back to its usual place.
pub(crate) fn clear_moved(song: &mut Song) {
    for track in 0..song.track_count() {
        let at = TrackIndex::new(track);
        for staff in staves(song, at) {
            for (at, mark, _) in song.staff_moved_marks(at, StaffIndex::new(staff)) {
                let _ = song.set_mark_place(at, mark, None);
            }
        }
    }
}

/// Where each bar of `old` is in `new`, by their checksums; `None` for one that is gone,
/// changed, or could be several.
pub(crate) fn same_bars(old: &[Option<u32>], new: &[Option<u32>]) -> Vec<Option<usize>> {
    let same = |a: usize, b: usize| {
        let (a, b) = (old.get(a).copied().flatten(), new.get(b).copied().flatten());
        a.is_some() && a == b
    };
    // As many bars as before: each is where it was.
    if old.len() == new.len() {
        return (0..old.len())
            .map(|bar| same(bar, bar).then_some(bar))
            .collect();
    }
    let mut found: Vec<Option<usize>> = vec![None; old.len()];
    let shorter = old.len().min(new.len());
    let head = (0..shorter).take_while(|&bar| same(bar, bar)).count();
    let from_end = |len: usize, bar: usize| len.checked_sub(bar.saturating_add(1));
    let tail = (0..shorter.saturating_sub(head))
        .take_while(|&bar| {
            from_end(old.len(), bar)
                .zip(from_end(new.len(), bar))
                .is_some_and(|(a, b)| same(a, b))
        })
        .count();
    for (bar, slot) in found.iter_mut().enumerate() {
        if bar < head {
            *slot = Some(bar);
        } else if bar >= old.len().saturating_sub(tail) {
            *slot = bar.saturating_add(new.len()).checked_sub(old.len());
        }
    }
    // Between them, a bar that is there once on both sides is surely the same one, and so
    // are the equal bars right beside it.
    let old_middle = head..old.len().saturating_sub(tail);
    let new_middle = head..new.len().saturating_sub(tail);
    let mut taken: Vec<usize> = Vec::new();
    let anchors: Vec<(usize, usize)> = old_middle
        .clone()
        .filter_map(|a| {
            let mut there = new_middle.clone().filter(|&b| same(a, b));
            let only = there.next().filter(|_| there.next().is_none())?;
            let twins = old_middle.clone().filter(|&b| old.get(a) == old.get(b));
            (twins.count() == 1).then_some((a, only))
        })
        .collect();
    for &(a, b) in &anchors {
        if let Some(slot) = found.get_mut(a) {
            *slot = Some(b);
            taken.push(b);
        }
    }
    for (a, b) in anchors {
        let after = (1..).map(|by| (a.checked_add(by), b.checked_add(by)));
        spread(
            after,
            &same,
            &old_middle,
            &new_middle,
            &mut found,
            &mut taken,
        );
        let before = (1..).map(|by| (a.checked_sub(by), b.checked_sub(by)));
        spread(
            before,
            &same,
            &old_middle,
            &new_middle,
            &mut found,
            &mut taken,
        );
    }
    found
}

/// Matches the bars of `steps` as long as they are equal and still free.
fn spread(
    steps: impl Iterator<Item = (Option<usize>, Option<usize>)>,
    same: &impl Fn(usize, usize) -> bool,
    old: &std::ops::Range<usize>,
    new: &std::ops::Range<usize>,
    found: &mut [Option<usize>],
    taken: &mut Vec<usize>,
) {
    for step in steps {
        let (Some(a), Some(b)) = step else { return };
        if !old.contains(&a) || !new.contains(&b) || !same(a, b) || taken.contains(&b) {
            return;
        }
        match found.get_mut(a) {
            Some(slot) if slot.is_none() => *slot = Some(b),
            _ => return,
        }
        taken.push(b);
    }
}

#[cfg(test)]
#[path = "moved_tests.rs"]
mod tests;
