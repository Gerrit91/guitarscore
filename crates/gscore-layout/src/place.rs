//! Where things are on a laid-out page: systems, measures and beats. The app uses this to
//! draw the edit cursor and to find the beat and string under a mouse click, without
//! looking into the draw operations.

use gscore_model::{BeatIndex, MeasureIndex, StaffIndex, VoiceIndex};

use crate::draw::{ColorToken, DrawOp, Point, Rect};
use crate::measure::is_notehead;

/// Width of the cursor box around a fret number, in staff spaces.
const CURSOR_WIDTH: f32 = 1.8;
/// Height of a notation staff, in staff spaces.
const NOTATION_HEIGHT: f32 = 4.0;
/// How far above or below its staff a note can be placed with the pointer, in staff spaces.
const LINE_REACH: f32 = 5.0;
/// How far above a system's top and below its bottom a click still counts, in staff spaces.
const HIT_MARGIN: f32 = 2.0;

/// One line of measures.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemPlace {
    /// The top line of the topmost staff (notation, or the tab without notation).
    pub top: f32,
    /// The tab staff's top line.
    pub tab_top: f32,
    /// Distance between two tab lines.
    pub string_spacing: f32,
    /// Lines (strings) of the tab staff.
    pub strings: usize,
    /// The notation staff's top line, if it is shown.
    pub notation_top: Option<f32>,
    /// Whether the tab is shown; without it, its lines above lie on the notation staff.
    pub shows_tab: bool,
}

impl SystemPlace {
    /// The tab staff's bottom line.
    pub fn tab_bottom(&self) -> f32 {
        let gaps = self.strings.saturating_sub(1) as f32;
        self.tab_top + gaps * self.string_spacing
    }

    /// The y of `string` (1 = top line).
    pub fn string_y(&self, string: u8) -> f32 {
        self.tab_top + f32::from(string.saturating_sub(1)) * self.string_spacing
    }
}

/// One beat's column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatPlace {
    /// The voice.
    pub voice: VoiceIndex,
    /// The beat in that voice.
    pub beat: BeatIndex,
    /// The column's center.
    pub x: f32,
    /// How far its notes reach.
    pub reach: Reach,
}

/// How far the notes of a beat reach, in staff spaces.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reach {
    /// Left of the column's center, grace notes and accidentals included.
    pub left: f32,
    /// Right of it.
    pub right: f32,
    /// Above the topmost staff line of its system, stems and beams included.
    pub above: f32,
    /// Below the lowest staff line of its system.
    pub below: f32,
}

impl MeasurePlace {
    /// Notes how high and low the notes of each beat go, from `ops`, what this measure alone
    /// was drawn with: the noteheads, and the stems, which end at their beams' outer edges.
    pub(crate) fn see(&mut self, ops: &[DrawOp], system: &SystemPlace, stem: f32) {
        /// Half a notehead's height.
        const HEAD: f32 = 0.5;
        /// How far beside its column a beat's stem can stand.
        const BESIDE: f32 = 0.9;
        let (top, bottom) = (system.top, system.tab_bottom());
        for op in ops {
            let (x, high, low) = match op {
                DrawOp::Glyph { glyph, at, .. } if is_notehead(*glyph) => {
                    (at.x + HEAD, at.y - HEAD, at.y + HEAD)
                }
                DrawOp::Line {
                    from,
                    to,
                    thickness,
                    color: ColorToken::Notation | ColorToken::VoiceNotation(_),
                } if (from.x - to.x).abs() < 1e-3 && *thickness <= stem + 1e-3 => {
                    (from.x, from.y.min(to.y), from.y.max(to.y))
                }
                _ => continue,
            };
            for beat in &mut self.beats {
                let reach = &mut beat.reach;
                let own = beat.x - reach.left.max(BESIDE)..=beat.x + reach.right.max(BESIDE);
                if own.contains(&x) {
                    reach.above = reach.above.max(top - high);
                    reach.below = reach.below.max(low - bottom);
                }
            }
        }
    }
}

/// One measure on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasurePlace {
    /// The measure.
    pub measure: MeasureIndex,
    /// Index into [`Places::systems`].
    pub system: usize,
    /// Where the measure starts (after the previous barline).
    pub left: f32,
    /// Where it ends (its barline).
    pub right: f32,
    /// The first column's center: where a beat goes in a measure without beats.
    pub content: f32,
    /// Its beats, in column order.
    pub beats: Vec<BeatPlace>,
    /// Whether it is one of the bars of a multi-bar rest, which has a fixed width: its beats
    /// and barlines are not drawn and cannot be moved.
    pub in_rest_run: bool,
    /// The step of the written scale (`octave * 7 + letter`, C4 is 28) on the notation
    /// staff's bottom line; `None` for a drum kit, whose lines are no pitches.
    pub bottom_line: Option<i32>,
}

/// A line or space of a notation staff found under a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineHit {
    /// The measure.
    pub measure: MeasureIndex,
    /// Which staff of the track it is.
    pub staff: StaffIndex,
    /// The step of the written scale (see [`MeasurePlace::bottom_line`]).
    pub step: i32,
}

/// A beat and string found under a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// The measure.
    pub measure: MeasureIndex,
    /// The voice.
    pub voice: VoiceIndex,
    /// The beat (0 in a measure without beats).
    pub beat: BeatIndex,
    /// The string, 1 = highest.
    pub string: u8,
    /// Which staff of the track the point was on (0 for most tracks).
    pub staff: StaffIndex,
}

/// Where the systems, measures and beats of one staff are.
#[derive(Debug, Clone, PartialEq)]
pub struct Places {
    /// The track's staff these places are of.
    pub staff: StaffIndex,
    /// The systems, top to bottom.
    pub systems: Vec<SystemPlace>,
    /// The measures, in order.
    pub measures: Vec<MeasurePlace>,
}

impl Default for Places {
    fn default() -> Self {
        Places {
            staff: StaffIndex::new(0),
            systems: Vec::new(),
            measures: Vec::new(),
        }
    }
}

/// How far `y` is above `top` or below `bottom`; 0 between them.
fn outside(y: f32, top: f32, bottom: f32) -> f32 {
    (top - y).max(y - bottom).max(0.0)
}

impl Places {
    /// The place of `measure`.
    pub fn measure(&self, measure: MeasureIndex) -> Option<&MeasurePlace> {
        // Measures are stored in order, so the index usually matches the position.
        self.measures
            .get(measure.get())
            .filter(|m| m.measure == measure)
            .or_else(|| self.measures.iter().find(|m| m.measure == measure))
    }

    /// The x of a beat and its system. A beat the page does not show (in a measure without
    /// beats, or a placeholder) sits at the measure's first column.
    pub fn beat_x(
        &self,
        measure: MeasureIndex,
        voice: VoiceIndex,
        beat: BeatIndex,
    ) -> Option<(f32, &SystemPlace)> {
        let place = self.measure(measure)?;
        let system = self.systems.get(place.system)?;
        let x = place
            .beats
            .iter()
            .find(|b| b.voice == voice && b.beat == beat)
            .map_or(place.content, |b| b.x);
        Some((x, system))
    }

    /// The cursor box around `string` of a beat.
    pub fn cursor_rect(
        &self,
        measure: MeasureIndex,
        voice: VoiceIndex,
        beat: BeatIndex,
        string: u8,
    ) -> Option<Rect> {
        let (x, system) = self.beat_x(measure, voice, beat)?;
        let y = system.string_y(string);
        let height = system.string_spacing;
        Some(Rect {
            origin: Point::new(x - CURSOR_WIDTH / 2.0, y - height / 2.0),
            width: CURSOR_WIDTH,
            height,
        })
    }

    /// The y of the line or space `step` on the notation staff in `measure`.
    pub fn line_y(&self, measure: MeasureIndex, step: i32) -> Option<f32> {
        let place = self.measure(measure)?;
        let top = self.systems.get(place.system)?.notation_top?;
        Some(crate::notation::y_of(
            top,
            step.saturating_sub(place.bottom_line?),
        ))
    }

    /// The step on the middle line of the staff `hit` is on.
    pub fn middle(&self, hit: LineHit) -> Option<i32> {
        Some(self.measure(hit.measure)?.bottom_line?.saturating_add(4))
    }

    /// The cursor box around the line or space `step` of a beat on the notation staff.
    pub fn line_rect(
        &self,
        measure: MeasureIndex,
        voice: VoiceIndex,
        beat: BeatIndex,
        step: i32,
    ) -> Option<Rect> {
        let (x, _) = self.beat_x(measure, voice, beat)?;
        let y = self.line_y(measure, step)?;
        Some(Rect {
            origin: Point::new(x - CURSOR_WIDTH / 2.0, y - 0.5),
            width: CURSOR_WIDTH,
            height: 1.0,
        })
    }

    /// The y of each ledger line a note on `step` needs.
    pub fn ledger_ys(&self, measure: MeasureIndex, step: i32) -> Vec<f32> {
        let bottom = self.measure(measure).and_then(|place| place.bottom_line);
        let Some(bottom) = bottom else {
            return Vec::new();
        };
        crate::notation::ledger_positions(step.saturating_sub(bottom))
            .into_iter()
            .filter_map(|position| self.line_y(measure, bottom.saturating_add(position)))
            .collect()
    }

    /// The line or space of a notation staff under `point`, on or near the staff, and how far
    /// the point is from it. Between the notation and its tablature, the nearer one counts.
    pub fn line_at(&self, point: Point) -> Option<(f32, LineHit)> {
        self.systems
            .iter()
            .enumerate()
            .filter_map(|(index, system)| {
                let top = system.notation_top?;
                let away = outside(point.y, top, top + NOTATION_HEIGHT);
                let tab = outside(point.y, system.tab_top, system.tab_bottom());
                if away > LINE_REACH || (system.shows_tab && tab < away) {
                    return None;
                }
                let place = self
                    .measures
                    .iter()
                    .find(|m| m.system == index && point.x >= m.left && point.x < m.right)?;
                // Within the reach, so the cast is in range.
                let position = ((top + NOTATION_HEIGHT - point.y) * 2.0).round() as i32;
                let hit = LineHit {
                    measure: place.measure,
                    staff: self.staff,
                    step: place.bottom_line?.saturating_add(position),
                };
                Some((away, hit))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The column of a beat from the top staff to the tab's bottom line, for a highlight.
    pub fn column_rect(
        &self,
        measure: MeasureIndex,
        voice: VoiceIndex,
        beat: BeatIndex,
    ) -> Option<Rect> {
        let (x, system) = self.beat_x(measure, voice, beat)?;
        let top = system.top - 1.0;
        Some(Rect {
            origin: Point::new(x - CURSOR_WIDTH / 2.0, top),
            width: CURSOR_WIDTH,
            height: system.tab_bottom() + 1.0 - top,
        })
    }

    /// Like [`Places::column_rect`], but `progress` (0 to 1) of the way to where the next
    /// beat is, for a cursor that glides through the beats while playing. The next beat is
    /// the voice's next one in the measure; after the last, the first beat of
    /// `next_measure` (the measure played next) when it is on the same system, or else the
    /// barline.
    pub fn glide_rect(
        &self,
        measure: MeasureIndex,
        voice: VoiceIndex,
        beat: BeatIndex,
        progress: f32,
        next_measure: Option<MeasureIndex>,
    ) -> Option<Rect> {
        let mut rect = self.column_rect(measure, voice, beat)?;
        let place = self.measure(measure)?;
        let x = rect.origin.x + CURSOR_WIDTH / 2.0;
        let in_measure = place
            .beats
            .iter()
            .filter(|b| b.voice == voice && b.beat > beat)
            .min_by_key(|b| b.beat)
            .map(|b| b.x);
        let target = in_measure
            .or_else(|| {
                let next = self.measure(next_measure?)?;
                // Only the bar right after this one: a jump back (a repeat) ends at the barline.
                (next.system == place.system && (next.left - place.right).abs() < 0.01).then(|| {
                    next.beats
                        .iter()
                        .filter(|b| b.voice == voice)
                        .min_by_key(|b| b.beat)
                        .map_or(next.content, |b| b.x)
                })
            })
            .unwrap_or(place.right);
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Never backwards: a beat drawn left of the last one (another voice's order) holds.
        let step = (target - x).max(0.0);
        rect.origin.x += step * progress;
        Some(rect)
    }

    /// The whole measure from its start to its barline, from the top staff to the tab's
    /// bottom line (the same height as [`Places::column_rect`]).
    pub fn measure_rect(&self, measure: MeasureIndex) -> Option<Rect> {
        let place = self.measure(measure)?;
        let system = self.systems.get(place.system)?;
        let top = system.top - 1.0;
        Some(Rect {
            origin: Point::new(place.left, top),
            width: place.right - place.left,
            height: system.tab_bottom() + 1.0 - top,
        })
    }

    /// How far `point` is above or below the nearest system's staves (0 on them); `None`
    /// without systems. With several tracks, a point belongs to the nearest one's staves.
    pub fn distance(&self, point: Point) -> Option<f32> {
        self.systems
            .iter()
            .map(|s| outside(point.y, s.top, s.tab_bottom()))
            .min_by(f32::total_cmp)
    }

    /// The beat and string nearest to `point`, if it is on a system: the nearest column of
    /// the measure under it, and the nearest string.
    pub fn hit(&self, point: Point) -> Option<Hit> {
        self.hit_where(point, None)
    }

    /// Like [`Places::hit`], but only beats of `voice` count (a drag that selects beats of
    /// one voice); a measure without beats in that voice gives its beat 0.
    pub fn hit_in_voice(&self, point: Point, voice: VoiceIndex) -> Option<Hit> {
        self.hit_where(point, Some(voice))
    }

    fn hit_where(&self, point: Point, only: Option<VoiceIndex>) -> Option<Hit> {
        let (index, system) = self.systems.iter().enumerate().find(|(_, s)| {
            point.y >= s.top - HIT_MARGIN && point.y <= s.tab_bottom() + HIT_MARGIN
        })?;
        let place = self
            .measures
            .iter()
            .find(|m| m.system == index && point.x >= m.left && point.x < m.right)?;
        let nearest = place
            .beats
            .iter()
            .filter(|b| only.is_none_or(|voice| b.voice == voice))
            .min_by(|a, b| {
                (a.x - point.x)
                    .abs()
                    .total_cmp(&(b.x - point.x).abs())
                    // Prefer the first voice where columns coincide.
                    .then(a.voice.cmp(&b.voice))
            });
        let none = (only.unwrap_or(VoiceIndex::new(0)), BeatIndex::new(0));
        let (voice, beat) = nearest.map_or(none, |b| (b.voice, b.beat));
        let strings = system.strings.max(1);
        let line = if system.string_spacing > 0.0 {
            ((point.y - system.tab_top) / system.string_spacing).round()
        } else {
            0.0
        };
        // Clamped to the staff, so the cast is in range.
        let line = line.clamp(0.0, strings.saturating_sub(1) as f32) as u8;
        Some(Hit {
            measure: place.measure,
            voice,
            beat,
            string: line.saturating_add(1),
            staff: self.staff,
        })
    }
}
