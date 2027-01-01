//! A score of one or more tracks: every staff of every shown track stacked in each
//! system, with the measures of all of them on one time grid ([`crate::measure::align`]),
//! broken into systems together and put onto pages.
//!
//! One row of a system is one staff of one track: a track with several staves (a keyboard's
//! treble and bass) takes a row per staff, its staves one under the other, joined by one
//! line and a brace and named once. The top staff of a system carries what belongs to the
//! whole system: measure numbers, section names, tempo marks and alternative endings. Every
//! staff keeps its own clef, barlines, repeat signs, dynamics, fermatas and beat effects.
//! With several tracks, the tracks' short names stand upright before each system,
//! one line joins all their staves, and the song's multitrack line breaks apply instead of a
//! track's own.

mod draw;
mod part;
mod rests;
mod split;

use std::ops::Range;
use std::sync::Arc;

use gscore_model::{Song, StaffIndex, SystemBreak, TrackIndex, TrackView};

pub use self::draw::name_room;
use self::draw::{
    Drawn, Group, GroupJoin, System, crowded_notes, draw_barline_links, draw_group, draw_part,
    draw_system_join, join_barlines,
};
use self::part::Part;
use self::split::split_system;
use crate::arrange::{self, CrowdedNotes};
use crate::draw::{Point, Rect};
use crate::marks::{self, Rows};
use crate::measure::{MeasureLayout, RestRun};
use crate::options::EmptyStaves;
use crate::pages::{PageDecor, PageRoom, place_systems};
use crate::system::{Breaks, MeasureWidth, break_systems};
use crate::{
    AlignSource, Fonts, HEADER_GAP, Layout, LayoutError, LayoutOptions, MeasureSource, Places,
    TrackPlaces, header,
};

/// Space between the lowest staff of one track and the rows above the next track's staves
/// in a system (room for what hangs below a staff: P.M. and let ring rows, dynamics).
const TRACK_GAP: f32 = 5.0;
/// Space between two staves of one track (a keyboard's treble and bass): less than between
/// two tracks, more than the lines of one staff.
const STAFF_GAP: f32 = 4.0;
/// Between what hangs below a staff and what the next one needs above it.
const INK_GAP: f32 = 0.5;
/// Gap between a track's name and the start of its staves.
const NAME_GAP: f32 = 1.2;
/// Room kept between a note reaching high above its staff and what comes above it (a row of
/// marks, the system before, the header): a high note's ledger lines never touch it.
const HIGH_NOTE_CLEARANCE: f32 = 0.5;
/// Font size of the track names before a system.
pub(super) const NAME_SIZE: f32 = 1.2;

/// Lays out `tracks` of `song` (top to bottom, every staff of each) in shared systems; the
/// result's [`Layout::places`] are those of `primary`'s first staff (the first track's if
/// it is not shown).
pub(crate) fn layout_with(
    song: &Song,
    tracks: &[TrackIndex],
    primary: TrackIndex,
    options: &LayoutOptions,
    fonts: &Fonts,
    measure_layout: &mut MeasureSource<'_>,
    align: &mut AlignSource<'_>,
) -> Result<Layout, LayoutError> {
    let first = *tracks.first().ok_or(LayoutError::NoSuchTrack(primary))?;
    let usual = match tracks {
        [track] => gscore_model::LineScope::Track(*track),
        _ => gscore_model::LineScope::Song,
    };
    // The layout arranger's rules take the place of the line breaks. The screen has no paper
    // to arrange.
    let sections = if options.ignore_bars_per_system || options.single_line {
        Vec::new()
    } else {
        song.arranged_sections(options.line_scope.unwrap_or(usual))
    };
    // A row of a system is one staff of one track.
    let mut parts = Vec::new();
    for &track in tracks {
        let view = song.track(track).ok_or(LayoutError::NoSuchTrack(track))?;
        let staves = view.staff_count().max(1);
        for staff in 0..staves {
            parts.push(Part::new(
                song,
                track,
                StaffIndex::new(staff),
                options,
                fonts,
                &sections,
                measure_layout,
            )?);
        }
    }
    // Which rows belong to a track with several staves (they are joined and named as a
    // group).
    let several: Vec<bool> = parts
        .iter()
        .map(|part| {
            song.track(part.track)
                .is_some_and(|view| view.staff_count() > 1)
        })
        .collect();
    // A single stored staff shown as several rows (standard notation and TAB, say) is a
    // group too, joined by a square bracket instead of a brace.
    let row_groups: Vec<bool> = parts.iter().map(|part| part.row_count() > 1).collect();
    let grouped: Vec<bool> = several
        .iter()
        .zip(&row_groups)
        .map(|(many_staffs, many_rows)| *many_staffs || *many_rows)
        .collect();
    let count = parts
        .iter()
        .map(|part| part.measures.len())
        .min()
        .unwrap_or(0);
    // Several tracks share the song's breaks and carry their names in the margin; a single
    // track (however many staves) breaks where it does on its own.
    let multi = tracks.len() > 1;
    // Every staff's measures line up: a piano's bass notes fall under its treble's.
    if parts.len() > 1 {
        for index in 0..count {
            let column: Vec<Arc<MeasureLayout>> = parts
                .iter()
                .filter_map(|part| part.measures.get(index).cloned())
                .collect();
            for (part, aligned) in parts.iter_mut().zip(align(index, &column)) {
                if let Some(slot) = part.measures.get_mut(index) {
                    *slot = aligned;
                }
            }
        }
    }
    for part in &mut parts {
        part.measures.truncate(count);
        part.marks = marks::plan(song, &part.measures, part.track, part.staff, options);
    }
    // One track breaks where it does on its own. Several break where the song's
    // multitrack layout says, and start a page where any shown track has a page break.
    let score_breaks = if multi {
        song.score_line_breaks()
    } else {
        Vec::new()
    };
    let system_breaks: Vec<SystemBreak> = (0..count)
        .map(|index| {
            let own = |part: &Part<'_>| {
                part.view
                    .measure(gscore_model::MeasureIndex::new(index))
                    .map_or(SystemBreak::None, |m| m.system_break())
            };
            if !multi {
                return parts.first().map_or(SystemBreak::None, own);
            }
            if parts.iter().any(|part| own(part) == SystemBreak::Page) {
                SystemBreak::Page
            } else if score_breaks.get(index).copied().unwrap_or(false) {
                SystemBreak::Line
            } else {
                SystemBreak::None
            }
        })
        .collect();
    let mut system_breaks = system_breaks;
    for section in sections.iter().skip(1) {
        if section.start == gscore_model::SectionStart::Page
            && let Some(slot) = system_breaks.get_mut(section.first.get())
        {
            *slot = SystemBreak::Page;
        }
    }
    let forced: Vec<bool> = system_breaks
        .iter()
        .map(|kind| match kind {
            SystemBreak::None => false,
            // GP7 stores the file's line layout (its lines' first bars) as line breaks, so
            // the screen view drops them too when the window, not the file, decides the
            // line. A page break still starts a page.
            SystemBreak::Line => !options.ignore_bars_per_system,
            SystemBreak::Page => true,
        })
        .collect();
    // Runs of bars where every shown staff rests are written as multi-bar rests, each in
    // its first bar; the bars folded into it take no room and never start a line.
    let mut closed_runs: Vec<RestRun> = Vec::new();
    let runs: Vec<RestRun> = if options.multi_bar_rests {
        let bars: Vec<Vec<rests::StaffBar<'_>>> = (0..count)
            .map(|index| {
                parts
                    .iter()
                    .filter_map(|part| {
                        Some(rests::StaffBar {
                            layout: part.measures.get(index)?,
                            marks: part.marks.get(index)?,
                        })
                    })
                    .collect()
            })
            .collect();
        let pages: Vec<bool> = system_breaks
            .iter()
            .map(|kind| *kind == SystemBreak::Page)
            .collect();
        let mut starts = arrange::line_starts(&sections, &pages, count);
        if sections.iter().any(|own| !own.hand.is_empty()) {
            let whole: Vec<bool> = rests::rest_runs(&bars, &starts, None, !options.goes_on)
                .iter()
                .map(|run| !matches!(run, RestRun::None))
                .collect();
            arrange::cuts(&sections, &whole, &mut starts);
        }
        let runs = rests::rest_runs(
            &bars,
            &starts,
            options.editing_measure.map(|measure| measure.get()),
            !options.goes_on,
        );
        if !sections.is_empty() {
            closed_runs = rests::rest_runs(&bars, &starts, None, !options.goes_on);
        }
        runs
    } else {
        vec![RestRun::None; count]
    };
    // The bars as they are when the cursor opens no rest, for the arranger.
    let closed: Vec<Arc<MeasureLayout>> = if sections.is_empty() {
        Vec::new()
    } else {
        let bars = parts.first().map(|part| part.measures.as_slice());
        bars.unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, measure)| match closed_runs.get(index) {
                Some(RestRun::Leads { bars, end }) => {
                    Arc::new(measure.leading_rest_run(*bars, *end))
                }
                Some(RestRun::Folded) => Arc::new(measure.folded_into_rest_run()),
                _ => measure.clone(),
            })
            .collect()
    };
    for part in &mut parts {
        for (measure, run) in part.measures.iter_mut().zip(&runs) {
            match run {
                RestRun::Leads { bars, end } => {
                    *measure = Arc::new(measure.leading_rest_run(*bars, *end));
                }
                RestRun::Folded => *measure = Arc::new(measure.folded_into_rest_run()),
                RestRun::None => {}
            }
        }
    }
    let glued: Vec<bool> = runs.iter().map(|run| *run == RestRun::Folded).collect();
    let Some(top) = parts.first() else {
        return Err(LayoutError::NoSuchTrack(first));
    };

    let mut ops = Vec::new();
    // The header names and tunes each track once, not once per staff.
    let views: Vec<TrackView<'_>> = parts
        .iter()
        .filter(|part| part.staff.get() == 0)
        .map(|part| part.view)
        .collect();
    let (header_end, header_texts, mut marks) = if top.ctx.options.header {
        header::draw(song, &views, &top.ctx, &mut ops)?
    } else {
        (top.ctx.options.margin_top, Vec::new(), Vec::new())
    };

    let keys: Vec<i8> = (0..count)
        .map(|index| {
            song.key_signature(gscore_model::MeasureIndex::new(index))
                .map_or(0, |key| key.key)
        })
        .collect();
    // After aligning, a measure is equally wide on every staff; repeat signs are the
    // song's, so the top staff's marks size them for all.
    let widths_of = |measures: &[Arc<MeasureLayout>]| -> Vec<MeasureWidth> {
        let bars = measures.iter().zip(&top.marks);
        bars.map(|(m, marks)| {
            let (before, after) = marks.extra_width(&top.ctx);
            MeasureWidth {
                // Guitar Pro's design mode: a moved column's room is fixed, not squeezed.
                // The clamps that keep a column clear of its neighbour make that room
                // depend a little on the stretch (a column moved left gets less of its
                // move on a squeezed line), so the line reserves the larger of the two:
                // a planned line never runs past the margin.
                fixed: m.fixed_width() + m.spacing_width().max(m.spacing_floor()) + before + after,
                stretchable: m.stretchable_width(),
                // Several tracks' lines are not squeezed to take one more measure.
                floor: if multi {
                    m.stretchable_width()
                } else {
                    m.floor_width()
                },
                tightest: m.floor_width(),
            }
        })
        .collect()
    };
    let widths = widths_of(&top.measures);
    let prefixes: Vec<f32> = (0..count)
        .map(|index| {
            let key = keys.get(index).copied().unwrap_or_default();
            parts
                .iter()
                .map(|part| part.prefix(index, key))
                .fold(0.0, f32::max)
        })
        .collect();
    // The tracks' short names stand before every system, turned to read upwards along
    // their staves (the header lists the full names).
    let named = multi;
    // The first line's indent, never more than half a line. It is part of what the line
    // starts with, as the clef is.
    let indent = options
        .first_indent
        .min(options.line_width() / 2.0)
        .max(0.0);
    let mut starts = prefixes.clone();
    if let Some(first) = starts.first_mut() {
        *first += indent;
    }
    let (plans, fewer, lines) = if sections.is_empty() {
        let plans = break_systems(
            &widths,
            options.line_width(),
            &starts,
            Breaks {
                forced: &forced,
                glued: &glued,
                // Several tracks take the smallest limit any of them has. The screen view
                // ignores it so a wide window fills the line (the page view keeps the file's
                // layout).
                max_measures: views
                    .iter()
                    .filter_map(TrackView::bars_per_system)
                    .min()
                    .filter(|_| !options.ignore_bars_per_system)
                    .map(usize::from),
                single_line: options.single_line,
                whole: options.page_height.is_some(),
            },
        );
        (plans, Vec::new(), Vec::new())
    } else {
        let pages: Vec<bool> = system_breaks
            .iter()
            .map(|kind| *kind == SystemBreak::Page)
            .collect();
        let rests: Vec<usize> = (0..count)
            .map(|index| match closed_runs.get(index) {
                Some(RestRun::Leads { bars, .. }) => usize::try_from(*bars).unwrap_or(usize::MAX),
                Some(RestRun::Folded) => 0,
                _ => 1,
            })
            .collect();
        arrange::arrange(&arrange::Arrangement {
            sections: &sections,
            pages: &pages,
            rests: &rests,
            planned: &widths_of(&closed),
            drawn: &widths,
            prefixes: &prefixes,
            indent,
            line_width: options.line_width(),
        })
    };
    // Per system, which tracks are drawn: all, unless empty staves are hidden; then a
    // track without a note in the system's bars is left out, with all its staves, except
    // on the first system and the primary track (the cursor's, which must stay reachable).
    let shown_tracks: Vec<Vec<bool>> = plans
        .iter()
        .map(|plan| {
            tracks
                .iter()
                .map(|&track| {
                    let keep = match options.empty_staves {
                        EmptyStaves::Shown => true,
                        EmptyStaves::Hidden => false,
                        EmptyStaves::HiddenButPrimary => track == primary,
                    };
                    keep || !multi
                        || plan.measures.start == 0
                        || parts.iter().any(|part| {
                            part.track == track && part.has_notes(plan.measures.clone())
                        })
                })
                .collect()
        })
        .collect();
    // A system where every track is empty (a general pause) keeps its first track, so its
    // bars are not lost from the page.
    let shown_tracks: Vec<Vec<bool>> = shown_tracks
        .into_iter()
        .map(|mut shown| {
            if !shown.contains(&true)
                && let Some(first) = shown.first_mut()
            {
                *first = true;
            }
            shown
        })
        .collect();
    let shown: Vec<Vec<bool>> = plans
        .iter()
        .enumerate()
        .map(|(system, _)| {
            parts
                .iter()
                .map(|part| {
                    tracks
                        .iter()
                        .position(|&track| track == part.track)
                        .and_then(|at| shown_tracks.get(system).and_then(|s| s.get(at)).copied())
                        .unwrap_or(true)
                })
                .collect()
        })
        .collect();
    let first_shown = |system: usize| {
        shown
            .get(system)
            .and_then(|shown| shown.iter().position(|&on| on))
            .unwrap_or(0)
    };
    let last_shown = |system: usize| {
        shown
            .get(system)
            .and_then(|shown| shown.iter().rposition(|&on| on))
            .unwrap_or(0)
    };
    // The measure numbers over a system's top staff, where high notes lift them.
    let number_reach = |system: usize, index: usize| -> f32 {
        if index != first_shown(system) {
            return 0.0;
        }
        let part = parts.get(index);
        let plan = plans.get(system);
        part.zip(plan)
            .map_or(0.0, |(part, plan)| part.number_reach(plan.measures.clone()))
    };
    // Per system, the rows above each staff; only a system's top staff carries the marks
    // that belong to the whole system (sections, tempo, endings).
    let rows: Vec<Vec<Rows>> = plans
        .iter()
        .enumerate()
        .map(|(system, plan)| {
            parts
                .iter()
                .enumerate()
                .map(|(index, part)| {
                    Rows::of(
                        part.marks.get(plan.measures.clone()).unwrap_or_default(),
                        part.ctx.notation.is_some(),
                        part.show_tab,
                        index == first_shown(system) && part.staff.get() == 0,
                        &part.ctx,
                    )
                    .with_second_beat_text_row(marks::needs_second_beat_text_row(
                        part.measures.get(plan.measures.clone()).unwrap_or_default(),
                        part.marks.get(plan.measures.clone()).unwrap_or_default(),
                        plan.stretch,
                        &part.ctx,
                    ))
                    .with_lyrics(part.lyric_lines_above(plan.measures.clone()))
                    // Above the notes that reach over the staff (high notes, their ledger
                    // lines and stems), not through them.
                    .lifted(
                        (part.reach(plan.measures.clone()).0
                            - part.top_rise(plan.measures.clone()))
                        .max(number_reach(system, index)),
                    )
                    .raised(part.top_rise(plan.measures.clone()))
                })
                .collect()
        })
        .collect();
    // Per system and staff: the room above it (its rows; for a staff below the top one
    // also its notes that reach above) and below it before what comes next (more when a
    // notation staff is lowest and its notes hang below it; less between two staves of one
    // track than between two tracks). A track not shown takes no room.
    let rooms: Vec<Vec<Option<(f32, f32)>>> = plans
        .iter()
        .zip(&rows)
        .enumerate()
        .map(|(system, (plan, all_rows))| {
            parts
                .iter()
                .zip(all_rows)
                .enumerate()
                .map(|(index, (part, rows))| {
                    let on = shown
                        .get(system)
                        .and_then(|shown| shown.get(index))
                        .copied()
                        .unwrap_or(true);
                    if !on {
                        return None;
                    }
                    let (reach_above, reach_below) = part.reach(plan.measures.clone());
                    // Every staff's room above includes what its notes reach over it, the
                    // system's top staff too: its rows may be empty (no marks), and a very
                    // high note then stands above it into the header or the system before.
                    let reach_above = reach_above.max(number_reach(system, index));
                    let above = rows.height().max(reach_above + HIGH_NOTE_CLEARANCE);
                    // The next staff of the same track stays close.
                    let same_track = parts.get(index.saturating_add(1)).is_some_and(|next| {
                        next.track == part.track && next.staff.get() > part.staff.get()
                    });
                    let gap = if same_track { STAFF_GAP } else { TRACK_GAP };
                    let below = if index == last_shown(system) {
                        0.0
                    } else {
                        let usual = if part.show_tab {
                            gap
                        } else {
                            gap + reach_below
                        };
                        // What hangs lowest (dynamics, P.M.) is clear of the next staff that
                        // is shown, and of the marks over it.
                        let next = (index.saturating_add(1)..parts.len()).find(|next| {
                            let shown = shown.get(system).and_then(|shown| shown.get(*next));
                            shown.copied().unwrap_or(true)
                        });
                        let marks = next
                            .and_then(|next| all_rows.get(next))
                            .map_or(0.0, |rows| rows.overhang());
                        let ink = part.ink_below_lowest(plan.measures.clone());
                        usual.max(ink + marks + INK_GAP)
                    };
                    Some((above, below))
                })
                .collect()
        })
        .collect();
    // Per system and staff, the height it takes with its room (none when hidden).
    let part_heights: Vec<Vec<f32>> = rooms
        .iter()
        .zip(&plans)
        .map(|(rooms, plan)| {
            rooms
                .iter()
                .zip(&parts)
                .map(|(room, part)| {
                    room.map_or(0.0, |(above, below)| {
                        above + part.staves_height(plan.measures.clone()) + below
                    })
                })
                .collect()
        })
        .collect();
    let decor = PageDecor::new(song, options);
    let first_top = header_end + HEADER_GAP;
    let room = PageRoom::new(first_top, options, &decor);
    // A system taller than a page goes on over the next pages, split between tracks (or a very
    // tall track's staves): each piece is placed like a system of its own.
    let staff_tracks: Vec<TrackIndex> = parts.iter().map(|part| part.track).collect();
    let pieces: Vec<Vec<Range<usize>>> = part_heights
        .iter()
        .enumerate()
        .map(|(system, heights)| {
            let rooms = room.map(|room| {
                let first = if system == 0 { room.first } else { room.later };
                (first, room.later)
            });
            split_system(heights, &staff_tracks, rooms)
        })
        .collect();
    let mut heights = Vec::new();
    let mut page_starts = Vec::new();
    for ((system, plan), system_pieces) in plans.iter().enumerate().zip(&pieces) {
        let split = system_pieces.len() > 1;
        for (piece, range) in system_pieces.iter().enumerate() {
            heights.push(
                part_heights
                    .get(system)
                    .and_then(|heights| heights.get(range.clone()))
                    .map_or(0.0, |heights| heights.iter().sum()),
            );
            // A split system starts a page, and each of its pieces the next one, so the
            // reader turns the page to go on with the same bars.
            page_starts.push(
                piece > 0
                    || split
                    || system_breaks.get(plan.measures.start) == Some(&SystemBreak::Page),
            );
        }
    }
    let placement = place_systems(&heights, &page_starts, first_top, options, &decor);

    let mut drawn: Vec<Drawn> = parts.iter().map(|_| Drawn::new(count)).collect();
    let mut bottom = header_end;
    let mut rightmost = 0.0_f32;
    // The placed blocks in order: every piece of every system.
    let mut block = 0_usize;
    for (index, plan) in plans.iter().enumerate() {
        let left = options.margin_left + if index == 0 { indent } else { 0.0 };
        let x = left
            + prefixes
                .get(plan.measures.start)
                .copied()
                .unwrap_or_default();
        for range in pieces.get(index).cloned().unwrap_or_default() {
            let mut y = placement.tops.get(block).copied().unwrap_or(bottom);
            block = block.saturating_add(1);
            // Where the line joining the staves of all tracks starts and ends.
            let mut joined: Option<(f32, f32)> = None;
            // Where the track being drawn (its first staff) starts in this system, to join and
            // name its staves as a group.
            let mut group_top: Option<f32> = None;
            // The rows of the track being drawn, and its first drawing.
            let mut track_rows: Vec<(f32, f32)> = Vec::new();
            let mut first_op = ops.len();
            // Bar numbers go over the piece's top staff (each page of a split system has them).
            let numbered = range.clone().find(|&part_index| {
                shown
                    .get(index)
                    .and_then(|shown| shown.get(part_index))
                    .copied()
                    .unwrap_or(true)
            });
            // Several tracks take one bracket around them all, unless a single row is left.
            let system_rows: usize = range
                .clone()
                .filter(|&part_index| {
                    !matches!(
                        rooms.get(index).and_then(|rooms| rooms.get(part_index)),
                        Some(None)
                    )
                })
                .filter_map(|part_index| parts.get(part_index))
                .map(Part::row_count)
                .sum();
            let system_bracket = multi && system_rows > 1;
            for (part_index, (part, drawn)) in parts
                .iter()
                .zip(&mut drawn)
                .enumerate()
                .skip(range.start)
                .take(range.len())
            {
                let part_rows = rows
                    .get(index)
                    .and_then(|rows| rows.get(part_index))
                    .copied()
                    .unwrap_or_default();
                let Some((above, below)) = rooms
                    .get(index)
                    .and_then(|rooms| rooms.get(part_index))
                    .copied()
                    .unwrap_or(Some((0.0, 0.0)))
                else {
                    // Hidden in this system: it keeps a place without measures, so its
                    // system numbers stay in step with the other staves'.
                    drawn.skip(y);
                    continue;
                };
                let top = y + above;
                let system = System {
                    index,
                    plan_measures: plan.measures.clone(),
                    stretch: plan.stretch,
                    each: &plan.each,
                    left,
                    x,
                    top,
                    rows: part_rows,
                    numbers: Some(part_index) == numbered,
                    key: keys.get(plan.measures.start).copied().unwrap_or_default(),
                    clef: part
                        .measures
                        .get(plan.measures.start)
                        .map_or(crate::notation::Clef::Treble, |measure| measure.clef()),
                    last_measure: (!options.goes_on).then_some(count),
                    // A track with several staves, or one staff shown as several rows, gets one
                    // line around them all, below.
                    join: !grouped.get(part_index).copied().unwrap_or(false),
                };
                if group_top.is_none() {
                    first_op = ops.len();
                    track_rows.clear();
                }
                draw_part(part, &system, drawn, &mut ops);
                track_rows.extend(part.rows(top, plan.measures.clone()));
                let tallest = part.staves_height(plan.measures.clone());
                bottom = top + tallest;
                group_top.get_or_insert(top);
                y = bottom + below;
                // The last staff of a track (in this piece): join its staves and write its
                // name once.
                let next = part_index.saturating_add(1);
                let last_of_track = next == range.end
                    || parts.get(next).is_none_or(|next| next.track != part.track);
                if !last_of_track {
                    continue;
                }
                if several.get(part_index).copied().unwrap_or(false) {
                    join_barlines(first_op..ops.len(), &track_rows, &mut ops);
                }
                let group_top = group_top.take().unwrap_or(top);
                let (group_top, group_bottom) = draw_group(
                    part,
                    Group {
                        top: group_top,
                        last_top: top,
                        height: bottom - group_top,
                        join: if several.get(part_index).copied().unwrap_or(false) {
                            GroupJoin::Brace
                        } else if row_groups.get(part_index).copied().unwrap_or(false) {
                            GroupJoin::Bracket
                        } else {
                            GroupJoin::None
                        },
                        system_bracket,
                    },
                    plan.measures.clone(),
                    named,
                    left,
                    fonts,
                    &mut ops,
                );
                joined = Some((joined.map_or(group_top, |(top, _)| top), group_bottom));
            }
            // One line joins the staves of all tracks at the system's (or piece's) start.
            if multi && let Some(joined) = joined {
                draw_system_join(joined, system_bracket, left, fonts, &mut ops);
            }
        }
        let line_width: f32 = plan
            .measures
            .clone()
            .filter_map(|index| widths.get(index))
            .map(|width| width.fixed + width.stretchable * plan.stretch)
            .sum();
        rightmost = rightmost.max(x + line_width);
    }
    let links = ops.len();
    for (part, drawn) in parts.iter().zip(&drawn) {
        draw_barline_links(part, drawn, &mut ops);
    }
    if let Some(part) = parts.first() {
        crate::measure::settle_links(&mut ops, links, &part.ctx);
    }
    crate::measure::level_octaves(&mut ops);
    if let Some(part) = parts.first() {
        crate::measure::numbers_over_octaves(&mut ops, &part.ctx);
    }

    let width = if options.single_line {
        rightmost + options.margin_right
    } else {
        options.page_width
    };
    let (pages, height) = if placement.pages.is_empty() {
        let height = bottom + options.margin_bottom;
        (
            vec![Rect {
                origin: Point::new(0.0, 0.0),
                width,
                height,
            }],
            height,
        )
    } else {
        decor.draw(&placement.pages, options, fonts, &mut ops);
        let height = placement
            .pages
            .last()
            .map_or(0.0, |page| page.origin.y + page.height);
        (placement.pages, height)
    };

    for drawn in &mut drawn {
        marks.append(&mut drawn.marks);
    }
    // Only the layout arranger's lines: others are as the file or the screen has them.
    let crowded_notes: Vec<CrowdedNotes> = if sections.is_empty() {
        Vec::new()
    } else {
        parts
            .iter()
            .zip(&drawn)
            .flat_map(|(part, drawn)| crowded_notes(part, drawn))
            .collect()
    };
    let crowded = arrange::crowded_bars(&plans, fewer, &crowded_notes);
    let movable = parts.first().map_or_else(Vec::new, |part| {
        let bar = |track, staff, measure| {
            parts
                .iter()
                .zip(&drawn)
                .filter(|(part, _)| part.track == track && part.staff == staff)
                .find_map(|(part, drawn)| {
                    let bar = drawn.places.measure(measure)?;
                    let staves = gscore_model::TrackStaves::from_flags(
                        part.ctx.notation.is_some(),
                        part.show_tab,
                        part.show_slash,
                    );
                    Some((bar, drawn.places.systems.get(bar.system)?, staves))
                })
        };
        crate::movable::place(&mut ops, &mut marks, song, bar, &part.ctx)
    });
    let tracks: Vec<TrackPlaces> = parts
        .iter()
        .zip(drawn)
        .map(|(part, drawn)| TrackPlaces {
            track: part.track,
            staff: part.staff,
            places: Places {
                staff: part.staff,
                ..drawn.places
            },
        })
        .collect();
    let places = tracks
        .iter()
        .find(|t| t.track == primary && t.staff.get() == 0)
        .or_else(|| tracks.iter().find(|t| t.track == primary))
        .or(tracks.first())
        .map(|t| t.places.clone())
        .unwrap_or_default();
    if options.highlights {
        crate::highlights::lay_under(&mut ops, song, &tracks);
    } else {
        crate::highlights::leave_out(&mut ops);
    }
    Ok(Layout {
        width,
        height,
        pages,
        ops,
        places,
        tracks,
        header_texts,
        marks,
        movable,
        crowded,
        crowded_notes,
        lines,
    })
}
