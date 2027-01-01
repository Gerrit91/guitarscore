//! The colors behind highlighted beats and notes. They lie under everything else, so the staff
//! lines and the notes stay as they are.

use gscore_model::{Highlight, Song, VoiceIndex};

use crate::draw::{ColorToken, DrawOp, Rect};
use crate::{Places, TrackPlaces};

/// How far a note's color reaches beyond it, to the sides and up and down, in staff spaces.
pub(crate) const NOTE_PAD: (f32, f32) = (0.3, 0.25);

/// The border around a color, in staff spaces.
const EDGE: f32 = 0.13;
/// The air between a beat's notes and the border around them.
const BEAT_PAD: f32 = 0.5;
/// How far a beat's color reaches to both sides of its middle at least.
const BEAT_HALF: f32 = 0.9;

/// Takes the colors of single notes away again.
pub(crate) fn leave_out(ops: &mut Vec<DrawOp>) {
    ops.retain(|op| color_of(op).is_none());
}

fn color_of(op: &DrawOp) -> Option<(Rect, Highlight)> {
    match op {
        DrawOp::Rect {
            rect,
            color: ColorToken::Highlight(color),
        } => Some((*rect, *color)),
        _ => None,
    }
}

/// Puts the bands of the highlighted beats and, over them, the colors of single notes under
/// all of `ops`. The paper behind fret numbers takes the color it lies on.
pub(crate) fn lay_under(ops: &mut Vec<DrawOp>, song: &Song, tracks: &[TrackPlaces]) {
    let mut colors: Vec<(Rect, Highlight)> = Vec::new();
    for staff in tracks {
        bands(song, staff, &mut colors);
    }
    colors.extend(ops.iter().filter_map(color_of));
    if colors.is_empty() {
        return;
    }
    leave_out(ops);
    for op in ops.iter_mut() {
        let (middle, color) = match op {
            DrawOp::Rect { rect, color } => (
                (
                    rect.origin.x + rect.width / 2.0,
                    rect.origin.y + rect.height / 2.0,
                ),
                color,
            ),
            DrawOp::Polygon { points, color } => {
                let count = points.len().max(1) as f32;
                let sum = points
                    .iter()
                    .fold((0.0, 0.0), |sum, point| (sum.0 + point.x, sum.1 + point.y));
                ((sum.0 / count, sum.1 / count), color)
            }
            _ => continue,
        };
        if *color == ColorToken::Paper
            && let Some((_, under)) = colors.iter().rev().find(|(rect, _)| holds(rect, middle))
        {
            *color = ColorToken::Highlight(*under);
        }
    }
    let under: Vec<DrawOp> = colors.into_iter().flat_map(framed).collect();
    ops.splice(0..0, under);
}

/// A color and the border around it, in lines: those stay visible at every size.
fn framed((rect, color): (Rect, Highlight)) -> [DrawOp; 5] {
    let (left, top) = (rect.origin.x, rect.origin.y);
    let (right, bottom) = (left + rect.width, top + rect.height);
    let side = |from: (f32, f32), to: (f32, f32)| DrawOp::Line {
        from: crate::Point::new(from.0, from.1),
        to: crate::Point::new(to.0, to.1),
        thickness: EDGE,
        color: ColorToken::HighlightEdge(color),
    };
    // The upright ones close the corners.
    let half = EDGE / 2.0;
    [
        DrawOp::Rect {
            rect,
            color: ColorToken::Highlight(color),
        },
        side((left, top), (right, top)),
        side((left, bottom), (right, bottom)),
        side((left, top - half), (left, bottom + half)),
        side((right, top - half), (right, bottom + half)),
    ]
}

fn holds(rect: &Rect, (x, y): (f32, f32)) -> bool {
    (rect.origin.x..=rect.origin.x + rect.width).contains(&x)
        && (rect.origin.y..=rect.origin.y + rect.height).contains(&y)
}

/// A band being drawn: its color, its system, its ends, and how far its notes and their
/// beams reach above and below the staves.
struct Band {
    color: Highlight,
    system: usize,
    left: f32,
    right: f32,
    above: f32,
    below: f32,
}

/// The bands of one staff: one for a run of beats of a voice in one color, without gaps
/// between the notes and across barlines, cut where a line ends.
fn bands(song: &Song, staff: &TrackPlaces, out: &mut Vec<(Rect, Highlight)>) {
    let Some(track) = song.staff(staff.track, staff.staff) else {
        return;
    };
    let places = &staff.places;
    let voices = track.measures().map(|bar| bar.voices().len()).max();
    for voice in (0..voices.unwrap_or(0)).map(VoiceIndex::new) {
        let mut open: Option<Band> = None;
        for bar in track.measures() {
            let Some(place) = places.measure(bar.index()) else {
                close(places, open.take(), out);
                continue;
            };
            let beats: Vec<_> = bar
                .voice(voice)
                .map(|voice| {
                    let beats = voice.beats();
                    beats.map(|beat| (beat.index(), beat.highlight())).collect()
                })
                .unwrap_or_default();
            // A bar in one color is covered from barline to barline.
            let first = beats.first().and_then(|(_, color)| *color);
            let whole = first.is_some() && beats.iter().all(|(_, color)| *color == first);
            if beats.is_empty() {
                close(places, open.take(), out);
            }
            for (beat, color) in beats {
                let mut own = place.beats.iter();
                let own = own.find(|own| own.voice == voice && own.beat == beat);
                let Some((color, own)) = color.zip(own) else {
                    close(places, open.take(), out);
                    continue;
                };
                let (left, right) = if whole {
                    (place.left, place.right)
                } else {
                    let left = (own.reach.left + BEAT_PAD / 2.0).max(BEAT_HALF);
                    let right = (own.reach.right + BEAT_PAD / 2.0).max(BEAT_HALF);
                    (
                        (own.x - left).max(place.left),
                        (own.x + right).min(place.right),
                    )
                };
                let (above, below) = (own.reach.above, own.reach.below);
                match &mut open {
                    Some(band) if band.color == color && band.system == place.system => {
                        band.left = band.left.min(left);
                        band.right = band.right.max(right);
                        band.above = band.above.max(above);
                        band.below = band.below.max(below);
                    }
                    _ => {
                        let band = Band {
                            color,
                            system: place.system,
                            left,
                            right,
                            above,
                            below,
                        };
                        close(places, open.replace(band), out);
                    }
                }
            }
        }
        close(places, open, out);
    }
}

/// Adds a finished band, as high as the staves of its line and the notes beyond them.
fn close(places: &Places, band: Option<Band>, out: &mut Vec<(Rect, Highlight)>) {
    let Some(band) = band else {
        return;
    };
    let Some(system) = places.systems.get(band.system) else {
        return;
    };
    let top = system.top - (band.above + BEAT_PAD).max(1.0);
    let bottom = system.tab_bottom() + (band.below + BEAT_PAD).max(1.0);
    out.push((
        Rect {
            origin: crate::Point::new(band.left, top),
            width: band.right - band.left,
            height: bottom - top,
        },
        band.color,
    ));
}
