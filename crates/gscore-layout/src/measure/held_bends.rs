//! Bend arrows in tablature over a held note: a note bent up, then tied notes whose bends
//! go on from where the note before them ended (a bend over a held note is stored in
//! pieces, one per written note), drawn as one arrow over the whole held note. Tied notes
//! that only hold the bent pitch carry no bend; the arrow reaches over them only when a
//! piece after them bends on.
//!
//! Within a system, an arrow that goes on into the next measure is drawn once, over the
//! barline, by [`super::draw_barline_links`]. Across a system break the next line's tied
//! note draws a level arrow that goes on from the bent pitch.

use std::collections::HashMap;

use gscore_model::{BeatKind, MeasureView, NoteKind, NoteView};

use super::{Item, MeasureLayout, UnderJoins};
use crate::Context;
use crate::draw::{DrawOp, mark_voice};
use crate::notation::{Chord, Head, NotationItem};
use crate::ornaments::{BendStart, Fret};

/// What a note held through ties holds where a tied note starts: how far it is bent
/// (quarter tones, 0 when not) and the fret of the note that was struck (a tied note holds
/// that note, whatever fret the file gives it), and whether the note was bent anywhere
/// before (its tied notes are written in the tab, with ties, so the held note reads past
/// the bend's marks).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct Held {
    pub(crate) value: i8,
    pub(crate) fret: Option<u8>,
    pub(crate) bent: bool,
}

/// What is held into a measure on each string by a tie (string 1 first; nothing where no
/// tie starts the measure on that string). Part of a measure's cache key: a tied note at
/// the measure's start is written at the pitch it holds.
pub(crate) type HeldIn = [Held; 12];

/// What `note` holds at its end, given what was held at its start: a struck note holds
/// itself, bent as far as its bend ends; a tied note goes on with the note it is tied to,
/// bent as far as its own bend ends, or as far as it was.
fn after(note: NoteView<'_>, held: Held) -> Held {
    let end = note
        .bend_shape()
        .and_then(|shape| shape.points.last().map(|p| p.value));
    if note.kind() == NoteKind::Tie {
        Held {
            value: end.unwrap_or(held.value),
            fret: held.fret.or_else(|| note.fret().ok().map(|f| f.get())),
            bent: held.bent || end.is_some(),
        }
    } else {
        Held {
            value: end.unwrap_or(0),
            fret: note.fret().ok().map(|f| f.get()),
            bent: end.is_some(),
        }
    }
}

/// The string index (0 for string 1) of `note`, if it is within [`HeldIn`].
fn string_slot(note: NoteView<'_>) -> Option<usize> {
    let string = usize::from(note.string().ok()?.get());
    string.checked_sub(1).filter(|&slot| slot < 12)
}

/// What `measure` holds into the next one (`next`): given `held_in` (what is held into
/// `measure`), what the last note on each string holds at the measure's end, for the
/// strings whose first note in the next measure is tied.
pub(crate) fn held_into_next(
    measure: MeasureView<'_>,
    held_in: HeldIn,
    next: Option<MeasureView<'_>>,
) -> HeldIn {
    let mut carry = held_in;
    for voice in measure.voices() {
        for beat in voice.beats().filter(|beat| beat.kind() == BeatKind::Normal) {
            for note in beat.notes() {
                let Some(slot) = string_slot(note) else {
                    continue;
                };
                if let Some(held) = carry.get_mut(slot) {
                    *held = after(note, *held);
                }
            }
        }
    }
    // Only a tie at the next measure's start takes it on.
    let mut tied_first = [false; 12];
    let mut seen = [false; 12];
    if let Some(next) = next {
        for voice in next.voices() {
            for beat in voice.beats().filter(|beat| beat.kind() == BeatKind::Normal) {
                for note in beat.notes() {
                    let Some(slot) = string_slot(note) else {
                        continue;
                    };
                    if let (Some(first), Some(tied)) =
                        (seen.get_mut(slot), tied_first.get_mut(slot))
                        && !*first
                    {
                        *first = true;
                        *tied = note.kind() == NoteKind::Tie;
                    }
                }
            }
        }
    }
    let mut out = [Held::default(); 12];
    for (slot, held) in out.iter_mut().enumerate() {
        if tied_first.get(slot).copied().unwrap_or(false) {
            *held = carry.get(slot).copied().unwrap_or_default();
        }
    }
    out
}

/// What each (voice, string) holds while a measure's columns are laid out in time order:
/// what each tied note holds at its start.
#[derive(Debug)]
pub(crate) struct HeldBends {
    held_in: HeldIn,
    values: HashMap<(usize, u8), Held>,
}

/// What each note of a column holds at its start, by (voice, string): for a struck note,
/// nothing.
pub(crate) type HeldStarts = HashMap<(usize, u8), Held>;

impl HeldBends {
    pub(crate) fn new(held_in: HeldIn) -> Self {
        HeldBends {
            held_in,
            values: HashMap::new(),
        }
    }

    fn held(&self, voice: usize, string: u8) -> Held {
        self.values
            .get(&(voice, string))
            .copied()
            .unwrap_or_else(|| {
                usize::from(string)
                    .checked_sub(1)
                    .and_then(|slot| self.held_in.get(slot))
                    .copied()
                    .unwrap_or_default()
            })
    }

    /// What the notes of a column's `beats` hold at their start; then moves on past them.
    pub(crate) fn column(&mut self, beats: &[(usize, gscore_model::BeatView<'_>)]) -> HeldStarts {
        let mut starts = HeldStarts::new();
        for &(voice, beat) in beats {
            if beat.kind() != BeatKind::Normal {
                continue;
            }
            for note in beat.notes() {
                let Ok(string) = note.string().map(|s| s.get()) else {
                    continue;
                };
                let held = if note.kind() == NoteKind::Tie {
                    self.held(voice, string)
                } else {
                    Held::default()
                };
                starts.insert((voice, string), held);
                self.values.insert((voice, string), after(note, held));
            }
        }
        starts
    }
}

/// A bend arrow on one string line of a measure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Arrow {
    /// The column of the note it starts at, and the last column of the held note it
    /// covers (its hold line reaches over it).
    pub(crate) start: usize,
    pub(crate) last: usize,
    /// The column of the note where the bend reaches its highest, and where in that note
    /// (a share of its length): where the arrow tops out and the hold line starts.
    pub(crate) peak: usize,
    pub(crate) peak_share: f32,
    /// How far the held note is bent at the arrow's end, and at its highest, in quarter
    /// tones.
    pub(crate) end_value: i16,
    pub(crate) reach: i16,
    /// It starts with a tied note that goes on with a bend from before it (from the
    /// measure before, or from a line before), not with a bent note; `from` is how far it
    /// is bent there.
    pub(crate) continued: bool,
    pub(crate) from: i16,
    /// It starts with a pre-bend, a note picked already bent: the arrow rises straight up
    /// from its number, and the hold line runs on from the arrow's tip.
    pub(crate) prebend: bool,
    /// Tied notes after the peak that let the bend down, if any: one line falls from the
    /// hold line over them all.
    pub(crate) release: Option<Release>,
}

/// The part of a held note where its bend is let down: tied notes that release it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Release {
    /// The column of the first tied note that releases, and of the last.
    pub(crate) first: usize,
    pub(crate) last: usize,
    /// How far the note is still bent where the release ends, in quarter tones.
    pub(crate) end: i16,
    /// The last column of the held note after it (tied notes holding where it ended).
    pub(crate) hold_last: usize,
    /// The bend already falls in the note where it peaks: the release starts at the peak,
    /// not at its first tied note.
    pub(crate) from_peak: bool,
}

/// Where a release over a held note is drawn: its line falls from `from_x` to an arrow
/// just before `to_x`, to `value` (in quarter tones) still bent; a dashed hold line goes on
/// from there to just before `hold_end` while the note holds that pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ReleaseSpan {
    pub(crate) from_x: f32,
    pub(crate) to_x: f32,
    pub(crate) value: i16,
    pub(crate) hold_end: f32,
}

impl Release {
    /// Where it is drawn, columns at `xs`, the measure ending at `right`, the bend
    /// peaking at `peak_x`.
    pub(crate) fn span(&self, xs: &[f32], right: f32, peak_x: f32) -> ReleaseSpan {
        ReleaseSpan {
            from_x: if self.from_peak {
                peak_x
            } else {
                xs.get(self.first).copied().unwrap_or(right)
            },
            to_x: span_end(xs, right, self.last),
            value: self.end,
            hold_end: span_end(xs, right, self.hold_last),
        }
    }
}

impl Arrow {
    /// Whether the held note goes on past the note it starts at (an arrow with a hold
    /// line), not a single bent note.
    pub(crate) fn held(&self) -> bool {
        self.continued || self.last > self.start
    }

    /// How the arrow is drawn where it starts.
    pub(crate) fn begins(&self) -> BendStart {
        if self.continued {
            BendStart::GoesOn(self.from)
        } else if self.prebend {
            BendStart::PreBent
        } else {
            BendStart::Struck
        }
    }
}

impl MeasureLayout {
    /// The fret numbers on `line`, in column order, with their columns.
    fn frets_on(&self, line: usize) -> Vec<(usize, &Fret)> {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| {
                column.items.iter().find_map(|item| match item {
                    Item::Fret(fret) if fret.line == line => Some((index, fret)),
                    _ => None,
                })
            })
            .collect()
    }

    /// The bend arrows on `line`, in order.
    pub(crate) fn bend_arrows(&self, line: usize) -> Vec<Arrow> {
        let mut arrows = Vec::new();
        let mut current: Option<Arrow> = None;
        for (index, fret) in self.frets_on(line) {
            let marks = &fret.marks;
            let reach = marks.bend.map_or(0, |bend| bend.quarter_tones);
            // A tied note that only holds the pitch the note before it was bent to.
            let holds = fret.tie_destination && marks.bend.is_none() && marks.bend_from > 0;
            // A tied note that lets the bend down.
            let releases = fret.tie_destination
                && marks
                    .bend
                    .is_some_and(|bend| bend.kind == gscore_model::BendKind::Release);
            let goes_on = current
                .as_ref()
                .is_some_and(|arrow| arrow.end_value == marks.bend_from);
            if releases || (holds && goes_on && current.is_some_and(|a| a.release.is_some())) {
                match current.as_mut() {
                    Some(arrow) if goes_on => {
                        arrow.last = index;
                        arrow.end_value = marks.bend_to;
                        match arrow.release.as_mut() {
                            Some(release) if releases => {
                                release.last = index;
                                release.hold_last = index;
                                release.end = marks.bend_to;
                            }
                            Some(release) => release.hold_last = index,
                            None => {
                                arrow.release = Some(Release {
                                    first: index,
                                    last: index,
                                    end: marks.bend_to,
                                    hold_last: index,
                                    from_peak: marks.bend_from < arrow.reach,
                                });
                            }
                        }
                    }
                    _ => {
                        // Released from a bend before this measure or line.
                        arrows.extend(current.take());
                        current = Some(Arrow {
                            start: index,
                            last: index,
                            peak: index,
                            peak_share: 0.0,
                            end_value: marks.bend_to,
                            reach: marks.bend_from,
                            continued: true,
                            from: marks.bend_from,
                            prebend: false,
                            release: Some(Release {
                                first: index,
                                last: index,
                                end: marks.bend_to,
                                hold_last: index,
                                from_peak: false,
                            }),
                        });
                    }
                }
            } else if marks.bend_continues || holds {
                match current.as_mut() {
                    // Rising again after a release, or further than a pre-bend: a new
                    // arrow.
                    Some(arrow)
                        if goes_on
                            && arrow.release.is_none()
                            && !(arrow.prebend && reach > arrow.reach) =>
                    {
                        arrow.last = index;
                        arrow.end_value = marks.bend_to;
                        if reach > arrow.reach {
                            arrow.reach = reach;
                            arrow.peak = index;
                            arrow.peak_share = marks.bend_top_at;
                        }
                    }
                    _ => {
                        arrows.extend(current.take());
                        let rises = reach > marks.bend_from;
                        current = Some(Arrow {
                            start: index,
                            last: index,
                            peak: index,
                            peak_share: if rises { marks.bend_top_at } else { 0.0 },
                            end_value: marks.bend_to,
                            reach: reach.max(marks.bend_from),
                            continued: true,
                            from: marks.bend_from,
                            prebend: false,
                            release: None,
                        });
                    }
                }
            } else if fret.starts_bend_arrow() {
                arrows.extend(current.take());
                let prebend = marks.bend_from > 0;
                // A bend let down again within the note (a bend and release): the line
                // falls from the peak in the same note.
                let release = (marks.bend_to < reach).then_some(Release {
                    first: index,
                    last: index,
                    end: marks.bend_to,
                    hold_last: index,
                    from_peak: true,
                });
                current = Some(Arrow {
                    start: index,
                    last: index,
                    peak: index,
                    // A pre-bend is at its highest right where it is picked.
                    peak_share: if prebend { 0.0 } else { marks.bend_top_at },
                    end_value: marks.bend_to,
                    reach,
                    continued: false,
                    from: 0,
                    prebend,
                    release,
                });
            } else {
                arrows.extend(current.take());
            }
        }
        arrows.extend(current);
        arrows
    }

    /// Draws the measure's bend arrows over the tab at `top`, columns at `xs`, the measure
    /// ending at `right`. An arrow that goes on over a barline within the system
    /// (`joins`) is left to the barline's link, which draws it whole.
    pub(super) fn draw_bend_arrows(
        &self,
        xs: &[f32],
        right: f32,
        top: f32,
        joins: UnderJoins,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        // The arrows to draw here, with their lines: an arrow that goes on over a barline
        // within the system (`joins`) is left to the barline's link.
        let mut drawn: Vec<(usize, Arrow)> = Vec::new();
        for line in 0..ctx.staff.lines() {
            let bit = line_bit(line);
            let arrows = self.bend_arrows(line);
            let count = arrows.len();
            for (number, arrow) in arrows.into_iter().enumerate() {
                let from_previous = number == 0 && joins.bend_from_previous & bit != 0;
                let to_next = number.saturating_add(1) == count && joins.bend_to_next & bit != 0;
                if !(from_previous || to_next) {
                    drawn.push((line, arrow));
                }
            }
        }
        for (index, &(line, arrow)) in drawn.iter().enumerate() {
            // A chord's notes bent alike take one arrow, from the top one: a line beside
            // the numbers joins the others to it. Pre-bends rise from their own numbers.
            let alike = |other: &Arrow| !arrow.continued && !arrow.prebend && *other == arrow;
            if drawn.iter().take(index).any(|(_, other)| alike(other)) {
                continue;
            }
            let (Some(&x), Some(fret)) = (xs.get(arrow.start), self.fret_at(arrow.start, line))
            else {
                continue;
            };
            let chord: Vec<&Fret> = drawn
                .iter()
                .skip(index.saturating_add(1))
                .filter(|(_, other)| alike(other))
                .filter_map(|&(other, _)| self.fret_at(arrow.start, other))
                .collect();
            let from = ops.len();
            // Past the widest of the numbers.
            let lead = chord
                .iter()
                .map(|other| (other.width - fret.width) / 2.0)
                .fold(0.0, f32::max);
            if let Some(low) = chord.iter().map(|other| other.line).max() {
                fret.draw_bend_joint(x + lead, low, top, ctx, ops);
            }
            let (peak_x, hold_end) = if arrow.held() {
                (
                    at_share(xs, right, arrow.peak, arrow.peak_share),
                    span_end(xs, right, arrow.last),
                )
            } else if arrow.prebend {
                // A single pre-bend: straight up at its number, nothing held after it.
                (x, x)
            } else if arrow.release.is_some() {
                // A single note bent and let down: up over its first half, down over the
                // rest.
                let end = span_end(xs, right, arrow.start);
                let middle = x + (end - x) / 2.0;
                (middle, middle)
            } else {
                // A single bent note: the arrow spans its length, as Guitar Pro draws it.
                let end = span_end(xs, right, arrow.start);
                (end, end)
            };
            let release = arrow.release.map(|release| {
                let mut span = release.span(xs, right, peak_x);
                span.to_x = self.before_next_number(xs, release.last, line, span.to_x);
                span
            });
            fret.draw_held_bend(
                x + lead,
                peak_x,
                hold_end,
                arrow.reach,
                arrow.begins(),
                release,
                top,
                ctx,
                ops,
            );
            mark_voice(ops, from, Some(fret.voice), ctx);
        }
    }

    /// `x` (the end of column `column`'s space), moved left of the next number written on
    /// `line` when that starts in the next column: an arrow ending there stays clear of it.
    pub(crate) fn before_next_number(&self, xs: &[f32], column: usize, line: usize, x: f32) -> f32 {
        let next = column.saturating_add(1);
        match (self.fret_at(next, line), xs.get(next)) {
            (Some(fret), Some(&next_x)) if !fret.text.is_empty() => {
                // The arrow's tip stands `BEND_END_GAP` before where it ends.
                x.min(next_x - fret.width / 2.0 - 0.45 + crate::ornaments::BEND_END_GAP)
            }
            _ => x,
        }
    }

    /// The fret number at `column` on `line`.
    pub(crate) fn fret_at(&self, column: usize, line: usize) -> Option<&Fret> {
        self.columns
            .get(column)?
            .items
            .iter()
            .find_map(|item| match item {
                Item::Fret(fret) if fret.line == line => Some(fret),
                _ => None,
            })
    }

    /// Whether `line`'s last fret number is in the measure's last column.
    fn ends_line(&self, line: usize, column: usize) -> bool {
        self.frets_on(line)
            .last()
            .is_some_and(|&(last, _)| last == column)
            && column.saturating_add(1) == self.columns.len()
    }
}

/// The arrow on `line` that goes on over the barline from `origin` into `target` (the next
/// measure in the same system), if one does: an arrow that starts in `origin` (not one
/// that goes on from before it) and covers its last column, and in `target` an arrow that
/// goes on from it at the first column, starting where it ended.
pub(crate) fn bend_over_barline(
    origin: &MeasureLayout,
    target: &MeasureLayout,
    line: usize,
) -> Option<(Arrow, Arrow)> {
    let before = origin.bend_arrows(line).last().copied()?;
    let after = target.bend_arrows(line).first().copied()?;
    // Still letting the bend down at the barline, the release goes on in `target`.
    let releasing = match (before.release, after.release) {
        (None, _) => true,
        (Some(release), Some(next)) => release.hold_last == release.last && next.first == 0,
        (Some(_), None) => false,
    };
    let joined = !before.continued
        && releasing
        // Bent further than a pre-bend, the tied note gets an arrow of its own.
        && !(before.prebend && after.reach > before.reach)
        && origin.ends_line(line, before.last)
        && after.continued
        && after.start == 0
        && target
            .fret_at(0, line)
            .is_some_and(|fret| fret.marks.bend_from == before.end_value);
    joined.then_some((before, after))
}

/// On the notation staff: each bend up on the last note on a string in `origin` that is
/// held into the tied note at `target`'s start, written there at the bent pitch (in
/// parentheses). The bend's line runs over the barline to that note. Gives the column of
/// the bent note in `origin`, its chord and head, and the tied note's chord and head.
pub(crate) fn notation_bends_over_barline<'m>(
    origin: &'m MeasureLayout,
    target: &'m MeasureLayout,
) -> Vec<(usize, &'m Chord, &'m Head, &'m Chord, &'m Head)> {
    let mut found = Vec::new();
    let Some(first) = target.columns.first() else {
        return found;
    };
    for (voice, item) in first.notation.iter().enumerate() {
        let Some(NotationItem::Chord(tied_chord)) = item else {
            continue;
        };
        for tied in tied_chord.heads.iter().filter(|head| head.bent_tie) {
            let Some(string) = tied.string else {
                continue;
            };
            // The last head on the string in the voice, in `origin`.
            let last = origin
                .columns
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, column)| {
                    let Some(Some(NotationItem::Chord(chord))) = column.notation.get(voice) else {
                        return None;
                    };
                    let head = chord
                        .heads
                        .iter()
                        .find(|head| head.string == Some(string))?;
                    Some((index, chord, head))
                });
            // A bend up held on, or a tied note's bend going on to where it ends.
            if let Some((index, chord, head)) = last
                && head.bend.is_some_and(|bend| {
                    (bend.from_own && !bend.ends_own)
                        || (head.bent_tie && bend.end_pitch == tied.pitch)
                })
            {
                found.push((index, chord, head, tied_chord, tied));
            }
        }
    }
    found
}

/// Bit `string` of a set of strings (string 1 is bit 1).
pub(crate) fn string_bit(string: u8) -> u32 {
    1_u32.checked_shl(u32::from(string)).unwrap_or(0)
}

/// Where column `index`'s space ends: the next column, or the measure's end (`right`).
pub(crate) fn span_end(xs: &[f32], right: f32, index: usize) -> f32 {
    xs.get(index.saturating_add(1)).copied().unwrap_or(right)
}

/// The point `share` of the way through column `index`'s space.
pub(crate) fn at_share(xs: &[f32], right: f32, index: usize, share: f32) -> f32 {
    let x = xs.get(index).copied().unwrap_or(right);
    x + (span_end(xs, right, index) - x) * share.clamp(0.0, 1.0)
}

/// Bit `line` of a set of lines (lines beyond 31 are never set).
pub(crate) fn line_bit(line: usize) -> u32 {
    u32::try_from(line)
        .ok()
        .and_then(|line| 1_u32.checked_shl(line))
        .unwrap_or(0)
}
