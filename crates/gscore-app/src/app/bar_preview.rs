//! A few bars of one track drawn as a small score, as the diff and the merge views show
//! them: the layout of a bar range, its painting on paper with coloured frames over beats,
//! bars or single notes, and which framed place a click hit.

use std::sync::Arc;

use egui::{Color32, Sense, Stroke, vec2};
use gscore_layout::{
    ColorToken, DrawOp, Fonts, Layout, LayoutOptions, MusicFont, MusicFontChoice, Point, Theme,
    ops_span,
};
use gscore_model::{
    BeatIndex, BeatPosition, MeasureIndex, Song, SongTextField, StaffIndex, TrackIndex,
    TrackStaves, VoiceIndex,
};

use crate::app::style;
use crate::canvas::{self, Arrangement, POINTS_PER_SPACE, Surface};
use crate::excerpt::bars_copy;

/// How much larger the previews are drawn when there is room: the bars shown are few, so
/// the space is better spent on making them readable.
pub(in crate::app) const ROOMY: f32 = 1.3;

/// How a preview is drawn: the colours, the music font, the zoom and the fonts (for
/// frames fitted to the notes).
#[derive(Clone, Copy)]
pub(in crate::app) struct Look<'a> {
    pub(in crate::app) palette: &'a Theme,
    pub(in crate::app) music: MusicFontChoice,
    pub(in crate::app) zoom: f32,
    pub(in crate::app) fonts: Option<&'a Fonts>,
}

/// A coloured frame over part of a preview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct Frame {
    /// The local measure in the previewed range.
    pub(in crate::app) measure: usize,
    pub(in crate::app) target: HighlightTarget,
    pub(in crate::app) color: Color32,
    /// How strong its wash and its edge are (0 to 1).
    pub(in crate::app) fill: f32,
    pub(in crate::app) edge: f32,
    /// Its edge's width in points.
    pub(in crate::app) width: f32,
    /// What a click on it means to the caller, if it can be clicked.
    pub(in crate::app) hit: Option<usize>,
}

impl Frame {
    /// A light wash with a thin edge, as the diff marks a change (the notes and fret
    /// numbers under it stay readable).
    pub(in crate::app) fn wash(measure: usize, target: HighlightTarget, color: Color32) -> Self {
        let (fill, edge) = match target {
            HighlightTarget::Bar => (0.04, 0.30),
            HighlightTarget::Beat { .. }
            | HighlightTarget::BeatText { .. }
            | HighlightTarget::Lyrics => (0.10, 0.45),
            HighlightTarget::Sign(_) => (0.16, 0.90),
            HighlightTarget::String { .. } => (0.16, 0.70),
        };
        Frame {
            measure,
            target,
            color,
            fill,
            edge,
            width: 1.0,
            hit: None,
        }
    }
}

/// Where playback is in a preview, for the moving cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct PlaybackCursor {
    /// The local measure in the previewed range.
    pub(in crate::app) measure: usize,
    pub(in crate::app) voice: usize,
    pub(in crate::app) beat: usize,
    /// How far through that beat (0 to 1), for a cursor that glides.
    pub(in crate::app) progress: f32,
    /// The local measure played next, when it continues on the same line.
    pub(in crate::app) next_measure: Option<usize>,
}

/// A beat of a preview: its local measure in the previewed range, voice and beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct Spot {
    pub(in crate::app) measure: usize,
    pub(in crate::app) voice: usize,
    pub(in crate::app) beat: usize,
}

/// Where a click in a preview landed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) struct PreviewHit {
    /// The clickable frame (a conflict side) clicked, by its `hit`.
    pub(in crate::app) frame: Option<usize>,
    /// The score beat clicked, to move playback there while the preview plays.
    pub(in crate::app) spot: Option<Spot>,
}

/// Paints `layout` on paper, as tall as `span` (what it draws, in staff spaces), with the
/// `selected` measure outlined and `frames` over it. Returns what was clicked: a frame's
/// `hit`, or the beat under the pointer while `cursor` (playback) is shown. `label` names
/// the preview for screen readers. `cursor` draws the playback cursor over the bars.
#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn paint(
    ui: &mut egui::Ui,
    label: &str,
    layout: &Layout,
    span: Option<(f32, f32)>,
    selected: Option<usize>,
    frames: &[Frame],
    cursor: Option<PlaybackCursor>,
    look: Look<'_>,
) -> PreviewHit {
    let scale = POINTS_PER_SPACE * look.zoom;
    let width = ui.available_width().max(80.0);
    // Everything the layout draws, with half a space of room; without a span (nothing
    // drawn) the staves' room from the first system.
    let (top_units, bottom_units) = span.map_or_else(
        || {
            let top = layout
                .places
                .systems
                .first()
                .map_or(0.0, |system| (system.top - 2.5).max(0.0));
            (top, layout.height)
        },
        |(top, bottom)| ((top - 0.5).max(0.0), bottom + 0.5),
    );
    let height_units = (bottom_units - top_units).max(5.0);
    let height = (height_units * scale + 8.0).max(48.0);
    let clickable = frames.iter().any(|frame| frame.hit.is_some());
    let seeking = cursor.is_some();
    let sense = if clickable || seeking {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(label);
        node.set_role(egui::Role::Image);
    });
    let painter = ui.painter_at(rect);
    let paper = canvas::color(look.palette.paper);
    let tokens = style::tokens(ui);
    painter.rect_filled(rect, 4.0, paper);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, tokens.line),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(4.0);
    let origin = egui::pos2(inner.left(), inner.top() - top_units * scale);
    let clip = painter.with_clip_rect(inner);
    let arrangement = Arrangement::new(layout, 1);
    canvas::paint(
        &clip,
        origin,
        layout,
        &arrangement,
        look.palette,
        look.zoom,
        inner,
        Surface::Screen,
        look.music,
    );
    let to_screen = |r: gscore_layout::Rect| {
        egui::Rect::from_min_size(
            egui::pos2(origin.x + r.origin.x * scale, origin.y + r.origin.y * scale),
            vec2(r.width * scale, r.height * scale),
        )
    };
    // A frame around the last bar line of a row reaches into the margin beside the score.
    let margin = inner.expand2(vec2(3.0, 0.0));
    let over = painter.with_clip_rect(margin);
    let to_frame = |r: gscore_layout::Rect| {
        let mut r = to_screen(r);
        if r.left() < margin.right() {
            r.max.x = r.max.x.min(margin.right());
        }
        r
    };
    if let Some(local) = selected
        && let Some(r) = framed_bar(layout, MeasureIndex::new(local))
    {
        let r = to_frame(r);
        over.rect_filled(r, 2.0, tokens.accent.gamma_multiply(0.06));
        over.rect_stroke(
            r,
            2.0,
            Stroke::new(1.2, tokens.accent),
            egui::StrokeKind::Inside,
        );
    }
    let pointer = response.hover_pos();
    let mut hovered_hit = None;
    for frame in frames {
        let local = MeasureIndex::new(frame.measure);
        let rects: Vec<gscore_layout::Rect> = match frame.target {
            HighlightTarget::Bar => framed_bar(layout, local).into_iter().collect(),
            HighlightTarget::Beat { voice, beat } => layout
                .places
                .column_rect(local, VoiceIndex::new(voice), BeatIndex::new(beat))
                .into_iter()
                .collect(),
            HighlightTarget::BeatText { voice, beat } => look
                .fonts
                .and_then(|fonts| beat_text_rect(layout, local, voice, beat, fonts))
                .into_iter()
                .collect(),
            HighlightTarget::Lyrics => look
                .fonts
                .map(|fonts| lyric_rects(layout, fonts))
                .unwrap_or_default(),
            HighlightTarget::Sign(sign) => sign_rects(layout, local, sign),
            HighlightTarget::String {
                voice,
                beat,
                string,
            } => layout
                .places
                .cursor_rect(local, VoiceIndex::new(voice), BeatIndex::new(beat), string)
                .into_iter()
                .collect(),
        };
        if rects.is_empty() {
            continue;
        }
        let mut screen_rects = Vec::with_capacity(rects.len());
        for mut rect in rects {
            // A beat or a bar is framed over its staves and, beyond them, exactly as far
            // as its own notes reach (ledger lines, stems): nothing else of the preview.
            if !matches!(
                frame.target,
                HighlightTarget::String { .. }
                    | HighlightTarget::BeatText { .. }
                    | HighlightTarget::Lyrics
                    | HighlightTarget::Sign(_)
            ) && let Some(fonts) = look.fonts
            {
                let (top, bottom) = ink_extent(layout, rect, &fonts.music);
                rect.height = bottom - top;
                rect.origin.y = top;
            }
            screen_rects.push(to_frame(rect));
        }
        let hovered = frame.hit.is_some()
            && pointer.is_some_and(|at| screen_rects.iter().any(|r| r.contains(at)));
        if hovered {
            hovered_hit = frame.hit;
        }
        let fill = if hovered {
            (frame.fill * 1.8).min(1.0)
        } else {
            frame.fill
        };
        for r in screen_rects {
            over.rect_filled(r, 2.0, frame.color.gamma_multiply(fill));
            over.rect_stroke(
                r,
                2.0,
                Stroke::new(frame.width, frame.color.gamma_multiply(frame.edge)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some(cursor) = cursor {
        let measure = MeasureIndex::new(cursor.measure);
        if let Some(bar) = layout.places.measure_rect(measure).map(to_screen) {
            canvas::paint_cursor_bar(&clip, bar, look.palette);
        }
        let column = layout
            .places
            .glide_rect(
                measure,
                VoiceIndex::new(cursor.voice),
                BeatIndex::new(cursor.beat),
                cursor.progress,
                cursor.next_measure.map(MeasureIndex::new),
            )
            .map(to_screen);
        canvas::paint_cursor(&clip, column, None, look.palette);
    }
    let over_score = seeking && pointer.is_some_and(|at| inner.contains(at));
    if hovered_hit.is_some() || over_score {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !response.clicked() {
        return PreviewHit::default();
    }
    if seeking {
        let spot = response
            .interact_pointer_pos()
            .map(|pos| Point::new((pos.x - origin.x) / scale, (pos.y - origin.y) / scale))
            .and_then(|point| layout.hit(point))
            .map(|(_, hit)| Spot {
                measure: hit.measure.get(),
                voice: hit.voice.get(),
                beat: hit.beat.get(),
            });
        return PreviewHit { frame: None, spot };
    }
    PreviewHit {
        frame: hovered_hit,
        spot: None,
    }
}

/// The excerpt tick where `spot` (a beat of the previewed, played range) starts.
pub(in crate::app) fn spot_tick(
    sequence: &gscore_play::Sequence,
    song: &Song,
    track: usize,
    spot: Spot,
) -> Option<u64> {
    let at = BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(spot.measure),
        voice: VoiceIndex::new(spot.voice),
        beat: BeatIndex::new(spot.beat),
    };
    sequence.tick_of(song, at)
}

/// What part of the layout a highlight covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum HighlightTarget {
    /// The whole measure (the rhythm changed).
    Bar,
    /// The whole beat column (beat fields changed or a beat was added/removed).
    Beat { voice: usize, beat: usize },
    /// The beat's text above the staves (only the text changed).
    BeatText { voice: usize, beat: usize },
    /// The lyric syllables under (or between) the staves in the measure.
    Lyrics,
    /// A sign of the bar itself (a section, a tempo, a repeat, ...).
    Sign(BarSign),
    /// One string of a beat (a note was added, removed or changed).
    String {
        voice: usize,
        beat: usize,
        string: u8,
    },
}

/// A sign a bar has for every track, or its place at one of the bar lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum BarSign {
    Section,
    Tempo,
    Key,
    Time,
    Directions,
    Feel,
    FreeTime,
    Fermata,
    Ending,
    /// A sound switch at a place in the bar, in thousandths.
    Sound(u16),
    /// The bar line it starts at (a start repeat).
    Start,
    /// The bar line it ends at (an end repeat, a double bar).
    End,
}

/// The room between a bar line and the frame around it, in staff spaces.
const LINE_ROOM: f32 = 0.35;

/// `measure`'s box for a frame: past the bar line it ends at, which the frame would hide.
fn framed_bar(layout: &Layout, measure: MeasureIndex) -> Option<gscore_layout::Rect> {
    let mut rect = layout.places.measure_rect(measure)?;
    if let Some(line) = bar_line_rect(layout, measure, true) {
        rect.width = line.origin.x + line.width - rect.origin.x;
    }
    Some(rect)
}

/// The bar line `measure` starts or ends at, with its second line and a repeat's dots, and
/// the same little room on both sides, clear of the notes beside it.
fn bar_line_rect(layout: &Layout, measure: MeasureIndex, end: bool) -> Option<gscore_layout::Rect> {
    use gscore_layout::{ColorToken, DrawOp};
    /// How far into the bar its line can reach, in staff spaces.
    const REACH: f32 = 2.0;
    /// How wide a repeat's dot is, in staff spaces.
    const DOT: f32 = 0.4;
    let mut rect = layout.places.measure_rect(measure)?;
    let (left, right) = (rect.origin.x, rect.origin.x + rect.width);
    let (top, bottom) = (rect.origin.y, rect.origin.y + rect.height);
    let end_from = right - REACH.min(rect.width / 2.0);
    let (from, to) = if end {
        // A repeat sign is drawn past the bar's box, before the next bar's.
        let system = layout.places.measure(measure)?.system;
        let next = layout
            .places
            .measure(MeasureIndex::new(measure.get().saturating_add(1)));
        let next = next.filter(|next| next.system == system);
        (end_from, next.map_or(right + REACH, |next| next.left))
    } else {
        // A start repeat's dots: after the clef and signatures where a line starts.
        let dots = layout.ops.iter().find_map(|op| match op {
            DrawOp::Glyph {
                at,
                color: ColorToken::Barline,
                ..
            } if (left..end_from).contains(&at.x) && (top..=bottom).contains(&at.y) => Some(at.x),
            _ => None,
        });
        dots.map_or((left, left), |dots| (dots + DOT - REACH, dots + DOT))
    };
    let drawn = layout.ops.iter().filter_map(|op| {
        let (x, half, y) = match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                color: ColorToken::Barline,
            } if (from.x - to.x).abs() < 0.01 => (from.x, thickness / 2.0, (from.y + to.y) / 2.0),
            DrawOp::Glyph {
                at,
                color: ColorToken::Barline,
                ..
            } => (at.x + DOT / 2.0, DOT / 2.0, at.y),
            _ => return None,
        };
        ((from..=to).contains(&x) && (top..=bottom).contains(&y)).then_some((x - half, x + half))
    });
    let (first, last) = drawn
        .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)))
        // The line is not drawn: the next bar's repeat sign stands for it.
        .unwrap_or(if end { (right, right) } else { (left, left) });
    rect.origin.x = first - LINE_ROOM;
    rect.width = last - first + 2.0 * LINE_ROOM;
    Some(rect)
}

/// Where `sign` of `measure` is drawn; nothing when the layout does not draw it.
fn sign_rects(layout: &Layout, measure: MeasureIndex, sign: BarSign) -> Vec<gscore_layout::Rect> {
    use gscore_layout::ScoreMarkKind;
    use gscore_model::MarkKind;
    let movable = |kinds: &[MarkKind]| {
        let marks = layout.movable.iter();
        marks
            .filter(|mark| mark.at.measure == measure && kinds.contains(&mark.mark.kind))
            .map(|mark| mark.rect)
            .collect()
    };
    let signature = |wanted: ScoreMarkKind| {
        let marks = layout.marks.iter();
        marks
            .filter(|mark| mark.kind == wanted)
            .map(|mark| mark.rect)
            .collect()
    };
    let line = |end: bool| bar_line_rect(layout, measure, end).into_iter().collect();
    match sign {
        BarSign::Section => movable(&[MarkKind::Section]),
        BarSign::Tempo => movable(&[MarkKind::Tempo, MarkKind::TempoChange]),
        BarSign::Key => signature(ScoreMarkKind::KeySignature { measure }),
        BarSign::Time => signature(ScoreMarkKind::TimeSignature { measure }),
        BarSign::Directions => movable(&[MarkKind::Target, MarkKind::Jump]),
        BarSign::Feel => movable(&[MarkKind::Feel]),
        BarSign::FreeTime => movable(&[MarkKind::FreeTime]),
        BarSign::Fermata => movable(&[MarkKind::Fermata]),
        BarSign::Ending => movable(&[MarkKind::Ending]),
        BarSign::Sound(at) => {
            let marks = layout.marks.iter();
            marks
                .filter(|mark| {
                    matches!(
                        mark.kind,
                        ScoreMarkKind::SoundSwitch { measure: bar, position, .. }
                            if bar == measure && position.abs_diff(at) <= 1
                    )
                })
                .map(|mark| mark.rect)
                .collect()
        }
        BarSign::Start => line(false),
        BarSign::End => line(true),
    }
}

/// The preview key's width, rounded and bounded so tiny layout changes do not re-layout.
pub(in crate::app) fn width_key(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(120.0, 2400.0)
    } else {
        600.0
    }
}

/// The beat text above the staves of a beat, in layout coordinates.
fn beat_text_rect(
    layout: &Layout,
    measure: MeasureIndex,
    voice: usize,
    beat: usize,
    fonts: &Fonts,
) -> Option<gscore_layout::Rect> {
    use gscore_layout::{ColorToken, DrawOp, TextAnchor};
    let (x, system) =
        layout
            .places
            .beat_x(measure, VoiceIndex::new(voice), BeatIndex::new(beat))?;
    let mut nearest: Option<&DrawOp> = None;
    for op in &layout.ops {
        let DrawOp::Text {
            text,
            at,
            color: ColorToken::Annotation,
            ..
        } = op
        else {
            continue;
        };
        // Beat text is left-aligned at its column, on the lowest annotation row above
        // the staff (a tempo mark is higher, a sound switch shares the row).
        if text.starts_with("= ") || at.y >= system.top || at.y < system.top - 14.0 {
            continue;
        }
        if (at.x - x).abs() > 0.75 {
            continue;
        }
        let closer = match nearest {
            Some(DrawOp::Text { at: found, .. }) => at.y > found.y,
            Some(_) => false,
            None => true,
        };
        if closer {
            nearest = Some(op);
        }
    }
    let DrawOp::Text {
        text,
        at,
        size,
        anchor: TextAnchor::Start,
        ..
    } = nearest?
    else {
        return None;
    };
    let width = fonts.text.width(text, *size).max(1.0);
    Some(gscore_layout::Rect {
        origin: Point::new(at.x - 0.3, at.y - size - 0.2),
        width: width + 0.6,
        height: size * 1.3 + 0.4,
    })
}

/// Where `tick` of a playing excerpt (`sequence`, made from `song`, the playing side's
/// bars cut down to the preview's range) is in the preview's local measures and beats.
pub(in crate::app) fn playback_cursor(
    sequence: &gscore_play::Sequence,
    song: &Song,
    track: usize,
    tick: u64,
    flowing: bool,
) -> Option<PlaybackCursor> {
    let at = BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(track),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let span = sequence.beat_span_at(song, at, tick)?;
    let next_measure = sequence.measure_at(span.end).map(|next| next.measure.get());
    Some(PlaybackCursor {
        measure: span.at.measure.get(),
        voice: span.at.voice.get(),
        beat: span.at.beat.get(),
        progress: if flowing { span.progress(tick) } else { 0.0 },
        next_measure,
    })
}

/// The lyric syllables of every measure in `layout`, in layout coordinates: one rect per
/// measure that has lyrics, so a lyrics conflict highlights them across all the bars shown.
fn lyric_rects(layout: &Layout, fonts: &Fonts) -> Vec<gscore_layout::Rect> {
    let mut measures: Vec<usize> = layout
        .places
        .measures
        .iter()
        .map(|place| place.measure.get())
        .collect();
    measures.sort_unstable();
    measures.dedup();
    measures
        .into_iter()
        .filter_map(|measure| lyric_rect(layout, MeasureIndex::new(measure), fonts))
        .collect()
}

/// The lyric syllables drawn in `measure`, in layout coordinates.
fn lyric_rect(
    layout: &Layout,
    measure: MeasureIndex,
    fonts: &Fonts,
) -> Option<gscore_layout::Rect> {
    use gscore_layout::{ColorToken, DrawOp, TextAnchor, TextFont};
    let area = layout.places.measure_rect(measure)?;
    let (left, right) = (area.origin.x, area.origin.x + area.width);
    let mut found: Option<gscore_layout::Rect> = None;
    for op in &layout.ops {
        let DrawOp::Text {
            text,
            at,
            size,
            font: TextFont::Bold,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        } = op
        else {
            continue;
        };
        // Lyrics are the bold 1.05-size syllables centered on their beat's column.
        if (*size - 1.05).abs() > 0.01 || at.x < left - 0.5 || at.x > right + 0.5 {
            continue;
        }
        let width = fonts.text.width(text, *size).max(0.6);
        let rect = gscore_layout::Rect {
            origin: Point::new(at.x - width / 2.0 - 0.15, at.y - size - 0.15),
            width: width + 0.3,
            height: size * 1.3 + 0.3,
        };
        found = Some(match found {
            Some(old) => {
                let x0 = old.origin.x.min(rect.origin.x);
                let y0 = old.origin.y.min(rect.origin.y);
                let x1 = (old.origin.x + old.width).max(rect.origin.x + rect.width);
                let y1 = (old.origin.y + old.height).max(rect.origin.y + rect.height);
                gscore_layout::Rect {
                    origin: Point::new(x0, y0),
                    width: x1 - x0,
                    height: y1 - y0,
                }
            }
            None => rect,
        });
    }
    found
}

/// Only the music itself: notes, rests, stems, beams, ledger lines, slides, bends and
/// slurs, plus tablature fret numbers; staff lines, barlines, labels and text do not
/// extend a rectangle.
fn is_note_ink(op: &DrawOp) -> bool {
    let color = match op {
        DrawOp::Line { color, .. }
        | DrawOp::Rect { color, .. }
        | DrawOp::Polygon { color, .. }
        | DrawOp::Curve { color, .. }
        | DrawOp::Slur { color, .. }
        | DrawOp::Glyph { color, .. }
        | DrawOp::Text { color, .. }
        | DrawOp::VerticalText { color, .. } => *color,
        DrawOp::Mark(_) => return false,
    };
    matches!(color, ColorToken::Notation | ColorToken::FretNumber)
}

/// The horizontal extent of a draw operation, in layout coordinates.
fn op_x_bounds(op: &DrawOp, music: &MusicFont) -> (f32, f32) {
    let bounds = |points: &[Point]| {
        points
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), point| {
                (low.min(point.x), high.max(point.x))
            })
    };
    match op {
        DrawOp::Line {
            from,
            to,
            thickness,
            ..
        } => {
            let half = thickness.abs() / 2.0;
            (from.x.min(to.x) - half, from.x.max(to.x) + half)
        }
        DrawOp::Rect { rect, .. } => (rect.origin.x, rect.origin.x + rect.width),
        DrawOp::Polygon { points, .. } => bounds(points),
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            thickness,
            ..
        } => {
            let (low, high) = bounds(&[*from, *to, *control1, *control2]);
            let half = thickness.abs() / 2.0;
            (low - half, high + half)
        }
        DrawOp::Slur {
            from,
            to,
            control1,
            control2,
            thickness,
            ..
        } => {
            let (low, high) = bounds(&[*from, *to, *control1, *control2]);
            let half = thickness.abs() / 2.0;
            (low - half, high + half)
        }
        DrawOp::Glyph {
            glyph, at, scale, ..
        } => {
            let bbox = music.bbox(*glyph);
            (at.x + bbox.x_min * scale, at.x + bbox.x_max * scale)
        }
        DrawOp::Text { at, size, .. } => {
            // Fret numbers are centered; a generous width covers two digits.
            let half = size.abs().max(0.5) * 1.5;
            (at.x - half, at.x + half)
        }
        DrawOp::VerticalText { at, size, .. } => (at.x - size.abs(), at.x),
        DrawOp::Mark(_) => (f32::INFINITY, f32::NEG_INFINITY),
    }
}

/// The staves of every track in `system`, top to bottom.
fn staff_bounds(layout: &Layout, system: usize) -> Option<(f32, f32)> {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for track in &layout.tracks {
        if let Some(places) = track.places.systems.get(system) {
            top = top.min(places.top);
            bottom = bottom.max(places.tab_bottom());
        }
    }
    if let Some(places) = layout.places.systems.get(system) {
        top = top.min(places.top);
        bottom = bottom.max(places.tab_bottom());
    }
    (top.is_finite() && bottom.is_finite()).then_some((top, bottom))
}

/// Which system a point at height `y` is nearest: inside its staves, or the one whose
/// staves it is closest to.
fn nearest_system(systems: &[Option<(f32, f32)>], y: f32) -> Option<usize> {
    let distance = |(top, bottom): (f32, f32)| {
        if y < top {
            top - y
        } else if y > bottom {
            y - bottom
        } else {
            0.0
        }
    };
    systems
        .iter()
        .enumerate()
        .filter_map(|(index, bounds)| bounds.map(|bounds| (index, distance(bounds))))
        .min_by(|(a_index, a), (b_index, b)| a.total_cmp(b).then(a_index.cmp(b_index)))
        .map(|(index, _)| index)
}

fn all_staff_bounds(layout: &Layout) -> Vec<Option<(f32, f32)>> {
    let mut count = layout.places.systems.len();
    for track in &layout.tracks {
        count = count.max(track.places.systems.len());
    }
    (0..count)
        .map(|system| staff_bounds(layout, system))
        .collect()
}

/// The horizontal and vertical extent of the notes of `system` inside `x_range`.
fn note_ink_span(
    layout: &Layout,
    system: usize,
    x_range: (f32, f32),
    music: &MusicFont,
) -> Option<(f32, f32, f32, f32)> {
    let systems = all_staff_bounds(layout);
    let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
    for op in &layout.ops {
        if !is_note_ink(op) {
            continue;
        }
        let (op_left, op_right) = op_x_bounds(op, music);
        if op_right < x_range.0 || op_left > x_range.1 {
            continue;
        }
        let Some((op_top, op_bottom)) = ops_span(std::slice::from_ref(op), music) else {
            continue;
        };
        let middle = (op_top + op_bottom) / 2.0;
        if nearest_system(&systems, middle) != Some(system) {
            continue;
        }
        left = left.min(op_left);
        right = right.max(op_right);
        top = top.min(op_top);
        bottom = bottom.max(op_bottom);
    }
    (left.is_finite() && right.is_finite() && top.is_finite() && bottom.is_finite())
        .then_some((left, right, top, bottom))
}

/// A rectangle around a line of `system` on the page, across every track shown, reaching
/// as far as the notes drawn on that line (beams and high or low notes included).
pub(in crate::app) fn line_box(
    layout: &Layout,
    system: usize,
    music: &MusicFont,
) -> Option<gscore_layout::Rect> {
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for measure in layout
        .places
        .measures
        .iter()
        .filter(|measure| measure.system == system)
    {
        left = left.min(measure.left);
        right = right.max(measure.right);
    }
    if !left.is_finite() || !right.is_finite() {
        return None;
    }
    let (staff_top, staff_bottom) = staff_bounds(layout, system)?;
    let mut top = staff_top;
    let mut bottom = staff_bottom;
    if let Some((ink_left, ink_right, ink_top, ink_bottom)) =
        note_ink_span(layout, system, (left, right), music)
    {
        left = left.min(ink_left);
        right = right.max(ink_right);
        top = top.min(ink_top);
        bottom = bottom.max(ink_bottom);
    }
    let pad = 0.4;
    Some(gscore_layout::Rect {
        origin: Point::new(left - pad, top - pad),
        width: (right - left).max(0.0) + 2.0 * pad,
        height: (bottom - top).max(0.0) + 2.0 * pad,
    })
}

/// A rectangle around one bar of the score, across every track shown, reaching as far as
/// its notes do.
pub(in crate::app) fn measure_box(
    layout: &Layout,
    measure: usize,
    music: &MusicFont,
) -> Option<gscore_layout::Rect> {
    let place = layout.places.measure(MeasureIndex::new(measure))?;
    let (staff_top, staff_bottom) = staff_bounds(layout, place.system)?;
    let (mut left, mut right) = (place.left, place.right);
    let mut top = staff_top;
    let mut bottom = staff_bottom;
    if let Some((ink_left, ink_right, ink_top, ink_bottom)) =
        note_ink_span(layout, place.system, (left, right), music)
    {
        left = left.min(ink_left);
        right = right.max(ink_right);
        top = top.min(ink_top);
        bottom = bottom.max(ink_bottom);
    }
    let pad = 0.4;
    Some(gscore_layout::Rect {
        origin: Point::new(left - pad, top - pad),
        width: (right - left).max(0.0) + 2.0 * pad,
        height: (bottom - top).max(0.0) + 2.0 * pad,
    })
}

/// How far up and down the notes inside `rect`'s columns reach, `rect` included: the
/// noteheads, accidentals, flags, rests, stems, beams, slurs and other note ink.
pub(in crate::app) fn ink_extent(
    layout: &Layout,
    rect: gscore_layout::Rect,
    music: &MusicFont,
) -> (f32, f32) {
    /// A head or its stem may stand a little past the column's edge.
    const LEDGER: f32 = 0.6;
    let (mut top, mut bottom) = (rect.origin.y, rect.origin.y + rect.height);
    let system = layout
        .places
        .systems
        .iter()
        .position(|places| (rect.origin.y - (places.top - 1.0)).abs() < 0.01)
        .or_else(|| {
            layout.places.systems.iter().position(|places| {
                rect.origin.y >= places.top - 1.0 && rect.origin.y <= places.tab_bottom() + 1.0
            })
        });
    let Some(system) = system else {
        return (top, bottom);
    };
    let x_range = (rect.origin.x - LEDGER, rect.origin.x + rect.width + LEDGER);
    if let Some((_, _, ink_top, ink_bottom)) = note_ink_span(layout, system, x_range, music) {
        top = top.min(ink_top);
        bottom = bottom.max(ink_bottom);
    }
    (top, bottom)
}

/// How far up and down `layout` draws anything, in staff spaces: notes on ledger lines,
/// stems and marks above or below the staves included, so the preview shows them all.
pub(in crate::app) fn content_span(layout: &Layout, fonts: &Fonts) -> Option<(f32, f32)> {
    ops_span(&layout.ops, &fonts.music)
}

/// [`bars_copy`] played straight through once: no repeat signs, endings or jumps (a
/// repeat whose start is not shown would otherwise go back to the first bar shown).
pub(in crate::app) fn played_bars(song: &Song, start: usize, end: usize) -> Result<Song, String> {
    let mut copy = bars_copy(song, start, end)?;
    for measure in 0..copy.measure_count() {
        let at = MeasureIndex::new(measure);
        let _ = copy
            .set_repeat(at, gscore_model::Repeat::default())
            .map_err(|error| error.to_string())?;
        let _ = copy
            .set_directions(at, &[])
            .map_err(|error| error.to_string())?;
    }
    Ok(copy)
}

/// Copies `song` down to the contiguous bars `start..=end`, with the title block cleared,
/// and lays out `track` of it with `staves` as wide as the preview.
pub(in crate::app) fn range_layout(
    song: &Song,
    track: usize,
    start: usize,
    end: usize,
    fonts: &Fonts,
    width: f32,
    staves: TrackStaves,
) -> Result<Arc<Layout>, String> {
    let count = song.measure_count();
    if start > end || end >= count || track >= song.track_count() {
        return Err("the bar or track is not in this version".to_owned());
    }
    let mut copy = bars_copy(song, start, end)?;
    for field in [
        SongTextField::Title,
        SongTextField::Subtitle,
        SongTextField::Artist,
        SongTextField::Album,
        SongTextField::Copyright,
    ] {
        let _ = copy.set_text(field, "");
    }
    let scale = POINTS_PER_SPACE;
    let width_units = (width_key(width) / scale).max(40.0);
    let options = LayoutOptions {
        page_width: width_units,
        margin_left: 1.0 + gscore_layout::name_room(&copy, &[TrackIndex::new(track)]),
        margin_right: 1.0,
        margin_top: 1.0,
        margin_bottom: 1.0,
        page_numbers: false,
        copyright: false,
        running_header: false,
        tab_rhythm: false,
        chord_list: false,
        diagrams: true,
        // What the bar holds is what is looked at.
        bar_numbers: gscore_model::BarNumbers::All,
        lyrics: gscore_model::LyricPlace::Below,
        dynamics: true,
        slide_text: true,
        measure_number_offset: start,
        multi_bar_rests: false,
        header: false,
        ignore_bars_per_system: true,
        notation: true,
        track_staves: vec![(TrackIndex::new(track), staves)],
        // A tempo change on the first bar shown is marked, as in the whole song.
        tempo_before: start
            .checked_sub(1)
            .map(|before| song.tempo_at(MeasureIndex::new(before))),
        ..LayoutOptions::default()
    };
    gscore_layout::layout_track(&copy, TrackIndex::new(track), &options, fonts)
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use gscore_layout::{DrawOp, Fonts, MusicFontChoice};
    use gscore_model::testing::{self, TestNote};
    use gscore_model::{
        BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, TrackStaves, VoiceIndex,
    };

    use super::{
        Look, PlaybackCursor, beat_text_rect, content_span, ink_extent, line_box, lyric_rect,
        lyric_rects, paint, range_layout,
    };

    /// The tempo texts a layout draws ("= 140").
    fn tempo_texts(layout: &gscore_layout::Layout) -> Vec<String> {
        layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text { text, .. } if text.starts_with("= ") => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_excerpt_shows_the_tempo_change_on_its_first_bar() {
        let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
        let _ = song.set_measure_tempo(MeasureIndex::new(2), 140).unwrap();
        let fonts = Fonts::with_music(MusicFontChoice::default()).unwrap();
        let alone = range_layout(&song, 0, 2, 2, &fonts, 600.0, TrackStaves::default()).unwrap();
        assert!(
            tempo_texts(&alone).iter().any(|text| text.contains("140")),
            "{:?}",
            tempo_texts(&alone)
        );
        // A bar without a change of its own draws no tempo.
        let later = range_layout(&song, 0, 3, 3, &fonts, 600.0, TrackStaves::default()).unwrap();
        assert!(tempo_texts(&later).is_empty(), "{:?}", tempo_texts(&later));
    }

    #[test]
    fn beat_text_has_a_rect_above_the_staff() {
        let note = [TestNote::new(1, 5)];
        let mut song =
            testing::song_with_notes(&[(4, &note), (4, &[]), (4, &[]), (4, &[])]).unwrap();
        let _ = song
            .set_beat_text(
                BeatPosition {
                    staff: StaffIndex::new(0),
                    track: TrackIndex::new(0),
                    measure: MeasureIndex::new(0),
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(0),
                },
                "Tied note",
            )
            .unwrap();
        let fonts = Fonts::bundled().unwrap();
        let layout = range_layout(&song, 0, 0, 0, &fonts, 600.0, TrackStaves::default()).unwrap();
        let rect = beat_text_rect(&layout, MeasureIndex::new(0), 0, 0, &fonts)
            .expect("a rect for the beat text");
        assert!(rect.width > 1.0 && rect.height > 0.5, "{rect:?}");
        assert!(
            layout.ops.iter().any(|op| matches!(
                op,
                DrawOp::Text { text, .. } if text == "Tied note"
            )),
            "the layout draws the text"
        );
    }

    #[test]
    fn every_sign_of_a_bar_has_a_rect_only_where_it_is() {
        use super::{BarSign, sign_rects};
        let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
        let (first, second) = (MeasureIndex::new(0), MeasureIndex::new(1));
        let color = gscore_model::TrackColor::new(0x0012_3456);
        let _ = song.set_section(second, "Verse", color).unwrap();
        let _ = song.set_double_bar(first, true).unwrap();
        let fonts = Fonts::bundled().unwrap();
        let layout = range_layout(&song, 0, 0, 1, &fonts, 600.0, TrackStaves::default()).unwrap();
        assert_eq!(sign_rects(&layout, second, BarSign::Section).len(), 1);
        assert!(sign_rects(&layout, first, BarSign::Section).is_empty());
        // Both lines of the double bar are inside, with as much room on either side.
        let bar = layout.places.measure_rect(first).unwrap();
        let end = bar.origin.x + bar.width;
        let line = sign_rects(&layout, first, BarSign::End)[0];
        let past = line.origin.x + line.width - end;
        assert!((0.2..0.5).contains(&past), "{past}");
        assert!((1.0..1.6).contains(&line.width), "{}", line.width);
        // A repeat's dots are inside too.
        let repeat = |start, end_repeats| gscore_model::Repeat {
            start,
            end_repeats,
            endings: 0,
        };
        let _ = song.set_repeat(first, repeat(true, Some(2))).unwrap();
        let layout = range_layout(&song, 0, 0, 1, &fonts, 600.0, TrackStaves::default()).unwrap();
        for sign in [BarSign::Start, BarSign::End] {
            let width = sign_rects(&layout, first, sign)[0].width;
            assert!((1.8..3.0).contains(&width), "{width}");
        }
    }

    #[test]
    fn lyrics_have_a_rect_in_their_measure() {
        let note = [TestNote::new(1, 5)];
        let mut song =
            testing::song_with_notes(&[(4, &note), (4, &note), (4, &[]), (4, &[])]).unwrap();
        let _ = song
            .set_lyric_line(TrackIndex::new(0), 0, MeasureIndex::new(0), "Hel lo")
            .unwrap();
        let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
        let fonts = Fonts::bundled().unwrap();
        let layout = range_layout(&song, 0, 0, 1, &fonts, 600.0, TrackStaves::default()).unwrap();
        let rect =
            lyric_rect(&layout, MeasureIndex::new(0), &fonts).expect("a rect for the bar's lyrics");
        assert!(rect.width > 1.0 && rect.height > 0.5, "{rect:?}");
        assert!(lyric_rect(&layout, MeasureIndex::new(1), &fonts).is_none());
        assert_eq!(
            lyric_rects(&layout, &fonts).len(),
            1,
            "only the bar with lyrics gets a rect"
        );
        // Lyrics in another bar get their own rect too, so a lyrics conflict highlights
        // both.
        let _ = song
            .set_note(
                BeatPosition {
                    staff: StaffIndex::new(0),
                    track: TrackIndex::new(0),
                    measure: MeasureIndex::new(1),
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(0),
                },
                gscore_model::StringNumber::new(1).unwrap(),
                gscore_model::Fret::new(5).unwrap(),
            )
            .unwrap();
        let _ = song
            .set_lyric_line(TrackIndex::new(0), 1, MeasureIndex::new(1), "World")
            .unwrap();
        let layout = range_layout(&song, 0, 0, 1, &fonts, 600.0, TrackStaves::default()).unwrap();
        assert_eq!(lyric_rects(&layout, &fonts).len(), 2);
    }

    #[test]
    fn an_excerpt_numbers_its_bars_as_the_song_does() {
        let fonts = Fonts::bundled().unwrap();
        let song = testing::song(&[testing::GUITAR_6], 5).unwrap();
        let layout = range_layout(&song, 0, 2, 4, &fonts, 600.0, TrackStaves::default()).unwrap();
        let numbers: Vec<&str> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, ["3", "4", "5"], "{numbers:?}");
    }

    #[test]
    fn line_and_beat_boxes_reach_the_notes_outside_the_staff() {
        let high = [TestNote::new(1, 24)];
        let song = testing::song_with_notes(&[(4, &high), (4, &high), (4, &[]), (4, &[])]).unwrap();
        let fonts = Fonts::bundled().unwrap();
        let layout = range_layout(&song, 0, 0, 0, &fonts, 600.0, TrackStaves::default()).unwrap();
        let system = layout.places.systems.first().expect("a system");
        let staff_top = system.top;
        let staff_bottom = system.tab_bottom();
        let rect = line_box(&layout, 0, &fonts.music).expect("the line's box");
        assert!(
            rect.origin.y < staff_top - 1.0,
            "a high note or its beam reaches above the old staff-only box: {rect:?} vs {staff_top}"
        );
        assert!(
            rect.origin.y + rect.height > staff_bottom,
            "the box covers the whole line: {rect:?} vs {staff_bottom}"
        );
        let measure = layout
            .places
            .measure_rect(MeasureIndex::new(0))
            .expect("bar 0");
        let (top, bottom) = ink_extent(&layout, measure, &fonts.music);
        assert!(
            top < staff_top - 1.0,
            "a beat frame reaches the high note too: {top} vs {staff_top}"
        );
        assert!(bottom >= staff_bottom, "{bottom} vs {staff_bottom}");
    }

    #[test]
    fn the_playback_cursor_matches_its_snapshot() {
        let _gpu = crate::test_support::lock_gpu();
        let note = [TestNote::new(1, 5)];
        let song =
            testing::song_with_notes(&[(4, &note), (4, &note), (4, &note), (4, &note)]).unwrap();
        let fonts = Fonts::bundled().unwrap();
        let layout = range_layout(&song, 0, 0, 0, &fonts, 600.0, TrackStaves::default()).unwrap();
        let span = content_span(&layout, &fonts);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(620.0, 160.0))
            .wgpu()
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                let look = Look {
                    palette: &gscore_layout::Theme::LIGHT,
                    music: MusicFontChoice::default(),
                    zoom: 1.0,
                    fonts: Some(&fonts),
                };
                let cursor = PlaybackCursor {
                    measure: 0,
                    voice: 0,
                    beat: 1,
                    progress: 0.5,
                    next_measure: None,
                };
                let _ = paint(
                    ui,
                    "Cursor preview",
                    &layout,
                    span,
                    Some(0),
                    &[],
                    Some(cursor),
                    look,
                );
            });
        harness.run();
        harness.snapshot("bar_preview_playback_cursor");
    }
}
