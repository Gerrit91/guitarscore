//! One track of a score, set up for layout: its staves, its measures and marks, and
//! what a system needs to know about it (the room before its first measure, how far its
//! notes reach beyond its staves, its name in the margin).

use std::sync::Arc;

use gscore_model::{
    ArrangedSection, LyricPlace, LyricSyllable, Song, StaffIndex, TabRhythm, TrackIndex, TrackView,
    VoiceIndex,
};

use super::NAME_SIZE;
use crate::marks::{LYRIC_LINE, MeasureMarks};
use crate::measure::MeasureLayout;
use crate::notation::{self, Clef, Notation};
use crate::staff::Staff;
use crate::{Context, Fonts, LayoutError, LayoutOptions, MeasureSource};

/// One staff of a track, in the score, set up for layout: its measures and marks, and what
/// a system needs to know about it (the room before its first measure, how far its notes
/// reach beyond its staves).
pub(super) struct Part<'a> {
    pub(super) track: TrackIndex,
    /// Which staff of the track this is (0 is the track's own).
    pub(super) staff: StaffIndex,
    /// The track seen through its staff: its measures, strings, tuning and capo.
    pub(super) view: TrackView<'a>,
    pub(super) ctx: Context<'a>,
    pub(super) show_tab: bool,
    /// Whether a slash-notation staff is shown above the other staves.
    pub(super) show_slash: bool,
    pub(super) measures: Vec<Arc<MeasureLayout>>,
    pub(super) marks: Vec<MeasureMarks>,
    /// The lyric syllables of each measure, in measure order (the track's, kept on its
    /// first staff).
    pub(super) lyrics: Vec<Vec<LyricSyllable>>,
    /// From the top staff's top line to the tab's at the least (0 without notation): the
    /// gap between the staves grows in a system whose low notes or dynamics need it.
    tab_offset: f32,
}

/// Room between the lowest note of the notation staff and the tab's top line, for what
/// is written just above the tab (bends, the tab's own marks).
const NOTES_ABOVE_TAB: f32 = 2.0;
/// Room between the lowest note of the notation staff and a vibrato over a bend.
const VIBRATO_CLEARANCE: f32 = 0.5;
/// Lyrics: the gap between the ink above and the first line's text, the distance between
/// two lines, and how far below its line's top a syllable's baseline is.
const LYRIC_GAP: f32 = 0.4;
const LYRIC_BASELINE: f32 = 1.1;
/// Between the lyrics and the tab below them (room for the tab's high fret numbers).
const LYRICS_ABOVE_TAB: f32 = 1.2;
/// Between the lyrics' last line and the marks above the tab.
const LYRICS_ABOVE_TAB_MARKS: f32 = 0.2;

/// The slash staff's height: one line in the middle of a five-line staff's room, so its
/// slashes, stems and rests sit as on a notation staff.
const SLASH_HEIGHT: f32 = 4.0;
/// Room between the slash staff's room and what the staff below it reaches up to.
const SLASH_GAP: f32 = 3.0;
/// How far the slash staff's stems and beams reach above its room.
const SLASH_REACH: f32 = 1.5;

/// The key signature a part shows where the song has `song_key`: its instrument's on the
/// notation staff, the song's on a tab alone (a tab says where to play, not what is read).
pub(super) fn shown_key(ctx: &Context<'_>, song_key: i8) -> i8 {
    ctx.notation
        .map_or(song_key, |notation| notation.track.shown_key(song_key))
}

impl<'a> Part<'a> {
    pub(super) fn new(
        song: &'a Song,
        track: TrackIndex,
        staff: StaffIndex,
        options: &'a LayoutOptions,
        fonts: &'a Fonts,
        sections: &[ArrangedSection],
        measure_layout: &mut MeasureSource<'_>,
    ) -> Result<Self, LayoutError> {
        let track_view = song.track(track).ok_or(LayoutError::NoSuchTrack(track))?;
        let view = track_view
            .on_staff(staff)
            .ok_or(LayoutError::NoSuchStaff(track, staff))?;
        let staves = options.staves_of(&track_view);
        // Drums are always written on a percussion staff. Their "frets" are MIDI drum
        // notes; the track's tablature switch adds a drum tab that shows them, as Guitar
        // Pro does. Each staff of a grand staff has the kinds the track shows.
        let drums = view.is_percussion();
        let notation = if drums || (options.notation && staves.notation()) {
            Notation::for_track(view)?
        } else {
            None
        };
        // Slash notation is a staff of its own, with or without notation and tab. Drums
        // already have their percussion staff.
        let slash = !drums && staves.slash();
        // A track showing neither notation nor slash always keeps its tab.
        let show_tab = staves.tablature() || (!drums && notation.is_none() && !slash);
        let ctx = Context {
            options,
            fonts,
            staff: Staff::new(view.string_count(), options.tab_line_spacing),
            notation,
            slash,
            show_tab,
        };
        let mut measures = Vec::with_capacity(view.measures().len());
        // Lyrics belong to the track: they are written under its first staff only.
        let mut lyrics: Vec<Vec<LyricSyllable>> = vec![Vec::new(); view.measures().len()];
        if staff.get() == 0 && options.lyrics != LyricPlace::Hidden {
            for syllable in song.lyric_syllables(track) {
                if let Some(slot) = lyrics.get_mut(syllable.measure.get()) {
                    slot.push(syllable);
                }
            }
        }
        let mut previous_signature = None;
        let mut previous_key = None;
        let mut previous_clef = None;
        let mut previous_free = false;
        // The bends tied notes hold into each measure (see `measure::held_into_next`).
        let mut held: crate::measure::HeldIn = Default::default();
        let all: Vec<_> = view.measures().collect();
        let dynamics_of = options.dynamics_of.map(|voice| {
            let used = all.iter().any(|bar| bar.voice(voice).is_some());
            if used { voice } else { VoiceIndex::new(0) }
        });
        let mut tab_voices = options.tab_voices;
        // The usual places write the first voice's rhythm in every bar.
        if tab_voices != TabRhythm::USUAL {
            for (voice, place) in tab_voices.iter_mut().enumerate() {
                let plays = |bar: &gscore_model::MeasureView<'_>| {
                    let voice = bar.voice(VoiceIndex::new(voice));
                    voice.is_some_and(|voice| voice.beats().any(|beat| beat.notes().len() > 0))
                };
                if !all.iter().any(plays) {
                    *place = TabRhythm::Hidden;
                }
            }
        }
        for (number, &measure) in all.iter().enumerate() {
            let signature = measure.time_signature()?;
            let free_time = song.free_time(measure.index()).unwrap_or(false);
            // Where free time starts, its signature is written in parentheses even when it
            // did not change. Bars inside a free-time run do not repeat it, and the bar after
            // the run does not either (as Guitar Pro prints it).
            let show = previous_signature != Some(signature) || (free_time && !previous_free);
            previous_free = free_time;
            let song_key = song.key_signature(measure.index()).map_or(0, |key| key.key);
            let key = shown_key(&ctx, song_key);
            let clef = match ctx.notation {
                Some(notation) if notation.clef != Clef::Percussion => {
                    measure.clef().map_or(notation.clef, notation::clef_of)
                }
                Some(notation) => notation.clef,
                None => Clef::Treble,
            };
            measures.push(measure_layout(
                track,
                staff,
                measure,
                crate::measure::BarContext {
                    show_time_signature: show,
                    free_time,
                    key,
                    previous_key,
                    song_key,
                    clef,
                    previous_clef,
                    held_in: held,
                    length: song
                        .bar_length(measure.index())
                        .unwrap_or(signature.measure_length()),
                    beam_groups: song.beam_groups(measure.index()),
                    dynamics_of,
                    tab_voices,
                    spacing: crate::arrange::spacing_at(sections, measure.index(), options),
                },
                &ctx,
            )?);
            held = crate::measure::held_into_next(
                measure,
                held,
                all.get(number.saturating_add(1)).copied(),
            );
            previous_signature = Some(signature);
            previous_key = Some(key);
            previous_clef = Some(clef);
        }
        let notation_staff = notation::staff();
        // With notation, the tab sits below the notation staff and the gap between them.
        let tab_offset = if ctx.notation.is_some() {
            notation_staff.height() + options.notation_gap
        } else {
            0.0
        };
        Ok(Part {
            track,
            staff,
            view,
            ctx,
            show_tab,
            show_slash: slash,
            measures,
            marks: Vec::new(),
            lyrics,
            tab_offset,
        })
    }

    /// From the top staff's top line (the slash staff's, when shown) to the notation
    /// staff's (or without notation, the tab's) in a system of `measures`: 0 without a
    /// slash staff; else the slash staff, the gap and what the notes below reach above
    /// their staff.
    pub(super) fn below_slash(&self, measures: std::ops::Range<usize>) -> f32 {
        if !self.show_slash || (self.ctx.notation.is_none() && !self.show_tab) {
            return 0.0;
        }
        let notes_above = if self.ctx.notation.is_some() {
            self.notation_reach(measures).0
        } else {
            0.0
        };
        SLASH_HEIGHT + SLASH_GAP + notes_above
    }

    /// From the top staff's top line to the tab's in a system of `measures`: below the
    /// slash staff, the notation staff and the gap between notation and tab, which is the
    /// options' gap or more where the notes hang lower or a dynamic under them needs room
    /// above the tab.
    pub(super) fn tab_offset(&self, measures: std::ops::Range<usize>) -> f32 {
        let slash = self.below_slash(measures.clone());
        if self.ctx.notation.is_none() || !self.show_tab {
            return slash + self.tab_offset;
        }
        let notation_height = notation::staff().height();
        let gap = self.tab_offset - notation_height;
        let layouts = self.measures.get(measures.clone()).unwrap_or_default();
        let marks = self.marks.get(measures.clone()).unwrap_or_default();
        let rise = self.rhythm_rise(measures.clone());
        let needed = layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| {
                let tab_marks = self.tab_marks_reach(layout, rise > 0.0);
                let above_tab = NOTES_ABOVE_TAB.max(tab_marks + VIBRATO_CLEARANCE);
                // The notes as drawn: a beam may hang lower than its stems' own length.
                let notes = layout.notation_ink_depth(true, &self.ctx) + above_tab;
                // A dynamic's letters hang a little below its baseline.
                const DYNAMIC_OVER_TAB_MARKS: f32 = 0.7;
                let dynamics = marks.get(index).map_or(0.0, |marks| {
                    crate::marks::dynamics_depth(layout, marks, &self.ctx)
                        + crate::marks::DYNAMIC_ABOVE_TAB.max(tab_marks + DYNAMIC_OVER_TAB_MARKS)
                });
                notes.max(dynamics) + rise
            })
            .fold(gap, f32::max);
        // Lyrics sit between the notation and the tab, below the notes and dynamics.
        let lines = self.lyric_lines(measures.clone());
        let needed = if lines == 0 {
            needed
        } else {
            let tab_marks = layouts
                .iter()
                .map(|layout| self.tab_marks_reach(layout, rise > 0.0))
                .fold(0.0, f32::max);
            let lyrics = self.ink_below_notation(measures)
                + LYRIC_GAP
                + LYRIC_LINE * lines as f32
                + LYRICS_ABOVE_TAB.max(tab_marks + LYRICS_ABOVE_TAB_MARKS)
                + rise;
            needed.max(lyrics)
        };
        slash + notation_height + needed
    }

    /// How far the tab's own marks reach above it: its lane marks (a tap, a trill, "P.H.",
    /// stacked), a whammy line's amounts, a vibrato over a bend. Over a `rhythm` above the
    /// tab its bends use up the usual gap's slack.
    fn tab_marks_reach(&self, layout: &MeasureLayout, rhythm: bool) -> f32 {
        let marks = layout
            .lane_stack_reach(&self.ctx)
            .max(layout.whammy_reach())
            .max(layout.settled_reach(true, &self.ctx).1)
            .max(if layout.has_vibrato_over_bend() {
                crate::ornaments::BENT_VIBRATO_REACH
            } else {
                0.0
            });
        if rhythm {
            marks.max(layout.tab_lane_reach(&self.ctx))
        } else {
            marks
        }
    }

    /// Whether the lyrics go between the notation and the tab (both shown), not under the
    /// lowest staff.
    fn lyrics_between_staves(&self) -> bool {
        self.ctx.notation.is_some() && self.show_tab
    }

    /// How far the notes and dynamics of `measures` reach below the notation staff.
    /// How far a notation-only staff's P.M. and let ring rows go down in a system of
    /// `measures` to clear the notes of every bar that has them (0 with a tab).
    pub(super) fn under_drop(&self, measures: std::ops::Range<usize>) -> f32 {
        if self.show_tab || self.ctx.notation.is_none() {
            return 0.0;
        }
        self.measures
            .get(measures)
            .unwrap_or_default()
            .iter()
            .map(|layout| layout.notation_lanes_drop(&self.ctx))
            .fold(0.0, f32::max)
    }

    fn ink_below_notation(&self, measures: std::ops::Range<usize>) -> f32 {
        let drop = self.under_drop(measures.clone());
        let layouts = self.measures.get(measures.clone()).unwrap_or_default();
        let marks = self.marks.get(measures).unwrap_or_default();
        layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| {
                // The depth is a dynamic's baseline: its letters hang below it.
                const DYNAMIC_DESCENT: f32 = 1.0;
                let dynamics = marks.get(index).map_or(0.0, |marks| {
                    let depth = crate::marks::dynamics_depth(layout, marks, &self.ctx);
                    if self.show_tab || depth <= 0.0 {
                        depth
                    } else {
                        crate::marks::depth_past_lanes(layout, depth, drop)
                    }
                });
                let dynamics = if dynamics > 0.0 {
                    dynamics + DYNAMIC_DESCENT
                } else {
                    0.0
                };
                let reach = layout.notation_reach(true).1.max(dynamics);
                // Without a tab, the P.M. and let ring rows hang under the notation too.
                if self.show_tab {
                    reach
                } else {
                    reach.max(layout.notation_lanes_depth(drop))
                }
            })
            .fold(0.0, f32::max)
    }

    /// The baseline of lyric line `line` in a system of `measures`, below its top staff's
    /// top line: under the notation (above the tab) when both are shown, else under the
    /// lowest staff.
    pub(super) fn lyric_baseline(&self, measures: std::ops::Range<usize>, line: u8) -> f32 {
        let start = if self.lyrics_between_staves() {
            self.below_slash(measures.clone())
                + notation::staff().height()
                + self.ink_below_notation(measures)
        } else {
            self.lowest_staff_bottom(measures.clone()) + self.ink_below_lowest(measures)
        };
        start + LYRIC_GAP + LYRIC_BASELINE + LYRIC_LINE * f32::from(line)
    }

    /// From the top staff's top line to the lowest staff's bottom line, without lyrics.
    fn lowest_staff_bottom(&self, measures: std::ops::Range<usize>) -> f32 {
        if self.show_tab {
            self.tab_offset(measures) + self.ctx.staff.height()
        } else if self.ctx.notation.is_some() {
            self.below_slash(measures) + notation::staff().height()
        } else {
            SLASH_HEIGHT
        }
    }

    /// How far the ink under the lowest staff reaches below it, when the lyrics go there.
    pub(super) fn ink_below_lowest(&self, measures: std::ops::Range<usize>) -> f32 {
        if !self.show_tab {
            // Notation only: the notes and dynamics under it.
            return if self.ctx.notation.is_some() {
                self.ink_below_notation(measures)
            } else {
                0.0
            };
        }
        let layouts = self.measures.get(measures.clone()).unwrap_or_default();
        let marks = self.marks.get(measures).unwrap_or_default();
        let empty = MeasureMarks::default();
        layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| {
                crate::marks::below_tab_depth(
                    layout,
                    marks.get(index).unwrap_or(&empty),
                    self.ctx.notation.is_some(),
                    &self.ctx,
                )
            })
            .fold(0.0, f32::max)
    }

    /// Whether the lyrics go above the staves.
    pub(super) fn lyrics_above(&self) -> bool {
        self.ctx.options.lyrics == LyricPlace::Above
    }

    /// The number of lyric lines above the staves in `measures`.
    pub(super) fn lyric_lines_above(&self, measures: std::ops::Range<usize>) -> usize {
        if self.lyrics_above() {
            self.all_lyric_lines(measures)
        } else {
            0
        }
    }

    /// The number of lyric lines below or between the staves in `measures`.
    fn lyric_lines(&self, measures: std::ops::Range<usize>) -> usize {
        if self.lyrics_above() {
            0
        } else {
            self.all_lyric_lines(measures)
        }
    }

    /// The number of lyric lines in `measures` (up to the last one used).
    fn all_lyric_lines(&self, measures: std::ops::Range<usize>) -> usize {
        self.lyrics
            .get(measures)
            .unwrap_or_default()
            .iter()
            .flatten()
            .map(|syllable| usize::from(syllable.line).saturating_add(1))
            .max()
            .unwrap_or(0)
    }

    /// From the top staff's top line to the lowest staff's bottom line, in a system of
    /// `measures`, with the lyrics under it when they go there.
    pub(super) fn staves_height(&self, measures: std::ops::Range<usize>) -> f32 {
        if self.has_pedal(measures.clone()) {
            return self.pedal_top(measures) + crate::marks::pedal::ROW;
        }
        let staves = self.lowest_staff_bottom(measures.clone());
        let lines = self.lyric_lines(measures.clone());
        if lines == 0 || self.lyrics_between_staves() {
            // The rhythm under a tab without notation takes room before what follows.
            let rhythm = if self.show_tab {
                self.measures
                    .get(measures)
                    .unwrap_or_default()
                    .iter()
                    .map(|layout| layout.rhythm_depth())
                    .fold(0.0, f32::max)
            } else {
                0.0
            };
            staves + rhythm
        } else {
            staves + self.ink_below_lowest(measures) + LYRIC_GAP + LYRIC_LINE * lines as f32
        }
    }

    /// Whether the sustain pedal is held somewhere in `measures`.
    fn has_pedal(&self, measures: std::ops::Range<usize>) -> bool {
        let marks = self.marks.get(measures).unwrap_or_default();
        marks.iter().any(|marks| !marks.pedals.is_empty())
    }

    /// The top of the sustain pedal's row: under the lowest staff's ink and its lyrics.
    fn pedal_top(&self, measures: std::ops::Range<usize>) -> f32 {
        let ink =
            self.lowest_staff_bottom(measures.clone()) + self.ink_below_lowest(measures.clone());
        let lines = self.lyric_lines(measures);
        if lines == 0 || self.lyrics_between_staves() {
            ink
        } else {
            ink + LYRIC_GAP + LYRIC_LINE * lines as f32
        }
    }

    /// The baseline of the sustain pedal's signs in a system of `measures`, below its top
    /// staff's top line.
    pub(super) fn pedal_baseline(&self, measures: std::ops::Range<usize>) -> f32 {
        self.pedal_top(measures) + crate::marks::pedal::BASELINE
    }

    /// How many staff rows this part draws in a system: standard notation, the tablature and
    /// slash notation can each be on (a track with extra stored staves draws one row per
    /// staff instead).
    pub(super) fn row_count(&self) -> usize {
        usize::from(self.ctx.notation.is_some())
            .saturating_add(usize::from(self.show_tab))
            .saturating_add(usize::from(self.show_slash))
    }

    /// Where the line joining this staff's staves at the start of a system begins, below
    /// the part's top: at the topmost staff's top line (the slash staff's frame reaches a
    /// space above its line).
    pub(super) fn join_top(&self, top: f32, measures: std::ops::Range<usize>) -> f32 {
        if self.show_slash {
            top + notation::staff().line_y(1)
        } else if self.ctx.notation.is_some() {
            top + self.below_slash(measures)
        } else {
            top + self.tab_offset(measures)
        }
    }

    /// Where it ends: the bottom line of the lowest staff.
    pub(super) fn join_bottom(&self, top: f32, measures: std::ops::Range<usize>) -> f32 {
        let notation_staff = notation::staff();
        if self.show_tab {
            top + self.tab_offset(measures) + self.ctx.staff.height()
        } else if self.ctx.notation.is_some() {
            top + self.below_slash(measures) + notation_staff.height()
        } else {
            // The slash staff is one line in the middle of a five-line staff's room; the
            // frame its barlines use reaches a space above and below the line.
            let frame = Staff::new(3, notation_staff.spacing());
            top + notation_staff.line_y(1) + frame.height()
        }
    }

    /// The top and bottom line of each of its rows as their barlines have them, the highest
    /// first: slashes, notation, tab.
    pub(super) fn rows(&self, top: f32, measures: std::ops::Range<usize>) -> Vec<(f32, f32)> {
        let notation_staff = notation::staff();
        let mut rows = Vec::new();
        if self.show_slash {
            let frame = Staff::new(3, notation_staff.spacing());
            let line = top + notation_staff.line_y(1);
            rows.push((line, line + frame.height()));
        }
        if self.ctx.notation.is_some() {
            let line = top + self.below_slash(measures.clone());
            rows.push((line, line + notation_staff.height()));
        }
        if self.show_tab {
            let line = top + self.tab_offset(measures);
            rows.push((line, line + self.ctx.staff.height()));
        }
        rows
    }

    /// The room a system starting with measure `index` needs before its first measure:
    /// the clef, and the key signature when the measure does not draw one of its own.
    pub(super) fn prefix(&self, index: usize, song_key: i8) -> f32 {
        let ctx = &self.ctx;
        let key = shown_key(ctx, song_key);
        let drawn_by_measure = self
            .measures
            .get(index)
            .is_some_and(|measure| measure.has_key_signature());
        let clef = self
            .measures
            .get(index)
            .map_or(Clef::Treble, |measure| measure.clef());
        let notation_prefix = ctx.notation.map_or(0.0, |_| {
            if drawn_by_measure {
                notation::key_start_width(clef, ctx)
            } else {
                notation::prefix_width(clef, key, false, ctx)
            }
        });
        let tab_prefix = if self.show_tab {
            if ctx.notation.is_some() {
                // With a notation staff, the key signature is written there only.
                ctx.staff.prefix_width(&ctx.fonts.music)
            } else {
                notation::tab_prefix_width(key, drawn_by_measure, ctx)
            }
        } else {
            0.0
        };
        // A slash staff has no clef or key signature (as Guitar Pro writes it); alone, it
        // only needs a little room before the first measure.
        let slash_prefix = if self.show_slash {
            notation::SLASH_PREFIX
        } else {
            0.0
        };
        // A tie arriving from the line before needs room for its incoming arc.
        let tie_in = if self
            .measures
            .get(index)
            .is_some_and(|measure| measure.starts_with_tie())
        {
            crate::measure::TIE_IN_ROOM
        } else {
            0.0
        };
        notation_prefix.max(tab_prefix).max(slash_prefix) + tie_in
    }

    /// How far `measures` reach above the top staff (the slash staff's stems, or the
    /// notation's notes) and below the notation staff (0 without notation).
    pub(super) fn reach(&self, measures: std::ops::Range<usize>) -> (f32, f32) {
        let (above, below) = self.notation_reach(measures.clone());
        if self.show_slash {
            (SLASH_REACH, below)
        } else if self.ctx.notation.is_none() && self.show_tab {
            // A tab on top: its lanes' marks (vibrato, trill, bends) stand above it.
            let rise = self.rhythm_rise(measures.clone());
            let lanes = self
                .measures
                .get(measures)
                .unwrap_or_default()
                .iter()
                .map(|measure| {
                    let lifted = measure.settled_reach(true, &self.ctx).1;
                    measure.tab_lane_reach(&self.ctx).max(lifted)
                })
                .fold(0.0_f32, f32::max);
            (above.max(lanes + rise), below)
        } else {
            (above, below)
        }
    }

    /// How far the rhythm over the tab reaches above it in a system of `measures` (0 where
    /// none goes there): the tab's own marks start above it.
    pub(super) fn rhythm_rise(&self, measures: std::ops::Range<usize>) -> f32 {
        if !self.show_tab {
            return 0.0;
        }
        let measures = self.measures.get(measures).unwrap_or_default();
        let rises = measures.iter().map(|measure| measure.rhythm_rise());
        rises.fold(0.0, f32::max)
    }

    /// [`Self::rhythm_rise`] where the tab is the top staff, whose rows go above it.
    pub(super) fn top_rise(&self, measures: std::ops::Range<usize>) -> f32 {
        if self.show_slash || self.ctx.notation.is_some() {
            return 0.0;
        }
        self.rhythm_rise(measures)
    }

    /// How far the measure numbers over the top staff reach where high notes lift them.
    pub(super) fn number_reach(&self, measures: std::ops::Range<usize>) -> f32 {
        if self.show_slash || self.ctx.notation.is_none() {
            return 0.0;
        }
        let measures = self.measures.get(measures).unwrap_or_default();
        measures
            .iter()
            .map(|measure| measure.lifted_number_reach())
            .fold(0.0, f32::max)
    }

    /// How far the notation of `measures` reaches above and below the notation staff (0
    /// without notation).
    fn notation_reach(&self, measures: std::ops::Range<usize>) -> (f32, f32) {
        if self.ctx.notation.is_none() {
            return (0.0, 0.0);
        }
        /// A beam this little over the notes' own reach is within the marks' clearance.
        const WITHIN_CLEARANCE: f32 = 0.05;
        let measures = self.measures.get(measures).unwrap_or_default();
        let (above, below) = measures
            .iter()
            // A tuplet's bracket and number stand beyond the notes too.
            .map(|measure| {
                let (above, below) = measure.notation_reach(self.show_tab);
                let (tuplet_above, tuplet_below) = measure.tuplet_reach();
                let lifted = measure.settled_reach(self.show_tab, &self.ctx).0;
                (above.max(tuplet_above).max(lifted), below.max(tuplet_below))
            })
            .fold((0.0_f32, 0.0_f32), |(a, b), (above, below)| {
                (a.max(above), b.max(below))
            });
        // A beam may stand higher than its notes' own stems.
        let beams = measures
            .iter()
            .map(|measure| {
                let beams = measure.beams_height(self.show_tab, &self.ctx);
                // A hammer-on's letter stands over the beam.
                if beams > 0.0 {
                    beams + measure.letter_over_beams()
                } else {
                    beams
                }
            })
            .fold(0.0_f32, f32::max);
        if beams > above + WITHIN_CLEARANCE {
            (beams, below)
        } else {
            (above, below)
        }
    }

    /// Whether any of `measures` holds a note (a staff that is only rests is empty).
    pub(super) fn has_notes(&self, measures: std::ops::Range<usize>) -> bool {
        self.measures
            .get(measures)
            .unwrap_or_default()
            .iter()
            .any(|measure| measure.has_notes())
    }

    /// The name written before the track's staves in each system, reading upwards: the
    /// short name (else the name), cut with "…" to fit `room` (the staves' height); empty
    /// when not even one letter fits.
    pub(super) fn margin_name(&self, room: f32) -> String {
        let short = self.view.short_name().trim();
        let name = if short.is_empty() {
            self.view.name().trim()
        } else {
            short
        };
        let width = |text: &str| self.ctx.fonts.text.width(text, NAME_SIZE);
        if width(name) <= room {
            return name.to_owned();
        }
        let chars: Vec<char> = name.chars().collect();
        (1..chars.len())
            .rev()
            .map(|keep| {
                let mut cut: String = chars.iter().take(keep).collect();
                cut.push('…');
                cut
            })
            .find(|cut| width(cut) <= room)
            .unwrap_or_default()
    }
}
