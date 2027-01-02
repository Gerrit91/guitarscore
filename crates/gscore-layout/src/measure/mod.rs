//! One measure laid out on its own: its time signature (if shown) and its beat columns.
//!
//! A [`MeasureLayout`] depends only on the measure, whether it shows its time signature,
//! and the settings, never on where it ends up. That makes it the unit to cache per measure
//! and document revision once editing needs fast relayout (M8); placing measures into
//! systems only chooses an x position and a stretch factor.

mod align;
mod columns;
mod draw;
mod effects;
mod gaps;
mod grace_marks;
mod graces;
mod held_bends;
mod octaves;
pub(crate) use held_bends::{HeldIn, HeldStarts, ReleaseSpan, held_into_next, string_bit};
mod raise;
mod rest_run;
mod settle;

pub(crate) use align::align;
pub(crate) use draw::{TIE_IN_ROOM, draw_barline_links};
pub(crate) use effects::UnderJoins;
pub(crate) use raise::raise;
pub(crate) use settle::{
    is_notehead, level_octaves, mark_area, move_op, numbers_over_octaves, settle_links,
};

use gscore_model::{
    BeatIndex, BeatView, Duration, Dynamic, MeasureIndex, MeasureView, TabRhythm, TimeSignature,
    VoiceIndex,
};

use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point};
use crate::error::LayoutError;
use crate::glyph::Glyph;
use crate::notation::{self, BeamPlan, KeySigLayout, Notation, NotationItem};
use crate::options::{NoteSpacing, Spacing};
use crate::ornaments::{self, ColumnMarks, Fret};

use columns::{as_f64, beat_length, beat_starts, column_items};
use graces::Grace;
pub(crate) use rest_run::{RestRun, RunEnd};

/// What a measure's layout depends on besides the measure itself, from the bars around it
/// and the song.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct BarContext {
    /// It starts the piece or changes the time signature.
    pub(crate) show_time_signature: bool,
    pub(crate) free_time: bool,
    /// The staff's key here, and before: a change is written at the measure's start.
    pub(crate) key: i8,
    pub(crate) previous_key: Option<i8>,
    /// The song's key here (the staff of a transposing instrument has another).
    pub(crate) song_key: i8,
    /// The clef here, and before.
    pub(crate) clef: notation::Clef,
    pub(crate) previous_clef: Option<notation::Clef>,
    /// The bends tied notes hold into it.
    pub(crate) held_in: HeldIn,
    /// How long it is: its time signature's length, or less for a pickup bar.
    pub(crate) length: Duration,
    /// How many eighths its beams join, group by group; empty: beat by beat.
    pub(crate) beam_groups: Vec<u8>,
    /// The voice whose dynamics and hairpins are written (see
    /// [`crate::LayoutOptions::dynamics_of`]).
    pub(crate) dynamics_of: Option<VoiceIndex>,
    /// Where the tab writes the rhythm of voices 1 to 4; a voice the staff never uses is
    /// hidden.
    pub(crate) tab_voices: [TabRhythm; 4],
    /// How much room its notes get.
    pub(crate) spacing: NoteSpacing,
}

/// Space before and after a time signature.
const TIME_SIG_PAD: (f32, f32) = (0.8, 0.6);
/// How close a column moved in Guitar Pro's design mode may come to the one before it, in
/// staff spaces: a safety net for odd values, never reached by dragging.
const MIN_COLUMN_GAP: f32 = 0.2;
/// Extra room on each side for the parentheses of a free-time signature.
const FREE_TIME_PAD: f32 = 0.55;
/// How much of the staff height a time signature covers.
const TIME_SIG_HEIGHT_RATIO: f32 = 0.7;
/// Smallest space between the start of a measure and its first beat.
pub(crate) const MIN_LEAD: f32 = 1.5;
/// The lowest notehead (a staff position: 9 is the space over the top line) that reaches
/// the measure number at the bar's start, and the gap a first note keeps from the number.
const NUMBER_CLASH_POSITION: i32 = 9;
const NUMBER_GAP: f32 = 0.6;

/// The width of fret text (a number, a tie's parentheses, a dead note's `x`) at `size`,
/// measured in the font the options set fret numbers in.
pub(crate) fn fret_text_width(text: &str, size: f32, ctx: &Context<'_>) -> f32 {
    if ctx.options.fret_bold {
        crate::pdf::bold_text_width(text, size)
    } else {
        ctx.fonts.text.width(text, size)
    }
}
/// The row of tuplet brackets over the rhythm over a tab.
pub(crate) const TUPLETS_OVER_TAB: f32 = 1.5;
/// Gap between a rest and its first dot.
const DOT_GAP: f32 = 0.3;
/// How far measure numbers sit above the staff (to its baseline).
const MEASURE_NUMBER_RISE: f32 = 0.8;
/// Half the width of a dead slapped beat's cross.
pub(crate) const DEAD_SLAP_HALF: f32 = 1.4;
/// Where a system's staves are: the tab's top line, and the notation staff's top line if
/// notation is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tops {
    pub(crate) tab: f32,
    pub(crate) notation: Option<f32>,
    /// The slash-notation staff's top line, if the track shows one.
    pub(crate) slash: Option<f32>,
    /// Whether the tab staff is drawn (a track may show notation only).
    pub(crate) show_tab: bool,
    /// Whether the measure number is written above the staves (only over a system's top
    /// track when several tracks are shown).
    pub(crate) numbers: bool,
    /// Where the bottom of the beat effects (pick strokes, tapping, fade-ins) goes.
    pub(crate) beat_bottom: f32,
    /// The line the ornament lanes (trill, vibrato, whammy) are measured up from: the tab's
    /// top line, or just below a notation-only staff's.
    pub(crate) lanes: f32,
    /// How far a notation-only staff's P.M. and let ring rows are moved down to clear the
    /// notes under it: one value for the whole system, so a run stays level.
    pub(crate) under_drop: f32,
    /// How far the tab's own marks move up for the rhythm over it: one value for the whole
    /// system, so they line up.
    pub(crate) rise: f32,
}

impl Tops {
    /// The topmost staff's top line, which marks and measure numbers go above: the slash
    /// staff's, else the notation staff's, else the tab's.
    pub(crate) fn top_line(&self) -> f32 {
        self.slash.or(self.notation).unwrap_or(self.tab)
    }

    /// How far what stands over the topmost staff moves up for the rhythm over a tab that is
    /// that staff.
    pub(crate) fn tab_only_rise(&self) -> f32 {
        if self.slash.is_none() && self.notation.is_none() {
            self.rise
        } else {
            0.0
        }
    }

    /// The line between the notation staff's ink and the tab's own marks.
    pub(crate) fn above_tab(&self) -> f32 {
        if self.notation.is_none() {
            return f32::MIN;
        }
        self.tab - self.rise - 0.5
    }
}

/// A measure, laid out independently of its position.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MeasureLayout {
    index: MeasureIndex,
    /// The clef this measure's notation staff uses.
    clef: notation::Clef,
    /// Whether the measure starts with a clef change (drawn before its key signature).
    clef_change: bool,
    /// How far a clef change stands out over the staff.
    clef_reach: f32,
    /// Room the clef change takes, including the gaps around it.
    clef_width: f32,
    /// The key signature when it changes here (or starts the score), on the staff that
    /// carries it.
    key_signature: Option<KeySigLayout>,
    /// The height of the measure number's digits, which a key signature standing out over
    /// the staff lifts.
    number_height: f32,
    /// The width of one of its digits.
    number_digit: f32,
    time_signature: Option<TimeSigLayout>,
    /// Free time: the measure's time signature is written in parentheses.
    free_time: bool,
    /// Guitar Pro's bar-repetition (simile) mark.
    simile: Option<gscore_model::SimileMark>,
    /// Room after the key signature, so the time signature lines up with other tracks'
    /// (0 on its own; set by [`align`]).
    signature_pad: f32,
    /// Fixed space from the measure start (after the signature changes) to the first column.
    lead: f32,
    /// A high first note that would stand on the measure number: a digit's width and the
    /// room the note takes left of its center, so the lead keeps the number free (worked
    /// out from the measure's number when it is laid out, which moves with inserted bars).
    number_room: Option<(f32, f32)>,
    columns: Vec<Column>,
    /// When the measure ends: the time signature's length, or the longest voice.
    end: Duration,
    /// Guitar Pro's design mode: the bar's width scale (1 at its natural width).
    scale: f32,
    /// How much room its notes get.
    note_spacing: NoteSpacing,
    /// Guitar Pro's design mode: room after the last column, in staff spaces. Lined up
    /// across tracks, another track's column moved after this one's last moves the barline
    /// (0 on its own; set by [`align`]).
    tail_spacing: f32,
    /// Its part in a multi-bar rest, if any (set by the score; see [`RestRun`]).
    rest_run: RestRun,
    /// How far the rhythm under the tab reaches below its bottom line, when the tab
    /// carries it (no notation or slash staff does); 0 otherwise.
    rhythm_depth: f32,
    /// How far it reaches above the tab's top line, with its tuplets, where a voice's rhythm
    /// goes there; 0 otherwise.
    rhythm_rise: f32,
    /// See [`BarContext::tab_voices`].
    tab_voices: [TabRhythm; 4],
}

/// A time signature as glyph rows, scaled to the staff.
#[derive(Debug, Clone, PartialEq)]
struct TimeSigLayout {
    numerator: Vec<Glyph>,
    denominator: Vec<Glyph>,
    scale: f32,
    /// Width including the padding around it.
    width: f32,
}

/// Everything that starts at the same time in a measure, across voices.
#[derive(Debug, Clone, PartialEq)]
struct Column {
    /// When the column starts in the measure.
    onset: Duration,
    /// Natural space from this column to the next one (or to the barline).
    space: f32,
    /// The least of it the notes need (no collisions): a squeezed line takes its columns
    /// down towards this, never below.
    floor: f32,
    /// Closer than this to the next column (or the barline) it reads badly.
    readable: f32,
    /// How far its music reaches left (grace notes included) and right of its center.
    ink: (f32, f32),
    items: Vec<Item>,
    /// Effects that belong to the beat rather than to one note.
    marks: ColumnMarks,
    /// What the notation staff shows here, per voice (first and second, ...).
    notation: Vec<Option<NotationItem>>,
    /// What the slash-notation staff shows here, per voice, if the track has one; for a
    /// tab without notation, the rhythm under the tab.
    slash: Vec<Option<NotationItem>>,
    /// How far the second and further voices move right to clear the first voice's
    /// noteheads when they share a staff position.
    notation_offset: f32,
    /// Quick grace notes drawn before the column's main note.
    graces: Vec<Grace>,
    /// Room the grace notes take, including the gap to the main note.
    grace_width: f32,
    /// How far the main note reaches left of the column's center (its accidentals
    /// included): the grace notes end there.
    main_left: f32,
    /// Where this column starts, for beaming.
    beat: notation::BeatSpot,
    /// The tuplet this column belongs to (`enters:times`), if any. The tab staff shows it
    /// when no notation staff is there to carry it.
    tuplet: Option<(u8, u8)>,
    /// The octave sign written at this column, if any.
    octave: Option<gscore_model::OctaveSign>,
    /// The chord diagram written at this column, if any.
    chord: Option<OwnDiagram>,
    /// The model beats that start here, as `(voice, beat)`.
    beats: Vec<(VoiceIndex, BeatIndex)>,
    /// Guitar Pro's beat text, written above the staff at this column.
    text: Option<String>,
    /// Guitar Pro's design mode: extra room before this column, in staff spaces (negative
    /// moves it left). Not stretched with the line, so a moved column stays put.
    spacing: f32,
    /// The dynamic of the first voice's beat (else another voice's), if it has notes.
    dynamic: Option<Dynamic>,
    /// The crescendo or decrescendo the first voice with one is under here (also between
    /// its beats, where only another voice has one).
    hairpin: Option<gscore_model::Hairpin>,
    /// The barre the first voice with one holds here.
    barre: Option<gscore_model::Barre>,
}

/// A chord diagram and the voice and beat it is written on.
pub(crate) type OwnDiagram = (VoiceIndex, BeatIndex, gscore_model::ChordDiagram);

/// The notes of one column and the effects that belong to its beat.
#[derive(Debug, Clone, PartialEq)]
struct ColumnData {
    items: Vec<Item>,
    marks: ColumnMarks,
    notation: Vec<Option<NotationItem>>,
    slash: Vec<Option<NotationItem>>,
    graces: Vec<Grace>,
    grace_width: f32,
    beat: notation::BeatSpot,
    tuplet: Option<(u8, u8)>,
    octave: Option<gscore_model::OctaveSign>,
    chord: Option<OwnDiagram>,
    beats: Vec<(VoiceIndex, BeatIndex)>,
    hairpin: Option<gscore_model::Hairpin>,
    barre: Option<gscore_model::Barre>,
    text: Option<String>,
    /// Guitar Pro's design mode: how far the column is moved from its natural place, in
    /// staff spaces (0 when it is not moved).
    spacing: Option<f32>,
}

/// One thing drawn in a column.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    /// A fret number (or `x`, `x`, ...) on a staff line (0 = top).
    Fret(Fret),
    /// A rest, centered on the staff.
    Rest {
        glyph: Glyph,
        dots: u8,
        voice: usize,
    },
}

impl Column {
    /// The voice all its notes are of; `None` without notes or with those of several.
    pub(crate) fn only_voice(&self) -> Option<usize> {
        let mut voices = self.frets().map(|fret| fret.voice);
        let first = voices.next()?;
        voices.all(|voice| voice == first).then_some(first)
    }

    /// The top of the column's grace notes on the notation staff (their up stems), below
    /// the staff's top line (negative above it); `None` without grace notes there.
    pub(crate) fn grace_top(&self) -> Option<f32> {
        /// The staff position of the top line.
        const TOP_LINE: i32 = 8;
        let high = self
            .graces
            .iter()
            .filter_map(|grace| grace.position)
            .max()?;
        Some(
            -(high.saturating_sub(TOP_LINE) as f32 / 2.0)
                - graces::STEM_LENGTH * graces::GRACE_SCALE,
        )
    }

    /// The column's fret numbers (its notes on the tab).
    pub(crate) fn frets(&self) -> impl Iterator<Item = &Fret> {
        self.items.iter().filter_map(|item| match item {
            Item::Fret(fret) => Some(fret),
            Item::Rest { .. } => None,
        })
    }

    /// Its space in a line stretched by `stretch`: at least 1 multiplies the space; below
    /// 1 (a squeezed line) only the room beyond the floor shrinks, by that factor; below 0
    /// (a measure that no page is wide enough for) the floor too, by what is missing.
    fn advance(&self, stretch: f32) -> f32 {
        if stretch >= 1.0 {
            self.space * stretch
        } else if stretch >= 0.0 {
            self.floor + (self.space - self.floor).max(0.0) * stretch
        } else {
            self.floor * (1.0 + stretch).max(0.0)
        }
    }
}

impl MeasureLayout {
    /// Locate a sound switch or tempo change, a share of the bar, on the actual beat columns.
    pub(crate) fn switch_x(&self, xs: &[f32], position: f32, right: f32) -> Option<f32> {
        let duration = as_f64(self.end);
        let target = f64::from(position) * duration;
        let next = self
            .columns
            .partition_point(|c| as_f64(c.onset) < target - duration * 0.00051);
        let end = self.columns.get(next).map_or(duration, |c| as_f64(c.onset));
        let x = xs.get(next).copied().unwrap_or(right);
        let Some(prev) = next.checked_sub(1) else {
            return Some(x);
        };
        let start = as_f64(self.columns.get(prev)?.onset);
        if end <= start || end - target <= duration * 0.00051 {
            return Some(x);
        }
        let left = *xs.get(prev)?;
        #[allow(clippy::cast_possible_truncation)]
        let share = ((target - start) / (end - start)).clamp(0.0, 1.0) as f32;
        Some(left + share * (x - left))
    }

    /// The measure it lays out.
    pub(crate) fn index(&self) -> MeasureIndex {
        self.index
    }

    /// How far the rhythm under the tab reaches below its bottom line (0 when the tab
    /// carries none): the rows under the tab start below it.
    pub(crate) fn rhythm_depth(&self) -> f32 {
        self.rhythm_depth
    }

    /// How far the rhythm over the tab, with its tuplets, reaches above its top line (0 when
    /// there is none): the tab's own marks start above it.
    pub(crate) fn rhythm_rise(&self) -> f32 {
        self.rhythm_rise
    }

    /// Whether the tab writes its tuplets under it: with the rhythm of the first voice that
    /// has one, or without notation.
    pub(crate) fn tuplets_below(&self, ctx: &Context<'_>) -> bool {
        ctx.tab_tuplets() && (!ctx.tab_rhythm() || self.tuplet_side() == TabRhythm::Below)
    }

    /// The side of the tab its rhythm's tuplets go to.
    pub(super) fn tuplet_side(&self) -> TabRhythm {
        let mut places = self.tab_voices.into_iter();
        places
            .find(|place| *place != TabRhythm::Hidden)
            .unwrap_or(TabRhythm::Hidden)
    }

    /// The voice whose rhythm is written on `side` of the tab: the first one there that
    /// plays in this bar (two rhythms on one side would run into each other).
    pub(super) fn rhythm_voice(&self, side: TabRhythm) -> Option<usize> {
        let placed = |voice: &usize| self.tab_voices.get(*voice) == Some(&side);
        let plays = |voice: &usize| {
            self.columns.iter().any(|column| {
                matches!(column.slash.get(*voice), Some(Some(NotationItem::Chord(_))))
            })
        };
        let mut voices = (0..self.tab_voices.len()).filter(placed);
        voices.clone().find(plays).or_else(|| voices.next())
    }

    /// `voice`'s rhythm, at `xs` (the columns' x), for the tab whose top line is at `top` to
    /// carry; with each item, where its stem starts: just under the column's lowest fret
    /// number, as Guitar Pro draws it, or with `up` just over its highest.
    pub(super) fn rhythm_plan(
        &self,
        voice: usize,
        up: bool,
        xs: &[f32],
        top: f32,
        ctx: &Context<'_>,
    ) -> (Vec<BeamPlan<'_>>, Vec<Option<f32>>) {
        /// Gap between a fret number and the stem under it.
        const UNDER_FRET: f32 = 0.3;
        let cap = ctx.fonts.text.cap_height * ctx.options.fret_size;
        self.columns
            .iter()
            .zip(xs)
            .filter_map(|(column, &x)| {
                let plan = BeamPlan {
                    x,
                    item: column.slash.get(voice)?.as_ref()?,
                    beat: column.beat,
                    grace_top: None,
                    grace_left: 0.0,
                };
                // An empty tie continuation writes no number to reach.
                let lines = column.items.iter().filter_map(|item| match item {
                    Item::Fret(fret) if !fret.text.is_empty() => Some(fret.line),
                    _ => None,
                });
                let away = cap / 2.0 + UNDER_FRET;
                let (line, away) = if up {
                    (lines.min(), -away)
                } else {
                    (lines.max(), away)
                };
                let reach = line.map(|line| top + ctx.staff.line_y(line) + away);
                Some((plan, reach))
            })
            .unzip()
    }

    /// The same layout for the measure now at `index` (it moved when a measure before it
    /// was inserted or removed).
    pub(crate) fn moved_to(&self, index: MeasureIndex) -> Self {
        MeasureLayout {
            index,
            ..self.clone()
        }
    }

    /// Lays out `measure`, `scale` times its natural width.
    pub(crate) fn new(
        measure: MeasureView<'_>,
        bar: &BarContext,
        scale: f32,
        ctx: &Context<'_>,
    ) -> Result<Self, LayoutError> {
        let &BarContext {
            show_time_signature,
            free_time,
            key,
            previous_key,
            song_key,
            clef,
            previous_clef,
            held_in,
            length,
            ref beam_groups,
            dynamics_of,
            tab_voices,
            spacing: note_spacing,
        } = bar;
        let spacing = ctx.options.spacing.with(note_spacing);
        // The staff's items and key signature are laid out in this measure's clef.
        let local;
        let ctx = match ctx.notation {
            Some(notation) => {
                local = Context {
                    notation: Some(Notation {
                        clef,
                        song_key,
                        ..notation
                    }),
                    ..*ctx
                };
                &local
            }
            None => ctx,
        };
        let signature = measure.time_signature()?;
        let time_signature =
            show_time_signature.then(|| TimeSigLayout::new(signature, free_time, ctx));
        // The key signature goes on the notation staff; a tab-only score shows it on the
        // tab staff. Drums have none.
        let key_signature = if previous_key == Some(key) {
            None
        } else {
            match ctx.notation {
                Some(notation) if notation.clef != notation::Clef::Percussion => {
                    KeySigLayout::change(notation.clef, previous_key.unwrap_or(0), key, false, ctx)
                }
                Some(_) => None,
                None => KeySigLayout::change(
                    notation::Clef::Treble,
                    previous_key.unwrap_or(0),
                    key,
                    true,
                    ctx,
                ),
            }
        };
        let starts = beat_starts(measure, length)?;
        let beat_length = as_f64(beat_length(signature)?);
        type Pending = (ColumnData, f32, Option<Dynamic>);
        let mut columns: Vec<Pending> = Vec::with_capacity(starts.onsets.len());
        // Each column's start, beside `columns`.
        let mut onsets: Vec<Duration> = Vec::with_capacity(starts.onsets.len());
        // The staff lines an earlier column of the measure draws a fret on (bit per line).
        let mut earlier_lines = 0_u32;
        // What each tied note holds of a bend before it (over the barline too).
        let mut held_bends = held_bends::HeldBends::new(held_in);
        // The hairpin each voice is under and the barre it holds, by voice.
        let mut hairpins = std::collections::BTreeMap::new();
        let mut barres = std::collections::BTreeMap::new();
        // The octave sign of the beat that sounds, with its voice.
        let mut under_octave: Option<(usize, gscore_model::OctaveSign)> = None;
        for (column_index, (onset, beats)) in starts.onsets.iter().enumerate() {
            let next = starts
                .onsets
                .range((std::ops::Bound::Excluded(onset), std::ops::Bound::Unbounded))
                .next()
                .map_or(starts.end, |(next, _)| *next);
            let length = next.checked_sub(*onset).map_or(0.0, as_f64);
            let plain: Vec<BeatView<'_>> = beats.iter().map(|&(_, beat)| beat).collect();
            let held = held_bends.column(beats);
            let mut data = column_items(beats, &held, earlier_lines, ctx, column_index == 0)?;
            if beats.iter().any(|(_, beat)| beat.has_timer())
                && let Some(time) = ctx.options.timers.text(measure.index(), *onset)
            {
                // In the row of the beat texts, before one on the same beat.
                data.text = Some(match data.text {
                    Some(text) => format!("{time}  {text}"),
                    None => time,
                });
            }
            // The strings an earlier column of this measure already draws: a tie there has
            // a curve to it (the tab's link reaches across rests), so its fret stays hidden.
            for item in &data.items {
                if let Item::Fret(fret) = item
                    && !fret.tie_destination
                    && !fret.text.is_empty()
                    && fret.line < 32
                {
                    earlier_lines |= 1_u32 << fret.line;
                }
            }
            // The shortest tuplet of the beats starting here; all normal beats of one
            // tuplet share it.
            data.tuplet = plain
                .iter()
                .filter(|beat| beat.kind() != gscore_model::BeatKind::Empty)
                .find_map(|beat| beat.note_value().ok()?.tuplet());
            let sign = |&(voice, beat): &(usize, BeatView<'_>)| Some((voice, beat.octave()?));
            // A beat of another voice that starts under a signed one is under its sign too.
            under_octave = beats.iter().find_map(sign).or_else(|| {
                under_octave.filter(|(own, _)| beats.iter().all(|(voice, _)| voice != own))
            });
            data.octave = under_octave.map(|(_, sign)| sign);
            data.chord = beats.iter().find_map(|&(voice, beat)| {
                let mut diagram = beat.chord_diagram()?;
                diagram.hide_grid |= !ctx.options.diagrams;
                Some((VoiceIndex::new(voice), beat.index(), diagram))
            });
            if let Some(notation) = &ctx.notation {
                data.notation = notation::column_items(beats, &held, notation, key)?;
            }
            // The slash staff's rhythm, or the tab's own when nothing else shows it.
            if ctx.slash || ctx.tab_rhythm() {
                data.slash = notation::slash_column_items(beats)?;
            }
            let voice_count = measure.voices().len();
            let mut group = 0_usize;
            for voice in 0..voice_count {
                if let Some(grace_beats) = starts.graces.get(&(voice, *onset)) {
                    let main = beats.iter().find(|(own, _)| *own == voice);
                    let main = main.and_then(|(_, beat)| beat.octave());
                    for grace_beat in grace_beats {
                        let octave = grace_beat.octave().or(main);
                        let mut drew = false;
                        for note in grace_beat.notes() {
                            if let Some(grace) = graces::from_note(note, octave, ctx, key) {
                                data.graces.push(Grace { group, ..grace });
                                drew = true;
                            }
                        }
                        if drew {
                            group = group.saturating_add(1);
                        }
                    }
                }
            }
            // GP3-5 attach grace notes to a normal note instead of a beat of their own.
            for &(_, beat) in beats {
                for note in beat.notes() {
                    if let Some(grace) = note.grace()
                        && let Some(grace) =
                            graces::from_effect(note, grace, beat.octave(), ctx, key)
                    {
                        data.graces.push(Grace { group, ..grace });
                        group = group.saturating_add(1);
                    }
                }
            }
            data.grace_width = graces::width(&data.graces, ctx);
            data.beat = notation::BeatSpot::at(as_f64(*onset), beat_length, beam_groups);
            data.beats = beats
                .iter()
                .map(|&(voice, beat)| (VoiceIndex::new(voice), beat.index()))
                .collect();
            let mut by_voice: Vec<&(usize, BeatView<'_>)> = beats.iter().collect();
            by_voice.sort_by_key(|(voice, _)| *voice);
            for (voice, beat) in &by_voice {
                hairpins.insert(*voice, beat.hairpin());
                barres.insert(*voice, beat.barre());
            }
            let written = |voice: usize| dynamics_of.is_none_or(|own| own.get() == voice);
            data.hairpin = hairpins
                .iter()
                .filter(|(voice, _)| written(**voice))
                .find_map(|(_, hairpin)| *hairpin);
            data.barre = barres.values().find_map(|barre| *barre);
            let dynamic = by_voice
                .iter()
                .filter(|(voice, _)| written(*voice))
                .find_map(|(_, beat)| beat.dynamic());
            columns.push((data, spacing.after(length), dynamic));
            onsets.push(*onset);
        }
        if columns.is_empty() {
            // An empty measure still gets the room its length asks for.
            columns.push((
                ColumnData {
                    items: Vec::new(),
                    marks: ColumnMarks::default(),
                    notation: Vec::new(),
                    slash: Vec::new(),
                    graces: Vec::new(),
                    grace_width: 0.0,
                    beat: notation::BeatSpot::START,
                    tuplet: None,
                    octave: None,
                    chord: None,
                    beats: Vec::new(),
                    hairpin: None,
                    barre: None,
                    text: None,
                    spacing: None,
                },
                spacing.after(as_f64(starts.end)),
                None,
            ));
            onsets.push(Duration::new(0, 1)?);
        }
        // When a measure has a second voice, the first voice points its stems up and the
        // second down throughout, so their stems and beams do not run into each other.
        let two_voices = columns
            .iter()
            .any(|(data, _, _)| data.notation.get(1).is_some_and(Option::is_some));
        if two_voices
            && ctx
                .notation
                .is_some_and(|n| n.clef != notation::Clef::Percussion)
        {
            for (data, _, _) in &mut columns {
                for (voice, item) in data.notation.iter_mut().enumerate() {
                    if let Some(NotationItem::Chord(chord)) = item
                        && !chord.stem_set
                    {
                        chord.stem_up = Some(voice == 0);
                    }
                }
            }
        }

        // Keep neighbouring fret numbers apart, whatever the durations say. A note also
        // never sits right against a barline: measures keep their own padding at both ends.
        let min_gap = ctx.options.spacing.min_gap;
        let barline_padding = ctx.options.spacing.barline_padding.max(0.0);
        let edge_padding = barline_padding.max(min_gap);
        // A drum's place is its sound, not a pitch: the key signature does not reach it, so
        // it never takes an accidental.
        if ctx
            .notation
            .is_some_and(|n| n.clef != notation::Clef::Percussion)
        {
            notation::assign_accidentals(
                columns
                    .iter_mut()
                    .flat_map(|(d, _, _)| d.notation.iter_mut().flatten()),
                key,
            );
        }
        // Room each column needs left and right of its center: the tab's fret numbers are
        // symmetric, notation is not (accidentals left; dots and flags right). A second
        // voice whose notehead shares a staff position with the first moves right.
        let offsets: Vec<f32> = columns
            .iter()
            .map(|(data, _, _)| voice_offset(&data.notation, ctx))
            .collect();
        let voices = columns
            .iter()
            .map(|(data, _, _)| data.notation.len())
            .max()
            .unwrap_or(0);
        let beamed: Vec<Vec<bool>> = (0..voices)
            .map(|voice| {
                notation::beamed_columns(columns.iter().map(|(data, _, _)| {
                    (data.notation.get(voice).and_then(Option::as_ref), data.beat)
                }))
            })
            .collect();
        // Each column's room left of its center for the main note alone, then with its
        // grace notes before it, and right of its center; and the same per staff and
        // string, for how close its neighbours may come.
        let (extents, gaps): (Vec<(f32, f32, f32)>, Vec<gaps::Extent>) = columns
            .iter()
            .enumerate()
            .map(|(index, (data, _, _))| {
                let tab = half_width(&data.items, ctx);
                // A brush or arpeggio arrow stands left of the fret numbers.
                let mut tab_left = if data.marks.brush.is_some() {
                    tab + ornaments::BRUSH_ROOM
                } else {
                    tab
                };
                if data.marks.arpeggio.is_some() {
                    tab_left = tab_left.max(tab + ornaments::ARPEGGIO_ROOM);
                }
                let mut left = 0.0_f32;
                let mut right = 0.0_f32;
                for (voice, item) in data.notation.iter().enumerate() {
                    let Some(item) = item else { continue };
                    let beamed = beamed
                        .get(voice)
                        .and_then(|b| b.get(index))
                        .copied()
                        .unwrap_or(false);
                    let (item_left, item_right) = notation::extent(item, beamed, ctx);
                    let shift = if voice > 0 {
                        offsets.get(index).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    left = left.max(item_left - shift);
                    right = right.max(item_right + shift);
                }
                // What spans every string: rests, and the arrows left of the numbers.
                let mut spanning = data
                    .items
                    .iter()
                    .filter(|item| matches!(item, Item::Rest { .. }))
                    .map(|item| item.half_width(ctx))
                    .fold(0.0, f32::max);
                let mut spanning_left = if tab_left > tab {
                    tab_left.max(spanning)
                } else {
                    spanning
                };
                // A dead slapped beat writes a large cross on both staves, so its column
                // needs room for it even though it has no items.
                if data.marks.dead_slapped {
                    left = left.max(DEAD_SLAP_HALF);
                    right = right.max(DEAD_SLAP_HALF);
                    tab_left = tab_left.max(DEAD_SLAP_HALF);
                    spanning = spanning.max(DEAD_SLAP_HALF);
                    spanning_left = spanning_left.max(DEAD_SLAP_HALF);
                }
                // So does a slash, which stands for the numbers.
                if data.marks.slash.is_some() {
                    let half = notation::SLASH_HALF + 0.2;
                    tab_left = tab_left.max(half);
                    spanning = spanning.max(half);
                    spanning_left = spanning_left.max(half);
                }
                let main = tab_left.max(left);
                // Grace notes stand before the main note on both staves.
                let (notation_left, spanning_left) = if data.grace_width > 0.0 {
                    (left + data.grace_width, tab_left + data.grace_width)
                } else {
                    (left, spanning_left)
                };
                let frets = data
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Fret(fret) => Some((fret.line, fret.half_width())),
                        Item::Rest { .. } => None,
                    })
                    .collect();
                (
                    (main, main + data.grace_width, tab.max(right)),
                    gaps::Extent {
                        notation_left,
                        notation_right: right,
                        tab_left: spanning_left,
                        tab_right: spanning,
                        frets,
                    },
                )
            })
            .unzip();
        let mut lead = extents
            .first()
            .map_or(MIN_LEAD, |(_, left, _)| (left + edge_padding).max(MIN_LEAD));
        // A high first note (from the space over the staff up) would stand on the measure
        // number at the bar's start: it moves right, clear of the number. After a
        // signature or clef change the note is clear of it anyway.
        let high_first = columns.first().is_some_and(|(data, _, _)| {
            data.notation.iter().flatten().any(|item| match item {
                NotationItem::Chord(chord) => chord
                    .heads
                    .last()
                    .is_some_and(|head| head.position >= NUMBER_CLASH_POSITION),
                NotationItem::Rest { .. } => false,
            })
        });
        let plain_start = !show_time_signature
            && key_signature.is_none()
            && !previous_clef.is_some_and(|previous| previous != clef);
        let number_digit = fret_text_width("0", ctx.options.measure_number_size, ctx);
        let numbers = ctx.options.bar_numbers != gscore_model::BarNumbers::None;
        let number_room = match extents.first() {
            Some(&(_, left, _)) if high_first && plain_start && numbers => {
                Some((number_digit, left))
            }
            _ => None,
        };
        let mut rooms = gaps::rooms(&gaps, min_gap);
        // The last column ends at the barline and needs the wider edge padding.
        rooms.extend(extents.last().map(|(_, _, right)| right + edge_padding));
        for room in &mut rooms {
            *room = room.max(0.0);
        }
        let chords = columns
            .iter()
            .map(|(data, _, _)| data.chord.as_ref().map(|(.., diagram)| diagram));
        crate::marks::chord::make_room(chords, &mut rooms, &mut lead);
        let readable = gaps::rooms(&gaps, gaps::READABLE_GAP);
        let columns: Vec<Column> = columns
            .into_iter()
            .enumerate()
            .map(|(i, (data, space, dynamic))| {
                let room = rooms.get(i).copied().unwrap_or(0.0);
                // Guitar Pro's design mode: a bar's width scale stretches or squeezes its
                // columns (never below the room its notes need), keeping its lead and
                // signatures as they are.
                let wanted = space.max(room * Spacing::beyond_need(note_spacing));
                let natural = (wanted * scale).max(room);
                let (left, right) = extents.get(i).map_or((0.0, 0.0), |own| (own.1, own.2));
                Column {
                    readable: match readable.get(i) {
                        Some(&room) => room,
                        None => right + gaps::READABLE_GAP,
                    },
                    ink: (left, right),
                    onset: onsets.get(i).copied().unwrap_or(starts.end),
                    space: natural,
                    floor: room,
                    items: data.items,
                    marks: data.marks,
                    notation: data.notation,
                    slash: data.slash,
                    notation_offset: offsets.get(i).copied().unwrap_or(0.0),
                    graces: data.graces,
                    grace_width: data.grace_width,
                    main_left: extents.get(i).map_or(0.0, |(main, _, _)| *main),
                    beat: data.beat,
                    tuplet: data.tuplet,
                    octave: data.octave,
                    chord: data.chord,
                    beats: data.beats,
                    text: data.text,
                    spacing: data.spacing.unwrap_or(0.0),
                    dynamic,
                    hairpin: data.hairpin,
                    barre: data.barre,
                }
            })
            .collect();
        let pitched = ctx
            .notation
            .is_some_and(|notation| notation.clef != notation::Clef::Percussion);
        let clef_change = pitched && previous_clef.is_some_and(|previous| previous != clef);
        let clef_width = if clef_change {
            notation::clef_change_width(clef, ctx)
        } else {
            0.0
        };
        let mut layout = MeasureLayout {
            index: measure.index(),
            clef,
            clef_change,
            clef_reach: if clef_change {
                notation::clef_reach(clef, ctx)
            } else {
                0.0
            },
            clef_width,
            key_signature,
            number_digit,
            number_height: if numbers {
                ctx.fonts.text.cap_height * ctx.options.measure_number_size
            } else {
                0.0
            },
            time_signature,
            free_time,
            simile: measure.simile_mark(),
            signature_pad: 0.0,
            lead,
            number_room,
            columns,
            end: starts.end,
            scale,
            note_spacing,
            tail_spacing: 0.0,
            rest_run: RestRun::None,
            rhythm_depth: 0.0,
            rhythm_rise: 0.0,
            tab_voices,
        };
        if ctx.tab_rhythm() {
            layout.rhythm_depth = layout.rhythm_room(TabRhythm::Below, ctx);
            layout.rhythm_rise = layout.rhythm_room(TabRhythm::Above, ctx);
        }
        Ok(layout)
    }

    /// How far the rhythm on `side` of the tab reaches from its line there, 0 without one.
    /// The tuplets over the tab count, those under it have a row of their own.
    fn rhythm_room(&self, side: TabRhythm, ctx: &Context<'_>) -> f32 {
        let Some(voice) = self.rhythm_voice(side) else {
            return 0.0;
        };
        let up = side == TabRhythm::Above;
        let xs = vec![0.0; self.columns.len()];
        let (plan, _) = self.rhythm_plan(voice, up, &xs, 0.0, ctx);
        let tuplets = if up && self.tuplet_side() == side && self.has_tuplets() {
            TUPLETS_OVER_TAB
        } else {
            0.0
        };
        notation::rhythm_depth(&plan, up, ctx) + tuplets
    }

    /// Whether the bar holds music: a note in any column (a fret number, a notehead or a
    /// grace note), or a bar-repetition sign; not only rests.
    pub(crate) fn has_notes(&self) -> bool {
        // A bar-repetition sign plays the bar before it again: music, not an empty bar.
        self.simile.is_some()
            || self.columns.iter().any(|column| {
                !column.graces.is_empty()
                    || column
                        .items
                        .iter()
                        .any(|item| matches!(item, Item::Fret(_)))
                    || column
                        .notation
                        .iter()
                        .chain(&column.slash)
                        .flatten()
                        .any(|item| matches!(item, NotationItem::Chord(_)))
                    || column.marks.dead_slapped
            })
    }

    /// The measure's bar-repetition (simile) mark.
    pub(crate) fn simile(&self) -> Option<gscore_model::SimileMark> {
        self.simile
    }

    /// The clef of this measure's notation staff.
    pub(crate) fn clef(&self) -> notation::Clef {
        self.clef
    }

    /// Whether the measure carries a key signature (a change, or the score's first).
    pub(crate) fn has_key_signature(&self) -> bool {
        self.key_signature.is_some()
    }

    /// Whether a tie arrives at the first column (a note tied over from the measure before):
    /// at the start of a line its incoming arc needs room before the measure.
    pub(crate) fn starts_with_tie(&self) -> bool {
        let Some(first) = self.columns.first() else {
            return false;
        };
        let tied = |items: &[Option<NotationItem>]| {
            items.iter().flatten().any(|item| {
                matches!(item, NotationItem::Chord(chord) if chord.heads.iter().any(|head| head.tied))
            })
        };
        tied(&first.notation)
            || tied(&first.slash)
            || first
                .items
                .iter()
                .any(|item| matches!(item, Item::Fret(fret) if fret.tie_destination))
    }

    /// The beat text of each column that has one, with its column index.
    pub(crate) fn beat_texts(&self) -> impl Iterator<Item = (usize, &str)> {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| column.text.as_deref().map(|text| (index, text)))
    }

    /// The chord diagrams written over columns: column index and diagram with its beat.
    pub(crate) fn chord_diagrams(&self) -> impl Iterator<Item = (usize, &OwnDiagram)> {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(index, column)| column.chord.as_ref().map(|chord| (index, chord)))
    }

    /// Whether any column carries a chord diagram.
    pub(crate) fn has_chord_diagram(&self) -> bool {
        self.columns.iter().any(|column| column.chord.is_some())
    }

    /// Whether a chord diagram has its fingers under it.
    pub(crate) fn has_chord_fingers(&self) -> bool {
        self.chord_diagrams()
            .filter(|(_, (.., diagram))| !diagram.hide_grid)
            .any(|(_, (.., diagram))| diagram.show_fingers && !diagram.fingers.is_empty())
    }

    /// Whether a chord diagram shows its grid, not its name alone.
    pub(crate) fn has_chord_grid(&self) -> bool {
        self.chord_diagrams()
            .any(|(_, (.., diagram))| !diagram.hide_grid)
    }

    /// Whether any column carries beat text.
    pub(crate) fn has_beat_text(&self) -> bool {
        self.columns.iter().any(|column| column.text.is_some())
    }

    /// The room the key signature takes, with the gap before it (after the barline, or
    /// the clef at a system's start), or 0 without one.
    pub(crate) fn key_width(&self) -> f32 {
        self.key_signature
            .as_ref()
            .map_or(0.0, |key| notation::KEY_GAPS.0 + key.width)
    }

    /// The width that does not stretch: key and time signature, and the lead.
    pub(crate) fn fixed_width(&self) -> f32 {
        self.clef_width
            + self.key_width()
            + self.signature_pad
            + self.time_signature.as_ref().map_or(0.0, |t| t.width)
            + self.lead()
    }

    /// How many digits the measure number has.
    fn number_digits(&self) -> f32 {
        self.index.get().saturating_add(1).to_string().len() as f32
    }

    /// Fixed space from the measure start (after the signature changes) to the first
    /// column: wider before a high first note, to keep the measure number free.
    pub(super) fn lead(&self) -> f32 {
        match self.number_room {
            Some((digit, left)) => self
                .lead
                .max(self.number_digits() * digit + NUMBER_GAP + left),
            None => self.lead,
        }
    }

    /// The width that stretches when a system is justified.
    pub(crate) fn stretchable_width(&self) -> f32 {
        self.columns.iter().map(|c| c.space).sum()
    }

    /// The least the stretchable width may be squeezed to: what the notes need.
    pub(crate) fn floor_width(&self) -> f32 {
        self.columns.iter().map(|c| c.floor).sum()
    }

    /// Whether a clef or a signature stands before the first note.
    pub(crate) fn starts_with_signs(&self) -> bool {
        self.clef_change || self.key_signature.is_some() || self.time_signature.is_some()
    }

    /// The width with the columns stretched by `stretch`, the design mode's offsets
    /// included.
    pub(crate) fn width(&self, stretch: f32) -> f32 {
        self.walk(0.0, stretch, |_| {})
    }

    /// The width Guitar Pro's design mode adds to the measure at a natural stretch (room
    /// its columns move right, or negative), which no squeezing takes away.
    pub(crate) fn spacing_width(&self) -> f32 {
        self.spacing_span(1.0)
    }

    /// The same at a fully squeezed line.
    pub(crate) fn spacing_floor(&self) -> f32 {
        self.spacing_span(0.0)
    }

    /// Where the design mode's offsets leave the measure, beyond what its columns take.
    fn spacing_span(&self, stretch: f32) -> f32 {
        let advance: f32 = self.columns.iter().map(|c| c.advance(stretch)).sum();
        self.walk(0.0, stretch, |_| {}) - (self.fixed_width() + advance)
    }
}

impl TimeSigLayout {
    fn new(signature: TimeSignature, free_time: bool, ctx: &Context<'_>) -> Self {
        // Each digit row is two staff spaces high at scale 1; together they cover most of the
        // staff.
        let scale = (ctx.staff.height() * TIME_SIG_HEIGHT_RATIO / 4.0).max(1.0);
        let numerator = Glyph::time_sig_digits(u32::from(signature.numerator()));
        let denominator = Glyph::time_sig_digits(u32::from(signature.denominator()));
        let row = |glyphs: &[Glyph]| -> f32 {
            glyphs
                .iter()
                .map(|g| ctx.fonts.music.advance(*g))
                .sum::<f32>()
                * scale
        };
        let parens = if free_time { 2.0 * FREE_TIME_PAD } else { 0.0 };
        let width =
            TIME_SIG_PAD.0 + row(&numerator).max(row(&denominator)) + TIME_SIG_PAD.1 + parens;
        TimeSigLayout {
            numerator,
            denominator,
            scale,
            width,
        }
    }

    fn draw(&self, x: f32, top: f32, free_time: bool, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        self.draw_at(x, top + ctx.staff.middle(), self.scale, ctx, ops, free_time);
    }

    /// Parentheses around a free-time signature.
    fn draw_parentheses(
        &self,
        x: f32,
        middle: f32,
        scale: f32,
        free_time: bool,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
    ) {
        if !free_time {
            return;
        }
        let font = &ctx.fonts.music;
        let size = (scale * 1.7).max(1.4);
        for (glyph, at_x) in [
            (Glyph::ParenthesisLeft, x + 0.1),
            (
                Glyph::ParenthesisRight,
                x + self.width - font.advance(Glyph::ParenthesisRight) * size - 0.1,
            ),
        ] {
            let y = middle + font.bbox(glyph).middle_above_origin() * size;
            ops.push(DrawOp::Glyph {
                glyph,
                at: Point::new(at_x, y),
                scale: size,
                color: ColorToken::Notation,
            });
        }
    }

    /// Draws the digits centered on `middle` at `scale` (1 on a five-line staff).
    pub(super) fn draw_at(
        &self,
        x: f32,
        middle: f32,
        scale: f32,
        ctx: &Context<'_>,
        ops: &mut Vec<DrawOp>,
        free_time: bool,
    ) {
        let font = &ctx.fonts.music;
        let row_width = |glyphs: &[Glyph]| -> f32 {
            glyphs.iter().map(|g| font.advance(*g)).sum::<f32>() * scale
        };
        let inner = self.width - TIME_SIG_PAD.0 - TIME_SIG_PAD.1;
        self.draw_parentheses(x, middle, scale, free_time, ctx, ops);
        // Time signature digits have their origin at their vertical middle.
        for (glyphs, y) in [
            (&self.numerator, middle - scale),
            (&self.denominator, middle + scale),
        ] {
            let mut at = x + TIME_SIG_PAD.0 + (inner - row_width(glyphs)) / 2.0;
            for glyph in glyphs {
                ops.push(DrawOp::Glyph {
                    glyph: *glyph,
                    at: Point::new(at, y),
                    scale,
                    color: ColorToken::Notation,
                });
                at += font.advance(*glyph) * scale;
            }
        }
    }
}

impl Item {
    fn draw(&self, x: f32, top: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) {
        match self {
            Item::Fret(_) => {}
            Item::Rest { glyph, dots, .. } => {
                let font = &ctx.fonts.music;
                let bbox = font.bbox(*glyph);
                let middle = top + ctx.staff.middle();
                let left = x - (bbox.x_min + bbox.x_max) / 2.0;
                ops.push(DrawOp::Glyph {
                    glyph: *glyph,
                    at: Point::new(left, rest_y(*glyph, top, ctx)),
                    scale: 1.0,
                    color: ColorToken::Notation,
                });
                let dot = Glyph::AugmentationDot;
                let mut dot_x = left + font.advance(*glyph) + DOT_GAP;
                for _ in 0..*dots {
                    // Dots sit in a space, half a staff space above the middle.
                    ops.push(DrawOp::Glyph {
                        glyph: dot,
                        at: Point::new(dot_x, middle - 0.5 + font.bbox(dot).middle_above_origin()),
                        scale: 1.0,
                        color: ColorToken::Notation,
                    });
                    dot_x += font.advance(dot) + DOT_GAP;
                }
            }
        }
    }

    /// Half the item's width, for keeping columns apart.
    fn half_width(&self, ctx: &Context<'_>) -> f32 {
        match self {
            Item::Fret(fret) => fret.half_width(),
            Item::Rest { glyph, dots, .. } => {
                let font = &ctx.fonts.music;
                let dots = f32::from(*dots) * (font.advance(Glyph::AugmentationDot) + DOT_GAP);
                // The drawn width: some rests (64th, 128th) are wider than their advance.
                let bbox = font.bbox(*glyph);
                let drawn = (bbox.x_max - bbox.x_min).max(font.advance(*glyph));
                drawn / 2.0 + dots
            }
        }
    }
}

/// Where a rest's origin goes. A whole rest hangs from the line just above the middle and
/// a half rest sits on the line just below it, as on a five-line staff, so the two can be
/// told apart; other rests are centered on the staff.
fn rest_y(glyph: Glyph, top: f32, ctx: &Context<'_>) -> f32 {
    let staff = &ctx.staff;
    // Even line count: the two lines around the middle. Odd: the middle line and the one
    // above it (whole rest from the 4th line, half rest on the 3rd, as on five lines).
    let lower = staff.lines() / 2;
    let upper = lower.saturating_sub(1);
    match glyph {
        // SMuFL draws the whole rest below its origin and the half rest above it.
        Glyph::RestWhole => top + staff.line_y(upper),
        Glyph::RestHalf => top + staff.line_y(lower),
        _ => top + staff.middle() + ctx.fonts.music.bbox(glyph).middle_above_origin(),
    }
}

fn half_width(items: &[Item], ctx: &Context<'_>) -> f32 {
    items
        .iter()
        .map(|item| item.half_width(ctx))
        .fold(0.0, f32::max)
}

/// How far the second and further voices move right: enough for their heads and accidentals
/// to clear the first voice's, and its dots.
fn voice_offset(items: &[Option<NotationItem>], ctx: &Context<'_>) -> f32 {
    /// Between the heads of two voices side by side.
    const GAP: f32 = 0.1;
    /// Half the height of the parentheses around a head.
    const PAREN: f32 = 0.75;
    let font = &ctx.fonts.music;
    // What a chord covers, its parentheses too: left, right, lowest and highest.
    let boxes = |chord: &notation::Chord| -> Vec<[f32; 4]> {
        let width = |head| font.advance(chord.head_glyph(head));
        let half = chord.heads.iter().map(width).fold(0.0, f32::max) / 2.0;
        // The heads beside the stem in a second.
        let up = chord.value < 2 || chord.stem_up();
        let beside = chord.second_shift(half * 2.0, font) * if up { 1.0 } else { -1.0 };
        let (reach, _) = chord.second_reach(beside.abs(), up);
        let shifted = chord.shifted(up);
        let (signs, _) = chord.accidental_columns(font);
        let parens = |head: &notation::Head| {
            if head.ghost || head.written_bent() {
                notation::paren_room(font)
            } else {
                0.0
            }
        };
        let reach =
            reach + chord.heads.iter().map(parens).fold(0.0, f32::max) + chord.tremolo_room(up);
        let mut boxes = Vec::new();
        for ((head, right), shifted) in chord.heads.iter().zip(signs).zip(shifted) {
            let y = head.position as f32 / 2.0;
            let at = if shifted { beside } else { 0.0 };
            boxes.push([at - half, at + half, y - 0.5, y + 0.5]);
            let paren = parens(head);
            if paren > 0.0 {
                boxes.push([at - half - paren, at + half + paren, y - PAREN, y + PAREN]);
            }
            if let (Some(sign), Some(right)) = (head.accidental, right) {
                let (right, bbox) = (-half - reach - right, font.bbox(sign));
                let left = right - font.advance(sign);
                boxes.push([left, right, y + bbox.y_min, y + bbox.y_max]);
            }
        }
        boxes
    };
    // The dots right of the first voice's chord.
    let dots: Vec<[f32; 4]> = match items.first() {
        Some(Some(NotationItem::Chord(chord))) if !chord.slash && chord.dots > 0 => {
            let own = boxes(chord);
            let left = own.iter().map(|own| own[1]).fold(0.0, f32::max) + DOT_GAP;
            let dot = font.bbox(Glyph::AugmentationDot);
            let one = font.advance(Glyph::AugmentationDot) + DOT_GAP;
            let right = left + f32::from(chord.dots) * one - DOT_GAP;
            let half = (dot.y_max - dot.y_min) / 2.0;
            let rows = chord.dot_positions().into_iter();
            rows.map(|position| position as f32 / 2.0)
                .map(|y| [left, right, y - half, y + half])
                .collect()
        }
        _ => Vec::new(),
    };
    let mut chords = items.iter().map(|item| match item {
        Some(NotationItem::Chord(chord)) if !chord.slash => boxes(chord),
        _ => Vec::new(),
    });
    let first = chords.next().unwrap_or_default();
    let others: Vec<[f32; 4]> = chords.flatten().collect();
    let clash = |by: f32| {
        others.iter().any(|other| {
            first.iter().chain(&dots).any(|own| {
                other[0] + by < own[1] - 0.05
                    && own[0] < other[1] + by - 0.05
                    && other[2] < own[3] - 0.05
                    && own[2] < other[3] - 0.05
            })
        })
    };
    let right = first.iter().map(|own| own[1]).fold(0.0, f32::max);
    let heads = others.iter().map(|other| other[1]).fold(0.0, f32::max);
    let signs = others.iter().map(|other| -other[0]).fold(0.0, f32::max);
    let after_dots = dots.iter().map(|dot| dot[1]).fold(right, f32::max);
    // Head beside head, beside the dots, or with the accidentals between them.
    [0.0, right + heads + GAP, right + signs + GAP]
        .into_iter()
        .chain([after_dots + heads + GAP])
        .find(|by| !clash(*by))
        .unwrap_or(after_dots + signs + GAP)
}
