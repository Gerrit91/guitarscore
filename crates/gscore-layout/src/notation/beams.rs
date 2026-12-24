//! Beams and ties: what joins the notes of a measure.

use super::draw::{BeamPlan, Stem, chord_at, draw_tie_curve, y_of};
use super::tuplets::{item_tuplet, tuplet_groups, written_length};
use super::{Chord, NotationItem};
use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, Rect};
use gscore_model::BeamJoin;

/// How far right of the first head's center (and left of the second's) a tie between two
/// single notes starts and ends.
const SINGLE_TIE_INSET: f32 = 0.2;

/// Length of a partial beam (a 16th next to an 8th, ...).
const STUB_LENGTH: f32 = 1.1;

/// Where an item starts in its measure: the beat it starts in (counted from 0), its onset
/// and the beat's length, both in whole notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BeatSpot {
    pub(crate) index: u64,
    pub(crate) onset: f64,
    pub(crate) length: f64,
}

impl BeatSpot {
    /// The spot of an item at the measure's start (beat 0).
    pub(crate) const START: BeatSpot = BeatSpot {
        index: 0,
        onset: 0.0,
        length: 0.25,
    };
}

/// The groups of beamed chords in `placed` (see [`beam_runs`]).
pub(super) fn beam_groups(placed: &[BeamPlan<'_>]) -> Vec<Vec<usize>> {
    let items: Vec<(&NotationItem, BeatSpot)> = placed.iter().map(|p| (p.item, p.beat)).collect();
    beam_runs(&items)
}

/// Runs of at least two neighbouring beamable chords (eighths and shorter), as Guitar Pro
/// beams them:
///
/// - a tuplet is beamed on its own, even where it crosses a beat, so its number goes on
///   its beam;
/// - other chords are beamed within the beat they start in;
/// - a run that starts off the beat's eighth grid (after a tuplet or a note that crossed
///   the beat, not after a rest) takes the notes that start within one beat's length of its
///   first note, across the beat: a quick run just before a beat stays on one beam;
/// - a join or a split the user set goes before all of these.
pub(crate) fn beam_runs(items: &[(&NotationItem, BeatSpot)]) -> Vec<Vec<usize>> {
    const EPSILON: f64 = 1e-9;
    const EIGHTH: f64 = 0.125;
    let tuplets: Vec<(Option<(u8, u8)>, f64)> = items
        .iter()
        .map(|(item, _)| {
            (
                item_tuplet(item).map(|t| (t.enters, t.times)),
                written_length(item),
            )
        })
        .collect();
    let groups = tuplet_groups(&tuplets);
    let mut tuplet_of: Vec<Option<usize>> = vec![None; items.len()];
    for (group, (indices, _)) in groups.iter().enumerate() {
        for &index in indices {
            if let Some(slot) = tuplet_of.get_mut(index) {
                *slot = Some(group);
            }
        }
    }
    let beamable =
        |i: usize| matches!(items.get(i), Some((NotationItem::Chord(c), _)) if c.beams() > 0);
    let plain = |i: usize| tuplet_of.get(i).copied().flatten().is_none() && beamable(i);
    let join = |i: usize| match items.get(i) {
        Some((NotationItem::Chord(chord), _)) => chord.join,
        _ => BeamJoin::Auto,
    };
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut push = |run: Vec<usize>| {
        if run.len() >= 2 {
            runs.push(run);
        }
    };
    let mut i = 0;
    while i < items.len() {
        if let Some(group) = tuplet_of.get(i).copied().flatten() {
            // A rest or a longer note inside the tuplet splits its beam.
            let indices = groups.get(group).map_or(&[][..], |(indices, _)| indices);
            let mut run = Vec::new();
            for &j in indices {
                if run
                    .last()
                    .is_some_and(|&last| join(last) == BeamJoin::Split)
                {
                    push(std::mem::take(&mut run));
                }
                if beamable(j) {
                    run.push(j);
                } else {
                    push(std::mem::take(&mut run));
                }
            }
            push(run);
            i = indices.last().map_or(i, |&last| last).saturating_add(1);
            continue;
        }
        let Some(&(_, mut spot)) = items.get(i) else {
            break;
        };
        if !beamable(i) {
            i = i.saturating_add(1);
            continue;
        }
        let beat_start = spot.index as f64 * spot.length;
        let into = (spot.onset - beat_start) / EIGHTH;
        let on_grid = (into - into.round()).abs() < EPSILON;
        let after_rest = i
            .checked_sub(1)
            .and_then(|before| items.get(before))
            .is_some_and(|(item, _)| matches!(item, NotationItem::Rest { .. }));
        let mut run = vec![i];
        let mut j = i.saturating_add(1);
        while plain(j) {
            let Some(&(_, next)) = items.get(j) else {
                break;
            };
            let fits = if on_grid || after_rest {
                next.index == spot.index
            } else {
                next.onset < spot.onset + spot.length - EPSILON
            };
            // What the user set goes before what the beats say.
            match join(j.saturating_sub(1)) {
                BeamJoin::Split => break,
                // From here on the beat reached counts.
                BeamJoin::Join => spot = next,
                _ if !fits => break,
                _ => {}
            }
            run.push(j);
            j = j.saturating_add(1);
        }
        push(run);
        i = j;
    }
    runs
}

/// The beams of one group: full beams between neighbours that share a level, short
/// partial beams for a level only one note has, and the tuplet number.
pub(super) fn draw_beams(
    group: &[usize],
    placed: &[BeamPlan<'_>],
    stems: &[Option<Stem>],
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let engraving = ctx.fonts.music.engraving();
    let notes: Vec<(&Chord, Stem)> = group
        .iter()
        .filter_map(|&i| Some((chord_at(placed, i)?, stems.get(i).copied().flatten()?)))
        .collect();
    let Some(&(_, first)) = notes.first() else {
        return;
    };
    let half = engraving.stem_thickness / 2.0;
    let levels = notes.iter().map(|(c, _)| c.beams()).max().unwrap_or(0);
    for level in 1..=levels {
        let offset = f32::from(level.saturating_sub(1))
            * (engraving.beam_thickness + engraving.beam_spacing);
        let y = if first.up {
            first.to + offset
        } else {
            first.to - offset - engraving.beam_thickness
        };
        let has = |i: usize| notes.get(i).is_some_and(|(c, _)| c.beams() >= level);
        // Whether a beam of this level goes on from note `i` to the next.
        let goes_on = |i: usize| {
            let split = |(c, _): &(&Chord, Stem)| level > 1 && c.join == BeamJoin::SplitSecondary;
            has(i) && has(i.saturating_add(1)) && !notes.get(i).is_some_and(split)
        };
        for (i, (_, stem)) in notes.iter().enumerate() {
            if !has(i) {
                continue;
            }
            let next = i.saturating_add(1);
            let (from, to) = if goes_on(i) {
                let Some((_, other)) = notes.get(next) else {
                    continue;
                };
                (stem.x - half, other.x + half)
            } else if i.checked_sub(1).is_some_and(goes_on) {
                // Already joined to the previous note.
                continue;
            } else if next < notes.len() && (i == 0 || !has(next)) {
                (stem.x - half, stem.x + STUB_LENGTH)
            } else {
                (stem.x - STUB_LENGTH, stem.x + half)
            };
            ops.push(DrawOp::Rect {
                rect: Rect {
                    origin: Point::new(from, y),
                    width: to - from,
                    height: engraving.beam_thickness,
                },
                color: ColorToken::Notation,
            });
        }
    }
}

/// Tie curves from each tied notehead back to the same note in the previous chord.
pub(super) fn draw_ties(
    placed: &[BeamPlan<'_>],
    stems: &[Option<Stem>],
    top: f32,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) {
    let font = &ctx.fonts.music;
    let mut previous: Option<(usize, &Chord)> = None;
    for (i, p) in placed.iter().enumerate() {
        let NotationItem::Chord(chord) = p.item else {
            previous = None;
            continue;
        };
        if let Some((j, before)) = previous
            && let Some(origin) = placed.get(j)
        {
            let up = stems.get(i).copied().flatten().is_none_or(|s| s.up);
            // A tied release is joined to the bent pitch before it instead (see
            // `marks::draw_bends`), and so is a tied note written at a bent pitch (in
            // parentheses): its pitch is not the note's before it.
            for head in chord
                .heads
                .iter()
                .filter(|h| h.tied && !h.bent_tie && !h.bend.is_some_and(|b| !b.from_own))
            {
                if !before.heads.iter().any(|h| h.position == head.position) {
                    continue;
                }
                let width = font.advance(chord.head_glyph(head));
                // A tie between single notes runs over (or under) the heads from near
                // their centers, as engravers write it, so it is a real arch even between
                // close notes; in a chord it stays between the heads.
                let single = chord.heads.len() == 1 && before.heads.len() == 1;
                let inset = if single {
                    SINGLE_TIE_INSET
                } else {
                    width / 2.0 + 0.1
                };
                let from_x = origin.x + inset;
                let to_x = p.x - inset;
                let y = y_of(top, head.position);
                draw_tie_curve(from_x, y, to_x, y, up, ops);
            }
        }
        previous = Some((i, chord));
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::glyph::Glyph;
    use crate::notation::{ChordMarks, Head, Tuplet};

    const TRIPLET: Option<Tuplet> = Some(Tuplet {
        enters: 3,
        times: 2,
    });

    fn note(value: u16, tuplet: Option<Tuplet>) -> NotationItem {
        NotationItem::Chord(Chord {
            heads: vec![Head::plain()],
            value,
            dots: 0,
            tuplet,
            stem_up: None,
            stem_set: false,
            join: BeamJoin::Auto,
            slash: false,
            marks: ChordMarks::default(),
        })
    }

    fn rest(value: u16) -> NotationItem {
        NotationItem::Rest {
            glyph: Glyph::rest(value).expect("a rest glyph"),
            dots: 0,
            tuplet: None,
            on_line: false,
        }
    }

    /// The beam groups of `items` laid one after the other from the measure's start, in a
    /// meter whose beat is a quarter.
    fn runs(items: &[NotationItem]) -> Vec<Vec<usize>> {
        let mut at = 0.0_f64;
        let spotted: Vec<(&NotationItem, BeatSpot)> = items
            .iter()
            .map(|item| {
                let spot = BeatSpot {
                    index: (at / 0.25 + 1e-9).floor() as u64,
                    onset: at,
                    length: 0.25,
                };
                let (value, tuplet) = match item {
                    NotationItem::Chord(chord) => (chord.value, chord.tuplet),
                    NotationItem::Rest { glyph, .. } => (
                        match glyph {
                            Glyph::Rest8th => 8,
                            Glyph::Rest16th => 16,
                            _ => 4,
                        },
                        None,
                    ),
                };
                let ratio = tuplet.map_or(1.0, |t| f64::from(t.times) / f64::from(t.enters));
                at += ratio / f64::from(value);
                (item, spot)
            })
            .collect();
        beam_runs(&spotted)
    }

    /// Eighths and sixteenths are beamed by the beat they start in.
    #[test]
    fn plain_notes_are_beamed_by_beat() {
        let eighths = vec![note(8, None); 4];
        assert_eq!(runs(&eighths), vec![vec![0, 1], vec![2, 3]]);
        // A dotted rhythm stays within its beat; a rest splits the beam.
        let items = [
            note(8, None),
            note(16, None),
            note(16, None),
            rest(16),
            note(16, None),
        ];
        assert_eq!(runs(&items), vec![vec![0, 1, 2]]);
        // Eighth, quarter, eighth, eighth: the eighths on "and" and on the next beat stay
        // apart, as before.
        let items = [
            note(8, None),
            note(4, None),
            note(8, None),
            note(8, None),
            note(8, None),
        ];
        assert_eq!(runs(&items), vec![vec![3, 4]]);
    }

    /// What the user set for a chord's beam goes before what the beats say.
    #[test]
    fn a_join_or_a_split_the_user_set_goes_first() {
        let with = |join: BeamJoin, tuplet| {
            let mut item = note(8, tuplet);
            if let NotationItem::Chord(chord) = &mut item {
                chord.join = join;
            }
            item
        };
        let mut items = vec![note(8, None); 6];
        items[1] = with(BeamJoin::Join, None);
        assert_eq!(runs(&items), vec![vec![0, 1, 2, 3], vec![4, 5]]);
        items[2] = with(BeamJoin::Split, None);
        assert_eq!(runs(&items), vec![vec![0, 1, 2], vec![4, 5]]);
        // The first beam goes on where only the others are split.
        items[1] = with(BeamJoin::Auto, None);
        items[2] = with(BeamJoin::SplitSecondary, None);
        assert_eq!(runs(&items), vec![vec![0, 1], vec![2, 3], vec![4, 5]]);
        let mut triplet = vec![note(8, TRIPLET); 3];
        triplet[0] = with(BeamJoin::Split, TRIPLET);
        assert_eq!(runs(&triplet), vec![vec![1, 2]]);
    }

    /// A tuplet is beamed on its own: two sixteenth triplets in one beat are two beams, and
    /// one that crosses a beat is still one beam.
    #[test]
    fn a_tuplet_is_beamed_on_its_own() {
        let six = vec![note(16, TRIPLET); 6];
        assert_eq!(runs(&six), vec![vec![0, 1, 2], vec![3, 4, 5]]);
        // Triplet, sixteenth, triplet (across the beat), as in a solo bar.
        let items = [
            note(16, TRIPLET),
            note(16, TRIPLET),
            note(16, TRIPLET),
            note(16, None),
            note(16, TRIPLET),
            note(16, TRIPLET),
            note(16, TRIPLET),
        ];
        assert_eq!(runs(&items), vec![vec![0, 1, 2], vec![4, 5, 6]]);
    }

    /// A quick run that starts off the beat's eighth grid (after a tuplet) takes the notes
    /// starting within a beat's length of it, across the beat, as Guitar Pro beams it.
    #[test]
    fn an_off_grid_run_crosses_the_beat() {
        // A sixteenth triplet takes the first eighth; then a sixteenth, a triplet ending a
        // sixteenth before the beat, four 32nds across it, a sixteenth and an eighth.
        let mut items = vec![note(16, TRIPLET); 3];
        items.push(note(16, None));
        items.extend(vec![note(16, TRIPLET); 3]);
        items.extend(vec![note(32, None); 4]);
        items.push(note(16, None));
        items.push(note(8, None));
        items.push(note(8, None));
        assert_eq!(
            runs(&items),
            vec![vec![0, 1, 2], vec![4, 5, 6], vec![7, 8, 9, 10, 11, 12]]
        );
        // After a rest the run keeps to its beat.
        let mut items = vec![rest(8), rest(16)];
        items.extend(vec![note(16, None); 3]);
        assert_eq!(runs(&items), vec![vec![3, 4]]);
    }
}
