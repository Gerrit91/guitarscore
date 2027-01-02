//! Chord diagrams above the staff, as Guitar Pro draws them: the chord's name, a marker
//! row (× for a string not played, ○ for an open one), the fretboard grid with a dot on
//! each fretted string, and the starting fret beside a grid that does not begin at the nut.

use gscore_model::{ChordDiagram, Hand};

use crate::draw::{ColorToken, DrawOp, Point, TextAnchor, TextFont};

/// Distance between two strings of the grid.
const STRING_GAP: f32 = 0.75;
/// Distance between two frets of the grid.
const FRET_GAP: f32 = 0.85;
/// The radius of a fretted string's dot.
const DOT_RADIUS: f32 = 0.27;
/// The bar of a finger over several strings: as thick as the dots, which round its ends.
const BARRE: f32 = 2.0 * DOT_RADIUS;
/// The size of an open string's circle and a muted string's cross (half their width).
const MARKER_HALF: f32 = 0.2;
/// The marker row above the grid.
const MARKER_ROW: f32 = 0.85;
/// The chord name's size, and the gap from its baseline down to the marker row.
pub(crate) const NAME_SIZE: f32 = 1.35;
const NAME_GAP: f32 = 0.35;
/// The least gap between two chords that are their names alone.
pub(super) const NAMES_GAP: f32 = 0.6;
/// Grid lines, and the nut's thick line.
const LINE: f32 = 0.08;
const NUT: f32 = 0.24;
/// Room under the grid, down to the row's bottom.
const BELOW: f32 = 0.6;
/// The finger numbers under the grid: their size, how far down their baseline is, and what
/// a row with any takes more.
const FINGER_SIZE: f32 = 0.85;
const FINGER_BASELINE: f32 = 0.9;
pub(crate) const FINGERS: f32 = 0.85;
/// Frets drawn when the diagram has none (an invalid file).
const MIN_FRETS: usize = 4;

/// The height of the chord diagrams' row: name, markers, a five-fret grid and the gap below.
pub(super) const ROW: f32 = NAME_SIZE + NAME_GAP + MARKER_ROW + 5.0 * FRET_GAP + BELOW;

/// Half the width of the diagram's grid with its outer dots.
pub(crate) fn half_width(diagram: &ChordDiagram) -> f32 {
    let gaps = usize::from(diagram.string_count.max(1)).saturating_sub(1);
    gaps as f32 * STRING_GAP / 2.0 + DOT_RADIUS
}

/// The first fret's number beside a grid up the neck: its size and the gap before it.
const FRET_LABEL_SIZE: f32 = 0.95;
const FRET_LABEL_GAP: f32 = 0.15;
/// What follows that number, more than after a grid, so that it is not read with the next one.
const FRET_LABEL_AFTER: f32 = 0.9;

/// Whether the grid starts at the nut.
fn at_nut(diagram: &ChordDiagram) -> bool {
    diagram.base_fret <= 1
}

/// The number beside a grid up the neck.
fn first_fret(diagram: &ChordDiagram) -> String {
    format!("{}fr", diagram.base_fret)
}

/// The least gap between two diagrams.
const GRIDS_GAP: f32 = 0.5;

/// How far `diagram` reaches left and right of its column: its grid with the first fret's
/// number, or its name.
pub(crate) fn reach(diagram: &ChordDiagram) -> (f32, f32) {
    let name = if diagram.hide_name {
        0.0
    } else {
        crate::pdf::bold_text_width(&diagram.name, NAME_SIZE) / 2.0
    };
    if diagram.hide_grid {
        return (name, name);
    }
    let grid = half_width(diagram);
    let fret = if at_nut(diagram) {
        0.0
    } else {
        let text = first_fret(diagram);
        FRET_LABEL_GAP
            + crate::pdf::text_width(&text, FRET_LABEL_SIZE, TextFont::Regular)
            + FRET_LABEL_AFTER
    };
    (grid.max(name), (grid + fret).max(name))
}

/// Widens `rooms` (from each column to the next, the last one's to the barline) and `lead`
/// (before the first column) until no diagram of `chords`, one per column, stands on the next.
/// Where all chords are their names alone they need none: a name goes on after the one before.
pub(crate) fn make_room<'a>(
    chords: impl Iterator<Item = Option<&'a ChordDiagram>>,
    rooms: &mut [f32],
    lead: &mut f32,
) {
    let chords: Vec<(usize, &ChordDiagram)> = chords
        .enumerate()
        .filter_map(|(column, diagram)| Some((column, diagram?)))
        .collect();
    if chords.iter().all(|(_, diagram)| diagram.hide_grid) {
        return;
    }
    // Half of the usual diagram: what the next bar's first may have before its column.
    let usual = 5.0 * STRING_GAP / 2.0 + DOT_RADIUS;
    let mut before: Option<(usize, f32)> = None;
    for (column, diagram) in chords {
        let (left, right) = reach(diagram);
        match before {
            Some((from, reached)) => {
                widen(rooms.get_mut(from..column), reached + GRIDS_GAP + left);
            }
            None => {
                let have: f32 = rooms.iter().take(column).sum();
                *lead += (left - usual - have).max(0.0);
            }
        }
        before = Some((column, right));
    }
    if let Some((from, reached)) = before {
        let next = usual - crate::measure::MIN_LEAD;
        widen(rooms.get_mut(from..), reached + GRIDS_GAP + next);
    }
}

/// Spreads what `rooms` lack of `needed` over them.
fn widen(rooms: Option<&mut [f32]>, needed: f32) {
    let Some(rooms) = rooms else { return };
    let more = (needed - rooms.iter().sum::<f32>()).max(0.0) / rooms.len().max(1) as f32;
    for room in rooms {
        *room += more;
    }
}

/// How far the diagram reaches above its row's bottom.
pub(crate) fn height(diagram: &ChordDiagram) -> f32 {
    if diagram.hide_grid {
        return NAME_SIZE;
    }
    let frets = usize::from(diagram.fret_count).max(MIN_FRETS);
    NAME_SIZE + NAME_GAP + MARKER_ROW + frets as f32 * FRET_GAP + BELOW
}

/// Draws `diagram` centered on `x`, its row ending at `bottom`.
///
/// Without its grid it is the name alone, standing on `bottom`.
pub(crate) fn draw(x: f32, bottom: f32, diagram: &ChordDiagram, ops: &mut Vec<DrawOp>) {
    let name = |y: f32| DrawOp::Text {
        text: diagram.name.clone(),
        at: Point::new(x, y),
        size: NAME_SIZE,
        font: TextFont::Bold,
        anchor: TextAnchor::Middle,
        color: ColorToken::Notation,
    };
    let named = !diagram.name.is_empty() && !diagram.hide_name;
    if diagram.hide_grid {
        ops.extend(named.then(|| name(bottom)));
        return;
    }
    let strings = usize::from(diagram.string_count.max(1));
    let frets = usize::from(diagram.fret_count).max(MIN_FRETS);
    let width = strings.saturating_sub(1) as f32 * STRING_GAP;
    let left = x - width / 2.0;
    let grid_bottom = bottom - BELOW;
    // A grid of other than five frets stays on the same baseline, so names line up.
    let grid_top = grid_bottom - frets as f32 * FRET_GAP;
    // Clear of the nut, which reaches up from the grid.
    let marker_y = grid_top - MARKER_ROW / 2.0 - 0.1;
    let name_y = grid_top - MARKER_ROW - NAME_GAP;
    let line = |from: Point, to: Point, thickness: f32| DrawOp::Line {
        from,
        to,
        thickness,
        color: ColorToken::Notation,
    };
    ops.extend(named.then(|| name(name_y)));
    let string_x = |string: usize| left + string as f32 * STRING_GAP;
    for string in 0..strings {
        let sx = string_x(string);
        ops.push(line(
            Point::new(sx, grid_top),
            Point::new(sx, grid_bottom),
            LINE,
        ));
    }
    let at_nut = at_nut(diagram);
    for fret in 0..=frets {
        let fy = grid_top + fret as f32 * FRET_GAP;
        let thickness = if fret == 0 && at_nut { NUT } else { LINE };
        // The nut grows upwards, so the first fret space keeps its size.
        let fy = if fret == 0 && at_nut {
            fy - (NUT - LINE) / 2.0
        } else {
            fy
        };
        ops.push(line(
            Point::new(left - LINE / 2.0, fy),
            Point::new(left + width + LINE / 2.0, fy),
            thickness,
        ));
    }
    if !at_nut {
        ops.push(DrawOp::Text {
            text: first_fret(diagram),
            at: Point::new(
                left + width + DOT_RADIUS + FRET_LABEL_GAP,
                grid_top + FRET_GAP * 0.8,
            ),
            size: FRET_LABEL_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Start,
            color: ColorToken::Notation,
        });
    }
    let first = i32::from(diagram.base_fret.max(1));
    let row_y = |row: i32| grid_top + (row as f32 + 0.5) * FRET_GAP;
    // One finger over several strings is one bar.
    for (from, to, fret) in diagram.barres() {
        let row = i32::from(fret).saturating_sub(first);
        if row >= 0 && row < i32::try_from(frets).unwrap_or(i32::MAX) {
            ops.push(line(
                Point::new(string_x(from), row_y(row)),
                Point::new(string_x(to), row_y(row)),
                BARRE,
            ));
        }
    }
    for (string, finger) in diagram.fingers.iter().filter(|_| diagram.show_fingers) {
        ops.push(DrawOp::Text {
            text: finger.sign(Hand::Left).to_uppercase(),
            at: Point::new(
                string_x(usize::from(*string)),
                grid_bottom + FINGER_BASELINE,
            ),
            size: FINGER_SIZE,
            font: TextFont::Regular,
            anchor: TextAnchor::Middle,
            color: ColorToken::Notation,
        });
    }
    for string in 0..strings {
        let sx = string_x(string);
        let fret = diagram
            .frets
            .iter()
            .find(|(number, _)| usize::from(*number) == string)
            .map(|&(_, fret)| fret);
        match fret {
            // A string the diagram leaves out is not played, as in Guitar Pro.
            None | Some(..0) => {
                let half = MARKER_HALF;
                for (dx, dy) in [(half, half), (half, -half)] {
                    ops.push(line(
                        Point::new(sx - dx, marker_y - dy),
                        Point::new(sx + dx, marker_y + dy),
                        LINE,
                    ));
                }
            }
            Some(0) => circle_outline(sx, marker_y, MARKER_HALF, ops),
            Some(fret) => {
                let row = i32::from(fret).saturating_sub(first);
                if row < 0 || row >= i32::try_from(frets).unwrap_or(i32::MAX) {
                    continue;
                }
                let fy = grid_top + (row as f32 + 0.5) * FRET_GAP;
                ops.push(DrawOp::Polygon {
                    points: circle(sx, fy, DOT_RADIUS),
                    color: ColorToken::Notation,
                });
            }
        }
    }
}

/// The corners of a circle around (`x`, `y`), fine enough to look round at any zoom.
fn circle(x: f32, y: f32, radius: f32) -> Vec<Point> {
    const SIDES: usize = 20;
    (0..SIDES)
        .map(|side| {
            let angle = std::f32::consts::TAU * side as f32 / SIDES as f32;
            Point::new(x + radius * angle.cos(), y + radius * angle.sin())
        })
        .collect()
}

/// An open string's small circle.
fn circle_outline(x: f32, y: f32, radius: f32, ops: &mut Vec<DrawOp>) {
    let points = circle(x, y, radius);
    let Some(&start) = points.first() else {
        return;
    };
    for (index, &from) in points.iter().enumerate() {
        let to = points
            .get(index.saturating_add(1))
            .copied()
            .unwrap_or(start);
        ops.push(DrawOp::Line {
            from,
            to,
            thickness: LINE,
            color: ColorToken::Notation,
        });
    }
}
