//! Drawing one track's staves in a system (lines, clef, measures, marks, barlines), and
//! the ties that cross barlines once every measure is placed.

use std::sync::Arc;

use super::part::Part;
use super::{NAME_GAP, NAME_SIZE};
use crate::arrange::CrowdedNotes;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::glyph::Glyph;
use crate::marks::{self, MeasureMarks, Rows};
use crate::measure::{self, MeasureLayout, RestRun, Tops};
use crate::metrics::MusicFont;
use crate::movable;
use crate::notation;
use crate::ornaments;
use crate::place::{BeatPlace, MeasurePlace, Places, SystemPlace};
use crate::score_mark::{ScoreMark, ScoreMarkKind};
use crate::staff::Staff;
use crate::{Fonts, MEASURE_NUMBER_RISE, REPEAT_COUNT_GAP};
use gscore_model::{SimileMark, Song, TrackIndex};

/// One system as one track draws it.
pub(super) struct System<'a> {
    pub(super) index: usize,
    pub(super) plan_measures: std::ops::Range<usize>,
    pub(super) stretch: f32,
    /// The measures' own factors, where they differ.
    pub(super) each: &'a [f32],
    /// Where the staves start, and where the first measure starts (after the clef).
    pub(super) left: f32,
    pub(super) x: f32,
    /// The top line of the track's topmost staff.
    pub(super) top: f32,
    pub(super) rows: Rows,
    /// Whether the measure numbers are written (the system's top track).
    pub(super) numbers: bool,
    /// The song's key at the system's start.
    pub(super) key: i8,
    /// The clef of the notation staff at the system's start.
    pub(super) clef: notation::Clef,
    /// How many measures the score has, if the last one ends with a final barline.
    pub(super) last_measure: Option<usize>,
    /// Whether to draw the line joining this part's staves at the system's start (a
    /// track's staves are joined by one line drawn around them all).
    pub(super) join: bool,
}

/// What a track's drawing leaves for later: its places, and where each measure went (for
/// the ties across barlines).
pub(super) struct Drawn {
    pub(super) places: Places,
    pub(super) measure_x: Vec<f32>,
    pub(super) measure_stretch: Vec<f32>,
    pub(super) measure_tops: Vec<Option<Tops>>,
    /// The marks a click can open an editor for.
    pub(super) marks: Vec<ScoreMark>,
}

impl Drawn {
    /// A system the track is not drawn in (an empty staff hidden): a place at `y` without
    /// measures, which no click can hit.
    pub(super) fn skip(&mut self, y: f32) {
        self.places.systems.push(SystemPlace {
            top: y,
            tab_top: y,
            string_spacing: 0.0,
            strings: 1,
            notation_top: None,
            shows_tab: false,
        });
    }

    pub(super) fn new(count: usize) -> Self {
        Drawn {
            places: Places::default(),
            measure_x: vec![0.0; count],
            measure_stretch: vec![1.0; count],
            measure_tops: vec![None; count],
            marks: Vec::new(),
        }
    }
}

/// The notes of a drawn track that stand too close together.
pub(super) fn crowded_notes(part: &Part<'_>, drawn: &Drawn) -> Vec<CrowdedNotes> {
    let places = drawn.measure_x.iter().zip(&drawn.measure_stretch);
    let measures = part.measures.iter().zip(places).zip(&drawn.measure_tops);
    measures
        .filter(|(_, tops)| tops.is_some())
        .flat_map(|((measure, (&x, &stretch)), _)| {
            let own = measure.crowded_places(x, stretch).into_iter();
            own.map(|(left, right)| CrowdedNotes {
                track: part.track,
                staff: part.staff,
                measure: measure.index(),
                left,
                right,
            })
        })
        .collect()
}

/// Draws one track's staves of one system: lines, clef, measures, marks and barlines.
pub(super) fn draw_part(
    part: &Part<'_>,
    system: &System<'_>,
    drawn: &mut Drawn,
    ops: &mut Vec<DrawOp>,
) {
    let ctx = &part.ctx;
    let font = &ctx.fonts.music;
    let notation_staff = notation::staff();
    let show_tab = part.show_tab;
    let rows = system.rows;
    let top = system.top;
    let tab_top = top + part.tab_offset(system.plan_measures.clone());
    // The slash staff is the top one (as Guitar Pro writes it); the notation staff below.
    let slash_top = part.show_slash.then_some(top);
    let notation_top = ctx
        .notation
        .map(|_| top + part.below_slash(system.plan_measures.clone()));
    // The slash staff is one line in the middle of a five-line staff's room; its barlines
    // reach a space above and below that line.
    let slash_line = Staff::new(1, notation_staff.spacing());
    let slash_frame = Staff::new(3, notation_staff.spacing());
    let slash_line_top = |slash_top: f32| slash_top + notation_staff.middle();
    let slash_frame_top = |slash_top: f32| slash_top + notation_staff.line_y(1);
    let rise = part.rhythm_rise(system.plan_measures.clone());
    let tops = Tops {
        tab: tab_top,
        notation: notation_top,
        slash: slash_top,
        show_tab,
        numbers: system.numbers,
        // Beat effects go above the notation staff, below the rows of text marks, or in a
        // lane above the tab when there is no notation.
        beat_bottom: if ctx.notation.is_some() {
            top - rows.lift() - rows.ornament_band() - marks::BEAT_ABOVE
        } else {
            tab_top - rise - ornaments::TAB_BEAT_LANE
        },
        lanes: if show_tab {
            tab_top
        } else {
            notation_top.unwrap_or(top) + marks::LANES_DROP
        },
        under_drop: part.under_drop(system.plan_measures.clone()),
        rise,
    };
    let place_index = drawn.places.systems.len();
    debug_assert_eq!(place_index, system.index);
    drawn.places.systems.push(if show_tab {
        SystemPlace {
            top,
            tab_top,
            string_spacing: ctx.options.tab_line_spacing,
            strings: part.view.string_count(),
            notation_top,
            shows_tab: true,
        }
    } else {
        // Notation only: the cursor's string rows are spread over the notation staff.
        let strings = part.view.string_count();
        let gaps = strings.saturating_sub(1).max(1) as f32;
        let staff_top = notation_top.unwrap_or(top);
        SystemPlace {
            top: staff_top,
            tab_top: staff_top,
            string_spacing: notation_staff.height() / gaps,
            strings,
            notation_top: Some(staff_top),
            shows_tab: false,
        }
    });
    let line: &[Arc<MeasureLayout>] = part
        .measures
        .get(system.plan_measures.clone())
        .unwrap_or_default();
    let line_marks: &[MeasureMarks] = part
        .marks
        .get(system.plan_measures.clone())
        .unwrap_or_default();
    let mut x = system.x;
    let mut content = Vec::new();
    let mut wedges = Vec::new();
    // On pages nothing runs past the right margin.
    let options = ctx.options;
    let mut tempo_row = marks::TempoRow::up_to(if options.page_height.is_some() {
        options.margin_left + options.line_width()
    } else {
        f32::INFINITY
    });
    let default_marks = MeasureMarks::default();
    let pedal_baseline = top + part.pedal_baseline(system.plan_measures.clone());
    let mut pedal_free = f32::NEG_INFINITY;
    // The multi-bar rest being drawn: where its content starts, how wide each of its bars'
    // slices is, and its place. Each bar of the run gets its own slice, in order, so the
    // cursor finds it there and playback crosses the rest once over all its bars.
    let mut run: Option<(f32, f32, MeasurePlace)> = None;
    for (offset, measure) in line.iter().enumerate() {
        let measure_marks = line_marks.get(offset).unwrap_or(&default_marks);
        let (before, after) = measure_marks.extra_width(ctx);
        // Whether a repeat sign stands at the bar's start.
        let repeats = measure_marks.repeat.start
            || offset
                .checked_sub(1)
                .and_then(|before| line_marks.get(before))
                .is_some_and(|before| before.repeat.end_repeats.is_some());
        let left = x;
        let content_x = x + before;
        let stretch = system.each.get(offset).copied().unwrap_or(system.stretch);
        let mut place = measure.place(content_x, stretch, place_index);
        let first_column = place.content;
        place.left = left;
        match measure.rest_run() {
            RestRun::Leads { bars, .. } => {
                let slice = (place.right - place.content) / bars.max(1) as f32;
                run = Some((place.content, slice, place.clone()));
                place = slice_of(&place, &place.beats, place.content, slice, place.left);
            }
            RestRun::Folded => {
                if let Some((start, slice, lead)) = &mut run {
                    *start += *slice;
                    let own = MeasurePlace {
                        measure: measure.index(),
                        ..lead.clone()
                    };
                    place = slice_of(&own, &place.beats, *start, *slice, *start);
                }
            }
            RestRun::None => run = None,
        }
        drawn.places.measures.push(place);
        let index = measure.index().get();
        if let Some(slot) = drawn.measure_x.get_mut(index) {
            *slot = content_x;
        }
        if let Some(slot) = drawn.measure_stretch.get_mut(index) {
            *slot = stretch;
        }
        if let Some(slot) = drawn.measure_tops.get_mut(index) {
            *slot = Some(tops);
        }
        // Palm mutes and let ring run on across the barlines inside the system (a tab
        // without notation writes tuplets in the first row below it).
        let joins =
            MeasureLayout::under_joins(line, offset, show_tab && measure.tuplets_below(ctx));
        let from = content.len();
        measure.draw(
            content_x,
            tops,
            stretch,
            offset == 0,
            joins,
            ctx,
            &mut content,
        );
        if let (Some(place), Some(own)) = (
            drawn.places.measures.last_mut(),
            drawn.places.systems.get(place_index),
        ) {
            let stem = ctx.fonts.music.engraving().stem_thickness;
            place.see(content.get(from..).unwrap_or_default(), own, stem);
        }
        // The bar's key and time signature can be clicked.
        let boxes = measure.signature_boxes(content_x, tops, offset == 0, ctx);
        let kinds = [
            ScoreMarkKind::KeySignature {
                measure: measure.index(),
            },
            ScoreMarkKind::TimeSignature {
                measure: measure.index(),
            },
        ];
        for (kind, (left, top, right, bottom)) in kinds
            .into_iter()
            .zip(boxes)
            .filter_map(|(kind, found)| Some((kind, found?)))
        {
            drawn
                .marks
                .push(ScoreMark::new(kind, left, top, right, bottom));
        }
        if let Some(syllables) = part.lyrics.get(index)
            && !syllables.is_empty()
        {
            let columns = measure.lyric_columns(content_x, stretch);
            for syllable in syllables {
                let Some(at) = columns
                    .iter()
                    .find(|(beat, _)| *beat == syllable.beat)
                    .map(|&(_, x)| x)
                else {
                    continue;
                };
                let y = if part.lyrics_above() {
                    rows.lyric_baseline(top, syllable.line)
                } else {
                    top + part.lyric_baseline(system.plan_measures.clone(), syllable.line)
                };
                content.push(DrawOp::Text {
                    text: syllable.text.clone(),
                    at: Point::new(at, y),
                    size: 1.05,
                    font: TextFont::Bold,
                    anchor: TextAnchor::Middle,
                    color: ColorToken::Notation,
                });
            }
        }
        x = content_x + measure.width(stretch) + after;
        let placed = marks::Placed {
            layout: measure,
            marks: measure_marks,
            first: offset == 0,
            left,
            right: x,
            content: content_x,
            stretch,
        };
        marks::pedal::draw(&placed, pedal_baseline, ctx, &mut pedal_free, &mut content);
        wedges.extend(marks::draw(
            placed,
            rows,
            tops,
            ctx,
            &mut tempo_row,
            &mut content,
            &mut drawn.marks,
        ));
        movable::tags_of(&mut content, 0, (part.track, part.staff, measure.index()));
        let is_final = system.last_measure
            == Some(
                system
                    .plan_measures
                    .start
                    .saturating_add(offset)
                    .saturating_add(1),
            );
        let end_repeat = measure_marks.repeat.end_repeats.is_some();
        // A multi-bar rest's closing barline belongs to its last bar alone. The lead and
        // the bars folded into it would draw a barline at the same x, and their plain thin
        // line would clash with the repeat or final barline there (cutting through its
        // dots, or crowding the thick rest bar).
        let draws_barline = match measure.rest_run() {
            RestRun::Leads { .. } => false,
            RestRun::Folded => !line
                .get(offset.saturating_add(1))
                .is_some_and(|next| next.rest_run() == RestRun::Folded),
            RestRun::None => true,
        };
        let mut staves: Vec<(&Staff, f32)> = Vec::with_capacity(3);
        if show_tab {
            staves.push((&ctx.staff, tab_top));
        }
        if let Some(notation_top) = tops.notation {
            staves.push((&notation_staff, notation_top));
        }
        if let Some(slash_top) = tops.slash {
            staves.push((&slash_frame, slash_frame_top(slash_top)));
        }
        for (staff, staff_top) in staves {
            // Guitar Pro's bar-repetition signs: one bar's in its middle, a pair's once,
            // on the barline between its two bars.
            let simile = match measure.simile() {
                Some(SimileMark::Simple) => Some((Glyph::Repeat1Bar, (left + x) / 2.0)),
                // In the middle of the second when a line, or a clef or signature, starts
                // there.
                Some(SimileMark::SecondOfDouble)
                    if offset == 0 || measure.starts_with_signs() || repeats =>
                {
                    Some((Glyph::Repeat2Bars, (first_column + x) / 2.0))
                }
                Some(SimileMark::SecondOfDouble) => Some((Glyph::Repeat2Bars, left)),
                Some(SimileMark::FirstOfDouble) | None => None,
            };
            if let Some((glyph, center)) = simile {
                draw_centered(
                    glyph,
                    center,
                    staff_top + staff.middle(),
                    font,
                    &mut content,
                );
            }
            if measure_marks.repeat.start {
                staff.draw_repeat(left, staff_top, true, font, &mut content);
            }
            if !draws_barline {
                continue;
            }
            if end_repeat {
                staff.draw_repeat(x, staff_top, false, font, &mut content);
            } else if is_final {
                staff.draw_barline(x, staff_top, true, font, &mut content);
            } else if measure_marks.double_bar {
                staff.draw_double_barline(x, staff_top, font, &mut content);
            } else if measure_marks.free_time {
                // A free-time bar has no strict meter: its barline is dashed.
                staff.draw_dashed_barline(x, staff_top, font, &mut content);
            } else {
                staff.draw_barline(x, staff_top, false, font, &mut content);
            }
        }
        if system.numbers
            && let Some(count) = marks::repeat_count(measure_marks)
        {
            let from = content.len();
            content.push(DrawOp::Text {
                text: count,
                // Left of the barline, clear of the next measure's number.
                at: Point::new(
                    x - REPEAT_COUNT_GAP,
                    tops.top_line() - tops.tab_only_rise() - MEASURE_NUMBER_RISE,
                ),
                size: marks::REPEAT_COUNT_SIZE,
                font: TextFont::Bold,
                anchor: TextAnchor::End,
                color: ColorToken::Annotation,
            });
            let kind = gscore_model::MarkKind::RepeatCount;
            movable::tag(&mut content, from, kind, None, left, tops.top_line());
            let bar = (part.track, part.staff, measure.index());
            movable::tags_of(&mut content, from, bar);
        }
    }
    marks::hairpins::draw(&wedges, (part.track, part.staff), &mut content);
    // Staff lines first, so masks and fret numbers paint over them.
    let left = system.left;
    let key = super::part::shown_key(ctx, system.key);
    let key_drawn_by_measure = line
        .first()
        .is_some_and(|measure| measure.has_key_signature());
    if show_tab {
        ctx.staff.draw_lines(tab_top, left, x, font, ops);
        notation::draw_tab_staff_start(
            left,
            tab_top,
            key,
            key_drawn_by_measure,
            ctx.notation.is_none(),
            ctx,
            ops,
        );
    }
    if let (Some(_), Some(notation_top)) = (ctx.notation, tops.notation) {
        notation_staff.draw_lines(notation_top, left, x, font, ops);
        notation::draw_staff_start(
            left,
            notation_top,
            system.clef,
            key,
            key_drawn_by_measure,
            ctx,
            ops,
        );
    }
    if let Some(slash_top) = tops.slash {
        // No clef or key signature: the slashes have no pitch.
        slash_line.draw_lines(slash_line_top(slash_top), left, x, font, ops);
    }
    // One line joins the staves of a track at the system's start, from the topmost
    // staff to the lowest. A track with several staves gets one line around all of them
    // (drawn by the score once every staff of the track is placed).
    if system.join {
        let thin = font.engraving().thin_barline_thickness;
        ops.push(DrawOp::Line {
            from: Point::new(
                left + thin / 2.0,
                part.join_top(top, system.plan_measures.clone()),
            ),
            to: Point::new(
                left + thin / 2.0,
                part.join_bottom(top, system.plan_measures.clone()),
            ),
            thickness: thin,
            color: ColorToken::Barline,
        });
    }
    ops.append(&mut content);
}

/// `glyph` with its box centered on (`x`, `y`).
fn draw_centered(glyph: Glyph, x: f32, y: f32, font: &MusicFont, ops: &mut Vec<DrawOp>) {
    let bbox = font.bbox(glyph);
    ops.push(DrawOp::Glyph {
        glyph,
        at: Point::new(
            x - (bbox.x_min + bbox.x_max) / 2.0,
            y + bbox.middle_above_origin(),
        ),
        scale: 1.0,
        color: ColorToken::Notation,
    });
}

/// Ties, slurs and slide lines that continue a note across a barline, drawn after the
/// measures are placed so both notes are known.
pub(super) fn draw_barline_links(part: &Part<'_>, drawn: &Drawn, ops: &mut Vec<DrawOp>) {
    let measures = &part.measures;
    let places = &drawn.places;
    for index in 0..measures.len().saturating_sub(1) {
        let next = index.saturating_add(1);
        let (Some(origin), Some(target)) = (measures.get(index), measures.get(next)) else {
            continue;
        };
        let (Some(&origin_x), Some(&target_x)) =
            (drawn.measure_x.get(index), drawn.measure_x.get(next))
        else {
            continue;
        };
        let (Some(Some(origin_tops)), Some(Some(target_tops))) = (
            drawn.measure_tops.get(index).copied(),
            drawn.measure_tops.get(next).copied(),
        ) else {
            continue;
        };
        // Measures of systems where the track is hidden have no place (nor tops).
        let system = |measure: usize| {
            places
                .measure(gscore_model::MeasureIndex::new(measure))
                .map(|place| place.system)
        };
        let same_system = system(index) == system(next);
        let from = ops.len();
        let bar = (part.track, part.staff, origin.index());
        measure::draw_barline_links(
            origin,
            origin_x,
            drawn.measure_stretch.get(index).copied().unwrap_or(1.0),
            origin_tops,
            target,
            target_x,
            drawn.measure_stretch.get(next).copied().unwrap_or(1.0),
            target_tops,
            same_system,
            &part.ctx,
            ops,
        );
        // Each half over its own system's tab, or the whole link over the one they share.
        for tops in [Some(origin_tops), (!same_system).then_some(target_tops)] {
            let Some(tops) = tops.filter(|tops| tops.show_tab) else {
                continue;
            };
            let below = tops.tab + part.ctx.staff.height() + 1.0;
            measure::raise(ops, from, tops.tab, tops.rise, tops.above_tab()..below);
        }
        movable::tags_of(ops, from, bar);
    }
}

/// Where a track's staff group stands in a system: the top line of its first staff and of
/// its last, how tall the group is, and how its rows are joined at the system's start.
pub(super) struct Group {
    pub(super) top: f32,
    pub(super) last_top: f32,
    /// From the first staff's top line to the last staff's bottom line.
    pub(super) height: f32,
    pub(super) join: GroupJoin,
    /// One bracket joins the whole system (see [`draw_system_join`]), not this track alone.
    pub(super) system_bracket: bool,
}

/// How a track's rows are joined at the start of a system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroupJoin {
    /// One row: nothing joins it.
    None,
    /// A track with several stored staves (a piano's treble and bass): a curly brace.
    Brace,
    /// One staff shown as several rows (standard notation and TAB, say): a bracket (a thick
    /// bar with a curved wing at each end).
    Bracket,
}

/// Space between the brace and the line joining a track's staves.
const BRACE_GAP: f32 = 0.35;
/// The brace's greatest width, and its greatest thickness.
const BRACE_WIDTH: f32 = 1.4;
const BRACE_THICKNESS: f32 = 0.5;
/// Gap between a track's name and the brace or bracket joining its staves.
const NAME_JOIN_GAP: f32 = 0.5;

/// The bracket that joins one staff's rows, or all staves of a system: the space between it and the line joining the
/// rows, and the thickness of its bar (SMuFL's `bracketThickness`).
const BRACKET_GAP: f32 = 0.25;
const BRACKET_THICKNESS: f32 = 0.5;

/// Room for a brace left of the staves or of the system's bracket.
const BRACE_ROOM: f32 = BRACE_GAP + BRACE_WIDTH + 0.1;

/// The room, in staff spaces, that the bracket and the track names take left of the staves
/// when `tracks` of `song` are shown together, with a brace where one of them has several
/// staves. A single track has no name there: it needs room for its brace only. A left margin
/// this wide just holds them.
pub fn name_room(song: &Song, tracks: &[TrackIndex]) -> f32 {
    let braced = tracks.iter().any(|&track| {
        song.track(track)
            .is_some_and(|track| track.staff_count() > 1)
    });
    if tracks.len() < 2 {
        return if braced { BRACE_ROOM } else { 0.0 };
    }
    BRACKET_GAP
        + BRACKET_THICKNESS
        + if braced { BRACE_ROOM } else { 0.0 }
        + NAME_JOIN_GAP
        + NAME_SIZE
}

/// Finishes a track's staves in a system: one line around them all and a brace or bracket
/// beside it (a track with several rows), and the track's name in the margin of `left`,
/// centered on the group. With a system bracket, that one stands for the track's own, and a
/// brace goes left of it, as in engraved scores. Gives where the group's joining line
/// starts and ends.
pub(super) fn draw_group(
    part: &Part<'_>,
    group: Group,
    measures: std::ops::Range<usize>,
    named: bool,
    left: f32,
    fonts: &Fonts,
    ops: &mut Vec<DrawOp>,
) -> (f32, f32) {
    // Where the joining line starts and ends (the staff frames may reach past the lines).
    let top = part.join_top(group.top, measures.clone());
    let bottom = part.join_bottom(group.last_top, measures);
    // How far left the joining brace or bracket reaches: the name stands beyond it.
    let bracket_edge = left - BRACKET_GAP - BRACKET_THICKNESS;
    let mut reach = if group.system_bracket {
        bracket_edge
    } else {
        left
    };
    if group.join != GroupJoin::None {
        let thin = fonts.music.engraving().thin_barline_thickness;
        ops.push(DrawOp::Line {
            from: Point::new(left + thin / 2.0, top),
            to: Point::new(left + thin / 2.0, bottom),
            thickness: thin,
            color: ColorToken::Barline,
        });
        reach = match group.join {
            GroupJoin::Brace => draw_brace(top, bottom, reach, ops),
            GroupJoin::Bracket if !group.system_bracket => {
                draw_bracket(top, bottom, left, ops);
                bracket_edge
            }
            GroupJoin::Bracket | GroupJoin::None => reach,
        };
    }
    if !named {
        return (top, bottom);
    }
    // The name stands before the group, reading upwards along all its rows, cut to their
    // height.
    let (middle, height) = if group.join != GroupJoin::None {
        ((top + bottom) / 2.0, bottom - top)
    } else {
        (group.top + group.height / 2.0, group.height)
    };
    let name = part.margin_name(height);
    if name.is_empty() {
        return (top, bottom);
    }
    let gap = if reach < left {
        NAME_JOIN_GAP
    } else {
        NAME_GAP
    };
    ops.push(DrawOp::VerticalText {
        text: name,
        at: Point::new(reach - gap, middle),
        size: NAME_SIZE,
        font: TextFont::Regular,
        color: ColorToken::Annotation,
    });
    (top, bottom)
}

/// Joins the staves of all tracks at the start of a system (or of its piece on a page): a
/// thin line from `top` to `bottom` at `left` and, with `bracket`, one bracket beside it.
pub(super) fn draw_system_join(
    (top, bottom): (f32, f32),
    bracket: bool,
    left: f32,
    fonts: &Fonts,
    ops: &mut Vec<DrawOp>,
) {
    let thin = fonts.music.engraving().thin_barline_thickness;
    ops.push(DrawOp::Line {
        from: Point::new(left + thin / 2.0, top),
        to: Point::new(left + thin / 2.0, bottom),
        thickness: thin,
        color: ColorToken::Barline,
    });
    if bracket {
        draw_bracket(top, bottom, left, ops);
    }
}

/// Runs the barlines drawn in `staff_ops` on through the space between the `rows` of a grand
/// staff (the top and bottom line of each, from the highest down), so that each is one line.
pub(super) fn join_barlines(
    staff_ops: std::ops::Range<usize>,
    rows: &[(f32, f32)],
    ops: &mut Vec<DrawOp>,
) {
    /// How far a piece reaches into the barlines it joins, so that no seam shows.
    const OVERLAP: f32 = 0.05;
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let mut joins = Vec::new();
    for ((top, bottom), (next_top, _)) in rows.iter().zip(rows.iter().skip(1)) {
        for op in ops.get(staff_ops.clone()).unwrap_or_default() {
            // A whole barline of the row, not a dash of a free-time bar's.
            if let DrawOp::Line {
                from,
                to,
                thickness,
                color: ColorToken::Barline,
            } = *op
                && near(from.x, to.x)
                && near(from.y, *top)
                && near(to.y, *bottom)
            {
                joins.push(DrawOp::Line {
                    from: Point::new(to.x, *bottom - OVERLAP),
                    to: Point::new(to.x, *next_top + OVERLAP),
                    thickness,
                    color: ColorToken::Barline,
                });
            }
        }
    }
    ops.extend(joins);
}

/// A bar's place in a multi-bar rest: `place` (the rest's, with the bar's own measure)
/// cut to its slice from `start`, `width` wide (`left` is where a click into it counts
/// from), each voice's `beats` spread evenly across the slice from its start, so a
/// cursor gliding through them keeps the pace of the music.
fn slice_of(
    place: &MeasurePlace,
    beats: &[BeatPlace],
    start: f32,
    width: f32,
    left: f32,
) -> MeasurePlace {
    MeasurePlace {
        left,
        right: start + width,
        content: start,
        beats: beats
            .iter()
            .map(|beat| {
                let voice: Vec<&BeatPlace> =
                    beats.iter().filter(|b| b.voice == beat.voice).collect();
                let rank = voice.iter().filter(|b| b.beat < beat.beat).count();
                let share = rank as f32 / voice.len().max(1) as f32;
                BeatPlace {
                    x: start + width * share,
                    ..*beat
                }
            })
            .collect(),
        ..place.clone()
    }
}

/// The bracket joining rows or staves at the system's start, as engraved scores draw it:
/// a thick bar from `top` to `bottom`, left of the line at `left`, with a curved wing at
/// each end that reaches back over the staves.
fn draw_bracket(top: f32, bottom: f32, left: f32, ops: &mut Vec<DrawOp>) {
    // The wings' glyphs start at the bar's left edge.
    let edge = left - BRACKET_GAP - BRACKET_THICKNESS;
    let x = edge + BRACKET_THICKNESS / 2.0;
    ops.push(DrawOp::Line {
        from: Point::new(x, top),
        to: Point::new(x, bottom),
        thickness: BRACKET_THICKNESS,
        color: ColorToken::Barline,
    });
    for (glyph, y) in [(Glyph::BracketTop, top), (Glyph::BracketBottom, bottom)] {
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(edge, y),
            scale: 1.0,
            color: ColorToken::Barline,
        });
    }
}

/// The brace joining a track's staves at the system's start, from `top` to `bottom`, left of the
/// line at `left`. The music font's grows as wide as it is tall, which is too heavy around
/// staves with tabs: this one is drawn, and gets no wider than [`BRACE_WIDTH`]. Returns how far
/// left it reaches.
fn draw_brace(top: f32, bottom: f32, left: f32, ops: &mut Vec<DrawOp>) -> f32 {
    /// Its width, and its thickness in the middle of each half, to its height.
    const WIDTH: f32 = 0.085;
    const THICKNESS: f32 = 0.03;
    /// The thickness at its ends and its tip.
    const END: f32 = 0.12;
    let height = (bottom - top).max(0.0);
    let width = (height * WIDTH).min(BRACE_WIDTH);
    let thickness = (height * THICKNESS).clamp(END, BRACE_THICKNESS);
    let (right, middle) = (left - BRACE_GAP, (top + bottom) / 2.0);
    let tip = right - width;
    // Each half swings out to the left and back before it runs to the tip.
    for end in [top, bottom] {
        let reach = (middle - end) * 0.3;
        ops.push(DrawOp::Slur {
            from: Point::new(right, end),
            to: Point::new(tip, middle),
            control1: Point::new(right - width * 1.9, end + reach),
            control2: Point::new(tip + width * 1.9, middle - reach),
            thickness,
            end_thickness: END,
            color: ColorToken::Barline,
        });
    }
    tip
}
