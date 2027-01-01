//! The colors behind highlighted beats and notes. They lie under everything else, so the staff
//! lines and the notes stay as they are.

use gscore_model::{Highlight, Song, VoiceIndex};

use crate::draw::{ColorToken, DrawOp, Rect};
use crate::{Places, TrackPlaces};

/// How far a note's color reaches beyond it, to the sides and up and down, in staff spaces.
pub(crate) const NOTE_PAD: (f32, f32) = (0.3, 0.25);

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
    let under = colors.into_iter().map(|(rect, color)| DrawOp::Rect {
        rect,
        color: ColorToken::Highlight(color),
    });
    ops.splice(0..0, under);
}

fn holds(rect: &Rect, (x, y): (f32, f32)) -> bool {
    (rect.origin.x..=rect.origin.x + rect.width).contains(&x)
        && (rect.origin.y..=rect.origin.y + rect.height).contains(&y)
}

/// A band being drawn: its color, its system, and its left and right end.
struct Band {
    color: Highlight,
    system: usize,
    left: f32,
    right: f32,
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
                let column = places.column_rect(bar.index(), voice, beat);
                let Some((color, column)) = color.zip(column) else {
                    close(places, open.take(), out);
                    continue;
                };
                let (left, right) = if whole {
                    (place.left, place.right)
                } else {
                    (column.origin.x, column.origin.x + column.width)
                };
                match &mut open {
                    Some(band) if band.color == color && band.system == place.system => {
                        band.left = band.left.min(left);
                        band.right = band.right.max(right);
                    }
                    _ => {
                        let band = Band {
                            color,
                            system: place.system,
                            left,
                            right,
                        };
                        close(places, open.replace(band), out);
                    }
                }
            }
        }
        close(places, open, out);
    }
}

/// Adds a finished band, as high as the staves of its line.
fn close(places: &Places, band: Option<Band>, out: &mut Vec<(Rect, Highlight)>) {
    let Some(band) = band else {
        return;
    };
    let Some(system) = places.systems.get(band.system) else {
        return;
    };
    let top = system.top - 1.0;
    out.push((
        Rect {
            origin: crate::Point::new(band.left, top),
            width: band.right - band.left,
            height: system.tab_bottom() + 1.0 - top,
        },
        band.color,
    ));
}
