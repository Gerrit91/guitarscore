//! Marks the score shows besides the notes: section names, tempo changes, alternative
//! endings and dynamics above and below the staves, and which measures carry repeat signs.
//!
//! Whether a tempo or a dynamic is written depends on the measures before it (only a
//! change is written), so [`plan`] decides everything in one pass over the track. Measure
//! layouts stay independent of their neighbours and can be cached; section markers and
//! repeats come from the measure headers, which the cache does not key on.

use std::sync::Arc;

use gscore_model::{Direction, Dynamic, Feel, Fermata, MarkKind, MeasureIndex, Repeat, Song};

pub(crate) mod chord;
mod directions;
mod feel;
pub(crate) mod hairpins;
mod held;
pub(crate) mod pedal;
mod sound;
mod text;

use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};
use crate::glyph::Glyph;
use crate::measure::{MeasureLayout, Tops};
use crate::movable::{tag, tag_run};
use crate::score_mark::{ScoreMark, ScoreMarkKind};
use crate::staff::Staff;
pub(crate) use text::TempoSign;

/// The size of a text over a beat and of "Free time".
const TEXT_SIZE: f32 = 1.3;
/// Distance from the top staff line up to the baseline of the first row of marks.
const FIRST_ROW: f32 = 2.6;
/// Space between a tempo mark and the feel mark after it.
const FEEL_GAP: f32 = 1.0;
/// Room kept between the highest note (its head, ledger lines or stem) and the lowest row
/// of marks above it.
const NOTE_CLEARANCE: f32 = 0.5;
/// Distance between two rows of marks.
const ROW_HEIGHT: f32 = 2.4;
/// Room between the top of a tempo mark's quarter note and the baseline of the row above
/// it (a section frame reaches a little below its baseline).
const TEMPO_CLEARANCE: f32 = 0.8;
/// With notation: the row of beat effects (pick strokes, tapping, fade-ins) nearest the
/// notation staff, and how far above the band below it their bottom is. Without notation
/// their lane is above the tab's own ornament lanes, so the row is higher.
const BEAT_ROW: f32 = 2.4;
pub(crate) const BEAT_ABOVE: f32 = 1.8;
const TAB_BEAT_ROW: f32 = 3.8;
/// A notation staff without a tab: the band for the ornaments the tab would carry (trill,
/// vibrato, whammy line), and how far below the staff's top line their lanes are measured
/// from (the tab's lanes are measured from its top line).
const ORNAMENT_BAND: f32 = 3.6;
pub(crate) const LANES_DROP: f32 = 1.0;
/// Dynamics: their baseline at least this far below the notation staff's bottom line, their
/// top this far below the lowest ink of every note they span, and their baseline this far
/// above the tab staff below them (the gap between the staves grows for that).
const DYNAMIC_BELOW_STAFF: f32 = 3.2;
const DYNAMIC_CLEARANCE: f32 = 0.6;
pub(crate) const DYNAMIC_ABOVE_TAB: f32 = 2.2;
/// A column's ink reaches this far left of its x (accidentals) and right of it (the head).
const COLUMN_LEFT_REACH: f32 = 1.8;
const COLUMN_RIGHT_REACH: f32 = 0.8;
/// Below a tab staff: the first annotation lane and the gap between lanes (as the P.M. and
/// let ring rows use), plus a little more for the dynamic's height.
const TAB_FIRST_LANE: f32 = 2.2;
const TAB_LANE_GAP: f32 = 1.6;
const TAB_DYNAMIC_DROP: f32 = 0.8;

/// What one measure shows besides its notes.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MeasureMarks {
    /// The section starting here.
    pub(crate) section: Option<String>,
    /// A tempo change written at the start of the measure.
    pub(crate) tempo: Option<TempoSign>,
    /// Tempo changes later in the bar: where (a share of the bar) and the tempo.
    pub(crate) inner_tempos: Vec<(f32, TempoSign)>,
    /// Dynamics written under columns: column index and mark.
    pub(crate) dynamics: Vec<(usize, Dynamic)>,
    /// The crescendos and decrescendos under columns, in the same row.
    pub(crate) hairpins: Vec<hairpins::Part>,
    /// Repeat signs and alternative endings.
    pub(crate) repeat: Repeat,
    /// Whether the measure ends with a double barline.
    pub(crate) double_bar: bool,
    /// Whether the measure is in free time (its barline is dashed).
    pub(crate) free_time: bool,
    /// Whether free time starts here: "Free time" over it (its time signature is in
    /// parentheses). The following free bars repeat neither.
    pub(crate) free_time_starts: bool,
    /// The fermatas, each with when its beat starts in the measure (whole notes).
    pub(crate) fermatas: Vec<(Fermata, gscore_model::Duration)>,
    /// The bar's jumps and codas (segno, coda, fine, D.C., D.S., to coda), targets first.
    pub(crate) directions: Vec<Direction>,
    /// The feel, written where it changes (and at the start unless straight).
    pub(crate) feel: Option<Feel>,
    /// The ending bracket over this measure, if it is an alternative ending.
    pub(crate) ending: Option<Ending>,
    /// Whether a column has beat effects above the staff (pick strokes, tapping, fade-ins).
    pub(crate) beat_effects: bool,
    /// Whether wah and golpe signs stand in a row over the other beat effects.
    pub(crate) sign_row: bool,
    /// Whether a column has ornaments in the tab's lanes (trill, vibrato, whammy line).
    pub(crate) lane_ornaments: bool,
    /// The barres held over columns.
    pub(crate) barres: Vec<held::Part>,
    /// The rasgueados over columns.
    pub(crate) rasgueados: Vec<held::Part>,
    /// The sustain pedals held in the measure (on the track's lowest staff).
    pub(crate) pedals: Vec<pedal::Part>,
    /// Whether a column carries Guitar Pro's beat text.
    pub(crate) beat_text: bool,
    /// Whether a column carries a chord diagram.
    pub(crate) chord_diagram: bool,
    /// ... one with its grid, not its name alone.
    chord_grid: bool,
    /// ... and one with its fingers under it.
    chord_fingers: bool,
    /// The bar's sound switches: where in the bar (0 to 1) and the sound's name, shown in
    /// the beat-text lane.
    pub(crate) sound_switches: Vec<(f32, String)>,
    /// The track this measure belongs to, for a sound switch's click.
    pub(crate) track: usize,
}

/// A measure of an alternative-ending bracket.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ending {
    /// "1." or "1., 2." where the bracket starts (with a hook); `None` where it goes on.
    pub(crate) label: Option<String>,
    /// Whether the bracket closes with a hook at the end of this measure.
    pub(crate) closed: bool,
}

impl MeasureMarks {
    /// Extra room before the first column (a start repeat sign) and after the last one
    /// (an end repeat sign).
    pub(crate) fn extra_width(&self, ctx: &Context<'_>) -> (f32, f32) {
        let sign = Staff::repeat_sign_width(&ctx.fonts.music);
        (
            if self.repeat.start { sign } else { 0.0 },
            if self.repeat.end_repeats.is_some() {
                sign
            } else {
                0.0
            },
        )
    }

    /// Whether the tempo row is needed: a tempo change or a feel mark.
    fn has_tempo(&self) -> bool {
        self.tempo.is_some()
            || !self.inner_tempos.is_empty()
            || self.feel.is_some()
            || self.free_time_starts
    }
}

/// Decides every measure's marks, in order: a tempo or dynamic is written only where it
/// differs from the one in effect (the song's tempo and mezzo-forte at the start, which
/// Guitar Pro does not print either).
pub(crate) fn plan(
    song: &Song,
    measures: &[Arc<MeasureLayout>],
    track: gscore_model::TrackIndex,
    staff: gscore_model::StaffIndex,
    options: &crate::LayoutOptions,
) -> Vec<MeasureMarks> {
    let brackets = ending_brackets(song);
    let sounds = song.sound_entries(track);
    // The sound in force: the track's own at the start.
    let mut sound = 0_usize;
    let mut tempo = options.tempo_before.unwrap_or_else(|| song.tempo());
    let changes = song.tempo_changes();
    let mut dynamic = Dynamic::DEFAULT;
    let mut previous_feel = Feel::None;
    let mut previous_free = false;
    let mut planned: Vec<MeasureMarks> = measures
        .iter()
        .map(|measure| {
            let index = measure.index();
            // Like a tempo, a switch is labelled only where it changes the sound in force
            // (the opening switch to the track's own sound every GP7 file has is not).
            let mut sound_switches = Vec::new();
            for switch in song.sound_switches(track, index) {
                if switch.sound == sound {
                    continue;
                }
                sound = switch.sound;
                if staff.get() == 0
                    && let Some(entry) = sounds.get(switch.sound)
                    && !entry.name.trim().is_empty()
                {
                    sound_switches.push((switch.position, entry.name.clone()));
                }
            }
            let mut marks = MeasureMarks {
                section: song
                    .section(index)
                    .map(|section| section.title)
                    .filter(|title| !title.trim().is_empty()),
                repeat: song.repeat(index).unwrap_or_default(),
                double_bar: song.double_bar(index).unwrap_or(false),
                free_time: song.free_time(index).unwrap_or(false),
                free_time_starts: false,
                fermatas: song.fermatas(index),
                directions: song.directions(index),
                beat_effects: measure.has_beat_effects(),
                sign_row: measure.has_sign_row(),
                lane_ornaments: measure.has_lane_ornaments(),
                beat_text: measure.has_beat_text(),
                chord_diagram: measure.has_chord_diagram(),
                chord_grid: measure.has_chord_grid(),
                chord_fingers: measure.has_chord_fingers(),
                sound_switches,
                track: track.get(),
                ..MeasureMarks::default()
            };
            marks.free_time_starts = marks.free_time && !previous_free;
            previous_free = marks.free_time;
            let feel = song.feel(index).unwrap_or_default();
            if feel != previous_feel {
                marks.feel = Some(feel);
                previous_feel = feel;
            }
            let from = changes.partition_point(|change| change.measure < index);
            let mut own = changes.iter().skip(from).peekable();
            while let Some(change) = own.next_if(|change| change.measure == index) {
                // A gradual change that ends where another one starts: only that one counts.
                let next = own.peek();
                if next.is_some_and(|next| (next.measure, next.place) == (index, change.place)) {
                    continue;
                }
                // The song's own tempo is in the header, with its label.
                let labelled = !change.label.is_empty() && (index.get(), change.place) != (0, 0);
                if !change.hidden && (change.tempo != tempo || labelled) {
                    let sign = TempoSign::new(change.tempo, change.mark, &change.label);
                    if change.place == 0 {
                        marks.tempo = Some(sign);
                    } else {
                        let share = f32::from(change.place) / 1000.0;
                        marks.inner_tempos.push((share, sign));
                    }
                }
                tempo = change.tempo;
            }
            for (column, change) in measure.column_dynamics().enumerate() {
                if let Some(change) = change
                    && change != dynamic
                {
                    if options.dynamics {
                        marks.dynamics.push((column, change));
                    }
                    dynamic = change;
                }
            }
            if let Some((endings, starts, ends)) = brackets.get(index.get()).copied().flatten() {
                marks.ending = Some(Ending {
                    label: starts.then(|| ending_label(endings)),
                    closed: ends,
                });
            }
            marks
        })
        .collect();
    hairpins::plan(measures, &mut planned);
    held::plan(measures, &mut planned);
    // The pedal is the track's: under its lowest staff.
    let staves = song.track(track).map_or(1, |track| track.staff_count());
    if staff.get().saturating_add(1) >= staves {
        pedal::plan(&song.pedal_spans(track), &mut planned);
    }
    planned
}

/// The alternative-ending bracket of every measure, for drawing: the ending numbers it
/// shows, and whether the bracket starts and ends there.
///
/// Guitar Pro marks only the first measure of an ending and extends it over the following
/// ones ("the alternate endings are implicitly extended"); the bracket runs through the
/// last repeat close of its repeat group, or only up to the measure before a different
/// ending's number. The same number on several bars is one ending. A measure that starts
/// an ending after its group's last close (the one played on the final pass) gets a
/// bracket of its own.
fn ending_brackets(song: &Song) -> Vec<Option<(u8, bool, bool)>> {
    let count = song.measure_count();
    let mut brackets = vec![None; count];
    let mut group_end = vec![None; count];
    for repeats in song.repeat_groups() {
        if let Some(slots) = group_end.get_mut(repeats.start.get()..=repeats.end.get()) {
            slots.fill(Some(repeats.end.get()));
        }
    }
    let mut index = 0;
    while index < count {
        let Some(mark) = song.repeat(MeasureIndex::new(index)) else {
            break;
        };
        if mark.endings == 0 {
            index = index.saturating_add(1);
            continue;
        }
        let endings = mark.endings;
        let bounded = group_end.get(index).copied().flatten().unwrap_or(index);
        let mut end = bounded;
        for next in index.saturating_add(1)..=bounded {
            if song
                .repeat(MeasureIndex::new(next))
                .is_some_and(|next| next.endings != 0 && next.endings != endings)
            {
                end = next.saturating_sub(1);
                break;
            }
        }
        for at in index..=end {
            if let Some(slot) = brackets.get_mut(at) {
                *slot = Some((endings, at == index, at == end));
            }
        }
        index = end.saturating_add(1);
    }
    brackets
}

/// "1." for the first ending, "1., 3." for an ending taken on passes 1 and 3.
fn ending_label(endings: u8) -> String {
    (0..8_u8)
        .filter(|bit| endings & (1 << bit) != 0)
        .map(|bit| format!("{}.", bit.saturating_add(1)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The distance between two lines of lyrics.
pub(crate) const LYRIC_LINE: f32 = 1.45;

/// Which rows of marks a system has above its top staff, from the staff upwards: on a
/// notation staff the ornaments a missing tab would carry and the beat effects, then
/// fermatas, ending brackets, tempo marks, section names.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Rows {
    /// How far the system's notes reach above its top staff: every row sits that much
    /// higher, so a high note (and its ledger lines) never runs into a mark.
    lift: f32,
    /// The room of the lyric lines above the staff, right over the beat effects.
    lyrics: f32,
    ornaments: bool,
    beat_effects: bool,
    sign_row: bool,
    /// Whether the top staff is a tab (no notation), which puts the beat effects higher.
    tab_only: bool,
    beat_text: bool,
    /// A second beat-text row, for texts that would run into the one before them.
    beat_text_second: bool,
    /// `rasg.` signs, over the beat text, and barre signs, over those.
    rasgueado: bool,
    barre: bool,
    sound_switches: bool,
    fermata: bool,
    endings: bool,
    /// Jumps and codas.
    directions: bool,
    tempo: bool,
    /// How far the tempo row's marks reach above their baseline (the quarter note's
    /// stem): the row above stands clear of it.
    tempo_reach: f32,
    section: bool,
    /// Chord diagrams, above every other row.
    chords: bool,
    /// Any of them has its grid: the others are a row of text.
    chord_grid: bool,
    /// Any of them has its fingers under it.
    chord_fingers: bool,
    /// Whether these are the rows over a system's top track: only there go the marks that
    /// belong to the whole system (endings, tempo, sections).
    system: bool,
}

impl Rows {
    /// The rows the measures of one system need; `notation` and `tab` are the staves shown.
    /// `system` is false for a track below a system's top one: it gets only its own rows
    /// (beat effects, beat text, fermatas).
    pub(crate) fn of(
        marks: &[MeasureMarks],
        notation: bool,
        tab: bool,
        system: bool,
        ctx: &Context<'_>,
    ) -> Rows {
        // A grid leaves room under itself, a chord's name alone does not.
        let names = marks.iter().any(|m| m.chord_diagram) && !marks.iter().any(|m| m.chord_grid);
        Rows {
            lift: 0.0,
            lyrics: 0.0,
            tempo_reach: if names && marks.iter().any(|m| m.feel.is_some()) {
                text::tempo_height(ctx).max(feel::REACH)
            } else {
                text::tempo_height(ctx)
            },
            system,
            ornaments: notation && !tab && marks.iter().any(|m| m.lane_ornaments),
            beat_effects: marks.iter().any(|m| m.beat_effects),
            sign_row: marks.iter().any(|m| m.sign_row),
            tab_only: !notation,
            beat_text: marks.iter().any(|m| m.beat_text),
            sound_switches: marks.iter().any(|m| !m.sound_switches.is_empty()),
            beat_text_second: false,
            rasgueado: marks.iter().any(|m| !m.rasgueados.is_empty()),
            barre: marks.iter().any(|m| !m.barres.is_empty()),
            fermata: marks.iter().any(|m| !m.fermatas.is_empty()),
            endings: system && marks.iter().any(|m| m.ending.is_some()),
            directions: system && marks.iter().any(|m| !m.directions.is_empty()),
            tempo: system && marks.iter().any(MeasureMarks::has_tempo),
            section: system && marks.iter().any(|m| m.section.is_some()),
            chords: marks.iter().any(|m| m.chord_diagram),
            chord_grid: marks.iter().any(|m| m.chord_grid),
            chord_fingers: marks.iter().any(|m| m.chord_fingers),
        }
    }

    /// These rows with a second beat-text row when `second` (see [`beat_text_rows`]).
    pub(crate) fn with_second_beat_text_row(self, second: bool) -> Rows {
        Rows {
            beat_text_second: self.beat_text && second,
            ..self
        }
    }

    /// These rows with `lines` lines of lyrics under the rows of text.
    pub(crate) fn with_lyrics(self, lines: usize) -> Rows {
        Rows {
            lyrics: lines as f32 * LYRIC_LINE,
            ..self
        }
    }

    /// The baseline of lyric line `line` above a staff at `top`: the last line is nearest it.
    pub(crate) fn lyric_baseline(self, top: f32, line: u8) -> f32 {
        let under = self.lyrics - LYRIC_LINE * (f32::from(line) + 1.0);
        top - self.lift - self.band() - FIRST_ROW - under
    }

    /// These rows above notes that reach `reach` above the top staff line: the rows
    /// already stand clear of the staff by some room, and move up only by what the notes
    /// need beyond it.
    pub(crate) fn lifted(self, reach: f32) -> Rows {
        let empty = Rows { lift: 0.0, ..self }.height() <= 0.0;
        // The lowest row's ink: the beat effects' row, else the first row of text (its
        // letters stand on the baseline; a little room under it).
        let free = match (self.band() > 0.0, self.tab_only) {
            // Over a tab, the beat effects have a lane of their own above the tab's lanes;
            // the rows start above that.
            (true, true) => self.band() + FIRST_ROW - NOTE_CLEARANCE,
            (true, false) => self.ornament_band() + BEAT_ABOVE - NOTE_CLEARANCE,
            (false, _) => FIRST_ROW - NOTE_CLEARANCE,
        };
        let lift = reach - free;
        Rows {
            lift: if empty || !lift.is_finite() {
                0.0
            } else {
                lift.max(0.0)
            },
            ..self
        }
    }

    /// These rows `rise` further up, with everything under them: over the rhythm over a tab.
    pub(crate) fn raised(self, rise: f32) -> Rows {
        let empty = Rows { lift: 0.0, ..self }.height() <= 0.0;
        Rows {
            lift: if empty { self.lift } else { self.lift + rise },
            ..self
        }
    }

    /// How far the rows are lifted above the staff (see [`Rows::lifted`]).
    pub(crate) fn lift(self) -> f32 {
        self.lift
    }

    /// How much room the rows take above the system (the notes' reach under them too).
    pub(crate) fn height(self) -> f32 {
        let rows = self.text_rows();
        let chords = match (self.chords, self.chord_grid) {
            (true, true) => chord::ROW + self.chord_fingers(),
            (true, false) => ROW_HEIGHT,
            (false, _) => 0.0,
        };
        self.lift
            + rows as f32 * ROW_HEIGHT
            + self.band()
            + self.lyrics
            + chords
            + self.directions_extra()
            + self.tempo_extra()
    }

    /// How far the ink of the topmost row stands above [`Rows::height`]: the room between two
    /// staves usually takes it, unless something hangs low under the upper one.
    pub(crate) fn overhang(self) -> f32 {
        /// The tallest of the marks: a fermata.
        const INK: f32 = 1.7;
        /// The letters of the lyrics' first line.
        const LETTERS: f32 = 0.8;
        if self.text_rows() == 0 && self.lyrics > 0.0 && !self.chords {
            return FIRST_ROW + LETTERS - LYRIC_LINE;
        }
        if (self.text_rows() == 0 && !self.chords) || self.chord_grid {
            0.0
        } else {
            FIRST_ROW + INK - ROW_HEIGHT
        }
    }

    /// The tempo row is taller than a text row where its quarter note's stem reaches
    /// higher than the ink of the row above starts (a section frame's bottom edge, a
    /// chord diagram).
    fn tempo_extra(self) -> f32 {
        let above = self.text_rows() > self.tempo_row().saturating_add(1) || self.chords;
        if self.tempo && above {
            (self.tempo_reach + TEMPO_CLEARANCE - ROW_HEIGHT).max(0.0)
        } else {
            0.0
        }
    }

    /// The directions' row is taller than a text row (the coda sign).
    fn directions_extra(self) -> f32 {
        if self.directions {
            directions::EXTRA_HEIGHT
        } else {
            0.0
        }
    }

    /// The number of text rows (everything but the band and the chord diagrams).
    fn text_rows(self) -> usize {
        [
            self.beat_text,
            self.beat_text_second,
            self.rasgueado,
            self.barre,
            self.sound_switches,
            self.fermata,
            self.endings,
            self.directions,
            self.tempo,
            self.section,
        ]
        .into_iter()
        .filter(|&row| row)
        .count()
    }

    /// The room for the fingers under the chord diagrams.
    fn chord_fingers(self) -> f32 {
        if self.chord_fingers {
            chord::FINGERS
        } else {
            0.0
        }
    }

    /// Where the chord diagrams' row ends at the bottom: where the next text row's
    /// baseline would be.
    fn chord_bottom(self, top: f32) -> f32 {
        self.baseline(self.text_rows(), top)
    }

    /// The ornament band of a notation staff without a tab, if the system needs it.
    pub(crate) fn ornament_band(self) -> f32 {
        if self.ornaments { ORNAMENT_BAND } else { 0.0 }
    }

    /// The ornament band and the beat effects' row, below the rows of text marks.
    fn band(self) -> f32 {
        let beat = match (self.beat_effects, self.tab_only) {
            (false, _) => 0.0,
            (true, false) => BEAT_ROW,
            (true, true) => TAB_BEAT_ROW,
        };
        let signs = if self.sign_row {
            crate::ornaments::UPPER_SIGN_ROW
        } else {
            0.0
        };
        self.ornament_band() + beat + signs
    }

    /// The baseline of the `n`-th row (0 nearest the staff) above `top`.
    fn baseline(self, n: usize, top: f32) -> f32 {
        // Rows above the directions' row make room for its extra height.
        let mut extra = if self.directions && n > self.directions_row() {
            directions::EXTRA_HEIGHT
        } else {
            0.0
        };
        if n > self.tempo_row() {
            extra += self.tempo_extra();
        }
        top - self.lift - self.band() - self.lyrics - FIRST_ROW - n as f32 * ROW_HEIGHT - extra
    }

    /// The beat text sits nearest the staff, above the measure numbers.
    fn beat_text_row(self) -> usize {
        0
    }

    fn fermata_row(self) -> usize {
        self.sound_row()
            .saturating_add(usize::from(self.sound_switches))
    }

    fn rasgueado_row(self) -> usize {
        usize::from(self.beat_text).saturating_add(usize::from(self.beat_text_second))
    }

    fn barre_row(self) -> usize {
        self.rasgueado_row()
            .saturating_add(usize::from(self.rasgueado))
    }

    fn sound_row(self) -> usize {
        self.barre_row().saturating_add(usize::from(self.barre))
    }

    fn ending_row(self) -> usize {
        self.fermata_row().saturating_add(usize::from(self.fermata))
    }

    fn directions_row(self) -> usize {
        self.ending_row().saturating_add(usize::from(self.endings))
    }

    fn tempo_row(self) -> usize {
        self.directions_row()
            .saturating_add(usize::from(self.directions))
    }

    fn section_row(self) -> usize {
        self.tempo_row().saturating_add(usize::from(self.tempo))
    }
}

/// A measure as placed in its system.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Placed<'a> {
    pub(crate) layout: &'a MeasureLayout,
    pub(crate) marks: &'a MeasureMarks,
    /// Whether it is the first of its system.
    pub(crate) first: bool,
    /// The measure's left edge (its barline) and right edge.
    pub(crate) left: f32,
    pub(crate) right: f32,
    /// Where the columns start (after a start repeat sign) and their stretch.
    pub(crate) content: f32,
    pub(crate) stretch: f32,
}

/// A place in a bar (0 to 1) in thousandths, clamped.
#[allow(clippy::cast_possible_truncation)]
fn thousandths(position: f32) -> u16 {
    if position.is_finite() {
        (position.clamp(0.0, 1.0) * 1000.0).round() as u16
    } else {
        0
    }
}

/// A mark of a bar's tempo row.
enum InTempoRow<'a> {
    FreeTime,
    /// The bar's own tempo.
    Tempo(&'a TempoSign),
    Feel(Feel),
    /// A tempo inside the bar, and how far into it.
    Change(f32, &'a TempoSign),
}

impl InTempoRow<'_> {
    /// Writes the mark at `x`; returns its width.
    fn draw(&self, x: f32, baseline: f32, ctx: &Context<'_>, ops: &mut Vec<DrawOp>) -> f32 {
        match self {
            InTempoRow::FreeTime => {
                // Guitar Pro writes "Free time" above the first measure whose metronome is off.
                ops.push(DrawOp::Text {
                    text: "Free time".to_owned(),
                    at: Point::new(x, baseline),
                    size: TEXT_SIZE,
                    font: TextFont::Bold,
                    anchor: TextAnchor::Start,
                    color: ColorToken::Annotation,
                });
                crate::pdf::bold_text_width("Free time", TEXT_SIZE)
            }
            InTempoRow::Tempo(tempo) | InTempoRow::Change(_, tempo) => {
                text::draw_tempo(x, baseline, tempo, ctx, ops)
            }
            InTempoRow::Feel(feel) => feel::draw_feel(x, baseline, *feel, ctx, ops),
        }
    }
}

/// The marks of a system's tempo row ("Free time", tempos, feels), written from left to
/// right: each starts where it belongs, or after the one before it.
#[derive(Debug)]
pub(crate) struct TempoRow {
    end: f32,
    /// Where the page's text ends (infinite on the screen).
    limit: f32,
    /// Where the last beat text of each row ends.
    text_ends: [f32; 2],
    /// Where the last chord that is its name alone ends.
    name_end: f32,
}

impl TempoRow {
    pub(crate) fn up_to(limit: f32) -> Self {
        let end = f32::NEG_INFINITY;
        TempoRow {
            end,
            limit,
            text_ends: NO_TEXT,
            name_end: f32::NEG_INFINITY,
        }
    }

    /// Writes a mark at `x` with `draw`, which returns its width; returns its left and
    /// right edge. `after` is the room the bar's marks still to come need.
    fn put(
        &mut self,
        x: f32,
        after: f32,
        ops: &mut Vec<DrawOp>,
        draw: impl Fn(f32, &mut Vec<DrawOp>) -> f32,
    ) -> (f32, f32) {
        let start = x.max(self.end + FEEL_GAP);
        let drawn = ops.len();
        let width = draw(start, ops);
        // One that would run off the page ends at its margin, before those after it.
        let back = (start + width + after - self.limit).max(0.0);
        let start = if back > 0.0 {
            ops.truncate(drawn);
            draw(start - back, ops);
            start - back
        } else {
            start
        };
        self.end = start + width;
        (start, self.end)
    }
}

/// Draws a measure's marks above its top staff (`top`) and its dynamics. Returns
/// its pieces of hairpins, for the line to draw whole.
pub(crate) fn draw(
    placed: Placed<'_>,
    rows: Rows,
    tops: Tops,
    ctx: &Context<'_>,
    tempo_row: &mut TempoRow,
    ops: &mut Vec<DrawOp>,
    clickable: &mut Vec<ScoreMark>,
) -> Vec<hairpins::Wedge> {
    let marks = placed.marks;
    let top = tops.top_line();
    let measure = placed.layout.index();
    let (xs, _) = placed
        .layout
        .column_positions(placed.content, placed.stretch);
    // Guitar Pro's beat text, left-aligned at its column; one that would run into the
    // text before it goes into the second row, when the system has one.
    let text_rows = beat_text_rows(placed.layout, &xs, &mut tempo_row.text_ends, ctx);
    for ((column, text), row) in placed.layout.beat_texts().zip(text_rows) {
        let Some(&x) = xs.get(column) else {
            continue;
        };
        let row = if rows.beat_text_second { row } else { 0 };
        let (size, width) = ctx.fitted(text, TEXT_SIZE);
        let column_x = x;
        let x = x.min(tempo_row.limit - width);
        let from = ops.len();
        ops.push(DrawOp::Text {
            text: text.to_owned(),
            at: Point::new(
                x,
                rows.baseline(rows.beat_text_row().saturating_add(row), top),
            ),
            size,
            font: TextFont::Regular,
            anchor: TextAnchor::Start,
            color: ColorToken::Annotation,
        });
        tag(ops, from, MarkKind::Text, None, column_x, top);
    }
    for (parts, row, kind) in [
        (
            &placed.marks.rasgueados,
            rows.rasgueado_row(),
            MarkKind::Rasgueado,
        ),
        (&placed.marks.barres, rows.barre_row(), MarkKind::Barre),
    ] {
        let baseline = rows.baseline(row, top);
        held::draw(parts, kind, &placed, &xs, baseline, ctx, ops);
    }
    sound::draw(
        &placed,
        &xs,
        rows.baseline(rows.sound_row(), top),
        ctx,
        ops,
        clickable,
    );
    // Chord diagrams, centered over their column, in the topmost row.
    for (column, (voice, beat, diagram)) in placed.layout.chord_diagrams() {
        let Some(&x) = xs.get(column) else {
            continue;
        };
        let bottom = rows.chord_bottom(top);
        // A name alone goes on after the one before it.
        let (x, half) = if diagram.hide_grid {
            let half = crate::pdf::bold_text_width(&diagram.name, chord::NAME_SIZE) / 2.0;
            let x = x
                .max(tempo_row.name_end + chord::NAMES_GAP + half)
                .min(tempo_row.limit - half);
            tempo_row.name_end = x + half;
            (x, half)
        } else {
            (x, chord::half_width(diagram))
        };
        // The grids stand in line, whether they have fingers or not.
        let fingers = if diagram.hide_grid {
            0.0
        } else {
            rows.chord_fingers()
        };
        let grid = bottom - fingers;
        let from = ops.len();
        chord::draw(x, grid, diagram, ops);
        tag(ops, from, MarkKind::Chord, None, x, top);
        clickable.push(ScoreMark::new(
            ScoreMarkKind::ChordDiagram {
                track: gscore_model::TrackIndex::new(marks.track),
                measure,
                voice: *voice,
                beat: *beat,
            },
            x - half,
            grid - chord::height(diagram),
            x + half,
            bottom,
        ));
    }
    for &(fermata, at) in &marks.fermatas {
        // Over the column of the beat it stands on.
        let x = placed
            .layout
            .column_at(at)
            .and_then(|column| xs.get(column))
            .or_else(|| xs.first())
            .copied()
            .unwrap_or(placed.content);
        let glyph = Glyph::Fermata(fermata);
        let bbox = ctx.fonts.music.bbox(glyph);
        let from = ops.len();
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(
                x - (bbox.x_min + bbox.x_max) / 2.0,
                rows.baseline(rows.fermata_row(), top),
            ),
            scale: 1.0,
            color: ColorToken::Notation,
        });
        tag(ops, from, MarkKind::Fermata, None, x, top);
    }
    if !rows.system {
        return draw_dynamics(placed, &xs, tops, ctx, ops);
    }
    if let Some(ending) = &marks.ending {
        let from = ops.len();
        text::draw_ending(
            placed.left,
            placed.right,
            ending,
            rows.baseline(rows.ending_row(), top),
            ops,
        );
        let goes_on = (ending.label.is_none(), !ending.closed);
        tag_run(ops, from, MarkKind::Ending, placed.left, top, goes_on);
    }
    if !marks.directions.is_empty() {
        directions::draw(
            placed,
            rows.baseline(rows.directions_row(), top),
            ctx,
            ops,
            clickable,
        );
    }
    let tempo_y = rows.baseline(rows.tempo_row(), top);
    let start = placed.left + 0.3;
    let own = marks.tempo.iter().map(InTempoRow::Tempo);
    let inner = marks.inner_tempos.iter();
    // The feel mark follows a tempo mark at the measure start.
    let row: Vec<InTempoRow<'_>> = (marks.free_time_starts.then_some(InTempoRow::FreeTime))
        .into_iter()
        .chain(own)
        .chain(marks.feel.map(InTempoRow::Feel))
        .chain(inner.map(|(share, tempo)| InTempoRow::Change(*share, tempo)))
        .collect();
    for (index, mark) in row.iter().enumerate() {
        let after = row.iter().skip(index.saturating_add(1));
        let after = after
            .map(|mark| FEEL_GAP + mark.draw(0.0, tempo_y, ctx, &mut Vec::new()))
            .sum();
        let at = match mark {
            InTempoRow::Change(share, _) => {
                let x = placed.layout.switch_x(&xs, *share, placed.right);
                x.unwrap_or(placed.left) - 0.5
            }
            _ => start,
        };
        let from = ops.len();
        let (left, right) = tempo_row.put(at, after, ops, |x, ops| mark.draw(x, tempo_y, ctx, ops));
        let (kind, anchor) = match mark {
            InTempoRow::FreeTime => (MarkKind::FreeTime, at),
            InTempoRow::Feel(_) => (MarkKind::Feel, at),
            InTempoRow::Tempo(_) => (MarkKind::Tempo, at + 0.5),
            InTempoRow::Change(..) => (MarkKind::TempoChange, at + 0.5),
        };
        tag(ops, from, kind, None, anchor, top);
        // The bar's own tempo mark can be clicked (a change inside the bar belongs to a
        // beat).
        if matches!(mark, InTempoRow::Tempo(_)) {
            clickable.push(ScoreMark::new(
                ScoreMarkKind::Tempo { measure },
                left,
                tempo_y - text::tempo_height(ctx),
                right,
                tempo_y + 0.3,
            ));
        }
    }
    if let Some(title) = &marks.section {
        let from = ops.len();
        let (left, frame_top, right, frame_bottom) = text::draw_section(
            placed.left,
            rows.baseline(rows.section_row(), top),
            title,
            ops,
        );
        tag(ops, from, MarkKind::Section, None, placed.left, top);
        clickable.push(ScoreMark::new(
            ScoreMarkKind::Section { measure },
            left,
            frame_top,
            right,
            frame_bottom,
        ));
    }
    draw_dynamics(placed, &xs, tops, ctx, ops)
}

/// Draws the dynamics under the measure's columns at `xs`; returns its pieces of hairpins.
fn draw_dynamics(
    placed: Placed<'_>,
    xs: &[f32],
    tops: Tops,
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> Vec<hairpins::Wedge> {
    let parts = &placed.marks.hairpins;
    if placed.marks.dynamics.is_empty() && parts.is_empty() {
        return Vec::new();
    }
    let beams = match tops.notation {
        Some(_) => placed.layout.beams_below(xs, tops.show_tab, ctx),
        None => Vec::new(),
    };
    let spots = dynamic_spots(&placed.marks.dynamics, xs, ctx);
    let wedges = parts
        .iter()
        .filter_map(|part| {
            let depth = hairpins::depth(placed.layout, part, xs, &beams);
            let baseline = dynamic_baseline(placed.layout, depth, tops, ctx);
            hairpins::wedge(&placed, part, xs, &spots, baseline, ctx)
        })
        .collect();
    for spot in spots {
        let depth = dynamic_depth(placed.layout, &spot, parts, xs, &beams, ctx);
        let y = dynamic_baseline(placed.layout, depth, tops, ctx) + spot.row as f32 * DYNAMIC_ROW;
        let glyph = Glyph::Dynamic(spot.dynamic);
        let bbox = ctx.fonts.music.bbox(glyph);
        let from = ops.len();
        ops.push(DrawOp::Glyph {
            glyph,
            at: Point::new(spot.left - bbox.x_min, y),
            scale: 1.0,
            color: ColorToken::Notation,
        });
        if let Some(&x) = xs.get(spot.column) {
            // Its staff's bottom line.
            let edge = match tops.notation {
                Some(top) => top + crate::notation::staff().height(),
                None => tops.tab + ctx.staff.height(),
            };
            tag(ops, from, MarkKind::Dynamic, None, x, edge);
        }
    }
    wedges
}

/// Gap between two dynamics side by side.
const DYNAMIC_GAP: f32 = 0.3;
/// How far a dynamic may move right of its note to clear the one before it.
const DYNAMIC_NUDGE: f32 = 1.0;
/// From one row of dynamics to the second, under it.
const DYNAMIC_ROW: f32 = 2.6;

/// Where a dynamic is drawn: its left edge, and its row (0, or 1 under it).
#[derive(Debug, Clone, Copy)]
struct DynamicSpot {
    column: usize,
    dynamic: Dynamic,
    left: f32,
    row: usize,
}

impl DynamicSpot {
    fn right(&self, ctx: &Context<'_>) -> f32 {
        let bbox = ctx.fonts.music.bbox(Glyph::Dynamic(self.dynamic));
        self.left + bbox.x_max - bbox.x_min
    }
}

/// Where the dynamics under the columns at `xs` go: centered under their notes, moved a
/// little right of the one before when they would touch it, or into a second row under
/// the first when changes come from note to note too fast for one row.
fn dynamic_spots(dynamics: &[(usize, Dynamic)], xs: &[f32], ctx: &Context<'_>) -> Vec<DynamicSpot> {
    let mut ends = [f32::MIN; 2];
    let mut spots = Vec::with_capacity(dynamics.len());
    for &(column, dynamic) in dynamics {
        let Some(&x) = xs.get(column) else {
            continue;
        };
        let bbox = ctx.fonts.music.bbox(Glyph::Dynamic(dynamic));
        let width = bbox.x_max - bbox.x_min;
        let natural = x - width / 2.0;
        let shift = |row: usize| {
            ends.get(row)
                .map_or(0.0, |end| (end + DYNAMIC_GAP - natural).max(0.0))
        };
        let row = if shift(0) <= DYNAMIC_NUDGE {
            0
        } else if shift(1) <= DYNAMIC_NUDGE || shift(1) < shift(0) {
            1
        } else {
            0
        };
        let left = natural + shift(row);
        if let Some(end) = ends.get_mut(row) {
            *end = left + width;
        }
        spots.push(DynamicSpot {
            column,
            dynamic,
            left,
            row,
        });
    }
    spots
}

/// Whether the dynamics of `marks` at the measure's natural spacing need a second row.
fn dynamic_rows(layout: &MeasureLayout, marks: &MeasureMarks, ctx: &Context<'_>) -> usize {
    let (xs, _) = layout.column_positions(0.0, 1.0);
    dynamic_spots(&marks.dynamics, &xs, ctx)
        .iter()
        .map(|spot| spot.row)
        .max()
        .unwrap_or(0)
}

/// How far below the notation staff's bottom line the baseline of the dynamic at `spot`
/// goes (columns at `xs`): below the lowest ink of every column the mark spans,
/// accidentals, downward stems and the `beams` under it (see
/// [`MeasureLayout::beams_below`]) included, at least [`DYNAMIC_BELOW_STAFF`], and level with the hairpins beside it.
fn dynamic_depth(
    layout: &MeasureLayout,
    spot: &DynamicSpot,
    parts: &[hairpins::Part],
    xs: &[f32],
    beams: &[(f32, f32, f32)],
    ctx: &Context<'_>,
) -> f32 {
    let bbox = ctx.fonts.music.bbox(Glyph::Dynamic(spot.dynamic));
    let Some(&x) = xs.get(spot.column) else {
        return DYNAMIC_BELOW_STAFF;
    };
    let half = (bbox.x_max - bbox.x_min) / 2.0;
    let (left, right) = (x - half, x + half);
    let deepest = xs
        .iter()
        .enumerate()
        .filter(|&(_, &at)| at + COLUMN_RIGHT_REACH > left && at - COLUMN_LEFT_REACH < right)
        .filter_map(|(index, _)| layout.column_depth(index))
        // A beam joining notes further off may hang lower than the stems the mark spans.
        .chain(
            beams
                .iter()
                .filter(|&&(from, to, _)| from < right && to > left)
                .map(|&(_, _, depth)| depth),
        )
        .fold(f32::MIN, f32::max);
    DYNAMIC_BELOW_STAFF
        .max(deepest + DYNAMIC_CLEARANCE + bbox.y_max)
        .max(hairpins::depth_beside(
            layout,
            parts,
            spot.column,
            xs,
            beams,
        ))
}

/// The deepest baseline of a measure's dynamics and hairpins below its notation staff (0
/// without them), at the measure's natural spacing: a system stretched wider only moves its
/// columns apart, so this is what the gap above the tab must leave room for.
pub(crate) fn dynamics_depth(
    layout: &MeasureLayout,
    marks: &MeasureMarks,
    ctx: &Context<'_>,
) -> f32 {
    if ctx.notation.is_none() {
        return 0.0;
    }
    let (xs, _) = layout.column_positions(0.0, 1.0);
    if marks.dynamics.is_empty() && marks.hairpins.is_empty() {
        return 0.0;
    }
    let beams = layout.beams_below(&xs, true, ctx);
    dynamic_spots(&marks.dynamics, &xs, ctx)
        .iter()
        .map(|spot| {
            dynamic_depth(layout, spot, &marks.hairpins, &xs, &beams, ctx)
                + spot.row as f32 * DYNAMIC_ROW
        })
        .chain(
            marks
                .hairpins
                .iter()
                .map(|part| hairpins::depth(layout, part, &xs, &beams)),
        )
        .fold(0.0, f32::max)
}

/// How far below a notation staff without a tab the dynamics' baseline is when its notes ask
/// for `depth`: the P.M. and let ring rows are there too (`drop` further down past low notes),
/// and the dynamics go under them.
pub(crate) fn depth_past_lanes(layout: &MeasureLayout, depth: f32, drop: f32) -> f32 {
    let lanes = layout.under_staff_lanes(false) as f32 * TAB_LANE_GAP;
    (depth + lanes).max(drop + lanes + DYNAMIC_BELOW_STAFF)
}

/// The baseline of the dynamics' row: `depth` below the notation staff, clear of every note
/// over it (the system leaves room for it above the tab), or below the tab and its P.M./let
/// ring rows when there is no notation.
fn dynamic_baseline(layout: &MeasureLayout, depth: f32, tops: Tops, ctx: &Context<'_>) -> f32 {
    match tops.notation {
        Some(notation_top) => {
            let bottom = notation_top + crate::notation::staff().height();
            if tops.show_tab {
                bottom + depth
            } else {
                bottom + depth_past_lanes(layout, depth, tops.under_drop)
            }
        }
        None => {
            let lanes = layout.under_staff_lanes(layout.tuplets_below(ctx)) as f32;
            tops.tab
                + ctx.staff.height()
                + layout.rhythm_depth()
                + TAB_FIRST_LANE
                + lanes * TAB_LANE_GAP
                + TAB_DYNAMIC_DROP
        }
    }
}

/// How far under a tab staff's bottom line its own ink reaches: the low fret numbers, the
/// rhythm, the P.M. and let ring rows, and dynamics when no notation staff carries them.
pub(crate) fn below_tab_depth(
    layout: &MeasureLayout,
    marks: &MeasureMarks,
    notation: bool,
    ctx: &Context<'_>,
) -> f32 {
    /// Half a fret number hangs below the bottom line.
    const FRET_HALF: f32 = 0.7;
    // A tab without notation, or with its own rhythm, writes its tuplets in the first row.
    let lanes = layout.under_staff_lanes(layout.tuplets_below(ctx));
    let rhythm = layout.rhythm_depth();
    let rows = if lanes == 0 {
        FRET_HALF.max(rhythm)
    } else {
        rhythm + TAB_FIRST_LANE + (lanes as f32 - 1.0) * TAB_LANE_GAP + 0.4
    };
    if notation || (marks.dynamics.is_empty() && marks.hairpins.is_empty()) {
        rows
    } else {
        rhythm
            + TAB_FIRST_LANE
            + lanes as f32 * TAB_LANE_GAP
            + TAB_DYNAMIC_DROP
            + 0.5
            + dynamic_rows(layout, marks, ctx) as f32 * DYNAMIC_ROW
    }
}

/// The row (0, or 1 above it) of each beat text of `layout` with its columns at `xs`, in
/// the order of [`MeasureLayout::beat_texts`]: a text that would run into the one before
/// it in the first row goes into the second; when both are taken, it stays in the row
/// whose text ends first (two rows at most). `ends` is where the texts of the bars before it
/// on the line end ([`NO_TEXT`] at its start).
fn beat_text_rows(
    layout: &MeasureLayout,
    xs: &[f32],
    ends: &mut [f32; 2],
    ctx: &Context<'_>,
) -> Vec<usize> {
    /// Room between two beat texts in one row.
    const GAP: f32 = 0.5;
    layout
        .beat_texts()
        .map(|(column, text)| {
            let left = xs.get(column).copied().unwrap_or(f32::MIN);
            let fits = |end: f32| end + GAP <= left;
            let row = match *ends {
                [first, _] if fits(first) => 0,
                [_, second] if fits(second) => 1,
                [first, second] => usize::from(second < first),
            };
            if let Some(end) = ends.get_mut(row) {
                *end = left + ctx.fonts.text.width(text, TEXT_SIZE);
            }
            row
        })
        .collect()
}

/// The ends of [`beat_text_rows`] where no text is written yet.
const NO_TEXT: [f32; 2] = [f32::MIN; 2];

/// Whether a beat text of a line of bars, stretched by `stretch`, needs the second row: it
/// would run into the one before it, in its own bar or the one before.
pub(crate) fn needs_second_beat_text_row(
    line: &[Arc<MeasureLayout>],
    marks: &[MeasureMarks],
    stretch: f32,
    ctx: &Context<'_>,
) -> bool {
    if !line.iter().any(|layout| layout.has_beat_text()) {
        return false;
    }
    let (mut x, mut ends) = (0.0, NO_TEXT);
    line.iter().zip(marks).any(|(layout, marks)| {
        let (before, after) = marks.extra_width(ctx);
        let (xs, _) = layout.column_positions(x + before, stretch);
        x += before + layout.width(stretch) + after;
        beat_text_rows(layout, &xs, &mut ends, ctx).contains(&1)
    })
}

/// Font size of the text over an end repeat: larger than the bar numbers beside it, which
/// matter less.
pub(crate) const REPEAT_COUNT_SIZE: f32 = 1.5;

/// The text over an end repeat that is played more than twice ("x3").
pub(crate) fn repeat_count(marks: &MeasureMarks) -> Option<String> {
    marks
        .repeat
        .end_repeats
        .filter(|&jumps| jumps > 1)
        .map(|jumps| format!("x{}", u16::from(jumps).saturating_add(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_are_labelled_by_their_passes() {
        assert_eq!(ending_label(0b1), "1.");
        assert_eq!(ending_label(0b101), "1., 3.");
        assert_eq!(ending_label(0b1000_0000), "8.");
    }

    #[test]
    fn rows_stack_from_the_staff_up() {
        let rows = Rows {
            fermata: false,
            endings: true,
            tempo: false,
            section: true,
            ..Rows::default()
        };
        assert_eq!((rows.tempo_row(), rows.section_row()), (1, 1));
        assert_eq!(rows.height(), 2.0 * ROW_HEIGHT);
        assert_eq!(Rows::default().height(), 0.0);
        assert!(rows.baseline(1, 10.0) < rows.baseline(0, 10.0));
        // Beat effects and a notation-only staff's ornaments sit below the text rows.
        let effects = Rows {
            beat_effects: true,
            ornaments: true,
            ..rows
        };
        assert_eq!(effects.height(), rows.height() + BEAT_ROW + ORNAMENT_BAND);
        assert!(effects.baseline(0, 10.0) < rows.baseline(0, 10.0));
        let with_fermata = Rows {
            fermata: true,
            ..rows
        };
        assert_eq!(
            (with_fermata.tempo_row(), with_fermata.section_row()),
            (2, 2)
        );
        assert_eq!(with_fermata.height(), 3.0 * ROW_HEIGHT);
    }

    #[test]
    fn a_repeat_count_is_shown_from_three_passes() {
        let mut marks = MeasureMarks::default();
        assert_eq!(repeat_count(&marks), None);
        marks.repeat.end_repeats = Some(1);
        assert_eq!(repeat_count(&marks), None);
        marks.repeat.end_repeats = Some(3);
        assert_eq!(repeat_count(&marks), Some("x4".to_owned()));
    }
}
